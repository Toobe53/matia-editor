#!/usr/bin/env bash
# 字体 preflight（tools/font-preflight.sh）的**负控制** —— 证明这层能红也能绿，
# 而且红是由检查本身决定的（缺文件 / 截断 / 改 1 字节），不是被别的东西顺带红掉的。
#
# 为什么必须有它（AGENTS.md 硬规则）：改/加 tools/ 下的门禁脚本必须配负控制；字体 preflight
# 尤其容易坏成"永远绿"——只查存在不查内容、LFS 指针被当成文件、sha256 没真比对。
#
# 六个用例（任何一步不符即 exit 1；对象不存在 exit 2）：
#   a) 真目录 → exit 0，且 sha256 与仓库记录一致（基线本身是绿的，负控制才有意义）；
#   b) 同一夹具目录（先完整跑一遍证明绿）→ **移走** Serif → exit 1，且点名缺的是 Serif；
#      没动过的 Sans 不得被误点名（红必须只来自缺的那个）；
#   c) 截断成 1024 B → exit 1，且点名「大小不足」（证明大小下限真的在判）；
#   d) 保持原大小、只改最后 1 个字节 → exit 1，且点名「sha256 不符」
#      （证明不是只靠大小检查，内容真源在起作用）；
#   e) 复原 → 同一夹具目录恢复 exit 0；真目录复跑仍 exit 0；
#      `git status --porcelain` 前后相等（夹具无残留、没碰共享的 LFS 资产）；
#   f) 自证：b/c/d/e 是同一条命令（同一 MATIA_FONT_PREFLIGHT_DIR）、同一棵树，
#      唯一差别是被检查的字体文件内容 → 红/绿由检查本身决定。
#
# 为什么用**夹具目录**而不是真的把仓库 assets/fonts 里的字体 mv 走/截断：
#   字体是 LFS 资产、多个 worker 共用同一个 checkout；在共享工作区里做破坏性实验，
#   脚本被 kill 或中途失败就会把工作区留在坏状态（AGENTS.md R1 的教训：不可逆的误伤）。
#   所以 preflight 提供 MATIA_FONT_PREFLIGHT_DIR/…_RECORD 两个**只给本夹具用**的覆盖钩子
#   （默认不设置 = 检查仓库真实字体），实验全部发生在 mktemp 目录里。
#
# 用法：bash tools/fixtures/font-preflight-negative.sh
# 退出：0 = 负控制通过；1 = 负控制失败；2 = 检查对象/夹具前置缺失
set -uo pipefail
# 与其他门禁负控制一致：跑门期间持门禁锁，避免并行者的门禁互相干扰。
# 路径：本脚本在 tools/fixtures/，上两级就是仓库根（对照 g6-negative.sh 的写法）。
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"

GATE="tools/font-preflight.sh"
SRC="$ROOT/assets/fonts"
SERIF="SourceHanSerifSC-Regular.otf"
SANS="SourceHanSansSC-Regular.otf"
TMP="$(mktemp -d -t matia-font-preflight-negative)"
cleanup() { matia_gate_unlock; rm -rf "$TMP"; }
trap cleanup EXIT INT TERM
fail() { echo "❌ 负控制失败：$1"; exit 1; }

[ -f "$GATE" ] || { echo "❌ 找不到 ${GATE}（负控制对象不存在）" >&2; exit 2; }
[ -f "$SRC/$SERIF" ] || { echo "❌ 源字体缺失：${SRC}/${SERIF}（先 bash tools/fetch-fonts.sh）" >&2; exit 2; }
[ -f "$SRC/$SANS" ] || { echo "❌ 源字体缺失：${SRC}/${SANS}（先 bash tools/fetch-fonts.sh）" >&2; exit 2; }
[ -f "$SRC/SHA256SUMS" ] || { echo "❌ 源记录缺失：${SRC}/SHA256SUMS" >&2; exit 2; }

FIX="$TMP/fonts"  # 夹具字体目录（会被破坏/复原）
GOOD="$TMP/good"  # 原始字体的备份（复原用）
mkdir -p "$FIX" "$GOOD"
cp "$SRC/$SERIF" "$SRC/$SANS" "$SRC/SHA256SUMS" "$FIX/" || fail "复制字体到夹具目录失败"
cp "$SRC/$SERIF" "$GOOD/" || fail "备份 Serif 字体失败"
SIZE_SERIF="$(wc -c <"$FIX/$SERIF" | tr -d ' ')"

# 跑门：真目录 / 夹具目录。夹具覆盖变量一律用**单次命令的环境前缀**注入（不 export），
# 杀掉这一行就绝不留到后续步骤。
gate_plain() { bash "$GATE" >"$1" 2>&1; }
gate_fixture() { MATIA_FONT_PREFLIGHT_DIR="$FIX" bash "$GATE" >"$1" 2>&1; }

STATUS_BEFORE="$(git status --porcelain)"

echo "== 字体 preflight 负控制（${GATE}）=="
echo "仓库：${ROOT}"
echo "夹具：${TMP}（破坏性实验只在 mktemp 目录里做，不碰共享的 LFS 资产）"
echo

echo "== a) 真目录：门必须绿 =="
gate_plain "$TMP/a.log"; rc=$?
[ "$rc" -eq 0 ] || { cat "$TMP/a.log"; fail "真目录不是绿（exit ${rc}）：先修基线，再谈负控制"; }
grep -q '✅ 字体 preflight 通过' "$TMP/a.log" \
  || { cat "$TMP/a.log"; fail "真目录跑没有「✅ 字体 preflight 通过」"; }
SHA_REAL="$(sed -n 's/^   sha256=\([0-9a-f]\{64\}\)$/\1/p' "$TMP/a.log" | head -1)"
[ -n "$SHA_REAL" ] || { cat "$TMP/a.log"; fail "真目录跑没有打印 sha256"; }
echo "  ✅ exit 0；sha256=${SHA_REAL}"

echo
echo "== b) 夹具目录先完整跑绿 → 移走 Serif → 必须红且点名 =="
gate_fixture "$TMP/b0.log"; rc=$?
[ "$rc" -eq 0 ] || { cat "$TMP/b0.log"; fail "夹具目录完整时不是绿（exit ${rc}）：b/c/d 的红就失去归因"; }
mv "$FIX/$SERIF" "$TMP/aside-$SERIF" || fail "无法移走夹具里的 Serif"
gate_fixture "$TMP/b1.log"; rc=$?
[ "$rc" -eq 1 ] || { cat "$TMP/b1.log"; fail "移走 ${SERIF} 后 exit=${rc}（要求 1）"; }
grep -qF "❌ 缺失：$FIX/$SERIF" "$TMP/b1.log" \
  || { cat "$TMP/b1.log"; fail "红了但没有点名缺失的 ${SERIF}"; }
grep -q '❌ 字体 preflight 未通过' "$TMP/b1.log" \
  || { cat "$TMP/b1.log"; fail "没有「❌ 字体 preflight 未通过」结论行"; }
grep -qF "❌ 缺失：$FIX/$SANS" "$TMP/b1.log" \
  && { cat "$TMP/b1.log"; fail "把没动过的 ${SANS} 也判缺了（误报）"; }
mv "$TMP/aside-$SERIF" "$FIX/$SERIF" || fail "无法把 Serif 移回夹具目录"
echo "  ✅ exit 1；点名「缺失：${SERIF}」；未误伤 ${SANS}"

echo
echo "== c) 截断成 1024 B（< 下限）→ 必须红且点名「大小不足」 =="
head -c 1024 "$GOOD/$SERIF" >"$FIX/$SERIF" || fail "无法构造截断文件"
gate_fixture "$TMP/c.log"; rc=$?
[ "$rc" -eq 1 ] || { cat "$TMP/c.log"; fail "截断后 exit=${rc}（要求 1）"; }
grep -q '大小不足' "$TMP/c.log" || { cat "$TMP/c.log"; fail "截断红了但没有点名「大小不足」"; }
grep -qF "$SERIF" "$TMP/c.log" || { cat "$TMP/c.log"; fail "截断红了但没有点名 ${SERIF}"; }
echo "  ✅ exit 1；点名大小不足（1024 B < 下限）"

echo
echo "== d) 同尺寸只改最后 1 字节 → 必须点名「sha256 不符」 =="
cp "$GOOD/$SERIF" "$FIX/$SERIF" || fail "无法复原夹具 Serif（d 前置）"
# 取最后一个字节的十六进制；改成另一个值，保证内容确实变了（大小不变）。
LAST_HEX="$(tail -c 1 "$GOOD/$SERIF" | od -An -tx1 | tr -d ' \n')"
[ -n "$LAST_HEX" ] || fail "读不到字体最后一个字节（d 前置）"
if [ "$LAST_HEX" = "00" ]; then
  printf '\001'
else
  printf '\000'
fi | dd of="$FIX/$SERIF" bs=1 seek=$((SIZE_SERIF - 1)) conv=notrunc 2>/dev/null \
  || fail "无法改写夹具字体最后 1 字节（dd 失败）"
[ "$(wc -c <"$FIX/$SERIF" | tr -d ' ')" = "$SIZE_SERIF" ] \
  || fail "改写后大小变了（夹具构造错误，d 的前提不成立）"
gate_fixture "$TMP/d.log"; rc=$?
[ "$rc" -eq 1 ] || { cat "$TMP/d.log"; fail "改 1 字节后 exit=${rc}（要求 1）"; }
grep -q 'sha256 不符' "$TMP/d.log" || { cat "$TMP/d.log"; fail "改字节红了但没有点名「sha256 不符」"; }
grep -q '大小不足' "$TMP/d.log" && { cat "$TMP/d.log"; fail "d 竟然先报「大小不足」（大小没变，说明检查顺序/判定错了）"; }
echo "  ✅ exit 1；点名 sha256 不符（大小未变 → 证明不是只靠大小检查）"

echo
echo "== e) 复原 → 夹具目录恢复绿；真目录仍绿；无残留 =="
cp "$GOOD/$SERIF" "$FIX/$SERIF" || fail "无法复原夹具 Serif（e）"
gate_fixture "$TMP/e1.log"; rc=$?
[ "$rc" -eq 0 ] || { cat "$TMP/e1.log"; fail "复原后同一夹具目录未恢复绿（exit ${rc}）"; }
grep -q '✅ 字体 preflight 通过' "$TMP/e1.log" || { cat "$TMP/e1.log"; fail "复原后没有「✅」"; }
gate_plain "$TMP/e2.log"; rc=$?
[ "$rc" -eq 0 ] || { cat "$TMP/e2.log"; fail "真目录复跑不是绿（exit ${rc}）"; }
STATUS_AFTER="$(git status --porcelain)"
[ "$STATUS_BEFORE" = "$STATUS_AFTER" ] \
  || { printf '%s\n' "--- before ---" "${STATUS_BEFORE}" "--- after ---" "${STATUS_AFTER}"; fail "跑完后工作区变了（夹具/门有残留写入）"; }
[ -z "${MATIA_FONT_PREFLIGHT_DIR:-}" ] || fail "夹具覆盖变量泄漏到了自身环境（应只用于单次命令前缀）"
[ -z "${MATIA_FONT_PREFLIGHT_RECORD:-}" ] || fail "记录覆盖变量泄漏到了自身环境（应只用于单次命令前缀）"
echo "  ✅ 夹具目录复原绿；真目录绿；git status --porcelain 前后相等；无覆盖变量残留"

echo
echo "== f) 自证：b/c/d 的红与 e 的绿是同一条命令、同一棵树，只差字体文件内容 =="
echo "     b: 缺 ${SERIF} → exit 1（点名缺失）"
echo "     c: ${SERIF} 截断 → exit 1（点名大小不足）"
echo "     d: ${SERIF} 同尺寸改 1 字节 → exit 1（点名 sha256 不符）"
echo "     e: ${SERIF} 复原 → exit 0（✅ 通过）"
echo "     → 红/绿由检查本身决定，不是环境或路径偶然"

echo
echo "✅ 字体 preflight 负控制通过（a 真绿 / b 缺字体红且点名 / c 截断红 / d 改字节 sha256 红 / e 复原绿无残留 / f 归因自证）"
