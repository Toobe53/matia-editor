#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""`bench/v1-acceptance/text_report.py` —— 文本层判据的唯一实现。

`verify.sh` 用 pdftotext 提取成品 PDF 的文本层后，把（.mta 容器, 文本层文件）
交给本脚本；脚本按文档顺序与文本层做**只增不减**的四条判据，并把结果打印成
`KEY=VALUE`（供 bash `eval`）。判据与阈值的理由写在 verify.sh 头部注释与 README。

输出字段（全部来自源 canonical 与 pdftotext 结果，不读引擎统计）：
  TEXT_PAGES            文本层非空页数
  TEXT_BODY_CHARS       正文字符数（去空白）
  TEXT_BODY_RATE        正文序列可提取率（difflib 按序匹配）
  TEXT_CELL_CHARS       表格单元格字符数（去空白）
  TEXT_CELL_RATE        单元格字符多重集覆盖率（续页可能按列输出）
  TEXT_OVERALL_RATE     (body 匹配 + cell 覆盖) / (body + cell)
  TEXT_NOTES_TOTAL/ABSENT       脚注原文出现在文本层的条数
  TEXT_TOC_TOTAL/MISSING        标题文本出现 <2 次（缺目录条目）的个数
  TEXT_FIGLIST_TOTAL/MISSING    图题文本出现 <2 次（缺图目录条目）的个数
  TEXT_HEADER_REPEAT    表头文本出现次数（≥2 = 跨页重印）
  TEXT_RAW_IDS          文本层里残留的目标 id / REF: 字面量个数
  TEXT_LABELS_OK        图 / 表 / 章 三种引用标签是否都出现
  TEXT_PAGENUM_OK       末页文本层是否含本页页码（PageNumber 节点落版）
  TEXT_*_OK             上述判据的布尔结果（1/0，阈值在本文件内固定）
"""

import difflib
import sys
import zipfile
from collections import Counter


def unesc(s):
    """canonical 的转义逆运算（与 `Tree::from_canonical` 一致）。"""
    out = []
    it = iter(s)
    for c in it:
        if c == "\\":
            n = next(it, None)
            if n == "t":
                out.append("\t")
            elif n == "n":
                out.append("\n")
            elif n is None:
                out.append("\\")
            else:
                out.append(n)
        else:
            out.append(c)
    return "".join(out)


def main(argv):
    book, txt_path = argv[1], argv[2]
    with zipfile.ZipFile(book) as zf:
        canonical = zf.read("content.canonical").decode("utf-8")
    rows = []
    for line in canonical.splitlines()[1:]:
        f = line.split("\t")
        if len(f) < 5:
            continue
        rows.append((f[1], unesc(f[4])))
    heading_texts = [t for k, t in rows if k == "Heading" and t.strip()]
    caption_texts = [t for k, t in rows if k == "FigureCaption" and t.strip()]
    body_texts = [
        t for k, t in rows if k in ("Paragraph", "Heading", "FigureCaption", "TableCaption")
    ]
    cell_texts = [t for k, t in rows if k == "TableCell"]
    note_texts = [t for k, t in rows if k == "Footnote"]

    raw = open(txt_path, encoding="utf-8", errors="replace").read()
    pages = raw.split("\f")
    pdf_pages = [p for p in pages if p.strip()]
    pdf_all = "".join(raw.replace("\f", "").split())

    # a) 正文序列：源文正文（去空白）按文档顺序整体出现在 PDF 文本层里
    norm_body = "".join("".join(body_texts).split())
    matcher = difflib.SequenceMatcher(None, norm_body, pdf_all, autojunk=False)
    matched_body = sum(block.size for block in matcher.get_matching_blocks())
    body_rate = matched_body * 100.0 / max(len(norm_body), 1)

    # b) 表格单元格字符多重集覆盖（续页可能按列输出，故不按序列判）
    norm_cells = "".join("".join(cell_texts).split())
    src_c, pdf_c = Counter(norm_cells), Counter(pdf_all)
    matched_cells = sum(min(n, pdf_c[c]) for c, n in src_c.items())
    cell_rate = matched_cells * 100.0 / max(len(norm_cells), 1)

    # c) 脚注逐字出现
    notes_absent = [t for t in note_texts if "".join(t.split()) not in pdf_all]
    # d) 目录：每个标题出现 >= 2 次（目录条目 + 正文标题）
    toc_missing = [t for t in heading_texts if pdf_all.count("".join(t.split())) < 2]
    # e) 图目录：每个图题出现 >= 2 次（图目录条目 + 图题）
    figlist_missing = [t for t in caption_texts if pdf_all.count("".join(t.split())) < 2]
    # f) 跨页表头重印：表头文本出现 >= 2 次
    header_repeat = pdf_all.count("常用取值")
    # g) 交叉引用已解析：无 REF:、无目标 id 字面量；图/表/章标签都在
    raw_ids = sum(pdf_all.count(x) for x in ("fig-", "tab-", "h-0", "xref-", "fn-0", "REF:"))
    labels_ok = "图1-1" in pdf_all and "表1-1" in pdf_all and "第1章" in pdf_all
    # 页码节点：最后一个非空页的文本层里应当出现本页页码（= 总页数）
    nonempty = [p for p in pages if p.strip()]
    last_page = "".join(nonempty[-1].split()) if nonempty else ""
    pagenum_ok = str(len(pdf_pages)) in last_page

    overall = (matched_body + matched_cells) * 100.0 / max(len(norm_body) + len(norm_cells), 1)

    print("TEXT_PAGES=%d" % len(pdf_pages))
    print("TEXT_BODY_CHARS=%d" % len(norm_body))
    print("TEXT_BODY_RATE=%.4f" % body_rate)
    print("TEXT_CELL_CHARS=%d" % len(norm_cells))
    print("TEXT_CELL_RATE=%.4f" % cell_rate)
    print("TEXT_OVERALL_RATE=%.4f" % overall)
    print("TEXT_NOTES_TOTAL=%d" % len(note_texts))
    print("TEXT_NOTES_ABSENT=%d" % len(notes_absent))
    print("TEXT_TOC_TOTAL=%d" % len(heading_texts))
    print("TEXT_TOC_MISSING=%d" % len(toc_missing))
    print("TEXT_FIGLIST_TOTAL=%d" % len(caption_texts))
    print("TEXT_FIGLIST_MISSING=%d" % len(figlist_missing))
    print("TEXT_HEADER_REPEAT=%d" % header_repeat)
    print("TEXT_RAW_IDS=%d" % raw_ids)
    print("TEXT_LABELS_OK=%d" % (1 if labels_ok else 0))
    print("TEXT_PAGENUM_OK=%d" % (1 if pagenum_ok else 0))
    print("TEXT_BODY_OK=%d" % (1 if body_rate >= 99.9999 else 0))
    print("TEXT_CELL_OK=%d" % (1 if cell_rate >= 99.9999 else 0))
    print("TEXT_OVERALL_OK=%d" % (1 if overall >= 99.9999 else 0))
    print("TEXT_NOTES_OK=%d" % (1 if not notes_absent else 0))
    print("TEXT_TOC_OK=%d" % (1 if not toc_missing else 0))
    print("TEXT_FIGLIST_OK=%d" % (1 if not figlist_missing else 0))
    print("TEXT_HEADER_OK=%d" % (1 if header_repeat >= 2 else 0))
    print("TEXT_RAW_IDS_OK=%d" % (1 if raw_ids == 0 else 0))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
