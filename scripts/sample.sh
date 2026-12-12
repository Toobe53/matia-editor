#!/usr/bin/env bash
# 一键出样张：讲义 PDF + 演示(16:9) + HTML，并栅格化首页供肉眼验收。
# 用法：bash scripts/sample.sh [输入文本] [字体]
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT"
IN="${1:-docs/sample/lesson.txt}"
FONT="${2:-assets/fonts/SourceHanSerifSC-Regular.otf}"
OUT="${EXPORT_DIR:-out/sample}"
mkdir -p "$OUT" docs/sample
[ -f "$IN" ] || { echo "FAIL: 找不到输入 $IN"; exit 2; }
[ -f "$FONT" ] || { echo "FAIL: 找不到字体 $FONT"; exit 2; }

echo "== 讲义（A4）=="
cargo run -q -p matia-cli -- typeset "$IN" --font "$FONT" --outdir "$OUT" || exit 1
echo "== 栅格化（供查看）=="
if command -v pdftoppm >/dev/null 2>&1; then
  pdftoppm -png -r 100 -f 1 -l 1 "$OUT/$(basename "${IN%.txt}").pdf" "$OUT/page" && \
    echo "  已生成 $OUT/page-1.png"
else
  echo "  SKIP: 无 pdftoppm（brew install poppler）"
fi
echo
echo "产物：$OUT/"
ls -1 "$OUT" | sed 's/^/  /'
