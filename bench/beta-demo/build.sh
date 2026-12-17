#!/usr/bin/env bash
# H-15 内测演示一键构建：
#   1) 生成 demo.mta + anim.json（可复现：固定时间戳 + STORE + zlib 9）
#   2) 一次排版导出 PDF / SVG / HTML / 演示播放页 / 交互定义（三态产物）
#   3) 从同一份 demo.mta 通过桌面 ABI 导出并校验离线 .mdeck
#
# 产物目录：out/beta（可用 EXPORT_DIR 覆盖）
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
OUT="${EXPORT_DIR:-out/beta}"
FONT="${FONT:-assets/fonts/SourceHanSerifSC-Regular.otf}"
mkdir -p "$OUT"

python3 bench/beta-demo/make_demo.py
cargo run -q -p matia-cli -- build bench/beta-demo/demo.mta \
  -o "$OUT" --format pdf,svg,html,player,interactions --font "$FONT"
cargo run -q -p matia-abi --example export_mdeck -- \
  bench/beta-demo/demo.mta "$OUT/demo.mdeck"

echo "产物："
ls -1 "$OUT" | sed 's/^/  /'
