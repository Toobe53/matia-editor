#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
#
# 打包 macOS unsigned .app（H-11 / MIG-3-a：Flutter 壳 + Rust ABI + 字体/样张 + 启动器）
# ============================================================================
#
# 产物（默认 dist/Matia.app）：
#   Contents/MacOS/matia                       bash 启动器（+x；切 cwd 到 Resources、设 MATIA_ABI_DYLIB、exec matia-bin）
#   Contents/MacOS/matia-bin                   Flutter Release 真二进制（原 Contents/MacOS/matia）
#   Contents/Frameworks/                       FlutterMacOS.framework / App.framework（Flutter 原样）
#   Contents/Resources/libmatia_abi.dylib      Rust ABI cdylib（dart:ffi 实际加载）
#   Contents/Resources/runtime/python/       CPython、标准库与许可证（内测插件使用）
#   Contents/Resources/assets/fonts/*.otf      思源黑/Sans + 思源宋/Serif（OFL，含 FONTS.md）
#   Contents/Resources/bench/{a10-minimal,beta-demo}/ 默认样张与内测演示
#   Contents/Resources/Matia-Bundle.txt        版本/提交/构建时间/签名口径元数据
#   Contents/Info.plist                        CFBundleIdentifier=com.matia.editor、CFBundleName/DisplayName=Matia
#
# 为什么需要启动器（不改 Dart/Rust 源码）：
#   - `flutter/lib/main.dart::findRepoRoot()` 从 `Directory.current` 与可执行文件祖先里找
#     `bench/a10-minimal/book.mta` + `assets/fonts/SourceHanSansSC-Regular.otf`。Finder 双击时
#     cwd 是 `/`、可执行文件在 `Matia.app/Contents/MacOS`，两者都找不到样张/字体。
#     启动器把 cwd 切到 `Contents/Resources`（字体与样张按原相对布局放在那里）即可命中。
#   - `flutter/lib/ffi/native.dart::resolveMatiaDylibPath()` 先看环境变量 `MATIA_ABI_DYLIB`，
#     启动器把它指到 `Contents/Resources/libmatia_abi.dylib`。
#
# 签名口径（与 H-11 卡面一致）：只做 ad-hoc `codesign --force --deep --sign -`（含
# `packaging/macos/Matia.entitlements`），**不做** Developer ID / 公证 / 商店。首次打开
# 未签名包需 Finder 右键 → 打开（或 `xattr -dr com.apple.quarantine dist/Matia.app`）。
#
# 用法：
#   bash scripts/package-macos.sh                # Flutter release + abi release → 组装 dist/Matia.app → 签名 → 冒烟
#   bash scripts/package-macos.sh --skip-build   # 复用已有 Flutter/abi 产物，只组装/签名/冒烟
#   bash scripts/package-macos.sh --abi PATH     # 指定 libmatia_abi.dylib（不 cargo build）
#   bash scripts/package-macos.sh --debug        # 用 Flutter Debug 产物 + debug abi（不推荐分发）
#   bash scripts/package-macos.sh --check-only   # 只体检输入，不构建不写出
#   bash scripts/package-macos.sh --no-smoke     # 组装后不跑启动器 --smoke-test
#   bash scripts/package-macos.sh --out-dir DIR  # 输出目录（默认 dist；相对路径相对仓库根）
#   bash scripts/package-macos.sh --help
#
# 退出码：0 成功；1 体检/构建/组装/签名/冒烟失败；2 用法错误。
set -euo pipefail

SELF_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="$(cd "$SELF_DIR/.." && pwd -P)"

APP_NAME="Matia"
BUNDLE_ID="com.matia.editor"
OUT_DIR="$ROOT/dist"
PROFILE="release"
SKIP_BUILD=0
CHECK_ONLY=0
RUN_SMOKE=1
ABI_DYLIB=""

FONT_DIR="$ROOT/assets/fonts"
REQUIRED_FONTS=("SourceHanSansSC-Regular.otf" "SourceHanSerifSC-Regular.otf" "FONTS.md")
SAMPLE_DIR="$ROOT/bench/a10-minimal"
DEMO_DIR="$ROOT/bench/beta-demo"
ENTITLEMENTS="$ROOT/packaging/macos/Matia.entitlements"
PUBSPEC="$ROOT/flutter/pubspec.yaml"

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
  awk '/^# 用法：/ { f = 1 } /^set -euo pipefail/ { f = 0 } f' "$0" | sed -e 's/^# \{0,1\}//'
}

abspath() {
  case "$1" in
    /*) printf '%s' "$1" ;;
    *) printf '%s/%s' "$ROOT" "$1" ;;
  esac
}

while [ $# -gt 0 ]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1; shift ;;
    --abi)
      [ $# -ge 2 ] || { echo "--abi 需要路径参数" >&2; exit 2; }
      ABI_DYLIB="$(abspath "$2")"; shift 2 ;;
    --debug) PROFILE=debug; shift ;;
    --check-only) CHECK_ONLY=1; shift ;;
    --no-smoke) RUN_SMOKE=0; shift ;;
    --out-dir)
      [ $# -ge 2 ] || { echo "--out-dir 需要目录参数" >&2; exit 2; }
      OUT_DIR="$(abspath "$2")"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "未知参数：$1（--help 看用法）" >&2; exit 2 ;;
  esac
done

APP="$OUT_DIR/$APP_NAME.app"
case "$APP" in
  */Matia.app) ;;
  *) echo "内部错误：产物路径异常：$APP" >&2; exit 1 ;;
esac

if [ "$PROFILE" = "release" ]; then
  FLUTTER_APP="$ROOT/flutter/build/macos/Build/Products/Release/matia.app"
  DEFAULT_ABI="$ROOT/target/release/libmatia_abi.dylib"
else
  FLUTTER_APP="$ROOT/flutter/build/macos/Build/Products/Debug/matia.app"
  DEFAULT_ABI="$ROOT/target/debug/libmatia_abi.dylib"
fi

# ---------------------------------------------------------------- 体检（输入）
say "体检输入"
if [ "$(uname -s)" != "Darwin" ]; then
  die "本脚本只面向 macOS（当前 $(uname -s)）；Windows 用 scripts/package-windows.sh"
fi
command -v plutil >/dev/null 2>&1 || die "缺 plutil（macOS 自带）"
command -v codesign >/dev/null 2>&1 || die "缺 codesign（macOS 自带）"
command -v ditto >/dev/null 2>&1 || die "缺 ditto（macOS 自带）"
[ -f "$PUBSPEC" ] || die "缺 $PUBSPEC"
for f in "${REQUIRED_FONTS[@]}"; do
  [ -f "$FONT_DIR/$f" ] || die "缺字体/许可文件：assets/fonts/$f"
done
ok "字体：${REQUIRED_FONTS[*]}"
[ -f "$SAMPLE_DIR/book.mta" ] || die "缺默认样张：bench/a10-minimal/book.mta"
ok "默认样张：bench/a10-minimal/book.mta"
[ -f "$DEMO_DIR/demo.mta" ] || die "缺内测演示：bench/beta-demo/demo.mta"
[ -f "$DEMO_DIR/anim.json" ] || die "缺动画时间轴：bench/beta-demo/anim.json"
ok "内测演示：bench/beta-demo/demo.mta + anim.json"
[ -f "$ENTITLEMENTS" ] || die "缺授权文件：packaging/macos/Matia.entitlements"
ok "授权文件：packaging/macos/Matia.entitlements"

NATIVE_ARCH="$(uname -m)"
case "$NATIVE_ARCH" in
  arm64) PYTHON_TARGET=aarch64-apple-darwin ;;
  x86_64) PYTHON_TARGET=x86_64-apple-darwin ;;
  *) die "不支持的 macOS 构建架构：$NATIVE_ARCH" ;;
esac
python_runtime_input "$PYTHON_TARGET"

if [ "$SKIP_BUILD" -eq 0 ] && [ -z "$ABI_DYLIB" ]; then
  command -v cargo >/dev/null 2>&1 || die "缺 cargo（构建 matia-abi 需要）"
  if [ "$PROFILE" = "release" ]; then
    command -v flutter >/dev/null 2>&1 || die "缺 flutter（PATH 里没有；或加 --skip-build 复用既有产物）"
  else
    command -v flutter >/dev/null 2>&1 || die "缺 flutter（PATH 里没有；或加 --skip-build 复用既有产物）"
  fi
  ok "工具链：cargo + flutter"
fi

if [ -n "$ABI_DYLIB" ]; then
  [ -f "$ABI_DYLIB" ] || die "--abi 指定的 dylib 不存在：$ABI_DYLIB"
  ok "dylib（--abi）：$ABI_DYLIB"
elif [ "$SKIP_BUILD" -eq 1 ]; then
  [ -f "$DEFAULT_ABI" ] || die "--skip-build 复用的 dylib 不存在：${DEFAULT_ABI}（去掉 --skip-build 或给 --abi）"
  ABI_DYLIB="$DEFAULT_ABI"
  ok "dylib（复用）：$ABI_DYLIB"
fi

if [ "$SKIP_BUILD" -eq 1 ]; then
  [ -d "$FLUTTER_APP" ] || die "--skip-build 复用的 Flutter 产物不存在：$FLUTTER_APP"
  ok "Flutter 产物（复用）：$FLUTTER_APP"
fi

if [ "$CHECK_ONLY" -eq 1 ]; then
  say "体检通过（--check-only：未构建、未写出）"
  exit 0
fi

# ---------------------------------------------------------------- 构建输入
say "构建输入（${PROFILE}）"
fetch_python_archive
if [ "$SKIP_BUILD" -eq 1 ]; then
  note "跳过构建（--skip-build）"
else
  if [ -n "$ABI_DYLIB" ]; then
    note "跳过 cargo build（已给 --abi）"
  else
    if [ "$PROFILE" = "release" ]; then
      note "cargo build --release -p matia-abi"
      (cd "$ROOT" && cargo build --release -p matia-abi)
    else
      note "cargo build -p matia-abi"
      (cd "$ROOT" && cargo build -p matia-abi)
    fi
    [ -f "$DEFAULT_ABI" ] || die "abi 构建后仍未找到 $DEFAULT_ABI"
    ABI_DYLIB="$DEFAULT_ABI"
    ok "dylib：$ABI_DYLIB"
  fi
  note "flutter build macos --$PROFILE"
  (cd "$ROOT/flutter" && FLUTTER_SWIFT_PACKAGE_MANAGER=true flutter build macos --"$PROFILE") || die "flutter build macos --$PROFILE 失败"
  [ -d "$FLUTTER_APP" ] || die "flutter 构建后仍未找到 $FLUTTER_APP"
  ok "Flutter 产物：$FLUTTER_APP"
fi

# Rust 默认构建本机架构。组装时核对 Flutter 与该 ABI 能在同一进程工作。
ABI_ARCH="$(lipo -archs "$ABI_DYLIB")"
lipo "$ABI_DYLIB" -verify_arch "$NATIVE_ARCH" || die "ABI 缺少 ${NATIVE_ARCH}，当前为：$ABI_ARCH"

# ---------------------------------------------------------------- 组装 dist/Matia.app
say "组装 $APP"
mkdir -p "$OUT_DIR"
rm -rf "$APP"
ditto "$FLUTTER_APP" "$APP"

PLIST="$APP/Contents/Info.plist"
MACOS_DIR="$APP/Contents/MacOS"
RESOURCES="$APP/Contents/Resources"
[ -f "$PLIST" ] || die "Flutter 产物缺 Info.plist：$PLIST"

EXE_NAME="$(plutil -extract CFBundleExecutable raw "$PLIST" 2>/dev/null || true)"
[ -n "$EXE_NAME" ] || EXE_NAME="matia"
[ -x "$MACOS_DIR/$EXE_NAME" ] || die "Flutter 产物缺可执行文件：$MACOS_DIR/$EXE_NAME"
lipo "$MACOS_DIR/$EXE_NAME" -verify_arch "$NATIVE_ARCH" || die "Flutter 产物缺少 $NATIVE_ARCH"
mv "$MACOS_DIR/$EXE_NAME" "$MACOS_DIR/matia-bin"
chmod +x "$MACOS_DIR/matia-bin"
ok "真二进制改名：$MACOS_DIR/$EXE_NAME → $MACOS_DIR/matia-bin"

# 启动器（架构占位符在生成时替换）。
cat > "$MACOS_DIR/$EXE_NAME" <<'LAUNCHER'
#!/bin/bash
# Matia.app 启动器（H-11；由 scripts/package-macos.sh 生成）。
#
# 1. 把 cwd 切到 Contents/Resources：flutter/lib/main.dart::findRepoRoot() 在那里
#    能找到按原相对布局放置的 bench/a10-minimal/book.mta 与 assets/fonts/；
# 2. 导出 MATIA_ABI_DYLIB：flutter/lib/ffi/native.dart 优先加载该路径的 cdylib；
# 3. exec 对应打包架构的 matia-bin（不在本脚本里常驻）。
# 4. `--smoke-test`：自检包内文件 + 用包内 python3 ctypes 加载 dylib 调 matia_version /
#    matia_abi_version（不启动 GUI），全部通过输出 SMOKE PASS。
set -euo pipefail
DIR="$(cd "$(/usr/bin/dirname "$0")" && pwd -P)"
CONTENTS="$(cd "$DIR/.." && pwd -P)"
RESOURCES="$CONTENTS/Resources"
BIN="$DIR/matia-bin"
PYTHON="$RESOURCES/runtime/python/bin/python3"

smoke_test() {
  local fail=0
  check() {
    if [ -e "$1" ]; then
      printf '  ok   %s\n' "$2"
    else
      printf '  MISS %s（%s）\n' "$2" "$1"
      fail=1
    fi
  }
  check "$BIN" "主程序 matia-bin（+x：$([ -x "$BIN" ] && echo yes || echo no)）"
  check "$RESOURCES/bench/a10-minimal/book.mta" "默认样张 book.mta"
  check "$RESOURCES/bench/beta-demo/demo.mta" "内测演示 demo.mta"
  check "$RESOURCES/bench/beta-demo/anim.json" "动画时间轴 anim.json"
  check "$RESOURCES/assets/fonts/SourceHanSansSC-Regular.otf" "字体 SourceHanSansSC-Regular.otf"
  check "$RESOURCES/assets/fonts/SourceHanSerifSC-Regular.otf" "字体 SourceHanSerifSC-Regular.otf"
  check "$RESOURCES/libmatia_abi.dylib" "libmatia_abi.dylib"
  check "$CONTENTS/Info.plist" "Info.plist"
  check "$PYTHON" "包内 CPython"
  check "$RESOURCES/runtime/python/lib/python3.14/LICENSE.txt" "CPython 许可证"
  if [ ! -x "$BIN" ]; then
    printf '  MISS 主程序不可执行\n'
    fail=1
  fi
  if [ "$fail" -ne 0 ]; then
    echo "SMOKE FAIL（包内文件不完整）"
    return 1
  fi
  "$PYTHON" -I -B - "$RESOURCES/libmatia_abi.dylib" <<'PY' || return 1
import ctypes
import sys

print(f"  ok   CPython {sys.version.split()[0]} ({sys.executable})")
lib = ctypes.CDLL(sys.argv[1])
lib.matia_version.restype = ctypes.c_char_p
version = lib.matia_version().decode()
lib.matia_abi_version.argtypes = [
    ctypes.POINTER(ctypes.c_uint32),
    ctypes.POINTER(ctypes.c_uint32),
]
lib.matia_abi_version.restype = ctypes.c_uint64
major = ctypes.c_uint32()
minor = ctypes.c_uint32()
lib.matia_abi_version(ctypes.byref(major), ctypes.byref(minor))
print(f"  ok   dylib matia_version={version} abi={major.value}.{minor.value}")
PY
  printf '  ok   启动器：%s\n' "$0"
  printf '  ok   运行期 cwd：%s\n' "$RESOURCES"
  echo "SMOKE PASS Matia.app"
}

if [ "${1:-}" = "--smoke-test" ]; then
  smoke_test
  exit $?
fi

export MATIA_ABI_DYLIB="${MATIA_ABI_DYLIB:-$RESOURCES/libmatia_abi.dylib}"
cd "$RESOURCES"
exec /usr/bin/arch -@ARCH@ "$BIN" "$@"
LAUNCHER
# 把打包架构写入启动器。
python3 - "$MACOS_DIR/$EXE_NAME" "$NATIVE_ARCH" <<'PY'
import sys

path, arch = sys.argv[1:]
with open(path, encoding="utf-8") as fh:
    text = fh.read()
text = text.replace("@ARCH@", arch)
with open(path, "w", encoding="utf-8") as fh:
    fh.write(text)
PY
chmod +x "$MACOS_DIR/$EXE_NAME"
ok "启动器：$MACOS_DIR/${EXE_NAME}（exec matia-bin）"

mkdir -p "$RESOURCES/assets/fonts" "$RESOURCES/bench/a10-minimal" "$RESOURCES/bench/beta-demo"
cp "$FONT_DIR/SourceHanSansSC-Regular.otf" "$FONT_DIR/SourceHanSerifSC-Regular.otf" "$FONT_DIR/FONTS.md" "$RESOURCES/assets/fonts/"
if [ -f "$FONT_DIR/SHA256SUMS" ]; then
  cp "$FONT_DIR/SHA256SUMS" "$RESOURCES/assets/fonts/"
fi
cp -R "$SAMPLE_DIR/." "$RESOURCES/bench/a10-minimal/"
cp "$DEMO_DIR/demo.mta" "$DEMO_DIR/anim.json" "$RESOURCES/bench/beta-demo/"
cp "$ABI_DYLIB" "$RESOURCES/libmatia_abi.dylib"
chmod 755 "$RESOURCES/libmatia_abi.dylib"
ok "随包资源：字体 + 默认样张 + 内测演示 + libmatia_abi.dylib"
install_python_runtime "$RESOURCES/runtime" bin/python3 lib/python3.14/LICENSE.txt

# Info.plist（只改打包元数据；不动 Flutter 自己的键）。
VERSION="$(awk '/^version:/ { print $2; exit }' "$PUBSPEC" 2>/dev/null || true)"
[ -n "$VERSION" ] || VERSION="0.0.0"
SHORT_VERSION="${VERSION%%+*}"
BUILD_NUMBER="${VERSION#*+}"
if [ "$BUILD_NUMBER" = "$VERSION" ] || [ -z "$BUILD_NUMBER" ]; then
  BUILD_NUMBER="1"
fi
plutil -replace CFBundleIdentifier -string "$BUNDLE_ID" "$PLIST"
plutil -replace CFBundleName -string "$APP_NAME" "$PLIST"
plutil -replace CFBundleDisplayName -string "$APP_NAME" "$PLIST"
plutil -replace CFBundleExecutable -string "$EXE_NAME" "$PLIST"
plutil -replace CFBundleShortVersionString -string "$SHORT_VERSION" "$PLIST"
plutil -replace CFBundleVersion -string "$BUILD_NUMBER" "$PLIST"
ok "Info.plist：$BUNDLE_ID / $APP_NAME / 版本 $SHORT_VERSION ($BUILD_NUMBER)"

COMMIT="$(git -C "$ROOT" rev-parse --short HEAD 2>/dev/null || echo nogit)"
BUILT_AT="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
ABI_BYTES="$(wc -c < "$RESOURCES/libmatia_abi.dylib" | tr -d ' ')"
ABI_SHA="$(shasum -a 256 "$RESOURCES/libmatia_abi.dylib" 2>/dev/null | awk '{ print $1 }' || true)"
cat > "$RESOURCES/Matia-Bundle.txt" <<EOF
Matia.app（macOS，unsigned beta 包）
version: $VERSION
commit: $COMMIT
built_at_utc: $BUILT_AT
profile: $PROFILE
bundle_id: $BUNDLE_ID
signature: ad-hoc (codesign --force --deep --sign - --entitlements packaging/macos/Matia.entitlements); 未公证
matia_abi: libmatia_abi.dylib ($ABI_BYTES 字节, sha256 ${ABI_SHA:-n/a})
python: $PYTHON_ASSET (sha256 $PYTHON_SHA256)
launch: dist/Matia.app/Contents/MacOS/$EXE_NAME [--smoke-test]
smoke: dist/Matia.app/Contents/MacOS/$EXE_NAME --smoke-test  → SMOKE PASS
首次打开：Finder 右键 → 打开（未签名未公证属预期）；或 xattr -dr com.apple.quarantine $APP
EOF
ok "元数据：$RESOURCES/Matia-Bundle.txt"

# ---------------------------------------------------------------- ad-hoc 签名
say "ad-hoc 签名（不做 Developer ID / 公证）"
codesign --force --deep --sign - --entitlements "$ENTITLEMENTS" "$APP" 2>/dev/null
codesign --verify --deep --strict "$APP"
SIGN_DESC="$(codesign -dv --verbose=2 "$APP" 2>&1 | grep -E '^(Identifier|Signature|TeamIdentifier)=' | tr '\n' ' ' || true)"
ok "codesign verify 通过：${SIGN_DESC:-ad-hoc}"

# ---------------------------------------------------------------- 冒烟
if [ "$RUN_SMOKE" -eq 1 ]; then
  say "启动器冒烟（--smoke-test）"
  "$MACOS_DIR/$EXE_NAME" --smoke-test || die "启动器 --smoke-test 失败"
fi

say "完成"
du -sh "$APP"
note "包：$APP"
note "双击/启动：open -n \"$APP\"（首次未签名：Finder 右键 → 打开）"
note "不做：Developer ID / 公证 / 商店 / .mta 双击文件关联"
exit 0
