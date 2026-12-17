# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
#
# Windows 本地构建与打包（不依赖 GitHub Actions）
# ============================================================================
# 在 Windows 真机（PowerShell 5.1+）上：
#   1) 用 C 盘（NVMe SSD）的 Flutter / Rust 工具链与缓存构建：小文件随机读写只有 SSD 快，
#      实测 D 盘是 USB 外置机械盘（7z 只到 ~1.4 文件/秒）；C 盘只放工具链+缓存（约 8–10GB），
#      大体积安装包归档留在 D 盘，受保护的用户目录（打印机驱动/FlClash/Apple Music）不碰；
#   2) flutter build windows --release + cargo build --release -p matia-abi；
#   3) 调 Git Bash 的 scripts/package-windows.sh 组装并压 zip。
#
# 工具链布局（一次性安装，见 packaging/README.md "Windows 本地构建"）：
#   C:\matia-toolchains\flutter        Flutter 3.38.5 stable（flutter_windows_3.38.5-stable.zip 解压）
#   C:\matia-toolchains\cargo          CARGO_HOME（rustup 1.92.0：cargo/bin/cargo.exe）
#   C:\matia-toolchains\rustup         RUSTUP_HOME（rust-toolchain.toml 固定 1.92.0）
#   C:\matia-cache\{pub,temp,target-win}  构建缓存：删掉即可释放空间
#   C:\matia-work\matia-editor         仓库（scripts/remote-windows-build.sh 从 Mac tar 同步）
#   D:\matia-toolchains\*.zip|exe      冷归档（原始 Flutter zip / rustup-init；不参与增量构建）
#
# 用法：
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-windows-local.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-windows-local.ps1 `
#       -RepoRoot C:\matia-work\matia-editor -ToolchainsRoot C:\matia-toolchains `
#       -CacheRoot C:\matia-cache -OutDir C:\matia-work\matia-editor\dist -Sha fa186f3
#   ... -SkipFlutterPubGet     跳过 flutter pub get（pubspec 未变时）
# ============================================================================
param(
    [string]$RepoRoot = "C:\matia-work\matia-editor",
    [string]$ToolchainsRoot = "C:\matia-toolchains",
    [string]$CacheRoot = "C:\matia-cache",
    [string]$OutDir = "",
    [string]$Sha = "",
    [string]$Stamp = "",
    [switch]$SkipFlutterPubGet
)

$ErrorActionPreference = "Stop"

function Fail([string]$message) {
    Write-Host "[FAIL] $message" -ForegroundColor Red
    exit 1
}
function Step([string]$title) {
    Write-Host ""
    Write-Host "===== $title =====" -ForegroundColor Cyan
}
function ToBashPath([string]$p) {
    $full = [System.IO.Path]::GetFullPath($p)
    $drive = $full.Substring(0, 1).ToLowerInvariant()
    $rest = $full.Substring(2).Replace("\", "/")
    if ($rest -eq "") { return "/$drive" }
    return "/$drive$rest"
}
function EnsureDir([string]$p) {
    if (-not (Test-Path -LiteralPath $p)) {
        New-Item -ItemType Directory -Path $p -Force | Out-Null
    }
}

if (-not (Test-Path -LiteralPath (Join-Path $RepoRoot "Cargo.toml"))) {
    Fail "RepoRoot 不是 Matia 仓库：$RepoRoot"
}
if (-not (Test-Path -LiteralPath (Join-Path $RepoRoot "scripts\package-windows.sh"))) {
    Fail "缺少 scripts\package-windows.sh：$RepoRoot"
}

$flutterRoot = Join-Path $ToolchainsRoot "flutter"
$flutterBat = Join-Path $flutterRoot "bin\flutter.bat"
$cargoBin = Join-Path $ToolchainsRoot "cargo\bin"
$cargoExe = Join-Path $cargoBin "cargo.exe"
if (-not (Test-Path -LiteralPath $flutterBat)) {
    Fail "未找到 Flutter：$flutterBat（一次性安装步骤见 packaging/README.md）"
}
if (-not (Test-Path -LiteralPath $cargoExe)) {
    Fail "未找到 Rust cargo：$cargoExe（一次性安装步骤见 packaging/README.md）"
}

EnsureDir $CacheRoot
$cacheDriveLetter = $CacheRoot.Substring(0, 1)
$cacheFreeGB = [Math]::Round((Get-PSDrive -Name $cacheDriveLetter).Free / 1GB, 1)
if ($cacheFreeGB -lt 5) {
    Fail ("{0}: 可用空间仅 {1} GB（构建至少需要 ~8GB）；先清 %TEMP% / C:\Windows\SoftwareDistribution\Download，或把 -CacheRoot 指到别的盘" -f $cacheDriveLetter, $cacheFreeGB)
}
if ($cacheFreeGB -lt 12) {
    Write-Host ("[WARN] {0}: 可用 {1} GB；构建缓存/工具链约需 8–10GB，建议清 C:\Windows\SoftwareDistribution\Download 与 %TEMP%" -f $cacheDriveLetter, $cacheFreeGB) -ForegroundColor Yellow
}
$tempDir = Join-Path $CacheRoot "temp"
$pubCache = Join-Path $CacheRoot "pub"
$targetDir = Join-Path $CacheRoot "target-win"
$pythonCache = Join-Path $CacheRoot "python"
EnsureDir $tempDir
EnsureDir $pubCache
EnsureDir $targetDir
EnsureDir $pythonCache
if (-not $OutDir) { $OutDir = Join-Path $RepoRoot "dist" }
EnsureDir $OutDir

# 工具链 / 缓存 / 临时文件统一指到 -CacheRoot 所在盘，避免散落；不删用户数据。
$env:FLUTTER_ROOT = $flutterRoot
$env:PUB_CACHE = $pubCache
$env:RUSTUP_HOME = Join-Path $ToolchainsRoot "rustup"
$env:CARGO_HOME = Join-Path $ToolchainsRoot "cargo"
$env:CARGO_TARGET_DIR = $targetDir
$env:MATIA_PYTHON_CACHE_DIR = ToBashPath $pythonCache
$env:TEMP = $tempDir
$env:TMP = $tempDir
$env:Path = (Join-Path $flutterRoot "bin") + ";" + $cargoBin + ";" + $env:Path

$flutterDir = Join-Path $RepoRoot "flutter"
Step "Flutter pub get"
Push-Location $flutterDir
try {
    if (-not $SkipFlutterPubGet) {
        & $flutterBat pub get
        if ($LASTEXITCODE -ne 0) { Fail "flutter pub get 失败 exit=$LASTEXITCODE" }
    }
    Step "Flutter build windows --release"
    & $flutterBat build windows --release
    if ($LASTEXITCODE -ne 0) { Fail "flutter build windows 失败 exit=$LASTEXITCODE" }
}
finally { Pop-Location }

Step "cargo build --release -p matia-abi"
Push-Location $RepoRoot
try {
    & $cargoExe build --release -p matia-abi
    if ($LASTEXITCODE -ne 0) { Fail "cargo build 失败 exit=$LASTEXITCODE" }
}
finally { Pop-Location }

$abiDll = Join-Path $targetDir "release\matia_abi.dll"
if (-not (Test-Path -LiteralPath $abiDll)) {
    Fail "未找到 ABI DLL：$abiDll"
}

$bashCandidates = @(
    (Join-Path $env:ProgramFiles "Git\bin\bash.exe"),
    (Join-Path ${env:ProgramFiles(x86)} "Git\bin\bash.exe"),
    (Join-Path $env:LOCALAPPDATA "Programs\Git\bin\bash.exe")
)
$bash = $null
foreach ($candidate in $bashCandidates) {
    if ($candidate -and (Test-Path -LiteralPath $candidate)) { $bash = $candidate; break }
}
if (-not $bash) {
    Fail "未找到 Git Bash（scripts\package-windows.sh 需要 bash）；安装 Git for Windows 后重试"
}

$bashRepo = ToBashPath $RepoRoot
$bashAbi = ToBashPath $abiDll
$bashOut = ToBashPath $OutDir
$pkgArgs = @("--abi-dll", "'$bashAbi'", "--out-dir", "'$bashOut'")
if ($Sha) { $pkgArgs += @("--sha", $Sha) }
if ($Stamp) { $pkgArgs += @("--stamp", $Stamp) }
$pkgCmd = "cd '$bashRepo' && bash scripts/package-windows.sh " + ($pkgArgs -join " ")

Step "package-windows.sh（Git Bash）"
& $bash -lc $pkgCmd
if ($LASTEXITCODE -ne 0) { Fail "package-windows.sh 失败 exit=$LASTEXITCODE" }

$zip = Get-ChildItem -LiteralPath $OutDir -Filter "Matia-Windows-*.zip" |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $zip) { Fail "未找到 Windows zip（$OutDir）" }

Write-Host ""
Write-Host "===== 构建完成 =====" -ForegroundColor Green
Write-Host ("zip   : " + $zip.FullName)
Write-Host ("size  : " + [Math]::Round($zip.Length / 1MB, 1) + " MB")
if (Test-Path -LiteralPath ($zip.FullName + ".sha256")) {
    Write-Host ("sha256: " + (Get-Content -LiteralPath ($zip.FullName + ".sha256") -Raw).Trim())
}
exit 0
