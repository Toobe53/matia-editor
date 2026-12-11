#!/usr/bin/env bash
# 断行/分页差分（ADR-0012）：比较 pdftotext -layout 的两份输出。
# 用法：line-diff.sh oracle.txt matia.txt [阈值百分比，默认 2]
set -uo pipefail
A="${1:?需要 oracle.txt}"; B="${2:?需要 matia.txt}"; TOL="${3:-2}"
if [ ! -f "$A" ] || [ ! -f "$B" ]; then
  echo "FAIL: 输入文件不存在"; exit 2
fi
python3 - "$A" "$B" "$TOL" <<'PY'
import sys, difflib
a = open(sys.argv[1], encoding="utf-8", errors="replace").read().splitlines()
b = open(sys.argv[2], encoding="utf-8", errors="replace").read().splitlines()
tol = float(sys.argv[3])
sm = difflib.SequenceMatcher(None, a, b)
same = sum(bl.size for bl in sm.get_matching_blocks())
base = max(len(a), 1)
ratio = same * 100.0 / base
print(f"oracle 行数={len(a)}  matia 行数={len(b)}  相同行={same}  一致率={ratio:.2f}%")
if ratio + 1e-9 < (100 - tol):
    print(f"❌ 低于阈值（允许不一致 ≤ {tol}%）")
    sys.exit(1)
print(f"✅ 通过（允许不一致 ≤ {tol}%）")
PY
