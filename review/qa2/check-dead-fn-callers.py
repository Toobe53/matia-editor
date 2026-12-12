#!/usr/bin/env python3
"""G2b R7：`pub fn` 没有任何**生产**调用者（死代码 / 未接线功能）。

为什么需要它：`page/` 曾有 5 个 pub fn + 6 条测试全绿，但 0 个生产调用者——
功能不存在，测试却在证明它"正确"。G4（cargo test）看不见这件事。

与 rustc 的分工（两者都要，不能只留一个）：
  · rustc：把内部模块改成 `pub(crate) mod` 后，`-D warnings` 会精确报出
    "function `paginate` is never used"（零误报，但只能看见 crate 内）。
  · 本脚本：补 rustc 看不见的那类——**只被 `tests/` 或 `#[cfg(test)]` 调用**的
    `pub` API。这正是"6 条测试全绿 + 0 生产调用者"的形态。

误报处理：tools/dead-code-allowlist.txt
  每行 `函数名<TAB>TD 编号<TAB>理由`；TD 编号必须在 docs/tech-debt.md 里存在，
  否则本脚本失败（**禁止用白名单洗白**：允许"欠债"，不允许"假装没欠"）。
  另：allowlist 条目若已出现生产调用者，脚本也会失败（防止白名单变成僵尸）。
"""
from __future__ import annotations

import re
import sys
import pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
CRATES = ROOT / "crates"
ALLOW = ROOT / "tools" / "dead-code-allowlist.txt"
TECH_DEBT = ROOT / "docs" / "tech-debt.md"

# 只扫生产代码：crates/<name>/src/**（不含 tests/ benches/ examples/）
def prod_files() -> list[pathlib.Path]:
    return [
        p
        for p in CRATES.rglob("*.rs")
        if "src" in p.relative_to(CRATES).parts
        and "target" not in p.parts
        and p.name != "build.rs"
    ]


def strip_comments_and_strings(src: str) -> str:
    """单遍状态机：去注释/字符串/字符字面量。

    两个必须踩对的坑：
      · `"http://..."` 里的 `//` 不是注释 —— 先识别字符串再去注释（否则会吃掉大段代码）；
      · `FontRef<'_>` 里的 `'` 不是字符字面量 —— 只有 `'x'` / `'\\n'` 才按字面量跳过。
    """
    out: list[str] = []
    i, n = 0, len(src)
    while i < n:
        c = src[i]
        if c == "/" and i + 1 < n and src[i + 1] == "/":
            j = src.find("\n", i)
            i = n if j < 0 else j
        elif c == "/" and i + 1 < n and src[i + 1] == "*":
            j = src.find("*/", i + 2)
            i = n if j < 0 else j + 2
        elif c == '"':
            i += 1
            while i < n:
                if src[i] == "\\":
                    i += 2
                    continue
                if src[i] == '"':
                    i += 1
                    break
                i += 1
        elif c == "'":
            m = re.match(r"'(?:\\.|[^'\\])'", src[i : i + 4])
            if m:
                i += m.end()
            else:
                out.append(c)
                i += 1
        else:
            out.append(c)
            i += 1
    return "".join(out)


def blank_span(s: str, start: int, end: int) -> str:
    return s[:start] + " " * (end - start) + s[end:]


def strip_cfg_test(src: str) -> str:
    """删掉所有 `#[cfg(test)]` 项（含其函数体/模块体），支持属性后带其它属性。"""
    while True:
        m = re.search(r"#\[cfg\(test\)\]", src)
        if not m:
            return src
        # 从属性开始找下一个 `{`，配对大括号（模块/函数都能处理）
        j = src.find("{", m.end())
        semi = src.find(";", m.end())
        if j < 0 or (0 <= semi < j):
            # 形如 #[cfg(test)] use foo::Bar;  —— 删到分号
            end = semi + 1 if semi >= 0 else m.end()
            src = blank_span(src, m.start(), end)
            continue
        depth, k = 0, j
        while k < len(src):
            if src[k] == "{":
                depth += 1
            elif src[k] == "}":
                depth -= 1
                if depth == 0:
                    k += 1
                    break
            k += 1
        src = blank_span(src, m.start(), k)


DEF_RE = re.compile(r"\bpub\s+(?:const\s+|async\s+|unsafe\s+)*fn\s+([a-z_][a-z0-9_]*)")


def fn_body_span(src: str, def_start: int) -> tuple[int, int]:
    """定义处 → (签名起点, 函数体结束)。找不到体就返回到分号。"""
    j = src.find("{", def_start)
    semi = src.find(";", def_start)
    if j < 0 or (0 <= semi < j):
        return def_start, (semi + 1 if semi >= 0 else def_start)
    depth, k = 0, j
    while k < len(src):
        if src[k] == "{":
            depth += 1
        elif src[k] == "}":
            depth -= 1
            if depth == 0:
                return def_start, k + 1
        k += 1
    return def_start, len(src)


def load_allowlist() -> tuple[dict[str, tuple[str, str]], list[str]]:
    """返回 ({name: (td, reason)}, 错误列表)。格式：`name<TAB>TD-nn<TAB>理由`。"""
    entries: dict[str, tuple[str, str]] = {}
    errors: list[str] = []
    if not ALLOW.exists():
        return entries, errors
    for ln, raw in enumerate(ALLOW.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        m = re.match(r"^(\S+)\s+(TD-\d{2})\s+(\S.*)$", line)
        if not m:
            errors.append(
                f"{ALLOW.name}:{ln} 格式应为 `函数名<TAB>TD-编号<TAB>理由`，实际：{raw!r}"
            )
            continue
        name, td, reason = m.group(1), m.group(2), m.group(3).strip()
        if not re.fullmatch(r"TD-\d{2}", td):
            errors.append(f"{ALLOW.name}:{ln} TD 编号非法：{td!r}（形如 TD-01）")
            continue
        entries[name] = (td, reason)
    return entries, errors


def main() -> int:
    allow, errors = load_allowlist()
    debt_text = TECH_DEBT.read_text(encoding="utf-8") if TECH_DEBT.exists() else ""
    for name, (td, _reason) in allow.items():
        if td not in debt_text:
            errors.append(f"allowlist 里的 {name} 引用了 {td}，但 docs/tech-debt.md 里没有 {td}")

    prod = {p: strip_cfg_test(strip_comments_and_strings(p.read_text(encoding="utf-8"))) for p in prod_files()}
    # 先收集所有定义，再逐一把"定义+函数体"挖掉，剩下的才算调用点
    defs: list[tuple[pathlib.Path, str, int, int]] = []
    for p, text in prod.items():
        for m in DEF_RE.finditer(text):
            s, e = fn_body_span(text, m.start())
            defs.append((p, m.group(1), s, e))

    dead, stale = [], []
    for p, name, s, e in defs:
        uses = 0
        for p2, t2 in prod.items():
            body = blank_span(t2, s, e) if p2 == p else t2
            if name in allow:
                uses += 0  # 白名单条目仍统计调用，用来看是否变成僵尸
            uses += len(re.findall(rf"\b{name}\b", body))
        if uses == 0:
            dead.append((str(p.relative_to(ROOT)), name))
        elif name in allow:
            stale.append((name, allow[name][0]))

    dead_allowed = [d for d in dead if d[1] in allow]
    dead_real = [d for d in dead if d[1] not in allow]

    print(f"R7 死代码检查：生产代码 {len(prod)} 个文件，{len(defs)} 个 pub fn")
    print(f"  无生产调用者：{len(dead)}（其中已挂账 {len(dead_allowed)}，未挂账 {len(dead_real)}）")
    for f, n in dead_real:
        print(f"  ❌ 未挂账死代码 {f}: pub fn {n}")
    for f, n in dead_allowed:
        td, reason = allow[n]
        print(f"  ⚠ 已挂账 {n}（{td}：{reason}）← {f}")
    for name, td in stale:
        errors.append(f"allowlist 的 {name}（{td}）已有生产调用者，请删掉这条白名单")
    for e in errors:
        print(f"  ❌ {e}")

    if dead_real or errors:
        print("\n修法：接上生产调用者；或写进 tools/dead-code-allowlist.txt（`名<TAB>TD-nn<TAB>理由`）")
        print("     并在 docs/tech-debt.md 补对应的 TD 条目。")
        return 1
    print("✅ R7 通过：无未挂账死代码")
    return 0


if __name__ == "__main__":
    sys.exit(main())
