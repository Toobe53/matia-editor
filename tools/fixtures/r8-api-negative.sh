#!/usr/bin/env bash
# R8（公开面登记门 tools/check-code-rules.py 的 R8）的负控制。
#
# ⚠ 编号由来（别和死代码门混淆）：
#   · 规范里的 **R7 指死代码门**（tools/check-dead-code.py，负控制是 tools/fixtures/r7-negative.sh）；
#   · 本规则是**静态规则脚本里的 R8**（tools/check-code-rules.py 跳过 R7、新增项编 R8）。
#   所以本文件叫 r8-api-negative.sh，不叫 r7-*。
#
# 六步，任何一步不符合即退出非 0：
#   1) 基线必须绿，且登记表里有真实条目（防止"空表 = 永远绿"的假门）；
#   2) 往 crates/ 里注入一个**未登记**的 pub fn → 必须红，且点名该函数 + 指向登记表 + 提 CHANGELOG；
#   3) 移除注入 → 必须恢复绿，且不留残渣（crates/ 一个字节都不留）；
#   4) 夹具树：「已登记」必须绿；加入「未登记」必须红，且只报未登记那一个（证明不是"永远红"）；
#   5) 假信号夹具：注释/字符串里写的 "pub fn" 不许被当公开面（证明不假红）；
#   6) 追加到**已有文件**也要抓（证明不是只抓新文件）。
#
# 用法：bash tools/fixtures/r8-api-negative.sh    # 通过 exit 0，失败 exit 1
set -uo pipefail
# 注入探针期间必须持有门禁锁，否则并行者的 check-code-rules 会假红
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"

CHECK=(python3 tools/check-code-rules.py)
PROBE="crates/matia-core/src/__r8_probe.rs"
FIXTURES="tools/fixtures/r8-api"
SURF="$FIXTURES/surface.txt"
TMP="$(mktemp -d)"
OUT="$TMP/out.txt"

cleanup() { rm -f "$PROBE"; rm -rf "$TMP"; }
trap cleanup EXIT INT TERM

fail() { echo "❌ 负控制失败：$1"; exit 1; }

echo "== 1) 基线：仓库当前公开面必须已全部登记 =="
"${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "基线就不绿，门禁自身有问题（先修仓库/基线）"; }
grep -q 'R8 公开面：' "$OUT" || { cat "$OUT"; fail "输出里没有 R8 统计行（规则没跑）"; }
grep -q '新增 0' "$OUT" || { cat "$OUT"; fail "基线里新增数不为 0"; }
n_reg="$(sed -n 's/.*已登记 \([0-9][0-9]*\).*/\1/p' "$OUT" | head -1)"
[ -n "${n_reg:-}" ] && [ "$n_reg" -gt 0 ] || fail "登记表是空的（空表会让 R8 永远绿）"
echo "  ✅ 基线绿，已登记 pub fn：$n_reg 个"

echo "== 2) 注入未登记的 pub fn → 检测器必须报红 =="
cp "$FIXTURES/unregistered.rs" "$PROBE"
if "${CHECK[@]}" >"$OUT" 2>&1; then
  cat "$OUT"; fail "注入未登记 pub fn 后仍然绿（检测器失灵）"
fi
grep -q '❌ R8' "$OUT" || { cat "$OUT"; fail "红了但不是 R8 报的（别的规则抢先）"; }
grep -q 'r8_probe_unregistered' "$OUT" || { cat "$OUT"; fail "报错没点名注入的函数"; }
grep -q '未在 tools/api-surface.txt 登记' "$OUT" || { cat "$OUT"; fail "报错没指向登记表"; }
grep -q 'CHANGELOG' "$OUT" || { cat "$OUT"; fail "报错没提示写 CHANGELOG（STD-A05）"; }
n_err="$(grep -c '❌ R8' "$OUT")"
[ "$n_err" -ge 1 ] || fail "R8 报错行数为 0"
echo "  ✅ 抓到未登记函数（R8 报错 $n_err 行）"
sed -n 's/^  ❌ \(R8 .*__r8_probe\.rs:[0-9]*.*\)$/    → \1/p' "$OUT" | head -3

echo "== 3) 移除后必须恢复绿，且不留残渣 =="
rm -f "$PROBE"
[ ! -e "$PROBE" ] || fail "注入文件删不掉：$PROBE"
"${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "移除后未恢复绿"; }
grep -q '新增 0' "$OUT" || { cat "$OUT"; fail "移除后新增数不为 0"; }
echo "  ✅ 恢复绿；crates/ 无残留文件"
if [ -n "$(git status --porcelain -- "$PROBE" 2>/dev/null)" ]; then
  echo "  ⚠ git 仍报 ${PROBE}（人工看一眼）：$(git status --porcelain -- "${PROBE}")"
fi

echo "== 4) 夹具树：已登记=绿 / 未登记=红 =="
mkdir -p "$TMP/green/matia-probe/src" "$TMP/red/matia-probe/src"
cp "$FIXTURES/registered.rs" "$TMP/green/matia-probe/src/registered.rs"
cp "$FIXTURES/registered.rs" "$TMP/red/matia-probe/src/registered.rs"
cp "$FIXTURES/unregistered.rs" "$TMP/red/matia-probe/src/unregistered.rs"

"${CHECK[@]}" --src-dir "$TMP/green" --api-surface "$SURF" >"$OUT" 2>&1 \
  || { cat "$OUT"; fail "「已登记」夹具应当绿，实际红"; }
grep -q '新增 0' "$OUT" || { cat "$OUT"; fail "「已登记」夹具的新增数不为 0"; }
echo "  ✅ 已登记夹具：绿（新增 0）"

if "${CHECK[@]}" --src-dir "$TMP/red" --api-surface "$SURF" >"$OUT" 2>&1; then
  cat "$OUT"; fail "「未登记」夹具应当红，实际绿"
fi
grep -q 'r8_probe_unregistered' "$OUT" || { cat "$OUT"; fail "没抓到未登记夹具里的函数"; }
if grep -q '❌ R8' "$OUT" && grep '❌ R8' "$OUT" | grep -q 'r8_probe_registered\|r8_probe_method'; then
  cat "$OUT"; fail "把已登记的函数也报了（判定不是按登记表差集）"
fi
echo "  ✅ 未登记夹具：红，且只报未登记那一个"
sed -n 's/^  ❌ \(R8 .*unregistered\.rs:[0-9]*.*\)$/    → \1/p' "$OUT" | head -3

echo "== 5) 假信号：注释/字符串里的 \"pub fn\" 不许当公开面 =="
cp "$FIXTURES/doc_comment_only.rs" "$TMP/green/matia-probe/src/doc_comment_only.rs"
"${CHECK[@]}" --src-dir "$TMP/green" --api-surface "$SURF" >"$OUT" 2>&1 \
  || { cat "$OUT"; fail "注释/字符串里的 pub fn 被判成了新增（假红）"; }
grep -q '新增 0' "$OUT" || { cat "$OUT"; fail "假信号夹具的新增数不为 0"; }
grep -q 'R8 公开面：3 个 pub fn' "$OUT" || { cat "$OUT"; fail "扫到的 pub fn 数不是 3（有幽灵函数混进来了）"; }
for ghost in r8_ghost_in_line_comment r8_ghost_in_block_comment r8_ghost_in_string r8_ghost_in_doc_comment; do
  grep -q "$ghost" "$OUT" && { cat "$OUT"; fail "把注释/字符串里的 $ghost 当成了公开函数"; }
done
echo "  ✅ 3 个真函数、3 个诱饵，只认真的"

echo "== 6) 追加到**已有文件**也要抓（不是只抓新文件）=="
cp -R crates "$TMP/crates-copy"
printf '\n/// R8 负控制：追加到已有文件的未登记 pub fn。\npub fn r8_probe_appended() -> u32 { 4 }\n' \
  >> "$TMP/crates-copy/matia-core/src/layout.rs"
if "${CHECK[@]}" --src-dir "$TMP/crates-copy" --api-surface tools/api-surface.txt >"$OUT" 2>&1; then
  cat "$OUT"; fail "往已有文件追加未登记 pub fn 后仍然绿"
fi
grep -q 'r8_probe_appended' "$OUT" || { cat "$OUT"; fail "追加到已有文件的 pub fn 没被抓到"; }
grep -q 'layout\.rs' "$OUT" || { cat "$OUT"; fail "报错没给出文件定位"; }
echo "  ✅ 追加到 matia-core/src/layout.rs 的 pub fn 被 R8 抓住"
sed -n 's/^  ❌ \(R8 .*r8_probe_appended.*\)$/    → \1/p' "$OUT" | head -2

echo "✅ R8 负控制通过（能红能绿，且红的是对的那一个）"
