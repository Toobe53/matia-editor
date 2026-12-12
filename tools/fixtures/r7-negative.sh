#!/usr/bin/env bash
# R7（死代码门）的负控制：故意放一个"无人调用的 pub fn"进去，
# 检测器必须报红；删掉后必须恢复绿。任何一步不符合即退出非 0。
#
# 用法：bash tools/fixtures/r7-negative.sh    # 通过 exit 0，失败 exit 1
set -uo pipefail
# 注入探针期间必须持有门禁锁，否则并行者的 check-code-rules 会假红
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"
TARGET="crates/matia-core/src/__r7_probe.rs"
FIXTURE="tools/fixtures/r7/dead_fn.rs"

cleanup() { rm -f "$TARGET"; }
trap cleanup EXIT

fail() { echo "❌ 负控制失败：$1"; exit 1; }

echo "== 1) 基线：当前仓库应无死代码 =="
python3 tools/check-dead-code.py >/dev/null 2>&1 || fail "基线就不绿，先修仓库"

echo "== 2) 注入无人调用的 pub fn，检测器必须报红 =="
cp "$FIXTURE" "$TARGET"
if python3 tools/check-dead-code.py >/tmp/r7.out 2>&1; then
  echo "  检测器输出："; cat /tmp/r7.out
  fail "注入死代码后仍然绿（检测器失灵）"
fi
grep -q 'orphan_free_function_probe' /tmp/r7.out || fail "没抓到自由函数孤儿"
grep -q 'orphan_method_probe' /tmp/r7.out || fail "没抓到方法孤儿"
echo "  ✅ 两个孤儿都被抓到"

echo "== 3) 移除后必须恢复绿 =="
rm -f "$TARGET"
python3 tools/check-dead-code.py >/dev/null 2>&1 || fail "移除后未恢复绿"

echo "✅ R7 负控制通过（能红能绿）"
