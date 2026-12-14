# ADR-0003: 技术栈：全 Rust + egui，鸿蒙走 ArkTS 壳 / Rust + egui, HarmonyOS via ArkTS Shell

- **日期 / Date**：2026-12-11
- **状态 / Status**：**已取代（Superseded）by ADR-0025**（2026-12-14：UI 壳改 Flutter 单壳；内核仍全 Rust）。
  本文保留作历史记录：其中"内核自研 + 浮点定点纪律 + egui 只当面板与三角形渲染器"的论证仍解释 v1 的选择。
- **关联 / Related**：开发文档 §1〔ED01〕〔ED03〕；PRD §22

## 1. 背景 / Context

项目要覆盖桌面三平台 + 鸿蒙 + 安卓 + iOS，且引擎是自研的重计算代码。原方案 Qt（LGPL）与“闭源收费 + iOS 上架”冲突（LGPL 要求可替换库，App Store 要求静态链接）。

Rust gives memory safety for the font engine and removes the LGPL/iOS conflict entirely.

**不在本 ADR 解决**：不决定 UI 视觉设计；不决定具体鸿蒙 API 版本（见 §5）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A C++/Qt（LGPL 动态链接） | 生态成熟 | iOS 不可行；许可纠纷 |
| B C++/Qt 商业授权 | 最省心 | ¥2–4 万/年 |
| C 全 Rust + egui | 无许可问题、内存安全、单工具链 | egui 控件生态弱、无原生观感 |
| D Electron + TS | 界面最快 | 排版性能天花板低 |

## 3. 决定 / Decision

> **Full Rust: matia-core + matia-presenter as libraries, egui/eframe for desktop shells, ArkTS shell + eframe-ohos for HarmonyOS.**

选 **C**。三壳架构：ArkTS 壳（鸿蒙）+ eframe/winit 壳（桌面/移动）；页面文字一律走自研 shaping 转 mesh，**不用 egui 自带文本渲染**。egui 只当“面板系统 + 三角形渲染器”。

## 4. 后果 / Consequences

**正面（Pros）**

- 消除 LGPL/iOS 冲突
- 字体引擎的内存安全由编译器保证
- 单工具链（cargo）跨全部目标

**负面（Cons / 我们接受）**

- egui 的控件、IME、无障碍都要自己补（ADR 见开发文档 §18、§19）
- 鸿蒙 target 是 Tier 3，工具链要自己钉

**需要监控的信号（Monitor）**

- 鸿蒙构建失败率
- egui 升级是否破坏自定义渲染路径

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

**两处写，以配置文件为准**：`rust-toolchain.toml` 钉 `"1.92.0"`（本机已安装；改版本走月度窗口）；`shells/shell-ohos/build-profile.json5` 钉 `compileSdkVersion = "OHOS_API_LEVEL"`；DevEco Studio 版本 = `"DEVECO_VERSION"`（装好后回填此处）。

## 6. 如果这条被推翻 / If Revisited

若 egui 的多窗口/IME 成为死结（连续 2 个月无进展），可考虑“壳换成原生 UI 工具包 + 保留 presenter”——presenter 不依赖 egui 具体版本，这条后路是刻意留的。
