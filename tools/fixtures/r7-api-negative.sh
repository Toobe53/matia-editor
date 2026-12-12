#!/usr/bin/env bash
# 兼容别名（**不是**第二个负控制，只有 3 行转发）。
#
# 来龙去脉：任务书里这条门的负控制曾写在 `tools/fixtures/r7-api-negative.sh`，
# 但仓库里的 **R7 已经指死代码门**（tools/check-dead-code.py + tools/fixtures/r7-negative.sh），
# 为了不和死代码门的 R7 混淆，本门在静态规则脚本里编为 **R8**，负控制正名为
# `tools/fixtures/r8-api-negative.sh`。这个文件只是保留旧路径可用（文档/脚本里引用 r7-api 的不会失效）。
#
# 新增引用请直接写 r8-api-negative.sh。
set -uo pipefail
# 注入探针期间必须持有门禁锁，否则并行者的 check-code-rules 会假红
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
exec bash "$(cd "$(dirname "$0")" && pwd)/r8-api-negative.sh" "$@"
