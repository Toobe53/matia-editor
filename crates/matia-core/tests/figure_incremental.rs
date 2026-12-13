// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **R-43② 含图文档落页增量验收**：图组（图 rect + 题注行）作为**原子单位**参与
//! pass 2 的增量落页；增量结果 == `layout_with_options` 全量**逐字段**（逐页
//! blocks/items/glyph_count、`PageItem::Image` 逐项）。
//!
//! # 三条判据
//!
//! 1. [`test_figure_document_incremental_matches_full`]：改正文（图前/图后/图同页）、
//!    跨页移动（正文变长把图推到下一页）、回缩（正文变短让图回到上一页）——每一步
//!    增量结果与全量入口逐字段相等；图不丢、图与题注始终同页（原子组）。
//! 2. [`test_figure_incremental_rebuilds_only_dirty_pages`]：改第一页一个字 →
//!    `rebuilt_blocks == 1`、`rebuilt_pages < 总页数`（**页级增量**），含图页
//!    （`Page` 的 blocks + items 含 `PageItem::Image`）与改前**逐字段相同**（复用，
//!    没有重新落页）。负控制：把 `materialize_incremental` 的 Figure 分支改回
//!    "一律回退全量"，`AssertionError` 里 `rebuilt_pages` 会等于总页数。
//! 3. [`test_figure_caption_edit_matches_full`]：改题注文本（题注是图组的一部分）→
//!    第 1 个脏块的图盒只换题注行盒、图原样保留；结果 == 全量、图仍在题注上方同页；
//!    题注被清空（块消失）时按 §5.3 升级全量，结果仍 == 全量（不静默丢图）。
//!
//! # 为什么"增量 == 全量"是内容等式而不是近似
//!
//! 判据全部落在 `assert_eq!(cache.result(), &layout_with_options(...).0)`：`LayoutResult`
//! 派生了 `PartialEq`，所以逐页 `blocks`（行/字形/基线/簇区间/块文本）、逐页
//! `items`（`PageItem::Image` 的像素 `Arc<[u8]>` 按内容比较、`RuleSegment`/`Furniture`
//! 逐字段）与 `glyph_count` 一次性全比。不是"页数相同"或"图还在"这种弱判据。
//!
//! 字体缺失（LFS 未拉取）时按仓内既有约定跳过依赖字体的用例，不伪造排版结果。

use std::collections::BTreeMap;
use std::time::Instant;

use matia_core::doc::resources::DecodedImage;
use matia_core::doc::{Node, NodeProps, Tree, SUPPORTED_FORMAT};
use matia_core::edit::doc_map::DocMap;
use matia_core::edit::layout_cache::{DirtySet, LayoutCache, ReflowStats};
use matia_core::layout::{
    self, BlockId, LayoutOptions, LayoutResult, PageImage, PageItem, PageSetup,
};
use skrifa::FontRef;

// ───────────────────────────────────────────────────────────── 基础设施

fn font_bytes() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    ))
    .unwrap_or_default()
}

/// 字体缺失时返回 `None`（与既有集成测试同约定：CI 有字体，本地缺字体则跳过）。
fn with_font<T>(f: impl FnOnce(&FontRef<'_>) -> T) -> Option<T> {
    let bytes = font_bytes();
    if bytes.is_empty() {
        return None;
    }
    let font = FontRef::new(&bytes).ok()?;
    Some(f(&font))
}

/// 一张 `width_px × height_px` 的单色 RGBA 图（像素内容不影响几何，只用于证明
/// `PageItem::Image` 的像素逐字节带进结果）。
fn solid_image(width_px: u32, height_px: u32, value: u8) -> DecodedImage {
    DecodedImage {
        width_px,
        height_px,
        rgba: vec![value; (width_px as usize) * (height_px as usize) * 4],
    }
}

fn node(id: &str, kind: &str, parent: Option<usize>, text: &str) -> Node {
    Node {
        id: id.to_string(),
        kind: kind.to_string(),
        parent,
        unknown: false,
        text: text.to_string(),
        props: NodeProps::default(),
    }
}

/// 文档构造器：`Document(0) > [正文…, Figure, FigureCaption, …]`。
struct Doc {
    nodes: Vec<Node>,
}

impl Doc {
    fn new() -> Self {
        Self {
            nodes: vec![node("doc-0001", "Document", None, "")],
        }
    }

    fn block(&mut self, id: &str, kind: &str, text: &str) -> usize {
        let index = self.nodes.len();
        self.nodes.push(node(id, kind, Some(0), text));
        index
    }

    /// `Figure` 节点：`text` = 资源名（T-017 的输入契约）。
    fn figure(&mut self, id: &str, resource: &str) -> usize {
        self.block(id, "Figure", resource)
    }

    fn caption(&mut self, id: &str, text: &str) -> usize {
        self.block(id, "FigureCaption", text)
    }

    fn paragraph(&mut self, id: &str, text: &str) -> usize {
        self.block(id, "Paragraph", text)
    }

    fn tree(&self) -> Tree {
        Tree {
            nodes: self.nodes.clone(),
            format_version: SUPPORTED_FORMAT,
        }
    }
}

/// 正文段文本：约 3 行（每段 ~130 字，A4 版心 ~43 字/行）——多页夹具的基本填料。
const PAR_CHARS: usize = 130;

fn body_text(tag: usize) -> String {
    let mut text = format!("第{tag:02}段：");
    while text.chars().count() < PAR_CHARS {
        text.push_str("排版引擎把文字放进页面。");
    }
    text
}

/// `before` 段正文 + `figures` 组（图 + 题注）+ `after` 段正文的**多页**含图文档。
///
/// 默认 A4 版心下 `document(20, 1, 22)` 排 4 页、图落在第 2 页（页下标 1）——
/// "含图页不是第一页"是"页级增量 + 含图页复用"有区分度的前提。
fn figure_document(before: usize, figures: usize, after: usize) -> Tree {
    let mut doc = Doc::new();
    for i in 0..before {
        doc.paragraph(&format!("par-a-{i:04}"), &body_text(i));
    }
    for i in 0..figures {
        doc.figure(&format!("fig-{i:04}"), &format!("figs/fig-{i}.png"));
        doc.caption(&format!("cap-{i:04}"), &format!("第 {i} 张图的说明文字"));
    }
    for i in 0..after {
        doc.paragraph(&format!("par-b-{i:04}"), &body_text(before + i));
    }
    doc.tree()
}

fn resources(count: usize) -> BTreeMap<String, DecodedImage> {
    let mut map = BTreeMap::new();
    for i in 0..count {
        map.insert(
            format!("figs/fig-{i}.png"),
            solid_image(96, 48, 90 + i as u8),
        );
    }
    map
}

fn full(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
    options: &LayoutOptions<'_>,
) -> LayoutResult {
    layout::layout_with_options(tree, font, setup, options)
        .expect("全量统一入口排版")
        .0
}

/// 一页里的图（`PageItem::Image`）。
fn page_images(page: &layout::Page) -> Vec<&PageImage> {
    page.items
        .iter()
        .filter_map(|item| match item {
            PageItem::Image(image) => Some(image),
            _ => None,
        })
        .collect()
}

/// 全部图：`(页下标, &PageImage)`。
fn images(res: &LayoutResult) -> Vec<(usize, &PageImage)> {
    res.pages
        .iter()
        .enumerate()
        .flat_map(|(index, page)| {
            page_images(page)
                .into_iter()
                .map(move |image| (index, image))
        })
        .collect()
}

/// 块文本含 `needle` 的块：`(页下标, &Block)`。
fn block_with_text<'a>(res: &'a LayoutResult, needle: &str) -> Option<(usize, &'a layout::Block)> {
    for (page_index, page) in res.pages.iter().enumerate() {
        for block in &page.blocks {
            if block.text.contains(needle) {
                return Some((page_index, block));
            }
        }
    }
    None
}

/// 节点级编辑 → 脏集（与 `crates/matia-desktop/src/editor.rs` 的接线同一套规则）。
fn dirty_for(tree: &Tree, node_index: usize) -> DirtySet {
    let map = DocMap::build(tree).expect("DocMap::build");
    DirtySet::from_changed_nodes(&map, &[node_index], false)
}

/// 把树里第 `node` 个节点的文本里的 `from` 全部换成 `to`（两个字符串等长时才用于
/// "同字形宽度"编辑：断行/分页不变，脏块之后的计划因此保持不变）。
fn replace_text(tree: &mut Tree, node: usize, from: &str, to: &str) {
    let text = &tree.nodes[node].text;
    assert_eq!(
        from.chars().count(),
        to.chars().count(),
        "replace_text 只用于等长替换（否则断行会变）"
    );
    assert!(text.contains(from), "夹具文本里必须有 {from}");
    tree.nodes[node].text = text.replace(from, to);
}

/// 一次增量重排 + **全量独立复算**的完整核对（内容等式 + 图不丢）。
///
/// 返回 `(stats, 全量结果)`，调用方可再按场景加判据。
fn relayout_and_compare(
    cache: &mut LayoutCache,
    tree: &Tree,
    dirty: &DirtySet,
    font: &FontRef<'_>,
    setup: &PageSetup,
    options: &LayoutOptions<'_>,
    label: &str,
) -> (ReflowStats, LayoutResult) {
    let stats = cache
        .relayout_in_place_with_options(tree, dirty, font, options)
        .unwrap_or_else(|error| panic!("{label}：增量重排失败：{error}"));
    let expected = full(tree, font, setup, options);
    assert_eq!(
        cache.result(),
        &expected,
        "{label}：增量结果必须与 layout_with_options 全量逐字段相等（逐页 blocks/items/glyph_count、PageItem::Image 逐项）"
    );
    (stats, expected)
}

// ───────────────────────────────────────────────────────────── 判据 1

/// 任意编辑（改正文 / 跨页移动 / 回缩 / 改题注）后，含图文档的增量结果
/// == `layout_with_options` 全量**逐字段**；图始终与题注同页（原子组不拆）。
#[test]
fn test_figure_document_incremental_matches_full() {
    let Some(()) = with_font(|font| {
        let setup = PageSetup::a4_default();
        let resources = resources(2);
        let options = LayoutOptions {
            resources: Some(&resources),
            furniture: None,
        };
        // 8 段正文 + 2 组图（同一页两张图）+ 14 段正文：多页、含图页不是第一页。
        let mut tree = figure_document(8, 2, 14);
        let mut cache = LayoutCache::new_with_options(&tree, font, &setup, &options)
            .expect("含图文档首次全量排版");
        assert_eq!(
            cache.result(),
            &full(&tree, font, &setup, &options),
            "首次全量（带资源表）必须与 layout_with_options 逐字段相等"
        );
        assert_eq!(images(cache.result()).len(), 2, "夹具的两张图必须都落版");

        // ① 改图**前**的正文一个字（同字形宽度替换：断行不变 → 增量收敛快）。
        let mut edited = tree.clone();
        replace_text(&mut edited, 1 + 2, "段", "节");
        let dirty = dirty_for(&edited, 1 + 2);
        let (stats, _) = relayout_and_compare(
            &mut cache,
            &edited,
            &dirty,
            font,
            &setup,
            &options,
            "① 改图前正文",
        );
        assert!(
            !stats.escalated,
            "改含图文档的正文一个字不得升级全量（escalated = true 说明增量判据误判）"
        );
        assert_eq!(
            stats.rebuilt_blocks, 1,
            "只重排脏块：rebuilt_blocks 必须 == 1（实得 {}）",
            stats.rebuilt_blocks
        );
        assert_eq!(
            images(cache.result()).len(),
            2,
            "增量后两张图必须都还在（不得静默丢图）"
        );
        tree = edited;

        // ② 改图**后**、与图同页的正文：重建页含图组 → 图必须重新落进同一个重建页。
        let mut edited = tree.clone();
        let after_figure = 1 + 8 + 4; // doc + 8 段 + 2×（图,题注）
        replace_text(&mut edited, after_figure + 1, "段", "节");
        let dirty = dirty_for(&edited, after_figure + 1);
        let (stats, expected) = relayout_and_compare(
            &mut cache,
            &edited,
            &dirty,
            font,
            &setup,
            &options,
            "② 改与图同页的正文",
        );
        assert!(!stats.escalated, "② 同页正文编辑不得升级全量");
        assert_eq!(stats.rebuilt_blocks, 1, "② 只重排 1 个脏块");
        // 图组原子性：每张图都与它自己的题注同页（图 rect 在题注块上方）。
        assert_figures_on_caption_pages(&expected);
        assert_eq!(
            images(&expected).len(),
            2,
            "② 全量结果必须仍有 2 张图（增量与全量同判据）"
        );
        tree = edited;

        // ③ 跨页移动：给图前正文追加约 20 行，把图组推到下一页——图的页变了，
        //    页数/计划都可能变；增量必须与全量逐字段相同（图不丢、不重、不越页）。
        let old_image_pages: Vec<usize> = images(cache.result()).iter().map(|(p, _)| *p).collect();
        let mut edited = tree.clone();
        let before = 1 + 3;
        edited.nodes[before]
            .text
            .push_str(&"追加正文用于把后面的图组整体推到下一页。".repeat(20));
        let dirty = dirty_for(&edited, before);
        let (stats, expected) = relayout_and_compare(
            &mut cache,
            &edited,
            &dirty,
            font,
            &setup,
            &options,
            "③ 跨页移动（正文变长把图推下去）",
        );
        assert!(
            !stats.escalated,
            "③ 跨页移动是合法增量编辑（计划从脏块续跑），不得升级全量"
        );
        assert_eq!(
            stats.rebuilt_blocks, 1,
            "③ 只重排 1 个脏块（实得 {}）",
            stats.rebuilt_blocks
        );
        assert_figures_on_caption_pages(&expected);
        let new_image_pages: Vec<usize> = images(&expected).iter().map(|(p, _)| *p).collect();
        assert_ne!(
            old_image_pages, new_image_pages,
            "③ 夹具必须真的把图推到别的页（否则'跨页移动'没被覆盖）"
        );
        tree = edited;

        // ④ 回缩：把上一段追加的正文删回去，图应回到前面的页；增量 == 全量。
        let mut edited = tree.clone();
        let before = 1 + 3;
        let text = edited.nodes[before].text.clone();
        edited.nodes[before].text = text.chars().take(PAR_CHARS - 10).collect();
        let dirty = dirty_for(&edited, before);
        let (stats, expected) = relayout_and_compare(
            &mut cache,
            &edited,
            &dirty,
            font,
            &setup,
            &options,
            "④ 回缩（正文变短让图回上一页）",
        );
        assert!(!stats.escalated, "④ 回缩是合法增量编辑");
        assert_figures_on_caption_pages(&expected);
        assert_eq!(images(&expected).len(), 2, "④ 回缩后图必须仍在");
        tree = edited;

        // ⑤ 改题注（图组的一部分）：只换题注行盒，图几何原样保留；增量 == 全量。
        let caption_id = block_with_text(cache.result(), "第 0 张图的说明文字")
            .map(|(_, block)| block.id)
            .expect("结果里必须能找到题注块");
        let mut edited = tree.clone();
        let caption_node = 1 + 8 + 1; // doc + 8 段 + fig0 → cap0
                                      // 题注块 = 图组的文本部分：改文本但保持图节点不动。
        edited.nodes[caption_node]
            .text
            .push_str("（补一句更长的题注，让题注行数可能变化。）");
        let mut dirty = DirtySet::new();
        dirty.mark_block(BlockId(caption_id.0));
        let (stats, expected) = relayout_and_compare(
            &mut cache,
            &edited,
            &dirty,
            font,
            &setup,
            &options,
            "⑤ 改题注文本",
        );
        assert!(
            !stats.escalated,
            "⑤ 题注文本编辑（块下标显式给定时）不得升级全量"
        );
        assert_eq!(
            stats.rebuilt_blocks, 1,
            "⑤ 只重排题注块（实得 {}）",
            stats.rebuilt_blocks
        );
        assert_figures_on_caption_pages(&expected);
        assert_eq!(images(&expected).len(), 2, "⑤ 改题注不得丢图");
        tree = edited;

        // ⑥ 真实编辑路径的题注编辑：`DocMap` 的块空间不含题注节点 → 脏集直接升级。
        //    判据不是"必须增量"，而是**升级后结果仍 == 全量**（正确性优先，不静默丢
        //    改动；题注块空间的收窄见 `doc_map.rs` 的已知偏离）。
        let mut edited = tree.clone();
        edited.nodes[caption_node].text.push('!');
        let dirty = dirty_for(&edited, caption_node);
        let (_, expected) = relayout_and_compare(
            &mut cache,
            &edited,
            &dirty,
            font,
            &setup,
            &options,
            "⑥ 真实路径的题注编辑（升级全量）",
        );
        assert_figures_on_caption_pages(&expected);
    }) else {
        return; // 字体缺失：跳过（仓内既有约定）
    };
}

/// 图组原子性判据：每张图与它的题注在**同一页**，且题注块顶在图 rect 之下。
///
/// 图组由 `layout/stack.rs::plan_figure` 保证不拆；增量落页若把"图 rect"与"题注行"
/// 分到不同页（或让图重复落页），本函数会失败。
fn assert_figures_on_caption_pages(res: &LayoutResult) {
    let all = images(res);
    assert_eq!(all.len(), 2, "夹具的两张图都必须落版（实得 {}）", all.len());
    // 两张图的像素内容不同（`solid_image` 的灰度值不同：第 i 张首字节 = 90 + i），
    // 所以能逐张核对：图 i 与题注 i（块文本含 `第 i 张图的说明文字`）必须同页，
    // 且题注块顶在图 rect 下方（图题在下，D-20 第 14 条）。
    for i in 0..2 {
        let needle = format!("第 {i} 张图的说明文字");
        let (caption_page, caption) =
            block_with_text(res, &needle).unwrap_or_else(|| panic!("结果里找不到题注 {needle}"));
        let (image_page, image) = all
            .iter()
            .find(|(_, image)| image.pixels.first().copied() == Some(90 + i as u8))
            .unwrap_or_else(|| panic!("结果里找不到第 {i} 张图"));
        assert_eq!(
            *image_page, caption_page,
            "图 {i} 必须与它的题注同页（原子组不拆）：image_page={image_page} caption_page={caption_page}"
        );
        assert!(
            caption.top.milli() >= image.top.milli() + image.height.milli(),
            "题注必须整体在图 rect 下方：caption.top={} image.top={} image.height={}",
            caption.top.milli(),
            image.top.milli(),
            image.height.milli()
        );
    }
}

// ───────────────────────────────────────────────────────────── 判据 2

/// 含图文档改 1 字：**页级**增量——`rebuilt_blocks == 1`、`rebuilt_pages < 总页数`，
/// 含图页与改前**逐字段相同**（复用旧页，没有重新落页）；结果 == 全量。
///
/// 负控制：把 `stack::materialize_incremental` 的 Figure 分支改回"一律 `return None`
/// 回退全量"，本测试的第二条断言会红，`rebuilt_pages` 等于总页数（== 全量重画）。
#[test]
fn test_figure_incremental_rebuilds_only_dirty_pages() {
    let Some(()) = with_font(|font| {
        let setup = PageSetup::a4_default();
        let resources = resources(1);
        let options = LayoutOptions {
            resources: Some(&resources),
            furniture: None,
        };
        let tree = figure_document(20, 1, 22);
        let mut cache = LayoutCache::new_with_options(&tree, font, &setup, &options)
            .expect("含图文档首次全量排版");
        assert_eq!(
            cache.result(),
            &full(&tree, font, &setup, &options),
            "首次全量必须与 layout_with_options 逐字段相等"
        );
        let before = cache.result().clone();
        let total_pages = before.pages.len();
        let total_blocks: usize = before.pages.iter().map(|page| page.blocks.len()).sum();
        assert!(
            total_pages >= 3,
            "夹具必须多页（实得 {total_pages} 页），否则'页级增量'没有区分度"
        );
        let figure_pages: Vec<usize> = images(&before).iter().map(|(p, _)| *p).collect();
        assert_eq!(figure_pages.len(), 1, "夹具必须恰好一张图");
        let figure_page = figure_pages[0];
        assert!(
            figure_page > 0,
            "含图页必须在第一页之后（实得 {figure_page}），否则'含图页复用'没有区分度"
        );
        assert!(
            total_blocks > 1,
            "夹具必须多块（实得 {total_blocks}），否则 rebuilt < total 无意义"
        );

        // 改**第一页**的一个字（同字形宽度替换 → 断行/分页不变，脏块之后立即收敛）。
        let mut edited = tree.clone();
        replace_text(&mut edited, 1, "段", "节");
        let dirty = dirty_for(&edited, 1);
        // 只计**增量重排本身**（不含紧随其后的全量独立复算）。
        let started = Instant::now();
        let stats = cache
            .relayout_in_place_with_options(&edited, &dirty, font, &options)
            .expect("页级增量重排");
        let elapsed = started.elapsed();
        let expected = full(&edited, font, &setup, &options);
        // 全量直排耗时（同一次运行、同一台机器；只用于报告口径，不做阈值断言）。
        let started_full = Instant::now();
        let _ = full(&edited, font, &setup, &options);
        let elapsed_full = started_full.elapsed();
        eprintln!(
            "R-43② 含图文档改 1 字：rebuilt_blocks={}/{} rebuilt_pages={}/{} 增量={:?} 全量={:?}",
            stats.rebuilt_blocks,
            total_blocks,
            stats.rebuilt_pages,
            cache.result().pages.len(),
            elapsed,
            elapsed_full
        );

        assert!(
            !stats.escalated,
            "含图文档改 1 字不得升级全量（escalated = true 说明缓存判据误判）"
        );
        assert_eq!(
            stats.rebuilt_blocks, 1,
            "只重排脏块：rebuilt_blocks 必须 == 1（实得 {}）",
            stats.rebuilt_blocks
        );
        assert!(
            stats.rebuilt_blocks < total_blocks,
            "增量必须只重排少数块：rebuilt_blocks={} total={total_blocks}",
            stats.rebuilt_blocks
        );
        // ★ 页级判据：只重画脏块所在页，含图页等其余页整段复用旧结果。
        assert!(
            stats.rebuilt_pages >= 1 && stats.rebuilt_pages < cache.result().pages.len(),
            "页级增量失败：rebuilt_pages={} 必须 < 总页数={}；等于总页数说明落页回退成了全量（Figure 分支没接上）",
            stats.rebuilt_pages,
            cache.result().pages.len()
        );
        // ★ 含图页复用：改后它的 `Page`（blocks + items 含 `PageItem::Image`）与改前
        //   逐字段相同——这是"复用了旧页、没有重新落页"的内容证据。
        let after_pages: Vec<usize> = images(cache.result()).iter().map(|(p, _)| *p).collect();
        assert_eq!(
            after_pages,
            vec![figure_page],
            "图必须仍在原来的页（页级增量不得改变未受影响页的分页）"
        );
        assert_eq!(
            cache.result().pages[figure_page],
            before.pages[figure_page],
            "含图页必须逐字段复用（blocks + items 全同），实得内容变了"
        );
        assert_eq!(
            page_images(&cache.result().pages[figure_page]).len(),
            1,
            "复用的含图页必须仍有 PageItem::Image"
        );
        // 其余未受影响页同样逐字段相同（不止含图页）。
        for index in 1..total_pages {
            assert_eq!(
                cache.result().pages[index],
                before.pages[index],
                "未受影响页 {index} 必须逐字段复用"
            );
        }
        // 改动的页必须真的变了（防"什么都不做也算过"）：第一页至少一个字形位置/内容变化。
        assert_ne!(
            cache.result().pages[0],
            before.pages[0],
            "脏块所在页必须真的重排（内容变化）"
        );
        assert_eq!(
            cache.result(),
            &expected,
            "页级增量结果必须与全量统一入口逐字段相等"
        );
    }) else {
        return; // 字体缺失：跳过（仓内既有约定）
    };
}

// ───────────────────────────────────────────────────────────── 判据 3

/// 改题注文本（图组的一部分）：只换题注行盒，图几何原样保留；结果 == 全量、
/// 图仍在题注上方同页（原子组不拆）；`rebuilt_blocks == 1`、不升级全量。
#[test]
fn test_figure_caption_edit_matches_full() {
    let Some(()) = with_font(|font| {
        let setup = PageSetup::a4_default();
        let resources = resources(1);
        let options = LayoutOptions {
            resources: Some(&resources),
            furniture: None,
        };
        let tree = figure_document(20, 1, 22);
        let mut cache = LayoutCache::new_with_options(&tree, font, &setup, &options)
            .expect("含图文档首次全量排版");
        assert_eq!(
            cache.result(),
            &full(&tree, font, &setup, &options),
            "首次全量必须与 layout_with_options 逐字段相等"
        );
        let caption_id = block_with_text(cache.result(), "第 0 张图的说明文字")
            .map(|(_, block)| block.id)
            .expect("结果里必须能找到题注块");
        let caption_node = 1 + 20 + 1; // doc + 20 段 + fig0 → cap0

        // ① 题注文本变长（题注可能从 1 行变多行）：图组高度变了 → 计划从图组续跑，
        //    图 rect 必须跟着整组走；结果 == 全量。
        let mut edited = tree.clone();
        edited.nodes[caption_node]
            .text
            .push_str("，题注变长以后图组整体高度变化，增量落页必须仍然保持图和题注同页不拆开。");
        let mut dirty = DirtySet::new();
        dirty.mark_block(BlockId(caption_id.0));
        let (stats, expected) = relayout_and_compare(
            &mut cache,
            &edited,
            &dirty,
            font,
            &setup,
            &options,
            "题注变长",
        );
        assert!(
            !stats.escalated,
            "题注（图组内的文本块）编辑不得升级全量（escalated = true 说明 Figure 图组的脏块映射漏了）"
        );
        assert_eq!(
            stats.rebuilt_blocks, 1,
            "只重排 1 个块（题注），实得 {}",
            stats.rebuilt_blocks
        );
        // 内容等式：新题注文本进了落版块（块文本是 pass 1 的输入，不是从字形反推）。
        let (caption_page, caption_block) =
            block_with_text(&expected, "题注变长以后图组整体高度变化")
                .expect("全量结果里必须有新题注块文本");
        let (image_page, image) = {
            let all = images(&expected);
            assert_eq!(all.len(), 1, "改题注不得丢图/多图");
            all[0]
        };
        assert_eq!(
            image_page, caption_page,
            "图与题注必须同页（原子组）：image_page={image_page} caption_page={caption_page}"
        );
        assert!(
            caption_block.top.milli() >= image.top.milli() + image.height.milli(),
            "题注必须在图 rect 下方：caption.top={} image.top={} image.height={}",
            caption_block.top.milli(),
            image.top.milli(),
            image.height.milli()
        );

        // ② 再把题注改短（行数可能回退）：仍是只重排题注块的合法增量，结果 == 全量。
        let mut shorter = edited.clone();
        shorter.nodes[caption_node].text = "短题注".to_string();
        let mut dirty = DirtySet::new();
        dirty.mark_block(BlockId(caption_id.0));
        let (stats_shorter, expected_shorter) = relayout_and_compare(
            &mut cache,
            &shorter,
            &dirty,
            font,
            &setup,
            &options,
            "题注改短",
        );
        assert!(
            !stats_shorter.escalated,
            "题注改短不得升级全量（块文本非空，块不消失）"
        );
        assert_eq!(
            stats_shorter.rebuilt_blocks, 1,
            "只重排 1 个题注块，实得 {}",
            stats_shorter.rebuilt_blocks
        );
        let (caption_page, caption_block) =
            block_with_text(&expected_shorter, "短题注").expect("题注块必须存在");
        assert_eq!(
            caption_block.text, "图 0-1\u{3000}短题注",
            "题注块文本必须逐字节等于 `图标签 + 全角空格 + 新题注`（编号标签是编号入口的派生量）"
        );
        let (image_page, image) = {
            let all = images(&expected_shorter);
            assert_eq!(all.len(), 1, "题注改短不得丢图");
            all[0]
        };
        assert_eq!(
            image_page, caption_page,
            "题注改短后图与题注仍必须同页（原子组）：image_page={image_page} caption_page={caption_page}"
        );
        assert!(
            caption_block.top.milli() >= image.top.milli() + image.height.milli(),
            "题注改短后仍必须在图 rect 下方：caption.top={} image.top={} image.height={}",
            caption_block.top.milli(),
            image.top.milli(),
            image.height.milli()
        );
    }) else {
        return; // 字体缺失：跳过（仓内既有约定）
    };
}

// ───────────────────────────────────────────────────────────── 图目录（FigureList）

/// 图目录（`FigureList`）文档的增量**安全阀**：图目录页码标签 = 图题注块所在页
/// （两 pass 不动点反查）。增量路径只重排脏块、不重建图目录生成块，所以：
/// - 改正文但**图不换页** → 页码标签不变 → 允许增量（不升级全量）；
/// - 正文把图推到别的页 / 题注文本变了 → 标签或条目标题过期 → 升级全量。
///
/// 三条判据都是内容等式：缓存结果 == `layout_with_options` 全量逐字段。
#[test]
fn test_figure_list_document_escalates_and_matches_full() {
    let Some(()) = with_font(|font| {
        let setup = PageSetup::a4_default();
        let resources = resources(2);
        let options = LayoutOptions {
            resources: Some(&resources),
            furniture: None,
        };
        let mut doc = Doc::new();
        doc.block("list-0002", "FigureList", "");
        doc.paragraph("par-0003", &body_text(0));
        doc.figure("fig-0004", "figs/fig-0.png");
        doc.caption("cap-0005", "甲图说明");
        for i in 0..20 {
            doc.paragraph(&format!("par-mid-{i:04}"), &body_text(i + 1));
        }
        doc.figure("fig-0100", "figs/fig-1.png");
        doc.caption("cap-0101", "乙图说明");
        let tree = doc.tree();
        let mut cache = LayoutCache::new_with_options(&tree, font, &setup, &options)
            .expect("图目录文档首次全量排版");
        assert_eq!(
            cache.result(),
            &full(&tree, font, &setup, &options),
            "图目录文档首次全量必须与 layout_with_options 逐字段相等（含图目录页码标签）"
        );
        let before = cache.result().clone();
        let list_text_before = figure_list_text(&before);
        assert!(
            list_text_before
                .chars()
                .last()
                .is_some_and(|c| c.is_ascii_digit()),
            "图目录块文本必须以页码标签结尾（两 pass 不动点的产物），实得 {list_text_before:?}"
        );

        // ① 改正文（同字形宽度替换 → 断行/分页不变 → 图不换页）：图目录标签不变，
        //    允许增量；结果 == 全量，图目录块文本逐字节不变。
        let mut edited = tree.clone();
        replace_text(&mut edited, 2, "段", "节");
        let dirty = dirty_for(&edited, 2);
        let (stats, expected) = relayout_and_compare(
            &mut cache,
            &edited,
            &dirty,
            font,
            &setup,
            &options,
            "图目录文档改正文（图不换页）",
        );
        assert!(
            !stats.escalated,
            "图目录标签没变（图未换页）时不得升级全量（否则带图目录的整本书每次击键全量）"
        );
        assert_eq!(
            stats.rebuilt_blocks, 1,
            "只重排 1 个脏块（实得 {}）",
            stats.rebuilt_blocks
        );
        assert_eq!(
            figure_list_text(&expected),
            list_text_before,
            "图未换页时图目录块文本（含页码标签）必须逐字节不变"
        );

        // ② 改正文把图推到别的页：图目录页码标签过期 → 必须升级全量，结果 == 全量。
        let mut moved = edited.clone();
        let image_pages_before: Vec<usize> =
            images(cache.result()).iter().map(|(p, _)| *p).collect();
        moved.nodes[2]
            .text
            .push_str(&"追加正文用于把图组推到后面的页。".repeat(120));
        let dirty = dirty_for(&moved, 2);
        let (stats_moved, expected_moved) = relayout_and_compare(
            &mut cache,
            &moved,
            &dirty,
            font,
            &setup,
            &options,
            "图目录文档改正文（图换页）",
        );
        let image_pages_after: Vec<usize> =
            images(&expected_moved).iter().map(|(p, _)| *p).collect();
        assert_ne!(
            image_pages_before, image_pages_after,
            "② 夹具必须真的把图推到别的页（否则图目录标签过期判据没被覆盖）"
        );
        assert!(
            stats_moved.escalated,
            "图换页 = 图目录页码标签过期，必须升级全量（增量不重建图目录生成块）"
        );
        assert_eq!(
            figure_list_text(cache.result()),
            figure_list_text(&expected_moved),
            "升级全量后图目录块文本（含新页码标签）必须与全量逐字节相同"
        );

        // ③ 改题注文本（条目标题变）：同样必须升级全量，结果 == 全量。
        let caption_id = block_with_text(cache.result(), "甲图说明")
            .map(|(_, block)| block.id)
            .expect("结果里必须能找到题注块");
        let mut caption_edited = moved.clone();
        let caption_node = 4; // doc + list + 1 段 + fig0 → cap0
        caption_edited.nodes[caption_node].text.push_str("（改过）");
        let mut dirty = DirtySet::new();
        dirty.mark_block(BlockId(caption_id.0));
        let (stats_caption, expected_caption) = relayout_and_compare(
            &mut cache,
            &caption_edited,
            &dirty,
            font,
            &setup,
            &options,
            "图目录文档改题注",
        );
        assert!(
            stats_caption.escalated,
            "题注文本变了 → 图目录条目标题过期，必须升级全量"
        );
        assert!(
            figure_list_text(&expected_caption).contains("甲图说明（改过）"),
            "全量的图目录条目必须带新题注文本，实得 {:?}",
            figure_list_text(&expected_caption)
        );

        // ④ 无资源表（图不进排版，图目录块照排占位标签）的图目录文档：图 items 为空，
        //    安全阀恒不触发 → 普通正文编辑仍是增量（b1 全书预算判据的形状）。
        let plain = LayoutCache::new(&tree, font, &setup).expect("无资源图目录文档首次排版");
        let plain_full = full(&tree, font, &setup, &LayoutOptions::default());
        let mut cache = plain;
        assert_eq!(cache.result(), &plain_full, "无资源图目录文档首次 == 全量");
        let mut edited = tree.clone();
        replace_text(&mut edited, 2, "段", "节");
        let dirty = dirty_for(&edited, 2);
        let stats_plain = cache
            .relayout_in_place(&edited, &dirty, font)
            .expect("无资源图目录文档增量");
        assert!(
            !stats_plain.escalated,
            "无资源表时图不进排版，图目录标签恒为占位值 → 正文编辑必须仍可增量"
        );
        assert_eq!(
            cache.result(),
            &full(&edited, font, &setup, &LayoutOptions::default()),
            "无资源图目录文档增量结果必须 == 全量"
        );
    }) else {
        return; // 字体缺失：跳过（仓内既有约定）
    };
}

/// 图目录块文本（两条条目拼成一块：同时含两条题注，且以页码标签结尾）。
fn figure_list_text(res: &LayoutResult) -> String {
    res.pages
        .iter()
        .flat_map(|page| page.blocks.iter())
        .find(|block| block.text.contains("甲图说明") && block.text.contains("乙图说明"))
        .map(|block| block.text.clone())
        .expect("图目录块必须存在（含条目文本与页码标签）")
}
