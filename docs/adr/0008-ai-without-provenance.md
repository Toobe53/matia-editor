# ADR-0008: AI 全面写代码但不追溯，用三道客观门替代 / AI Writes Everything, Accountability via Gates

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：开发文档 §1.1 冲突 A、§7.1、§9〔ED05〕〔ED13〕

## 1. 背景 / Context

项目所有者选择“AI 写全部代码 + 人 review”，且不做 AI 来源追溯。这意味着出现隐蔽 bug 时无法反查“是谁写的、为什么这么写”。唯一替代方案是**让错误无法悄悄通过**。

Without provenance, correctness must be proven by gates, not by authorship.

**不在本 ADR 解决**：不涉及具体模型选型（产品内 AI 能力见 PRD §18）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 全部追溯（提交标记 + prompt 记录） | 可审计 | 每步成本高 |
| B 不追溯，靠自动化门 | 成本最低 | 前提是门不可刷 |
| C 只追溯内核 | 折中 | “哪些算内核”会扯皮 |

## 3. 决定 / Decision

> **No provenance tracking. Three gates replace it: differential test (ADR-0012), human-blessed baselines (ADR-0005), verification checklist (ADR-0013).**

选 **B**，并把“门不可刷”作为硬前提：G5 清单门（不可删条目）、G6 差分（外部真值）、G7 基线（人工批准）。任何一次“赶进度跳过 G6/G7”，必须在 PR 里附一条 ADR 说明风险。

## 4. 后果 / Consequences

**正面（Pros）**

- 开发速度快
- 注意力集中在“结果对不对”

**负面（Cons / 我们接受）**

- 无法追责到具体改动
- 对门依赖度极高，门一破就全线失守

**需要监控的信号（Monitor）**

- PR 里“跳过 G6/G7”的次数
- 一周内没有一次门拦住真实错误 → 门形同虚设（周报第 1 问）

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

无。

## 6. 如果这条被推翻 / If Revisited

若“测试全绿但排版错”累计 ≥3 次，改为“内核强制追溯”（选项 C）。
