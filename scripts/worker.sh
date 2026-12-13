#!/usr/bin/env bash
# 每 worker 的独立工作区（git worktree）与子集门。
#
# 为什么要有这个脚本：
#   5 个 worker 同树并行时，`make gates` 的结论是「别人未提交状态」的函数——
#   同一小时内 fmt 红→绿、死代码红→绿、R8 红→绿，谁都不能自证「我绿了」。
#   独立 worktree 把「别人未提交的文件」从根上移出去，于是 `make gates` 在
#   worker 自己的树里跑就是**权威判定**，不需要再退回子集。
#
# 用法：
#   bash scripts/worker.sh init   <name>          # 建/复用 worktree（默认从 main 起）
#   bash scripts/worker.sh gate   <name> [--fast] # 在该树里跑门，打印可贴 PR 的绿行
#   bash scripts/worker.sh status                 # 所有 worker 树 + 领先/落后 + 脏文件数
#   bash scripts/worker.sh path   <name>          # 打印树路径（供 cd / 拼命令）
#   bash scripts/worker.sh rm     <name> [--force] # 收工：删树（默认不动分支）
#
# 约定（与 AGENTS.md「并行开发时」三条一致）：
#   - 树在仓外：${MATIA_WT_ROOT:-<repo>/../matia-wt}/<name>
#   - 每个 worker 一个 target：<repo>/target/<name>（避开 target/ 排他锁）
#   - 只跑 cargo fmt --all --check，不跑 cargo fmt --all
set -uo pipefail

# MATIA_REPO 用于「脚本还只在别人的树里」的引导期，以及从任意 worktree 跑本脚本
ROOT="${MATIA_REPO:-$(cd "$(dirname "$0")/.." && pwd)}"
MAIN="${MATIA_MAIN:-main}"
WT_ROOT="${MATIA_WT_ROOT:-$ROOT/../matia-wt}"
# 归一化（去掉 `..`）：`git worktree list` 输出的是解析后的绝对路径，
# 不归一化会让 status 把自家树误判成「外部树」。
mkdir -p "$WT_ROOT" 2>/dev/null || true
WT_ROOT="$(cd "$WT_ROOT" 2>/dev/null && pwd -P || printf '%s' "$WT_ROOT")"
say()  { printf '\n\033[1m== %s ==\033[0m\n' "$1"; }
ok()   { printf '  \033[32m✅\033[0m %s\n' "$1"; }
bad()  { printf '  \033[31m❌\033[0m %s\n' "$1"; }
note() { printf '     %s\n' "$1"; }

die() { bad "$1"; exit 2; }

check_name() {
  case "${1:-}" in
    ''|.*|-*|*[!a-zA-Z0-9_-]*) die "worker 名不合法：'${1:-}'（只许字母数字 _ -，且不以 . 或 - 开头）" ;;
  esac
}

wt_path() { printf '%s/%s' "$WT_ROOT" "$1"; }
branch_of() { printf '%s/work' "$1"; }
target_of() { printf '%s/target/%s' "$ROOT" "$1"; }

# worktree 是否已登记（git worktree list 的第一列是绝对路径）
wt_exists() {
  git -C "$ROOT" worktree list --porcelain | grep -qx "worktree $(wt_path "$1")"
}

cmd_init() {
  # 一次性前置：没装钩子，所有提交会静默失去 presubmit
  local hook="$(git rev-parse --git-common-dir 2>/dev/null)/hooks/pre-commit"
  if [ ! -x "$hook" ]; then
    echo "⚠ 未装 pre-commit 钩子 → 先跑：bash scripts/precommit.sh --install" >&2
  fi
  local name="$1"
  check_name "$name"
  local wt br tgt
  wt="$(wt_path "$name")"; br="$(branch_of "$name")"; tgt="$(target_of "$name")"

  if wt_exists "$name"; then
    ok "worktree 已存在，复用：$wt"
  else
    mkdir -p "$WT_ROOT"
    if git -C "$ROOT" show-ref --verify --quiet "refs/heads/$br"; then
      git -C "$ROOT" worktree add "$wt" "$br" >/dev/null || die "worktree add 失败（分支 $br 可能已在别处 checkout）"
      ok "复用分支 $br → $wt"
    else
      git -C "$ROOT" worktree add -b "$br" "$wt" "$MAIN" >/dev/null || die "worktree add 失败"
      ok "新分支 ${br}（基于 ${MAIN}）→ $wt"
    fi
  fi
  mkdir -p "$tgt"

  say "把下面两行放进你的 shell（或每次自己带）"
  printf 'export CARGO_TARGET_DIR=%s\n' "$tgt"
  printf 'cd %s\n' "$wt"
  say "记住三条"
  note "只改你自己「触碰的文件」列出的路径；需要改单写者文件 → 找 integrator"
  note "fmt 只跑 --check；rustfmt 只对你自己的文件"
  note "报绿：bash scripts/worker.sh gate ${name}（会打印绑 commit 的收据）"
}

cmd_gate() {
  local name="$1"; shift || true
  check_name "$name"
  wt_exists "$name" || die "没有 worktree：$(wt_path "$name")（先 init）"
  local wt tgt tier="fast"
  wt="$(wt_path "$name")"; tgt="$(target_of "$name")"
  case "${1:-}" in
    --full) tier="full" ;;
    --land) tier="land" ;;
    --fast|"") tier="fast" ;;
    *) die "未知档位：${1}（只许 --fast / --land / --full）" ;;
  esac
  mkdir -p "$tgt"

  local sha t0 t1 pass=0 fail=0 log
  sha="$(git -C "${wt}" rev-parse --short HEAD)"
  t0="$(date +%s)"
  log="$(mktemp "${TMPDIR:-/tmp}/matia-gate.XXXXXX")"

  # 门的清单**只认一处**：Makefile 的 `gates:` recipe。
  # 为什么不再在脚本里抄一份：抄一份就会漂移——早先 worker 跑 8 道、
  # `make gates` 跑 12 道，worker 报绿而清单锁/G6 红，正是要消灭的假绿。
  gate_cmds() {
    if [ -f "${ROOT}/Makefile" ]; then
      # Makefile 的 recipe 里可能有 make 递归惯用法（今天第一行是 `@$(MAKE) -s disk-check`）。
      # 那些行**不是 shell 命令**：`@` 是 make 的回显抑制符、`$(MAKE)` 是 make 变量。
      # 逐行交给 `bash -c` 前必须展开，否则每个 worker 的收据都会假红在第 1 步
      #（实测：bash 把 `$(MAKE)` 当命令替换，展开出 `@make -s disk-check` → `@make: command not found`）。
      awk '/^gates:/{f=1;next}
           f&&/^\t@\$\(MAKE\) /{sub(/^\t@\$\(MAKE\) /,"make ");print;next}
           f&&/^\t/{sub(/^\t/,"");print;next}
           f{exit}' "${ROOT}/Makefile"
    else
      printf '%s\n' 'cargo fmt --all --check' \
        'cargo clippy --workspace --all-targets -- -D warnings' \
        'bash tools/check-code-rules.sh' 'cargo test --workspace'
    fi
  }

  run_cmd() { # run_cmd <命令>
    local cmd="$1" label
    label="$(printf '%s' "$cmd" | cut -c1-34)"
    printf '  … %-34s' "$label"
    if ( cd "${wt}" && CARGO_TARGET_DIR="${tgt}" bash -c "$cmd" ) >>"$log" 2>&1; then
      printf '\r  \033[32m✅\033[0m %-34s\n' "$label"; pass=$((pass + 1))
    else
      printf '\r  \033[31m❌\033[0m %-34s\n' "$label"; fail=$((fail + 1))
      printf '     ↳ %s\n' "$(grep -E '❌|error\[|^error|FAILED|未通过' "$log" | tail -2 | tr '\n' ' ')"
    fi
  }

  say "worker=${name}  commit=${sha}  tier=${tier}  target=${tgt}"
  case "${tier}" in
    fast)
      run_cmd 'cargo fmt --all --check'
      run_cmd 'bash tools/check-code-rules.sh'
      run_cmd 'cargo test --workspace --lib'
      ;;
    land)
      run_cmd 'cargo fmt --all --check'
      run_cmd 'bash tools/check-code-rules.sh'
      run_cmd 'cargo test --workspace --lib'
      run_cmd 'cargo test --workspace'
      run_cmd 'python3 tools/check-dead-code.py'
      run_cmd 'bash tools/check-verify-list.sh'
      run_cmd 'python3 tools/check-standards.py'
      ;;
    full)
      local cmd
      while IFS= read -r cmd; do
        [ -z "$cmd" ] && continue
        run_cmd "$cmd"
      done <<EOF
$(gate_cmds)
EOF
      ;;
  esac
  # 本任务自己的验收命令（如 bash bench/b1-stress-book/verify.sh）。
  # 为什么必须能并进来：`make gates` 只管全仓不变量，管不到「我这个交付物」；
  # 本轮就是踩了这个洞——全门 12/12 绿，而 B1 的 verify.sh 自己崩着，直到落地后才被人工发现。
  if [ -n "${MATIA_EXTRA_GATE:-}" ]; then
    run_cmd "${MATIA_EXTRA_GATE}"
  fi

  t1="$(date +%s)"

  # 脏文件守卫：门绿但树脏，说明还有未提交改动，收据要标出来（integrator 据此决定是否可合）
  local dirty
  dirty="$(git -C "$wt" status --porcelain | wc -l | tr -d ' ')"

  say "收据（直接贴 PR / 报给 integrator）"
  if [ "$fail" -eq 0 ]; then
    if [ "$dirty" -eq 0 ]; then
      printf 'GREEN  commit=%s  worker=%s  tier=%s  gates=%d/%d  %ss  clean\n' \
        "$sha" "$name" "$tier" "$pass" "$((pass + fail))" "$((t1 - t0))"
    else
      printf 'GREEN  commit=%s  worker=%s  gates=%d/%d  %ss  未提交=%s（收据只覆盖已提交内容）\n' \
        "$sha" "$name" "$pass" "$((pass + fail))" "$((t1 - t0))" "$dirty"
    fi
    note "分支：$(branch_of "$name")　日志：$log"
    return 0
  fi
  printf 'RED    commit=%s  worker=%s  gates=%d/%d  %ss\n' \
    "$sha" "$name" "$pass" "$((pass + fail))" "$((t1 - t0))"
  note "失败详情：$log"
  return 1
}

cmd_status() {
  say "worker 树"
  local wt name br ahead behind dirty
  git -C "$ROOT" worktree list --porcelain | grep '^worktree ' | sed 's/^worktree //' | while read -r wt; do
    case "$wt" in
      "$ROOT") printf '  %-40s %s\n' "$wt" '(main 树)' ; continue ;;
      "$WT_ROOT"/*) ;;
      *) printf '  %-40s %s\n' "$wt" '(外部树)'; continue ;;
    esac
    name="${wt##*/}"
    br="$(git -C "$wt" rev-parse --abbrev-ref HEAD 2>/dev/null || echo '?')"
    # `--left-right --count A...B` 输出 `<只在A> <只在B>`：左边是落后，右边是领先
    set -- $(git -C "$ROOT" rev-list --left-right --count "$MAIN...$br" 2>/dev/null || echo '? ?')
    behind="$1"; ahead="$2"
    dirty="$(git -C "$wt" status --porcelain | wc -l | tr -d ' ')"
    printf '  %-14s %-24s 领先 %-3s 落后 %-3s 未提交 %-3s\n' "$name" "$br" "$ahead" "$behind" "$dirty"
    printf '    target %s\n' "$(target_of "$name")"
  done
  say "磁盘"
  du -sh "$ROOT"/target/* 2>/dev/null | sort -h | tail -6 | sed 's/^/  /'
}

cmd_path() {
  check_name "$1"
  wt_exists "$1" || die "没有 worktree：$(wt_path "$1")"
  printf '%s\n' "$(wt_path "$1")"
}

cmd_rm() {
  local name="$1"; shift || true
  check_name "$name"
  wt_exists "$name" || die "没有 worktree：$(wt_path "$name")"
  local wt
  wt="$(wt_path "$name")"
  if [ "${1:-}" = "--force" ]; then
    rm -rf "$wt"
    git -C "$ROOT" worktree prune
  else
    git -C "$ROOT" worktree remove "$wt" 2>/dev/null || die "树是脏的，加 --force 强删"
  fi
  ok "已删除 ${wt}（分支 $(branch_of "$name") 保留，用 git branch -D 收尾）"
}

case "${1:-}" in
  init)   shift; cmd_init "${1:-}" ;;
  gate)   shift; cmd_gate "$@" ;;
  status) cmd_status ;;
  path)   shift; cmd_path "${1:-}" ;;
  rm)     shift; cmd_rm "$@" ;;
  *)
    sed -n '3,22p' "$0" | sed 's/^# \{0,1\}//'
    exit 2 ;;
esac
# tmp
