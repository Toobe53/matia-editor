#!/usr/bin/env bash
# G6 排版不变量门（ADR-0012 的 typography-probe 落地方案）。
#
# 为什么替换原来的熔断线：
#   原判据「第 6 个月仍排不出一页完整中文 PDF」已经满足 → 永不触发 → 等于没有门。
#   本门的问题是「排得对不对」，每条都有可测量的数（判定逻辑在
#   crates/matia-core/tests/gate_g6_typeset.rs）：
#     · 每个块除末行外，行宽误差 ≤ 0.5%（宽度从字形位置量，不问布局要数字）
#     · 禁则违规 == 0
#     · 块内行数 ≥ 物理最少行数（ceil(总步进 / 版心宽)）
#     · PDF 有 /Font 与 /ToUnicode（否则不可检索，差分也无从抽取）
#
# 用法：bash tools/gate-g6-typeset.sh
# 退出：0 通过 / 1 未通过（CI 里**不得**写 `|| true`）
#
# 注意：测试是 `#[ignore]` 的（第四条判据在 PDF 文本层落地前预期为红），
# 所以必须显式 `--ignored`；并且**判定不看 `test result: ok`**——
# 被 ignore 的测试同样会打印 `test result: ok. 0 passed; ... 1 ignored`，
# 只看那句话会把"根本没跑"当成"跑过了"。
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

echo "== G6 · 排版不变量（行宽误差 / 禁则 / 可排性 / 文本层）=="

OUT="$(cargo test -p matia-core --test gate_g6_typeset -- --ignored --nocapture 2>&1)"
RC=$?

# 度量原样输出（只做展示，不参与判定）
printf '%s\n' "$OUT" | grep -E '^G6 ' || true

# ---- 判定：三条同时成立才算通过，任何一条都不许被 `|| true` 吃掉 ----
ok=1
[ "$RC" -eq 0 ] || ok=0
printf '%s\n' "$OUT" | grep -q '^G6 判定 PASS' || ok=0
# 证明这个 #[ignore] 测试**真的被执行了**（而不是被跳过）
printf '%s\n' "$OUT" | grep -qE '^test result: ok\. 1 passed' || ok=0

if [ "$ok" -eq 1 ]; then
  echo "✅ G6 通过"
  exit 0
fi

printf '%s\n' "$OUT" | grep -E '^G6 未通过|^error|panicked at|^test result' | head -20 || true
echo "❌ G6 未通过：修排版，不要改阈值（改阈值需 ADR，见 docs/adr/0012-scoped-differential.md）"
echo "   若只有「PDF 缺文本层」这一条红：那是预期的，等字体子集/文本层落地（TD-08）后自动转绿，"
echo "   转绿后请删掉 gate_g6_typeset.rs 的 #[ignore] 并把它加回 make gates。"
exit 1
