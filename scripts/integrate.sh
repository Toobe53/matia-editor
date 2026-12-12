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
#   bash scripts/integrate.sh list                  # 谁在排队（*/work 领先 main 的分支）
#   bash scripts/integrate.sh land [分支...]        # 逐个合并→跑门→绿则落地、红则退回
#   bash scripts/integrate.sh land --dry-run        # 只验不合（预演，不动 main）
#   bash scripts/integrate.sh selftest              # 正/负控制：证明能落也能挡
#
# 环境变量（selftest 与排障用）：
#   MATIA_REPO       仓库根（默认本仓）
#   MATIA_MAIN       主干分支名（默认 main）
#   MATIA_GATES_CMD  全门命令（默认 `make gates`）
#   MATIA_KEEP=1     保留临时集成树（排障）
set -uo pipefail

REPO="${MATIA_REPO:-$(cd "$(dirname "$0")/.." && pwd)}"
MAIN="${MATIA_MAIN:-main}"
GATES="${MATIA_GATES_CMD:-make gates}"
TGT="${MATIA_INTEG_TARGET:-$REPO/target/integ}"
say()  { printf '\n\033[1m== %s ==\033[0m\n' "$1"; }
ok()   { printf '  \033[32m✅\033[0m %s\n' "$1"; }
bad()  { printf '  \033[31m❌\033[0m %s\n' "$1"; }
note() { printf '     %s\n' "$1"; }
die()  { bad "$1"; exit 2; }

g() { git -C "$REPO" "$@"; }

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

  note "在集成树跑全门：${GATES}（target=${TGT}）"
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

cmd_land() {
  # preflight：队列的前提是「主干树是干净的」。脏树会让 --ff-only 在最后一步才失败，
  # 白跑一整轮全门（实测 19–32s），且错误信息会误指向"main 被并发改动"。
  local dirty_n
  dirty_n="$(g status --porcelain | wc -l | tr -d ' ')"
  if [ "${dirty_n:-0}" -ne 0 ] && [ "${MATIA_ALLOW_DIRTY:-0}" != "1" ]; then
    bad "主干树有 $dirty_n 个未提交改动，队列拒绝运行（green main 的前提是干净树）"
    g status --porcelain | head -8 | sed 's/^/     /'
    note "处置：git stash / 提交到候选分支 / 或明确知道后果时 MATIA_ALLOW_DIRTY=1"
    return 2
  fi

  local dry=0 brs=""
  for a in "$@"; do
    case "$a" in
      --dry-run) dry=1 ;;
      -*) die "未知参数：$a" ;;
      *) brs="$brs $a" ;;
    esac
  done
  if [ -z "${brs// /}" ]; then
    brs="$(candidates | while read -r n br; do printf '%s\n' "$br"; done | tr '\n' ' ')"
  fi
  if [ -z "${brs// /}" ]; then
    note "队列为空，无事可做"; return 0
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

case "${1:-}" in
  list)     cmd_list ;;
  land)     shift; cmd_land "$@" ;;
  selftest) cmd_selftest ;;
  *)
    sed -n '3,24p' "$0" | sed 's/^# \{0,1\}//'
    exit 2 ;;
esac
