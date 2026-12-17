#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
#
# 从 macOS/Linux 远程触发 Windows 真机本地构建（H-23 本地化）
# ============================================================================
# 一步完成：
#   1) 用 tar 把当前仓库同步到 Windows 的 C:\matia-work\matia-editor（不复制 .git/target/
#      flutter/build/.dart_tool/dist/.autopilot，保留未跟踪的 docs/beta 与 assets/fonts）；
#   2) 经 SSH 在 Windows 上跑 scripts/build-windows-local.ps1（工具链/缓存在 C 盘 NVMe）；
#   3) 把 dist/Matia-Windows-<stamp>-<sha>.zip（及 .sha256）scp 回本机 dist/。
#
# 前置（一次性）：
#   - 本机 SSH 配置里有 Host matia-win（见 packaging/README.md "Windows 本地构建"），
#     或 --host 指定别名；需要已配置密钥登录，不允许把密码写进仓库。
#   - Windows 上已装 VS Build Tools + C:\matia-toolchains\{flutter,cargo,rustup}。
#
# 用法：
#   bash scripts/remote-windows-build.sh
#   bash scripts/remote-windows-build.sh --host matia-win --sha fa186f3 --stamp 20261217
#   bash scripts/remote-windows-build.sh --no-sync     只重跑 Windows 构建（不重新同步仓库）
# ============================================================================
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HOST="${MATIA_WIN_HOST:-matia-win}"
REMOTE_REPO="${MATIA_WIN_REPO:-C:/matia-work/matia-editor}"
REMOTE_TOOLCHAINS="${MATIA_WIN_TOOLCHAINS:-C:/matia-toolchains}"
REMOTE_CACHE="${MATIA_WIN_CACHE:-C:/matia-cache}"
NO_SYNC=0

usage() {
    sed -n '8,27p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --host)    HOST="${2:?--host 需要参数}"; shift 2 ;;
        --sha)     SHA="${2:?--sha 需要参数}"; shift 2 ;;
        --stamp)   STAMP="${2:?--stamp 需要参数}"; shift 2 ;;
        --no-sync) NO_SYNC=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "未知参数：$1（--help 看用法）" >&2; exit 2 ;;
    esac
done

SHA="${SHA:-$(git -C "$ROOT" rev-parse --short HEAD 2>/dev/null || echo nogit)}"
STAMP="${STAMP:-$(date +%Y%m%d)}"
ZIP_NAME="Matia-Windows-${STAMP}-${SHA}.zip"

say() { printf '\033[1;36m==> %s\033[0m\n' "$*"; }
die()  { printf '\033[1;31m[FAIL]\033[0m %s\n' "$*" >&2; exit 1; }
ok() { printf '  ✅ %s\n' "$*"; }
note() { printf '     %s\n' "$*"; }

[ -f "$ROOT/Cargo.toml" ] || die "不在 Matia 仓库：$ROOT"
command -v ssh >/dev/null || die "缺少 ssh"
command -v scp >/dev/null || die "缺少 scp"
command -v tar >/dev/null || die "缺少 tar"

say "检查 Windows 主机 $HOST 可连通"
ssh -o BatchMode=yes -o ConnectTimeout=10 "$HOST" \
  'powershell -NoProfile -Command "Write-Output OK"' >/dev/null \
  || die "SSH 连接失败：${HOST}（检查 ~/.ssh/config 与密钥；不要用密码）"

# Transfer the same pinned Windows archive used by the local packager.
source "$ROOT/scripts/package-python-runtime.sh"
python_runtime_input x86_64-pc-windows-msvc
fetch_python_archive

if [ "$NO_SYNC" -eq 0 ]; then
    say "同步仓库到 ${HOST}:${REMOTE_REPO}（排除 .git/target/flutter 构建产物）"
    ssh "$HOST" "powershell -NoProfile -Command \"New-Item -ItemType Directory -Force -Path '$REMOTE_REPO' | Out-Null\""
    # Windows 侧用系统自带 bsdtar 解 tar 流；C 盘路径无空格，避免引号转义。
    COPYFILE_DISABLE=1 tar -C "$ROOT" -cf - \
        --exclude .git \
        --exclude .autopilot \
        --exclude target \
        --exclude out \
        --exclude dist \
        --exclude 'flutter/build' \
        --exclude 'flutter/.dart_tool' \
        --exclude .DS_Store \
        . | ssh "$HOST" "C:/Windows/System32/tar.exe -xf - -C $REMOTE_REPO"
fi

say "同步经 SHA-256 校验的包内 CPython 到 Windows 缓存"
ssh "$HOST" "powershell -NoProfile -Command \"New-Item -ItemType Directory -Force -Path '$REMOTE_CACHE/python' | Out-Null\""
if ! ssh "$HOST" "powershell -NoProfile -Command \"\$p = '$REMOTE_CACHE/python/$PYTHON_ASSET'; if ((Test-Path -LiteralPath \$p) -and ((Get-FileHash -LiteralPath \$p -Algorithm SHA256).Hash -eq '$PYTHON_SHA256')) { exit 0 }; exit 1\""; then
    REMOTE_ARCHIVE="$REMOTE_CACHE/python/$PYTHON_ASSET"
    REMOTE_DOWNLOAD="$REMOTE_ARCHIVE.transfer.$$"
    scp "$PYTHON_ARCHIVE" "$HOST:$REMOTE_DOWNLOAD"
    ssh "$HOST" "powershell -NoProfile -Command \"\$ErrorActionPreference = 'Stop'; Move-Item -Force -LiteralPath '$REMOTE_DOWNLOAD' -Destination '$REMOTE_ARCHIVE'\""
fi

say "在 Windows 上构建 Flutter + Rust + 打包（工具链/缓存在 C 盘 NVMe，受保护目录不碰）"
ssh "$HOST" "powershell -NoProfile -ExecutionPolicy Bypass -File $REMOTE_REPO/scripts/build-windows-local.ps1 -RepoRoot $REMOTE_REPO -ToolchainsRoot $REMOTE_TOOLCHAINS -CacheRoot $REMOTE_CACHE -OutDir $REMOTE_REPO/dist -Sha $SHA -Stamp $STAMP"

say "回传产物到本机 dist/"
mkdir -p "$ROOT/dist"
scp "$HOST:$REMOTE_REPO/dist/$ZIP_NAME" "$ROOT/dist/"
scp "$HOST:$REMOTE_REPO/dist/$ZIP_NAME.sha256" "$ROOT/dist/" 2>/dev/null || true

say "完成：$ROOT/dist/$ZIP_NAME"
ls -lh "$ROOT/dist/$ZIP_NAME"
if [ -f "$ROOT/dist/$ZIP_NAME.sha256" ]; then
    cat "$ROOT/dist/$ZIP_NAME.sha256"
fi
