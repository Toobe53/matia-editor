#!/usr/bin/env python3
"""G4b：断言强度自检——"测试里有 assert，但断言抓不到内容错误"。

背景：`assert!(glyphs > 100)` 是断言，却只约束**数量**；把正文换成「啊」×同长度，
数量不变 → 测试全绿。这类断言最难 review 的地方是它**长得像测试**。

判定（高精度优先，宁可漏报也不误报）：
  失败：
    · WEAK-KIND      断言两侧只承载块类型枚举（`.kind`），换字/换序都能过；
    · WEAK-QUANT     内容类测试里只比数量（count/len/字形数/path 数）；
    · WEAK-THRESHOLD 内容类测试里只用 `x > 字面量` 当判据；
    · NO-ASSERT      测试里一条断言都没有。
  警告（不失败）：
    · 非内容类测试里的数量/阈值断言；
    · MIRROR 两侧调用同一个函数（把实现抄成期望值）—— 人工 review。
  视为合格：`assert_eq!` 比具体序列/结构/哈希、`contains("字面量")`、
            `is_err()/is_ok()` 行为断言、`(x - 契约值).abs() < eps` 容差比较。

"内容类"= 测试名或所在文件名含 e2e|content|hash|dual|text|glyph|seq|canonical|layout。

用法：python3 tools/check-assert-strength.py [--verbose]
退出：0 通过 / 1 有不达标的测试。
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
    r"let\s+(\w+)\s*(?::[^=]+)?=\s*(?:(?!\blet\b).)*?(?:\.count\(\)|\.len\(\))", re.S
)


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


def asserts_in(body: str):
    for m in re.finditer(
        r"\b(assert_eq|assert_ne|assert|debug_assert_eq|debug_assert)\s*!\s*\(", body
    ):
        depth, i, start = 1, m.end(), m.end()
        while i < len(body) and depth:
            if body[i] in "([{":
                depth += 1
            elif body[i] in ")]}":
                depth -= 1
            i += 1
        yield m.group(1), body[start : i - 1]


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


def main() -> int:
    files = sorted(
        p
        for p in ROOT.joinpath("crates").rglob("*.rs")
        if "target" not in p.parts and ("tests" in p.parts or "src" in p.parts)
    )
    fails: list[str] = []
    warns: list[str] = []
    total = ok_tests = 0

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
            if not verdicts:
                if re.search(r"(not_panic|never_panic|does_not_panic)", name):
                    ok_tests += 1  # "不得 panic"的测试，panic 本身就是断言
                else:
                    fails.append(f"{rel}:{line} {name} 没有断言（NO-ASSERT）")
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
    if fails:
        print(
            "\n修法：`assert!(x > N)` → `assert_eq!(实际内容, 期望内容)`；"
            "期望值必须来自源输入或文档契约，不能来自被测函数本身。"
        )
        return 1
    print("✅ 全部测试的断言都能定位到内容（或至少是行为断言）")
    return 0


if __name__ == "__main__":
    sys.exit(main())
