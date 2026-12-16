#!/usr/bin/env bash
# H-15 内测演示一键构建：
#   1) 生成 demo.mta + anim.json（可复现：固定时间戳 + STORE + zlib 9）
#   2) 一次排版导出 PDF / SVG / HTML / 演示播放页 / 交互定义（三态产物）
#   3) 从参考播放页样例打包离线 .mdeck（动画域）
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
# 示例用 create_new 写包：重复构建先删旧产物
rm -f "$OUT/demo.mdeck"
cargo run -q -p matia-anim --example demo -- "$OUT/demo.mdeck"

echo "产物："
ls -1 "$OUT" | sed 's/^/  /'
