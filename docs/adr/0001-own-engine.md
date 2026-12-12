# ADR-0001: 为什么自研排版引擎而不是嵌入 TeX/Typst / Why We Build Our Own Typesetting Engine

> **部分条款已被 ADR-0018 取代（2026-12-12）**：文字整形改用 HarfBuzz。
> 原文保留以记录决策历史——排版算法自研、长度定点这两条**仍然有效**。


- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：PRD 铁律 1；开发文档 §1〔ED01〕

## 1. 背景 / Context

排版质量是整个产品唯一无法外包的东西。嵌入第三方排版器（XeTeX、Typst）能省 10–25 人年，但排版细节（断行代价函数、分页保持规则、中文标点挤压）将完全由别人的实现决定；一旦用户反馈“这一页排歪了”，我们只能等上游。

The one thing we cannot outsource is typesetting quality. Embedding XeTeX or Typst saves 10–25 person-years, but every typographic detail would be dictated by an upstream we cannot control.

**不在本 ADR 解决**：不涉及字体 shaping（见 ADR-0002 与 PRD §9）、不涉及公式排版（公式复用 `ratex`，见 PRD §10.1）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 | 成本 |
|---|---|---|---|
| A 嵌入 XeTeX（Tectonic 路线） | 现成、可吃 6900 包生态、格式合规最保险 | 慢（几十秒）、无法改排版算法、进程沙箱要自己做 | 6 人月 |
| B 嵌入 Typst | 快、可嵌入、Apache-2.0 | 生态小（600+ 包）、期刊模板几乎为零 | 6 人月 |
| C 双后端（Typst 预览 + TeX 导出） | 体验最好 | 维护两条管线 | 12 人月 |
| D 自研 | 排版细节完全可控，构成唯一护城河 | 最贵，且必须自己保证正确性 | 28 人月 |

## 3. 决定 / Decision

> **We build our own engine, and we treat TeX/Typst only as test oracles (ADR-0004), never as runtime dependencies.**

选 **D**。理由：产品定位是“排出来能付印、能过审”，这句话只有在引擎属于自己时才敢承诺。同时接受两个约束：① 公式不重写（用 `ratex`）；② TeX 只作测试真值（ADR-0004），不进产品。

## 4. 后果 / Consequences

**正面（Pros）**

- 断行/分页/中文规则可针对国内文档场景优化，形成差异化
- 排版结果是确定性的（配合 ADR-0002），可做跨端一致性验收
- 出问题能自己定位到行级

**负面（Cons / 我们接受）**

- 28 人月，是整个项目最贵的一块
- 没有社区帮你修 bug
- 必须自建一套“标准答案”验证体系（ADR-0004、ADR-0005）

**需要监控的信号（Monitor）**

- 第 6 个月仍排不出一页完整中文 PDF → 触发 PRD §28 熔断第 1 条
- 断行 bug 连续 6 周不下降 → 同上

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

引擎无外部版本依赖。`rust-toolchain.toml` 钉 "1.92.0"（本机已安装，改版本走月度窗口），以配置文件为准。

## 6. 如果这条被推翻 / If Revisited

若 M1 完成度 < 60%，优先考虑“降级为文档流级引擎 + 现成 shaping”（PRD §28 熔断），而不是推翻重来。
