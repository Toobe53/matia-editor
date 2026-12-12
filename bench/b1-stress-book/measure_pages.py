#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""从规范化文档里抽出「可排版文本」，按 `matia_core::layout::paragraphs` 的同一套规则
（Heading / Paragraph / Exercise / Text 四类入排版，其余跳过），写成 typeset 的输入。

用法：
    python3 measure_pages.py <doc.canonical> <out.txt>

之所以要复刻这条规则：B1 压力书的页数必须是**实测**的，不能拿字符数除一个假想常数。
`matia typeset` 用的是真实字体度量 + 真实断行（KP），它输出的页数就是当前引擎的页数。
"""

import sys


def unescape(field):
    out = []
    it = iter(field)
    for c in it:
        if c == "\\":
            nxt = next(it, None)
            if nxt is None:
                out.append("\\")
            elif nxt == "t":
                out.append("\t")
            elif nxt == "n":
                out.append("\n")
            else:
                out.append(nxt)
        else:
            out.append(c)
    return "".join(out)


RENDERABLE = {"Heading", "Paragraph", "Exercise", "Text"}


def main(argv):
    if len(argv) != 2:
        print("用法：measure_pages.py <doc.canonical> <out.txt>", file=sys.stderr)
        return 2
    src, dst = argv
    with open(src, encoding="utf-8") as f:
        lines = f.read().split("\n")
    if not lines or not lines[0].startswith("format_version\t"):
        print("头部不是 format_version", file=sys.stderr)
        return 1
    blocks = []
    heads = 0
    body_chars = 0
    for line in lines[1:]:
        if not line:
            continue
        f = line.split("\t")
        if len(f) < 5:
            continue
        kind, text = f[1], unescape(f[4])
        if kind not in RENDERABLE or not text:
            continue
        if kind == "Heading":
            heads += 1
            blocks.append("# " + text)
        else:
            blocks.append(text)
        body_chars += len(text)
    with open(dst, "w", encoding="utf-8") as f:
        f.write("\n\n".join(blocks) + "\n")
    print(f"可排版块 {len(blocks)}（其中标题 {heads}），正文 {body_chars} 字符 → {dst}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
