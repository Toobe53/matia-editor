# 打包物料（打包脚本读取的模板 / 说明）

> 2026-12-17 / H-11（MIG-3-a）。**beta 包未签名、未公证、不进商店**。

## macOS：`make app` → `dist/Matia.app`

- 组装脚本：[scripts/package-macos.sh](../scripts/package-macos.sh)（`make app` 只是它的别名）。
- 授权文件：[packaging/macos/Matia.entitlements](macos/Matia.entitlements)（`app-sandbox=false`、
  `disable-library-validation`、`allow-jit`），由 `codesign --force --deep --sign - --entitlements …` 写进包。
- 输入：Flutter macOS Release 产物（`flutter/build/macos/Build/Products/Release/matia.app`）+
  `cargo build --release -p matia-abi` 的 `libmatia_abi.dylib` + `assets/fonts/` + `bench/a10-minimal/`。
- 产物布局：

| 路径 | 内容 |
|---|---|
| `dist/Matia.app/Contents/MacOS/matia` | bash 启动器（`CFBundleExecutable`）：切 cwd 到 `Contents/Resources`、导出 `MATIA_ABI_DYLIB`、`exec matia-bin`；支持 `--smoke-test` |
| `dist/Matia.app/Contents/MacOS/matia-bin` | Flutter 真二进制（启动器改名后的原名 `matia`） |
| `dist/Matia.app/Contents/Resources/libmatia_abi.dylib` | Rust ABI v3 cdylib（Dart FFI 加载） |
| `dist/Matia.app/Contents/Resources/runtime/python/` | 锁定发行件中的 CPython 3.14.11、标准库及许可证（Tier A 插件；不依赖宿主 Python） |
| `dist/Matia.app/Contents/Resources/assets/fonts/` | 思源黑/宋 + `FONTS.md` |
| `dist/Matia.app/Contents/Resources/bench/a10-minimal/book.mta` | 启动默认样张（原相对布局，`findRepoRoot()` 即可命中） |
| `dist/Matia.app/Contents/Resources/Matia-Bundle.txt` | 版本/提交/时间/签名口径元数据 |
| `dist/Matia.app/Contents/Info.plist` | `CFBundleIdentifier=com.matia.editor`、`CFBundleName/DisplayName=Matia` |

- macOS 的 CPython 发行源为 python-build-standalone `20261211`（3.14.11 install-only stripped）。macOS 包按打包机架构生成（Apple Silicon 或 Intel），启动器以同一架构启动 Flutter；`--smoke-test` 以包内 `python3 -I -B` 加载 ABI。归档下载到 `out/cache/python/` 后按目标架构核对 SHA-256，许可证随运行时保留。可用 `MATIA_PYTHON_CACHE_DIR` 指定预置归档的目录。
- 冒烟（脚本每次组装后自动跑）：
  `dist/Matia.app/Contents/MacOS/matia --smoke-test` 检查样张/字体/dylib 存在，
  用 `ctypes` 加载 `libmatia_abi.dylib` 调 `matia_version` / `matia_abi_version`，输出 `SMOKE PASS`。
- 启动记录：`open -n dist/Matia.app`（首次打开未签名包需 Finder 右键 → 打开，或
  `xattr -dr com.apple.quarantine dist/Matia.app`）。
- **不做**：Developer ID、公证、商店、`.mta` 双击文件关联（需 Apple Event 入口，不在 H-11）。

## 三态导出（H-11）

同一份 `.mta` 一次排版导出三份产物：

```bash
target/debug/matia-cli build bench/a10-minimal/book.mta -o out/beta \
  --format pdf,player,interactions --font assets/fonts/SourceHanSerifSC-Regular.otf
```

- `*.pdf`：文稿（内核 PDF 投影，原有契约不变）。
- `*.player.html`：演示播放页——复用内核 HTML 投影（逐字符保留 `<body>` 内容）+ 内联单页切换外壳
  （←/→/空格/Home/End、点击左右半屏、`#page=N`，完全离线无外链）。
- `*.interactions.json`：交互定义最小 schema（`matia.interactions/1`，`interactions: []`；
  H-7 anim 域落地后往数组里填条目，不改外层结构）。

## Windows

发行构建默认走 **Windows 真机本地构建**（H-23，2026-12-17 起不再依赖 GitHub Actions；
私有仓 Actions 因账务失败时仍能出包）。打包本体仍是 `scripts/package-windows.sh`（H-22）：
产出 `dist/Matia-Windows-<stamp>-<sha>/` 与 `.zip`。
包根 `runtime/python/` 使用 Python Software Foundation 的 CPython 3.14.11 x64 嵌入版。随包保留 `python314.zip` 中的预编译标准库和 `LICENSE.txt`，缩短 Tier A 插件的标准库导入时间。200 ms 钩子预算包含解释器启动。Mac 发起的 `remote-windows-build.sh` 会验证归档并按需传到 Windows 的 `C:\matia-cache\python`，打包前再核对 SHA-256。
打开 `matia.exe` 后可从应用内选择包中的 `bench/beta-demo/demo.mta`，同目录的 `anim.json` 是对应时间轴。

### 一键命令

- Mac/Linux 端（推荐）：`bash scripts/remote-windows-build.sh`（`make app-win` 是别名）。
  先 `tar` 同步仓库到 Windows `C:\matia-work\matia-editor`，经 SSH 在真机跑
  `scripts/build-windows-local.ps1`，再把 zip 回传到本机 `dist/`。
  默认主机 `matia-win`，可用 `--host/--sha/--stamp/--no-sync` 覆盖。
- Windows 真机端（PowerShell 5.1+）：
  `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-windows-local.ps1`。
  参数：`-RepoRoot C:\matia-work\matia-editor -ToolchainsRoot C:\matia-toolchains
  -CacheRoot C:\matia-cache -OutDir <dir> -Sha <sha> -Stamp YYYYMMDD`。

### 省空间布局（SSD 做活跃区，USB 机械盘做冷归档）

Mac 本地构建：`make app`（`scripts/package-macos.sh`，Rust/Flutter 产物 + `dist/Matia.app`）。
Windows 机 **C 盘是 NVMe SSD**（约 35GB 可用）；**D 盘是 USB 外置机械盘**（400GB+）。
实测 7z 解压 Flutter 到 D 盘只到 ~1.4 文件/秒（21,398 个小文件），换到 C 盘后明显快得多，
所以采用「C 盘放活跃工具链+缓存、D 盘放安装包冷归档」的折中：

- 工具链：`C:\matia-toolchains\flutter`（Flutter 3.38.5 stable，`flutter_windows_3.38.5-stable.zip`
  sha256 `58e5042339a1a5363c741cac0c949a82145fa85681a4eb26ff08bc26b4051cea`）、
  `C:\matia-toolchains\cargo`（`CARGO_HOME`）、`C:\matia-toolchains\rustup`（`RUSTUP_HOME`，1.92.0）。
- 缓存/工程/产物：`C:\matia-cache\{pub,temp,target-win}`、`C:\matia-work\matia-editor`、
  `C:\matia-work\matia-editor\dist`；脚本把 `PUB_CACHE`/`CARGO_TARGET_DIR`/`TEMP`/`TMP` 统一指到缓存盘，
  并在构建前检查可用空间（<5GB 直接 `[FAIL]`，<12GB 警告）。删 `C:\matia-cache` 即可回收空间
  （只影响编译缓存，不影响工具链）。冷归档（原始 Flutter zip / rustup-init.exe）留在
  `D:\matia-toolchains\`，不参与增量构建。
- 2026-12-17 清理 C 盘安全缓存：`%LOCALAPPDATA%\Temp` 169.6MB +
  `C:\Windows\SoftwareDistribution\Download` 804.5MB（共回收约 1.0GB，未触碰用户数据）。
- **清理 Windows 空间时禁止删除**：打印机驱动（如 Brother）、FlClash、Apple Music（用户硬约束）。
  可安全清：`%LOCALAPPDATA%\Temp`、`C:\Windows\Temp`、`C:\Windows\SoftwareDistribution\Download`。

### 一次性前置

1. Windows 装 **Visual Studio 2022 Build Tools**（C++ 桌面开发：MSVC + Windows SDK + CMake；
   2026-12-17 实测该 12500H 机已有，无需重装）。
2. Windows 有 Git for Windows（Git Bash：`C:\Program Files\Git\bin\bash.exe`；包装脚本需要）。
3. 解压 Flutter zip 到 `C:\matia-toolchains`（解出 `flutter\bin\flutter.bat`），并装 Rust：

   ```powershell
   $root = "C:\matia-toolchains"
   # 安装包在 D:\matia-toolchains\；解压到 C 盘 SSD
   & "C:\Program Files\7-Zip\7z.exe" x "D:\matia-toolchains\flutter_windows_3.38.5-stable.zip" "-o$root" -y
   $env:RUSTUP_HOME = "$root\rustup"; $env:CARGO_HOME = "$root\cargo"
   & "D:\matia-toolchains\rustup-init.exe" -y --default-toolchain 1.92.0 --profile minimal --no-modify-path
   # rust-toolchain.toml 要求 rustfmt/clippy，minimal 不包含：
   $env:HTTPS_PROXY="http://127.0.0.1:7890"   # 若 TLS 报错再开（本机 FlClash）
   & "C:\matia-toolchains\cargo\bin\rustup.exe" component add rustfmt clippy
   ```

4. Mac 端 `~/.ssh/config` 配 `Host matia-win`（密钥登录，密码不进仓库）：

   ```
   Host matia-win
       HostName 192.168.1.3
       User zbq
       IdentityFile ~/.ssh/matia_win_ed25519
       IdentitiesOnly yes
   ```

5. 仓库同步不拷 `.git`/`target`/`flutter/build`/`.dart_tool`/`dist`/`.autopilot`，
   但保留未跟踪的 `docs/beta/` 与真实 `assets/fonts/*.otf`（打包必需）。

### 产物与验证

- 产物：`dist/Matia-Windows-<stamp>-<sha>.zip` + `.zip.sha256`（回传后在 Mac `dist/`）。
- 冒烟由 `package-windows.sh`/真机 5 步完成；记录写 `.autopilot/windows-smoke.md`。
- 2026-12-17 10:44 实测：`Matia-Windows-20261217-5871f70.zip`（44,476,731 B，sha256 `568264d2e60becd64fe84713ac13e02b1be82f00750ef60928dbaf474d101968`）；SSH 解压后启动 `matia.exe --document=bench\a10-minimal\book.mta` 存活 8s 且加载 `flutter_windows.dll`（SSH 非交互桌面，GUI 5 步/导出 PDF 留待交互桌面或 RDP 复验）。
- 失败排查：先看 `powershell` 输出里的 `[FAIL]`；Flutter 首次构建会向
  `C:\matia-toolchains\flutter` 拉 Windows 引擎产物（需网络/代理）；`flutter pub get` 需访问 pub.dev。

`.github/workflows/windows.yml` 仅保留为手动 `workflow_dispatch` 备用，不再是发版阻塞项。
