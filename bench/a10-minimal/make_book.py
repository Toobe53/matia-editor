#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""生成 `bench/a10-minimal/book.mta` —— **A-10 验收专用的最小文档**。

为什么单独做一份，而不是复用 B1 压力书：
B1 的 manifest 声明了 `table / figure / math / toc / crossref / multicolumn` 六项，
而本版本一样都排不出来，TD-12 起 `matia build` 会**按规范拒绝打开**（MT-1005）。
那份拒绝是对的，不能为了「看到 PDF」去放宽特性门。

所以 A-10 的验收用这份：**只用段落与标题**，`manifest.json` 里
**完全不写 `features_required`**，于是特性门放行，真正走到
`Tree → layout → Registry::export(Pdf)` 这条主路径。

生成方式：只用 python3 标准库 `zipfile`，固定时间戳 + STORE，字节可复现。

用法：
    python3 bench/a10-minimal/make_book.py            # 写 book.mta
    python3 bench/a10-minimal/make_book.py --stdout    # 只打印统计
"""

import hashlib
import json
import os
import sys
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "book.mta")
TIME = (2026, 12, 11, 0, 0, 0)

#: (级别, 文本)。级别 0 = 正文段落，1..3 = 标题级别。
BLOCKS = [
    (1, "第一章　函数的连续性"),
    (0, "本章讨论一个看似简单却贯穿整个分析学的问题：当自变量无限接近某一点时，函数值是否也无限接近某个确定的值。我们把这种「可以任意接近」的性质称为连续性，并用极限的语言把它写成一副可以逐条检验的样子。"),
    (0, "先给直觉。把函数图像画在纸上，如果笔尖从头到尾没有离开过纸面，那么这条曲线对应的函数就是连续的。这个说法在日常语境下足够用，但它经不起追问：笔尖离开纸面究竟指什么？在某些点上函数值根本不存在，曲线又该怎么画？所以我们需要一个不依赖手感的定义。"),
    (0, "定义的方式是把「接近」量化。给定一个容许误差，我们要求存在一个邻域，使得邻域内所有点的函数值都落在容许误差之内。容许误差任意小都能找到这样的邻域，就称函数在该点连续。这一定义的好处是把「连续」翻译成了「对任意的 ε 存在 δ」，从而可以被逐条核对，也可以被否定。"),
    (2, "1.1　ε-δ 定义的三层含义"),
    (0, "第一层是局部性。连续性只在一点的一个足够小的邻域内被谈论，与函数在远处的行为无关。这一点常被忽略，于是有人会把「在一个点连续」误当成「在整个区间连续」。第二层是可否定性。要证明不连续，只需找到一个具体的 ε，使得任何 δ 都不管用。第三层是与极限的等价性：函数在该点连续，当且仅当该点的极限存在且等于函数值。"),
    (0, "把三层含义合起来看，连续性是「函数值与极限值重合」这件事的本地化陈述。它不要求函数光滑，也不要求函数可导。事实上连续性严格弱于可导性：连续函数可能处处不可导，而可导函数必然连续。这个方向性在考试中常以反例的形式出现。"),
    (0, "一个经典的反例是绝对值函数在原点处的行为。函数在原点连续，但左右导数不相等，因此不可导。更极端的例子是魏尔斯特拉斯函数：它处处连续，却处处不可导。构造它需要一点级数技巧，本讲义不展开，但它足以说明「连续」与「光滑」之间有一道真实的鸿沟。"),
    (2, "1.2　间断点的分类"),
    (0, "按左右极限是否存在，间断点分成三类。第一类间断点：左右极限都存在但彼此不等（跳跃间断），或者相等但不等于函数值（可去间断）。第二类间断点：至少一侧极限不存在或为无穷。分类的意义在于后续处理：可去间断点可以通过补充定义消除，跳跃与无穷间断点则不能。"),
    (0, "分类的判定步骤固定在四步：先求左极限，再求右极限，然后比较两者，最后与函数值比较。四步之中任何一步算错都会导致分类错误，而错误往往不会被最终答案暴露，因为三类间断点在某些题目里的后续处理是相同的。建议每一步都在纸上写清极限是否存在、等于多少。"),
    (1, "第二章　连续函数的性质"),
    (0, "本节的三条定理构成闭区间上连续函数的基本工具箱：有界性定理、最值定理、介值定理。它们的共同前提是「闭区间上连续」，缺少任何一半都会给出反例。开区间上连续而有界的反例是倒数函数在零附近的情形；闭区间上不连续而无界的反例是一个在端点取无穷的阶梯函数。"),
    (2, "2.1　最值定理的用途"),
    (0, "最值定理说闭区间上的连续函数必取到最大值与最小值。它本身不给出取值的位置，却保证了这个位置存在，于是「求最值」这件事就有了意义。更进一步，它保证了后续的极值必要条件可以放心使用：既然最值存在，那么它要么在内部取到（此时导数为零），要么在端点取到。"),
    (0, "证明最值定理的标准做法是先用有界性定理得到函数值集有界，再用确界原理取上确界，最后证明该上确界确实被某个点取到。最后一步是关键，也是所有错误集中的地方：上确界属于闭包而不一定属于集合，必须借助连续性把「接近」变成「相等」。"),
    (0, "介值定理则从另一个方向给出保证：若函数在两端取值异号，则中间必有一点取零。把它用在方程求根上，就得到二分法：不断把区间对折，保留异号的那一半，区间长度趋于零。二分法的收敛速度是对折的，每十次对折精度提高约三个有效数字，这在工程上已经够用。"),
    (0, "本章的自测建议：把三条定理各自的反例写一遍，再各找一个正例。能写出反例，说明知道条件为什么不能少；能写出正例，说明会用。两条都做到，这一章就算过关。"),
]

#: 节点类型 → id 前缀
PREFIX = {"Document": "doc", "Heading": "h", "Paragraph": "par"}


def esc(t):
    """与 `Node::to_canonical` 一致的转义。"""
    return t.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n")


def build():
    nodes = []  # (id, kind, parent, unknown, text)

    def add(kind, parent, text):
        idx = len(nodes)
        nodes.append(("%s-%04d" % (PREFIX[kind], idx + 1), kind, parent,
                      "0", text))
        return idx

    root = add("Document", "-", "")
    for lvl, text in BLOCKS:
        if lvl == 0:
            add("Paragraph", root, text)
        else:
            add("Heading", root, text)
    return nodes


def main(argv):
    nodes = build()
    canonical = "format_version\t3\n" + "".join(
        "%s\t%s\t%s\t%s\t%s\n" % (i, k, p, u, esc(t)) for (i, k, p, u, t) in nodes
    )
    manifest = json.dumps(
        {
            "format_version": 3,
            "engine_version": "0.1.0",
            "created": "2026-12-11T00:00:00Z",
            "modified": "2026-12-11T00:00:00Z",
            "title": "A-10 验收样张（只用段落与标题，故意不使用任何未支持特性）",
            "author": "AUTHOR_NAME",
            "template": "jiaofu-a4-math",
            "encrypted": False,
            # 关键：**不写 features_required**。写了任何一项都会被 TD-12 的特性门
            # 拒绝（SUPPORTED_FEATURES 目前是空集），那样 A-10 就验不到真实排版。
        },
        ensure_ascii=False,
        sort_keys=True,
        indent=2,
    ) + "\n"
    checks = []
    for name, data in (("manifest.json", manifest), ("content.canonical", canonical)):
        raw = data.encode("utf-8")
        checks.append("%s  %8d  %s" % (hashlib.sha256(raw).hexdigest(), len(raw), name))
    checksums = "\n".join(checks) + "\n"

    entries = [
        ("manifest.json", manifest.encode("utf-8")),
        ("content.canonical", canonical.encode("utf-8")),
        ("meta/checksums.txt", checksums.encode("utf-8")),
    ]
    import io

    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_STORED) as zf:
        for name, data in entries:
            info = zipfile.ZipInfo(name, date_time=TIME)
            info.compress_type = zipfile.ZIP_STORED
            info.create_system = 3
            info.external_attr = 0o644 << 16
            zf.writestr(info, data)
    blob = buf.getvalue()

    chars = sum(len(t) for (_, _, _, _, t) in nodes)
    print("节点数 %d（Heading %d / Paragraph %d），正文 %d 字符，zip %d 字节" % (
        len(nodes),
        sum(1 for n in nodes if n[1] == "Heading"),
        sum(1 for n in nodes if n[1] == "Paragraph"),
        chars,
        len(blob),
    ))
    if "--stdout" not in argv:
        with open(OUT, "wb") as f:
            f.write(blob)
        print("已写出 %s" % OUT)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
