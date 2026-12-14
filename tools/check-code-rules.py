#!/usr/bin/env python3
"""静态规则检查（开发规范 §5/§8/§14；ADR-0002/0006）。

检查项（命中即失败）：
  R1 core 的 line/page/shape/edit 目录与 matia-graphics crate 出现 f32/f64
     （ADR-0002；shape/ 由 ADR-0018 纳入，edit/ 由 T-E9 纳入，
      matia-graphics 由 K1-b 纳入）
  R2 core 非测试代码出现 unwrap()/expect()/panic!/println!/dbg!（开发规范 §3/§4）
  R3 core/presenter/cli/i18n 出现 unsafe（P2P：应改用安全抽象；FFI 层除外）
  R4 出现 Box::leak 但同一行没有 LEAK-OK 标记
  R5 未声明 #![deny(unsafe_code)] 的库 crate（ffi 除外）
  R6 render/、edit/ 里私自做 y 翻转（docs/dev/coordinate-contract.md；edit/ 由 T-E9 纳入）
  R8 新增 pub fn 未在 tools/api-surface.txt 登记（STD-A04 / STD-A05）

**编号说明（容易踩的坑）**：规范里的 **R7 指死代码门**
（`tools/check-dead-code.py` + `tools/fixtures/r7-negative.sh`，见开发文档 §32 R1），
它是**另一个 R7 概念**。本脚本的静态规则编号因此**跳过 R7、新增项编 R8**，
避免"静态规则 R7"与"死代码门 R7"互相指错。

用法：
  python3 tools/check-code-rules.py                     # 跑 R1–R6 + R8（门禁默认行为）
  python3 tools/check-code-rules.py --gen-api-surface   # 重新生成 tools/api-surface.txt 基线
  python3 tools/check-code-rules.py --src-dir D --api-surface F   # 换扫描根/基线（负控制夹具用）
"""
import argparse, collections, fnmatch, glob, os, re, sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
os.chdir(ROOT)

API_SURFACE = os.path.join("tools", "api-surface.txt")
CONTRACT_DOC = "Matia-产品开发文档-v1.1.md"
SOURCE_ROOT = "crates"


def parse_args(argv):
    ap = argparse.ArgumentParser(
        description="Matia 静态规则检查（G2b）：R1–R6 + R8（公开面登记）")
    ap.add_argument("--gen-api-surface", action="store_true",
                    help="按当前 crates/ 重新生成 tools/api-surface.txt（R8 基线）")
    ap.add_argument("--src-dir", default=SOURCE_ROOT,
                    help=f"扫描根，默认 {SOURCE_ROOT}（负控制夹具用别的目录）")
    ap.add_argument("--api-surface", default=API_SURFACE,
                    help=f"公开面登记表，默认 {API_SURFACE}")
    return ap.parse_known_args(argv)[0]


ARGS = parse_args(sys.argv[1:])


# ------------------------------------------------------------------ 源码视图工具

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


def strip_noise(src: str) -> str:
    """把 // 与 /* */ 注释、字符串/字符字面量的**内容**替换为空格。

    保留换行（行号不变）与**引号本身**（`extern "C"` 里的 "C" 必须留着，否则
    `pub unsafe extern "C" fn` 会被匹成非法签名、整批 FFI 函数漏登记）。
    这样：
      · 文档注释里写的 "pub fn foo" 不会被当成真的公开函数（防 R8 假红）；
      · 字符串里的 `{` `}` 不会让 impl 作用域的大括号计数跑偏。
    """
    out = list(src)
    i, n = 0, len(src)
    in_str = in_char = False
    while i < n:
        c = src[i]
        if in_str:
            if c == '\\':
                out[i] = ' '
                if i + 1 < n and src[i + 1] != '\n':
                    out[i + 1] = ' '
                i += 2; continue
            if c == '"':
                in_str = False
                i += 1; continue
            if c != '\n':
                out[i] = ' '
            i += 1; continue
        if in_char:
            if c == '\\':
                out[i] = ' '
                if i + 1 < n and src[i + 1] != '\n':
                    out[i + 1] = ' '
                i += 2; continue
            if c == "'":
                in_char = False
                i += 1; continue
            if c != '\n':
                out[i] = ' '
            i += 1; continue
        if c == '"':
            in_str = True; i += 1; continue
        if c == "'":
            # 字符字面量 'a' / '\n' 才进 char 模式；生命周期 'a 不进
            if i + 2 < n and (src[i + 2] == "'" or
                              (src[i + 1] == '\\' and i + 3 < n and src[i + 3] == "'")):
                in_char = True
            i += 1; continue
        if c == '/' and i + 1 < n and src[i + 1] == '/':
            j = src.find('\n', i)
            j = n if j < 0 else j
            for k in range(i, j):
                out[k] = ' '
            i = j; continue
        if c == '/' and i + 1 < n and src[i + 1] == '*':
            depth, j = 1, i + 2
            while j < n and depth:
                if src.startswith('/*', j):
                    depth += 1; j += 2; continue
                if src.startswith('*/', j):
                    depth -= 1; j += 2; continue
                j += 1
            for k in range(i, min(j, n)):
                if out[k] != '\n':
                    out[k] = ' '
            i = j; continue
        i += 1
    return ''.join(out)


# ------------------------------------------------------------------ R8 公开面登记

# 只认带 pub 的 fn（含 pub(crate) 以外的所有形式：pub const fn / pub async fn /
# pub unsafe fn / pub extern "C" fn）；pub(crate) fn 不算公开面。
PUB_FN_RE = re.compile(
    r'\bpub(?:\s*\([^)]*\))?\s+'
    r'(?:(?:const|async|unsafe|extern\s+"[^"]*")\s+)*'
    r'fn\s+([A-Za-z_][A-Za-z0-9_]*)')
IMPL_HEAD_RE = re.compile(r'^[ \t]*(?:pub(?:\([^)]*\))?\s+)?impl\b(.*)$')

# §26 模块 → 该模块管的文件前缀（crate/相对 src 的路径）。
# 只影响 api-surface.txt 第 3 列（契约/非契约），**不参与红/绿判定**。
CONTRACT_MODULE_PREFIX = {
    "geom": ["matia-core/geom.rs"],
    "doc": ["matia-core/doc/"],
    "line": ["matia-core/line/"],
    "layout": ["matia-core/layout.rs"],
    "outline": ["matia-core/outline.rs"],
    "font": ["matia-core/font/"],
    "render": ["matia-core/render/"],
    "presenter": ["matia-presenter/"],
    "ffi": ["matia-ffi/"],
}

# §26 写 `advance_pt`、代码里叫 `advance`（docs/dev/api-narrowing-plan.md §1.4 已登记该不一致）
CONTRACT_ALIASES = {"advance": "advance_pt"}


def surface_key(path: str):
    """crates/matia-core/src/render/pdf.rs → matia-core/render/pdf.rs；不在 src/ 下返回 None。"""
    p = path.replace(os.sep, "/")
    idx = p.rfind("/src/")
    if idx < 0:
        return None
    crate = p[:idx].split("/")[-1]
    return f"{crate}/{p[idx + len('/src/'):]}"


def impl_scopes(body: str) -> dict:
    """行号 → 该行所在的顶层 impl 类型名（近似，仅供第 3 列判定契约类型）。"""
    out, depth, cur = {}, 0, None
    for idx, line in enumerate(body.splitlines(), 1):
        if depth == 0:
            m = IMPL_HEAD_RE.match(line)
            if m:
                rest = m.group(1)
                if " for " in rest:
                    rest = rest.split(" for ", 1)[1]
                ids = re.findall(r"[A-Za-z_][A-Za-z0-9_]*", rest)
                if ids:
                    cur = ids[-1]
        out[idx] = cur
        depth += line.count("{") - line.count("}")
        if cur and depth <= 0:
            cur = None
    return out


def scan_pub_fns(src_dir: str = SOURCE_ROOT):
    """扫描 src_dir 下所有 .rs（跳过 #[cfg(test)] 块），返回 (计数, 首个声明位置)。"""
    found = collections.Counter()
    where = {}
    for f in sorted(glob.glob(os.path.join(src_dir, "**", "*.rs"), recursive=True)):
        key = surface_key(f)
        if key is None:
            continue
        raw = open(f, encoding="utf-8").read()
        body = strip_cfg_test(strip_noise(raw))
        scopes = impl_scopes(body)
        for m in PUB_FN_RE.finditer(body):
            ln = body.count("\n", 0, m.start()) + 1
            k = (key, m.group(1))
            found[k] += 1
            where.setdefault(k, (f, ln, scopes.get(ln)))
    return found, where


def load_contract():
    """解析开发文档 §26 模块契约表 → {模块: {反引号里的承诺标识符}}；解析不了返回 None。"""
    try:
        text = open(CONTRACT_DOC, encoding="utf-8").read()
    except OSError:
        return None
    m = re.search(r"^##\s*26\..*?$(.*?)^##\s*27\.", text, re.S | re.M)
    if not m:
        return None
    rows = {}
    for line in m.group(1).splitlines():
        if not line.startswith("|"):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) < 2 or "对外承诺" in cells[1]:
            continue
        if set(cells[0]) <= set("- "):
            continue
        mods = [x for x in re.split(r"[/、,]", cells[0].replace("`", "")) if x]
        toks = set(re.findall(r"`([^`]+)`", cells[1]))
        for mod in mods:
            rows.setdefault(mod.strip(), set()).update(toks)
    return rows or None


def is_contract(key: str, name: str, impl_type, contract) -> bool:
    """是否 §26 表内。判据（宽 → 窄，见 docs/dev/api-narrowing-plan.md §1.2）：
    ① 名字与 §26 行内反引号标识符逐字相同（含 from_* / break_paragraph* / undo_* / matia_* 这类通配）；
    ② 名字是 §26 承诺类型的关联函数（"类型是承诺的，类型的主要方法就是承诺的"）；
    ③ 已登记的名字别名（advance ↔ advance_pt）。
    """
    if not contract:
        return False
    mods = [m for m, prefixes in CONTRACT_MODULE_PREFIX.items()
            if m in contract and any(key.startswith(p) for p in prefixes)]
    if not mods:
        return False
    toks = set()
    for m in mods:
        toks |= contract[m]
    cand = {name}
    if name in CONTRACT_ALIASES:
        cand.add(CONTRACT_ALIASES[name])
    if cand & toks:
        return True
    for t in toks:
        if "*" in t and any(fnmatch.fnmatchcase(c, t) for c in cand):
            return True
    if impl_type and impl_type in toks:
        return True
    return False


SURFACE_HEADER = """\
# tools/api-surface.txt —— 公开面登记表（G2b R8 的基线，门禁读它判"新增"）
#
# 列格式（TAB 分隔，固定 3 列；# 开头为注释）：
#   crate/文件 <TAB> pub fn 名 <TAB> 契约|非契约
#
# 第 1 列：<crate>/<相对 src 的路径>，如 matia-core/render/pdf.rs
# 第 2 列：pub fn 的函数名（pub(crate) fn 不进表；#[cfg(test)] 块不进表）
# 第 3 列：是否在开发文档 §26 模块契约表内。**仅提示，不参与红/绿判定**；
#          由脚本从 §26 反引号承诺项 + 承诺类型推导，改契约请改 §26（唯一事实源）。
#
# 生成：python3 tools/check-code-rules.py --gen-api-surface
# 规则：本表之外的 pub fn 出现（即"新增"）→ R8 红，提示登记 + CHANGELOG（STD-A04/A05）。
# 流程：改代码 → 跑 --gen-api-surface → `git diff tools/api-surface.txt` 就是公开面变更证据
#       → CHANGELOG.md 的 Changed/Added 写一段 → 一起提交。
# 注意：从本表消失（降级 pub(crate)/删除）不算红，只打提示——因为 §32 R1 的收窄
#       工作（docs/dev/api-narrowing-plan.md S2–S8）正在把 pub fn 一批批降级。
#
# 条目数：{count}
# 按 crate：{per_crate}
"""


def gen_api_surface(out_path: str = None) -> int:
    out_path = out_path or ARGS.api_surface
    contract = load_contract()
    if contract is None:
        print(f"❌ 读不到 §26 契约表（{CONTRACT_DOC}），拒绝生成第 3 列")
        return 1
    found, where = scan_pub_fns(ARGS.src_dir)
    if not found:
        print(f"❌ 在 {ARGS.src_dir} 下没有扫到任何 pub fn，检查 --src-dir")
        return 1
    per_crate = collections.Counter()
    rows, n_contract = [], 0
    for key, name in sorted(found):
        crate = key.split("/", 1)[0]
        per_crate[crate] += 1
        impl_type = where[(key, name)][2]
        flag = "契约" if is_contract(key, name, impl_type, contract) else "非契约"
        n_contract += flag == "契约"
        rows.append(f"{key}\t{name}\t{flag}")
    total = len(rows)
    header = SURFACE_HEADER.format(
        count=f"{total}（其中契约 {n_contract}，非契约 {total - n_contract}）",
        per_crate=" / ".join(f"{c} {n}" for c, n in sorted(per_crate.items())))
    os.makedirs(os.path.dirname(out_path) or ".", exist_ok=True)
    with open(out_path, "w", encoding="utf-8") as fh:
        fh.write(header)
        fh.write("\n".join(rows) + "\n")
    print(f"✅ 已写入 {out_path}：{total} 个 pub fn（契约 {n_contract} / 非契约 {total - n_contract}）")
    for c, n in sorted(per_crate.items()):
        print(f"   {c:<18} {n}")
    return 0


if ARGS.gen_api_surface:
    sys.exit(gen_api_surface())

# ---------------------------------------------------------------- R9
def check_bash32_vars() -> list[str]:
    """R9：`$VAR` 紧跟非 ASCII 时，macOS bash 3.2 会把中文并入变量名 → unbound。

    `bash -n` 看不出来，跑起来才炸，且常崩在错误处理器里（用户拿不到可操作的提示）。
    修法：写 `${VAR}`。
    """
    out = []
    for f in glob.glob("**/*.sh", recursive=True):
        if f.startswith(("target/", "out/")) or "archive/" in f:
            continue
        try:
            text = open(f, encoding="utf-8", errors="ignore").read()
        except OSError:
            continue
        for ln, line in enumerate(text.splitlines(), 1):
            if line.lstrip().startswith("#"):
                continue
            for m in re.finditer(r"\$([A-Za-z_][A-Za-z0-9_]*)(?=[^\x00-\x7F])", line):
                out.append(
                    f"R9 {f}:{ln} `{m.group(0)}` 后紧跟非 ASCII，必须写 ${{{m.group(1)}}}"
                    "（bash 3.2 会把中文并进变量名）"
                )
    return out


fails = []
infos = []

# R1
#
# 两条分支缺一不可（A-15 的负控制抓出来的）：
#   · `\bf32\b` 管**类型位置**（`let a: f32`、`x as f64`）；
#   · `\d(?:f32|f64)\b` 管**字面量后缀**（`1.0f32`、`0f64`）。
#     仅仅加 `\b` 是不够的：`1.0f32` 里 `0` 与 `f` 都是词字符，中间**没有词边界**，
#     所以 `\bf32\b` 对最常见的写法视而不见。这个洞是「注入 1.0f32 必须红」的
#     负控制当场暴露的——没有那条夹具，R1 会一直半瞎着却显示绿。
R1_FLOAT = re.compile(r'\bf32\b|\bf64\b|\d(?:f32|f64)\b')
# R1 的扫描根表（ADR-0002）。
# 加目录的判据：该目录**存长度**或**做长度换算**。`shape/` 于 T-21 加入 ——
# 它是 HarfBuzz 26.6 定点进引擎的唯一闸口（STD-A16），漏扫等于把 H2 的铁律
# 变成"只要把换算写在 shape/ 就没人管"。负控制：tools/fixtures/r1-float/run.sh
# 对表中**每个**扫描根各注入一次浮点，任何一次不红即 exit 1（新增目录自动被覆盖）。
# `edit/` 于 T-E9 加入（编辑层规格 §1.6 验收：`grep ... edit/` 必须 0 命中 f32/f64）。
# 编辑层全程跑整数坐标（L1 毫点 / L3 像素），任何浮点都意味着坐标换算破线，
# 与 line/page/shape 同罪。回归锁：r1-float/run.sh 断言表里必须有 edit（与 shape 同款）。
# `crates/matia-graphics/src` 于 K1-b 加入：图形域只做 1/1000pt 定点几何
# （节点/路径骨架用 [`Length`]，ADR-0002），出现浮点与 line/page/shape/edit 同罪。
# 回归锁：r1-float/run.sh 断言表里必须有 matia-graphics（与 shape/edit 同款）。
R1_SCAN_ROOTS = (
    "crates/matia-core/src/line",
    "crates/matia-core/src/page",
    "crates/matia-core/src/shape",
    "crates/matia-core/src/edit",
    "crates/matia-graphics/src",
)
for _r1_root in R1_SCAN_ROOTS:
    for f in sorted(glob.glob(f"{_r1_root}/**/*.rs", recursive=True)):
        for ln, line in enumerate(open(f, encoding="utf-8"), 1):
            code = line.split("//")[0]
            if R1_FLOAT.search(code):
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
        # 去掉字符串/字符字面量（提示文案里出现 "unsafe" 不算违规）。
        #
        # `\\\n` 这一支是 A-14 补的：Rust 允许**反斜杠续行**——
        #     println!("第一段 \
        #     第二段");
        # 老写法 `"\\.|[^"\\]` 里的 `.` 不匹配换行，遇到续行时字符串永不闭合，
        # 于是后面的**字符串内容**被漏成"代码"。实测后果：`print_help()` 里
        # 一句 `"…禁 unsafe…"` 被判成真代码 → R3 假红（a10 提交踩过）。
        # 显式把「反斜杠 + 换行」算进字符串内部即可。
        #
        # 已知未覆盖：Rust 的 raw 字符串（`r"…"`）里反斜杠不是转义符，
        # 若某个 raw 字符串以反斜杠结尾，本剥离仍会错判。仓内目前没有这种写法；
        # 一旦出现，应优先改写该字符串而不是把正则堆得更复杂。
        body = re.sub(r'"(?:\\.|\\\n|[^"\\])*"', '""', body)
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

# R6（坐标契约 docs/dev/coordinate-contract.md）：禁止自己写 y 翻转。
#
# T-E9 起扫描根从单个 `render/` 变成一张表（与 R1 同款：加目录必须配负控制，
# tools/fixtures/r1-float/run.sh 的 §5 往 edit/ 注入 `page_h - y` 探针证明它真扫）。
# 加 `edit/` 的依据：编辑层跑 L1/L3 坐标（editing-layer-spec §1：y 一路向下，
# 三层都不许翻转），漏扫等于把"无 y 翻转"这条不变量变成"只要写在 edit/ 就没人管"。
#
# **不加** `crates/matia-desktop/src/edit_view.rs`（spec §6.1 T-E9 原本点名要加）：
# 实测 3 处会误报 —— `p.y - page_rect.min.y`（L3→egui 的唯一比例映射 `CanvasMap`，
# spec §1.5 明确要求它存在）、`(back.x - screen.x)`、`(max.y - page_rect.max.y)`
# （后两处是坐标相等比较，不是翻转）。这不是"门放宽"，是文本判据分不清
# "减去原点"与"高度减 y"；硬扫进来只能加豁免，而豁免会让 R6 在 render/ 也变松。
# 留待把 R6 改成结构化判据（查是否调用 page_point / to_pdf_space）时再纳入。
R6_SCAN_ROOTS = (
    "crates/matia-core/src/render/**/*.rs",
    "crates/matia-core/src/edit/**/*.rs",
)
for f in (path for root in R6_SCAN_ROOTS for path in glob.glob(root, recursive=True)):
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
            # 带原文（与 R1 同款）：报错要能直接定位到是哪一行，负控制也拿它做"点名"断言
            fails.append(
                f"R6 {f}:{ln} 私自做 y 翻转（应调用 layout::page_point / to_pdf_space）：{line.strip()}")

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

# R8：新增 pub fn 必须登记公开面
#   —— 规范里的 R7 是死代码门（tools/check-dead-code.py），本脚本编号跳过 R7 用 R8。
#   判据：当前 crates/*/src/**/*.rs 的 pub fn 多重集 − tools/api-surface.txt 的多重集。
#        差集非空（=新增）即红；反向差集（=删除/降级）只提示，因为 §32 R1 收窄工作在途。
surface_path = ARGS.api_surface
pub_found, pub_where = scan_pub_fns(ARGS.src_dir)
registered = collections.Counter()
if os.path.exists(surface_path):
    for ln, line in enumerate(open(surface_path, encoding="utf-8"), 1):
        s = line.rstrip("\n")
        if not s.strip() or s.lstrip().startswith("#"):
            continue
        cols = s.split("\t")
        if len(cols) < 2 or not cols[0].strip() or not cols[1].strip():
            fails.append(f"R8 {surface_path}:{ln} 行格式错"
                         f"（应为 crate/文件<TAB>pub fn 名<TAB>契约|非契约）")
            continue
        registered[(cols[0].strip(), cols[1].strip())] += 1
else:
    fails.append(f"R8 缺少公开面基线 {surface_path}"
                 f"（先跑 python3 tools/check-code-rules.py --gen-api-surface 并提交）")

added = pub_found - registered
stale = registered - pub_found
if not pub_found:
    fails.append(f"R8 在 {ARGS.src_dir} 下没有扫到任何 pub fn"
                 f"（扫描根写错？空扫描会让 R8 永远绿）")
for key, name in sorted(added):
    f, ln, _ = pub_where[(key, name)]
    fails.append(
        f"R8 {f}:{ln} 新增 pub fn {name}（{key}）未在 {surface_path} 登记："
        f"公开面变更需登记（跑 --gen-api-surface，把 {surface_path} 的 diff 一起提交）"
        f" + 写进 CHANGELOG.md（STD-A04/A05）")
if stale:
    shown = sorted(stale)[:3]
    infos.append(
        f"R8 公开面：{len(stale)} 项已登记但代码里没有（降级/改名/删除）——"
        f"不算违规；收窄完成后跑 --gen-api-surface 刷新基线。例："
        + "、".join(f"{k}:{n}" for k, n in shown)
        + ("…" if len(stale) > len(shown) else ""))

per_crate = collections.Counter(k.split("/", 1)[0] for k, _ in registered)
stat = (f"R8 公开面：{sum(pub_found.values())} 个 pub fn，已登记 {sum(registered.values())}，"
        f"新增 {sum(added.values())}，陈旧 {sum(stale.values())}（"
        + " / ".join(f"{c} {n}" for c, n in sorted(per_crate.items())) + "）")

fails.extend(check_bash32_vars())

print(f"静态规则检查：{'通过' if not fails else str(len(fails)) + ' 项违规'}")
print("  " + stat)
for x in fails:
    print("  ❌", x)
for x in infos:
    print("  ℹ", x)
sys.exit(1 if fails else 0)
