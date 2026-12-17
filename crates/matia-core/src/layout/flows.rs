// SPDX-License-Identifier: Apache-2.0
//! 建流：语义树 → `build::Flow` 序列（pass 1 输入）+ TOC/页码两 pass 不动点。
//!
//! R-53 第三步从 `layout/mod.rs` **纯移动**（零行为变化）：`flows_styled_once`
//! 主循环及其直接 helpers（脚注输入 / 题注关联 / 图与表流 / TOC 与图目录生成块）、
//! 两 pass 不动点驱动、建流门面。所有既有 `pub`/`pub(crate)` 入口仍在 mod.rs
//! 用 `pub use` / `pub(crate) use` 保持原路径（`crate::layout::...`）不变。

use std::collections::{BTreeMap, HashMap};

use skrifa::FontRef;

use crate::doc::resources::{DecodedImage, VectorMap};
use crate::doc::Tree;
use crate::geom::Length;
use crate::page::float_area_ok;

use super::build;
use super::stack;
use super::table;
use super::toc::{GeneratedBlocks, GeneratedLabels};
use super::{
    caption_block_text, caption_owner, caption_style, empty_result, figure_image_size,
    figure_list_caption_indices, figure_list_entry_count, figure_list_titles, is_caption_kind,
    is_layout_candidate, layout_flows, node_block, node_block_numbered, numbering,
    own_or_aggregated_text, paragraphs_indexed, style_for, style_from_kind, unsupported_node_kinds,
    BlockId, BlockKind, BlockStyle, FigureImage, LayoutDiagnostic, LayoutResult, Numbering, Page,
    PageSetup, TableBox, TocReport, FLOAT_AREA_PER_MILLE, TOC_MAX_ROUNDS,
};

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
    vectors: Option<&VectorMap>,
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
            vectors,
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
            flows_styled_once(tree, setup, font, &labels, numbering, resources, vectors);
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
                vectors,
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
    vectors: Option<&VectorMap>,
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
                let Some(num) = numbering else {
                    continue;
                };
                if resources.is_none() && vectors.is_none() {
                    continue;
                }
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
                let raster = resources.and_then(|map| map.get(resource));
                let vector = vectors.and_then(|map| map.get(resource));
                let (content, width, height) = if let Some(vector) = vector {
                    let width = vector.width.min(setup.content_width());
                    let height = Length::from_milli(
                        (i64::from(vector.height.milli()) * i64::from(width.milli())
                            / i64::from(vector.width.milli()))
                        .max(1) as i32,
                    );
                    (super::FigureContent::Vector(vector.clone()), width, height)
                } else if let Some(img) = raster {
                    let (width, height) = figure_image_size(img, setup);
                    (
                        super::FigureContent::Raster {
                            px_w: img.width_px,
                            px_h: img.height_px,
                            pixels: img.rgba.clone().into(),
                        },
                        width,
                        height,
                    )
                } else {
                    info.diagnostics
                        .push(LayoutDiagnostic::FigureMissingResource {
                            node: i,
                            resource: resource.to_string(),
                        });
                    continue;
                };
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
                        content,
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
    flows_styled_with_vectors(tree, setup, font, resources, None)
}

pub(crate) fn flows_styled_with_vectors(
    tree: &Tree,
    setup: &PageSetup,
    font: &FontRef<'_>,
    resources: Option<&BTreeMap<String, DecodedImage>>,
    vectors: Option<&VectorMap>,
) -> (
    Vec<build::Flow>,
    Vec<BlockStyle>,
    Vec<String>,
    Vec<LayoutDiagnostic>,
) {
    let num = numbering(tree);
    let ((flows, styles, notes), _report, diagnostics) =
        flows_styled_with_numbering(tree, setup, font, Some(&num), resources, vectors);
    (flows, styles, notes, diagnostics)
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
        flows_styled_with_numbering(tree, setup, font, Some(&num), None, None);
    match layout_flows(&flows, &styles, &notes, font, setup) {
        Ok(res) => (res, report),
        Err(_) => (empty_result(setup), report),
    }
}
