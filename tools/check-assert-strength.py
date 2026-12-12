#!/usr/bin/env python3
"""G4b：断言强度自检——"测试里有 assert，但断言抓不到内容错误"。

背景：`assert!(glyphs > 100)` 是断言，却只约束**数量**；把正文换成「啊」×同长度，
数量不变 → 测试全绿。这类断言最难 review 的地方是它**长得像测试**。

两遍检查：
  第一遍（按测试函数）：
    失败：
      · WEAK-KIND      断言两侧只承载块类型枚举（`.kind`），换字/换序都能过；
      · WEAK-QUANT     内容类测试里只比数量（count/len/字形数/path 数）；
      · WEAK-THRESHOLD 内容类测试里只用 `x > 字面量` 当判据；
      · NO-ASSERT      测试里一条断言都没有。
    警告（不失败）：
      · 非内容类测试里的数量/阈值断言；
      · MIRROR 两侧调用同一个函数（把实现抄成期望值）—— 人工 review。
  第二遍（按 `docs/verify/*.verify.md` 条目，交叉比对 `tools/verify-manifest.lock`）：
      清单里每一个条目对应的测试，至少要有一条**非弱**断言（判定为 OK 的断言）。
      只有弱断言的条目 = 这条不变量实际上没被验证，只是被"碰过"。
      输出：`❌ 条目 X 的测试 Y 只有弱断言`。
      "不得 panic" 类测试（名字含 not_panic / never_panic / does_not_panic）豁免：
      panic 本身就是断言。

视为合格：`assert_eq!` 比具体序列/结构/哈希、`contains("字面量")`、
            `is_err()/is_ok()` 行为断言、`(x - 契约值).abs() < eps` 容差比较。
            proptest 的 `prop_assert!` / `prop_assert_eq!` 与 `assert*` 同等对待。

"内容类"= 测试名或所在文件名含 e2e|content|hash|dual|text|glyph|seq|canonical|layout。

用法：python3 tools/check-assert-strength.py [--verbose]
退出：0 通过 / 1 有不达标的测试或条目。
"""
from __future__ import annotations

import re
import sys
import pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
VERBOSE = "--verbose" in sys.argv

QUANT = re.compile(r"(?:\.len\(\)|\.count\(\)|\bcount\b|\bglyphs\b|\bpaths\b|\bnum\b|\bsize\b)$")
CONTENT_HINT = re.compile(r"(e2e|content|hash|dual|text|glyph|seq|canonical|layout)", re.I)
HASHY = re.compile(r"(fnv|sha256|digest|content_hash|block_hash|checksum)", re.I)
KIND_VAR = re.compile(r"let\s+(\w+)\s*(?::[^=]+)?=[^;]*?\.kind\b", re.S)
QUANT_VAR = re.compile(
    r"let\s+(\w+)\s*(?::[^=;]+)?=\s*(?:(?!\blet\b)[^;])*?(?:\.count\(\)|\.len\(\))", re.S
)
PANIC_FREE = re.compile(r"(not_panic|never_panic|does_not_panic)")
# 清单条目：`- [ ] 说明（test_xxx）`
ENTRY = re.compile(
    r"^[ \t]*[-*][ \t]*\[[ xX]\][ \t]*(.+?)[ \t]*[（(][ \t]*(test_[a-z0-9_]+)[ \t]*[）)]",
    re.M,
)
MANIFEST = ROOT / "tools" / "verify-manifest.lock"


def _block_end(src: str, open_brace: int) -> int:
    """从 `src[open_brace] == '{'` 开始配对，返回该块的结束下标（含 `}`）。"""
    depth, i = 0, open_brace
    while i < len(src):
        if src[i] == "{":
            depth += 1
        elif src[i] == "}":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return len(src) - 1


def prop_test_fns(path: pathlib.Path):
    """`proptest!` 宏里的 `fn test_xxx(...)`。

    这些函数体没有 `#[test]` 属性（属性由宏生成），所以 `test_fns` 看不见它们；
    但它们跑的是真断言（`prop_assert*`），漏掉它们等于漏掉整个属性测试层。
    """
    src = path.read_text(encoding="utf-8")
    for m in re.finditer(r"\bproptest!\s*\{", src):
        macro_open = m.end() - 1
        macro_close = _block_end(src, macro_open)
        sub = src[macro_open:macro_close]
        for fm in re.finditer(r"\bfn\s+(test_\w+)\s*\(", sub):
            # 参数括号配对 → 之后的第一个 `{` 是函数体
            pd, j = 1, fm.end()
            while j < len(sub) and pd:
                if sub[j] == "(":
                    pd += 1
                elif sub[j] == ")":
                    pd -= 1
                j += 1
            try:
                body_open = sub.index("{", j)
            except ValueError:
                continue
            body_close = _block_end(sub, body_open)
            line = src[:macro_open].count("\n") + sub[: fm.start()].count("\n") + 1
            yield fm.group(1), sub[body_open + 1 : body_close], line


def test_fns(path: pathlib.Path):
    src = path.read_text(encoding="utf-8")
    pat = re.compile(
        r"#\[test\]\s*(?:\n\s*#\[[^\]]*\]\s*)*fn\s+(\w+)\s*\([^)]*\)\s*(?:->[^{]+)?\{"
    )
    for m in pat.finditer(src):
        depth, i = 0, m.end() - 1
        while i < len(src):
            if src[i] == "{":
                depth += 1
            elif src[i] == "}":
                depth -= 1
                if depth == 0:
                    i += 1
                    break
            i += 1
        yield m.group(1), src[m.end() : i - 1], src[: m.start()].count("\n") + 1
    yield from prop_test_fns(path)


def asserts_in(body: str):
    # proptest 的 prop_assert* 与 assert* 同义（失败即缩例并 panic）；统一归一化成 assert*
    for m in re.finditer(
        r"\b(prop_assert|prop_assert_eq|prop_assert_ne"
        r"|assert_eq|assert_ne|assert|debug_assert_eq|debug_assert)\s*!\s*\(",
        body,
    ):
        depth, i, start = 1, m.end(), m.end()
        while i < len(body) and depth:
            if body[i] in "([{":
                depth += 1
            elif body[i] in ")]}":
                depth -= 1
            i += 1
        macro = m.group(1)
        if macro.startswith("prop_"):
            macro = macro[len("prop_") :]
        yield macro, body[start : i - 1]


def split_args(argtext: str):
    parts, depth, cur = [], 0, []
    for c in argtext:
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        if c == "," and depth == 0:
            parts.append("".join(cur))
            cur = []
            continue
        cur.append(c)
    parts.append("".join(cur))
    if len(parts) == 1:
        return parts[0].strip(), "", ""
    return parts[0].strip(), parts[1].strip(), ",".join(parts[2:]).strip()


def classify(macro: str, args: str, env: dict[str, str]):
    a, b, _msg = split_args(args)
    one = " ".join(a.split())
    two = " ".join(b.split())
    if macro in ("assert_eq", "assert_ne", "debug_assert_eq"):
        if a and a == b:
            return "MIRROR", "两侧表达式完全相同（恒真）"
        for side in (a, b):
            k = env.get(side.strip())
            if k == "kind":
                return "WEAK-KIND", f"{side.strip()} 来自 `.kind`（只比类型枚举）"
            if k == "quant":
                return "WEAK-QUANT", f"{side.strip()} 是数量（count/len）"
        if HASHY.search(a + b):
            return "OK", "比内容哈希"
        if (QUANT.search(a) and b.strip() == "0") or (QUANT.search(b) and a.strip() == "0"):
            return "OK", "不变量断言（计数必须为 0）"
        if QUANT.search(a) and QUANT.search(b):
            return "WEAK-QUANT", "量词对量词（数量相等 ≠ 内容正确）"
        if re.search(r"\.kind\b", a + b):
            return "WEAK-KIND", "只比较块类型枚举"
        return "OK", "等式比较具体值"
    if re.search(r"\.(contains|starts_with|ends_with)\s*\(\s*\"", a) or re.search(
        r"\.(contains|starts_with|ends_with)\s*\(\s*\"", b
    ):
        return "OK", "断言具体字符串内容"
    if re.search(r"\.(is_err|is_ok|is_empty|is_some|is_none)\s*\(\s*\)", a):
        return "OK", "断言行为/存在性"
    if re.search(r"\.abs\(\)\s*[<>]=?\s*[0-9.eE-]+", a):
        return "OK", "与契约数值的容差比较"
    if HASHY.search(a + b):
        return "OK", "比内容哈希"
    if re.search(r"[<>]=?\s*-?\d+", a) or re.search(r"[<>]=?\s*-?\d+", b):
        return "WEAK-THRESHOLD", f"阈值断言（{one[:40]}；不约束内容）"
    if a.strip() in ("true", "false"):
        return "WEAK-THRESHOLD", "布尔字面量"
    return "OK", f"行为断言（{one[:40]}）"


def manifest_entries():
    """`docs/verify/*.verify.md` 里的条目 → (test 名, 条目说明, 文件相对路径)。"""
    out = []
    for md in sorted(ROOT.joinpath("docs/verify").glob("*.verify.md")):
        rel = md.relative_to(ROOT).as_posix()
        for m in ENTRY.finditer(md.read_text(encoding="utf-8")):
            out.append((m.group(2).strip(), m.group(1).strip(), rel))
    return out


def load_known_missing() -> set:
    """台账里的测试名（xfail-strict：由 check-known-missing.sh 保证它不会被滥用）。"""
    import pathlib
    p = pathlib.Path(__file__).resolve().parent / "known-missing.txt"
    out = set()
    if p.exists():
        for line in p.read_text(encoding="utf-8").splitlines():
            if not line.strip() or line.lstrip().startswith("#"):
                continue
            out.add(line.split("\t")[0].strip())
    return out


KNOWN_MISSING = load_known_missing()


def lock_entries():
    """清单锁 → (test 名, 文件相对路径)。"""
    if not MANIFEST.exists():
        return None
    out = set()
    for ln in MANIFEST.read_text(encoding="utf-8").splitlines():
        parts = ln.strip().split("\t")
        if len(parts) == 2 and parts[0]:
            out.add((parts[0], parts[1]))
    return out


def check_manifest(per_test: dict) -> tuple[list[str], int]:
    """第二遍：每个清单条目对应的测试必须至少有一条**非弱**断言。

    为什么需要这一遍：第一遍只保证"测试里的断言不弱"，但清单条目可能指着
    一个只有弱断言的测试——于是"这条不变量已验证"这句话是空的。
    清单锁（tools/verify-manifest.lock）回答"哪些条目必须被验证"，
    第一遍的判定结果回答"它的断言够不够强"，两者交叉比对才有意义。
    """
    lock = lock_entries()
    if lock is None:
        return [f"缺少 tools/verify-manifest.lock（先跑 bash tools/check-verify-manifest.sh --bless）"], 0
    entries = manifest_entries()
    if not entries:
        return ["docs/verify/*.verify.md 里解析不到任何条目（格式应为 `- [ ] 说明（test_xxx）`）"], 0

    by_key = {(t, rel): desc for t, desc, rel in entries}
    fails: list[str] = []
    weak = 0
    checked = 0

    # 锁里有、清单里没有 → 锁/清单不同步（删条目的信号，G5b 之外再兜一层）
    for test, rel in sorted(lock - set(by_key)):
        fails.append(f"清单锁里的 {test}（{rel}）在 docs/verify 里找不到对应条目")

    for test, desc, rel in entries:
        checked += 1
        info = per_test.get(test)
        if info is None:
            if test in KNOWN_MISSING:
                continue   # 已知未实现（台账），由 check-known-missing.sh 管其严格性
            fails.append(f"❌ 条目 {desc} 的测试 {test} 在源码里找不到")
            continue
        if info["strong"]:
            continue
        if PANIC_FREE.search(test):
            continue  # "不得 panic"类：panic 本身就是断言
        weak += 1
        fails.append(f"❌ 条目 {desc} 的测试 {test} 只有弱断言（{info['where']}）")
    return fails, checked


def main() -> int:
    files = sorted(
        p
        for p in ROOT.joinpath("crates").rglob("*.rs")
        if "target" not in p.parts and ("tests" in p.parts or "src" in p.parts)
    )
    fails: list[str] = []
    warns: list[str] = []
    total = ok_tests = 0
    # 测试名 → 是否至少有一条非弱断言（供第二遍按清单条目交叉比对）
    per_test: dict[str, dict] = {}

    for f in files:
        rel = str(f.relative_to(ROOT))
        is_content_file = bool(CONTENT_HINT.search(rel))
        for name, body, line in test_fns(f):
            total += 1
            env: dict[str, str] = {}
            for m in KIND_VAR.finditer(body):
                env[m.group(1)] = "kind"
            for m in QUANT_VAR.finditer(body):
                env.setdefault(m.group(1), "quant")
            verdicts = [(classify(m, a, env), f"{m}!({a})") for m, a in asserts_in(body)]
            strong = any(not kv[0][0].startswith("WEAK") for kv in verdicts)
            if not verdicts:
                if PANIC_FREE.search(name):
                    ok_tests += 1  # "不得 panic"的测试，panic 本身就是断言
                    strong = True
                else:
                    fails.append(f"{rel}:{line} {name} 没有断言（NO-ASSERT）")
            per_test.setdefault(
                name, {"strong": strong, "where": f"{rel}:{line}"}
            )
            if not verdicts:
                continue
            content = is_content_file or bool(CONTENT_HINT.search(name))
            bad = [kv for kv in verdicts if kv[0][0].startswith("WEAK")]
            kind_bad = [kv for kv in bad if kv[0][0] == "WEAK-KIND"]
            if kind_bad:
                (cls, why), text = kind_bad[0]
                fails.append(f"{rel}:{line} {name} {cls}：{why}｜{ ' '.join(text.split())[:90] }")
            elif content and [k for k in bad if k[0][0] == "WEAK-THRESHOLD"]:
                (cls, why), text = bad[0]
                fails.append(
                    f"{rel}:{line} {name} 内容类测试只有 {cls}：{why}｜{ ' '.join(text.split())[:90] }"
                )
            else:
                ok_tests += 1
                for (cls, why), text in bad:
                    warns.append(f"{rel}:{line} {name} {cls}：{why}")
            if VERBOSE:
                for (cls, why), text in verdicts:
                    print(f"    [{cls}] {rel}:{line} {name}: {' '.join(text.split())[:100]}")

    print(f"断言强度自检：{total} 个测试，{ok_tests} 个达标，{len(fails)} 个不达标")
    for w in warns:
        print(f"  ⚠ {w}")
    for x in fails:
        print(f"  ❌ {x}")

    manifest_fails, checked = check_manifest(per_test)
    print(
        f"清单条目断言强度：{checked} 条条目（锁 {len(lock_entries() or [])} 项），"
        f"{len(manifest_fails)} 条不达标"
    )
    for x in manifest_fails:
        print(f"  {x}" if x.startswith("❌") else f"  ❌ {x}")

    if fails:
        print(
            "\n修法：`assert!(x > N)` → `assert_eq!(实际内容, 期望内容)`；"
            "期望值必须来自源输入或文档契约，不能来自被测函数本身。"
        )
    if manifest_fails:
        print(
            "\n修法：清单条目对应的测试至少要有一条内容/行为断言"
            "（`assert_eq!` 具体值、`contains(\"字面量\")`、`is_err()`、"
            "`within_ratio`/容差比较）；只有 `len()`/重复计数/阈值的断言等于没验证这条不变量。"
        )
    if fails or manifest_fails:
        return 1
    print("✅ 全部测试的断言都能定位到内容（或至少是行为断言）")
    print("✅ 全部清单条目都至少有一条非弱断言")
    return 0


if __name__ == "__main__":
    sys.exit(main())
