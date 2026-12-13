#!/usr/bin/env bash
# 合并队列（bors/homu 的精简版，跑在本机）。
#
# 为什么要有这个脚本：
#   同树并行时「谁先提交谁就是主干」，红门只会通知"已经在主干里的人"。
#   合并队列把顺序反过来：**候选分支先在临时树里与 main 合并、在全门绿之后才允许进主干**，
#   于是主干永远是绿的（green main），红门只影响候选，不影响别人。
#   这就是 Rust 语言项目用 bors、GitHub 用 merge queue 解决的同一个问题。
#
# 用法：
#   bash scripts/integrate.sh list                       # 谁在排队（*/work 领先 main 的分支）
#   bash scripts/integrate.sh land [分支...]             # 旧行为：逐候选 合并→跑全门→落地/退回
#   bash scripts/integrate.sh land --batch [分支...]     # 批量落地：每候选 land → 全批一次 gates → 绿则整批落 main
#   bash scripts/integrate.sh land --tier land [分支...] # 同 --batch（新流程 land 档的别名）
#   bash scripts/integrate.sh land --tier gates [分支...]# 显式选择旧行为（逐候选全门）
#   bash scripts/integrate.sh land --dry-run             # 只验不合（预演，不动 main）
#   bash scripts/integrate.sh selftest                   # 正/负控制：证明能落也能挡（旧行为）
#   bash scripts/integrate.sh selftest --batch           # batch 模式自证：落 N 次 land / gates 只 1 次 / 红退回
#
# batch 模式（新流程，见 docs/dev/ai-velocity-guide.md §2.2/§3.2/§7）：
#   ① 逐候选与当前 main 合并到**同一个**临时集成树；
#   ② 每合并一个候选就在集成树里跑一次 `make land`（`MATIA_LAND_CMD` 可覆盖）；
#   ③ 全部 land 绿后跑**一次** `make gates`（`MATIA_GATES_CMD`）——全批只跑一次全门；
#   ④ 绿则把整批按顺序落 main（用一次 `git merge --ff-only` 原子前移，避免半批落地）；
#      红则指出哪个候选/哪一步红、回退临时树，**main 不动**；
#   ⑤ 旧行为（逐候选合并 + 逐候选全门）与 `selftest` 原样保留；`--tier gates` 显式选旧行为。
#   ⑥ 落地失败善后（R-55）：main 在集成期间被并发推进时，`git merge --ff-only` 必然再次失败——
#      脚本在移除临时树**之前**把整批结果钉到 `refs/matia/batch-final/<时间>`（否则 final_sha
#      失去唯一引用、gc 后可回收），并打印可执行善后：重跑本批（推荐）或 `git merge <rescue-ref>`。
#
# 环境变量（selftest 与排障用）：
#   MATIA_REPO              仓库根（默认本仓）
#   MATIA_MAIN              主干分支名（默认 main）
#   MATIA_LAND_CMD          候选级快速门（默认 `make land`；batch 模式每候选一次）
#   MATIA_GATES_CMD         全门命令（默认 `make gates`）
#   MATIA_KEEP=1            保留临时集成树（排障）
#   MATIA_MIN_AVAIL_KB      磁盘阈值 KB（默认 10485760 = 10 GiB，思路同 make disk-check）
#   MATIA_STALE_TARGET_DAYS 磁盘不足时只清「N 天以上未动」的 target/<worker>（默认 1）
#                           低磁盘清理会逐条列出被删目录与本次阈值（上面两个参数都可调）
#   MATIA_ALLOW_DIRTY=1     允许主干树有未提交改动（默认拒绝）
#
# 持久 target/integ：本脚本**从不删除** target/integ（构建缓存，见 guide §3.2）。
#   只有磁盘低于阈值时清旧的 target/<worker>，并打印提示；永远跳过 integ/debug/release。
set -uo pipefail

REPO="${MATIA_REPO:-$(cd "$(dirname "$0")/.." && pwd)}"
MAIN="${MATIA_MAIN:-main}"
LAND="${MATIA_LAND_CMD:-make land}"
GATES="${MATIA_GATES_CMD:-make gates}"
TGT="${MATIA_INTEG_TARGET:-$REPO/target/integ}"
say()  { printf '\n\033[1m== %s ==\033[0m\n' "$1"; }
ok()   { printf '  \033[32m✅\033[0m %s\n' "$1"; }
bad()  { printf '  \033[31m❌\033[0m %s\n' "$1"; }
warn() { printf '  \033[33m⚠\033[0m %s\n' "$1"; }
note() { printf '     %s\n' "$1"; }
die()  { bad "$1"; exit 2; }

g() { git -C "$REPO" "$@"; }

# ---------------------------------------------------------------- 磁盘 / 持久 target
# target/integ 是**持久**构建缓存（guide §3.2 / §0 规则 2）：本脚本从不删它。
# 磁盘不足时（阈值思路同 Makefile 的 disk-check：默认 10 GiB 可用）只清旧的
# target/<worker>——且只清「MATIA_STALE_TARGET_DAYS 天以上没动过」的，避免清掉
# 正在跑门禁的别的 worker。清理后仍不足只告警，不 abort（把决定权留给 integrator）。
disk_preflight() {
  local min_kb="${MATIA_MIN_AVAIL_KB:-10485760}"
  local avail_kb
  avail_kb="$(df -k "$REPO" 2>/dev/null | awk 'NR == 2 { print $4 }')"
  case "${avail_kb:-}" in ''|*[!0-9]*) return 0 ;; esac
  [ "$avail_kb" -lt "$min_kb" ] || return 0

  warn "磁盘只剩 $((avail_kb / 1024)) MB（阈值 $((min_kb / 1024)) MB = MATIA_MIN_AVAIL_KB，同 make disk-check）"
  note "只清旧的 target/<worker>；target/integ 是持久构建缓存，不清理"
  local days="${MATIA_STALE_TARGET_DAYS:-1}" tdir="$REPO/target" cleaned=0 cleaned_names=""
  local tgt_real=""
  [ -e "$TGT" ] && tgt_real="$(cd "$TGT" 2>/dev/null && pwd -P)"
  if [ -d "$tdir" ]; then
    local d base
    while IFS= read -r d; do
      base="${d##*/}"
      # 永久跳过：集成树 / 常规 cargo 产物目录（名字可能被 MATIA_INTEG_TARGET 覆盖）
      case "$base" in
        integ|debug|release|doc|docs)
          note "跳过 target/${base}（持久/共享缓存，保留）"
          continue ;;
      esac
      if [ -n "$tgt_real" ] && [ "$(cd "$d" 2>/dev/null && pwd -P)" = "$tgt_real" ]; then
        note "跳过 target/${base}（= 本次集成 target，保留）"
        continue
      fi
      note "清理旧 target/${base}（mtime > ${days} 天，给集成树腾空间）"
      rm -rf -- "$d" && { cleaned=$((cleaned + 1)); cleaned_names="$cleaned_names $base"; }
    done < <(find "$tdir" -mindepth 1 -maxdepth 1 -type d -mtime "+$days" 2>/dev/null)
  fi
  if [ "$cleaned" -eq 0 ]; then
    note "没有可清的旧 target/<worker>（清理条件：mtime > ${days} 天，MATIA_STALE_TARGET_DAYS 可调）"
    note "请手动检查 target/<worker> 与 /tmp（不要删 target/integ）"
  else
    note "已清 ${cleaned} 个旧 target/<worker>（${tdir}）：${cleaned_names# }"
    note "清理条件：可用 < ${min_kb} KB（MATIA_MIN_AVAIL_KB）且 mtime > ${days} 天（MATIA_STALE_TARGET_DAYS）"
    note "磁盘仍不足时请手工再清，保留 target/integ"
  fi
  local after_kb
  after_kb="$(df -k "$REPO" 2>/dev/null | awk 'NR == 2 { print $4 }')"
  case "${after_kb:-}" in ''|*[!0-9]*) return 0 ;; esac
  [ "$after_kb" -ge "$min_kb" ] ||
    warn "清理后仍只剩 $((after_kb / 1024)) MB（阈值 ${min_kb} KB）；继续运行，但门禁可能因磁盘失败"
  return 0
}

# ---------------------------------------------------------------- 队列
candidates() {
  # 默认队列 = 所有 */work 分支里领先 main 的
  g for-each-ref --format='%(refname:short)' 'refs/heads/*/work' 2>/dev/null | while read -r br; do
    n="$(g rev-list --count "$MAIN..$br" 2>/dev/null || echo 0)"
    [ "${n:-0}" -gt 0 ] && printf '%s %s\n' "$n" "$br"
  done
}

cmd_list() {
  say "队列（repo=$REPO  main=${MAIN}）"
  local rows
  rows="$(candidates)"
  if [ -z "$rows" ]; then
    note "空：没有 */work 分支领先 $MAIN"
    return 0
  fi
  printf '%s\n' "$rows" | while read -r n br; do
    printf '  %-22s %2s 个提交  %s\n' "$br" "$n" "$(g log -1 --format='%h %s' "$br")"
  done
  say "主干"
  note "$(g log -1 --format='%h %s')"
}

# ---------------------------------------------------------------- 单候选（旧行为）
# preflight：队列的前提是「主干树是干净的」。脏树会让 --ff-only 在最后一步才失败，
# 白跑一整轮全门（实测 19–32s），且错误信息会误指向"main 被并发改动"。
require_clean_tree() {
  local dirty_n
  dirty_n="$(g status --porcelain | wc -l | tr -d ' ')"
  if [ "${dirty_n:-0}" -ne 0 ] && [ "${MATIA_ALLOW_DIRTY:-0}" != "1" ]; then
    bad "主干树有 $dirty_n 个未提交改动，队列拒绝运行（green main 的前提是干净树）"
    g status --porcelain | head -8 | sed 's/^/     /'
    note "处置：git stash / 提交到候选分支 / 或明确知道后果时 MATIA_ALLOW_DIRTY=1"
    return 2
  fi
  return 0
}

# 落地 ff 失败时的善后（R-55①）：把集成结果钉到一个 ref 上。
# 为什么必须钉：临时集成树随后会被移除，commit 失去唯一引用 → 没有 ref 的 sha 会被 git gc 回收，
# 提示用户 `git merge <sha>` 就可能变成 Object does not exist。钉 ref 之后提示才是**可执行**的。
# 为什么提示里不能再写 --ff-only：main 已被并发推进时 main 不再是该 sha 的祖先，--ff-only 必然再失败。
pin_rescue_ref() { # <结果 sha> <batch|single> → stdout: ref 名；失败返回非 0
  local sha="$1" label="$2" ref
  ref="refs/matia/${label}-final/$(date +%Y%m%d-%H%M%S)"
  g update-ref "$ref" "$sha" >/dev/null 2>&1 || return 1
  printf '%s' "$ref"
}

# 在临时树里把候选合到 main，跑全门；成功返回 0 并 echo 合并后的 sha
integrate_one() {
  local br="$1" dry="$2"
  local tmp merge_sha base_sha
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/matia-integ.XXXXXX")"

  if ! g worktree add --detach "$tmp/wt" "$MAIN" >/dev/null 2>&1; then
    bad "无法创建集成树（$tmp/wt）"; rm -rf "$tmp"; return 1
  fi
  base_sha="$(git -C "$tmp/wt" rev-parse HEAD)"

  say "候选 $br"
  note "基线 $MAIN = $(g rev-parse --short "$MAIN")"

  # 能快进就快进（保持线性历史）；有分叉才造合并提交，且消息写清来源。
  # 本仓历史一直是线性的，队列不该只为了"记录"而引入分叉。
  local cand_subj cand_sha
  cand_subj="$(g log -1 --format='%s' "$br")"
  cand_sha="$(g rev-parse --short "$br")"
  if g merge-base --is-ancestor "$MAIN" "$br"; then
    if ! git -C "$tmp/wt" merge --ff-only "$br" >"$tmp/merge.log" 2>&1; then
      bad "快进失败，退回候选（main 未动）"; tail -5 "$tmp/merge.log" | sed 's/^/     /'
      g worktree remove --force "$tmp/wt" >/dev/null 2>&1; rm -rf "$tmp"; return 1
    fi
    ok "快进（无分叉）：$(git -C "$tmp/wt" log -1 --format='%h %s')"
  else
    if ! git -C "$tmp/wt" merge --no-ff -m "Merge $br ($cand_sha): $cand_subj" "$br" \
         >"$tmp/merge.log" 2>&1; then
      bad "合并冲突，退回候选（main 未动）"
      sed -n '1,8p' "$tmp/merge.log" | sed 's/^/     /'
      git -C "$tmp/wt" merge --abort >/dev/null 2>&1
      g worktree remove --force "$tmp/wt" >/dev/null 2>&1; rm -rf "$tmp"
      return 1
    fi
    ok "合并干净（有分叉，造合并提交）：$(git -C "$tmp/wt" log -1 --format='%h %s')"
  fi
  merge_sha="$(git -C "$tmp/wt" rev-parse HEAD)"

  note "在集成树跑全门：${GATES}（target=${TGT}，持久不清理）"
  mkdir -p "$TGT"
  local t0 t1 log="$tmp/gates.log"
  t0="$(date +%s)"
  if ! ( cd "$tmp/wt" && CARGO_TARGET_DIR="$TGT" bash -c "$GATES" ) >"$log" 2>&1 </dev/null; then
    t1="$(date +%s)"
    bad "全门未通过（$((t1 - t0))s），退回候选；$MAIN 未动"
    printf '     %s\n' "---- 门日志末 20 行 ----"
    tail -20 "$log" | sed 's/^/     /'
    g worktree remove --force "$tmp/wt" >/dev/null 2>&1; rm -rf "$tmp"
    return 1
  fi
  t1="$(date +%s)"
  ok "全门通过（$((t1 - t0))s）"
  grep -E '✅|PASS|通过' "$log" | tail -3 | sed 's/^/     /'

  if [ "$dry" -eq 1 ]; then
    note "--dry-run：不落地。合并结果 sha=${merge_sha}"
    note "（临时树随后移除，该 sha 无 ref 引用、gc 后不可恢复；要收口请正式跑：bash scripts/integrate.sh land ${br}）"
  else
    if g merge --ff-only "$merge_sha" >/dev/null 2>&1; then
      ok "已落地 $MAIN → $(g rev-parse --short "$MAIN")"
    else
      local main_now rescue_ref=""
      main_now="$(g rev-parse "$MAIN")"
      if [ "$main_now" != "$base_sha" ]; then
        bad "快进失败：${MAIN} 在集成期间被并发推进（$(g rev-parse --short "$base_sha") → $(g rev-parse --short "$MAIN")）；候选未落地"
      else
        bad "快进失败：${MAIN} 未前进，但主干树有冲突的未提交改动；候选未落地"
      fi
      note "候选已通过全门；合并结果 sha=${merge_sha}"
      # R-55①：临时树马上移除 → 该 sha 需要 ref 才不会被 gc；然后再打印真能执行的善后。
      rescue_ref="$(pin_rescue_ref "$merge_sha" single)" || rescue_ref=""
      if [ -n "$rescue_ref" ]; then
        ok "已在移除临时树前钉住结果：${rescue_ref} → ${merge_sha}"
        note "善后（不要再用 --ff-only，它必然再次失败）："
        note "  ① 推荐：重跑候选：bash scripts/integrate.sh land ${br}"
        note "  ② 或直接合并：git merge ${rescue_ref}（跳过对新 main 的复验，风险自判）"
        note "     收口后清理：git update-ref -d ${rescue_ref}"
      else
        warn "无法创建 rescue ref；临时树移除前请手工：git branch matia-single-final ${merge_sha}"
      fi
      g worktree remove --force "$tmp/wt" >/dev/null 2>&1; rm -rf "$tmp"
      return 1
    fi
  fi

  if [ "${MATIA_KEEP:-0}" = "1" ]; then
    note "MATIA_KEEP=1：保留集成树 $tmp/wt"
  else
    g worktree remove --force "$tmp/wt" >/dev/null 2>&1
    rm -rf "$tmp"
  fi
  return 0
}

# ---------------------------------------------------------------- batch 落地
# 新流程（docs/dev/ai-velocity-guide.md §2.2 硬规则 2 / §7）：
#   同批 2–3 个候选先各自 `make land`，合进**一个**集成树后**只跑一次** `make gates`；
#   绿则按顺序落 main（一次原子 ff），红则指出候选/步骤并回退（main 不动）。
batch_cleanup() {
  local tmp="$1" wt="$2"
  if [ "${MATIA_KEEP:-0}" = "1" ]; then
    note "MATIA_KEEP=1：保留批量集成树 ${wt}（日志 ${tmp}）"
  else
    g worktree remove --force "$wt" >/dev/null 2>&1
    rm -rf "$tmp"
  fi
}

batch_fail() { # <tmp> <wt> <原因> <land 完成数> <候选总数> <gates 状态>
  say "批量小结（失败）"
  note "原因：${3}"
  note "候选 land：完成 ${4}/${5}（${LAND}）"
  note "gates：${6}（${GATES}）"
  note "main 未动（本批未推进）：$(g rev-parse --short "$MAIN")（batch 模式只在全绿后前进）"
  batch_cleanup "$1" "$2"
  return 1
}

integrate_batch() {
  local dry="$1"; shift
  local brs="$*" br n=0
  for br in $brs; do n=$((n + 1)); done

  # 落地写的是 MAIN 分支：必须在检出 MAIN 的树里跑，避免把别的 worktree 分支带上去。
  local cur
  cur="$(g symbolic-ref --short -q HEAD 2>/dev/null || true)"
  if [ "$cur" != "$MAIN" ]; then
    bad "仓库 $REPO 当前检出 '${cur:-detached}'，不是 ${MAIN}；批量落地拒绝更新错误分支"
    note "请在 main 树里运行（或 MATIA_REPO=<main 树>）"
    return 2
  fi

  for br in $brs; do
    g show-ref --verify --quiet "refs/heads/$br" || die "分支不存在：$br"
  done

  disk_preflight
  mkdir -p "$TGT"

  local tmp wt base base_short
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/matia-integ-batch.XXXXXX")"
  wt="$tmp/wt"
  base="$(g rev-parse "$MAIN")"
  base_short="$(g rev-parse --short "$MAIN")"

  say "批量落地（batch）：$n 个候选"
  note "main 基线：${base_short}；持久集成 target：${TGT}（不清理）"
  note "每候选跑：${LAND}；全批只跑一次：${GATES}"
  note "候选顺序：$brs"

  if ! g worktree add --detach "$wt" "$MAIN" >/dev/null 2>&1; then
    bad "无法创建批量集成树（${wt}）"; rm -rf "$tmp"; return 1
  fi

  local i=0 land_ok=0 merges=""
  for br in $brs; do
    i=$((i + 1))
    say "batch ${i}/${n}：候选 $br"
    local cand_sha cand_subj mlog="$tmp/merge-$i.log" llog="$tmp/land-$i.log"
    cand_sha="$(g rev-parse --short "$br")"
    cand_subj="$(g log -1 --format='%s' "$br")"

    # ① 逐候选合并到同一个集成树（能快进就快进；有分叉造合并提交，消息与旧行为一致）
    if git -C "$wt" merge-base --is-ancestor HEAD "$br"; then
      if ! git -C "$wt" merge --ff-only "$br" >"$mlog" 2>&1; then
        bad "候选 $br 合并失败（步骤：merge，快进）；整批回退"
        tail -5 "$mlog" | sed 's/^/     /'
        batch_fail "$tmp" "$wt" "候选 $br 合并失败（步骤：merge，快进）" "$land_ok" "$n" "未执行（合并红）"
        return 1
      fi
      note "合并：快进 → $(git -C "$wt" log -1 --format='%h %s')"
    else
      if ! git -C "$wt" merge --no-ff -m "Merge $br ($cand_sha): $cand_subj" "$br" >"$mlog" 2>&1; then
        bad "候选 $br 合并冲突（步骤：merge）；整批回退"
        sed -n '1,8p' "$mlog" | sed 's/^/     /'
        git -C "$wt" merge --abort >/dev/null 2>&1
        batch_fail "$tmp" "$wt" "候选 $br 合并冲突（步骤：merge）" "$land_ok" "$n" "未执行（合并红）"
        return 1
      fi
      note "合并：有分叉，造合并提交 → $(git -C "$wt" log -1 --format='%h %s')"
    fi
    merges="$merges $br"

    # ② 每候选在集成树里跑 land 档（快速门；红则指出候选并整批退回，main 不动）
    note "候选 $br 跑 land：${LAND}（target=${TGT}）"
    local t0 t1
    t0="$(date +%s)"
    if ! ( cd "$wt" && CARGO_TARGET_DIR="$TGT" bash -c "$LAND" ) >"$llog" 2>&1 </dev/null; then
      t1="$(date +%s)"
      bad "候选 $br 的 land 未通过（步骤：land，$((t1 - t0))s）；整批回退：$MAIN 未动、gates 未跑"
      printf '     %s\n' "---- land 日志末 20 行 ----"
      tail -20 "$llog" | sed 's/^/     /'
      batch_fail "$tmp" "$wt" "候选 $br 的 land 未通过（步骤：land）" "$land_ok" "$n" "未执行（land 红）"
      return 1
    fi
    t1="$(date +%s)"
    land_ok=$((land_ok + 1))
    ok "候选 $br land 通过（$((t1 - t0))s，${land_ok}/${n}）"
  done

  # ③ 全部 land 绿后：只跑一次全门（这是 batch 模式存在的意义：全门成本全批摊一次）
  say "批量 gates（全批只跑一次）"
  note "命令：${GATES}（target=${TGT}）"
  local g0 g1 glog="$tmp/gates.log" final_sha
  g0="$(date +%s)"
  if ! ( cd "$wt" && CARGO_TARGET_DIR="$TGT" bash -c "$GATES" ) >"$glog" 2>&1 </dev/null; then
    g1="$(date +%s)"
    bad "批量 gates 未通过（步骤：gates，$((g1 - g0))s）；整批回退：$MAIN 未动"
    note "归因：每个候选的 land 都已绿，gates 红无法定位到单一候选（本脚本不做自动二分）"
    note "善后：按 land 收据拆批/二分重跑（每批仍是 land×N + gates×1），建议先对半拆："
    local half=$(( (n + 1) / 2 )) k=0 first="" second="" b2
    for b2 in $brs; do
      k=$((k + 1))
      if [ "$k" -le "$half" ]; then first="$first $b2"; else second="$second $b2"; fi
    done
    if [ "$n" -eq 1 ]; then
      note "  bash scripts/integrate.sh land${first}   # 单候选批：直接重跑"
    else
      note "  第一批：bash scripts/integrate.sh land --batch${first}"
      note "  第二批：bash scripts/integrate.sh land --batch${second}"
    fi
    note "哪批 gates 红就继续对半拆；重跑时 MATIA_KEEP=1 可保留临时树与 land/gates 日志排障"
    printf '     %s\n' "---- gates 日志末 20 行 ----"
    tail -20 "$glog" | sed 's/^/     /'
    batch_fail "$tmp" "$wt" "批量 gates 未通过（步骤：gates；无法归因单一候选）" \
      "$land_ok" "$n" "已跑 1 次但未通过"
    return 1
  fi
  g1="$(date +%s)"
  ok "批量 gates 通过（$((g1 - g0))s，全批仅 1 次）"
  grep -E '✅|PASS|通过' "$glog" | tail -3 | sed 's/^/     /'

  final_sha="$(git -C "$wt" rev-parse HEAD)"

  # ④ 绿则按顺序落 main：用一次 --ff-only 把整批原子前移（等价于逐个 ff 但不会半批落地）
  say "批量小结"
  note "候选 land：${land_ok}/${n} 通过（${LAND}）"
  note "批量 gates：1/1 通过（${GATES}）"
  if [ "$dry" -eq 1 ]; then
    note "--dry-run：不落地。整批合并结果 sha=${final_sha}"
    note "（临时树随后移除，该 sha 无 ref 引用、gc 后不可恢复；要收口请正式跑 batch）"
  else
    if g merge --ff-only "$final_sha" >/dev/null 2>&1; then
      ok "已按顺序整批落地 ${MAIN}：${base_short} → $(g rev-parse --short "$MAIN")"
      note "落地顺序：${merges# }（一次原子 ff，历史里的合并提交顺序就是候选顺序）"
    else
      local main_now main_short rescue_ref=""
      main_now="$(g rev-parse "$MAIN")"
      main_short="$(g rev-parse --short "$MAIN")"
      if [ "$main_now" != "$base" ]; then
        bad "落地 ff 失败：${MAIN} 在批量集成期间被并发推进（${base_short} → ${main_short}）；整批未落地"
      else
        bad "落地 ff 失败：${MAIN} 未前进，但主干树有冲突的未提交改动；整批未落地"
      fi
      note "整批已通过 land×${n} + gates×1；整批合并结果 sha=${final_sha}"
      # R-55①：main 已前进 → --ff-only 必然再次失败（main 已不是 final_sha 的祖先）；
      # 且临时集成树随后会被移除、final_sha 失去唯一引用（gc 后可回收）→ 先钉 ref 再给善后。
      rescue_ref="$(pin_rescue_ref "$final_sha" batch)" || rescue_ref=""
      if [ -n "$rescue_ref" ]; then
        ok "已在移除临时树前钉住整批结果：${rescue_ref} → ${final_sha}"
      else
        warn "无法创建 rescue ref；临时树移除前请手工：git branch matia-batch-final ${final_sha}"
      fi
      note "善后（不要再用 --ff-only，它必然再次失败）："
      note "  ① 推荐：重跑本批（旧 gates 是对旧 main 验证的，main 已前进后结论不再覆盖新基线）"
      note "     bash scripts/integrate.sh land --batch${merges}"
      note "  ② 或直接合并钉住的已验证结果（跳过对新 main 的复验，风险自行判断）："
      if [ -n "$rescue_ref" ]; then
        note "     git merge ${rescue_ref}"
        note "     收口后清理钉住的 ref：git update-ref -d ${rescue_ref}"
      else
        note "     git merge ${final_sha}   # 先 git cat-file -e ${final_sha} 确认对象还在"
      fi
      batch_fail "$tmp" "$wt" "落地 ff 失败（步骤：land-to-main；${MAIN} 已前进）" "$land_ok" "$n" "已通过"
      return 1
    fi
  fi

  batch_cleanup "$tmp" "$wt"
  return 0
}

cmd_land() {
  local dry=0 batch=0 brs="" a
  while [ $# -gt 0 ]; do
    case "$1" in
      --dry-run) dry=1 ;;
      --batch) batch=1 ;;
      --tier)
        shift
        case "${1:-}" in
          land) batch=1 ;;
          gates|single) batch=0 ;;
          *) die "--tier 只支持 land|gates（收到：${1:-<空>}）" ;;
        esac ;;
      --tier=land) batch=1 ;;
      --tier=gates|--tier=single) batch=0 ;;
      -*) die "未知参数：$1" ;;
      *) brs="$brs $1" ;;
    esac
    shift
  done

  require_clean_tree || return $?

  if [ -z "${brs// /}" ]; then
    brs="$(candidates | while read -r n br; do printf '%s\n' "$br"; done | tr '\n' ' ')"
  fi
  if [ -z "${brs// /}" ]; then
    note "队列为空，无事可做"; return 0
  fi

  if [ "$batch" -eq 1 ]; then
    integrate_batch "$dry" $brs
    return $?
  fi

  local landed=0 bounced=0
  for br in $brs; do
    g show-ref --verify --quiet "refs/heads/$br" || die "分支不存在：$br"
    if integrate_one "$br" "$dry"; then
      landed=$((landed + 1))
    else
      bounced=$((bounced + 1))
    fi
  done

  say "队列小结"
  note "落地 $landed 个，退回 $bounced 个"
  note "主干 $(g rev-parse --short "$MAIN")  $(g log -1 --format='%s')"
  [ "$bounced" -eq 0 ] || return 1
  return 0
}

# ---------------------------------------------------------------- selftest
# 门禁脚本必须有负控制（AGENTS.md）：证明它真的能挡，也真的能落。
cmd_selftest() {
  local a batch_only=0
  for a in "$@"; do
    case "$a" in
      --batch) batch_only=1 ;;
      *) die "selftest 未知参数：${a}（只支持 --batch）" ;;
    esac
  done
  if [ "$batch_only" -eq 1 ]; then
    cmd_selftest_batch
    return $?
  fi

  local tmp; tmp="$(mktemp -d "${TMPDIR:-/tmp}/matia-integ-selftest.XXXXXX")"
  say "selftest 1/4：门绿 → 必须落地"
  local A="$tmp/green"; mkdir -p "$A"
  (
    cd "$A" || exit 1
    git init -q -b main .
    git config user.email t@t; git config user.name t
    printf '#!/usr/bin/env bash\nexit 0\n' > gate.sh
    printf 'a\n' > README.md
    git add -A; git commit -qm "init"
    git worktree add -q -b w1/work wt-w1 main
    ( cd wt-w1 && printf 'b\n' > feat.txt && git add -A && git commit -qm "feat: 加文件" )
    git worktree remove --force wt-w1
  ) || die "selftest 构造失败（正例）"
  local before after
  before="$(git -C "$A" rev-parse main)"
  if MATIA_REPO="$A" MATIA_GATES_CMD="bash gate.sh" MATIA_INTEG_TARGET="$tmp/tA" \
     bash "$0" land w1/work >"$tmp/a.log" 2>&1; then
    after="$(git -C "$A" rev-parse main)"
    if [ "$before" != "$after" ] && git -C "$A" merge-base --is-ancestor w1/work main; then
      ok "门绿 → 已落地（main ${before}→$(git -C "$A" rev-parse --short main)）"
    else
      bad "报告成功但 main 未前进或未包含候选"; sed 's/^/     /' "$tmp/a.log"; exit 1
    fi
  else
    bad "门绿却没落地（false negative）"; sed 's/^/     /' "$tmp/a.log"; exit 1
  fi

  say "selftest 2/4：门红 → 必须挡住，且 main 不动"
  local B="$tmp/red"; mkdir -p "$B"
  (
    cd "$B" || exit 1
    git init -q -b main .
    git config user.email t@t; git config user.name t
    printf '#!/usr/bin/env bash\necho "❌ 故意红"\nexit 1\n' > gate.sh
    printf 'a\n' > README.md
    git add -A; git commit -qm "init"
    git worktree add -q -b w2/work wt-w2 main
    ( cd wt-w2 && printf 'b\n' > feat.txt && git add -A && git commit -qm "feat: 加文件" )
    git worktree remove --force wt-w2
  ) || die "selftest 构造失败（负例）"
  before="$(git -C "$B" rev-parse main)"
  if MATIA_REPO="$B" MATIA_GATES_CMD="bash gate.sh" MATIA_INTEG_TARGET="$tmp/tB" \
     bash "$0" land w2/work >"$tmp/b.log" 2>&1; then
    bad "门红却落地了（false positive）"; sed 's/^/     /' "$tmp/b.log"; exit 1
  fi
  after="$(git -C "$B" rev-parse main)"
  if [ "$before" = "$after" ]; then
    ok "门红 → 已挡住，main 未动（$(git -C "$B" rev-parse --short main)）"
    grep -E '全门未通过|故意红' "$tmp/b.log" | head -2 | sed 's/^/     /'
  else
    bad "挡了但 main 还是动了"; exit 1
  fi

  say "selftest 3/4：合并冲突 → 必须退回"
  local C="$tmp/conflict"; mkdir -p "$C"
  (
    cd "$C" || exit 1
    git init -q -b main .
    git config user.email t@t; git config user.name t
    printf '#!/usr/bin/env bash\nexit 0\n' > gate.sh
    printf 'base\n' > c.txt
    git add -A; git commit -qm "init"
    git worktree add -q -b w3/work wt-w3 main
    ( cd wt-w3 && printf 'theirs\n' > c.txt && git add -A && git commit -qm "改 c" )
    git worktree remove --force wt-w3
    printf 'ours\n' > c.txt; git add -A; git commit -qm "主干改 c"
  ) || die "selftest 构造失败（冲突例）"
  before="$(git -C "$C" rev-parse main)"
  if MATIA_REPO="$C" MATIA_GATES_CMD="bash gate.sh" MATIA_INTEG_TARGET="$tmp/tC" \
     bash "$0" land w3/work >"$tmp/c.log" 2>&1; then
    bad "冲突却落地了"; exit 1
  fi
  after="$(git -C "$C" rev-parse main)"
  if [ "$before" = "$after" ]; then
    ok "冲突 → 已退回，main 未动"
  else
    bad "冲突后 main 被改动"; exit 1
  fi

  say "selftest 4/4：有分叉但干净合并 → 必须落地，且历史仍是两条父提交"
  local D="$tmp/diverge"; mkdir -p "$D"
  (
    cd "$D" || exit 1
    git init -q -b main .
    git config user.email t@t; git config user.name t
    printf '#!/usr/bin/env bash\nexit 0\n' > gate.sh
    printf 'base\n' > a.txt; printf 'base\n' > b.txt
    git add -A; git commit -qm "init"
    git worktree add -q -b w4/work wt-w4 main
    ( cd wt-w4 && printf 'branch\n' > b.txt && git add -A && git commit -qm "分支改 b" )
    git worktree remove --force wt-w4
    printf 'main\n' > a.txt; git add -A; git commit -qm "主干改 a"
  ) || die "selftest 构造失败（分叉例）"
  if MATIA_REPO="$D" MATIA_GATES_CMD="bash gate.sh" MATIA_INTEG_TARGET="$tmp/tD" \
     bash "$0" land w4/work >"$tmp/d.log" 2>&1; then
    local parents
    parents="$(git -C "$D" rev-list --parents -n1 main | wc -w | tr -d ' ')"
    if [ "$parents" = "3" ]; then
      ok "分叉 → 已落地为合并提交（2 个父）"
    else
      bad "落地了但没产生合并提交（父数=$((parents - 1))）"; exit 1
    fi
  else
    bad "干净分叉却没能落地"; sed 's/^/     /' "$tmp/d.log"; exit 1
  fi

  rm -rf "$tmp"
  say "结论"
  printf '  \033[32m✅ 合并队列自检通过（能落 / 能挡 / 冲突能退）\033[0m\n'
}

# ---------------------------------------------------------------- selftest --batch
# batch 模式的负控制：假命令（MATIA_LAND_CMD/MATIA_GATES_CMD）统计调用次数，
# 证明「每候选 land 恰好一次 + 全批 gates 只一次 + 红候选退回 main 不动 + target/integ 持久」。
cmd_selftest_batch() {
  local tmp; tmp="$(mktemp -d "${TMPDIR:-/tmp}/matia-integ-selftest-batch.XXXXXX")"
  local bin="$tmp/bin"; mkdir -p "$bin"

  # 假命令：把调用次数写进 $MATIA_TEST_COUNTS（每行一次）。
  cat > "$bin/land-ok.sh" <<'SH'
#!/usr/bin/env bash
printf 'land\n' >> "${MATIA_TEST_COUNTS:?}/land"
exit 0
SH
  cat > "$bin/land-fail-on-bad.sh" <<'SH'
#!/usr/bin/env bash
printf 'land\n' >> "${MATIA_TEST_COUNTS:?}/land"
if [ -e bad.txt ]; then
  printf '❌ 故意红：集成树里出现 bad.txt\n'
  exit 1
fi
exit 0
SH
  cat > "$bin/gates-ok.sh" <<'SH'
#!/usr/bin/env bash
printf 'gates\n' >> "${MATIA_TEST_COUNTS:?}/gates"
exit 0
SH
  cat > "$bin/gates-fail-on-marker.sh" <<'SH'
#!/usr/bin/env bash
printf 'gates\n' >> "${MATIA_TEST_COUNTS:?}/gates"
if [ -e gate-fail.txt ]; then
  printf '❌ 故意红：集成树里出现 gate-fail.txt\n'
  exit 1
fi
exit 0
SH

  local before after land_n gates_n

  # ---- batch 1/4：3 候选 → land×3 + gates×1 → 整批落地；target/integ 持久；旧 target/<worker> 按磁盘阈值清
  say "batch selftest 1/5：3 候选 → 每候选 land + 全批 gates 只 1 次 → 整批落地"
  local A="$tmp/batch-green"; mkdir -p "$A/counts"
  (
    cd "$A" || exit 1
    git init -q -b main .
    git config user.email t@t; git config user.name t
    printf 'a\n' > README.md
    printf 'target/\n' > .gitignore
    git add -A; git commit -qm "init"
    # 持久 target/integ 的哨兵文件 + 一个「旧的 target/<worker>」（磁盘低阈值时该被清）
    mkdir -p target/integ target/wold
    printf 'keep\n' > target/integ/keep.txt
    printf 'old\n' > target/wold/x
    touch -t 202001010000 target/wold
    for i in 1 2 3; do
      git worktree add -q -b "w$i/work" "wt-$i" main
      ( cd "wt-$i" && printf 'c%s\n' "$i" > "c$i.txt" && git add "c$i.txt" && git commit -qm "feat: c$i" )
      git worktree remove --force "wt-$i"
    done
  ) || die "batch selftest 构造失败（正例）"
  before="$(git -C "$A" rev-parse main)"
  if ! MATIA_REPO="$A" MATIA_LAND_CMD="bash $bin/land-ok.sh" \
       MATIA_GATES_CMD="bash $bin/gates-ok.sh" MATIA_TEST_COUNTS="$A/counts" \
       MATIA_MIN_AVAIL_KB=999999999999 MATIA_STALE_TARGET_DAYS=0 \
       bash "$0" land --batch w1/work w2/work w3/work >"$tmp/b1.log" 2>&1; then
    bad "batch 绿批却没落地（false negative）"; sed 's/^/     /' "$tmp/b1.log"; exit 1
  fi
  after="$(git -C "$A" rev-parse main)"
  land_n="$(cat "$A/counts/land" 2>/dev/null | wc -l | tr -d ' ')"
  gates_n="$(cat "$A/counts/gates" 2>/dev/null | wc -l | tr -d ' ')"
  if [ "$before" = "$after" ]; then
    bad "报告成功但 main 未前进"; sed 's/^/     /' "$tmp/b1.log"; exit 1
  fi
  for i in 1 2 3; do
    git -C "$A" merge-base --is-ancestor "w$i/work" main ||
      { bad "落地后 main 未包含 w$i/work"; exit 1; }
  done
  if [ "$land_n" != "3" ]; then
    bad "每候选 land 应恰好 3 次，实际 $land_n"; sed 's/^/     /' "$tmp/b1.log"; exit 1
  fi
  if [ "$gates_n" != "1" ]; then
    bad "全批 gates 应恰好 1 次，实际 $gates_n"; sed 's/^/     /' "$tmp/b1.log"; exit 1
  fi
  if [ ! -f "$A/target/integ/keep.txt" ]; then
    bad "持久 target/integ 被清空（哨兵 keep.txt 丢失）"; sed 's/^/     /' "$tmp/b1.log"; exit 1
  fi
  if [ -d "$A/target/wold" ]; then
    bad "磁盘低于阈值时没有清理旧 target/<worker>"; sed 's/^/     /' "$tmp/b1.log"; exit 1
  fi
  ok "3 候选 → land×${land_n} + gates×${gates_n} → main ${before:0:7}→${after:0:7}（含全部候选）"
  ok "target/integ 持久（keep.txt 仍在）；旧 target/wold 已按磁盘阈值清理"
  # R-55④：低磁盘清理提示必须列出**被删目录**与**本次生效阈值**（两个阈值参数可调）
  grep -qE '已清 1 个旧 target/<worker>.*wold' "$tmp/b1.log" ||
    { bad "低磁盘清理提示没有列出被删目录"; grep -E '磁盘|清理|target' "$tmp/b1.log" | sed 's/^/     /'; exit 1; }
  grep -q 'MATIA_STALE_TARGET_DAYS' "$tmp/b1.log" ||
    { bad "低磁盘清理提示没有给出可调阈值名"; grep -E '磁盘|清理|阈值' "$tmp/b1.log" | sed 's/^/     /'; exit 1; }
  ok "低磁盘清理提示列出被删目录（wold）与阈值（MATIA_MIN_AVAIL_KB / MATIA_STALE_TARGET_DAYS）"

  # ---- batch 2/5：第 2 个候选 land 红 → 整批退回、main 不动、gates 未跑
  say "batch selftest 2/5：第 2 个候选 land 红 → 整批退回，main 不动、gates 不跑"
  local B="$tmp/batch-land-red"; mkdir -p "$B/counts"
  (
    cd "$B" || exit 1
    git init -q -b main .
    git config user.email t@t; git config user.name t
    printf 'a\n' > README.md
    printf 'target/\n' > .gitignore
    git add -A; git commit -qm "init"
    git worktree add -q -b w1/work wt-w1 main
    ( cd wt-w1 && printf '1\n' > one.txt && git add one.txt && git commit -qm "feat: one" )
    git worktree remove --force wt-w1
    git worktree add -q -b w2/work wt-w2 main
    ( cd wt-w2 && printf 'bad\n' > bad.txt && git add bad.txt && git commit -qm "feat: bad" )
    git worktree remove --force wt-w2
  ) || die "batch selftest 构造失败（land 红例）"
  before="$(git -C "$B" rev-parse main)"
  if MATIA_REPO="$B" MATIA_LAND_CMD="bash $bin/land-fail-on-bad.sh" \
     MATIA_GATES_CMD="bash $bin/gates-ok.sh" MATIA_TEST_COUNTS="$B/counts" \
     bash "$0" land --batch w1/work w2/work >"$tmp/b2.log" 2>&1; then
    bad "land 红却整批落地了（false positive）"; sed 's/^/     /' "$tmp/b2.log"; exit 1
  fi
  after="$(git -C "$B" rev-parse main)"
  [ "$before" = "$after" ] || { bad "land 红但 main 动了"; sed 's/^/     /' "$tmp/b2.log"; exit 1; }
  land_n="$(cat "$B/counts/land" 2>/dev/null | wc -l | tr -d ' ')"
  if [ "$land_n" != "2" ]; then
    bad "红候选之前应跑 2 次 land（每个候选一次），实际 $land_n"; sed 's/^/     /' "$tmp/b2.log"; exit 1
  fi
  if [ -f "$B/counts/gates" ]; then
    bad "land 红后仍跑了 gates（应在全 land 绿后才跑）"; sed 's/^/     /' "$tmp/b2.log"; exit 1
  fi
  grep -q 'w2/work' "$tmp/b2.log" || { bad "没有指出红候选 w2/work"; sed 's/^/     /' "$tmp/b2.log"; exit 1; }
  grep -q '步骤：land' "$tmp/b2.log" || { bad "没有指出红在 land 步骤"; sed 's/^/     /' "$tmp/b2.log"; exit 1; }
  grep -q 'main 未动' "$tmp/b2.log" || { bad "没有声明 main 未动"; sed 's/^/     /' "$tmp/b2.log"; exit 1; }
  ok "land 红（w2/work，步骤=land）→ 整批退回；main 未动、gates 未跑"
  grep -E '原因：|main 未动' "$tmp/b2.log" | head -2 | sed 's/^/     /'

  # ---- batch 3/5：全部 land 绿但 gates 红 → 整批退回、main 不动、gates 只跑 1 次
  say "batch selftest 3/5：全部 land 绿但 gates 红 → main 不动，gates 只跑 1 次"
  local C="$tmp/batch-gates-red"; mkdir -p "$C/counts"
  (
    cd "$C" || exit 1
    git init -q -b main .
    git config user.email t@t; git config user.name t
    printf 'a\n' > README.md
    printf 'target/\n' > .gitignore
    git add -A; git commit -qm "init"
    git worktree add -q -b w1/work wt-w1 main
    ( cd wt-w1 && printf '1\n' > one.txt && git add one.txt && git commit -qm "feat: one" )
    git worktree remove --force wt-w1
    git worktree add -q -b w2/work wt-w2 main
    ( cd wt-w2 && printf '2\n' > two.txt && printf 'x\n' > gate-fail.txt &&
      git add two.txt gate-fail.txt && git commit -qm "feat: two + 触发 gates 红" )
    git worktree remove --force wt-w2
  ) || die "batch selftest 构造失败（gates 红例）"
  before="$(git -C "$C" rev-parse main)"
  if MATIA_REPO="$C" MATIA_LAND_CMD="bash $bin/land-ok.sh" \
     MATIA_GATES_CMD="bash $bin/gates-fail-on-marker.sh" MATIA_TEST_COUNTS="$C/counts" \
     bash "$0" land --batch w1/work w2/work >"$tmp/b3.log" 2>&1; then
    bad "gates 红却整批落地了（false positive）"; sed 's/^/     /' "$tmp/b3.log"; exit 1
  fi
  after="$(git -C "$C" rev-parse main)"
  [ "$before" = "$after" ] || { bad "gates 红但 main 动了"; sed 's/^/     /' "$tmp/b3.log"; exit 1; }
  land_n="$(cat "$C/counts/land" 2>/dev/null | wc -l | tr -d ' ')"
  gates_n="$(cat "$C/counts/gates" 2>/dev/null | wc -l | tr -d ' ')"
  [ "$land_n" = "2" ] || { bad "应跑 2 次 land，实际 $land_n"; sed 's/^/     /' "$tmp/b3.log"; exit 1; }
  [ "$gates_n" = "1" ] || { bad "gates 应恰好 1 次，实际 $gates_n"; sed 's/^/     /' "$tmp/b3.log"; exit 1; }
  grep -q '步骤：gates' "$tmp/b3.log" || { bad "没有指出红在 gates 步骤"; sed 's/^/     /' "$tmp/b3.log"; exit 1; }
  grep -q 'main 未动' "$tmp/b3.log" || { bad "没有声明 main 未动"; sed 's/^/     /' "$tmp/b3.log"; exit 1; }
  # R-55②：gates 红只能归因「步骤：gates」——必须明确建议按 land 收据拆批/二分重跑，且不自动二分
  grep -q '本脚本不做自动二分' "$tmp/b3.log" ||
    { bad "gates 红没有声明不自动二分"; sed 's/^/     /' "$tmp/b3.log"; exit 1; }
  grep -qE '第一批：bash scripts/integrate.sh land --batch w1/work' "$tmp/b3.log" ||
    { bad "gates 红没有给出拆批/二分重跑命令"; sed 's/^/     /' "$tmp/b3.log"; exit 1; }
  ok "gates 红（步骤=gates）→ 整批退回；main 未动；2 候选只跑 1 次 gates；建议拆批/二分"
  grep -E '原因：|归因：|第一批：|第二批：' "$tmp/b3.log" | head -4 | sed 's/^/     /'

  # ---- batch 4/5：--tier land 别名（单候选）→ land×1 + gates×1 落地；target/integ 持久
  say "batch selftest 4/5：--tier land 别名（1 候选）→ land×1 + gates×1 落地"
  local D="$tmp/batch-tier"; mkdir -p "$D/counts"
  (
    cd "$D" || exit 1
    git init -q -b main .
    git config user.email t@t; git config user.name t
    printf 'a\n' > README.md
    printf 'target/\n' > .gitignore
    git add -A; git commit -qm "init"
    mkdir -p target/integ
    printf 'keep\n' > target/integ/keep.txt
    git worktree add -q -b w1/work wt-w1 main
    ( cd wt-w1 && printf 'x\n' > x.txt && git add x.txt && git commit -qm "feat: x" )
    git worktree remove --force wt-w1
  ) || die "batch selftest 构造失败（--tier 别名例）"
  before="$(git -C "$D" rev-parse main)"
  if ! MATIA_REPO="$D" MATIA_LAND_CMD="bash $bin/land-ok.sh" \
       MATIA_GATES_CMD="bash $bin/gates-ok.sh" MATIA_TEST_COUNTS="$D/counts" \
       bash "$0" land --tier land w1/work >"$tmp/b4.log" 2>&1; then
    bad "--tier land 别名失败"; sed 's/^/     /' "$tmp/b4.log"; exit 1
  fi
  after="$(git -C "$D" rev-parse main)"
  land_n="$(cat "$D/counts/land" 2>/dev/null | wc -l | tr -d ' ')"
  gates_n="$(cat "$D/counts/gates" 2>/dev/null | wc -l | tr -d ' ')"
  [ "$before" != "$after" ] || { bad "--tier land 没有落地"; sed 's/^/     /' "$tmp/b4.log"; exit 1; }
  [ "$land_n" = "1" ] || { bad "应跑 1 次 land，实际 $land_n"; exit 1; }
  [ "$gates_n" = "1" ] || { bad "gates 应恰好 1 次，实际 $gates_n"; exit 1; }
  [ -f "$D/target/integ/keep.txt" ] || { bad "持久 target/integ 被清空"; exit 1; }
  ok "--tier land → land×${land_n} + gates×${gates_n} → main ${before:0:7}→${after:0:7}；target/integ 持久"

  # ---- batch 5/5（R-55①②）：main 在 batch 运行中被并发推进 → 落地 ff 失败，整批不落、main 不被本批推进；
  #      提示必须是**可执行**的善后：钉住 final_sha（否则临时树移除后 gc 回收）+ `git merge <rescue-ref>`
  #      或重跑 batch；绝不能再提示必然失败的 `git merge --ff-only`。
  say "batch selftest 5/5：main 在 batch 期间前进 → 整批不落、main 不被本批推进、提示可执行善后"
  cat > "$bin/gates-advance-main.sh" <<'SH'
#!/usr/bin/env bash
printf 'gates\n' >> "${MATIA_TEST_COUNTS:?}/gates"
# 模拟「batch 运行期间别人把 main 往前推了一步」：在 main 树提交一个新文件
printf 'concurrent\n' > "${MATIA_TEST_MAIN_TREE:?}/concurrent.txt"
git -C "${MATIA_TEST_MAIN_TREE:?}" add concurrent.txt
git -C "${MATIA_TEST_MAIN_TREE:?}" commit -qm "concurrent: main 前进"
git -C "${MATIA_TEST_MAIN_TREE:?}" rev-parse HEAD > "${MATIA_TEST_COUNTS:?}/advanced-main"
exit 0
SH
  local E="$tmp/batch-main-advanced"; mkdir -p "$E/counts"
  (
    cd "$E" || exit 1
    git init -q -b main .
    git config user.email t@t; git config user.name t
    printf 'a\n' > README.md
    printf 'target/\n' > .gitignore
    git add -A; git commit -qm "init"
    for i in 1 2; do
      git worktree add -q -b "w$i/work" "wt-$i" main
      ( cd "wt-$i" && printf 'c%s\n' "$i" > "c$i.txt" && git add "c$i.txt" && git commit -qm "feat: c$i" )
      git worktree remove --force "wt-$i"
    done
  ) || die "batch selftest 构造失败（main 前进例）"
  before="$(git -C "$E" rev-parse main)"
  if MATIA_REPO="$E" MATIA_LAND_CMD="bash $bin/land-ok.sh" \
     MATIA_GATES_CMD="bash $bin/gates-advance-main.sh" MATIA_TEST_COUNTS="$E/counts" \
     MATIA_TEST_MAIN_TREE="$E" \
     bash "$0" land --batch w1/work w2/work >"$tmp/b5.log" 2>&1; then
    bad "main 在 batch 期间已前进，却报告整批落地成功（false positive）"
    sed 's/^/     /' "$tmp/b5.log"; exit 1
  fi
  after="$(git -C "$E" rev-parse main)"
  local advanced rescue_ref rescue_sha
  advanced="$(cat "$E/counts/advanced-main" 2>/dev/null || true)"
  [ -n "$advanced" ] || { bad "夹具没有记录并发推进后的 main（gates 包装命令没跑？）"; sed 's/^/     /' "$tmp/b5.log"; exit 1; }
  [ "$before" != "$advanced" ] || { bad "夹具没有让 main 前进（场景无效）"; exit 1; }
  [ "$after" = "$advanced" ] ||
    { bad "main 被本批改动了（应停在并发推进的 ${advanced:0:7}，实际 ${after:0:7}）"; sed 's/^/     /' "$tmp/b5.log"; exit 1; }
  for i in 1 2; do
    if git -C "$E" merge-base --is-ancestor "w$i/work" main; then
      bad "main 前进后整批仍落进了 main（含 w$i/work）"; sed 's/^/     /' "$tmp/b5.log"; exit 1
    fi
  done
  [ "$(git -C "$E" worktree list | wc -l | tr -d ' ')" = "1" ] ||
    { bad "失败路径没有清理临时集成树"; git -C "$E" worktree list | sed 's/^/     /'; exit 1; }
  land_n="$(cat "$E/counts/land" 2>/dev/null | wc -l | tr -d ' ')"
  gates_n="$(cat "$E/counts/gates" 2>/dev/null | wc -l | tr -d ' ')"
  [ "$land_n" = "2" ] || { bad "应跑 2 次 land，实际 $land_n"; sed 's/^/     /' "$tmp/b5.log"; exit 1; }
  [ "$gates_n" = "1" ] || { bad "gates 应恰好 1 次，实际 $gates_n"; sed 's/^/     /' "$tmp/b5.log"; exit 1; }
  grep -q '步骤：land-to-main' "$tmp/b5.log" ||
    { bad "没有把失败归因到落 main 步骤（步骤：land-to-main）"; sed 's/^/     /' "$tmp/b5.log"; exit 1; }
  grep -qE '已前进|并发推进' "$tmp/b5.log" ||
    { bad "没有说明 main 在批量集成期间前进"; sed 's/^/     /' "$tmp/b5.log"; exit 1; }
  if grep -q 'git merge --ff-only' "$tmp/b5.log"; then
    bad "失败提示仍在建议 git merge --ff-only（main 已前进时必然再失败）"
    grep -n 'ff-only' "$tmp/b5.log" | sed 's/^/     /'; exit 1
  fi
  grep -q '重跑本批' "$tmp/b5.log" ||
    { bad "没有给出「重跑 batch」的善后路径"; sed 's/^/     /' "$tmp/b5.log"; exit 1; }
  grep -qE 'land --batch' "$tmp/b5.log" ||
    { bad "没有给出可执行的 land --batch 重跑命令"; sed 's/^/     /' "$tmp/b5.log"; exit 1; }
  rescue_ref="$(git -C "$E" for-each-ref --format='%(refname)' | grep '^refs/matia/' | head -1)"
  [ -n "$rescue_ref" ] ||
    { bad "没有把 final_sha 钉到 ref（临时树移除后 gc 会回收）"; sed 's/^/     /' "$tmp/b5.log"; exit 1; }
  rescue_sha="$(git -C "$E" rev-parse "$rescue_ref")"
  for i in 1 2; do
    git -C "$E" merge-base --is-ancestor "w$i/work" "$rescue_sha" ||
      { bad "rescue ref 没有包含候选 w$i/work（钉错对象）"; exit 1; }
  done
  grep -qF "$rescue_ref" "$tmp/b5.log" ||
    { bad "提示里没有给出钉住的 ref（用户无法执行）"; sed 's/^/     /' "$tmp/b5.log"; exit 1; }
  grep -qE 'git merge .*batch-final' "$tmp/b5.log" ||
    { bad "没有给出可执行的 git merge <rescue-ref> 善后"; sed 's/^/     /' "$tmp/b5.log"; exit 1; }
  # 「可执行善后」不能只写在文案里：照提示执行 git merge <rescue-ref>，必须真的能把整批收进 main。
  git -C "$E" merge --no-edit "$rescue_ref" >/dev/null 2>&1 ||
    { bad "提示里的 git merge <rescue-ref> 实际执行失败"; sed 's/^/     /' "$tmp/b5.log"; exit 1; }
  for i in 1 2; do
    git -C "$E" merge-base --is-ancestor "w$i/work" main ||
      { bad "按提示合并后 main 仍不含 w$i/work"; exit 1; }
  done
  ok "main 前进 → 整批未落（main 停在并发提交 ${advanced:0:7}）；rescue ref 钉住结果，提示的 git merge 可执行"
  grep -E '原因：|已前进|钉住|git merge ' "$tmp/b5.log" | head -5 | sed 's/^/     /'

  rm -rf "$tmp"
  say "结论"
  printf '  \033[32m✅ batch 自检通过（每候选 land×1 / 全批 gates×1 / 红候选退回 main 不动 / target/integ 持久 / main 前进 fail-closed 且善后可执行）\033[0m\n'
}

case "${1:-}" in
  list)     cmd_list ;;
  land)     shift; cmd_land "$@" ;;
  selftest) shift; cmd_selftest "$@" ;;
  *)
    awk 'NR > 2 && /^#/ { sub(/^# ?/, ""); print; next } NR > 2 { exit }' "$0"
    exit 2 ;;
esac
