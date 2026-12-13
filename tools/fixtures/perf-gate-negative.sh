#!/usr/bin/env bash
# T-056 性能门禁（tools/gate-perf.sh）的**负控制** —— 证明这扇门能红也能绿，
# 而且红是由「阈值判定」造成的（不是测量坏了），绿是真的在阈值之内。
#
# 为什么必须有它：AGENTS.md 硬规则「改/加 tools/ 下的门禁脚本必须配一条负控制——
# 故意造违规，证明它真能红」。性能门禁尤其容易坏成「永远绿」：阈值写宽、
# 解析不到度量时静默跳过、把非零退出吞掉——这三种坏法在正常路径上都看不出来。
#
# 六个用例（任何一步不符即 exit 1；前置条件缺失 exit 2）：
#   a) 正常跑 → exit 0（基线本身是绿的，负控制才有意义）；
#   b) 强制阈值 1 ms → 门 exit 1，且输出**点名**每个超限项（实测 >1 的项必须 FAIL）；
#   c) 边界（≤ 语义；计时无法逐毫秒复现，按 T-056 规格允许的降级口径用 0 与 实测+1 两例）：
#      c1) 强制 0 ms → exit 1（任何 >0 的实测超限必须红）；
#      c2) 强制「本轮实测最大值 + 1」→ exit 0（阈值在实测之上必须绿）；
#   d) 移除强制 → 恢复 exit 0，且 `git status --porcelain` 前后相等（门/夹具无残留）；
#   e) 自证：b 与 d 是**同一条命令、同一棵树**，唯一差别是 MATIA_PERF_LIMIT_MS
#      → 红/绿由阈值钩子决定，且真实实测值 ≠ 强制值 1（两者分得开）；
#   f) 测不出来：字体路径不存在 → exit 2（不静默判绿，也不冒充超限红）。
#
# 用法：bash tools/fixtures/perf-gate-negative.sh
# 依赖：matia-cli（门会定位/构建）、字体资产。并行开发时建议带自己的 CARGO_TARGET_DIR。
set -uo pipefail
# 与其他门禁负控制一致：注入/观测期间持门禁锁，避免并行者的门禁互相干扰。
# 路径：本脚本在 tools/fixtures/，上两级就是仓库根（对照 g6-negative.sh 的写法）。
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"

GATE="tools/gate-perf.sh"
TMP="$(mktemp -d -t matia-perf-gate-negative)"
cleanup() { matia_gate_unlock; rm -rf "$TMP"; }
trap cleanup EXIT INT TERM
fail() { echo "❌ 负控制失败：$1"; exit 1; }

[ -f "$GATE" ] || { echo "❌ 找不到 ${GATE}（负控制对象不存在）" >&2; exit 2; }

# 三个小工具：跑门（带/不带强制、带坏字体）。强制值一律用**单次命令的环境前缀**注入
# （不 export），杀掉这一行就绝不留到后续步骤。
gate_plain() { bash "$GATE" >"$1" 2>&1; }
gate_with_force() { MATIA_PERF_LIMIT_MS="$1" bash "$GATE" >"$2" 2>&1; }
gate_with_bad_font() { MATIA_PERF_FONT="$TMP/no-such-font.otf" bash "$GATE" >"$1" 2>&1; }
# 从门自己的判定行里取实测 ms/页（CLI 原样输出被 "│ " 前缀隔开，不会误取）。
page_of() { sed -n 's/^  page-layout *实测 \([0-9][0-9]*\) ms\/页.*/\1/p' "$1" | head -1; }
export_of() { sed -n 's/^  export-pdf *实测 \([0-9][0-9]*\) ms\/页.*/\1/p' "$1" | head -1; }

STATUS_BEFORE="$(git status --porcelain)"

echo "== T-056 性能门禁负控制（${GATE}）=="
echo "工作区：${ROOT}"
echo

echo "== a) 正常跑：门必须绿 =="
gate_plain "$TMP/a.log"; rc=$?
[ "$rc" -eq 0 ] || { cat "$TMP/a.log"; fail "正常跑不是绿（exit ${rc}）：先修基线，再谈负控制"; }
grep -q '✅ 性能门禁通过' "$TMP/a.log" || { cat "$TMP/a.log"; fail "正常跑没有「✅ 性能门禁通过」"; }
P_A="$(page_of "$TMP/a.log")"
E_A="$(export_of "$TMP/a.log")"
[ -n "$P_A" ] && [ -n "$E_A" ] || { cat "$TMP/a.log"; fail "正常跑没有打印两项「实测 X ms/页 / 上限 Y ms/页」度量行"; }
echo "  ✅ exit 0；page-layout=${P_A} ms/页  export-pdf=${E_A} ms/页"

echo
echo "== b) 强制 1 ms → 门必须 exit 1，且点名每个超限项 =="
gate_with_force 1 "$TMP/b.log"; rc=$?
[ "$rc" -eq 1 ] || { cat "$TMP/b.log"; fail "强制 1 ms 时门 exit=${rc}（要求 1）"; }
grep -q '（负控制：阈值取强制值 1 ms' "$TMP/b.log" \
  || { cat "$TMP/b.log"; fail "门没有打印「（负控制：阈值取强制值…」字样（强制钩子没生效？）"; }
grep -q '❌ 性能门禁未通过' "$TMP/b.log" \
  || { cat "$TMP/b.log"; fail "门红了但没有「❌ 性能门禁未通过」行"; }
P_B="$(page_of "$TMP/b.log")"
E_B="$(export_of "$TMP/b.log")"
[ -n "$P_B" ] && [ -n "$E_B" ] || { cat "$TMP/b.log"; fail "强制 1 ms 跑解析不到实测度量行"; }
# 归因：实测 >1 的项必须各自被点名 FAIL；计数对不上说明漏点名或判错
EXPECT_FAIL=0
[ "$P_B" -gt 1 ] && EXPECT_FAIL=$((EXPECT_FAIL + 1))
[ "$E_B" -gt 1 ] && EXPECT_FAIL=$((EXPECT_FAIL + 1))
[ "$EXPECT_FAIL" -ge 1 ] || fail "真实实测 P=${P_B}、E=${E_B} 都 ≤1 ms/页：强制 1 ms 与真实测量分不开（测量异常）"
FAIL_B="$(grep -cE '^  (page-layout|export-pdf) +实测 [0-9]+ ms/页 / 上限 1 ms/页 +FAIL' "$TMP/b.log")"
[ "$FAIL_B" -eq "$EXPECT_FAIL" ] || { cat "$TMP/b.log"; fail "强制 1 ms：实测 >1 的项数=${EXPECT_FAIL}，但 FAIL 行=${FAIL_B}（点名不全/判错）"; }
echo "  ✅ exit 1；${FAIL_B} 项被点名 FAIL（实测 P=${P_B}、E=${E_B} > 强制 1 ms/页）"

echo
echo "== c) 边界（≤ 语义：强制 0 必红 / 实测+1 必绿；计时不可精确复现，按规格降级口径）=="
gate_with_force 0 "$TMP/c1.log"; rc=$?
[ "$rc" -eq 1 ] || { cat "$TMP/c1.log"; fail "强制 0 ms 期望 exit 1（任何 >0 实测都必须红），实际 ${rc}"; }
P_C1="$(page_of "$TMP/c1.log")"
E_C1="$(export_of "$TMP/c1.log")"
[ -n "$P_C1" ] && [ -n "$E_C1" ] || { cat "$TMP/c1.log"; fail "强制 0 ms 跑解析不到实测度量行"; }
[ "$P_C1" -gt 0 ] || fail "page-layout 实测=0 ms/页：测不出来，强制 0 ms 无法造红"
[ "$E_C1" -gt 0 ] || fail "export-pdf 实测=0 ms/页：测不出来，强制 0 ms 无法造红"
grep -qE '^  (page-layout|export-pdf) +实测 [0-9]+ ms/页 / 上限 0 ms/页 +FAIL' "$TMP/c1.log" \
  || { cat "$TMP/c1.log"; fail "强制 0 ms 红了但没有点名「上限 0 ms/页 FAIL」的项"; }
echo "  ✅ c1：强制 0 ms/页 → exit 1（实测 P=${P_C1}、E=${E_C1} 均 >0，全部点名）"

# 边界绿：阈值 = 上一轮实测最大值 + 1。计时噪声让「等号」本身难以稳定复现，
# 若这一跑撞上波动（实测反而超过强制值），按规格取最新一轮实测最大值+1 重测（最多 3 次）；
# 每次强制值都仍等于「当轮可见实测最大值+1」，判据不变。
MAX_A=$(( P_A > E_A ? P_A : E_A ))
FORCE_ABOVE=$(( MAX_A + 1 ))
attempt=1
while :; do
  gate_with_force "$FORCE_ABOVE" "$TMP/c2.log"; rc=$?
  [ "$rc" -eq 0 ] && break
  P_C2="$(page_of "$TMP/c2.log")"
  E_C2="$(export_of "$TMP/c2.log")"
  if [ "$attempt" -ge 3 ] || [ -z "$P_C2" ] || [ -z "$E_C2" ]; then
    cat "$TMP/c2.log"
    fail "强制 ${FORCE_ABOVE} ms（实测最大值+1）仍红（exit ${rc}），不是计时噪声能解释的"
  fi
  attempt=$((attempt + 1))
  NEW_MAX=$(( P_C2 > E_C2 ? P_C2 : E_C2 ))
  echo "  ⚠ 边界绿跑撞上计时波动（实测 P=${P_C2}、E=${E_C2} > 强制 ${FORCE_ABOVE}），按新一轮实测最大值+1 重测（第 ${attempt} 次）"
  FORCE_ABOVE=$(( NEW_MAX + 1 ))
done
grep -q '✅ 性能门禁通过' "$TMP/c2.log" || { cat "$TMP/c2.log"; fail "边界绿跑没有「✅ 性能门禁通过」"; }
P_C2="$(page_of "$TMP/c2.log")"
E_C2="$(export_of "$TMP/c2.log")"
[ "$P_C2" -le "$FORCE_ABOVE" ] && [ "$E_C2" -le "$FORCE_ABOVE" ] \
  || { cat "$TMP/c2.log"; fail "边界绿跑 exit 0，但实测 P=${P_C2}、E=${E_C2} 有一项 > 上限 ${FORCE_ABOVE}（判绿逻辑坏了）"; }
EQUAL_WITNESS=""
[ "$P_C2" -eq "$FORCE_ABOVE" ] && EQUAL_WITNESS="page-layout"
[ "$E_C2" -eq "$FORCE_ABOVE" ] && EQUAL_WITNESS="${EQUAL_WITNESS:+${EQUAL_WITNESS}/}export-pdf"
echo "  ✅ c2：强制 ${FORCE_ABOVE} ms/页（= 实测最大值 ${MAX_A} + 1）→ exit 0（P=${P_C2}、E=${E_C2} ≤ 上限${EQUAL_WITNESS:+；本轮等号判绿：${EQUAL_WITNESS}}）"

echo
echo "== d) 移除强制 → 必须恢复绿，且无残留 =="
gate_plain "$TMP/d.log"; rc=$?
[ "$rc" -eq 0 ] || { cat "$TMP/d.log"; fail "移除强制后未恢复绿（exit ${rc}）"; }
grep -q '✅ 性能门禁通过' "$TMP/d.log" || { cat "$TMP/d.log"; fail "移除强制后没有「✅ 性能门禁通过」"; }
if grep -q '（负控制：阈值取强制值' "$TMP/d.log"; then
  cat "$TMP/d.log"; fail "移除强制后仍打印负控制字样（强制值泄漏到后续命令）"
fi
P_D="$(page_of "$TMP/d.log")"
E_D="$(export_of "$TMP/d.log")"
[ -n "$P_D" ] && [ -n "$E_D" ] || { cat "$TMP/d.log"; fail "复原跑解析不到实测度量行"; }
# 残留 = 工作区多出/少了任何文件；强制值没有 export，不该留在环境里
STATUS_AFTER="$(git status --porcelain)"
[ "${STATUS_BEFORE}" = "${STATUS_AFTER}" ] \
  || { printf '%s\n' "--- before ---" "${STATUS_BEFORE}" "--- after ---" "${STATUS_AFTER}"; fail "跑完后工作区变了（夹具/门有残留写入）"; }
[ -z "${MATIA_PERF_LIMIT_MS:-}" ] || fail "强制值泄漏到了夹具进程环境（应只用于单次命令前缀）"
[ -z "${MATIA_PERF_FONT:-}" ] || fail "字体覆盖泄漏到了夹具进程环境（应只用于单次命令前缀）"
echo "  ✅ exit 0；git status --porcelain 前后相等；环境里无强制值/字体覆盖残留"

echo
echo "== e) 自证：b 的红确实来自强制阈值（同一命令去掉强制即绿）=="
FORCED_ITEMS=""
[ "${P_B:-0}" -gt 1 ] && FORCED_ITEMS="page-layout"
[ "${E_B:-0}" -gt 1 ] && FORCED_ITEMS="${FORCED_ITEMS:+${FORCED_ITEMS}/}export-pdf"
[ -n "${FORCED_ITEMS}" ] || fail "b 里没有任何项实测 >1：强制 1 ms 与真实测量分不开（e 无意义）"
grep -q '（负控制：阈值取强制值 1 ms' "$TMP/b.log" || fail "b 日志缺「强制值 1 ms」字样"
echo "  ✅ b：exit 1 / 上限 1（强制，点名 ${FORCED_ITEMS}）  vs  d：exit 0 / 实测 P=${P_D}、E=${E_D}（真实）"
echo "     同一条命令、同一棵树，唯一差别是 MATIA_PERF_LIMIT_MS → 红/绿由阈值决定"

echo
echo "== f) 测不出来：字体路径不存在 → 必须 exit 2 =="
gate_with_bad_font "$TMP/f.log"; rc=$?
[ "$rc" -eq 2 ] || { cat "$TMP/f.log"; fail "字体不存在时期望 exit 2（测不出来），实际 ${rc}"; }
grep -q '字体不存在或不可读' "$TMP/f.log" || { cat "$TMP/f.log"; fail "exit 2 但没说明是字体缺失（归因不清）"; }
echo "  ✅ exit 2（缺字体=测不出来，不静默判绿、也不冒充超限红）"

echo
echo "✅ 性能门禁负控制通过（a 真绿 / b 强制 1ms 红且点名 / c 边界 0 红、实测+1 绿 / d 复原绿无残留 / e 红由强制阈值决定 / f 测不出来 exit 2）"
