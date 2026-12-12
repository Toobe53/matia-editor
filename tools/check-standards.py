#!/usr/bin/env python3
"""规范集自检（STD-D01/D02、规则可检查性）。

检查三件事：
1. 每条规则都有检查方式（不得出现空检查列的规则）；
2. 标 [REVIEW] 的规则在 PR 模板里有对应勾选项；
3. 规则编号连续且不重复。
"""
import re, sys, pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
INDEX = ROOT / "docs/dev/standards/00-index.md"
PR = ROOT / ".github/pull_request_template.md"
fails = []

text = INDEX.read_text(encoding="utf-8")
rows = re.findall(r"^\|\s*(STD-[A-Z]\d{2})\s*\|\s*([^|]+?)\s*\|\s*([^|]+?)\s*\|\s*([^|]+?)\s*\|", text, re.M)
if not rows:
    fails.append("00-index.md 里没有找到任何 STD-xx 规则行")
ids = [r[0] for r in rows]

# 1) 检查方式非空
for rid, level, rule, check in rows:
    if not check.strip():
        fails.append(f"{rid} 没有检查方式（规范必须可检查）")
    if level.strip() not in ("MUST", "MUST NOT", "SHOULD", "SHOULD NOT", "MAY"):
        fails.append(f"{rid} 等级非法：{level.strip()}")

# 2) [REVIEW] 必须在 PR 模板出现
pr = PR.read_text(encoding="utf-8") if PR.exists() else ""
for rid, level, rule, check in rows:
    if "REVIEW" in check and rid not in pr:
        fails.append(f"{rid} 标了 REVIEW 但 PR 模板里没有对应勾选项")

# 3) 编号连续
by_family = {}
for rid in ids:
    fam = rid[:5]
    by_family.setdefault(fam, []).append(int(rid[5:]))
for fam, nums in sorted(by_family.items()):
    nums.sort()
    for a, b in zip(nums, nums[1:]):
        if b != a + 1:
            fails.append(f"{fam} 编号不连续：{fam}{a:02d} → {fam}{b:02d}")

print(f"规范自检：{len(rows)} 条规则")
if fails:
    print(f"❌ {len(fails)} 项问题")
    for f in fails:
        print("  ❌", f)
    sys.exit(1)
print("✅ 全部可检查、编号连续、PR 模板已覆盖")
