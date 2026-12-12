#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""S-07 性能语料生成器：20 页 A4 中文讲义，**字形密度 ≥1500 字形/页**（D-20）。

为什么需要这个生成器（`docs/dev/spec-gaps.md` S-07 / `docs/dev/work-split.md` T-056）：

    `matia bench` 自带合成语料只有 **637 字形/页**（稀疏），30 ms/页的预算
    （`crates/matia-core/src/budget.rs::PAGE_LAYOUT`）在那个密度下可以永远绿。
    D-20 的裁决是：**性能语料必须 ≥1500 字形/页**，否则测出来的 ms/页 不可比。
    所以把"语料"从 CLI 里拆出来，做成可复现（固定种子）的纯文本：

        bench/perf-corpus/gen.py  →  out/perf-corpus/lesson-20p.txt
                                        （生成物写 out/，**不入库**，见 .gitignore）

用法：

    # 默认：20 页、种子 20261213、高密度（≥1500 字形/页）
    python3 bench/perf-corpus/gen.py --out out/perf-corpus --pages 20 --seed 20261213

    # 负控制用：低密度语料（标题密集、短标题多 → 每页字形很少，必须 <1500）
    python3 bench/perf-corpus/gen.py --out out/perf-corpus-sparse --pages 20 \
        --seed 20261213 --flavor sparse

    # 只打印统计、不写文件
    python3 bench/perf-corpus/gen.py --stdout --stats

输出文件名与内容：

    <out>/lesson-<pages>p.txt            flavor=dense（默认）
    <out>/lesson-<pages>p-sparse.txt     flavor=sparse（负控制注入用）

**密度怎么核算**（不要用字符数估，必须实测）：

    glyphs_per_page = 排版结果里的 glyph_count ÷ pages
                    = `matia typeset` 打印的"排版完成：N 页 / M 块 / K 个字形"

本生成器**不**调用 CLI、不猜页数——「页」是排版出来的，不是切出来的。
生成的文件只是**输入文本**；真实页数与字形数由 `tools/measure-perf.py` 实测。

可复现性：只用标准库 `random.Random(seed)`，同一 `--seed`/`--pages`/`--flavor`
→ 输出逐字节相同（换行固定 `\\n`，UTF-8 无 BOM）。
"""

import argparse
import os
import random
import sys

#: D-20 裁决的字形密度下限（字形/页）。见 docs/dev/perf-measurement.md §3。
DENSITY_MIN = 1500

#: 默认种子（2026-12-13，D-20 裁决日）。换种子 = 换语料，必须重记基线。
DEFAULT_SEED = 20261213
DEFAULT_PAGES = 20
#: 每页目标字符数（dense）。**这是按当前 HEAD 实测校准出来的**，不是理论值：
#: A4 210×297mm、25mm 边距、正文 10.5pt、行距 1.5、本生成器的段落结构下，
#: 实测 ≈1570 字符/页 → `--pages 20` 排出 20 页、约 1584 字形/页（≥1500）。
#: 换排版参数/换引擎后页数会漂移：先跑 measure-perf 看实测，再回来调这个值。
DEFAULT_CHARS_PER_PAGE = 1570

# ---------------------------------------------------------------------------
# 语料词库：只描述"中文讲义/教材"的常见句式，随机拼接出成段的连贯正文。
# 刻意不含任何生僻字/emoji/竖排字符——语料要测的是排版吞吐，不是字体回退。
# ---------------------------------------------------------------------------

SUBJECTS = [
    "二次函数的图像",
    "一元二次方程的判别式",
    "函数的单调性与最值",
    "配方法的基本步骤",
    "不等式的解集",
    "数列的通项公式",
    "等差数列的求和",
    "三角函数的周期性",
    "向量的数量积",
    "直线的斜率与倾斜角",
    "圆的方程与切线",
    "概率的古典定义",
    "排列与组合的计数",
    "导数的几何意义",
    "定积分的面积解释",
    "指数函数与对数函数",
    "复数的三角形式",
    "平面与平面的位置关系",
    "统计中的均值与方差",
    "线性规划的目标函数",
    "集合的交并补运算",
    "逻辑联结词与真假值",
    "推理与证明的一般方法",
    "算法流程图的三种结构",
    "矩阵的初等变换",
    "参数方程与普通方程",
    "极坐标与直角坐标",
    "空间向量的坐标运算",
    "二项式定理的展开",
    "随机变量的分布列",
]

PREDICATES = [
    "决定了题目能不能用同一套方法解决",
    "是这一步最容易被忽略的条件",
    "必须与定义域一起讨论才有意义",
    "可以翻译成一次配方或一次判别式计算",
    "在区间端点处往往取到不同的值",
    "要求我们先判断符号再作结论",
    "把几何问题转化成了代数问题",
    "提供了检验答案是否合理的第二条路径",
    "背后的理由比公式本身更值得记住",
    "在综合题里通常作为中间步骤出现",
    "需要区分充分条件与必要条件",
    "写成标准形式以后结构会清楚很多",
    "与前一节的结论互为补充",
    "只在一段区间上成立而不是处处成立",
    "给出了一个可以逐条核对的判定流程",
    "不能凭直觉跳过分类讨论这一步",
    "构成了本章后续内容的基础",
    "把抽象的定义落到了具体的计算上",
    "提示我们把两个方向分开处理",
    "在考试中经常以反例的形式出现",
]

TAILS = [
    "因此先算清楚再动笔，比背结论更可靠",
    "这一步的检验不能省，否则答案会失去意义",
    "把两种写法都写一遍，能看出它们各自的信息侧重",
    "建议在草稿上把条件逐条列出，再开始计算",
    "遇到不确定的符号，先代一个具体数字试探",
    "这类问题的共同点是最后的答案必须落回区间内",
    "如果只记公式而不理解来由，换一组数据就会出错",
    "把图形画出来，往往比纯代数更快发现错误",
    "书写时要把定义域写在最前面，避免后面反复修改",
    "对照前面的例题，可以看出方法其实只有一条主线",
]

CONNECTORS = [
    "由此",
    "进一步看",
    "需要注意的是",
    "反过来",
    "在此基础上",
    "与此同时",
    "换句话说",
    "更重要的是",
    "具体来说",
    "从另一个角度说",
    "先给结论",
    "举个例子",
]

LEADS = [
    "这一节围绕",
    "本章的核心是",
    "先说明一点：",
    "把上一节的结论推广一步，",
    "在进入计算之前，",
    "我们关心的第一件事是",
]

#: 段首标题（稀疏语料的负控制靠"标题多、正文少"把密度压下去）。
HEADING_TEMPLATES = [
    "第{n}章　函数的性质与最值",
    "第{n}节　常见题型与解法",
    "{n}.1　定义与基本结论",
    "{n}.2　典型例题分析",
    "{n}.3　易错点与检查清单",
    "{n}.4　课堂练习",
    "第{n}部分　综合应用",
    "第{n}讲　方法归纳",
]

#: 稀疏负控制语料里短标题的正文（要短，才能让"字形/页"远低于 1500）。
SPARSE_TITLES = [
    "复习",
    "例题",
    "小结",
    "练习",
    "归纳",
    "提示",
    "注意",
    "思考",
    "作业",
    "自测",
]


def _sentence(rng, subject=None, predicate=None, tail=None):
    """拼一个中文长句（确定性：全部随机源来自传入的 rng）。"""
    s = subject if subject is not None else rng.choice(SUBJECTS)
    p = predicate if predicate is not None else rng.choice(PREDICATES)
    t = tail if tail is not None else rng.choice(TAILS)
    shape = rng.randrange(4)
    if shape == 0:
        return "%s%s，%s。" % (s, p, t)
    if shape == 1:
        return "%s，%s；%s。" % (rng.choice(CONNECTORS), "%s%s" % (s, p), t)
    if shape == 2:
        return "%s%s。%s，%s。" % (rng.choice(LEADS), "%s%s" % (s, p), t, rng.choice(TAILS))
    return "%s%s，%s，%s。" % (s, p, rng.choice(TAILS), t)


def _paragraph(rng, target_chars):
    """生成一个约 target_chars 个字符的自然段（段内不换行：排版器按空格/标点断行）。"""
    parts = []
    n = 0
    while n < target_chars:
        sent = _sentence(rng)
        parts.append(sent)
        n += len(sent)
    return "".join(parts)


def _heading(rng, idx, extra=None):
    tpl = HEADING_TEMPLATES[idx % len(HEADING_TEMPLATES)]
    text = tpl.format(n=idx + 1)
    if extra:
        text = text + "：" + extra
    return "# " + text


def generate_dense(rng, pages, chars_per_page=DEFAULT_CHARS_PER_PAGE):
    """高密度语料：几乎全是正文段落，每页目标约 1,570 字符（实测 ≥1500 字形/页）。"""
    total = pages * chars_per_page
    blocks = []
    written = 0
    heading_i = 0
    # 每 2 页左右插一个章标题（标题耗行，但只占很小比例，不影响 ≥1500 密度）
    next_heading_at = chars_per_page * 2
    while written < total:
        if written >= next_heading_at:
            blocks.append(_heading(rng, heading_i))
            heading_i += 1
            next_heading_at += chars_per_page * 2
            continue
        para_len = rng.randrange(300, 460)
        para = _paragraph(rng, para_len)
        blocks.append(para)
        written += len(para)
    return blocks


def generate_sparse(rng, pages):
    """低密度语料（负控制用）：标题密集、正文极少 → 每页字形远低于 1500。

    为什么必须"标题密集"才能造出低密度页：`paragraphs_from_text` 没有分页符，
    正文会连续填满每一页。只有"每块只有几个字形、却要占一行标题高度"的块
    才能把「字形数 ÷ 页数」压下去。负控制测的是密度判据，不是真实排版质量。
    """
    # 实测：18pt 标题（1.5 倍行高）每页约排 13 个 → 20 页约需 260 个短标题块。
    per_page = 13
    blocks = []
    idx = 0
    for page in range(pages):
        for k in range(per_page):
            title = rng.choice(SPARSE_TITLES)
            blocks.append(_heading(rng, idx, extra="%d-%d %s" % (page + 1, k + 1, title)))
            idx += 1
    return blocks


def render(blocks):
    """块序列 → typeset 能吃的纯文本：块之间空一行（`paragraphs_from_text` 的口径）。"""
    return "\n\n".join(blocks) + "\n"


def main(argv):
    ap = argparse.ArgumentParser(
        description="S-07 性能语料生成器（20 页 A4 中文，≥1500 字形/页）"
    )
    ap.add_argument("--out", default="out/perf-corpus", help="输出目录（默认 out/perf-corpus）")
    ap.add_argument("--pages", type=int, default=DEFAULT_PAGES, help="目标页数（默认 20）")
    ap.add_argument("--seed", type=int, default=DEFAULT_SEED, help="随机种子（默认 20261213）")
    ap.add_argument(
        "--flavor",
        choices=("dense", "sparse"),
        default="dense",
        help="dense=高密度语料（默认）；sparse=低密度负控制语料",
    )
    ap.add_argument(
        "--chars-per-page",
        type=int,
        default=DEFAULT_CHARS_PER_PAGE,
        help="dense 语料每页目标字符数（默认 %d，按当前 HEAD 校准；改排版参数后需重调）"
        % DEFAULT_CHARS_PER_PAGE,
    )
    ap.add_argument("--stdout", action="store_true", help="把语料打到 stdout（不写文件）")
    ap.add_argument("--stats", action="store_true", help="额外打印字符/块统计")
    args = ap.parse_args(argv)

    if args.pages < 1:
        ap.error("--pages 必须 ≥ 1")
    if args.chars_per_page < 1:
        ap.error("--chars-per-page 必须 ≥ 1")
    rng = random.Random(args.seed)
    if args.flavor == "dense":
        blocks = generate_dense(rng, args.pages, args.chars_per_page)
    else:
        blocks = generate_sparse(rng, args.pages)
    text = render(blocks)
    body_chars = sum(len(b) for b in blocks if not b.startswith("# "))
    chars = body_chars + sum(len(b[2:]) for b in blocks if b.startswith("# "))
    headings = sum(1 for b in blocks if b.startswith("# "))

    # 目标密度只做"是否够格做性能语料"的设计自检；真实页数/字形数必须由
    # tools/measure-perf.py 实测（本生成器不调 CLI、不猜页数）。
    if args.stats or args.stdout:
        est_cpp = chars / max(1, args.pages)
        print(
            "语料：%d 块（标题 %d / 正文 %d），共 %d 字符（正文 %d），"
            "目标 %d 页 → 约 %.0f 字符/页"
            % (
                len(blocks),
                headings,
                len(blocks) - headings,
                chars,
                body_chars,
                args.pages,
                est_cpp,
            ),
            file=sys.stderr,
        )
        print(
            "  注意：字符/页只是设计目标；密度判据 = 实测 glyph_count ÷ 实测 pages "
            "（≥%d 字形/页，D-20）" % DENSITY_MIN,
            file=sys.stderr,
        )

    if args.stdout:
        sys.stdout.write(text)
        return 0

    os.makedirs(args.out, exist_ok=True)
    suffix = "" if args.flavor == "dense" else "-sparse"
    path = os.path.join(args.out, "lesson-%dp%s.txt" % (args.pages, suffix))
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    print(
        "已写出 %s（%d 字节 / %d 块 / %d 字符 / 标题 %d）"
        % (path, len(text.encode("utf-8")), len(blocks), chars, headings),
        file=sys.stderr,
    )
    if args.flavor == "dense":
        print(
            "下一步：python3 tools/measure-perf.py --matia target/debug/matia-cli "
            "--corpus %s" % path,
            file=sys.stderr,
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
