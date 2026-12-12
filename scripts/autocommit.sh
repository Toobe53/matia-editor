#!/usr/bin/env bash
# 自动提交：给 agent 用的收尾命令。
#
# 用法：bash scripts/autocommit.sh "<提交信息>" <路径1> [<路径2> ...]
# 行为：显式暂存指定路径 → 跑 presubmit → 提交 → 推送到 origin/main
#
# 为什么必须显式列路径：AGENTS.md R3 禁止 git add -A（会卷进别人的在途文件，
# 真的发生过一次跨 7 个 owner 区）。本脚本拒绝在没给路径时运行。
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"; cd "$ROOT"

msg="${1:-}"; shift || true
if [ -z "$msg" ] || [ "$#" -eq 0 ]; then
  echo "用法：bash scripts/autocommit.sh \"<提交信息>\" <路径1> [<路径2> ...]" >&2
  echo "（本脚本故意不支持 git add -A，见 AGENTS.md R3）" >&2
  exit 2
fi

# 1) 显式暂存
git add -- "$@" || { echo "FAIL: git add 失败" >&2; exit 1; }
if git diff --cached --quiet; then
  echo "没有变更需要提交（这些路径与 HEAD 一致）"
  exit 0
fi

# 2) presubmit（钩子会再跑一次，这里先跑能看到完整输出）
if ! MATIA_ALLOW_MIXED="${MATIA_ALLOW_MIXED:-0}" bash scripts/precommit.sh; then
  echo "FAIL: presubmit 未通过，已撤回暂存（工作区未动）" >&2
  git reset -q --
  exit 1
fi

# 3) 提交 + 推送
# 跨域混装默认被 presubmit 拦；integrator 收口时显式传 MATIA_ALLOW_MIXED=1
MATIA_ALLOW_MIXED="${MATIA_ALLOW_MIXED:-0}" git commit -q -m "$msg" || {
  echo "FAIL: 提交失败（若是跨域混装，integrator 请加 MATIA_ALLOW_MIXED=1）" >&2
  exit 1
}
sha="$(git rev-parse --short HEAD)"
echo "✅ 已提交 $sha"
if git push -q origin main 2>/dev/null; then
  echo "✅ 已推送 origin/main（${sha}）"
else
  echo "⚠ 推送失败（本地已提交，可稍后 git push）；收据：commit=${sha}" >&2
  exit 3
fi
