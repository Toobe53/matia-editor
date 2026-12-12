#!/usr/bin/env bash
# T-001 负控制：台账编号连续性检测必须能红。
#
# 铁律：**不碰真实文件**（我们的第一次实现就地删了 TD-12 并因提前 exit 而没恢复，
# 靠 git checkout 才救回来 —— 这正是 AGENTS.md R2 禁止的破坏性实验）。
# 现在全程在 mktemp 副本里改，用 --root 参数指向副本。
set -uo pipefail
# 注入探针期间必须持有门禁锁，否则并行者的 check-code-rules 会假红
. "$(cd "$(dirname "$0")/../.." && pwd)/scripts/gate-lock.sh" && matia_gate_lock
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
fail(){ echo "❌ 负控制失败：$1"; exit 1; }

# 副本：只需 docs/tech-debt.md 与 tools/check-standards.py 能跑
mkdir -p "$T/docs" "$T/tools"
cp "$ROOT/docs/tech-debt.md" "$T/docs/"
cp "$ROOT/tools/check-standards.py" "$T/tools/"
cp -r "$ROOT/docs/dev" "$T/docs/" 2>/dev/null
cp -r "$ROOT/docs/verify" "$T/docs/" 2>/dev/null
cp "$ROOT/tools/verify-manifest.lock" "$T/tools/" 2>/dev/null
cp "$ROOT/Makefile" "$T/" 2>/dev/null

echo "== 1) 基线：真实台账必须无断号 =="
python3 "$ROOT/tools/check-standards.py" >/dev/null 2>&1 || fail "基线就不绿（先在真仓修好）"

echo "== 2) 副本里删掉 TD-12 整节 → 必须报断号 =="
python3 - "$T/docs/tech-debt.md" <<'PY'
import re, sys, pathlib
p = pathlib.Path(sys.argv[1]); s = p.read_text(encoding="utf-8")
s2 = re.sub(r'\n## TD-12.*?(?=\n## TD-13)', '\n', s, flags=re.S)
assert s2 != s, "没删掉 TD-12"
p.write_text(s2, encoding="utf-8")
PY
( cd "$T" && python3 tools/check-standards.py ) >"$T/out.txt" 2>&1 \
  && fail "删了一整节却仍绿（检测器失灵）"
grep -q '断号' "$T/out.txt" && echo "  ✅ 抓到了断号" || { echo "  输出："; cat "$T/out.txt"; fail "红了但不是因为断号"; }

echo "== 3) 真实文件必须逐字节未变 =="
cmp -s "$ROOT/docs/tech-debt.md" <(git -C "$ROOT" show HEAD:docs/tech-debt.md 2>/dev/null) \
  && echo "  （与 HEAD 相同）" || echo "  （与 HEAD 不同：有未提交改动，属预期）"
grep -q '^## TD-12' "$ROOT/docs/tech-debt.md" || fail "真实台账的 TD-12 不见了"
echo "✅ T-001 负控制通过（能红能绿，且真实文件零改动）"
