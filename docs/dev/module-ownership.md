# 模块所有权与并发边界（module-ownership）

> **这份文件解决什么**：多个 worker 同时改同一个仓库时，怎么划分边界才不互相破坏。
> 它不是架构建议，是**按现有代码划线**——所有结论都对应到具体文件路径与实测数字。
>
> 数据基线：`crates/` 下 **38 个 `.rs`**、8428 行（`wc -l`，2026-12-12 快照）、
> workspace 5 个 crate、`cargo test --list` **133 个测试**、`docs/verify/` **12 个清单文件 / 120 条锁条目**、
> 规范集 **85 条规则**。
>
> **硬约束**：不重构架构。本文件只回答"谁能改哪个文件、什么时候必须排队"。

---

## 0. 三十秒版（worker 开工前必读）

| # | 规则 | 违反后果 |
|---|---|---|
| **C1** | 改**单写者文件**（§3.2，14 个）前先在派工单上占租约；同时只允许一个 worker 持有 | 两人同时改 → 语义冲突（编译器不报，测试也不报） |
| **C2** | **只读共享文件**（§3.3，11 个 `.rs`）只准读，不准顺手改一行 | 你"顺手"加的一个字段会打红别人的整个批次 |
| **C3** | 门禁（`check-code-rules.py` / `check-dead-code.py` / `check-verify-*`）是**全仓**的：你的半成品会让**所有人**变红 | 见 §3.7 的实测案例 |
| **C4** | 每个 worker 用自己的 `CARGO_TARGET_DIR` | 否则两个 `cargo test` 互相 `Blocking waiting for file lock`（§3.6） |
| **C5** | 契约面（`tests/contracts.rs` 覆盖的 4 项 / `docs/verify/` / `tools/verify-manifest.lock`）改动走 §3.5 流程 | 门禁自洽地变绿，验证项凭空消失 |

---

## 1. 模块依赖图

### 1.1 crate 层：声明依赖 vs 真实 `use`

`Cargo.toml` 声明的边**不等于**代码里真实存在的边。下面第一列是声明，第二列是实测
（`grep -rn 'matia_core\|matia_presenter'`）。

```
  ┌────────────── DECLARED (Cargo.toml) ──────────────┐   ┌──── ACTUAL in source ────┐
  │                                                    │   │                          │
  │  matia-cli ──► matia-core                          │   │  ✔ 真实使用               │
  │      │                                             │   │    main.rs: 10 处          │
  │      ├──────► matia-presenter  ──── IN-1 ──────────┼───┼─► ✘ 零 use（见下）        │
  │      └──────► skrifa 0.50                          │   │  ✔ main.rs:408, 527       │
  │                                                    │   │                          │
  │  matia-ffi ──► matia-core      ──── IN-2 ──────────┼───┼─► ✘ 零 use               │
  │      └──────► matia-presenter  ──── IN-2 ──────────┼───┼─► ✘ 零 use               │
  │                                                    │   │                          │
  │  matia-presenter ──► matia-core                    │   │  ✔ undo.rs: matia_core::doc::Tree │
  │                                                    │   │                          │
  │  matia-i18n  ──► (无依赖)                          │   │  ✔ 零依赖（叶子）         │
  │                                                    │   │                          │
  │  matia-core  ──► skrifa 0.50                       │   │  ✔ layout/outline/pdf 等  │
  │      ✘ 不依赖任何 UI crate（ADR-0006 仍成立）        │   │                          │
  └────────────────────────────────────────────────────┘   └──────────────────────────┘

  ★2026-12-12 转向新增（**全部待建，今天没有这条边**）：
  matia-plugin ──► matia-core {doc, facade, error}
       └────────► matia-presenter {undo, commands, plugin_api}
  matia-core/src/shape ──► harfbuzz_rs（或 harfrust）, geom, font
  matia-presenter ✘ 不许 ──► matia-plugin   ← 环检测点：presenter 一旦依赖 plugin，
                                              cli/ffi 全被迫背 Python 运行时
```

**IN-1 / IN-2（真实缺陷，不是笔误）**：

- `crates/matia-cli/Cargo.toml` 声明了 `matia-presenter`，但 `crates/matia-cli/src/` 与
  `crates/matia-cli/tests/` 里 `grep matia_presenter` = **0 命中**。
- `crates/matia-ffi/Cargo.toml` 声明了 `matia-core` 与 `matia-presenter`，但
  `crates/matia-ffi/src/lib.rs` 里两者各 **0 命中**（整个 C ABI 当前是空壳：
  `matia_layout` 直接 `Status::Ok`，`matia_open` 忽略入参）。

**对并发的意义**：这两条边**目前不产生类型级耦合**，但**产生重建耦合**——改 `presenter`
会让 `matia-cli` 与 `matia-ffi` 重新编译。所以派工时不要把"改 presenter"和"改 cli"当成完全独立的两件事，
`cargo build` 的墙钟会叠加（§3.6）。

### 1.2 `matia-core` 内部：真实 `use crate::` 分层

按依赖深度分层。**箭头方向 = 编译依赖方向 = 谁改了会影响谁**。

```
 L0  零 crate:: 依赖（叶子）
 ┌──────────────────────────────────────────────────────────────────────┐
 │  geom.rs          error.rs          budget.rs                        │
 └──────────────────────────────────────────────────────────────────────┘
        ▲ 被 19 个文件引用        ▲ 被 6 个           ▲ 被 2 个
        │  （全仓第一扇入）        │                   │
        │                        │                   │
 L1    只依赖 L0                                                          │
 ┌──────────────────────────────────────────────────────────────────────┤
 │  line/kp.rs ──► geom                                                 │
 │  line/mod.rs ─► geom   (pub mod kp)                                  │
 │  page/mod.rs ─► geom                                                 │
 │  outline.rs ──► geom                                                 │
 │  doc/mod.rs ──► error                                                │
 │  render/mod.rs ─► geom                                               │
 │  render/pdf_text.rs ─► geom                                          │
 │  verify/mod.rs ─► geom                                               │
 └──────────────────────────────────────────────────────────────────────┘
        │
 L2  ┌──┴───────────────────────────────────────────────────────────────┐
     │  font/mod.rs ──► geom, line::is_han     ◄── 唯一出口 is_han       │
     └──────────────────────────────────────────────────────────────────┘
        │
 L2.5┌──┴───────────────────────────────────────────────────────────────┐
  ★  │  shape/mod.rs ──► geom, font, harfbuzz_rs   ◄── 唯一碰 harfbuzz  │
 待建│  shape/cache.rs ──► geom, shape                                   │
     │  shape/features.rs ──► (无 crate:: 依赖，只出 bitset)              │
     └──────────────────────────────────────────────────────────────────┘
        │  读方向：line/mod.rs 只吃 shape::ShapedRun，**不直接 use harfbuzz**
        ▼  （这条约束让"换整形库"只影响 shape/ 一个目录）
        │
 L3  ┌──┴───────────────────────────────────────────────────────────────┐
     │  layout.rs ──► doc::Tree                                        │
     │             ──► error::{Code,MatiaError}                        │
     │             ──► geom::Length                                    │
     │             ──► line::{tokenize_items, Token}                   │
     │             ──► line::kp::{Item, break_items_converged,          │
     │                          emergency_breaks, line_start}          │
     │             ──► page::Grid            ◄── 唯一活着的 page 导出    │
     │             ──► outline::{vertical_metrics, glyph_for, advance}  │
     └──────────────────────────────────────────────────────────────────┘
        │  layout.rs 是**全仓唯一同时依赖 7 个模块**的文件
        │
 L4  ┌──┴───────────────────────────────────────────────────────────────┐
     │  render/pdf.rs  ──► geom, layout(LayoutResult,page_point),       │
     │                     outline(glyph_path,to_pdf_ops), pdf_text     │
     │  render/svg.rs  ──► layout, outline(to_svg_path,glyph_path)      │
     │  render/html.rs ──► layout, outline(to_svg_path,glyph_path)      │
     └──────────────────────────────────────────────────────────────────┘
        │
 L5  ┌──┴───────────────────────────────────────────────────────────────┐
     │  render/registry.rs ──► error, layout::LayoutResult,             │
     │                         render::{pdf,svg,html,pdf_text}          │
     │            ◄── §22/§27 声明的**唯一扩展点**                        │
     └──────────────────────────────────────────────────────────────────┘
        │
 L6  ┌──┴───────────────────────────────────────────────────────────────┐
     │  facade.rs ──► doc, error, geom, layout     ◄── 0 个生产消费者     │
     └──────────────────────────────────────────────────────────────────┘
```

**三个"孤岛"（零生产消费者，实测 grep = 0 命中）**——它们**可以完全并行**，不抢任何锁：

| 孤岛 | 证据 | 状态 |
|---|---|---|
| `font/mod.rs` | `split_runs`/`shape`/`used_chars`/`classify` 全在 `tools/dead-code-allowlist.txt` TD-04 | 未接线（M1 shaping） |
| `verify/mod.rs` | `rule_heading_style`/`rule_ref_order` 在 allowlist TD-02 | 未接线（verify 命令） |
| `facade.rs` | `LayoutEngine`/`DocumentCodec` 在 `facade.rs` 之外 0 命中 | 门面已建、无人实现 |
| `page/mod.rs` | 只有 `Grid` 被 `layout.rs:12` 使用；`paginate` 只被 `proptest_invariants.rs` 调用 | 半孤岛（Grid 活着） |

### 1.3 稳定契约 vs 内部实现

**判据**：能被另一个 crate 编译期依赖的 = 稳定契约；只在自己模块内被引用的 = 内部实现。

| 稳定契约（跨 crate / 跨域编译依赖） | 定义处 | 消费者 | 变更协议 |
|---|---|---|---|
| `Length` + 8 个 `pub fn` | `geom.rs:12` | **19 个文件**（跨 cli/core/tests） | §3.5-契约，需 ADR |
| `Code` / `MatiaError` / `Result` | `error.rs:14,77,109` | doc, layout, facade, registry, cli | §32 R4：只增不改语义 |
| `Tree` / `Node` / `SUPPORTED_FORMAT` / `is_readable` | `doc/mod.rs:10,25,33,156` | layout, facade, **presenter**, **cli** | §3.5-契约，版本门 |
| `PageSetup` / `LayoutResult` / `Page` / `Block` / `Line` / `GlyphBox` / `BlockId` / `BlockKind` | `layout.rs:18,230,221,166,146,129,162,120` | facade, 3 渲染器, registry, cli, 5 测试文件 | §32 R3：字段只增不删 |
| `page_point()` | `layout.rs:214` | pdf, svg, html, facade, 4 测试 | **坐标契约**，禁绕过 |
| `Token` / `tokenize_items` / `Token.gid` 回填约定 | `line/mod.rs:100,123` | layout（唯一） | 内部但强约定（3 条） |
| `Item` / `Break` / `INF_PENALTY` / `LINE_WIDTH_TOL_PER_MILLE` | `line/kp.rs:16,53,43,182` | line/mod, layout, `tests/contracts.rs` | **契约测试覆盖** |
| `Exporter` / `Registry` / `Capabilities` / `ExporterId` | `registry.rs:165,229,80,16` | cli（唯一外部消费者） | §32 R2：方法只增不改 |
| `Grid` | `page/mod.rs:61` | layout（唯一） | 内部实现（但 TD-01 计划收回） |
| `FrameView` / `Status` / `MATIA_ABI_VERSION` | `ffi/lib.rs:15,40,35` | 仓外壳层（ArkTS/C） | **跨语言 ABI**，`#[repr(C)]` |
| `Patch` / `UndoStack` / `apply_txn` / `PatchSource` | `presenter/undo.rs` | 仓外 UI（TD-05/TD-06） | 内部实现（当前被并发改造） |
| `t()` / `Lang` / `ENTRIES` | `i18n/lib.rs:92,7,32` | 仓外 UI | 键集合只增 |

**内部实现（不构成跨域契约，可自由并行）**：
`render/pdf.rs::layout_to_pdf`、`render/svg.rs::all_pages_to_svg`、`render/html.rs::to_single_html`
（§26 明文禁止 CLI 直接调它们，CLI 只能走 `Registry`）、`pdf_text.rs::TextLayer`、
`outline.rs::to_svg_path`/`to_pdf_ops`（`pub(crate)`）、`layout.rs::place_line`（私有）、
`line/mod.rs::tokenize`（私有，已被 `tokenize_items` 取代）、`cli/zipread.rs`、`cli/pdfwrite.rs`、
`font/mod.rs` 全部、`verify/mod.rs` 全部。

---

## 2. 文件所有权表

### 2.1 任务域（Domain）定义

| 代号 | 任务域 | 覆盖文件 | 核心技术面 |
|---|---|---|---|
| **D-A** | API / 契约底座 | `lib.rs`, `geom.rs`, `error.rs`, `budget.rs`, `facade.rs`, `verify/mod.rs` | 类型、错误码、门面、预算阈值 |
| **D-L** | 断行（KP + 禁则） | `line/mod.rs`, `line/kp.rs` | tokenizer、Knuth-Plass、行宽收敛 |
| **D-P** | 布局 / 分页 / 网格 | `layout.rs`, `page/mod.rs` | 行定位、两端对齐、基线网格、双版式 |
| **D-F** | 字体 / 轮廓 | `outline.rs`, `font/mod.rs` | hhea 度量、字形路径、量化 |
| **D-R** | 导出 | `render/*.rs`（6 个） | PDF/SVG/HTML + 注册表 |
| **D-D** | 文档模型 / 版本 | `doc/mod.rs` | 规范化序列化、format_version、迁移 |
| **D-S** | 功能层（presenter） | `presenter/*.rs`（3 个） | 命令表、撤销栈、patch 事务 |
| **D-X** | 平台边界 | `ffi/lib.rs`, `cli/src/main.rs`, `cli/src/zipread.rs`, `cli/src/pdfwrite.rs` | C ABI、CLI 子命令、集成 |
| **D-I** | 文案 | `i18n/lib.rs` | 五语言键表 |
| **D-T** | 测试 / 示例 / 门禁资产 | `tests/*.rs`（8 个）, `examples/*.rs`（3 个） | 契约、proptest、e2e、G6 |
| **D-H** ★ | **shaping 适配（HarfBuzz）** | `shape/*.rs`（3 个，**待建**） | 26.6↔1/1000pt 整数换算、`ShapedRun`、缓存键、features bitset | 
| **D-G** ★ | **插件引擎** | `matia-plugin/*.rs`（4 个，**待建**）+ `presenter/plugin_api.rs`、`plugin_cmds.rs`（**待建**） | `plugin.toml` 清单、权限检查、CPython 嵌入、隔离/超时、宿主文档 API |

> ★ = 2026-12-12 转向（ADR-0018 / ADR-0019）新增。**这两个域今天没有任何文件**，
> 列出来的目的是"开工前先占域"，避免插件与 shaping 两摊活落到同一个 worker（它们抢 `line/mod.rs` 与 `presenter/`）。

### 2.2 逐文件所有权表（47 个 `.rs`：38 个已有 + 9 个 ★待建）

图例：
- **写模式**：`W-EX` = 单写者（需全局写租约，同时只一个 worker）；`W-DM` = 域内独占（只需域内不撞车）；`RO` = 只读共享（任何域可读，**只有 owner 在协议下可写**）
- **冲突**：与之**同时**被改会出事的文件/域
- **裁决**：真撞上了按哪条规则切

| # | 文件 | 域 | 写模式 | 读者数 | 谁能改 | 与谁冲突 | 冲突时的裁决规则 |
|---|---|---|---|---|---|---|---|
| 1 | `crates/matia-core/src/lib.rs` | D-A | **W-EX** | 0（root） | D-A | 任何要加 `pub mod` 的域 | **R-3 追加不重排**：只在末尾加一行 `pub mod`；同一批次内只允许一个 worker 改，其他人把 `pub mod` 行交给租约持有者代加 |
| 2 | `crates/matia-core/src/geom.rs` | D-A | **W-EX / RO** | **19** | D-A + ADR | 全部 9 个域 | **R-1 上游优先**：D-A 单独裁决，下游只能提需求。改表示法 = 破坏性变更，走 §30 三步 |
| 3 | `crates/matia-core/src/error.rs` | D-A | **W-EX / RO** | 6 | D-A | D-D, D-P, D-R, D-X | **R-5 只增不改**：新增 `Code` 只能往后追加编号；`detail` 不得含用户正文；改语义需 ADR |
| 4 | `crates/matia-core/src/budget.rs` | D-A | **W-EX / RO** | 2 | D-A + PRD §23.1 | D-X（cli 读阈值）, D-T | **R-5 阈值不改**：改阈值 = 改产品承诺 → PRD §23.1 + ADR，否则按 bug 处理（§29） |
| 5 | `crates/matia-core/src/facade.rs` | D-A | W-DM | 0 | D-A | 无（孤岛） | 与 `layout.rs`/`doc/mod.rs` 的公开面同步推进；trait 只增方法且**必须给默认实现**（§32 R2） |
| 6 | `crates/matia-core/src/verify/mod.rs` | D-A | W-DM | 0 | D-A | 无（孤岛） | 自由并行；新增规则同时加 allowlist 行 + TD 编号 |
| 7 | `crates/matia-core/src/line/mod.rs` | D-L | **W-EX / RO** | 4（layout, font, cli, tests） | D-L | D-P（`layout` 消费 `Token`/`tokenize_items`）、D-F（`is_han`） | **R-2 先绿后改**：`Token` 三约定（Box↔token 一对一 / 空白不是 token / 禁则在 token 层）任一变动，先让 `test_line_tokenize_items_boxes_match_tokens_and_kinsoku` 绿 |
| 8 | `crates/matia-core/src/line/kp.rs` | D-L | **W-EX / RO** | 3（line/mod, layout, `tests/contracts.rs`） | D-L | 同 #7；与 #7 **必须同一 worker** | **必须串行**（见 §7-S1）：`Item` 定义在 kp、生产在 mod、消费在 layout + 契约测试，拆给两个 worker 必然一个编不过 |
| 9 | `crates/matia-core/src/layout.rs` | D-P | **W-EX / RO** | 13（6 生产 + 7 测试/示例） | D-P | **所有域** | **R-1 上游优先**：本文件是全仓唯一同时依赖 7 个模块的枢纽。任何"加字段/改语义"先在派工单声明，D-P 持租约串行落地，其他域排队 |
| 10 | `crates/matia-core/src/page/mod.rs` | D-P | W-DM | 1（layout::Grid） | D-P | D-P 自身、`proptest_invariants.rs` | 半孤岛：`Grid` 的 5 个方法全部活着（`new`/`snap_up`/`is_on_grid` 被 `layout.rs:363,452,469,472` 用）→ 改动与 #9 串行；另 5 个自由函数（`para_split_allowed`/`table_split_allowed`/`paginate`/`float_area_ok`/`balance_columns`）是 TD-01 死代码，改动不影响任何生产代码（只被 `proptest_invariants.rs` 调用） |
| 11 | `crates/matia-core/src/outline.rs` | D-F | **W-EX / RO** | 5（layout + 3 渲染器） | D-F | D-P, D-R, 6 条度量断言 | **R-2 先绿后改**：`vertical_metrics` 变动先过 `test_outline_vertical_metrics_follow_hhea`；**字体文件不许换**（见 §3.8） |
| 12 | `crates/matia-core/src/font/mod.rs` | D-F | W-DM | 0（孤岛） | D-F | 仅 `line::is_han` 的读 | 自由并行；`shape`/`split_runs` 接线时同步删 allowlist 行 |
| 13 | `crates/matia-core/src/doc/mod.rs` | D-D | **W-EX / RO** | **4 个文件 / 3 个 crate**（layout, facade, presenter, cli） | D-D + 版本门 | D-P, D-S, D-X, D-T | **R-2 先绿后改**：改字段/版本 → `test_contract_format_version_range` + `test_doc_migration_supported_range` 先绿；跨 crate，必须串行 |
| 14 | `crates/matia-core/src/render/mod.rs` | D-R | **W-EX** | 1（registry） | D-R | 任何要加渲染器子模块的 worker | **R-4 单点接入**：新格式只加 `pub mod <fmt>;` 一行，由 D-R 租约持有者统一代加，避免并行 worker 抢同一行 |
| 15 | `crates/matia-core/src/render/registry.rs` | D-R | **W-EX / RO** | 2（render, cli） | D-R | 每个新 Exporter / D-X | **R-4 单点接入**：`Registry::with_builtin()` 每个新格式加 1 行 → 所有新格式 worker 天然在此排队。trait 新方法必须带默认实现 |
| 16 | `crates/matia-core/src/render/pdf.rs` | D-R | W-DM | 1（registry） | D-R（PDF worker） | `pdf_text.rs`（强耦合）、D-F（`glyph_path`） | 与 #17 视为**一个单元**（见 §7-S2）；与 #18/#19 可并行 |
| 17 | `crates/matia-core/src/render/pdf_text.rs` | D-R | W-DM | 1（pdf.rs） | D-R（PDF worker） | `pdf.rs` | **必须串行**（§7-S2）：`TextLayer` 只有 `pdf.rs` 一个消费者，两边同时改 = 接口漂移 |
| 18 | `crates/matia-core/src/render/svg.rs` | D-R | W-DM | 1（registry） | D-R（SVG worker） | 只读 #9/#11 | 与 #19 完全可并行（互不引用） |
| 19 | `crates/matia-core/src/render/html.rs` | D-R | W-DM | 1（registry） | D-R（HTML worker） | 只读 #9/#11 | 与 #18 完全可并行 |
| 20 | `crates/matia-presenter/src/lib.rs` | D-S | W-DM | 0 | D-S | 加模块时 | 11 行，只在末尾加 `pub mod`；**G2b R5 要求 `#![deny(unsafe_code)]` 常驻**，删了全仓红 |
| 21 | `crates/matia-presenter/src/undo.rs` | D-S | W-DM | 1（仓外 UI） | D-S | `doc/mod.rs`（读 `Tree`） | **当前正被并发改造**（TD-09）。改造期间任何其他 worker 不得碰；新 `pub fn` 必须同批接上调用者或加 allowlist（否则 G2d 红，见 §3.7） |
| 22 | `crates/matia-presenter/src/commands.rs` | D-S | W-DM | 1（仓外 UI） | D-S | 无 | 命令总数 230 与 `GROUPS` 之和被测试钉死；加命令必须同改 `GROUPS` + `COMMAND_COUNT` + i18n 键 |
| 23 | `crates/matia-ffi/src/lib.rs` | D-X | **W-EX** | 仓外（ArkTS/C） | D-X | 仓外所有壳层 | **跨语言 ABI**：`FrameView` 是 `#[repr(C)]`，字段布局固定；`MATIA_ABI_VERSION` 递增才算允许改布局。改 ABI 必须独立成批，不与其他改动混 |
| 24 | `crates/matia-cli/src/main.rs` | D-X | **W-EX** | 0（bin，集成汇点） | D-X | **所有域**（任何新功能的验收入口都在这） | **R-6 汇点串行**：`main.rs` 是唯一集成点，同一批次内只能一个 worker 改；其他人提"接线需求单"，由 D-X 统一切 |
| 25 | `crates/matia-cli/src/zipread.rs` | D-X | W-DM | 1（main） | D-X | 无 | 与 #26 可并行；只被 main 的 `build`/`dump-doc` 用 |
| 26 | `crates/matia-cli/src/pdfwrite.rs` | D-X | W-DM | 1（main） | D-X | 无 | 与 #25 可并行；骨架版单页 PDF，M1 会被 `render/pdf.rs` 取代 |
| 27 | `crates/matia-i18n/src/lib.rs` | D-I | W-DM | 仓外 UI | D-I | D-S（命令 `title_key`） | 五语言必须齐备（STD-P13）；加语言 = 只改本 crate（§27 唯一接入点） |
| 28 | `crates/matia-core/tests/contracts.rs` | D-T | **W-EX / RO** | 全体（规则本身） | D-A（契约测试 owner） | 所有域 | **§3.5 契约协议**：先绿后改；4 个测试名在 manifest 里锁定，删条需 ADR |
| 29 | `crates/matia-core/tests/proptest_invariants.rs` | D-T | W-DM | 0 | D-T | `page/mod.rs`, `line/mod.rs`, `geom.rs`, `layout.rs` | 读的四项变动 → 与对应域串行；`page::paginate` 是它唯一消费者（别当死代码删） |
| 30 | `crates/matia-core/tests/dual_layout_content.rs` | D-T | W-DM | 0 | D-T | `layout.rs`（读 Block/PageSetup） | 双版式契约：`layout_slides`/`layout_blocks` 任一改动 → 先绿本条 |
| 31 | `crates/matia-core/tests/gate_g6_typeset.rs` | D-T | W-DM | 0 | D-T（G6 owner） | `tests/e2e_typeset.rs`（同名断言重复） | G6 门资产：改它等价于改门禁，PR 里要说明负控制 |
| 32 | `crates/matia-core/tests/robustness.rs` | D-T | W-DM | 0 | D-T | `doc/mod.rs` | 版本门边界（STD-D04）钉在此处，`format_version` 升级时同步 |
| 33 | `crates/matia-cli/tests/e2e_content.rs` | D-T | W-DM | 0 | D-T | `layout.rs`（读 Block.kind）、`e2e_typeset.rs` | 与 #34 共享 e2e 断言面；两者同时改易产生重复断言（G4b 断言强度门会抓） |
| 34 | `crates/matia-cli/tests/e2e_typeset.rs` | D-T | W-DM | 0 | D-T | `registry.rs`, `main.rs` | 三形态同源（STD-T03）；`Exporter` 变动 → 先绿 `test_e2e_three_outputs_share_one_layout` |
| 35 | `crates/matia-cli/tests/pdf_robustness.rs` | D-T | W-DM | 0 | D-T | `render/pdf.rs` | 35 行，与 PDF worker 串行 |
| 36 | `crates/matia-core/examples/layout_dump.rs` | D-T | W-DM | 0 | D-T | `layout.rs` | **唯一读 `Block.top` 的地方**（见 §6 陷阱 3） |
| 37 | `crates/matia-core/examples/font_probe.rs` | D-T | W-DM | 0 | D-T | `assets/fonts/*` | 与 #38 可并行 |
| 38 | `crates/matia-core/examples/cff_probe.rs` | D-T | W-DM | 0 | D-T | `assets/fonts/*` | 与 #37 可并行 |
| **39★** | `crates/matia-core/src/shape/mod.rs`（待建） | D-H | **W-EX** | 0（今天） | D-H | `line/mod.rs`、`layout/build.rs`、`lib.rs` | **换算函数唯一实现地**（STD-A16）。建目录那一刻必须同时把 `shape/` 加进 G2b R1 的扫描目录表（T-21），否则定点铁律有洞 |
| **40★** | `crates/matia-core/src/shape/cache.rs`（待建） | D-H | W-DM | 1（shape/mod） | D-H | 无 | 缓存键必须**确定性**（无指针/时间/迭代序，STD-T02）；与增量重排（T-09）串行 |
| **41★** | `crates/matia-core/src/shape/features.rs`（待建） | D-H | W-DM | 2（shape/mod, layout） | D-H | 无 | `FeatureBits` 用 u64 位图，**不用 `Vec<String>`**（Hash 顺序不稳会破 STD-T02） |
| **42★** | `crates/matia-plugin/src/lib.rs`（待建） | D-G | **W-EX** | 0 | D-G | 无 | 依赖方向单向：`plugin → {core, presenter}`；**presenter/core 不许反向依赖**（环检测点） |
| **43★** | `crates/matia-plugin/src/manifest.rs`（待建） | D-G | W-DM | 1 | D-G | 无 | `plugin.toml` 解析：缺 `api_version` 必须报 MT-7001，不许默认成 1 |
| **44★** | `crates/matia-plugin/src/perm.rs`（待建） | D-G | W-DM | 1 | D-G | 无 | 权限检查是**唯一**的授权点；未授权 `net` 调 `requests` 必须 MT-7003（ADR-0019 验收第 3 条） |
| **45★** | `crates/matia-plugin/src/py.rs`（待建） | D-G | W-DM | 1 | D-G | 无 | CPython 嵌入 + 超时/崩溃处理；**隔离模型（线程 vs 进程）未定**（`product-boundary` S-15）→ 这条不定，行数估不出来 |
| **46★** | `crates/matia-presenter/src/plugin_api.rs`（待建） | D-S | W-DM | 1（仓外插件运行时） | D-S | `doc/mod.rs`（读 Tree 做快照） | 唯一允许插件碰文档的端口；**`pub` 签名里不得出现 `Tree`/`Node`/`*mut`**（STD-A17 / B-1） |
| **47★** | `crates/matia-presenter/src/plugin_cmds.rs`（待建） | D-S | W-DM | 1 | D-S | `commands.rs`（**必须同一 worker**） | 插件命令进 `dynamic` 表，**不进** `COMMAND_COUNT`；与 T-06（命令表真实 id）同文件域 → 必须排队 |

**统计**：`W-EX` = **14**（#1,2,3,4,7,8,9,11,13,14,15,23,24,28）；
其中同时是 `RO`（只读共享，外域可读不可写）的 = **11**（#2,3,4,7,8,9,11,13,15,28 + #23 按 ABI 契约计）；
`W-EX \ RO` = 3（#1 `lib.rs`、#14 `render/mod.rs`、#24 `cli/main.rs`——**写冲突但没人读**的汇点）；
`W-DM` = **24**（#5,6,10,12,16,17,18,19,20,21,22,25,26,27,29…38）。

**★待建的 9 个文件（#39–#47）的写模式**：`W-EX` = **2**（#39 `shape/mod.rs`、#42 `matia-plugin/src/lib.rs`）；
`W-DM` = **7**（#40,41,43,44,45,46,47）。**它们今天不存在，占租约没有意义**——
租约在 T-21 / T-30 开工那一刻才生效；在那之前写"我占了 `shape/`"是空占。

### 2.3 公开 API 文件：必须逐个列出

凡有 `pub struct/enum/trait` 的文件就是 API 文件。实测 **52 个公开类型**分布在 **13 个文件**：

| 文件 | 公开类型 | 数量 | 是否 §26 契约表内 |
|---|---|---|---|
| `layout.rs` | `PageSetup`(non_exhaustive), `BlockKind`, `GlyphBox`, `Line`, `BlockId`, `Block`, `Page`, `LayoutResult` | 8 | ✔ 全部 |
| `render/registry.rs` | `ExporterId`(ne), `Capability`(ne), `Capabilities`, `ExportOpts`(ne), `Exporter`, `PdfExporter`, `SvgExporter`, `HtmlExporter`, `Registry` | 9 | ✔（3 个 Exporter 结构体是内部实现，但 pub） |
| `line/kp.rs` | `Item`, `Break`, `LineMetrics` | 3 | ✔ `Item`/`Break` |
| `line/mod.rs` | `LineSpan`, `Token` | 2 | ✔ `Token` |
| `doc/mod.rs` | `Node`, `Tree` | 2 | ✔ |
| `geom.rs` | `Length`(tuple pub i32) | 1 | ✔ |
| `error.rs` | `Code`, `MatiaError` | 2 | ✔ |
| `outline.rs` | `Point`, `PathCmd`, `PathPen` | 3 | ✔ `glyph_path` 相关 |
| `page/mod.rs` | `Grid` | 1 | ✘（TD-01 计划收回） |
| `font/mod.rs` | `Script`, `Run`, `MissingFont`, `Glyph` | 4 | ✔ |
| `verify/mod.rs` | `Severity`, `Violation` | 2 | ✘（TD-02） |
| `render/pdf_text.rs` | `TextGlyph`, `TextLayer` | 2 | ✘（内部实现被 pub 了） |
| `render/mod.rs` | `PdfPlan` | 1 | ✘（TD-03 待删） |
| `render/html.rs` | `Timeline` | 1 | ✘（内部参数） |
| `budget.rs` | `BudgetVerdict`, `Budget` | 2 | ✔ |
| `facade.rs` | `LayoutEngine`, `DocumentCodec` | 2 trait | ✔（§32 门面） |
| `ffi/lib.rs` | `FrameView`, `Status`, `MatiaHandle` | 3 | ✔ |
| `presenter/undo.rs` | `PatchSource`, `NodeEdit`, `Patch`, `Direction`, `UndoStack` | 5 | ✔ |
| `presenter/commands.rs` | `Command` | 1 | ✔ |
| `i18n/lib.rs` | `Lang`, `Entry` | 2 | ✔ |

**结论**：`page/mod.rs`、`verify/mod.rs`、`render/pdf_text.rs`、`render/mod.rs`、`render/html.rs`
这 5 个文件的公开类型**不在 §26 契约表内** → 按 §32 R1 终应降 `pub(crate)`，
但在那之前它们**不是契约**，改动不需走契约流程（可以自由并行）。

### 2.4 非 `.rs` 契约资产（README 未覆盖但必须管住）

| 资产 | 写模式 | 谁能改 | 协议 |
|---|---|---|---|
| `docs/verify/*.verify.md`（12 个文件，120 条条目） | **RO** | 各域 owner 只改自己那一个文件 | 加条目 → 必须同时加测试 → `tools/check-verify-manifest.sh --bless`（§3.5） |
| `tools/verify-manifest.lock`（120 行） | **W-EX** | 无人直改 | **只能由 `--bless` 生成**。它是"条目只增不删"的唯一执行者 |
| `docs/tech-debt.md` | **W-EX** | D-A | 自动生成物，编号只增不删（STD-D10）；**当前正被并发改动** |
| `tools/dead-code-allowlist.txt` | **W-EX** | D-A | 每加一行必须对应 `docs/tech-debt.md` 的 TD 编号 + 里程碑 |
| `tools/check-code-rules.py` | **W-EX** | D-A + 负控制 | 改门禁脚本 → PR 必须配一条"故意造违规证明它变红" |
| `assets/fonts/*.otf`（2 个，LFS，40MB） | **RO** | **没人** | 见 §3.8：换字体 = 6 条断言失效 |
| `assets/fonts/SHA256SUMS` | **RO** | D-F | 字体指纹；换字体必须同改 |
| `docs/sample/lesson.txt` | **RO** | D-T | `layout.rs:934` 断言"样张应排出 10 行" |
| `baselines/` | **RO** | **只有人**（`tools/bless-baseline.sh`） | 当前为空目录，G7 `SKIP`；CI 不允许调用 bless |
| `docs/dev/coordinate-contract.md` | **RO** | D-A | 坐标契约唯一权威，改它=改 G2b R6 |
| `Matia-产品开发文档-v1.1.md` §22/§23/§26/§31/§32 | **RO** | 架构 owner | 契约表变更的唯一事实源 |
| `docs/dev/standards/*.md`（6 个族文件 + 索引，85 条规则） | **RO** | 规范 owner | 改动经 `check-standards.py --bless`，索引表不得手改 |

---

## 3. 并发安全规则

### 3.1 三种写模式的定义

```
 W-EX  单写者（14 个 .rs + 6 个非 .rs）
   ├─ 同一时刻全局只有一个 worker 持有写租约
   ├─ 租约粒度 = 文件（不是目录）
   └─ 释放条件：cargo test --workspace 绿 + 门禁绿

 RO    只读共享（11 个 .rs + 18 个非 .rs）
   ├─ 所有 worker 可读、可 grep、可据此写代码
   └─ 修改权只在 owner，且必须走 §3.5 协议 —— "顺手改一行"是违规

 W-DM  域内独占（24 个 .rs）
   ├─ 只有本域 worker 写，无需全局租约
   └─ 与其他域完全并行（孤岛/单消费者文件）
```

**关键事实**：`RO ⊂ W-EX`（11 个只读共享文件全部同时是单写者）。
这不是巧合——**被人读的文件就是不能被人抢的文件**。
反过来不成立：`lib.rs` / `render/mod.rs` / `cli/main.rs` 是单写者但没人读，
它们是**汇点**（所有并行分支最终都要在这里合流）。

### 3.2 单写者清单（14 个 `.rs`，必须占租约）

```
crates/matia-core/src/lib.rs               ← 模块声明汇点
crates/matia-core/src/geom.rs              ← 19 文件扇入
crates/matia-core/src/error.rs             ← 错误码契约
crates/matia-core/src/budget.rs            ← 产品阈值承诺
crates/matia-core/src/doc/mod.rs           ← 4 个 crate 扇入 + 版本门
crates/matia-core/src/layout.rs            ← 12 文件扇入，全仓枢纽
crates/matia-core/src/line/mod.rs          ← Token 契约
crates/matia-core/src/line/kp.rs           ← Item 契约（与上一条必须同一 worker）
crates/matia-core/src/outline.rs           ← 3 渲梁器 + 6 条度量断言
crates/matia-core/src/render/mod.rs        ← 子模块声明汇点
crates/matia-core/src/render/registry.rs   ← 唯一扩展点
crates/matia-core/tests/contracts.rs       ← 契约测试本体
crates/matia-ffi/src/lib.rs                ← 跨语言 ABI
crates/matia-cli/src/main.rs               ← 集成汇点

★ 2026-12-12 转向后将成为单写者（**待建，建目录那天才生效**）：
crates/matia-core/src/shape/mod.rs         ← 唯一换算实现地（STD-A16）
crates/matia-plugin/src/lib.rs             ← 插件 ABI 门面（对外只有一个入口）
```

**租约占用的最小实践**：

```bash
# 1) 占租约（写进 PR 描述 / 派工单，不需要额外工具）
#    "持锁: crates/matia-core/src/layout.rs  (worker w3, 目标: 两 pass 拆分)"
# 2) 开始前先让别人能编译
cargo check --workspace          # 确保基线是绿的
# 3) 提交前做一次"全仓影响自检"
grep -rn 'PageSetup' crates --include=*.rs | wc -l   # 期望 68
grep -rn 'LayoutResult' crates --include=*.rs | wc -l
# 4) 释放：全绿才算释放
cargo test --workspace --all-features && bash tools/check-code-rules.sh
```

### 3.3 只读共享清单（11 个 `.rs`，谁都可读、不许改）

```
crates/matia-core/src/geom.rs              ← 19 个文件读
crates/matia-core/src/error.rs             ← 6 个文件读
crates/matia-core/src/doc/mod.rs           ← 4 个 crate 读
crates/matia-core/src/layout.rs            ← 12 个文件读
crates/matia-core/src/line/mod.rs          ← 4 个文件读
crates/matia-core/src/line/kp.rs           ← 3 个文件读
crates/matia-core/src/outline.rs           ← 5 个文件读
crates/matia-core/src/render/registry.rs   ← 2 个文件读
crates/matia-core/src/budget.rs            ← 2 个文件读
crates/matia-ffi/src/lib.rs                ← 仓外所有壳层读（ABI）
crates/matia-core/tests/contracts.rs       ← 全体读（规则本身）
```

**"只读"的具体含义**（worker 最容易踩的三种违规）：

| 违规动作 | 为什么致命 | 正确做法 |
|---|---|---|
| 在 `layout.rs` 的 `Block` 上加一个 `pub footnote_ref: Vec<usize>` 字段 | `Block` 没有 `non_exhaustive`，**所有 struct literal 构造点**（当前仅 `layout.rs:418,462`）虽然只在同文件，但**所有读 `block.*` 的 10 个文件**语义面全变；3 个渲染器不报错、只错位 | 先在派工单声明，D-P 串行落地，本批次冻结 |
| 在 `geom.rs` 加 `pub fn from_f32(v: f32)` | 违反 §26「禁止提供 f64 构造」+ ADR-0002，且把浮点污染口开在 L0 | 提需求给 D-A，走 ADR |
| 在 `error.rs` 复用已删的错误码 | §28 规则 1「编号不复用」，`test_error_codes_are_stable_and_unique` 会红 | 往后追加新编号 |

### 3.4 联合所有权（跨文件改动怎么办）

三个真实案例，各有不同的处理方式：

#### 案例 A：改 `layout.rs` 的 `Block` 结构（标准联合所有权）

受影响的三组，**必须由同一个 worker 一次改完**：

```
组 1  生产者（1 个文件）
  crates/matia-core/src/layout.rs:418, 462     ← 仅两处 struct literal

组 2  渲染器（3 个文件，改 Block 必须同步）
  crates/matia-core/src/render/pdf.rs:27,51,90    ← block.lines
  crates/matia-core/src/render/svg.rs:28,31,96,98 ← block.id.0 / fragment / lines
  crates/matia-core/src/render/html.rs:84,86      ← block.id.0 / lines

组 3  断言（1 个示例 + 4 个集成测试 + layout.rs 内 5 个单测）
  crates/matia-core/examples/layout_dump.rs:26-30      ← b.kind / b.lines / b.top
  crates/matia-core/tests/dual_layout_content.rs:49-52 ← b.id.0
  crates/matia-core/tests/gate_g6_typeset.rs:97-99     ← b.id.0 / b.lines
  crates/matia-cli/tests/e2e_content.rs:66,164,182-201 ← b.id.0 / b.kind / b.lines
  crates/matia-cli/tests/e2e_typeset.rs:146-147,225    ← b.id.0 / b.lines
  crates/matia-core/src/layout.rs（5 个单测：test_slide_one_block_per_page,
    test_dual_layout_block_sequence_identical, test_layout_justify_fills_measure,
    test_layout_baselines_on_grid, test_layout_kinsoku_no_leading_punct）
```

**联合所有权规则**：
1. 这个改动**不可拆给多人**，因为拆开后中间态编译不过（新字段的构造点分散在测试里）；
2. 它**必须持有 `layout.rs` 的写租约，并冻结 3 个渲染器**（渲染器本批只能读）；
3. 落地顺序：先改 `layout.rs`（含 5 个单测）→ 3 个渲染器 → 4 个集成测试 → 1 个示例；
4. 验收：`cargo test --workspace` + `bash scripts/sample.sh` 出样张肉眼确认版面没坏。

#### 案例 B：`PageSetup` 是 `#[non_exhaustive]`（外部根本不能字面量构造）

实测：`#[non_exhaustive]`（`layout.rs:17`）导致**跨 crate 无法写 `PageSetup { ... }`**。
现状代码已经全部绕开：

```
外部（3 个文件，6 处）只用预设构造，0 处字面量：
  crates/matia-cli/src/main.rs:418,420,534     ← slide_16x9() / a4_default()
  crates/matia-cli/tests/e2e_typeset.rs:20,71,133,138,173,209
  crates/matia-cli/tests/e2e_content.rs:97,158,215,278
crate 内（2 个文件）允许字面量：
  crates/matia-core/tests/contracts.rs:86  ← LayoutResult{ setup, .. } 只构造 LayoutResult
  （PageSetup 字面量在 core 内也只有 layout.rs 自己）
自定义参数走"改预设字段"：
  crates/matia-cli/src/main.rs:422-424     ← setup.body_size = Length::from_milli(...)
```

**规则**：加字段 = 安全（外部不构造）；**删字段/改字段类型** = 破坏性（外部有 46 处读字段）。
见 §6 陷阱 2。

#### 案例 C：`GlyphBox` 的 6 个字段被 3 个渲染器 + 3 个测试全消费

```
字段        pdf.rs  svg.rs  html.rs  pdf_text.rs  测试
gid          ✔       ✔       ✔        (TextLayer)  gate_g6 / e2e_content
ch           ✔       -       -        ✔            e2e_content:66
x            ✔       ✔       ✔        -            gate_g6 / layout_dump
baseline     经 line.baseline（3 处）              gate_g6 / e2e_content
advance      ✔       -       -        ✔            layout.rs 单测 (g.x+g.advance)
size         ✔       ✔       ✔        -            -
```

**规则**：`GlyphBox` 是**布局与渲染之间的唯一数据合同**。
改它 = 同时改 1 个生产者（`layout.rs::place_line`）+ 3 个渲染器 + 1 个文本层 + 5 处测试。
→ **必须串行**，且 `render/{pdf,svg,html}` 三个 worker 全部冻结。

### 3.5 契约文件的修改协议

#### 3.5.1 `crates/matia-core/tests/contracts.rs`（4 个契约测试）

§24 规定：**改契约前必须先让对应测试绿**。映射表（实测）：

| 你改了什么 | 必须先绿的测试 | 测试位置 |
|---|---|---|
| `PageSetup` 任何字段/预设值 | `test_contract_page_setup_fields` | `contracts.rs:16` |
| `format_version` / 可读范围 | `test_contract_format_version_range` | `contracts.rs:43` |
| `Item` / `Break` / `INF_PENALTY` 语义 | `test_contract_break_semantics` | `contracts.rs:56` |
| `layout::page_point` 公式 | `test_contract_page_point` | `contracts.rs:83` |

**协议（三步，缺一不可）**：
1. **先跑一遍确认绿**：`cargo test -p matia-core --test contracts` → 4 passed；
2. **改契约 + 改测试同一次提交**：不允许"先改实现，测试下个 PR 补"；
3. **PR 描述里写"改了哪个不变量 + 哪个测试证明它"**（AGENTS.md 五个必答的第 1、2 条）。

#### 3.5.2 `docs/verify/`（12 个文件 / 120 条条目）

```
规则 1  条目只增不删（STD-Q04）。删条 = 需要 ADR。
规则 2  加条目必须同时加测试（STD-Q01：清单条目 = 已实现测试，零缺口）。
规则 3  加/改条目后必须 --bless：
          bash tools/check-verify-manifest.sh --bless
        （门禁脚本自己会提醒"只能新增行。删行必须在 PR 里附 ADR"）
规则 4  docs/verify/*.verify.md 按模块分文件：
          line.verify.md 27 条 | render.verify.md 22 条 | doc.verify.md 14 条
          verify.verify.md 12 条 | cli.verify.md 11 条 | page.verify.md 11 条
          geom.verify.md 8 条 | font.verify.md 5 条 | ffi.verify.md 4 条
          presenter.verify.md 4 条 | i18n.verify.md 2 条 | typeset.verify.md 1 条
        → 每个 worker 只改自己模块那一个文件，天然并行；manifest 是唯一汇点。
```

#### 3.5.3 `tools/verify-manifest.lock`（120 行）

**绝对不允许手改**。它是 `entries()` 的输出快照：

```bash
# 只有这一条命令可以写它（加条目时）
bash tools/check-verify-manifest.sh --bless

# 检查（CI 用）
bash tools/check-verify-manifest.sh
# 输出示例（有增删时）：
#   ❌ 清单条目被删除（G5 不允许，删条需 ADR）：
#       - test_xxx	docs/verify/yyy.verify.md
#   ℹ 新增条目（同步锁文件后 CI 才过）：
#       + test_zzz	docs/verify/yyy.verify.md
```

**并发风险**：两个 worker 各自 `--bless` → 后一个覆盖前一个的条目（`entries > $MANIFEST` 是全量重写）。
**规则**：`--bless` 也是单写者动作。派工单里把"谁负责本批次最后一次 bless"写死。

#### 3.5.4 `docs/tech-debt.md` + `tools/dead-code-allowlist.txt`

两者是**一对**，必须同步改：

```
allowlist 加一行  ──►  tech-debt.md 必须有对应 TD 编号（且编号只增不删）
删 allowlist 一行  ──►  tech-debt.md 划掉该行（不删号）
```

`tools/check-dead-code.py` 只读 allowlist（第 37-43 行），不校验 tech-debt 编号——
**这条同步靠人，是当前唯一的"说了但没法自动检查"的规则**。所以必须串行、必须同一次提交。

### 3.6 两个 worker 同时 `cargo test` 会不会互相影响

**实测（本机，2026-12-12）**：两个 `cargo check` 同 target 目录并行：

```
A 的 stderr：                              B 的 stderr：
  Blocking waiting for file lock on          Blocking waiting for file lock on
  package cache                     ×3       package cache                     ×2
                                             Blocking waiting for file lock on
                                             build directory                   ×1
```

**结论**：

| 项 | 会不会互相影响 | 说明 |
|---|---|---|
| `target/` 构建产物 | **不会损坏** | cargo 用 `target/debug/.cargo-lock`（实测存在，0 字节）做互斥；第二个进程**阻塞等待**，不写坏 |
| 墙钟时间 | **会叠加** | 后到的 worker 干等；并行度归零。这是"假并行" |
| **修复** | 每 worker 独立 target | `CARGO_TARGET_DIR=target/w-$ID cargo test` |
| 磁盘代价 | **1.5 GB / worker** | 实测 `target/` 已是 1.5G；4 个 worker = 6GB。**必须设置上限**，用完即删 |
| **不存在的危险** | `cargo test` 之间有文件写入冲突 | 实测 `grep -rn 'Command::new\|CARGO_BIN_EXE' crates/*/tests/` = **0 命中**：测试不嵌套调 cargo、不写文件，只读字体与 `docs/sample/lesson.txt` |

**真正会冲突的是 `cargo run` 类命令**（它们写仓内路径）：

```bash
# 冲突：两个 worker 同时跑，后者覆盖前者产物
bash scripts/sample.sh                    # → out/sample/*.pdf|html|svg
cargo b1                                  # → out/b1.pdf（.cargo/config.toml 别名）
cargo run -p matia-cli -- typeset ... --outdir out
# 修复：显式指定导出目录（sample.sh 支持 EXPORT_DIR 环境变量）
EXPORT_DIR=out/w3 bash scripts/sample.sh
```

**规则 C4（写进派工单）**：
```bash
export CARGO_TARGET_DIR="target/w${WORKER_ID}"
export EXPORT_DIR="out/w${WORKER_ID}"
```
`target/w*` 与 `out/w*` 加进 `.gitignore`。

### 3.7 门禁是全仓的：一个人的半成品让所有人变红（实测案例）

**本文件编写期间实测到的真实事件**（可复现）：

```
$ python3 tools/check-dead-code.py
死代码检查：1 个 pub fn 无生产调用者
  ❌ crates/matia-presenter/src/undo.rs: pub fn from_diff
处理方式：接上调用者，或写进 tools/dead-code-allowlist.txt（附理由与 TD 编号）
$ echo $?
1
```

同一时刻 `git status`：
```
 M crates/matia-presenter/src/undo.rs          ← 另一个 worker 正在改（TD-09）
 M docs/tech-debt.md
 M docs/verify/verify.verify.md
 M tools/verify-manifest.lock                  ← ← 会话锁文件正被改
```

**事实**：`Patch::from_diff`（`undo.rs:74`）是新加的 `pub fn`，目前只有
`undo.rs:288,308,324,325,349,368,382,386,391` 这些**测试**调用它，
没有生产调用者 → G2d 门红。这是**正常工作流中的必然中间态**，
但它会让**同时跑门禁的任何其他 worker** 看到红。

**规则 C3 的三条推论**：

| 推论 | 具体做法 |
|---|---|
| **门禁红不一定是你的错** | 跑门禁前先 `git status` 看有没有别人的改动；红在别人文件里 → 找 owner，不要自己"顺手修" |
| **新增 `pub fn` 必须在同一提交里接线或登记** | 否则同批次所有人的 G2d 红。临时登记格式：`<fn_name>  TD-xx <理由>` 加进 `tools/dead-code-allowlist.txt` |
| **门禁是正则/全仓扫描，有边界** | `check-code-rules.py` 的 R2 只扫 `crates/matia-core/src/**`，且先 `strip_cfg_test`；R6 只扫 `render/**`；R1 只扫 `line/`+`page/`。**在 core 里加 `println!` 调试 → 全仓红**（core 禁），但在 `cli/main.rs` 里加 `println!` 是允许的（现状已有 **70 处**，`grep -c 'println!' crates/matia-cli/src/main.rs`） |

**门禁扫描范围速查（决定"我这一行会不会红别人"）**：

| 规则 | 扫描范围 | 禁止内容 | 你能加吗 |
|---|---|---|---|
| R1 | `crates/matia-core/src/line/**`, `page/**` | `f32`/`f64` | ✘（ADR-0002） |
| R2 | `crates/matia-core/src/**`（去 `cfg(test)`） | `unwrap()`/`expect(`/`panic!`/`println!`/`dbg!` | ✘ 在 core；✔ 在 cli/presenter |
| R3 | core/presenter/cli/i18n | `unsafe` | ✘（只有 `matia-ffi` 可以） |
| R4 | `crates/**/*.rs` | `Box::leak` 无 `LEAK-OK` | ✔ 需同行或上一行注释 `// LEAK-OK` |
| R5 | 4 个 lib.rs / cli main.rs | 缺 `#![deny(unsafe_code)]` | 不许删 |
| R6 | `crates/matia-core/src/render/**` | `y -` / `h -` / `height -` / `page_height -` | ✘（白名单只有 `fn to_pdf_space`，见 `pdf.rs:7`） |
| R7(G2d) | `crates/**` 全部 `pub fn` | 无生产调用者 | ✔ 需接线或 allowlist |

### 3.8 LFS 与字体：最容易被忽略的全局耦合

```
$ cat .gitattributes
assets/fonts/*.otf filter=lfs diff=lfs merge=lfs -text
assets/fonts/*.ttf filter=lfs diff=lfs merge=lfs -text

$ git lfs ls-files
f1d8611151 * assets/fonts/SourceHanSansSC-Regular.otf   (16 MB)
ff80afff64 * assets/fonts/SourceHanSerifSC-Regular.otf  (24 MB)
```

**为什么它是并发雷区**：字体文件被 **10 个文件**读取，而且 **6 条断言把字体度量钉成了精确整数**：

```
crates/matia-core/src/outline.rs:340,345   asc=12_086  desc=3_003   （10.5pt, hhea 1151/-286）
crates/matia-core/src/outline.rs:350,351   asc2=24_171 desc2=6_006  （21pt）
crates/matia-core/src/outline.rs:373       "回" 的轮廓数 == 4（实测）
crates/matia-core/src/layout.rs:834        (a.milli(), d.milli()) == (12_086, 3_003)
```

**规则**：
1. **`assets/fonts/*.otf` 是只读共享，且没有写者**——任何 worker 都不得
   `git lfs pull` 新版本、不得替换字体文件；
2. 需要试别的字体 → 放到 `assets/fonts/exp/`（未入 LFS）用参数路径传，**不改仓内字体**；
3. LFS 指针文件的并发风险：`git checkout` 会重写 24MB 实体文件。两个 worker 同时切分支时，
   一个 worker 的测试进程可能读到**正在被替换的 inode** → `FontRef::new` 报 MT-3001，
   而错误跟代码无关，极难定位。**派工单要求：同一批次内不做分支切换**。

### 3.9 派工单模板（worker 开工前填，贴进 PR 描述）

```
worker: w<N>
持锁文件（W-EX，必须显式列出）:
  - crates/matia-core/src/layout.rs
冻结文件（本批不得改，只读）:
  - crates/matia-core/src/render/{pdf,svg,html}.rs
  - crates/matia-core/src/geom.rs
目标不变量: <一句话>
证明它的测试: <test_xxx>
基线/样张是否变: 是/否 + 理由
是否碰契约（contracts.rs / docs/verify / manifest）: 是/否
  → 是则先跑: cargo test -p matia-core --test contracts
环境隔离:
  export CARGO_TARGET_DIR=target/w<N>
  export EXPORT_DIR=out/w<N>
释放条件: cargo test --workspace 绿 && bash tools/check-code-rules.sh 绿 && 样张肉眼确认
```

---

## 4. 高耦合点清单（改一处影响 N 处）

N = **受影响的文件数**（不含被改文件自身）。每条都给了具体影响清单与"必须串行/可分批"的判定。

### H1 `geom::Length` —— N = 18 文件（全仓第一）

```
$ grep -rln '\bLength\b' crates --include=*.rs | wc -l
19          # 含 geom.rs 自身 → 影响 18 个文件
```

影响清单：`layout.rs`、`line/mod.rs`、`line/kp.rs`、`page/mod.rs`、`outline.rs`、`font/mod.rs`、
`render/mod.rs`、`render/pdf.rs`、`render/pdf_text.rs`、`verify/mod.rs`、`facade.rs`、`cli/main.rs`、
`cli/pdfwrite.rs`、`tests/contracts.rs`、`tests/proptest_invariants.rs`、`tests/gate_g6_typeset.rs`、
`cli/tests/e2e_content.rs`、`examples/font_probe.rs`

**额外放大器**：`Length(pub i32)` 是**公开元组字段**——实测 `geom.rs` 之外有 **58 处直接 `.0` 访问**
（7 个文件：`kp.rs` 15、`outline.rs` 11、`layout.rs` 9、`contracts.rs` 8、`line/mod.rs` 7、
`dual_layout_content.rs` 5、`gate_g6_typeset.rs` 3），绕过了唯一读出口 `milli()`。
改表示法 = 58 处编译错误 + 全部渲染坐标漂移。

**判定**：**必须串行**。改动本身就是 ADR（ADR-0002 定义了这个类型）。

### H2 `layout::PageSetup` —— N = 9 文件

```
$ grep -rn 'PageSetup' crates --include=*.rs | wc -l
68          # 68 处引用；layout.rs 内 22 处，外部 46 处
```

影响清单（`layout.rs` 之外）：

| 文件 | 引用数 | 用法 |
|---|---|---|
| `src/facade.rs` | 10 | `layout_flow`/`layout_deck`/`validate_setup` 签名 |
| `tests/e2e_typeset.rs` | 6 | 6 处预设构造 |
| `tests/e2e_content.rs` | 6 | 4 处 `a4_default()` |
| `tests/dual_layout_content.rs` | 6 | 双版式对比 |
| `tests/proptest_invariants.rs` | 6 | `validate()` 的 proptest |
| `tests/contracts.rs` | 4 | **契约测试** |
| `cli/src/main.rs` | 3 | `typeset`/`bench` 子命令 |
| `tests/gate_g6_typeset.rs` | 3 | G6 门 |
| `examples/layout_dump.rs` | 2 | 调试工具 |

**判定**：加字段 = **可并行**（`non_exhaustive`，外部零字面量构造）；
删/改字段 = **必须串行**（46 处读数 + 契约测试）。

### H3 `layout::Block` —— N = 9 文件 + 9 个测试

```
生产者：layout.rs:418, 462  （仅 2 处 struct literal）
读者  ：3 渲染器 + 1 示例 + 4 集成测试文件
断言  ：layout.rs 内 5 个单元测试直接读 b.id / b.lines
```

影响清单：`render/pdf.rs`、`render/svg.rs`、`render/html.rs`、`examples/layout_dump.rs`、
`tests/dual_layout_content.rs`、`tests/gate_g6_typeset.rs`、`cli/tests/e2e_content.rs`、
`cli/tests/e2e_typeset.rs`（8 文件）+ `layout.rs` 内 5 个单测 = **9 个测试**。

**判定**：**必须串行**（见 §3.4 案例 A）。

### H4 `layout::GlyphBox` —— N = 7 文件

```
生产：layout.rs::place_line（唯一）
读者：render/pdf.rs（gid/ch/x/advance/size 5 字段）
      render/svg.rs（gid/x/size）
      render/html.rs（gid/x/size）
      render/pdf_text.rs（经 TextLayer 消费 gid/advance/ch）
      3 个测试/示例文件
6 个字段全部被消费，没有一个是"留着备用"
```

影响清单：`render/pdf.rs`、`render/svg.rs`、`render/html.rs`、`render/pdf_text.rs`、
`tests/gate_g6_typeset.rs`、`cli/tests/e2e_content.rs`、`examples/layout_dump.rs`。

**判定**：**必须串行**（见 §3.4 案例 C）。

### H5 `line::kp::Item` —— N = 3 文件 / 6 个 match 点

```
$ grep -rn 'Item::Box\|Item::Glue\|Item::Penalty' crates --include=*.rs | awk -F: '{print $1}' | sort | uniq -c
   3 crates/matia-core/src/layout.rs       ← place_line 的 match
  21 crates/matia-core/src/line/kp.rs      ← Prefixes::build / measure / legal_break / emergency_breaks
  27 crates/matia-core/src/line/mod.rs    ← tokenize_items 的 5 个 push + tokenize 的 15 个 push
   3 crates/matia-core/tests/contracts.rs  ← 契约测试**字面量构造** Item
```

**放大器**：`Item` 是 `pub enum`，Rust 穷尽匹配 → 加一个 variant =
`layout.rs::place_line`、`kp::Prefixes::build`、`kp::measure`、`kp::emergency_breaks`、
`kp::line_start`、`line::tokenize`（老函数）**6 个 match 全部编译错误**；
且 `tests/contracts.rs:61-74` 用字面量构造 `Item`，加字段 = 契约测试红。

**判定**：**必须串行**（§7-S1）。

### H6 `doc::Tree` + `format_version` —— N = 6 文件 + 4 处版本钉子

```
读者：layout.rs（Tree）| facade.rs（Tree/SUPPORTED_FORMAT）
      presenter/undo.rs（Tree，**跨 crate**）| cli/main.rs（Tree::from_canonical, is_readable）
      tests/contracts.rs | tests/robustness.rs
版本钉子（实测，升 3→4 时要全改）：
  doc/mod.rs:33          SUPPORTED_FORMAT = 3
  doc/mod.rs:35          MIN_SUPPORTED_FORMAT = 1
  contracts.rs:45        assert_eq!(SUPPORTED_FORMAT, 3)
  contracts.rs:46-48     is_readable(3/2/1)=true, is_readable(0/4)=false
  robustness.rs:72-75    is_readable(1/2/3)=true, (0/4)=false, 65535 拒绝
  facade.rs:133          doctest: assert_eq!(codec.format_version(), 3);
  facade.rs:185          assert_eq!(c.format_version(), 3);
  facade.rs:143-146      min_readable_version() → MIN_SUPPORTED_FORMAT
  docs/verify/doc.verify.md  3 条相关清单条目
```

**判定**：**必须串行**，且它跨 3 个 crate（core/presenter/cli）。

### H7 `render::Exporter` + `Registry` —— N = 4 文件

```
trait 实现者（3）：registry.rs 内的 PdfExporter / SvgExporter / HtmlExporter
外部消费者（1）：cli/main.rs:439-459（with_builtin / export / ExportOpts / Capabilities / ExporterId）
间接读者（3 渲染器）：registry.rs 调 layout_to_pdf / all_pages_to_svg / to_single_html
```

**判定**：
- 加**默认实现**的方法 → 可并行（§22 已验证：`capabilities()` 有默认值）；
- 改 `export()` 签名 → 4 个文件 + 仓外所有实现者全崩 → 必须串行 + CHANGELOG。

### H8 `matia-cli/src/main.rs` 子命令 —— N = 1 文件 / 3 个编辑点

```
main.rs:15-33    子命令 dispatch
main.rs:36-47    print_help
main.rs:<impl>   新函数本体（现有 9 个子命令：build/dump-doc/verify/bench-check/lines/typeset/bench/gates）
```

**判定**：文件级串行（1 个文件 3 个编辑点，两个人各加一个子命令 → 必然冲突）。
但它**只影响自己**，不影响任何库代码。

---

## 5. 建议的批次划分（从依赖角度）

前提：**第一批的目标是让 ≥4 个 worker 同时有活干，且不需要任何契约变更。**

### 第一批：4 组完全并行（零契约变更、零共享文件）

| 组 | worker | 可改文件 | 为什么安全 | 集成风险点 |
|---|---|---|---|---|
| **W1** | `render/svg.rs` + `render/html.rs` | 2 个 W-DM 文件，互不引用 | 只读 `layout`/`outline`，不被任何其他文件引用（除了 registry 的 2 行注册） | 改动后必须重跑 `test_e2e_three_outputs_same_glyph_coordinates`：三方坐标必须仍一致 |
| **W2** | `font/mod.rs` + `verify/mod.rs` | 2 个**孤岛**（0 生产消费者） | grep 实测零消费者 | 接线时同时删 allowlist 行 + 改 tech-debt；**否则 G2d 反向变红**（allowlist 里有、代码里没） |
| **W3** | `presenter/commands.rs` + `i18n/lib.rs` | 2 个 W-DM，跨 crate 但只读 `Tree` 之外 | `commands.rs` 只依赖 `OnceLock`；`i18n` 零依赖 | 命令 230 条与 `GROUPS` 之和被钉死；加命令必须同改 i18n 键（`test_command_ids_unique` 会抓 `title_key`） |
| **W4** | `cli/src/zipread.rs` + `cli/src/pdfwrite.rs` + `tests/pdf_robustness.rs` | 3 个 W-DM，只被 main 引用 | 单消费者 | `main.rs` 是 W-EX：本批**不许改 main.rs**；W4 若需要接线 → 交需求单给批次的 main.rs 持有者 |

**第一批的公共冻结面**：`geom.rs`、`error.rs`、`layout.rs`、`line/*`、`doc/mod.rs`、
`outline.rs`、`render/{mod,registry,pdf,pdf_text}.rs`、`cli/main.rs`、`ffi/lib.rs`。

**第一批的集成点**：只有 `render/registry.rs`（W1 加 0 行）与 `cli/main.rs`（0 行）。
→ **第一批可以真正并行，无需任何串行化。**

### 第二批：2 组并行（需 1 个契约持有者）

| 组 | 可改文件 | 前置 | 集成风险点 |
|---|---|---|---|
| **W5** | `render/pdf.rs` + `render/pdf_text.rs`（一个单元，§7-S2） | 持 `registry.rs` 只读确认 | PDF 文本层与轮廓必须同源（`pdf.rs:30-39` 的 em 宽度换算）；改完跑 `test_e2e_pdf_is_valid_and_ascii` + `test_e2e_pdf_page_count_matches_layout` |
| **W6** | `page/mod.rs`（TD-01 收回）+ `tests/proptest_invariants.rs` | 需 `layout.rs` 只读（不改） | 若真把 `paginate` 接进 `layout`，则升级为第三批（碰 `layout.rs`） |

### 第三批：串行（碰 `layout.rs`）

| 串行项 | 可改文件 | 为什么必须串行 |
|---|---|---|
| **W7（独自）** | `layout.rs` + `line/mod.rs` + `line/kp.rs`（§23 两 pass 拆分） | 三者互相依赖（§7-S1）；契约测试 4 项里 3 项受它影响 |

**前置**：`cargo test -p matia-core --test contracts` 全绿。
**验收**：§23 的硬判据——拆分前后 `bash scripts/sample.sh` 产出的 PDF **字节相同**（纯重构，零行为变化）。

### 第四批：串行（碰契约/ABI）

| 串行项 | 可改文件 | 为什么最后 |
|---|---|---|
| **W8** | `docs/verify/*.verify.md` + `--bless` manifest + `docs/tech-debt.md` | 必须在所有代码落地后一次性 bless（`--bless` 是全量重写，见 §3.5.3） |
| **W9** | `ffi/lib.rs` + `MATIA_ABI_VERSION` | 跨语言，必须独立成批 |

### 批次间的"集成风险点"汇总

| 风险 | 出现批次 | 检查命令 |
|---|---|---|
| 三方坐标漂移 | 一批后 / 二批后 | `cargo test -p matia-cli --test e2e_typeset` |
| 双版式字形序列不一致 | 三批后 | `cargo test -p matia-core --test dual_layout_content` |
| 版面肉眼坏了（测试全绿也没用） | 每批后 | `bash scripts/sample.sh` + `pdftoppm` 看图 |
| 死代码门反向红（allowlist 有、代码没了） | 二批后 | `python3 tools/check-dead-code.py` |
| 清单与锁不一致 | 四批前 | `bash tools/check-verify-manifest.sh` |
| 版式预设被 mm 近似污染 | 三批后 | `cargo test -p matia-core --test contracts`（`test_contract_page_setup_fields` 钉了 595.276/841.89/960/540） |

---

## 6. 三个"看起来局部其实全局"的陷阱

### 陷阱 1：`Block` 加一个字段 → 3 个渲染器 + 9 个测试

**为什么会中招**：`Block` 在 `layout.rs` 里看起来是个简单 struct，加字段在 Rust 里
"只要补构造点就能编译"——而**构造点只有 2 处**（`layout.rs:418,462`），
所以编译器只报 2 个错，看起来是小改动。

**真实影响面**（实测）：

```
构造点  2 处（都在 layout.rs）           ← 编译器只报这里，骗你以为很小
读者    8 个文件：
          render/pdf.rs:27,51,90        block.lines
          render/svg.rs:28,31,96,98     block.id.0 / block.fragment / block.lines
          render/html.rs:84,86          block.id.0 / block.lines
          examples/layout_dump.rs:26-30 b.kind / b.lines / b.top
          tests/dual_layout_content.rs:49-52
          tests/gate_g6_typeset.rs:97-99
          cli/tests/e2e_content.rs:66,164,182-201
          cli/tests/e2e_typeset.rs:146-147,225
断言    9 个测试：layout.rs 内 5 个 + 上面 4 个集成测试文件
```

**为什么编译器救不了你**：三个渲染器都只是 `for block in &page.blocks { for line in &block.lines }`。
加字段不破坏模式匹配 → **编译通过、测试通过、PDF 悄悄错位**。
这正是 `docs/dev/coordinate-contract.md` 开头写的那句话：
"一旦某个改了约定，另外两个**不会报错，只会悄悄错位**"。

**避免方法**：
1. 改 `Block` 前先跑
   `grep -rn 'block\.\|b\.id\|b\.lines\|b\.kind\|b\.top\|b\.fragment' crates --include=*.rs | wc -l`
   —— 当前是 **51 处**，不是 2 处；
2. 任何 `Block`/`Line`/`GlyphBox` 变更**必须**在提交前跑 `bash scripts/sample.sh` 出样张；
3. 渲染器改动的**唯一验收判据**是 `test_e2e_three_outputs_same_glyph_coordinates`（STD-T07），
   不是"编译过了"。

### 陷阱 2：`PageSetup` 是 `non_exhaustive` → 外部字面量构造直接编不过

**为什么会中招**：核心读者会想"我就加个 `apply_style()` 里构造一个新 `PageSetup`"。
在 `matia-core` 内部可以；在 `matia-cli` / 未来任何壳层里 **一个都写不出来**。

**真实约束**（实测）：

```
crates/matia-core/src/layout.rs:17   #[non_exhaustive] pub struct PageSetup
crates/matia-core/src/render/registry.rs:15,62,150   同样 non_exhaustive（ExporterId/Capability/ExportOpts）

外部 crate 的 6 处构造全部走预设 + 改字段：
  cli/src/main.rs:417-424
    let mut setup = if deck { PageSetup::slide_16x9() } else { PageSetup::a4_default() };
    if !deck { setup.body_size = Length::from_milli((size_pt * 1000.0) as i32); }
  cli/tests/e2e_typeset.rs 6 处：全部 PageSetup::a4_default() / slide_16x9()
```

**副作用 1（隐藏陷阱）**：`#[non_exhaustive]` 只挡**字面量构造**，不挡**字段赋值**。
`main.rs:423` 直接改 `setup.body_size` —— 于是"外部通过 CLI 造的 PageSetup"
绕过了 `validate()`（`layout.rs:41`）。当前靠 `layout_blocks}` 内部
`debug_assert!(false)`（`layout.rs:348`）兜底，而 `debug_assert` 在 release 下是空的。
**新增任何"从外部拼 PageSetup"的路径，必须显式调 `setup.validate()`。**

**副作用 2**：`ExportOpts` 也是 `non_exhaustive` → `registry.rs:31-38` 专门提供了
`ExportOpts::new(title)`。加字段时**不要**让外部构造，否则 CLI（`main.rs:440`）当场编不过。

**避免方法**：
1. 加字段安全，删/改字段破坏性 → 加字段也要在 `CHANGELOG.md` 的 `Changed` 段出现（§32 R5，STD-A05）；
2. 改预设值 = 改版面 = 改契约 → `test_contract_page_setup_fields` 会红（它钉了
   `595.276` / `841.89` / `70.866` / `10_500` / `18_000` / `1500` / `960_000` / `540_000` / `24_000`）；
3. 新增预设用 `impl` 方法（`a4_default` / `slide_16x9` 的模式），**不要**让调用方字面量构造。

### 陷阱 3：升 `format_version` 3 → 4 → 4 文件 30 处引用 + 语料库 + 迁移器

**为什么会中招**：`docs/mod.rs:33` 就是一行 `pub const SUPPORTED_FORMAT: u16 = 3;`，
改一个字符，看起来是最廉价的改动。

**真实影响面**（实测 `grep`：4 个文件 **30 处引用**，含 2 个 doctest + 3 条清单条目）：

```
crates/matia-core/src/doc/mod.rs       11 处
  :33     SUPPORTED_FORMAT = 3
  :35     MIN_SUPPORTED_FORMAT = 1
  :73-78  ver > SUPPORTED_FORMAT → MT-1003
  :156-158 is_readable = version <= SUPPORTED && version+2 >= SUPPORTED
  :205,232-238,244,250,254  （单测里的 format_version 字面量）
crates/matia-core/src/facade.rs        10 处
  :133    doctest  assert_eq!(codec.format_version(), 3);
  :139-140 format_version() → SUPPORTED_FORMAT
  :143-146 min_readable_version() → MIN_SUPPORTED_FORMAT
  :152-153 is_readable() → doc::is_readable
  :185    assert_eq!(c.format_version(), 3);
  :253,264 （另 2 处）
crates/matia-core/tests/contracts.rs    5 处
  :45     assert_eq!(SUPPORTED_FORMAT, 3, "当前格式版本")
  :46-48  is_readable(3/2/1)=true; !is_readable(0); !is_readable(4)
  :51-52  format_version\t99 → MT-1003
crates/matia-core/tests/robustness.rs   4 处
  :72-75  is_readable(1/2/3)=true; !(0/4); 65535 必须 err
docs/verify/doc.verify.md              3 条相关条目
```

**为什么会"静默失效"**：`is_readable` 的实现是 `version + 2 >= SUPPORTED_FORMAT`。
升到 4 之后，`is_readable(1)` 变 false、`is_readable(0)` 变 true 的边界全部移动，
而 `contracts.rs:46` 的 `assert!(is_readable(3) && is_readable(2) && is_readable(1))` 才会报错——
**但 robustness.rs 里那条 `assert!(!is_readable(4))` 现在变成"4 应该可读"，它会告诉你哪里错**。
这正是 §24 里写的教训：「升 v3 后版本门」回归 + "改了契约但别处断言静默失效"。

**语料库/迁移器的真实缺口**（当前状态，不是建议）：
- `.mta` 语料库：`docs/verify/` 里 **没有** `docs/sample/*.mta` 的历史版本语料（实测 `docs/sample/`
  只有 `lesson.txt`）。§11.3.1 要求的"历史格式语料库"**尚未建**。
- 迁移器：`from_canonical` 靠"v2 只有 4 列 / v3 有 5 列"的列数判定做隐式迁移
  （`doc/mod.rs:85,118`），**没有独立的迁移器**。升 v4 时这条隐式路径必须重写。

**避免方法**：
1. 升版本 = 一次**独立 PR**，不与其他改动混；
2. 顺序固定：先建语料库（放 v1/v2/v3 三份 `.mta` 到 `docs/sample/corpus/`）→ 写迁移器 →
   改常量 → 改 8 处断言 → `--bless` manifest；
3. 前置门：`cargo test -p matia-core --test contracts` 与 `--test robustness` 必须都绿；
4. STD-D06 明文要求：改 `format_version` 或可读范围前，`test_contract_format_version_range` 先绿。

---

## 7. 无法划清边界、必须串行的文件对

| # | 文件对 | 为什么必须串行 |
|---|---|---|
| **S1** | `line/mod.rs` ↔ `line/kp.rs` | `Item` **定义**在 kp（`kp.rs:16`）、**生产**在 mod（两个 tokenizer 共 **20 个 push 点**）、**消费**在 layout（`place_line` 的 match）与 `tests/contracts.rs`（字面量构造）。任何一边改 `Item`，另一边必然编不过 → 拆给两个 worker 等于让两个人都卡住。<br>**更硬的理由**：`line/mod.rs` 里有**两个并行的 tokenizer**（见 §7.1），它们共享 `Item` 但产出契约不同，必须同一人同时维护才能保证两侧不漂移。 |
| **S2** | `render/pdf.rs` ↔ `render/pdf_text.rs` | `TextLayer` 的**唯一**消费者就是 `pdf.rs`（`pdf.rs:16` `use crate::render::pdf_text::TextLayer`）。`pdf_text.rs` 的 7 个 `pub fn` 里 **6 个只被 `pdf.rs` 调**（`new`/`intern`/`glyphs`/`to_unicode_cmap`/`widths_array`/`char_procs`），第 7 个 `is_empty`（`pdf_text.rs:83`）**连一个调用者都没有**（详见 §7.2 的门禁假阴性）。两边同时改 = 接口漂移且没有第三方见证者。**必须同一 worker。** |
| **S3** | `layout.rs` ↔ `page/mod.rs` | `Grid` 是 `page/` 唯一活着的导出（`layout.rs:12`），且 `Grid` 的三个方法（`baseline`/`snap_up`/`lines_for`）被 `layout_blocks_at` 紧耦合使用（`layout.rs:363,452,469`）；`page/mod.rs:186` 的 `test_grid_snap_up_and_lines_for` 把 A4 实例值钉成 `15_750`/`12_416`（16 条断言）。改任一侧都会让另一侧的断言失效。**但只有 `Grid` 部分需要串行**——`page/mod.rs` 里另外 6 个测试覆盖的 `paginate`/`balance_columns`/`float_area_ok`/`para_split_allowed`/`table_split_allowed` 是孤岛（allowlist TD-01），可自由改。 |
| **S4** | `render/registry.rs` ↔ `cli/main.rs` | `main.rs:439-459` 是 `Registry` 的**唯一**外部消费者（`with_builtin`/`export`/`ExportOpts::new`/`Capabilities`/`ExporterId::Pdf|Html|Svg`）。改注册表签名 → CLI 必改。且 `main.rs` 是全仓集成汇点（W-EX）。**必须同一 worker 或明确交接。** |
| **S5** | `tests/gate_g6_typeset.rs` ↔ `cli/tests/e2e_typeset.rs` | 两者对同一批三形态产物做**重复断言**（G6 是 `matia-core` 侧、e2e 是 `matia-cli` 侧）。同时改容易产生"两条断言互相矛盾"或"其中一条被弱化"。`tools/check-assert-strength.py`（G4b）会抓"只比数量/阈值"的弱断言，但抓不到重复。**建议同批、同一 owner。** |

### 7.1 附带的真实缺陷：`line/` 里有两个 tokenizer，测试测的不是生产那条

这条是"S1 必须串行"的**根本原因**，也是当前最值得单独立项的边界问题。

```
生产路径（真正的排版）：
  layout.rs:393  crate::line::tokenize_items(&text, em, content_width, &mut measure)
                 → tokenize_items()  [line/mod.rs:123]   ← §26/T4 声称的"唯一 tokenizer"

另一条路径（CLI 与全部 proptest 断行不变量）：
  cli/src/main.rs:328            matia_core::line::break_paragraph(...)
  tests/proptest_invariants.rs:124,154,170,191,222,240,241  break_paragraph(...)
                 → break_paragraph_with_tolerance() [line/mod.rs:445]
                 → tokenize()  [line/mod.rs:200]        ← 旧的、并行实现的 tokenizer
```

**后果**：7 条 proptest 断行不变量（覆盖全文 / 行首禁则 / 行尾禁则 / 行宽 0.5% /
确定性 / 例外判据）以及 STD-T06 的 `test_line_kinsoku_not_at_line_start`、
STD-T15 的 `test_line_deterministic`，**全部只验证 `tokenize()`**，
而真实排版走的是 `tokenize_items()`。两条实现的差异（例如空白处理：`tokenize` 会合并相邻胶
并插禁止断点惩罚，`tokenize_items` 只产一根胶）**没有任何测试交叉验证**。

**证据（两条实现的可见差异）**：

| 行为 | `tokenize`（旧，行 200-439） | `tokenize_items`（新，行 123-189） |
|---|---|---|
| 相邻胶 | 合并（`push` 闭包，行 207-228） | 不合并（每段空白各推一根） |
| 空白处的禁则 | 胶后**额外**插 `Penalty{INF}` 禁止断行（行 276-287） | 只插 `Glue`（行 160-164） |
| 超宽拉丁词 | 按字符预切 + 低惩罚断点（行 369-412） | 不预切（交给 `kp::emergency_breaks`） |
| 全角标点宽度 | 0.5em 定宽（行 292-296） | 用真实 `measure` 结果（行 147-149） |

**所有权结论**：`line/mod.rs` 与 `line/kp.rs` **必须同一 worker 持有**（S1），
且"删掉 `tokenize`、把 `break_paragraph*` 改为委托 `tokenize_items`"是一次
**行为变更**（不是纯重构），必须独立成批、先给 proptest 加负控制再改。

### 7.2 门禁的已知假阴性：`TextLayer::is_empty` 逃过 G2d

`tools/check-dead-code.py:58` 用 `re.findall(rf"\b{name}\b", body)` 统计引用。
于是**任何与标准库同名的方法**都会被"别人的 `.is_empty()`"喂成"有调用者"：

```
crates/matia-core/src/render/pdf_text.rs:83   pub fn is_empty(&self) -> bool   ← 真实调用者：0
但全仓有 9 处 \bis_empty\b：
  render/pdf.rs:52,93,110 | render/html.rs:89 | render/svg.rs:34,101
  render/pdf_text.rs:84（自己）| pdf_text.rs:114 | render/registry.rs:276
→ G2d 判定"有调用者"，不报红
```

**同名的已知豁免名单**（`check-dead-code.py:49`）：`main` / `new` / `default` / `fmt` / `from` / `id` / `export`。

**所有权规则**：
1. `render/pdf_text.rs` 的 7 个 `pub fn` 里，`is_empty` 是**唯一**没有真实消费者的——
   PDF worker 顺手删它不需要通知任何人；保留它也不需要（不在契约表内）；
2. **不要依赖 G2d 证明"没死代码"**：`len`/`is_empty`/`to_string`/`clone` 等常用名会静默漏检。
   真正的死代码判据是 `grep` 具体调用点，不是门禁绿。

---

## 附：一句话索引（给查表的人）

- 我要加一个**导出格式** → 只碰 `render/<new>.rs` + `registry.rs` 一行（§27，R-4）
- 我要加一个**文档节点类型** → `doc/mod.rs` + `layout.rs` 的组盒表，**M2 前冻结**（§25/R-2）
- 我要加一个**语言** → 只碰 `crates/matia-i18n/src`
- 我要加一条**质量规则** → 只碰 `tools/check-code-rules.py`（配负控制）
- 我要改**坐标** → 先读 `docs/dev/coordinate-contract.md`，只准经 `layout::page_point`
- 我要改**断行** → 先读 `docs/adr/0012` + 本文件 §7.1（两个 tokenizer），
  先跑 `cargo test -p matia-core --test contracts`
- 我要改**版面参数** → 先跑 `test_contract_page_setup_fields`，再改预设
- 我要**换字体** → 不要。见 §3.8
- 我要**信门禁** → 先读 §3.7 与 §7.2（门禁是正则，有假阴性）
