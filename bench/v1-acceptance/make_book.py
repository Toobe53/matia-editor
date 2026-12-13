#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""生成 `bench/v1-acceptance/book.mta` —— **v1 验收样张**（外部审查 P1④）。

目标：一份 **≥20 页**的中文教材章节，覆盖 v1 已落地的语义节点与导出能力：

| 特性 | 语义树形态 | 本文件里的位置 |
|---|---|---|
| 标题 / 章编号 | `Heading` + canonical 第 6 列 `hl=1/2`（v4 props） | 全章 |
| 中英混排段落 | `Paragraph` | 全章 |
| 三线表（跨页表头） | `Table > TableRow > TableCell`（首行自动表头） | §1.3 `表 1-1`（60 行） |
| 图 + 图题 | `Figure`（text = 资源名）+ `FigureCaption` | 14 幅 |
| 表题 | `TableCaption`（紧邻在 `Table` 之前） | 表 1-1 / 表 1-2 |
| 目录 | `TOC`（条目来自全部标题，页码两 pass 回填） | 章首 |
| 插图目录 | `FigureList` | 章首 |
| 脚注 | `FootnoteRef`（行内槽位）+ `Footnote`（注文） | §1.5 |
| 交叉引用 | `CrossRef`（text = 目标节点 id；图/表/章） | §1.3/§1.5 |
| 页码节点 | `PageNumber` | 章末 |
| 页眉页脚 | **不经内容树**：导出时 `matia build --headers` | verify.sh |

为什么不用 `bench/a10-minimal` 的做法（只写 `features_required` 空）：
A-10 验的是「语义树 → layout → PDF」这条最小主路径，故意把表格/图/目录挡在门外；
本验收文档验的是**反方向**——把已接通的节点全部放进去，看它们能不能一起排出来。
两者的共同纪律是同一份：`manifest.json` 的 `features_required` **只声明引擎真正支持的
特性**（当前 `SUPPORTED_FEATURES` = R-56① 登记的 8 项，见 `crates/matia-core/src/doc/mod.rs`），否则 `matia build` 必须按 TD-12 拒绝
打开（MT-1005）——那不是失败，是规范要求的诚实。

容器生成方式与 `bench/a10-minimal/make_book.py`、`bench/b1-stress-book/build_book.py`
一致：只用 python3 标准库 `zipfile`，**固定时间戳 + STORE**，字节可复现。

用法：
    python3 bench/v1-acceptance/make_book.py            # 写 book.mta
    python3 bench/v1-acceptance/make_book.py --stdout    # 只打印统计，不写盘
"""

import hashlib
import io
import json
import os
import struct
import sys
import zipfile
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "book.mta")
sys.path.insert(0, HERE)

import content  # noqa: E402  （同目录的数据模块；只产出块列表）

#: 固定时间戳（zip 条目 date_time；改动它 = 全部产物字节变化，别随手改）
FIXED_TIME = (2026, 12, 14, 0, 0, 0)

#: 节点类型 → id 前缀（`前缀-4 位序号`，与 b1/a10 的约定一致）
PREFIX = {
    "Document": "doc",
    "Section": "sec",
    "Heading": "h",
    "Paragraph": "par",
    "Span": "t",
    "CrossRef": "xref",
    "FootnoteRef": "fnref",
    "Footnote": "fn",
    "Figure": "fig",
    "FigureCaption": "figcap",
    "Table": "tab",
    "TableRow": "trow",
    "TableCell": "tcell",
    "TableCaption": "tcap",
    "TOC": "toc",
    "FigureList": "figlist",
    "PageNumber": "pgnum",
}

# ---------------------------------------------------------------- PNG 绘制
#
# 全部图都用标准库现画（无 Pillow、无外部资源）。规则：
# - 画布固定 800×500，RGB8；
# - 每个像素由纯函数 `pixel(x, y)` 决定 → 同一份源码逐字节同产物；
# - 输出 PNG 的 zlib 压缩级别固定为 9，保证可复现。


#: 图片输出尺寸（像素）。96 dpi 换算：1400 px ≈ 370 pt 宽，接近 A4 版心宽 453 pt 的
#: 八成——教材插图通常占满版心宽度，太小反而不像真实版面。
OUT_W, OUT_H = 1400, 875


def _png_scaled(pixel, logical_w=800, logical_h=500):
    """把 800×500 的逻辑画布**最近邻**放大到 [`OUT_W`]×[`OUT_H`]。

    示意图是硬边线条，最近邻放大不会引入插值模糊；同时保持"像素 → 源函数"的
    纯函数映射，产物逐字节可复现。
    """

    def scaled(x, y):
        return pixel(x * logical_w // OUT_W, y * logical_h // OUT_H)

    return _png(OUT_W, OUT_H, scaled)


def _png(width, height, pixel):
    """最小 PNG 编码器：RGB8、filter=None、zlib 压缩级别 9。"""
    raw = bytearray()
    for y in range(height):
        raw.append(0)  # filter type 0 = None
        for x in range(width):
            r, g, b = pixel(x, y)
            raw.extend((r, g, b))

    def chunk(tag, data):
        out = struct.pack(">I", len(data)) + tag + data
        return out + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


WHITE = (255, 255, 255)
INK = (36, 36, 36)
GRAY = (120, 120, 120)
LIGHT = (210, 210, 210)
ACCENT = (60, 96, 160)


def _rect(pixel_fn, x0, y0, x1, y1, color):
    """在像素函数里叠加一个矩形（inline 变体：返回新的像素函数）。"""
    def px(x, y):
        if x0 <= x < x1 and y0 <= y < y1:
            return color
        return pixel_fn(x, y)

    return px


def _canvas(w=800, h=500):
    return w, h, (lambda x, y: WHITE)


def fig_banxin():
    """版心 + 基线网格：外框、竖参考线、等距横线。"""
    w, h = 800, 500

    def px(x, y):
        if (20 <= x < w - 20) and (20 <= y < h - 20):
            if x in (20, w - 21) or y in (20, h - 21):
                return INK  # 版心外框
            if (y - 20) % 27 == 0:
                return LIGHT  # 基线
            if (x - 20) % 64 == 0:
                return (235, 235, 235)  # 竖参考线
            return WHITE
        return WHITE

    return _png_scaled(px, w, h)


def fig_grid():
    """16px 辅助网格：检查图片缩放的取整误差。"""
    w, h = 800, 500

    def px(x, y):
        if x % 16 == 0 and y % 16 == 0:
            return GRAY
        if x % 16 == 0 or y % 16 == 0:
            return LIGHT
        if x % 64 == 0 and y % 64 == 0:
            return INK
        return WHITE

    return _png_scaled(px, w, h)


def fig_linebreak():
    """断行示意：行框 + 候选切点 + 被禁则拒绝的点。"""
    w, h = 800, 500

    def px(x, y):
        if y in (120, 240, 360) and 40 <= x < w - 40:
            return INK  # 三行行框
        for i in range(1, 15):
            cx = 40 + i * 52
            if y in (240, 360) and abs(x - cx) <= 3:
                return ACCENT  # 候选切点
        for i in range(4, 15, 3):
            cx = 40 + i * 52
            if y in (120,) and abs(x - cx) <= 3:
                return (200, 60, 60)  # 禁则拒绝
        return WHITE

    return _png_scaled(px, w, h)


def fig_justify():
    """两端对齐：字块 + 字间胶（灰色间隔）。"""
    w, h = 800, 500

    def px(x, y):
        row = (y - 80) // 60
        if 0 <= row < 5:
            top = 80 + row * 60
            if top <= y < top + 26:
                col = (x - 60) // 34
                if 0 <= col < 20:
                    off = 60 + col * 34
                    if off <= x < off + 28:
                        return INK if col < 10 else GRAY
        return WHITE

    return _png_scaled(px, w, h)


def fig_table_rule():
    """三线表：顶线 / 表头下线 / 底线 + 列参考线。"""
    w, h = 800, 500

    def px(x, y):
        if 60 <= x < w - 60:
            if y in (100, 160, 420):
                return INK  # 三条线
        if 60 <= x < w - 60 and 160 < y < 420 and x % 160 == 60:
            return LIGHT  # 列分隔参考
        if 60 <= x < w - 60 and y in (130, 190, 250, 310, 370):
            return (240, 240, 240)  # 行参考
        return WHITE

    return _png_scaled(px, w, h)


def fig_figure_flow():
    """图 + 题注作为整体参与分页：图框在上、题注条在下。"""
    w, h = 800, 500

    def px(x, y):
        if 140 <= x < 660 and 70 <= y < 330:
            if x in (140, 659) or y in (70, 329):
                return INK
            return (245, 245, 250)
        if 200 <= x < 600 and (372 <= y < 384 or 398 <= y < 410):
            return GRAY  # 两行题注
        if y == 452:
            return LIGHT  # 页底
        return WHITE

    return _png_scaled(px, w, h)


def fig_figure_list():
    """图目录：一条目一行（标签 + 题注 + 右对齐页码）。"""
    w, h = 800, 500

    def px(x, y):
        row = (y - 70) // 52
        if 0 <= row < 7:
            top = 70 + row * 52
            if top <= y < top + 18:
                if 70 <= x < 130:
                    return ACCENT  # 图标签
                if 150 <= x < 560:
                    return INK if (x - 150) % 3 else GRAY  # 题注文字
                if 690 <= x < 730:
                    return INK  # 页码
        return WHITE

    return _png_scaled(px, w, h)


def fig_crossref():
    """交叉引用：先编号、后替换（三个对象框指向同一标签表）。"""
    w, h = 800, 500

    def px(x, y):
        boxes = [(80, 120, 240, 220), (80, 300, 240, 400), (560, 210, 720, 310)]
        for (x0, y0, x1, y1) in boxes:
            if x0 <= x < x1 and y0 <= y < y1:
                if x in (x0, x1 - 1) or y in (y0, y1 - 1):
                    return INK
                return (240, 244, 250)
        if 240 <= x < 560 and 165 <= y < 175:
            return GRAY  # 编号表横条
        if 240 <= x < 560 and 245 <= y < 255:
            return GRAY
        if 240 <= x < 560 and 345 <= y < 355:
            return GRAY
        return WHITE

    return _png_scaled(px, w, h)


def fig_mixed_width():
    """中英混排：宽块（汉字）/ 窄块（拉丁字母）交替 + 边界窄胶。"""
    w, h = 800, 500

    def px(x, y):
        row = (y - 90) // 70
        if 0 <= row < 4:
            top = 90 + row * 70
            if top <= y < top + 30:
                i = 0
                cx = 70
                while cx < 730:
                    wide = (i % 3) != 1
                    bw = 30 if wide else 16
                    if cx <= x < cx + bw:
                        return INK if wide else ACCENT
                    cx += bw + (6 if wide else 10)
                    i += 1
        return WHITE

    return _png_scaled(px, w, h)


def fig_punct_compress():
    """连续标点挤压：三点一组的间隔逐渐收窄。"""
    w, h = 800, 500

    def px(x, y):
        for group in range(6):
            gx = 80 + group * 120
            for k in range(3):
                cx = gx + k * (18 + group * 2)
                if (x - cx) ** 2 + (y - 250) ** 2 <= 8 * 8:
                    return INK
        return WHITE

    return _png_scaled(px, w, h)


def fig_furniture():
    """页眉页脚：版心 + 页眉条 + 页脚条（只追加页面元素）。"""
    w, h = 800, 500

    def px(x, y):
        if 40 <= x < w - 40 and 40 <= y < 460:
            if x in (40, w - 41) or y in (40, 459):
                return LIGHT
        if 300 <= x < 500 and 62 <= y < 74:
            return ACCENT  # 页眉
        if (y == 424) and 40 <= x < w - 40:
            return LIGHT  # 页脚基线
        if 380 <= x < 420 and 430 <= y < 442:
            return INK  # 页脚页码
        return WHITE

    return _png_scaled(px, w, h)


def fig_summary():
    """全章判据一览：九宫格小方块。"""
    w, h = 800, 500

    def px(x, y):
        for r in range(3):
            for c in range(3):
                x0 = 90 + c * 220
                y0 = 70 + r * 140
                if x0 <= x < x0 + 160 and y0 <= y < y0 + 90:
                    if x in (x0, x0 + 159) or y in (y0, y0 + 89):
                        return INK
                    if (x - x0) % 12 < 6 and (y - y0) % 12 < 6:
                        return (225, 228, 236)
        return WHITE

    return _png_scaled(px, w, h)


def fig_exercise():
    """习题复算路径：产物 → 提取 → 判据 的三段式流程。"""
    w, h = 800, 500

    def px(x, y):
        # 三个流程框 + 连接箭头
        boxes = [(30, 200, 250, 300), (300, 200, 520, 300), (570, 200, 790, 300)]
        for (x0, y0, x1, y1) in boxes:
            if x0 <= x < x1 and y0 <= y < y1:
                if x in (x0, x1 - 1) or y in (y0, y1 - 1):
                    return INK
                return (242, 245, 250)
        for cx in (250, 520):
            if cx <= x < cx + 50 and 245 <= y < 255:
                return ACCENT
        # 下方判据刻度
        for k in range(8):
            bx = 90 + k * 85
            if bx <= x < bx + 40 and 380 <= y < 396:
                return GRAY if k % 2 else INK
        return WHITE

    return _png_scaled(px, w, h)


def fig_roadmap():
    """从语义树 → 排版 → 三格式：三段带箭头的路线图。"""
    w, h = 800, 500

    def px(x, y):
        stages = [(60, 120, 240, 300), (320, 120, 500, 300), (580, 120, 760, 300)]
        for (x0, y0, x1, y1) in stages:
            if x0 <= x < x1 and y0 <= y < y1:
                if x in (x0, x1 - 1) or y in (y0, y1 - 1):
                    return INK
                if (x - x0) % 20 < 10 and (y - y0) % 20 < 10:
                    return (230, 235, 244)
        for cx in (240, 500):
            if cx <= x < cx + 80 and 205 <= y < 215:
                return ACCENT
        # 右侧三个小方块：PDF / SVG / HTML
        for k in range(3):
            y0 = 350 + k * 40
            if 620 <= x < 740 and y0 <= y < y0 + 24:
                if x in (620, 739) or y in (y0, y0 + 23):
                    return INK
        return WHITE

    return _png_scaled(px, w, h)


#: 资源名 → PNG 字节（资源名前缀 `resources/` 进容器；`Figure.text` 用的就是相对名）
PNGS = {
    "figs/banxin.png": fig_banxin(),
    "figs/grid.png": fig_grid(),
    "figs/linebreak.png": fig_linebreak(),
    "figs/justify.png": fig_justify(),
    "figs/table-rule.png": fig_table_rule(),
    "figs/figure-flow.png": fig_figure_flow(),
    "figs/figure-list.png": fig_figure_list(),
    "figs/crossref.png": fig_crossref(),
    "figs/mixed-width.png": fig_mixed_width(),
    "figs/punct-compress.png": fig_punct_compress(),
    "figs/furniture.png": fig_furniture(),
    "figs/summary.png": fig_summary(),
    "figs/exercise.png": fig_exercise(),
    "figs/roadmap.png": fig_roadmap(),
}

# ---------------------------------------------------------------- 语义树


def esc(text):
    """与 `Node::to_canonical` 一致的转义（顺序：反斜杠 → 制表符 → 换行）。"""
    return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n")


class Emitter:
    """扁平节点列表（父节点用下标）→ canonical 文本 + content.json 语义树。"""

    def __init__(self):
        self.nodes = []
        self.seq = 0
        #: 语义角色 → 节点 id（CrossRef 目标用；内容模块只写 `REF:fig1` 这类占位）
        self.ids = {}

    def add(self, kind, parent, text="", hl=None, role=None):
        self.seq += 1
        node_id = "%s-%04d" % (PREFIX[kind], self.seq)
        index = len(self.nodes)
        self.nodes.append(
            {"id": node_id, "kind": kind, "parent": parent, "text": text, "hl": hl}
        )
        if role is not None:
            self.ids[role] = node_id
        return index

    def canonical(self):
        out = ["format_version\t4\n"]
        for n in self.nodes:
            parent = "-" if n["parent"] is None else str(n["parent"])
            line = "%s\t%s\t%s\t0\t%s" % (n["id"], n["kind"], parent, esc(n["text"]))
            if n["hl"] is not None:
                line += "\thl=%d" % n["hl"]
            out.append(line + "\n")
        return "".join(out)

    def content_json(self, root=0):
        kids = {}
        for i, n in enumerate(self.nodes):
            kids.setdefault(n["parent"], []).append(i)

        def node(i):
            n = self.nodes[i]
            obj = {"id": n["id"], "type": n["kind"], "text": n["text"]}
            if n["hl"] is not None:
                obj["props"] = {"level": n["hl"]}
            obj["children"] = [node(c) for c in kids.get(i, [])]
            return obj

        return json.dumps({"root": node(root)}, ensure_ascii=False, sort_keys=True, indent=2) + "\n"


def resolve(em, part):
    """`REF:fig1` → 目标节点 id；普通文本原样返回。"""
    if isinstance(part, str) and part.startswith("REF:"):
        role = part[4:]
        if role not in em.ids:
            raise SystemExit(
                "未知的引用角色：%s（已登记：%s）" % (role, sorted(em.ids))
            )
        return em.ids[role]
    return part


def resolve_all(em):
    """把所有 `CrossRef.text` 里的 `REF:role` 换成目标节点 id（支持前向引用）。"""
    for n in em.nodes:
        if n["kind"] == "CrossRef":
            n["text"] = resolve(em, n["text"])
    leftovers = [n for n in em.nodes if n["text"].startswith("REF:")]
    if leftovers:
        raise SystemExit("有引用未解析：%r" % [n["text"] for n in leftovers])


def emit_table(em, parent, caption, header, rows, role=None):
    """表题（上一兄弟）+ 表（3 行节点结构）。首行 = 表头，跨页重排由排版器负责。

    `role` 登记到 Emitter.ids，供 `("refp", …)` 里的 `REF:tab1` 解析成交叉引用目标。
    """
    em.add("TableCaption", parent, caption)
    table = em.add("Table", parent, "", role=role)
    head_row = em.add("TableRow", table, "")
    for cell in header:
        em.add("TableCell", head_row, cell)
    for row in rows:
        row_idx = em.add("TableRow", table, "")
        for cell in row:
            em.add("TableCell", row_idx, cell)
    return table


def emit_figure(em, parent, resource, caption, role):
    figure = em.add("Figure", parent, resource, role=role)
    em.add("FigureCaption", figure, caption)
    return figure


def build_tree():
    """把 content.BLOCKS 翻译成节点；返回 Emitter。

    canonical 的父子关系用**列表下标**（与 b1 一致）：`Document > Section > …`。
    章首两个**生成块**节点（`TOC` / `FigureList`）没有内容子节点：条目与页码由排版器
    从全文档标题/图题派生（两 pass 不动点）。
    """
    em = Emitter()
    root = em.add("Document", None)
    section = em.add("Section", root)
    # 目录与插图目录：文档顺序在章标题之前 → 分别占正文最前面的两块。
    em.add("TOC", section)
    em.add("FigureList", section)

    fig_seq = 0
    tab_seq = 0
    heading_seq = [0, 0]  # 一级 / 二级标题计数，用来登记 ch1 / sec12 引用目标
    pending_notes = []  # [`fnp`]：先发正文块，块后紧跟 Footnote 节点

    def flush_notes():
        # 脚注节点挂在 Section 下（不进正文流）：note 顺序 = 文档顺序，
        # 与 FootnoteRef 的 1:1 配对由排版器的 `footnote_input` 完成。
        for note in pending_notes:
            em.add("Footnote", section, note)
        pending_notes.clear()

    blocks = content.BLOCKS
    i = 0
    while i < len(blocks):
        block = blocks[i]
        kind = block[0]
        if kind == "h1":
            flush_notes()
            heading_seq[0] += 1
            heading_seq[1] = 0
            role = "ch1" if heading_seq[0] == 1 else None
            em.add("Heading", section, block[1], hl=1, role=role)
        elif kind == "h2":
            flush_notes()
            heading_seq[1] += 1
            role = None
            if heading_seq[0] == 1 and heading_seq[1] == 2:
                role = "sec12"
            em.add("Heading", section, block[1], hl=2, role=role)
        elif kind == "p":
            flush_notes()
            em.add("Paragraph", section, block[1])
        elif kind == "fig":
            flush_notes()
            fig_seq += 1
            emit_figure(em, section, block[1], block[2], "fig%d" % fig_seq)
        elif kind == "refp":
            flush_notes()
            para = em.add("Paragraph", section, "")
            for part in block[1]:
                if isinstance(part, str) and part.startswith("REF:"):
                    # 允许**前向引用**：先写占位符，树建完后统一解析（见 resolve_all）。
                    em.add("CrossRef", para, part)
                else:
                    em.add("Span", para, part)
        elif kind == "fnp":
            flush_notes()
            para = em.add("Paragraph", section, "")
            for part in block[1]:
                if part == "FN":
                    em.add("FootnoteRef", para, "")
                else:
                    em.add("Span", para, part)
            pending_notes.append(block[2])
        elif kind == "caption":
            # 表题 + 表成对出现：内容模块用 ("caption", 题) 紧跟 ("table", 表头, 行)。
            flush_notes()
            nxt = blocks[i + 1] if i + 1 < len(blocks) else None
            if nxt is None or nxt[0] != "table":
                raise SystemExit("表题之后必须紧跟一个 table 块（位置 %d）" % i)
            tab_seq += 1
            emit_table(em, section, block[1], nxt[1], nxt[2], "tab%d" % tab_seq)
            i += 2
            continue
        elif kind == "table":
            raise SystemExit("table 块必须由前面的 caption 块成对引入（位置 %d）" % i)
        elif kind == "pgnum":
            flush_notes()
            em.add("PageNumber", section, "")
        else:
            raise SystemExit("未知块类型：%r" % (kind,))
        i += 1

    flush_notes()
    resolve_all(em)
    return em, fig_seq, tab_seq


# ---------------------------------------------------------------- 容器


def make_manifest(node_count):
    return json.dumps(
        {
            "format_version": 4,
            "engine_version": "0.1.0",
            "created": "2026-12-14T00:00:00Z",
            "modified": "2026-12-14T00:00:00Z",
            # 非空 title：`--headers` 的偶数页页眉要印书名；缺 title 时偶数页不印页眉。
            "title": "Matia v1 验收样张：排版几何基础",
            "author": "AUTHOR_NAME",
            "template": "jiaofu-a4-math",
            "encrypted": False,
            # 只声明引擎真正支持的特性（= R-56① 登记的 8 项，见
            # crates/matia-core/src/doc/mod.rs）。多声明任何一项 → MT-1005 拒绝打开。
            "features_required": [
                "table", "figure", "footnote", "toc", "figure-list",
                "crossref", "page-number", "header-footer"
            ],
            "node_count": node_count,
        },
        ensure_ascii=False,
        sort_keys=True,
        indent=2,
    ) + "\n"


def zip_bytes(entries):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_STORED) as zf:
        for name, data in entries:
            info = zipfile.ZipInfo(name, date_time=FIXED_TIME)
            info.compress_type = zipfile.ZIP_STORED
            info.create_system = 3
            info.external_attr = 0o644 << 16
            zf.writestr(info, data)
    return buf.getvalue()


def main(argv):
    em, fig_count, tab_count = build_tree()
    canonical = em.canonical()
    cjson = em.content_json()
    manifest = make_manifest(len(em.nodes))

    checks = []
    for name, data in (
        ("manifest.json", manifest),
        ("content.canonical", canonical),
        ("content.json", cjson),
    ):
        raw = data.encode("utf-8")
        checks.append("%s  %8d  %s" % (hashlib.sha256(raw).hexdigest(), len(raw), name))
    checksums = "\n".join(checks) + "\n"

    entries = [
        ("manifest.json", manifest.encode("utf-8")),
        ("content.canonical", canonical.encode("utf-8")),
        ("content.json", cjson.encode("utf-8")),
        ("meta/checksums.txt", checksums.encode("utf-8")),
    ]
    for name in sorted(PNGS):
        entries.append(("resources/" + name, PNGS[name]))
    blob = zip_bytes(entries)

    kinds = {}
    for n in em.nodes:
        kinds[n["kind"]] = kinds.get(n["kind"], 0) + 1
    chars = sum(len(n["text"]) for n in em.nodes)
    # 参考量：container 里 content.canonical 的正文规模（验收口径用）。
    print("节点数 %d，其中 Heading %d / Paragraph %d / Figure %d / Table %d"
          % (len(em.nodes), kinds.get("Heading", 0), kinds.get("Paragraph", 0),
             kinds.get("Figure", 0), kinds.get("Table", 0)))
    print("图 %d 幅、表 %d 张、脚注 %d 条、交叉引用 %d 处、资源 %d 个"
          % (fig_count, tab_count, kinds.get("Footnote", 0),
             kinds.get("CrossRef", 0), len(PNGS)))
    canonical_bytes = len(canonical.encode("utf-8"))
    print("节点 text 合计 %d 字符，canonical %d 字节（UTF-8），zip %d 字节"
          % (chars, canonical_bytes, len(blob)))
    if "--stdout" not in argv:
        with open(OUT, "wb") as f:
            f.write(blob)
        print("已写出 %s" % OUT)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
