#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
#
# 打包 Windows 发行包（H-22）
# ============================================================================
#
# 把运行文件装进一个自包含目录并压成 zip：
#   1. Flutter Windows release 产物（`flutter/build/windows/x64/runner/Release/`：
#      matia.exe / flutter_windows.dll / data/ …）；
#   2. `matia_abi.dll`（Rust cdylib；放到 matia.exe 同目录，Dart FFI 直接按文件名加载）；
#   3. `assets/fonts/*.otf`（思源黑/Sans + 思源宋/Serif，随包分发，OFL 许可见 FONTS.md）；
#   4. 默认样张 `bench/a10-minimal/book.mta` 与五域演示 `bench/beta-demo/`。
#   5. `runtime/python/` 中供内测插件使用的 CPython、标准库与许可证。
#
# 为什么字体/样张要按 `assets/fonts/`、`bench/a10-minimal/` 的**原相对布局**放进包里：
# `flutter/lib/main.dart::findRepoRoot()`（H-13 阅读器入口）从可执行文件所在目录向上找
# `bench/a10-minimal/book.mta` + `assets/fonts/SourceHanSansSC-Regular.otf`，找到的目录即
# 「仓库根」。打包后 exe 在包根，字体与样张按同一相对路径放在包根下，`findRepoRoot()`
# 就能在不改 Dart 壳（H5）的前提下工作；`matia_abi.dll` 也与 exe 同目录。
#
# 用法（在 Git Bash / macOS / Linux 的 bash 下均可；Windows 发行包默认在 Windows 真机本地构建，
# 见 scripts/build-windows-local.ps1 与 packaging/README.md；GitHub Actions 仅作可选备份）：
#   bash scripts/package-windows.sh                 # 默认：Release 目录 + target/{release,debug}/matia_abi.dll
#   bash scripts/package-windows.sh --check-only    # 只体检输入文件，不打包
#   bash scripts/package-windows.sh --no-zip        # 只组装目录，不压 zip
#   bash scripts/package-windows.sh --abi-dll out/windows/matia_abi.dll \
#        --release-dir flutter/build/windows/x64/runner/Release --out-dir dist
#   bash scripts/package-windows.sh --help
#
# 参数（相对路径一律相对仓库根）：
#   --release-dir DIR   Flutter release 产物目录；默认 flutter/build/windows/x64/runner/Release
#   --abi-dll PATH      matia_abi.dll 路径；默认依次找 target/release、target/debug、out/windows
#   --out-dir DIR       输出目录；默认 dist
#   --stamp YYYYMMDD    包名日期段；默认今天（可用环境变量 MATIA_PACKAGE_STAMP 覆盖）
#   --sha SHA           包名 sha 段；默认 `git rev-parse --short HEAD`，无 git 时 nogit
#   --no-zip            只组装目录
#   --check-only        只体检输入（缺就红），不组装不打包
#   -h, --help          帮助
#
# 产物：
#   <out-dir>/Matia-Windows-<stamp>-<sha>/        解压即用的目录（matia.exe 在根）
#   <out-dir>/Matia-Windows-<stamp>-<sha>.zip     同一目录的 zip（供本地发行/回传）
#   <out-dir>/Matia-Windows-<stamp>-<sha>.zip.sha256（本机有 sha256 工具时）
#
# 压缩实现（按可用性自动选，保证 Git Bash 与 PowerShell 宿主都能出 zip）：
#   1) `zip` 命令；2) `powershell.exe` / `pwsh` 的 Compress-Archive；3) `python3`/`python` 的 zipfile。
#   三者都没有 → 明确报错 exit 1（不静默产出半截包）。
#
# 退出码：0 成功；1 体检/组装/打包失败；2 用法错误。
set -euo pipefail

SELF_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="$(cd "$SELF_DIR/.." && pwd -P)"

RELEASE_DIR="$ROOT/flutter/build/windows/x64/runner/Release"
ABI_DLL=""
OUT_DIR="$ROOT/dist"
STAMP="${MATIA_PACKAGE_STAMP:-$(date +%Y%m%d)}"
SHA=""
NO_ZIP=0
CHECK_ONLY=0

FONT_DIR="$ROOT/assets/fonts"
REQUIRED_FONTS=("SourceHanSansSC-Regular.otf" "SourceHanSerifSC-Regular.otf")
SAMPLE_DOC="$ROOT/bench/a10-minimal/book.mta"
DEMO_DIR="$ROOT/bench/beta-demo"
DEMO_FILES=("demo.mta" "anim.json")
DOCS_DIR="$ROOT/docs/beta"

C_HEAD=$'\033[1m'
C_OK=$'\033[32m'
C_BAD=$'\033[31m'
C_OFF=$'\033[0m'
if [ ! -t 1 ]; then
  C_HEAD=''
  C_OK=''
  C_BAD=''
  C_OFF=''
fi

say()  { printf '\n%s== %s ==%s\n' "$C_HEAD" "$1" "$C_OFF"; }
ok()   { printf '  %s✅%s %s\n' "$C_OK" "$C_OFF" "$1"; }
note() { printf '     %s\n' "$1"; }
die()  { printf '  %s❌%s %s\n' "$C_BAD" "$C_OFF" "$1" >&2; exit 1; }

source "$SELF_DIR/package-python-runtime.sh"

usage() {
  awk '/^# 用法（/ { f = 1 } /^set -euo pipefail/ { f = 0 } f' "$0" | sed -e 's/^# \{0,1\}//'
}

abspath() {
  case "$1" in
    /*) printf '%s' "$1" ;;
    [A-Za-z]:[\\/]*) printf '%s' "$1" ;;
    *) printf '%s/%s' "$ROOT" "$1" ;;
  esac
}

parse_args() {
  while [ $# -gt 0 ]; do
    case "$1" in
      --release-dir)
        [ $# -ge 2 ] || { usage >&2; printf '  ❌ --release-dir 缺参数\n' >&2; exit 2; }
        RELEASE_DIR="$(abspath "$2")"; shift 2 ;;
      --abi-dll)
        [ $# -ge 2 ] || { usage >&2; printf '  ❌ --abi-dll 缺参数\n' >&2; exit 2; }
        ABI_DLL="$(abspath "$2")"; shift 2 ;;
      --out-dir)
        [ $# -ge 2 ] || { usage >&2; printf '  ❌ --out-dir 缺参数\n' >&2; exit 2; }
        OUT_DIR="$(abspath "$2")"; shift 2 ;;
      --stamp)
        [ $# -ge 2 ] || { usage >&2; printf '  ❌ --stamp 缺参数\n' >&2; exit 2; }
        STAMP="$2"; shift 2 ;;
      --sha)
        [ $# -ge 2 ] || { usage >&2; printf '  ❌ --sha 缺参数\n' >&2; exit 2; }
        SHA="$2"; shift 2 ;;
      --no-zip) NO_ZIP=1; shift ;;
      --check-only) CHECK_ONLY=1; shift ;;
      -h|--help) usage; exit 0 ;;
      *) usage >&2; printf '  ❌ 未知参数：%s\n' "$1" >&2; exit 2 ;;
    esac
  done
}

# 包名 sha 段：优先 --sha，其次 git 短 sha，无 git 时 nogit（不静默空串）。
resolve_sha() {
  if [ -n "$SHA" ]; then
    return 0
  fi
  if command -v git >/dev/null 2>&1 && git -C "$ROOT" rev-parse --short HEAD >/dev/null 2>&1; then
    SHA="$(git -C "$ROOT" rev-parse --short HEAD)"
  else
    SHA="nogit"
  fi
}

# 找 matia_abi.dll：未显式给路径时依次看 target/release、target/debug、out/windows。
resolve_abi_dll() {
  if [ -n "$ABI_DLL" ]; then
    return 0
  fi
  local c
  for c in \
    "$ROOT/target/release/matia_abi.dll" \
    "$ROOT/target/debug/matia_abi.dll" \
    "$ROOT/out/windows/matia_abi.dll"; do
    if [ -f "$c" ]; then
      ABI_DLL="$c"
      return 0
    fi
  done
}

preflight() {
  say "1/3 体检输入"
  [ -d "$RELEASE_DIR" ] || die "缺 Flutter release 产物目录：${RELEASE_DIR}（先在 Windows 上跑 flutter build windows --release）"
  local exe="$RELEASE_DIR/matia.exe"
  [ -f "$exe" ] || die "缺 ${exe}（flutter build windows --release 的产物）"
  ok "matia.exe：${exe}（$(wc -c <"$exe") B）"
  local flutter_dll="$RELEASE_DIR/flutter_windows.dll"
  if [ -f "$flutter_dll" ]; then
    ok "flutter_windows.dll：$(wc -c <"$flutter_dll") B"
  else
    note "⚠ 未见 ${flutter_dll}（Flutter 版本不同可能内嵌/改名；按 Release 目录原样打包）"
  fi
  [ -d "$RELEASE_DIR/data" ] || die "缺 $RELEASE_DIR/data/（flutter_assets 等运行期资源）"
  ok "data/：存在"

  resolve_abi_dll
  if [ -z "$ABI_DLL" ] || [ ! -f "$ABI_DLL" ]; then
    die "缺 matia_abi.dll（用 --abi-dll 指定，或先 cargo build -p matia-abi --release，或先下载 windows-rust 的 artifact 到 out/windows/）"
  fi
  ok "matia_abi.dll：${ABI_DLL}（$(wc -c <"$ABI_DLL") B）"

  local f
  for f in "${REQUIRED_FONTS[@]}"; do
    [ -f "$FONT_DIR/$f" ] || die "缺字体 ${FONT_DIR}/${f}（git lfs pull；CI 用 checkout with: { lfs: true }）"
    # catch Git LFS 指针（~130 B）与截断文件；真实字体 15–25 MB
    [ "$(wc -c <"$FONT_DIR/$f")" -ge 1048576 ] || die "字体 $f 大小异常（$(wc -c <"$FONT_DIR/$f") B，疑似 Git LFS 指针 / 截断）"
    ok "字体 ${f}：$(wc -c <"$FONT_DIR/$f") B"
  done
  [ -f "$SAMPLE_DOC" ] || die "缺示例文档 $SAMPLE_DOC"
  ok "示例文档 bench/a10-minimal/book.mta：$(wc -c <"$SAMPLE_DOC") B"

  for f in "${DEMO_FILES[@]}"; do
    [ -f "$DEMO_DIR/$f" ] || die "缺内测演示：bench/beta-demo/$f"
  done
  ok "内测演示 bench/beta-demo/demo.mta + anim.json"
  python_runtime_input x86_64-pc-windows-msvc

  local d
  for d in "先读我.md" "版本说明.md" "知情同意-v1.md"; do
    [ -f "$DOCS_DIR/$d" ] || die "缺外测物料 docs/beta/${d}（H-23）"
    ok "外测物料 docs/beta/${d}：$(wc -c <"$DOCS_DIR/$d") B"
  done
}

stage() {
  local name="$1"
  local stage="$OUT_DIR/$name"
  say "2/3 组装目录 $name"
  # 防手滑：OUT_DIR 不能是空 / 根，stage 名必须非空
  [ -n "$OUT_DIR" ] && [ "$OUT_DIR" != "/" ] || die "拒绝清空 OUT_DIR='$OUT_DIR'"
  [ -n "$name" ] || die "包名为空"
  mkdir -p "$OUT_DIR"
  rm -rf "$stage" "$OUT_DIR/$name.zip" "$OUT_DIR/$name.zip.sha256"
  mkdir -p "$stage"

  # 1) Flutter release 产物原样进包根（matia.exe / flutter_windows.dll / data/ ...）
  cp -R "$RELEASE_DIR"/. "$stage"/
  ok "Flutter 产物 → 包根（matia.exe / flutter_windows.dll / data/ …）"

  # 2) matia_abi.dll 放 matia.exe 同目录（Windows DLL 搜索 + Dart FFI 按文件名加载都认）
  cp -p "$ABI_DLL" "$stage/matia_abi.dll"
  ok "matia_abi.dll → 包根（与 matia.exe 同目录）"

  # 3) 字体：保留 assets/fonts/ 相对布局（main.dart::findRepoRoot 按这个路径找）
  mkdir -p "$stage/assets/fonts"
  local f copied=0
  for f in "$FONT_DIR"/*.otf; do
    [ -e "$f" ] || continue
    cp -p "$f" "$stage/assets/fonts/"
    copied=$((copied + 1))
  done
  [ "$copied" -ge 1 ] || die "$FONT_DIR 下没有 .otf 字体"
  for f in FONTS.md SHA256SUMS; do
    [ -f "$FONT_DIR/$f" ] && cp -p "$FONT_DIR/$f" "$stage/assets/fonts/"
  done
  ok "assets/fonts/：$copied 个 .otf + FONTS.md（OFL 许可）+ SHA256SUMS"

  # 4) 示例文档：保留默认样张与五域演示的原相对路径。
  mkdir -p "$stage/bench/a10-minimal" "$stage/bench/beta-demo"
  cp -p "$SAMPLE_DOC" "$stage/bench/a10-minimal/book.mta"
  for f in "${DEMO_FILES[@]}"; do
    cp -p "$DEMO_DIR/$f" "$stage/bench/beta-demo/"
  done
  ok "默认样张和五域演示 → bench/"
  install_python_runtime "$stage/runtime" python.exe LICENSE.txt

  # 5) 包内说明（给 Windows 测试者：怎么启动、DLL/字体在哪、怎么排障）
  {
    printf 'Matia Windows 包\n'
    printf '================\n\n'
    printf '版本段：%s / %s\n' "$STAMP" "$SHA"
    printf '\n启动：双击包根的 matia.exe（默认打开 bench/a10-minimal/book.mta 第一页）。\n'
    printf '打开五域演示：在应用内打开 bench/beta-demo/demo.mta，或从包根运行 matia.exe --document=bench/beta-demo/demo.mta。\n'
    printf 'matia_abi.dll 与 matia.exe 同目录；字体在 assets/fonts/。\n'
    printf 'CPython：%s（sha256 %s），位于 runtime/python/。\n' "$PYTHON_ASSET" "$PYTHON_SHA256"
    printf '\n排障：\n'
    printf '  - 若提示找不到 ABI 动态库：确认 matia_abi.dll 与 matia.exe 同目录，\n'
    printf '    或设环境变量 MATIA_ABI_DYLIB=<matia_abi.dll 绝对路径>。\n'
    printf '  - 若提示找不到仓库根：确认 assets/fonts/ 与 bench/a10-minimal/ 在 exe 同目录下。\n'
    printf '  - 未签名/未公证：首次运行可能被 SmartScreen 拦，选「更多信息 → 仍要运行」。\n'
  } >"$stage/PACKAGE-INFO.txt"
  ok "PACKAGE-INFO.txt（启动说明 + 排障）"

  # 6) 外测物料（H-23）：先读我 / 版本说明 / 知情同意随包分发（已知问题存在才放）
  local d
  for d in "先读我.md" "版本说明.md" "知情同意-v1.md"; do
    [ -f "$DOCS_DIR/$d" ] || die "缺外测物料 docs/beta/$d"
    cp -p "$DOCS_DIR/$d" "$stage/$d"
  done
  if [ -f "$DOCS_DIR/已知问题.md" ]; then
    cp -p "$DOCS_DIR/已知问题.md" "$stage/已知问题.md"
  fi
  ok "外测物料 → 包根（先读我.md / 版本说明.md / 知情同意-v1.md）"
}

zip_package() {
  local name="$1"
  local zip_path="$OUT_DIR/$name.zip"
  say "3/3 压缩 $name.zip"

  if command -v zip >/dev/null 2>&1; then
    ( cd "$OUT_DIR" && zip -rq "$name.zip" "$name" )
    ok "zip 命令完成"
  elif command -v powershell.exe >/dev/null 2>&1 || command -v pwsh >/dev/null 2>&1; then
    local ps
    if command -v powershell.exe >/dev/null 2>&1; then ps="powershell.exe"; else ps="pwsh"; fi
    ( cd "$OUT_DIR" && "$ps" -NoProfile -NonInteractive -Command \
        "Compress-Archive -Force -LiteralPath '$name' -DestinationPath '$name.zip'" )
    ok "PowerShell Compress-Archive 完成（${ps}）"
  elif command -v python3 >/dev/null 2>&1 || command -v python >/dev/null 2>&1; then
    local py
    if command -v python3 >/dev/null 2>&1; then py="python3"; else py="python"; fi
    ( cd "$OUT_DIR" && "$py" - "$name" "$name.zip" <<'PY'
import os
import sys
import zipfile

root, out = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for base, _dirs, files in os.walk(root):
        for f in files:
            p = os.path.join(base, f)
            z.write(p, p)
PY
    )
    ok "python zipfile 完成（${py}）"
  else
    die "没有可用的压缩工具：zip / powershell.exe / pwsh / python3 都没有（不静默产出半截包）"
  fi

  [ -s "$zip_path" ] || die "压缩结束但产物不存在/为空：$zip_path"
  ok "zip：${zip_path}（$(wc -c <"$zip_path") B）"

  if command -v sha256sum >/dev/null 2>&1; then
    ( cd "$OUT_DIR" && sha256sum "$name.zip" >"$name.zip.sha256" )
    ok "sha256：$zip_path.sha256"
  elif command -v shasum >/dev/null 2>&1; then
    ( cd "$OUT_DIR" && shasum -a 256 "$name.zip" >"$name.zip.sha256" )
    ok "sha256：$zip_path.sha256"
  else
    note "⚠ 无 sha256sum/shasum，跳过 .sha256（zip 本体已生成）"
  fi
}

main() {
  parse_args "$@"
  resolve_sha
  local name="Matia-Windows-${STAMP}-${SHA}"
  preflight

  if [ "$CHECK_ONLY" -eq 1 ]; then
    say "结果"
    ok "check-only 通过：输入齐备，未组装/未打包（输出目录将用 ${OUT_DIR}，包名 ${name}）"
    return 0
  fi

  fetch_python_archive
  stage "$name"
  if [ "$NO_ZIP" -eq 1 ]; then
    say "完成（--no-zip）"
    ok "目录：$OUT_DIR/$name"
  else
    zip_package "$name"
    say "完成"
    ok "目录：$OUT_DIR/$name"
    ok "zip ：$OUT_DIR/$name.zip（上传 CI artifact 用这个）"
  fi
}

main "$@"
