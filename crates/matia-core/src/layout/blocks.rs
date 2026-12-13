// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 文本流类型：块/行/字形、块类型与块样式。
#![deny(missing_docs)]

use crate::doc::NodeProps;
use crate::geom::Length;
use skrifa::GlyphId;

use super::PageSetup;

/// 块类型（决定字号与段后距）。
///
/// D-11（v4）起标题有**三级**：`Node.props.heading_level` 是选择器，
/// 1/2/3 分别映射到 [`BlockKind::Heading1`] / [`BlockKind::Heading2`] / [`BlockKind::Heading3`]
/// （`heading_level` 缺省或为 0 时按节点 `kind` 走，`Heading` → `Heading1`）。
///
/// **三级标题今天共用 `PageSetup::heading_size` 一个字号**：`PageSetup` 里没有
/// 分级字号字段（模板表 U-01..U-05 还没定），分级字号走块级 `props.font_size`。
/// 这不是遗漏，是有意的：加分级字号字段会改 `PageSetup` 契约（`tests/contracts.rs` 钉着字段集），
/// 而块级属性通道已经能表达它。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    /// 一级标题（章）
    Heading1,
    /// 二级标题（节）
    Heading2,
    /// 三级标题（小节）
    Heading3,
    /// 正文段落
    Paragraph,
}

impl BlockKind {
    /// 是不是标题（三级都算）。
    pub fn is_heading(self) -> bool {
        matches!(
            self,
            BlockKind::Heading1 | BlockKind::Heading2 | BlockKind::Heading3
        )
    }

    /// 由 `NodeProps::heading_level` + 节点 `kind` 决定块类型。
    ///
    /// 规则（`docs/mta-spec.md` §3.1）：
    /// - `level` ∈ 1..=3 → 对应三级标题（**对任何节点都生效**：把一个 Paragraph 标成
    ///   `heading_level = 2` 就是把它变成二级标题，属性面板与插件都需要这条）；
    /// - 其余（`None`/0/4+）→ 按节点 `kind`：`Heading` → `Heading1`，`Paragraph`/
    ///   `Exercise`/`Text` → `Paragraph`。
    pub fn from_props(level: Option<u8>, kind_is_heading: bool) -> Self {
        match level {
            Some(1) => BlockKind::Heading1,
            Some(2) => BlockKind::Heading2,
            Some(3) => BlockKind::Heading3,
            _ if kind_is_heading => BlockKind::Heading1,
            _ => BlockKind::Paragraph,
        }
    }

    /// 标题层级（1–3；正文返回 `None`）。大纲/书签按它排序。
    pub fn heading_level(self) -> Option<u8> {
        match self {
            BlockKind::Heading1 => Some(1),
            BlockKind::Heading2 => Some(2),
            BlockKind::Heading3 => Some(3),
            BlockKind::Paragraph => None,
        }
    }
}

/// 一个块**生效**的样式：`PageSetup` 打底、`NodeProps` 覆盖后的结果。
///
/// 它是 props 通道的**唯一出口**：pass 1（`layout/build.rs`）用它算字号/行距/度量，
/// pass 2（`layout/stack.rs`）用它算段前段后距。两边都只看这个结构，不再回头读 `Node`。
///
/// 全默认的 `NodeProps` 解析出来的字段与 v3 的硬编码行为**逐位相同**：
/// `size = setup.heading_size / body_size`、`line_height = setup.line_height_permille`、
/// 段距 0 —— 这是"props 全默认时 PDF 逐字节不变"的结构性保证（不是碰巧）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BlockStyle {
    /// 块类型（决定收进 `Block` 后渲染器怎么解释它，也决定网格）
    pub(crate) kind: BlockKind,
    /// 生效字号
    pub(crate) size: Length,
    /// 生效行距千分比
    pub(crate) line_height_permille: i32,
    /// 段前距（`>= 0`；页首不叠加）
    pub(crate) space_before: Length,
    /// 段后距（`>= 0`）
    pub(crate) space_after: Length,
}

/// 行距合法区间（与 `PageSetup::validate` 同口径；越界的 props 视为未设置）。
const LINE_HEIGHT_RANGE: core::ops::RangeInclusive<i32> = 100..=10_000;

/// `NodeProps` + 节点类型 + `PageSetup` → 生效样式。
///
/// 越界值的处置写在 [`NodeProps`]：`font_size <= 0` 与 `line_height ∉ 100..=10000`
/// 一律按"未设置"回落，不报错（一条坏属性不该让整篇排不出来）；负的段距夹到 0
/// （负 vspace 会与分页游标的 `>= 0` 假设冲突，`layout/stack.rs` 的熔断不认负游标）。
pub(crate) fn style_for(props: &NodeProps, kind: BlockKind, setup: &PageSetup) -> BlockStyle {
    let base_size = if kind.is_heading() {
        setup.heading_size
    } else {
        setup.body_size
    };
    let size = match props.font_size {
        Some(s) if s.milli() > 0 => s,
        _ => base_size,
    };
    let permille = match props.line_height {
        Some(v) if LINE_HEIGHT_RANGE.contains(&(i32::from(v))) => i32::from(v),
        _ => setup.line_height_permille,
    };
    let clamp0 = |l: Option<Length>| match l {
        Some(v) if v.milli() > 0 => v,
        _ => Length::ZERO,
    };
    BlockStyle {
        kind,
        size,
        line_height_permille: permille,
        space_before: clamp0(props.space_before),
        space_after: clamp0(props.space_after),
    }
}

/// 无 props 时的样式（`layout_blocks` / `layout_slides` 走这条：公开 API 没有 props 通道）。
pub(crate) fn style_from_kind(kind: BlockKind, setup: &PageSetup) -> BlockStyle {
    style_for(&NodeProps::default(), kind, setup)
}

/// 一个已定位的字形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphBox {
    /// 字形 ID
    pub gid: GlyphId,
    /// 该字形对应的原始字符（文本层用，避免事后反查 cmap 时撞车）
    pub ch: char,
    /// 相对版心左边缘的 x
    pub x: Length,
    /// 基线 y（距版心顶部向下）
    pub baseline: Length,
    /// 步进
    pub advance: Length,
    /// 字号
    pub size: Length,
    /// 本字形所属**簇**在**块文本**中的字节起点（含）。
    ///
    /// 块文本 = `paragraphs_indexed` 的第 3 项（聚合块是"子节点 text 用空格拼接"后的串），
    /// **不是** `Node.text`：两者在聚合块上不同（编辑层规格 §3.4——直接按节点写回会把
    /// 子节点文本整段吃掉）。来源是 `line::Token::cluster_start`，在
    /// `layout::build::place_line` 的落点处一并带走。
    ///
    /// 为什么必须落在 `GlyphBox` 上（而不是事后用 `ch` 反查）：一个簇可以是一个字形覆盖
    /// 多个码点（连字）、也可以是多个字形同一簇（阿语 `لا`），还可以在字体缺字处**没有**
    /// 对应字形——`ch` 反查三种情况都会错位（编辑层规格 §2.1 的三条理由）。
    ///
    /// 用 `u32` 而不是 `usize`：单块文本 > 4 GiB 不在排版设计范围内，`usize` 在这里没有
    /// 语义收益，只会让每字形的排版元数据变宽。
    pub cluster_start: u32,
    /// 簇的字节终点（**不含**）。**不变量**：`cluster_start < cluster_end`，两端都是块文本
    /// 的 UTF-8 字符边界；多字形簇（阿语 lam-alef）的每个字形共享同一对区间，
    /// 同一簇内任意字形对编辑层的答案必须相同（编辑层规格 §2.4-c）。
    pub cluster_end: u32,
}

/// 一行：字形序列（已定位）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// 字形
    pub glyphs: Vec<GlyphBox>,
    /// 基线 y
    pub baseline: Length,
    /// 该行**实现宽度**（两端对齐后含胶的伸缩；末行为自然宽）。
    ///
    /// 它与 `glyphs` 的 x 位置同源（同一个伸缩比、同一个定点口径），
    /// 因此 G6 用它量"行宽误差"，不会被"自己报一个好数字"骗过。
    pub width: Length,
    /// 该行 badness（来自 KP）
    pub badness: i64,
}

/// 文档内**全局稳定**的块标识：书版与演示版同一块同 id（动效按此寻址）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockId(pub u32);

/// 页底注区块的保留 `BlockId`（T-016）。
///
/// 注区不是文档节点（没有可编辑的源文本），但必须落进 `Page::blocks` 才能让三个
/// 渲染器零改动地画出来；因此给"每页一个注区块"一个**保留 id**：
///
/// - 它是 `u32::MAX`，与文本块 id（`0..文本块数`）和生成块 id（`Table`/`TOC`/
///   `PageNumber`，紧随文本 id 之后）都不可能相撞；
/// - **每页至多一个**注区块，`Block::fragment` 记该页在输出里的页下标（0 起）；
/// - 没有引用的页不产注区块（不产空块）。
///
/// 这是 T-016 的公开可观测契约：验收测试用它把"注文行"与正文行区分开。
/// 后续若把注区升级成 `PageItem` 通道，本常量应随之废弃（见 R-11）。
pub const FOOTNOTE_AREA_ID: BlockId = BlockId(u32::MAX);

/// 页眉块使用的保留 `BlockId`（TD-16 / T-077）。
///
/// 与 [`FOOTNOTE_AREA_ID`] 同一套约定：页眉不是文档节点（没有可编辑的源文本），但必须
/// 落进 [`PageItem::Furniture`] 的 [`Block`] 才能让四个渲染器零改动地画出来，因此给
/// "每页页眉块"一个**保留 id**：
///
/// - `u32::MAX - 1` 与文本块 id（`0..文本块数`）、生成块 id（表格/目录/页码，紧随文本 id
///   之后）以及 [`FOOTNOTE_AREA_ID`]（`u32::MAX`）都不可能相撞；
/// - **每页至多一个**页眉块，`Block::fragment` 记该页在输出里的页下标（0 起）；
/// - 它只出现在 `Page.items`，**不**进 `Page.blocks`（页眉不参与分页/正文文本层；
///   契约见 `tests/headers_footers.rs::test_furniture_not_in_content_blocks`）。
pub const FURNITURE_HEADER_ID: BlockId = BlockId(u32::MAX - 1);

/// 页脚块使用的保留 `BlockId`（TD-16 / T-077）。同 [`FURNITURE_HEADER_ID`] 的约定。
pub const FURNITURE_FOOTER_ID: BlockId = BlockId(u32::MAX - 2);

/// 页眉页脚的字号（D-20 第 16 条：9pt = 9000 毫点；TD-16 / T-077）。
pub const FURNITURE_SIZE_MILLI: i32 = 9_000;

/// 一个块（标题或段落）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// 稳定 id（= 块在文档中的序号，跨版式一致）
    pub id: BlockId,
    /// 跨页片段号（0 起）；同一块被拆到多页时递增，`(id, fragment)` 唯一
    pub fragment: u16,
    /// 类型
    pub kind: BlockKind,
    /// **块文本**（T-073 / S-19 的通道，见 `docs/adr/0024-layoutresult-block-text.md`）。
    ///
    /// 定义与编辑层规格 §2.1/§3.4 的"块文本"**同一个字符串**：pass 1 实际拿去
    /// tokenize 的那一份（标题在编号入口下含 `编号 + 全角空格`；聚合块是子节点
    /// text 用空格拼接后的串，**不是** `Node.text`）。
    ///
    /// # 为什么需要它
    ///
    /// `GlyphBox` 只带簇的**字节区间**，不带源文本；空白（KP 胶）不产字形、连字
    /// 一个字形覆盖多个码点，所以"从字形反推标题"必然丢空格、只能拿到连字首码点
    /// （S-19 实测：`/Outlines` 标题与文本层都受损）。有块文本以后：
    /// - PDF `/Outlines` 的 `/Title` 直接用本字段（逐字保真，含空白/多码点）；
    /// - 文本层按 `[cluster_start, cluster_end)` 把簇映射到本字段的区间，空白按
    ///   源顺序补进相邻字形的 ToUnicode 映射（100% 序列保真，ADR-0024 §3）。
    ///
    /// # 契约（不变量）
    ///
    /// - 普通文本块：**非空**，且每个字形的 `[cluster_start, cluster_end)` 都是
    ///   本字段的合法 UTF-8 字节区间（`cluster_start < cluster_end`）；
    /// - **生成块（R-33 起）**：表格块 / 目录块 / 页码块 / 页底注区块也带块文本，
    ///   内容等式写在各自的构造点（`layout/table.rs::to_built_block`、
    ///   `layout/build.rs::build_toc_block`、`layout/stack.rs::append_note_block`）：
    ///   - 表格块：每表行 = 该行单元格文本按视觉顺序用单个 ASCII 空格连接，行间不加
    ///     分隔符；
    ///   - 目录块：每个目录条目 = 标题（与标题块文本同源，编号入口下含 `编号 + 全角
    ///     空格`）+ 页码标签，条目间不加分隔符；
    ///   - 页码块：页码标签本身（它本来就是 `Flow::Text`，走普通文本块通道）；
    ///   - 页底注区块：每条注 = 页内编号 + 注文源文本，注间不加分隔符。
    /// - 生成块的簇区间同样是本字段的合法 UTF-8 字节区间（构造时按段整体平移），所以
    ///   与普通文本块走**同一条** `render/pdf.rs::text_items` 映射路径；只有定高盒
    ///   （`Flow::Fixed` 的 Rule 等）没有字形，仍为空串（渲染侧没有可映射内容）；
    /// - 同一块的多个跨页片段**各带完整块文本**（片段只是行的子集，簇字节偏移是
    ///   块内绝对偏移，不做片段切片）。
    ///
    /// 本字段**不参与排版几何**：三个渲染器的字形位置只读 `lines`；加它不改变任何
    /// 既有产物字节，唯一有意的产物变化是本字段被消费后的书签标题/文本层内容。
    pub text: String,
    /// 行
    pub lines: Vec<Line>,
    /// **块（准确说是"这一片段"）在页内的顶部 y**：该片段首个字形所在行的
    /// **行框顶** = `lines[0].baseline − 该块字号的 hhea ascent`。
    ///
    /// 坐标系与 `Line::baseline` 相同：原点 = 版心左上、y 向下、定点 1/1000pt
    /// （ADR-0002）。它是**页内绝对坐标**，不是排版游标的当时值——每页都从版心顶
    /// 重新起算，所以同一块被拆成 `fragment = 1,2,…` 时每片段各带自己的 `top`，
    /// **换页后不再归零**（旧实现在此恒为 0，见 `docs/tech-debt.md` 与提交 `f369d0e`）。
    ///
    /// 契约（`crates/matia-core/tests/top_semantics.rs` 钉住）：
    /// - `top ≤ lines[0].baseline`：行框顶必须落在首行基线**上方**；
    /// - 同一页内按 `blocks` 顺序不重叠：`blocks[i].top ≥ blocks[i-1]` 的末片段底
    ///   （= 末行基线 + 该块字号的 descent）；
    /// - 换页后的片段 `top` 由该页首个留存行的基线决定（孤寡行回退不影响它）。
    ///
    /// 为什么是「基线 − ascent」，而不是另两种候选：
    /// - 不用「首行基线」本身：浮动体放置、表格垂直居中要的是块的**顶边**，
    ///   基线只是块内的一条内线；
    /// - 不用「基线 − ascent − 行距上半份」（=`first_baseline` 的输入，真正的行框顶）：
    ///   那会把 `line_height_permille`（版式参数）掺进块的几何，同一份内容在书版与
    ///   演示版下顶边不同，跨版式比较失去意义；`ascent` 是纯字体度量，与版式无关。
    ///   这也正是 TeX 里盒子的 `height`（基线以上部分）口径。
    ///
    /// 渲染器**不读**本字段（PDF/HTML/SVG 只按 `Line::baseline` 落笔），
    /// 所以修正语义不改变任何产物字节；浮动体/表格居中/跨页续接才是它的消费者。
    pub top: Length,
    /// 该块字号的 hhea ascent（1/1000 pt，向上为正）。来源是 pass 1 的 `KindMetrics`
    /// （`layout/build.rs`），pass 2 只把它穿到 `Block` 上，零额外计算。
    ///
    /// 消费者是编辑层：`hit_test` 的输入签名里**没有字体**（编辑层规格 §2.2），没有
    /// `ascent`/`descent` 就无法把"点击的 y"归到某一行（只能用相邻 baseline 中点凑，
    /// 块首/块尾与段后距处必然猜错）。渲染器同样不读它（与 `top` 同）。
    pub ascent: Length,
    /// 该块字号的 hhea descent（**正数**，1/1000 pt）。与 [`Block::ascent`] 同源。
    ///
    /// 行带的下半边界 = `行基线 + descent`；与 `ascent` 一起把一行在纵向上的可点击区间
    /// 与分页判据（`stack.rs::line_bottom`）钉成同一个口径。
    pub descent: Length,
    /// 该块的行距（1/1000 pt）= `max(line_height_permille × 字号, ascent + descent)`
    /// （STD-T16，唯一实现在 `layout::line_pitch_at`）。来源 `KindMetrics::pitch`。
    ///
    /// 消费者是编辑层：Up/Down 键的"视觉行"移动按 `baseline ± pitch` 推（编辑层规格 §3.7），
    /// 没有它就只能从行序列里反推，跨片段时必然差一行。
    pub pitch: Length,
}
