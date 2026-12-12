#!/usr/bin/env bash
# G6「单页字节数」判据（T-032 ②）的负控制 —— 证明这道门**能红也能绿**，
# 而且红是由「单页字节数」这一项决定的，不是被别的判据顺带红掉的。
#
# 为什么必须有它：`tools/gate-g6-typeset.sh` 新增了 120000 B/页 的上限。AGENTS.md 的硬规则是
# 「改 tools/ 下的门禁脚本必须配负控制」——没有断裂实验，门失效时没人会知道。
# 而「单页字节数」没法靠改语料自然造出 120001（阈值是绝对字节数，语料稍变就会上下漂），
# 那样的负控制本身不稳。所以门提供了一个**只给夹具用**的显式钩子
# `MATIA_G6_PAGE_BYTES_FORCE=<n>`（默认不设置 = 真实测量），本脚本的五步就是它的实验。
#
# 五步，任何一步不符即 exit 1：
#   a) 正常跑 → exit 0，且真实测量值 ≤ 120000（基线本身是绿的，负控制才有意义）；
#   b) 强制 120001 → 门 exit 1，且输出点名「单页字节数=120001」；同时测试自己的四条判据
#      仍然是 PASS —— 证明红**只**来自字节门，不是排版坏了顺带红掉的；
#   c) 强制 120000（边界）→ exit 0（上限是「>」不是「≥」，边界合法）；
#   d) 移除强制再跑 → exit 0，且 `git status --porcelain` 前后相等（脚本自身无残留）；
#   e) 自证：b 与 d 是同一条命令、同一棵树，唯一差别就是那个环境变量 → 红/绿由钩子决定，
#      且 d 的真实测量值 ≠ 120001（真实测量与强制值分得开）。
#
# 用法：bash tools/fixtures/g6-negative.sh
# 依赖：cargo（门会跑 matia-core 的 G6 测试）。建议带 CARGO_TARGET_DIR 跑（见 AGENTS.md 并行规则）。
set -uo pipefail
# 强制值期间必须持有门禁锁，否则并行者的门禁会与本夹具互相干扰。
# 路径：本脚本在 tools/fixtures/，上两级就是仓库根。
#（对照：tools/fixtures/r1-float/run.sh 在 tools/fixtures/<name>/，那份要上三级 `../../..`。
#  写错时 `.` 会失败，脚本没有 set -e 于是继续跑——r1-float 真的这样空转过一次，别重演。）
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"

GATE="tools/gate-g6-typeset.sh"
LIMIT=120000
TMP="$(mktemp -d -t matia-g6-negative)"
cleanup() { matia_gate_unlock; rm -rf "$TMP"; }
trap cleanup EXIT INT TERM
fail() { echo "❌ 负控制失败：$1"; exit 1; }

# 三个小工具：跑门（带/不带强制值）、从日志里取单页字节数。
# 强制值一律用**单次命令的环境前缀**注入（不 export），杀掉这一行就绝不留到后续步骤。
gate_plain() { bash "$GATE" >"$1" 2>&1; }
gate_with_force() { MATIA_G6_PAGE_BYTES_FORCE="$1" bash "$GATE" >"$2" 2>&1; }
page_bytes_of() { sed -n 's/^G6 度量 单页字节数=\([0-9][0-9]*\).*/\1/p' "$1" | head -1; }

STATUS_BEFORE="$(git status --porcelain)"

echo "== a) 正常跑：门必须绿，真实单页字节数 ≤ ${LIMIT} =="
gate_plain "$TMP/a.log"; rc=$?
[ "$rc" -eq 0 ] || { cat "$TMP/a.log"; fail "正常跑不是绿（exit ${rc}）：先修基线，再谈负控制"; }
grep -q '✅ G6 通过' "$TMP/a.log" || { cat "$TMP/a.log"; fail "正常跑没有「✅ G6 通过」"; }
ACTUAL="$(page_bytes_of "$TMP/a.log")"
[ -n "${ACTUAL}" ] || fail "正常跑没有打印「G6 度量 单页字节数=」度量行"
[ "${ACTUAL}" -le "${LIMIT}" ] || fail "真实测量 ${ACTUAL} B 已超上限 ${LIMIT}（门本身是红的，负控制无意义）"
echo "  ✅ exit 0；真实单页字节数=${ACTUAL} B（上限 ${LIMIT} B）"

echo "== b) 强制 120001 → 门必须红，且红的是「单页字节数」 =="
gate_with_force 120001 "$TMP/b.log"; rc=$?
[ "$rc" -eq 1 ] || { cat "$TMP/b.log"; fail "强制 120001 时门 exit=${rc}（要求 1）"; }
grep -q '单页字节数=120001' "$TMP/b.log" \
  || { cat "$TMP/b.log"; fail "门红了但没点名「单页字节数=120001」"; }
grep -q 'G6 未通过 单页字节数=120001 B > 上限' "$TMP/b.log" \
  || { cat "$TMP/b.log"; fail "没有「G6 未通过 单页字节数=…」行（红没说清是哪一项）"; }
# 归因唯一性：测试自己的四条判据必须仍是 PASS（否则红可能是排版坏了，跟字节门无关）
grep -q 'G6 判定 PASS' "$TMP/b.log" \
  || { cat "$TMP/b.log"; fail "测试自己的四条判据也红了：这次红的归因不唯一，不能证明是字节门抓的"; }
grep -qE '^G6 未通过 (行宽|禁则|PDF 缺文本层|[0-9]+ 个块的行数)' "$TMP/b.log" \
  && { cat "$TMP/b.log"; fail "四条判据里居然有「G6 未通过」行：红不唯一"; }
echo "  ✅ exit 1；点名「单页字节数=120001」；测试四条判据仍 PASS（红只来自字节门）"

echo "== c) 强制 120000（边界）→ 门必须绿（上限是「>」不是「≥」）=="
gate_with_force 120000 "$TMP/c.log"; rc=$?
[ "$rc" -eq 0 ] || { cat "$TMP/c.log"; fail "边界 120000 竟然红了（把等于上限算违规了）"; }
grep -q '单页字节数=120000 B（上限 120000）' "$TMP/c.log" \
  || { cat "$TMP/c.log"; fail "边界跑没有按 120000 计量"; }
grep -q '✅ G6 通过' "$TMP/c.log" || { cat "$TMP/c.log"; fail "边界跑没有「✅ G6 通过」"; }
echo "  ✅ exit 0；单页字节数=120000 B 判绿（边界合法）"

echo "== d) 移除强制 → 必须恢复绿，且无残留 =="
gate_plain "$TMP/d.log"; rc=$?
[ "$rc" -eq 0 ] || { cat "$TMP/d.log"; fail "移除强制后未恢复绿（exit ${rc}）"; }
grep -q '✅ G6 通过' "$TMP/d.log" || { cat "$TMP/d.log"; fail "移除强制后没有「✅ G6 通过」"; }
# 残留 = 工作区多出/少了任何文件；强制值没有 export，不该留在环境里
STATUS_AFTER="$(git status --porcelain)"
[ "${STATUS_BEFORE}" = "${STATUS_AFTER}" ] \
  || { printf '%s\n' "--- before ---" "${STATUS_BEFORE}" "--- after ---" "${STATUS_AFTER}"; fail "跑完后工作区变了（夹具/门有残留写入）"; }
[ -z "${MATIA_G6_PAGE_BYTES_FORCE:-}" ] || fail "强制值泄漏到了夹具进程环境（应只用于单次命令前缀）"
echo "  ✅ exit 0；git status --porcelain 前后相等；环境里无强制值残留"

echo "== e) 自证：b 的红确实来自强制钩子（同一命令去掉强制即绿）=="
FORCED_BYTES="$(page_bytes_of "$TMP/b.log")"
D_BYTES="$(page_bytes_of "$TMP/d.log")"
[ "${FORCED_BYTES}" = "120001" ] || fail "b 的日志里单页字节数=${FORCED_BYTES}（应为强制值 120001）"
[ "${D_BYTES}" != "120001" ] || fail "去掉强制后仍报 120001：真实测量与强制值分不开，e 无意义"
[ "${D_BYTES}" -le "${LIMIT}" ] || fail "d 的真实测量 ${D_BYTES} B 超限，与 a 不一致"
echo "  ✅ b：exit 1 / 单页字节数=120001（强制）  vs  d：exit 0 / 单页字节数=${D_BYTES}（真实）"
echo "     两次是同一条命令、同一棵树，唯一差别是环境变量 → 红/绿由钩子决定"

echo
echo "✅ G6 单页字节门负控制通过（a 真绿 / b 红且点名 120001 / c 边界绿 / d 复原绿无残留 / e 红由钩子决定）"
