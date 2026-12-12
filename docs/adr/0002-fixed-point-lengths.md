# ADR-0002: 为什么所有排版长度用 1/1000pt 定点整数 / Fixed-Point Lengths Instead of Floats

> **部分条款已被 ADR-0018 取代（2026-12-12）**：文字整形改用 HarfBuzz。
> 原文保留以记录决策历史——排版算法自研、长度定点这两条**仍然有效**。


- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：PRD 铁律 A3、§5.4；开发文档 §8.4

## 1. 背景 / Context

PRD 要求同一份文档在三端导出**逐页相同**的 PDF。浮点数在 x86 与 ARM 上的中间结果可能差 1ulp；这种差异在单页看不出来，但在 100 页文档里会累积成“断页位置差一行”。

Floating-point results can differ by 1 ulp across architectures. Over 100 pages this becomes a page-break one line off.

**不在本 ADR 解决**：不涉及渲染（栅格化阶段允许用 f64，但只能用于绘制，不得回流到布局）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A `f64` 全程 | 写法自然 | 跨端不确定 |
| B `i32` 定点 1/1000pt | 完全确定、可比较、可哈希 | 需要自定义类型与转换 |
| C 有理数（分数） | 无精度损失 | 性能差、代码复杂 |

## 3. 决定 / Decision

> **All layout lengths are i32 fixed-point at 1/1000 pt. No f32/f64 allowed under matia-core/src/{line,page}.**

选 **B**。定义 `Length(i32)`，单位 1/1000pt；mm/pt 转换用常量乘法；`f64` 只允许出现在渲染边界（`to_pt_f64()`）。CI 静态检查禁止 `crates/matia-core/src/{line,page}/` 出现 `f32`/`f64`。

## 4. 后果 / Consequences

**正面（Pros）**

- 布局结果可逐字节比较（ADR-0011 第 1 层）
- 无跨平台漂移
- 哈希稳定，可用于缓存键

**负面（Cons / 我们接受）**

- 每处长度都要显式转换，代码略啰嗦
- 需要为 mm/pt/em/百分比写转换函数并测试

**需要监控的信号（Monitor）**

- CI 出现 `f64` 字样（G2 的一部分）
- 三端比较第 1 层失败

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

无外部版本。转换常量的精度（1mm = 2835/1000 pt）写进单元测试。

## 6. 如果这条被推翻 / If Revisited

若将来需要 1/1000pt 以上精度（如极细线条），改为 1/10000pt 需要全量迁移——成本高，建议现在就想清楚。
