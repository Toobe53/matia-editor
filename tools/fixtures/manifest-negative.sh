#!/usr/bin/env bash
# G5b（tools/check-verify-manifest.sh：清单条目只能增不能删）的负控制 —— A-15。
#
# 为什么要它：G5b 管的正是「删一条清单 + 删掉对应测试」这套自洽的消失。
# 如果它自己失效，不变量会一条条静默蒸发而门照样绿。
#
# 六步，任何一步不符即 exit 1：
#   0) 自证：条目抽取器对当前 docs/verify 抽得出条目（防「抽到空集 = 永远绿」）；
#   1) 基线：锁与清单一致；
#   2) 在清单副本里**删一条** → 必须红，且点名被删的测试名；
#   3) 对删过的副本跑 `--bless` → 必须绿（bless 是唯一合法出口）；
#   4) 恢复真实锁文件 → 必须重新绿，且 sha256 与开始时**逐字节相同**；
#   5) 往真实清单里**加一条不存在的测试名** → 必须红（新增条目未 bless 也要被看见）。
#
# ⚠ 第 3 步会临时改写 tools/verify-manifest.lock（该脚本的 MANIFEST 路径不可覆盖）。
#   备份 + trap + 第 4 步的 sha256 断言三重保证它会复原；仓库本身也在 git 下。
#
# 用法：bash tools/fixtures/manifest-negative.sh
set -uo pipefail
# 注入探针期间必须持有门禁锁，否则并行者的 check-code-rules 会假红
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"

CHECK="tools/check-verify-manifest.sh"
LOCK="tools/verify-manifest.lock"
REAL_LIST="docs/verify"
REAL_DOC="$REAL_LIST/doc.verify.md"
TMP="$(mktemp -d)"
LIST="$TMP/list"
OUT="$TMP/out.txt"

sha() { shasum -a 256 "$1" | awk '{print $1}'; }
LOCK_SHA0="$(sha "$LOCK")"
cp "$LOCK" "$TMP/lock.bak"
cp -R "$REAL_LIST" "$LIST"
cp "$REAL_DOC" "$TMP/doc.bak"

cleanup() {
  cp "$TMP/lock.bak" "$LOCK" 2>/dev/null || true
  cp "$TMP/doc.bak" "$REAL_DOC" 2>/dev/null || true
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM
fail() { echo "❌ 负控制失败：$1"; exit 1; }

echo "== 0) 自证：条目抽取器能抽出条目（防空集永远绿）=="
ENTRIES="$(bash "$CHECK" --bless >/dev/null 2>&1; wc -l < "$LOCK" | tr -d ' ')"
cp "$TMP/lock.bak" "$LOCK"     # 立刻复原 0 步的 bless
[ "${ENTRIES:-0}" -gt 100 ] || fail "锁里只有 ${ENTRIES:-0} 条条目（空集会让 G5b 永远绿）"
echo "  ✅ 条目数 $ENTRIES > 100，非空集"

echo "== 1) 基线：锁与清单一致 =="
if ! bash "$CHECK" >"$OUT" 2>&1; then cat "$OUT"; fail "基线就不绿"; fi
grep -q 'G5b 通过' "$OUT" || { cat "$OUT"; fail "基线不是「G5b 通过」"; }
echo "  ✅ 基线绿"

echo "== 2) 删一条清单条目 → 必须红，且**恰好一条**、点名它 =="
VICTIM="test_doc_roundtrip"
# 直接在**真实**清单上删（已备份、trap 复原）。不能用 LIST_DIR 指向临时副本：
# 锁里存的是 `名字<TAB>路径`，临时副本的路径全变 → 125 条全被算成"删除"，
# 于是"删了会红"这个断言会因为错误的原因通过（本脚本第一版正是这样，已修）。
grep -q "${VICTIM}" "$REAL_DOC" || fail "找不到要删的条目 ${VICTIM}（清单变了？）"
grep -v "${VICTIM}" "$REAL_DOC" > "$TMP/doc.minus" || true
mv "$TMP/doc.minus" "$REAL_DOC"
grep -q "${VICTIM}" "$REAL_DOC" && fail "删除失败：条目还在"
if bash "$CHECK" >"$OUT" 2>&1; then
  cat "$OUT"; fail "删了条目竟然还绿（G5b 失灵）"
fi
grep -q '清单条目被删除' "$OUT" || { cat "$OUT"; fail "红了但不是「条目被删除」"; }
n_del="$(sed -n '/清单条目被删除/,/^❌\|^✅\|^$/p' "$OUT" | grep -c '^    - ' || true)"
[ "${n_del:-0}" -eq 1 ] || { cat "$OUT"; fail "期望恰好 1 条被删，实际 ${n_del:-0} 条（说明除删除外还有别的差异）"; }
grep -q "${VICTIM}" "$OUT" || { cat "$OUT"; fail "报错没点名被删的条目"; }
echo "  ✅ 恰好 1 条被删且点名：$(grep '^    - ' "$OUT" | head -1 | sed 's/^ */ /')"

echo "== 3) 对删过的清单 --bless → 必须绿（唯一合法出口）=="
bash "$CHECK" --bless >"$OUT" 2>&1 || { cat "$OUT"; fail "--bless 失败"; }
bash "$CHECK" >"$OUT" 2>&1 || { cat "$OUT"; fail "bless 之后仍红"; }
grep -q 'G5b 通过' "$OUT" || { cat "$OUT"; fail "bless 之后不是通过"; }
n_lock="$(wc -l < "$LOCK" | tr -d ' ')"
n_orig="$(wc -l < "$TMP/lock.bak" | tr -d ' ')"
[ "$n_lock" -eq $(( n_orig - 1 )) ] || fail "bless 后锁条目数不是原数-1（实际 ${n_lock}，原 ${n_orig}）"
echo "  ✅ bless 后绿（锁 $n_lock 条，比原来少 1）"

echo "== 4) 恢复真实清单与锁 → 必须重新绿，且逐字节复原 =="
cp "$TMP/doc.bak" "$REAL_DOC"
cp "$TMP/lock.bak" "$LOCK"
LOCK_SHA1="$(sha "$LOCK")"
[ "$LOCK_SHA0" = "$LOCK_SHA1" ] || fail "锁文件没复原：$LOCK_SHA0 ≠ $LOCK_SHA1"
bash "$CHECK" >"$OUT" 2>&1 || { cat "$OUT"; fail "恢复后不绿"; }
echo "  ✅ 逐字节复原（sha256 ${LOCK_SHA0:0:16}…）且绿"

echo "== 5) 加一条不存在的测试名 → 必须红 =="
printf '\n- [ ] 负控制注入（不存在的测试名）（test_manifest_probe_does_not_exist）\n' >> "$REAL_DOC"
if bash "$CHECK" >"$OUT" 2>&1; then
  cp "$TMP/doc.bak" "$REAL_DOC"
  cat "$OUT"; fail "新增未登记条目竟然还绿"
fi
cp "$TMP/doc.bak" "$REAL_DOC"
grep -q 'test_manifest_probe_does_not_exist' "$OUT" || { cat "$OUT"; fail "报错没点名新增条目"; }
echo "  ✅ 新增条目被看见：$(grep 'test_manifest_probe_does_not_exist' "$OUT" | head -1 | sed 's/^ */ /')"

bash "$CHECK" >"$OUT" 2>&1 || { cat "$OUT"; fail "收尾时清单门不绿"; }
LOCK_SHA2="$(sha "$LOCK")"
[ "$LOCK_SHA0" = "$LOCK_SHA2" ] || fail "收尾时锁被改动"
echo
echo "✅ G5b 负控制通过（删条目必红、bless 才绿、锁逐字节复原、新增也看得见）"
