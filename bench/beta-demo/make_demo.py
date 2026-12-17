#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""生成 `bench/beta-demo/demo.mta` —— **内测演示文档**（H-15 五域接线 demo）。

内容刻意只用到**引擎真正支持**的东西，保证 `matia build` 能一次导出
PDF / SVG / HTML / player / interactions 五种产物，同时把五域演示串起来：

| 域 | 在 demo 里怎么出现 |
|---|---|
| 图像 | `Figure` 节点 + `resources/figs/demo-figure.png`（纯标准库现画，可复现） |
| 图形 | 第二张 `Figure` 引用定点矢量资源 `resources/figs/demo-vector.mvec` |
| 动画 | `.mta` 内的 `anim/source.json`（`matia.anim/1`，由 `web/player/player.html` 提取） |
| 交互 | 时间轴中的点击动作，随 `.mdeck` 的 `interactions.json` 发布 |
| 插件 | `examples/plugins/heading-prefix` 示例插件（单独演示，见 README） |

`manifest.json` 的 `features_required` 只声明引擎**真的能排**的特性（当前 = 8 项
`SUPPORTED_FEATURES`）；demo 用到 `figure`、`header-footer` 两项。

容器生成方式与 `bench/a10-minimal/make_book.py`、`bench/v1-acceptance/make_book.py`
一致：只用 python3 标准库 `zipfile`，固定时间戳 + STORE，字节可复现。

用法：
    python3 bench/beta-demo/make_demo.py            # 写 demo.mta + anim.json
    python3 bench/beta-demo/make_demo.py --stdout    # 只打印统计，不写盘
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
OUT = os.path.join(HERE, "demo.mta")
ANIM_OUT = os.path.join(HERE, "anim.json")
PLAYER_HTML = os.path.join(HERE, "..", "..", "web", "player", "player.html")

#: 固定时间戳（zip 条目 date_time；改动它 = 全部产物字节变化，别随手改）
FIXED_TIME = (2026, 12, 17, 0, 0, 0)

INK = (28, 38, 64)
ACCENT = (89, 103, 178)
ACCENT2 = (83, 203, 176)
LIGHT = (232, 236, 246)
WHITE = (255, 255, 255)


# ---------------------------------------------------------------- PNG 绘制
def _png(width, height, pixel):
    """最小 PNG 编码器：RGB8、filter=None、zlib 压缩级别 9。"""
    raw = bytearray()
    for y in range(height):
        raw.append(0)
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


def fig_bars():
    """演示示意图：卡片底 + 5 根柱子 + 坐标轴（图形域的形状感）。

    逻辑画布 600×360，按 2× 最近邻放大到 1200×720（保持硬边）。纯函数逐像素可复现。
    """
    w, h = 600, 360

    def px(x, y):
        # 版心外框卡片
        if 20 <= x < w - 20 and 20 <= y < h - 20:
            if x in (20, w - 21) or y in (20, h - 21):
                return INK
            # 坐标轴
            if y == 300 and 60 <= x < w - 60:
                return INK
            if x == 60 and 60 <= y <= 300:
                return INK
            # 5 根柱子（高度递增）
            for i, top in enumerate((250, 215, 175, 135, 90)):
                bx = 90 + i * 90
                if bx <= x < bx + 54 and top <= y < 300:
                    return ACCENT if i % 2 == 0 else ACCENT2
            # 柱子背后的浅色参考线
            if 60 <= x < w - 60 and y in (120, 160, 200, 240):
                return LIGHT
            return WHITE
        return WHITE

    return _png(1200, 720, lambda x, y: px(x * w // 1200, y * h // 720))


def vector_bars():
    """180 × 100 pt，局部坐标 y 向上，单位 1/1000 pt。"""
    def rectangle(x, y, w, h):
        a, b, c, d = x * 1000, y * 1000, (x + w) * 1000, (y + h) * 1000
        return f"M {a} {b} L {c} {b} L {c} {d} L {a} {d} Z"

    paths = [rectangle(4, 4, 172, 2), rectangle(4, 4, 2, 92)]
    paths.extend(rectangle(16 + i * 33, 6, 19, h) for i, h in enumerate((23, 36, 49, 62, 75)))
    return ("MATIA-VECTOR-1 180000 100000\n" + "\n".join(paths) + "\n").encode("ascii")


# ---------------------------------------------------------------- 语义树
BLOCKS = [
    (1, "Matia 内测演示：五域走通"),
    (0, "这份文档是给内测用户看的演示样张。它用一份 .mta 源文件，一次导出 PDF、SVG、HTML、演示播放页与交互定义五种产物，用来确认「内核自研、插件为灵魂」这条主线在当前版本真的走得通。"),
    (0, "文档内嵌一张 PNG 图和一张定点矢量柱形图，两张图与图注一起排版。同目录下的 anim.json 保存演示动画的时间轴与交互定义（matia.anim/1），演示播放页可以直接在断网的浏览器里打开。"),
    (0, "交互定义（interactions.json）由 matia build 与文档一起导出，播放页左侧的上一页/下一页按钮来自播放器外壳，不是文档内容。插件示例见 examples/plugins/heading-prefix：它通过宿主 API 修改文档，不做任何越权操作。"),
    (1, "怎么看这份 demo"),
    (0, "先在仓库根目录运行 python3 bench/beta-demo/make_demo.py 重新生成 demo.mta，再运行 bash bench/beta-demo/build.sh 一次导出全部产物到 out/beta/。具体命令和内测包位置见同目录的 README.md。"),
    (0, "这份 demo 刻意不使用表格、目录、交叉引用、脚注等尚未全部接入演示形态的节点：manifest.json 的 features_required 只写引擎真的排得出来的特性，宁可小而全绿，也不做大而假绿。"),
]


def esc(text):
    """与 `Node::to_canonical` 一致的转义（顺序：反斜杠 → 制表符 → 换行）。"""
    return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n")


def build():
    """返回 (canonical, node_count, kinds)。节点父关系用 canonical 下标。"""
    nodes = []  # (id, kind, parent_idx|None, text, hl|None)

    def add(kind, parent, text="", hl=None):
        idx = len(nodes)
        prefix = {
            "Document": "doc",
            "Section": "sec",
            "Heading": "h",
            "Paragraph": "par",
            "Figure": "fig",
            "FigureCaption": "figcap",
        }[kind]
        nodes.append(("%s-%04d" % (prefix, idx + 1), kind, parent, text, hl))
        return idx

    root = add("Document", None)
    section = add("Section", root)
    for lvl, text in BLOCKS:
        if lvl == 0:
            add("Paragraph", section, text)
        else:
            add("Heading", section, text, hl=lvl)
    figure = add("Figure", section, "figs/demo-figure.png")
    add("FigureCaption", figure, "位图示例：内嵌 PNG 柱形图")
    vector = add("Figure", section, "figs/demo-vector.mvec")
    add("FigureCaption", vector, "矢量示例：定点路径组成的柱形图")

    lines = ["format_version\t4\n"]
    for (nid, kind, parent, text, hl) in nodes:
        p = "-" if parent is None else str(parent)
        line = "%s\t%s\t%s\t0\t%s" % (nid, kind, p, esc(text))
        if hl is not None:
            line += "\thl=%d" % hl
        lines.append(line + "\n")
    kinds = {}
    for n in nodes:
        kinds[n[1]] = kinds.get(n[1], 0) + 1
    return "".join(lines), len(nodes), kinds


def manifest(node_count):
    return json.dumps(
        {
            "format_version": 4,
            "engine_version": "0.1.0",
            "created": "2026-12-17T00:00:00Z",
            "modified": "2026-12-17T00:00:00Z",
            "title": "Matia 内测演示：五域走通",
            "author": "Matia",
            "template": "jiaofu-a4-math",
            "encrypted": False,
            # 只声明引擎真正支持的特性（SUPPORTED_FEATURES 的 8 项里 demo 用到 2 项）
            "features_required": ["figure", "header-footer"],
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


def extract_anim():
    """从参考播放页内嵌的 `matia.anim/1` 样例提取 anim.json（保证可播放）。"""
    with open(PLAYER_HTML, encoding="utf-8") as f:
        html = f.read()
    marker = '<script id="animation" type="application/json">'
    start = html.index(marker) + len(marker)
    end = html.index("</script>", start)
    data = html[start:end].strip()
    obj = json.loads(data)  # 校验是合法 JSON，再统一格式写回
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, indent=2) + "\n"


def main(argv):
    canonical, node_count, kinds = build()
    canonical = canonical.encode("utf-8")
    png = fig_bars()
    anim = extract_anim().encode("utf-8")
    entries = [
        ("manifest.json", manifest(node_count).encode("utf-8")),
        ("content.canonical", canonical),
        ("resources/figs/demo-figure.png", png),
        ("resources/figs/demo-vector.mvec", vector_bars()),
        ("anim/source.json", anim),
    ]
    checksums = "".join(
        f"{hashlib.sha256(data).hexdigest()}  {len(data):8d}  {name}\n"
        for name, data in entries
    )
    entries.insert(2, ("meta/checksums.txt", checksums.encode("utf-8")))
    blob = zip_bytes(entries)

    print(
        "节点数 %d（%s），canonical %d 字节，PNG %d 字节，zip %d 字节，anim.json %d 字节"
        % (
            node_count,
            "，".join("%s %d" % (k, v) for k, v in sorted(kinds.items())),
            len(canonical),
            len(png),
            len(blob),
            len(anim),
        )
    )
    if "--stdout" not in argv:
        with open(OUT, "wb") as f:
            f.write(blob)
        with open(ANIM_OUT, "wb") as f:
            f.write(anim)
        print("已写出 %s / %s" % (OUT, ANIM_OUT))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
