#!/usr/bin/env bash
# G6 排版不变量门（ADR-0012 的 typography-probe 落地方案）。
#
# 为什么替换原来的熔断线：
#   原判据「第 6 个月仍排不出一页完整中文 PDF」已经满足 → 永不触发 → 等于没有门。
#   本门的问题是「排得对不对」，每条都有可测量的数：
#     · 行宽误差 ≤ 0.5%（非末行必须填满版心）
#     · 禁则违规 == 0
#     · 至少排出一页，且每块非空
#     · PDF 有文本层（否则不可检索，差分也无从抽取）
#
# 用法：bash tools/gate-g6-typeset.sh
# 退出：0 通过 / 1 未通过（CI 里**不得**写 `|| true`）
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

echo "== G6 · 排版不变量（行宽误差 / 禁则 / 可排性 / 文本层）=="
OUT="$(cargo test -p matia-core --test gate_g6_typeset -- --nocapture 2>&1)"
echo "$OUT" | grep -E "G6 测量值|页数|块数|行数|行宽误差|禁则违规|PDF 文本层|行宽:|禁头:|禁尾:" || true
if echo "$OUT" | grep -q "test result: ok"; then
  echo "✅ G6 通过"
  exit 0
fi
echo "$OUT" | grep -E "G6 未通过|  - " || true
echo "❌ G6 未通过：修排版，不要改阈值（改阈值需 ADR，见 docs/adr/0012-scoped-differential.md）"
exit 1
