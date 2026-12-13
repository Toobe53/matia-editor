#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
#
# 构建 macOS .app（v0：不签名 / 不公证）
# =====================================
#
# 产物（out/Matia.app）：
#   Contents/MacOS/matia-desktop              启动器（bash wrapper，+x）
#   Contents/Resources/matia-desktop-bin      cargo build 出的真二进制
#   Contents/Resources/assets/fonts/*.otf     字体（OFL，随 .app 分发）
#   Contents/Resources/bench/a10-minimal/book.mta  双击启动时的默认样张
#   Contents/Info.plist                       CFBundleIdentifier=com.matia.editor …
#
# 为什么要启动器（不改 src）
# --------------------------
# crates/matia-desktop/src/main.rs 把默认字体/默认样张钉成 **cwd 相对路径**：
#   DEFAULT_FONT = "assets/fonts/SourceHanSerifSC-Regular.otf"
#   DEFAULT_DOC  = "bench/a10-minimal/book.mta"
# Finder 双击 .app 时进程 cwd 通常是 "/"，直接跑二进制会读不到字体（MT-3001）。
# 壳层**没有** MATIA_FONT_DIR 之类的字体路径环境变量（已 grep：只有插件目录的
# MATIA_PLUGIN_DIR），本任务又不许改 src，所以用 Contents/MacOS/matia-desktop 启动器：
#   1. 用户没显式给 --font / --open 时，补**绝对路径**指向 Resources 里的字体/样张；
#   2. cwd 切到可写工作目录，让冒烟截图（out/i1/smoke.png）与崩溃恢复 journal
#      （`.<名>.matia-journal`，写在文档同目录）落在用户目录，**不污染 .app 包**；
#   3. 把用户命令行里的相对路径参数换算成相对用户原 cwd 的绝对路径（cd 前后语义一致）。
# 启动器源码见下方 `render_launcher()`（单引号 heredoc，不做变量展开）。
#
# 用法
# ----
#   bash scripts/build-macos-app.sh --check-only   # 只体检（工具链/Info.plist 模板/字体/样张），不构建
#   bash scripts/build-macos-app.sh                # release 构建 + 组装（约 1–10 分钟，取决于 target 是否热）
#   bash scripts/build-macos-app.sh --debug        # debug 构建变体（构建快、体积大；产物路径同 out/Matia.app）
#   bash scripts/build-macos-app.sh --skip-build   # 复用已有二进制，只重新组装
#   bash scripts/build-macos-app.sh --smoke        # 组装后跑 .app 内启动器的 --smoke-test
#
# 环境变量
#   CARGO_TARGET_DIR   独立 target（并行开发：target/<你的名字>，见 AGENTS.md「并行开发时」）
#   MATIA_APP_WORKDIR  .app 运行期工作目录（启动器读；默认 ~/Library/Application Support/Matia/run）
#
# 非目标（v0 明确不做）
#   - 不签名、不公证：首次打开需 Finder 右键 → 打开（Gatekeeper 未签名提示，见文末输出）
#   - 不做 universal 二进制：只构建本机架构（跨架构需两套 --target + lipo）
#   - 不注册 .mta 文件关联：壳没有处理 Finder「用 Matia 打开」的 Apple Event 入口
#   - 无 app 图标（assets 里没有 .icns）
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

CHECK_ONLY=0
PROFILE="release"
SKIP_BUILD=0
RUN_SMOKE=0
FONT_COUNT=0
FONT_BYTES=0

if [ -t 1 ]; then
  C_HEAD=$'\033[1m'
  C_OK=$'\033[32m'
  C_BAD=$'\033[31m'
  C_OFF=$'\033[0m'
else
  C_HEAD=''
  C_OK=''
  C_BAD=''
  C_OFF=''
fi

say()  { printf '\n%s== %s ==%s\n' "$C_HEAD" "$1" "$C_OFF"; }
ok()   { printf '  %s✅%s %s\n' "$C_OK" "$C_OFF" "$1"; }
note() { printf '     %s\n' "$1"; }
die()  { printf '  %s❌%s %s\n' "$C_BAD" "$C_OFF" "$1" >&2; exit 1; }

usage() {
  sed -n '29,47p' "$0" | sed -e 's/^# \{0,1\}//'
}

parse_args() {
  for arg in "$@"; do
    case "$arg" in
      --check-only) CHECK_ONLY=1 ;;
      --debug) PROFILE="debug" ;;
      --skip-build) SKIP_BUILD=1 ;;
      --smoke) RUN_SMOKE=1 ;;
      -h|--help) usage; exit 0 ;;
      *) usage >&2; printf '  %s\n' "❌ 未知参数：${arg}（只接受 --check-only / --debug / --skip-build / --smoke / --help）" >&2; exit 2 ;;
    esac
  done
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
# cwd 通常是 "/"，直接跑二进制会 MT-3001 读不到字体。本启动器不改 src，只做三件事：
#   1. 用户没显式给 --font / --open 时，补绝对路径（Resources 里的字体 / 可写样张副本）；
#   2. cwd 切到可写工作目录（默认 ~/Library/Application Support/Matia/run），让冒烟截图
#      out/i1/smoke.png 与崩溃恢复 journal（.<名>.matia-journal，写在文档同目录）
#      不写进 .app 包；可用 MATIA_APP_WORKDIR 覆盖；
#   3. 把命令行里的相对路径参数换算成相对用户原 cwd 的绝对路径（cd 前后语义一致）。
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
      # 位置参数 = 文档路径（main.rs 的 Args::parse）
      HAVE_DOC=1
      ARGS+=("$(abs_path "$a")")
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
    "CFBundleShortVersionString:$VERSION"; do
    key="${pair%%:*}"
    want="${pair#*:}"
    got="$(plutil -extract "$key" raw "$tmp/Info.plist" 2>/dev/null || true)"
    [ "$got" = "$want" ] || die "Info.plist 模板 $key = \"$got\"，期望 \"$want\""
    ok "Info.plist $key = $want"
  done
  got="$(plutil -extract NSHighResolutionCapable raw "$tmp/Info.plist" 2>/dev/null || true)"
  [ "$got" = "true" ] || die "Info.plist 模板 NSHighResolutionCapable = \"$got\"，期望 true"
  ok "Info.plist NSHighResolutionCapable = true"
  rm -rf "$tmp"
}

preflight() {
  say "1/4 环境与工具链"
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
  ok "磁盘可用 $avail_mb MB（release 构建 target 约 1.5–2 GB；已有 target 时只增量）"
  local tdir
  tdir="$(target_dir)"
  ok "CARGO_TARGET_DIR=${tdir}（$(if [ -d "$tdir" ]; then printf '已存在'; else printf '尚不存在'; fi)）"

  say "2/4 Info.plist 模板"
  check_plist_template

  say "3/4 字体与样张"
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

  say "4/4 版本与产物路径"
  ok "CFBundleShortVersionString=${VERSION}（来源：Cargo.toml [workspace.package]）"
  ok "产物：$APP"
  ok "架构：本机 $(uname -m) 单架构（不构建 universal）"
}

# ---------------------------------------------------------------- 计划 / 构建 / 组装

plan() {
  local flag label
  flag="$(build_cargo_flag)"
  if [ "$PROFILE" = "release" ]; then label="release"; else label="debug"; fi
  note "构建（$label 档）："
  note "  ( cd $ROOT && CARGO_TARGET_DIR=$(target_dir) cargo build $flag -p $EXECUTABLE )"
  note "组装："
  note "  rm -rf $APP"
  note "  mkdir -p $CONTENTS/MacOS $CONTENTS/Resources/assets/fonts $CONTENTS/Resources/bench/a10-minimal"
  note "  install -m 0755 $(target_dir)/$PROFILE/$EXECUTABLE $CONTENTS/Resources/matia-desktop-bin"
  note "  cp assets/fonts/*.otf + FONTS.md + SHA256SUMS → $CONTENTS/Resources/assets/fonts/"
  note "  cp bench/a10-minimal/book.mta → $CONTENTS/Resources/bench/a10-minimal/"
  note "  生成 $CONTENTS/Info.plist（上面的模板，plutil 校验）"
  note "  生成 $CONTENTS/MacOS/matia-desktop（启动器：绝对 --font/--open + 切可写工作目录）"
  note "  写 $CONTENTS/PkgInfo（APPL????）"
  note "产物路径（构建后）：$APP"
  note "运行期工作目录（启动器默认）：~/Library/Application Support/Matia/run（MATIA_APP_WORKDIR 可覆盖）"
}

build_binary() {
  say "构建 ${EXECUTABLE}（${PROFILE}）"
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
  ok "二进制：$tdir/$PROFILE/${EXECUTABLE}（$(( $(wc -c <"$tdir/$PROFILE/$EXECUTABLE") / 1048576 )) MB，耗时 $((end - start))s）"
}

assemble() {
  say "组装 .app"
  local tdir f
  tdir="$(target_dir)"
  local bin="$tdir/$PROFILE/$EXECUTABLE"

  rm -rf "$APP"
  mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Resources/assets/fonts" "$CONTENTS/Resources/bench/a10-minimal"

  install -m 0755 "$bin" "$CONTENTS/Resources/matia-desktop-bin"
  ok "Contents/Resources/matia-desktop-bin（真二进制，$(wc -c <"$bin") B）"

  for f in "$FONT_DIR"/*.otf; do
    [ -e "$f" ] || continue
    cp -p "$f" "$CONTENTS/Resources/assets/fonts/"
  done
  cp -p "$FONT_DIR/FONTS.md" "$FONT_DIR/SHA256SUMS" "$CONTENTS/Resources/assets/fonts/"
  ok "Contents/Resources/assets/fonts/（$FONT_COUNT 个 .otf + FONTS.md 许可证说明 + SHA256SUMS）"

  cp -p "$SAMPLE_DOC" "$CONTENTS/Resources/bench/a10-minimal/book.mta"
  ok "Contents/Resources/bench/a10-minimal/book.mta（双击默认样张）"

  render_plist >"$CONTENTS/Info.plist"
  plutil -lint "$CONTENTS/Info.plist" >/dev/null || die "写出的 Info.plist 不合法"
  render_pkginfo >"$CONTENTS/PkgInfo"
  ok "Contents/Info.plist（plutil -lint 通过；CFBundleIdentifier=${BUNDLE_ID}，v${VERSION}）"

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
    note "  $CONTENTS/Resources/matia-desktop-bin     真二进制"
    note "  $CONTENTS/Resources/assets/fonts/         $FONT_COUNT 个 .otf"
    note "  $CONTENTS/Info.plist                      $BUNDLE_ID / v$VERSION"
    return 0
  fi

  local total bin_size fonts_size bin_file lipo_out sign_out
  total="$(du -sh "$APP" | awk '{print $1}')"
  bin_size="$(du -sh "$CONTENTS/Resources/matia-desktop-bin" 2>/dev/null | awk '{print $1}')"
  fonts_size="$(du -sh "$CONTENTS/Resources/assets/fonts" 2>/dev/null | awk '{print $1}')"
  ok "路径：$APP"
  ok "体积：${total}（真二进制 ${bin_size}，字体目录 ${fonts_size}）"
  bin_file="$(file -b "$CONTENTS/Resources/matia-desktop-bin")"
  ok "file：$bin_file"
  if command -v lipo >/dev/null 2>&1; then
    lipo_out="$(lipo -info "$CONTENTS/Resources/matia-desktop-bin" 2>/dev/null | tail -1)"
    ok "lipo -info：$lipo_out"
  fi
  ok "Info.plist 关键字段："
  note "  CFBundleIdentifier        = $(plutil -extract CFBundleIdentifier raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  note "  CFBundleName              = $(plutil -extract CFBundleName raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  note "  CFBundleExecutable        = $(plutil -extract CFBundleExecutable raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  note "  CFBundlePackageType       = $(plutil -extract CFBundlePackageType raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  note "  CFBundleShortVersionString= $(plutil -extract CFBundleShortVersionString raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  note "  NSHighResolutionCapable   = $(plutil -extract NSHighResolutionCapable raw "$CONTENTS/Info.plist" 2>/dev/null || true)"
  if command -v codesign >/dev/null 2>&1; then
    sign_out="$(codesign -dv "$APP" 2>&1 || true)"
    case "$sign_out" in
      *"not signed at all"*) ok "codesign 探测：未签名（本脚本不签名/不公证的预期结果）" ;;
      *) note "codesign 探测：$(printf '%s' "$sign_out" | head -1)" ;;
    esac
  fi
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
    ok "check-only 通过：工具链 / Info.plist 模板 / 字体（sha256）/ 样张均就绪；未构建"
    return 0
  fi

  probe_bundle
  if [ "$SKIP_BUILD" -eq 1 ]; then
    [ -x "$(target_dir)/$PROFILE/$EXECUTABLE" ] || die "--skip-build 但二进制不存在：$(target_dir)/$PROFILE/$EXECUTABLE"
    ok "复用已有二进制（--skip-build）"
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
  note "终端启动：open \"$APP\"   或   \"$CONTENTS/MacOS/matia-desktop\""
  note "双击：Finder 右键 → 打开（未签名/未公证，首次 Gatekeeper 会拦一次）"
  note "人工验收：docs/dev/manual-acceptance.md（10 条）"
}

main "$@"
