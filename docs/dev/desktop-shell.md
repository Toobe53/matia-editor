# 桌面壳 v0（T-024）：架构决策与实测

> **⚠️ 2026-12-14：本文件描述的 egui 桌面壳已冻结（`c989f26`），不再作为目标架构。**
> v2 的 UI 壳是 Flutter 单壳（ADR-0025），规格见 `docs/dev/flutter-shell-spec.md`。
> 本文件保留的价值：v1 壳的**行为基准**（打开→看排版→导出 PDF、五区布局、命令面板、无头截图与 smoke 装置），
> 以及"内核 → 壳"的数据流实测（整页光栅 13.8 ms、三产物同源、壳与 CLI 导出逐字节相同），这些是迁移的验收对照。

> 版本：2026-12-12　状态：**v0 可运行**（打开 → 看排版 → 导出 PDF）
> 代码：`crates/matia-desktop/`（新 crate，约 2.0k 行含测试）
> 依据：`docs/dev/product-boundary.md` §2（GUI 规格）、`docs/dev/engine-capability-spec.md` §6（接口契约）
> 交叉：[`reality-check-2026-12-12.md`](reality-check-2026-12-12.md)、[`parallel-dev.md`](parallel-dev.md)

---

## 0. 一页速查

| 项 | 结论 | 证据 |
|---|---|---|
| 能做什么 | 打开 `.mta` → 看到**真排版**（2 页 / 1568 字形）→ 导出 PDF | §5 `--smoke-test` 实测输出 |
| 界面 | 5 个区域（R1–R5）全部落地 | §3 |
| 光栅化 | **复用引擎 `raster::Renderer`**，壳里 0 行三角化 | §2.1 |
| 无头自检 | `--smoke-test` 断言 6 条 + 出 PNG，`exit 0` | §5.1 |
| 真窗口 | `cargo run -p matia-desktop` 可起窗；`--shot` 自动截图后关窗 | §5.2 |
| 导出 | 与 CLI **逐字节相同**的 PDF（同一 `Registry::export`） | §5.3 |
| 依赖 | eframe/egui **0.34.3**（不是最新 0.38）；理由见 §6 | `crates/matia-desktop/Cargo.toml` |
| 没做 | 编辑、hit_test、光标/选区、多窗口、RTL 排布 | §7 |

---

## 1. 为什么这一版能成立（相对 `product-boundary.md` §2.3 的更新）

§2.3 当时给的判断是「方案 A 要新写光栅化器（8–12 人周）→ 推荐方案 B（egui 字形 mesh + lyon）」。
**这个判断已被 TD-22 推翻**：`crates/matia-core/src/raster.rs` 已经有光栅化器
（867 行，覆盖率抗锯齿 + `(gid,size)` 位图缓存），A-10 首页实测 **9.85% 墨像素、13.8 ms/页**（release）。

于是 v0 的选择是 **A 的现成形态**：

```
LayoutResult ──raster::Renderer::rasterize(页, 宽, 高)──> RasterImage.gray
             ──to_rgba8()──────────────────────────────> Vec<u8> (RGBA8)
             ──egui::ColorImage::from_rgba_unmultiplied──> TextureHandle
             ──painter.image(tex, page_rect, …)─────────> 屏幕
```

**不需要** mesh / lyon / GPU 三角化 / 字形图集 / 子像素定位。代价与收益：

| 项 | 方案 A（本版，像素） | 方案 B（mesh，§2.3 原推荐） |
|---|---|---|
| 新增代码 | **0 行**三角化（引擎已有） | lyon + 图集 + hit_test（~3 人周） |
| 缩放 | 换分辨率**重光栅化**（≈14 ms/页） | 重画 mesh，不重排 |
| 三端一致 | 天然（三端同一光栅化器） | 需自建 pdftoppm 比对装置 |
| 命中测试 | `RasterImage::page_to_px` 已给 L2→L3 唯一出口 | 自己算 |
| 缺点 | 每次缩放/滚动要重光栅化（无局部重绘） | 无 |

v0 选 A 的理由：**这一步的目的是把引擎变成产品，不是把渲染栈重写一遍**。
方案 B 的收益（无重光栅化）在 2 页文档上量不出来；等 M2 真上了滚动/编辑，
再用 `product-boundary.md` §4.4 的 pixel-diff 装置去比较（那时才有可比对象）。

> 记录一条反向证据：本版**每次翻页/缩放都整页重光栅化**，dev 构建 18–27 ms/页。
> 若 M2 要做到「翻页 ≤16 ms」，要么用 release（13.8 ms/页已够），要么引入页级缓存
> （现在只有 `(页,宽,高)` 三键缓存一张纹理，翻回上一页会重算）。

---

## 2. 分层（谁调谁）

```
main.rs        命令行 → open_document() / run_window()
 ├─ mtafile.rs .mta 容器（STORE zip）+ manifest 特性门 + Tree 解码
 ├─ engine.rs  ShellEngine：唯一调用 matia-core 的地方
 │              Renderer::new/layout/rasterize · Registry::export(Pdf)
 │              facade::{LayoutEngine,DocumentCodec} 的默认实现
 ├─ app.rs     5 个区域（R1–R5），**唯一**界面代码
 ├─ headless.rs egui::FullOutput → CPU 三角形填充 → RGBA8（无头自检用）
 ├─ pngout.rs  RGBA8 → PNG（截图产物）
 └─ smoke.rs   --smoke-test 的 6 条断言 + 报告
```

三条纪律：

1. **引擎只在 `engine.rs` 出现**：`app.rs` 不 `use matia_core::…`（`PageSetup` 与 `budget` 除外，
   那两个是纯数据类型/常量）。换引擎实现只改一个文件。
2. **`app.rs::MatiaApp::draw(&mut Ui)` 是唯一界面代码**：窗口（`eframe::App::ui`）与无头
   （`Context::run_ui`）都调它，所以无头 PNG 与窗口截图是同一份界面（§5.4 两张图对比）。
3. **浮点只在 UI 边界**：`DragValue` 的 f32 经 `length_from_pt()` 一次性落到 1/1000pt 定点（ADR-0002）。

### 2.1 同进程直调，不走 FFI

`product-boundary.md` §2.1 已定；本版验证了这条是对的：`matia-ffi` 的 `matia_acquire_frame`
是给非 Rust 壳的，桌面壳走 FFI 只会多一层 `FrameView` 生命周期管理（借用/归还/跨线程）。
桌面壳直接 `Renderer::rasterize(...)` 拿 `RasterImage`（值类型，无借用），零风险。

---

## 3. 五个区域各做了什么

| # | 区域 | 实现 | 数据来源（符号级） | v0 边界 |
|---|---|---|---|---|
| **R1** | 顶栏 | 文件/编辑/插入三个 `menu_button`（条数 = `GROUPS` 的 18/16/26），打开/导出 PDF/翻页/缩放滑杆/五语言下拉/命令面板 | `matia_presenter::commands::registry()` + `matia_i18n::t(lang, cmd.title_key)`；按钮文案用 `file.open` / `file.export.pdf` | 命令 **id 仍是占位**（`file.cmd00`），菜单项按 `add_enabled(false)` 画成禁用 + 悬停说明「S-01 未补规格」。**不假装能用** |
| **R2** | 左栏大纲 | 标题列表（可点跳页），当前页高亮，底部「标题 N 条」 | `Tree.nodes`（`kind=="Heading"`）+ `LayoutResult.pages[].blocks[].id` 反查页码 | 只有一级（`Node` 无 `level`，S-08）；层级树要等 props 通道 |
| **R3** | 中央画布 | 整页等比缩放居中、纸影、滚轮翻页、拖拽平移、←/→/PgUp/PgDn 翻页、缩放/窗口变化**重光栅化** | `raster::Renderer::rasterize` → `to_rgba8` → `ColorImage` → `TextureHandle` | 无光标/选区（需 `hit_test`，全仓 0 行，S-02）；无局部重绘（整页重算） |
| **R4** | 右栏属性 | 页边距/正文字号/标题字号/行距（‰）四个 `DragValue` + 重新排版/重置；显示排版耗时与预算判定 | `PageSetup` + `LayoutEngine::validate_setup`（非法参数保住旧版面，只报 MT-2002） | 块级属性（字号/缩进 per block）需 props 通道（TD-13），M2 |
| **R5** | 底栏状态 | `第 p/n 页 · 页码 p/n · 字形 N · 上次排版 X ms（Y ms/页 · 预算 30 ms · 判定）· 字体文件名 · 正文 Z pt · 缩放 W%` | `pages.len()` / `glyph_count` / `Instant` 差值 / `budget::check(PAGE_LAYOUT, per_page)` | 字体**家族名**未解析（无 name 表读取）→ 先显示文件名，这是诚实降级 |

**预算口径**（踩过一次）：`PAGE_LAYOUT` 是**每页** 30 ms。R4 一开始用整份文档耗时去比，
2 页 55 ms 直接判「超预算」——是假红。现在两处都先除页数（`product-boundary.md` §0 的
「口径警告」同一条纪律）。

---

## 4. 无头自检怎么工作（`--smoke-test`）

```
① mtafile::open            容器 + 特性门(MT-1005) + 解码
② ShellEngine::new         校验 + 排版（计时）
③ rasterize(0, 1024, 1448) 引擎侧光栅化 → ink_pixels(16)
④ egui::Context::run_ui ×3 同一份 draw() → FullOutput
⑤ FramePainter::paint      CPU 三角形填充 → RGBA8 → PNG
⑥ 断言 6 条               失败**不 panic**，全部收集后一起打印，exit 1
```

### 4.1 为什么自己写 CPU 光栅化器（`headless.rs`）

窗口截图要真实图形上下文；CI/SSH 里可能没有。自检挂在「起不了窗」上，是拿产品无关的
原因判产品红。所以 `headless.rs` 把**同一帧**在 CPU 上画出来：

| 窗口路径 | 无头路径 |
|---|---|
| `eframe::App::ui(&mut Ui)` → glow(GPU) → 屏幕 | `Context::run_ui` → `tessellate` → 三角形填充 → PNG |

实现边界（诚实清单）：只画 `Primitive::Mesh`（`Callback` 跳过，本壳没用）；纹理采样**最近邻**
（egui 的 UV 是 1:1，双线性只会糊字）；混合是预乘 over `dst = src + dst×(1−src.a)`，
与 glow 后端 shader 逐字等价；单视口、只做矩形裁剪。

### 4.2 六条断言

| # | 断言 | 判据 | 失败说明 |
|---|---|---|---|
| 1 | `pages > 0` | 2 | 打开成功但没排出来 |
| 2 | `glyphs > 0` | 1568 | 排出来是白纸 |
| 3 | 引擎光栅 `ink(>16) > 0` 且比例 > 0.1% | 122,065 / 8.23% | 光栅化没落墨 |
| 4 | R3 画布纹理 `ink > 0` | 42,771 | 贴上去的是白纸（纹理链路断） |
| 5 | 五区域都画到 + 截图非白 > 0.5% | 5/5，69.20% | UI 没起来 |
| 6 | 状态栏文本含页数与字形数 | 含 `2` / `1568` | 状态栏在瞎写 |
| 7 | 导出存在 + `pdfinfo` 页数 == 打开时页数 | 105,263 B / 2 == 2 | 导出丢页 |

（3 与 4 是**两条独立采集**：前者证明引擎光栅化有墨，后者证明墨真的走到了 UI 纹理。）

---

## 5. 实测记录（2026-12-12，Apple M2 / macOS 26.3，dev 构建）

### 5.1 无头自检

```
$ cargo run -p matia-desktop -- --smoke-test --export /tmp/final.pdf
== Matia 桌面壳 无头自检 ==
doc     : bench/a10-minimal/book.mta （A-10 验收样张（只用段落与标题，故意不使用任何未支持特性））
pages    : 2
glyphs   : 1568
layout   : 41 ms（2 页）
raster   : 1024x1448 ink(>16)=122065 （8.23% 画布）
ui       : 1280x800 帧 3 张纹理 3 张
status   : 第 1/2 页 · 页码 1/2 · 字形 1568 · 上次排版 41 ms（20 ms/页 · 预算 30 ms · 预算内）· 字体 SourceHanSerifSC-Regular.otf · 正文 10.5 pt · 缩放 100%
regions  : R1=ok R2=ok R3=ok R4=ok R5=ok
ui ink   : 42771（R3 画布纹理，ink>16）
png      : "out/i1/smoke.png" 非白 69.20%（708641 像素）
export   : "/tmp/final.pdf" 105263 B，pdfinfo 页数 = 2（期望 2）
SMOKE PASS
```

`ink 122,065 / 1,482,752 = 8.23%`，与 `product-boundary.md` 记的 A-10 首屏 9.85% 同量级
（差在画布尺寸 1024×1448 vs 他们的取法，不是算法差异）。

> **计时不要当性能结论**：上面这次是 41 ms（20 ms/页，预算内）。同一台机器在**别的摊正在
> 并行跑 `make gates`** 时，同一条命令量到过 **74 ms（37 ms/页，超预算）**——状态栏如实写
> 「超预算」，但那是机器负载，不是壳变慢。所以：
> 1. 冒烟**不断言**耗时（只显示 + `budget::check` 判词），否则必然 flaky；
> 2. 要谈性能一律用 release + 空载，口径写清楚（`product-boundary.md` §0 的那条警告）。

### 5.2 真窗口

```
$ cargo run -p matia-desktop -- --shot --window-ms 4000 --screenshot out/i1/window.png
$ ls -l out/i1/window.png → 1,290,265 B（2560×1600，Retina 2×）
```

截图经 `ViewportCommand::Screenshot` → `Event::Screenshot` 取回，落地后自动关窗，exit 0。

### 5.3 导出与 CLI 逐字节相同（负控制）

```
$ cargo run -q -p matia-desktop -- --smoke-test --export /tmp/final.pdf
export   : "/tmp/final.pdf" 105263 B，pdfinfo 页数 = 2（期望 2）
$ cargo run -q -p matia-cli -- build bench/a10-minimal/book.mta -o /tmp/cli-final.pdf
已导出 /tmp/cli-final.pdf（2 页 / 18 块 / 1568 字形 / 105263 字节）
$ cmp /tmp/cli-final.pdf /tmp/final.pdf && echo SAME BYTES
SAME BYTES（壳 == CLI）
```

> 体积会动，且**不该由壳来断言**：同一天里这个 PDF 从 287,534 B 掉到 105,263 B，
> 是引擎侧 PDF 导出路径在改（ADR-0017 CFF 子集化 / Type0 路径，未提交）。
> 壳的断言只钉「页数 == 打开时页数」+「与 CLI 逐字节相同」，不钉体积 —— 体积归引擎。

这条比「页数对得上」更强：壳与 CLI 走同一份 `LayoutResult` + 同一个 `Registry::export`，
**产物逐字节相同**。也顺带证明 §6 的依赖选择没把导出路径带偏。

> 105,263 B 比 `product-boundary.md` S0-7 记的 2,290,182 B 小 20 倍，不是本文的改动：
> 同一棵树里 `matia-cli` 现在也出 105,263 B（见上面的 cmp）。原因是引擎侧在途的
> CFF 子集化（ADR-0017 / T-003，未提交）。**壳的导出体积跟着引擎走，壳不做二次加工**。

### 5.4 两张图对比（同一份界面代码）

| 文件 | 来源 | 分辨率 | 非白比例 |
|---|---|---|---|
| `out/i1/smoke.png` | 无头 CPU 光栅化 | 1280×800 | 69.20% |
| `out/i1/window.png` | 真窗口 + `Screenshot` | 2560×1600 | 见文件 |

肉眼对比：版式、文字、五个区域完全一致；差别只在窗口路径多了 Retina 缩放（2×）与
macOS 的窗口装饰。

---

## 6. 依赖决策（`deny.toml` 审查结论）

```toml
matia-core.workspace = true
matia-presenter.workspace = true
matia-i18n = { path = "../matia-i18n" }
skrifa = "0.50"                      # 必须与 matia-core 同版本线（Registry::export 的入参）
eframe = { version = "=0.34.3", default-features = false,
           features = ["glow", "default_fonts", "wayland", "x11"] }
png = "0.17"
```

三条硬约束把版本钉在 **0.34.3**（不是最新的 0.38.0）：

| 约束 | 事实 | 后果 |
|---|---|---|
| `rust-toolchain.toml` 钉 **1.92.0**（ADR-0003 §5，默认不改） | eframe 0.36+ 要 rustc **1.95** | 0.38 直接 `cargo build` 报 `rustc 1.92.0 is not supported` |
| `deny.toml [bans]` 禁 `harfrust`/`rustybuzz`/`swash`/`harfbuzz-rs`（ADR-0001） | eframe **0.35+ 的 epaint 依赖 harfrust** | 0.35–0.38 全部违反 ADR-0001 |
| eframe 默认后端是 **wgpu** | 默认 features 拉 `wgpu`+`naga`+`ash`+`egui-wgpu` | 用 `default-features = false` + `glow`（只要一块纹理），少 40+ 个 crate |

0.34.3 是「MSRV ≤ 1.92」且「不引 shaping 库」的**最高**版本。升版必须先改上面两条，各有 ADR。

`deny.toml` 的许可证白名单（MIT / Apache-2.0 / BSD-2 / BSD-3 / ISC / Unicode-3.0 / Zlib）
对新依赖树逐条核对结果见 §6.1；`[sources] unknown-registry/git = deny` 也满足（全部 crates.io）。

### 6.1 `deny.toml` 许可证审查（逐包核对，`cargo metadata` 实测）

实际构建图里新增的 21 个 crate，许可证全部命中白名单：

| crate | 版本 | license |
|---|---|---|
| eframe / egui / epaint / ecolor / emath / egui-winit / egui_glow | 0.34.3 | MIT OR Apache-2.0 |
| glow | 0.17.0 | MIT OR Apache-2.0 OR Zlib |
| glutin / winit | 0.32.3 / 0.30.13 | Apache-2.0 |
| glutin-winit | 0.5.0 | MIT |
| png | 0.18.1 | MIT OR Apache-2.0 |
| vello_cpu / vello_common | 0.0.6 | Apache-2.0 OR MIT |
| skrifa / read-fonts / font-types | 0.50.0 / 0.47.0 / 0.12.7 | MIT OR Apache-2.0 |
| image / self_cell / nohash-hasher / parking_lot | 0.25.10 / 1.3.0 / 0.2.0 / 0.12.5 | MIT/Apache（self_cell 另含 GPL-2.0-only 选项，取 Apache-2.0 分支） |

`[sources] unknown-registry/unknown-git = deny` 也满足：全部 crates.io。

**一条要留意的潜在红**（不是今天的问题，写在这里免得后人来查）：
`Cargo.lock` 里还解析出了 eframe **可选后端** wgpu 的链（`wgpu → naga 29.0.4 → hexf-parse 0.2.1`），
其中 `hexf-parse` 是 **CC0-1.0**，不在 `deny.toml` 的 allow 列表里。

- 实测它**不在构建图**：`cargo tree -p matia-desktop -e normal | grep -c wgpu|naga|hexf` = **0**，
  `target/i1/debug/deps/` 里也没有任何 `libnaga*/libwgpu*/libhexf*`（从未编译）。
- 但它**在解析图**里（可选依赖也进 lock）。所以：只要有人把 eframe 的 `wgpu` feature 打开，
  或者用「按整份 lock 审」的方式跑 `cargo deny check licenses`，就会红在 CC0-1.0 上。
- 处理建议（任选一）：① 维持 glow（现状）；② `deny.toml` 的 allow 加 `CC0-1.0` 并写明理由
  —— 那是 D-BUILD 的文件、需在 PR 里说明，本摊不动它。

### 6.2 新增依赖树与本仓库三条禁令的关系

- **不引 shaping 库**：`epaint 0.34.3` 用 `skrifa 0.40`（与 `matia-core` 的 `skrifa 0.50` 并存，
  两条 semver 线，互不干扰）+ `vello_cpu 0.0.6` 做几何；**没有** harfrust/rustybuzz/swash。
- **egui 只画界面文案，不画正文**（ADR-0003、`product-boundary.md` N-13）：页面文字一律
  走引擎光栅化后的像素；egui 的文本渲染只用于菜单/状态栏/大纲这些**壳层文案**。
  界面字体特意用文档同一个 `.otf`（`FontDefinitions` 里插到第一位）——egui 自带的
  Ubuntu-Light 不含 CJK，会画成一排豆腐块。
- **`unsafe` 禁令**：`main.rs` 顶部 `#![deny(unsafe_code)]`，全 crate 0 处 `unsafe`。

---

## 7. v0 明确不做（与 `product-boundary.md` §2.5 对齐）

| 不做 | 卡在哪 |
|---|---|
| 编辑文档（打字、删除） | 需 `hit_test`（全仓 0 行，S-02）+ `Patch` 接线，v1 |
| 光标/选区/IME | 同上；IME 还要 PRD 附录 F.4 的四条验收 |
| 增量重排 | `supports_incremental_relayout() == false`（引擎单 pass），M4 |
| 多窗口 / 会话恢复 | ADR-0010、M2 |
| RTL 界面排布（阿语） | 文案已能切 5 语言；方向翻转属 M2 |
| 命令面板真正执行命令 | 命令 id 是占位（`file.cmd00`），需 S-01 补规格 |
| 块级属性（字号/缩进 per block） | `Node` 无 props，TD-13 |
| 打印 / 导出 SVG/HTML 的界面入口 | M2；引擎侧 `Registry` 已有三个导出器，壳只接 PDF 一个 |

---

## 8. 壳对引擎的请求

见 [`engine-requests.md`](engine-requests.md)：4 条（R-01 容器层公开、R-02 `layout_tree`、
R-03 标题层级、R-04 状态栏文案键）。**一条都没等**——v0 全部用现有公开 API + 三段
本地补齐（zip 读取、block 下标映射、中文常量）绕过去了，每处都标了 `R-0x` 出处。

---

## 9. 验证收据（绑 commit）

```
commit      6c39331   （HEAD：docs(desktop): 补 §6.1 deny.toml 许可证逐包核对结果）
crate       matia-desktop 0.1.0（2664 行 / 19 条测试）
```

### 9.1 `make gates` = exit 0

**在哪跑的**：`git archive 6c39331 | tar -x -C $SNAP` 的**隔离快照**里，`CARGO_TARGET_DIR=/tmp/matia-i1-target`。
不开共享树 —— 因为共享工作树里同时有引擎那一摊的在途改动（`crates/matia-core/src/render/cff.rs` 等，
未提交），在共享树上跑出来的红绿都不含信息量（AGENTS.md R4 / E4）。

```
$ cd $SNAP && CARGO_TARGET_DIR=/tmp/matia-i1-target make gates; echo GATES_EXIT=$?
GATES_EXIT=0
静态规则检查：通过
死代码检查：0 个 pub fn 无生产调用者                ✅ 无死代码
清单条目 149 条，已实现测试 216 个，缺失 0 条        G5 通过
断言强度自检：221 个测试，221 个达标，0 个不达标      ✅
G5b 通过：149 条清单与锁文件一致                    ✅
G6 判定 PASS（18 页 / 547 行 / 禁则违规 0 / 文本层 true）
R1/R2/R3/R7/R8/G5b 六条负控制：全部「能红能绿，且红的是对的那一个」
```

### 9.2 单摊验证（共享树，当前状态）

| 命令 | 结果 |
|---|---|
| `cargo build -p matia-desktop` | 通过（3.1 s） |
| `cargo test -p matia-desktop` | **19 passed / 0 failed** |
| `cargo run -p matia-desktop -- --smoke-test` | **exit 0 / SMOKE PASS** |
| `cargo run -p matia-desktop -- --shot --screenshot out/i1/window.png` | **exit 0**，1,289,348 B PNG |
| `bash scripts/sample.sh` | **exit 0**（3 页 / 4848 字形 / 文本层 OK） |
| `cargo fmt --all --check` | 我的 crate **0 diff**；共享树里 3 个文件有 diff，全是引擎在途（`cff.rs`/`pdf.rs`/`tests/pdf_subset.rs`） |
| `cargo clippy --workspace --all-targets -- -D warnings` | 共享树**红**，但红在 `crates/matia-core/src/render/cff.rs:715` 与 `:1006`（`manual_range_contains`/`manual_range_patterns`），不在我的 crate；隔离快照里 clippy 是绿的 |
| `python3 tools/check-code-rules.py` | 共享树 12 项，**全是 `cff.rs` 的 R8 未登记**；我的 crate 39/39 已登记 |

> 「我绿了」的准确含义：**`matia-desktop` 这一摊在 6c39331 上绿**（隔离快照 17/17）。
> 共享树此刻整体红，原因是另一摊的未提交文件 —— 这是并行开发的既有状态，不是本摊引入的。

### 9.3 复算命令（照抄即可）

```bash
export CARGO_TARGET_DIR=target/i1
cargo build -p matia-desktop
cargo test  -p matia-desktop
cargo run   -p matia-desktop -- --smoke-test --export /tmp/x.pdf
cargo run   -p matia-desktop -- --smoke-test --window          # 顺带真开窗截图
cargo run   -p matia-desktop -- --shot --screenshot out/i1/window.png
cmp /tmp/x.pdf <(cargo run -q -p matia-cli -- build bench/a10-minimal/book.mta -o /tmp/y.pdf >/dev/null && cat /tmp/y.pdf)
```
