# AGENTS.md — 给 AI 协作者的上下文包

> 本文件是**唯一入口**。开工前先读本文件，再按需读 `docs/ai/context.md`。

## 开发流程（2026-12-13 起，必读）

每个新任务开工前读 `docs/dev/ai-velocity-guide.md`：**worker 只跑 `make fast`，全门由 integrator 每批跑一次；任务卡五要素；共享文档单写者；质量红线不降。**

> **2026-12-14 技术栈转向（第二批，已拍板）**：**抛弃 egui，UI 全套 Flutter（ADR-0025）；内核服务化五域（ADR-0026）；插件能力模型（ADR-0027）。**
> 这是**目标架构**，今天还没实装：`crates/` 里没有 `matia-graphics` / `matia-image` / `matia-anim` / `matia-kernel`，
> Flutter 壳一行没写，`matia-ffi` 仍是 14 个函数。开工前先读 `docs/dev/flutter-shell-spec.md` 与
> `docs/dev/kernel-architecture.md`；写法与迁移顺序见 `docs/dev/work-split.md` §2.10–§2.12。
> v1 的 egui 壳（`crates/matia-desktop`）**冻结在 `c989f26`**：不再加功能，只允许修阻塞迁移的 bug。


## 你是谁、在什么项目里

Matia：**内核自研、插件为灵魂**的中文文档编辑器——一份 `.mta` 同时产出 PDF 文稿、演示文档（动效）、交互文件。
技术栈：Rust 内核（`matia-core` + 五域）+ **Flutter 单壳**（macOS/Windows/Linux/Android/iOS/OHOS 一套 Dart），
经 `matia-abi` v3 C ABI + `dart:ffi` 直连。UI 壳迁移中（MIG-0…MIG-5），v1 egui 壳冻结。

## 地基（2026-12-14 转向后，先看这张表再动手）

| 层 | 谁来做 | 依据 | 现状 |
|---|---|---|---|
| **UI 壳** | **Flutter 单壳**（一套 Dart，三端一致；手机小屏默认**只读预览** D-23.2） | **ADR-0025** + `docs/dev/flutter-shell-spec.md` | **未实装**：今天只有 v1 egui 壳（冻结，`c989f26`）；Flutter 版本 MIG-0 起 |
| **功能层** | 只写在 presenter（Rust），壳层零业务 | ADR-0006 + ADR-0025 | 已有（commands/undo/edit/plugin 端口），迁移中不改语言 |
| **内核**：排版 / 矢量 / 图像 / 动画 / 插件 五域 + 共享底座 | **自研**（图像引擎核心主张不变；文字 shaping 用 HarfBuzz） | **ADR-0026** + `docs/dev/kernel-architecture.md` | **只有 layout 域完整**；graphics/image/anim 域与 `matia-kernel` 门面**尚未建**；image 仅 PNG 解码 + `PageItem::Image`；anim 无代码 |
| **文字整形 shaping**（GSUB/GPOS/kerning/连字/附标/竖排变体/变体选择） | **HarfBuzz**（不再自研） | **ADR-0018** | **已接入**（T-20/21/22/25 完成；T-23 簇禁则、T-24 缓存待做） |
| **插件引擎**（Python 先行，C# 第二阶段） | **项目灵魂，最核心差异化**：调用引擎五域全部能力 + 定义行业工作区 | **ADR-0019/0021/0022/0027** + `docs/dev/plugin-capability-model.md` | **骨架 + 命令表 + 撤销分桶 + 文档 API 端口 + 宿主计算 + UI 描述符/加载/安装 + 桌面主题渲染已落地（Mock/端口层）；真实 CPython/wasmi 未接（S-20）；五域能力 API 未扩**；目标=全平台能力对等 65 方法（D-23.6） |
| **长度** | 一律定点整数 `Length(i32)`，1/1000pt | ADR-0002（不变） | 已有 |

**新原则一句话**：**能用成熟开源方案的地方都用，但都要针对本项目改造；只有图像引擎与内核排版自研；UI 壳不是竞争力，用 Flutter。**

> **口径纪律（最容易犯的错）**：**"已决定" ≠ "已支持"。**
> `grep -rn 'harfrust' crates/ --include=*.rs` 今天**有命中**（`shape/` 已接入，T-20/21/22/25 已完成），
> `ls crates/matia-plugin` = **存在但只有骨架**（T-063：manifest/权限/生命周期 + **Mock** 运行时端口；
> `grep -rn 'pyo3\|wasmi' crates/matia-plugin` = 0，真实 Tier A/B 后端未接）。所以文档、PR、
> 口头汇报里**只许**写 "已决定采用 HarfBuzz，接入工作见 T-20…T-25" /
> "插件引擎骨架已落地（T-063），真实运行时见 T-063 后续与 T-064…T-070"，
> **不许**写"我们已经支持 HarfBuzz""插件系统已可用"。
>
> **外加一条（ADR-0021 §6 的 N1 实测之后）**：**不许写"鸿蒙也支持 Python 库"**。
> 鸿蒙上只有 **RustPython-on-wasm**，**只支持纯 Python 包**（C 扩展机制性装不上：wasip1 无 `dlopen`），
> 而且**不许做数据加工**——整篇文档的 json 往返在 wasmi 上是桌面的 **3621 倍**（2000 节点 6.4 ms → 23 139 ms）。
> 只许写"鸿蒙上插件跑纯 Python 包 + 规则级，数据加工留给宿主（`matia.compute`）或改走声明式（Tier C）"。
> 细则：`docs/dev/plugin-spec.md` §3.15 与 §3.12 的 27 行 Tier B 表。
>
> **2026-12-14 新口径（第二批转向）**：**不许写"已支持 Flutter / 三端一致 / 插件可调用引擎全部能力 / 图形域已支持"。**
> 自证命令：`ls crates | grep -E 'graphics|image|anim|kernel'`（今天为空）、`grep -rn 'dart:ffi\|flutter' crates/`（今天为 0）、
> `grep -c no_mangle crates/matia-ffi/src/lib.rs`（今天 14）。只许写"已决定 Flutter 单壳（ADR-0025），实装见 MIG-0…MIG-5"/
> "内核五域目标架构见 ADR-0026，graphics/image/anim 尚未建"。
>
> **D-23 补充（2026-12-14）**：**插件全平台能力对等（65 方法，D-23.6）**——旧"Tier B 只读/禁数据加工"的**能力阉割表已被取代**，
> 三档只是运行时（Tier A CPython 桌面 / Tier B WASM 移动·鸿蒙 / Tier C 声明式），重活走**宿主 RPC 代理**；
> 128 节点/2000 ms 仅 Tier B 默认预算。**动画走 Flash 式开放规范**（`docs/dev/mta-animation-spec.md`，D-23.5）；
> **插件可定义素材库/属性/约束**（`docs/dev/asset-library-spec.md`，穿模 `MT-86xx`，D-23.4）；**手机小屏只读预览**（D-23.2）。

## 四条硬禁令（违反即失败）

| # | 禁令 | 检查 |
|---|---|---|
| **H1** | `core` 非测试代码出现 `unwrap/expect/panic!/println!` | G2b R2 |
| **H2** | `line/`、`page/` 出现 `f32/f64` | G2b R1 |
| **H3** | `render/` 里自己写 `h - y`（应调 `layout::page_point`） | G2b R6 |
| **H4** | **插件直接碰文档内存**（把 `&mut Tree` / `&mut Node` 交给插件、插件侧跨 FFI 持有节点指针）——只许经文档 API | 见 H4 细则 |

### H2 的 HarfBuzz 边界（必须读懂，否则一定写错）

H2 保留，并**因为 HarfBuzz 而更严格**。两套单位系统在边界相遇：

| 系统 | 单位 | 载体 |
|---|---|---|
| HarfBuzz 内部 | **26.6 定点**（1/64 px），`hb_position_t = int32` | `hb_glyph_position_t.x_advance/y_advance/x_offset/y_offset` |
| Matia 内部 | **1/1000 pt 定点**，`Length(i32)` | `geom::Length` |

**铁律**：边界换算**只用整数**，**不许过 `f64`/`f32`**（哪怕只有一次除法）。

```rust
// ✅ 正例：i64 中间量 + 半格进位，两位小数都不丢
pub fn hb266_to_milli(v: i32) -> Length {
    let n = i64::from(v);
    let scaled = if n >= 0 { (n * 1000 + 32) / 64 } else { (n * 1000 - 32) / 64 };
    Length::from_milli(scaled as i32)
}
// ❌ 反例：HarfBuzz 的输出先转 f32 再乘 —— 中文/阿拉伯文长行会跨端差 1ulp，断点漂移
let adv = Length::from_milli((pos.x_advance as f32 / 64.0 * 1000.0).round() as i32);
```

**`shape/`、`edit/`、`matia-graphics/src` 已纳入 G2b R1 扫描**（T-21/T-E9/K1-b 落地；真源为
`tools/check-code-rules.py` 的 `R1_SCAN_ROOTS` = `crates/matia-core/src/{line,page,shape,edit}`
+ `crates/matia-graphics/src`，旧 `R1_SCAN_DIRS` 口径已废弃；R6 的 edit/ 部分见 T-E9，负控制逐目录验过）。
现有唯一合法的浮点→定点通道仍是
`outline.rs::q()`，别再造第二个。此条在 01-api 的 STD-A16 有编号。

**实测补充（T-20 spike 推翻的）：HarfBuzz 输出不一定经过 26.6**。设
`hb_font_set_scale(font, S, S)` 后输出是 `round(du × S / upem)` 的普通整数；把 `S` 设成
`size.milli()` 则结果**直接就是 1/1000pt**，不过换算。`hb266_to_milli` 只用于"外部已给
1/64pt 值"的场合。换算的精度界是**生产方向 0、反向 ≤8 milli**（不是 1——26.6 的格
15.625 milli，往返必然丢半格）。

### H4 细则（插件边界）

- 插件能看到的只有**文档 API 的视图类型**（只读 `NodeView`）与**命令式写接口**
  （`doc.set_props(id, key, value)`），不是 `doc::Node` / `doc::Tree`。
- **宿主不给插件 `&mut` 任何东西**；插件跨进程/跨语言不持有节点引用，只用 `NodeId` 字符串。
- 一次插件调用 = 一个事务 = 一个 `Patch`（`PatchSource::Plugin(id)`），
  **由宿主在事务边界算 diff**，插件自己回传"我做完了"，不自己拼 patch。
- 违反表现：`matia-plugin` 暴露 `fn tree(&self) -> &Tree`、插件侧出现 `*mut Node`、
  在 Python 里 `doc._raw` 之类。检查方式见 `docs/dev/standards/01-api.md` §2.1（尚未机械化，靠评审）。

### v2 新增纪律（2026-12-14，与四条禁令同级）

| # | 禁令 | 为什么 | 检查 |
|---|---|---|---|
| **H5** | **Dart 侧不许写业务逻辑**（文档判断、排版计算、编号、撤销合并、插件权限判定） | 三端一致 + 测试体系都靠"业务只在 Rust" | review + `flutter/` 下禁止出现文档/排版算法关键词；功能只准调 ABI 命令 |
| **H6** | **壳层只许经 `matia-kernel` / `matia-abi` 访问内核**，不许直连 `matia_core::layout` 等内部 crate | ABI 是唯一稳定面，否则 CLI/测试/壳三套路径 | `flutter/` 只依赖生成的 `matia_ffi.dart`；Rust 壳层 crate 依赖白名单 |
| **H7** | **工作区/插件描述符不许执行代码**：JSON 只按 12 种面板白名单渲染，不执行描述符里的代码/URL | 安全边界（插件不可注入可执行 UI） | `workspace.json` schema 校验 + 渲染器只认白名单 kind |

## HarfBuzz 接入：6 项改造（ADR-0018 的清单落到文件与函数）

明细见 `docs/dev/engine-capability-spec.md` §3.3（含签名与验收判据）。这里只给**索引**：

| # | 改造 | 碰哪 | 任务号 | 状态 |
|---|---|---|---|---|
| 1 | 26.6 ↔ 1/1000pt 整数换算 | `shape/units.rs` | T-21 | **✅ 已完成** |
| 2 | advance 与位置分离（`Token` 吃 `x_offset/y_offset`） | `line/mod.rs::Token`、`layout/build.rs::place_line` | T-22 | **✅ 已完成**（留一个缺口：`y_offset` 到不了渲染层，见 TD-24） |
| 3 | 禁则按**簇**判定（cluster 是字节索引） | `line/mod.rs::tokenize_items`、`BreakToLine` 映射 | T-23 | **待做** |
| 4 | shaping 结果缓存（键 + 失效） | 新 `shape/cache.rs`、`layout` 增量重排 | T-24 | **待做** |
| 5 | features 开关（中文默认 kern/liga；阿语强制 init/medi/fina/isol/rlig） | `PageSetup`（字段只增不删）、`shape/features.rs` | T-25 | **✅ 已完成**（D-04 开 kern） |
| 6 | **不接管排版**（shape 只出字形+位置，不做断行/分页/对齐） | `shape/` 的公开面 | T-22 | **✅ 已完成** |

`deny.toml` 的 `bans` 里 `harfbuzz-rs`/`rustybuzz`/`harfrust`/`swash` 四项由 **T-20** 移除
（ADR-0018 已裁决）——这是"默认不改 `deny.toml`"的**唯一**例外窗口，改它必须在 PR 里引用 ADR-0018。

## 插件引擎：四条不许越过的线

| 线 | 内容 | 谁负责 |
|---|---|---|
| **依赖方向** | `matia-plugin → {core, presenter}`；**`presenter` 不得依赖 `matia-plugin`**（否则 CLI/FFI 全部被迫背 Python 运行时） | T-063 |
| **独立撤销栈** | 每个插件一个桶，撤销/重做不跨插件、不跨来源（`undo.rs::mergeable` 用 `discriminant` 比较 → 加 `Plugin(String)` 后**必须改成精确比较**，否则两个插件的改动会被误合并） | T-065 |
| **命令命名空间** | 插件命令 ID 一律 `plugin.<plugin_id>.<name>`，**不进**内置 230 条 `COMMAND_COUNT` | T-064 |
| **Tier B 默认预算（已被 D-23.6 取代其"能力阉割"部分；预算仍有效）** | 鸿蒙/移动（Tier B）插件单次钩子累计搬入节点数默认 ≤ `TIER_B_NODE_LIMIT`（**128**）、钩子预算桌面 **200 ms** / 鸿蒙 **2000 ms**；但**能力不阉割**——重活由**宿主 RPC 代理**执行，插件仍可调用全部 65 方法（只是慢）。`json.dumps(doc.walk())` 这类写法在 wasmi 上仍是桌面的 3621 倍，仍然禁止"整篇搬进 Python"的写法 | T-066 + T-068（`matia.compute`）；D-23.6 / ADR-0027 §3.2 |

## 改完必须跑（顺序固定）

```bash
cargo fmt --all --check        # 只查不写：`cargo fmt --all` 会重排别人未提交的文件
cargo clippy --workspace --all-targets -- -D warnings
bash tools/check-code-rules.sh
python3 tools/check-standards.py      # G2c：改文档/ADR/规范族后必跑（本文件也在它的射程内）
cargo test --workspace
bash tools/check-verify-list.sh
bash scripts/sample.sh          # 出样张，肉眼确认版面没坏
# Flutter 壳（MIG-1 起，未实装前不适用）：
make fast-flutter               # dart analyze + flutter test（worker 用）
make land-flutter               # 收口：gate + golden + 像素对照（integrator 用）
```

## 五个必答（写在 PR 描述里）

1. 改了哪个不变量？ 2. 哪个测试证明它？ 3. 基线/样张是否需要变？ 4. 性能是否劣化？ 5. 是否需要 ADR？

## 文档地图

`Matia-产品需求文档-v2.0.md`（做什么）· `Matia-产品开发文档-v1.1.md`（怎么建）
`docs/adr/`（为什么，**0018/0019 是 2026-12-12 转向；0025/0026/0027 是 2026-12-14 转向**）·
**`docs/dev/flutter-shell-spec.md`（Flutter 单壳 + ABI v3 + 迁移 MIG-0…MIG-5）** ·
**`docs/dev/kernel-architecture.md`（内核五域 + Scene + 迁移 K0…K5）** ·
**`docs/dev/plugin-capability-model.md`（插件能力矩阵 + 工作区描述符）** ·
**`docs/dev/asset-library-spec.md`（素材库/属性/约束，D-23.4）** ·
**`docs/dev/mta-animation-spec.md`（动画/交互开放规范，D-23.5）** ·
`docs/dev/design-system-v3.md` + `design/matia-ui/`（v2 UI 设计基准）·
`docs/dev/engine-capability-spec.md`（能力边界）· `docs/verify/`（不变量清单）· `docs/dev/work-split.md`（任务队列 §2.10–§2.12）

## 禁止

**默认不改**：`baselines/`、`rust-toolchain.toml`、`deny.toml`（**唯一例外**：T-20 按 ADR-0018 移除 HarfBuzz 系 bans）。

**改之前必须在 PR 里写明理由**（这三类会影响所有人和 CI）：
- `docs/verify/*.verify.md` 加条目 → 必须同时加测试并跑 `bash tools/check-verify-manifest.sh --bless`
- `.github/workflows/*` → 必须说明为什么本地 `make gates` 覆盖不到
- `tools/` 下的门禁脚本 → 必须配一条"负控制"（故意造违规，证明它真能红）

**并行开发时**（多人/多 agent 同树）：
- 只用自己的 `CARGO_TARGET_DIR=target/<你的名字>`，避免抢 `target/` 排他锁
- 只对自己独占区跑 `rustfmt <具体文件>`；**不要**跑 `cargo fmt --all`（它写别人的文件）
- 报"绿"时必须绑定 commit：`git rev-parse --short HEAD` + `make gates` 输出一起贴

**永远不要**：
- 为了让测试变绿而改断言或放宽阈值（改阈值需 ADR，见 `docs/adr/0012`）
- 新增输出形态或文档节点类型（M2 前冻结，见开发文档 §25；**插件运行期导出不算"新增输出形态"**，
  它不进 `Registry`/`ExporterId`，见 01-api 的 STD-A09 澄清）
- 为了让 HarfBuzz 跑起来而把浮点引进 `line/`/`page/`（那是把 ADR-0002 换掉了，不是"适配"）
- 让插件拿到 `&mut Tree` / `&mut Node` / `*mut Node`（H4）
- **跑 `git clean -fd` / `git checkout -- .` / `git reset --hard`** —— 会毁掉别人未提交的工作
  （真的发生过：一次 `git clean -fd` 抹掉了另一个 agent 的两个未跟踪文件）
- **`git add -A` / `git add .`** —— 会卷进别人在途的文件
  （真的发生过：被 presubmit 钩子拦下，一次扫进 7 个 owner 区）
- **树外副本共用 `CARGO_TARGET_DIR`** —— cargo 的 metadata hash 不含源路径，
  隔离副本里改坏的 rlib 会**覆盖主仓同名产物**，让主仓"假红"
  （真的发生过：一次负控制让主仓在无关测试上假红，`cargo clean -p` 后才恢复）
- **直接 `sed` 仓库源码做实验** —— 并行 `git add` 会把你的临时改动扫进 index
  （真的发生过：一个 agent 把 `const WIDOW_LINES = 2` 临时改成 0，被别人 commit 走了；
  正确做法是 `mktemp` 拷贝一份改，或开独立 worktree）

## 多人协同（并行开发硬规则）

> 本节把四起**真实发生的事故**固化成规则。操作细则见 `docs/dev/parallel-dev.md`（脚本到底怎么跑）
> 与 `docs/dev/collaboration-checklist.md`（新人第一天照做）；仓库侧设置见 `docs/dev/github-setup.md`。
>
> 事故清单：**E1** `git clean -fd` 抹掉别人未提交的未跟踪文件；
> **E2** 直接用 `sed` 改仓库源码做实验，被并行 `git add` 扫进 index；
> **E3** `git add -A` 几乎把两个 worker 的在途文件一起提交（被 presubmit 拦下，一次跨 7 个 owner 区）；
> **E4** 门禁结论受别人 WIP 影响——"我绿了"不含信息量。

### 并行开发时（一条事故一条硬规则）

| # | 事故 | 硬规则 | 替代做法（照抄即可） |
|---|---|---|---|
| **R1** | E1 未跟踪文件被 `git clean -fd` 抹掉 | **禁止** `git clean -fd` / `git checkout -- .` / `git reset --hard` | 清自己的产物：`rm -rf target/<你的名字>/ out/<你的名字>/`。撤自己的改动：`git restore --source=HEAD -- <只有你的路径>`。index 脏了：`git reset <路径>`（**不带 `--hard`**，只动 index、工作区原样保留——实测见 checklist §6.2） |
| **R2** | E2 `sed` 实验改动被扫进 index | **禁止**在仓库树里做实验性改动 | 实验一律进 `mktemp` 快照或独立 worktree：<br>`T=$(mktemp -d) && git archive HEAD \| tar -x -C "$T"` → 在 `$T` 里随便改<br>或 `bash scripts/worker.sh init <你的名字>`，进 `../matia-wt/<你的名字>` 改 |
| **R3** | E3 `git add -A` 卷进别人的在途文件 | **禁止** `git add -A` / `git add .` | 显式列路径：`git add <你的文件> <你的文件>`。提交前先 `bash scripts/precommit.sh` 看分域结果。收口混装只允许 integrator 用 `MATIA_ALLOW_MIXED=1` |
| **R4** | E4 "我绿了"不含信息量 | **禁止**报绿不带 commit | 只认 `bash scripts/worker.sh gate <你的名字>` 打出的收据：<br>`GREEN  commit=<sha>  worker=<name>  gates=17/17  13s  clean`<br>贴不出 commit= 的"绿"不作数 |

**为什么 R1 是"禁止"而不是"小心"**：`git clean -fd` 删掉的、**从未被 staged 过的**文件，用 git 找不回来
（实测：`git fsck --lost-found` 输出为空）。只有曾经进过 index 的 blob 才能从
`.git/lost-found/other/<sha>` 捞出原文。所以 R1 的代价是**不可逆**的，不是"手滑重来一次"。

**R3 的机械化程度必须说清**（别以为钩子兜住了）：`scripts/precommit.sh` 的混装守卫按 **owner 域**判定，
同一域内两个 worker 的在途文件**不会被拦**——实测 `line/mod.rs` + `page/mod.rs` 都归 `D-P 排版`，
钩子的结论是"✅ 提交只含 1 个 owner 区"。所以 R3 最终靠你自己显式列路径。

**R4 的机械化程度**：`worker.sh gate` 会在收据里绑 commit，但**没有任何东西强迫你用它**，
且 CI 的 `gates` job 只跑 `make gates` 17 步里的 5 步（详见 `docs/dev/github-setup.md` §4）。
所以"绿"目前仍是**本机自证 + 人工核对**。

**收尾：写完自动提交**（每个人每次交付都走这条）

```bash
bash scripts/autocommit.sh "<提交信息>" <你改的路径1> [<路径2> ...]
# 显式暂存 → presubmit → 提交 → push origin/main；失败自动撤回暂存
# 跨域混装默认被拦；integrator 收口时加 MATIA_ALLOW_MIXED=1
```

**开工前一次性的两件事**（不做，上面四条全部失效）：

```bash
bash scripts/precommit.sh --install          # 装 pre-commit 钩子（每台机器一次）
bash scripts/worker.sh init <你的名字>        # 建自己的 worktree + 独立 target
```
