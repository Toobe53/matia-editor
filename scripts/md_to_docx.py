#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""把 Matia PRD 的 Markdown 转成可交付的 DOCX。

用法：
  <PY> scripts/md_to_docx.py <input.md> <output.docx>
支持：# 标题、## ~ #### 分级、表格、围栏代码块、列表、引用块、水平线、**粗体**、`行内代码`。
"""
from __future__ import annotations

import re
import sys

from docx import Document
from docx.enum.table import WD_TABLE_ALIGNMENT
from docx.enum.text import WD_ALIGN_PARAGRAPH
from docx.oxml import OxmlElement
from docx.oxml.ns import qn
from docx.shared import Cm, Pt, RGBColor

LATIN_BODY = "Calibri"
EA_BODY = "等线"
LATIN_HEAD = "Calibri Light"
EA_HEAD = "微软雅黑"
MONO = "Consolas"


# ---------------------------------------------------------------- 基础工具
def set_run_font(run, latin: str, ea: str, size: float | None = None,
                 bold: bool | None = None, color: RGBColor | None = None) -> None:
    run.font.name = latin
    rpr = run._element.get_or_add_rPr()
    rfonts = rpr.find(qn("w:rFonts"))
    if rfonts is None:
        rfonts = OxmlElement("w:rFonts")
        rpr.append(rfonts)
    rfonts.set(qn("w:ascii"), latin)
    rfonts.set(qn("w:hAnsi"), latin)
    rfonts.set(qn("w:eastAsia"), ea)
    if size is not None:
        run.font.size = Pt(size)
    if bold is not None:
        run.font.bold = bold
    if color is not None:
        run.font.color.rgb = color


def shade(cell, hex_fill: str) -> None:
    tc_pr = cell._tc.get_or_add_tcPr()
    shd = OxmlElement("w:shd")
    shd.set(qn("w:val"), "clear")
    shd.set(qn("w:color"), "auto")
    shd.set(qn("w:fill"), hex_fill)
    tc_pr.append(shd)


def add_rich(par, text: str, *, latin: str, ea: str, size: float,
             bold_all: bool = False) -> None:
    """解析 **粗体** 与 `代码`，支持二者嵌套（**`code` 文字**）。"""
    for tok in re.split(r"(\*\*[^*]+\*\*|`[^`]+`)", text):
        if not tok:
            continue
        if tok.startswith("**") and tok.endswith("**") and len(tok) > 4:
            inner = tok[2:-2]
            for sub in re.split(r"(`[^`]+`)", inner):
                if not sub:
                    continue
                if sub.startswith("`") and sub.endswith("`") and len(sub) > 2:
                    r = par.add_run(sub[1:-1])
                    set_run_font(r, MONO, ea, size - 0.5, bold=True)
                    r.font.color.rgb = RGBColor(0xB0, 0x30, 0x60)
                else:
                    r = par.add_run(sub)
                    set_run_font(r, latin, ea, size, bold=True)
        elif tok.startswith("`") and tok.endswith("`") and len(tok) > 2:
            r = par.add_run(tok[1:-1])
            set_run_font(r, MONO, ea, size - 0.5, bold=bold_all or None)
            r.font.color.rgb = RGBColor(0xB0, 0x30, 0x60)
        else:
            r = par.add_run(tok)
            set_run_font(r, latin, ea, size, bold=bold_all or None)


# ---------------------------------------------------------------- 主转换
def convert(md_path: str, out_path: str) -> None:
    with open(md_path, encoding="utf-8") as fh:
        lines = fh.read().split("\n")

    doc = Document()

    # 页面与正文样式
    for sec in doc.sections:
        sec.top_margin = Cm(2.2)
        sec.bottom_margin = Cm(2.2)
        sec.left_margin = Cm(2.4)
        sec.right_margin = Cm(2.4)

    normal = doc.styles["Normal"]
    normal.font.name = LATIN_BODY
    normal.font.size = Pt(10.5)
    normal.element.rPr.rFonts.set(qn("w:eastAsia"), EA_BODY)
    normal.paragraph_format.space_after = Pt(4)
    normal.paragraph_format.line_spacing = 1.28

    for name, size in (("Heading 1", 16), ("Heading 2", 13), ("Heading 3", 11.5)):
        st = doc.styles[name]
        st.font.name = LATIN_HEAD
        st.font.size = Pt(size)
        st.font.bold = True
        st.font.color.rgb = RGBColor(0x12, 0x2A, 0x47)
        st.element.rPr.rFonts.set(qn("w:eastAsia"), EA_HEAD)
        st.paragraph_format.space_before = Pt(size * 1.1)
        st.paragraph_format.space_after = Pt(size * 0.45)
        st.paragraph_format.keep_with_next = True

    i = 0
    n = len(lines)
    while i < n:
        raw = lines[i]
        line = raw.rstrip()

        # 空行
        if not line.strip():
            i += 1
            continue

        # 水平线
        if re.fullmatch(r"-{3,}|\*{3,}|_{3,}", line.strip()):
            p = doc.add_paragraph()
            p.paragraph_format.space_before = Pt(2)
            p.paragraph_format.space_after = Pt(2)
            pbdr = OxmlElement("w:pBdr")
            bottom = OxmlElement("w:bottom")
            bottom.set(qn("w:val"), "single")
            bottom.set(qn("w:sz"), "6")
            bottom.set(qn("w:color"), "C8D0DC")
            pbdr.append(bottom)
            p._p.get_or_add_pPr().append(pbdr)
            i += 1
            continue

        # 围栏代码块
        if line.strip().startswith("```"):
            i += 1
            buf = []
            while i < n and not lines[i].strip().startswith("```"):
                buf.append(lines[i])
                i += 1
            i += 1
            para = doc.add_paragraph()
            para.paragraph_format.left_indent = Cm(0.4)
            para.paragraph_format.space_before = Pt(4)
            para.paragraph_format.space_after = Pt(6)
            para.paragraph_format.line_spacing = 1.05
            ppr = para._p.get_or_add_pPr()
            shd = OxmlElement("w:shd")
            shd.set(qn("w:val"), "clear")
            shd.set(qn("w:fill"), "F4F6F8")
            ppr.append(shd)
            for k, cl in enumerate(buf):
                if k:
                    para.add_run().add_break()
                r = para.add_run(cl)
                set_run_font(r, MONO, MONO, 8.5)
            continue

        # 表格
        if line.lstrip().startswith("|") and i + 1 < n and re.match(
            r"^\s*\|[\s:|-]+\|\s*$", lines[i + 1]
        ):
            header = [c.strip() for c in line.strip().strip("|").split("|")]
            aligns = []
            for spec in lines[i + 1].strip().strip("|").split("|"):
                s = spec.strip()
                if s.startswith(":") and s.endswith(":"):
                    aligns.append(WD_ALIGN_PARAGRAPH.CENTER)
                elif s.endswith(":"):
                    aligns.append(WD_ALIGN_PARAGRAPH.RIGHT)
                else:
                    aligns.append(WD_ALIGN_PARAGRAPH.LEFT)
            i += 2
            rows = []
            while i < n and lines[i].lstrip().startswith("|"):
                rows.append([c.strip() for c in lines[i].strip().strip("|").split("|")])
                i += 1

            ncol = max([len(header)] + [len(r) for r in rows]) if rows else len(header)
            has_header = any(c.strip() for c in header)

            table = doc.add_table(rows=1 if has_header else 0, cols=ncol)
            table.style = "Table Grid"
            table.alignment = WD_TABLE_ALIGNMENT.CENTER
            table.autofit = True

            if has_header:
                for j in range(ncol):
                    cell = table.rows[0].cells[j]
                    cell.text = ""
                    p = cell.paragraphs[0]
                    p.paragraph_format.space_after = Pt(1)
                    p.paragraph_format.space_before = Pt(1)
                    add_rich(p, header[j] if j < len(header) else "",
                             latin=LATIN_HEAD, ea=EA_HEAD, size=9, bold_all=True)
                    shade(cell, "E8EEF6")

            for row in rows:
                cells = table.add_row().cells
                for j in range(ncol):
                    cell = cells[j]
                    cell.text = ""
                    p = cell.paragraphs[0]
                    p.paragraph_format.space_after = Pt(1)
                    p.paragraph_format.space_before = Pt(1)
                    add_rich(p, row[j] if j < len(row) else "",
                             latin=LATIN_BODY, ea=EA_BODY, size=9)

            # 表头跨页重复；行内禁止跨页拆分
            for r_i, row in enumerate(table.rows):
                tr_pr = row._tr.get_or_add_trPr()
                cant = OxmlElement("w:cantSplit")
                tr_pr.append(cant)
                if has_header and r_i == 0:
                    th = OxmlElement("w:tblHeader")
                    tr_pr.append(th)

            if not has_header and ncol == 2:
                for row in table.rows:
                    row.cells[0].width = Cm(3.0)
                    row.cells[1].width = Cm(13.6)
                for j, cell in enumerate(table.rows[0].cells):
                    if j == 0:
                        for p in cell.paragraphs:
                            p.alignment = WD_ALIGN_PARAGRAPH.LEFT

            for r_i, row in enumerate(table.rows):
                for j, cell in enumerate(row.cells):
                    if j < len(aligns):
                        for p in cell.paragraphs:
                            p.alignment = aligns[j]
            doc.add_paragraph().paragraph_format.space_after = Pt(2)
            continue

        # 标题
        m = re.match(r"^(#{1,6})\s+(.*)$", line)
        if m:
            level = len(m.group(1))
            text = m.group(2).strip()
            if level == 1:
                p = doc.add_paragraph()
                p.paragraph_format.space_before = Pt(0)
                p.paragraph_format.space_after = Pt(10)
                add_rich(p, text, latin=LATIN_HEAD, ea=EA_HEAD, size=22, bold_all=True)
                for run in p.runs:
                    run.font.color.rgb = RGBColor(0x12, 0x2A, 0x47)
            else:
                lvl = min(level - 1, 3)
                p = doc.add_paragraph(style=f"Heading {lvl}")
                add_rich(p, text, latin=LATIN_HEAD, ea=EA_HEAD,
                         size={1: 16, 2: 13, 3: 11.5}[lvl], bold_all=True)
                for run in p.runs:
                    run.font.color.rgb = RGBColor(0x12, 0x2A, 0x47)
            i += 1
            continue

        # 引用块
        if line.lstrip().startswith(">"):
            buf = []
            while i < n and lines[i].lstrip().startswith(">"):
                buf.append(re.sub(r"^\s*>\s?", "", lines[i]))
                i += 1
            for cl in buf:
                if not cl.strip():
                    continue
                p = doc.add_paragraph()
                p.paragraph_format.left_indent = Cm(0.6)
                p.paragraph_format.space_before = Pt(2)
                p.paragraph_format.space_after = Pt(2)
                pbdr = OxmlElement("w:pBdr")
                left = OxmlElement("w:left")
                left.set(qn("w:val"), "single")
                left.set(qn("w:sz"), "18")
                left.set(qn("w:space"), "8")
                left.set(qn("w:color"), "4A78B0")
                pbdr.append(left)
                p._p.get_or_add_pPr().append(pbdr)
                add_rich(p, cl.strip(), latin=LATIN_BODY, ea=EA_BODY, size=10.5)
            continue

        # 无序列表
        m = re.match(r"^(\s*)[-*+]\s+(.*)$", line)
        if m:
            indent = len(m.group(1))
            p = doc.add_paragraph(style="List Bullet")
            p.paragraph_format.left_indent = Cm(0.6 + indent * 0.35)
            p.paragraph_format.space_after = Pt(2)
            add_rich(p, m.group(2), latin=LATIN_BODY, ea=EA_BODY, size=10.5)
            i += 1
            continue

        # 有序列表
        m = re.match(r"^(\s*)(\d+)[.)]\s+(.*)$", line)
        if m:
            p = doc.add_paragraph(style="List Number")
            p.paragraph_format.space_after = Pt(2)
            add_rich(p, m.group(3), latin=LATIN_BODY, ea=EA_BODY, size=10.5)
            i += 1
            continue

        # 普通段落（连续行合并）
        buf = [line.strip()]
        i += 1
        while i < n:
            nxt = lines[i]
            if not nxt.strip():
                break
            if re.match(r"^\s*(#{1,6}\s|[-*+]\s|\d+[.)]\s|>|\||```)", nxt):
                break
            if re.fullmatch(r"-{3,}|\*{3,}|_{3,}", nxt.strip()):
                break
            buf.append(nxt.strip())
            i += 1
        p = doc.add_paragraph()
        p.paragraph_format.first_line_indent = Pt(0)
        add_rich(p, " ".join(buf), latin=LATIN_BODY, ea=EA_BODY, size=10.5)

    # 页脚页码
    for sec in doc.sections:
        fp = sec.footer.paragraphs[0]
        fp.alignment = WD_ALIGN_PARAGRAPH.CENTER
        r = fp.add_run()
        set_run_font(r, LATIN_BODY, EA_BODY, 9, color=RGBColor(0x88, 0x88, 0x88))
        fld = OxmlElement("w:fldSimple")
        fld.set(qn("w:instr"), "PAGE")
        fp._p.append(fld)

    doc.save(out_path)
    print(f"saved: {out_path}")


if __name__ == "__main__":
    convert(sys.argv[1], sys.argv[2])
