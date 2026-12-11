#!/usr/bin/env bash
# 拉取三套 OFL 字体到 assets/fonts/ 并校验 sha256（开工决策 G3 / spike D1）
#
# 注意：macOS 自带 bash 3.2，不支持关联数组，所以用逐个函数调用写法。
# 网络说明：本机屏蔽 github.com 与 raw.githubusercontent.com，
# 但 cdn.jsdelivr.net / registry.npmmirror.com 可达，脚本按顺序尝试。
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT/assets/fonts" || { echo "FAIL: 找不到 assets/fonts"; exit 1; }

try_get() { # $1=目标文件, 其余=候选 URL
  local name="$1"; shift
  if [ -s "$name" ]; then echo "  跳过（已存在）$name"; return 0; fi
  local url
  for url in "$@"; do
    printf "  %-34s " "$name"
    if curl -fL --retry 0 --connect-timeout 6 --max-time 20 -o "$name.part" "$url" 2>/dev/null && [ -s "$name.part" ]; then
      mv "$name.part" "$name"
      echo "ok $(du -h "$name" | cut -f1)  ← $(echo "$url" | cut -c1-52)"
      return 0
    fi
    rm -f "$name.part"
    echo "失败  $(echo "$url" | cut -c1-52)"
  done
  return 1
}

echo "== 连通性探测 =="
if ! curl -sS -o /dev/null --max-time 6 https://raw.githubusercontent.com 2>/dev/null; then
  echo "  ⚠ raw.githubusercontent.com 不可达（本机网络受限）"
  probe_blocked=1
fi
if ! curl -sS -o /dev/null --max-time 6 https://cdn.jsdelivr.net 2>/dev/null; then
  echo "  ⚠ cdn.jsdelivr.net 不可达"
  probe_blocked=1
fi
[ "${probe_blocked:-0}" = "1" ] && echo "  → 将快速失败并给出 npm 镜像方案"

echo
echo "== 拉取字体 =="
fail=0
try_get "SourceHanSerifSC-Regular.otf" \
  "https://github.com/adobe-fonts/source-han-serif/raw/release/SubsetOTF/SC/SourceHanSerifSC-Regular.otf" \
  "https://cdn.jsdelivr.net/gh/adobe-fonts/source-han-serif@release/SubsetOTF/SC/SourceHanSerifSC-Regular.otf" \
  || fail=1

try_get "SourceHanSansSC-Regular.otf" \
  "https://github.com/adobe-fonts/source-han-sans/raw/release/SubsetOTF/SC/SourceHanSansSC-Regular.otf" \
  "https://cdn.jsdelivr.net/gh/adobe-fonts/source-han-sans@release/SubsetOTF/SC/SourceHanSansSC-Regular.otf" \
  || fail=1

try_get "LXGWWenKai-Regular.ttf" \
  "https://github.com/lxgw/LxgwWenKai/releases/download/v1.330/LXGWWenKai-Regular.ttf" \
  || fail=1

echo
if [ "${1:-}" = "--verify" ]; then
  [ -f SHA256SUMS ] && shasum -a 256 -c SHA256SUMS || echo "FAIL: 无 SHA256SUMS"
  exit 0
fi

if ls ./*.otf ./*.ttf >/dev/null 2>&1; then
  shasum -a 256 ./*.otf ./*.ttf 2>/dev/null | sed 's# \./# #' | tee SHA256SUMS
  echo
  echo "把上面的 sha256 填进 FONTS.md 的表格并提交 SHA256SUMS。"
fi

if [ "$fail" -ne 0 ]; then
  cat <<'HINT'

部分字体未能下载。网络受限时可走 npm 镜像（本机实测可达）：

  curl -fL -o /tmp/shs.tgz \
    "https://registry.npmmirror.com/@fontpkg/source-han-serif-sc/-/source-han-serif-sc-2.3.1.tgz"
  mkdir -p /tmp/shs && tar -xzf /tmp/shs.tgz -C /tmp/shs
  find /tmp/shs -name '*Regular*.otf' -path '*SC*' -exec cp {} assets/fonts/ \;

（该包解压约 170MB，只取需要的那个 .otf；拿到后重跑本脚本生成 SHA256SUMS）
HINT
  exit 1
fi
