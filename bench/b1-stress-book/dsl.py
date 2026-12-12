#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""B1 压力书的块级 DSL。

内容模块只产出纯数据（dict），由 `build_book.py` 翻译成 `.mta` 的三份条目：
`content.canonical`（当前 CLI 可读的 v3 TSV）、`content.json`（spec §3 的最终形态，
带 props）、`manifest.json`。

设计约束（与 docs/mta-spec.md v3 对齐）：
- 每个节点必须有唯一 `id`（前缀-4 位序号）与 `text`（v3 起必需，容器为空串）；
- `content.canonical` 只有 5 列：`id \\t kind \\t parent \\t unknown \\t text`，
  装不下 props，因此 props 只进 `content.json`；
- 边界标记一律写成 `<!-- B1:<id> -->`，附在**真正体现该边界的节点文本尾部**，
  保证 `grep` 能定位，且不留空壳段落。

块类型一览
----------
h1/h2/h3     标题（props.level = 1/2/3）
p            正文段落；`fn=[...]` 挂脚注；`m=[...]` 挂边界标记
eq           块级公式（props.display=True、props.number）
tab          表格（head/rows/note/rowspan/cell_props）
fig          图（subs=[(子图号, 子题注)]）
sec          节（props.columns/page_size/header/start_parity）
toc          三级目录条目（props.level/target/page）
figlist      插图目录条目
tablist      表格目录条目
idx          索引条目
exs          习题集（body=[ex])
ex           单题
future       未知类型节点（unknown=1，验证 spec §3 硬规则 1）
"""

# --- 页面与分页 -------------------------------------------------------------
# 分页类边界：目录、页眉、章起页、孤寡行、标题沉底
# --- 表格 -------------------------------------------------------------------
# --- 图与题注 ---------------------------------------------------------------
# --- 公式 -------------------------------------------------------------------
# --- 中英混排与标点 ---------------------------------------------------------
# --- 交叉引用 ---------------------------------------------------------------
# --- 结构边界 ---------------------------------------------------------------
# --- 双栏 -------------------------------------------------------------------

#: CHECKLIST 每一类边界 → 该边界在正文中至少要出现几次（任务 A-08：每类 ≥2）。
#: 键就是 `<!-- B1:<键> -->` 里的 `<键>`。
MARKERS = {
    # 页面与分页（CHECKLIST §页面与分页 5 条）
    "toc-3level": "三级目录（章/节/小节），页码由 layout 回填",
    "header-odd-even": "奇偶页页眉不同（奇数页=章名，偶数页=书名）",
    "chapter-odd-start": "章从奇数页开始（含插入空白页）",
    "widow-orphan": "段落跨页：孤行/寡行阈值",
    "heading-page-bottom": "标题落在页底 → 强制推下页",
    # 表格（CHECKLIST §表格 4 条，第一条拆成 3 行档位）
    "table-span-3": "跨页表（3 行），表头重复",
    "table-span-10": "跨页表（10 行），表头重复",
    "table-span-30": "跨页表（30 行），表头重复",
    "table-rowspan-break": "rowspan 跨越分页断点（续格重建）",
    "table-empty-cell": "空单元格",
    "table-long-cell": "超长单元格（含换行）",
    "table-note": "表注（注：……）在表下方",
    # 图与题注（CHECKLIST §图与题注 3 条）
    "figure-page-bottom": "图在页底，题注不得与图分离",
    "figure-list": "插图目录条目完整",
    "figure-subfig": "多子图 a/b/c 各带子题注",
    # 公式（CHECKLIST §公式 4 条）
    "math-inline": "行内公式（分式/上下标/希腊字母）",
    "math-block": "块级公式（矩阵/cases/积分）",
    "math-lineheight": "行内含公式的行高不被 depth 撑大",
    "math-eqref": "公式编号 + 交叉引用（见式 (3-2)）",
    # 中英混排与标点（CHECKLIST §中英混排与标点 4 条）
    "punct-dense": "中文段落 30 处以上标点（挤压与避头尾）",
    "cjk-latin-mix": "中英混排段落（数字、英文缩写、单位）",
    "long-word-url": "超长英文单词 / URL（验证预切）",
    "punct-consecutive": "连续标点（。」、（注））",
    # 交叉引用与编号（CHECKLIST §交叉引用与编号 2 条）
    "xref-figure": "图编号 + 引用（见图 2-3）",
    "xref-table": "表编号 + 引用（见表 3-1）",
    "xref-eq": "式编号 + 引用（见式 (3-2)）",
    "xref-chapter": "章编号 + 引用（见第 4 章）",
    "xref-section": "节编号 + 引用（见 §5.2）",
    "xref-clean": "全书 0 悬空引用（matia verify 检查项 5）",
    # 结构边界（CHECKLIST §结构边界 4 条）
    "struct-empty-section": "空章节（只有标题没有正文）",
    "struct-single-line-page": "整页只有一行",
    "struct-footer-folio-footnote": "页脚 + 页码 + 脚注三者同页",
    "struct-footnote-10": "同页 10 条脚注（脚注区溢出策略）",
    # 双栏（CHECKLIST §双栏 3 条）
    "col-switch-2": "单栏切双栏",
    "col-switch-1": "双栏切单栏",
    "col-span-figure": "双栏下的跨栏图",
}


def _b(k, **kw):
    d = {"k": k}
    d.update(kw)
    return d


def H1(text, m=None, **props):
    return _b("h1", t=text, m=m or [], p=props)


def H2(text, m=None, **props):
    return _b("h2", t=text, m=m or [], p=props)


def H3(text, m=None, **props):
    return _b("h3", t=text, m=m or [], p=props)


def P(text, m=None, fn=None, **props):
    return _b("p", t=text, m=m or [], fn=fn or [], p=props)


def EQ(tex, num=None, m=None):
    """块级公式。`tex` 用 LaTeX 记法（排版器未实现前原样存放）。"""
    return _b("eq", t=tex, num=num, m=m or ["math-block"])


def TAB(cap, head, rows, note=None, m=None, rowspan=None, cell_props=None, **props):
    """表格。`rowspan` 用 {(行号, 列号): 跨行数}；`cell_props` 覆盖单元格属性。"""
    return _b(
        "tab",
        cap=cap,
        head=head,
        rows=rows,
        note=note,
        m=m or [],
        rowspan=rowspan or {},
        cell_props=cell_props or {},
        p=props,
    )


def FIG(cap, subs=None, m=None, **props):
    return _b("fig", cap=cap, subs=subs or [], m=m or [], p=props)


def SEC(body, m=None, **props):
    return _b("sec", body=body, m=m or [], p=props)


def TOC(text, level, target, m=None):
    return _b("toc", t=text, lvl=level, target=target, m=m or [])


def FIGLIST(text, target, m=None):
    return _b("figlist", t=text, target=target, m=m or [])


def TABLIST(text, target, m=None):
    return _b("tablist", t=text, target=target, m=m or [])


def IDX(text, m=None):
    return _b("idx", t=text, m=m or [])


def EXS(text, body, m=None):
    return _b("exs", t=text, body=body, m=m or [])


def EX(text, num=None, m=None):
    return _b("ex", t=text, num=num, m=m or [])


def FUTURE(kind, text, m=None):
    """未知类型节点（`unknown=1`）：验证「未知 type 原样保留」。"""
    return _b("future", kind=kind, t=text, m=m or [])
