#!/usr/bin/env bash
# 「已知未实现」台账的完整性检查（xfail-strict 的 strict 那一半）。
# 若某条目已经实现却还挂在台账里 → 红。这是防止它变成永久豁免的唯一机制。
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT"
KM="tools/known-missing.txt"
fails=0
red() { echo "  ❌ $1"; fails=$((fails+1)); }

[ -f "$KM" ] || { echo "FAIL: 缺少 $KM"; exit 1; }

# 现有测试名单（构建失败时不算失败，交给别的门报）
LIST="$(cargo test --workspace --all-features -- --list 2>/dev/null | sed -n 's/: test$//p' | sort -u)"
HAVE_LIST=1
[ -z "$LIST" ] && HAVE_LIST=0

# 清单里出现的测试名
IN_LIST="$(grep -rhoE '（(test_[a-z0-9_]+)）' docs/verify/*.verify.md 2>/dev/null | tr -d '（）' | sort -u)"

n=0
while IFS=$'\t' read -r name td reason; do
  case "$name" in ''|'#'*) continue;; esac
  n=$((n+1))
  # 1) 必须真的有这一条
  grep -qxF "$name" <<< "$IN_LIST" || red "$name 不在 docs/verify/ 里（幽灵条目）"
  # 2) 已实现的必须删掉
  if [ "$HAVE_LIST" = 1 ] && grep -qxF "$name" <<< "$LIST"; then
    red "$name 已实现，请从 $KM 删除（否则它会变成永久豁免）"
  fi
  # 3) TD 编号必须真实存在
  grep -q "^## ${td}" docs/tech-debt.md || red "$name 引用的 ${td} 在 docs/tech-debt.md 里不存在"
done < "$KM"

echo "已知未实现台账：$n 条（其中已实现应删 $fails 条）"
if [ "$fails" -gt 0 ]; then
  echo "❌ 台账不自洽：$fails 项"
  exit 1
fi
echo "✅ 台账自洽：无幽灵、无已实现残留、TD 编号齐全"
