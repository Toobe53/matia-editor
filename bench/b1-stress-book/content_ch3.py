#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""第 3 章　向量组的线性相关性。"""

import catalog
import outline
from dsl import EQ, EX, EXS, FIG, H1, H2, H3, P, SEC, TAB

CH = outline.CHAPTERS[2]
BOOK = "线性代数与空间解析几何学习指导"


def _body():
    return [
        H1(outline.chapter_title(CH), m=["chapter-odd-start"]),
        P(
            r"本章是线性代数的分水岭。前两章的行列式与矩阵运算都还是「算」，"
            r"本章开始讨论「结构」：一组向量里有没有多余的？最多的无关组能放几个向量？"
            r"这些问题的答案就是秩与基，它们是第 4 章解方程组的语言，"
            r"也是第 5 章讨论特征向量的前提。",
            m=["math-inline", "xref-chapter"],
        ),
        # ---------------- 3.1 ----------------
        H2(outline.section_title(CH, CH["sections"][0])),
        P(
            r"向量是矩阵的行或列，也是空间中带方向的箭头。"
            r"本节把「线性组合」这个操作正式定义出来，"
            r"它是全书出现频率最高的短语，务必吃透。"
        ),
        H3(CH["sections"][0]["subs"][0]),
        P(
            r"$n$ 个实数组成的有序数组称为 $n$ 维向量，写成一行 $(\alpha_{1}, \alpha_{2}, \ldots, \alpha_{n})$ "
            r"称为行向量，写成一列称为列向量。本书在矩阵运算中一律用列向量，"
            r"写成 $\boldsymbol{\alpha} = (\alpha_{1}, \alpha_{2}, \ldots, \alpha_{n})^{\\mathrm{T}}$。"
            r"向量的加法与数乘按分量进行，全体 $n$ 维实向量在这个意义下构成向量空间 $\mathbb{R}^{n}$。",
            m=["math-inline"],
        ),
        P(
            r"向量与矩阵的关系需要说清：一个 $n$ 维列向量就是一个 $n \times 1$ 矩阵；"
            r"一个 $m \times n$ 矩阵可以看成 $n$ 个列向量拼起来，也可以看成 $m$ 个行向量叠起来。"
            r"后一种看法在讨论「矩阵的秩」时特别有用，因为矩阵的秩就等于它的行向量组的秩，"
            r"也等于列向量组的秩（§3.3.2 会证明这一点）。",
            m=["math-inline", "xref-section"],
        ),
        P(
            r"零向量是各分量全为 0 的向量，记作 $\mathbf{0}$。"
            r"注意零向量与数 0 的区别：零向量是一个对象，数 0 是一个标量；"
            r"但 $\mathbf{0}$ 与任何向量的线性组合仍为零向量，"
            r"这使得「零向量可以被任何向量组线性表示」成为一条常用事实。",
            m=["math-inline"],
        ),
        H3(CH["sections"][0]["subs"][1]),
        P(
            r"设 $\boldsymbol{\alpha}_{1}, \ldots, \boldsymbol{\alpha}_{m}$ 是一组 $n$ 维向量，"
            r"$k_{1}, \ldots, k_{m}$ 是一组数，则称 "
            r"$k_{1}\boldsymbol{\alpha}_{1} + \cdots + k_{m}\boldsymbol{\alpha}_{m}$ "
            r"为这组向量的一个线性组合，$k_{i}$ 称为组合系数。"
            r"若向量 $\boldsymbol{\beta}$ 能写成这样的形式，就称 $\boldsymbol{\beta}$ 可由该向量组线性表示。",
            m=["math-inline"],
        ),
        EQ(
            r"\boldsymbol{\beta} = k_{1}\boldsymbol{\alpha}_{1} + k_{2}\boldsymbol{\alpha}_{2}"
            r" + \cdots + k_{m}\boldsymbol{\alpha}_{m}"
            r" \iff A\boldsymbol{k} = \boldsymbol{\beta},\quad"
            r" A = (\boldsymbol{\alpha}_{1}, \ldots, \boldsymbol{\alpha}_{m})",
            "(3-1)",
        ),
        P(
            r"式 (3-1) 把「线性表示」翻译成了一个线性方程组："
            r"$\boldsymbol{\beta}$ 能否由 $A$ 的列向量组表示，等价于方程组 $A\boldsymbol{k} = \boldsymbol{\beta}$ 是否有解。"
            r"这一步翻译极其重要，它意味着第 4 章的所有结论都可以拿来判断线性表示问题，"
            r"反过来，线性相关性的语言也可以用来说明方程组的解。"
            r"读者请记住这个双向通道，本章与第 4 章实际上是在讲同一件事。",
            m=["math-inline", "math-eqref", "xref-chapter"],
        ),
        P(
            r"两个向量组若可以互相线性表示，则称它们等价。"
            r"等价关系具有自反性、对称性与传递性，因此可以把向量组分成等价类。"
            r"同一等价类里的向量组秩相等（§3.3.1 会证明），这提示我们："
            r"「秩」是等价类的完全不变量，同一个等价类的向量组在「能表示出什么」这件事上毫无区别。",
            m=["math-inline", "xref-section"],
        ),
        # ---------------- 3.2 ----------------
        H2(outline.section_title(CH, CH["sections"][1])),
        P(
            r"线性相关是本课程的核心概念之一。它描述的是「一组向量里有没有多余的」，"
            r"判断办法有两种：定义法与秩法。前者适合理清概念，后者适合实际计算。",
        ),
        H3(CH["sections"][1]["subs"][0]),
        P(
            r"设 $\boldsymbol{\alpha}_{1}, \ldots, \boldsymbol{\alpha}_{m}$ 是一组 $n$ 维向量，"
            r"若存在不全为零的数 $k_{1}, \ldots, k_{m}$ 使 "
            r"$k_{1}\boldsymbol{\alpha}_{1} + \cdots + k_{m}\boldsymbol{\alpha}_{m} = \mathbf{0}$，"
            r"则称这组向量线性相关；否则（即只有全零系数才能组合出零向量）称为线性无关。"
            r"定义里「不全为零」四个字是关键：取全零系数总能组合出零向量，"
            r"那不算相关。",
            m=["math-inline"],
        ),
        EQ(
            r"k_{1}\boldsymbol{\alpha}_{1} + k_{2}\boldsymbol{\alpha}_{2} + \cdots"
            r" + k_{m}\boldsymbol{\alpha}_{m} = \mathbf{0}"
            r" \quad\text{有非零解}\ \Longleftrightarrow\ "
            r"\text{向量组线性相关}",
            "(3-2)",
        ),
        P(
            r"式 (3-2) 是判断线性相关的第一工具。它的几何含义是："
            r"线性相关意味着某个向量可以由其余向量线性表示（把非零系数移到等号右边即得），"
            r"也就是说这组向量里至少有一个是「多余」的。"
            r"特别地，两个向量线性相关当且仅当它们共线，三个向量线性相关当且仅当它们共面，"
            r"这与 §1.1.3 用行列式为零判断体积为 0 是同一件事。",
            m=["math-inline", "math-eqref", "xref-section"],
        ),
        P(
            r"几个可以直接使用的结论：含零向量的向量组必线性相关（取零向量的系数为 1、其余为 0 即可）；"
            r"单个向量线性相关当且仅当它是零向量；"
            r"两个向量线性相关当且仅当它们成比例；"
            r"$n$ 维向量组若含 $m > n$ 个向量则必线性相关（因为齐次方程组未知量多于方程数，必有非零解）。"
            r"最后一条常被表述为「$n$ 维空间里最多有 $n$ 个线性无关的向量」。",
            m=["math-inline", "punct-consecutive"],
        ),
        H3(CH["sections"][1]["subs"][1]),
        P(
            r"定理 1：向量组 $\boldsymbol{\alpha}_{1}, \ldots, \boldsymbol{\alpha}_{m}$（$m \ge 2$）"
            r"线性相关，当且仅当其中至少有一个向量可以由其余向量线性表示。"
            r"证明：若相关，则有不全为零的系数，取其中系数 $k_{i} \neq 0$ 的那一项移到右边并除以 $k_{i}$ 即可；"
            r"反之若某向量可由其余表示，移项即得一个非平凡线性关系。"
            r"这个定理说明「相关」与「有冗余」是同一件事。",
            m=["math-inline"],
        ),
        P(
            r"定理 2（替换定理）：若向量组 $A$ 可由向量组 $B$ 线性表示，且 $A$ 线性无关，"
            r"则 $A$ 所含向量个数不超过 $B$ 所含向量个数。"
            r"等价的说法是：若 $m$ 个向量线性无关且都能由 $s$ 个向量表示，则 $m \le s$。"
            r"这条定理是秩的定义得以成立的关键，它的证明用「齐次方程组未知量多于方程数必有非零解」完成。",
            m=["math-inline"],
        ),
        P(
            r"定理 3：若向量组 $A$ 线性无关，而把向量 $\boldsymbol{\beta}$ 添进去后变得线性相关，"
            r"则 $\boldsymbol{\beta}$ 必可由 $A$ 唯一地线性表示。"
            r"「存在性」由相关性直接得到，「唯一性」由 $A$ 的无关性得到："
            r"若有两种表示，相减即得 $A$ 的一个非平凡线性关系，矛盾。"
            r"这条定理是 §3.4.1 讨论「坐标」的基础——坐标之所以唯一，正是因为它。",
            m=["math-inline", "xref-section"],
        ),
        H3(CH["sections"][1]["subs"][2]),
        P(
            r"设 $A$ 是一个向量组，若它的一个部分组 $A_{0}$ 满足两个条件："
            r"（1）$A_{0}$ 线性无关；（2）$A$ 中任一向量都可由 $A_{0}$ 线性表示，"
            r"则称 $A_{0}$ 为 $A$ 的一个极大线性无关组，简称极大无关组。"
            r"条件（2）也可以换成「再添入 $A$ 中任一向量都会变得相关」，两种说法等价。",
            m=["math-inline"],
        ),
        P(
            r"极大无关组一般不唯一。例如 $(1,0), (0,1), (1,1)$ 这一个向量组里，"
            r"任意两个都构成极大无关组，共有三组。但所有极大无关组所含向量的个数相同，"
            r"这个数就是向量组的秩（§3.3）。"
            r"「选取不唯一，个数唯一」是秩这个概念能成立的前提，读者务必分清。",
            m=["math-inline", "xref-section"],
        ),
        P(
            r"求极大无关组的实用做法：把向量组按列排成矩阵 $A$，"
            r"对 $A$ 施行初等行变换化成行阶梯形，"
            r"主元所在的列对应的原向量就构成一个极大无关组。"
            r"注意不能用列变换，因为列变换会改变列向量本身的方向；"
            r"只有当你要判断的是行向量组时才允许用列变换。"
            r"这条区别在考试中几乎每年都出现。",
            m=["math-inline"],
        ),
        # ---------------- 3.3 ----------------
        H2(outline.section_title(CH, CH["sections"][2])),
        P(
            r"秩是本章的核心不变量。它既是「极大无关组的大小」，"
            r"也是「矩阵化成阶梯形后的非零行数」，两种定义必须能自由切换。",
        ),
        H3(CH["sections"][2]["subs"][0]),
        P(
            r"向量组的极大无关组所含向量的个数称为该向量组的秩，记作 $\mathrm{rank}\\,A$。"
            r"只含零向量的向量组规定其秩为 0。由定理 2 可以证明："
            r"等价的向量组秩相等，且向量组线性无关当且仅当其秩等于所含向量个数。"
            r"于是「线性无关」与「满秩」是同一句话的两种说法。",
            m=["math-inline"],
        ),
        EQ(
            r"\mathrm{rank}\,(A + B) \le \mathrm{rank}\,A + \mathrm{rank}\,B, \qquad"
            r" \mathrm{rank}\,(AB) \le \min\{\mathrm{rank}\,A,\ \mathrm{rank}\,B\}",
            "(3-3)",
        ),
        P(
            r"式 (3-3) 的两条不等式是秩估计的主力工具。第一条的直观解释是："
            r"$A + B$ 的列向量都是 $A$ 的列与 $B$ 的列的线性组合，"
            r"所以它的列空间包含在两个列空间之和里，维数自然不超过两者维数之和。"
            r"第二条说明乘法不会增加秩，因为 $AB$ 的列是 $A$ 的列的线性组合。"
            r"表 3-2 汇总了这类常用不等式。",
            m=["math-inline", "math-eqref", "xref-table"],
        ),
        TAB(
            catalog.tab_cap("3-2"),
            ["不等式", "成立条件", "等号成立的情形"],
            [
                ["$\\mathrm{rank}\\,(A+B) \\le \\mathrm{rank}\\,A + \\mathrm{rank}\\,B$", "同型矩阵", "两列空间互不重叠"],
                ["$\\mathrm{rank}\\,(AB) \\le \\min\\{\\mathrm{rank}\\,A, \\mathrm{rank}\\,B\\}$", "可乘", "$B$ 满列秩或 $A$ 满行秩"],
                ["$\\mathrm{rank}\\,A = \\mathrm{rank}\\,A^{\\mathrm{T}} = \\mathrm{rank}\\,(A^{\\mathrm{T}}A)$", "实矩阵", "恒成立"],
            ],
            note="注：第三行是实矩阵专有的结论，$\\mathrm{rank}\\,(A^{\\mathrm{T}}A) = \\mathrm{rank}\\,A$ 在最小二乘法里是核心引理。",
            m=["table-span-3", "table-note"],
        ),
        H3(CH["sections"][2]["subs"][1]),
        P(
            r"矩阵的秩定义为它的行向量组的秩，也等于它的列向量组的秩，两者相等是本课程的一条基本定理。"
            r"实际计算时最方便的办法是初等行变换：把矩阵化成行阶梯形，非零行的行数就是秩。"
            r"为什么行变换不改变秩？因为行变换相当于左乘可逆矩阵，而可逆矩阵不改变列空间的维数。",
            m=["math-inline"],
        ),
        P(
            r"表 3-1 给出了线性相关性的判定对照。表中第 4 行的「列」一列留空，"
            r"用于检验空单元格在跨页表格中的表现；这一列本来要写判定所需的计算量，"
            r"但因两行合并后位置冲突，故留空处理。",
            m=["xref-table"],
        ),
        TAB(
            catalog.tab_cap("3-1"),
            ["判定对象", "判定方法", "结论", "计算量"],
            [
                ["$n$ 个 $n$ 维向量", "计算行列式", "非零则无关", "$O(n^{3})$"],
                ["$m$ 个 $n$ 维向量（$m > n$）", "直接判定", "必线性相关", "$O(1)$"],
                ["一般向量组", "化为行阶梯形看秩", "$\\mathrm{rank} = m$ 则无关", "$O(nm^{2})$"],
                ["含零向量的组", "直接判定", "必线性相关", ""],
                ["两个向量", "看是否成比例", "成比例则相关", "$O(n)$"],
                ["含参向量组", "行列式为零求参数", "参数取值分段讨论", "$O(n^{3})$"],
                ["几何判定（$\\mathbb{R}^{3}$）", "看是否共面", "共面则相关", "$O(1)$"],
                ["极大无关组", "主元所在列", "秩 = 主元个数", "$O(nm^{2})$"],
                ["等价向量组", "互相表示", "秩相等", "$O(nm^{2})$"],
                ["正交非零向量组", "内积为零", "必线性无关", "$O(nm^{2})$"],
            ],
            note="注：最后一行「正交非零向量组必线性无关」在 §3.5 会给出证明，"
            "它是构造正交基的理论依据；第四行的计算量一列留空，因为判定不涉计算。",
            m=["table-span-10", "table-empty-cell", "table-note"],
            cell_props={(3, 3): {"empty": True}},
        ),
        # ---------------- 3.4 ----------------
        H2(outline.section_title(CH, CH["sections"][3])),
        P(
            r"向量空间把「所有 $n$ 维向量」这个集合与它的运算一起考虑。"
            r"本节只讨论有限维实向量空间，重点是基、维数与坐标三件事，"
            r"它们分别是「极大无关组」「秩」与「组合系数」在空间层面的说法。",
        ),
        H3(CH["sections"][3]["subs"][0]),
        P(
            r"设 $V$ 是 $\mathbb{R}^{n}$ 的一个非空子集，若 $V$ 对加法与数乘封闭，"
            r"则称 $V$ 为一个向量空间（或线性子空间）。"
            r"$V$ 的一个极大无关组称为 $V$ 的一组基，基所含向量的个数称为 $V$ 的维数，记作 $\dim V$。"
            r"由定义立刻可知：$\dim V$ 就是 $V$ 中线性无关向量个数的最大值。",
            m=["math-inline"],
        ),
        P(
            r"设 $\boldsymbol{\varepsilon}_{1}, \ldots, \boldsymbol{\varepsilon}_{n}$ 是 $V$ 的一组基，"
            r"则 $V$ 中任一向量 $\boldsymbol{\alpha}$ 都可以唯一地写成 "
            r"$\boldsymbol{\alpha} = x_{1}\boldsymbol{\varepsilon}_{1} + \cdots + x_{n}\boldsymbol{\varepsilon}_{n}$，"
            r"数组 $(x_{1}, \ldots, x_{n})^{\\mathrm{T}}$ 称为 $\boldsymbol{\alpha}$ 在该基下的坐标。"
            r"唯一性由 §3.2 的定理 3 保证。请注意：坐标依赖基的选择，"
            r"同一个向量在不同基下的坐标一般不同。",
            m=["math-inline", "xref-section"],
        ),
        P(
            r"例 1　在 $\mathbb{R}^{3}$ 中取基 $\boldsymbol{\varepsilon}_{1} = (1,0,0)^{\\mathrm{T}}$、"
            r"$\boldsymbol{\varepsilon}_{2} = (0,1,0)^{\\mathrm{T}}$、$\boldsymbol{\varepsilon}_{3} = (0,0,1)^{\\mathrm{T}}$，"
            r"则 $\boldsymbol{\alpha} = (2,-1,3)^{\\mathrm{T}}$ 的坐标就是 $(2,-1,3)^{\\mathrm{T}}$。"
            r"若改取基 $\boldsymbol{\eta}_{1} = (1,1,0)^{\\mathrm{T}}$、$\boldsymbol{\eta}_{2} = (1,0,1)^{\\mathrm{T}}$、"
            r"$\boldsymbol{\eta}_{3} = (0,1,1)^{\\mathrm{T}}$，则同一向量的坐标变为 "
            r"$(2, 0, -1)^{\\mathrm{T}}$，读者可以代入验证。",
            m=["math-inline"],
        ),
        H3(CH["sections"][3]["subs"][1]),
        P(
            r"设旧基为 $\boldsymbol{\varepsilon}_{1}, \ldots, \boldsymbol{\varepsilon}_{n}$，新基为 "
            r"$\boldsymbol{\eta}_{1}, \ldots, \boldsymbol{\eta}_{n}$，且 "
            r"$(\boldsymbol{\eta}_{1}, \ldots, \boldsymbol{\eta}_{n}) = "
            r"(\boldsymbol{\varepsilon}_{1}, \ldots, \boldsymbol{\varepsilon}_{n})P$，"
            r"则称 $P$ 为从旧基到新基的过渡矩阵。$P$ 必可逆，因为两组基可以互相表示。"
            r"若向量 $\boldsymbol{\alpha}$ 在旧基下坐标为 $x$、在新基下坐标为 $y$，则 $x = Py$。",
            m=["math-inline"],
        ),
        P(
            r"这个公式的方向最容易记错。记忆办法：新基的每个向量在旧基下的坐标就是 $P$ 的对应列，"
            r"所以「把新坐标翻译成旧坐标」就是乘 $P$；反过来要「把旧坐标翻译成新坐标」则乘 $P^{-1}$。"
            r"考试中给出的条件往往是「已知 $A$ 在旧基下的矩阵为 $M$，求在新基下的矩阵」，"
            r"答案是 $P^{-1}MP$，与 §5.2 的相似变换是同一个公式。",
            m=["math-inline", "xref-section"],
        ),
        P(
            r"过渡矩阵还有一个重要性质：它的行列式不为 0。"
            r"这一点从「两组基的向量组都是极大无关组」直接得到。"
            r"反过来，任何可逆矩阵都可以看作某两组基之间的过渡矩阵。"
            r"于是「基变换」与「可逆矩阵」之间建立了双射，"
            r"这使得后面讨论「同一个线性变换在不同基下的矩阵」时，"
            r"可以完全用相似矩阵的语言来说。",
            m=["math-inline"],
        ),
        # ---------------- 3.5 ----------------
        H2(outline.section_title(CH, CH["sections"][4])),
        P(
            r"有了内积，向量空间才有「长度」与「角度」，也才有正交这个概念。"
            r"本节的两个结论——柯西不等式与施密特正交化——是第 5 章正交相似对角化的技术前提。",
        ),
        H3(CH["sections"][4]["subs"][0]),
        P(
            r"设 $\boldsymbol{\alpha}, \boldsymbol{\beta} \in \mathbb{R}^{n}$，"
            r"称 $(\boldsymbol{\alpha}, \boldsymbol{\beta}) = \sum_{i=1}^{n}\alpha_{i}\beta_{i}$ 为它们的内积。"
            r"内积满足对称性、对第一变元的线性性、正定性三条公理。"
            r"由内积定义范数 $\|\boldsymbol{\alpha}\| = \sqrt{(\boldsymbol{\alpha}, \boldsymbol{\alpha})}$，"
            r"并规定夹角 $\theta$ 满足 $\cos\theta = (\boldsymbol{\alpha}, \boldsymbol{\beta})/(\|\boldsymbol{\alpha}\|\|\boldsymbol{\beta}\|)$。",
            m=["math-inline"],
        ),
        P(
            r"柯西不等式：$|(\boldsymbol{\alpha}, \boldsymbol{\beta})| \le \|\boldsymbol{\alpha}\|\|\boldsymbol{\beta}\|$，"
            r"等号成立当且仅当两向量线性相关。"
            r"这条不等式保证了夹角余弦的绝对值不超过 1，从而夹角的定义是自洽的。"
            r"它的证明只需考察 $\|\boldsymbol{\alpha} + t\boldsymbol{\beta}\|^{2}$ 关于 $t$ 的二次函数非负，"
            r"判别式不大于 0 即得。",
            m=["math-inline", "math-lineheight"],
        ),
        P(
            r"当 $(\boldsymbol{\alpha}, \boldsymbol{\beta}) = 0$ 时称两向量正交，记作 $\boldsymbol{\alpha} \perp \boldsymbol{\beta}$。"
            r"零向量与任何向量正交。非零的正交向量组必线性无关："
            r"若 $\sum k_{i}\boldsymbol{\alpha}_{i} = \mathbf{0}$，两边与 $\boldsymbol{\alpha}_{j}$ 作内积，"
            r"由正交性只剩 $k_{j}\|\boldsymbol{\alpha}_{j}\|^{2} = 0$，而 $\|\boldsymbol{\alpha}_{j}\| \neq 0$，故 $k_{j} = 0$。"
            r"这个证明只有三行，但它是正交基理论的地基。",
            m=["math-inline"],
        ),
        H3(CH["sections"][4]["subs"][1]),
        P(
            r"施密特正交化把一组线性无关向量 $\boldsymbol{\alpha}_{1}, \ldots, \boldsymbol{\alpha}_{m}$ "
            r"化成一组正交向量 $\boldsymbol{\beta}_{1}, \ldots, \boldsymbol{\beta}_{m}$，"
            r"且保持「前 $k$ 个向量张成同一子空间」这一性质。"
            r"做法是逐个减去在前面的正交向量上的投影，公式如下式。",
            m=["math-inline"],
        ),
        EQ(
            r"\boldsymbol{\beta}_{1} = \boldsymbol{\alpha}_{1}, \qquad"
            r" \boldsymbol{\beta}_{k} = \boldsymbol{\alpha}_{k}"
            r" - \sum_{i=1}^{k-1} \frac{(\boldsymbol{\alpha}_{k}, \boldsymbol{\beta}_{i})}"
            r"{(\boldsymbol{\beta}_{i}, \boldsymbol{\beta}_{i})}\boldsymbol{\beta}_{i},"
            r" \qquad k = 2, \ldots, m",
            "(3-4)",
        ),
        P(
            r"式 (3-4) 的几何含义是「把一个向量投影到已有正交向量张成的子空间上，再减掉」。"
            r"正交化之后再把每个 $\boldsymbol{\beta}_{k}$ 单位化，就得到标准正交基。"
            r"计算时建议边算边验：每算完一个 $\boldsymbol{\beta}_{k}$，"
            r"立即与前面所有 $\boldsymbol{\beta}_{i}$ 作内积，确认结果为 0，"
            r"这样一旦出错可以立刻定位，不必等到最后。",
            m=["math-inline", "math-eqref"],
        ),
        FIG(
            catalog.fig_cap("3-1"),
            subs=[
                ("a", "两个向量相关：共线，张成一条直线"),
                ("b", "三个向量无关：张开一个平面"),
            ],
            m=["figure-subfig", "figure-page-bottom"],
            placement="bottom",
        ),
        P(
            r"例 2　把 $\boldsymbol{\alpha}_{1} = (1,1,0)^{\\mathrm{T}}$、"
            r"$\boldsymbol{\alpha}_{2} = (1,0,1)^{\\mathrm{T}}$、"
            r"$\boldsymbol{\alpha}_{3} = (0,1,1)^{\\mathrm{T}}$ 正交化。"
            r"取 $\boldsymbol{\beta}_{1} = \boldsymbol{\alpha}_{1}$；"
            r"$(\boldsymbol{\alpha}_{2}, \boldsymbol{\beta}_{1}) = 1$，$(\boldsymbol{\beta}_{1}, \boldsymbol{\beta}_{1}) = 2$，"
            r"故 $\boldsymbol{\beta}_{2} = (1,0,1)^{\\mathrm{T}} - \\frac{1}{2}(1,1,0)^{\\mathrm{T}}"
            r" = (\\frac{1}{2}, -\\frac{1}{2}, 1)^{\\mathrm{T}}$；"
            r"再算 $\boldsymbol{\beta}_{3}$ 时两个投影系数分别为 $1/2$ 与 $1/3$，"
            r"结果为 $(-\\frac{2}{3}, \\frac{2}{3}, \\frac{2}{3})^{\\mathrm{T}}$。",
            m=["math-inline"],
        ),
        P(
            r"本节小结：内积给出度量，正交化给出标准形。"
            r"从下一章起，我们会把这套工具用到线性方程组上；"
            r"到第 5 章还会发现，实对称矩阵的特征向量天然正交，"
            r"那时施密特正交化只需要处理「重根对应的特征向量之间」这一种情形。",
            m=["math-inline", "xref-chapter"],
        ),
        EXS(
            "习题三（共 10 题，(A) 组 6 题、(B) 组 4 题）",
            [
                EX(
                    r"判断 $\boldsymbol{\alpha}_{1} = (1,2,3)^{\\mathrm{T}}$、"
                    r"$\boldsymbol{\alpha}_{2} = (2,4,6)^{\\mathrm{T}}$、"
                    r"$\boldsymbol{\alpha}_{3} = (0,1,1)^{\\mathrm{T}}$ 的线性相关性。",
                    "3-1",
                ),
                EX(
                    r"把向量 $\boldsymbol{\beta} = (1,2,3)^{\\mathrm{T}}$ 表示为 "
                    r"$\boldsymbol{\alpha}_{1} = (1,1,1)^{\\mathrm{T}}$、"
                    r"$\boldsymbol{\alpha}_{2} = (1,1,0)^{\\mathrm{T}}$、"
                    r"$\boldsymbol{\alpha}_{3} = (1,0,0)^{\\mathrm{T}}$ 的线性组合。",
                    "3-2",
                ),
                EX(
                    r"求向量组 $(1,1,0)^{\\mathrm{T}}$、$(0,1,1)^{\\mathrm{T}}$、$(1,2,1)^{\\mathrm{T}}$ "
                    r"的一个极大无关组与秩。",
                    "3-3",
                ),
                EX(
                    r"设 $\mathrm{rank}\\,A = 3$、$\mathrm{rank}\\,B = 2$，$A$、$B$ 同为 $4 \\times 5$ 矩阵，"
                    r"求 $\mathrm{rank}\\,(A + B)$ 的可能取值。",
                    "3-4",
                ),
                EX(
                    r"证明：向量组线性无关当且仅当它不含零向量且任一向量都不能由其余向量线性表示。",
                    "3-5",
                ),
                EX(
                    r"在 $\mathbb{R}^{3}$ 中求由 $(1,1,0)^{\\mathrm{T}}$ 与 $(0,1,1)^{\\mathrm{T}}$ 张成的子空间的维数与一组基。",
                    "3-6",
                ),
                EX(
                    r"用施密特正交化把 $(1,1,1)^{\\mathrm{T}}$、$(1,1,0)^{\\mathrm{T}}$、$(1,0,0)^{\\mathrm{T}}$ 化成标准正交组。",
                    "3-7",
                ),
                EX(
                    r"证明柯西不等式，并说明等号成立的条件。",
                    "3-8",
                ),
                EX(
                    r"设 $A$ 为 $m \\times n$ 实矩阵，证明 $\\mathrm{rank}\\,(A^{\\mathrm{T}}A) = \\mathrm{rank}\\,A$。",
                    "3-9",
                ),
                EX(
                    r"设过渡矩阵 $P$ 把旧基化为新基，证明 $P$ 可逆，并写出新旧坐标的换算关系。",
                    "3-10",
                ),
            ],
        ),
    ]


def blocks():
    return [
        SEC(
            _body(),
            columns=1,
            start_parity="odd",
            blank_page=True,
            header_odd=outline.chapter_title(CH),
            header_even=BOOK,
        )
    ]
