#!/usr/bin/env bash
# R2（tools/check-code-rules.py 的 R2：core 非测试代码禁 unwrap/expect/panic!/println!/dbg!）
# 的负控制 —— A-15。
#
# 为什么要它：R2 是 AGENTS.md「三条硬禁令」之一，此前没有断裂实验。
#
# 五步，任何一步不符即 exit 1：
#   0) 自证：`unwrap` 能被 R2 的检测逻辑看见；且**同样一段代码放进 `#[cfg(test)]` 后
#      看不见**（证明 R2 真做了 strip_cfg_test，不是整文件 grep——
#      否则仓内数千个测试里的 unwrap 会让 R2 永久红，而"永远红"和"永远绿"一样没有信息量）；
#   1) 基线：全仓 R2 违规 0；
#   2) 注入非测试 unwrap 到 `crates/matia-core/src/` → **必须红**，点名 R2 + 文件 + unwrap；
#   3) 注入「只在 cfg(test) 里的 unwrap」→ **必须仍绿**；
#   4) 移除 → 恢复绿，无残留。
#
# 用法：bash tools/fixtures/r2-unwrap/run.sh
set -uo pipefail
# 注入探针期间必须持有门禁锁，否则并行者的 check-code-rules 会假红
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"; cd "$ROOT"

CHECK=(python3 tools/check-code-rules.py)
PROBE="crates/matia-core/src/__r2_probe.rs"
FIXTURES="tools/fixtures/r2-unwrap"
TMP="$(mktemp -d)"; OUT="$TMP/out.txt"
cleanup() { rm -f "$PROBE"; rm -rf "$TMP"; }
trap cleanup EXIT INT TERM
fail() { echo "❌ 负控制失败：$1"; exit 1; }

echo "== 0) 自证：检测逻辑能看见 unwrap，且 cfg(test) 里的看不见 =="
python3 - "$FIXTURES/unwrap.rs" "$FIXTURES/unwrap_in_test.rs" <<'PY' || exit 1
import re, sys

def strip_cfg_test(src):
    """与 check-code-rules.py 的 strip_cfg_test 同义的最小复刻：
    丢掉从 `#[cfg(test)]` 到其后花括号块结束的内容。"""
    out, i = [], 0
    while True:
        j = src.find("#[cfg(test)]", i)
        if j < 0:
            out.append(src[i:]); break
        out.append(src[i:j])
        k = src.find("{", j)
        if k < 0:
            break
        depth = 0
        while k < len(src):
            if src[k] == "{":
                depth += 1
            elif src[k] == "}":
                depth -= 1
                if depth == 0:
                    break
            k += 1
        i = k + 1
    return "".join(out)

PAT = re.compile(r'\.unwrap\(\)')
non_test = open(sys.argv[1], encoding="utf-8").read()
in_test = open(sys.argv[2], encoding="utf-8").read()
hit_non = bool(PAT.search(strip_cfg_test(non_test)))
hit_test = bool(PAT.search(strip_cfg_test(in_test)))
print("  非测试夹具剥离后仍见 unwrap：%s（应为 True）" % hit_non)
print("  cfg(test) 夹具剥离后仍见 unwrap：%s（应为 False）" % hit_test)
if not hit_non:
    print("  ❌ 夹具太弱：检测逻辑看不见它")
    sys.exit(1)
if hit_test:
    print("  ❌ strip_cfg_test 没生效：测试里的 unwrap 也会被判违规（会把门禁变成永远红）")
    sys.exit(1)
print("  ✅ 该看见的看见、该剥掉的剥掉")
PY

echo "== 1) 基线：全仓 R2 违规 0 =="
"${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "基线就不绿"; }
grep -q '❌ R2' "$OUT" && { cat "$OUT"; fail "基线里已有 R2 违规"; }
echo "  ✅ 基线绿，R2 违规 0"

echo "== 2) 注入非测试 unwrap → 必须红 =="
cp "$FIXTURES/unwrap.rs" "$PROBE"
if "${CHECK[@]}" >"$OUT" 2>&1; then
  cat "$OUT"; fail "非测试代码出现 unwrap 竟然没报（R2 失灵）"
fi
grep -q '❌ R2' "$OUT" || { cat "$OUT"; fail "红了但不是 R2 报的"; }
grep -q '__r2_probe\.rs' "$OUT" || { cat "$OUT"; fail "报错没点名注入文件"; }
grep -q 'unwrap' "$OUT" || { cat "$OUT"; fail "报错没点出 unwrap"; }
echo "  ✅ $(grep '❌ R2' "$OUT" | head -1 | sed 's/^ *//')"

echo "== 3) 注入「只在 cfg(test) 里」的 unwrap → 必须仍绿 =="
cp "$FIXTURES/unwrap_in_test.rs" "$PROBE"
if ! "${CHECK[@]}" >"$OUT" 2>&1; then
  grep -q '❌ R2' "$OUT" && { cat "$OUT"; fail "cfg(test) 里的 unwrap 被误报（strip_cfg_test 失效）"; }
  cat "$OUT"; fail "注入 cfg(test) 夹具后整体不绿（但不是 R2）"
fi
echo "  ✅ 测试里的 unwrap 未被误报"

echo "== 4) 移除后必须恢复绿，且不留残渣 =="
rm -f "$PROBE"
[ ! -e "$PROBE" ] || fail "注入文件删不掉：$PROBE"
"${CHECK[@]}" >"$OUT" 2>&1 || { cat "$OUT"; fail "移除后未恢复绿"; }
grep -q '❌ R2' "$OUT" && { cat "$OUT"; fail "移除后仍有 R2 违规"; }
echo "  ✅ 恢复绿；src/ 无残留"
echo
echo "✅ R2 负控制通过（能红能绿，且红的是对的那一个）"
