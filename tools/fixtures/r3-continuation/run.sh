#!/usr/bin/env bash
# R3（tools/check-code-rules.py 的 R3：禁 unsafe）的负控制 —— A-14。
#
# 为什么需要这个夹具：R3 查 unsafe 之前要把字符串字面量剥掉（否则文案里写
# "unsafe" 就误报）。剥离正则在 A-14 之前**不认反斜杠续行**，于是遇到
#     "第一段 \
#      第二段"
# 时字符串永不闭合，后面的**字符串内容**被漏成代码 → 假红。
# 这个夹具就是那次假红的最小复现，并且双向验证：该绿的必须绿、该红的必须红。
#
# 五步，任何一步不符即 exit 1：
#   0) 夹具自证：老正则漏剥（能检出 unsafe），新正则不漏 —— 证明夹具真的能触发那个 bug；
#   1) 基线：全仓 R3 必须 0 违规，且统计行存在（防"规则没跑 = 永远绿"）；
#   2) 注入续行夹具 → **必须仍绿**（修复前这一步是红的）；
#   3) 注入真 unsafe → **必须红**，且是 R3 报的、点名注入文件（证明门禁没被弄钝）；
#   4) 移除 → 恢复绿，crates/ 无残留。
#
# 用法：bash tools/fixtures/r3-continuation/run.sh
set -uo pipefail
# 注入探针期间必须持有门禁锁，否则并行者的 check-code-rules 会假红
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"; cd "$ROOT"

CHECK=(python3 tools/check-code-rules.py)
PROBE="crates/matia-cli/src/__r3_probe.rs"
FIXTURES="tools/fixtures/r3-continuation"
TMP="$(mktemp -d)"
OUT="$TMP/out.txt"

cleanup() { rm -f "$PROBE"; rm -rf "$TMP"; }
trap cleanup EXIT INT TERM
fail() { echo "❌ 负控制失败：$1"; exit 1; }

echo "== 0) 夹具自证：老正则漏剥 / 新正则不漏 =="
python3 - "$FIXTURES/continuation.rs" <<'PY' || exit 1
import re, sys
body = open(sys.argv[1], encoding="utf-8").read()
body = re.sub(r'#!\[[^\]]*\]', '', body)
body = re.sub(r'^\s*//.*$', '', body, flags=re.M)
OLD = re.compile(r'"(?:\\.|[^"\\])*"')
NEW = re.compile(r'"(?:\\.|\\\n|[^"\\])*"')
old_leak = bool(re.search(r'\bunsafe\b', OLD.sub('""', body)))
new_leak = bool(re.search(r'\bunsafe\b', NEW.sub('""', body)))
print("  老正则剥离后仍见 unsafe：%s（应为 True，证明夹具能触发 bug）" % old_leak)
print("  新正则剥离后仍见 unsafe：%s（应为 False，证明修复有效）" % new_leak)
if not old_leak:
    print("  ❌ 夹具太弱：老正则都抓不到，这个负控制证明不了任何事")
    sys.exit(1)
if new_leak:
    print("  ❌ 新正则仍然漏剥：修复无效")
    sys.exit(1)
print("  ✅ 夹具能触发老 bug，且新正则已修好")
PY

echo "== 1) 基线：全仓 R3 必须 0 违规 =="
"${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "基线就不绿（先修仓库）"; }
grep -q '静态规则检查：通过' "$OUT" || { cat "$OUT"; fail "基线不是「通过」"; }
grep -q '❌ R3' "$OUT" && { cat "$OUT"; fail "基线里已有 R3 违规"; }
echo "  ✅ 基线绿，R3 违规 0"

echo "== 2) 注入续行夹具 → 必须仍绿 =="
cp "$FIXTURES/continuation.rs" "$PROBE"
if ! "${CHECK[@]}" >"$OUT" 2>&1; then
  grep -q '❌ R3' "$OUT" && { cat "$OUT"; fail "续行夹具被判 R3 违规（这正是 A-14 要修的假阳性）"; }
  cat "$OUT"; fail "注入续行夹具后整体不绿（但不是 R3）"
fi
echo "  ✅ 续行字符串里的 unsafe 未被误报"

echo "== 3) 注入真 unsafe → 必须红且点名 R3 =="
cp "$FIXTURES/real_unsafe.rs" "$PROBE"
if "${CHECK[@]}" >"$OUT" 2>&1; then
  cat "$OUT"; fail "真 unsafe 竟然没被抓到（门禁被弄钝了）"
fi
grep -q '❌ R3' "$OUT" || { cat "$OUT"; fail "红了但不是 R3 报的"; }
grep -q '__r3_probe\.rs' "$OUT" || { cat "$OUT"; fail "报错没点名注入文件"; }
echo "  ✅ 抓到真 unsafe：$(grep '❌ R3' "$OUT" | head -1 | sed 's/^ *//')"

echo "== 4) 移除后必须恢复绿，且不留残渣 =="
rm -f "$PROBE"
[ ! -e "$PROBE" ] || fail "注入文件删不掉：$PROBE"
"${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "移除后未恢复绿"; }
grep -q '❌ R3' "$OUT" && { cat "$OUT"; fail "移除后仍有 R3 违规"; }
echo "  ✅ 恢复绿；crates/ 无残留"

echo
echo "✅ R3 负控制通过（能红能绿，且红的是对的那一个）"
