#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
#
# 构建 macOS .app（v1：.mta 文件关联 / 占位应用图标 / 可选通用二进制；仍不签名不公证）
# ============================================================================
#
# 产物（out/Matia.app）：
#   Contents/MacOS/matia-desktop              启动器（bash wrapper，+x）
#   Contents/Resources/matia-desktop-bin      cargo build 出的真二进制（--universal 时是 lipo 合并的通用二进制）
#   Contents/Resources/assets/fonts/*.otf     字体（OFL，随 .app 分发）
#   Contents/Resources/bench/a10-minimal/book.mta  双击启动时的默认样张
#   Contents/Resources/AppIcon.icns           应用图标（python3 生成的占位图；工具缺失时优雅跳过）
#   Contents/Info.plist                       CFBundleIdentifier=com.matia.editor、CFBundleDocumentTypes(.mta) …
#
# 为什么启动器（不改 src）
# ------------------------
# crates/matia-desktop/src/main.rs 把默认字体/默认样张钉成 **cwd 相对路径**：
#   DEFAULT_FONT = "assets/fonts/SourceHanSerifSC-Regular.otf"
#   DEFAULT_DOC  = "bench/a10-minimal/book.mta"
# Finder 双击 .app 时进程 cwd 通常是 "/"，直接跑二进制会读不到字体（MT-3001）。
# 壳层**没有** MATIA_FONT_DIR 之类的字体路径环境变量（已 grep：只有插件目录的
# MATIA_PLUGIN_DIR），本任务又不许改 src，所以用 Contents/MacOS/matia-desktop 启动器：
#   1. 用户没显式给 --font / --open 时，补**绝对路径**指向 Resources 里的字体/样张；
#   2. cwd 切到可写工作目录，让冒烟截图（out/i1/smoke.png）与崩溃恢复 journal
#      （`.<名>.matia-journal`，写在文档同目录）落在用户目录，**不污染 .app 包**；
#   3. 把用户命令行里的相对路径参数换算成相对用户原 cwd 的绝对路径（cd 前后语义一致）；
#   4. 首个位置（文件）参数转成 `--open <绝对路径>`（argv 带文件路径的启动方式可用；
#      main.rs 的 Args::parse 两种写法都认）。
# 启动器源码见下方 `render_launcher()`（单引号 heredoc，不做变量展开）。
#
# 用法
# ----
#   bash scripts/build-macos-app.sh --check-only   # 只体检（工具链/Info.plist 模板/字体/样张/图标工具/universal 可行性），不构建
#   bash scripts/build-macos-app.sh                # release 构建（本机架构）+ 组装（约 1–10 分钟，取决于 target 是否热）
#   bash scripts/build-macos-app.sh --universal    # arm64 + x86_64 通用二进制（两个 target 各构建一次 + lipo；失败明确降级并继续）
#   bash scripts/build-macos-app.sh --debug        # debug 构建变体（构建快、体积大；不能与 --universal 同用）
#   bash scripts/build-macos-app.sh --skip-build   # 复用已有二进制，只重新组装
#   bash scripts/build-macos-app.sh --smoke        # 组装后跑 .app 内启动器的 --smoke-test
#   bash scripts/build-macos-app.sh --help         # 本帮助
#
# 环境变量
#   CARGO_TARGET_DIR   独立 target（并行开发：target/<你的名字>，见 AGENTS.md「并行开发时」）
#   MATIA_APP_WORKDIR  .app 运行期工作目录（启动器读；默认 ~/Library/Application Support/Matia/run）
#
# 文件关联现状（诚实口径）
#   Info.plist 已写 CFBundleDocumentTypes（CFBundleTypeName=Matia Document /
#   CFBundleTypeExtensions=["mta"] / CFBundleTypeRole=Editor / LSHandlerRank=Owner）：
#   Finder 会把 Matia 登记为 .mta 的候选打开方式。**但壳没有 NSApplication 的
#   Apple Event（open-documents / odoc）入口**，Finder 双击时 LaunchServices 是发
#   Apple Event 而不是 argv——所以双击 .mta 会启动 Matia，但**不保证自动打开该文件**。
#   启动器只覆盖「argv 里带文件路径」的入口（直接执行启动器 / `open -a Matia --args x.mta`）。
#   真正的 Finder 双击打开需后续在 src 里接 Apple Event（本轮任务不许改 src）。
#
# 非目标（v1 明确不做）
#   - 不签名、不公证：首次打开需 Finder 右键 → 打开（Gatekeeper 未签名提示，见文末输出）
#   - 不注册 UTI/UTExportedTypeDeclarations：只有扩展名关联（CFBundleTypeExtensions）
#   - 不做插件运行时（S-20）
#
# 退出码：0 成功；1 体检/构建/组装失败；2 用法错误。
set -euo pipefail

SELF_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
ROOT="$(cd "$SELF_DIR/.." && pwd -P)"

APP_NAME="Matia"
BUNDLE_ID="com.matia.editor"
EXECUTABLE="matia-desktop"
APP="$ROOT/out/$APP_NAME.app"
CONTENTS="$APP/Contents"
FONT_DIR="$ROOT/assets/fonts"
DEFAULT_FONT="SourceHanSerifSC-Regular.otf"
SAMPLE_DOC="$ROOT/bench/a10-minimal/book.mta"
ICON_NAME="AppIcon"
HOST_ARCH="$(uname -m)"

CHECK_ONLY=0
PROFILE="release"
SKIP_BUILD=0
RUN_SMOKE=0
UNIVERSAL=0
UNIVERSAL_OK=0
UNIVERSAL_DEGRADE_REASON=""
BUILT_BIN=""
FONT_COUNT=0
FONT_BYTES=0

if [ -t 1 ]; then
  C_HEAD=$'\033[1m'
  C_OK=$'\033[32m'
  C_BAD=$'\033[31m'
  C_WARN=$'\033[33m'
  C_OFF=$'\033[0m'
else
  C_HEAD=''
  C_OK=''
  C_BAD=''
  C_WARN=''
  C_OFF=''
fi

say()  { printf '\n%s== %s ==%s\n' "$C_HEAD" "$1" "$C_OFF"; }
ok()   { printf '  %s✅%s %s\n' "$C_OK" "$C_OFF" "$1"; }
note() { printf '     %s\n' "$1"; }
warn() { printf '  %s⚠%s %s\n' "$C_WARN" "$C_OFF" "$1"; }
die()  { printf '  %s❌%s %s\n' "$C_BAD" "$C_OFF" "$1" >&2; exit 1; }

usage() {
  # 只取头部注释里的「用法 / 环境变量」两节：按标题行定位，不手抄行号（改注释不会漂移）
  awk '/^# 用法$/ { f = 1 } /^# 文件关联现状/ { f = 0 } f' "$0" | sed -e 's/^# \{0,1\}//'
}

parse_args() {
  for arg in "$@"; do
    case "$arg" in
      --check-only) CHECK_ONLY=1 ;;
      --debug) PROFILE="debug" ;;
      --universal) UNIVERSAL=1 ;;
      --skip-build) SKIP_BUILD=1 ;;
      --smoke) RUN_SMOKE=1 ;;
      -h|--help) usage; exit 0 ;;
      *) usage >&2; printf '  %s\n' "❌ 未知参数：${arg}（只接受 --check-only / --debug / --universal / --skip-build / --smoke / --help）" >&2; exit 2 ;;
    esac
  done
  if [ "$UNIVERSAL" -eq 1 ] && [ "$PROFILE" != "release" ]; then
    printf '  %s\n' "❌ --universal 只支持 release 档（不能与 --debug 同用）" >&2
    exit 2
  fi
}

# [workspace.package] 的 version → CFBundleShortVersionString（唯一版本源，不手抄）
read_version() {
  awk '
    /^\[workspace\.package\]/ { in_section = 1; next }
    /^\[/ { in_section = 0 }
    in_section && /^version[[:space:]]*=/ {
      gsub(/[^0-9.]/, "", $0); print; exit
    }
  ' "$ROOT/Cargo.toml"
}

build_cargo_flag() {
  if [ "$PROFILE" = "release" ]; then
    printf '%s' "--release"
  else
    printf '%s' ""
  fi
}

target_dir() {
  local dir="${CARGO_TARGET_DIR:-$ROOT/target}"
  case "$dir" in
    /*) printf '%s' "$dir" ;;
    *) printf '%s/%s' "$ROOT" "$dir" ;;
  esac
}

host_triple() {
  case "$(uname -m)" in
    arm64|aarch64) printf '%s' "aarch64-apple-darwin" ;;
    x86_64) printf '%s' "x86_64-apple-darwin" ;;
    *) printf '%s' "unknown" ;;
  esac
}

universal_triples() {
  printf '%s\n' "aarch64-apple-darwin" "x86_64-apple-darwin"
}

target_installed() {
  rustup target list --installed 2>/dev/null | grep -qx "$1"
}

# 缺哪些图标工具（全部齐备时打印空串）
icon_tools_missing() {
  local miss=""
  command -v python3 >/dev/null 2>&1 || miss="$miss python3"
  command -v sips >/dev/null 2>&1 || miss="$miss sips"
  command -v iconutil >/dev/null 2>&1 || miss="$miss iconutil"
  printf '%s' "$miss"
}

# Info.plist 模板（**唯一来源**；--check-only 也会先渲染到临时文件再 plutil 校验字段）
render_plist() {
  cat <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>zh_CN</string>
	<key>CFBundleExecutable</key>
	<string>$EXECUTABLE</string>
	<key>CFBundleIdentifier</key>
	<string>$BUNDLE_ID</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>$APP_NAME</string>
	<key>CFBundleDisplayName</key>
	<string>$APP_NAME</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$VERSION</string>
	<key>CFBundleVersion</key>
	<string>1</string>
	<key>CFBundleIconFile</key>
	<string>$ICON_NAME</string>
	<key>CFBundleDocumentTypes</key>
	<array>
		<dict>
			<key>CFBundleTypeName</key>
			<string>Matia Document</string>
			<key>CFBundleTypeExtensions</key>
			<array>
				<string>mta</string>
			</array>
			<key>CFBundleTypeRole</key>
			<string>Editor</string>
			<key>LSHandlerRank</key>
			<string>Owner</string>
		</dict>
	</array>
	<key>CFBundleSupportedPlatforms</key>
	<array>
		<string>MacOSX</string>
	</array>
	<key>LSMinimumSystemVersion</key>
	<string>11.0</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.productivity</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSPrincipalClass</key>
	<string>NSApplication</string>
</dict>
</plist>
EOF
}

# .app 启动器（单引号 heredoc：所有 $ 都留在启动器里运行期展开）
render_launcher() {
  cat <<'LAUNCHER'
#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# Matia .app 启动器 —— 由 scripts/build-macos-app.sh 生成，勿手改。
#
# 为什么需要它：matia-desktop 按 **cwd 相对路径**找默认字体/默认样张
# （crates/matia-desktop/src/main.rs 的 DEFAULT_FONT / DEFAULT_DOC）。Finder 双击时
# cwd 通常是 "/"，直接跑二进制会 MT-3001 读不到字体。本启动器不改 src，只做四件事：
#   1. 用户没显式给 --font / --open 时，补绝对路径（Resources 里的字体 / 可写样张副本）；
#   2. cwd 切到可写工作目录（默认 ~/Library/Application Support/Matia/run），让冒烟截图
#      out/i1/smoke.png 与崩溃恢复 journal（.<名>.matia-journal，写在文档同目录）
#      不写进 .app 包；可用 MATIA_APP_WORKDIR 覆盖；
#   3. 把命令行里的相对路径参数换算成相对用户原 cwd 的绝对路径（cd 前后语义一致）；
#   4. 首个位置（文件）参数转成 --open <绝对路径>（main.rs 的 Args::parse 两种都认）。
# 注：不使用 set -u（macOS 自带 bash 3.2 的空数组展开在这些脚本里不值得冒险）。
set -e

SELF="${BASH_SOURCE[0]:-$0}"
SELF_DIR="$(cd "$(dirname "$SELF")" && pwd -P)"
RES="$(cd "$SELF_DIR/../Resources" && pwd -P)"
REAL_BIN="$RES/matia-desktop-bin"

if [ ! -x "$REAL_BIN" ]; then
  echo "Matia: .app 组装不完整，找不到可执行文件 $REAL_BIN" >&2
  exit 1
fi

WORK="${MATIA_APP_WORKDIR:-${HOME:-/tmp}/Library/Application Support/Matia/run}"
if ! mkdir -p "$WORK" 2>/dev/null; then
  WORK="${TMPDIR:-/tmp}/matia-app-run"
  mkdir -p "$WORK" 2>/dev/null || true
fi
mkdir -p "$WORK/bench/a10-minimal" 2>/dev/null || true

SAMPLE="$WORK/bench/a10-minimal/book.mta"
if [ ! -f "$SAMPLE" ] && [ -f "$RES/bench/a10-minimal/book.mta" ]; then
  cp "$RES/bench/a10-minimal/book.mta" "$SAMPLE" 2>/dev/null || true
fi

ORIG_PWD="$(pwd -P)"
abs_path() {
  case "$1" in
    /*) printf '%s' "$1" ;;
    *)  printf '%s/%s' "$ORIG_PWD" "$1" ;;
  esac
}

# 参数补全 + 相对路径绝对化。--width/--height/--window-ms 是数值，不换算。
ARGS=()
NEXT=""
HAVE_FONT=0
HAVE_DOC=0
for a in "$@"; do
  if [ "$NEXT" = "path" ]; then
    ARGS+=("$(abs_path "$a")")
    NEXT=""
    continue
  fi
  if [ "$NEXT" = "value" ]; then
    ARGS+=("$a")
    NEXT=""
    continue
  fi
  case "$a" in
    -psn_*|-NSDocumentRevisionsDebugMode)
      # LaunchServices 的历史参数（旧 macOS 会传 -psn_0_xxxx）；不透传给 matia 的参数解析器
      continue
      ;;
    --font)
      HAVE_FONT=1
      ARGS+=("$a")
      NEXT="path"
      ;;
    --open)
      HAVE_DOC=1
      ARGS+=("$a")
      NEXT="path"
      ;;
    --screenshot|--export)
      ARGS+=("$a")
      NEXT="path"
      ;;
    --width|--height|--window-ms)
      ARGS+=("$a")
      NEXT="value"
      ;;
    -*)
      ARGS+=("$a")
      ;;
    *)
      # 位置参数 = 文档路径（main.rs 的 Args::parse 也认位置参数）。
      # 首个位置参数统一转成 --open <abs>（argv 带文件路径的启动方式：Finder 的
      # Apple Event 入口尚未接，见构建脚本头注释「文件关联现状」）。
      if [ "$HAVE_DOC" -eq 0 ]; then
        HAVE_DOC=1
        ARGS+=(--open "$(abs_path "$a")")
      else
        ARGS+=("$(abs_path "$a")")
      fi
      ;;
  esac
done

FINAL=()
if [ "$HAVE_FONT" -eq 0 ]; then
  FINAL+=(--font "$RES/assets/fonts/SourceHanSerifSC-Regular.otf")
fi
if [ "$HAVE_DOC" -eq 0 ] && [ -f "$SAMPLE" ]; then
  FINAL+=(--open "$SAMPLE")
fi
i=0
while [ "$i" -lt "${#ARGS[@]}" ]; do
  FINAL+=("${ARGS[$i]}")
  i=$((i + 1))
done

cd "$WORK"
exec "$REAL_BIN" "${FINAL[@]}"
LAUNCHER
}

render_pkginfo() {
  printf 'APPL????'
}

# ---------------------------------------------------------------- 占位应用图标

# 纯 stdlib（zlib/struct/math）写 1024×1024 RGBA PNG，不引第三方依赖。
# 图案：深墨蓝圆角方块 + 米白纸张 + 深色文字条 + 红色印章环（占位图，后续可换设计稿）。
render_icon_png() {
  python3 - "$1" <<'PY'
import math
import struct
import sys
import zlib

W = H = 1024
out = sys.argv[1]

BG_TOP = (30, 64, 102)
BG_BOTTOM = (12, 27, 46)
PAGE = (246, 242, 231)
INK = (32, 52, 76)
SEAL = (176, 54, 46)


def clamp01(v):
    if v < 0.0:
        return 0.0
    if v > 1.0:
        return 1.0
    return v


def cov_rrect(x, y, x0, y0, x1, y1, r):
    # 圆角矩形有符号距离（内部为负）：边缘 1px 抗锯齿
    if x < x0 + r:
        cx = x0 + r
    elif x > x1 - r:
        cx = x1 - r
    else:
        cx = x
    if y < y0 + r:
        cy = y0 + r
    elif y > y1 - r:
        cy = y1 - r
    else:
        cy = y
    return clamp01(0.5 - (math.hypot(x - cx, y - cy) - r))


def cov_circle(x, y, cx, cy, r):
    return clamp01(0.5 - (math.hypot(x - cx, y - cy) - r))


def blend(px, rgb, a):
    if a <= 0.0:
        return px
    b = px[3] + (1.0 - px[3]) * a
    if b <= 0.0:
        return (0.0, 0.0, 0.0, 0.0)
    return (
        (px[0] * px[3] * (1.0 - a) + rgb[0] * a) / b,
        (px[1] * px[3] * (1.0 - a) + rgb[1] * a) / b,
        (px[2] * px[3] * (1.0 - a) + rgb[2] * a) / b,
        b,
    )


# 纸张上的文字条：(y0, y1, x1)
BARS = (
    (272, 300, 648),
    (352, 380, 688),
    (432, 460, 608),
    (512, 540, 668),
    (592, 620, 560),
)
PAGE_X0, PAGE_Y0, PAGE_X1, PAGE_Y1, PAGE_R = 288, 168, 736, 856, 32
SEAL_CX, SEAL_CY = 652, 744
BAR_X0 = 352

raw = bytearray()
for y in range(H):
    raw.append(0)  # PNG filter type 0（None）
    fy = y + 0.5
    for x in range(W):
        fx = x + 0.5
        # 1) 背景圆角方块 + 上下渐变
        a = cov_rrect(fx, fy, 32.0, 32.0, 992.0, 992.0, 224.0)
        if a > 0.0:
            t = (fy - 32.0) / 960.0
            px = (
                BG_TOP[0] + (BG_BOTTOM[0] - BG_TOP[0]) * t,
                BG_TOP[1] + (BG_BOTTOM[1] - BG_TOP[1]) * t,
                BG_TOP[2] + (BG_BOTTOM[2] - BG_TOP[2]) * t,
                1.0,
            )
        else:
            px = (0.0, 0.0, 0.0, 0.0)
        # 2) 纸张
        if PAGE_X0 <= fx <= PAGE_X1 and PAGE_Y0 <= fy <= PAGE_Y1:
            px = blend(px, PAGE, cov_rrect(fx, fy, PAGE_X0, PAGE_Y0, PAGE_X1, PAGE_Y1, PAGE_R))
            # 3) 文字条
            for (y0, y1, x1) in BARS:
                if y0 <= fy <= y1 and BAR_X0 <= fx <= x1:
                    px = blend(px, INK, cov_rrect(fx, fy, BAR_X0, y0, x1, y1, 14.0))
            # 4) 红色印章环 + 中心点
            if SEAL_CY - 100 <= fy <= SEAL_CY + 100 and SEAL_CX - 100 <= fx <= SEAL_CX + 100:
                px = blend(px, SEAL, cov_circle(fx, fy, SEAL_CX, SEAL_CY, 84.0))
                px = blend(px, PAGE, cov_circle(fx, fy, SEAL_CX, SEAL_CY, 60.0))
                px = blend(px, SEAL, cov_circle(fx, fy, SEAL_CX, SEAL_CY, 18.0))
        raw.extend(
            bytes(
                (
                    int(clamp01(px[0] / 255.0) * 255.0 + 0.5),
                    int(clamp01(px[1] / 255.0) * 255.0 + 0.5),
                    int(clamp01(px[2] / 255.0) * 255.0 + 0.5),
                    int(clamp01(px[3]) * 255.0 + 0.5),
                )
            )
        )


def chunk(typ, data):
    return struct.pack(">I", len(data)) + typ + data + struct.pack(">I", zlib.crc32(typ + data) & 0xFFFFFFFF)


png = (
    b"\x89PNG\r\n\x1a\n"
    + chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 6, 0, 0, 0))
    + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
    + chunk(b"IEND", b"")
)
with open(out, "wb") as f:
    f.write(png)
print("icon png: %s (%d bytes)" % (out, len(png)))
PY
}

# 1024 PNG --sips--> 10 张 iconset --iconutil--> AppIcon.icns。返回 0 成功、非 0 失败（调用方决定是否降级）。
build_icns() {
  local out="$1" tmp iconset png entry src
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/matia-icon.XXXXXX")"
  iconset="$tmp/$ICON_NAME.iconset"
  png="$tmp/$ICON_NAME-1024.png"
  mkdir -p "$iconset"
  if ! render_icon_png "$png" >/dev/null; then
    rm -rf "$tmp"
    return 1
  fi
  local spec
  spec='icon_16x16.png 16
icon_16x16@2x.png 32
icon_32x32.png 32
icon_32x32@2x.png 64
icon_128x128.png 128
icon_128x128@2x.png 256
icon_256x256.png 256
icon_256x256@2x.png 512
icon_512x512.png 512
icon_512x512@2x.png copy'
  while read -r entry src; do
    [ -n "$entry" ] || continue
    if [ "$src" = "copy" ]; then
      cp "$png" "$iconset/$entry" || { rm -rf "$tmp"; return 1; }
    else
      sips -z "$src" "$src" "$png" --out "$iconset/$entry" >/dev/null 2>&1 || { rm -rf "$tmp"; return 1; }
    fi
  done <<< "$spec"
  if ! iconutil -c icns "$iconset" -o "$out" >/dev/null 2>&1; then
    rm -rf "$tmp"
    return 1
  fi
  rm -rf "$tmp"
  [ -s "$out" ]
}

# ---------------------------------------------------------------- 体检

check_plist_template() {
  local tmp
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/matia-plist.XXXXXX")"
  render_plist >"$tmp/Info.plist"
  plutil -lint "$tmp/Info.plist" >/dev/null || die "Info.plist 模板不是合法 plist"
  ok "Info.plist 模板合法（plutil -lint 通过）"

  local key want got
  for pair in \
    "CFBundleIdentifier:$BUNDLE_ID" \
    "CFBundleName:$APP_NAME" \
    "CFBundleExecutable:$EXECUTABLE" \
    "CFBundlePackageType:APPL" \
    "CFBundleShortVersionString:$VERSION" \
    "CFBundleIconFile:$ICON_NAME"; do
    key="${pair%%:*}"
    want="${pair#*:}"
    got="$(plutil -extract "$key" raw "$tmp/Info.plist" 2>/dev/null || true)"
    [ "$got" = "$want" ] || die "Info.plist 模板 $key = \"$got\"，期望 \"$want\""
    ok "Info.plist $key = $want"
  done
  got="$(plutil -extract NSHighResolutionCapable raw "$tmp/Info.plist" 2>/dev/null || true)"
  [ "$got" = "true" ] || die "Info.plist 模板 NSHighResolutionCapable = \"$got\"，期望 true"
  ok "Info.plist NSHighResolutionCapable = true"

  # .mta 文件关联字段模板校验（数组下标用 plutil 的 key path，如 CFBundleDocumentTypes.0.CFBundleTypeName）
  for pair in \
    "CFBundleDocumentTypes.0.CFBundleTypeName:Matia Document" \
    "CFBundleDocumentTypes.0.CFBundleTypeExtensions.0:mta" \
    "CFBundleDocumentTypes.0.CFBundleTypeRole:Editor" \
    "CFBundleDocumentTypes.0.LSHandlerRank:Owner"; do
    key="${pair%%:*}"
    want="${pair#*:}"
    got="$(plutil -extract "$key" raw "$tmp/Info.plist" 2>/dev/null || true)"
    [ "$got" = "$want" ] || die "Info.plist 模板 $key = \"$got\"，期望 \"$want\""
  done
  ok "Info.plist CFBundleDocumentTypes[0] = Matia Document / .mta / Editor / Owner（文件关联字段齐）"
  rm -rf "$tmp"
}

preflight() {
  say "1/5 环境与工具链"
  [ "$(uname -s)" = "Darwin" ] || die "本脚本只支持 macOS（当前 $(uname -s)）"
  ok "macOS $(sw_vers -productVersion) / $(uname -m)"
  command -v cargo >/dev/null 2>&1 || die "找不到 cargo（先装 Rust 工具链，见 scripts/bootstrap.sh）"
  command -v rustc >/dev/null 2>&1 || die "找不到 rustc"
  ok "cargo $(cargo --version | awk '{print $2}') / rustc $(rustc --version | awk '{print $2}')"
  local want_toolchain actual_toolchain
  want_toolchain="$(sed -n 's/^channel = "\(.*\)"/\1/p' "$ROOT/rust-toolchain.toml" 2>/dev/null || true)"
  actual_toolchain="$(rustc --version | awk '{print $2}')"
  if [ -n "$want_toolchain" ] && [ "$actual_toolchain" != "$want_toolchain" ]; then
    note "⚠ rust-toolchain.toml 钉 ${want_toolchain}，当前 rustc ${actual_toolchain}（cargo 会按该文件自动切换）"
  fi
  local avail_mb
  avail_mb="$(df -k "$ROOT" | tail -1 | awk '{print int($4 / 1024)}')"
  ok "磁盘可用 $avail_mb MB（release 构建 target 约 1.5–2 GB；--universal 约 2 倍；已有 target 时只增量）"
  local tdir
  tdir="$(target_dir)"
  ok "CARGO_TARGET_DIR=${tdir}（$(if [ -d "$tdir" ]; then printf '已存在'; else printf '尚不存在'; fi)）"
  ok "本机架构 $(uname -m) → 默认构建 $(host_triple)"

  say "2/5 Info.plist 模板（含 .mta 文件关联 / CFBundleIconFile）"
  check_plist_template

  say "3/5 字体与样张"
  [ -d "$FONT_DIR" ] || die "缺目录 ${FONT_DIR}（先跑 scripts/bootstrap.sh 拉字体）"
  local f size_mb
  for f in "$FONT_DIR"/*.otf; do
    [ -e "$f" ] || continue
    FONT_COUNT=$((FONT_COUNT + 1))
    FONT_BYTES=$((FONT_BYTES + $(wc -c <"$f")))
    size_mb="$(awk -v b="$(wc -c <"$f")" 'BEGIN { printf "%.1f", b / 1048576 }')"
    ok "字体 $(basename "$f") ${size_mb} MB"
  done
  [ "$FONT_COUNT" -ge 1 ] || die "$FONT_DIR 下没有 .otf 字体"
  [ -f "$FONT_DIR/$DEFAULT_FONT" ] || die "壳默认字体缺 $FONT_DIR/${DEFAULT_FONT}（main.rs 的 DEFAULT_FONT 写死该文件名）"
  ok "壳默认字体存在：$DEFAULT_FONT"
  if command -v shasum >/dev/null 2>&1 && [ -f "$FONT_DIR/SHA256SUMS" ]; then
    if (cd "$FONT_DIR" && shasum -a 256 -c SHA256SUMS >/dev/null 2>&1); then
      ok "字体 sha256 与 assets/fonts/SHA256SUMS 一致"
    else
      die "字体 sha256 校验失败（文件损坏或被替换；核对 assets/fonts/SHA256SUMS）"
    fi
  else
    note "⚠ 无 shasum 或 SHA256SUMS，跳过字体哈希校验"
  fi
  [ -f "$SAMPLE_DOC" ] || die "缺默认样张 $SAMPLE_DOC"
  ok "默认样张存在：bench/a10-minimal/book.mta（双击启动时打开）"
  note "字体合计 $FONT_COUNT 个 / $((FONT_BYTES / 1048576)) MB → 组装进 Contents/Resources/assets/fonts/"

  say "4/5 打包增强项可行性（图标 / 文件关联 / universal）"
  local miss
  miss="$(icon_tools_missing)"
  if [ -z "$miss" ]; then
    ok "图标生成工具齐备：python3 + sips + iconutil（占位 AppIcon.icns 可生成）"
  else
    warn "缺图标工具：${miss} → 真构建时优雅跳过 AppIcon.icns（应用显示系统默认图标，不失败）"
  fi
  ok "文件关联：模板含 CFBundleDocumentTypes（.mta / Editor / Owner）；Finder Apple Event 入口未接（见脚本头注释，文档已注明）"
  if command -v rustup >/dev/null 2>&1; then
    ok "rustup 可用：--universal 需要 aarch64 + x86_64 两个 target"
    local t
    for t in $(universal_triples); do
      if target_installed "$t"; then
        ok "target 已装：$t"
      else
        note "⚠ target 未装：${t}（--universal 构建时会 rustup target add；--check-only 不安装）"
      fi
    done
  else
    warn "找不到 rustup → --universal 不可用：真构建会明确打印降级为 $(uname -m) 单架构（不静默）"
  fi
  if [ "$UNIVERSAL" -eq 1 ]; then
    note "--universal 已开启：任一步失败都会打印原因并继续构建 $(host_triple) 单架构"
  else
    note "默认只构建本机架构（$(host_triple)）；通用二进制加 --universal"
  fi
  note "架构说明：arm64 产物在 Apple Silicon 原生运行；x86_64 slice 供 Intel / Rosetta"

  say "5/5 版本与产物路径"
  ok "CFBundleShortVersionString=${VERSION}（来源：Cargo.toml [workspace.package]）"
  ok "产物：$APP"
}

# ---------------------------------------------------------------- 计划 / 构建 / 组装

plan() {
  local flag label tdir
  flag="$(build_cargo_flag)"
  tdir="$(target_dir)"
  if [ "$PROFILE" = "release" ]; then label="release"; else label="debug"; fi
  if [ "$UNIVERSAL" -eq 1 ]; then
    note "构建（universal，仍走 release 档）："
    local t
    for t in $(universal_triples); do
      note "  ( cd $ROOT && CARGO_TARGET_DIR=$tdir cargo build --release --target $t -p $EXECUTABLE )"
    done
    note "  lipo -create -output $tdir/release/${EXECUTABLE}-universal <两个 --target 产物>"
    note "  校验 lipo -archs 同时含 arm64 + x86_64；任一步失败 → 打印降级原因并构建 $(host_triple) 单架构"
  else
    note "构建（$label 档，本机架构）："
    note "  ( cd $ROOT && CARGO_TARGET_DIR=$tdir cargo build $flag -p $EXECUTABLE )"
  fi
  note "组装："
  note "  rm -rf $APP"
  note "  mkdir -p $CONTENTS/MacOS $CONTENTS/Resources/assets/fonts $CONTENTS/Resources/bench/a10-minimal"
  if [ "$UNIVERSAL" -eq 1 ]; then
    note "  install -m 0755 $tdir/release/${EXECUTABLE}-universal $CONTENTS/Resources/matia-desktop-bin"
  else
    note "  install -m 0755 $tdir/$PROFILE/$EXECUTABLE $CONTENTS/Resources/matia-desktop-bin"
  fi
  note "  cp assets/fonts/*.otf + FONTS.md + SHA256SUMS → $CONTENTS/Resources/assets/fonts/"
  note "  cp bench/a10-minimal/book.mta → $CONTENTS/Resources/bench/a10-minimal/"
  note "  图标：python3 生成 1024×1024 PNG → sips 缩放 10 档 → iconutil -c icns → $CONTENTS/Resources/${ICON_NAME}.icns"
  note "        （缺 python3/sips/iconutil 或生成失败 → 打印警告并跳过，不失败）"
  note "  生成 $CONTENTS/Info.plist（上面的模板：CFBundleDocumentTypes=.mta / CFBundleIconFile=${ICON_NAME}，plutil 校验）"
  note "  生成 $CONTENTS/MacOS/matia-desktop（启动器：绝对 --font/--open + 切可写工作目录 + 首个文件参数转 --open）"
  note "  写 $CONTENTS/PkgInfo（APPL????）"
  note "产物路径（构建后）：$APP"
  note "运行期工作目录（启动器默认）：~/Library/Application Support/Matia/run（MATIA_APP_WORKDIR 可覆盖）"
}

build_binary() {
  say "构建 ${EXECUTABLE}（${PROFILE}，本机架构 $(host_triple)）"
  local tdir flag start end
  tdir="$(target_dir)"
  flag="$(build_cargo_flag)"
  note "CARGO_TARGET_DIR=$tdir"
  start="$(date +%s)"
  (
    cd "$ROOT"
    CARGO_TARGET_DIR="$tdir" cargo build $flag -p "$EXECUTABLE"
  ) || die "cargo build 失败"
  end="$(date +%s)"
  [ -x "$tdir/$PROFILE/$EXECUTABLE" ] || die "构建成功但找不到二进制：$tdir/$PROFILE/$EXECUTABLE"
  BUILT_BIN="$tdir/$PROFILE/$EXECUTABLE"
  ok "二进制：${BUILT_BIN}（$(( $(wc -c <"$BUILT_BIN") / 1048576 )) MB，耗时 $((end - start))s）"
}

# universal 失败时的唯一出口：明确打印原因 + 继续构建本机单架构（不静默）。
degrade_universal() {
  UNIVERSAL_OK=0
  UNIVERSAL_DEGRADE_REASON="$1"
  warn "universal 降级：$1"
  note "→ 改为构建本机 $(uname -m)（$(host_triple)）单架构并继续；最终输出与 docs 会标出「非 universal」"
  build_binary
}

build_universal() {
  say "构建 universal（arm64 + x86_64，release）"
  local tdir t start end ub archs
  tdir="$(target_dir)"

  command -v rustup >/dev/null 2>&1 || { degrade_universal "找不到 rustup（无法添加交叉 target）"; return 0; }
  command -v lipo >/dev/null 2>&1 || { degrade_universal "找不到 lipo（无法合并二进制）"; return 0; }

  # 1) 确保两个 target 已安装（首次会下载 rust-std，约几秒）
  for t in $(universal_triples); do
    if target_installed "$t"; then
      ok "target 已装：$t"
    else
      note "rustup target add ${t}（首次下载，约 5–30 s）"
      if ! rustup target add "$t" >/dev/null 2>&1; then
        degrade_universal "rustup target add $t 失败（网络/镜像不可用或该工具链不支持）"
        return 0
      fi
      ok "已安装 target：$t"
    fi
  done

  # 2) 每个 target 各构建一次 release
  for t in $(universal_triples); do
    note "cargo build --release --target $t -p $EXECUTABLE"
    start="$(date +%s)"
    if ! (
      cd "$ROOT"
      CARGO_TARGET_DIR="$tdir" cargo build --release --target "$t" -p "$EXECUTABLE"
    ); then
      degrade_universal "cargo build --target $t 失败"
      return 0
    fi
    end="$(date +%s)"
    if [ ! -x "$tdir/$t/release/$EXECUTABLE" ]; then
      degrade_universal "构建成功但找不到 $tdir/$t/release/$EXECUTABLE"
      return 0
    fi
    ok "$t 产物：$tdir/$t/release/${EXECUTABLE}（耗时 $((end - start))s）"
  done

  # 3) lipo 合并 + 架构自证
  ub="$tdir/release/${EXECUTABLE}-universal"
  mkdir -p "$tdir/release"
  if ! lipo -create \
    "$tdir/aarch64-apple-darwin/release/$EXECUTABLE" \
    "$tdir/x86_64-apple-darwin/release/$EXECUTABLE" \
    -output "$ub" 2>/dev/null; then
    degrade_universal "lipo -create 失败"
    return 0
  fi
  archs="$(lipo -archs "$ub" 2>/dev/null || true)"
  case "$archs" in
    *arm64*x86_64*|*x86_64*arm64*) ;;
    *)
      degrade_universal "lipo 产物架构不符（lipo -archs = ${archs:-空}，期望同时含 arm64 与 x86_64）"
      return 0
      ;;
  esac
  UNIVERSAL_OK=1
  BUILT_BIN="$ub"
  ok "universal 二进制：${ub}（$(( $(wc -c <"$ub") / 1048576 )) MB，lipo -archs = ${archs}）"
}

assemble() {
  say "组装 .app"
  local tdir f bin
  tdir="$(target_dir)"
  bin="${BUILT_BIN:-$tdir/$PROFILE/$EXECUTABLE}"
  [ -x "$bin" ] || die "组装时找不到二进制：${bin}（先构建或去掉 --skip-build）"

  rm -rf "$APP"
  mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Resources/assets/fonts" "$CONTENTS/Resources/bench/a10-minimal"

  install -m 0755 "$bin" "$CONTENTS/Resources/matia-desktop-bin"
  ok "Contents/Resources/matia-desktop-bin（$(wc -c <"$bin") B，来源 ${bin#$ROOT/}）"

  for f in "$FONT_DIR"/*.otf; do
    [ -e "$f" ] || continue
    cp -p "$f" "$CONTENTS/Resources/assets/fonts/"
  done
  cp -p "$FONT_DIR/FONTS.md" "$FONT_DIR/SHA256SUMS" "$CONTENTS/Resources/assets/fonts/"
  ok "Contents/Resources/assets/fonts/（$FONT_COUNT 个 .otf + FONTS.md 许可证说明 + SHA256SUMS）"

  cp -p "$SAMPLE_DOC" "$CONTENTS/Resources/bench/a10-minimal/book.mta"
  ok "Contents/Resources/bench/a10-minimal/book.mta（双击默认样张）"

  local miss
  miss="$(icon_tools_missing)"
  if [ -z "$miss" ]; then
    if build_icns "$CONTENTS/Resources/${ICON_NAME}.icns"; then
      ok "Contents/Resources/${ICON_NAME}.icns（$(wc -c <"$CONTENTS/Resources/${ICON_NAME}.icns") B；python3 生成 1024 PNG → sips 缩放 → iconutil）"
    else
      warn "AppIcon.icns 生成失败 → 优雅跳过（应用显示系统默认图标；Info.plist 仍写 CFBundleIconFile=${ICON_NAME}）"
    fi
  else
    warn "图标跳过：缺${miss}（优雅降级，不失败；应用显示系统默认图标）"
  fi

  render_plist >"$CONTENTS/Info.plist"
  plutil -lint "$CONTENTS/Info.plist" >/dev/null || die "写出的 Info.plist 不合法"
  render_pkginfo >"$CONTENTS/PkgInfo"
  ok "Contents/Info.plist（plutil -lint 通过；CFBundleIdentifier=${BUNDLE_ID}，v${VERSION}，.mta 关联，CFBundleIconFile=${ICON_NAME}）"

  render_launcher >"$CONTENTS/MacOS/matia-desktop"
  chmod 0755 "$CONTENTS/MacOS/matia-desktop"
  bash -n "$CONTENTS/MacOS/matia-desktop" || die "生成的启动器 bash -n 失败"
  ok "Contents/MacOS/matia-desktop（启动器，bash -n 通过，+x）"
}

# ---------------------------------------------------------------- 产物探测（--check-only 也会用）

probe_bundle() {
  say "产物探测"
  if [ ! -d "$APP" ]; then
    note "产物尚不存在（--check-only 不构建；真构建后：${APP}）"
    note "构建后的布局："
    note "  $CONTENTS/MacOS/matia-desktop             启动器（CFBundleExecutable）"
    note "  $CONTENTS/Resources/matia-desktop-bin     真二进制（--universal 时是 lipo 合并的通用二进制）"
    note "  $CONTENTS/Resources/AppIcon.icns          占位应用图标（CFBundleIconFile=${ICON_NAME}）"
    note "  $CONTENTS/Resources/assets/fonts/         $FONT_COUNT 个 .otf"
    note "  $CONTENTS/Info.plist                      $BUNDLE_ID / v$VERSION / .mta 文件关联"
    return 0
  fi

  local total bin_size fonts_size bin_file lipo_out sign_out archs
  total="$(du -sh "$APP" | awk '{print $1}')"
  bin_size="$(du -sh "$CONTENTS/Resources/matia-desktop-bin" 2>/dev/null | awk '{print $1}')"
  fonts_size="$(du -sh "$CONTENTS/Resources/assets/fonts" 2>/dev/null | awk '{print $1}')"
  ok "路径：$APP"
  ok "体积：${total}（真二进制 ${bin_size}，字体目录 ${fonts_size}）"
  bin_file="$(file -b "$CONTENTS/Resources/matia-desktop-bin")"
  ok "file：$bin_file"
  if command -v lipo >/dev/null 2>&1; then
    lipo_out="$(lipo -info "$CONTENTS/Resources/matia-desktop-bin" 2>/dev/null | tail -1 || true)"
    ok "lipo -info：$lipo_out"
    archs="$(lipo -archs "$CONTENTS/Resources/matia-desktop-bin" 2>/dev/null || true)"
    case "$archs" in
      *arm64*x86_64*|*x86_64*arm64*) ok "架构：通用二进制（${archs}）" ;;
      "") note "架构：$(uname -m) 单架构" ;;
      *) note "架构：$archs 单架构" ;;
    esac
  fi
  if [ -f "$CONTENTS/Resources/${ICON_NAME}.icns" ]; then
    ok "图标：Contents/Resources/${ICON_NAME}.icns（$(wc -c <"$CONTENTS/Resources/${ICON_NAME}.icns") B，$(file -b "$CONTENTS/Resources/${ICON_NAME}.icns" | cut -c1-60)）"
  else
    warn "图标：无 ${ICON_NAME}.icns（组装时因工具缺失/生成失败跳过；Finder 显示系统默认图标）"
  fi
  ok "Info.plist 关键字段："
  note "  CFBundleIdentifier         = $(plutil -extract CFBundleIdentifier raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  note "  CFBundleName               = $(plutil -extract CFBundleName raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  note "  CFBundleExecutable         = $(plutil -extract CFBundleExecutable raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  note "  CFBundlePackageType        = $(plutil -extract CFBundlePackageType raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  note "  CFBundleShortVersionString = $(plutil -extract CFBundleShortVersionString raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  note "  CFBundleIconFile           = $(plutil -extract CFBundleIconFile raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  note "  NSHighResolutionCapable    = $(plutil -extract NSHighResolutionCapable raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  note "  CFBundleDocumentTypes[0]   = $(plutil -extract CFBundleDocumentTypes.0.CFBundleTypeName raw "$CONTENTS/Info.plist" 2>/dev/null || true) / .$(plutil -extract CFBundleDocumentTypes.0.CFBundleTypeExtensions.0 raw "$CONTENTS/Info.plist" 2>/dev/null || true) / $(plutil -extract CFBundleDocumentTypes.0.CFBundleTypeRole raw "$CONTENTS/Info.plist" 2>/dev/null || true) / $(plutil -extract CFBundleDocumentTypes.0.LSHandlerRank raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  if command -v codesign >/dev/null 2>&1; then
    sign_out="$(codesign -dv "$APP" 2>&1 || true)"
    case "$sign_out" in
      *"not signed at all"*) ok "codesign 探测：未签名（本脚本不签名/不公证的预期结果）" ;;
      *) note "codesign 探测：$(printf '%s' "$sign_out" | head -1)" ;;
    esac
  fi
  note ".mta 双击：CFBundleDocumentTypes 已注册（Finder 会把 Matia 列为候选打开方式）；"
  note "  但壳未接 Apple Event，双击会启动 Matia 而**不保证自动打开文件**；请用「文件 → 打开」/ --open / 拖指定路径。"
  note "冒烟自检：$CONTENTS/MacOS/matia-desktop --smoke-test"
  note "双击打开：Finder 右键 → 打开（首次 Gatekeeper 会拦一次；未签名属预期）"
}

run_smoke() {
  say "冒烟自检（.app 内启动器路径）"
  local log
  log="$(mktemp "${TMPDIR:-/tmp}/matia-app-smoke.XXXXXX")"
  if "$CONTENTS/MacOS/matia-desktop" --smoke-test >"$log" 2>&1; then
    ok "smoke-test 通过（exit 0）"
    grep -E '^(pages|glyphs|layout|raster|ui ink|png|SMOKE)' "$log" | sed 's/^/     /' || true
  else
    note "最近 20 行输出："
    tail -20 "$log" | sed 's/^/     /'
    die "smoke-test 失败（完整日志：${log}）"
  fi
}

main() {
  parse_args "$@"
  VERSION="$(read_version)"
  [ -n "$VERSION" ] || die "读不到 Cargo.toml [workspace.package] version（CFBundleShortVersionString 必须有一个版本源）"

  preflight

  if [ "$CHECK_ONLY" -eq 1 ]; then
    say "计划（--check-only 不执行构建）"
    plan
    probe_bundle
    say "结果"
    ok "check-only 通过：工具链 / Info.plist 模板（含 .mta 关联与图标字段）/ 字体（sha256）/ 样张 / 图标工具 / universal 可行性均就绪；未构建"
    return 0
  fi

  probe_bundle
  local tdir
  tdir="$(target_dir)"
  if [ "$SKIP_BUILD" -eq 1 ]; then
    if [ "$UNIVERSAL" -eq 1 ] && [ -x "$tdir/$PROFILE/${EXECUTABLE}-universal" ]; then
      UNIVERSAL_OK=1
      BUILT_BIN="$tdir/$PROFILE/${EXECUTABLE}-universal"
      ok "复用已有 universal 二进制（--skip-build）：${BUILT_BIN}"
    elif [ -x "$tdir/$PROFILE/$EXECUTABLE" ]; then
      BUILT_BIN="$tdir/$PROFILE/$EXECUTABLE"
      if [ "$UNIVERSAL" -eq 1 ]; then
        warn "指定了 --universal 但复用二进制不是 universal → 用已有单架构二进制（不静默）"
      fi
      ok "复用已有二进制（--skip-build）：${BUILT_BIN}"
    else
      die "--skip-build 但二进制不存在：$tdir/$PROFILE/${EXECUTABLE}（或 ${EXECUTABLE}-universal）"
    fi
  elif [ "$UNIVERSAL" -eq 1 ]; then
    build_universal
  else
    build_binary
  fi
  assemble
  probe_bundle
  if [ "$RUN_SMOKE" -eq 1 ]; then
    run_smoke
  fi

  say "完成"
  note "产物：$APP"
  if [ "$UNIVERSAL" -eq 1 ] && [ "$UNIVERSAL_OK" -eq 1 ]; then
    note "架构：universal（arm64 + x86_64，lipo 合并）"
  elif [ "$UNIVERSAL" -eq 1 ]; then
    warn "架构：非 universal（已降级为 $(uname -m) 单架构；原因：${UNIVERSAL_DEGRADE_REASON:-未知}）"
  else
    note "架构：$(uname -m) 单架构（要通用二进制加 --universal）"
  fi
  if [ -f "$CONTENTS/Resources/${ICON_NAME}.icns" ]; then
    note "图标：AppIcon.icns 已生成"
  else
    note "图标：未生成（工具缺失/失败，优雅跳过；应用显示系统默认图标）"
  fi
  note "文件关联：CFBundleDocumentTypes 已注册 .mta；壳未接 Apple Event → Finder 双击可能只启动不打开（见脚本头注释与 docs）"
  note "终端启动：open \"$APP\"   或   \"$CONTENTS/MacOS/matia-desktop\""
  note "双击：Finder 右键 → 打开（未签名/未公证，首次 Gatekeeper 会拦一次）"
  note "人工验收：$ROOT/docs/dev/manual-acceptance.md（10 条）"
}

main "$@"
