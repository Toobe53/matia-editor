#!/usr/bin/env python3
"""检测"pub fn 无任何非测试调用者"（G2b R7）。

背景：page/ 模块曾有 6 个 pub fn、6 条测试全绿，但没有任何非测试调用者——
功能不存在却显示"已实现"。这条规则把这种情况变成红灯。

误报处理：tools/dead-code-allowlist.txt，每行 `函数名 理由`。
"""
import re, sys, pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "crates"
ALLOW = ROOT / "tools/dead-code-allowlist.txt"


def strip_cfg_test(text: str) -> str:
    """去掉 #[cfg(test)] 模块，只看生产代码。"""
    out, depth, skipping = [], 0, False
    for line in text.splitlines():
        if "#[cfg(test)]" in line:
            skipping = True
            continue
        if skipping:
            depth += line.count("{") - line.count("}")
            if depth <= 0 and "}" in line:
                skipping = False
                depth = 0
            continue
        out.append(line)
    return "\n".join(out)


def main() -> int:
    files = [p for p in SRC.rglob("*.rs") if "target" not in str(p)]
    prod = {p: strip_cfg_test(p.read_text(encoding="utf-8")) for p in files}

    allowed = {}
    if ALLOW.exists():
        for line in ALLOW.read_text(encoding="utf-8").splitlines():
            line = line.split("#")[0].strip()
            if line:
                parts = line.split(None, 1)
                allowed[parts[0]] = parts[1] if len(parts) > 1 else ""

    dead = []
    for path, text in prod.items():
        for m in re.finditer(r"pub (?:const )?fn ([a-z_][a-z0-9_]*)", text):
            name = m.group(1)
            if name in ("main", "new", "default", "fmt", "from", "id", "export"):
                continue
            # 判断是不是方法（签名里 self 为第一个参数）
            sig_tail = text[m.end():m.end() + 200]
            is_method = bool(re.match(r"\s*(?:<[^>]*>\s*)?\(\s*(?:&\s*(?:'\w+\s*)?(?:mut\s+)?self|self)\b", sig_tail))
            # 方法看 `.name(`，自由函数看裸 `name(` —— 两种语法的调用者都要算
            pat = (rf"\.\s*{name}\s*\(") if is_method else (rf"(?<![.\w]){name}\s*\(")
            uses = 0
            for p2, t2 in prod.items():
                body = (t2[: m.start()] + t2[m.end():]) if p2 == path else t2
                uses += len(re.findall(pat, body))
            if uses == 0 and name not in allowed:
                dead.append((str(path.relative_to(ROOT)), name, is_method))

    known = {(str(ALLOW.relative_to(ROOT)), k) for k in allowed}
    _ = known
    print(f"死代码检查：{len(dead)} 个 pub fn 无生产调用者")
    for f, n, is_m in dead:
        kind = "方法" if is_m else "函数"
        print(f"  ❌ {f}: pub {kind} {n}")
    if dead:
        print("\n处理方式：接上调用者，或写进 tools/dead-code-allowlist.txt（附理由与 TD 编号）")
        return 1
    print("✅ 无死代码")
    return 0


if __name__ == "__main__":
    sys.exit(main())
