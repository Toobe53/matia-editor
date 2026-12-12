# Matia 开工前置决策 38 条（G/H/I/K/L/M/N 系列）

> 日期：2026-12-11　决策人：项目所有者　T0 = 2026-12-11
> 与 D 系列（产品，55 条）、E 系列（工程，35 条）并列的第三组决策：**"能不能开工"的决策**。
> 关联：`Matia-产品开发文档-v1.1.md`、`docs/adr/`、`Matia-稳健性审查报告.md`

## 一、授权与治理（G1、H2）

| # | 决策 | 选择 | 落地物 |
|---|---|---|---|
| G1 | core 开源授权与贡献模型 | **Apache-2.0 + DCO**（不签 CLA，保留全部商业权） | `LICENSE`、`NOTICE`、`CONTRIBUTING.md` 的 DCO 段、14 个文件的 SPDX 头 |
| H2 | 公开仓何时建 | **现在就建 + 自动镜像**（每周一 + 每次 release） | `tools/mirror-core.sh`（dry-run 默认、带泄漏检查）、`.github/workflows/mirror-core.yml` |

**为什么 H2 必须现在做**：选了 DCO 就需要有地方能提交签过 DCO 的 PR。私有仓里的"开源"拿不到任何外部贡献。

## 二、技术选型（G2、G3、H3、H5）

| # | 决策 | 选择 | 依据/风险 |
|---|---|---|---|
| G2 | 读 OpenType 表的库 | **`skrifa`**（Google Rust 字体栈，v0.50.0 已确认可拉取） | 覆盖更全；API 变动比 ttf-parser 勤 → 版本钉死 |
| G3 | M1 第一批字体 | **思源宋 SC + 思源黑 SC + 霞鹜文楷** | 三套覆盖正文/标题/装饰；`assets/fonts/FONTS.md` 已建，sha256 待填 |
| H3 | 公式方案 | **先花 1 天验证 ratex 家族**（已提前完成验证，见下） | 结论见"三、已完成的验证" |
| H5 | 字体子集化 | **自研**（与 ADR、PRD 一致） | 只做"按字形集合裁表 + 重写 cmap/hmtx/loca"，约 2–3 周 |

## 三、已完成的验证（H3 提前跑完）

**发现 1：crates.io 上的 `ratex` 是空壳。**
```
ratex = "0.0.1"   # RaTeX - placeholder
```
真正的引擎是**一族 crate**，全部 `0.1.16`：

| crate | 作用 |
|---|---|
| `ratex-parser` | LaTeX 公式解析 |
| `ratex-layout` | 排版引擎（**入口：`ratex_layout::layout()`**） |
| `ratex-font` / `ratex-katex-fonts` | 字体度量与 KaTeX 字体 |
| `ratex-types` | `DisplayList { width, height, depth: f64, items }` |
| `ratex-pdf` | PDF 导出，**内部用的正是 `pdf-writer`**（与我们选型一致） |

**发现 2：`LayoutBox { width, height, depth: f64, content, color }`** —— 这正是 PRD §10.1 要的"盒子 + depth"，基线对齐可以做到。

**发现 3（新风险，需新 ADR）**：ratex 全程用 `f64`，而我们的排版必须整数定点（ADR-0002）。**边界转换规则必须显式定义**（舍入方式、跨平台一致性），否则公式会破坏"三端逐字节相同"。

> 结论：H3 验证**通过**，但 PRD 里"用 ratex"这句要改成"用 `ratex-layout` + `ratex-types`"，并新增 ADR-0014 定义 f64→定点的边界规则。

## 四、开工方式与节奏（G4、G5、G6、H1、H4）

| # | 决策 | 选择 | 落地物 |
|---|---|---|---|
| G4 | B1 压力书来源 | **按 checklist 自写**（100 页，每类边界 ≥2 次） | `bench/b1-stress-book/CHECKLIST.md` |
| G5 | 是否先做 spike | **先做 2 周垂直 spike** | `docs/spike/pre-spike-plan.md`（含 D1–D14 排期与失败预案） |
| H1 | spike 通过标准 | **四条硬指标**（真实度量 / shaping 对拍 / 排 20 行 / 与 xelatex 可解释对比） | 同上 |
| G6 | T0 与节奏 | **2026-12-11 = T0**，M1 = 2027-12，**每月末必须可演示** | 本文件顶部 + `docs/weekly/` |
| H4 | G8 基准环境 | **固定容器 + 记录机型** | `docker/bench/Dockerfile`、`docs/dev/bench-machine.md` |
| H6 | A 类杂事 | **一次性补完** | 见"五、本轮补齐清单" |
| I1 | 动效规格 | **恢复"布局时间采样"**（v1 的 Matia Time）→ ADR-0015 | PRD §16.3.1 |
| I2 | PDF 文本层 | **M1 做 TrueType 子集嵌入**（当前轮廓版是 spike，不可检索） | PRD §11.1 |
| K1 | 演示形态 | **自家独立文件 `.mdeck` + 可导 HTML** | output-matrix §1 |
| K2 | 演示交互 | **全套演讲者视图**（讲稿/计时/下页预览/激光笔） | output-matrix §1.3 |
| K3 | 表格数据 | **CSV（一表一文件）+ XLSX（多 sheet）** | output-matrix §3 |
| K4 | 重交互 | **可再编辑（内嵌编辑器）** | output-matrix §4.3 |
| K5 | 交互状态 | **本地存 + 可导出答案文件** | output-matrix §4.2 |
| K6 | 四形态一致性 | **块序列 + 字形序列 + 表格数据 三重一致** | output-matrix §5 |
| L1 | `.mdeck` 定位 | **发布包（不可编辑）** → ADR-0016 | docs/adr/0016 |
| L2 | 内嵌编辑范围 | **只能改文字** | output-matrix §4.3 |
| L3 | 字体体积 | **只嵌用到的字形子集**（0.3–1MB） | output-matrix §4.3 |
| L4 | 可再编辑排期 | **M5（2029 后）**，M3 只做播放+交互 | output-matrix §4.3 |
| M1 | 排期形态 | **交付切片 S1–S5**（每 2 周一个成品），替代纵向串行 | 开发文档 §21 |
| M2 | 契约变更 | **契约测试先行**（PageSetup / format_version / Break / page_point） | 开发文档 §24 |
| M3 | 导出架构 | **`Exporter` trait**，新格式内核零改动 | 开发文档 §22 |
| M4 | 布局结构 | **拆 pass1 组盒 / pass2 分页**（表格与浮动体前置） | 开发文档 §23 |
| M5 | 质量信号 | **零件 / 成品 / 方向 三层**，G6 改为"不低于上版" | 开发文档 §7.1 |
| M6 | 文档治理 | 高频三项（导出矩阵/验收判据/版面参数）走 spec 生成 | docs/README.md |
| M7 | 范围 | **M2 前冻结新增输出形态与节点类型** | 开发文档 §25 |
| N1 | 增量重排粒度 | **按块重排**（块键 = 内容+版面+字体哈希） | 开发文档 §31 |
| N2 | 对外接口宽度 | **收窄成 trait 门面**（`LayoutEngine`/`DocumentCodec`/`Exporter`） | 开发文档 §32 |
| N3 | 错误码 | **全书统一编号** MT-1xxx…5xxx，只增不改 | 开发文档 §28 |
| N4 | 扩展点 | **强制唯一接入点**（加格式只改 registry 一行） | 开发文档 §27 |
| N5 | 性能上限 | **写死，超了算 bug**，不得改阈值了事 | 开发文档 §29 |
| N6 | 废弃策略 | **格式读当前-2，接口留 2 个 minor** | 开发文档 §30 |
| I3 | 下一步范围 | **全做**：`.mta` 正文解析 / 中文排版细节 / 双版式 / shaping | 见"七、执行顺序" |

## 五、本轮补齐清单（A 类杂事）

| 项 | 文件 | 状态 |
|---|---|---|
| 许可证 | `LICENSE`（Apache-2.0 全文，202 行）、`NOTICE` | ✅ |
| SPDX 头 | 14 个 `.rs` 文件（core 用 Apache-2.0，cli 用 `LicenseRef-Proprietary`） | ✅ |
| 贡献指南 | `CONTRIBUTING.md`（含 DCO 1.1 说明与可贡献范围） | ✅ |
| 安全策略 | `SECURITY.md`（威胁模型 + 报告渠道占位 `SECURITY_CONTACT_EMAIL`） | ✅ |
| 变更日志 | `CHANGELOG.md`（Keep a Changelog 格式，含 Unreleased） | ✅ |
| 周报 | `docs/weekly/2026-W50.md`（T0 首份，含 4 问） | ✅ |
| 镜像机制 | `tools/mirror-core.sh` + `.github/workflows/mirror-core.yml` | ✅ |
| 基准环境 | `docker/bench/Dockerfile` + `docs/dev/bench-machine.md` | ✅ |
| 字体清单 | `assets/fonts/FONTS.md`（宋/黑已入库并填 sha256，走 Git LFS） | ✅ 2/3（霞鹜文楷待补） |
| 覆盖率基线 | — | ⏳ 待跑（`cargo llvm-cov` 未安装） |
| `templates/` `rules/` `fuzz/` `bench/corpus/` | — | ⏳ 随 M1 落地 |

## 六、开工前三天的动作（可直接执行）

1. **D1**：下载三套字体 → `assets/fonts/`，填 sha256，跑 `shasum -c SHA256SUMS`
2. **D1**：`cargo add skrifa --package matia-core`（**第一个第三方依赖**，同时演练 `cargo deny` 与许可审查）
3. **D2**：按 `docs/spike/pre-spike-plan.md` 的第 2 天任务，读出"永"的 advance 与 fonttools 对拍

> 三天后如果 S1 过不了，**立刻停下来重估架构**，不要硬推。


## 七、执行顺序（"全做"的依赖排序）

四个方向不能并行——后面三个都会踩前面那个的接口。

| 阶段 | 做什么 | 为什么必须在这个位置 |
|---|---|---|
| **W1** | `.mta` 正文解析（content.json 的 `text` 字段进布局） | 现在 `typeset` 只吃纯文本；不解析正文，后面所有验证都在假数据上 |
| **W2** | 中文排版细节：标点挤压、首行缩进、两端对齐 | 全在 `line`/`layout` 层，用现有真实度量；做完 PDF 才"像书" |
| **W3** | 双版式输出：讲义（A4/10.5pt）vs 演示（16:9/24pt，每屏一块） | 只需换 `PageSetup` + 分块策略，是"一份文件两种交付"最快的一次证明 |
| **W4** | shaping（GSUB/GPOS）：连字、字距、中文标点特性 | 最后做，因为它需要前三步提供的验证手段（G6 对比、双版式并排） |
| 之后 | PDF 字体子集嵌入（I2）、动效时间轴编辑器（M3） | 子集化能独立做，不阻塞上面任何一步 |

---

## 2026-12-12 三项决定（老板拍板）

| 编号 | 决定 | 内容 | 影响 |
|---|---|---|---|
| **D-01** | **C · 一人一摊并行** | GUI（桌面壳 v0）与引擎补强**同时开两条线**，各由不同人负责 | 需要 ≥2 个工程师；协同基础设施已验证支持 5 并行；GUI 走 T-024（15 人日），引擎走 T-003 字体子集 |
| **D-02** | **降** | PDF 继续压体积：CFF 子集 + Identity-H，目标 60 KB/页 | 需 ADR（改 PDF 内部结构）；T-003，20 人日 |
| **D-03** | **加人** | 用加人补 13.4 个月缺口 | 推算：加人后 26.3 → 18–20 个月，**仍超 24 个月资金线 4 个月**；需在 2027-Q2 前追加预算或砍范围 |

**记录（不加糖）**：D-03 的推算结论是"加人不能完全补上缺口"。若资金线是硬约束，
到第 20 个月仍需一次范围裁决。这一点写在这里，免得届时归因于执行不力。

---

## 2026-12-12 晚 追加决定

| 编号 | 决定 | 内容 |
|---|---|---|
| **D-04** | **中文默认开 kern/liga** | T-25 按「开」实现。后果：中英混排的几何会变（`A-V` 压掉 1386 milli），所有视觉基线要重 bless。**这是排版软件该有的选择**——关掉等于只用 HarfBuzz 一半能力 |
| **D-05** | **软件宗旨：易用性与专业性兼顾** | 两条都不是让步项。易用性 = 零配置能出稿；专业性 = 做得出的东西经得起印刷厂验收。冲突时**默认走易用**，但必须留一个显式的「专业模式」入口 |
| **D-06** | **插件扩展是必要的，且必须解决华为系无法用 Python/C# 库的问题** | 不许用「鸿蒙不支持所以只做桌面」打发。技术方案见 `docs/dev/plugin-harmony-plan.md` |
