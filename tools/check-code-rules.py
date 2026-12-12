#!/usr/bin/env python3
"""静态规则检查（开发规范 §5/§8/§14；ADR-0002/0006）。

检查项（命中即失败）：
  R1 core 的 line/page 目录出现 f32/f64（ADR-0002）
  R2 core 非测试代码出现 unwrap()/expect()/panic!/println!/dbg!（开发规范 §3/§4）
  R3 core/presenter/cli/i18n 出现 unsafe（P2P：应改用安全抽象；FFI 层除外）
  R4 出现 Box::leak 但同一行没有 LEAK-OK 标记
  R5 未声明 #![deny(unsafe_code)] 的库 crate（ffi 除外）
"""
import os, re, sys, glob

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
os.chdir(ROOT)

fails = []

def strip_cfg_test(src: str) -> str:
    """把 #[cfg(test)] mod tests { ... } 整块删掉（大括号配对）。"""
    out, i = [], 0
    while True:
        m = re.search(r'#\[cfg\(test\)\]', src[i:])
        if not m:
            out.append(src[i:]); break
        start = i + m.start()
        out.append(src[i:start])
        j = src.find('{', start)
        if j == -1:
            break
        depth, k = 0, j
        while k < len(src):
            if src[k] == '{': depth += 1
            elif src[k] == '}':
                depth -= 1
                if depth == 0:
                    k += 1; break
            k += 1
        i = k
    return ''.join(out)

# R1
for f in glob.glob("crates/matia-core/src/line/**/*.rs", recursive=True) + \
         glob.glob("crates/matia-core/src/page/**/*.rs", recursive=True):
    for ln, line in enumerate(open(f, encoding="utf-8"), 1):
        code = line.split("//")[0]
        if re.search(r'\bf32\b|\bf64\b', code):
            fails.append(f"R1 {f}:{ln} 出现浮点类型：{line.strip()}")

# R2
for f in glob.glob("crates/matia-core/src/**/*.rs", recursive=True):
    body = strip_cfg_test(open(f, encoding="utf-8").read())
    for pat, name in [(r'\.unwrap\(\)', 'unwrap'), (r'\.expect\(', 'expect'),
                      (r'\bpanic!', 'panic!'), (r'\bprintln!', 'println!'), (r'\bdbg!', 'dbg!')]:
        if re.search(pat, body):
            fails.append(f"R2 {f} 非测试代码出现 {name}（开发规范 §3/§4）")

# R3
for crate in ["matia-core", "matia-presenter", "matia-cli", "matia-i18n"]:
    for f in glob.glob(f"crates/{crate}/src/**/*.rs", recursive=True):
        body = strip_cfg_test(open(f, encoding="utf-8").read())
        # 去掉属性与注释行，避免把 #![deny(unsafe_code)] 本身当成违规
        body = re.sub(r'#!\[[^\]]*\]', '', body)
        body = re.sub(r'^\s*//.*$', '', body, flags=re.M)
        # 去掉字符串/字符字面量（提示文案里出现 "unsafe" 不算违规）
        body = re.sub(r'"(?:\\.|[^"\\])*"', '""', body)
        if re.search(r'\bunsafe\b', body):
            fails.append(f"R3 {f} 出现 unsafe（应改用安全抽象）")

# R4
for f in glob.glob("crates/**/*.rs", recursive=True):
    lines = open(f, encoding="utf-8").read().splitlines()
    for idx, line in enumerate(lines):
        if "Box::leak" in line:
            ctx = line + " " + (lines[idx - 1] if idx > 0 else "")
            if "LEAK-OK" not in ctx:
                fails.append(f"R4 {f}:{idx + 1} Box::leak 缺 LEAK-OK 标记")

# R6（坐标契约 docs/dev/coordinate-contract.md）：render/ 下禁止自己写 y 翻转
for f in glob.glob("crates/matia-core/src/render/**/*.rs", recursive=True):
    in_allow_fn = False
    for ln, line in enumerate(open(f, encoding="utf-8"), 1):
        if "fn to_pdf_space" in line:
            in_allow_fn = True
        elif in_allow_fn and line.startswith("}"):
            in_allow_fn = False
        if in_allow_fn:
            continue
        code = line.split("//")[0]
        # 覆盖 `h - (`, `h - y`, `height - y_down`, `page_height - y`
        if re.search(r'\b(?:y|h|height|page_height|page_h)\s*[-]\s*[\(\w]', code):
            fails.append(f"R6 {f}:{ln} render/ 内私自做 y 翻转（应调用 layout::page_point / to_pdf_space）")

# R5
for crate in ["matia-core", "matia-presenter", "matia-cli", "matia-i18n"]:
    f = f"crates/{crate}/src/lib.rs"
    if crate == "matia-cli":
        f = "crates/matia-cli/src/main.rs"
    try:
        src = open(f, encoding="utf-8").read()
    except FileNotFoundError:
        continue
    if "#![deny(unsafe_code)]" not in src:
        fails.append(f"R5 {f} 缺少 #![deny(unsafe_code)]")

print(f"静态规则检查：{'通过' if not fails else str(len(fails)) + ' 项违规'}")
for x in fails:
    print("  ❌", x)
sys.exit(1 if fails else 0)
