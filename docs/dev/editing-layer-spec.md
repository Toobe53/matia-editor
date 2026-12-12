# 编辑层规格（D-07 方案 A：引擎像素缓冲 + 自研 `hit_test`）

> **状态**：规格 + **全部任务完成（含可选的 T-E9）**。**2026-12-13 已完成：T-E1（`99f2bb2`）、
> T-E3（`5007284`）、T-E2（`b698828`）、T-E4（`8d430ed`）、T-E5（`bf097fd`）、T-E6（`61293b5`）、
> 编辑手感补齐（`398965a`）、T-E7（`a13659d`）、T-E9（`14f70e5`，edit/ 纳入 R1/R6 扫描）**。
> T-E7 已知残留：全量入口仍拷字体（需改 `layout_blocks` 公开签名，留 T-24）；`repaint_page`
> 局部重绘**已落地**（`4e375bb`：b1 改 1 字 debug 4.04ms / release 80µs，回退条件见 R-18）；
> 剪贴板系统层只做了事件层接线（真实窗口待人工确认）。
> **上位决定**：`Matia-开工决策台账.md:150`（D-07 = 方案 A）、验收判据在同文件 `:157`–`:161` 四条。
> **本文件同时关闭两份"不可派活"的规格缺口**：`product-boundary.md:641`（**S-02** `hit_test` 契约）、
> `product-boundary.md:643`（**S-04** 增量重排 dirty 契约）。派工前读 §6 的所有权表。
>
> **数据基线**（复核命令见 §7）：`crates/matia-desktop` 19 条测试 / 2664 行（`desktop-shell.md:311`）；
> `crates/matia-core/src/layout.rs` 769 行；egui/eframe **钉 0.34.3**（`crates/matia-desktop/Cargo.toml:25`）。
>
> **一条纪律（写在最前）**：本文件的每条结论都带 `文件:行`。**没有行号的句子就是需求，不是事实**——
> 需求用 `需先补规格：缺 XXX` 标出（§6.6）。

---

## 0. 一页速查：这份规格要解决的 6 个真问题

| # | 问题 | 今天的真实状态 | 结论落在 |
|---|---|---|---|
| 1 | 点击 → 字节偏移做不到 | `GlyphBox` 只有 `ch: char`，**没有簇字节区间**（`layout.rs:162`–`175`）；簇区间只活在 `line::Token`（`line/mod.rs:146`/`:148`）里，`place_line` 落点时就丢了（`build.rs:556`–`566`） | **§2.1 + §6 任务 T-E1**：`GlyphBox` 必须加 `cluster_start/cluster_end`，这是**所有人的前置** |
| 2 | 三层坐标各自为政 | `page_point` 只有一个方向（L1→L2，`layout.rs:273`）；L2→L3 只有 `RasterImage::page_to_px`（`raster.rs:90`）；**反向（L3→L1）全仓 0 行** | §1：给出三层正向/反向签名 + 整数换算 + 对拍测试 |
| 3 | `NodeId` 从哪来 | `LayoutResult` 只有 `BlockId(u32)`（`layout.rs:194`）；`Node.id` 是 `String`（`doc/mod.rs:12`）。**`hit_test` 的三参数签名不可能自己产出 `node_id`** | §2.2：拆成 `hit_test`（纯几何）+ `DocMap`（块↔节点↔字节），`hit_test_doc` 是合成入口 |
| 4 | 块文本 ≠ 节点文本 | `paragraphs_indexed` 会把**空文本父节点**的直接子节点用 `' '` 拼成块文本（`layout.rs:351`–`361`）。在拼接块上按字节写 `parent.text` 会把子节点文本**整段吃掉** | §3.4：`DocMap` 的 `TextSpan` + 分隔符不可落光标规则 + 重建自证 |
| 5 | IME 没人接 | egui 只给 `Event::Ime(ImeEvent::{Preedit,Commit,…})`（`egui-0.34.3/src/data/input.rs:604`–`616`）与 `PlatformOutput.ime`（`output.rs:126`），**预编辑串的绘制只有 `TextEdit` 自己内部做**（`text_edit/builder.rs:874`–`879`） | §4：`output.ime` 锚候选窗（**它同时是 IME 的开关**，`egui-winit/src/lib.rs:1105`）+ 自己画预编辑串 + 引擎断行判据 |
| 6 | 打字就全量重排 | `ShellEngine::relayout` 全量（`engine.rs:100`–`126`），`supports_incremental_relayout() == false`（`facade.rs`），且每次重建 `ShapeFont` 会**拷 10.4 MB 字体字节**（`build.rs:189`–`196`） | §5：`LayoutCache` + 每块 `PageCursor` 检查点 + 收敛判据 + 与全量结果 `assert_eq!` |

**一句话结论**：方案 A 的可行性与"引擎给像素"无关，**卡在 §2.1 那一个字段**。字段不通，
`hit_test` 只能返回 `(line, glyph_index)` 而返回不了字节偏移——那样连"复制得到源文本"
（D-07 判据 3）都做不到。

---

## 1. 坐标系（三层，不许混）

### 1.1 三层定义（与 `docs/dev/coordinate-contract.md:8`–`:17` 对齐，只补 L3 的权威来源）

| 层 | 名称 | 原点 | y 方向 | 单位 / 载体 | 谁产生 | 谁消费 |
|---|---|---|---|---|---|---|
| **L1** | 排版坐标 | **版心左上角** | **向下** | `Length(i32)`，1/1000 pt（`geom.rs:12`） | `layout`（`layout.rs:160`–`233`） | 命中测试、选区、光标 |
| **L2** | 页面坐标 | 纸张左上角 | **向下** | `f64` pt，**只出现在 `page_point` 的返回值里**（`layout.rs:273`） | `layout::page_point` | `raster`、`render/*` |
| **L3** | 像素坐标（画布） | **画布左上角**（= `RasterImage` 的 `(0,0)`） | **向下** | `i32` px（本规格新增 `Px`） | `RasterImage::page_to_px`（`raster.rs:90`–`96`） | 壳（egui 贴图 + 指针事件） |

三条铁律（照抄并**加了一条**）：

1. `layout` 只输出 L1/L2（`coordinate-contract.md:15`）；
2. 唯一允许把 y 翻成"向上"的地方是 `render/pdf.rs::to_pdf_space`（同上 `:16`）；R6 门禁扫 `render/` 的 `h -`（`tools/check-code-rules.py:423`–`436`）；
3. **新增**：**L3 的原点由 `RasterImage` 决定，不是由 egui 的 `Rect` 决定**。`RasterImage` 里纸张等比居中，
   纸外是白（`raster.rs:66`–`83`、`:201`–`:203`），所以画布不等于纸张——`.5 px` 级的 letterbox 必须由
   `origin_x/origin_y` 吃掉，**不许**在壳里"按 `Rect` 比例反推"。

### 1.2 类型定义（新模块 `crates/matia-core/src/edit/`，`matia-core` 内新增 `pub mod edit;`）

```rust
/// L3 像素：画布坐标。原点 = 画布左上，y 向下，1 单位 = 1 个 `RasterImage` 像素。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Px(pub i32);

/// 二维点（与需求书里的 `Point2<Px>` 同名同形）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Point2<T> {
    pub x: T,
    pub y: T,
}

/// 一帧的 L2→L3 映射。**必须**由当帧 `RasterImage` 构造，不许调用方自己算。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewMap {
    /// 每 pt 占多少画布像素 × 1000（整数）。来源：`round(RasterImage::scale * 1000.0)`
    /// （`raster.rs:78`）。A4@约 1.34 px/pt ≈ 1340。
    pub zoom_milli: i32,
    /// 纸张左上角在画布中的像素位置。来源：`round(RasterImage::origin_x/origin_y)`
    /// （`raster.rs:80`–`:82`）。画布与纸张等比时通常是 `(0,0)`，四舍五入误差 ≤0.5 px。
    pub origin: Point2<Px>,
}

impl ViewMap {
    /// **唯一**构造入口：只从 `raster::RasterImage` 来，杜绝壳自己算 scale。
    pub fn from_raster(img: &crate::raster::RasterImage) -> Self;
    /// 缩放的 permille 反查（供日志/断言，不参与换算）。
    pub fn zoom_permille(self) -> i32;
}
```

### 1.3 逐层换算函数（签名级）

```rust
// ── L1 → L2（已存在，不许改写）────────────────────────────────────────────
pub fn page_point(res: &LayoutResult, x: Length, baseline: Length) -> (f64, f64);   // layout.rs:273

// ── L2 → L3（已存在，命中测试也走这里 —— raster.rs:86 的原文要求）──────────
impl RasterImage {
    pub fn page_to_px(&self, res: &LayoutResult, x: Length, baseline: Length) -> (f64, f64); // raster.rs:90
}

// ── L1 → L3（新增，纯整数；生产绘制与断言共用）─────────────────────────────
/// `px = origin + (margin + x) * zoom_milli / 1_000_000`   （x 是 1/1000 pt）
/// **整数实现**：`page_point` 的公式是 `L2 = margin + L1`（layout.rs:273–276），
/// 这里用它的整数等价式 `margin.milli() + x.milli()`，不引 f64（§1.6 的整数判据）。
/// **禁止**任何 `page_height − y`。
///
/// 为什么不是"调 `page_point` 拿 f64 再乘"：`edit/` 在 `matia-core` 内，一旦出现 f64
/// 就破了"长度只走定点"的纪律（ADR-0002 / AGENTS.md H2 的同类规则）；
/// 而"与 `page_point` 等价"这件事**由测试证明**（§1.6 第 1 条），不靠"调了同一个函数"。
pub fn layout_to_px(res: &LayoutResult, p: Point2<Length>, vm: ViewMap) -> Point2<Px>;

// ── L3 → L1（新增；全仓第一个反向换算）────────────────────────────────────
/// `layout_x = round((px.x - origin.x) * 1_000_000 / zoom_milli) - margin.milli()`
/// 返回 1/1000 pt。**只走整数**：`i64` 中间量，除数为正时用"四舍五入"（+半格/取整），
/// 与 `geom.rs` 的定点纪律（ADR-0002）一致；`zoom_milli <= 0` 返回 `None`（防御，不 panic，H1）。
pub fn px_to_layout(res: &LayoutResult, p: Point2<Px>, vm: ViewMap) -> Option<Point2<Length>>;
```

**为什么"反向"必须被允许存在**：`coordinate-contract.md:15` 只规定了 `layout` 的输出方向；
命中测试的输入天然是反的。**允许它的条件**是它必须是 `page_point` 的**数学逆**，并有对拍测试把这件事钉住，
而不是再造一套约定（这正是 `coordinate-contract.md` 开头那段"三个渲染器各写一次 `h - y`"的病根）。

### 1.4 谁是哪一层的输入/输出（`hit_test` 的坐标口径）

```text
egui 指针 (逻辑点)                     ← 壳
   │  CanvasMap::screen_to_canvas()   ← 壳内唯一的正/反比例映射（§1.5）
   ▼
L3 画布像素 Point2<Px>                 ← hit_test 的**输入**
   │  px_to_layout(res, p, vm)
   ▼
L1 版心坐标（整数 1/1000 pt）           ← hit_test 的**内部**表示；比较全在这一层做
   │  查 Block / Line / 簇区间
   ▼
(BlockId, 行号, 簇字节区间) → Hit       ← hit_test 的**输出**（不再是坐标）
```

**硬规则**：

- `hit_test` 的输入**只能是** L3；输出**不含任何坐标**（只有 id/行号/字节偏移/左右半）。
- `caret_rect` / `selection_rects` 的输出是 L3（`RectPx`），壳负责 L3→egui 逻辑点。
- **没有任何一层出现"页高减 y"**。y 从 L1 到 L3 一路向下。R6 的同类规则应扩到 `edit/`
  （见 §6 任务 T-E9 的可选项）。

### 1.5 壳侧的 `CanvasMap`（`crates/matia-desktop/src/edit_view.rs`，唯一比例映射）

```rust
/// 画布 ↔ egui 逻辑点的唯一映射。两个方向都在这里，别处不许再乘除。
pub(crate) struct CanvasMap {
    /// 贴图目标矩形（= 纸张在屏幕上占的矩形，见 `app.rs:578`–`591`）
    pub(crate) page_rect: egui::Rect,
    /// 画布尺寸（= `RasterImage.width/height`，见 `app.rs:547`–`548`）
    pub(crate) canvas: (u32, u32),
}

impl CanvasMap {
    /// `screen = page_rect.min + canvas_px * (page_rect.size() / canvas_size)`
    pub(crate) fn canvas_to_screen(&self, p: Point2<Px>) -> egui::Pos2;
    /// 逆映射：`canvas_px = (screen - page_rect.min) * (canvas_size / page_rect.size())`
    pub(crate) fn screen_to_canvas(&self, p: egui::Pos2) -> Point2<Px>;
    /// 光标矩形（L3）→ egui 矩形（含 1 物理像素最小宽度）
    pub(crate) fn rect_px(&self, r: RectPx) -> egui::Rect;
}
```

**为什么这个映射一定是"矩形比例"而不是 `pixels_per_point`**：`app.rs:547`–`548` 让
`tw = pw * display * ppp`、`page_rect` 宽度 = `pw * display`，两者只差一个 `ppp` 常数；
用 `page_rect.size()/canvas` 比例同时吃掉 `ppp` 与**纹理尺寸四舍五入**（`tw/th` 是 `round` 过的，
所以 `RasterImage.scale` 与 `display*ppp` 可能差 ≤0.5 px/pt 的千分之一）。
`zoom_milli` 必须取自 `RasterImage.scale`（§1.2），**不许**取自 `display`——否则命中与像素错开半像素。

### 1.6 验收（机器可检）

| 判据 | 命令 / 断言 |
|---|---|
| 反向换算是 `page_point` 的逆 | `cargo test -p matia-core test_px_to_layout_inverts_page_point`：对样张前 10 页每页取 100 个 `(x,baseline)`，`layout→px→layout` 误差 ≤1 毫点；且 `page_point` 与 `layout_to_px/zoom` 的差 ≤0.01 pt（与 `coordinate-contract.md:31` 同口径） |
| 整数纪律 | `grep -n 'f32\|f64' crates/matia-core/src/edit/` → **0 命中**（`edit/` 不进 R1 扫描目录，但按 `shape/` 的先例（AGENTS.md H2 补充段）自加这条） |
| 无 y 翻转 | `grep -n 'height -\|- y\b' crates/matia-core/src/edit/ crates/matia-desktop/src/edit_view.rs` → 0 命中（负控制：在 `edit.rs` 里写 `let _ = size.y - p.y;` 后门禁必须红，列入 T-E9） |
| 缩放单调 | `test_px_to_layout_monotone_in_zoom`：同一 L1 点，`zoom_milli ∈ {500,750,1000,1340,2000,3000}` 时反查回来的字节偏移**完全相同** |

---

## 2. `hit_test`（点击 → 字节偏移）

### 2.1 前置：`GlyphBox` 必须携带簇区间（**这是全仓唯一的硬阻塞**）

**今天的事实**：`GlyphBox` 的字段是 `{gid, ch, x, baseline, advance, size}`（`layout.rs:162`–`175`），
`ch` 是**簇首字符**；`place_line` 构造它时把 `tok.cluster_start/cluster_end` 丢掉了（`build.rs:556`–`566`，
token 里明明有这两个字段：`line/mod.rs:146`/`:148`）。

**为什么不能"事后用 `ch` 反查"**（三条，任何一条都足以否决）：

1. 一个簇可以是**一个字形覆盖多个码点**（`fi`/`ffi`：`line/mod.rs:111`–`120`）→ `ch` 只能给首字符；
2. `tokenize` 对**字体缺字**的字符不产 token（`build.rs:259`–`261` 的 `measure` 返回 `None`；
   `tokenize_items` 内部跳过）→ 文本里有字节、字形里没有对应位置，反查必然错位；
3. 一个簇可以是**多个字形**（阿语 `لا` = 5 字形同簇，`line/mod.rs:113`）→ 字形数 > 簇数，
   按 `ch` 逐字形匹配会把同一簇算 5 次。

**改法（任务 T-E1）**：

```rust
// crates/matia-core/src/layout.rs:162（GlyphBox） 追加两个字段
pub struct GlyphBox {
    // … 既有 6 个字段不动（顺序也不动，减小 diff）…
    /// 本字形所属**簇**在**块文本**中的字节起点（含）。块文本 = `paragraphs_indexed`
    /// 的第 3 项（`layout.rs:342`），不是 `Node.text`——两者在聚合块上不同（§3.4）。
    pub cluster_start: u32,
    /// 簇的字节终点（不含）。**不变量**：`cluster_start < cluster_end`，且两端都是
    /// 块文本的 UTF-8 字符边界（由 `Token` 构造保证，`line/mod.rs:243`–`244`、`:324`–`:325`）。
    pub cluster_end: u32,
}

// crates/matia-core/src/layout.rs:199（Block） 追加纵向度量（选择高亮与命中纵向带都要用）
pub struct Block {
    // … 既有 5 个字段不动 …
    /// 该块字号的 hhea ascent（1/1000 pt）。来源 `KindMetrics`（`build.rs:234`–`242`）。
    pub ascent: Length,
    /// 该块字号的 hhea descent（正数，1/1000 pt）。
    pub descent: Length,
    /// 该块的行距（`line_pitch`，`layout.rs:403`）。Up/Down 与行带推算用。
    pub pitch: Length,
}
```

**为什么加 `Block` 三字段而不是让调用方再拿字体算**：`hit_test` 的输入签名里**没有字体**
（§2.2），没有 ascent/descent 就无法把"点击的 y"归到某一行（今天只能拿相邻 baseline 的中点凑，
遇到块首/块尾与段后距就必然猜错）。`KindMetrics` 在 pass 2 里已经现成（`build.rs:43`—`BuiltBlock`
持有它），落到 `Block` 上零额外计算，只是把已有数据穿出去。

**构造点只有 3 处**（已 `grep` 实算，`crates/` 全仓）：

| 构造点 | 文件:行 | 说明 |
|---|---|---|
| `GlyphBox` | `layout/build.rs:556` | 唯一生产构造（`place_line`），补两行 `cluster_start: tok.cluster_start as u32` |
| `Block` | `layout/stack.rs:321` | 唯一生产构造（`close_fragment`），从 `Fragment` 取（`Fragment` 需加 3 字段，`stack.rs:304`–`315`） |
| 测试内的字面量构造 | `layout/build.rs` 的 `tests`（`ch: '基'` 等，`:744`–`:753`） + `layout/stack.rs` 无 | 编译期会报错，逐个补 `..Default::default()` 不可用（`GlyphBox` 无 Default）→ 直接补字段 |

### 2.2 签名（保留需求书给的形状，但**必须**补一个 `DocMap`）

```rust
// ── 纯几何层（无字体、无 Tree、无 NodeId）────────────────────────────────
/// 命中结果。**不含坐标**，只含 id 与字节偏移（§1.4）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// 命中的块（`LayoutResult` 的稳定 id；`BlockId.0` = `paragraphs_indexed` 的位置，见 `layout.rs:333`–`334`）
    pub block: BlockId,
    /// 跨页片段号（`Block::fragment`，`layout.rs:203`）
    pub fragment: u16,
    /// **块内**行号，0 基，**跨片段累计**（不是片段内相对行号，证明见 §2.4-e）。
    /// 几何层用 `u32`；合成层 `HitTestResult.line_index` 用 `usize`（与需求书签名一致，
    /// 转换点只有 `hit_test_doc` 里一次 `as usize`）。
    pub line_index: u32,
    /// **块文本**的 UTF-8 字节偏移（§2.1 定义）。等于行末时表示"行末之后"。
    pub byte_offset: u32,
    /// 落在簇的左半（true）还是右半（false）——决定插入点在该簇字节区间的前端还是后端
    pub before: bool,
}

/// 需求书给定的入口（`Matia-开工决策台账.md` 之外、见 `product-boundary.md:245` 的草案）。
/// **语义**：`px` = L3 画布像素；`zoom` = **`ViewMap.zoom_milli`**（千分之一 px/pt，整数）；
/// `origin` 视为 `(0,0)` —— 只对"画布与纸张等比且四舍五入为 0"的调用合法。
pub fn hit_test(res: &LayoutResult, page: usize, px: Point2<Px>, zoom: i32) -> Option<Hit>;

/// **生产入口**（壳必须用这个）：origin 从当帧 `RasterImage` 来（§1.2）。
pub fn hit_test_mapped(
    res: &LayoutResult,
    page: usize,
    px: Point2<Px>,
    vm: ViewMap,
) -> Option<Hit>;
```

**为什么 `node_id` 不可能出现在上面两个函数里**（这条必须写清，否则派工就会照着实现一个假签名）：

- `NodeId` 是**字符串**（`doc/mod.rs:12` `pub id: String`），而且**同一块文本可能来自多个节点**（§3.4）；
- `LayoutResult` 只有 `BlockId(u32)`（`layout.rs:194`–`195`），**没有节点 id**，也没有节点下标；
- 反查表是 `paragraphs_indexed`（`layout.rs:342`–`368`，门面版在 `facade.rs:188`），
  它是 `&Tree` 的函数，**不在 `LayoutResult` 里**。

于是需求书里的 `HitTestResult { node_id, byte_offset, line_index, before }` 只能是**合成结果**：

```rust
/// 节点标识。与插件文档 API 的 `NodeId` **同一个**（`engine-capability-spec.md:1290`：
//  插件只碰 NodeId 字符串；`docs/adr/0021-…md:7` 的 H4 同理）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub String);

/// 需求书 §2 的形状（`Matia-……台账.md` 里 D-07 的落地形态）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HitTestResult {
    pub node_id: NodeId,
    pub byte_offset: usize, // **节点 `text` 内的**字节偏移（不是块文本，见 §3.4）
    pub line_index: usize,
    pub before: bool,
}

/// 合成入口：几何命中 + 块↔节点映射。
pub fn hit_test_doc(
    map: &DocMap,
    res: &LayoutResult,
    page: usize,
    px: Point2<Px>,
    zoom: i32,
) -> Option<HitTestResult>;
```

> **署名变更备案**：需求书给的 `pub fn hit_test(res, page, px, zoom) -> Option<HitTestResult>`
> **无法实现**（缺 `NodeId` 来源），本规格把它拆成 `hit_test`（→`Hit`）+ `hit_test_doc`（→`HitTestResult`），
> 名称与形状保留给合成入口。这不是妥协：拆开后 `hit_test` 变成**纯函数**，
> 可以脱离文档、脱离字体做对拍测试（§2.6 的主力判据靠这一点）。

### 2.3 算法（逐步，全部整数）

```text
输入：res, page, px: Point2<Px>, vm: ViewMap
1. page >= res.pages.len() → None                        // 空文档 / 越界（raster.rs:177 同口径）
2. p = px_to_layout(res, px, vm)?                         // L3 → L1，失败(zoom<=0) → None
3. 版心外判：p.x ∉ [0, content_width] 或 p.y ∉ [0, content_height] → None
   // content_width/height 见 layout.rs:128/137。页边距内点击 = "没点中文本"，由壳决定焦点去留
4. 收集本页的行带：
   for block in page.blocks:                              // 页内顺序 = 阅读顺序（stack.rs:241–301）
     for (i, line) in block.lines:
        band = [line.baseline − block.ascent, line.baseline + block.descent]   // 新增字段，§2.1
        push LineRef{ block.id, block.fragment, i, band, block.pitch }
5. 纵向选行：
   a) 若某 band 包含 p.y → 取它（band 之间按构造不重叠：`Block::top` 契约，layout.rs:216–220）
   b) 否则取 |p.y − clamp(p.y, band)| 最小的 band；平局取**后面**那条（往下点 → 下一行）
   c) p.y 在首 band 之上 → 首行；在末 band 之下 → 末行
6. 横向：把该行的 glyphs **按 (cluster_start, cluster_end) 合并成簇**（多字形簇必须合并，§2.4-b/c）
   簇盒 = [min(g.x), max(g.x + g.advance)]；宽度 ≤0 的簇（零宽附标）**继承前一个簇的盒**；
   若它是本行第一个 → 继承后一个簇的盒
7. 从左到右扫簇：
   p.x < 簇.left                        → Hit{byte=cluster_start, before=true}
   簇.left ≤ p.x ≤ 簇.right             → before = (p.x − 簇.left)*2 < (簇.right − 簇.left)
                                          Hit{byte = if before {cluster_start} else {cluster_end}, before}
   否则继续
8. p.x > 末簇.right → Hit{byte = 末簇.cluster_end, before = false}        // 行末吸附，§2.4-f
9. line_index = 片段内行号 + block_line_origin(res, block.id, block.fragment)   // §2.4-e
```

`block_line_origin(res, id, fragment)`：扫 `pages[0..当前页]`，把同 `id` 且 `fragment < 目标` 的
`blocks[].lines.len()` 累加。`O(页数 × 页内块数)`（100 页 × 20 块 = 2000 次整数加法，µs 级），
**不需要**给 `Block` 加"首行号"字段——`materialize` 保证行严格按计划顺序搬入
（`stack.rs:249`–`290`，`lines` 是 `flat_map` 出的单迭代器），所以"前面的片段行数之和"就是
本片段首行的块内序号。

### 2.4 必须处理的边界情况（逐条给判据）

| # | 情况 | 规则（本规格裁定） | 测试名 / 断言 |
|---|---|---|---|
| **a** | **中英混排** | 中西文之间的间距是 `Item::Penalty` 带固定宽（`build.rs:474`–`483`），**不是 token**，所以它没有字节位置。点到间距里 → 按 §2.3-7 吸附到相邻簇；**平局取左**（`p.x` 恰好在中点 → 返回前一个簇的 `cluster_end`, `before=false`） | `test_hit_test_cjk_latin_gap_snaps_to_cluster`：构造 `"中文 A 中文"`，在 `文` 与 `A` 的中点取样 → 字节落在 `文` 之后 |
| **b** | **连字簇**（`cluster_start/end`） | 一个字形覆盖 3 字节（`ffi`）：簇盒是该字形，簇内任意位置 → 吸附到 `cluster_start` 或 `cluster_end`；`before` 由左/右半决定 | `test_hit_test_ligature_snaps_to_cluster_bounds`：用含 `ffi` 的样本（`tests/cluster_kinsoku.rs` 的夹具思路），断言返回值只可能是簇的两端，绝不落在中间 |
| **c** | **多字形簇** | 阿语 `لا` = 5 字形同簇（`line/mod.rs:113`）：先按 §2.3-6 合并，再测；测点在簇内任意字形上都给同一结果 | `test_hit_test_multi_glyph_cluster_merges`：用 mock shaper（`tests/cluster_kinsoku.rs` 的 `MockShaper`）造 1 簇 2 字形，两个字形中心各点一次 → 同一 `byte_offset` |
| **d** | **零宽附标** | `adv == 0` 的 mark（`line/mod.rs:108` 的说明、`:138` 的字段）：宽度为 0 的簇继承邻居盒；命中它 → 该簇的边界（合法：附标与基字同簇） | `test_hit_test_zero_width_mark_inherits_box` |
| **e** | **翻页后** | ① `page` 是显式参数，**不许**用"当前页"缓存；② `block.fragment > 0` 时 `line_index` 必须**累计**（§2.3-9）；③ `byte_offset` 永远是**块内绝对**（簇区间来自块文本，与页无关） | `test_hit_test_across_page_fragment_line_index`：同一段跨 2 页，第 2 页首行命中的 `line_index` 必须 > 第 1 页末行的（不是 0） |
| **f** | **行尾空白** | 末簇右侧全是空白（末行不拉伸，`layout.rs:188` 的 `width` = 自然宽）→ 吸附到 `末簇.cluster_end`，`before=false`；**不许**用 `line.width` 反推 x（短行时 `line.width < content_width`，见 `layout.rs:574`–`581` 的末行断言） | `test_hit_test_line_tail_snaps_to_end`：点在版心右边缘、末行短行 → `byte_offset == 该行末簇.end` |
| **g** | **段间空白（段后距）** | 段后距 = `setup.line_height(size)`（`stack.rs:206`），这段空白**不属于任何行带** → §2.3-5b 取最近行；点到下一段的段前 → 落到下一段首行 | `test_hit_test_between_paragraphs_picks_nearest_line`：在 `blocks[1].top − 1pt` 处点 → 命中 `blocks[0]` 末行 |
| **h** | **版心外** | 页边距、纸外、负坐标 → `None`。壳收到 `None`：不移动光标、不建选区（S-02 要求"点击空白区的返回值"有定义，这就是定义） | `test_hit_test_outside_content_box_is_none`（四个方向各一次） |
| **i** | **空文档** | `pages` 为空 → `None`（不 panic；`raster.rs:215`–`219` 同口径：空文档是白纸不是错误） | `test_hit_test_empty_doc_is_none` |
| **j** | **首行上方** | `p.y ∈ [0, 首 band 顶)` → 首行（不是 `None`；版心内的上内边距仍算"点中了这一段"） | `test_hit_test_above_first_line_hits_first` |
| **k** | **缩放** | `zoom` 只影响 L3→L1 这一步；同一 L1 点在不同 `zoom_milli` 下结果**逐字段相同** | `test_hit_test_zoom_invariant`（§1.6 同一条的复用） |
| **l** | **`zoom <= 0` / 非有限 px** | `px_to_layout` 返回 `None` → `hit_test` 返回 `None`（H1：不 panic） | `test_hit_test_rejects_bad_zoom` |
| **m** | **单字行 / 超宽硬切行** | 应急断行（`line/mod.rs:872`–`893`）产出的行可能宽于版心：行带与簇盒算法与普通行一致；**不许**按 `content_width` 裁剪 | `test_hit_test_overwide_line_still_hits` |
| **n** | **行首禁则导致行短** | 同 `f`：用 `末簇.right`，不用 `line.width` | 复用 `f` |

### 2.5 命中优先级（S-02 明确要求的一项）

**簇 > 行 > 块**，且是**先纵后横**：

1. 纵向先定行（§2.3-5），行是**唯一**的候选集；
2. 行内按簇（§2.3-7），**不是**按字形——同一簇的多个字形对结果是同一个答案（§2.4-c）；
3. 块只是行的容器，不参与竞争：块的 `top` 只用来算 `band`，不与相邻块做"谁更近"的比较
   （块间空隙由 §2.3-5b 处理）。

**为什么不是"最近字形"**：最近字形会在连字/附标上给出**不可编辑**的中间字节位置
（例如 `ffi` 的 3 个字节里 2 个不是簇边界）→ 光标会停在字的中间。簇优先从根本上排除这一类。

### 2.6 验收（S-02 的机器判据，一条主力 + 14 条边界）

```bash
# 主力判据：整页每个字形反查必须命中"覆盖它的那个簇"
cargo test -p matia-core test_hit_test_roundtrip_all_glyphs
```

`test_hit_test_roundtrip_all_glyphs` 的定义（**这是 S-02 的可机检形态**）：
对样张前 10 页，对每个 `GlyphBox` g，构造两个点
`p_left = (g.x + 1, g.baseline − size/4)`、`p_right = (g.x + g.advance − 1, g.baseline − size/4)`
（再经 `layout_to_px` 变成 L3），断言：

```text
hit_test(res, page, layout_to_px(p_left))  → Hit{ block, byte_offset == g.cluster_start }
hit_test(res, page, layout_to_px(p_right)) → Hit{ block, byte_offset == g.cluster_end  }
```

外加：对**整块文本**逐字节走一遍"字节 → caret_rect → 反查"闭环（§4.2 的 `caret_rect` 就位后），
断言字节偏移**单调不减**、且两端对得上（`test_caret_rect_byte_monotone`）。

> 这条判据比"点第 2 行第 3 字返回第 3 字"（`product-boundary.md:599` 的 T-05 判据）强一个量级：
> T-05 只测 1 个点，这条测**所有**字形与所有字节。

---

## 3. 选区

### 3.1 类型（anchor/focus，支持反向选）

```rust
// crates/matia-core/src/edit/selection.rs
/// 一个插入点：**节点级**坐标（节点 id + 该节点 `text` 内的字节偏移）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Caret {
    pub node_id: NodeId,
    pub byte_offset: usize,
}

/// 排序键：把 caret 映射到"文档序可比"的 (块, 块内字节)。
/// **必须**用块序而不是节点下标排序——聚合块的子节点下标在父节点之后，
/// 但它们的文本属于**同一个块**（§3.4），用节点下标排序会把同一段劈成两截。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CaretKey {
    pub block: u32,
    pub byte_offset: u32,
}

/// 选区：anchor = 起手点，focus = 现在的位置。**不存页号、不存行号**。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Caret,
    pub focus: Caret,
}

impl Selection {
    pub fn collapsed(c: Caret) -> Self;                  // 插入点（无选区）
    pub fn is_collapsed(&self) -> bool;
    pub fn reversed(&self, map: &DocMap) -> bool;        // focus < anchor（用于绘制方向）
}

// 纯函数（全部无 IO、无 UI）
pub fn selection_range(map: &DocMap, sel: &Selection) -> Option<(CaretKey, CaretKey)>; // (min, max)
pub fn selection_text(map: &DocMap, tree: &Tree, sel: &Selection) -> String;          // 复制/剪切
pub fn selection_rects(
    res: &LayoutResult,
    map: &DocMap,
    sel: &Selection,
    vm: ViewMap,
) -> Vec<(usize /*page*/, RectPx)>;                                                   // 高亮
pub fn delete_selection(
    tree: &Tree,
    map: &DocMap,
    sel: &Selection,
) -> Option<(Tree, Caret)>;                                                           // 剪切/替换
```

`RectPx` 定义为 `{ x: Px, y: Px, w: Px, h: Px }`（整数，与 `Px` 同层；壳再乘比例，§1.5）。

### 3.2 跨块选区的表达

**不需要额外结构**：`(anchor, focus)` 两个 caret 就是全部状态；中间经过的块由
`selection_range` + `DocMap` 在消费时枚举出来：

```text
range = [(k0,b0), (k1,b1)] 归一化后（k = 块下标，b = 块内字节）
for k in k0..=k1:
    lo = if k == k0 { b0 } else { 0 }
    hi = if k == k1 { b1 } else { 块 k 的文本长度 }
    if lo == hi { continue }
    // 块内字节区间 → 节点级区间（经 DocMap::spans），再切 Node.text
```

`selection_text` 因此**永远返回源文本**（D-07 判据 3）：它只在 `Node.text` 上切片，
从不从 `LayoutResult` 拼字符（那会撞上连字与缺字，§2.1）。

### 3.3 跨页选区的表达

**选区里没有页号**——这是设计决定，不是省事：

1. 页是**派生量**：一次重排（§5）就可能把同一个字节偏移挪到另一页；存页号会在打字时立刻失效；
2. 绘制时按页分组：`selection_rects` 对每一页的行做区间求交（行的字节区间 =
   `首簇.cluster_start .. 末簇.cluster_end`），所以"跨页选区"就是**结果里出现 ≥2 个 page 值**；
3. 高亮的竖向范围用 `Block.ascent/descent`（§2.1 新增字段），横向范围用
   "起始字节所在簇的左边 → 结束字节所在簇的右边"，并在**每行**单独求交（行末取 `末簇.right`，
   与 §2.4-f 同源）。

验收：

```bash
cargo test -p matia-core test_selection_spans_two_pages        # 断言 page 值集合 == {0,1}
cargo test -p matia-core test_selection_text_equals_source      # 全选 → 与拼接的 Node.text 逐字符相同
cargo test -p matia-core test_selection_rects_cover_exactly     # 高亮矩形面积 == 各簇盒面积之和（容许 overlap=0）
```

### 3.4 块文本 ≠ 节点文本：`DocMap`（这条决定"能不能安全地写回"）

`paragraphs_indexed` 的规则（`layout.rs:342`–`368`）在 `Node.text` 为空时会**聚合直接子节点**，
用 `' '` 连接。于是：

```text
块文本 = "第一句 第二句"          ← 布局真正排的字符串（簇字节偏移以它为基准）
node(父).text = ""                 ← 空
node(子A).text = "第一句"           ← 真正的可编辑节点
node(子B).text = "第二句"           ← 真正的可编辑节点
                  ↑ 这个空格不是任何节点的字节
```

**如果编辑层直接 `parent.text.replace_range(..)`，子节点文本会被静默吃掉**——这是本规格发现的
**内容丢失风险**（今天没人踩，因为编辑层 0 行）。因此：

```rust
// crates/matia-core/src/edit/doc_map.rs
/// 块文本的一个来源分段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSpan {
    /// 来源节点在 `tree.nodes` 里的下标
    pub node_index: usize,
    /// 在**块文本**中的字节区间
    pub block_range: Range<u32>,
    /// 在**该节点 text** 中的字节区间（长度与 `block_range` 相同）
    pub node_range: Range<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockEntry {
    pub id: BlockId,
    /// 块归属节点（= `paragraphs_indexed` 的第 1 项）
    pub owner: usize,
    /// 块文本（**必须**与 `paragraphs_indexed` 的第 3 项逐字节相同，否则 MT-5001）
    pub text: String,
    /// 来源分段：单节点块 = 1 段；聚合块 = N 段（按子节点顺序）
    pub spans: Vec<TextSpan>,
    /// 聚合分隔符（`' '`）在块文本中的字节位置。**不可落光标**（`caret_at` 会吸附到前一段末尾）
    pub separators: Vec<u32>,
}

/// 块 ↔ 节点 ↔ 字节的映射表。**一次排版构建一次**，随 `Tree` 版本失效。
#[derive(Debug, Clone)]
pub struct DocMap { /* blocks: Vec<BlockEntry>, by_owner: HashMap<usize, u32> */ }

impl DocMap {
    /// 从树构建。**唯一实现**：内部调 `layout::paragraphs_indexed`（`layout.rs:342`），
    /// 然后按同一规则重建 spans 并**自证**（重建的块文本必须逐字节等于第 3 项；
    /// 不等 → `MT-5001`，绝不静默错位）。这条自证让"规则复制两遍"变成可检的，
    /// 而不是 R-02 之前那种"壳照抄一遍过滤规则"的静默漂移（`engine.rs:217`–`226` 的教训）。
    pub fn build(tree: &Tree) -> Result<Self, MatiaError>;

    pub fn block(&self, id: BlockId) -> Option<&BlockEntry>;
    pub fn len(&self) -> usize;                                   // == 块数
    /// 块内字节 → 节点级 caret。落在分隔符上 → 吸附到**前一段末尾**（§3.5 规则 3）。
    /// 落在块尾（== text.len()）→ 最后一段的末尾。
    pub fn caret_at(&self, id: BlockId, byte: u32) -> Option<Caret>;
    /// 节点级 caret → (块, 块内字节)。
    pub fn block_byte(&self, caret: &Caret) -> Option<(BlockId, u32)>;
    /// 节点级 caret → 文档序键（§3.1 的 `CaretKey`）。
    pub fn key(&self, caret: &Caret) -> Option<CaretKey>;
    /// 取块内区间对应的**节点级**片段（供复制/删除；可能跨多个节点）。
    pub fn node_ranges(&self, id: BlockId, r: Range<u32>) -> Vec<(usize, Range<usize>)>;
}
```

### 3.5 交互语义（逐条裁定）

| 操作 | 规则 | 判据 |
|---|---|---|
| **单击** | `anchor = focus = hit_test_doc(...)`；未命中（`None`）→ 不改选区、不清光标（S-02 的"空白区"决策） | `test_click_outside_keeps_caret` |
| **拖拽** | `anchor` 在按下时定死；拖动时 `focus = hit_test_doc(...)`（**每帧一次**，命中失败就保持上一个有效 focus，不清空） | `test_drag_selection_anchor_fixed` |
| **双击选词** | 见 §3.6（中文按"字"，不是按"词"） | `test_double_click_selects_unit` ×6 |
| **三击选段** | 选中**整个块**：`anchor = 块首`、`focus = 块尾`。聚合块 → `anchor = 首个子节点起点`、`focus = 末个子节点末尾`（仍是一对 caret，因为子节点在 `tree.nodes` 里连续且同父） | `test_triple_click_selects_whole_block`、`test_triple_click_aggregated_block` |
| **Shift+点击** | `focus = 新 caret`，`anchor` 不动（可产生反向选区） | `test_shift_click_extends_reverse` |
| **Shift+方向键** | `focus = move_caret(focus, …)`；`anchor` 不动 | 见 §3.7 |
| **Ctrl/Cmd+A** | 全选 = 第一个块的块首 → 最后一个块的块尾 | 与 `selection_text` 同测 |
| **反向选区** | `anchor > focus` 合法；`selection_range` 归一化；`selection_text` 仍按文档序取文本 | `test_reverse_selection_text_order` |

### 3.6 双击的分词（"中文按什么切"）

**裁定：中文/日文按"一个字"；拉丁/数字按连续段；标点与空白各自成段。**

理由（三条，都要写进代码注释）：

1. UAX #29 的 word boundary 会把**整段连续汉字**当作一个词（`unicode-segmentation` 亦然），
   双击选中一整段 40 字的中文在编辑器里是**不可用**的行为；
2. 真·词语级需要分词词典（新依赖 + 词表体积 + 歧义规则），`deny.toml` 白名单与"零配置"宗旨都不接受，
   **本期不做**（记为 `需先补规格：缺「词语级双击」的产品裁决与词典选型`）；
3. 一个字一选与"iOS/Android 中文输入法的默认双击行为"一致（用户预期成本最低）。

分类器（纯函数，`edit/selection.rs`）：

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordClass { Han, Kana, LatinDigit, Punct, Space, Other }

pub fn word_class(c: char) -> WordClass;
/// 双击扩展：返回该字节位置所在的"可选单元"区间（字节）。
pub fn word_span_at(text: &str, byte: usize) -> Option<Range<usize>>;
```

规则：`Han`/`Kana` 单元长度恒为 1（`c.len_utf8()`）；其余类别取**同类连续段**
（`LatinDigit` 内部允许 `'` 与 `-`，避免 `don't`、`e-mail` 被切开）；跨类别必断；
`word_span_at` 对**簇内任意字节**先吸附到簇边界（与 §2.3 同源），以保证双击位置合法。

### 3.7 键盘移动（`move_caret`）

```rust
pub enum CaretMove {
    Left, Right,                    // 字节级（不是字形级）
    WordLeft, WordRight,            // §3.6 的单元级
    LineUp, LineDown,               // 视觉行（同一 x）
    LineStart, LineEnd,             // Home/End（视觉行）
    DocStart, DocEnd,
}
pub fn move_caret(
    map: &DocMap,
    res: &LayoutResult,
    caret: &Caret,
    mv: CaretMove,
    vm: ViewMap,
) -> Caret;
```

- `Left/Right`：在**节点 `text` 的字节**上走 `char_indices`；到 0 → 跳到**前一个块**的末尾
  （前一个块是聚合块 → 末个子节点末尾）；到 `len` → 跳到**后一个块**的首个可落字节。首尾则不动。
- `LineUp/Down`：先 `caret_rect` 拿 (page, rect) 与 x；再看 `Block.pitch`（§2.1 新增）：
  `y' = baseline ± pitch`；调 `hit_test_mapped(res, page, (x, y'))`；到本页首/末行 → 落到
  上一页末行 / 下一页首行。**判据**：`test_caret_arrow_down_keeps_column`——同一段内连按 5 次 ↓，
  `caret_rect.x` 保持不变（列对齐与否是产品决定，本规格取"保列"）。
- 空白字符**可被 Left/Right 经过**（没有字形也能落光标，位置由 §4.2 的规则给出），
  但 §3.4 的**聚合分隔符不可落**——那是两个节点之间的缝，不是文本。

### 3.8 验收（D-07 判据 3）

```bash
cargo test -p matia-core test_selection_text_equals_source
```

定义：对样张（含中文、英文、标点、空段落、聚合块样例）逐块做 `Cmd+A` 级全选，
断言 `selection_text(...) == 期望源文本`，期望源文本由 `(node.text 按块序拼接 + '\n')` 生成
（**不是**从 `LayoutResult` 拼字符）。再对 200 组随机 `(anchor, focus)` 断言
"选 + 删 = 原文本去掉该区间"（`test_delete_selection_inverse`）。

---

## 4. 光标与 IME

### 4.1 光标位置从哪算：`caret_rect`（不是 `hit_test` 反向）

**结论：光标位置由 `caret_rect(字节偏移)` 正向算，不由 `hit_test` 反查。** 理由：
`hit_test` 是"点 → 字节"，用于**输入**；光标是"字节 → 点"，用于**输出**。两者共享同一套簇盒，
但方向相反。用 `hit_test` 反查需要"猜一个点再验"，在行末/段尾/零宽簇上不收敛（§2.4-f、§2.4-d）。

```rust
// crates/matia-core/src/edit/caret.rs
/// 插入点的矩形（L3）。返回 `(page, rect)`：页是**算出来的**（§3.3），不是存的。
pub fn caret_rect(
    res: &LayoutResult,
    map: &DocMap,
    caret: &Caret,
    vm: ViewMap,
) -> Option<(usize, RectPx)>;
```

规则（逐步）：

```text
1. (block, byte) = map.block_byte(caret)?            // 节点级 → 块级
2. 找页与片段：扫 res.pages，按 block.id + fragment 的顺序匹配；命中"该块的某片段的
   字节区间覆盖 byte"的那一页。区间 = 首行首簇.cluster_start .. 末行末簇.cluster_end。
   若 byte 落在片段之间（不该发生）→ 取后一片段首行。
3. 找行：行内字节区间 = 首簇.cluster_start .. 末簇.cluster_end
   a) 覆盖 → 该行
   b) byte 落在行末之后且下一行首簇.cluster_start == byte → **取上一行末尾**
      （软换行处：光标留在上一行右端，与主流编辑器一致）
   c) byte == 块末尾 → 末行
4. 求 x：
   a) byte == 某簇.cluster_start → 该簇.left
   b) byte == 某簇.cluster_end   → 该簇.right
   c) byte 在簇间空隙（不可达，§3.7 保证）→ 取后一簇.left
5. 求 y 与高：band = [line.baseline − block.ascent, line.baseline + block.descent]
6. 矩形宽 = max(1px, zoom_milli/1000)（整数除法，保证 ≥1，且在高分屏上 ≈1 逻辑像素）
```

**为什么不需要"光标宽度走 DPI"**：宽度是**视觉最小可辨**问题，不是几何问题；
壳在画的时候用 `CanvasMap::rect_px` 把 1 画布像素换算成逻辑点（§1.5），
在 2x 屏上自然变成 2 物理像素。**不许**在引擎里乘 `pixels_per_point`（那会把 DPI 泄漏进 core）。

验收：

```bash
cargo test -p matia-core test_caret_rect_at_cluster_start_and_end   # 两端 x 不同，且都落在簇盒边界
cargo test -p matia-core test_caret_rect_byte_monotone             # 全文逐字节：x 单调不减（行内），跨行时 y 递增
cargo test -p matia-core test_caret_rect_soft_wrap_stays_on_prev_line
```

### 4.2 光标绘制（壳）

- **只画光标与选区，不重光栅化**：光标闪烁 530 ms（`Instant` 自己算），选区拖拽每帧变——
  若每帧调 `ShellEngine::rasterize`（`engine.rs:134`–`144`，一次整页 CPU 光栅化），
  闪烁会把 CPU 打满。**方案**：文字像素来自引擎纹理（方案 A 的承诺不变），
  光标/选区是**矢量叠层**（`painter.rect_filled`），画在纹理之上、纸张矩形之内。
  先例：`app.rs:581`–`585` 已经在用 `painter` 画纸影。
- 叠层**不参与**像素一致性判据（ADR-0020 的 ≤1px/0.05% 只约束文字与版面）；
  `product-boundary.md:190` 的 GUI 规格没有要求光标进 PDF——导出路径不经叠层。
- 光标颜色/宽度：`Color32::from_gray(20)` / 1 逻辑像素（**占位**：
  `需先补规格：缺「光标与选区的主题色」设计交付物`）。

### 4.3 IME：egui 0.34.3 到底给了什么（逐条带行号）

| 能力 | egui 0.34.3 的事实 | 行号 |
|---|---|---|
| **输入事件** | `Event::Ime(ImeEvent::{Enabled, Preedit(String), Commit(String), Disabled})` | `egui/src/data/input.rs:604`–`616` |
| **候选窗锚点** | `PlatformOutput.ime: Option<IMEOutput>`，`IMEOutput { rect: Rect, cursor_rect: Rect }` | `data/output.rs:126`、`:74`–`82` |
| **写入口** | `ui.output_mut(|o| o.ime = Some(IMEOutput{..}))`（`TextEdit` 自己就是这么写的） | `context.rs:1046`、`widgets/text_edit/builder.rs:874`–`879` |
| **IME 开关（隐式）** | winit 后端：`let allow_ime = ime.is_some();` → `window.set_ime_allowed(...)`。**即：设了 `output.ime` 就等于开了 IME，没设就关** | `egui-winit/src/lib.rs:1105`–`:1120` |
| **候选窗位置（显式）** | `window.set_ime_cursor_area(PhysicalPosition{rect.min}, PhysicalSize{rect.size})`，坐标 = `rect` × `pixels_per_point` | `egui-winit/src/lib.rs:1121`–`1136` |
| **显式开关命令** | `ViewportCommand::IMEAllowed(bool)`（需要手动控制时的备选） | `egui/src/viewport.rs:1120` |

**所以"egui 有 `ime_pos` 吗"的答案**：没有叫 `ime_pos` 的东西；等价物是
**`PlatformOutput.ime.cursor_rect`（光标）+ `.rect`（锚定矩形）**，而且**写它就是开 IME**。

### 4.4 IME 接线（壳，签名级）

```rust
// crates/matia-desktop/src/editor.rs
pub(crate) struct Editor {
    pub(crate) tree: Tree,
    pub(crate) map: Arc<DocMap>,
    pub(crate) sel: Selection,
    pub(crate) preedit: Option<Preedit>,
    pub(crate) undo: UndoStack,
    pub(crate) blink: std::time::Instant,
    pub(crate) last_page: usize,     // 光标所在页（缓存：翻页时才更新，见下）
}

pub(crate) struct Preedit {
    pub(crate) text: String,
    /// 引擎断行结果（§4.5）：每行的字符区间 + 宽度
    pub(crate) lines: Vec<PreeditLine>,
}

impl Editor {
    /// 每帧在画布上跑一次：焦点、IME 锚点、事件消费、绘制。
    /// **返回**是否发生了文档改动（上层据此决定要不要重排/重光栅化）。
    pub(crate) fn handle_input(
        &mut self,
        ui: &mut egui::Ui,
        resp: &egui::Response,              // 画布的 Response（`app.rs:574` 那个）
        res: &LayoutResult,
        vm: ViewMap,
        canvas: &CanvasMap,
    ) -> EditorOutcome;
}

pub(crate) struct EditorOutcome {
    pub(crate) relayout: bool,
    pub(crate) repaint_page: Option<usize>,
}
```

`handle_input` 的**固定顺序**（顺序错了 IME 会掉字）：

```text
1. 焦点判定：resp.clicked() → ctx.memory_mut(|m| m.request_focus(resp.id));
   focused = ui.memory(|m| m.has_focus(resp.id))
2. IME 锚点（**每帧都要写，早于事件消费**）：
   if focused {
       let (page, caret_px) = caret_rect(res, &map, &sel.focus, vm)?;   // §4.1
       let caret_egui = canvas.rect_px(caret_px);
       ui.output_mut(|o| o.ime = Some(egui::output::IMEOutput {
           rect: caret_egui,            // 候选窗锚在光标处（winit 用 rect.min + rect.size）
           cursor_rect: caret_egui,
       }));
   }
   // 失去焦点 → 本帧不写 → winit 自动 set_ime_allowed(false)（lib.rs:1105）
3. 消费事件（**必须遍历 input.events，不能只看 key_pressed**）：
   for e in ui.input(|i| i.events.clone()) {
       Event::Ime(ImeEvent::Preedit(s))  => preedit = Some(decompose(s)),  // §4.5
       Event::Ime(ImeEvent::Commit(s))   => { commit_text(&s); preedit = None; }
       Event::Ime(ImeEvent::Disabled)    => preedit = None,
       Event::Ime(ImeEvent::Enabled)     => {}
       Event::Text(s) if !s.is_empty() && preedit.is_none() => commit_text(&s),
       Event::Key{key, pressed:true, modifiers, ..} => key_command(key, modifiers),
       Event::Copy/Cut/Paste            => clipboard_ops(...),
   }
4. 绘制：selection_rects（§3.3）→ 半透明填充；行框内的 preedit 串（§4.5）；光标（闪烁相位）
```

**三个必须写死的细节**（每一个都是"掉字/多字"的真实来源）：

1. **`Event::Text` 与 `Event::Ime(Commit)` 不能同时消费同一个按键**：IME 激活时 winit 只发 `Ime::Commit`，
   但**部分平台在 IME 关闭时会同时发 `Text`**。规则：`preedit.is_some()` 时**忽略** `Event::Text`。
2. **`ImeEvent::Disabled` 必须清 `preedit`**（切输入法/失焦时预编辑串会留在屏幕上）。
3. **锚点必须在事件消费之前写**：候选窗位置用的是**上一帧的** caret；先消费后写会让候选窗落后一个事件
   （表现为"打字时候选窗不跟手"）。

### 4.5 预编辑串：断行归引擎，绘制归壳

**需要自己补的部分**（egui 不为非 `TextEdit` 的控件渲染预编辑串）：

```rust
// crates/matia-core/src/edit/preedit.rs —— 断行用现有引擎，不新写换行算法
/// 预编辑串的一行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreeditLine {
    /// 本行在**预编辑串**中的字符区间（与 `line::LineSpan` 同口径：字符下标，`line/mod.rs:84`–`100`）
    pub chars: Range<usize>,
    /// 本行**应占**宽度（整数 1/1000 pt）= `LineSpan.justified`
    pub width: Length,
}

/// 把预编辑串按"首行从光标处开始、后续行整版心宽"切开。
/// 实现：先把 `first_available` 交给 `line::break_paragraph`（`line/mod.rs:895`）拿首行，
/// 再对剩余文本按 `content_width` 继续切。**不新写换行算法**（禁则/中西文间距自动继承）。
pub fn preedit_lines(
    text: &str,
    first_available: Length,   // = res.setup.content_width() − 光标在行内的 x
    content_width: Length,     // = res.setup.content_width()
    em: Length,                // = res.setup.body_size
) -> Vec<PreeditLine>;
```

**绘制**（壳，`editor.rs`）：

- 位置：首行起点 = 光标 rect 的 `left`，基线 = 光标所在行的 `baseline`；
  后续行起点 = 版心左边缘，基线 = 上一行 `baseline + block.pitch`（`Block.pitch` 是 §2.1 新增字段）；
- 字体：**必须**用正文字体。壳已经把文档字体装进 egui（`app.rs:121`–`137`，键名 `"matia-doc"`），
  直接把 `TextStyle`/`FontId` 指到该 family 即可，不新增字体文件；
- 下划线：`painter.hline` 画在每行 band 的 `baseline + descent/4`；剪裁到纸张矩形（`painter.with_clip_rect(page_rect)`）；
- **已知偏差（写进代码注释）**：预编辑串的字形宽度来自 egui 自己的 shaping，与引擎可能差 <1 px/行。
  这件事**不影响**像素一致性判据，因为预编辑串**从不进入 `Tree`、从不进入 PDF**（只在合成期存在）。

验收（D-07 判据 4 = "预编辑串显示不下时能正确换行"）：

```bash
cargo test -p matia-core test_preedit_lines_wrap_at_content_width
# 断言：200 个汉字 + A4 版心 → lines.len() >= 2；每行 width <= content_width；
#       首行 width <= first_available（从行中间开始时首行必须更短）；
#       把 first_available 设为 content_width 时行数最少（单调性）
cargo test -p matia-core test_preedit_lines_kinsoku_not_at_line_start
# 复用意法：预编辑串里的 "，" 不许出现在行首（禁则由 break_paragraph 保证）
```

### 4.6 提交后的写回路径（`Tree` 怎么改）

**唯一路径 = `DocMap` 定位 + `Node.text` 直改 + `Patch::from_diff` + 一个事务**（不碰 `presenter` 的内部）：

```text
commit_text(s):
1. if !sel.is_collapsed() { tree = delete_selection(&tree, &map, &sel)?.0; sel = collapsed(该处) }
2. 定位：caret = sel.focus; (node_idx, off) = map.node_index_and_offset(caret)?  // §3.4
3. before = tree.clone()                                   // Patch::from_diff 需要两棵树（undo.rs:72–90）
4. tree.nodes[node_idx].text.insert_str(off, s)            // 只改 text（Node 没有别的可改字段，doc/mod.rs:10–21）
5. patch = Patch::from_diff(&before, &tree, PatchSource::Human, now_ms)   // undo.rs:72
6. undo.push(patch)                                        // undo.rs:169；500ms 内同节点自动合并（:99–107）
7. map = DocMap::build(&tree)?                             // 块文本变了，映射必须重建
8. sel.focus.byte_offset += s.len(); sel.anchor = focus.clone()           // 光标前进
9. return EditorOutcome{ relayout: true, .. }
```

**为什么第 5 步不自己拼 `Patch`**：`Patch::from_diff` 是"唯一入口"（`undo.rs:71` 的原文），
且 `NodeEdit` 的字节记账（`undo.rs:49`–`59`）与 64 MiB 预算（`undo.rs:14`）只在这条路上被算对。
自己拼 = 绕过预算。

**为什么 `before = tree.clone()` 不算浪费**：`Tree` 是 `Vec<Node>`；2363 节点的 b1 样张
（`desktop-shell.md` 的实测口径）一次 clone ≈ 数百 KB / 亚毫秒级，而 `hit_test` + 重排的目标是 16 ms
（`budget.rs:42`–`45`）。**不做**"只 clone 被改节点"的优化——那会让 `from_diff` 失去对照面，
换不来可测收益（§5 的性能判据里没有一条靠它）。

**与插件 API 的兼容（硬约束，H4）**：这条路径只碰
`(NodeId 字符串, 节点内字节区间, 插入文本)` 三样东西——与
`engine-capability-spec.md:1290`（"插件只碰 `NodeId` + `NodeView` + 命令式写接口"）和
`plugin-security.md:309` 完全同形。因此：

- `DocMap::caret_at/block_byte/node_ranges` 的入参出参**全是 `NodeId` + 字节区间**，没有 `&Tree` 泄漏到 UI 之外；
- T-33 的 `presenter/plugin_api.rs`（`DocumentApi::insert/remove`）落地时**直接复用本模块的映射**，
  不许另写一套（否则插件与编辑器的字节口径会分叉）；
- 编辑器的每次提交 = 一个 `Patch` = 一个事务 = `PatchSource::Human`；插件的提交 = `PatchSource::Plugin(id)`，
  `mergeable` 的 `discriminant` 比较必须改精确比较（`undo.rs:99`–`107`，ADR-0021 已记）。
- **`Node` 没有 `props`**（`doc/mod.rs:10`–`21`）：本规格**不依赖**任何块级属性——
  字号/行距全部来自 `PageSetup`（`layout.rs:34`–`59`）与 `BlockKind`（`layout.rs:152`–`158`）。
  将来 S-08 开 `props` 通道时，`Block` 的三字段（§2.1）**仍然有效**（它们来自度量，不来自属性）。

> **ADR-0021 §7 的实测回填**：需求书要求"§7 插件对文档 API 的要求"。核对了实际文件
> `docs/adr/0021-plugin-runtime-architecture.md:209`–`249`，**§7 讲的是 N1 实测后的 Tier B 性能修正**
> （禁止整篇 JSON 加工、钩子预算 200/2000 ms、wasmi 燃料），**不含文档 API 要求**。
> 文档 API 的要求在 `docs/dev/engine-capability-spec.md` §9.1/§9.2（`:1263`、`:1290`、`:1297`–`1310`）。
> 本节按**真实位置**对齐；ADR 编号引用按实文修正，不按需求书的转述。

---

## 5. 增量重排（性能关键）

### 5.1 目标与今天的差距

- 目标：**改一个汉字只重排该段**（D-07 判据 2），预算 `INCREMENTAL_RELAYOUT = 16 ms`（`budget.rs:42`–`45`）。
- 今天：`ShellEngine::relayout` 每次 `Renderer::new` + `renderer.layout(tree)` 全量（`engine.rs:100`–`126`），
  且 `build_blocks` 每次都 `ShapeFont::new(font_bytes.to_vec(), …)`——**拷 10.4 MB**（`build.rs:189`–`196`
  自己写了这笔账："要消掉它得把 `Arc<Vec<u8>>` 从 `layout_blocks` 一路传下来，留给 T-24"）。
- 所以增量重排有两个前置：**① 保住 pass 1 的产物**（`Vec<BuiltBlock>` 今天被 `stack_blocks` 消费掉了，
  `layout.rs:439`–`440`）；**② 保住字体与整形器**（一次构建，会话内复用）。

### 5.2 结构（新模块 `crates/matia-core/src/edit/layout_cache.rs`）

```rust
/// 分页游标快照：pass 2 在"某个块开始之前"的全部状态。
/// **只有整数**，可 `Eq` 比较——这就是增量收敛的判据（§5.4）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageCursor {
    pub page: usize,          // 当前页下标
    pub cursor_y: Length,     // 距版心顶（stack.rs:102 的 cursor_y）
    pub page_has_block: bool, // stack.rs:103
    pub fragment: u16,        // 该块内的片段号（stack.rs:126）
}

/// 会话级排版缓存（编辑器持有一份，生命周期 = 打开到关闭）。
///
/// `BuiltBlock` 是 `pub(crate)`（`build.rs:43`）——本模块在 `matia-core` 内部，可以直接持有，
/// 不需要把它升成 `pub`（那会让 `layout` 的内部结构变成契约）。
pub struct LayoutCache {
    setup: PageSetup,
    font_hash: u64,                      // 字体字节哈希（换字体 = 全部失效，§5.5）
    shaper: crate::shape::ShapeFont,     // **一次构建**，不再每次拷 10.4 MB
    blocks: Vec<BuiltBlock>,             // pass 1 产物：每块的行（含字形 x / 行宽 / badness）
    block_ids: Vec<u32>,                 // blocks[i] → BlockId（跳过的块没有 BuiltBlock）
    checkpoints: Vec<PageCursor>,        // 长度 = blocks.len()+1；checkpoints[i] = 放第 i 块**之前**的状态
    pages: Vec<Page>,                    // 上次的成品
}

impl LayoutCache {
    /// 首次：全量排版并留下所有中间物。
    pub fn new(tree: &Tree, font: &FontRef<'_>, setup: &PageSetup) -> Result<Self, MatiaError>;

    /// 增量：只重排 `dirty` 里的块，返回新结果 + 诊断。
    /// **不变量**：`dirty` 非空且未升级为全量时，`blocks[i]`（i ∉ dirty）逐个未变（可断言）。
    pub fn relayout(
        &mut self,
        tree: &Tree,
        dirty: &DirtySet,
        font: &FontRef<'_>,
    ) -> Result<Reflow, MatiaError>;

    pub fn result(&self) -> &LayoutResult;   // 组装出的 `LayoutResult`（**按引用借用**，不 clone 每页）
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reflow {
    pub res: LayoutResult,
    /// 实际重跑 pass 1 的块数（验收要看它 == 1）
    pub rebuilt_blocks: usize,
    /// 本次收敛位置：从哪一块开始结果与上次不同（`== blocks.len()` 表示后续全同）
    pub converged_at: usize,
    pub escalated: bool,                     // 是否被迫全量
}
```

**关键决定：`LayoutResult` 不加字段**。`matia-core/tests/contracts.rs:107` 直接构造
`LayoutResult { setup, pages, glyph_count }`（无 `non_exhaustive`），加字段会打断契约测试与
`engine.rs`/`raster.rs` 的 6 处字面量。所以缓存**旁挂**在 `LayoutCache` 里，
`LayoutResult` 保持"纯素材"语义（`layout.rs:287`–`296`）。

### 5.3 脏块标记与传播（一句话 + 规则表）

> **一句话**：编辑只把"被改节点所属的块"标脏并只重排该块；**块集合变了就升级为全量**。
> 分页影响靠 `PageCursor` 检查点从脏块往后推，直到游标与旧检查点**逐字段相等**即停。

| 编辑 | 标脏 | 传播 | 依据 |
|---|---|---|---|
| 改 `Node.text`（节点就是某块的 owner） | 该节点 → 该块 `k` | pass 1 重跑块 `k`；pass 2 从 `checkpoints[k]` 重新放置，直到游标 == 旧 `checkpoints[j]`（j>k） | §5.4 |
| 改聚合块里的**子节点** | 子节点 → 其父块 `k`（`DocMap.by_owner`） | 同上（块文本变了，块的整段重排） | §3.4 |
| 编辑使某块**消失**（文本清空 → `paragraphs_indexed` 不再收它，`layout.rs:362`–`364`） | **升级全量** | 块下标会整体前移，所有 `BlockId.0` 变味 | `layout.rs:365`–`366`（顺序编号） |
| 编辑使某节点**新增/删除**（M2 才有） | **升级全量** | 同上 + `Patch` 的 `NodeEdit.index` 是位置敏感的（`undo.rs:32`–`36`） | — |
| 改 `PageSetup`（字号/边距/行距） | **全量** | 每块度量、网格、分页全变（`build.rs:204`–`216`） | `facade.rs` 的 `supports_incremental_relayout` 文档 |
| 换字体 | **全量 + 清 shaping 缓存** | `font_hash` 变（§5.5） | `engine-capability-spec.md:727` |
| 撤销/重做 | 与被撤 patch 的 `edits[].index` 同一套规则 | 同上；若该 patch 曾升级全量 → 仍全量 | — |
| 目录页码 / 交叉引用 / 浮动体（今天不存在） | **全量** | 全局依赖，`product-boundary.md:643`（S-04）点名要写清 | 本期只要求把 `escalate()` 的**钩子**留出来 |

`DirtySet` 的 API（`edit/dirty.rs`）：

```rust
pub struct DirtySet { /* BTreeSet<u32> + escalated: bool */ }
impl DirtySet {
    pub fn from_patch(tree: &Tree, map: &DocMap, p: &Patch) -> Self;  // §5.3 的表
    pub fn blocks(&self) -> &BTreeSet<u32>;
    pub fn escalated(&self) -> bool;
    pub fn escalate(&mut self);                                       // 插件钩子/未知来源的安全阀
}
```

### 5.4 收敛判据（"只有该段重排"为什么可证）

`PageCursor` 全字段相等 ⇒ 后续块的分页结果**逐位相同**。这是构造性的，不是经验判断：

- pass 2 的每块放置只依赖 `(checkpoints[k], 块 k 的行数/度量)`（`stack.rs:106`–`:208`；
  状态变量就是 `cursor_y / page_has_block / fragment / frag_start / frag_lines`，全部在 §5.2 的结构里）；
- 块 `k` 的行内容只依赖 `(块文本, 字体, setup)`（pass 1，`build.rs:244`–`381`）；
- 于是：`checkpoints[j]`（新） == `checkpoints[j]`（旧） ⇒ 块 `j..` 的放置完全相同 ⇒
  `pages` 从 `checkpoints[j].page` 起可**整段复用**，只有"脏块所在页到 j 所在页"之间需要重画。

实现必须断言：

```text
debug_assert!(new_ck[j] == old_ck[j], "收敛判据失效：应在 j 处停下");
```

反空转保险：`j` 一路走到 `blocks.len()`（比如改字号但脏集没升级）→ 记 `converged_at = len`，
**结果仍正确**（等价于全量），只是慢；这类情况由 §5.3 的升级规则避免，不靠 assert 兜。

### 5.5 shaping 缓存（T-24，键按既有规格）

键**不重新发明**：直接采用 `engine-capability-spec.md:726`–`733` 的 `ShapeKey`
（`font_hash / size_milli / script / dir / features(bitset) / run_hash`），落到
`crates/matia-core/src/shape/cache.rs`（T-24 的归属）。本规格只加三条**接线约束**：

1. **缓存的单位是"块文本"**，不是"行"：pass 1 是"整块 tokenize → 断行"（`build.rs:262`–`:290`），
   所以缓存命中点就在 `tokenize_items*` 前后；断行与定位**必须**照跑（它们依赖 `content_width`，
   而 `content_width` 不在 `ShapeKey` 里——所以 `PageSetup` 变了不会命中错，只是多跑断行）。
2. **不得提供"清空缓存"接口**给插件（`engine-capability-spec.md:1339`–`1341` 已裁定）。
3. **内存上限**：`Token` 40 字节（`line/mod.rs:156` 的体积说明）+ 每字形 ≈ 40 B；
   上限取 **32 MiB**（与 PRD §23.1 的字形图集预算同级），LRU 按**字形数**淘汰（同 `:734`）。

### 5.6 验收（D-07 判据 2，四条机器判据）

```bash
# ① 只有该段重排（判据 2 的直接形态）
cargo test -p matia-core test_incremental_only_dirty_block_relayouts
#   改块 3 的一个汉字后：
#   - Reflow.rebuilt_blocks == 1
#   - 对每个 i != 3：(block_id, line, glyph_index, x, baseline) 五元组序列逐字段相同
#   - 块 3 至少有 1 个字形位置变化（防止"什么都没变也算过"）

# ② 与全量逐字段相等（最强判据，不需要解释"其它段不变"）
cargo test -p matia-core test_incremental_equals_full_relayout
#   200 组随机编辑（含跨块、跨页、聚合块、清空块），
#   assert_eq!(cache.relayout(..).res, layout::layout(tree, font, setup))
#   —— LayoutResult 有 PartialEq（layout.rs:288），这条能一次钉死所有漂移

# ③ 升级路径
cargo test -p matia-core test_incremental_escalates_on_block_disappear
#   清空某段 → Reflow.escalated == true，且结果 == 全量

# ④ 预算
cargo test -p matia-core test_incremental_relayout_under_budget -- --nocapture
#   固定样张（b1 全书的段落序列）改 1 字：耗时 ≤ 16 ms（budget::INCREMENTAL_RELAYOUT），
#   且 pass-2 重放的块数 ≤ 每页块数 × 2（打印实际值，超了算 bug —— N5「超了算 bug」）
```

> **注意 ① 的负控制**：把 `DirtySet::from_patch` 改成"标脏全部块" → ① 必须红（`rebuilt_blocks == n`）。
> 这条负控制要进 `tools/fixtures/`（AGENTS.md：门禁脚本必须配负控制）。

---

## 6. 分阶段派工（7 个任务，每条独立验收）

### 6.0 文件所有权（先看这张表再动手；规则来自 `module-ownership.md:18`–`:27`（C1–C5）、`:337`（§3.2 单写者清单））

| 任务 | 独占路径（新建 = 独占） | 触碰的单写者文件 | 与在途工作的冲突 |
|---|---|---|---|
| **T-E1** | — | `crates/matia-core/src/layout.rs`（`GlyphBox`/`Block` 加字段）、`layout/build.rs`、`layout/stack.rs` | ✅ **可开工**：T-23（`f42eb9f`）已落地并让出 `build.rs` 租约；`layout.rs` 仍是单写者文件，开工前在派工单上占租约（`module-ownership.md:18` C1） |
| **T-E2** | `crates/matia-core/src/edit/{mod,hit}.rs` | `crates/matia-core/src/lib.rs`（+1 行 `pub mod edit;`） | 无（新目录） |
| **T-E3** | `crates/matia-core/src/edit/doc_map.rs` | 无（只读 `layout.rs` 的 `paragraphs_indexed`） | 与 T-E1 **零交集**，可并行 |
| **T-E4** | `crates/matia-core/src/edit/{selection,word}.rs` | 无 | 与 T-E2 同目录不同文件；`edit/mod.rs` 的 `mod` 行由 integrator 合 |
| **T-E5** | `crates/matia-core/src/edit/caret.rs`、`crates/matia-desktop/src/edit_view.rs`（新） | `crates/matia-desktop/src/main.rs`（+1 行 `mod edit_view;`） | 无 |
| **T-E6** | `crates/matia-desktop/src/editor.rs`（新）、`crates/matia-core/src/edit/preedit.rs` | `crates/matia-desktop/src/{app.rs,main.rs}` | 与 T-E5 都碰 `app.rs` 的画布函数（`app.rs:536`–`617`）→ **T-E5/T-E6 串行合** |
| **T-E7** | `crates/matia-core/src/edit/layout_cache.rs`、`shape/cache.rs` | `layout/stack.rs`（抽出可增量调用的 pass 2 入口）、`layout.rs`（`layout_blocks_at` 旁加 `_with_cache`） | ⚠️ 与 T-E1 同碰 `layout/stack.rs` → **T-E1 先行** |
| **T-E9**（可选） | `tools/check-code-rules.py`、`tools/fixtures/` | 无 | 与 G-4 门禁那摊串行 |

**并行纪律**（AGENTS.md「并行开发时」+ `module-ownership.md` C1/C2）：每个任务只 `rustfmt <自己的文件>`；
`cargo fmt --all` 禁止；`CARGO_TARGET_DIR=target/<你的名字>`；提交用
`bash scripts/autocommit.sh "<msg>" <你的路径…>`。

### 6.1 任务卡

#### T-E1　排版元数据透传（`GlyphBox` 簇区间 + `Block` 纵向度量）★ **所有人的前置**（✅ 已落地 `99f2bb2`）

- **为什么必须第一**：`hit_test` 返回不了字节偏移（§2.1）、选区画不出高度（§3.3）、
  Up/Down 没有行距（§3.7）。**没有它，后面 5 个任务只能交付"看起来对"的 UI**。
- **改**：`layout.rs:162`（GlyphBox +2 字段）、`layout.rs:199`（Block +3 字段）、
  `layout/build.rs:556`（构造）、`layout/stack.rs:321`（构造 + `Fragment` 带度量）。
  **不碰 `tools/api-surface.txt`**：R8 只扫 `pub fn`（`tools/check-code-rules.py:11`），
  加 pub **字段**不产生新 fn——本任务新增的 fn 只有 T-E2 之后的。
- **依赖**：**T-23 已落地**（`f42eb9f`，`feat(line): T-23 禁则按簇判定`），`line/mod.rs` 与
  `layout/build.rs` 的租约已释放 → **本任务可立即开工**（开工前 `git pull` 对齐 HEAD）。
  落地后本规格引用的 `build.rs` 行号已复核过仍是 `:446`（`place_line`）/`:474`（Penalty 间隙）/
  `:556`（`GlyphBox` 构造）。
- **验收**：
  ```bash
  CARGO_TARGET_DIR=target/te1 cargo test -p matia-core
  cargo test -p matia-core test_glyphbox_carries_cluster_range
  #  ① 每个 glyph 的 cluster 区间是块文本的合法 UTF-8 边界；
  #  ② 同一行的 glyph 按 cluster_start 单调不减；
  #  ③ 块内所有簇区间的并集 == 块文本去掉纯空白后的可排字节（覆盖率断言，允许空隙 = 空白/缺字）；
  #  ④ 负控制：把 cluster_end 写成 cluster_start → ①/③ 必须红
  cargo test -p matia-core test_block_carries_vertical_metrics
  #  band 不重叠（Block::top 契约的加强版）、top == 首行 baseline − ascent、
  #  同一块所有行 baseline 差是 pitch 的整数倍
  python3 tools/check-code-rules.py   # R8：新 pub 字段不影响，但新 pub fn 要登记
  ```
- **上层能不能先用假数据**：能。`Hit{block: BlockId(0), line_index: 0, byte_offset: 0, before: true}`
  足以把选区绘制、光标绘制、IME 叠层全部写完并截图；**不能**先写 `hit_test` 本体与 `caret_rect`。
- **估时**：2 人日（改 5 处构造 + 4 条测试）。

#### T-E2　`hit_test`（纯几何）（✅ 已落地 `b698828`）

- **改**：新建 `edit/hit.rs`；`lib.rs` +1 行。
- **依赖**：T-E1。
- **验收**：
  ```bash
  cargo test -p matia-core test_hit_test_roundtrip_all_glyphs     # §2.6 主力判据
  cargo test -p matia-core test_hit_test_          # §2.4 的 14 条边界全绿
  cargo test -p matia-core test_hit_test_zoom_invariant
  ```
- **上层能不能先用假数据**：能（同 T-E1），但它本身是 T-E4/T-E6 的真前置。
- **估时**：4 人日。

#### T-E3　`DocMap`（块 ↔ 节点 ↔ 字节）（✅ 已落地 `5007284`）

- **改**：新建 `edit/doc_map.rs`。
- **依赖**：无（可与 T-E1 并行）。
- **验收**：
  ```bash
  cargo test -p matia-core test_doc_map_rebuild_matches_paragraphs_indexed
  #  对 b1 样张 + 3 个聚合块夹具：重建的块文本与 paragraphs_indexed 的第 3 项逐字节相同
  cargo test -p matia-core test_doc_map_caret_never_lands_on_separator
  cargo test -p matia-core test_doc_map_block_ids_cover_layout
  #  res 里出现的每个 BlockId 都能解析出 owner 节点（且 id.0 < map.len()）
  cargo test -p matia-core test_doc_map_child_edit_lands_in_child
  #  在聚合块里 offset=2 写一个字 → 变的是子节点 A，父节点与子节点 B 的 text 一字不变
  ```
- **上层能不能先用假数据**：能。`DocMap::identity(tree)`（节点=块）可让选区的 UI 先跑通；
  **聚合块场景会错**（所以不能标"完成"）。
- **估时**：3 人日。

#### T-E4　选区（含分词、三击、跨块/跨页）（✅ 已落地 `8d430ed`；`selection_rects` 留下一波）

- **改**：新建 `edit/{selection,word}.rs`。
- **依赖**：T-E2（`Hit`）+ T-E3（`Caret`/`CaretKey`）。两者接口先冻结，实现可先后到。
- **验收**：
  ```bash
  cargo test -p matia-core test_selection_text_equals_source        # D-07 判据 3
  cargo test -p matia-core test_selection_spans_two_pages
  cargo test -p matia-core test_double_click_word_unit              # 6 组：汉字/假名/英数/标点/空白/混排
  cargo test -p matia-core test_triple_click_selects_whole_block
  cargo test -p matia-core test_shift_click_extends_reverse
  cargo test -p matia-core test_delete_selection_inverse
  ```
- **上层能不能先用假数据**：能（`Selection::collapsed` + 假 `Hit` 就能画光标）。
- **估时**：5 人日。

#### T-E5　`caret_rect` + 光标/选区叠层（✅ 已落地 `bf097fd`；选区高亮留下一波）

- **改**：新建 `edit/caret.rs`、`crates/matia-desktop/src/edit_view.rs`。
- **依赖**：T-E1（band）+ T-E3。
- **验收**：
  ```bash
  cargo test -p matia-core test_caret_rect_at_cluster_start_and_end
  cargo test -p matia-core test_caret_rect_byte_monotone
  cargo test -p matia-desktop test_canvas_map_roundtrip      # screen→canvas→screen 误差 < 1 逻辑点
  cargo run -p matia-desktop -- --smoke-test                 # 截图：光标可见、五区域仍在
  ```
- **上层能不能先用假数据**：不需要（它是叶子）。
- **估时**：3 人日。

#### T-E6　IME + 编辑闭环（打字 → Patch → 重排 → 重光栅化）（✅ 已落地 `61293b5`；未覆盖部分下一波）

- **改**：新建 `crates/matia-desktop/src/editor.rs`、`crates/matia-core/src/edit/preedit.rs`；
  改 `app.rs` 画布（约 80 行）、`main.rs`（+1 mod）。
- **依赖**：T-E4 + T-E5。**不依赖 T-E7**（先用全量 `ShellEngine::relayout`，正确性先跑通）。
- **验收**：
  ```bash
  cargo test -p matia-core test_preedit_lines_wrap_at_content_width      # D-07 判据 4
  cargo test -p matia-desktop test_ime_commit_roundtrip
  #  无头注入 Event::Ime(Preedit("ni")) → Event::Ime(Commit("你"))：
  #  ① tree 的对应节点 text 变长 3 字节；② undo.human_len() == 1；
  #  ③ undo 后 Tree 与改前逐字段相等；④ caret.byte_offset 前移 3
  cargo test -p matia-desktop test_ime_does_not_double_count_text_event
  #  Preedit 存在时 Event::Text 被忽略（§4.4 细节 1）
  cargo run -p matia-desktop -- --smoke-test
  ```
  人工：D-07 判据 1（点击任意位置定位正确，含中英混排、翻页后）。
- **上层能不能先用假数据**：不需要（终点任务）。但**降级路径必须写进代码**：
  `EditorOutcome.relayout == true` 时调 `ShellEngine::relayout`（全量），
  等 T-E7 落地后换 `LayoutCache::relayout`——**一行切换**，不许两套调用并存。
- **估时**：6 人日。

#### T-E7　增量重排（`LayoutCache` + 检查点 + shaping 缓存接线）（✅ 已落地 `a13659d`；T-E9 ✅ `14f70e5`）

- **改**：新建 `edit/layout_cache.rs`、`shape/cache.rs`；`layout/stack.rs` 抽出
  `pub(crate) fn place_blocks(built: &[BuiltBlock], from: PageCursor, ..) -> (Vec<Page>, PageCursor)`；
  `layout.rs` 加 `layout_blocks_at_with_cache`（**只增**，不改既有签名）。
- **依赖**：T-E1（`Block` 度量）+ T-E3（`DirtySet`）+ T-24（`ShapeKey`）。
- **验收**：§5.6 的四条 + 负控制（标脏全部 → ① 红）。
- **上层能不能先用假数据**：T-E6 不需要它（全量兜底）。**它不阻塞任何人**，可以最后做。
- **估时**：8 人日。

#### T-E9（可选，门禁）　把 `edit/` 纳入 R1/R6 类扫描

- **改**：`tools/check-code-rules.py`（`R1_SCAN_DIRS` 加 `edit`；R6 的扫描根加 `edit/` 与
  `crates/matia-desktop/src/edit_view.rs`）+ `tools/fixtures/` 的负控制。
- **依赖**：T-E2/T-E5 落地后（否则一开就红）。
- **验收**：往 `edit/hit.rs` 塞 `let z = 1.0f64;` → `bash tools/check-code-rules.sh` 红；
  塞 `let _ = page_h - y;` → 红；删掉 → 绿（两条负控制）。
- **估时**：1 人日。

### 6.2 依赖图与并行度

```text
T-E3 ──┐                        (T-E3 与 T-E1 零交集)
       ├─► T-E4 ──┐
T-E1 ─► T-E2 ─────┤
  │      │         └─► T-E6 ─► (T-E9 可选)
  └──────┴─► T-E5 ─┘
       └─► T-E7（+ T-24）  ← 不阻塞上面任何一条
```

| 并行道 | 任务 | 起手条件 |
|---|---|---|
| **道 1（引擎几何）** | T-E1 → T-E2 | 等 T-23 让出 `layout/build.rs` |
| **道 2（映射）** | T-E3 → T-E4 的 `DocMap` 部分 | 立刻可开 |
| **道 3（壳）** | T-E5 → T-E6 | T-E5 要 T-E1；T-E6 可先用假 `Hit`/假 `DocMap` 搭架子 |
| **道 4（性能）** | T-E7 | T-E1 + T-24 之后；**不阻塞交付** |

**结论（回答"几个能并行、谁是前置"）**：7 个任务（T-E9 可选，不计入），
**4 条道可并行**；**T-E1 是所有人的前置**——它是唯一"不通就全员只能做假数据"的任务。

**排期对账（与 D-07 的"3–4 周"）**：按上表估时求和 = 2+4+3+5+3+6+8 = **31 人日**；
关键路径（T-E1 2 → T-E2 4 → T-E4 5 → T-E6 6，或 T-E1 2 → T-E5 3 → T-E6 6 取长者）= **15 人日**，
单人串行为 31 人日。两人并行（道 1+3 一人、道 2+4 一人）≈ **3 周**——与
`Matia-开工决策台账.md:153` 的"3–4 周"同量级。**比方案 B 慢 3 倍这件事没有变**（D-07 已认账），
本规格只保证这 31 人日里**没有一天花在返工上**（每条判据都可机检）。

### 6.3 与现有台账的对应（别新开任务号，接进既有体系）

| 本规格 | 既有台账里的号 | 关系 |
|---|---|---|
| S-02（`hit_test` 契约） | `product-boundary.md:641` | **本文件 §1–§2 关闭它** |
| S-04（dirty 契约） | `product-boundary.md:643` | **本文件 §5 关闭它** |
| T-E1/T-E2/T-E4/T-E5 | `product-boundary.md:599`（T-05 "`hit_test` + 编辑闭环"） | T-05 的判据（1 个点 + patch）被本规格替换为更强的 §2.6/§3.8 判据；**T-05 拆成 T-E1…T-E6** |
| T-E7 | `product-boundary.md:603`（T-09 增量重排）、`T-24` | T-09 的判据"未变页逐字节相同"保留；本规格补 `assert_eq!(incremental, full)` 与收敛判据 |
| T-E6 | `desktop-shell.md:288`–`289`（v0 明确不做的两行） | 同一件事的规格化 |

### 6.4 与插件侧的兼容（一次说清，避免 T-33 返工）

1. `NodeId` 用**同一份定义**（§2.2），`DocMap` 的入参出参只出现 `NodeId` + 字节区间 + `BlockId`；
2. 编辑器的每一次写入 = 一个 `Patch`（`PatchSource::Human`），插件 = `PatchSource::Plugin(id)`，
   都走 `Patch::from_diff` + `UndoStack::push`（`undo.rs:72`、`:169`）；
3. `DocMap::build` 是**纯函数**（只吃 `&Tree`），插件钩子改完文本后**必须**重建它——
   这与 shaping 缓存"键变即失效"（`engine-capability-spec.md:1339`）同一机制，不需要清缓存接口；
4. **不给插件开 `hit_test`/`caret_rect`**：它们要的是 `NodeId`，几何由宿主算（H4：几何不让插件碰，
   `engine-capability-spec.md:1290` 表第 2 行）。

### 6.5 交付时的 5 个必答（PRD/AGENTS.md 要求，逐条对应本规格）

| 问题 | 本规格的回答 |
|---|---|
| 改了哪个不变量？ | ① `GlyphBox` 增加"簇区间"不变量（`cluster_start < cluster_end` 且是 UTF-8 边界）；② `Block` 增加"band 不重叠"不变量 |
| 哪个测试证明它？ | `test_glyphbox_carries_cluster_range`、`test_block_carries_vertical_metrics`（T-E1 验收） |
| 基线/样张是否需要变？ | **不需要**。两种新字段都不参与渲染（PDF/SVG/HTML 只读 `Line::baseline`/`glyph.x`，`layout.rs:230`–`231`），字节不变；`bash scripts/sample.sh` 的 PDF `sha256` 必须与改前相同（T-E1 的负控制之一） |
| 性能是否劣化？ | `Block` +12 B/块、`GlyphBox` +8 B/字形。一页 1568 字形 + 20 块 ≈ +12.7 KB/页（A4）——相对 8.7 MB/帧的画布与 32 MiB 图集可忽略；**要实测并贴数**（T-E1 验收加一条 `cargo test --release` 的 `size_of` 断言） |
| 是否需要 ADR？ | **不需要**：都在既有 ADR 的射程内（ADR-0002 定点、ADR-0003 egui、ADR-0011 单一素材、ADR-0018 簇）；但 `ShapeKey` 接线若动了 `T-24` 的容量上限（32 MiB），需在 PR 里引用 `engine-capability-spec.md:734` |

### 6.6 需先补规格（不可机检 / 无产品裁决的部分，别硬写）

| # | 缺什么 | 卡住谁 | 本规格的临时处置 |
|---|---|---|---|
| **N-1** | **点击版心内空白（无块）** 的产品行为 | T-E2/T-E6 | **已裁决（D-15，2026-12-13）：跳到最近段落末尾**。改 `hit_test` 的一处规则 + 一条测试 |
| **N-2** | **词语级双击**（需要分词词典/新依赖） | T-E4 | ✅ 已裁决（D-20）：**保持一字一选**（不引分词词典）；词级双击留 M2 |
| **N-3** | **光标/选区主题色与宽度**（设计交付物） | T-E5/T-E6 | ✅ 已裁决（D-20）：主题 token 化；光标 **2 逻辑像素品牌色**、选区 **15% 透明强调色**、闪烁 530 ms |
| **N-4** | **多栏**下的 `hit_test` 与 Up/Down（M2 分栏） | T-E2/T-E7 | ✅ 已裁决（D-20）：**M2 再做分栏**；届时 §2.3-5 与 §3.7 必须重写（记在此处，别届时空降） |
| **N-5** | **触摸/手写笔命中容差**（DPI 无关阈值） | T-E5 | ✅ 已裁决（D-20）：触摸 **2 mm ≈ 5.67 pt**；鼠标仍 0 容差 |
| **N-6** | **鸿蒙 IME 代理**（`ImeProxy.ets`，PRD F.4）：`eframe-ohos` 是否有 `set_ime_cursor_area` 等价物 | T-E6 的鸿蒙侧 | ✅ 已裁决（D-20）：**鸿蒙先不做**（缺设备/SDK）；桌面先行，装置清单进 spec-gaps S-20 类 |
| **N-7** | **撤销栈 500 ms 合并与 IME 提交**：两次快速 IME 提交会并成一步（`undo.rs:99`–`107`） | T-E6 | ✅ 已裁决（D-20）：**保留 500 ms 合并**；要"每次上屏一步"再改 `MERGE_WINDOW_MS` 语义（需 ADR） |
| **N-8** | **`layout_slides`（演示版）是否也进编辑闭环** | T-E6 | ✅ 已裁决（D-20）：本轮**只书版可编辑**；演示版编辑留 M2 |

---

## 7. 复核命令（照抄即可，全部本机可跑）

```bash
cd /Users/zhubinqi/Documents/创业项目/latex新时代客户端

# 本规格引用的事实基线
git rev-parse --short HEAD                       # 写规格时：f42eb9f（T-23 刚落，工作树干净）
wc -l crates/matia-core/src/layout.rs crates/matia-core/src/raster.rs \
      crates/matia-core/src/doc/mod.rs crates/matia-desktop/src/app.rs \
      crates/matia-desktop/src/engine.rs
grep -c '#\[test\]' crates/matia-desktop/src/*.rs | awk -F: '{s+=$2} END {print "desktop tests:", s}'
grep -n 'eframe = ' crates/matia-desktop/Cargo.toml     # =0.34.3（egui 同一行线）
grep -n 'zoom\|scale\|origin' crates/matia-core/src/raster.rs | head   # RasterImage 的三字段
grep -rn 'GlyphBox {' crates/ --include=*.rs            # 2 命中：定义 layout.rs:162 + 唯一构造 build.rs:556
grep -rn 'Block {' crates/ --include=*.rs               # 定义 layout.rs:199 + 唯一构造 stack.rs:321
grep -rln 'cluster_start' crates/matia-core/src/ --include=*.rs
#   2 个文件：line/mod.rs（簇区间的事实源）+ shape/mod.rs（HarfBuzz cluster 的接入口）
#   **layout.rs / build.rs 都不在其中** → 簇区间确实没穿到 LayoutResult（§2.1 的结论）

# egui 0.34.3 的 IME 能力（本规格 §4.3 的出处）
E=~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f
grep -n 'enum ImeEvent' -A14 $E/egui-0.34.3/src/data/input.rs
grep -n 'pub struct IMEOutput' -A10 $E/egui-0.34.3/src/data/output.rs
grep -n 'allow_ime = ime.is_some()' -A4 $E/egui-winit-0.34.3/src/lib.rs
grep -n 'set_ime_cursor_area' -A8 $E/egui-winit-0.34.3/src/lib.rs | head -20
grep -n 'o.ime = Some' $E/egui-0.34.3/src/widgets/text_edit/builder.rs

# 今天"编辑层 0 行"的证据
grep -rn 'hit_test\|caret\|selection' crates/ --include=*.rs
#   期望**恰好 1 命中**，且是 app.rs:21 的注释"要 hit_test，全仓 0 行，S-02"——即代码 0 行、注释 1 行。
#   任何一处出现真实现（非注释）就说明本规格已被别人先做，先 `git log -p` 对齐再动手。
ls crates/matia-core/src/edit 2>/dev/null || echo "edit/ 不存在（本规格要建）"
grep -n 'fn supports_incremental_relayout' -A3 crates/matia-core/src/facade.rs   # :72 返回 false
```

---

## 8. 术语与默认值（实现时照抄，别各自发明）

| 项 | 值 | 出处 |
|---|---|---|
| `zoom_milli` 的语义 | 每 pt 的画布像素数 × 1000 | §1.2（`raster.rs:78` 的 `scale`） |
| 光标闪烁周期 | 530 ms | §4.2（主流编辑器默认，占位；改它不需要 ADR） |
| 双击单元 | 汉字/假名 = 1 字 | §3.6（N-2） |
| 三击范围 | 整块 | §3.5 |
| 增量重排预算 | 16 ms | `budget.rs:42`–`45`（改它要 ADR） |
| 单页排版预算 | 30 ms | `budget.rs:32`–`35` |
| shaping 缓存上限 | 32 MiB（按字形数 LRU） | §5.5 / `engine-capability-spec.md:734` |
| IME 锚点 | `output.ime.rect` = 光标矩形（候选窗贴光标） | §4.3（`egui-winit/src/lib.rs:1129`–`1136`） |
| 选区高亮 | 矢量叠层，不进纹理、不进 PDF | §4.2 |

---

*本文件是规格，不含实现。任何一条被判"不可机检"的结论都已经移进 §6.6，并写清了缺什么。*
