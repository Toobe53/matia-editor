// SPDX-License-Identifier: Apache-2.0
//! 布局：语义树 → 页面（行 + 字形位置）。
//!
//! 这是"一份文件多种输出"的同源点：PDF/HTML/SVG 都只消费 `LayoutResult`。
//! 本模块禁止 f32/f64 参与长度计算（ADR-0002），仅在接字体度量时用 f32 并立刻量化。
//!
//! 布局分两 pass（开发文档 §23）。本文件只放**门面**与页级数据模型：
//!
//! ```text
//! pass 1  build : (BlockKind, String) → Vec<BuiltBlock>   断行 + 行内定位（唯一碰字体）
//! pass 2  stack : Vec<BuiltBlock>      → Vec<Page>        分页 + 孤寡行 + 基线网格（不碰字体）
//! ```
//!
//! 拆分是**纯重构**：两 pass 串起来的行为与旧的单函数逐字节相同（§23 验收判据）。
#![deny(missing_docs)]

pub(crate) mod build;
pub(crate) mod stack;
pub(crate) mod table;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::doc::resources::DecodedImage;
use crate::doc::{NodeProps, Tree};
use crate::geom::Length;
use crate::page::{float_area_ok, Grid};
use crate::shape::features::ShapeFeatures;
use crate::shape::script::Script;
use skrifa::{FontRef, GlyphId};

/// 页面设置。
///
/// **契约类型**：字段只能**追加**，不许删/改语义（`tests/contracts.rs::test_contract_page_setup_fields`
/// 钉着；`#[non_exhaustive]` 让外部 crate 只能通过预设构造函数拿值）。
/// 追加字段必须给默认值，且该默认值不许改变既有行为 —— 见 `shape_features` 的文档。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct PageSetup {
    /// 页宽
    pub width: Length,
    /// 页高
    pub height: Length,
    /// 页边距（四边相同，骨架简化）
    pub margin: Length,
    /// 正文字号
    pub body_size: Length,
    /// 标题字号
    pub heading_size: Length,
    /// 行距千分比（1500 = 1.5 倍）
    pub line_height_permille: i32,
    /// 整形特性开关（ADR-0018 第 5 项 / T-25）。**字段只增不删**，追加在最后。
    ///
    /// 默认值是 D-04 的结论：中文文档默认开 `kern`/`liga`（`ShapeFeatures::default()`）。
    /// 阿语强制项不在这里表达 —— 它在 `ShapeFeatures::effective_for(script)` 里按 run 叠加，
    /// 因为同一份文档里中英与阿语 run 共用同一个 `PageSetup`。
    ///
    /// **今天没有任何排版代码读这个字段**（`shape/` 还没接进 `line/`，见 T-22），
    /// 所以它不影响任何几何、也不影响 PDF 字节 —— 这是有意的分工：T-25 只把"特性决策"
    /// 落成可传递的数据，接线是 T-22 的事。D-04 的几何后果（中英混排变窄）会在 T-22
    /// 接线时出现，届时 `baselines/` 与样张必须重新 bless（不许"顺手接受"，见 ADR-0018
    /// 推翻条件表第 3 行）。
    pub shape_features: ShapeFeatures,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self::a4_default()
    }
}

impl PageSetup {
    /// 校验：参数非法时返回 MT-2002/5001，而不是产出空白页。
    pub fn validate(&self) -> crate::error::Result<()> {
        use crate::error::{Code, MatiaError};
        if self.margin.milli().saturating_mul(2) >= self.width.milli() {
            return Err(MatiaError::new(
                Code::LayoutPageTooShort,
                "margin*2 >= width",
            ));
        }
        if self.margin.milli().saturating_mul(2) >= self.height.milli() {
            return Err(MatiaError::new(
                Code::LayoutPageTooShort,
                "margin*2 >= height",
            ));
        }
        if !(100..=10_000).contains(&self.line_height_permille) {
            return Err(MatiaError::new(
                Code::InternalInvariant,
                "line_height_permille 必须在 100..=10000",
            ));
        }
        if self.body_size.milli() <= 0 {
            return Err(MatiaError::new(
                Code::InternalInvariant,
                "body_size 必须 > 0",
            ));
        }
        Ok(())
    }

    /// A4 竖版，25mm 边距，正文 10.5pt，标题 18pt，行距 1.5。
    pub fn a4_default() -> Self {
        Self {
            width: Length::from_mm(210),
            height: Length::from_mm(297),
            margin: Length::from_mm(25),
            body_size: Length::from_milli(10_500),
            heading_size: Length::from_milli(18_000),
            line_height_permille: 1500,
            // 产品默认文档是中文讲义 → D-04 的 kern/liga（阿语 run 由 effective_for 叠加）
            shape_features: ShapeFeatures::for_script(Script::Han),
        }
    }
    /// 演示版 16:9 预设（docs/dev/dual-layout.md）
    pub fn slide_16x9() -> Self {
        Self {
            // 13.333×7.5 in = 960×540 pt（精确值，不用 mm 近似）
            width: Length::from_milli(960_000),
            height: Length::from_milli(540_000),
            margin: Length::from_mm(40),
            body_size: Length::from_milli(24_000),
            heading_size: Length::from_milli(40_000),
            line_height_permille: 1400,
            // 演示版同样按中文默认：同一份文档切 A4/讲义两种版式时，特性不该跟着变，
            // 否则"同源多输出"会因为版式不同而排出不同字形（ADR-0011 第 1 层的反面）
            shape_features: ShapeFeatures::for_script(Script::Han),
        }
    }

    /// 版心宽度
    pub fn content_width(&self) -> Length {
        let w = self.width - self.margin - self.margin;
        if w.milli() < 0 {
            Length::ZERO // 正常路径已被 validate() 拦住
        } else {
            w
        }
    }
    /// 版心高度
    pub fn content_height(&self) -> Length {
        let h = self.height - self.margin - self.margin;
        if h.milli() < 0 {
            Length::ZERO
        } else {
            h
        }
    }
    /// 某一字号的正文行高
    pub fn line_height(&self, size: Length) -> Length {
        Length::from_em_per_mille(size, self.line_height_permille)
    }
}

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

/// 演示版排版：**一块一屏**（`docs/dev/dual-layout.md` §3）。
///
/// 每个块独立排入一屏；块高于版心时按行拆分到连续多屏（唯一例外）。
pub fn layout_slides(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> LayoutResult {
    // T-072：编号在**整份块序列**上算一次，再逐块排——否则每个标题块单独编号会全变成
    // "1"，双版式契约（`docs/dev/dual-layout.md`：flow 与 deck 字形序列相同）当场破。
    let numbered = number_heading_blocks(blocks);
    let mut pages = Vec::with_capacity(blocks.len());
    let mut glyph_count = 0usize;
    let mut offset = 0u32;
    for b in &numbered {
        // 逐块单独排版：一个块 = 一个 Page（超高块会自然分成多页）
        // id_offset 保证跨版式同一块同 id（动效按 id 寻址）
        let styles = [style_from_kind(b.0, setup)];
        let one =
            match layout_blocks_styled_at(std::slice::from_ref(b), &styles, font, setup, offset) {
                Ok(one) => one,
                Err(_) => return empty_result(setup),
            };
        glyph_count += one.glyph_count;
        offset += one
            .pages
            .iter()
            .map(|p| p.blocks.len() as u32)
            .max()
            .unwrap_or(1);
        pages.extend(one.pages);
    }
    LayoutResult {
        setup: *setup,
        pages,
        glyph_count,
    }
}

/// **坐标契约（docs/dev/coordinate-contract.md）**
///
/// 把排版坐标（版心左上、y 向下）换算成页面坐标（纸张左上、y 向下、单位 pt）。
/// **渲染器只允许通过这里取坐标**，禁止自己写 `h - y`。
pub fn page_point(res: &LayoutResult, x: Length, baseline: Length) -> (f64, f64) {
    let m = res.setup.margin.to_pt_f64();
    (m + x.to_pt_f64(), m + baseline.to_pt_f64())
}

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

/// 一页的占用状态（P3，`engine-capability-spec.md` §2.3）：pass 2 的**唯一分页依据**。
///
/// T-008 做的是**零行为**的记账替换：把 `layout/stack.rs` 原有的三处内联观察
/// （`cursor_y` / `page_has_block` / `frag_lines`）收进本结构，逐行等价、产物逐字节不变。
/// E-6 的修正（换页把 `frag_lines` 归零、`overflows` 只用 `has_content` 判据）属于
/// T-009，本轮**有意不做**——那会改变行为，破坏 I2。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageCursor {
    /// 已占用高度：从版心顶到最后一个占位物底边（含段后距），= 旧 `cursor_y`
    pub(crate) used: Length,
    /// 页上是否已有内容（旧 `page_has_block` 的等价观察）。
    ///
    /// 本轮由"行落进页"置真（[`PageCursor::place_line`]），与原实现"块末置真"在
    /// `frag_lines == 0` 的所有可达状态上等价（见 `layout/stack.rs` 的 `page_empty`）。
    pub(crate) has_content: bool,
    /// 本片段已收进本页的行数（旧 `frag_lines`）。
    ///
    /// **换页时不归零**：旧实现的 `frag_lines` 也没有归零（E-6 的一部分），本轮是
    /// 零行为改造，归零属 T-009 的结构修复。
    pub(crate) frag_lines: usize,
    /// 本块跨页片段号（与 `Block::fragment` 同源；旧 `fragment`）
    pub(crate) fragment: u16,
}

impl PageCursor {
    /// 初始游标：版心顶、空页、片段号 0、零行。
    pub(crate) fn new() -> Self {
        Self {
            used: Length::ZERO,
            has_content: false,
            frag_lines: 0,
            fragment: 0,
        }
    }

    /// 换页：游标回到版心顶、页变空、片段号 +1。
    ///
    /// T-009 起**同时**清 `frag_lines`（E-6 的结构修复，§2.3 规则 3）：
    /// 换页后"本片段已收进本页的行数"必须归零，否则 `frag_lines > 0` 的残值会让
    /// 空页看起来"有内容"——那正是 TD-23 里 `page_empty` 双条件的第二半。
    ///
    /// 行为等价性：`frag_lines` 的唯一用途是（a）孤寡行回退时 `min(bi-at, frag_lines)`
    /// 的防御与（b）块末"本页是否还有本块的行"。换页归零后（a）的 `min` 仍不约束
    /// （`at >= frag_start` 保证 `bi-at <= 本页片段行数`），（b）在块收口时本块必有
    /// 落页行——所以对合法文档逐行等价，由 `tests/two_pass_identity.rs` 与样张 sha 兜底。
    ///
    /// 注意：这里**不**处理 `RetreatBudget`。§2.5 字面写的是"`open_page()` 清空额度"，
    /// 但撤回本身就会调用本方法换页，字面照做等于"每次撤回后重新获得额度"，
    /// E-6 的 3 行块/2 行容量会无限退到闸 2，额度形同虚设。实际语义见
    /// [`RetreatBudget`] 的文档：额度在**块**级累计，由 `plan_placements` 在
    /// "正常换页（非撤回引起）"时显式 `reset()`（批准过的偏离，见 T-009 报告）。
    pub(crate) fn open_page(&mut self) {
        self.used = Length::ZERO;
        self.has_content = false;
        self.frag_lines = 0;
        self.fragment += 1;
    }

    /// 开始一个新块：片段号与本片段行数归零（页面的 `used` / `has_content` 保留）。
    ///
    /// 与改前逐行等价的关键：原实现把 `fragment` / `frag_lines` 声明在**块循环内**，
    /// 每块从 0 起算；这里显式建模同一条语义。
    pub(crate) fn begin_block(&mut self) {
        self.fragment = 0;
        self.frag_lines = 0;
    }

    /// 记一行落进本页：占用到该行**行底**（基线 + descent）、页非空、片段行数 +1。
    pub(crate) fn place_line(&mut self, bottom: Length) {
        self.used = bottom;
        self.has_content = true;
        self.frag_lines += 1;
    }

    /// 记"本块收口"：段后距把游标推后（**不改** `has_content`/`frag_lines`）。
    pub(crate) fn advance_block_tail(&mut self, h: Length) {
        self.used += h;
    }

    /// 一个单位（行/表片/图/分隔线）放进本页后是否越出版心——**唯一分页判据**（§2.3）。
    ///
    /// `has_content == false` 时恒为假：空页必须能放下第一个单位（版心连一行都放不下
    /// 的输入由 `stack.rs` 的闸 1 在进循环前拒绝），这取代了旧 `page_empty` 的换页豁免。
    pub(crate) fn overflows(&self, item_bottom: Length, content_height: Length) -> bool {
        item_bottom > content_height && self.has_content
    }

    /// 本页是否已有**本块**的片段行（块收口时决定要不要加段后距）。
    pub(crate) fn has_fragment_lines(&self) -> bool {
        self.frag_lines > 0
    }

    /// 撤回 `n` 行：计划截断与片段记账必须**成对**做（§2.5 的"五项全还"里
    /// `plan.truncate` 与 `frag_lines` 是同一笔账的两半）。
    pub(crate) fn withdraw_lines(&mut self, n: usize) {
        debug_assert!(n <= self.frag_lines, "撤回的行数不能超过本页片段行数");
        self.frag_lines -= n;
    }
}

/// 一页（准确说是"当前片段"）的可回滚状态快照（`engine-capability-spec.md` §2.5，T-009）。
///
/// 快照必须包含**全部五项**，少还一项就是 TD-23 那种"半回滚"：
/// `plan` 截了、`frag_lines` 减了，但游标没退 → 下一轮把同样的行再放一遍 → 零进展。
///
/// 与 §2.5 签名的对应关系：T-008 把旧实现散落的 `cursor_y` 收进了 [`PageCursor::used`]，
/// 所以 `cursor_y` 与 `pc` 是**同一份状态的两个视图**；本结构仍显式保留
/// `cursor_y` 字段（§2.5 的快照字段集 + 后继 (b)"留本页"需要直接读它），
/// 恢复时由 `pc` 一并还回去，并在 `restore` 里断言两者同源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageMark {
    /// `cursor_y`：已占用高度（= 快照时刻的 `pc.used`）
    cursor_y: Length,
    /// 分页游标（`used` / `has_content` / `frag_lines` / `fragment`）
    pc: PageCursor,
    /// 本片段起点（块内行号）
    frag_start: usize,
    /// `plan.len()`：回滚时 truncate 回这个长度（不截的话被撤回的行会在下页重复落页）
    plan_len: usize,
    /// 本块已排行数（块内行号）
    bi: usize,
}

impl PageMark {
    /// 在"行放不下、准备做分页决策"这一刻打快照。
    pub(crate) fn new(pc: &PageCursor, plan_len: usize, frag_start: usize, bi: usize) -> Self {
        Self {
            cursor_y: pc.used,
            pc: *pc,
            plan_len,
            frag_start,
            bi,
        }
    }

    /// **五项全还**：`plan.truncate(plan_len)`、`cursor_y`（经 `pc.used`）、`pc`、
    /// `frag_start`、`bi`。调用方在这之后才能施加"退到 `at`"这一步（见
    /// `layout/stack.rs::plan_placements`）。
    ///
    /// `P` 是计划项类型（pass 2 的 `Placement` 是 `stack.rs` 私有类型；本结构只关心
    /// `plan.len()`，不需要知道元素类型——这也让 `PageMark` 不必反向依赖 stack 的私有类型）。
    pub(crate) fn restore<P>(
        self,
        plan: &mut Vec<P>,
        pc: &mut PageCursor,
        frag_start: &mut usize,
        bi: &mut usize,
    ) {
        plan.truncate(self.plan_len);
        debug_assert_eq!(
            self.cursor_y, self.pc.used,
            "PageMark 的 cursor_y 必须与 pc.used 同源（T-008 已把两者收成一份状态）"
        );
        *pc = self.pc;
        *frag_start = self.frag_start;
        *bi = self.bi;
    }
}

/// 每块允许的**撤回**次数上限（跨页累计）——T-009 的结构终止保证，§2.5 的"撤回额度"。
///
/// 取值依据（写死常量的理由，模板规格未定前不开放配置）：
/// - **上界 1**：§2.5 原文"每个 (块, 页) 只允许撤回一次"的块级收紧版。E-6 的
///   3 行块 / 2 行容量正是"撤回不产生进展"的最小反例：撤回一次后新页状态与上一页
///   逐位相同（相同 `split_allowed` 裁决 + 相同容量），所以**第二次**撤回必然重复
///   第一次，数学上不可能带来进展。额度 1 已足够覆盖所有正常的一让步（孤行下推 /
///   寡行回拉各一次，且它们不会在同一块的同一片连续发生）。
/// - 取 1 而不是 0：正常文档确实需要"整块下推一页"（`widow_orphan_trigger` 的寡行
///   夹具、A4 样张的页边界），0 会把正常分页变成硬切。
/// - 取 1 而不是更大：再大的额度只会把病态输入多拖几页才硬切，不改变可终止性，
///   却扩大了"正常路径"与"硬切路径"的行为差。
///
/// 语义（**与 §2.5 字面的一处偏离，已批准**）：额度在**块**级跨页累计；
/// `open_page()` 不清空它（清空 = E-6 无限退，见 [`PageCursor::open_page`] 的文档），
/// 由 `plan_placements` 在**正常换页**（非撤回引起）时显式 [`RetreatBudget::reset`]。
pub(crate) const RETREAT_BUDGET_PER_BLOCK: usize = 1;

/// 撤回额度（§2.5）：本次排版里**当前块**还可以撤回几次。
///
/// 结构性终止判据：`plan_placements` 的每次循环要么让 `bi` 前进（落一行）、要么
/// 消耗一次额度撤回、要么正常换页（随后必然能落行）。额度为常量且撤回不增加可行状态，
/// 所以每个块的回退次数 ≤ [`RETREAT_BUDGET_PER_BLOCK`]，总循环步数 ≤
/// `O(总行数 + 换页次数)`，不可能退化成旧实现的 65536 轮。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct RetreatBudget {
    /// 已用次数（块级跨页累计）
    used: usize,
}

impl RetreatBudget {
    /// 新块：额度满格。
    pub(crate) fn new() -> Self {
        Self { used: 0 }
    }

    /// 正常换页（非撤回引起）：重新获得一次额度（§2.5 规则 1 的块级实现）。
    pub(crate) fn reset(&mut self) {
        self.used = 0;
    }

    /// 额度是否用尽。
    pub(crate) fn exhausted(&self) -> bool {
        self.used >= RETREAT_BUDGET_PER_BLOCK
    }

    /// 花一次额度；用尽时返回 `false`（调用方据此改走硬切兜底，**不再回退**）。
    pub(crate) fn try_spend(&mut self) -> bool {
        if self.exhausted() {
            false
        } else {
            self.used += 1;
            true
        }
    }
}

/// pass 1 的盒子：行盒 / 定高盒 / 表盒 / 浮动体（spec §6.1 的和类型）。
///
/// **构造路径**：文本/表格/目录流量都是行盒（[`BuiltItem::Lines`]），与改前逐字段相同
/// （`layout/build.rs::build_flows` 的 Text/Table/Toc 分支）；T-017 起 `Flow::Figure`
/// 构造 [`BuiltItem::Figure`]（图 + 题注的原子组）。`Fixed`/`Table`/`Float` 变体的
/// 构造点仍属 T-014 / T-015 的后续接线。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BuiltItem {
    /// 行盒（今天唯一的形态）
    Lines(crate::layout::build::BuiltBlock),
    /// 定高盒：**不产行**，只占 `height`
    Fixed(FixedBox),
    /// 表盒
    ///
    /// T-015 采用**行块策略**（一张表 = 一个多行行盒，一行 = 一个表行，见
    /// `layout/table.rs::to_built_block`），因此 pass 1 不构造本变体：`Flow::Table`
    /// 在 `build_flows_inner` 里直接转成 `BuiltItem::Lines`。变体本身保留为
    /// `PageItem::TableSlice` 通道的将来入口（合并单元格几何仍不构造；三线表框线
    /// 已改走 `PageItem::Rule`，见 T-020）。
    #[allow(dead_code)]
    Table(TableBox),
    /// 浮动体（**不进正文流**，由 pass 2 放到页边）
    Float(FloatBox),
    /// 图盒（T-017）：一张图 + 它的题注。**原子单位**——图与题注同页、不拆开。
    ///
    /// 图不产行（走 `PageItem::Image`），题注是行盒（走 `Page::blocks`，三渲染器
    /// 零改动就能画题注/进文本层）；两者作为**一个盒子**交给 pass 2，是为了让
    /// "整组放不下 → 一起下移到下一页"变成放置循环里的一次判据，而不是两次。
    Figure(FigureBox),
}

/// 定高盒（spec §6.1）：**不产行**，只占 `height`（Rule / PageBreak / 图 / 公式占位）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FixedBox {
    /// 稳定 id
    pub(crate) id: BlockId,
    /// 类型（渲染器据此决定画法）
    pub(crate) kind: BlockKind,
    /// 占高（**不含**盒外段距）
    pub(crate) height: Length,
    /// 视觉载荷
    pub(crate) payload: FixedPayload,
}

/// 定高盒的载荷（spec §6.1 的子集）。
///
/// `Image` / `Math` 变体依赖 `ResourceId` / `MathOp` 两个尚未存在的类型，分别归
/// T-017 / T-018 的定义范围；本轮先给"分隔线/空盒"两种，**通道形状不变**
/// （加变体是纯增量，旧变体一个不改）。
///
/// `#[allow(dead_code)]`：载荷由 T-014/T-017/T-018 的构造点产生，本轮只有通道
/// （`build_flows` 直通、`Footprint` 下落成 `PageItem`），是 spec §6.1 的显式分工。
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FixedPayload {
    /// Rule / PageBreak：无视觉载荷（`PageBreak` 的 `force_break` 由 T-014 加字段）
    Empty,
    /// 水平线：`thickness` 同时是占高（线本身按它画细线）
    Rule {
        /// 线宽
        thickness: Length,
    },
}

/// 浮动体（spec §6.1 的 `Flow::Float` 载荷）：不进正文流，由 pass 2 放到页边。
///
/// `page::float_area_ok` 已有面积判据；接线属 T-017。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FloatBox {
    /// 稳定 id
    pub(crate) id: BlockId,
    /// 尺寸 `(宽, 高)`
    pub(crate) size: (Length, Length),
    /// 视觉载荷
    pub(crate) payload: FixedPayload,
    /// 锚定块（浮动体跟随的正文块）
    pub(crate) anchor: BlockId,
}

/// 一张图在排版里的几何 + 像素（T-017）：像素尺寸、已解码 RGBA、页内绘制矩形。
///
/// 与公开的 [`PageImage`] 是**同构**的（后者是落页后的形态）；这里少一个 `top`
/// （顶由 pass 2 的放置决定），多一份"版心内水平居中"的 `left`（pass 1 按
/// `content_width` 算好，pass 2 只穿）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FigureImage {
    /// 像素宽（1..=4096）
    pub(crate) px_w: u32,
    /// 像素高（1..=4096）
    pub(crate) px_h: u32,
    /// RGBA8 像素（`len() == px_w * px_h * 4`），跨页共享
    pub(crate) pixels: Arc<[u8]>,
    /// 页内绘制矩形左缘（版心坐标；水平居中）
    pub(crate) left: Length,
    /// 页内绘制宽（96dpi 定宽、超版心等比缩后的值）
    pub(crate) width: Length,
    /// 页内绘制高（与宽同比例的整数结果）
    pub(crate) height: Length,
}

/// 图盒（T-017）：图（不产行）+ 题注（行盒）+ 两者的固定间距。
///
/// 放置契约（`docs/dev/content-format-rules.md` §2 / D-20 第 14 条）：
/// - 图顶 = 组顶；题注块顶 = 图顶 + `image.height + gap`（题注在图**下方**）；
/// - `gap = 0.5 × 正文字号`（0.5 行间距）；
/// - 图 + 题注整组是一个**不可拆**单位：放不下就整体下移到下一页。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FigureBox {
    /// 图盒的稳定 id（用于诊断/调试；`PageItem::Image` 本身不带 id）
    pub(crate) id: BlockId,
    /// 图的几何 + 像素
    pub(crate) image: FigureImage,
    /// 题注行盒（9pt / 1.3×；`BlockId` 沿用题注节点的文本 id 空间）
    pub(crate) caption: crate::layout::build::BuiltBlock,
    /// 图与题注的间距（0.5 × 正文字号）
    pub(crate) gap: Length,
    /// 图顶 → 题注块顶的偏移（= `image.height + gap`）。
    ///
    /// pass 2 用它从"题注首行的 `Placement::top`"反算图顶（落页阶段的
    /// `PageItem::Image` 坐标）；单独存一份是为了让落页阶段不必重做加法口径。
    pub(crate) caption_top_offset: Length,
}

/// 表格的一行（spec §6.1）：行高 = max(该行单元格高)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableRowBox {
    /// 本行单元格（列数 == [`TableBox::widths`] 的长度；缺列补空单元格）
    pub(crate) cells: Vec<TableCellBox>,
    /// 行高 = max(单元格行高, 表格最小行高)
    pub(crate) height: Length,
}

/// 表格的一个单元格（T-015 v1）：**单行文本 + 已定位字形**。
///
/// v1 的明确范围：单元格不换行、不支持 `colspan`/`rowspan`（跨页表也不允许 rowspan，
/// 见 `engine-capability-spec.md` §1.3 的 TableCell 行），因此结构里没有 span 字段——
/// 那是后续任务的行为变更，不是遗漏。单元格内多段（行内样式）与嵌套表 M2 前不做。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableCellBox {
    /// 单元格左边缘（版心内绝对 x，1/1000pt）
    pub(crate) x: Length,
    /// 列宽（含右侧留白；`Σ width == setup.content_width()` 由列宽算法保证）
    pub(crate) width: Length,
    /// 单元格文本（单行；空单元格为空串）
    pub(crate) text: String,
    /// 已定位字形（x 已含单元格的 `x` 偏移；baseline 由 pass 2 统一覆写）
    pub(crate) glyphs: Vec<GlyphBox>,
}

/// 表盒（spec §6.1 / T-015）：行盒的二维数组 + 列宽 + 表头行数。
///
/// **v1 形状**：`caption`/`TableCaption`/`TableNote` 明确不做（范围外，见 T-015 任务书）。
/// 列宽算法在 [`table::column_widths`]，跨页切片在 [`stack`] 的分页循环里（行块策略）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableBox {
    /// 稳定 id
    pub(crate) id: BlockId,
    /// 表行
    pub(crate) rows: Vec<TableRowBox>,
    /// 每列宽（已按版心归一；`sum(widths) == setup.content_width()` 由 T-015 保证）
    pub(crate) widths: Vec<Length>,
    /// 表头行数（跨页重印用；v1 只有 0 或 1：≥2 行时第一行是表头）
    pub(crate) header_rows: u16,
}

/// pass 2 需要的**全部**盒信息（spec §6.2）：加任何新盒类型都必须实现它。
///
/// **这是唯一扩展点**：pass 2 只透过本 trait 看世界——"不产行"= `lines()` 不存在 +
/// [`Footprint::first_baseline_offset`] 返回 `None`，高度照常从 [`Footprint::height`] 拿。
///
/// 本轮 `stack_items` 只对行盒走到"逐行放置"的老路径（零行为），`split_at`/`head`/`tail`
/// 留给 T-009 的分页重写接线；实现真实但暂未被调用，见各 impl 的文档。
// 通道扩展点：impl 已按 spec §6.2 的数值定义写好，调用点是 T-009 的分页重写。
#[allow(dead_code)]
pub(crate) trait Footprint {
    /// 盒的总高：含盒内行距/边框/内边距，**不含**盒外间距（段后距另算）
    fn height(&self) -> Length;

    /// 盒顶 → 首基线。`None` = 该盒没有文本基线（定高盒/图/线），pass 2 **不贴网格**
    fn first_baseline_offset(&self) -> Option<Length>;

    /// 行数（行盒）/ 表行数（表盒）/ 1（定高盒）。孤寡行判据的 `total`
    fn units(&self) -> usize;

    /// 本页只剩 `avail` 时能切出几个单位。`None` = 原子盒（定高盒、图、公式）
    fn split_at(&self, avail: Length, grid: Grid) -> Option<usize>;

    /// 切分合法性闸门：行盒 → `para_split_allowed(units, at, 2, 2)`；
    /// 表盒 → `table_split_allowed(units, at, min_side)`；定高盒 → `false`
    fn split_allowed(&self, at: usize) -> bool;

    /// 切出**前** `k` 个单位的盒（不消耗原盒）。`k == units()` 时返回自身等价物
    fn head(&self, k: usize) -> BuiltItem;

    /// 切掉前 `k` 个单位后的**剩余**盒。`k == units()` 时返回 `None`
    fn tail(&self, k: usize) -> Option<BuiltItem>;

    /// 落进 `Page` 的形态（行盒 → 空，因为它经 `Block` 落地；表/定高 → `PageItem`）
    fn page_items(&self, top: Length) -> Vec<PageItem>;
}

/// 纯文本 → 段落序列（`# ` 开头为标题，空行分段）。spike 用入口。
pub fn paragraphs_from_text(text: &str) -> Vec<(BlockKind, String)> {
    let mut out = Vec::new();
    for para in text.split("\n\n") {
        let t = para.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = t.strip_prefix("# ") {
            out.push((BlockKind::Heading1, rest.trim().to_string()));
        } else {
            out.push((BlockKind::Paragraph, t.replace('\n', " ")));
        }
    }
    out
}

/// 从语义树里抽出"段落文本"序列（[`paragraphs_indexed`] 的投影）。
///
/// 为什么保留这个形状：`layout::layout` 与既有调用方要的就是 `(BlockKind, String)`；
/// 但**过滤规则只在 [`paragraphs_indexed`] 里写一次**，这里只做投影，不再复制任何判断。
pub(crate) fn paragraphs(tree: &Tree) -> Vec<(BlockKind, String)> {
    paragraphs_indexed(tree)
        .into_iter()
        .map(|(_, kind, text)| (kind, text))
        .collect()
}

/// 语义树 → `(节点下标, 块类型, 文本)`：**排版侧过滤规则的全仓唯一实现**（引擎请求 R-02）。
///
/// 四条规则（`docs/dev/product-boundary.md` §2.4、PRD §7.1）：
///
/// 1. `Heading` → 标题块；`Paragraph` / `Exercise` / `Text` → 正文块；**其余节点丢弃**；
/// 2. 节点自身 `text` 为空时，聚合**直接子节点**的非空 `text`（空格连接，按节点顺序）；
/// 3. 聚合后仍为空 → **不入排版**（空章节不产生空行）；
/// 4. 留下的节点按文档顺序编号，这个序号就是 `BlockId.0`（块下标）。
///
/// 返回的 `usize` 是**节点下标**（`tree.nodes` 的下标），调用方拿它把"第 k 个标题"
/// 对回"第几个块" —— 桌面壳 R2 的「标题 → 页码」大纲就靠这条对应关系，
/// 此前它在壳里照抄了这四条规则（`engine.rs::node_block_index`）。
///
/// 谁在消费：`layout::layout`（经 [`paragraphs`]）与门面
/// [`crate::facade::LayoutEngine::paragraphs_indexed`]。**改这里就是改排版语义**，
/// 两处会一起变 —— 这正是 R-02 想要的效果（壳不会再静默错位）。
pub(crate) fn paragraphs_indexed(tree: &Tree) -> Vec<(usize, BlockKind, String)> {
    let mut out = Vec::new();
    for i in 0..tree.nodes.len() {
        if let Some((kind, text)) = node_block(tree, i) {
            out.push((i, kind, text));
        }
    }
    out
}

/// 单个节点 → 一个排版块 `(BlockKind, 文本)`；不参与排版返回 `None`。
///
/// 这是 [`paragraphs_indexed`] 四条规则的**唯一实现**（候选类型 / 子节点文本聚合 /
/// 空文本不入排版 / 标题层级），抽出来给 [`flows_styled`] 复用——文本块与表格混排时
/// 两边的过滤规则不能各写一份（否则表格文档与纯文本文档会对同一节点给出不同答案）。
pub(crate) fn node_block(tree: &Tree, i: usize) -> Option<(BlockKind, String)> {
    node_block_with(tree, i, None)
}

/// [`node_block`] 的可选行内替换版（T-071）：`references` 非空时把**直接子节点**里
/// `CrossRef` 的文本换成解析后的行内标签（悬空/无标签时保留原文 id）。
///
/// 为什么要塞进过滤规则的唯一实现里：`CrossRef` 是行内节点（与 T-016 的
/// `FootnoteRef` 同形），替换必须发生在"聚合子节点文本"这一步，否则引用要么被
/// 丢弃、要么以目标 id 的字面量形态进版面。旧路径传 `None`，逐字节不变。
fn node_block_with(
    tree: &Tree,
    i: usize,
    references: Option<&Numbering>,
) -> Option<(BlockKind, String)> {
    let n = tree.nodes.get(i)?;
    if !is_layout_candidate(&n.kind) {
        return None;
    }
    let kind = BlockKind::from_props(n.props.heading_level, n.kind == "Heading");
    // 直接文本，或聚合子节点的 text（v3 起节点自带 text）
    let mut text = n.text.clone();
    if text.is_empty() {
        for (child_index, c) in tree.nodes.iter().enumerate() {
            if c.parent != Some(i) {
                continue;
            }
            // CrossRef 子节点：换成行内标签；其余子节点原样（空格连接，与旧规则一致）。
            let child_text = match references {
                Some(num) if c.kind == "CrossRef" => num
                    .references
                    .get(child_index)
                    .and_then(|label| label.clone())
                    .unwrap_or_else(|| c.text.clone()),
                _ => c.text.clone(),
            };
            if child_text.is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&child_text);
        }
    } else if let Some(num) = references {
        // 自身 text 非空：行内位置不可知，CrossRef 标签追加到块末（v1 保守处理，
        // 与 T-016 的 `FootnoteRef` "块有自身文本时引用退到块末"同一处置）。
        // 加速表：没有 CrossRef 直接子节点就不扫全树（O(n²) → O(n)，增量预算敏感）。
        for (child_index, c) in tree.nodes.iter().enumerate() {
            if !num.crossref_parents.contains(&i) {
                break;
            }
            if c.parent != Some(i) || c.kind != "CrossRef" {
                continue;
            }
            let label = num
                .references
                .get(child_index)
                .and_then(|label| label.clone())
                .unwrap_or_else(|| c.text.clone());
            if label.is_empty() {
                continue;
            }
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&label);
        }
    }
    if text.is_empty() {
        return None; // 空节点不入排版（PRD §7.1：空章节不产生空行）
    }
    Some((kind, text))
}

/// 节点 `kind` 是否入排版（四类之一）。
///
/// 单独提出来是因为 props 通道也要问同一个问题：`heading_level` 能把一个段落升级成标题，
/// 但**不能**把 `Table`/`Figure` 拉进排版（M2 之前不做的类型不因属性而复活）。
fn is_layout_candidate(kind: &str) -> bool {
    matches!(kind, "Heading" | "Paragraph" | "Exercise" | "Text")
}

/// 节点 `kind` 是否**被布局消费/已知**（V-6 的不支持节点判据的唯一实现）。
///
/// 白名单而不是黑名单：布局只认这几类节点，其余 kind 没有排版语义（`Formula`/
/// `Index`/`TocEntry`/`Math`/任意规范外未知 kind），必须由
/// [`unsupported_node_kinds`] 报出来，**禁止静默丢弃**（外部审查 ⑤ / R-48）。
///
/// 白名单按"这一段代码怎么消费它"分组：
/// - 文本块：`is_layout_candidate` 的四类（[`paragraphs_indexed`] 的唯一过滤规则）；
/// - 生成块：`flows_styled_once` 主循环显式 match 的 `Table`/`TOC`/`PageNumber`/
///   `FigureList`/`Figure`（T-015/T-017/T-019/TD-17）；
/// - 题注：`FigureCaption`/`TableCaption`（编号入口下作为正文块；空题注不产块
///   但**不是**不支持——它是"没有可排的文本"，不是"这个类型不认识"）；
/// - 表格子树：`TableRow`/`TableCell`（`layout/table.rs::build_table` 按父节点消费）；
/// - 行内：`Span`（既有测试/迁移夹具的行内文本载体：父块文本为空时被**聚合**进块
///   文本，见 [`node_block_with`]）、`CrossRef`（编号替换）、`FootnoteRef`（注区引用）；
/// - 脚注正文：`Footnote`（`footnote_input` → 页底注区）；
/// - 结构容器：`Document`（根）/`Section`（块级容器）——本就不产块，不是丢弃。
fn is_layout_known_kind(kind: &str) -> bool {
    matches!(
        kind,
        // 文本块（is_layout_candidate）
        "Heading" | "Paragraph" | "Exercise" | "Text"
        // 生成块（flows_styled_once 主循环显式消费）
        | "Table" | "TOC" | "PageNumber" | "FigureList" | "Figure"
        // 题注（随宿主/正文块；空题注不产块 ≠ 不支持）
        | "FigureCaption" | "TableCaption"
        // 表格子树（layout/table.rs 消费）
        | "TableRow" | "TableCell"
        // 行内节点（聚合进父块文本 / 引用替换 / 注区引用）
        | "Span" | "CrossRef" | "FootnoteRef"
        // 脚注正文（注区消费）
        | "Footnote"
        // 结构容器（本就不产块）
        | "Document" | "Section"
    )
}

/// 文档里被布局**丢弃**的节点类型统计（V-6 / R-48）：`(kind, count)`。
///
/// 返回顺序 = 每类首个节点在 `tree.nodes` 里的文档顺序；同类节点合并成一条
/// （`count` = 该 kind 的节点数）。判据是 [`is_layout_known_kind`] 的白名单——
/// 与 [`flows_styled_once`] 建流时用的是**同一份判据**，不会出现"建流丢了但诊断没报"
/// 或反过来"报了但内容其实排进去了"的分叉。
///
/// 空 `Tree` / 全部节点的 kind 都被支持时返回空 `Vec`（不产空诊断：正常文档零噪音）。
///
/// 为什么独立成 `pub fn`（与 [`numbering`] 同款纯计算）：桌面壳的**缓存路径不重排**
/// （`default_layout_diagnostics`），R-48 下一批要展示"哪些节点没排"时可以直接用这份
/// 纯计算补诊断，不必为了诊断再排一遍整本书。
pub fn unsupported_node_kinds(tree: &Tree) -> Vec<(String, usize)> {
    // 不同 kind 的数量在真实文档里是个位数（B1 压力书 18 类里 7 类不支持），
    // 线性查找比哈希表更省——而且天然保持"首次出现"的文档顺序。
    let mut out: Vec<(String, usize)> = Vec::new();
    for node in &tree.nodes {
        if is_layout_known_kind(&node.kind) {
            continue;
        }
        match out
            .iter_mut()
            .find(|(kind, _)| kind.as_str() == node.kind.as_str())
        {
            Some((_, count)) => *count += 1,
            None => out.push((node.kind.clone(), 1)),
        }
    }
    out
}

// ─────────────────────────────────────────────────────────────────────────────
// 自动编号 + 交叉引用（T-071 / TD-18 收口）
//
// 规格：`docs/dev/numbering-crossref-spec.md`。三句话：
//   1. 编号是**派生量**：每次布局从语义树现场算，**不回写 `Tree`**、不加 props；
//   2. 标题 = `编号 + 全角空格 + 原标题`（同字号、同行首、不新增块）；
//      图/表按章编号（章号取最近 `Heading` level 1 的编号，章前对象章号 0），
//      题注文本前缀 `图 X-Y　` / `表 X-Y　`；
//   3. `CrossRef` 的 `node.text` 存目标 id，解析成**行内文本**；悬空/重复目标只记
//      诊断（不 panic、不静默改内容），入口见 [`layout_with_diagnostics`]。
//
// # 为什么不改旧入口的行为
//
// 规格 §1 要求"编号是派生量"，而 R2 判据 5（`tests/props_channel.rs` 的
// `test_props_default_layout_is_unchanged_from_kind_path` /
// `test_props_default_matches_txt_pipeline_including_grid`）钉死了
// "`layout(tree)` == `layout_blocks(paragraphs(tree))`"——树路径一旦给标题加编号，
// 两条旧断言当场变红。所以编号走**新入口** [`layout_numbered`] /
// [`layout_with_diagnostics`]，[`layout`] 与 [`layout_with_toc_report`] 零行为变化。
// 这是一处**已登记的规格偏离**（T-071 报告 §偏离），后续若要 `layout` 默认编号，
// 必须同批更新那两条 R2 判据并重 bless 样张。
//
// # T-072（D-21）：编号已接为默认
//
// T-071 的"编号走独立入口"是一处**已登记**的阶段性偏离（D-21 之前的保守选择）。
// T-072 按 D-21 把编号接成默认行为：[`layout`] / [`layout_with_toc_report`] /
// 门面 [`crate::facade::LayoutEngine::layout_tree`] 全部走编号路径，
// [`layout_numbered`] / [`layout_with_diagnostics`] 与 [`layout`] **同源同结果**
// （诊断/轮数只是额外返回值）。同批有据更新：`tests/props_channel.rs` 判据 5
// 改为比较"同一 numbered 入口"（`layout(tree) == layout_blocks(numbered_paragraphs(tree))`），
// `tests/toc.rs` 的标题期望改成 `编号 + 全角空格 + 标题`，样张三形态 sha 是有意的基线变更
// （每个标题多若干编号字形，见 T-072 报告）。
// ─────────────────────────────────────────────────────────────────────────────

/// 图/表题注的字号（9 pt，D-20 第 14 条；`content-format-rules.md` §2）。
const CAPTION_SIZE_MILLI: i32 = 9_000;

/// 图的像素密度（96 dpi，T-017）：`1 px = 25400/96` 毫点。
///
/// 像素 → 排版的**唯一**换算系数；与 `MILLI_PER_INCH` 一起做整数运算
/// （`layout/` 禁 f32/f64，ADR-0002）。
pub(crate) const FIGURE_PX_PER_INCH: i64 = 96;
/// 1 英寸的毫点数（72 pt × 1000）。
pub(crate) const MILLI_PER_INCH: i64 = 25_400;
/// 浮动体面积上限（千分比，70% 版心；`content-format-rules.md` §2 / TD-01c）。
///
/// 判据实现是 [`crate::page::float_area_ok`]（`<=` 上限放行）。T-017 v1 的
/// "浮动体"按**图高**计（题注高不叠加），任务书测试判据是"图高恰好 70% 过"。
pub(crate) const FLOAT_AREA_PER_MILLE: i32 = 700;

/// 图/表题注的行距千分比（1.3 × 字号，沿用注文档位；`content-format-rules.md` §1）。
const CAPTION_LINE_HEIGHT_PERMILLE: i32 = 1_300;

/// 编号与交叉引用的诊断（T-071）。
///
/// 诊断是**派生量**：只报告"引用没解析成功"，不 panic、不改写内容。旧入口
/// （[`layout`]）不应用编号也不产诊断；要拿诊断走 [`layout_with_diagnostics`]
/// （或纯计算的 [`numbering`]）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutDiagnostic {
    /// `CrossRef` 的目标不存在，或目标节点没有可引用的标签（例如目标是正文段落）：
    /// 引用**保留原文**（目标 id）并记一条诊断。
    DanglingCrossRef {
        /// `CrossRef` 节点在 `tree.nodes` 里的下标
        node: usize,
        /// 原始目标 id（`node.text` 去首尾空白后的原样内容）
        target: String,
    },
    /// 目标 id 在树里重复：取**文档顺序第一个**目标，并记一条诊断。
    DuplicateCrossRefTarget {
        /// `CrossRef` 节点在 `tree.nodes` 里的下标
        node: usize,
        /// 目标 id
        target: String,
    },
    /// `Figure` 节点找不到资源（T-017）：**不产图、不 panic**。
    ///
    /// 题注仍按普通文本块照排（内容不丢）；调用方从诊断里拿到缺失的资源名，
    /// 决定提示/补资源——**不静默把图当不存在**。
    FigureMissingResource {
        /// `Figure` 节点在 `tree.nodes` 里的下标
        node: usize,
        /// 缺失的资源名（`Figure` 节点 `text` 去首尾空白后的原样内容）
        resource: String,
    },
    /// 图超过浮动体面积上限（T-017，`MT-2003`：图高 > 70% 版心）：**拒放**。
    ///
    /// 拒放 = 不产 `PageItem::Image`（题注照排），并给出实际图高与上限的**内容等式**
    /// 判据（调用方可直接显示/断言，不靠猜）。不静默降级成"没有这张图"。
    FigureTooLarge {
        /// `Figure` 节点在 `tree.nodes` 里的下标
        node: usize,
        /// 实际计算出的图高（1/1000 pt）
        image_height: Length,
        /// 上限（`float_area_ok(content_height, [image_height], 700)` 的边界值）
        limit: Length,
    },
    /// 布局**不支持**的节点类型（V-6 / R-48）：**不静默丢弃**。
    ///
    /// 同一 kind 在文档里的所有节点**合并成一条**（`count` = 节点数），按文档顺序
    /// 首次出现排列。判据是白名单 [`unsupported_node_kinds`]：文本块四类、表格/图/
    /// 题注/目录等已接通节点、行内节点与结构容器之外的一切 kind（`Formula`/`Index`/
    /// `TocEntry`/`Math`/规范外未知 kind……）都报。
    ///
    /// 这些节点没有对应的排版语义（块级节点内容不进版面；行内子节点可能被父块的
    /// "空父节点聚合子节点文本"规则降级成普通正文，但节点语义/样式丢失）。
    /// 诊断只报告"哪些类型没被支持"，**不改写内容、不 panic、不降级成错误**：
    /// 内容照旧原样留在 `Tree` 里（未知节点保留是 `doc` 层契约，`doc.verify.md` 钉着），
    /// 调用方（CLI stderr / 桌面状态栏，R-48 下一批接线）据此提示用户"这份文档里
    /// 有 N 个 X 节点没有被排版"。
    ///
    /// 空节点（如 `Paragraph` 无文本）**不算**不支持：它们按 PRD §7.1 本就不产块。
    UnsupportedNode {
        /// 节点 kind（`doc::Node::kind` 原样，不做大小写/别名归一）
        kind: String,
        /// 该 kind 在文档里被布局丢弃的节点数（同类合并）
        count: usize,
    },
}

impl LayoutDiagnostic {
    /// 稳定错误码（`MT-xxxx`）——诊断与错误对账的唯一编号，不随文案变化。
    ///
    /// - 悬空/重复引用 → `MT-2001`（`numbering-crossref-spec.md` §3：MT-2001 级警告）；
    /// - 缺图资源 → `MT-4001`（与 `doc::resources` 的解码失败同一类"图像装不下"）；
    /// - 图超大 → `MT-2003`（`Code::LayoutBlockOverflow`，`content-format-rules.md` §2）；
    /// - 不支持节点 → `MT-2005`（V-6 分配；`MT-2004` 被 PRD 附录 D 的"表格跨页失败"与
    ///   `engine-capability-spec.md` 的插件 prop 预留，不复用）。
    pub fn code(&self) -> &'static str {
        match self {
            LayoutDiagnostic::DanglingCrossRef { .. }
            | LayoutDiagnostic::DuplicateCrossRefTarget { .. } => "MT-2001",
            LayoutDiagnostic::FigureMissingResource { .. } => "MT-4001",
            LayoutDiagnostic::FigureTooLarge { .. } => "MT-2003",
            LayoutDiagnostic::UnsupportedNode { .. } => "MT-2005",
        }
    }
}

/// 派生编号表（T-071）：标题编号 + 图/表编号 + 交叉引用标签。
///
/// **派生量，不回写 `Tree`**（`numbering-crossref-spec.md` §1）：每次布局现场算，
/// 不新增 props、不引第二份真源；移动章/改标题只需重排，编号与引用自然重算。
///
/// 由 [`numbering`] 计算；测试用它做**逐条内容等式**（`labels[i] == Some("图 1-2")`），
/// 两个编号布局入口把它落成行内文本。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Numbering {
    /// 每个节点下标 → 标签：
    /// - `Heading`（会产出标题块的）→ `1` / `1.2` / `1.2.3`；
    /// - `Figure` / `Table` → `图 1-2` / `表 2-3`；
    /// - `FigureCaption` / `TableCaption`（宿主图/表存在时）→ 宿主的标签；
    /// - 其余节点、不进排版的空标题、孤立题注 → `None`。
    pub labels: Vec<Option<String>>,
    /// 每个节点下标 → `CrossRef` 解析后的**行内标签**（`None` = 悬空/重复/目标无标签）。
    pub references: Vec<Option<String>>,
    /// 诊断（按 `CrossRef` 的文档顺序）。
    pub diagnostics: Vec<LayoutDiagnostic>,
    /// 有 `CrossRef` **直接子节点**的父节点下标集合（内部加速表，不是契约）。
    ///
    /// 为什么要它：`node_block_with` 在"节点自身 text 非空"的保守分支里要把
    /// CrossRef 标签追加到块末，旧实现为此**逐节点扫全树**找子节点（O(n²)）。
    /// 编号默认启用（T-072）后这条路径每次排版都走，B1 压力书（846 块）的
    /// **增量重排**预算（16 ms）因此被吃掉几毫秒——把它预计算成集合后恢复 O(n)。
    pub(crate) crossref_parents: std::collections::BTreeSet<usize>,
}

/// 计算派生编号（T-071 的**唯一实现**）：不回写 `Tree`、不 panic。
///
/// 规则（`numbering-crossref-spec.md` §2/§3）：
/// - 只有**会产出排版块**的标题才有编号（空标题被 `paragraphs_indexed` 丢弃，不占号，
///   这样显示出来的编号永远连续）；
/// - 图/表序号在**本章内**从 1 起；章号 = 该对象之前最近一级标题的编号，章前对象 = 0；
/// - 题注跟随宿主标签：图题在 `Figure` 下方（紧跟），表题在 `Table` 上方（紧邻）；
/// - `CrossRef` 目标是 `Heading` → 标题编号；是 `Figure`/`Table`（含题注）→ 图/表标签；
///   目标不存在/无标签 → 保持原文并记 [`LayoutDiagnostic::DanglingCrossRef`]；
///   目标 id 重复 → 取文档顺序第一个并记 [`LayoutDiagnostic::DuplicateCrossRefTarget`]。
pub fn numbering(tree: &Tree) -> Numbering {
    let node_count = tree.nodes.len();
    let mut out = Numbering {
        labels: vec![None; node_count],
        references: vec![None; node_count],
        diagnostics: Vec::new(),
        crossref_parents: std::collections::BTreeSet::new(),
    };
    // 1) 标题块表：与 TOC 的标题清单同源（`paragraphs_indexed` 的唯一过滤规则）。
    let mut heading_kind: Vec<Option<BlockKind>> = vec![None; node_count];
    for (index, kind, _text) in paragraphs_indexed(tree) {
        if kind.is_heading() {
            if let Some(slot) = heading_kind.get_mut(index) {
                *slot = Some(kind);
            }
        }
    }
    // 2) 文档顺序一遍：标题编号（1 / 1.2 / 1.2.3）+ 图/表按章编号。
    let mut counts = [0u32; 3];
    let mut chapter: u32 = 0;
    let mut figure_seq: u32 = 0;
    let mut table_seq: u32 = 0;
    for index in 0..node_count {
        if let Some(Some(kind)) = heading_kind.get(index) {
            if let Some(level) = kind.heading_level() {
                let slot = usize::from(level - 1);
                if let Some(counter) = counts.get_mut(slot) {
                    *counter = counter.saturating_add(1);
                }
                // 进入更深/同级标题时，其下各级计数器归零（1.2 之后下一个二级是 1.3）。
                for deeper in counts.iter_mut().skip(slot.saturating_add(1)) {
                    *deeper = 0;
                }
                if level == 1 {
                    chapter = counts.first().copied().unwrap_or(0);
                    figure_seq = 0;
                    table_seq = 0;
                }
                let end = slot.saturating_add(1).min(counts.len());
                out.labels[index] = Some(heading_number(&counts[..end]));
            }
        }
        let node_kind = match tree.nodes.get(index) {
            Some(node) => node.kind.as_str(),
            None => continue,
        };
        match node_kind {
            "Figure" => {
                figure_seq = figure_seq.saturating_add(1);
                out.labels[index] = Some(format!("图 {chapter}-{figure_seq}"));
            }
            "Table" => {
                table_seq = table_seq.saturating_add(1);
                out.labels[index] = Some(format!("表 {chapter}-{table_seq}"));
            }
            _ => {}
        }
    }
    // 3) 题注跟随宿主标签（宿主关联规则见 [`caption_owner`]）。
    for index in 0..node_count {
        let is_caption = tree
            .nodes
            .get(index)
            .map(|node| is_caption_kind(&node.kind))
            .unwrap_or(false);
        if !is_caption {
            continue;
        }
        if let Some(owner) = caption_owner(tree, index) {
            if let Some(label) = out.labels.get(owner).and_then(|label| label.clone()) {
                out.labels[index] = Some(label);
            }
        }
    }
    // 4) CrossRef 解析：目标 id 重复只记诊断（取第一个），悬空保留原文。
    let mut first_index: HashMap<&str, usize> = HashMap::with_capacity(node_count);
    let mut duplicated: HashSet<&str> = HashSet::new();
    for (index, node) in tree.nodes.iter().enumerate() {
        if first_index.contains_key(node.id.as_str()) {
            duplicated.insert(node.id.as_str());
        } else {
            first_index.insert(node.id.as_str(), index);
        }
        // 加速表：父节点只要有一个 CrossRef 直接子节点，`node_block_with` 才需要去
        // 扫子节点（见 `Numbering::crossref_parents`）。
        if node.kind == "CrossRef" {
            if let Some(parent) = node.parent {
                out.crossref_parents.insert(parent);
            }
        }
    }
    for (index, node) in tree.nodes.iter().enumerate() {
        if node.kind != "CrossRef" {
            continue;
        }
        let target = node.text.trim();
        if target.is_empty() {
            out.diagnostics.push(LayoutDiagnostic::DanglingCrossRef {
                node: index,
                target: String::new(),
            });
            continue;
        }
        match first_index.get(target) {
            None => out.diagnostics.push(LayoutDiagnostic::DanglingCrossRef {
                node: index,
                target: target.to_string(),
            }),
            Some(&target_index) => {
                if duplicated.contains(target) {
                    out.diagnostics
                        .push(LayoutDiagnostic::DuplicateCrossRefTarget {
                            node: index,
                            target: target.to_string(),
                        });
                }
                match out.labels.get(target_index).and_then(|label| label.clone()) {
                    Some(label) => {
                        if let Some(slot) = out.references.get_mut(index) {
                            *slot = Some(label);
                        }
                    }
                    None => out.diagnostics.push(LayoutDiagnostic::DanglingCrossRef {
                        node: index,
                        target: target.to_string(),
                    }),
                }
            }
        }
    }
    out
}

/// 标题编号文本：`[1]` → `"1"`、`[1,2]` → `"1.2"`、`[1,2,3]` → `"1.2.3"`。
fn heading_number(parts: &[u32]) -> String {
    let mut out = String::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            out.push('.');
        }
        out.push_str(&part.to_string());
    }
    out
}

/// 题注节点类型（`FigureCaption` / `TableCaption`）。
fn is_caption_kind(kind: &str) -> bool {
    matches!(kind, "FigureCaption" | "TableCaption")
}

/// 图/表题注的宿主节点下标（T-071 v1 的关联规则）。
///
/// - 题注作为图/表的**直接子节点** → 宿主 = 父节点；
/// - `FigureCaption` → 同父的**前一个**兄弟必须是 `Figure`（"图题在图下方"）；
/// - `TableCaption` → 同父的**后一个**兄弟必须是 `Table`（"表题在表上方"）；
/// - 孤立题注（上面三条都不成立）→ `None`：**不编号**，题注原文照排（不静默丢内容）。
///
/// "前一个/后一个兄弟"按 `tree.nodes` 的顺序取：canonical 格式里节点按文档顺序
/// 排列，同一父节点的兄弟因此在数组里相邻出现（`doc::Tree` 的读入契约）。
fn caption_owner(tree: &Tree, index: usize) -> Option<usize> {
    let node = tree.nodes.get(index)?;
    let (want, forward) = match node.kind.as_str() {
        "FigureCaption" => ("Figure", false),
        "TableCaption" => ("Table", true),
        _ => return None,
    };
    if let Some(parent) = node.parent {
        if tree
            .nodes
            .get(parent)
            .map(|node| node.kind == want)
            .unwrap_or(false)
        {
            return Some(parent);
        }
    }
    let parent = node.parent;
    if forward {
        for (candidate_index, candidate) in
            tree.nodes.iter().enumerate().skip(index.saturating_add(1))
        {
            if candidate.parent != parent {
                continue;
            }
            return if candidate.kind == want {
                Some(candidate_index)
            } else {
                None
            };
        }
        None
    } else {
        for candidate_index in (0..index).rev() {
            let candidate = tree.nodes.get(candidate_index)?;
            if candidate.parent != parent {
                continue;
            }
            return if candidate.kind == want {
                Some(candidate_index)
            } else {
                None
            };
        }
        None
    }
}

/// 图目录的条目数（TD-17）：关联到 `Figure` 的 `FigureCaption` 节点数。
///
/// **条目来自题注而不是 `Figure` 节点**：`page.verify.md:43` 的负控制要求
/// "删掉一个 `FigureCaption` → 条目数跟着少 1"（防"图目录自己数自己"）。
/// 无题注的图不进图目录（它没有可展示的题注文本）；规范文档里
/// `Figure` 数 == `FigureCaption` 数，所以"条目数 == Figure 数"仍然成立。
fn figure_list_caption_indices(tree: &Tree) -> Vec<usize> {
    (0..tree.nodes.len())
        .filter(|&index| {
            tree.nodes
                .get(index)
                .map(|node| node.kind == "FigureCaption")
                .unwrap_or(false)
                && caption_owner(tree, index)
                    .and_then(|owner| tree.nodes.get(owner))
                    .map(|owner| owner.kind == "Figure")
                    .unwrap_or(false)
        })
        .collect()
}

/// 图目录的条目数（TD-17）：见 [`figure_list_caption_indices`]。
fn figure_list_entry_count(tree: &Tree) -> usize {
    figure_list_caption_indices(tree).len()
}

/// 图目录条目的标题（TD-17）：`图 <章>-<序>` + 全角空格 + 题注原文，文档顺序。
///
/// 标题与正文题注**同源**（同一份 `numbering` 标签 + 同一个 `FigureCaption` 文本），
/// 不是从字形反推的串；全角空格 U+3000 是 KP 胶、不产字形，靠块文本通道进文本层。
/// 题注原文为空时标题只有标签（不产空文本），无标签（孤立题注不会走到这里）时退回原文。
fn figure_list_titles(tree: &Tree, num: &Numbering) -> Vec<String> {
    let mut out = Vec::new();
    for index in figure_list_caption_indices(tree) {
        let owner = caption_owner(tree, index);
        let label = num
            .labels
            .get(index)
            .and_then(|label| label.clone())
            .or_else(|| {
                owner
                    .and_then(|owner| num.labels.get(owner))
                    .and_then(|label| label.clone())
            });
        let caption = own_or_aggregated_text(tree, index).unwrap_or_default();
        let title = match label {
            Some(label) if !caption.is_empty() => format!("{label}\u{3000}{caption}"),
            Some(label) => label,
            None => caption,
        };
        out.push(title);
    }
    out
}

/// 题注块的生效样式：9 pt / 1.3 倍行距（D-20 第 14 条）。无段距——题注与图的
/// **0.5 行间距**由 T-017 的图盒放置（[`FigureBox::gap`]）表达，不混进段距通道
/// （表题同理留在 T-015 的后续；本任务只接线图题）。
fn caption_style() -> BlockStyle {
    BlockStyle {
        kind: BlockKind::Paragraph,
        size: Length::from_milli(CAPTION_SIZE_MILLI),
        line_height_permille: CAPTION_LINE_HEIGHT_PERMILLE,
        space_before: Length::ZERO,
        space_after: Length::ZERO,
    }
}

/// 图的页内尺寸（T-017）：96 dpi 定宽（`px_w × 25400/96` 毫点），
/// 超版心宽时**等比缩**到版心宽；高按同一比例取整（全整数，ADR-0002）。
///
/// 例：2×2 px → 529×529 毫点（0.529 pt 见方）；4096×2048 px 在 A4 上先缩到
/// 版心宽，再按 2048/4096 取高。返回的宽/高都至少 1 毫点（0 尺寸的图没有排版意义）。
fn figure_image_size(img: &DecodedImage, setup: &PageSetup) -> (Length, Length) {
    let px_w = i64::from(img.width_px.max(1));
    let px_h = i64::from(img.height_px.max(1));
    let natural_w = px_w.saturating_mul(MILLI_PER_INCH) / FIGURE_PX_PER_INCH;
    let content_w = i64::from(setup.content_width().milli());
    // 超版心 → 等比缩到版心宽；否则用 96dpi 自然宽。
    let width = natural_w.min(content_w.max(1)).max(1);
    let height = (px_h.saturating_mul(width) / px_w).clamp(1, i64::from(i32::MAX));
    let clamp = |v: i64| Length::from_milli(v as i32);
    (clamp(width), clamp(height))
}

/// 编号版"块文本"序列（T-071）：[`paragraphs_indexed`] 的编号投影。
///
/// 与旧序列的差别（**只在新入口里用**）：
/// - 标题块文本 = `编号 + 全角空格 U+3000 + 原标题`；
/// - 聚合块里 `CrossRef` 子节点的文本换成行内标签（悬空时保留原文 id）；
/// - 题注节点（`FigureCaption`/`TableCaption`）作为正文块出现，文本 =
///   `图 X-Y　` / `表 X-Y　` + 题注原文（无宿主时只排原文）。
///
/// 这是测试的**公开可观测面**：块文本按文档顺序给出，下标即编号布局里文本块的
/// `BlockId.0`（题注块也算文本块，因此后续块 id 与旧入口不同——新入口的契约）。
pub fn numbered_paragraphs(tree: &Tree) -> Vec<(usize, BlockKind, String)> {
    let num = numbering(tree);
    let mut out = Vec::with_capacity(tree.nodes.len());
    for index in 0..tree.nodes.len() {
        if let Some((kind, text)) = node_block_numbered(tree, index, &num) {
            out.push((index, kind, text));
        } else if let Some(text) = caption_block_text(tree, index, &num) {
            out.push((index, BlockKind::Paragraph, text));
        }
    }
    out
}

/// [`node_block`] 的编号版：在基准文本上叠标题编号（CrossRef 替换在
/// [`node_block_with`] 里完成）。
fn node_block_numbered(tree: &Tree, index: usize, num: &Numbering) -> Option<(BlockKind, String)> {
    let (kind, mut text) = node_block_with(tree, index, Some(num))?;
    if kind.is_heading() {
        if let Some(label) = num.labels.get(index).and_then(|label| label.as_deref()) {
            text = format!("{label}\u{3000}{text}");
        }
    }
    Some((kind, text))
}

/// 题注块文本（编号 + 全角空格 + 原文）；不是题注/没有文本时返回 `None`。
fn caption_block_text(tree: &Tree, index: usize, num: &Numbering) -> Option<String> {
    let node = tree.nodes.get(index)?;
    if !is_caption_kind(&node.kind) {
        return None;
    }
    let mut text = own_or_aggregated_text(tree, index)?;
    if let Some(label) = num.labels.get(index).and_then(|label| label.as_deref()) {
        text = format!("{label}\u{3000}{text}");
    }
    Some(text)
}

/// 一个节点的文本：自身 `text` 非空就用它，否则聚合直接子节点的非空 `text`
/// （空格连接，按节点顺序）——与 [`node_block`] 的聚合规则**同一份实现**。
fn own_or_aggregated_text(tree: &Tree, index: usize) -> Option<String> {
    let node = tree.nodes.get(index)?;
    let mut text = node.text.clone();
    if text.is_empty() {
        for child in &tree.nodes {
            if child.parent == Some(index) && !child.text.is_empty() {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(&child.text);
            }
        }
    }
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// 语义树 → `(节点下标, 块类型, 文本, 生效样式)`：props 通道的**唯一**入口（D-11）。
///
/// 与 [`paragraphs_indexed`] 共用同一份过滤规则（[`is_layout_candidate`] + 子节点文本聚合），
/// 只多做一件事：把 `tree.nodes[i].props` 按 `PageSetup` 解析成 [`BlockStyle`]。
///
/// **这是 v4 的字号/行距/段距真正进入排版的地方**：
/// - `props.font_size` → `BlockStyle::size` → 断行度量 + `GlyphBox::size` + 行距；
/// - `props.line_height` → `BlockStyle::line_height_permille` → 行距 → 基线网格；
/// - `props.heading_level` → `BlockKind::HeadingN`；
/// - `props.space_before` / `space_after` → pass 2 的游标（段前段后距）。
///
/// `props.indent_first` **不在**这里生效（只存不排，理由见 [`crate::doc::NodeProps::indent_first`]）。
///
/// **T-072 编号默认启用**：这里产出的是**落版块文本**（标题带 `编号 + 全角空格`、
/// 题注块作为 9pt 正文块出现），与 [`flows_styled_once`] 的文本块序列逐项相同。
/// 编辑层缓存（`edit::layout_cache`）用它做"块下标 → 块文本"的映射：编号默认后
/// 缓存与全量才能继续逐字段相等（`tests/incremental_relayout.rs`）。题注块也在这里
/// 出现（块下标 == 落版文本块 id），否则含题注文档的缓存块 id 会整体错位。
pub(crate) fn paragraphs_styled(
    tree: &Tree,
    setup: &PageSetup,
) -> Vec<(usize, BlockStyle, String)> {
    let num = numbering(tree);
    let mut out = Vec::with_capacity(tree.nodes.len());
    for i in 0..tree.nodes.len() {
        if let Some((kind, text)) = node_block_numbered(tree, i, &num) {
            let props = tree.nodes.get(i).map(|n| n.props).unwrap_or_default();
            out.push((i, style_for(&props, kind, setup), text));
        } else if let Some(text) = caption_block_text(tree, i, &num) {
            out.push((i, caption_style(), text));
        }
    }
    out
}

/// 目录/页码两 pass 迭代的轮数上限（T-019）。
///
/// `docs/verify/page.verify.md:27` 钉死"最多 5 轮；第 5 轮仍变化即判失败"。
/// 这是那一句的**唯一实现值**：`layout_with_toc_report` 把实际轮数报给调用方；
/// 超过上限时用最后一轮结果并置 `converged = false`（不 panic、不产空白页）。
pub const TOC_MAX_ROUNDS: usize = 5;

/// 目录条目的层级缩进（em/级）：层级 1/2/3 → 0/2em/4em（T-019）。
///
/// 目录行是**生成块**（不在 `paragraphs_indexed` 里），层级映射无法从 `BlockKind`
/// 反读（整块是 `Paragraph`），所以缩进就是层级的公开可观测形态：
/// 第 i 条的首字形 x == `(level − 1) × TOC_INDENT_PER_LEVEL_EM × em`。
pub const TOC_INDENT_PER_LEVEL_EM: i32 = 2;

/// 目录/页码两 pass 迭代的诊断（T-019）。
///
/// 任务书允许"实现里暴露迭代轮数"以便把上限 ≤5 轮钉成测试；`LayoutResult` 契约
/// 不加字段，所以轮数走独立入口 [`layout_with_toc_report`] 返回。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TocReport {
    /// 实际执行的迭代轮数（无 `TOC`/`PageNumber` 节点的文档为 0：不需要迭代）
    pub rounds: usize,
    /// 是否在 [`TOC_MAX_ROUNDS`] 内到达不动点（页码标签不再变化）
    pub converged: bool,
}

/// 一轮迭代的页码标签状态（T-019）。
///
/// 三个向量分别对应"标题（目录条目的目标）"、"`PageNumber` 节点"与"图目录条目
/// 的目标（`Figure` 的题注块）"，元素都是**阿拉伯页码标签**（页下标 + 1）。
/// 首轮全部 `"0"`（占位），之后每轮用上一轮分页结果刷新。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct GeneratedLabels {
    /// 每条目录条目的页码标签（顺序 == Heading 文档顺序）
    heading: Vec<String>,
    /// 每个 `PageNumber` 节点的页码标签（顺序 == 节点文档顺序）
    page: Vec<String>,
    /// 每个图目录条目的页码标签（顺序 == 关联到 `Figure` 的 `FigureCaption` 文档顺序）
    figure: Vec<String>,
}

impl GeneratedLabels {
    /// 首轮猜测：全 `"0"`。位数与最终值无关（分页不读标签，见 `build::build_toc_block`）。
    fn initial(heading_count: usize, page_count: usize, figure_count: usize) -> Self {
        Self {
            heading: vec!["0".to_string(); heading_count],
            page: vec!["0".to_string(); page_count],
            figure: vec!["0".to_string(); figure_count],
        }
    }
}

/// 一轮建流里生成块的定位信息（两 pass 不动点用）。
///
/// 生成块（表格/TOC/PageNumber）的 `BlockId` 落在文本 id 空间之后；这里记下
/// "哪个 id 是标题块 / 哪个 id 是 PageNumber 块"，下一轮才能从分页结果反查页号。
#[derive(Debug, Default)]
struct GeneratedBlocks {
    /// 标题块 id（文档顺序；目录条目的目标）
    heading_ids: Vec<BlockId>,
    /// `PageNumber` 生成块 id（文档顺序）
    page_ids: Vec<BlockId>,
    /// 图目录条目的目标块 id（顺序 == 图目录条目文档顺序；`None` = 该图这次没排出来，
    /// 例如默认入口缺资源表）。落页后用它反查 figure 所在页。
    figure_ids: Vec<Option<BlockId>>,
    /// 建流阶段产生的诊断（T-017 图资源相关；编号/引用的诊断在 [`Numbering`] 里）。
    ///
    /// 与 [`GeneratedLabels`] 一样随每一轮建流重算：两 pass 不动点只关心"最终那份流"，
    /// 诊断也必须来自最终那份（否则同一张缺图会被报 2~5 次）。
    diagnostics: Vec<LayoutDiagnostic>,
}

/// 执行布局。
///
/// **props 通道的消费点**：走 [`flows_styled`]，每个块带自己的字号/行距/段距；
/// 块没有属性时解析结果与 `PageSetup` 逐位相同（见 [`BlockStyle`]）。
///
/// **表格（T-015）**：`Table` 节点不再被丢弃，而是转成 [`build::Flow::Table`]
/// （行块策略：一行表 = 一个可跨页切片的行）。单元格文本进入 `Block.lines[].glyphs`，
/// 所以 PDF/SVG/HTML 三个渲染器**一行都不用改**就能画出表格、文本层也自动含单元格文本。
///
/// **目录与页码（T-019）**：`TOC` 节点 → 一条目一行的目录块（标题 + 页码标签，
/// 行块策略，渲染器零改动）；`PageNumber` 节点 → 一行"当前页阿拉伯标签"。
/// 两者都要求"页码依赖分页、分页又可能依赖目录高度"的两 pass 不动点，迭代在
/// [`flows_styled_with_numbering`] 里完成（上限 [`TOC_MAX_ROUNDS`]；诊断见
/// [`layout_with_toc_report`]）。
///
/// **无编号对象文档零行为变化**：没有 `Heading`/题注/`CrossRef` 的文档，编号投影与
/// [`paragraphs_indexed`] 逐项相同，流序列因此与改前一致；三形态 sha256 的兜底见
/// `tests/two_pass_identity.rs` 与 `bash scripts/sample.sh`。**含标题的样张字节会变**
/// （标题多出编号字形），这是 T-072 的**有意基线变更**（见提交信息与报告）。
///
/// **编号默认启用（T-072 / D-21）**：本函数等价于 [`layout_with_diagnostics`] 丢弃
/// 诊断后的结果，也等价于 [`layout_numbered`]。标题带 `1` / `1.2` / `1.2.3` 编号
/// （编号 + 全角空格 U+3000 + 标题），图/表题注按章编号，`CrossRef` 默认解析成行内标签。
/// 编号是**派生量**，不回写 `Tree`（规格 `docs/dev/numbering-crossref-spec.md` §1）。
///
/// **R-39 起是统一入口 [`layout_with_options`] 的薄包装**（无资源表 + 无页眉页脚 =
/// [`LayoutOptions::default`]），结果与改前逐字段相同（`tests/layout_options.rs` 钉着）。
pub fn layout(tree: &Tree, font: &FontRef<'_>, setup: &PageSetup) -> LayoutResult {
    match layout_with_options_inner(tree, font, setup, &LayoutOptions::default()) {
        Ok((result, _diagnostics)) => result,
        Err(_) => empty_result(setup),
    }
}

/// 带两 pass 迭代诊断的排版入口（T-019）。
///
/// 与 [`layout`] **同源同结果**（同一 [`flows_styled_with_numbering`] + 同一 pass 1/2 链），
/// 只是额外把目录/页码迭代的轮数报出来，供验收与桌面壳告警用：
/// `report.converged == false` 表示 [`TOC_MAX_ROUNDS`] 轮内没到不动点
/// （结果仍按最后一轮产出，不 panic）。
///
/// 无 `TOC`/`PageNumber` 节点的文档：`rounds == 0`、`converged == true`，结果与
/// [`layout`] 逐字段相同。
pub fn layout_with_toc_report(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> (LayoutResult, TocReport) {
    if setup.validate().is_err() {
        return (
            empty_result(setup),
            TocReport {
                rounds: 0,
                converged: true,
            },
        );
    }
    // T-072：目录/页码入口与 [`layout`] 同源——编号也默认生效（否则 TOC 条目与标题
    // 文本会分叉：`page.verify.md` 的"TOC 与标题同源"判据要求条目以编号开头）。
    let num = numbering(tree);
    let ((flows, styles, notes), report, _diagnostics) =
        flows_styled_with_numbering(tree, setup, font, Some(&num), None);
    match layout_flows(&flows, &styles, &notes, font, setup) {
        Ok(res) => (res, report),
        Err(_) => (empty_result(setup), report),
    }
}

/// 应用**派生自动编号**的布局入口（T-071 / TD-18 收口）。
///
/// 与 [`layout`] 是**同一条** pass 1/2 链，只在建流时多叠三样派生文本
/// （规格 `docs/dev/numbering-crossref-spec.md`）：
/// 1. 标题块 = `编号 + 全角空格 U+3000 + 原标题`（`1` / `1.2` / `1.2.3`，同字号、同行首）；
/// 2. 图/表题注块 = `图 <章>-<序>　` / `表 <章>-<序>　` + 题注原文（题注 9 pt）；
/// 3. `CrossRef` 节点解析成的行内标签（目标不存在时**保留原文**并产诊断，
///    诊断走 [`layout_with_diagnostics`]）。
///
/// **编号不回写 `Tree`**：`tree.to_canonical()` 在调用前后逐字节相同。
/// **T-072 起这是默认行为**：[`layout`] 与 [`layout_with_toc_report`] 也走编号路径，
/// 本入口与它们同源同结果，保留是为了调用方语义清晰（以及历史测试名）；
/// 要悬空/重复引用诊断用 [`layout_with_diagnostics`]。
pub fn layout_numbered(tree: &Tree, font: &FontRef<'_>, setup: &PageSetup) -> LayoutResult {
    layout_with_diagnostics(tree, font, setup).0
}

/// [`layout_numbered`] 的诊断版：额外返回悬空/重复引用诊断（文档顺序）。
///
/// [`LayoutResult`] 的契约不加字段（`PageSetup` 同理），诊断因此走这个独立入口
/// ——与 T-019 的 [`layout_with_toc_report`] 同一处置方式。
///
/// 无 `CrossRef` 的文档返回空诊断（不是错误）；无效 `PageSetup` 与 [`layout`]
/// 同处置：返回空结果 + 空诊断（不 panic）。
pub fn layout_with_diagnostics(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> (LayoutResult, Vec<LayoutDiagnostic>) {
    if setup.validate().is_err() {
        return (empty_result(setup), Vec::new());
    }
    let num = numbering(tree);
    let ((flows, styles, notes), _report, diagnostics) =
        flows_styled_with_numbering(tree, setup, font, Some(&num), None);
    match layout_flows(&flows, &styles, &notes, font, setup) {
        Ok(res) => (res, diagnostics),
        Err(_) => (empty_result(setup), diagnostics),
    }
}

/// 带**图像资源表**的排版入口（T-017）：`Figure` 节点的 `node.text` = 资源名。
///
/// 与 [`layout`] 是**同一条** pass 1/2 链（含编号、两 pass 不动点），差别只在
/// "`Figure` 节点进不进排版"：
///
/// - 资源表里**有**该名字 → 按 96 dpi 定宽（`px_w × 25400/96` 毫点；超版心等比缩到
///   版心宽）产 [`PageItem::Image`]（页内绝对 rect、水平居中），题注排在图下方
///   ——9 pt、间距 `0.5 × 正文字号`、**图 + 题注同一页**；整组放不下时整体下移；
/// - **缺**该名字 → 记 [`LayoutDiagnostic::FigureMissingResource`]（不 panic、不静默）；
///   题注按普通文本块照排；
/// - 图高 > 70% 版心 → 记 [`LayoutDiagnostic::FigureTooLarge`]（`MT-2003`）并拒放图。
///
/// 默认入口 [`layout`] 传空资源表（签名不变、无图文档零行为变化）；资源字节的
/// 容器侧通道是 [`crate::container::read_entry`]（`resources/**` 条目），
/// CLI/desktop 的"读容器 → 建资源表 → 调本入口"接线留后续。
///
/// **R-39 起是统一入口 [`layout_with_options`] 的薄包装**（只给 `resources`），
/// 结果与改前逐字段相同。
///
/// # Errors
///
/// - `PageSetup` 非法 → 与 `validate()` 同码（`MT-2002`/`MT-5001`）；
/// - 图 + 题注整组**高于一整页**（图本身已受 70% 上限约束，通常只可能由超长题注造成）
///   → `MT-2003`（`Code::LayoutBlockOverflow`）：宁可拒绝也不静默把内容排出版心。
pub fn layout_with_resources(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
    resources: &BTreeMap<String, DecodedImage>,
) -> crate::error::Result<(LayoutResult, Vec<LayoutDiagnostic>)> {
    layout_with_options_inner(
        tree,
        font,
        setup,
        &LayoutOptions {
            resources: Some(resources),
            furniture: None,
        },
    )
    .map_err(|(error, _diagnostics)| error)
}

/// 页眉页脚参数（TD-16 / T-077 的入口 [`layout_with_furniture`] 与 R-39 的
/// 统一入口 [`layout_with_options`] 用）。
///
/// # 为什么不进 `PageSetup`
///
/// `PageSetup` 是**契约类型**（字段只增不改，`tests/contracts.rs` 钉着字段集），而
/// 页眉页脚是"这份文档的导出选项"而不是页面几何参数；塞进去还会让默认 [`layout`]
/// 多一个必须填的字段，违背"默认入口零行为变化"。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FurnitureOpts<'a> {
    /// 书名（容器 manifest 的 `title`）：**偶数页页眉**。
    ///
    /// `None` 或全空白 → 偶数页**不印页眉**（规格 §1；负控制见
    /// `tests/headers_footers.rs` 的"无标题文档"用例）。
    pub doc_title: Option<&'a str>,
    /// 是否生成页眉页脚。`false` 时 [`layout_with_furniture`] 的结果与 [`layout`]
    /// **逐字段相同**（"默认入口零行为变化"的入口级保证）。
    pub enabled: bool,
}

/// 带**页眉页脚**的排版入口（TD-16 / T-077；规格 `docs/dev/header-footer-spec.md`）。
///
/// 与 [`layout_with_diagnostics`] 是**同一条** pass 1/2 链，差别只在分页完成后给每页
/// `Page.items` 追加 [`PageItem::Furniture`]：
///
/// - **页眉**：9 pt、水平居中，基线距版心顶 `−(页边距 × 0.6)`（round 到 1/1000pt）；
///   奇数页（1-based）= **当前章名** = 该页之前（含该页）最近的 `Heading1` 块文本去掉
///   自动编号前缀（去掉开头 `数字[.数字]*` + 全角空格 U+3000）；偶数页 =
///   [`FurnitureOpts::doc_title`]（无标题不印）；
/// - **页脚**：9 pt、只印页码数字；**外侧**（奇数页右缘贴版心右缘、偶数页左缘贴版心
///   左缘），基线距版心底 `+(页边距 × 0.6)`；
/// - **目录页**（该页含 TOC 生成块）：页眉照印、页脚页码不印（规格 §1）。
///
/// **不占版心高**：页眉页脚在页边距区、不进 `Page.blocks`，不参与分页/孤寡行/浮动体，
/// 所以同一文档开/关页眉页脚时页数、每页 `blocks`、Rule/Image 几何逐字段相同
/// （`tests/headers_footers.rs::test_furniture_does_not_change_pagination` 钉着）。
///
/// 默认入口 [`layout`] **不产** Furniture；本入口在 `opts.enabled == false` 时同样不产。
///
/// **R-39 起是统一入口 [`layout_with_options`] 的薄包装**（只给 `furniture`），
/// 结果（含错误路径的空结果 + 诊断）与改前逐字段相同。
pub fn layout_with_furniture(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
    opts: &FurnitureOpts<'_>,
) -> (LayoutResult, Vec<LayoutDiagnostic>) {
    match layout_with_options_inner(
        tree,
        font,
        setup,
        &LayoutOptions {
            resources: None,
            furniture: Some(*opts),
        },
    ) {
        Ok(ok) => ok,
        Err((_error, diagnostics)) => (empty_result(setup), diagnostics),
    }
}

/// 统一排版入口的选项（R-39）：图资源表与页眉页脚**可同时生效**。
///
/// 组合语义（[`layout_with_options`]）：
///
/// - `resources = None`：`Figure` 节点**不进排版**（与默认入口 [`layout`] 的图路径相同）；
/// - `resources = Some(表)`：走 [`layout_with_resources`] 的图路径（96 dpi 定宽 /
///   超版心等比缩 / 缺图与超高诊断照旧）；
/// - `furniture = None`：不产 [`PageItem::Furniture`]；
/// - `furniture = Some(opts)` 且 `opts.enabled`：分页完成后按页追加页眉页脚
///   （[`layout_with_furniture`] 的路径）；`enabled == false` 与 `None` 等价。
///
/// 两者都开时顺序固定为**先排图、后附页眉页脚**：页眉页脚在页边距区、不占版心高，
/// 所以图/题注/正文的分页与几何与只开资源时逐字段相同；同一页的 `Page.items` 里
/// [`PageItem::Image`] 与 [`PageItem::Furniture`] 共存、互不覆盖。
///
/// 默认值 = 无资源 + 无页眉页脚 = 旧 [`layout`] 的输入（[`LayoutOptions::default`]）。
#[derive(Debug, Default, Clone, Copy)]
pub struct LayoutOptions<'a> {
    /// 图资源表：`Figure` 节点的 `text` = 资源名（[`layout_with_resources`] 的输入）。
    pub resources: Option<&'a BTreeMap<String, DecodedImage>>,
    /// 页眉页脚参数（[`FurnitureOpts`]）；`None` 或 `enabled == false` = 不产 Furniture。
    pub furniture: Option<FurnitureOpts<'a>>,
}

/// **统一排版入口**（R-39）：图资源表 + 页眉页脚一次排版同时生效。
///
/// 组合语义/优先级见 [`LayoutOptions`]。与既有三个入口的等价关系（**逐字段**，
/// 由 `tests/layout_options.rs` 钉着）：
///
/// - [`LayoutOptions::default`] == 旧 [`layout`]；
/// - 只给 `resources` == [`layout_with_resources`]；
/// - 只给 `furniture` == [`layout_with_furniture`]；
/// - 两者都开 = 先建流排图（编号 / 两 pass 不动点同 [`layout_with_resources`]），
///   再 pass 2 分页，最后 [`attach_furniture`] 给每页追加页眉页脚。
///
/// **诊断合并**：返回的诊断 = 建流期诊断（编号/引用 + 图资源，顺序与
/// [`layout_with_resources`] 相同）；页眉页脚只消费已分页结果，不产诊断。
///
/// # Errors
///
/// 与 [`layout_with_resources`] 同处置：`PageSetup` 非法 → `validate()` 同码
/// （`MT-2002`/`MT-5001`）；图 + 题注整组高于一整页 → `MT-2003`。
pub fn layout_with_options(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
    options: &LayoutOptions<'_>,
) -> crate::error::Result<(LayoutResult, Vec<LayoutDiagnostic>)> {
    layout_with_options_inner(tree, font, setup, options).map_err(|(error, _diagnostics)| error)
}

/// [`layout_with_options`] 的实体：错误时把**本次建流已产出的诊断**一起交回。
///
/// 为什么不用 `Result<_, MatiaError>` 直接实现：既有 [`layout_with_furniture`] 的
/// 错误路径返回（空结果, 诊断），诊断不能在薄包装里丢；错误 + 诊断的内部通道
/// 让三个既有入口的行为逐字段保持不变。
fn layout_with_options_inner(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
    options: &LayoutOptions<'_>,
) -> Result<(LayoutResult, Vec<LayoutDiagnostic>), (crate::error::MatiaError, Vec<LayoutDiagnostic>)>
{
    setup.validate().map_err(|error| (error, Vec::new()))?;
    let num = numbering(tree);
    // ① 建流：图资源在 build 阶段进 `Flow::Figure`（不改页眉页脚路径）。
    let ((flows, styles, notes), _report, diagnostics) =
        flows_styled_with_numbering(tree, setup, font, Some(&num), options.resources);
    // ② pass 2 分页；失败时把诊断带回（既有 furniture 入口的错误路径契约）。
    let mut result = match layout_flows(&flows, &styles, &notes, font, setup) {
        Ok(result) => result,
        Err(error) => return Err((error, diagnostics)),
    };
    // ③ 分页**之后**才附页眉页脚（不占版心高、不参与分页；规格 §2 第一条硬约束）。
    if let Some(furniture) = &options.furniture {
        if furniture.enabled {
            attach_furniture(&mut result, &flows, font, setup, furniture);
        }
    }
    Ok((result, diagnostics))
}

/// 语义树 → pass 1 的输入流（文本 + 表格 + 目录/页码生成块，按**文档顺序**）。
///
/// 与 [`paragraphs_styled`] 的差别：`Table`/`TOC`/`PageNumber` 节点不再被跳过。
/// 过滤规则复用 [`node_block`]，所以**无生成节点文档的流序列与旧路径逐项相同**。
///
/// **T-072 起编号默认启用**：本入口与 [`layout`] 同源，走
/// [`flows_styled_with_numbering`] 的编号分支。编辑层缓存
/// （`edit::layout_cache`）也走这里，因此"缓存结果 == `layout()`"这条不变量在
/// 编号默认后仍成立（`tests/incremental_relayout.rs` / `tests/toc.rs` 钉着）。
pub(crate) fn flows_styled(
    tree: &Tree,
    setup: &PageSetup,
    font: &FontRef<'_>,
) -> (Vec<build::Flow>, Vec<BlockStyle>, Vec<String>) {
    let (flows, styles, notes, _diagnostics) = flows_styled_with_resources(tree, setup, font, None);
    (flows, styles, notes)
}

/// [`flows_styled`] 的**资源表版**（R-41③ 的编辑层增量缓存入口）。
///
/// 与 [`layout_with_resources`] / [`layout_with_options`] 是**同一条**建流链（同一
/// [`flows_styled_with_numbering`]）：`resources = None` 时与 [`flows_styled`] 逐项相同，
/// `Some(表)` 时才可能产 [`build::Flow::Figure`]。额外把**最终那份流**的布局诊断
/// （编号/交叉引用 + 图资源）一起交出——缓存要在不重排的前提下给出与
/// [`layout_with_options`] 相同的诊断。
///
/// 为什么不把 `resources` 直接加进 [`flows_styled`] 的签名：后者是既有 pub(crate) 面，
/// 带资源的调用点只有编辑层缓存一处；加参数会让所有既有调用点被迫改，违背"纯增量包装"。
pub(crate) fn flows_styled_with_resources(
    tree: &Tree,
    setup: &PageSetup,
    font: &FontRef<'_>,
    resources: Option<&BTreeMap<String, DecodedImage>>,
) -> (
    Vec<build::Flow>,
    Vec<BlockStyle>,
    Vec<String>,
    Vec<LayoutDiagnostic>,
) {
    let num = numbering(tree);
    let ((flows, styles, notes), _report, diagnostics) =
        flows_styled_with_numbering(tree, setup, font, Some(&num), resources);
    (flows, styles, notes, diagnostics)
}

/// 文档里的脚注输入（T-016）：注文文本 + 每个正文块里的引用。
///
/// # v1 节点约定（T-016 的输入契约）
///
/// - `FootnoteRef` = 行内引用节点，**按文档顺序**与 `Footnote` 节点 1:1 配对
///   （第 k 个引用 ↔ 第 k 条注文）；节点自身文本 v1 要求为空（编号由排版自动生成）。
/// - `Footnote` = 注文节点，`text` 是注文内容；它**不进正文流**。
/// - 引用节点应放在某个文本块（`Paragraph`/`Heading`/…）之下：排版按子节点顺序
///   把它插进块文本的对应字节位置（`TextFootnote::byte`）。若引用不在文本块里，
///   或所在块有非空 `text`（无法确定行内位置），引用槽退到块文本末尾（v1 保守处理）。
#[derive(Debug, Default)]
struct FootnoteInput {
    /// 注文文本（文档顺序；下标 = 注文序号）
    notes: Vec<String>,
    /// 节点下标 → 该节点（正文块）里的注文序号（按子节点顺序）
    refs_of: Vec<Option<Vec<usize>>>,
}

/// 扫一遍语义树，抽出脚注输入（T-016；唯一实现）。
fn footnote_input(tree: &Tree) -> FootnoteInput {
    let mut input = FootnoteInput {
        notes: Vec::new(),
        refs_of: vec![None; tree.nodes.len()],
    };
    for (index, node) in tree.nodes.iter().enumerate() {
        if node.kind != "Footnote" {
            continue;
        }
        // 注文内容的抽取规则与 `node_block` 的"直接文本或聚合子节点文本"一致：
        // 注文若挂在容器下（自身 text 为空），把直接子节点的非空 text 按序拼接。
        let mut text = node.text.clone();
        if text.is_empty() {
            for child in &tree.nodes {
                if child.parent == Some(index) && !child.text.is_empty() {
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(&child.text);
                }
            }
        }
        input.notes.push(text);
    }
    // 引用：文档顺序编号（= 配对的注文序号），并挂到最近的"可排版祖先"上。
    let mut note_index = 0usize;
    for (index, node) in tree.nodes.iter().enumerate() {
        if node.kind != "FootnoteRef" {
            continue;
        }
        let owner = layout_owner(tree, index);
        let current = note_index;
        note_index += 1;
        if let Some(owner) = owner {
            let slots = input.refs_of[owner].get_or_insert_with(Vec::new);
            slots.push(current);
        }
    }
    input
}

/// `FootnoteRef` 的**最近可排版祖先**（`node_block` 会产出块的那个节点）。
///
/// 引用自身不是排版节点；它要么是段落的直接子节点，要么包在容器里。这里向上找
/// 第一个 `is_layout_candidate` 的祖先；找不到 → `None`（该引用不落版，v1 保守）。
fn layout_owner(tree: &Tree, index: usize) -> Option<usize> {
    let mut current = tree.nodes.get(index)?.parent;
    while let Some(parent) = current {
        let node = tree.nodes.get(parent)?;
        if is_layout_candidate(&node.kind) {
            return Some(parent);
        }
        current = node.parent;
    }
    None
}

/// 一个正文块里的引用字节位置（T-016）。
///
/// 规则见 [`FootnoteInput`]：块有非空自身 `text` 时全部追加到末尾；否则按直接子节点
/// 顺序重放 `node_block` 的聚合规则（非空 text 子节点用 `' '` 连接），在每个
/// `FootnoteRef` 子节点出现的位置记一个字节偏移。偏移最后夹到块文本长度内（防御）。
fn ref_positions(
    tree: &Tree,
    owner: usize,
    block_text: &str,
    note_indices: &[usize],
) -> Vec<build::TextFootnote> {
    let node = match tree.nodes.get(owner) {
        Some(node) => node,
        None => return Vec::new(),
    };
    let mut out: Vec<build::TextFootnote> = Vec::with_capacity(note_indices.len());
    if !node.text.is_empty() {
        for &note in note_indices {
            out.push(build::TextFootnote {
                byte: block_text.len(),
                note,
            });
        }
        return out;
    }
    let mut built = 0usize;
    let mut next = 0usize;
    for child in &tree.nodes {
        if child.parent != Some(owner) {
            continue;
        }
        if child.kind == "FootnoteRef" {
            if let Some(&note) = note_indices.get(next) {
                out.push(build::TextFootnote {
                    byte: built.min(block_text.len()),
                    note,
                });
                next += 1;
            }
            // v1 约定引用节点文本为空；若不为空，`node_block` 会把它聚进块文本，
            // 这里也照样计入长度，保证后续偏移不错位。
            if !child.text.is_empty() {
                if built > 0 {
                    built += 1;
                }
                built += child.text.len();
            }
            continue;
        }
        if child.kind == "Footnote" {
            // 注文节点不是正文文本（v1 约定它不作为文本块的直接子节点）；跳过。
            continue;
        }
        if !child.text.is_empty() {
            if built > 0 {
                built += 1;
            }
            built += child.text.len();
        }
    }
    out
}

/// pass 1 的输入打包：`(流, 每流样式, 注文文本)`（T-016 起注文文本要一起走）。
pub(crate) type StyledFlows = (Vec<build::Flow>, Vec<BlockStyle>, Vec<String>);

/// [`flows_styled`] 的两 pass 不动点版本：返回最终流 + 诊断。
///
/// # 迭代（`docs/verify/page.verify.md:27`，上限 [`TOC_MAX_ROUNDS`]）
///
/// 1. 用当前页码标签猜测建流（首轮全 `"0"`）→ pass 1 建行 → pass 2 分页；
/// 2. 从分页结果读出每个标题 / `PageNumber` 块的**实际页**，标签改成 `页下标 + 1`；
/// 3. 标签不再变化 → 不动点，返回建出这些标签的那份流。
///
/// # 为什么正常情况下第 2 轮就收敛
///
/// 目录块的**行数只由标题文本决定**：页码标签是"排完贴上去的字形"、预留宽度是常数
/// （`build::TOC_LABEL_RESERVE_DIGITS`），标签数值只改字形 x、不改任何行数/高度。
/// 同理 `PageNumber` 恒为一行。于是第 1 轮拿到的真实页号在第 2 轮只是被确认——
/// 除非文档本身排版失败（那时返回最后一轮流，外层报同一个分页错误）。
///
/// # 无生成节点
///
/// 直接走单趟建流（`rounds = 0`），与 T-019 之前的路径逐项相同（零行为变化）。
/// 两 pass 不动点 + 编号的统一实现（T-071 引入，T-072 起是全仓唯一路径）：
/// `numbering` 非空时把派生编号 / 引用标签落成文本，并把诊断带出来。
///
/// `None` 只保留给"解析失败退回未编号"的防御分支（今天的生产调用点都传 `Some`；
/// 传 `None` 时结果与 T-071 之前的改前行为逐项相同，便于测试做对照）。
///
/// `resources`：图资源表（T-017）。`None` = 不接线图（默认入口 `layout()` 的路径），
/// 结果与 T-017 之前逐字段相同；`Some` 时才可能产 [`build::Flow::Figure`]。
fn flows_styled_with_numbering(
    tree: &Tree,
    setup: &PageSetup,
    font: &FontRef<'_>,
    numbering: Option<&Numbering>,
    resources: Option<&BTreeMap<String, DecodedImage>>,
) -> (StyledFlows, TocReport, Vec<LayoutDiagnostic>) {
    let numbering_diagnostics: Vec<LayoutDiagnostic> = numbering
        .map(|num| num.diagnostics.clone())
        .unwrap_or_default();
    let needs_fixpoint = tree
        .nodes
        .iter()
        .any(|n| n.kind == "TOC" || n.kind == "PageNumber" || n.kind == "FigureList");
    if !needs_fixpoint {
        let (flows, styles, notes, info) = flows_styled_once(
            tree,
            setup,
            font,
            &GeneratedLabels::default(),
            numbering,
            resources,
        );
        let diagnostics = merged_diagnostics(&numbering_diagnostics, &info);
        return (
            (flows, styles, notes),
            TocReport {
                rounds: 0,
                converged: true,
            },
            diagnostics,
        );
    }
    let heading_count = paragraphs_indexed(tree)
        .iter()
        .filter(|(_, kind, _)| kind.is_heading())
        .count();
    let page_count = tree.nodes.iter().filter(|n| n.kind == "PageNumber").count();
    let figure_count = figure_list_entry_count(tree);
    let mut labels = GeneratedLabels::initial(heading_count, page_count, figure_count);
    let mut last: Option<(StyledFlows, usize, Vec<LayoutDiagnostic>)> = None;
    for round in 1..=TOC_MAX_ROUNDS {
        let (flows, styles, notes, info) =
            flows_styled_once(tree, setup, font, &labels, numbering, resources);
        // 诊断属于**最终那一份流**（不动点每轮重算建流，缺图每轮都会重现；
        // 只有最后一轮的诊断才是与返回结果同源的那份）。
        let diagnostics = merged_diagnostics(&numbering_diagnostics, &info);
        let built = build::build_flows(&flows, &styles, font, setup, &notes);
        let pages = match stack::stack_items(
            built.items,
            built.block_refs,
            setup,
            built.grid,
            &built.notes,
        ) {
            Ok((pages, _)) => pages,
            // 分页失败（MT-2002 等）：标签无从谈起，把最后一轮流交回外层报同一个错。
            Err(_) => {
                return (
                    (flows, styles, notes),
                    TocReport {
                        rounds: round,
                        converged: false,
                    },
                    diagnostics,
                )
            }
        };
        let next = next_labels(&pages, &info, &labels);
        if next == labels {
            return (
                (flows, styles, notes),
                TocReport {
                    rounds: round,
                    converged: true,
                },
                diagnostics,
            );
        }
        labels = next;
        last = Some(((flows, styles, notes), round, diagnostics));
    }
    match last {
        Some(((flows, styles, notes), rounds, diagnostics)) => (
            (flows, styles, notes),
            TocReport {
                rounds,
                converged: false,
            },
            diagnostics,
        ),
        // 循环至少跑一轮，理论上不可达；防御性退回单轮（不 panic、不丢内容）
        None => {
            let (flows, styles, notes, info) = flows_styled_once(
                tree,
                setup,
                font,
                &GeneratedLabels::default(),
                numbering,
                resources,
            );
            let diagnostics = merged_diagnostics(&numbering_diagnostics, &info);
            (
                (flows, styles, notes),
                TocReport {
                    rounds: 0,
                    converged: false,
                },
                diagnostics,
            )
        }
    }
}

/// 编号/引用诊断 + 建流诊断（T-017 图资源）合并成调用方看到的**一份**列表。
fn merged_diagnostics(
    numbering: &[LayoutDiagnostic],
    info: &GeneratedBlocks,
) -> Vec<LayoutDiagnostic> {
    let mut out = Vec::with_capacity(numbering.len() + info.diagnostics.len());
    out.extend_from_slice(numbering);
    out.extend_from_slice(&info.diagnostics);
    out
}

/// 用给定标签猜测建一趟流（文本 + 表格 + 生成块）。
///
/// # BlockId 契约（T-015 与 T-E7 共同钉住）
///
/// 文本流的 id == `paragraphs_indexed` 下标（与改前逐位相同）；生成块（表格 / `TOC` /
/// `PageNumber`）的 id 落在文本 id 空间**之后**，按文档顺序从 `text_total` 起分配
/// （`extra_id` 一个计数器给三种生成块共用）。**不许**把生成块 id 插进文本 id 空间——
/// 否则含表格文档里后续段落的 `BlockId` 会整体漂移，desktop 编辑映射
/// （`BlockId.0 == paragraphs_indexed 下标`）当场错位（`tests/incremental_relayout.rs`
/// 与 `tests/table_split.rs` 钉着）。
fn flows_styled_once(
    tree: &Tree,
    setup: &PageSetup,
    font: &FontRef<'_>,
    labels: &GeneratedLabels,
    numbering: Option<&Numbering>,
    resources: Option<&BTreeMap<String, DecodedImage>>,
) -> (
    Vec<build::Flow>,
    Vec<BlockStyle>,
    Vec<String>,
    GeneratedBlocks,
) {
    let table_opts = table::TableOptions::for_setup(setup, font);
    let body_style = style_from_kind(BlockKind::Paragraph, setup);
    // T-016：先把脚注输入（注文 + 每个正文块里的引用）扫出来；无脚注文档为空，
    // 后面的流序列与改前逐项相同（零行为变化）。
    let footnotes = footnote_input(tree);
    // 单节点 → 块文本先算一遍：文本块总数决定生成块 BlockId 的起点。
    //
    // T-071：编号模式（`numbering = Some`）下标题文本带编号、聚合块里的 CrossRef
    // 换成行内标签、题注节点作为**正文块**出现（题注也算文本块，占用文本 id 空间；
    // 这是新入口的 BlockId 契约，旧入口不变）。
    let blocks: Vec<Option<(BlockKind, String)>> = (0..tree.nodes.len())
        .map(|i| match numbering {
            Some(num) => match node_block_numbered(tree, i, num) {
                Some(block) => Some(block),
                None => caption_block_text(tree, i, num).map(|text| (BlockKind::Paragraph, text)),
            },
            None => node_block(tree, i),
        })
        .collect();
    let text_total = blocks.iter().filter(|b| b.is_some()).count() as u32;
    // 节点下标 → 文本块 id（−1 表示该节点不产文本块）。题注并入图流时仍要
    // **占住自己的文本 id**（BlockId 契约：`BlockId.0 == 文本块序号`，R-33 起
    // 题注也算文本块），所以先算一张表，主循环里跳过题注节点时只前进 `text_id`。
    let mut text_ids: Vec<Option<u32>> = vec![None; tree.nodes.len()];
    {
        let mut next_id = 0u32;
        for (index, block) in blocks.iter().enumerate() {
            if block.is_some() {
                if let Some(slot) = text_ids.get_mut(index) {
                    *slot = Some(next_id);
                }
                next_id += 1;
            }
        }
    }
    // T-017：图 → 题注的关联（T-071 的 `caption_owner` 规则：直接子节点，或紧跟前一个
    // 兄弟 `Figure`）。只扫 `FigureCaption` 节点；无图文档这张表为空（零行为变化）。
    let mut figure_captions: HashMap<usize, usize> = HashMap::new();
    for index in 0..tree.nodes.len() {
        let is_caption = tree
            .nodes
            .get(index)
            .map(|node| node.kind == "FigureCaption")
            .unwrap_or(false);
        if !is_caption {
            continue;
        }
        if let Some(owner) = caption_owner(tree, index) {
            let owner_is_figure = tree
                .nodes
                .get(owner)
                .map(|node| node.kind == "Figure")
                .unwrap_or(false);
            if owner_is_figure {
                figure_captions.entry(owner).or_insert(index);
            }
        }
    }
    // TD-17：图目录的条目与目标（文档顺序）。条目来自**关联到 Figure 的 FigureCaption**，
    // 与正文题注同源（见 [`figure_list_caption_indices`] 的负控制理由）；标题在
    // 编号入口下是 `图 <章>-<序>　<题注原文>`。无 `FigureList` 节点时这张表不参与任何流。
    let figure_list_captions = figure_list_caption_indices(tree);
    let figure_titles = match numbering {
        Some(num) => figure_list_titles(tree, num),
        None => Vec::new(),
    };
    // T-015/TD-17：表 → 表题的关联。关联规则与 [`caption_owner`] **同一条**：
    // 题注是表的直接子节点，或同父**前一个**兄弟是 `Table`（canonical 里表题在表上方，
    // 因此它在 `tree.nodes` 里紧挨在表之前）。只关联**真的能排出**的表：空表
    // （无表行/无单元格）不产块，它的题注照旧独立成文本块（不静默丢内容）；
    // 一张表至多收文档顺序第一条题注（"每表至多一条题注"）。
    let mut table_boxes: Vec<Option<TableBox>> = (0..tree.nodes.len()).map(|_| None).collect();
    for index in 0..tree.nodes.len() {
        if tree.nodes.get(index).map(|node| node.kind.as_str()) != Some("Table") {
            continue;
        }
        if let Some(tb) = table::build_table(tree, index, BlockId(0), font, &table_opts) {
            if let Some(slot) = table_boxes.get_mut(index) {
                *slot = Some(tb);
            }
        }
    }
    let mut table_captions: HashMap<usize, usize> = HashMap::new();
    for index in 0..tree.nodes.len() {
        let is_caption = tree
            .nodes
            .get(index)
            .map(|node| node.kind == "TableCaption")
            .unwrap_or(false);
        if !is_caption {
            continue;
        }
        let Some(owner) = caption_owner(tree, index) else {
            continue;
        };
        if table_boxes.get(owner).is_none_or(|slot| slot.is_none()) {
            continue;
        }
        if table_captions.contains_key(&owner) {
            continue;
        }
        // 无文本的题注不产块（`caption_block_text` 的既有语义），也就没有可并进表流的内容。
        let has_text = match numbering {
            Some(num) => caption_block_text(tree, index, num).is_some(),
            None => own_or_aggregated_text(tree, index).is_some(),
        };
        if !has_text {
            continue;
        }
        table_captions.insert(owner, index);
    }
    // 已被表流收进题注的节点（主循环跳过它们，但 `text_id` 照常前进）。
    // 图题**不在这里预标**：图流只有资源就绪时才产生，缺资源时题注仍须独立照排
    // （T-017 的既有语义，`tests/figure.rs` 钉着）。
    let mut consumed_caption: Vec<bool> = vec![false; tree.nodes.len()];
    for caption in table_captions.values() {
        if let Some(slot) = consumed_caption.get_mut(*caption) {
            *slot = true;
        }
    }
    // 标题块（文本 id 空间）先扫一遍：`TOC` 节点可能在标题之前，而条目必须来自
    // 全文档所有 `Heading`（按文档顺序）——不能在主循环里边走边收集。
    let mut headings: Vec<(BlockId, u8, String)> = Vec::new();
    {
        for (text_id, (kind, text)) in blocks.iter().flatten().enumerate() {
            if kind.is_heading() {
                if let Some(level) = kind.heading_level() {
                    headings.push((BlockId(text_id as u32), level, text.clone()));
                }
            }
        }
    }
    let mut info = GeneratedBlocks {
        heading_ids: headings.iter().map(|(id, _, _)| *id).collect(),
        page_ids: Vec::new(),
        figure_ids: Vec::new(),
        diagnostics: Vec::new(),
    };
    // T-017/TD-17：图题注块 id（题注节点下标 → 块 id），图目录的页码反查用。
    let mut figure_caption_blocks: HashMap<usize, BlockId> = HashMap::new();
    let mut flows: Vec<build::Flow> = Vec::with_capacity(tree.nodes.len());
    let mut styles: Vec<BlockStyle> = Vec::with_capacity(tree.nodes.len());
    let mut text_id = 0u32;
    let mut extra_id = text_total;
    for (i, block) in blocks.into_iter().enumerate() {
        if consumed_caption.get(i).copied().unwrap_or(false) {
            // 题注已被并进前面的图流（T-017）：不单独产文本流，但它**占住的文本 id**
            // 要照常跳过——否则图之后所有块的 `BlockId` 会整体漂移一位。
            //
            // R-45①：**只有真的产出了文本块的题注才占文本 id**。空 `FigureCaption`
            // 被图流消费后不产块（`caption_block_text` 对空题注返回 `None`），若无条件
            // `text_id += 1` 会在文本 id 空间留下空洞 → 后续正文块 id 越过
            // `text_total`，与图兜底题注块的生成块 id 撞车 → `stack.rs::figure_of`
            // 按题注 id 查图时把同一张图再 push 一次（最小复现 images=2）。
            if block.is_some() {
                text_id += 1;
            }
            continue;
        }
        if let Some((kind, text)) = block {
            let props = tree.nodes.get(i).map(|n| n.props).unwrap_or_default();
            // T-016：该块里的引用（按子节点顺序）→ 块文本里的字节位置。
            let refs = match footnotes.refs_of.get(i).and_then(|r| r.as_ref()) {
                Some(note_indices) => ref_positions(tree, i, &text, note_indices),
                None => Vec::new(),
            };
            flows.push(build::Flow::Text {
                id: BlockId(text_id),
                kind,
                text,
                footnotes: refs,
            });
            // 题注块用 9 pt 档（D-20 第 14 条）；其余块仍走 props 通道。
            let is_caption = numbering.is_some()
                && tree
                    .nodes
                    .get(i)
                    .map(|node| is_caption_kind(&node.kind))
                    .unwrap_or(false);
            styles.push(if is_caption {
                caption_style()
            } else {
                style_for(&props, kind, setup)
            });
            text_id += 1;
            continue;
        }
        match tree.nodes.get(i).map(|n| n.kind.as_str()) {
            Some("Table") => {
                // v1：表格样式固定取正文（Table 节点自身的 props 不参与，见任务书范围）。
                // TD-17：能关联到表题时，表题随**表流**一起交给 pass 1（题注块 id 沿用它
                // 自己的文本 id），pass 2 于是能把"题注 + 表首片同页"做成一次判据。
                if let Some(tb) = table_boxes.get_mut(i).and_then(|slot| slot.take()) {
                    let caption = table_captions.get(&i).and_then(|node| {
                        let id = text_ids.get(*node).copied().flatten()?;
                        let text = match numbering {
                            Some(num) => caption_block_text(tree, *node, num)?,
                            None => own_or_aggregated_text(tree, *node)?,
                        };
                        Some(build::TableCaptionFlow {
                            id: BlockId(id),
                            text,
                            style: caption_style(),
                        })
                    });
                    let mut tb = tb;
                    tb.id = BlockId(extra_id);
                    flows.push(build::Flow::Table(build::TableFlow { table: tb, caption }));
                    styles.push(body_style);
                    extra_id += 1;
                }
            }
            Some("TOC") => {
                let entries: Vec<build::TocEntry> = headings
                    .iter()
                    .enumerate()
                    .map(|(k, (_, level, title))| build::TocEntry {
                        level: *level,
                        title: title.clone(),
                        label: label_at(&labels.heading, k),
                    })
                    .collect();
                // 文档里没有标题 → 空目录 = 不产空块（PRD §7.1）
                if !entries.is_empty() {
                    flows.push(build::Flow::Toc(build::TocFlow {
                        id: BlockId(extra_id),
                        entries,
                    }));
                    styles.push(body_style);
                    extra_id += 1;
                }
            }
            Some("PageNumber") => {
                let k = info.page_ids.len();
                flows.push(build::Flow::Text {
                    id: BlockId(extra_id),
                    kind: BlockKind::Paragraph,
                    text: label_at(&labels.page, k),
                    footnotes: Vec::new(),
                });
                styles.push(body_style);
                info.page_ids.push(BlockId(extra_id));
                extra_id += 1;
            }
            // TD-17：`FigureList` → 图目录生成块（一条目一行：图标签 + 题注文本 + 页码标签）。
            //
            // 与 TOC 同款两 pass 不动点：页码标签来自上一轮分页结果（`labels.figure`），
            // 收敛判据同 [`TOC_MAX_ROUNDS`]。文档里没有可进图目录的图 → 不产空块（PRD §7.1）。
            Some("FigureList") => {
                let entries: Vec<build::FigureListEntry> = figure_titles
                    .iter()
                    .enumerate()
                    .map(|(k, title)| build::FigureListEntry {
                        title: title.clone(),
                        label: label_at(&labels.figure, k),
                    })
                    .collect();
                if !entries.is_empty() {
                    flows.push(build::Flow::FigureList(build::FigureListFlow {
                        id: BlockId(extra_id),
                        entries,
                    }));
                    styles.push(body_style);
                    extra_id += 1;
                }
            }
            // T-017：`Figure` → 图流（图 + 题注一个盒子）。资源名 = 节点 text。
            //
            // 两条**显式失败**路径（都不 panic、都不静默丢内容）：
            // - 缺资源 → 诊断 `FigureMissingResource`，题注仍走旧文本块路径；
            // - 图高 > 70% 版心 → 诊断 `FigureTooLarge`（MT-2003），拒放图、题注照排。
            // 资源入口为 `None`（默认 `layout()`）时图**不进排版**，与 T-017 之前逐字段相同。
            Some("Figure") => {
                let (Some(num), Some(resources)) = (numbering, resources) else {
                    continue;
                };
                let Some(node) = tree.nodes.get(i) else {
                    continue;
                };
                let resource = node.text.trim();
                // 题注节点（T-071 关联规则）与题注文本：编号标签 + 全角空格 + 原文；
                // 题注节点在但文本为空时用标签兜底；图无题注时也用图标签兜底，
                // 保证图至少有一个可落的题注行（图的 `PageItem` 由题注首行定位）。
                let caption_index = figure_captions.get(&i).copied();
                let caption_text = match caption_index {
                    Some(c) => caption_block_text(tree, c, num)
                        .or_else(|| num.labels.get(c).and_then(|label| label.clone())),
                    None => None,
                }
                .or_else(|| num.labels.get(i).and_then(|label| label.clone()))
                .unwrap_or_else(|| "图".to_string());
                let Some(img) = resources.get(resource) else {
                    info.diagnostics
                        .push(LayoutDiagnostic::FigureMissingResource {
                            node: i,
                            resource: resource.to_string(),
                        });
                    continue;
                };
                let (width, height) = figure_image_size(img, setup);
                let limit = Length::from_em_per_mille(setup.content_height(), FLOAT_AREA_PER_MILLE);
                if !float_area_ok(setup.content_height(), &[height], FLOAT_AREA_PER_MILLE) {
                    info.diagnostics.push(LayoutDiagnostic::FigureTooLarge {
                        node: i,
                        image_height: height,
                        limit,
                    });
                    continue;
                }
                // 题注块 id：题注节点会产文本块 → 沿用它的文本 id（BlockId 契约）；
                // 否则（无题注/空题注）从生成块 id 空间分配，**不插进文本 id 空间**。
                let text_caption_id = caption_index
                    .filter(|c| consumed_caption.get(*c).copied() != Some(true))
                    .and_then(|c| text_ids.get(c).copied().flatten());
                let caption_id = match text_caption_id {
                    Some(id) => BlockId(id),
                    None => {
                        let id = BlockId(extra_id);
                        extra_id += 1;
                        id
                    }
                };
                if let Some(c) = caption_index {
                    if let Some(slot) = consumed_caption.get_mut(c) {
                        *slot = true;
                    }
                }
                // 图目录的页码反查：题注块落在哪页 == 图落在哪页（T-017 的同页保证）。
                if let Some(c) = caption_index {
                    figure_caption_blocks.insert(c, caption_id);
                }
                let figure_id = BlockId(extra_id);
                extra_id += 1;
                flows.push(build::Flow::Figure(build::FigureFlow {
                    id: figure_id,
                    image: FigureImage {
                        px_w: img.width_px,
                        px_h: img.height_px,
                        pixels: Arc::from(img.rgba.clone().into_boxed_slice()),
                        left: Length::from_milli(
                            (setup.content_width().milli() - width.milli()) / 2,
                        ),
                        width,
                        height,
                    },
                    caption_id,
                    caption_text,
                    gap: Length::from_milli(setup.body_size.milli() / 2),
                }));
                styles.push(caption_style());
            }
            _ => {}
        }
    }
    // TD-17：图目录条目的目标块 id（与 `figure_titles` 同序）。`None` = 这次没排出来
    // （默认入口无资源表 / 缺资源 / 图超大被拒放），下一轮标签沿用上一轮（不振荡）。
    info.figure_ids = figure_list_captions
        .iter()
        .map(|caption| figure_caption_blocks.get(caption).copied())
        .collect();
    // V-6 / R-48：布局不支持的节点类型**禁止静默丢弃**——每个 kind 一条诊断（同类合并
    // 计数）。放在主循环之后统一扫一遍（而不是在每个 `_ => {}` 分支里计数）：这样
    // "被跳过"的每个节点恰好被统计一次，不受消费顺序/两 pass 迭代影响（诊断只来自
    // 最终那一份流，见 `flows_styled_with_numbering`）。
    info.diagnostics.extend(
        unsupported_node_kinds(tree)
            .into_iter()
            .map(|(kind, count)| LayoutDiagnostic::UnsupportedNode { kind, count }),
    );
    (flows, styles, footnotes.notes, info)
}

/// 取第 `index` 个标签；越界（防御：标签表与生成块数量由同一棵树算出）时给 `"0"`。
fn label_at(labels: &[String], index: usize) -> String {
    match labels.get(index) {
        Some(label) => label.clone(),
        None => "0".to_string(),
    }
}

/// 某生成块**首次**出现在哪一页（页下标 0 起）。
///
/// "首次出现"就是该块首个片段所在页——目录要的正是"标题从哪一页开始"。
fn page_of_block(pages: &[Page], id: BlockId) -> Option<usize> {
    pages
        .iter()
        .position(|page| page.blocks.iter().any(|block| block.id == id))
}

/// 由一轮分页结果算出下一轮的页码标签（页下标 + 1，通篇阿拉伯）。
///
/// 块排不出（全缺字/空白）时保留上一轮标签，避免"找不到页 → 标签永远变"的振荡。
fn next_labels(pages: &[Page], info: &GeneratedBlocks, prev: &GeneratedLabels) -> GeneratedLabels {
    let label_of = |id: BlockId, prev: &[String], index: usize| -> String {
        match page_of_block(pages, id) {
            Some(page) => (page + 1).to_string(),
            None => match prev.get(index) {
                Some(label) => label.clone(),
                None => "0".to_string(),
            },
        }
    };
    GeneratedLabels {
        heading: info
            .heading_ids
            .iter()
            .enumerate()
            .map(|(k, id)| label_of(*id, &prev.heading, k))
            .collect(),
        page: info
            .page_ids
            .iter()
            .enumerate()
            .map(|(k, id)| label_of(*id, &prev.page, k))
            .collect(),
        figure: info
            .figure_ids
            .iter()
            .enumerate()
            .map(|(k, id)| match id {
                Some(id) => label_of(*id, &prev.figure, k),
                // 目标这次没排出来（缺资源/拒放）：沿用上一轮标签，避免"找不到页 →
                // 标签永远变"的振荡（与 `label_of` 的块排不出分支同处置）。
                None => match prev.figure.get(k) {
                    Some(label) => label.clone(),
                    None => "0".to_string(),
                },
            })
            .collect(),
    }
}

/// pass 1 + pass 2 的串联点（`layout` / `layout_with_toc_report` 共用）。
fn layout_flows(
    flows: &[build::Flow],
    styles: &[BlockStyle],
    notes: &[String],
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> crate::error::Result<LayoutResult> {
    let built = build::build_flows(flows, styles, font, setup, notes);
    let (pages, glyph_count) = stack::stack_items(
        built.items,
        built.block_refs,
        setup,
        built.grid,
        &built.notes,
    )?;
    Ok(LayoutResult {
        setup: *setup,
        pages,
        glyph_count,
    })
}

/// 给每页追加页眉/页脚（TD-16 / T-077 的唯一实现点）。
///
/// 输入是**已经分页完成**的 `LayoutResult`：页眉页脚不占版心高，所以它们必须在
/// pass 2 之后生成——早于分页就必然改变游标/分页（规格 §2 的第一条硬约束）。
///
/// 目录页判定用 pass 1 的流：`Flow::Toc` 的 id 就是 TOC 生成块的 `BlockId`
/// （`flows_styled_once` 的 BlockId 契约），页里含该 id 的块即目录页。
/// 用流而不是新增 `GeneratedBlocks` 字段：本函数已经在调用链上拿到了流。
fn attach_furniture(
    res: &mut LayoutResult,
    flows: &[build::Flow],
    font: &FontRef<'_>,
    setup: &PageSetup,
    opts: &FurnitureOpts<'_>,
) {
    let toc_ids: HashSet<BlockId> = flows
        .iter()
        .filter_map(|flow| match flow {
            build::Flow::Toc(toc) => Some(toc.id),
            _ => None,
        })
        .collect();
    attach_furniture_with_toc_ids(res, &toc_ids, font, setup, opts);
}

/// [`attach_furniture`] 的实体（R-41③ 的编辑层增量缓存入口）：目录页判据由调用方给
/// **TOC 生成块的 `BlockId` 集合**，而不是整份建流。
///
/// 为什么拆出这个入口：缓存为了判目录页去持有 `flows` 不划算（`flows` 含全文文本，
/// 等于第二份文档）；TOC 块的 id 在缓存里从建流的 `Flow::Toc` 取一次存成小表即可。
/// 行为与 [`attach_furniture`] 逐字段相同（同一段实现，前者只是算 `toc_ids` 的包装）。
pub(crate) fn attach_furniture_with_toc_ids(
    res: &mut LayoutResult,
    toc_ids: &HashSet<BlockId>,
    font: &FontRef<'_>,
    setup: &PageSetup,
    opts: &FurnitureOpts<'_>,
) {
    let margin_offset = furniture_margin_offset(setup.margin);
    let metrics = furniture_metrics(font, setup);
    // 页眉文本在**同一章内逐页重复**（奇数页）：按 (文本, 对齐) 缓存行盒模板，每个不同
    // 文本只做一次 tokenize/断行/字形定位——页数越多收益越大。页脚数字每页不同，缓存
    // 自然不命中（一个数字的定位成本可以忽略）。
    let mut cache: FurnitureCache = HashMap::new();
    // 页眉基线在版心顶**之上**（负 y），页脚基线在版心底**之下**（> content_height）。
    let header_baseline = Length::from_milli(margin_offset.milli().saturating_neg());
    let footer_baseline = setup.content_height() + margin_offset;
    // 当前章名：按**页序**扫 `BlockKind::Heading1` 的块文本。页是重排后的派生量，
    // 章名同理（规格 §1 的第 3 行）；跨页片段各带完整块文本，所以扫片段即可。
    let mut chapter = String::new();
    for (index, page) in res.pages.iter_mut().enumerate() {
        // 先更新本章名（含该页：标题落在页中就属于该页），再给该页出页眉。
        for block in &page.blocks {
            if block.kind == BlockKind::Heading1 {
                chapter = strip_auto_number_prefix(&block.text).to_string();
            }
        }
        let is_toc_page = page.blocks.iter().any(|block| toc_ids.contains(&block.id));
        let fragment = u16::try_from(index).unwrap_or(u16::MAX);
        let odd_page = index.is_multiple_of(2); // 1-based 的奇数页 = 0-based 的偶数下标
        let mut furniture: Vec<PageItem> = Vec::with_capacity(2);
        // 页眉：奇数页 = 章名（没有一级标题的页不印）；偶数页 = 书名（无标题不印）。
        let header_text = if odd_page {
            if chapter.is_empty() {
                None
            } else {
                Some(chapter.as_str())
            }
        } else {
            opts.doc_title.filter(|title| !title.trim().is_empty())
        };
        if let Some(text) = header_text {
            if let Some(block) = place_furniture(
                &mut cache,
                FURNITURE_HEADER_ID,
                fragment,
                text,
                header_baseline,
                FurnitureAlign::Center,
                -1, // 极端多行时额外行向上排（远离版心）
                font,
                setup,
                metrics,
            ) {
                furniture.push(PageItem::Furniture(block));
            }
        }
        // 页脚：目录页不印页码（规格 §1）。
        if !is_toc_page {
            let number = (index + 1).to_string();
            let align = if odd_page {
                FurnitureAlign::Right
            } else {
                FurnitureAlign::Left
            };
            if let Some(block) = place_furniture(
                &mut cache,
                FURNITURE_FOOTER_ID,
                fragment,
                &number,
                footer_baseline,
                align,
                1, // 极端多行时额外行向下排（远离版心）
                font,
                setup,
                metrics,
            ) {
                furniture.push(PageItem::Furniture(block));
            }
        }
        page.items.extend(furniture);
    }
}

/// 页眉页脚的水平对齐（相对版心）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum FurnitureAlign {
    /// 左对齐版心左缘（偶数页页脚）
    Left,
    /// 水平居中（页眉）
    Center,
    /// 右对齐版心右缘（奇数页页脚）
    Right,
}

/// 页眉/页脚基线相对版心边缘的偏移 = `round(页边距 × 0.6)`（D-20 第 16 条）。
///
/// 定点整数运算：`margin.milli() × 6 / 10`，半格四舍五入（远离 0）。越界夹到
/// `i32` 范围（`PageSetup::validate` 正常输入远小于此；夹取是防溢出，不是业务规则）。
fn furniture_margin_offset(margin: Length) -> Length {
    let m = i64::from(margin.milli());
    let scaled = if m >= 0 {
        (m * 6 + 5) / 10
    } else {
        (m * 6 - 5) / 10
    };
    let clamped = scaled.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    Length::from_milli(clamped as i32)
}

/// 去掉标题开头的**自动编号前缀**：`数字[.数字]*` + 全角空格 U+3000。
///
/// 规格 `docs/dev/header-footer-spec.md` §1：T-072 起标题块文本 = `编号 + 全角空格 + 标题`
/// （`1　第一章`），页眉只要章名本身（`第一章`）。规则逐条：
///
/// - 只认 ASCII 数字与 `.`：必须**完整匹配**"数字段 + 零或多个 `.数字` 段 + U+3000"
///   才剥；不匹配就原样返回——用户标题本身以数字开头（如 `2026 年展望`，其块文本是
///   `1　2026 年展望`）时剥掉的是自动编号，用户的数字保留；
/// - 不做正则/浮点：纯字节扫描（`end` 只跨过 ASCII，落点必是 UTF-8 字符边界）。
fn strip_auto_number_prefix(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut end = 0usize;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end == 0 {
        return text;
    }
    loop {
        if bytes.get(end) != Some(&b'.') {
            break;
        }
        let mut digits = end + 1;
        while digits < bytes.len() && bytes[digits].is_ascii_digit() {
            digits += 1;
        }
        if digits == end + 1 {
            // 点后没有数字：不是编号段（如 `1.5 倍` 这种用户标题），停止扫描。
            break;
        }
        end = digits;
    }
    let fullwidth_space = '\u{3000}';
    match text.get(end..) {
        Some(rest) if rest.starts_with(fullwidth_space) => {
            text.get(end + fullwidth_space.len_utf8()..).unwrap_or(rest)
        }
        _ => text,
    }
}

/// 页眉页脚行盒模板的缓存：键 = (文本, 对齐)。
///
/// 值 `None` = 该文本没有可排字形（空白/全缺字），缓存下来避免逐页重复尝试。
type FurnitureCache = HashMap<(String, FurnitureAlign), Option<Block>>;

/// 页眉页脚 9pt 的行度量（字号 → hhea 度量 → 行距；整个布局只算一次）。
fn furniture_metrics(font: &FontRef<'_>, setup: &PageSetup) -> build::KindMetrics {
    let size = Length::from_milli(FURNITURE_SIZE_MILLI);
    let (ascent, descent) = crate::outline::vertical_metrics(font, size);
    let pitch = line_pitch_at(size, setup.line_height_permille, ascent, descent);
    build::KindMetrics {
        size,
        ascent,
        descent,
        pitch,
    }
}

/// 取（或建）一个页眉/页脚行盒模板，按页放到位（TD-16）。
///
/// 模板只与 (文本, 对齐) 有关：行内字形 x 已按 `align` 对齐到版心，基线为 0 +
/// 多行方向偏移。逐页只需要 clone + 纵向平移（`baseline`）/ 改 `fragment`/`top`。
///
/// 返回 `None` = 该文字没有可排字形（空白/全缺字）→ 不印（不产空块，与 PRD §7.1 同则）。
/// `extra_line_dir` 只在"文字比版心还宽"的极端输入下生效（多行）：页眉 `-1` 向上排、
/// 页脚 `1` 向下排，都朝版心**外侧**，不侵入正文。
#[allow(clippy::too_many_arguments)] // 一行家具块的全部输入（缓存/id/片段/文本/位置/对齐/多行方向/字体/版式/度量）
fn place_furniture(
    cache: &mut FurnitureCache,
    id: BlockId,
    fragment: u16,
    text: &str,
    baseline: Length,
    align: FurnitureAlign,
    extra_line_dir: i32,
    font: &FontRef<'_>,
    setup: &PageSetup,
    metrics: build::KindMetrics,
) -> Option<Block> {
    let template = cache
        .entry((text.to_string(), align))
        .or_insert_with(|| furniture_template(text, font, setup, align, extra_line_dir, metrics))
        .clone()?;
    let mut block = template;
    block.id = id;
    block.fragment = fragment;
    let line_pitch = metrics.pitch.milli();
    for (index, line) in block.lines.iter_mut().enumerate() {
        let step = line_pitch
            .saturating_mul(i32::try_from(index).unwrap_or(i32::MAX))
            .saturating_mul(extra_line_dir);
        line.baseline = Length::from_milli(baseline.milli().saturating_add(step));
    }
    block.top = baseline - metrics.ascent;
    Some(block)
}

/// 建一个页眉/页脚行盒模板（对齐已落到字形 x 上，基线从 0 起）。
///
/// 复用正文 pass 1 的 [`build::build_one_block`]（tokenize → 断行 → 行内定位），所以
/// 页眉页脚与正文用**同一套字形/步进口径**（四端同源；H3 的坐标同理走 `page_point`）。
/// 9 pt、行距沿用 `PageSetup::line_height_permille`。
fn furniture_template(
    text: &str,
    font: &FontRef<'_>,
    setup: &PageSetup,
    align: FurnitureAlign,
    extra_line_dir: i32,
    metrics: build::KindMetrics,
) -> Option<Block> {
    // 整形器传 `None`：页眉页脚是**单行短文本**且不进正文文本层，cmap 路径的字形
    // 与正文同源（同一 `outline::glyph_for`/`advance` 口径），不值得为它构造一次整形器。
    let built = build::build_one_block(
        FURNITURE_HEADER_ID,
        BlockKind::Paragraph,
        text,
        font,
        setup,
        metrics,
        None,
        None,
    )?;
    let content_width = setup.content_width();
    let mut lines = built.lines;
    let line_pitch = metrics.pitch.milli();
    for (index, line) in lines.iter_mut().enumerate() {
        let step = line_pitch
            .saturating_mul(i32::try_from(index).unwrap_or(i32::MAX))
            .saturating_mul(extra_line_dir);
        line.baseline = Length::from_milli(step);
        let dx = match align {
            FurnitureAlign::Left => 0,
            FurnitureAlign::Center => content_width.milli().saturating_sub(line.width.milli()) / 2,
            FurnitureAlign::Right => content_width.milli().saturating_sub(line.width.milli()),
        };
        if dx != 0 {
            for glyph in &mut line.glyphs {
                glyph.x += Length::from_milli(dx);
            }
        }
    }
    Some(Block {
        id: FURNITURE_HEADER_ID,
        fragment: 0,
        kind: BlockKind::Paragraph,
        text: text.to_string(),
        lines,
        top: Length::ZERO,
        ascent: metrics.ascent,
        descent: metrics.descent,
        pitch: metrics.pitch,
    })
}

/// [`layout`] 的可失败实现：非法 `PageSetup` 退回空结果（与旧路径同处置）。
///
/// `pub(crate)` 给门面 [`crate::facade::LayoutEngine::layout_tree`] 用（T-019）：
/// 含 `TOC`/`PageNumber` 的文档必须走与 [`layout`] 同一条流路径（生成块 + 两 pass
/// 不动点），否则门面会静默丢掉目录/页码。
pub(crate) fn layout_tree_flows_at(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> crate::error::Result<LayoutResult> {
    if let Err(e) = setup.validate() {
        debug_assert!(false, "PageSetup 非法：{e}");
        return Ok(empty_result(setup));
    }
    // T-072：门面与 [`layout`] 必须逐字段相等（`tests/toc.rs` 钉着），编号同样默认启用。
    let num = numbering(tree);
    let ((flows, styles, notes), _report, _diagnostics) =
        flows_styled_with_numbering(tree, setup, font, Some(&num), None);
    layout_flows(&flows, &styles, &notes, font, setup)
}

/// 直接对"段落序列"布局（typeset 命令走这条）。
///
/// 保持 infallible 签名：失败时退回**空结果**（与 [`PageSetup::validate`] 失败路径同一处置）。
/// 需要拿到错误码的调用方走门面 [`crate::facade::LayoutEngine::layout_flow`]（TD-23）。
///
/// 这条入口**没有 props 通道**（公开 API 只认 `(BlockKind, String)`）：每个块按类型取
/// `PageSetup` 的字号，段距 0 —— 与 v3 行为逐字节相同。
///
/// **编号默认启用（T-072 / D-21）**：`BlockKind::Heading1/2/3` 的块文本 = 标题编号
/// （`1` / `1.2` / `1.2.3`）+ 全角空格 U+3000 + 原文本（编号规则与树入口
/// [`numbering`] 的标题分支同源）。`layout_flow`（门面）/ CLI `typeset` / 演示版
/// [`layout_slides`] 都经过本入口，所以**样张 PDF/SVG/HTML 的字节会变**（每个标题
/// 多若干编号字形）——这是 T-072 的有意基线变更。纯文本入口没有 `Figure`/`Table`/
/// `CrossRef` 语义，图/表编号与引用解析只在语义树入口 [`layout`] 生效。
pub fn layout_blocks(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> LayoutResult {
    match layout_blocks_at(blocks, font, setup, 0) {
        Ok(res) => res,
        Err(_) => empty_result(setup),
    }
}

/// 布局失败时的空结果（不产页面、不产字形；**不**伪造内容）。
fn empty_result(setup: &PageSetup) -> LayoutResult {
    LayoutResult {
        setup: *setup,
        pages: Vec::new(),
        glyph_count: 0,
    }
}

/// 行距（pitch）：`max(line_height_permille × size, ascent + descent)`（STD-T16）。
///
/// 只按行距千分比算会让墨迹互相咬合：思源宋体在 24pt/1.4 倍行距下行距 33.6pt，
/// 而 `hhea` 墨迹高 34.488pt（1151+286 millem）。取较大者，行永远不会比字矮。
pub fn line_pitch(setup: &PageSetup, size: Length, ascent: Length, descent: Length) -> Length {
    line_pitch_at(size, setup.line_height_permille, ascent, descent)
}

/// [`line_pitch`] 的显式千分比版本（v4：块级 `props.line_height` 从这条进来）。
///
/// 与公开的 `line_pitch` 是**同一个公式**，公开那条只是用 `setup.line_height_permille` 调它——
/// 所以 props 全默认时两条路径逐位相同（`tests/props_channel.rs` 钉着）。
pub(crate) fn line_pitch_at(
    size: Length,
    permille: i32,
    ascent: Length,
    descent: Length,
) -> Length {
    let named = Length::from_em_per_mille(size, permille);
    let ink = ascent + descent;
    if named > ink {
        named
    } else {
        ink
    }
}

/// 首基线：`top + ascent + (pitch − ascent − descent)/2`（行距在基线上下各半份，STD-T17）。
///
/// 基线不再贴在行框底部，行距的一半留在字形上方——否则大字号标题会顶到页边。
pub fn first_baseline(top: Length, pitch: Length, ascent: Length, descent: Length) -> Length {
    let lead = pitch - ascent - descent;
    let lead = if lead.milli() > 0 { lead } else { Length::ZERO };
    top + ascent + Length::from_milli(lead.milli() / 2)
}

/// 带 id 偏移的排版（供 `layout_slides` 逐块调用时保持全局 id 连续）。
///
/// 两 pass 的串联点（开发文档 §23）——**除此之外本函数不再做任何排版决策**：
/// 1. [`build::build_blocks`]：文本 → 盒子（断行 + 行内定位，唯一碰字体）；
/// 2. [`stack::stack_blocks`]：盒子 → 页（分页 + 孤寡行 + 基线网格，不碰字体）。
///
/// 无 props 通道：样式按 [`BlockKind`] 从 `PageSetup` 取（v3 行为）。
pub(crate) fn layout_blocks_at(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
    id_offset: u32,
) -> crate::error::Result<LayoutResult> {
    let numbered = number_heading_blocks(blocks);
    let styles: Vec<BlockStyle> = numbered
        .iter()
        .map(|(kind, _)| style_from_kind(*kind, setup))
        .collect();
    layout_blocks_styled_at(&numbered, &styles, font, setup, id_offset)
}

/// `layout_blocks` 入口的**标题编号投影**（T-072 / D-21：编号默认启用）。
///
/// 纯文本入口没有语义树，但 `BlockKind` 已经携带了标题层级，所以标题编号可以
/// **原地按规格算**：`1` / `1.2` / `1.2.3` + 全角空格 U+3000 + 原标题，规则与
/// 树入口的 [`numbering`] 标题分支**同一条**（层级计数、更深层归零、章前层级按 0 起）。
///
/// **图/表编号与 `CrossRef` 不在这里**：纯文本块没有 `Figure`/`Table`/`CrossRef`
/// 语义（只有 `BlockKind`），它们由语义树入口（[`layout`]）负责。这是 T-072 明确
/// 记录的入口能力差异（`docs/adr/0024-layoutresult-block-text.md` 的"影响面"一节）。
///
/// **调用方不要叠加**：本函数产出的是最终块文本；若把 [`numbered_paragraphs`] 的结果
/// 再喂给本入口，标题会被编号两次（文档与报告里登记的已知边界）。
fn number_heading_blocks(blocks: &[(BlockKind, String)]) -> Vec<(BlockKind, String)> {
    let mut counts = [0u32; 3];
    blocks
        .iter()
        .map(|(kind, text)| {
            let Some(level) = kind.heading_level() else {
                return (*kind, text.clone());
            };
            let slot = usize::from(level - 1);
            if let Some(counter) = counts.get_mut(slot) {
                *counter = counter.saturating_add(1);
            }
            for deeper in counts.iter_mut().skip(slot.saturating_add(1)) {
                *deeper = 0;
            }
            let end = slot.saturating_add(1).min(counts.len());
            let label = heading_number(&counts[..end]);
            (*kind, format!("{label}\u{3000}{text}"))
        })
        .collect()
}

/// [`layout_blocks_at`] 的带样式版本（props 通道的落点）。
///
/// `styles` 与 `blocks` **必须等长且同序**：长度不一致时按"缺的块用类型默认样式"补齐，
/// 多出来的忽略（防御性，不是正常路径——两个调用点都由同一个序列生成）。
pub(crate) fn layout_blocks_styled_at(
    blocks: &[(BlockKind, String)],
    styles: &[BlockStyle],
    font: &FontRef<'_>,
    setup: &PageSetup,
    id_offset: u32,
) -> crate::error::Result<LayoutResult> {
    if let Err(e) = setup.validate() {
        // 参数非法：返回空结果（调用方应先用 validate() 拦截）
        debug_assert!(false, "PageSetup 非法：{e}");
        return Ok(empty_result(setup));
    }

    let built = build::build_blocks(blocks, styles, font, setup, id_offset);
    // 两 pass 的串联点：pass 1 产出**和类型**盒子（今天全是 `BuiltItem::Lines`），
    // pass 2 的新入口 `stack_items` 消费它。旧签名 `stack_blocks` 保留为薄包装
    // （`layout_blocks_at` 的测试与调用方不受影响）。
    let (pages, glyph_count) = stack::stack_items(
        built.items,
        built.block_refs,
        setup,
        built.grid,
        &built.notes,
    )?;

    Ok(LayoutResult {
        setup: *setup,
        pages,
        glyph_count,
    })
}

/// 某页是不是**章起始页**（D-12 的唯一判据实现）。
///
/// 定义（`docs/verify/page.verify.md` 页眉条目的口径）：该页的**第一个块**是
/// `BlockKind::Heading1`（= `Heading(props.heading_level = 1)`）的**首片段**
/// （`fragment == 0`）。三条推论，逐条都有测试（`tests/props_channel.rs`）：
///
/// - 章首页 1 页 → 该页为真；
/// - 同一章的第 2 页 → 首个块不是 Heading1 → 假（防"整章都不印页眉"）；
/// - 章中某页恰好以 `Heading2` 开头 → 假（只有一级标题开新章）。
///
/// **页眉本身还没实现**（`grep -rn header crates/matia-core/src/render` 只命中 zlib/CFF 的
/// 头字段；`layout/` 里没有页眉逻辑）。D-12 的裁决是"章起始页不印页眉"，
/// 今天它只落成两处：本条判据 + 规格条目。实现页眉时**必须**调用本函数跳过章首页，
/// 不许在渲染器里另写一遍"这一页开头是不是标题"。
///
/// `page_index` 越界 → `false`（不是"越界为真"：假值更安全，页眉会照印）。
pub fn is_chapter_start_page(res: &LayoutResult, page_index: usize) -> bool {
    let Some(page) = res.pages.get(page_index) else {
        return false;
    };
    let Some(first) = page.blocks.first() else {
        return false; // 空页不是章首页（空白页也不印页眉，那是另一条规则）
    };
    first.kind == BlockKind::Heading1 && first.fragment == 0
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_page_point_follows_contract() {
        // 契约：页面坐标 = 边距 + 排版坐标（左上原点、y 向下）
        let res = LayoutResult {
            setup: PageSetup::a4_default(),
            pages: vec![],
            glyph_count: 0,
        };
        let m = res.setup.margin;
        let (x, y) = page_point(&res, Length::ZERO, Length::ZERO);
        assert!((x - m.to_pt_f64()).abs() < 1e-6);
        assert!((y - m.to_pt_f64()).abs() < 1e-6);
        let (x2, y2) = page_point(&res, Length::from_pt(10), Length::from_pt(20));
        assert!((x2 - (m.to_pt_f64() + 10.0)).abs() < 1e-6);
        assert!((y2 - (m.to_pt_f64() + 20.0)).abs() < 1e-6);
    }

    #[test]
    fn test_slide_preset_sizes() {
        // docs/dev/dual-layout.md 表里的五个预设
        let p16x9 = PageSetup::slide_16x9();
        assert!(
            (p16x9.width.to_pt_f64() - 960.0).abs() < 1.0,
            "16:9 宽应≈960pt"
        );
        assert!(
            (p16x9.height.to_pt_f64() - 540.0).abs() < 1.0,
            "16:9 高应≈540pt"
        );
    }

    fn font_bytes() -> Vec<u8> {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        std::fs::read(p).unwrap_or_default()
    }

    #[test]
    fn test_slide_one_block_per_page() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return; // 字体未就绪时跳过（bootstrap.sh 会拉）
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let blocks = paragraphs_from_text("# 标题\n\n第一段内容。\n\n第二段内容。");
        let deck = layout_slides(&blocks, &font, &PageSetup::slide_16x9());
        assert_eq!(deck.pages.len(), blocks.len(), "演示版应一块一屏");
        for p in &deck.pages {
            assert_eq!(p.blocks.len(), 1, "每页恰好一个块");
        }
    }

    #[test]
    fn test_dual_layout_block_sequence_identical() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let blocks = paragraphs_from_text("# 标题\n\n第一段内容。\n\n第二段内容。");
        let deck = layout_slides(&blocks, &font, &PageSetup::slide_16x9());
        let handout = layout_blocks(&blocks, &font, &PageSetup::a4_default());
        // 强断言：块的 id 与字形 ID 序列必须完全一致（不能只比 kind）
        let seq = |r: &LayoutResult| -> Vec<(u32, Vec<u32>)> {
            r.pages
                .iter()
                .flat_map(|p| p.blocks.iter())
                .map(|b| {
                    (
                        b.id.0,
                        b.lines
                            .iter()
                            .flat_map(|l| l.glyphs.iter().map(|g| g.gid.to_u32()))
                            .collect(),
                    )
                })
                .collect()
        };
        assert_eq!(
            seq(&deck),
            seq(&handout),
            "两版块 id 与字形序列必须完全一致"
        );
    }

    /// 排一段固定文本，返回结果（字体缺失时返回 None，CI 无字体时跳过）。
    fn laid_out(text: &str, setup: &PageSetup) -> Option<LayoutResult> {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return None;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        Some(layout_blocks(
            &[(BlockKind::Paragraph, text.to_string())],
            &font,
            setup,
        ))
    }

    #[test]
    fn test_layout_justify_fills_measure() {
        // T1 回归：非末行必须**精确**撑满版心（任何偏差都是"中文右边缘参差"的病根）。
        // 断言是 `==`，不是阈值：逐胶取整会每个胶丢 ≤1 毫点，
        // 40 个胶就能让末字右边缘差 40 毫点（=0.04pt），肉眼可见的参差。
        let setup = PageSetup::a4_default();
        let text = "中文排版的两端对齐必须把整行撑满版心宽度，否则右边缘会参差不齐。\
                    中西文 mixed Latin 混排也要参与对齐。";
        let Some(res) = laid_out(text, &setup) else {
            return;
        };
        let width = setup.content_width();
        let mut checked = 0usize;
        let mut lines = 0usize;
        for page in &res.pages {
            for b in &page.blocks {
                let last_line = b.lines.len().saturating_sub(1);
                for (i, line) in b.lines.iter().enumerate() {
                    lines += 1;
                    if i == last_line {
                        // 末行 parfillskip：不拉伸，右边缘必须**短于**版心（自然宽）
                        let g = line.glyphs.last().expect("行非空");
                        assert_eq!(
                            g.x + g.advance,
                            line.width,
                            "末行宽度应等于自然宽（不伸缩）"
                        );
                        continue;
                    }
                    let g = line.glyphs.last().expect("行非空");
                    assert_eq!(
                        (g.x + g.advance).milli(),
                        width.milli(),
                        "第 {i} 行末字右边缘 {} ≠ 版心宽 {}（两端对齐没把行撑满）",
                        (g.x + g.advance).milli(),
                        width.milli()
                    );
                    assert_eq!(line.width, g.x + g.advance, "行宽必须与末字右边缘同源");
                    checked += 1;
                }
            }
        }
        // 反空转：固定文本必须排出 2 行（1 个满行 + 1 个末行），否则上面的循环没跑
        assert_eq!(lines, 2, "固定文本应排 2 行");
        assert_eq!(checked, 1, "非末行必须恰好 1 行");
        // 首行字数：版心 453.544pt / 10.5pt ≈ 43.2 字，标点与中西文间距占位后为 41 字
        let first = &res.pages[0].blocks[0].lines[0];
        assert_eq!(first.glyphs.len(), 41, "首行字数（固定文本的实测值）");
    }

    #[test]
    fn test_layout_line_height_not_less_than_ink() {
        // T2 回归：行距 = max(名义行距, ascent+descent)。两种情形都要钉住。
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");

        // 情形 1：A4 正文 10.5pt/1.5 → 名义行距 15.75pt > 墨迹 15.089pt → 取名义
        let a4 = PageSetup::a4_default();
        let (a, d) = crate::outline::vertical_metrics(&font, a4.body_size);
        // 思源宋体 hhea：ascender 1151 / descender -286（upem 1000），10.5pt 下即 12086/3003
        assert_eq!((a.milli(), d.milli()), (12_086, 3_003), "hhea 度量量化值");
        let pitch = line_pitch(&a4, a4.body_size, a, d);
        assert_eq!(
            pitch,
            Length::from_milli(15_750),
            "10.5pt/1.5 行距 = 15.75pt"
        );
        assert_eq!(
            pitch,
            a4.line_height(a4.body_size),
            "墨迹更矮时必须用名义行距，不能被压缩"
        );

        // 情形 2：演示版正文 24pt/1.4 → 名义 33.6pt < 墨迹 34.488pt → 取墨迹
        let deck = PageSetup::slide_16x9();
        let (sa, sd) = crate::outline::vertical_metrics(&font, deck.body_size);
        assert_eq!((sa.milli(), sd.milli()), (27_624, 6_864), "24pt 度量");
        let spitch = line_pitch(&deck, deck.body_size, sa, sd);
        assert_eq!(spitch, Length::from_milli(34_488), "行距必须用墨迹高兜底");
        assert_eq!(spitch, sa + sd, "兜底值就是 ascent+descent");
    }

    #[test]
    fn test_layout_first_baseline_includes_leading() {
        // T2 回归：首基线 = 块顶 + ascent + (行距−墨迹高)/2，不是"贴行框底"
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let setup = PageSetup::a4_default();
        let (a, d) = crate::outline::vertical_metrics(&font, setup.body_size);
        let pitch = line_pitch(&setup, setup.body_size, a, d);
        let b0 = first_baseline(Length::ZERO, pitch, a, d);
        // 12086 + (15750−12086−3003)/2 = 12086 + 330 = 12416
        assert_eq!(b0, Length::from_milli(12_416), "首基线含行距上半份");
        assert_eq!(
            b0,
            a + Length::from_milli((pitch - a - d).milli() / 2),
            "公式：基线 = ascent + 行距上半份"
        );
        assert_ne!(
            b0,
            setup.line_height(setup.body_size),
            "旧实现把首基线放在行框底部（= 行距），那样大字号会顶到页边"
        );
        // 行距正好等于墨迹高 → 上半份为 0，基线 = ascent
        assert_eq!(first_baseline(Length::ZERO, a + d, a, d), a);
        // 块顶整体下移 → 首基线同量下移（线性）
        assert_eq!(
            first_baseline(Length::from_pt(100), pitch, a, d),
            Length::from_pt(100) + b0
        );
    }

    #[test]
    fn test_layout_baselines_on_grid() {
        // T3 回归：页内所有基线落在 origin + k·pitch 上；标题占整数个网格行
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let setup = PageSetup::a4_default();
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/sample/lesson.txt"
        ))
        .unwrap_or_default();
        if text.is_empty() {
            return;
        }
        let blocks = paragraphs_from_text(&text);
        let res = layout_blocks(&blocks, &font, &setup);

        let mut lines = 0usize;
        for page in &res.pages {
            let g = page.grid;
            // gcd(正文行距 15750, 标题行距 27000) = 2250；原点 = 正文首基线 12416
            assert_eq!(
                g.pitch,
                Length::from_milli(2_250),
                "网格步长 = 两行距的 gcd"
            );
            assert_eq!(g.origin, Length::from_milli(12_416), "网格原点 = 首基线");
            for b in &page.blocks {
                for l in &b.lines {
                    assert_eq!(
                        (l.baseline - g.origin).milli() % g.pitch.milli(),
                        0,
                        "块 {} 的基线 {} 不在网格 (origin={}, pitch={}) 上",
                        b.id.0,
                        l.baseline.milli(),
                        g.origin.milli(),
                        g.pitch.milli()
                    );
                    lines += 1;
                }
            }
        }
        assert_eq!(lines, 10, "样张应排出 10 行");
        // 标题占整数个网格行：标题基线 → 下一块首基线的距离是网格步长的整数倍
        let page0 = &res.pages[0];
        let head_base = page0.blocks[0].lines[0].baseline;
        let body_base = page0.blocks[1].lines[0].baseline;
        assert_eq!(
            (body_base - head_base).milli() % page0.grid.pitch.milli(),
            0,
            "标题所占竖向空间必须是整数个网格行"
        );
        // 具体值：标题首基线 = 12416 + 4×2250 = 21416（标题比正文下沉 4 个网格行）
        assert_eq!(head_base, Length::from_milli(21_416), "标题首基线");
    }

    #[test]
    fn test_layout_kinsoku_no_leading_punct() {
        // T4 回归：禁则在 tokenize 层落地后，行首不出现行首禁则字符、
        // 行尾不出现行尾禁则字符（末行豁免：段尾字符无法回避）。
        let setup = PageSetup::a4_default();
        let text =
            "这是第一句话的结尾，接下来是第二句话的内容。还有（括号）与引号「测试」的情形，都要检查。"
                .repeat(3);
        let Some(res) = laid_out(&text, &setup) else {
            return;
        };
        let mut starts: Vec<char> = Vec::new();
        let mut lines = 0usize;
        for page in &res.pages {
            for b in &page.blocks {
                let last_line = b.lines.len().saturating_sub(1);
                for (i, l) in b.lines.iter().enumerate() {
                    let first = l.glyphs.first().map(|g| g.ch).unwrap_or('?');
                    assert!(
                        !crate::line::is_head_forbidden(first),
                        "第 {lines} 行以行首禁则字符 {first:?} 开头"
                    );
                    if i != last_line {
                        let last = l.glyphs.last().map(|g| g.ch).unwrap_or('?');
                        assert!(
                            !crate::line::is_tail_forbidden(last),
                            "第 {lines} 行以行尾禁则字符 {last:?} 结尾"
                        );
                    }
                    starts.push(first);
                    lines += 1;
                }
            }
        }
        // 具体值：这段文本在 A4 上排 4 行，行首依次是 这/要/情/试
        // （若禁则失效，"，" 或 "。" 会跑到行首，序列立刻不同）
        assert_eq!(lines, 4, "固定文本应排 4 行");
        assert_eq!(starts, vec!['这', '要', '情', '试'], "各行首个字形");
    }
}
