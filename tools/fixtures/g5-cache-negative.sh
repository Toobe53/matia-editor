#!/usr/bin/env bash
# G5 清单门缓存（R-52②，tools/check-verify-list.sh）的负控制 ——
# 证明缓存**会命中、会失效、坏了不假绿**，且语义（清单条目 → 必须存在测试名）没有被缓存动过。
#
# 六步（任务卡 a–f）+ 一步附加自证 g（任务卡要求缓存键含「测试源文件」，必须证明它真的在键里）：
#   a) 冷跑（清空缓存）→ 绿，且确实「未命中 → 重算 → 写缓存」；
#   b) warm 再跑 → 命中，耗时显著下降（<5s 且 < 冷跑）；
#   c) 在清单副本里注入假测试名 test_nonexistent_zzz_cache_probe（**同一 LIST_DIR 路径，只改内容**）
#      → 缓存键必须变化 → 未命中 → 红且点名该测试名；
#   d) 删掉注入 → 绿，且 key 回到 a/b 的 key（命中先前条目）→ 证明「再失效」不是残留旧结论；
#   e) MATIA_G5_NO_CACHE=1 强制禁用 → 绿且不读不写缓存；再清空缓存跑 → 绿
#      （缓存缺失时也必须正确，不能靠缓存 correctness）；
#   f) 把缓存 meta 截断（写坏缓存）→ 必须回退重算、不假绿：
#        f1 干净清单 + 坏缓存 → 绿，但输出必须是「未命中（缓存损坏…）」而不是「命中」；
#        f2 注入假测试名 + 伪造一个同键的有效缓存项后再写坏 → 必须红且点名
#           （坏缓存不能把该红的判绿）。
#   g) 临时往测试源码尾部追加一行注释（测试名不变、内容变了）→ 键必须变化（未命中）；
#      逐字节复原后必须命中回原来的 key → 证明缓存键含测试源文件内容，不是只 hash docs。
#
# 隔离与无残留（对应任务卡「不改工作树」）：
#   - MATIA_G5_CACHE_DIR 指向 mktemp 目录：不碰真实 target/.cache 下的缓存；
#   - 清单注入只改 mktemp 里的 docs 副本，用 LIST_DIR 指向它 → **工作树完全不动**；
#   - g 的源码注入是明确 trap 复原 + sha256 断言 + 结尾 `git status --porcelain` 前后相等。
#
# 用法：bash tools/fixtures/g5-cache-negative.sh
# 建议带 CARGO_TARGET_DIR 跑（见 AGENTS.md 并行开发规则）。首次（cargo 目标未构建）会慢，
# 那是正常的冷构建；门缓存只省「已构建后」的枚举。
set -uo pipefail
# 注入探针 / 改写临时缓存期间必须持有门禁锁，避免与并行者的门禁互相干扰。
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; cd "$ROOT"

CHECK="tools/check-verify-list.sh"
PROBE="test_nonexistent_zzz_cache_probe"
TMP="$(mktemp -d -t matia-g5-cache-negative)"
LIST="$TMP/verify"     # LIST_DIR：docs/verify 的副本，注入只发生在这里
CACHE="$TMP/cache"     # MATIA_G5_CACHE_DIR：夹具独占的缓存目录
OUT="$TMP/out.txt"
DOC_BAK=""             # 注入了假测试名时的干净备份
PROBE_SRC=""           # g 步的测试源探针文件
SRC_BAK=""

case "$CACHE" in
  "$TMP"/*) ;;
  *) echo "❌ 夹具自检失败：缓存目录 ${CACHE} 不在临时目录（会碰真实缓存）"; exit 1 ;;
esac

cleanup() {
  [ -n "$DOC_BAK" ] && [ -f "$DOC_BAK" ] && cp "$DOC_BAK" "$LIST/doc.verify.md" 2>/dev/null
  [ -n "$PROBE_SRC" ] && [ -n "$SRC_BAK" ] && [ -f "$SRC_BAK" ] && cp "$SRC_BAK" "$PROBE_SRC" 2>/dev/null
  matia_gate_unlock
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

fail() {
  echo "❌ 负控制失败：$1"
  if [ -f "$OUT" ]; then echo "--- 门输出（尾部 20 行）---"; tail -20 "$OUT"; fi
  exit 1
}

now_ms() { python3 -c 'import time; print(int(time.time() * 1000))'; }
sha_of() {
  if command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1" | awk '{print $1}'
  else sha256sum "$1" | awk '{print $1}'; fi
}
key_of() { grep -oE 'key=[0-9a-f]{16}' "$1" | head -1 | cut -d= -f2; }

# run_gate <log> [list_dir]：用夹具独占的缓存目录跑门；返回门的 exit code
run_gate() {
  LIST_DIR="${2:-$LIST}" MATIA_G5_CACHE_DIR="$CACHE" bash "$CHECK" >"$1" 2>&1
}
timed_run() {  # 设 RUN_RC / RUN_MS
  local t0 t1
  RUN_RC=0
  t0="$(now_ms)"
  run_gate "$@" || RUN_RC=$?
  t1="$(now_ms)"
  RUN_MS=$((t1 - t0))
}
assert_green() {  # assert_green <说明> [允许的输出文件]
  [ "${RUN_RC:-1}" -eq 0 ] || fail "$1：门 exit=${RUN_RC}（要求 0）"
  grep -q 'G5 通过' "$OUT" || fail "$1：输出里没有「G5 通过」"
}
assert_red() {
  [ "${RUN_RC:-0}" -eq 1 ] || fail "$1：门 exit=${RUN_RC}（要求 1）"
  grep -q 'G5 未通过' "$OUT" || fail "$1：输出里没有「G5 未通过」"
}
truncate_metas() {
  local m tmp n=0
  for m in "$CACHE"/*.meta; do
    [ -f "$m" ] || continue
    tmp="$TMP/meta.tmp.$$"
    head -c 17 "$m" > "$tmp" 2>/dev/null || : > "$tmp"
    mv "$tmp" "$m"
    n=$((n + 1))
  done
  [ "$n" -gt 0 ] || fail "缓存目录里没有 meta 可以写坏（缓存没写进去？）"
  echo "  · 已把 ${n} 个 meta 截断到 17 字节"
}

cp -R docs/verify "$LIST"
cp -R "$LIST" "$TMP/verify.orig"
STATUS_BEFORE="$(git status --porcelain)"

echo "== a) 冷跑（清空缓存）→ 必须绿且真正枚举 =="
rm -rf "$CACHE"
timed_run "$OUT"
assert_green "冷跑"
grep -q 'G5 缓存：未命中' "$OUT" || fail "冷跑居然不是未命中（缓存没清干净？）"
grep -q 'G5 缓存：已写入' "$OUT" || fail "冷跑没有写缓存（命中率无从谈起）"
[ -n "$(ls -1 "$CACHE"/*.meta 2>/dev/null)" ] || fail "缓存目录里没有 meta"
K0="$(key_of "$OUT")"
[ -n "$K0" ] || fail "冷跑输出里取不到 key"
COLD_MS="$RUN_MS"
echo "  ✅ exit 0；未命中→重算→写缓存；key=${K0}…；耗时 ${COLD_MS}ms"

echo "== b) warm 再跑 → 必须命中且耗时显著下降 =="
timed_run "$OUT"
assert_green "warm"
grep -q 'G5 缓存：命中' "$OUT" || fail "warm 没有命中缓存"
grep -q 'G5 缓存：未命中' "$OUT" && fail "warm 同时出现命中与未命中"
K_WARM="$(key_of "$OUT")"
[ "$K_WARM" = "$K0" ] || fail "warm 的 key=${K_WARM} 与冷跑 key=${K0} 不一致（键不稳定）"
[ "$RUN_MS" -lt 5000 ] || fail "warm 耗时 ${RUN_MS}ms 超过 5s 目标"
[ "$RUN_MS" -lt "$COLD_MS" ] || fail "warm ${RUN_MS}ms 没有比冷跑 ${COLD_MS}ms 快"
echo "  ✅ 命中；cold=${COLD_MS}ms → warm=${RUN_MS}ms（下降 $((COLD_MS - RUN_MS))ms，<5s）"

echo "== c) 注入假测试名（同一 LIST_DIR 路径，只改内容）→ 键变、重算、红且点名 =="
DOC_BAK="$TMP/doc.inject.bak"
cp "$LIST/doc.verify.md" "$DOC_BAK"
printf '\n- [ ] 负控制注入（不存在的测试名）（%s）\n' "$PROBE" >> "$LIST/doc.verify.md"
timed_run "$OUT"
assert_red "注入假测试名"
grep -q 'G5 缓存：未命中' "$OUT" || fail "注入后缓存没失效（缓存键没含 LIST_DIR 内容？）"
grep -q "$PROBE" "$OUT" || fail "红了但没点名 ${PROBE}"
K_INJECT="$(key_of "$OUT")"
[ "$K_INJECT" != "$K0" ] || fail "注入后 key 仍是 ${K0}（清单内容没进缓存键）"
echo "  ✅ exit 1；未命中→重算；点名 ${PROBE}；key=${K_INJECT}…（≠ 冷跑 key）"

echo "== d) 删掉注入 → 必须绿，且 key 回到冷跑的 key（缓存再失效） =="
cp "$DOC_BAK" "$LIST/doc.verify.md"
timed_run "$OUT"
assert_green "删除注入后"
grep -q 'G5 缓存：命中' "$OUT" || fail "删除注入后没有回到缓存命中（key 没回到原值 → 键不稳定/旧结论残留）"
K_BACK="$(key_of "$OUT")"
[ "$K_BACK" = "$K0" ] || fail "删除注入后 key=${K_BACK}，应回到 ${K0}"
grep -q "$PROBE" "$OUT" && fail "删除注入后恢复运行仍点名 ${PROBE}（旧结论残留）"
echo "  ✅ exit 0；命中；key 回到 ${K0}…；注入的测试名不再出现"

echo "== e) 强制禁用 + 清空缓存 → 都必须仍绿（MATIA_G5_NO_CACHE=1） =="
# e1：缓存里已有 d 命中过的有效条目 → 强制禁用时必须绕过它（不读不写），仍然绿
CACHE_FILES_BEFORE="$(find "$CACHE" -type f | LC_ALL=C sort)"
t0="$(now_ms)"
MATIA_G5_NO_CACHE=1 LIST_DIR="$LIST" MATIA_G5_CACHE_DIR="$CACHE" bash "$CHECK" >"$OUT" 2>&1
RUN_RC=$?
RUN_MS=$(( $(now_ms) - t0 ))
assert_green "强制禁用缓存"
grep -q 'G5 缓存：已禁用' "$OUT" || fail "MATIA_G5_NO_CACHE=1 没有打印「已禁用」"
grep -q 'G5 缓存：命中' "$OUT" && fail "强制禁用后居然还命中缓存（没真正绕过）"
grep -q 'G5 缓存：已写入' "$OUT" && fail "强制禁用后居然写了缓存"
CACHE_FILES_AFTER="$(find "$CACHE" -type f | LC_ALL=C sort)"
[ "$CACHE_FILES_BEFORE" = "$CACHE_FILES_AFTER" ] || fail "强制禁用期间缓存目录被改动（文件集合变了）"
echo "  ✅ e1 exit 0；「已禁用」且未读未写缓存；耗时 ${RUN_MS}ms"
# e2：缓存缺失时也必须正确
rm -rf "$CACHE"
timed_run "$OUT"
assert_green "清缓存后"
grep -q 'G5 缓存：未命中' "$OUT" || fail "清缓存后不是未命中"
[ -n "$(ls -1 "$CACHE"/*.meta 2>/dev/null)" ] || fail "清缓存后没有重新写缓存"
echo "  ✅ e2 exit 0；未命中→重算→写缓存；耗时 ${RUN_MS}ms"

echo "== f) 写坏缓存 meta（截断）→ 回退重算，不假绿 =="
# f1：干净清单 + 坏缓存 → 必须绿，而且必须是「因缓存损坏而重算」而非「命中坏缓存」
truncate_metas
timed_run "$OUT"
assert_green "f1 干净清单+坏缓存"
grep -q 'G5 缓存：未命中（缓存损坏' "$OUT" || fail "f1 没有按「缓存损坏」回退重算（难道把坏 meta 当命中？）"
grep -q 'G5 缓存：已写入' "$OUT" || fail "f1 回退重算后没有重写缓存"
echo "  ✅ f1 exit 0；输出「未命中（缓存损坏…）」→ 重算后绿"

# f2：先让注入后的清单有一个**有效缓存项**，再把它写坏 → 此时若把坏缓存当命中就会漏掉
#     清单里那条不存在的测试名（假绿），所以必须红且点名。
printf '\n- [ ] 负控制注入（不存在的测试名）（%s）\n' "$PROBE" >> "$LIST/doc.verify.md"
timed_run "$OUT"          # 注入后的清单冷跑一次：红，同时写入该 key 的有效缓存项
assert_red "f2 预置注入清单缓存项"
truncate_metas            # 现在把包括该键在内的所有 meta 写坏
timed_run "$OUT"
assert_red "f2 坏缓存+注入假测试名"
grep -q 'G5 缓存：未命中（缓存损坏' "$OUT" || fail "f2 没有走「缓存损坏」回退路径"
grep -q "$PROBE" "$OUT" || fail "f2 红了但没点名 ${PROBE}（坏缓存把该看的条目吞了）"
cp "$DOC_BAK" "$LIST/doc.verify.md"
echo "  ✅ f2 exit 1；坏缓存→回退重算→点名 ${PROBE}（没有假绿）"

echo "== g) 附加自证：测试源码内容变化也必须让键失效（键含测试源文件，不是只 hash docs） =="
PROBE_SRC="$(find crates -path '*/tests/*' -name '*.rs' -type f | LC_ALL=C sort | head -1)"
[ -n "$PROBE_SRC" ] || fail "找不到可用于 g 步的测试源文件"
SRC_BAK="$TMP/src.bak"
cp "$PROBE_SRC" "$SRC_BAK"
SRC_SHA0="$(sha_of "$PROBE_SRC")"
# g0：干净源码 + 真实 docs/verify → 冷跑，拿到源码未变时的 key
timed_run "$OUT" docs/verify
assert_green "g0 干净源码冷跑"
grep -q 'G5 缓存：未命中' "$OUT" || fail "g0 不是未命中（缓存没隔离干净？）"
K_REAL="$(key_of "$OUT")"
# g1：只往测试源码尾部追加一行注释（测试名不变，内容变了）→ key 必须变、必须重算
printf '\n// g5-cache-negative：临时探针，用于证明缓存键含测试源文件内容（trap 复原）\n' >> "$PROBE_SRC"
timed_run "$OUT" docs/verify
assert_green "g1 源码内容变化后"
grep -q 'G5 缓存：未命中' "$OUT" || fail "源码变了却命中缓存（键没含测试源文件内容 → 测试改名/删除时会假绿！）"
K_SRC="$(key_of "$OUT")"
[ "$K_SRC" != "$K_REAL" ] || fail "源码内容变化后 key 没变（${K_REAL}）"
# 逐字节复原 → 必须命中回 g0 的 key
cp "$SRC_BAK" "$PROBE_SRC"
SRC_SHA1="$(sha_of "$PROBE_SRC")"
[ "$SRC_SHA0" = "$SRC_SHA1" ] || fail "测试源码没有逐字节复原：${SRC_SHA0} ≠ ${SRC_SHA1}"
timed_run "$OUT" docs/verify
assert_green "g2 源码复原后"
grep -q 'G5 缓存：命中' "$OUT" || fail "源码复原后没有命中回原 key（键不稳定？）"
K_FINAL="$(key_of "$OUT")"
[ "$K_FINAL" = "$K_REAL" ] || fail "源码复原后 key=${K_FINAL}，应回到 ${K_REAL}"
echo "  ✅ 源码内容变化 → 未命中（key=${K_SRC}…≠${K_REAL}…）；复原 → 命中回 ${K_REAL}…"

echo "== 收尾：工作树与仓库缓存无残留 =="
STATUS_AFTER="$(git status --porcelain)"
[ "$STATUS_BEFORE" = "$STATUS_AFTER" ] \
  || { printf '%s\n' "--- before ---" "$STATUS_BEFORE" "--- after ---" "$STATUS_AFTER"; fail "跑完后工作树变了（夹具/门有残留写入）"; }
echo "  ✅ git status --porcelain 前后相等（清单注入只在临时副本，源码注入已逐字节复原）"

echo
echo "✅ G5 缓存负控制通过（a 冷跑绿 / b warm 命中<5s / c 注入必红且点名 / d 恢复回到原 key / e 禁用与清缓存均正确 / f 坏缓存回退不假绿 / g 源码变化必失效）"
