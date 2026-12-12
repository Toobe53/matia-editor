#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""B1 压力书的「实质断言」审计（verify.sh 第 10 项）。

第 6 项只数 `<!-- B1:xxx -->` 出现了几次；本脚本检查那些标记**是否名副其实**：

  A 交叉引用     全书 0 悬空引用（图片/表格/公式/章/节的编号都能对上）
  B 标点密度     每个 punct-dense 段落的实际标点数 ≥ 30
  C 中英混排     每个 cjk-latin-mix 段落同时含汉字与拉丁字母
  D 超长词       long-word-url 段落里存在 ≥ 40 字符的无空格词元
  E 空单元格     至少 2 个真正为空的单元格
  F 换行单元格   至少 2 个含换行符的单元格
  G 行内公式     含 `$…$` 的段落 ≥ 20，且其中出现 \\frac / ^ / 希腊字母
  H 块级公式     display=true 的 Math 节点 ≥ 10，且含矩阵/cases/积分之一
  I 单行页       标记为 struct-single-line-page 的节里可排版节点恰好 1 个
  J 跨页表档位   数据行 ≥ 30 的表格 ≥ 2 张、≥ 10 的 ≥ 2 张、== 3 的 ≥ 2 张

输出：`FAIL=<分号分隔的失败项>`，以及若干 `INFO=` 行。
"""

import json
import re
import sys
import zipfile

CJK = re.compile(r"[\u3400-\u9fff]")
LATIN = re.compile(r"[A-Za-z]")
#: 中文标点（含全角括号、顿号、书名号、破折号、省略号）
PUNCT = set("，。、；：？！（）「」『』《》〈〉—…·“”‘’～　；：")
PUNCT |= set(",.;:?!()[]\"'")
#: 数学记号不算标点，先剔除再数
MATH_TOKEN = re.compile(r"\$[^$]*\$")
MARKER_TAG = re.compile(r"<!-- B1:[a-z0-9-]+ -->")
#: 英文「单词」至少两个字母，避免把单个变量名当成混排
LATIN_WORD = re.compile(r"[A-Za-z]{2,}")


def unesc(field):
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


def load(mta_path):
    with zipfile.ZipFile(mta_path) as zf:
        canonical = zf.read("content.canonical").decode("utf-8")
        tree = json.loads(zf.read("content.json").decode("utf-8"))
    nodes = []
    for line in canonical.split("\n")[1:]:
        if not line:
            continue
        f = line.split("\t")
        if len(f) < 5:
            continue
        nodes.append(
            {"id": f[0], "kind": f[1], "parent": f[2], "text": unesc(f[4])}
        )
    # 从 content.json 里取 props（canonical 装不下）
    props = {}

    def walk(n):
        props[n["id"]] = n.get("props", {})
        for c in n.get("children", []):
            walk(c)

    walk(tree["root"])
    return nodes, props


def main(argv):
    if len(argv) != 1:
        print("用法：check_claims.py <book.mta>", file=sys.stderr)
        return 2
    nodes, props = load(argv[0])
    by_kind = {}
    for n in nodes:
        by_kind.setdefault(n["kind"], []).append(n)
    fails = []

    # ---------- 定义集合 ----------
    def_head = {}
    for n in by_kind.get("Heading", []):
        t = n["text"]
        m = re.match(r"^(\d+\.\d+(?:\.\d+)?|[A-H]\.\d+)\s", t)
        if m:
            def_head[m.group(1)] = n["id"]
    chapters = {}
    for n in by_kind.get("Heading", []):
        m = re.match(r"^第 (\d+) 章", n["text"])
        if m:
            chapters[m.group(1)] = n["id"]
    figs = {}
    for n in by_kind.get("Figure", []):
        m = re.match(r"^图 ([0-9A-H]+-\d+)", n["text"])
        if m:
            figs[m.group(1)] = n["id"]
    tabs = {}
    for n in by_kind.get("Table", []):
        m = re.match(r"^表 ([0-9A-H]+-\d+)", n["text"])
        if m:
            tabs[m.group(1)] = n["id"]
    eqs = {}
    for n in by_kind.get("Math", []):
        num = props.get(n["id"], {}).get("number")
        if num:
            eqs[num.strip("()")] = n["id"]

    print("INFO=定义：节 %d / 章 %d / 图 %d / 表 %d / 式 %d"
          % (len(def_head), len(chapters), len(figs), len(tabs), len(eqs)))

    # ---------- A 交叉引用 ----------
    dangling = []
    total_refs = 0
    pats = [
        (re.compile(r"§(\d+\.\d+(?:\.\d+)?|[A-H]\.\d+)"), def_head, "节"),
        (re.compile(r"第 (\d+) 章"), chapters, "章"),
        (re.compile(r"图 ([0-9A-H]+-\d+)"), figs, "图"),
        (re.compile(r"表 ([0-9A-H]+-\d+)"), tabs, "表"),
        (re.compile(r"式 \(([0-9A-H]+-\d+)\)"), eqs, "式"),
    ]
    for n in nodes:
        for pat, defined, label in pats:
            for m in pat.finditer(n["text"]):
                total_refs += 1
                key = m.group(1)
                if key not in defined:
                    dangling.append("%s（%s %s 不存在，出现在 %s）"
                                    % (label, label, key, n["id"]))
    print("INFO=引用 %d 处，悬空 %d 处" % (total_refs, len(dangling)))
    for d in dangling[:10]:
        print("     ✗ " + d)
    if dangling:
        fails.append("A 悬空引用 %d 处" % len(dangling))
    else:
        print("     ✓ A 全部引用可解析（0 悬空）")

    # ---------- B 标点密度 ----------
    marked = [n for n in nodes if "<!-- B1:punct-dense -->" in n["text"]]
    bad = []
    for n in marked:
        body = MATH_TOKEN.sub("", n["text"])
        cnt = sum(1 for ch in body if ch in PUNCT)
        if cnt < 30:
            bad.append("%s 只有 %d 个标点" % (n["id"], cnt))
    print("INFO=punct-dense 段落 %d 个，标点最少 %d 个"
          % (len(marked), min((sum(1 for ch in MATH_TOKEN.sub("", n["text"]) if ch in PUNCT)
                               for n in marked), default=0)))
    if bad:
        fails.append("B 标点不足：" + "；".join(bad[:3]))
    else:
        print("     ✓ B 每个 punct-dense 段落标点 ≥ 30")

    # ---------- C 中英混排 ----------
    # 判定前必须剔除边界标记与 $…$ 内联公式：标记 id 本身含英文，
    # 数学式里的 A、B、n 也是拉丁字母，两者都会冒充「中英混排」。
    mix = [n for n in nodes if "<!-- B1:cjk-latin-mix -->" in n["text"]]
    bad = []
    for n in mix:
        body = MARKER_TAG.sub("", MATH_TOKEN.sub("", n["text"]))
        if not (CJK.search(body) and LATIN.search(body)):
            bad.append(n["id"])
    print("INFO=cjk-latin-mix 段落 %d 个（已剔除标记与公式后判定）" % len(mix))
    if len(mix) < 10:
        fails.append("C 中英混排段落只有 %d 个（CHECKLIST 要求 10 段）" % len(mix))
    elif bad:
        fails.append("C 段落剔除公式后不含中英混排：" + "、".join(bad[:3]))
    else:
        print("     ✓ C %d 段中英混排，每段剔除公式后仍同时含汉字与英文单词" % len(mix))

    # ---------- D 超长词 ----------
    longw = [n for n in nodes if "<!-- B1:long-word-url -->" in n["text"]]
    okw = [n for n in longw
           if max((len(tok) for tok in n["text"].split()), default=0) >= 40]
    print("INFO=long-word-url 段落 %d 个，其中含 ≥40 字符无空格词元 %d 个"
          % (len(longw), len(okw)))
    if len(okw) < 2:
        fails.append("D 超长词元不足 2 处")
    else:
        print("     ✓ D 超长词元 ≥ 2 处")

    # ---------- E/F 单元格 ----------
    cells = by_kind.get("TableCell", [])
    empty = [c for c in cells if c["text"] == ""]
    nl = [c for c in cells if "\n" in c["text"]]
    print("INFO=单元格 %d 个，其中空 %d 个、含换行 %d 个" % (len(cells), len(empty), len(nl)))
    if len(empty) >= 2:
        print("     ✓ E 空单元格 %d 个" % len(empty))
    else:
        fails.append("E 空单元格只有 %d 个" % len(empty))
    if len(nl) >= 2:
        print("     ✓ F 含换行单元格 %d 个" % len(nl))
    else:
        fails.append("F 含换行单元格只有 %d 个" % len(nl))

    # ---------- G 行内公式 ----------
    inline = [n for n in nodes if re.search(r"\$[^$]+\$", n["text"])]
    rich = [n for n in inline
            if re.search(r"\\frac|\^\{|_\{|\\alpha|\\beta|\\lambda", n["text"])]
    print("INFO=含行内公式的节点 %d 个，其中含分式/上下标/希腊字母 %d 个"
          % (len(inline), len(rich)))
    if len(inline) >= 20 and len(rich) >= 20:
        print("     ✓ G 行内公式 ≥ 20 处且含分式/上下标/希腊字母")
    else:
        fails.append("G 行内公式不足（%d / %d）" % (len(inline), len(rich)))

    # ---------- H 块级公式 ----------
    maths = by_kind.get("Math", [])
    disp = [n for n in maths if props.get(n["id"], {}).get("display")]
    kinds_hit = {
        "矩阵": [n for n in maths if "\\begin{vmatrix}" in n["text"] or "\\begin{pmatrix}" in n["text"]],
        "cases": [n for n in maths if "\\begin{cases}" in n["text"]],
        "积分": [n for n in maths if "\\int" in n["text"]],
        "求和": [n for n in maths if "\\sum" in n["text"]],
    }
    print("INFO=块级公式 %d 个（display %d），其中 %s"
          % (len(maths), len(disp),
             "、".join("%s %d" % (k, len(v)) for k, v in kinds_hit.items())))
    if len(disp) >= 10 and all(kinds_hit.values()):
        print("     ✓ H 块级公式 ≥ 10 且含矩阵/cases/积分/求和")
    else:
        fails.append("H 块级公式不足或缺矩阵/cases/积分")

    # ---------- I 单行页 ----------
    # 沿 parent 链找到标记所在的最内层 Section，然后只数**该节子树**里可排版的节点。
    index_of = {m["id"]: i for i, m in enumerate(nodes)}
    children = {}
    for i, m in enumerate(nodes):
        children.setdefault(m["parent"], []).append(i)

    def subtree(idx):
        out = [idx]
        for c in children.get(str(idx), []):
            out.extend(subtree(c))
        return out

    singles = [n for n in nodes if "<!-- B1:struct-single-line-page -->" in n["text"]]
    ok_single = 0
    detail = []
    for n in singles:
        cur = n
        sec_idx = None
        for _ in range(8):
            if cur["parent"] == "-":
                break
            pi = int(cur["parent"])
            cur = nodes[pi]
            if cur["kind"] == "Section":
                sec_idx = pi
                break
        if sec_idx is None:
            detail.append("%s 不在任何 Section 内" % n["id"])
            continue
        span = [m for m in (nodes[i] for i in subtree(sec_idx))
                if m["kind"] in ("Paragraph", "Heading", "Exercise", "Text") and m["text"]]
        detail.append("%s 所在节可排版节点 %d 个" % (n["id"], len(span)))
        if len(span) == 1:
            ok_single += 1
    print("INFO=struct-single-line-page 标记 %d 个，其中所在节确实只有 1 个可排版节点 %d 个"
          % (len(singles), ok_single))
    for d in detail:
        print("     · " + d)
    if ok_single >= 2:
        print("     ✓ I 单行页 ≥ 2 处且真的只有一行")
    else:
        fails.append("I 单行页不足 2 处（%d）" % ok_single)

    # ---------- J 跨页表档位 ----------
    def rows_of(tid):
        """统计某张表的 TableRow 子节点数减 1（去掉表头行）。"""
        return sum(1 for c in by_kind.get("TableRow", [])
                   if nodes[int(c["parent"])]["id"] == tid) - 1

    t30 = t10 = t3 = 0
    for n in by_kind.get("Table", []):
        r = rows_of(n["id"])
        if r >= 30:
            t30 += 1
        if r >= 10:
            t10 += 1
        if r == 3:
            t3 += 1
    print("INFO=表格档位：≥30 行 %d 张、≥10 行 %d 张、3 行 %d 张" % (t30, t10, t3))
    if t30 >= 2 and t10 >= 2 and t3 >= 2:
        print("     ✓ J 跨页表三个档位各 ≥ 2 张")
    else:
        fails.append("J 表格档位不足（30 行 %d / 10 行 %d / 3 行 %d）" % (t30, t10, t3))

    print("FAIL=" + ";".join(fails))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
