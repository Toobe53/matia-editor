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
#
# 环境变量（selftest 与排障用）：
#   MATIA_REPO              仓库根（默认本仓）
#   MATIA_MAIN              主干分支名（默认 main）
#   MATIA_LAND_CMD          候选级快速门（默认 `make land`；batch 模式每候选一次）
#   MATIA_GATES_CMD         全门命令（默认 `make gates`）
#   MATIA_KEEP=1            保留临时集成树（排障）
#   MATIA_MIN_AVAIL_KB      磁盘阈值 KB（默认 10485760 = 10 GiB，思路同 make disk-check）
#   MATIA_STALE_TARGET_DAYS 磁盘不足时只清「N 天以上未动」的 target/<worker>（默认 1）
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

  warn "磁盘只剩 $((avail_kb / 1024)) MB（阈值 $((min_kb / 1024)) MB，同 make disk-check）"
  note "只清旧的 target/<worker>；target/integ 是持久构建缓存，不清理"
  local days="${MATIA_STALE_TARGET_DAYS:-1}" tdir="$REPO/target" cleaned=0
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
      note "清理旧 target/${base}（${days} 天以上未动，给集成树腾空间）"
      rm -rf -- "$d" && cleaned=$((cleaned + 1))
    done < <(find "$tdir" -mindepth 1 -maxdepth 1 -type d -mtime "+$days" 2>/dev/null)
  fi
  if [ "$cleaned" -eq 0 ]; then
    note "没有可清的旧 target/<worker>；请手动检查 target/<worker> 与 /tmp（不要删 target/integ）"
  else
    note "已清 $cleaned 个旧 target/<worker>（${tdir}）；磁盘仍不足时请手工再清，保留 target/integ"
  fi
  local after_kb
  after_kb="$(df -k "$REPO" 2>/dev/null | awk 'NR == 2 { print $4 }')"
  case "${after_kb:-}" in ''|*[!0-9]*) return 0 ;; esac
  [ "$after_kb" -ge "$min_kb" ] ||
    warn "清理后仍只剩 $((after_kb / 1024)) MB；继续运行，但门禁可能因磁盘失败"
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

# 在临时树里把候选合到 main，跑全门；成功返回 0 并 echo 合并后的 sha
integrate_one() {
  local br="$1" dry="$2"
  local tmp sha merge_sha
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/matia-integ.XXXXXX")"

  if ! g worktree add --detach "$tmp/wt" "$MAIN" >/dev/null 2>&1; then
    bad "无法创建集成树（$tmp/wt）"; rm -rf "$tmp"; return 1
  fi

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
    note "--dry-run：不落地。合并结果 sha=${merge_sha}（可手工 git merge --ff-only ${merge_sha}）"
  else
    if g merge --ff-only "$merge_sha" >/dev/null 2>&1; then
      ok "已落地 $MAIN → $(g rev-parse --short "$MAIN")"
    else
      bad "快进失败：main 在集成期间被改动，或工作树有冲突的未提交改动"
      note "候选已通过全门，合并结果 sha=${merge_sha}；清理干净后 git merge --ff-only $merge_sha 收口"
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
  note "main 未动：$(g rev-parse --short "$MAIN")（batch 模式只在全绿后前进）"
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
    note "各候选 land 都已绿，无法归因到单一候选：用各候选 land 收据二分定位，拆批重跑"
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
    note "--dry-run：不落地。整批合并结果 sha=${final_sha}（可手工 git merge --ff-only ${final_sha}）"
  else
    if g merge --ff-only "$final_sha" >/dev/null 2>&1; then
      ok "已按顺序整批落地 ${MAIN}：${base_short} → $(g rev-parse --short "$MAIN")"
      note "落地顺序：${merges# }（一次原子 ff，历史里的合并提交顺序就是候选顺序）"
    else
      bad "落地 ff 失败：$MAIN 在批量集成期间被改动（或工作树有冲突的未提交改动）；main 未动"
      note "整批已通过 land×${n} + gates×1，合并结果 sha=${final_sha}"
      note "清理后手工收口：git merge --ff-only ${final_sha}"
      batch_fail "$tmp" "$wt" "落地 ff 失败（步骤：land-to-main）" "$land_ok" "$n" "已通过"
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
  say "batch selftest 1/4：3 候选 → 每候选 land + 全批 gates 只 1 次 → 整批落地"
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

  # ---- batch 2/4：第 2 个候选 land 红 → 整批退回、main 不动、gates 未跑
  say "batch selftest 2/4：第 2 个候选 land 红 → 整批退回，main 不动、gates 不跑"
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

  # ---- batch 3/4：全部 land 绿但 gates 红 → 整批退回、main 不动、gates 只跑 1 次
  say "batch selftest 3/4：全部 land 绿但 gates 红 → main 不动，gates 只跑 1 次"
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
  ok "gates 红（步骤=gates）→ 整批退回；main 未动；2 候选只跑 1 次 gates"
  grep -E '原因：|main 未动' "$tmp/b3.log" | head -2 | sed 's/^/     /'

  # ---- batch 4/4：--tier land 别名（单候选）→ land×1 + gates×1 落地；target/integ 持久
  say "batch selftest 4/4：--tier land 别名（1 候选）→ land×1 + gates×1 落地"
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

  rm -rf "$tmp"
  say "结论"
  printf '  \033[32m✅ batch 自检通过（每候选 land×1 / 全批 gates×1 / 红候选退回 main 不动 / target/integ 持久）\033[0m\n'
}

case "${1:-}" in
  list)     cmd_list ;;
  land)     shift; cmd_land "$@" ;;
  selftest) shift; cmd_selftest "$@" ;;
  *)
    awk 'NR > 2 && /^#/ { sub(/^# ?/, ""); print; next } NR > 2 { exit }' "$0"
    exit 2 ;;
esac
