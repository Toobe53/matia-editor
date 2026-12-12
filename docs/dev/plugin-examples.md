# 插件示例（plugin-examples）

> **这份文件解决什么**：3 个**完整、可跑、有测试**的插件，把 [`plugin-spec.md`](plugin-spec.md) 的 API
> 从签名变成能读的代码。每个都有：`plugin.toml`、完整代码、预期效果、怎么测。
>
> **口径（必须先认）**：仓库里 **`ls crates/matia-plugin` 不存在**（`plugin-spec.md` PS-E1），
> 真正的宿主一行没写。所以本文的"可运行"指的是：
> **把附录 A 的 200 行参考宿主（stub）当宿主，三个插件在 CPython 上真跑通、测试全绿**。
> 这不是"插件系统可用"，是"规格是可实现的"——两者的区别，正是本文与营销文案的区别。
>
> **实跑环境**：Python 3.14.2（本机 `python3`）/ openpyxl 3.1.5。
> **§4 的输出是真跑出来的**，命令与判据都在 §0，可以独立复跑（`PS-X1`…`PS-X6`）。

---

## 0. 怎么验证（照抄这三条命令）

```bash
# 1) 把本文的代码块抽成文件（注释标记 <!-- file: ... --> 是抽取依据）
python3 tools_md_extract.py plugin-examples.md -o /tmp/matia-ex
# 2) 三个插件各跑一遍自测（纯 stdlib unittest，不需要 pytest）
cd /tmp/matia-ex && for c in ex1_jiaofu ex2_bib ex3_xlsx; do
  PYTHONPATH=/tmp/matia-ex/_stub python3 -m unittest discover -s $c/tests -t $c -v || exit 1
done
# 3) 跑三个"真实效果"演示（打印改动前后的文档片段）
cd /tmp/matia-ex && PYTHONPATH=/tmp/matia-ex/_stub python3 _host/run_demo.py ex1_jiaofu
```

| # | 实测（本文写完后当场跑的；命令就是上面那三条） | 结果 |
|---|---|---|
| **PS-X1** | 示例 1 自测 | `Ran 5 tests … OK` |
| **PS-X2** | 示例 2 自测 | `Ran 5 tests … OK` |
| **PS-X3** | 示例 3 自测 | `Ran 3 tests … OK`（openpyxl 3.1.5） |
| **PS-X4** | 示例 1 demo（`run_demo.py ex1_jiaofu`） | 2 章 × 3 题 = **6 题** → `[1-1] [1-2] [1-3] [2-1] [2-2] [2-3]`；6 处答案 token 全部替换；`dangling=0`；撤销 **1 步**，标签 `重编号题目` |
| **PS-X5** | 示例 2 demo（`run_demo.py ex2_bib`） | 3 条 JSON → 正文引用 2 条 → `[1] 李炳穆. 韩国图书馆法[J]. 图书情报工作, 2008, 52(6): 6-12.` / `[2] 胡乔木. 中国共产党的三十年[M]. 北京: 人民出版社, 2008: 25-26.`；`unused=['web2021']` |
| **PS-X6** | 示例 3 demo（`run_demo.py ex3_xlsx`） | 2 张 sheet → 2 个 `Table`（`成绩`/`名单`）/ 4 行 / 10 格；首表首行 `['学号','姓名','分数']` |

> 抽取器与参考宿主都在**附录 A**（`tools_md_extract.py` + `matia.py` + `host.py`），
> 共约 420 行，只依赖 stdlib（示例 3 另需 openpyxl）。**它们不是产品代码**，
> 存在的唯一目的是让"示例能跑"这件事今天就能被验证。
>
> **防漂复核（做过）**：把本文的代码块抽到**第二份目录**（`/tmp/matia-ex2`）再跑一遍，
> 结果与第一次**逐字节相同**——即"文档里写的代码"就是"跑过的代码"，不是两份各写一遍。

---

## 1. 示例 1：教辅编号（纯文档 API，零外部库）

### 1.1 它做什么

导出前把整本书里所有 `Exercise`（题目）按章编号，并把"答案区"里的引用 token 换成真编号：

```
改前：  Exercise 文本 "求下列行列式的值…"        Answer 文本 "[[ref:exr-0007]] 解：按第一行展开…"
改后：  Exercise 文本 "[1-3] 求下列行列式的值…"   Answer 文本 "[1-3] 解：按第一行展开…"
```

**为什么用 `[[ref:exr-0007]]` 这个 token 而不是 `props.ref`**：
`doc::Node` 没有 `props`（`plugin-spec.md` §2.1 / PS-E2），而编号与引用是**可见内容**——
写进 `text` 才能被排版、打印、检索、导出后仍然正确。`props` 留给"结构化查询"，
它是 v1.1 的增强，不是 v1 的依赖（`plugin-spec.md` §11.1 有完整论证）。

**为什么编号写进 `Exercise.text` 而不是新建 `ExerciseNumber` 子节点**：
v1 的 `insert` 只允许**追加**（`plugin-spec.md` §3.14 的 Y 方案：中间插入的撤销 patch 是 O(n)，
b1 实测 1.21 MiB/次）。要写"第一个子节点"就得中间插入 → 只能等结构性 patch（新增任务 A）落地。
**这是规格的真实约束在示例里的体现，不是偷懒。**

### 1.2 `plugin.toml`

<!-- file: ex1_jiaofu/plugin.toml -->
```toml
[plugin]
id = "com.example.jiaofu"
name = "教辅排版助手"
version = "1.0.0"
plugin_spec_version = 1
api_version = "1.0"
runtime = "python"
entry = "main.py"
platforms = ["macos", "windows", "linux"]
author = "AUTHOR_NAME"
license = "MIT"
description = "导出前给所有题目按章编号，并把答案区的引用换成真编号"

permissions = ["doc.read", "doc.write", "ui.menu", "ui.command", "ui.notification"]

[hooks]
before_export = "main:renumber"
on_command = "main:on_command"

[[commands]]
name = "renumber"
title = { "zh-Hans" = "重编号题目", "en" = "Renumber exercises", "*" = "Renumber" }
group = "exercise"
shortcut = "CmdOrCtrl+Alt+R"
when = "doc.has_kind(\"Exercise\")"

[limits]
timeout_ms = 5000
memory_mb = 256
```

### 1.3 完整代码 `main.py`

<!-- file: ex1_jiaofu/main.py -->
```python
"""教辅编号插件（示例 1）。

规则（写死，测试逐条覆盖）：
1. 章标签 = 最近一个 `Chapter` 节点的文本；没有 Chapter 时用 `Heading` 文本里
   `第N章` 的 N；都没有就是 "0"（不抛异常——空文档也要能跑）。
2. 题号 = "<章>-<该章内第几个 Exercise>"，从 1 开始。
3. 题号写进 Exercise 自己的 text 前缀：`[<号>] <原文本>`；已带 `[<号>] ` 前缀的先剥掉，
   所以**跑两次结果一样**（幂等）。
4. 答案关联：Answer.text 里的 `[[ref:<exercise_id>]]` 换成 `[<号>]`。
   找不到对应题目的 token **原样保留**，并在返回值里报数（不静默删掉用户的字）。
"""

from __future__ import annotations

import re

import matia

# `[1-3] ` 这种前缀（幂等用）
_NUM_PREFIX = re.compile(r"^\[\d+-\d+\]\s*")
# 答案里的引用 token
_REF_TOKEN = re.compile(r"\[\[ref:([a-z]+-\d{4})\]\]")
# 章标签回退：`第3章` / `第 3 章`
_CHAPTER_IN_TEXT = re.compile(r"^第\s*(\d+)\s*章")


def _strip_number(text: str) -> str:
    return _NUM_PREFIX.sub("", text)


def _chapter_of(node_id, chapter_by_id, doc):
    """向上找最近的 Chapter/Heading 的章标签（已预先算好，O(1) 查表）。"""
    cur = node_id
    while cur is not None:
        label = chapter_by_id.get(cur)
        if label is not None:
            return label
        parent = doc.parent(cur)
        cur = parent.id if parent is not None else None
    return "0"


def _index_chapters(doc):
    """一遍前序遍历，给每个节点算出"我属于哪一章"。"""
    chapter_by_id = {}
    current = "0"
    for node in doc.walk(order="pre"):
        if node.kind == "Chapter":
            current = (node.text or "").strip() or current
            chapter_by_id[node.id] = current
        elif node.kind == "Heading":
            m = _CHAPTER_IN_TEXT.match((node.text or "").strip())
            if m:
                current = m.group(1)
            chapter_by_id[node.id] = current
        else:
            chapter_by_id[node.id] = current
    return chapter_by_id


def renumber(ctx):
    """导出前钩子：一次事务里改完所有题目 + 答案引用。"""
    doc = ctx.doc

    exercises = doc.select(kind="Exercise")
    if not exercises:
        ctx.log("info", "没有 Exercise 节点，跳过")
        return {"renumbered": 0, "refs": 0, "dangling": 0}

    chapter_by_id = _index_chapters(doc)

    # 先算编号（不改文档），这样答案引用可以一次查表拿到
    number_by_id = {}
    per_chapter = {}
    for ex in exercises:
        ch = _chapter_of(ex.id, chapter_by_id, doc)
        per_chapter[ch] = per_chapter.get(ch, 0) + 1
        number_by_id[ex.id] = f"{ch}-{per_chapter[ch]}"

    refs = 0
    dangling = 0

    with doc.transaction("重编号题目"):
        for ex in exercises:
            number = number_by_id[ex.id]
            doc.update(ex.id, text=f"[{number}] {_strip_number(ex.text)}")

        # 答案关联：扫所有 Answer，替换 token
        for ans in doc.select(kind="Answer"):
            def repl(m):
                nonlocal refs, dangling
                target = m.group(1)
                number = number_by_id.get(target)
                if number is None:
                    dangling += 1
                    return m.group(0)          # 原样保留，不吞用户的字
                refs += 1
                return f"[{number}]"

            new_text = _REF_TOKEN.sub(repl, ans.text)
            if new_text != ans.text:
                doc.update(ans.id, text=new_text)

    ctx.log("info", f"重编号完成：{len(exercises)} 题，{refs} 处引用，{dangling} 处悬空")
    return {"renumbered": len(exercises), "refs": refs, "dangling": dangling}


def on_command(ctx):
    """菜单/命令入口：与导出前钩子走同一份逻辑（不复制代码）。"""
    result = renumber(ctx)
    if result["dangling"]:
        matia.ui.notify(
            f"已重编号 {result['renumbered']} 题；"
            f"{result['dangling']} 处答案引用的题目不存在（已原样保留）",
            level="warn",
        )
    else:
        matia.ui.notify(f"已重编号 {result['renumbered']} 题", level="info")
    return result
```

### 1.4 测试

<!-- file: ex1_jiaofu/tests/test_main.py -->
```python
"""示例 1 的测试：纯 stdlib unittest（`python3 -m unittest discover`）。"""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

import matia                      # noqa: E402  （参考宿主注入的模块）
from matia import testing          # noqa: E402  （stub 提供的夹具，真宿主无此模块）
import main                        # noqa: E402


def append(d, parent_id, spec):
    """v1 的 insert 只允许追加（spec §3.14），所以 index 恒为 len(children)。"""
    return d.insert(parent_id, len(d.children(parent_id)), spec)


def build_doc():
    """造一个两章、4 题、3 个答案的迷你教辅（含 1 个悬空引用）。"""
    d = testing.new_doc("Document", "book")
    ch1 = append(d, d.root_id, testing.spec("Chapter", "1"))
    for i in range(1, 3):
        ex = append(d, ch1, testing.spec("Exercise", f"第{i}题：计算行列式"))
        append(d, ex, testing.spec("Answer", f"[[ref:{ex}]] 解：按第一行展开"))
    ch2 = append(d, d.root_id, testing.spec("Chapter", "2"))
    ex3 = append(d, ch2, testing.spec("Exercise", "第3题：求矩阵的秩"))
    append(d, ch2, testing.spec("Exercise", "第4题：判断可逆"))
    append(d, ch2, testing.spec("Answer", "[[ref:exr-9999]] 这题的答案"))
    return d, ex3


class TestRenumber(unittest.TestCase):
    def test_numbers_are_per_chapter(self):
        d, _ = build_doc()
        main.renumber(testing.ctx(d))
        texts = [n.text for n in d.select(kind="Exercise")]
        self.assertEqual(texts, ["[1-1] 第1题：计算行列式",
                                 "[1-2] 第2题：计算行列式",
                                 "[2-1] 第3题：求矩阵的秩",
                                 "[2-2] 第4题：判断可逆"])

    def test_answer_token_is_replaced_by_number(self):
        d, ex3 = build_doc()
        main.renumber(testing.ctx(d))
        answers = d.select(kind="Answer")
        self.assertTrue(answers[0].text.startswith("[1-1] 解："))
        self.assertTrue(answers[1].text.startswith("[1-2] 解："))
        # exr-9999 的 token 必须原样保留
        self.assertIn("[[ref:exr-9999]]", answers[2].text)

    def test_dangling_is_counted_not_swallowed(self):
        d, _ = build_doc()
        r = main.renumber(testing.ctx(d))
        self.assertEqual(r["renumbered"], 4)
        self.assertEqual(r["refs"], 2)
        self.assertEqual(r["dangling"], 1)

    def test_is_idempotent(self):
        d, _ = build_doc()
        main.renumber(testing.ctx(d))
        first = [n.text for n in d.select(kind="Exercise")]
        main.renumber(testing.ctx(d))
        second = [n.text for n in d.select(kind="Exercise")]
        self.assertEqual(first, second, "跑两次结果必须一样（前缀要先剥再写）")

    def test_one_transaction_one_patch(self):
        d, _ = build_doc()
        before = testing.history_depth(d)
        main.renumber(testing.ctx(d))
        self.assertEqual(testing.history_depth(d) - before, 1,
                         "一次钩子调用必须只产生一个 patch（spec §3.5 R2）")


if __name__ == "__main__":
    unittest.main()
```

### 1.5 预期效果

| 输入 | 输出 |
|---|---|
| 2 章、4 题、3 个 Answer（含 1 个悬空 token） | 题号 `[1-1] [1-2] [2-1] [2-2]`；2 处 token 被替换；1 处悬空**原样保留**并报数 |
| 再跑一次 | 完全相同的文本（幂等） |
| 撤销栈 | **+1 步**（整次重编号可一次 Ctrl+Z 撤掉，`undo_label == "重编号题目"`） |
| 导出 | PDF 里印出 `[1-1] 第1题：…`（编号是内容，不依赖 props） |

### 1.6 怎么测

```bash
cd /tmp/matia-ex && PYTHONPATH=/tmp/matia-ex/_stub python3 -m unittest discover -s ex1_jiaofu/tests -t ex1_jiaofu -v
# 真宿主（T-34 落地后）：把插件目录放进插件目录，打开一本教辅，按 Cmd/Ctrl+Alt+R
```

---

## 2. 示例 2：参考文献格式化（演示 `fs` + 数据处理）

### 2.1 它做什么

读文档同目录下的 `references.json`，按 **GB/T 7714-2015** 的格式排出一份参考文献表，
替换文档里已有的 `ReferenceList` 节点内容；编号按**正文首次引用顺序**。

```
references.json:  [{"key":"hu2008","type":"M","authors":["胡乔木"],"title":"中国共产党的三十年",...}, …]
正文:             …参见 [ref:hu2008] 与 [ref:li2008]…
输出（ReferenceList 的子节点，一个 Paragraph 一条）:
  [1] 胡乔木. 中国共产党的三十年[M]. 北京: 人民出版社, 2008: 25-26.
  [2] 李炳穆. 韩国图书馆法[J]. 图书情报工作, 2008, 52(6): 6-12.
```

**支持的文献类型（子集，写死）**：`M` 专著 / `J` 期刊 / `D` 学位论文 / `C` 论文集析出 / `EB/OL` 电子资源。
**作者规则**：≤3 位全列；>3 位列前 3 + `, 等`（中文）或 `, et al.`（西文）。
**不支持的**：`S` 标准、`P` 专利、`Z` 其他、非中英文献 → 插件**报错并列出 key**，不猜格式。

### 2.2 `plugin.toml`

<!-- file: ex2_bib/plugin.toml -->
```toml
[plugin]
id = "com.example.bibtool"
name = "参考文献 GB/T 7714"
version = "1.0.0"
plugin_spec_version = 1
api_version = "1.0"
runtime = "python"
entry = "main.py"
platforms = ["macos", "windows", "linux"]
author = "AUTHOR_NAME"
license = "MIT"
description = "读 references.json，按 GB/T 7714-2015 生成参考文献表"

permissions = ["doc.read", "doc.write", "fs.read", "ui.command", "ui.notification"]

[hooks]
before_export = "main:format_references"
on_command = "main:on_command"

[[commands]]
name = "format"
title = { "zh-Hans" = "生成参考文献", "en" = "Build reference list", "*" = "References" }
group = "insert"
when = "doc.has_kind(\"ReferenceList\")"

[limits]
timeout_ms = 5000
memory_mb = 256
```

### 2.3 完整代码 `main.py`

<!-- file: ex2_bib/main.py -->
```python
"""参考文献格式化插件（示例 2）。

只做三件事：读 JSON → 按 GB/T 7714-2015 拼串 → 写进 ReferenceList 节点。
演示点：`fs.read_text`（沙箱内相对路径）、`doc.walk` 找引用顺序、批量 `insert`、错误不吞。
"""

from __future__ import annotations

import json
import re

import matia

_CITE = re.compile(r"\[ref:([A-Za-z0-9_\-]+)\]")
_WESTERN_NAME = re.compile(r"^[A-Za-z]")

# GB/T 7714-2015 的文献类型标识（子集；未列出的类型直接报错，不猜）
_TYPE_TAG = {"M": "M", "J": "J", "D": "D", "C": "C", "EB/OL": "EB/OL"}


def _is_western(name: str) -> bool:
    return bool(_WESTERN_NAME.match(name))


def _authors(authors, western_hint=False):
    """作者串：≤3 全列；>3 前 3 + 等/et al."""
    if not authors:
        return ""
    western = western_hint or any(_is_western(a) for a in authors)
    if len(authors) <= 3:
        return ", ".join(authors)
    tail = "et al" if western else "等"
    return ", ".join(authors[:3]) + f", {tail}"


def _pages(entry):
    page = entry.get("pages")
    if not page:
        return ""
    return f": {page}"


def format_entry(entry):
    """一条文献 → GB/T 7714-2015 字符串（不含前导序号）。"""
    typ = entry.get("type")
    if typ not in _TYPE_TAG:
        raise ValueError(f"不支持的文献类型 type={typ!r}（key={entry.get('key')}）")

    authors = _authors(entry.get("authors", []), western_hint=entry.get("lang") == "en")
    title = entry.get("title", "").strip()
    year = entry.get("year", "")

    if typ == "M":
        s = f"{authors}. {title}[M]"
        if entry.get("edition"):
            s += f". {entry['edition']}"
        s += f". {entry.get('place', '[出版地不详]')}: {entry.get('publisher', '[出版者不详]')}, {year}"
        return s + _pages(entry) + "."

    if typ == "J":
        s = f"{authors}. {title}[J]. {entry.get('journal', '')}, {year}"
        if entry.get("volume"):
            s += f", {entry['volume']}"
        if entry.get("issue"):
            s += f"({entry['issue']})"
        return s + _pages(entry) + "."

    if typ == "D":
        s = f"{authors}. {title}[D]. {entry.get('place', '')}: "
        return s + f"{entry.get('school', entry.get('publisher', ''))}, {year}."

    if typ == "C":
        s = f"{authors}. {title}[C]//{entry.get('editor', '')}"
        if entry.get("editor"):
            s += "."
        s += f" {entry.get('book_title', '')}. {entry.get('place', '')}: "
        s += f"{entry.get('publisher', '')}, {year}"
        return s + _pages(entry) + "."

    # EB/OL
    s = f"{authors}. {title}[EB/OL]. ({entry.get('updated', year)})"
    s += f"[{entry.get('cited', year)}]. {entry.get('url', '')}."
    return s


def _citation_order(doc):
    """正文里 [ref:key] 的首次出现顺序（不含 ReferenceList 子树本身）。"""
    ref_lists = {n.id for n in doc.select(kind="ReferenceList")}
    inside = set()
    for rid in ref_lists:
        for n in doc.walk(start=rid, order="pre"):
            inside.add(n.id)

    order, seen = [], set()
    for node in doc.walk(order="pre"):
        if node.id in inside:
            continue
        for key in _CITE.findall(node.text or ""):
            if key not in seen:
                seen.add(key)
                order.append(key)
    return order


def _load(refs_path="references.json"):
    raw = matia.fs.read_text(refs_path)          # 沙箱：相对插件数据目录/文档目录
    data = json.loads(raw)
    if isinstance(data, dict):
        data = data.get("references", [])
    by_key = {}
    for e in data:
        k = e.get("key")
        if not k:
            raise ValueError("references.json 里有条目缺 key")
        by_key[k] = e
    return by_key


def format_references(ctx):
    doc = ctx.doc
    target = doc.select(kind="ReferenceList")
    if not target:
        matia.ui.notify("文档里没有 ReferenceList 节点，先插入一个参考文献表", level="warn")
        return {"entries": 0, "missing": []}
    target = target[0]

    by_key = _load("references.json")
    order = _citation_order(doc)

    # 正文引用了但 JSON 里没有 + JSON 里有但没被引用
    missing = [k for k in order if k not in by_key]
    unused = [k for k in by_key if k not in set(order)]
    if missing:
        raise ValueError("这些引用在 references.json 里找不到：" + ", ".join(missing))

    lines = []
    for i, key in enumerate(order, 1):
        lines.append(f"[{i}] {format_entry(by_key[key])}")

    with doc.transaction("生成参考文献"):
        # 先清空旧条目（cascade=True：一个 ReferenceItem 可能带子节点）
        for child in doc.children(target.id):
            doc.delete(child.id, cascade=True)
        # 再按顺序追加（v1 的 insert 只允许追加，见 spec §3.14）
        for line in lines:
            doc.insert(target.id, len(doc.children(target.id)), NodeSpec("Paragraph", line))

    ctx.log("info", f"参考文献 {len(lines)} 条；未被引用 {len(unused)} 条")
    return {"entries": len(lines), "unused": unused, "missing": missing}


# 便于插件内部构造 NodeSpec：真宿主里就是 matia.NodeSpec
NodeSpec = matia.NodeSpec


def on_command(ctx):
    r = format_references(ctx)
    matia.ui.notify(f"已生成 {r['entries']} 条参考文献", level="info")
    return r
```

### 2.4 测试

<!-- file: ex2_bib/tests/test_main.py -->
```python
"""示例 2 的测试：格式串逐字比对 + 引用顺序 + 缺条目必须报错。"""

import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

import matia                       # noqa: E402
from matia import testing          # noqa: E402
import main                        # noqa: E402

REFS = [
    {"key": "hu2008", "type": "M", "authors": ["胡乔木"], "title": "中国共产党的三十年",
     "place": "北京", "publisher": "人民出版社", "year": "2008", "pages": "25-26"},
    {"key": "li2008", "type": "J", "authors": ["李炳穆"], "title": "韩国图书馆法",
     "journal": "图书情报工作", "year": "2008", "volume": "52", "issue": "6", "pages": "6-12"},
    {"key": "wang2010", "type": "D", "authors": ["王五"], "title": "数字图书馆研究",
     "place": "北京", "school": "北京大学", "year": "2010"},
    {"key": "many2020", "type": "J", "lang": "en",
     "authors": ["Smith J", "Doe A", "Roe B", "Poe C"], "title": "A study of things",
     "journal": "Journal of Stuff", "year": "2020", "volume": "3", "issue": "1", "pages": "1-9"},
    {"key": "web2021", "type": "EB/OL", "authors": ["中国国家图书馆"], "title": "馆藏目录",
     "url": "https://TARGET.example/catalog", "updated": "2021-01-01", "cited": "2026-12-12"},
]


def append(d, parent_id, spec):
    """v1 的 insert 只允许追加（spec §3.14）。"""
    return d.insert(parent_id, len(d.children(parent_id)), spec)


def build_doc():
    d = testing.new_doc("Document", "paper")
    append(d, d.root_id, testing.spec(
        "Paragraph", "本文讨论参见 [ref:li2008]，另见 [ref:hu2008] 与 [ref:li2008]（重复引用）。"))
    append(d, d.root_id, testing.spec("Heading", "参考文献"))
    append(d, d.root_id, testing.spec("ReferenceList", ""))
    return d


class TestFormat(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        path = os.path.join(self.tmp.name, "references.json")
        with open(path, "w", encoding="utf-8") as f:
            json.dump(REFS, f, ensure_ascii=False)
        matia.fs.set_roots(read=[self.tmp.name], write=[self.tmp.name])

    def tearDown(self):
        self.tmp.cleanup()
        matia.fs.set_roots(read=[], write=[])

    def test_gbt7714_strings_exact(self):
        d = build_doc()
        main.format_references(testing.ctx(d))
        items = [n.text for n in d.select(kind="Paragraph")]
        self.assertEqual(items[1], "[1] 李炳穆. 韩国图书馆法[J]. 图书情报工作, 2008, 52(6): 6-12.")
        self.assertEqual(items[2], "[2] 胡乔木. 中国共产党的三十年[M]. 北京: 人民出版社, 2008: 25-26.")

    def test_citation_order_is_first_appearance_and_deduped(self):
        d = build_doc()
        r = main.format_references(testing.ctx(d))
        self.assertEqual(r["entries"], 2, "只列被引用的；li2008 重复引用只算一次")

    def test_more_than_three_authors(self):
        entry = dict(REFS[3])
        self.assertEqual(
            main.format_entry(entry),
            "Smith J, Doe A, Roe B, et al. A study of things[J]. Journal of Stuff, 2020, 3(1): 1-9.")

    def test_unknown_type_raises_instead_of_guessing(self):
        with self.assertRaises(ValueError):
            main.format_entry({"key": "x", "type": "S", "title": "标准", "year": "2020"})

    def test_missing_reference_in_json_raises(self):
        d = build_doc()
        append(d, d.root_id, testing.spec("Paragraph", "又见 [ref:nosuch]"))
        with self.assertRaises(ValueError):
            main.format_references(testing.ctx(d))


if __name__ == "__main__":
    unittest.main()
```

### 2.5 预期效果

| 输入 | 输出 |
|---|---|
| 正文引用 `li2008`、`hu2008`、`li2008`（重复） | `ReferenceList` 下 2 条 `Paragraph`，先 `li2008` 再 `hu2008`（首次出现顺序，去重） |
| 4 位西文作者 | `Smith J, Doe A, Roe B, et al.` |
| 未知类型 `S` | `ValueError`（**不猜格式**） |
| 引用了 JSON 里没有的 key | `ValueError`，文案列出缺哪些 key |
| JSON 里有但正文没引用 | 不排进表，返回值 `unused` 里列出（提示用户） |

### 2.6 怎么测

```bash
cd /tmp/matia-ex && PYTHONPATH=/tmp/matia-ex/_stub python3 -m unittest discover -s ex2_bib/tests -t ex2_bib -v
```

> **权限演示点**：`fs.read` 只读。把 `read_text` 换成 `/etc/passwd`（越界路径）→ 参考宿主抛
> `PluginPathDenied`（等价于 `MT-7019`）；在真宿主上由 `plugin-security.md` §2.3 的四条负控制覆盖。

---

## 3. 示例 3：Excel 数据导入（演示第三方库 `openpyxl`）

### 3.1 它做什么

读一个 `.xlsx`，把**每张 sheet** 变成一棵 `Table → TableRow → TableCell` 节点树，追加到文档末尾的
`TableList` 容器下。合并单元格按"左上角留文本、其余留空"处理（与 `.csv` 导出器的平铺规则一致，避免两边语义打架）。

**注意一个诚实的边界**：引擎今天**不排版** `Table`（`engine-capability-spec.md` §1.3 把 `Table*` 列为"丢"），
所以导入后**看得见结构、导不出表格版式**。这个示例演示的是"第三方库 + 文档 API"的接法，
不是"表格排版已完成"。

### 3.2 `plugin.toml`

<!-- file: ex3_xlsx/plugin.toml -->
```toml
[plugin]
id = "com.example.xlsximport"
name = "Excel 数据导入"
version = "1.0.0"
plugin_spec_version = 1
api_version = "1.0"
runtime = "python"
entry = "main.py"
platforms = ["macos", "windows", "linux"]
author = "AUTHOR_NAME"
license = "MIT"
description = "把 .xlsx 的每张 sheet 导入为 Table 节点树"

permissions = ["doc.read", "doc.write", "fs.read", "ui.command", "ui.notification"]

requirements = ["openpyxl==3.1.5"]

[hooks]
on_command = "main:import_xlsx"

[[commands]]
name = "import"
title = { "zh-Hans" = "导入 Excel…", "en" = "Import Excel…", "*" = "Import Excel" }
group = "insert"

[limits]
timeout_ms = 10000
memory_mb = 1024
```

### 3.3 完整代码 `main.py`

<!-- file: ex3_xlsx/main.py -->
```python
"""Excel 导入插件（示例 3）。演示：第三方库（openpyxl）+ 批量建节点 + 输入校验。

设计决策（都写在这里，省得后人问）：
1. 用 `matia.fs.read_bytes` 拿字节 + `BytesIO` 给 openpyxl，**不把文件路径交给第三方库**——
   路径一旦出宿主，`plugin-security.md` §2.3 的沙箱就白做了。
2. 合并单元格：只保留左上角文本，其余写空串（与 `.csv` 导出器的平铺规则一致）。
3. 行/列上限（默认 2000 行 × 64 列）：超限直接拒绝并说明，不静默截断（截断等于悄悄改用户数据）。
4. 所有节点在一次事务里建完 → 一次 Ctrl+Z 撤掉整个导入。
"""

from __future__ import annotations

import io

import matia

MAX_ROWS = 2000
MAX_COLS = 64


def _load_sheets(data: bytes):
    try:
        import openpyxl
    except ImportError as e:                     # 真宿主：MT-7024 missing_dependency
        raise RuntimeError("需要 openpyxl（插件安装时未装成功？）") from e

    wb = openpyxl.load_workbook(io.BytesIO(data), data_only=True, read_only=True)
    out = []
    for ws in wb.worksheets:
        rows = []
        for r in ws.iter_rows(values_only=True):
            if len(rows) >= MAX_ROWS + 1:
                raise ValueError(f"sheet {ws.title!r} 超过 {MAX_ROWS} 行上限")
            rows.append(["" if c is None else str(c) for c in r[:MAX_COLS]])
        out.append((ws.title, rows))
    wb.close()
    return out


def import_xlsx(ctx, path):
    """命令入口：path 由 `ui.open_dialog` 或命令参数给出（一次性路径授权）。"""
    doc = ctx.doc
    data = matia.fs.read_bytes(path)
    sheets = _load_sheets(data)
    if not sheets:
        raise ValueError("工作簿里没有 sheet")

    table_list = doc.select(kind="TableList")
    if not table_list:
        raise ValueError("文档里没有 TableList 容器（先插入一个表格区）")
    parent = table_list[0].id

    created = {"tables": 0, "rows": 0, "cells": 0}
    with doc.transaction(f"导入 {path}"):
        for title, rows in sheets:
            tbl_id = doc.insert(parent, len(doc.children(parent)),
                                matia.NodeSpec("Table", title, {"_src": "xlsx"}))
            created["tables"] += 1
            for row in rows:
                row_id = doc.insert(tbl_id, len(doc.children(tbl_id)),
                                    matia.NodeSpec("TableRow", ""))
                created["rows"] += 1
                for cell in row:
                    doc.insert(row_id, len(doc.children(row_id)),
                               matia.NodeSpec("TableCell", cell))
                    created["cells"] += 1

    ctx.log("info", f"导入 {created}")
    matia.ui.notify(
        f"已导入 {created['tables']} 张表 / {created['rows']} 行 / {created['cells']} 格",
        level="info")
    return created


def on_command(ctx):
    path = ctx.argv.get("path")
    if not path:
        path = matia.ui.open_dialog(kind="open_file", filters=["*.xlsx"])
    if not path:
        return None
    return import_xlsx(ctx, path)
```

### 3.4 测试

<!-- file: ex3_xlsx/tests/test_main.py -->
```python
"""示例 3 的测试：造真 xlsx（openpyxl）→ 导入 → 断言节点树。"""

import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

import openpyxl                    # noqa: E402
import matia                       # noqa: E402
from matia import testing          # noqa: E402
import main                        # noqa: E402


class TestImport(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.path = os.path.join(self.tmp.name, "score.xlsx")
        wb = openpyxl.Workbook()
        ws = wb.active
        ws.title = "成绩"
        ws.append(["学号", "姓名", "分数"])
        ws.append([1, "张三", 92])
        ws.append([2, "李四", 88])
        ws2 = wb.create_sheet("名单")
        ws2.append(["备注"])
        wb.save(self.path)
        matia.fs.set_roots(read=[self.tmp.name], write=[self.tmp.name])

    def tearDown(self):
        self.tmp.cleanup()
        matia.fs.set_roots(read=[], write=[])

    def _doc(self):
        d = testing.new_doc("Document", "book")
        d.insert(d.root_id, len(d.children(d.root_id)), testing.spec("TableList", ""))
        return d

    def test_imports_every_sheet(self):
        d = self._doc()
        r = main.import_xlsx(testing.ctx(d), self.path)
        self.assertEqual(r["tables"], 2)
        self.assertEqual(r["rows"], 4)
        self.assertEqual(r["cells"], 10)          # 3 列×3 行 + 1 列×1 行
        tables = d.select(kind="Table")
        self.assertEqual([t.text for t in tables], ["成绩", "名单"])

    def test_cell_text_is_exact(self):
        d = self._doc()
        main.import_xlsx(testing.ctx(d), self.path)
        first_row = d.children(d.select(kind="Table")[0].id)[0]
        self.assertEqual([c.text for c in d.children(first_row.id)], ["学号", "姓名", "分数"])
        second_row = d.children(d.select(kind="Table")[0].id)[1]
        self.assertEqual([c.text for c in d.children(second_row.id)], ["1", "张三", "92"])

    def test_one_transaction(self):
        d = self._doc()
        before = testing.history_depth(d)
        main.import_xlsx(testing.ctx(d), self.path)
        self.assertEqual(testing.history_depth(d) - before, 1)


if __name__ == "__main__":
    unittest.main()
```

### 3.5 预期效果

| 输入 | 输出 |
|---|---|
| `score.xlsx`（2 sheet：3 列×3 行 + 1 列×1 行） | `TableList` 下 2 个 `Table`，共 4 行、10 格 |
| 数字 `92` | 文本 `"92"`（不转 float，跨端一致） |
| >2000 行 | `ValueError`："超过 2000 行上限"（不静默截断） |
| 撤销 | 一次 Ctrl+Z 撤掉整个导入（一次事务 → 一个 patch） |
| 导出 | 节点在文档里、能存能导出 **JSON/结构**；**表格版式暂不排版**（引擎侧现状，见 §3.1） |

### 3.6 怎么测

```bash
cd /tmp/matia-ex && PYTHONPATH=/tmp/matia-ex/_stub python3 -m unittest discover -s ex3_xlsx/tests -t ex3_xlsx -v
# 依赖：python3 -m pip install openpyxl==3.1.5   （本机实测 3.1.5）
```

---

## 4. 附录 A：让示例今天就能跑的参考宿主（stub）

> **这不是产品代码**，是"规格可执行性"的夹具。它实现 `plugin-spec.md` §3 的**子集**
> （示例用到的那部分），语义与规格一致（含"`insert` 只允许追加""错误是值""一次事务一个 patch"）。
> 真宿主（`crates/matia-plugin`）落地后，这些测试应当**换到真宿主上继续跑**（T-34 的验收动作）。

### 4.1 `matia.py`（宿主注入模块的替身）

<!-- file: _stub/matia/__init__.py -->
```python
"""参考宿主注入的 `matia` 模块（stub）。真宿主的 Python shim 里每个函数只有一行 `_rpc(...)`。"""

from __future__ import annotations

import os
from dataclasses import dataclass, field

API_VERSION = "1.0"
CAPABILITIES = frozenset({"doc.read", "doc.write", "doc.walk", "ui.command"})
# 注意：不含 "doc.props" —— v1 的属性通道未落地（spec §3.13）

__all__ = ["NodeSpec", "NodeView", "Document", "PluginError", "api_version",
           "capabilities", "data_dir", "fs", "settings", "ui", "Context", "testing"]


class PluginError(Exception):
    """宿主侧错误（真宿主用 MT-xxxx 编号 + detail）。"""

    def __init__(self, code: str, detail: str = ""):
        super().__init__(f"{code}: {detail}" if detail else code)
        self.code = code
        self.detail = detail


class PluginPathDenied(PluginError):
    def __init__(self, path):
        super().__init__("MT-7019", f"path_denied: {path}")


class PluginReadonlyHook(PluginError):
    def __init__(self, hook):
        super().__init__("MT-7017", f"readonly_hook: hook={hook}")


class PluginIndexOutOfRange(PluginError):
    def __init__(self, index, limit):
        super().__init__("MT-7014", f"index_out_of_range: {index} (limit={limit})")


@dataclass
class NodeSpec:
    """插件构造新节点的唯一入参形态（spec §3.3）。"""

    kind: str
    text: str = ""
    props: dict = field(default_factory=dict)
    children: list = field(default_factory=list)
    id: str | None = None


@dataclass
class NodeView:
    """只读快照（spec §3.0）。"""

    id: str
    kind: str
    text: str
    parent: str | None
    index: int
    unknown: bool
    props: dict


@dataclass
class _Node:
    id: str
    kind: str
    text: str
    parent: str | None
    props: dict = field(default_factory=dict)
    unknown: bool = False


class Document:
    """参考宿主的文档实现：扁平存放 + 父 id，与 `doc::Tree` 同构（只是用 id 不用下标）。"""

    def __init__(self, root_kind="Document", root_text=""):
        self._nodes: list[_Node] = []
        self._seq: dict[str, int] = {}
        self._working: list[_Node] | None = None
        self._txn_depth = 0
        self._readonly_hook: str | None = None
        self.patch_count = 0
        self.undo_label: str | None = None
        self._root = self._new(root_kind, root_text, None)

    # ---------------- 内部

    def _nodes_now(self):
        return self._working if self._working is not None else self._nodes

    # id 前缀：与 bench/ 语料一致（Exercise→ex / Heading→h / TableCell→tcell…），
    # 未登记的 kind 取小写前 3 个字母（spec §3.3 的 id 分配规则）
    _PREFIX = {"Document": "doc", "Section": "sec", "Chapter": "ch", "Heading": "h",
               "Paragraph": "par", "Exercise": "ex", "Answer": "ans", "Table": "tab",
               "TableRow": "trow", "TableCell": "tcell", "TableList": "tlst",
               "ReferenceList": "refl", "TOC": "toc"}

    def _new(self, kind, text, parent, props=None):
        prefix = self._PREFIX.get(kind) or ("".join(
            ch for ch in kind.lower() if ch.isalpha())[:3] or "nd")
        self._seq[prefix] = self._seq.get(prefix, 0) + 1
        nid = f"{prefix}-{self._seq[prefix]:04d}"
        self._nodes_now().append(_Node(nid, kind, text, parent, dict(props or {})))
        return nid

    def _find(self, node_id):
        for n in self._nodes_now():
            if n.id == node_id:
                return n
        return None

    def _require_writable(self):
        if self._readonly_hook:
            raise PluginReadonlyHook(self._readonly_hook)
        if self._working is None:
            # 没有显式事务时隐式开一个（对应 spec §3.5 R1）
            self._working = [_Node(**vars(n)) for n in self._nodes]

    def _view(self, n):
        siblings = [x for x in self._nodes_now() if x.parent == n.parent]
        return NodeView(n.id, n.kind, n.text, n.parent,
                        siblings.index(n), n.unknown, dict(n.props))

    # ---------------- 读（spec §3.1 / §3.2）

    @property
    def root_id(self):
        return self._root

    def root(self):
        return self._view(self._find(self._root))

    def get(self, node_id):
        n = self._find(node_id)
        return self._view(n) if n else None

    def exists(self, node_id):
        return self._find(node_id) is not None

    def select(self, kind=None, *, id=None, props=None, within=None, limit=None):
        if id is not None:
            n = self._find(id)
            return [self._view(n)] if n else []
        kinds = None
        if kind is not None:
            kinds = {kind} if isinstance(kind, str) else set(kind)
        allowed = None
        if within is not None:
            allowed, stack = set(), [within]
            while stack:
                cur = stack.pop()
                allowed.add(cur)
                stack.extend(c.id for c in self._nodes_now() if c.parent == cur)
        out = []
        for n in self._nodes_now():
            if kinds is not None and n.kind not in kinds:
                continue
            if allowed is not None and n.id not in allowed:
                continue
            if props and any(n.props.get(k) != v for k, v in props.items()):
                continue
            out.append(self._view(n))
            if limit is not None and len(out) >= limit:
                break
        return out

    def children(self, parent_id, kind=None):
        kinds = None
        if kind is not None:
            kinds = {kind} if isinstance(kind, str) else set(kind)
        return [self._view(n) for n in self._nodes_now()
                if n.parent == parent_id and (kinds is None or n.kind in kinds)]

    def parent(self, node_id):
        n = self._find(node_id)
        if not n or n.parent is None:
            return None
        return self.get(n.parent)

    def ancestors(self, node_id):
        out, cur = [], self.parent(node_id)
        while cur is not None:
            out.append(cur)
            cur = self.parent(cur.id)
        return out

    def siblings(self, node_id, include_self=False):
        n = self._find(node_id)
        if not n:
            return []
        sibs = [self._view(x) for x in self._nodes_now() if x.parent == n.parent]
        return sibs if include_self else [s for s in sibs if s.id != node_id]

    def text(self, node_id, deep=False):
        n = self._find(node_id)
        if not n:
            return ""
        if not deep:
            return n.text
        parts = [n.text] if n.text else []
        stack = [n.id]
        while stack:
            cur = stack.pop()
            kids = [x for x in self._nodes_now() if x.parent == cur]
            stack.extend(k.id for k in kids)
            parts.extend(k.text for k in kids if k.text)
        return "\n".join(parts)

    def count(self, kind=None):
        return len(self.select(kind=kind))

    def nearest(self, node_id, kind):
        cur = self.get(node_id)
        while cur is not None:
            if cur.kind == kind:
                return cur
            cur = self.parent(cur.id)
        return None

    def info(self):
        return {"format_version": 3, "node_count": len(self._nodes_now()),
                "path": None, "dirty": self.patch_count > 0,
                "capabilities": sorted(CAPABILITIES)}

    def walk(self, start=None, kind=None, order="pre"):
        start = start or self._root
        kinds = None if kind is None else ({kind} if isinstance(kind, str) else set(kind))

        def kids(nid):
            return [n for n in self._nodes_now() if n.parent == nid]

        if order == "flat":
            picked = [n for n in self._nodes_now() if kinds is None or n.kind in kinds]
            return iter([self._view(n) for n in picked])

        out = []

        def rec(nid):
            n = self._find(nid)
            if not n:
                return
            if order == "pre" and (kinds is None or n.kind in kinds):
                out.append(n)
            for k in kids(nid):
                rec(k.id)
            if order == "post" and (kinds is None or n.kind in kinds):
                out.append(n)

        rec(start)
        return iter([self._view(n) for n in out])

    def path(self, node_id):
        return [a.id for a in reversed(self.ancestors(node_id))]

    def index_path(self, node_id):
        out, cur = [], node_id
        while True:
            v = self.get(cur)
            if v is None or v.parent is None:
                break
            out.append(v.index)
            cur = v.parent
        return list(reversed(out))

    # ---------------- 写（spec §3.3）

    def insert(self, parent_id, index, node):
        self._require_writable()
        if self._find(parent_id) is None:
            raise PluginError("MT-7010", f"no_such_parent: {parent_id}")
        sibs = self.children(parent_id)
        if index < 0 or index > len(sibs):
            raise PluginIndexOutOfRange(index, len(sibs))
        # v1 规则：只允许追加（spec §3.14 的 Y 方案）
        if index != len(sibs):
            raise PluginError(
                "MT-7014",
                f"index_out_of_range: v1 只允许 index == {len(sibs)}（追加），收到 {index}")
        spec = node if isinstance(node, NodeSpec) else NodeSpec(**node)
        nid = self._new(spec.kind, spec.text, parent_id, spec.props)
        for child in spec.children:
            self.insert(nid, len(self.children(nid)), child)
        return nid

    def insert_many(self, parent_id, index, nodes):
        return [self.insert(parent_id, index + i, n) for i, n in enumerate(nodes)]

    def update(self, node_id, *, text=None, props=None):
        self._require_writable()
        n = self._find(node_id)
        if n is None:
            raise PluginError("MT-7010", f"no_such_node: {node_id}")
        if text is None and props is None:
            return None
        if text is not None:
            n.text = text
        if props is not None:
            n.props.update(props)
        return None

    def set_props(self, node_id, key, value):
        return self.update(node_id, props={key: value})

    def remove_props(self, node_id, keys):
        self._require_writable()
        n = self._find(node_id)
        for k in keys:
            n.props.pop(k, None)

    def delete(self, node_id, *, cascade=True):
        self._require_writable()
        nodes = self._nodes_now()
        if not cascade and any(c.parent == node_id for c in nodes):
            raise PluginError("MT-7015", f"has_children: {node_id}")
        victims, stack = {node_id}, [node_id]
        while stack:
            cur = stack.pop()
            ks = [c.id for c in nodes if c.parent == cur]
            victims.update(ks)
            stack.extend(ks)
        before = len(nodes)
        nodes[:] = [x for x in nodes if x.id not in victims]
        return before - len(nodes)

    def move(self, node_id, new_parent_id, index):
        raise NotImplementedError("示例不用 move（v1 的 move 是结构操作，见 spec §3.14）")

    def duplicate(self, node_id, *, deep=True):
        raise NotImplementedError("示例不用 duplicate")

    def replace_text(self, node_id, old, new, count=1):
        n = self._find(node_id)
        times = n.text.count(old) if count == 0 else min(count, n.text.count(old))
        self.update(node_id, text=n.text.replace(old, new, count if count else -1))
        return times

    # ---------------- 事务（spec §3.5）

    def transaction(self, label=None):
        return _Txn(self, label)

    def commit(self, label):
        if self._working is None:
            return
        self._nodes = self._working
        self._working = None
        self.patch_count += 1
        self.undo_label = label


class _Txn:
    def __init__(self, doc, label):
        self.doc, self.label = doc, label

    def __enter__(self):
        self.doc._require_writable()
        self.doc._txn_depth += 1
        return self

    def __exit__(self, exc_type, exc, tb):
        self.doc._txn_depth -= 1
        if exc_type is not None:
            self.doc._working = None          # 回滚：丢弃工作树
            return False
        if self.doc._txn_depth == 0:
            self.doc.commit(self.label)
        return False


def api_version():
    return API_VERSION


def capabilities():
    return CAPABILITIES


def data_dir():
    return os.environ.get("MATIA_PLUGIN_DATA", "/tmp/matia-plugin-data")


class _Fs:
    """沙箱文件系统：只允许显式挂上的根（spec §3.8 / 安全 §2.3）。"""

    def __init__(self):
        self._read: list[str] = []
        self._write: list[str] = []

    def set_roots(self, read=(), write=()):
        self._read = [os.path.realpath(p) for p in read]
        self._write = [os.path.realpath(p) for p in write]

    def _resolve(self, path, roots):
        if os.path.isabs(path):
            candidates = [os.path.realpath(path)]
        else:
            # 相对路径：先按插件数据目录解析，再按各挂载根解析（与真宿主一致）
            candidates = [os.path.realpath(os.path.join(data_dir(), path))]
            candidates += [os.path.realpath(os.path.join(r, path)) for r in roots]
        for p in candidates:
            if any(p == r or p.startswith(r + os.sep) for r in roots):
                return p
        raise PluginPathDenied(path)

    def read_text(self, path, encoding="utf-8"):
        with open(self._resolve(path, self._read), "r", encoding=encoding) as f:
            return f.read()

    def read_bytes(self, path):
        with open(self._resolve(path, self._read), "rb") as f:
            return f.read()

    def list_dir(self, path):
        root = self._resolve(path, self._read + self._write)
        return [{"name": n, "is_dir": os.path.isdir(os.path.join(root, n)),
                 "size": os.path.getsize(os.path.join(root, n))}
                for n in sorted(os.listdir(root))]

    def exists(self, path):
        try:
            return os.path.exists(self._resolve(path, self._read + self._write))
        except PluginPathDenied:
            return False

    def write_text(self, path, text, *, encoding="utf-8", atomic=True):
        target = self._resolve(path, self._write)
        tmp = target + ".tmp"
        with open(tmp, "w", encoding=encoding) as f:
            f.write(text)
        os.replace(tmp, target)          # 原子写（spec §3.7）


class _Ui:
    def __init__(self):
        self.notifications: list[tuple[str, str]] = []
        self._pending_dialog: str | None = None

    def notify(self, text, level="info"):
        self.notifications.append((level, text))

    def register_command(self, spec):
        return None

    def menu(self, item):
        return None

    def open_dialog(self, kind="open_file", filters=None):
        path, self._pending_dialog = self._pending_dialog, None
        return path


class _Settings:
    def __init__(self):
        self._d: dict = {}

    def get(self, key, default=None):
        return self._d.get(key, default)

    def set(self, key, value):
        self._d[key] = value


fs = _Fs()
ui = _Ui()
settings = _Settings()

# 放在末尾：`context` 反向 import 本模块的符号（避免循环导入）
from .context import Context, testing  # noqa: E402,F401
```

### 4.2 `context.py`：`Context` 与 `testing` 夹具

<!-- file: _stub/matia/context.py -->
```python
"""`Context`（spec §3.6）与测试夹具 `testing` 的参考实现。"""

from __future__ import annotations

import datetime
import re

from . import Document, capabilities, fs, settings, ui

_CHAPTER_IN_TEXT = re.compile(r"^第\s*(\d+)\s*章")


class Context:
    def __init__(self, doc: Document, *, hook="manual", argv=None, locale="zh-Hans",
                 readonly=False):
        self._doc = doc
        self._hook = hook
        self._argv = dict(argv or {})
        self._locale = locale
        self._readonly = readonly
        self._now = datetime.datetime(2026, 12, 12, 0, 0, 0)   # 冻结时间（确定性）

    # ---- 属性
    @property
    def doc(self):
        return self._doc

    @property
    def plugin_id(self):
        return "com.example.example"

    @property
    def hook(self):
        return self._hook

    @property
    def locale(self):
        return self._locale

    @property
    def argv(self):
        return dict(self._argv)

    @property
    def now_utc(self):
        return self._now

    @property
    def selection(self):
        return None                     # 无 GUI 上下文时恒为 None（spec §3.4）

    @property
    def chapter(self):
        """按 spec §3.6 的定义算当前章标签。"""
        node = self._anchor()
        while node is not None:
            if node.kind == "Chapter":
                return (node.text or "").strip() or ""
            m = _CHAPTER_IN_TEXT.match((node.text or "").strip())
            if node.kind == "Heading" and m:
                return m.group(1)
            parent = self._doc.parent(node.id)
            node = parent if parent is not None else None
        return ""

    def _anchor(self):
        nodes = list(self._doc.walk(order="pre"))
        return nodes[0] if nodes else None

    def log(self, level, msg):
        print(f"[{level}] {msg}")


class _Testing:
    """测试夹具：造文档、造 spec、造 Context、查撤销深度。"""

    NodeSpec = None

    def __init__(self):
        from . import NodeSpec
        self.NodeSpec = NodeSpec

    def new_doc(self, kind="Document", text=""):
        return Document(kind, text)

    def spec(self, kind, text="", props=None):
        return self.NodeSpec(kind, text, dict(props or {}))

    def ctx(self, doc, **kw):
        return Context(doc, **kw)

    def history_depth(self, doc):
        return doc.patch_count


testing = _Testing()
```

### 4.3 `run_demo.py`：三个"真实效果"演示

<!-- file: _host/run_demo.py -->
```python
"""跑一个示例插件并把改动前后的文档打印出来（验证 §4 的 PS-X4/X5/X6）。

用法：PYTHONPATH=/tmp/matia-ex/_stub python3 _host/run_demo.py ex1_jiaofu
"""

from __future__ import annotations

import importlib.util
import os
import sys

sys.path.insert(0, os.environ.get("MATIA_STUB", "/tmp/matia-ex/_stub"))

import matia                                   # noqa: E402
from matia.context import testing              # noqa: E402


def load_main(case_dir):
    spec = importlib.util.spec_from_file_location(f"{case_dir}.main",
                                                 os.path.join(case_dir, "main.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def demo_jiaofu(main):
    d = testing.new_doc("Document", "book")

    def append(parent, spec):
        return d.insert(parent, len(d.children(parent)), spec)

    for ch in ("1", "2"):
        ch_id = append(d.root_id, testing.spec("Chapter", ch))
        for i in range(1, 4):
            ex = append(ch_id, testing.spec("Exercise", f"第{i}题：计算行列式"))
            append(ex, testing.spec("Answer", f"[[ref:{ex}]] 解：按第一行展开"))
    print("改前题目：", [n.text for n in d.select(kind="Exercise")])
    print("改前答案：", [n.text for n in d.select(kind="Answer")])
    r = main.renumber(testing.ctx(d))
    print("改后题目：", [n.text for n in d.select(kind="Exercise")])
    print("改后答案：", [n.text for n in d.select(kind="Answer")])
    print("返回值：", r, "| 撤销步数：", testing.history_depth(d),
          "| 标签：", d.undo_label)


def demo_bib(main):
    import json
    import tempfile

    tmp = tempfile.mkdtemp()
    refs = [
        {"key": "hu2008", "type": "M", "authors": ["胡乔木"], "title": "中国共产党的三十年",
         "place": "北京", "publisher": "人民出版社", "year": "2008", "pages": "25-26"},
        {"key": "li2008", "type": "J", "authors": ["李炳穆"], "title": "韩国图书馆法",
         "journal": "图书情报工作", "year": "2008", "volume": "52", "issue": "6", "pages": "6-12"},
        {"key": "web2021", "type": "EB/OL", "authors": ["中国国家图书馆"], "title": "馆藏目录",
         "url": "https://TARGET.example/catalog", "updated": "2021-01-01", "cited": "2026-12-12"},
    ]
    with open(os.path.join(tmp, "references.json"), "w", encoding="utf-8") as f:
        json.dump(refs, f, ensure_ascii=False)
    matia.fs.set_roots(read=[tmp], write=[tmp])

    d = testing.new_doc("Document", "paper")
    d.insert(d.root_id, 0, testing.spec("Paragraph", "见 [ref:li2008]，另见 [ref:hu2008]。"))
    d.insert(d.root_id, 1, testing.spec("ReferenceList", ""))
    r = main.format_references(testing.ctx(d))
    for n in d.children(d.select(kind="ReferenceList")[0].id):
        print("  ", n.text)
    print("返回值：", r)


def demo_xlsx(main):
    import tempfile

    import openpyxl

    tmp = tempfile.mkdtemp()
    path = os.path.join(tmp, "score.xlsx")
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "成绩"
    ws.append(["学号", "姓名", "分数"])
    ws.append([1, "张三", 92])
    ws.append([2, "李四", 88])
    wb.create_sheet("名单").append(["备注"])
    wb.save(path)
    matia.fs.set_roots(read=[tmp], write=[tmp])

    d = testing.new_doc("Document", "book")
    d.insert(d.root_id, 0, testing.spec("TableList", ""))
    r = main.import_xlsx(testing.ctx(d), path)
    print("表：", [t.text for t in d.select(kind="Table")])
    print("首表首行：", [c.text for c in d.children(
        d.children(d.select(kind="Table")[0].id)[0].id)])
    print("返回值：", r)


if __name__ == "__main__":
    case = sys.argv[1]
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    mod = load_main(os.path.join(root, case))
    {"ex1_jiaofu": demo_jiaofu, "ex2_bib": demo_bib, "ex3_xlsx": demo_xlsx}[case](mod)
```

### 4.4 抽取器 `tools_md_extract.py`

<!-- file: tools_md_extract.py -->
```python
#!/usr/bin/env python3
"""把 Markdown 里的 `<!-- file: path -->` + 紧随的代码块抽成真实文件。

用途：让"文档里的代码"与"实跑的代码"**是同一份**（不然文档一定会漂）。
用法：python3 tools_md_extract.py plugin-examples.md -o /tmp/matia-ex
"""

from __future__ import annotations

import argparse
import os
import re
import sys

FILE_RE = re.compile(r"^<!--\s*file:\s*(\S+)\s*-->$")
FENCE_RE = re.compile(r"^```[a-zA-Z0-9_+-]*$")


def extract(md_path: str):
    out = []
    with open(md_path, encoding="utf-8") as f:
        lines = f.read().splitlines()
    i = 0
    while i < len(lines):
        m = FILE_RE.match(lines[i].strip())
        if not m:
            i += 1
            continue
        rel = m.group(1)
        i += 1
        while i < len(lines) and not FENCE_RE.match(lines[i].strip()):
            i += 1
        if i >= len(lines):
            raise SystemExit(f"{rel}: 代码块缺失")
        i += 1
        body = []
        while i < len(lines) and lines[i].strip() != "```":
            body.append(lines[i])
            i += 1
        i += 1
        out.append((rel, "\n".join(body) + "\n"))
    return out


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("md")
    ap.add_argument("-o", "--out", required=True)
    args = ap.parse_args(argv)
    files = extract(args.md)
    for rel, body in files:
        dst = os.path.join(args.out, rel)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        with open(dst, "w", encoding="utf-8") as f:
            f.write(body)
    print(f"抽出 {len(files)} 个文件 → {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
```

### 4.5 测试占位 `tests/__init__.py`

<!-- file: ex1_jiaofu/tests/__init__.py -->
```python
```

<!-- file: ex2_bib/tests/__init__.py -->
```python
```

<!-- file: ex3_xlsx/tests/__init__.py -->
```python
```

### 4.6 参考宿主的已知差异（诚实清单，别把 stub 当宿主的完成度）

| 项 | stub 的行为 | 真宿主（规格要求） |
|---|---|---|
| 权限检查 | **没有**（stub 不模拟 `plugin-security.md` 的 L1/L2） | 每个 RPC 先过 `perm.rs::check()` |
| `props` | 可写、**不落盘**（v1 无属性通道） | `capabilities()` 不含 `doc.props`，调用即 `MT-7012` |
| `Selection` | 恒为 `None` | 有 GUI 上下文时给出块级选区 |
| `move` / `duplicate` | `NotImplementedError` | 结构性操作（依赖新增任务 A 的结构性 patch） |
| `insert` 的 `index` | 只允许 `== len(children)`（**与规格的 v1 限制一致**） | 同左，直到结构性 patch 落地 |
| 撤销栈 | 只记 `patch_count` / `undo_label`，不做 diff | `Patch::from_diff` + 按插件分桶 + 全局 seq（spec §5.9） |
| 超时 / 崩溃 | 不存在（同进程执行） | worker 进程 + deadline + SIGKILL 阶梯（spec §5.5） |
| 打开文档 | 由测试构造 | `.mta` 容器 + 特性门（`MT-1005`） |
| id 前缀 | 与 `bench/` 语料一致（`Exercise→ex`、`Heading→h`、`TableCell→tcell`） | 同左；未登记的 kind 取小写前 3 字母 |

---

## 5. 从示例到真宿主：差异清单（T-34 的验收动作）

| 示例里的写法 | 真宿主（`crates/matia-plugin`） | 谁改 |
|---|---|---|
| `import matia`（stub 有本地实现） | shim 里每个函数**只有一行 `_rpc(...)`**，没有本地逻辑（`test_shim_has_no_local_logic`） | T-30 |
| `from matia import testing` | **不存在**；测试改用 `matia.testing`（宿主提供的夹具，仅 `--test` 模式加载）或直接构造 `.mta` | T-34 |
| `doc.update(ex.id, text=...)` | 同签名，但走 RPC；事务由宿主在钩子边界开（插件不用自己开） | T-33 |
| `insert` 只允许追加 | 同样限制，直到结构性 patch（新增任务 A）落地 | T-32 + A |
| 错误是 Python 异常 | 异常 → `MT-7xxx` + `detail`（`PluginError` 的 `code` 属性保留） | T-30 |
| `matia.ui.notify(...)` | 真宿主节流 1 条/2 s（安全 §2.2） | T-30 |
| `openpyxl` 从系统装 | 每插件 venv，`--require-hashes --only-binary`（spec §7.2） | T-30 |
| `fs.read_bytes(path)` | 路径先过沙箱（安全 §2.3），并受 `PathGrant` 约束 | T-30 |
| 平台 | `platforms` 不含 `ohos` → 鸿蒙上**安装即拒**（spec §7.5） | 新增任务 C |
```
