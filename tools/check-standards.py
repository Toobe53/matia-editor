#!/usr/bin/env python3
"""规范集自检 G2c —— 让"文件缺失""引用了不存在的实现/测试"必然变红。

上一轮的假绿来源（本脚本已全部覆盖）：
  1. 00-index.md 声明了 01-api.md … 06-delivery.md 六个族文件，目录里只有 00-index.md，
     旧脚本只解析索引本身，照样打印"✅ 全部可检查"；
  2. 规则写 `[G2b] R9` 但 tools/check-code-rules.py 里根本没有 R9；
  3. 规则写 `[G4] test_xxx` 但 cargo test 里没有 test_xxx。

检查项：
  A. 族文件：索引声明的 `0N-*.md` 必须存在；目录里的族文件必须被索引声明（双向）；
  B. 规则表：等级合法、检查方式非空、检查标记只能是 00-index §2 列出的那些、编号连续不重复；
  C. G2b：每条 `G2b` 点名的 R 编号必须在 check-code-rules.py 里有发射点（f"R<n> …"）；
  D. G4/G5：规则里出现的每个测试名必须在 `cargo test --list` 里；`G4` 至少点名一个测试；
  E. REVIEW：PR 模板必须有对应勾选项，且族文件 §"PR 模板勾选文案"里的行与模板逐字一致；
  F. DOC：索引总览表 = 六族规则并集（--bless 重写，手改即红）；
     ADR 五段 / 台账编号连续 / docs/dev 路径引用可解析 / 06 切片表完整 /
     PR 模板五必答+门禁段 / 代码有 #[deprecated] 则 CHANGELOG 必须有 Deprecated。

用法：
  python3 tools/check-standards.py            # 检查（CI / make gates 用）
  python3 tools/check-standards.py --bless    # 重写 00-index.md 的总览表（只允许机器写）
退出：0 通过 / 1 有问题。
"""
from __future__ import annotations

import os
import re
import subprocess
import sys
import pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
STD_DIR = ROOT / "docs/dev/standards"
INDEX = STD_DIR / "00-index.md"
PR_TEMPLATE = ROOT / ".github/pull_request_template.md"
CODE_RULES = ROOT / "tools/check-code-rules.py"
ADR_DIR = ROOT / "docs/adr"
TECH_DEBT = ROOT / "docs/tech-debt.md"
DELIVERY = STD_DIR / "06-delivery.md"
CHANGELOG = ROOT / "CHANGELOG.md"

BLESS = "--bless" in sys.argv
ALLOWED_MARKERS = [
    "G2b", "G2c", "G2d", "G4b", "G4", "G5b", "G5", "G1", "G2", "G8", "REVIEW", "DOC",
]
MARKER_RE = re.compile(r"\b(" + "|".join(ALLOWED_MARKERS) + r")\b")
UNKNOWN_MARKER_RE = re.compile(r"\bG\d+[a-z]?\b")
TEST_RE = re.compile(r"\btest_[a-z0-9_]+\b")
RULE_ROW_RE = re.compile(
    r"^\|\s*(STD-[A-Z]\d{2})\s*\|\s*([^|]+?)\s*\|\s*([^|]+?)\s*\|\s*([^|]+?)\s*\|", re.M
)
FAMILY_ROW_RE = re.compile(
    r"^\|\s*([^|]+?)\s*\|\s*`(STD-[A-Z])`\s*\|\s*([^|]+?)\s*\|\s*`([0-9A-Za-z._-]+\.md)`\s*\|", re.M
)
FENCE_RE = re.compile(r"```.*?```", re.S)

fails: list[str] = []


def fail(msg: str) -> None:
    fails.append(msg)


def read(path: pathlib.Path) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except FileNotFoundError:
        return ""


def norm(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip()


# ---------------------------------------------------------------- A. 族文件
index_text = read(INDEX)
if not index_text:
    fail(f"缺少规范索引：{INDEX.relative_to(ROOT)}")
    print("❌ 规范索引不存在，无法自检")
    sys.exit(1)

families = FAMILY_ROW_RE.findall(index_text)  # (族名, 前缀, 管什么, 文件名)
if not families:
    fail("00-index.md 里没有解析到族表（| 族 | 前缀 | 管什么 | 文件 |）")

declared: dict[str, str] = {}  # 文件名 -> 前缀
for _name, prefix, _scope, fname in families:
    declared[fname] = prefix

for fname in declared:
    if not (STD_DIR / fname).exists():
        fail(f"索引声明了 {fname}，但 {STD_DIR.relative_to(ROOT)}/{fname} 不存在（规范集不完整）")

on_disk = sorted(p.name for p in STD_DIR.glob("[0-9][0-9]-*.md") if p.name != "00-index.md")
for fname in on_disk:
    if fname not in declared:
        fail(f"族文件 {fname} 存在但 00-index.md 没有声明它（孤儿规则，没人能读到）")

# ---------------------------------------------------------------- B. 规则表
rules: list[dict] = []
for fname, prefix in declared.items():
    path = STD_DIR / fname
    if not path.exists():
        continue
    text = read(path)
    found = RULE_ROW_RE.findall(text)
    if not found:
        fail(f"{fname} 里没有任何 STD-xx 规则行（族文件不得是空壳）")
    for rid, level, rule, check in found:
        if not rid.startswith(prefix):
            fail(f"{fname} 里出现外族编号 {rid}（本族前缀应为 {prefix}）")
        if level.strip() not in ("MUST", "MUST NOT", "SHOULD", "SHOULD NOT", "MAY"):
            fail(f"{rid} 等级非法：{level.strip()}")
        if not check.strip():
            fail(f"{rid} 没有检查方式（规范必须可检查）")
        markers = MARKER_RE.findall(check)
        if not markers:
            fail(f"{rid} 的检查方式里没有可用标记（{'/'.join(ALLOWED_MARKERS)} 之一）")
        for tok in UNKNOWN_MARKER_RE.findall(check):
            if tok not in ALLOWED_MARKERS:
                fail(f"{rid} 用了仓库里不存在的检查手段 {tok}（只能用 00-index §2 的标记）")
        rules.append(
            {"id": rid, "family": prefix, "file": fname, "level": level.strip(),
             "rule": rule.strip(), "check": check.strip(), "markers": markers}
        )

ids = [r["id"] for r in rules]
dups = {i for i in ids if ids.count(i) > 1}
for d in sorted(dups):
    fail(f"{d} 编号重复")

by_family: dict[str, list[int]] = {}
for rid in ids:
    by_family.setdefault(rid[:5], []).append(int(rid[5:]))
for fam, nums in sorted(by_family.items()):
    nums.sort()
    if nums[0] != 1:
        fail(f"{fam} 编号必须从 01 开始（当前从 {nums[0]:02d} 开始）")
    for a, b in zip(nums, nums[1:]):
        if b != a + 1:
            fail(f"{fam} 编号不连续：{fam}{a:02d} → {fam}{b:02d}")

# ---------------------------------------------------------------- C. G2b 实现
code_rules = read(CODE_RULES)
emitted_r = {int(n) for n in re.findall(r'f"R(\d+)\b', code_rules)}
if not emitted_r:
    fail("tools/check-code-rules.py 里没有解析到任何 R 规则实现（f\"R<n> …\"）")
for r in rules:
    if "G2b" in r["markers"]:
        refs = sorted({int(x) for x in re.findall(r"\bR(\d+)\b", r["check"])})
        if not refs:
            fail(f"{r['id']} 标了 G2b 但没点名具体的 R 编号（R1…R6）")
        for n in refs:
            if n not in emitted_r:
                fail(
                    f"{r['id']} 引用了 G2b R{n}，但 tools/check-code-rules.py 没有 R{n} 的实现"
                    f"（已实现：{'、'.join('R%d' % x for x in sorted(emitted_r))}）"
                )

# ---------------------------------------------------------------- D. G4/G5 测试
def available_tests() -> tuple[set[str], str]:
    """从 `cargo test --list` 取已实现测试名。

    返回 (测试名集合, 失败原因)。构建失败时**不能**把"枚举不出来"当成"测试不存在"——
    否则一条编译错误会变 40 条假报错，把真正的原因埋掉。
    """
    env_file = os.environ.get("MATIA_TEST_LIST")
    if env_file and pathlib.Path(env_file).exists():
        return set(TEST_RE.findall(read(pathlib.Path(env_file)))), ""
    last = "无输出"
    for _attempt in (1, 2):  # 并发构建/加锁时重试一次
        try:
            out = subprocess.run(
                ["cargo", "test", "--workspace", "--all-features", "--", "--list"],
                cwd=ROOT, capture_output=True, text=True, timeout=600,
            )
        except (FileNotFoundError, subprocess.TimeoutExpired) as exc:
            return set(), f"cargo test --list 无法执行：{exc}"
        names = set(TEST_RE.findall(out.stdout))
        if out.returncode == 0 and names:
            return names, ""
        lines = [ln for ln in (out.stderr or out.stdout).splitlines() if ln.strip()]
        last = f"rc={out.returncode}：" + (" / ".join(lines[:2]) if lines else "无输出")
    return set(), last


available, why = available_tests()
if why:
    fail(f"无法枚举测试（G4/G5 引用无法核对）：{why}")
for r in rules:
    cited = sorted(set(TEST_RE.findall(r["check"])))
    if "G4" in r["markers"] and not cited:
        fail(f"{r['id']} 标了 G4 却没点名任何测试（点不出测试的 G4 等于没有门）")
    if available:
        for t in cited:
            if t not in available:
                fail(f"{r['id']} 引用的测试不存在：{t}（cargo test --list 里没有）")

# ---------------------------------------------------------------- E. REVIEW / PR
pr = read(PR_TEMPLATE)
if not pr:
    fail("缺少 .github/pull_request_template.md")

pr_checks = {m.group(1): norm(m.group(2)) for m in re.finditer(r"^- \[ \] (STD-[A-Z]\d{2}) (.+)$", pr, re.M)}
declared_checks: dict[str, str] = {}
for fname in declared:
    text = read(STD_DIR / fname)
    for m in re.finditer(r"^- \[ \] (STD-[A-Z]\d{2}) (.+)$", text, re.M):
        declared_checks[m.group(1)] = norm(m.group(2))

for r in rules:
    if "REVIEW" in r["markers"]:
        rid = r["id"]
        if rid not in pr_checks:
            fail(f"{rid} 标了 REVIEW 但 PR 模板里没有 `- [ ] {rid} …` 勾选项")
        if rid not in declared_checks:
            fail(f"{rid} 标了 REVIEW 但族文件没有给出勾选文案（§PR 模板勾选文案）")
        elif rid in pr_checks and pr_checks[rid] != declared_checks[rid]:
            fail(
                f"{rid} 的勾选文案与 PR 模板不一致：\n"
                f"      族文件：{declared_checks[rid]}\n"
                f"      PR 模板：{pr_checks[rid]}"
            )
for rid in sorted(set(declared_checks) - {r["id"] for r in rules if "REVIEW" in r["markers"]}):
    fail(f"族文件给了 {rid} 的勾选文案，但规则表里没有这条 REVIEW 规则（幽灵勾选项）")
for rid in sorted(set(pr_checks) - set(declared_checks)):
    fail(f"PR 模板里的 {rid} 勾选项在族文件里找不到对应条文（悬空勾选）")

# ---------------------------------------------------------------- F. DOC 对齐
def strip_fences(text: str) -> str:
    return FENCE_RE.sub(lambda m: "\n" * m.group(0).count("\n"), text)


# F0 检查方式表 = 脚本接受的标记集合（不许发明脚本里没有的手段）
indexed_markers = set(re.findall(r"^\|\s*`\[(\w+)\]`", index_text, re.M))
for m in sorted(set(ALLOWED_MARKERS) - indexed_markers):
    fail(f"标记 [{m}] 在脚本里可用，但 00-index.md §2 的检查方式表没有列出它（规范不可读）")
for m in sorted(indexed_markers - set(ALLOWED_MARKERS)):
    fail(f"00-index.md §2 声明了 [{m}]，但 tools/check-standards.py 不认识它（等于没有检查）")

# F1 索引总览表 = 六族并集
fam_order = {prefix: i for i, (_n, prefix, _s, _f) in enumerate(families)}


def rule_rows() -> str:
    rows = sorted(rules, key=lambda r: (fam_order.get(r["family"], 99), int(r["id"][5:])))
    out = ["| 编号 | 等级 | 规则摘要 | 检查 |", "|---|---|---|---|"]
    for r in rows:
        summary = re.sub(r"\s+", " ", r["rule"].replace("`", "").replace("**", "")).strip()
        summary = summary.replace("|", "／")
        if len(summary) > 46:
            summary = summary[:46] + "…"
        check = r["check"].replace("|", "／")
        out.append(f"| {r['id']} | {r['level']} | {summary} | {check} |")
    return "\n".join(out)


BEGIN, END = "<!-- BEGIN rule-table -->", "<!-- END rule-table -->"
if BEGIN not in index_text or END not in index_text:
    fail(f"00-index.md 缺少生成块标记 {BEGIN} / {END}（总览表必须机器生成）")
else:
    generated = f"{BEGIN}\n{rule_rows()}\n{END}"
    current = index_text[index_text.index(BEGIN) : index_text.index(END) + len(END)]
    if BLESS:
        INDEX.write_text(index_text.replace(current, generated), encoding="utf-8")
        print(f"已重写 00-index.md 总览表：{len(rules)} 条规则")
    elif generated != current:
        fail("00-index.md 的总览表与六个族文件不一致（手改了？跑 --bless 重新生成）")

# F2 ADR 五段
ADR_PARTS = ("背景", "选项", "决定", "后果", "推翻")
for adr in sorted(ADR_DIR.glob("*.md")):
    body = read(adr)
    missing = [p for p in ADR_PARTS if p not in body]
    if missing:
        fail(f"{adr.relative_to(ROOT)} 缺少 ADR 必备段落：{'、'.join(missing)}")

# F3 台账编号连续
td_nums = sorted(int(n) for n in re.findall(r"^## TD-(\d+)$", read(TECH_DEBT), re.M))
if td_nums:
    for a, b in zip(td_nums, td_nums[1:]):
        if b != a + 1:
            fail(f"docs/tech-debt.md 台账编号断号：TD-{a:02d} → TD-{b:02d}（编号只增不删）")

# F4 docs/dev 路径引用可解析（跳过代码块：代码块里的路径是示例）
PATH_RE = re.compile(
    r"(?<![\w/`])((?:docs|tools|scripts|crates|spec|assets|baselines)/[\w./-]+"
    r"\.(?:md|py|sh|toml|lock|otf|yaml|yml))"
)
for md in sorted(STD_DIR.parent.rglob("*.md")):
    body = strip_fences(read(md))
    for m in PATH_RE.finditer(body):
        target = m.group(1)
        if any(x in target for x in ("*", "NNNN", "YYYY", "XXXX", "<", ">")):
            continue
        if not (ROOT / target).exists():
            fail(f"{md.relative_to(ROOT)} 引用了不存在的路径：{target}（改名要同步引用）")

# F5 交付切片表
delivery = read(DELIVERY)
if delivery:
    rows = {}
    for line in delivery.splitlines():
        m = re.match(r"^\|\s*\**(S[1-5])[^|]*\|", line)
        if m:
            cells = [c.strip() for c in line.strip().strip("|").split("|")]
            rows.setdefault(m.group(1), cells)
    for s in ("S1", "S2", "S3", "S4", "S5"):
        if s not in rows:
            fail(f"06-delivery.md 的切片表缺 {s} 行（S1–S5 是交付基线）")
            continue
        cells = rows[s]
        if len(cells) < 5:
            fail(f"06-delivery.md 切片表 {s} 行列数不足（需要 交付物/验收人/验收动作/现状）")
            continue
        if not cells[2] or not cells[3]:
            fail(f"06-delivery.md 切片表 {s} 行缺验收人或验收动作（没有外部动作就不是交付物）")
    if "S2" in rows and "不是交付物" not in " ".join(rows["S2"]):
        fail("06-delivery.md 的 S2 行必须标注（S2 是 S3 的中间件，不是交付物）")

# F6 PR 模板：五必答 + 门禁段
for required in ("改了哪个不变量", "G1 fmt", "G8 性能"):
    if required not in pr:
        fail(f"PR 模板缺少“{required}”（五必答 / 8 道门自检）")

# F7 废弃必须留痕
src_has_deprecated = any(
    "#[deprecated" in read(p)
    for p in (ROOT / "crates").rglob("*.rs")
    if "target" not in p.parts
)
changelog = read(CHANGELOG)
if "# [Unreleased]" not in changelog and "## [Unreleased]" not in changelog:
    fail("CHANGELOG.md 缺少 [Unreleased] 段（版本矩阵与废弃流程都以它为入口）")
if src_has_deprecated and "Deprecated" not in changelog:
    fail("代码里有 #[deprecated]，但 CHANGELOG 没有 Deprecated 段（废弃三步第 1 步）")

# ---------------------------------------------------------------- 结论
print(f"规范自检：{len(rules)} 条规则 / {len(declared)} 个族文件 / 已实现测试 {len(available)} 个")
if BLESS:
    print("（--bless：已重写总览表，其余检查不再重复执行）")
if fails:
    print(f"❌ {len(fails)} 项问题")
    for f in fails:
        for line in f.splitlines():
            print("  ❌", line.strip())
    sys.exit(1)
print("✅ 族文件齐全、检查方式可落地、G2b/G4 引用真实、REVIEW 已进 PR 模板、文档对齐")
