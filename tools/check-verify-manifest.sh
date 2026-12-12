#!/usr/bin/env bash
# G5b：「清单条目只能增不能删」的强制检查。
#
# 原来的 G5（check-verify-list.sh）只做一件事：清单里的测试名在 cargo test --list 里存在。
# 于是「删掉一条清单 + 删掉对应测试」是**自洽的**：门照样绿，验证项凭空消失。
# 本脚本用一份锁文件把条目名钉住：删条目 = 失败，除非同时改锁文件（改锁文件要过 review）。
#
# 用法：
#   bash tools/check-verify-manifest.sh          # 检查（CI 用）
#   bash tools/check-verify-manifest.sh --bless  # 生成/更新锁文件（只允许新增条目）
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

MANIFEST="tools/verify-manifest.lock"
LIST_DIR="${LIST_DIR:-docs/verify}"

# 条目名 + 它来自哪个文件（删条目、改文件名都会被发现）
entries() {
  grep -rEo '[（(]test_[a-z0-9_]+[）)]' "$LIST_DIR"/*.verify.md 2>/dev/null \
    | sed -E 's#^([^:]+):.*[（(](test_[a-z0-9_]+)[）)].*$#\2\t\1#' \
    | sort -u
}

if [ "${1:-}" = "--bless" ]; then
  entries > "$MANIFEST"
  echo "已写入 ${MANIFEST}（$(wc -l < "$MANIFEST" | tr -d ' ') 条）"
  echo "提醒：只能新增行。删行必须在 PR 里附 ADR。"
  exit 0
fi

[ -f "$MANIFEST" ] || {
  echo "FAIL: 缺少 ${MANIFEST}（先跑 bash tools/check-verify-manifest.sh --bless）"
  exit 1
}

TMP="$(mktemp)"; trap 'rm -f "$TMP"' EXIT
entries > "$TMP"

# 锁里有、现在没有 → 条目被删（或测试被删/改名）
DELETED="$(comm -23 <(sort -u "$MANIFEST") <(sort -u "$TMP") || true)"
ADDED="$(comm -13 <(sort -u "$MANIFEST") <(sort -u "$TMP") || true)"

RC=0
if [ -n "$DELETED" ]; then
  echo "❌ 清单条目被删除（G5 不允许，删条需 ADR）："
  echo "$DELETED" | sed 's/^/    - /'
  RC=1
fi
if [ -n "$ADDED" ]; then
  echo "ℹ 新增条目（同步锁文件后 CI 才过）："
  echo "$ADDED" | sed 's/^/    + /'
  RC=1
fi
if [ "$RC" -eq 0 ]; then
  echo "✅ G5b 通过：$(wc -l < "${MANIFEST}" | tr -d ' ') 条清单与锁文件一致"
fi
exit "$RC"
