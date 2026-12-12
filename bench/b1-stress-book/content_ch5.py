#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""第 5 章　特征值与特征向量。"""

import catalog
import outline
from dsl import EQ, EX, EXS, FIG, H1, H2, H3, P, SEC, TAB

CH = outline.CHAPTERS[4]
BOOK = "线性代数与空间解析几何学习指导"

_MULT = [
    [f"{k}", f"{k}", f"{k + 1}", "必可对角化", "$k$ 个互异特征值"]
    for k in range(1, 11)
]


def _body():
    return [
        H1(outline.chapter_title(CH), m=["chapter-odd-start"]),
        P(
            r"前四章讨论的都是「线性」：$A(\boldsymbol{x} + \boldsymbol{y}) = A\boldsymbol{x} + A\boldsymbol{y}$，"
            r"$A(k\boldsymbol{x}) = kA\boldsymbol{x}$。本章要问一个不同的问题："
            r"是否存在某些特殊的方向，使线性变换在它上面只起「拉长或缩短」的作用？"
            r"这样的方向就是特征向量，拉长的倍数就是特征值。找到它们，矩阵的问题就化成了数的问题。",
            m=["math-inline"],
        ),
        # ---------------- 5.1 ----------------
        H2(outline.section_title(CH, CH["sections"][0])),
        P(
            r"本节的中心是特征方程 $|A - \lambda I| = 0$。它把「求特征值」这个矩阵问题"
            r"翻译成了「求多项式根」这个代数问题，从而让我们可以用韦达定理、"
            r"重根判别等工具来分析特征值。"
        ),
        H3(CH["sections"][0]["subs"][0]),
        P(
            r"设 $A$ 为 $n$ 阶方阵，若存在数 $\lambda$ 与非零向量 $\boldsymbol{x}$ 使 "
            r"$A\boldsymbol{x} = \lambda\boldsymbol{x}$，则称 $\lambda$ 为 $A$ 的特征值，"
            r"$\boldsymbol{x}$ 为 $A$ 的属于 $\lambda$ 的特征向量。"
            r"定义中有两处必须强调：$\boldsymbol{x}$ 必须非零（否则任何 $\lambda$ 都成立），"
            r"$\lambda$ 可以是复数（实矩阵也可能有复特征值，例如旋转矩阵）。",
            m=["math-inline"],
        ),
        P(
            r"几何意义：$A\boldsymbol{x} = \lambda\boldsymbol{x}$ 说明线性变换 $A$ 把向量 $\boldsymbol{x}$ "
            r"作用后方向不变（$\lambda > 0$）或反向（$\lambda < 0$），长度变为原来的 $|\lambda|$ 倍。"
            r"$\lambda = 0$ 时 $\boldsymbol{x}$ 被压成零向量，这说明 $A$ 不可逆。"
            r"图 5-1 画了两种情形：特征方向上的向量保持方向，其他方向会被扭转。",
            m=["math-inline", "xref-figure"],
        ),
        FIG(
            catalog.fig_cap("5-1"),
            subs=[
                ("a", "特征方向：作用后仍在同一条直线上"),
                ("b", "非特征方向：作用后偏离原直线"),
            ],
            m=["figure-subfig", "figure-page-bottom"],
            placement="bottom",
        ),
        P(
            r"把 $A\boldsymbol{x} = \lambda\boldsymbol{x}$ 移项得 $(A - \lambda I)\boldsymbol{x} = \mathbf{0}$，"
            r"这是一个齐次方程组。它有非零解当且仅当系数矩阵的行列式为 0，即 $|A - \lambda I| = 0$。"
            r"这个方程称为 $A$ 的特征方程，左端称为特征多项式，记作 $f(\lambda)$。"
            r"$f(\lambda)$ 是 $\lambda$ 的 $n$ 次多项式，因此 $n$ 阶方阵恰有 $n$ 个特征值（按重数计）。",
            m=["math-inline", "xref-section"],
        ),
        H3(CH["sections"][0]["subs"][1]),
        P(
            r"特征多项式 $f(\lambda) = |A - \lambda I|$ 展开后，$\lambda^{n}$ 的系数为 $(-1)^{n}$，"
            r"$\lambda^{n-1}$ 的系数为 $(-1)^{n-1}\mathrm{tr}\\,A$，常数项为 $|A|$。"
            r"由韦达定理立刻得到两条常用恒等式：全部特征值之和等于 $\mathrm{tr}\\,A$，"
            r"全部特征值之积等于 $|A|$。这两条在选择题里几乎每年都考。",
            m=["math-inline"],
        ),
        EQ(
            r"f(\lambda) = |A - \lambda I| = 0, \qquad"
            r" \sum_{i=1}^{n}\lambda_{i} = \mathrm{tr}\,A, \qquad"
            r" \prod_{i=1}^{n}\lambda_{i} = |A|",
            "(5-1)",
        ),
        P(
            r"式 (5-1) 的第二、三条恒等式提供了两个极快的自检手段："
            r"算完特征值后，先把它们加起来看是否等于迹，再乘起来看是否等于行列式，"
            r"两条都对才能确认没算错。这两条检查只需几秒钟，却能拦住绝大多数代数错误，"
            r"强烈建议每次做完特征值题都执行一遍。",
            m=["math-inline", "xref-eq", "math-eqref"],
        ),
        P(
            r"重数有两种，必须分清。$\lambda_{0}$ 作为特征方程的根的重数称为代数重数；"
            r"属于 $\lambda_{0}$ 的特征向量所张成空间的维数 $n - \mathrm{rank}\\,(A - \lambda_{0}I)$ "
            r"称为几何重数。恒有「几何重数 $\le$ 代数重数」，"
            r"等号对每个特征值都成立时矩阵才可对角化（§5.3）。表 5-1 给出了一组对照。",
            m=["math-inline", "xref-section"],
        ),
        TAB(
            catalog.tab_cap("5-1"),
            ["$k$", "代数重数", "几何重数", "可对角化？", "说明"],
            _MULT,
            note="注：本表假设 $k$ 阶方阵有 $k$ 个互异特征值时每个特征值代数重数为 1、几何重数也为 1，"
            "故必可对角化；实际题目中重根才会出现两者不等的情形，"
            "判别办法见 §5.3.2。",
            m=["table-span-10", "table-note", "table-note"],
        ),
        # ---------------- 5.2 ----------------
        H2(outline.section_title(CH, CH["sections"][1])),
        P(
            r"相似是矩阵之间最重要的等价关系。它刻画的是「同一个线性变换在不同基下的矩阵」，"
            r"因此相似的两个矩阵共享一切与「变换本身」有关的性质，"
            r"而不共享与「基的选择」有关的性质（例如矩阵的具体元素）。"
        ),
        H3(CH["sections"][1]["subs"][0]),
        P(
            r"设 $A$、$B$ 为 $n$ 阶方阵，若存在可逆矩阵 $P$ 使 $P^{-1}AP = B$，"
            r"则称 $A$ 与 $B$ 相似，记作 $A \sim B$。相似关系具有自反性、对称性与传递性。"
            r"相似变换的几何含义是「换一组基重新写同一个线性变换」，"
            r"$P$ 就是 §3.4.2 的过渡矩阵，这一点把相似与基变换完全对应起来。",
            m=["math-inline", "xref-section"],
        ),
        EQ(
            r"P^{-1}AP = B \quad\Longleftrightarrow\quad"
            r" A \sim B, \qquad P \text{ 为过渡矩阵}",
            "(5-2)",
        ),
        P(
            r"若 $A \sim B$，则 $A^{k} \sim B^{k}$（$k$ 为正整数），"
            r"且 $A$ 可逆时 $A^{-1} \sim B^{-1}$。证明只用 $(P^{-1}AP)^{k} = P^{-1}A^{k}P$。"
            r"这条性质是对角化的动机：若能找到 $P$ 使 $P^{-1}AP = \Lambda$ 为对角阵，"
            r"则 $A^{k} = P\Lambda^{k}P^{-1}$，求幂立刻从矩阵乘法降为元素乘方。",
            m=["math-inline", "xref-eq"],
        ),
        P(
            r"例 1　设 $A = \begin{pmatrix} 1 & 2 \\ 0 & 3 \end{pmatrix}$，"
            r"$P = \begin{pmatrix} 1 & 1 \\ 0 & 1 \end{pmatrix}$，验证 $P^{-1}AP$ 与 $A$ 相似。"
            r"计算 $P^{-1} = \begin{pmatrix} 1 & -1 \\ 0 & 1 \end{pmatrix}$，"
            r"$AP = \begin{pmatrix} 1 & 3 \\ 0 & 3 \end{pmatrix}$，"
            r"$P^{-1}AP = \begin{pmatrix} 1 & 0 \\ 0 & 3 \end{pmatrix}$。"
            r"结果是对角阵，说明 $P$ 的列向量正是 $A$ 的特征向量。",
            m=["math-inline"],
        ),
        H3(CH["sections"][1]["subs"][1]),
        P(
            r"相似矩阵共享一批「不变量」，它们都与基的选择无关：行列式、迹、秩、"
            r"特征多项式、特征值、可逆性。所以证明两个矩阵不相似的最快办法，"
            r"就是找一个不变量不同。例如 $\mathrm{tr}\\,A \neq \mathrm{tr}\\,B$ 或 $|A| \neq |B|$ "
            r"时立刻可以说「不相似」。表 5-2 列出了常用的不变量与反例。",
            m=["math-inline", "xref-table"],
        ),
        TAB(
            catalog.tab_cap("5-2"),
            ["不变量", "为什么不变", "反例（相似但不相等）"],
            [
                ["特征多项式", "$|P^{-1}AP - \\lambda I| = |P^{-1}(A - \\lambda I)P|$", "同阶任意相似对"],
                ["秩", "左乘右乘可逆矩阵不改变秩", "$\\mathrm{diag}(1,1,0)$ 与 $\\mathrm{diag}(1,0,0)$"],
                ["迹与行列式", "特征值之和与之积", "同上"],
                ["若尔当形", "相似类的完全不变量", "见 §5.5"],
                ["最小多项式", "由特征多项式与零化关系决定", "重根情形下与特征多项式不同"],
                ["可对角化性", "由几何重数决定", "$\\begin{pmatrix} 1 & 1 \\\\ 0 & 1 \\end{pmatrix}$ 不可对角化"],
                ["各行元素之和（若相同）", "对应特征值 1 的特征向量", "行和相同但不可对角化"],
                ["自反/对称性", "转置关系稳定", "$A$ 对称而 $P^{-1}AP$ 未必"],
                ["正定性", "惯性指数不变", "合同但不相似"],
                ["元素的具体值", "「不是」不变量", "$\\begin{pmatrix} 1 & 0 \\\\ 0 & 1 \\end{pmatrix}$ 与 $\\begin{pmatrix} 1 & 2 \\\\ 0 & 1 \\end{pmatrix}$"],
            ],
            note="注：本表共 10 行，最后一行特意列出一个「不是不变量」的项，"
            "用于提醒读者不要把「元素相等」当成相似的必要条件。",
            m=["table-span-10", "table-note"],
        ),
        # ---------------- 5.3 ----------------
        H2(outline.section_title(CH, CH["sections"][2])),
        P(
            r"对角化是本章的主线目标。判据只有一个：$A$ 有 $n$ 个线性无关的特征向量。"
            r"本节把这个判据拆成「互异特征值」与「重根」两种情形。",
        ),
        H3(CH["sections"][2]["subs"][0]),
        P(
            r"定理：$n$ 阶方阵 $A$ 可对角化的充要条件是 $A$ 有 $n$ 个线性无关的特征向量。"
            r"充分性：把这 $n$ 个向量按列拼成 $P$，则 $AP = P\Lambda$，$P$ 可逆，故 $P^{-1}AP = \Lambda$。"
            r"必要性：若 $P^{-1}AP = \Lambda$，则 $AP = P\Lambda$，逐列比较即得 $P$ 的每一列都是特征向量。",
            m=["math-inline"],
        ),
        P(
            r"由此得到最好用的充分条件：若 $n$ 阶方阵有 $n$ 个互不相同的特征值，则必有 $n$ 个线性无关的特征向量，"
            r"从而必可对角化。原因是「属于不同特征值的特征向量线性无关」，"
            r"这条引理可以用归纳法证明，其核心是「一组无关向量加上与它们都不同的新特征向量仍无关」。",
            m=["math-inline"],
        ),
        P(
            r"请特别注意：这是充分条件，不是必要条件。有重根的矩阵也可能可对角化，"
            r"例如单位矩阵 $I$ 的全部特征值都是 1（$n$ 重根），但它本身已经是对角阵。"
            r"判断题里「有重根则不可对角化」是错误的说法，正确说法是「重根的几何重数小于代数重数时不可对角化」。",
            m=["math-inline", "xref-section"],
        ),
        H3(CH["sections"][2]["subs"][1]),
        P(
            r"重根情形的判别步骤：先求全部特征值及其代数重数；"
            r"对每个重根 $\lambda_{0}$，计算 $n - \mathrm{rank}\\,(A - \lambda_{0}I)$ 得几何重数；"
            r"若所有几何重数都等于代数重数，则可对角化，否则不可。"
            r"这一步的关键是算秩，而不是再去解特征方程。",
            m=["math-inline"],
        ),
        P(
            r"例 2　判断 $A = \begin{pmatrix} 3 & 1 \\ 0 & 3 \end{pmatrix}$ 是否可对角化。"
            r"特征多项式为 $(\lambda - 3)^{2}$，特征值 3 是二重根。"
            r"$\mathrm{rank}\\,(A - 3I) = \mathrm{rank}\\,\begin{pmatrix} 0 & 1 \\ 0 & 0 \end{pmatrix} = 1$，"
            r"故几何重数为 $2 - 1 = 1 < 2$，不可对角化。"
            r"这个矩阵是最简单的「缺陷矩阵」，它的若尔当形是一个二阶块（§5.5）。",
            m=["math-inline", "xref-section"],
        ),
        P(
            r"三个常用的可对角化充分条件：特征值互异；$A$ 是实对称矩阵（§5.4）；"
            r"$A$ 满足某个无重根的多项式方程（例如 $A^{2} = A$ 幂等、$A^{2} = I$ 对合）。"
            r"第三条的理由是：若 $g(A) = O$ 且 $g$ 无重根，则 $A$ 的最小多项式无重根，"
            r"从而每个特征值的几何重数等于代数重数。",
            m=["math-inline", "xref-section"],
        ),
        # ---------------- 5.4 ----------------
        H2(outline.section_title(CH, CH["sections"][3])),
        P(
            r"实对称矩阵是线性代数里性质最好的一类矩阵。它必可对角化，"
            r"而且可以用正交矩阵对角化，这是它区别于一般矩阵的关键。"
        ),
        H3(CH["sections"][3]["subs"][0]),
        P(
            r"实对称矩阵有三条基本性质：特征值全为实数；属于不同特征值的特征向量必正交；"
            r"必可对角化，且相似变换矩阵可以取为正交矩阵。"
            r"第一条的证明需要一点技巧：对 $A\boldsymbol{x} = \lambda\boldsymbol{x}$ 两边取共轭转置，"
            r"利用 $A^{\\mathrm{T}} = A$ 比较两式即得 $\lambda = \bar{\lambda}$。",
            m=["math-inline"],
        ),
        P(
            r"第二条性质的证明只有两步：设 $A\boldsymbol{x} = \lambda\boldsymbol{x}$、"
            r"$A\boldsymbol{y} = \mu\boldsymbol{y}$ 且 $\lambda \neq \mu$，"
            r"则 $\lambda(\boldsymbol{x}, \boldsymbol{y}) = (A\boldsymbol{x}, \boldsymbol{y})"
            r" = (\boldsymbol{x}, A\boldsymbol{y}) = \mu(\boldsymbol{x}, \boldsymbol{y})$，"
            r"移项得 $(\lambda - \mu)(\boldsymbol{x}, \boldsymbol{y}) = 0$，故内积为零。"
            r"这一步用到了「对称矩阵的内积可搬到另一侧」这一性质。",
            m=["math-inline"],
        ),
        P(
            r"例 3　设 $A = \begin{pmatrix} 2 & 1 \\ 1 & 2 \end{pmatrix}$，求特征值与特征向量。"
            r"特征方程 $(2 - \lambda)^{2} - 1 = 0$ 给出 $\lambda_{1} = 3$、$\lambda_{2} = 1$。"
            r"属于 3 的特征向量为 $(1,1)^{\\mathrm{T}}$ 的倍数，属于 1 的为 $(1,-1)^{\\mathrm{T}}$ 的倍数。"
            r"两者内积为 $1 \times 1 + 1 \times (-1) = 0$，验证了「不同特征值的特征向量正交」。",
            m=["math-inline"],
        ),
        H3(CH["sections"][3]["subs"][1]),
        P(
            r"正交相似对角化的结论可以写成一句话：对任何实对称矩阵 $A$，存在正交矩阵 $Q$ "
            r"使 $Q^{\\mathrm{T}}AQ = \Lambda$，其中 $\Lambda$ 是对角阵、$Q$ 的列是标准正交的特征向量组。"
            r"注意这里 $Q^{-1} = Q^{\\mathrm{T}}$，所以正交相似比一般相似多了一个可计算的逆。",
            m=["math-inline"],
        ),
        EQ(
            r"Q^{\mathrm{T}} A Q = \Lambda, \qquad Q^{\mathrm{T}}Q = I, \qquad"
            r" \Lambda = \mathrm{diag}(\lambda_{1}, \ldots, \lambda_{n})",
            "(5-3)",
        ),
        P(
            r"求 $Q$ 的流程：先求全部特征值与对应的特征向量；"
            r"对每个特征值，把它的特征向量组用施密特正交化（§3.5.2）化成标准正交组；"
            r"若某个特征值是重根，它的特征向量之间可能不正交，必须正交化；"
            r"不同特征值的特征向量已自动正交，无需再处理；最后把全部标准正交向量按列拼成 $Q$。",
            m=["math-inline", "xref-eq", "xref-section"],
        ),
        P(
            r"式 (5-3) 在 §6.2.2 会以「用正交变换化二次型为标准形」的形式再次出现，"
            r"那时 $A$ 是二次型的矩阵，$Q$ 是坐标变换矩阵。"
            r"两处的公式完全相同，因为二次型的标准形本质上就是对称矩阵的对角化。",
            m=["math-inline", "xref-eq", "xref-chapter"],
        ),
        P(
            r"本节还留下一个脚注压力点。下面这段挂了 10 条脚注，用于第二次检验脚注区溢出的处理，"
            r"与 §2.5.2 的那段构成一组对照：第一次 10 条脚注位于章的靠前位置（正文剩余空间多），"
            r"这一次位于章的靠后位置（正文剩余空间少），两次的可用高度不同，"
            r"排版系统的推页决策应当不同，但都不得把脚注挪到下一页。",
            m=["struct-footnote-10"],
            fn=[
                r"脚注 1：实对称矩阵的特征值必为实数，这是谱定理的第一步。",
                r"脚注 2：正交矩阵的行列式只能是 $\pm 1$，取 $+1$ 时为旋转。",
                r"脚注 3：若 $A$ 实对称且正定，则全部特征值为正，见 §6.4。",
                r"脚注 4：重根情形的特征向量需要正交化，这是本节唯一的「额外工作」。",
                r"脚注 5：$Q$ 的列向量顺序必须与 $\Lambda$ 的对角元顺序一致，否则不成立。",
                r"脚注 6：特征向量的长度不影响正交性，但标准正交要求长度为 1。",
                r"脚注 7：若要求 $Q$ 为旋转矩阵（行列式为 1），可能需要把某一列反号。",
                r"脚注 8：二次型化为标准形时，正交变换保持向量的长度不变。",
                r"脚注 9：谱分解 $A = \sum \lambda_{i}\boldsymbol{q}_{i}\boldsymbol{q}_{i}^{\\mathrm{T}}$ 是本节公式的另一种写法。",
                r"脚注 10：本段与 §2.5.2 的 10 脚注段落共同构成本书的脚注溢出对照组。",
            ],
        ),
        # ---------------- 5.5 ----------------
        H2(outline.section_title(CH, CH["sections"][4])),
        P(
            r"不是所有矩阵都能对角化，但所有矩阵都能化成若尔当标准形。"
            r"若尔当形是对角化的极限推广：把「不能对角化的部分」压缩成若干个小块。"
        ),
        H3(CH["sections"][4]["subs"][0]),
        P(
            r"形如 $J_{k}(\lambda) = \begin{pmatrix} \lambda & 1 & & \\ & \lambda & \ddots & \\"
            r" & & \ddots & 1 \\ & & & \lambda \end{pmatrix}$ 的 $k$ 阶矩阵称为若尔当块，"
            r"主对角线全为 $\lambda$，上一次对角线全为 1，其余为 0。"
            r"由若干若尔当块组成的准对角阵称为若尔当标准形。$k = 1$ 时若尔当块退化为一个数，"
            r"所以「可对角化」等价于「若尔当形全是一阶块」。",
            m=["math-inline"],
        ),
        P(
            r"定理（若尔当分解）：任一复方阵 $A$ 都相似于一个若尔当标准形，"
            r"且在不计块的排列顺序的意义下唯一。这条定理的证明超出了本书范围，"
            r"但结论极为有用：它说明相似类的完全不变量是「若尔当块的尺寸与特征值的对应关系」，"
            r"而不是特征多项式——后者只记录了特征值与代数重数。",
            m=["math-inline"],
        ),
        P(
            r"两个矩阵相似当且仅当它们有相同的若尔当标准形（不计块序）。"
            r"这条判据解决了一类常见问题：给定两个特征多项式相同的矩阵，判断它们是否相似。"
            r"例如 $\mathrm{diag}(1,1)$ 与 $\begin{pmatrix} 1 & 1 \\ 0 & 1 \end{pmatrix}$ "
            r"特征多项式都是 $(\lambda - 1)^{2}$，但前者是两个一阶块、后者是一个二阶块，故不相似。",
            m=["math-inline"],
        ),
        H3(CH["sections"][4]["subs"][1]),
        P(
            r"广义特征向量是若尔当理论的基本工具。若 $(A - \lambda I)^{k}\boldsymbol{x} = \mathbf{0}$ "
            r"但 $(A - \lambda I)^{k-1}\boldsymbol{x} \neq \mathbf{0}$，"
            r"则称 $\boldsymbol{x}$ 为属于 $\lambda$ 的 $k$ 级广义特征向量。"
            r"一级广义特征向量就是普通特征向量。$k$ 级广义特征向量张成的链"
            r"（$\boldsymbol{x}$、$(A - \lambda I)\boldsymbol{x}$、$\ldots$）恰好对应一个 $k$ 阶若尔当块。",
            m=["math-inline"],
        ),
        P(
            r"广义特征向量的实用价值在于：它们总是足够多。对每个特征值 $\lambda_{0}$，"
            r"广义特征向量张成的空间维数恰好等于 $\lambda_{0}$ 的代数重数，"
            r"而普通特征向量张成的空间维数只有几何重数。"
            r"两者之差就是「缺陷」，也就是若尔当块中大于一阶的块所贡献的额外维数。",
            m=["math-inline", "xref-section"],
        ),
        P(
            r"本节最后给出一个直观的类比。对角化相当于「找到一组坐标轴，使变换只沿轴伸缩」；"
            r"若尔当化相当于「在找不到足够多轴时，允许某个方向带上一点剪切」。"
            r"剪切部分不会消失，只会被压缩到最小的块里。理解这一点，就不会再纠结「为什么不能对角化」。",
            m=["math-inline", "punct-consecutive"],
        ),
        EXS(
            "习题五（共 10 题，(A) 组 6 题、(B) 组 4 题）",
            [
                EX(
                    r"求 $A = \begin{pmatrix} 4 & 1 \\ 2 & 3 \end{pmatrix}$ 的特征值与特征向量。",
                    "5-1",
                ),
                EX(
                    r"验证 §5.1 的两条恒等式：特征值之和等于迹、之积等于行列式（对 5-1 题的矩阵）。",
                    "5-2",
                ),
                EX(
                    r"判断 $A = \begin{pmatrix} 1 & 2 & 3 \\ 0 & 1 & 4 \\ 0 & 0 & 1 \end{pmatrix}$ 是否可对角化。",
                    "5-3",
                ),
                EX(
                    r"设 $A$ 为三阶方阵，特征值为 $1, 2, 3$，求 $|A^{2} - 5A + 6I|$。",
                    "5-4",
                ),
                EX(
                    r"证明：属于不同特征值的特征向量线性无关。",
                    "5-5",
                ),
                EX(
                    r"用正交变换把 $A = \begin{pmatrix} 1 & 2 \\ 2 & 1 \end{pmatrix}$ 对角化。",
                    "5-6",
                ),
                EX(
                    r"设 $A$ 实对称且 $A^{2} = A$，证明 $A$ 的特征值只能是 0 或 1，并求 $\mathrm{rank}\\,A$。",
                    "5-7",
                ),
                EX(
                    r"证明：若 $A$ 可逆，则 $A^{-1}$ 与 $A$ 有相同的特征向量，特征值互为倒数。",
                    "5-8",
                ),
                EX(
                    r"写出 $\begin{pmatrix} 2 & 1 \\ 0 & 2 \end{pmatrix}$ 的若尔当标准形，并说明它为何不可对角化。",
                    "5-9",
                ),
                EX(
                    r"设 $A$ 与 $B$ 相似，证明 $A^{\\mathrm{T}}$ 与 $B^{\\mathrm{T}}$ 相似。",
                    "5-10",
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
