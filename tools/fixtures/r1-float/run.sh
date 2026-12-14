#!/usr/bin/env bash
# R1（tools/check-code-rules.py 的 R1：line/、page/、shape/、edit/ 与
# matia-graphics 禁 f32/f64）的负控制 —— A-15 / T-21 / T-E9 / K1-b。
#
# 为什么要它：R1 是 AGENTS.md「三条硬禁令」之一（ADR-0002 长度一律定点整数），
# 但此前**没有任何断裂实验**。门禁自己失效时，没人会知道。
#
# T-21 起 `shape/` 也进了 R1 的扫描表（ADR-0018 第 1 项：26.6 ↔ 1/1000pt 换算的落脚处）。
# 因此本夹具**按扫描表逐目录注入**，而不是只钉 `line/`：
# 表里加了目录却没人注入，等于那道闸口永远没人测过。
#
# T-E9 起 `edit/` 也进了 R1 的扫描表（编辑层规格 §1.6：编辑层全程整数坐标），
# 同时 R6（禁 y 翻转）也扩到 `edit/`。因此本夹具两件事都管：
#   · R1：§2 的逐目录循环**自动**覆盖 edit/（注入 float 必须红、移除必须绿）；
#   · R6：§5 对 edit/ 注入 `page_h - y` 探针，证明 R6 真的在扫编辑层。
# 两张扫描表都从检测器**自己**读（§0.5），避免夹具与门禁各写一份清单而漂移。
#
# K1-b 起 `crates/matia-graphics/src` 整棵也进 R1 扫描表（图形域路径/节点只用
# Length 定点）：§2 的逐扫描根循环自动覆盖它，§1 另加"表里必须有 matia-graphics"
# 的回归锁（与 shape/edit 同款）。
#
# 步骤，任何一步不符即 exit 1：
#   0) 自证：夹具里那行确实能被 R1 的检测逻辑看见（复刻 `line.split("//")[0]` + 正则）；
#   0.5) 读扫描表：R1_SCAN_ROOTS / R6_SCAN_ROOTS 必须读得出来；
#   1) 基线：全仓 R1 违规 0；且扫描表里**必须有 shape（T-21）、edit（T-E9）与
#      matia-graphics（K1-b）**；
#   2) 对扫描表里每个扫描根注入 float.rs 到该目录 → **必须红**，且点名 R1 + 该文件；
#   3) 移除 → 恢复绿，无残留；
#   4) 探针目录清空后逐个子目录复查（证明 2) 不是"残留探针把门弄红了"）；
#   5) R6 负控制：edit/ 注入 `page_h - y` → 必须红且点名 R6；移除 → 绿。
#
# 用法：bash tools/fixtures/r1-float/run.sh
set -uo pipefail
# 注入探针期间必须持有门禁锁，否则并行者的 check-code-rules 会假红
# 路径修正（T-21）：`../..` 从 tools/fixtures/r1-float 只能上到 tools/，改成 `../../..`（仓库根）。
# 此前这一行一直失败（`. ` 报 no such file，脚本无 set -e 于是继续跑）→ **锁从来没被拿过**，
# 即"并行者会假红"这个保护一直在纸面上。修好后每次注入都真持锁。
. "$(cd "$(dirname "$0")/../../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"; cd "$ROOT"

CHECK=(python3 tools/check-code-rules.py)
PROBE_NAME="__r1_probe.rs"
FIXTURES="tools/fixtures/r1-float"
TMP="$(mktemp -d)"; OUT="$TMP/out.txt"
SCAN_ROOTS=()
cleanup() {
  # 只删自己注入的探针，绝不 rm -rf 目录（并行者可能在里面干活）
  if [ -n "${SCAN_ROOTS[*]:-}" ]; then
    for d in "${SCAN_ROOTS[@]}"; do rm -f "$d/$PROBE_NAME"; done
  fi
  rm -f crates/matia-core/src/edit/__r6_probe.rs
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM
fail() { echo "❌ 负控制失败：$1"; exit 1; }

# 扫描表从检测器**自己**读，避免夹具与门禁各写一份目录清单而漂移
SCAN_ROOTS=($(python3 - <<'PY'
import re
src = open("tools/check-code-rules.py", encoding="utf-8").read()
m = re.search(r"^R1_SCAN_ROOTS\s*=\s*\(([^)]*)\)", src, re.M)
print(" ".join(re.findall(r'"([^"]+)"', m.group(1))) if m else "")
PY
))
[ "${#SCAN_ROOTS[@]}" -ge 2 ] || fail "读不出 R1_SCAN_ROOTS（检测器里那张表不见了）"
echo "== 扫描根表（从检测器读出）：${SCAN_ROOTS[*]} =="

# R6 的扫描根表（T-E9 起也有一张）：同样从检测器自己读
R6_ROOTS=($(python3 - <<'PY'
import re
src = open("tools/check-code-rules.py", encoding="utf-8").read()
m = re.search(r"^R6_SCAN_ROOTS\s*=\s*\(([^)]*)\)", src, re.M)
print(" ".join(re.findall(r'"([^"]+)"', m.group(1))) if m else "")
PY
))
[ "${#R6_ROOTS[@]}" -ge 1 ] || fail "读不出 R6_SCAN_ROOTS（检测器里那张表不见了）"
echo "== R6 扫描根（从检测器读出）：${R6_ROOTS[*]} =="

echo "== 0) 自证：夹具能被 R1 的检测逻辑看见（含老正则的漏检对照）=="
python3 - "$FIXTURES/float.rs" <<'PY' || exit 1
import re, sys
# 老正则（A-15 之前）：只认词边界，`1.0f32` 里 0 与 f 之间没有词边界 → 漏检
OLD = re.compile(r'\bf32\b|\bf64\b')
# 现行正则：补「字面量后缀」一支
NEW = re.compile(r'\bf32\b|\bf64\b|\d(?:f32|f64)\b')
old_hit = new_hit = 0
for line in open(sys.argv[1], encoding="utf-8"):
    code = line.split("//")[0]              # 与 R1 完全相同的注释剥离
    old_hit += bool(OLD.search(code))
    new_hit += bool(NEW.search(code))
print("  老正则命中 %d 行（应为 1：字面量后缀写法漏检过）" % old_hit)
print("  新正则命中 %d 行（应为 2：类型位置 + 字面量后缀都看得见）" % new_hit)
if old_hit != 1:
    print("  ❌ 夹具覆盖不对：老正则应恰好漏掉 1 行（那就是 A-15 前的洞）")
    sys.exit(1)
if new_hit != 2:
    print("  ❌ 夹具太弱：新正则没同时看见两种写法")
    sys.exit(1)
print("  ✅ 夹具同时钉住「看得见的」与「曾经漏掉的」")
PY

echo "== 1) 基线：全仓 R1 违规 0；扫描表含 shape（T-21）、edit（T-E9）与 matia-graphics（K1-b）=="
"${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "基线就不绿（先修仓库）"; }
grep -q '静态规则检查：通过' "$OUT" || { cat "$OUT"; fail "基线不是「通过」"; }
grep -q '❌ R1' "$OUT" && { cat "$OUT"; fail "基线里已有 R1 违规"; }
# T-21 回归锁：shape/ 从扫描表里掉了，这一步必须红
printf '%s\n' "${SCAN_ROOTS[@]}" | grep -Fqx 'crates/matia-core/src/shape' \
  || fail "R1 扫描表里没有 shape/（T-21 要求把 HarfBuzz 边界纳入扫描）"
# T-E9 回归锁：edit/ 从扫描表里掉了，这一步必须红（与 shape 同款断言）
printf '%s\n' "${SCAN_ROOTS[@]}" | grep -Fqx 'crates/matia-core/src/edit' \
  || fail "R1 扫描表里没有 edit/（T-E9 要求把编辑层纳入 R1 扫描）"
# K1-b 回归锁：matia-graphics 从扫描表里掉了，这一步必须红（与 shape/edit 同款断言）
printf '%s\n' "${SCAN_ROOTS[@]}" | grep -Fqx 'crates/matia-graphics/src' \
  || fail "R1 扫描表里没有 matia-graphics（K1-b 要求把图形域纳入 R1 扫描）"
echo "  ✅ 基线绿，R1 违规 0；扫描表含 shape/、edit/ 与 matia-graphics/"

echo "== 2) 逐个扫描根注入 float.rs → 每个都必须红 =="
for dir in "${SCAN_ROOTS[@]}"; do
  [ -d "$dir" ] || fail "扫描表里的目录不存在：${dir}（表与仓库不一致）"
  probe="$dir/$PROBE_NAME"
  cp "$FIXTURES/float.rs" "$probe"
  if "${CHECK[@]}" >"$OUT" 2>&1; then
    cat "$OUT"; rm -f "$probe"; fail "$dir/ 里出现 f32 竟然没报（R1 对 $dir/ 失灵）"
  fi
  grep -q '❌ R1' "$OUT" || { cat "$OUT"; rm -f "$probe"; fail "$dir/ 红了但不是 R1 报的"; }
  grep -q "$PROBE_NAME" "$OUT" || { cat "$OUT"; rm -f "$probe"; fail "$dir/ 报错没点名注入文件"; }
  grep -q "$dir/$PROBE_NAME" "$OUT" || { cat "$OUT"; rm -f "$probe"; fail "$dir/ 报错点名的不是该目录的文件"; }
  grep -q 'f32' "$OUT" || { cat "$OUT"; rm -f "$probe"; fail "$dir/ 报错没点出浮点类型"; }
  echo "  ✅ $dir/ → $(grep '❌ R1' "$OUT" | grep "$dir/$PROBE_NAME" | head -1 | sed 's/^ *//')"
  rm -f "$probe"
  [ ! -e "$probe" ] || fail "注入文件删不掉：$probe"
  # 单个目录注入只该红那一个文件：确认别的目录没被误伤（证明红得精准）
  "${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "移除 $dir/ 探针后未恢复绿"; }
done

echo "== 3) 移除后必须恢复绿，且不留残渣 =="
for dir in "${SCAN_ROOTS[@]}"; do
  [ ! -e "$dir/$PROBE_NAME" ] || fail "残留探针：$dir/$PROBE_NAME"
done
"${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "移除后未恢复绿"; }
grep -q '❌ R1' "$OUT" && { cat "$OUT"; fail "移除后仍有 R1 违规"; }
echo "  ✅ 恢复绿；${SCAN_ROOTS[*]} 各目录均无残留"

echo "== 4) 反证：shape/ 那一次红必须**依赖**探针（删掉即绿，证明不是常红）=="
SHAPE_ROOT=""
for dir in "${SCAN_ROOTS[@]}"; do
  case "$dir" in */shape) SHAPE_ROOT="$dir" ;; esac
done
[ -n "$SHAPE_ROOT" ] || fail "扫描表里没有 shape 根"
probe="$SHAPE_ROOT/$PROBE_NAME"
cp "$FIXTURES/float.rs" "$probe"
"${CHECK[@]}" >"$OUT" 2>&1 && { rm -f "$probe"; fail "shape/ 注入后竟然是绿的（表里加了 shape 但没真扫）"; }
red_with=$(grep -c '❌ R1' "$OUT")
rm -f "$probe"
"${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "shape/ 探针移除后未恢复绿"; }
red_without=$(grep -c '❌ R1' "$OUT" || true)
[ "$red_with" -ge 1 ] || fail "shape/ 注入时没有 R1 违规行"
[ "$red_without" -eq 0 ] || { cat "$OUT"; fail "移除 shape/ 探针后仍有 R1 违规（$red_without 行）"; }
echo "  ✅ 注入时 R1 违规 $red_with 行 → 移除后 0 行（红由探针决定）"

echo "== 5) R6 负控制（T-E9）：edit/ 里私自做 y 翻转 → 必须红 =="
printf '%s\n' "${R6_ROOTS[@]}" | grep -Fqx 'crates/matia-core/src/edit/**/*.rs' \
  || fail "R6 扫描根里没有 edit/（T-E9 要求编辑层禁止 y 翻转）"
R6_PROBE="crates/matia-core/src/edit/__r6_probe.rs"
# 孤立文件不会被编译（不在 edit/mod.rs 的 mod 树里），所以它只可能被静态检查看见。
cat >"$R6_PROBE" <<'RS'
// T-E9 负控制探针：edit/ 里私自做 y 翻转（编辑层 y 一路向下，不许翻转）
fn r6_negative_probe(page_h: i32, y: i32) -> i32 {
    let _ = page_h - y;
    0
}
RS
"${CHECK[@]}" >"$OUT" 2>&1 && { rm -f "$R6_PROBE"; fail "edit/ 里出现 page_h - y 竟然没报（R6 对 edit/ 失灵）"; }
grep -q '❌ R6' "$OUT" || { cat "$OUT"; rm -f "$R6_PROBE"; fail "edit/ 红了但不是 R6 报的"; }
grep -q '__r6_probe.rs' "$OUT" || { cat "$OUT"; rm -f "$R6_PROBE"; fail "R6 报错没点名注入文件"; }
grep -q 'page_h - y' "$OUT" || { cat "$OUT"; rm -f "$R6_PROBE"; fail "R6 报错没点出 y 翻转原文"; }
echo "  ✅ $(grep '❌ R6' "$OUT" | grep '__r6_probe.rs' | head -1 | sed 's/^ *//')"
rm -f "$R6_PROBE"
"${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "移除 R6 探针后未恢复绿"; }
grep -q '❌ R6' "$OUT" && { cat "$OUT"; fail "移除 R6 探针后仍有 R6 违规"; }
echo "  ✅ 移除后恢复绿（edit/ 无残留探针）"
echo
echo "✅ R1/R6 负控制通过（R1：${SCAN_ROOTS[*]} 每个扫描根都验过；R6：edit/ 注入 page_h - y 能红能绿）"
