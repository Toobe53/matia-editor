#!/usr/bin/env bash
# R1（tools/check-code-rules.py 的 R1：line/、page/ 禁 f32/f64）的负控制 —— A-15。
#
# 为什么要它：R1 是 AGENTS.md「三条硬禁令」之一（ADR-0002 长度一律定点整数），
# 但此前**没有任何断裂实验**。门禁自己失效时，没人会知道。
#
# 四步，任何一步不符即 exit 1：
#   0) 自证：夹具里那行确实能被 R1 的检测逻辑看见（复刻 `line.split("//")[0]` + 正则）；
#   1) 基线：全仓 R1 违规 0；
#   2) 注入 `let x = 1.0f32` 到 `crates/matia-core/src/line/` → **必须红**，且点名 R1 + 文件；
#   3) 移除 → 恢复绿，无残留。
#
# 用法：bash tools/fixtures/r1-float/run.sh
set -uo pipefail
# 注入探针期间必须持有门禁锁，否则并行者的 check-code-rules 会假红
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"; cd "$ROOT"

CHECK=(python3 tools/check-code-rules.py)
PROBE="crates/matia-core/src/line/__r1_probe.rs"
FIXTURES="tools/fixtures/r1-float"
TMP="$(mktemp -d)"; OUT="$TMP/out.txt"
cleanup() { rm -f "$PROBE"; rm -rf "$TMP"; }
trap cleanup EXIT INT TERM
fail() { echo "❌ 负控制失败：$1"; exit 1; }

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

echo "== 1) 基线：全仓 R1 违规 0 =="
"${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "基线就不绿（先修仓库）"; }
grep -q '静态规则检查：通过' "$OUT" || { cat "$OUT"; fail "基线不是「通过」"; }
grep -q '❌ R1' "$OUT" && { cat "$OUT"; fail "基线里已有 R1 违规"; }
echo "  ✅ 基线绿，R1 违规 0"

echo "== 2) 注入 float.rs 到 line/ → 必须红 =="
cp "$FIXTURES/float.rs" "$PROBE"
if "${CHECK[@]}" >"$OUT" 2>&1; then
  cat "$OUT"; fail "line/ 里出现 f32 竟然没报（R1 失灵）"
fi
grep -q '❌ R1' "$OUT" || { cat "$OUT"; fail "红了但不是 R1 报的"; }
grep -q '__r1_probe\.rs' "$OUT" || { cat "$OUT"; fail "报错没点名注入文件"; }
grep -q 'f32' "$OUT" || { cat "$OUT"; fail "报错没点出浮点类型"; }
echo "  ✅ $(grep '❌ R1' "$OUT" | head -1 | sed 's/^ *//')"

echo "== 3) 移除后必须恢复绿，且不留残渣 =="
rm -f "$PROBE"
[ ! -e "$PROBE" ] || fail "注入文件删不掉：$PROBE"
"${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "移除后未恢复绿"; }
grep -q '❌ R1' "$OUT" && { cat "$OUT"; fail "移除后仍有 R1 违规"; }
echo "  ✅ 恢复绿；line/ 无残留"
echo
echo "✅ R1 负控制通过（能红能绿，且红的是对的那一个）"
