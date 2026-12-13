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

mod blocks;
mod coords;
mod flow;
mod furniture;
mod items;
mod paragraphs;
mod slides;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::doc::resources::DecodedImage;
use crate::doc::Tree;
use crate::geom::Length;
use crate::page::float_area_ok;
use crate::shape::features::ShapeFeatures;
use crate::shape::script::Script;
use skrifa::FontRef;

pub(crate) use blocks::{style_for, style_from_kind, BlockStyle};
pub use blocks::{
    Block, BlockId, BlockKind, GlyphBox, Line, FOOTNOTE_AREA_ID, FURNITURE_FOOTER_ID,
    FURNITURE_HEADER_ID, FURNITURE_SIZE_MILLI,
};
pub use coords::page_point;
pub use items::{LayoutResult, Page, PageImage, PageItem, TableSlice};
pub use slides::layout_slides;

pub(crate) use flow::{
    BuiltItem, FigureBox, FigureImage, FixedBox, FixedPayload, FloatBox, Footprint, PageCursor,
    PageMark, RetreatBudget, TableBox, TableCellBox, TableRowBox,
};
pub(crate) use furniture::attach_furniture_with_toc_ids;
pub use furniture::FurnitureOpts;
pub(crate) use paragraphs::{node_block, paragraphs, paragraphs_indexed, paragraphs_styled};
pub use paragraphs::{
    numbered_paragraphs, numbering, paragraphs_from_text, unsupported_node_kinds, LayoutDiagnostic,
    Numbering,
};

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
