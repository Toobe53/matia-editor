#!/usr/bin/env bash
# G5：必须验证清单门（ADR-0013）
# 规则：docs/verify/*.verify.md 里列出的每个测试名，必须在 cargo test --list 里存在。
#       清单条目只能增不能删（删条需 ADR）。
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

LIST_DIR="${LIST_DIR:-docs/verify}"
VERBOSE="${1:-}"

[ -d "$LIST_DIR" ] || { echo "FAIL: 找不到清单目录 $LIST_DIR"; exit 1; }

LISTED_FILE="$(mktemp)"
cat "$LIST_DIR"/*.verify.md 2>/dev/null \
  | grep -oE '[（(]test_[a-z0-9_]+[）)]' \
  | tr -d '()（）' \
  | sort -u > "$LISTED_FILE"

if [ ! -s "$LISTED_FILE" ]; then
  echo "FAIL: 清单里没有解析到任何测试名（文件格式应为 `- [ ] 说明（test_xxx）`）"
  exit 1
fi

# 已实现的测试（cargo test --list 输出形如 `line::tests::test_foo: test`）
AVAILABLE="$(mktemp)"
trap 'rm -f "$AVAILABLE" "$LISTED_FILE"' EXIT
if ! cargo test --workspace --all-features -- --list 2>/dev/null | grep -oE 'test_[a-z0-9_]+' | sort -u > "$AVAILABLE"; then
  echo "FAIL: 无法枚举测试（cargo test --list 失败）"
  exit 1
fi

MISSING=0
KNOWN=0
while IFS= read -r t; do
  if ! grep -qx "$t" "$AVAILABLE"; then
    if [ -f tools/known-missing.txt ] && awk -F'\t' -v n="$t" '$1==n{f=1} END{exit !f}' tools/known-missing.txt; then
      echo "  ℹ 已知未实现（台账）：$t"
      KNOWN=$((KNOWN+1))
      continue
    fi
    echo "  ❌ 清单条目缺少对应测试：$t"
    MISSING=$((MISSING+1))
  elif [ "$VERBOSE" = "--verbose" ]; then
    echo "  ✅ $t"
  fi
done < "$LISTED_FILE"

TOTAL=$(wc -l < "$LISTED_FILE" | tr -d ' ')
AVAIL=$(wc -l < "$AVAILABLE" | tr -d ' ')
echo "清单条目 $TOTAL 条，已实现测试 $AVAIL 个，缺失 $MISSING 条（另有 ${KNOWN} 条在已知未实现台账）"
if [ "$MISSING" -gt 0 ]; then
  echo "G5 未通过：清单里有 $MISSING 条没有对应测试"
  exit 1
fi
echo "G5 通过"
