#!/usr/bin/env bash
# 把 crates/matia-core 镜像到公开仓（ADR-0007 / 开工决策 H2）
#
# 默认 dry-run：只打印将要推送的文件与提交，不联网、不改远端。
# 真正推送需要显式 --push 且已配置好 remote `core-public`。
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

PUSH=0
[ "${1:-}" = "--push" ] && PUSH=1

REMOTE="${MIRROR_REMOTE:-core-public}"
BRANCH="${MIRROR_BRANCH:-main}"

# 允许进入公开仓的路径（白名单，防止商业代码泄漏）
ALLOW=(
  "crates/matia-core"
  "docs/adr"
  "docs/mta-spec.md"
  "docs/verify"
  "bench/oracle"
  "LICENSE"
  "NOTICE"
  "CONTRIBUTING.md"
  "SECURITY.md"
  "CHANGELOG.md"
)

echo "== 镜像白名单 =="
printf '  %s\n' "${ALLOW[@]}"

echo
echo "== 泄漏检查：主仓里是否有商业代码被误加进 core =="
LEAK=0
if grep -rIl --include='*.rs' -e 'LicenseRef-Proprietary' crates/matia-core 2>/dev/null | head -1; then
  echo "  ❌ crates/matia-core 内出现专有许可头"; LEAK=1
fi
if grep -rIn --include='Cargo.toml' -e 'matia-presenter' crates/matia-core 2>/dev/null | head -1; then
  echo "  ❌ core 依赖了商业 crate"; LEAK=1
fi
[ "$LEAK" -eq 0 ] && echo "  ✅ 未发现商业代码混入"

echo
echo "== 将要导出的文件数 =="
TOTAL=0
for p in "${ALLOW[@]}"; do
  if [ -e "$p" ]; then
    if [ -d "$p" ]; then n=$(git ls-files "$p" | wc -l | tr -d ' '); else n=1; fi
    TOTAL=$((TOTAL+n)); printf "  %-26s %s\n" "$p" "$n"
  fi
done
echo "  合计 $TOTAL 个文件"

if [ "$PUSH" -eq 0 ]; then
  echo
  echo "dry-run 结束。真正推送：MIRROR_REMOTE=$REMOTE bash tools/mirror-core.sh --push"
  exit 0
fi

# 真正推送：用 orphan 分支重建（不带商业历史）
echo
echo "== 推送到 $REMOTE/$BRANCH =="
TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT
git worktree add --detach "$TMP/wt" HEAD >/dev/null
cd "$TMP/wt"
git checkout --orphan mirror >/dev/null 2>&1
git rm -r --cached . >/dev/null 2>&1
for p in "${ALLOW[@]}"; do [ -e "$p" ] && git add "$p"; done
git -c user.name="Matia Mirror Bot" -c user.email="mirror@matia.invalid" \
    commit -q -m "mirror: 从主仓同步 core（$(date -u +%F)）"
if git remote get-url "$REMOTE" >/dev/null 2>&1; then
  git push "$REMOTE" mirror:"$BRANCH" --force
  echo "已推送"
else
  echo "FAIL: 未配置 remote '$REMOTE'。先执行："
  echo "  git remote add core-public git@github.com:YOUR_ORG/matia-core.git"
  exit 1
fi
