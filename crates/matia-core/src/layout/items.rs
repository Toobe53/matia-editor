// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 页级输出类型：页、布局结果、非行内容通道（表切片/图/线/页眉页脚）。
#![deny(missing_docs)]

use std::sync::Arc;

use crate::geom::Length;
use crate::outline::PathCmd;
use crate::page::Grid;

use super::blocks::{Block, BlockId};
use super::PageSetup;

/// 一页。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// 块
    pub blocks: Vec<Block>,
    /// 本页的基线网格：页内所有 `Line::baseline` 都落在它上面（T3）
    pub grid: Grid,
    /// **非行内容通道**（P3，`engine-capability-spec.md` §6.3）：表切片 / 分隔线 / 图 / 公式。
    ///
    /// **字段只增，旧语义不变**：序列化与三个渲染器（PDF/HTML/SVG）读
    /// [`Page::blocks`]，`items` 是给表格/浮动体的通道。**无表格/无图/无注文档的 `items`
    /// 恒为空**（因此产物与改前**逐字节相同**，I2 黄金判据见 `tests/two_pass_identity.rs` 与
    /// `bash scripts/sample.sh` 的三份 sha256）；含表格文档从 T-020 起在表格片段处产
    /// [`PageItem::Rule`]（三线表框线，D-20 第 15 条）；含图文档从 T-017 起经
    /// [`layout_with_resources`] 在图的页内矩形处产 [`PageItem::Image`]（96dpi 定宽 +
    /// 题注同页）；**有脚注的页**在注区块顶上方产 [`PageItem::RuleSegment`]（注区分隔线，
    /// D-20 第 13 条：版心宽 30%、线宽 0.5pt，见 `layout/stack.rs::append_note_block`）。
    /// 默认入口 [`layout`] **不接资源表**，所以样张（无图/无注）的 `items` 恒为空。
    ///
    /// 一旦某个构造点开始产非空 `items`，渲染器必须同批消费它（spec §6.3 的
    /// MT-4001 门禁判据：静默丢表/图比报错更坏）。
    pub items: Vec<PageItem>,
}

/// 布局结果：所有输出的唯一素材（ADR-0011 第 1 层）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutResult {
    /// 页面设置
    pub setup: PageSetup,
    /// 页
    pub pages: Vec<Page>,
    /// 字形总数（用于快速冒烟比较）
    pub glyph_count: usize,
}

// ─────────────────────────────────────────────────────────────────────────────
// P3 通道（engine-capability-spec §6.1–6.3）
//
// 这一段的类型是"为表格/图/公式铺路"的**纯增量**：今天除 `PageItem`/`TableSlice`
// 外全部是 `pub(crate)`，渲染器与序列化一个字节都不读（I2 黄金判据）。
// `Page.items` 为空时 pass 2 的产物与改前逐字段相同（`tests/two_pass_identity.rs`）。
// ─────────────────────────────────────────────────────────────────────────────

/// 落进页的**非行内容**（P3 通道，`engine-capability-spec.md` §6.3）。
///
/// 坐标系与 [`Block::top`] 完全相同：页内绝对 y、原点 = 版心左上、y 向下（ADR-0002 定点）。
/// 排版侧今天的构造点有三处：T-020 的表格三线表框线（[`PageItem::Rule`]，由
/// `layout/stack.rs` 落页时按 `Placement::rules` 产出）、T-017 的图
/// （[`PageItem::Image`]，由 [`layout_with_resources`] 的图盒落页时产出）与注区分隔线
/// （[`PageItem::RuleSegment`]，由 `layout/stack.rs::append_note_block` 在有注页产出）。
/// `Text`/`TableSlice` 仍未构造。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageItem {
    /// 行盒（正文）。今天正文走 [`Page::blocks`]；本变体是"行也走 items"的将来通道，
    /// **本轮不构造**（构造即意味着渲染器要同批改为消费 `items`）。
    Text(Block),
    /// 跨页表的片段（T-015 构造；覆盖完整性不变量 T1..T4 见 spec §6.3）。
    TableSlice(TableSlice),
    /// 水平线（T-014 分隔线 / T-020 表格三线表框线构造；横向范围 = 版心宽）。
    Rule {
        /// 页内绝对 y（与 [`Block::top`] 同口径）
        top: Length,
        /// 线宽（也即占高）
        thickness: Length,
    },
    /// **任意横向范围**的水平线段（注区分隔线，D-20 第 13 条 / T-060 规格
    /// `docs/dev/content-format-rules.md` §1：版心宽 30%、位于注区顶部）。
    ///
    /// 几何与 [`PageItem::Rule`] **同一套坐标口径**（`docs/dev/coordinate-contract.md`）：
    /// `left`/`top` 是版心左上为原点的页内绝对坐标（y 向下、1/1000pt），
    /// `width`/`thickness` 是页内绘制尺寸；线带占 `y ∈ [top, top+thickness]`，
    /// 线**中心**在 `top + thickness/2`。渲染器只允许经 [`page_point`] 做 L1→L2 换算（H3）。
    ///
    /// # 为什么不给 [`PageItem::Rule`] 加 `left`/`width` 字段
    ///
    /// `Rule` 的语义被钉死为"**版心宽**横线"：三个渲染器都按 `setup.content_width()`
    /// 出线，`stack.rs` 的三线表构造点、`tests/raster_rule.rs` / `tests/table_split.rs` /
    /// `render/registry.rs` 的规则算子断言与 `tests/robustness_adversarial.rs` 的手搓
    /// 夹具都按"`Rule` 只有 `top`/`thickness` 两个字段"写死。给 `Rule` 加字段意味着
    /// 同批改**所有**构造点与断言（`Rule { top, thickness }` 的结构体字面量在测试里
    /// 出现十余处），且会让"整宽线"与"指定宽度线"在同一个变体里靠字段默认值区分——
    /// 那是把两种语义压进一个类型。所以这里用**新变体**（additive）：`Rule` 的既有
    /// 构造点、三线表渲染与全部断言一字不改（无表格/无注文档的产物因此逐字节不变）。
    RuleSegment {
        /// 线段左缘（版心内坐标；版心左缘 = [`Length::ZERO`]）
        left: Length,
        /// 线段宽（水平跨度；`thickness` 是纵向线宽，两者不同）
        width: Length,
        /// 线带**顶**的页内绝对 y（与 [`PageItem::Rule::top`] 同口径；线带占
        /// `[top, top + thickness]`）
        top: Length,
        /// 线宽（纵向厚度）
        thickness: Length,
    },
    /// 图（T-075 图像管线 v1）：已解码的 RGBA8 像素 + 页内矩形（与 [`Block::top`] 同口径）。
    ///
    /// # 为什么不走 [`Page::blocks`]
    ///
    /// `Block` 是**文字流**的载体：它携带行、字形、基线网格，渲染器按 `lines[].glyphs`
    /// 逐字形出图。图没有行/基线/字形，硬塞进 `Block` 只会让「文字流」与「定位盒子」两种
    /// 语义混在一张表里（并且 `layout/build.rs` 的断行、`stack.rs` 的孤寡行/回滚都会
    /// 被迫理解图）。所以图走 `Page::items` 这条**非行内容**通道：
    /// 排版只负责给它一个页内矩形，三格式渲染器各自把它变成原生图元
    /// （PDF `/XObject /Image`、SVG `<image>`、HTML `<img>`）。
    ///
    /// `pixels` 用 `Arc<[u8]>`：同一页/跨页复用同一张图时只存一份像素，且
    /// `Debug/Clone/PartialEq/Eq` 全部可派生（`Arc<[u8]>` 的 `PartialEq` 比内容，
    /// 语义上就是"像素相同"）。
    Image(PageImage),
    /// 页眉/页脚的一行文字（TD-16 / T-077）：9pt、位于**页边距区**（页眉基线是负 y、
    /// 页脚基线大于版心高），由 [`layout_with_furniture`] 按页追加。
    ///
    /// # 为什么不走 [`Page::blocks`]
    ///
    /// `Page.blocks` 是**正文流**：它参与分页、孤寡行、基线网格、PDF 正文文本层序列、
    /// 编辑层命中与桌面壳的块映射。页眉页脚恰好全部相反——不占版心高、不进正文文本层、
    /// 不可编辑、不影响分页（规格 `docs/dev/header-footer-spec.md` §2）。所以它走
    /// `items` 这条**非行内容**通道，渲染器从 `items` 画它；[`Block`] 只复用文本流的
    /// 结构（行 + 字形 + 块文本），不复制一套新的文字模型。
    ///
    /// 契约：
    /// - `id` ∈ {[`FURNITURE_HEADER_ID`], [`FURNITURE_FOOTER_ID`]}，`fragment` = 该页下标（0 起）；
    /// - `top` / `lines[].baseline` 是页内绝对 y（版心左上为原点、y 向下、1/1000pt）：
    ///   页眉为**负值**、页脚大于 `content_height`；
    /// - 渲染器只允许经 [`page_point`] 做 L1→L2 换算（H3），**不得**对负 y / 超版心做
    ///   内容裁剪（页眉页脚本来就在版心外，规格 §2）。
    Furniture(Block),
    /// 定点矢量路径。路径指令坐标相对 `left/top`，y 向上；`left/top` 是版心左上原点、
    /// y 向下的页内绝对位置。渲染器经 `page_point` 定位，再用路径局部坐标绘制。
    Vector(PageVector),
}

/// 一条页面矢量路径（坐标与 `matia-graphics::Path` 的局部坐标同源）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageVector {
    /// 相对位置 x（版心左缘原点，1/1000pt）。
    pub left: Length,
    /// 相对位置 y（版心顶缘原点、向下，1/1000pt）。
    pub top: Length,
    /// 局部路径（1/1000pt，y 向上）。
    pub path: Vec<PathCmd>,
    /// 绘制方式。
    pub paint: VectorPaint,
    /// 描边宽度（仅 Stroke/FillStroke 使用）。
    pub stroke_width: Length,
}

/// 矢量路径绘制方式（颜色固定为黑色）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorPaint {
    /// 非零环绕填充。
    Fill,
    /// 黑色描边。
    Stroke,
    /// 黑色填充并描边。
    FillStroke,
}

/// 一张已解码的图 + 它在页内的目标矩形（T-075）。
///
/// 坐标口径与 [`Block::top`] 相同：`left/top` 是**版心左上**为原点的页内绝对坐标、
/// y 向下、1/1000pt 定点；`width/height` 是页内绘制尺寸（pt），与 `px_w/px_h` 独立——
/// 排版可以缩放图片。渲染器只允许经 [`page_point`] 做 L1→L2 换算（H3）。
///
/// `pixels` 必须是 `px_w × px_h × 4` 字节的 RGBA8（[`crate::doc::resources::decode_png`]
/// 的输出保证这一点）；不满足时渲染器**跳过**该图（防御性检查，正常解码路径不可达）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageImage {
    /// 像素宽（1..=4096）
    pub px_w: u32,
    /// 像素高（1..=4096）
    pub px_h: u32,
    /// RGBA8 像素（`len() == px_w * px_h * 4`），跨页共享
    pub pixels: Arc<[u8]>,
    /// 页内矩形左缘（版心坐标，y 向下）
    pub left: Length,
    /// 页内矩形顶（与 [`Block::top`] 同口径）
    pub top: Length,
    /// 页内绘制宽
    pub width: Length,
    /// 页内绘制高
    pub height: Length,
}

/// 一段跨页表的切片（spec §6.3）：首片 `fragment == 0`，续片递增。
///
/// 与 `Block` 的片段号同语义；同一 `id` 的所有切片按页序 `rows` 首尾相接且并集为
/// `0..rows.len()`（不变量 T1）。T-015 最终采用**行块策略**（一行 = 一个 `Block` 的
/// 一行），本变体至今未构造；跨页表的视觉框线改走 [`PageItem::Rule`]（T-020）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableSlice {
    /// 稳定块 id（与 [`BlockId`] 同源）
    pub id: BlockId,
    /// 片段号：0 = 首片
    pub fragment: u16,
    /// 本片顶（页内绝对坐标；与 [`Block::top`] 同口径）
    pub top: Length,
    /// 本片占高（含框线/表头重复）
    pub height: Length,
    /// 本片包含的表行区间 `[start, end)`
    pub rows: core::ops::Range<usize>,
    /// 续片是否重印表头（`rows.start < header_rows` 时为 false）
    pub repeat_header: bool,
    /// 首片：画上框线 + 表头下线
    pub first: bool,
    /// 末片：画下框线
    pub last: bool,
}
