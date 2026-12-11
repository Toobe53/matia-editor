# ADR-0011: 三端一致性用三比，不用单 hash / Three-Layer Cross-Platform Equality

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：PRD §27.2 B 表；开发文档 §18.4〔ED21〕

## 1. 背景 / Context

v1.0 用 `deterministic_hash` 声称能证明“排版逐位相同”。但 hash 只覆盖布局树；字体子集顺序、栅格化、PDF 压缩顺序不同，最终 PDF 仍可能不同——而产品卖的就是“印出来一模一样”。

A layout hash cannot prove two PDFs look identical.

**不在本 ADR 解决**：不涉及“同一平台不同次运行”的确定性（由定点数保证，见 ADR-0002）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 只比 hash | 极快 | 证明不了 PDF |
| B 只比 PDF 像素 | 最接近感知 | 红了不知哪层错 |
| C 三比（布局/坐标/像素） | 可定位、可分层 | CI 成本高 |

## 3. 决定 / Decision

> **Compare in three layers: serialized layout bytes, PDF text-layer coordinates, and page pixels.**

选 **C**。① 布局树序列化逐字节；② PDF 文本层坐标差 ≤ 0.01pt 且断页索引序列相同；③ 整页像素差异 ≤ 0.1%。hash 仅作第 1 层快速降级判断。

## 4. 后果 / Consequences

**正面（Pros）**

- 任一层红都能定位到层
- 覆盖“布局对但渲染错”

**负面（Cons / 我们接受）**

- CI 时间增加
- 需固定 Docker 镜像消除环境差异（ADR-0005）

**需要监控的信号（Monitor）**

- 第 2 层过而第 3 层失败 → 栅格化差异
- 第 1 层失败 → 定点数或平台分支

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

像素比较的 poppler 版本由 Docker 镜像钉死。

## 6. 如果这条被推翻 / If Revisited

若 CI 时间成为瓶颈，可把第 3 层降为“仅里程碑时跑”。
