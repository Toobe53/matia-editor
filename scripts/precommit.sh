#!/usr/bin/env bash
# presubmit（只查**已暂存**的文件，不碰别人的工作区）。
#
# 为什么要有这个脚本：
#   `cargo fmt --all --check` 是整仓判定，`cargo fmt --all` 会重排别人未提交的文件。
#   成熟团队的做法是 presubmit 只看**本次提交碰到的文件**（Chromium 的 presubmit、
#   Rust 的 tidy 都是这个形状），既快又不越界。
#
# 用法：
#   bash scripts/precommit.sh --install   # 装成 .git/hooks/pre-commit（每台机器一次）
#   bash scripts/precommit.sh             # 手工对当前暂存区跑一遍
#   bash scripts/precommit.sh --hook      # hook 内部调用（--install 写的就是这个）
#
# 检查项：
#   1 .rs  → rustfmt --check（只对这些文件，等价于 cargo fmt --check 但不下手改）
#   2 .py  → python3 -m py_compile
#   3 .sh  → bash -n
#   4 混装 → 暂存区跨了 >1 个 owner 区时报警（报 F3；设 MATIA_ALLOW_MIXED=1 放行）
#   5 大文件 → 单个 >2MB 且不在白名单时报警
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT" || exit 2
say()  { printf '\n\033[1m== %s ==\033[0m\n' "$1"; }
ok()   { printf '  \033[32m✅\033[0m %s\n' "$1"; }
bad()  { printf '  \033[31m❌\033[0m %s\n' "$1"; }
warn() { printf '  \033[33m⚠\033[0m %s\n' "$1"; }
note() { printf '     %s\n' "$1"; }

# 路径 → owner 区（与 docs/dev/module-ownership.md 的域划分对齐）
domain_of() {
  case "$1" in
    crates/matia-core/src/doc/*)            printf 'D-A 文档模型' ;;
    crates/matia-core/src/layout.rs)        printf 'D-P 排版' ;;
    crates/matia-core/src/line/*)           printf 'D-P 排版' ;;
    crates/matia-core/src/page/*)           printf 'D-P 排版' ;;
    crates/matia-core/src/render/*)         printf 'D-R 渲染' ;;
    crates/matia-core/src/*.rs)             printf 'D-A 核心杂项' ;;
    crates/matia-core/tests/*)              printf 'D-T 测试' ;;
    crates/matia-core/examples/*)           printf 'D-T 测试' ;;
    crates/matia-cli/*)                     printf 'D-CL 命令行' ;;
    crates/matia-ffi/*)                     printf 'D-E FFI' ;;
    crates/matia-i18n/*)                    printf 'D-I 国际化' ;;
    crates/matia-presenter/*)               printf 'D-PR 呈现层' ;;
    crates/*)                               printf 'crates 其他' ;;
    tools/verify-manifest.lock)             printf 'D-GATE 不变量清单' ;;
    tools/*)                                printf 'D-GATE 门禁' ;;
    bench/*)                                printf 'D-BENCH 基准' ;;
    docs/verify/*)                          printf 'D-GATE 不变量清单' ;;
    docs/*)                                 printf 'D-DOC 文档' ;;
    baselines/*)                            printf 'D-BASE 基线' ;;
    .github/CODEOWNERS)                     printf 'D-OPS 协作基础设施' ;;
    .github/workflows/*)                    printf 'CI 流水线' ;;
    .github/*)                              printf 'CI' ;;
    scripts/*)                              printf 'D-OPS 运维' ;;
    Cargo.toml|*/Cargo.toml|Cargo.lock)     printf 'D-BUILD 构建' ;;
    rust-toolchain.toml|deny.toml|.cargo/*) printf 'D-BUILD 构建' ;;
    *.md)                                   printf 'D-DOC 文档' ;;
    *)                                      printf '其他' ;;
  esac
}

cmd_hook() {
  local staged
  staged="$(git diff --cached --name-only --diff-filter=ACMR)"
  if [ -z "$staged" ]; then
    ok "暂存区为空，放行"
    return 0
  fi

  local fail=0 n_rs=0 n_py=0 n_sh=0
  local rs_list="" py_list="" sh_list="" dom_map=""

  while IFS= read -r f; do
    [ -f "$f" ] || continue
    dom_map="$dom_map$(domain_of "$f")"'|'"$f"'
'
    case "$f" in
      *.rs) n_rs=$((n_rs + 1)); rs_list="$rs_list $f" ;;
      *.py) n_py=$((n_py + 1)); py_list="$py_list $f" ;;
      *.sh) n_sh=$((n_sh + 1)); sh_list="$sh_list $f" ;;
    esac
  done <<EOF
$staged
EOF

  say "presubmit（只看暂存区：$n_rs .rs / $n_py .py / $n_sh .sh）"

  if [ "$n_rs" -gt 0 ]; then
    # 只查本次改的 .rs；--check 不改文件
    # shellcheck disable=SC2086
    if rustfmt --edition 2021 --check $rs_list >/tmp/matia-precommit-fmt.log 2>&1; then
      ok "rustfmt --check：$n_rs 个文件干净"
    else
      bad "rustfmt --check 未过（只查不改）："
      grep -E '^Diff in|error' /tmp/matia-precommit-fmt.log | head -6 | sed 's/^/     /'
      note "修法：rustfmt --edition 2021${rs_list}　（只格式化你自己的文件）"
      fail=1
    fi
  fi

  if [ "$n_py" -gt 0 ]; then
    # shellcheck disable=SC2086
    if python3 -m py_compile $py_list >/tmp/matia-precommit-py.log 2>&1; then
      ok "py_compile：$n_py 个文件通过"
    else
      bad "python 语法错误："; tail -4 /tmp/matia-precommit-py.log | sed 's/^/     /'; fail=1
    fi
  fi

  if [ "$n_sh" -gt 0 ]; then
    local shbad=0
    for f in $sh_list; do
      bash -n "$f" || { shbad=$((shbad + 1)); }
    done
    if [ "$shbad" -eq 0 ]; then
      ok "bash -n：$n_sh 个脚本语法通过"
    else
      bad "bash -n：$shbad 个脚本语法错误"; fail=1
    fi

    # bash 3.2（macOS 自带）按**字节**解析变量名：`$VAR，` 会被当成名为
    # `VAR\xef\xbc\x8c` 的变量，`set -u` 下直接崩。中文注释 + 全角标点的仓里这是高发坑，
    # 而且只在**运行到那一行**时才崩——成功路径上写着它，平时看不出来。
    # shellcheck disable=SC2086
    if python3 - $sh_list <<'PYMB'
import re, sys
pat = re.compile(rb"\$([A-Za-z_][A-Za-z0-9_]*)([^\x00-\x7f])")
bad = 0
for f in sys.argv[1:]:
    try:
        b = open(f, "rb").read()
    except OSError:
        continue
    for m in pat.finditer(b):
        ls = b.rfind(b"\n", 0, m.start()) + 1
        prefix = b[ls:m.start()].lstrip()
        if prefix.startswith(b"#"):   # 注释行不参与运行，不会崩
            continue
        line = b[:m.start()].count(b"\n") + 1
        nxt = m.group(2).decode("utf-8", "replace")
        print("       %s:%d  $%s 紧跟 %r → 写成 ${%s}"
              % (f, line, m.group(1).decode(), nxt, m.group(1).decode()))
        bad += 1
sys.exit(1 if bad else 0)
PYMB
    then
      ok "变量插值：$n_sh 个脚本没有「\$VAR 紧跟全角字符」"
    else
      bad "变量名被全角字符吞掉（bash 3.2 按字节解析）"; fail=1
      note "修法：花括号包住变量名再跟标点（这条只在运行到该行时崩）"
    fi
  fi

  # 4 混装守卫（F3）：跨 owner 区提交会让 bisect 失焦
  local ndom
  ndom="$(printf '%s' "$dom_map" | sed '/^$/d' | cut -d'|' -f1 | sort -u | wc -l | tr -d ' ')"
  if [ "${ndom:-0}" -gt 1 ]; then
    warn "暂存区跨 $ndom 个 owner 区（F3：提交粒度混装）"
    printf '%s' "$dom_map" | sed '/^$/d' | sort | awk -F'|' '{printf "       %-16s %s\n", $1, $2}' | head -12
    if [ "${MATIA_ALLOW_MIXED:-0}" != "1" ]; then
      bad "按 AGENTS.md「并行开发时」第 3 条：一人一 commit、只含自己独占区"
      note "确实要混装（例如 integrator 收口）→ MATIA_ALLOW_MIXED=1 git commit ..."
      fail=1
    else
      warn "MATIA_ALLOW_MIXED=1：放行混装"
    fi
  else
    ok "提交只含 1 个 owner 区"
  fi

  # 5 大文件守卫
  while IFS= read -r f; do
    [ -f "$f" ] || continue
    local sz
    sz="$(wc -c <"$f" | tr -d ' ')"
    if [ "$sz" -gt 2097152 ]; then
      case "$f" in
        *.mta|*.pdf|assets/fonts/*) note "大文件放行（$((sz / 1024))KB）：$f" ;;
        *) warn "大文件 $((sz / 1024))KB：${f}（确认真的该进 git）" ;;
      esac
    fi
  done <<EOF
$staged
EOF

  if [ "$fail" -ne 0 ]; then
    say "结论"
    bad "presubmit 未通过，提交已阻止（--no-verify 可跳过，但会被 integrator 的全门抓到）"
    return 1
  fi
  ok "presubmit 通过"
  return 0
}

cmd_install() {
  local hook="$ROOT/.git/hooks/pre-commit"
  # 已有非本脚本的 pre-commit → 先备份，不静默覆盖
  if [ -f "$hook" ] && ! grep -q 'scripts/precommit.sh' "$hook" 2>/dev/null; then
    cp "$hook" "$hook.bak.$(date +%s)"
    note "已备份原有 pre-commit 到 $hook.bak.*"
  fi
  cat >"$hook" <<'HOOK'
#!/usr/bin/env bash
# 由 scripts/precommit.sh --install 生成：只查暂存区，不碰别人的工作区
exec "$(git rev-parse --show-toplevel)/scripts/precommit.sh" --hook
HOOK
  chmod +x "$hook"
  ok "已装 $hook"
  note "卸载：rm .git/hooks/pre-commit"
  note "临时跳过：git commit --no-verify"
}

# ---------------------------------------------------------------- 门禁互斥锁
# 负控制夹具会往 crates/ 里注入探针文件，这段时间里**任何其他进程**跑
# check-code-rules 都会看到探针而假红（J2 与 lead 都实测撞到过）。
# 用法：在夹具里 `source scripts/precommit.sh --lock-helper` 后调 matia_gate_lock / matia_gate_unlock
matia_gate_lock() {
  local lockfile="${MATIA_GATE_LOCK:-${TMPDIR:-/tmp}/matia-gate.lock}"
  local tries=0
  while ! mkdir "$lockfile.d" 2>/dev/null; do
    tries=$((tries + 1))
    if [ "$tries" -gt 600 ]; then
      echo "⚠ 等门禁锁超过 60s，强行继续（锁文件：$lockfile.d）" >&2
      return 0
    fi
    sleep 0.1
  done
  export MATIA_GATE_LOCK_HELD=1
  trap 'matia_gate_unlock' EXIT INT TERM
}

matia_gate_unlock() {
  local lockfile="${MATIA_GATE_LOCK:-${TMPDIR:-/tmp}/matia-gate.lock}"
  [ "${MATIA_GATE_LOCK_HELD:-0}" = 1 ] && rmdir "$lockfile.d" 2>/dev/null
  MATIA_GATE_LOCK_HELD=0
}

case "${1:-}" in
  --install) cmd_install; exit $? ;;
  --hook|'') cmd_hook; exit $? ;;   # 必须显式 exit：文件尾部还有函数定义，它们返回 0 会吃掉失败码
  *)
    sed -n '3,20p' "$0" | sed 's/^# \{0,1\}//'
    exit 2 ;;
esac
