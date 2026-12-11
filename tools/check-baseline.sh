#!/usr/bin/env bash
# G7：基线未被偷偷修改（ADR-0005 / ADR-0026）
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

[ -f baselines/MANIFEST.sha256 ] || {
  echo "SKIP: 尚无基线清单（首次批准前 G7 空跑）"; exit 0; }

# 只校验 sha256 行；注释行忽略
grep -E "^[0-9a-f]{64}" baselines/MANIFEST.sha256 > /tmp/baseline.check 2>/dev/null || true
if [ ! -s /tmp/baseline.check ]; then
  echo "SKIP: 清单里没有条目"; exit 0
fi

if sha256sum -c /tmp/baseline.check 2>/dev/null || shasum -a 256 -c /tmp/baseline.check; then
  echo "G7 通过：基线与清单一致"
else
  echo "G7 未通过：基线文件与 MANIFEST.sha256 不一致（是否绕过了 bless 流程？）"
  exit 1
fi
