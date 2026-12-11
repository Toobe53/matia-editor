#!/usr/bin/env bash
# 覆盖率「趋势」报告（ADR-0013：不再是合入门，仅用于周报）
set -uo pipefail
LCOV="${1:-lcov.info}"
[ -f "$LCOV" ] || { echo "用法：check-coverage.sh lcov.info（趋势报告，不阻断）"; exit 2; }
core=$(awk -F: '/^SF:.*crates\/matia-core/{f=1} /^SF:/{if($2 !~ /matia-core/) f=0}
  f&&/^LF:/{lf+=$2} f&&/^LH:/{lh+=$2} END{printf "%.1f", (lf?lh*100/lf:0)}' "$LCOV")
other=$(awk -F: '/^SF:/{f=($2 !~ /matia-core/)} f&&/^LF:/{lf+=$2} f&&/^LH:/{lh+=$2}
  END{printf "%.1f", (lf?lh*100/lf:0)}' "$LCOV")
echo "覆盖率趋势（仅供参考，不作门禁）：core=${core}%  other=${other}%"
