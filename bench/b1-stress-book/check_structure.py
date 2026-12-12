#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""规范化文档的结构自检（verify.sh 的第 7 项）。

检查：
  - 头部 `format_version` 存在且等于 3
  - 每个节点行恰好 5 个字段（id / kind / parent / unknown / text）
  - id 唯一，前缀为 `doc-` 开头
  - 父下标必须是「已经出现过的节点」，不得越界（`Tree::from_canonical` 的硬约束）
  - 恰好一个 `Document` 根（parent 为 `-`）
  - 序列化往返字节一致（ADR-0002：同一文档两次序列化必须字节相同）

输出（供 bash 解析）：
  BAD=<分号分隔的问题列表，空表示通过>
  KINDS=<类型分布>
  UNKNOWN=<unknown=1 的节点数>
"""

import sys


def unesc(field):
    """与 `Tree::from_canonical` 的反转义完全一致。"""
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


def esc(text):
    """与 `Node::to_canonical` 的转义完全一致（顺序不可换）。"""
    return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n")


def main(argv):
    if len(argv) != 1:
        print("用法：check_structure.py <doc.canonical>", file=sys.stderr)
        return 2
    with open(argv[0], encoding="utf-8") as f:
        raw = f.read()
    lines = raw.split("\n")
    if lines and lines[-1] == "":
        lines = lines[:-1]

    problems = []
    if not lines or not lines[0].startswith("format_version\t"):
        print("BAD=缺少 format_version 头")
        print("KINDS=")
        print("UNKNOWN=0")
        return 0
    ver = lines[0].split("\t", 1)[1]
    if ver != "3":
        problems.append("format_version=%s，要求 3" % ver)

    nodes = []
    for i, line in enumerate(lines[1:], start=2):
        f = line.split("\t")
        if len(f) != 5:
            problems.append("第 %d 行字段数 %d，要求 5" % (i, len(f)))
            continue
        nid, kind, parent, unknown, text = f
        if parent != "-":
            try:
                p = int(parent)
            except ValueError:
                problems.append("第 %d 行父下标不是整数：%r" % (i, parent))
                p = -1
            if p >= 0 and p >= len(nodes):
                problems.append(
                    "第 %d 行父下标 %d 越界（此时只见过 %d 个节点）" % (i, p, len(nodes))
                )
        if unknown not in ("0", "1"):
            problems.append("第 %d 行 unknown=%r" % (i, unknown))
        nodes.append((nid, kind, parent, unknown, unesc(text)))

    ids = [n[0] for n in nodes]
    if len(ids) != len(set(ids)):
        seen = set()
        dup = []
        for x in ids:
            if x in seen and x not in dup:
                dup.append(x)
            seen.add(x)
        problems.append("id 重复：" + ",".join(dup[:5]))

    roots = [n for n in nodes if n[1] == "Document" and n[2] == "-"]
    if len(roots) != 1:
        problems.append("Document 根节点个数 = %d，要求 1" % len(roots))
    if nodes and not nodes[0][0].startswith("doc-"):
        problems.append("第一个节点不是 doc- 前缀：%s" % nodes[0][0])

    rebuilt = "format_version\t3\n"
    for (nid, kind, parent, unknown, text) in nodes:
        rebuilt += "%s\t%s\t%s\t%s\t%s\n" % (nid, kind, parent, unknown, esc(text))
    if rebuilt != raw:
        problems.append("序列化往返不是字节一致（键序或转义被破坏）")

    kinds = {}
    for n in nodes:
        kinds[n[1]] = kinds.get(n[1], 0) + 1
    print("BAD=" + ";".join(problems))
    print("KINDS=" + " ".join("%s=%d" % (k, v) for k, v in sorted(kinds.items())))
    print("UNKNOWN=%d" % sum(1 for n in nodes if n[3] == "1"))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
