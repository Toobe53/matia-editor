#!/usr/bin/env bash
# 视觉基线人工批准（ADR-0005）——【只有人能跑，CI 不许调用】
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

DOC="${1:-}"
case "$DOC" in
  b1|b2|b3) ;;
  *) echo "用法：bless-baseline.sh b1|b2|b3"; exit 2 ;;
esac

SRC="out/$DOC"
DST="baselines/desktop/$DOC"
[ -d "$SRC" ] || { echo "FAIL: 找不到候选图目录 ${SRC}（先跑 build + pdftoppm）"; exit 1; }

echo "即将用 $SRC 覆盖 $DST"
echo "请逐页看图确认（这一步是 ADR-0005 的唯一人工环节）"
printf '确认？输入 yes：'
read -r ok
[ "$ok" = "yes" ] || { echo "已取消"; exit 1; }

mkdir -p "$DST"
rsync -a --delete "$SRC/" "$DST/"
{
  echo "# 基线镜像：${BASELINE_IMAGE_TAG}（由 docker/visual/Dockerfile 决定）"
  find "$DST" -type f \( -name '*.png' -o -name '*.pgm' \) -print0 \
    | sort -z | xargs -0 shasum -a 256
} > baselines/MANIFEST.sha256.tmp
grep -v -E "^[0-9a-f]{64}" baselines/MANIFEST.sha256 > baselines/MANIFEST.notes.tmp 2>/dev/null || true
{
  cat baselines/MANIFEST.notes.tmp 2>/dev/null || true
  grep -v -F "$DST" baselines/MANIFEST.sha256 2>/dev/null | grep -E "^[0-9a-f]{64}" || true
  grep -E "^[0-9a-f]{64}" baselines/MANIFEST.sha256.tmp
} | sort -u > baselines/MANIFEST.sha256
rm -f baselines/MANIFEST.sha256.tmp baselines/MANIFEST.notes.tmp
echo "已更新 $DST 与 baselines/MANIFEST.sha256，请一并提交"
