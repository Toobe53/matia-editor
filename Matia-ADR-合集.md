# Matia 架构决策记录合集（ADR-0001 ~ ADR-0013）

> 日期：2026-12-11　状态：全部已接受（Accepted）
> 语言：**正文中文 + 关键段落英文**（决定段为英文，便于对外交流）
> 单篇原件在 `docs/adr/`，本文由脚本自动汇编，**以单篇为准**（避免两份漂移）。
> 上游：《Matia-产品开发文档 v1.1》§21 附录 G；《Matia-产品需求文档 v2.0》

## 目录

1. ADR-0001: 为什么自研排版引擎而不是嵌入 TeX/Typst / Why We Build Our Own Typesetting Engine
2. ADR-0002: 为什么所有排版长度用 1/1000pt 定点整数 / Fixed-Point Lengths Instead of Floats
3. ADR-0003: 技术栈：全 Rust + egui，鸿蒙走 ArkTS 壳 / Rust + egui, HarmonyOS via ArkTS Shell
4. ADR-0004: xelatex 只做测试真值，不进产品 / xelatex as Test Oracle Only
5. ADR-0005: 视觉基线只能人工批准 / Baselines Require Human Sign-off
6. ADR-0006: 三壳架构：功能只写在 presenter / Three Shells, One Presenter
7. ADR-0007: .mta 是 zip 且规范公开 / .mta Is a Zip, Spec Is Public
8. ADR-0008: AI 全面写代码但不追溯，用三道客观门替代 / AI Writes Everything, Accountability via Gates
9. ADR-0009: 放弃 panic=abort，改 unwind + 分离调试符号 / Drop panic=abort
10. ADR-0010: 单进程多窗口 + 共享缓存池 / One Process, Many Windows, Shared Caches
11. ADR-0011: 三端一致性用三比，不用单 hash / Three-Layer Cross-Platform Equality
12. ADR-0012: 差分测试只比“应一样”的部分 / Differential Testing Scoped to the Comparable
13. ADR-0013: 用“必须验证清单”取代行覆盖率门 / Verification Checklist over Line Coverage

---

# ADR-0001: 为什么自研排版引擎而不是嵌入 TeX/Typst / Why We Build Our Own Typesetting Engine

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

---

# ADR-0002: 为什么所有排版长度用 1/1000pt 定点整数 / Fixed-Point Lengths Instead of Floats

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

---

# ADR-0003: 技术栈：全 Rust + egui，鸿蒙走 ArkTS 壳 / Rust + egui, HarmonyOS via ArkTS Shell

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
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

---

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

---

# ADR-0005: 视觉基线只能人工批准 / Baselines Require Human Sign-off

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：开发文档 §6.4、§7 G7〔ED07〕〔ED26〕

## 1. 背景 / Context

项目采用“AI 全面写代码、不追溯作者”的模式（ADR-0008）。若 AI 也能修改视觉回归的基准图，它就获得了一种能力：**把排歪的版面“重拍快照”变成正确**。这道门必须由人守。

If AI can rewrite the golden images, it can bless its own regressions.

**不在本 ADR 解决**：不涉及单元测试断言（由 G5 验证清单与 review 守）；不涉及文本内容比对。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 基线只能人工批准 | 无法被绕过 | 每天花 5–10 分钟看图 |
| B AI 可改基线但必须贴 diff | 省事 | AI 常“忘了贴”，监督成本转嫁给自己 |
| C 不做快照只做数值断言 | 简单 | 版面“难看”无法被测试发现 |

## 3. 决定 / Decision

> **Only a human can bless baselines. CI verifies the baseline manifest hash; any change outside the approved flow fails the build.**

选 **A**。`baselines/` 只能由 `tools/bless-baseline.sh`（需人工输入 `yes`）修改，改完必须同步更新 `MANIFEST.sha256`；CI 在固定 Docker 镜像内 `sha256sum -c` 校验，未走流程的改动直接失败。

## 4. 后果 / Consequences

**正面（Pros）**

- 版面回归无法被作弊
- 基线变更本身成为一次 review

**负面（Cons / 我们接受）**

- 每次有意改动版式都要人工看图并重批
- 跨平台差异需靠 Docker 消除（〔ED26〕）

**需要监控的信号（Monitor）**

- 某次 PR 同时改了代码与基线 → 重点复核
- 基线变更频率突然升高 → 说明引擎不稳定

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

基线由 `docker/visual/Dockerfile` 内的 poppler / 字体版本决定；镜像 tag 记录在 `baselines/MANIFEST.sha256` 首行。

## 6. 如果这条被推翻 / If Revisited

若人工看图成为瓶颈（每周 > 1 小时），可引入“只对变化页抽检”的抽样策略，但**批准权仍在人**。

---

# ADR-0006: 三壳架构：功能只写在 presenter / Three Shells, One Presenter

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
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

---

# ADR-0007: .mta 是 zip 且规范公开 / .mta Is a Zip, Spec Is Public

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：PRD 铁律 5〔D26〕〔D32〕；开发文档 §11

## 1. 背景 / Context

文档格式决定用户是否被锁死。机构采购的第一个问题通常是“数据能不能带走”。同时，格式公开能让人帮你写导入导出。

A closed format buys lock-in and loses institutional trust.

**不在本 ADR 解决**：不涉及加密实现（可选 AES-256-GCM 包整个 zip，规范里写清）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 私有二进制格式 | 性能最好、防逆向 | 机构不信任、无生态 |
| B zip + JSON + 公开规范 | 可直接 unzip 查看、可第三方读写 | 文件较大、易被解析 |
| C SQLite 容器 | 事务性好 | 不易 diff、不便人工查看 |

## 3. 决定 / Decision

> **The document is a zip container with manifest.json + content.json + resources; the spec is published with the product.**

选 **B**。规范见 PRD 附录 B；`content.json` 键序固定、坐标用定点整数（ADR-0002）、不含时间戳。

## 4. 后果 / Consequences

**正面（Pros）**

- 用户可自行检查内容
- 第三方可写导入导出
- 版本迁移规则可公开承诺

**负面（Cons / 我们接受）**

- 体积略大
- 需要一个 fuzz 目标保证解析器安全

**需要监控的信号（Monitor）**

- `mta_parse` fuzz 出现 panic
- 第三方读写器兼容性问题

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

`format_version` 独立于应用版本；引擎至少读 `当前 - 2`；语料库见开发文档 §11.3.1。

## 6. 如果这条被推翻 / If Revisited

若体积成为问题，可在 zip 内对 `content.json` 用 zstd——但**容器格式不变**。

---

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

---

# ADR-0009: 放弃 panic=abort，改 unwind + 分离调试符号 / Drop panic=abort

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：开发文档 §19〔ED18〕〔ED33〕；PRD §23.2、§25.7

## 1. 背景 / Context

v1.0 的 `panic = "abort"` 与 PRD 两条承诺直接冲突：崩溃后要能恢复到 30 秒内、崩溃日志要含调用栈。abort 会立即杀进程，两条都做不到。

`panic=abort` kills the process before autosave and makes stack traces impossible.

**不在本 ADR 解决**：不涉及 core dump 策略（桌面端可选开启，规范另定）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 保持 abort | 包小、性能好 | 无法救内容、无栈 |
| B unwind + split-debuginfo | 可捕获、可还原栈 | 包大 5–15MB |
| C abort + 后台快照线程 | 包最小 | 多一套并发快照机制 |

## 3. 决定 / Decision

> **panic = "unwind"; ship stripped binaries but archive split debug symbols per release.**

选 **B**。`[profile.release]` 用 `panic="unwind"`、`debug="line-tables-only"`、`strip="none"`；构建后 `objcopy --only-keep-debug` 生成 `.debug`，符号归档到私有存储（开发文档 §19.4）。

## 4. 后果 / Consequences

**正面（Pros）**

- 能写 autosave、能捕获栈
- 单条命令失败不拖垮应用

**负面（Cons / 我们接受）**

- 发布包变大
- 符号归档丢失则栈只剩地址

**需要监控的信号（Monitor）**

- 符号归档缺失或超过保留期
- `MT-7002 命令执行出错` 频率

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

`rust-toolchain.toml` 的 `1.92.0`；符号命名 `matia-vX.Y.Z-<target>.debug`。

## 6. 如果这条被推翻 / If Revisited

若包体积成为分发障碍，可对移动端单独用 abort + 更激进快照（仍在评估）。

---

# ADR-0010: 单进程多窗口 + 共享缓存池 / One Process, Many Windows, Shared Caches

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：开发文档 §18〔ED20〕〔ED24〕

## 1. 背景 / Context

产品需要多窗口（PRD 〔D44〕）。若每窗口一个进程，字体图集（几十 MB）与 GPU 上下文各一份，内存翻倍；若每窗口一套独立引擎且不共享，同样翻倍。

Per-window processes duplicate the font atlas and GPU context.

**不在本 ADR 解决**：不涉及跨窗口协作编辑（明确不做实时协作）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 每窗口独立进程 | 崩溃隔离 | 内存翻倍、冷启动 2s/窗 |
| B 单进程多窗口 + 共享池 | 内存省、启动快 | 一个窗口崩可能全崩 |
| C 先只做单窗口 | 最省事 | 与 PRD 决策冲突 |

## 3. 决定 / Decision

> **Single process; each window has its own presenter, document and undo stack; font atlas, GPU device, AI config and recent files are shared.**

选 **B**。共享：字体引擎与字形图集、wgpu device/queue、AI 配置、最近文件、界面语言；独立：Document、UndoStack、Viewport。同文档二次打开 → **聚焦已有窗口**。

## 4. 后果 / Consequences

**正面（Pros）**

- 内存约 1.6× 单窗口（而非 3×）
- 新窗口几乎瞬时

**负面（Cons / 我们接受）**

- 进程级崩溃影响所有窗口
- 需单实例锁与跨窗口资源生命周期管理

**需要监控的信号（Monitor）**

- 三窗口内存是否 ≤ 单窗口 × 1.6
- 单实例锁异常退出后是否残留

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

无。

## 6. 如果这条被推翻 / If Revisited

若“一个窗口崩溃导致全部文档丢失”，改为文档级子进程（选项 A 的变体）。

---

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

---

# ADR-0012: 差分测试只比“应一样”的部分 / Differential Testing Scoped to the Comparable

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：开发文档 §6.3、§7 G6〔ED22〕

## 1. 背景 / Context

v1.0 要求“与 xelatex 断行一致率 ≥ 98%”。但产品卖点是**中文标点挤压与中西文间距比 ctex 更细**：若真做出差异化，阈值必然达不到；若达到了，说明没做出差异化。

A 98% agreement target contradicts the differentiation we sell.

**不在本 ADR 解决**：不涉及西文断词算法（hyphenation 用 Liang 算法，按标准实现）。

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

---

# ADR-0013: 用“必须验证清单”取代行覆盖率门 / Verification Checklist over Line Coverage

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：开发文档 §6.2、§7 G5〔ED25〕

## 1. 背景 / Context

行覆盖率是最好刷的指标。项目采用 AI 全写模式（ADR-0008），把行覆盖率设为门，等于训练 AI 写“能变绿但断言为空”的测试。

Line coverage is the easiest metric to game, and we let AI write the tests.

**不在本 ADR 解决**：不涉及集成/E2E 比例（由 §6.1 金字塔控制）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 行覆盖率 85% | 直观 | 可刷、鼓励假测试 |
| B 必须验证清单 | 不可刷、与业务不变量对齐 | 需人维护清单 |
| C 行覆盖 + 变异测试 | 较难刷 | 跑得慢、配置复杂 |

## 3. 决定 / Decision

> **Each module maintains a checklist of invariants; CI fails if any listed test name is missing. Line coverage becomes a trend metric only.**

选 **B**。`docs/verify/<module>.md` 列条目与测试名；`tools/check-verify-list.sh` 校验每条都有同名测试；**条目只增不删**（删条需 ADR）。

## 4. 后果 / Consequences

**正面（Pros）**

- 门槛与真实不变量绑定
- 无法用空断言刷过

**负面（Cons / 我们接受）**

- 清单质量取决于人
- 新增重要行为需同步补清单

**需要监控的信号（Monitor）**

- 清单条目数长期不增长
- 出现“清单里有但测试是空断言”

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

无。

## 6. 如果这条被推翻 / If Revisited

若清单维护成本过高，可自动从测试名生成清单的一半，但删除权仍在人。
