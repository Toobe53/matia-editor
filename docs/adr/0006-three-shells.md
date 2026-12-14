# ADR-0006: 三壳架构：功能只写在 presenter / Three Shells, One Presenter

- **日期 / Date**：2026-12-11
- **状态 / Status**：**部分取代（Superseded in part）by ADR-0025**（2026-12-14）：
  "壳"从三壳改为 **Flutter 单壳**；但**"功能只写在 presenter、壳层零业务"这条核心约束不变**，
  并在 ADR-0025 升级为硬纪律 A4/H5。
- **关联 / Related**：PRD 铁律 A1〔D35〕；开发文档 §1.3、§10

## 1. 背景 / Context

产品要求移动端与桌面端**功能完全一致**（PRD 〔D35〕）。若把功能写进各自的壳层，两端必然分叉——第 2 个月就长出两套命令表。

Feature parity cannot be enforced by discipline; it must be enforced by where code is allowed to live.

**不在本 ADR 解决**：不涉及渲染实现差异（壳层可有不同 window/surface，但不得有不同功能）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 各壳各自实现 | 上手快 | 必然分叉 |
| B 功能全在 presenter，壳只做窗口/输入/系统能力 | 天然一致 | 壳层能力受限时要绕 |
| C 条件编译按平台分支 | 灵活 | 分叉以 `cfg` 形式回来 |

## 3. 决定 / Decision

> **All features live in matia-presenter. Shells may only contain: window/surface, input forwarding, OS capabilities, lifecycle.**

选 **B**。命令注册表在 presenter 里，三端跑同一个快照测试（230 条命令必须完全相等）。壳层出现业务逻辑即打回。

## 4. 后果 / Consequences

**正面（Pros）**

- “功能一致”有可机器验证的判据
- 新增平台只需写壳

**负面（Cons / 我们接受）**

- 平台特有交互（如鸿蒙服务卡片）要么不进壳要么单独立项
- 壳层能力缺口需要抽象层

**需要监控的信号（Monitor）**

- `shells/` 下出现文档模型或布局代码
- 命令表快照测试不一致

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

presenter 只依赖 `egui::RawInput/FullOutput` 的**数据结构**，不依赖 eframe 具体版本。

## 6. 如果这条被推翻 / If Revisited

若某平台需独占功能（如鸿蒙分布式），将其定义为“平台扩展命令”，仍注册在 presenter，由壳声明可用性。
