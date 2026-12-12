#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""生成 `bench/b1-stress-book/book.mta`（B1 压力书，任务 A-08）。

用法：
    python3 bench/b1-stress-book/build_book.py              # 写 book.mta
    python3 bench/b1-stress-book/build_book.py --stdout     # 只打印统计，不写盘
    python3 bench/b1-stress-book/build_book.py --out X.mta  # 写到指定路径（供 verify.sh 复现校验）

产物（zip，STORE，字节可复现）：
    manifest.json          spec §2
    content.canonical      v3 TSV（当前 matia-cli 的 dump-doc/verify 读这个）
    content.json           spec §3 语义树（最终形态，带 props）
    meta/checksums.txt     spec §1 可选条目

为什么两份 content：
`content.canonical` 只有 5 列（id/kind/parent/unknown/text），装不下 props；
而 spec §3 的最终形态是「text + 可选 props」。两份都由同一棵节点树生成，
不可能漂移：canonical 是投影，content.json 是全量。
"""

import hashlib
import json
import os
import sys
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import dsl  # noqa: E402

import content_front  # noqa: E402
import content_ch1  # noqa: E402
import content_ch2  # noqa: E402
import content_ch3  # noqa: E402
import content_ch4  # noqa: E402
import content_ch5  # noqa: E402
import content_ch6  # noqa: E402
import content_ch7  # noqa: E402
import content_back  # noqa: E402
import content_sol1  # noqa: E402
import content_sol2  # noqa: E402
import content_sol3  # noqa: E402
import content_sol4  # noqa: E402
import content_sol5  # noqa: E402
import content_index  # noqa: E402

#: 全书顺序：前置 → 目录 → 七章 → 附录 A/B → 附录 C/D → 索引
MODULES = [
    content_front,
    content_ch1,
    content_ch2,
    content_ch3,
    content_ch4,
    content_ch5,
    content_ch6,
    content_ch7,
    content_back,
    content_sol1,
    content_sol2,
    content_sol3,
    content_sol4,
    content_sol5,
    content_index,
]

OUT = os.path.join(HERE, "book.mta")

#: 节点类型 → ID 前缀（spec §3：`前缀-4位序号`）
PREFIX = {
    "Document": "doc",
    "Section": "sec",
    "Heading": "h",
    "Paragraph": "par",
    "Text": "t",
    "Table": "tab",
    "TableRow": "trow",
    "TableCell": "tcell",
    "Figure": "fig",
    "FigureSub": "fsub",
    "Math": "eq",
    "Footnote": "fn",
    "ExerciseSet": "exs",
    "Exercise": "ex",
    "TocEntry": "toc",
    "FigureList": "figlist",
    "TableList": "tablist",
    "Index": "idx",
    "FutureNode": "weird",
    "EmbeddedAudio": "emb",
}

FIXED_TIME = (2026, 12, 11, 0, 0, 0)


def esc(text):
    """与 `matia_core::doc::Node::to_canonical` 完全一致的转义。

    顺序必须一致：先反斜杠，再制表符，最后换行；否则 `\\t` 会被误读成制表符。
    """
    return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n")


def unesc(field):
    """与 `Tree::from_canonical` 一致的反转义（用于自检往返）。"""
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


def with_markers(text, markers):
    """边界标记附在节点文本尾部：既 greppable，又不制造空壳节点。"""
    for m in markers:
        if m not in dsl.MARKERS:
            raise SystemExit(f"未登记的边界标记：{m}")
    if not markers:
        return text
    return text + "".join(f"<!-- B1:{x} -->" for x in markers)


class Emitter:
    def __init__(self):
        self.nodes = []  # [{"id","kind","parent","unknown","text","props"}]
        self.seq = 0
        self.marker_hits = {k: 0 for k in dsl.MARKERS}

    def add(self, kind, parent, text, props=None, unknown=False):
        self.seq += 1
        nid = f"{PREFIX[kind]}-{self.seq:04d}"
        idx = len(self.nodes)
        self.nodes.append(
            {
                "id": nid,
                "kind": kind,
                "parent": parent,
                "unknown": unknown,
                "text": text,
                "props": props or {},
            }
        )
        return idx

    def count_markers(self, text):
        for k in dsl.MARKERS:
            self.marker_hits[k] += text.count(f"<!-- B1:{k} -->")

    # -- 块 → 节点 ---------------------------------------------------------
    def emit(self, blocks, parent):
        created = []
        for b in blocks:
            created.extend(self._one(b, parent))
        return created

    def _one(self, b, parent):
        k = b["k"]
        if k == "sec":
            i = self.add("Section", parent, "", b["p"] or None)
            inner = self.emit(b["body"], i)
            if b["m"]:
                self._attach_markers(inner, b["m"])
            return [i] + inner
        if k in ("h1", "h2", "h3"):
            lvl = int(k[1])
            props = {"level": lvl}
            props.update(b["p"])
            txt = with_markers(b["t"], b["m"])
            self.count_markers(txt)
            return [self.add("Heading", parent, txt, props)]
        if k == "p":
            props = dict(b["p"])
            txt = with_markers(b["t"], b["m"])
            self.count_markers(txt)
            i = self.add("Paragraph", parent, txt, props)
            out = [i]
            for note in b["fn"]:
                t = with_markers(note, [])
                out.append(
                    self.add(
                        "Footnote",
                        i,
                        note,
                        {"index": len(out)},
                    )
                )
            return out
        if k == "eq":
            props = {"display": True}
            if b["num"]:
                props["number"] = b["num"]
            txt = with_markers(b["t"], b["m"])
            self.count_markers(txt)
            return [self.add("Math", parent, txt, props)]
        if k == "tab":
            return self._table(b, parent)
        if k == "fig":
            props = {"placement": b["p"].get("placement", "float-top")}
            props.update(b["p"])
            cap = with_markers(b["cap"], b["m"])
            self.count_markers(cap)
            i = self.add("Figure", parent, cap, props)
            out = [i]
            for (lab, sub) in b["subs"]:
                out.append(
                    self.add(
                        "FigureSub",
                        i,
                        f"({lab}) {sub}",
                        {"label": lab},
                    )
                )
            return out
        if k == "toc":
            txt = with_markers(b["t"], b["m"])
            self.count_markers(txt)
            return [
                self.add(
                    "TocEntry",
                    parent,
                    txt,
                    {"level": b["lvl"], "target": b["target"], "page": "auto"},
                )
            ]
        if k == "figlist":
            txt = with_markers(b["t"], b["m"])
            self.count_markers(txt)
            return [self.add("FigureList", parent, txt, {"target": b["target"]})]
        if k == "tablist":
            txt = with_markers(b["t"], b["m"])
            self.count_markers(txt)
            return [self.add("TableList", parent, txt, {"target": b["target"]})]
        if k == "idx":
            txt = with_markers(b["t"], b["m"])
            self.count_markers(txt)
            return [self.add("Index", parent, txt, {"page": "auto"})]
        if k == "exs":
            txt = with_markers(b["t"], b["m"])
            self.count_markers(txt)
            i = self.add("ExerciseSet", parent, txt, {"count": len(b["body"])})
            out = [i]
            for j, e in enumerate(b["body"]):
                etxt = with_markers(e["t"], e["m"])
                self.count_markers(etxt)
                out.append(
                    self.add("Exercise", i, etxt, {"index": j + 1, "number": e["num"]})
                )
            return out
        if k == "future":
            txt = with_markers(b["t"], b["m"])
            self.count_markers(txt)
            return [
                self.add(b["kind"], parent, txt, {"editable": False}, unknown=True)
            ]
        raise SystemExit(f"未知块类型：{k}")

    def _attach_markers(self, node_indices, markers):
        """节级标记（分栏切换等）挂到子树里第一个有文本的节点。"""
        for m in markers:
            if m not in dsl.MARKERS:
                raise SystemExit(f"未登记的边界标记：{m}")
        target = None
        for i in node_indices:
            if self.nodes[i]["text"]:
                target = i
                break
        if target is None:
            raise SystemExit(f"节级标记 {markers} 找不到可挂的文本节点")
        txt = with_markers(self.nodes[target]["text"], markers)
        self.count_markers(txt)
        self.nodes[target]["text"] = txt

    def _table(self, b, parent):
        props = {
            "caption_position": "above",
            "repeat_header": True,
            "header_rows": 1,
            "rows": len(b["rows"]),
            "cols": len(b["head"]),
        }
        if b["note"]:
            props["note"] = b["note"]
            props["note_position"] = "below"
        props.update(b["p"])
        cap = with_markers(b["cap"], b["m"])
        self.count_markers(cap)
        ti = self.add("Table", parent, cap, props)
        out = [ti]
        # 表头行（跨页时由 repeat_header 重复）
        hrow = self.add("TableRow", ti, "表头", {"header": True, "index": 0})
        out.append(hrow)
        for j, c in enumerate(b["head"]):
            out.append(
                self.add("TableCell", hrow, c, {"col": j, "header": True})
            )
        for ri, row in enumerate(b["rows"]):
            r = self.add("TableRow", ti, f"第{ri + 1}行", {"index": ri + 1})
            out.append(r)
            for j, c in enumerate(row):
                cp = {"col": j}
                span = b["rowspan"].get((ri, j))
                if span:
                    cp["rowspan"] = span
                cp.update(b["cell_props"].get((ri, j), {}))
                out.append(self.add("TableCell", r, c, cp))
        return out


def build_blocks():
    out = []
    for m in MODULES:
        out.extend(m.blocks())
    return out


def to_canonical(nodes, version=3):
    parts = [f"format_version\t{version}\n"]
    for n in nodes:
        parent = "-" if n["parent"] is None else str(n["parent"])
        parts.append(
            "{}\t{}\t{}\t{}\t{}\n".format(
                n["id"],
                n["kind"],
                parent,
                "1" if n["unknown"] else "0",
                esc(n["text"]),
            )
        )
    return "".join(parts)


def to_content_json(nodes):
    """扁平列表 → spec §3 的嵌套语义树（键按码点排序）。"""
    kids = {}
    for i, n in enumerate(nodes):
        kids.setdefault(n["parent"], []).append(i)

    def node(i):
        n = nodes[i]
        obj = {"id": n["id"], "type": n["kind"], "text": n["text"]}
        props = dict(n["props"])
        if n["unknown"]:
            props["unknown"] = True
            props["editable"] = False
        if props:
            obj["props"] = props
        obj["children"] = [node(c) for c in kids.get(i, [])]
        return obj

    root_idx = 0
    return json.dumps({"root": node(root_idx)}, ensure_ascii=False, sort_keys=True, indent=2) + "\n"


def build_doc():
    em = Emitter()
    doc = em.add("Document", None, "", {"format_version": 3})
    em.emit(build_blocks(), doc)
    return em


def make_manifest(node_count):
    m = {
        "format_version": 3,
        "engine_version": "0.1.0",
        "created": "2026-12-11T00:00:00Z",
        "modified": "2026-12-11T00:00:00Z",
        "title": "线性代数与空间解析几何学习指导（B1 排版压力书）",
        "author": "AUTHOR_NAME",
        "template": "jiaofu-a4-math",
        "encrypted": False,
        "checksums": "meta/checksums.txt",
        "features_required": [
            "crossref",
            "exercise",
            "figure",
            "footnote",
            "math",
            "multicolumn",
            "table",
            "toc",
        ],
        "node_count": node_count,
        "b1_markers": sorted(dsl.MARKERS.keys()),
    }
    return json.dumps(m, ensure_ascii=False, sort_keys=True, indent=2) + "\n"


def zip_bytes(entries):
    """确定性 zip：固定时间戳、STORE、条目顺序由上到下。

    `matia-cli/src/zipread.rs` 只支持 STORE（method=0），所以必须 ZIP_STORED。
    """
    import io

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
    em = build_doc()
    canonical = to_canonical(em.nodes)
    cjson = to_content_json(em.nodes)
    manifest = make_manifest(len(em.nodes))

    checks = []
    for name, data in (
        ("manifest.json", manifest),
        ("content.canonical", canonical),
        ("content.json", cjson),
    ):
        raw = data.encode("utf-8")
        checks.append(f"{hashlib.sha256(raw).hexdigest()}  {len(raw):>8}  {name}")
    checksums = "\n".join(checks) + "\n"

    zipdata = zip_bytes(
        [
            ("manifest.json", manifest.encode("utf-8")),
            ("content.canonical", canonical.encode("utf-8")),
            ("content.json", cjson.encode("utf-8")),
            ("meta/checksums.txt", checksums.encode("utf-8")),
        ]
    )

    kinds = {}
    for n in em.nodes:
        kinds[n["kind"]] = kinds.get(n["kind"], 0) + 1
    chars = sum(len(n["text"]) for n in em.nodes)

    print(f"节点数      {len(em.nodes)}")
    print(f"正文总字符  {chars}")
    print(f"zip 字节    {len(zipdata)}")
    print("节点类型：")
    for k in sorted(kinds, key=lambda x: -kinds[x]):
        print(f"  {k:<14} {kinds[k]}")
    print("边界标记：")
    bad = 0
    for k in dsl.MARKERS:
        n = em.marker_hits[k]
        flag = "ok " if n >= 2 else "LOW"
        if n < 2:
            bad += 1
        print(f"  {flag} {k:<28} {n}")
    if bad:
        print(f"\n{bad} 类边界不足 2 次", file=sys.stderr)
        return 1

    out_path = OUT
    if "--out" in argv:
        out_path = argv[argv.index("--out") + 1]
    if "--stdout" not in argv:
        with open(out_path, "wb") as f:
            f.write(zipdata)
        print(f"\n已写出 {out_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
