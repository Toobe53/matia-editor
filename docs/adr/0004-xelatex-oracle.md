# ADR-0004: xelatex 只做测试真值，不进产品 / xelatex as Test Oracle Only

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：开发文档 §6.3、§7 G6；PRD 铁律 6

## 1. 背景 / Context

自研引擎需要“标准答案”才能判断对错。TeX 是最成熟的参照，但把 TeX 放进产品会与 ADR-0001、PRD 铁律 6 冲突（不自研引擎 / 不读 `.tex` 正文）。

We need a ground truth, but shipping TeX would violate ADR-0001 and PRD Rule 6.

**不在本 ADR 解决**：不涉及 LaTeX 模板转译（那是解析样式声明，不是排版真值，见 PRD §17）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 不引入 TeX，只靠人工看图 | 零依赖 | 无自动化、无法回归 |
| B 引入 xelatex 作为 CI 测试真值 | 有客观答案、可自动化 | CI 要装 TeX（约 300MB） |
| C 自建黄金样本 | 完全可控 | 人工标注 20 页需 2–3 天，样本有限 |

## 3. 决定 / Decision

> **xelatex runs in CI and on the developer machine only. It is never linked, bundled, or invoked at runtime by the product.**

选 **B + C 叠加**：`plain-latin` / `plain-han` 与 xelatex 比断点；`typography-probe` 用人工标注的黄金样本比不变量（因为中文标点规则故意与 ctex 不同，见 ADR-0012）。

## 4. 后果 / Consequences

**正面（Pros）**

- 断行正确性有外部真值
- CI 可自动回归
- 与产品完全隔离，无许可风险

**负面（Cons / 我们接受）**

- CI 需装 texlive-xetex + poppler
- xelatex 版本变化会影响结果（需钉版本）

**需要监控的信号（Monitor）**

- xelatex 一致率突然下降 → 先怀疑 CI 环境，再怀疑代码

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

CI 用 `texlive-xetex`（Ubuntu LTS 源，版本随镜像）；本地 `xelatex --version` 记录在 `docs/dev/oracle-env.md`。**不得进入 Cargo.toml / 发布包**。

## 6. 如果这条被推翻 / If Revisited

若 TeX 的判定与我们的规则长期冲突（一致率 < 90%），改为纯黄金样本方案。
