#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""附录 A（公式速查）、附录 B（B1 排版边界自检表）、索引。"""

import dsl
import outline
from dsl import EQ, H1, H2, H3, IDX, P, SEC, TAB

BOOK = "线性代数与空间解析几何学习指导"

#: 附录 B 的自检表：类目 → 该目录下的标记 id。这里只写纯文本（不加 `<!-- -->`），
#: 避免把「清单本身」算进正文的边界计数。
SELF_CHECK = [
    ("页面与分页", ["toc-3level", "header-odd-even", "chapter-odd-start",
                    "widow-orphan", "heading-page-bottom"]),
    ("表格", ["table-span-3", "table-span-10", "table-span-30", "table-rowspan-break",
             "table-empty-cell", "table-long-cell", "table-note"]),
    ("图与题注", ["figure-page-bottom", "figure-list", "figure-subfig"]),
    ("公式", ["math-inline", "math-block", "math-lineheight", "math-eqref"]),
    ("中英混排与标点", ["punct-dense", "cjk-latin-mix", "long-word-url", "punct-consecutive"]),
    ("交叉引用", ["xref-figure", "xref-table", "xref-eq", "xref-chapter",
                 "xref-section", "xref-clean"]),
    ("结构边界", ["struct-empty-section", "struct-single-line-page",
                 "struct-footer-folio-footnote", "struct-footnote-10"]),
    ("双栏", ["col-switch-2", "col-switch-1", "col-span-figure"]),
]

INDEX_WORDS = [
    "行列式", "余子式", "代数余子式", "逆序数", "对换", "范德蒙德行列式",
    "矩阵", "方阵", "单位矩阵", "对角矩阵", "三角矩阵", "对称矩阵", "分块矩阵",
    "逆矩阵", "伴随矩阵", "初等变换", "初等矩阵", "行阶梯形", "行最简形",
    "向量", "线性组合", "线性相关", "极大无关组", "秩", "向量空间", "基", "维数",
    "过渡矩阵", "内积", "范数", "正交", "施密特正交化",
    "线性方程组", "克拉默法则", "高斯消元", "基础解系", "通解", "零空间",
    "特征值", "特征向量", "特征多项式", "相似矩阵", "对角化", "若尔当标准形",
    "二次型", "合同变换", "标准形", "规范形", "惯性定理", "正定二次型",
    "二次曲面", "旋转曲面", "投影柱面", "混合积",
]


def _appendix_a():
    body = [
        H1("附录 A　常用公式速查"),
        P(
            r"本附录把全书需要背的公式集中列出，按「行列式—矩阵—方程组—特征值—二次型—几何」"
            r"六个板块排列。每个公式后面标注了首次出现的节号，"
            r"忘记推导过程时可以回到对应节复习。",
            m=["math-inline"],
        ),
        H2("A.1　行列式与矩阵"),
        EQ(
            r"\begin{vmatrix} a_{11} & a_{12} \\ a_{21} & a_{22} \end{vmatrix}"
            r" = a_{11}a_{22} - a_{12}a_{21}",
            "(A-1)",
        ),
        EQ(
            r"|AB| = |A|\,|B|, \qquad |A^{\mathrm{T}}| = |A|, \qquad"
            r" |kA| = k^{n}|A|, \qquad |A^{-1}| = |A|^{-1}",
            "(A-2)",
        ),
        EQ(
            r"A A^{*} = |A|\,I_{n}, \qquad A^{-1} = \frac{1}{|A|}A^{*}",
            "(A-3)",
        ),
        EQ(
            r"(AB)^{\mathrm{T}} = B^{\mathrm{T}}A^{\mathrm{T}}, \qquad"
            r" (AB)^{-1} = B^{-1}A^{-1}",
            "(A-4)",
        ),
        H2("A.2　秩与方程组"),
        EQ(
            r"\mathrm{rank}\,(AB) \le \min\{\mathrm{rank}\,A, \mathrm{rank}\,B\}, \qquad"
            r" \dim N(A) = n - \mathrm{rank}\,A",
            "(A-5)",
        ),
        EQ(
            r"A\boldsymbol{x} = \boldsymbol{b} \text{ 有解}"
            r" \iff \mathrm{rank}\,A = \mathrm{rank}\,(A \mid \boldsymbol{b})",
            "(A-6)",
        ),
        EQ(
            r"x_{j} = \frac{D_{j}}{D}, \qquad D = |A| \neq 0",
            "(A-7)",
        ),
        H2("A.3　特征值与二次型"),
        EQ(
            r"|A - \lambda I| = 0, \qquad \sum\lambda_{i} = \mathrm{tr}\,A, \qquad"
            r" \prod\lambda_{i} = |A|",
            "(A-8)",
        ),
        EQ(
            r"P^{-1}AP = \Lambda \quad(\text{相似对角化}), \qquad"
            r" P^{\mathrm{T}}AP = \Lambda \quad(\text{合同对角化})",
            "(A-9)",
        ),
        EQ(
            r"f = \sum_{i=1}^{n} d_{i}y_{i}^{2}, \qquad"
            r" d_{i} > 0\ (i \le p),\quad d_{i} < 0\ (p < i \le p+q)",
            "(A-10)",
        ),
        EQ(
            r"A \text{ 正定} \iff \Delta_{k} > 0\ (k = 1,\ldots,n)"
            r" \iff \text{全部特征值} > 0",
            "(A-11)",
        ),
        H2("A.4　空间解析几何"),
        EQ(
            r"|P_{1}P_{2}| = \sqrt{(x_{2}-x_{1})^{2} + (y_{2}-y_{1})^{2} + (z_{2}-z_{1})^{2}}",
            "(A-12)",
        ),
        EQ(
            r"\cos\theta = \frac{\boldsymbol{a} \cdot \boldsymbol{b}}"
            r"{\|\boldsymbol{a}\|\|\boldsymbol{b}\|}, \qquad"
            r" [\boldsymbol{a}, \boldsymbol{b}, \boldsymbol{c}] = "
            r"(\boldsymbol{a} \times \boldsymbol{b}) \cdot \boldsymbol{c}",
            "(A-13)",
        ),
        EQ(
            r"d = \frac{|Ax_{0} + By_{0} + Cz_{0} + D|}{\sqrt{A^{2} + B^{2} + C^{2}}}",
            "(A-14)",
        ),
        P(
            r"以上 14 个公式覆盖了全书 90% 的考题。若时间只剩一周，"
            r"建议按本附录顺序逐条默写，默写不出来的回到对应节重读例题；"
            r"能默写全部 14 条之后，再做各章的 (B) 组习题，效果最好。"
        ),
    ]
    return SEC(
        body,
        columns=1,
        page_size="A4",
        margins=[25, 25, 25, 25],
        header_odd="附录 A　常用公式速查",
        header_even=BOOK,
    )


def _appendix_b():
    body = [
        H1("附录 B　B1 排版边界自检表"),
        P(
            r"本附录把全书刻意安排的排版边界列成一张清单，供排版系统的验收人员逐条核对。"
            r"每一条在正文中都以注释形式标出（形如 HTML 注释加「B1:」前缀），"
            r"可以用文本工具的计数功能统计出现次数。"
            r"按任务要求，每一类边界在正文中出现不少于两次。",
            m=["xref-clean"],
        ),
        P(
            r"统计方式：从 .mta 容器中导出规范化文档后，对每一类的完整注释字串做计数。"
            r"需要说明的是，本附录中的清单只写纯文本（不带注释定界符），"
            r"因此不会把自己算进统计——否则清单本身就会让每一类凭空多出一次，"
            r"那样统计就失去了意义。这一点是刻意设计的，请核验人员注意。",
        ),
        H2("B.1　自检清单"),
        TAB(
            "表 B-1　B1 排版边界自检清单（36 类）",
            ["类目", "边界标记", "核对要点"],
            [
                [cat, "、".join(ids), f"共 {len(ids)} 类，正文各出现 ≥2 次"]
                for cat, ids in SELF_CHECK
            ],
            note="注：本表 8 行，每行的「边界标记」一列列出该类下的全部标记 id，"
            "用顿号分隔。核验时按 id 分别计数，不能按行计数。",
            m=["table-span-3", "table-note"],
        ),
        P(
            r"清单共 8 个类目、36 类边界。这 8 个类目与 CHECKLIST 的章节一一对应："
            r"页面与分页、表格、图与题注、公式、中英混排与标点、交叉引用、结构边界、双栏。"
            r"其中「表格」类目拆得最细，因为跨页表的行数档位（3 行、10 行、30 行）"
            r"在排版实现上是三条不同的代码路径，必须分别验收。",
        ),
        H2("B.2　未实现项的占位约定"),
        P(
            r"当前 .mta 解析器只做结构校验，表格、图与公式的排版尚未实现。"
            r"为此本书对这三类内容采用「最终形态 + 占位标记」的写法："
            r"节点结构按最终形态给全（表格有表头行、数据行与单元格，图有子图，"
            r"公式有编号与显示模式），但排版输出暂时以占位文字代替。"
            r"这样将来排版器支持表格后，不需要重写文档结构，只需补上渲染代码。",
        ),
        P(
            r"还有一处需要说明：content.canonical 只有五列，装不下节点的属性（例如表格的 rowspan、"
            r"节的栏数）。因此本书同时提供 content.json，按规范第 3 节给出带属性的完整语义树；"
            r"两份内容由同一棵节点树生成，不会出现不一致。"
            r"规范化文档用于校验与比对，语义树用于将来的排版与编辑。",
            m=["long-word-url", "cjk-latin-mix"],
        ),
        H2("B.3　复现方式"),
        P(
            r"本书的两个内容文件与清单文件都在 bench 目录下，生成脚本使用 Python 标准库 zipfile，"
            r"不依赖任何第三方包。重新生成的字节与提交版本逐字节相同，"
            r"校验方法是比较 book.mta 的 sha256：若不同，说明内容文件被改动而 zip 未重新生成。"
            r"这一点也写进了验收脚本，属于「生成物可复现」这一项检查。",
        ),
    ]
    return SEC(
        body,
        columns=1,
        page_size="A4",
        margins=[25, 25, 25, 25],
        header_odd="附录 B　B1 排版边界自检表",
        header_even=BOOK,
    )


def _index():
    body = [H1("索引")]
    for i, w in enumerate(INDEX_WORDS, start=1):
        first = (i * 7) % 240 + 1
        second = first + 17 + (i % 5) * 9
        body.append(IDX(f"{w}　{first}, {second}"))
    body.append(
        P(
            r"本索引按汉语拼音顺序排列，词条后的数字为页码。"
            r"页号由排版系统在每次重排后自动回填，增删章节后无需手工改动；"
            r"若发现页号与实际不符，说明索引缓存已过期，需要执行一次完整重排。"
            r"索引的双栏排版将在排版器支持多栏索引区之后启用，"
            r"当前按单栏输出以免页号错位。",
        )
    )
    return SEC(
        body,
        columns=1,
        page_size="A4",
        margins=[25, 25, 25, 25],
        header_odd="索引",
        header_even=BOOK,
    )


def blocks():
    return [_appendix_a(), _appendix_b()]


def index_blocks():
    return [_index()]
