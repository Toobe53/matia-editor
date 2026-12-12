# ADR-0014: 公式边界的 f64→定点转换规则 / Crossing the Float Boundary at the Formula Edge

- **日期 / Date**：2026-12-12
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：ADR-0002（定点数）、PRD §10.1、`Matia-开工决策-12条.md` H3

## 1. 背景 / Context

`ratex-layout` 的 `LayoutBox { width, height, depth, content, color }` 全部是 `f64`。
我们的排版必须整数定点（`Length(i32)`，1/1000pt），否则跨端一致性（ADR-0011 第 1 层）无法保证。

**不在本 ADR 解决**：公式内部的断行（公式整体不可断，PRD §10.1）；ratex 的字体度量与我们的 shaping 是否一致（M1 单独验证）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 让公式也用定点，改 ratex fork | 完全一致 | 维护一个 fork，升级即地狱 |
| B 边界处统一量化（本 ADR） | 零 fork、规则简单 | 需要固定舍入规则并测试 |
| C 公式单独走浮点管线，最后再合成 | 灵活 | 两套坐标体系，基线对齐必错 |

## 3. 决定 / Decision

> **Quantize once, at the boundary, with a single documented rounding rule.**

选 **B**。规则：

```text
Length::from_milli(round(box.width * 1000.0))   // 四舍五入，round half away from zero
```

三条硬约束：

1. **只在 `math` 模块的入口做一次转换**，之后全整数流转；
2. 舍入必须用 `f64::round()`（就近取整、.5 远离零），**禁止 `as i32` 截断**（截断会在深奥嵌套里累积偏差）；
3. `depth` 参与行高计算时同样先量化（PRD §10.1：含公式的行高不能被撑大）。

## 4. 后果 / Consequences

**正面**：公式盒与正文盒在同一坐标系；基线对齐可用整数比较；跨端一致。

**负面**：公式内部坐标仍是 f64，若将来要做"公式内逐字形定位"会再次遇到边界；届时在 `math` 模块内单独定规则。

**需要监控**：`test_math_box_quantization`（同一公式两次量化结果相同）、含公式行与纯文字行高差 ≤ 1/1000pt。

## 5. 版本与配置

`ratex-layout` 钉 `0.1.16`（crates.io 上的 `ratex` 0.0.1 是占位符，见开工决策 H3）。

## 6. 如果这条被推翻

若要公式参与行内断行（当前不做），必须先把 ratex 的输出改成定点——那等于 fork，需重新评估。
