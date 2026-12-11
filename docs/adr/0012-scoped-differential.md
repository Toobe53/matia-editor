# ADR-0012: 差分测试只比“应一样”的部分 / Differential Testing Scoped to the Comparable

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：开发文档 §6.3、§7 G6〔ED22〕

## 1. 背景 / Context

v1.0 要求“与 xelatex 断行一致率 ≥ 98%”。但产品卖点是**中文标点挤压与中西文间距比 ctex 更细**：若真做出差异化，阈值必然达不到；若达到了，说明没做出差异化。

A 98% agreement target contradicts the differentiation we sell.

**不在本 ADR 解决**：不涉及西文断词算法（hyphenation 用 Liang 算法，按标准实现）。

> **2026-12 实现说明**：`line::kp` 已落地 Knuth-Plass（整数版），但**暂不做连字**——没有词典时 `flagged` 断点不会产生，因此英文断行比 TeX 保守（长词按可用宽度预切，等价 CSS `overflow-wrap`）。这也是 `plain-latin` 语料一致率目前达不到 98% 的主因，将成为 M1 的待办。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 全量对齐 xelatex | 简单 | 抹平差异化 |
| B 只比可比的 + 不变量验差异 | 逻辑自洽 | 需设计不变量指标 |
| C 完全不用 xelatex | 可控 | 无外部真值 |

## 3. 决定 / Decision

> **Compare line-break positions with TeX only on plain Latin and plain CJK (no punctuation). Assert invariants for the differentiated parts.**

选 **B**。`plain-latin` / `plain-han` 比断点（≥98%）；`typography-probe` 比不变量：行宽误差 ≤0.5%、禁则违规 0、栏高平衡差 ≤1 行。

## 4. 后果 / Consequences

**正面（Pros）**

- 测试目标与产品目标一致
- 差异化部分也有客观判据

**负面（Cons / 我们接受）**

- 不变量指标需人工校准
- 无法直接回答“比 ctex 好多少”

**需要监控的信号（Monitor）**

- 不变量指标长期不动 → 可能写死了
- plain 语料一致率下降

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

xelatex 版本见 ADR-0004。

## 6. 如果这条被推翻 / If Revisited

若对外要证明“比 ctex 好”，需另做公开对比报告（可比语料 + 人工评分）。
