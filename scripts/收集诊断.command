#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
set -euo pipefail

script_dir="$(cd "$(/usr/bin/dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
if [ "$#" -gt 0 ]; then
  exec /bin/bash "$script_dir/collect-diag.sh" "$@"
fi
report="$(/bin/bash "$script_dir/collect-diag.sh")"
printf '诊断报告已保存，可先检查内容再随反馈附上。\n%s\n' "$report"
/usr/bin/open -R "$report" 2>/dev/null || true
