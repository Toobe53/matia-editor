// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **TD-17 图目录（`FigureList`）验收**：图目录条目与正文题注**同源**。
//!
//! 规格：`docs/verify/page.verify.md:43`（图目录条目数 == `Figure` 数 == 正文
//! `FigureCaption` 数；第 i 条的题注文本 == 第 i 个 `FigureCaption` 的解析文本、
//! 页码 == 该 figure 所在页；负控制：删掉一个 `FigureCaption` → 条目数跟着少 1）。
//! 实现机制复用 T-019 的两 pass 不动点（上限 [`TOC_MAX_ROUNDS`]）。
//!
//! 两条判据（都是**内容等式**，不是阈值/近似）：
//! 1. [`test_figure_list_matches_figures_and_pages`]（verify 台账名）：条目逐条
//!    `(图标签, 题注文本, 页码标签)` 与正文题注/图所在页逐字相等；负控制删除一条题注。
//! 2. [`test_figure_list_entries_match_figures_and_pages`]（任务书判据名）：逐条第 i 条
//!    `(label, caption_text, page_label)` 三元组内容等式 + 两 pass 收敛 ≤ 5 轮。
//!
//! 字体缺失（LFS 未拉取）时按仓内既有约定跳过依赖字体的用例，不伪造排版结果。

use std::collections::BTreeMap;

use matia_core::doc::resources::DecodedImage;
use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::geom::Length;
use matia_core::layout::{
    self, Block, LayoutResult, Line, PageImage, PageItem, PageSetup, TOC_MAX_ROUNDS,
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

/// 文档构造器：`Document(0) > Section(1) > 块级节点`。
struct Doc {
    nodes: Vec<Node>,
    next_id: usize,
}

impl Doc {
    fn new() -> Self {
        Self {
            nodes: vec![
                node("doc-0001", "Document", None, ""),
                node("sec-0002", "Section", Some(0), ""),
            ],
            next_id: 3,
        }
    }

    fn add(&mut self, kind: &str, parent: usize, text: &str) -> usize {
        let id = format!("n-{:04}", self.next_id);
        self.next_id += 1;
        let index = self.nodes.len();
        self.nodes.push(node(&id, kind, Some(parent), text));
        index
    }

    fn block(&mut self, kind: &str, text: &str) -> usize {
        self.add(kind, 1, text)
    }

    fn heading(&mut self, text: &str, level: u8) -> usize {
        let index = self.block("Heading", text);
        if let Some(node) = self.nodes.get_mut(index) {
            node.props.heading_level = Some(level);
        }
        index
    }

    fn paragraph(&mut self, text: &str) -> usize {
        self.block("Paragraph", text)
    }

    /// `Figure` 节点：`text` = 资源名（T-017 的输入契约）。
    fn figure(&mut self, resource: &str) -> usize {
        self.block("Figure", resource)
    }

    fn caption(&mut self, text: &str) -> usize {
        self.block("FigureCaption", text)
    }

    fn tree(&self) -> Tree {
        Tree {
            nodes: self.nodes.clone(),
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        }
    }
}

/// 一张 2×2 的 RGBA 图（像素内容不影响本文件的判据，只要资源存在）。
fn image_2x2() -> DecodedImage {
    DecodedImage {
        width_px: 2,
        height_px: 2,
        rgba: vec![255; 2 * 2 * 4],
    }
}

fn resources(names: &[&str]) -> BTreeMap<String, DecodedImage> {
    names
        .iter()
        .map(|name| ((*name).to_string(), image_2x2()))
        .collect()
}

/// 全文档所有 `PageItem::Image`：`(页下标, &PageImage)`（文档顺序 == 图出现顺序）。
fn images(res: &LayoutResult) -> Vec<(usize, &PageImage)> {
    let mut out = Vec::new();
    for (page_index, page) in res.pages.iter().enumerate() {
        for item in &page.items {
            if let PageItem::Image(image) = item {
                out.push((page_index, image));
            }
        }
    }
    out
}

/// 一行的可见字形文本（空格/全角空格是胶，不产字形，所以这里不会出现它们）。
fn line_text(line: &Line) -> String {
    line.glyphs.iter().map(|glyph| glyph.ch).collect()
}

/// 某块全部片段的字形文本（多行直接拼接）。
fn glyph_text(res: &LayoutResult, id: u32) -> String {
    let mut blocks: Vec<&Block> = res
        .pages
        .iter()
        .flat_map(|page| page.blocks.iter())
        .filter(|block| block.id.0 == id)
        .collect();
    blocks.sort_by_key(|block| block.fragment);
    blocks
        .into_iter()
        .flat_map(|block| block.lines.iter())
        .map(line_text)
        .collect()
}

/// 按块文本找块（首次出现）：`(页下标, &Block)`。
fn block_with_text<'a>(res: &'a LayoutResult, text: &str) -> Option<(usize, &'a Block)> {
    for (page_index, page) in res.pages.iter().enumerate() {
        for block in &page.blocks {
            if block.text == text {
                return Some((page_index, block));
            }
        }
    }
    None
}

/// 一个图目录条目的期望：`(图标签, 题注原文, 所在页标签)`。
#[derive(Debug, Clone, PartialEq, Eq)]
struct ExpectedEntry {
    /// `图 <章>-<序>`
    label: String,
    /// 题注原文（不含标签）
    caption: String,
    /// 所在页的阿拉伯页码标签（页下标 + 1）
    page_label: String,
}

/// 从 `Tree` 独立手算图目录期望（不用排版产物：图标签按编号规格复算，
/// 页码从 `PageItem::Image` 所在页读出）。
///
/// 图标签的按章编号在这里**独立复算**（章号 = 之前最近一级标题的编号、章内序号从 1），
/// 不复用 `layout::numbering`——这样"图目录的标签与正文题注同源"才是被检验的等式。
fn expected_entries(tree: &Tree, res: &LayoutResult) -> Vec<ExpectedEntry> {
    let images = images(res);
    // 文档顺序扫一遍：章号/图序号 + 图题注文本。
    let mut chapter = 0u32;
    let mut figure_seq = 0u32;
    let mut out: Vec<ExpectedEntry> = Vec::new();
    let mut seen_owners: Vec<usize> = Vec::new();
    // 图节点的文档顺序（= 图出现顺序）→ 它在 images 里的下标。
    let figure_indices: Vec<usize> = (0..tree.nodes.len())
        .filter(|&index| {
            tree.nodes
                .get(index)
                .map(|node| node.kind == "Figure")
                .unwrap_or(false)
        })
        .collect();
    let figure_ordinal = |index: usize| -> usize {
        figure_indices
            .iter()
            .position(|figure| *figure == index)
            .unwrap_or(usize::MAX)
    };
    for index in 0..tree.nodes.len() {
        let Some(node) = tree.nodes.get(index) else {
            continue;
        };
        if node.kind == "Heading" && node.props.heading_level == Some(1) {
            chapter = chapter.saturating_add(1);
            figure_seq = 0;
            continue;
        }
        if node.kind != "FigureCaption" {
            continue;
        }
        // 题注的宿主 = 同父前一个兄弟 Figure（与实现同一条关联规则的独立复算）。
        let parent = node.parent;
        let owner = (0..index).rev().find(|&candidate| {
            tree.nodes
                .get(candidate)
                .map(|candidate| candidate.parent == parent)
                .unwrap_or(false)
                && tree
                    .nodes
                    .get(candidate)
                    .map(|candidate| candidate.kind == "Figure")
                    .unwrap_or(false)
        });
        let Some(owner) = owner else {
            continue; // 孤立题注不进图目录
        };
        // 每个图只数一次（同一张图的第一条题注；与实现的"每图至多一条题注"同序）。
        if seen_owners.contains(&owner) {
            continue;
        }
        let ordinal = figure_ordinal(owner);
        let Some((page_index, _)) = images.get(ordinal) else {
            continue; // 缺资源：图没排出来，页码无法确定（实现里沿用上一轮标签）
        };
        seen_owners.push(owner);
        figure_seq = figure_seq.saturating_add(1);
        let caption = tree
            .nodes
            .get(index)
            .map(|node| node.text.clone())
            .unwrap_or_default();
        out.push(ExpectedEntry {
            label: format!("图 {chapter}-{figure_seq}"),
            caption,
            page_label: (page_index + 1).to_string(),
        });
    }
    out
}

// ───────────────────────────────────────────────────────────── 夹具

/// 两页图目录文档：图目录 + 两章各一张图（图 + 题注），版心压到 200pt 让两张图跨页。
fn figure_list_tree() -> Tree {
    let mut doc = Doc::new();
    doc.block("FigureList", "");
    doc.heading("第一章", 1);
    doc.paragraph("第一章正文。");
    doc.figure("figs/a.png");
    doc.caption("甲图说明");
    doc.heading("第二章", 1);
    doc.figure("figs/b.png");
    doc.caption("乙图说明");
    doc.paragraph("第二章正文。");
    doc.tree()
}

/// 小页几何：让两张图分到两页（"页码 == 图所在页"这条判据才有区分度）。
fn setup_two_pages() -> PageSetup {
    let mut setup = PageSetup::a4_default();
    setup.height = setup.margin + setup.margin + Length::from_pt(200);
    setup
}

const PAGE_LABELS: [&str; 2] = ["figs/a.png", "figs/b.png"];

fn two_figure_resources() -> BTreeMap<String, DecodedImage> {
    resources(&PAGE_LABELS)
}

/// 图目录块文本的期望：逐条 `图 章-序 + 全角空格 + 题注原文 + 页码标签` 直接相接。
fn expected_figure_list_text(entries: &[ExpectedEntry]) -> String {
    entries
        .iter()
        .map(|entry| {
            if entry.caption.is_empty() {
                format!("{}{}", entry.label, entry.page_label)
            } else {
                format!(
                    "{}\u{3000}{}{}",
                    entry.label, entry.caption, entry.page_label
                )
            }
        })
        .collect()
}

// ───────────────────────────────────────────────────────────── 判据 1（verify 台账名）

/// 图目录与正文题注同源：条目数 == Figure 数 == FigureCaption 数；逐条内容等式；
/// 负控制：删掉一条 `FigureCaption` → 条目数跟着少 1。
#[test]
fn test_figure_list_matches_figures_and_pages() {
    let Some(()) = with_font(|font| {
        let setup = setup_two_pages();
        let tree = figure_list_tree();
        let resources = two_figure_resources();
        let (res, diagnostics) = layout::layout_with_resources(&tree, font, &setup, &resources)
            .expect("图目录文档必须排版成功");
        assert!(diagnostics.is_empty(), "正常图不应有诊断：{diagnostics:?}");

        // 夹具自检：两张图必须落在**不同页**（否则"页码 == 图所在页"这条没被检验）。
        let image_pages: Vec<usize> = images(&res).iter().map(|(page, _)| *page).collect();
        assert_eq!(
            image_pages.len(),
            2,
            "夹具必须排出两张图（实测 {image_pages:?}）"
        );
        assert_ne!(
            image_pages[0], image_pages[1],
            "夹具必须让两张图跨页（实测 {image_pages:?}）"
        );

        let expected = expected_entries(&tree, &res);
        // 判据（内容等式，不数"节点个数"）：图目录逐条 == 夹具的两个图/题注/所在页。
        // 条目的两个来源（Figure 节点顺序、FigureCaption 文本）与页码（PageItem::Image
        // 落页）都在 `expected_entries` 里独立复算；规范文档里"条目数 == Figure 数 ==
        // FigureCaption 数"因此由这条逐条等式蕴含（2 条 == 2 图 == 2 题注）。
        assert_eq!(
            expected,
            vec![
                ExpectedEntry {
                    label: "图 1-1".to_string(),
                    caption: "甲图说明".to_string(),
                    page_label: "1".to_string(),
                },
                ExpectedEntry {
                    label: "图 2-1".to_string(),
                    caption: "乙图说明".to_string(),
                    page_label: "2".to_string(),
                },
            ],
            "图目录逐条 (图标签, 题注文本, 页码标签) 内容等式"
        );

        // 图目录块 = 生成块 id 空间的第一块（本夹具没有表格）。
        let list_id = layout::numbered_paragraphs(&tree).len() as u32;
        let list_text = glyph_text(&res, list_id);
        let expected_glyph_text: String = expected
            .iter()
            .map(|entry| {
                // 字形文本里标签内的 ASCII 空格、标题与题注之间的全角空格都是胶，不产字形。
                format!(
                    "{}{}{}",
                    entry.label.replace(' ', ""),
                    entry.caption,
                    entry.page_label
                )
            })
            .collect();
        assert_eq!(
            list_text, expected_glyph_text,
            "图目录逐条 `图标签 + 题注文本 + 页码标签` 内容等式"
        );
        // 块文本（R-33 通道）逐字相等：全角空格只有块文本能带出来。
        let list_block_text = expected_figure_list_text(&expected);
        let (list_page, list_block) = block_with_text(&res, &list_block_text)
            .expect("图目录块必须落到页上（块文本 == 逐条 label+caption+page）");
        assert_eq!(list_page, 0, "图目录在文档最前，必须落在第 1 页");
        assert_eq!(
            list_block.lines.len(),
            expected.len(),
            "图目录条目数（行数）== 图数（每条目一行）"
        );

        // 负控制：删掉一个 `FigureCaption` 节点 → 条目数必须跟着少 1（防"图目录自己数自己"）。
        let mut fewer = figure_list_tree();
        let removed = fewer
            .nodes
            .iter()
            .position(|node| node.kind == "FigureCaption")
            .expect("夹具必须至少一条 FigureCaption");
        fewer.nodes.remove(removed);
        let (fewer_res, _) = layout::layout_with_resources(&fewer, font, &setup, &resources)
            .expect("删掉题注的文档仍必须排版成功（图无所属题注时用图标签兜底）");
        let fewer_expected = expected_entries(&fewer, &fewer_res);
        assert_eq!(
            fewer_expected.len(),
            expected.len() - 1,
            "负控制：删掉一条题注后图数不变，但图目录的期望条目数必须少 1"
        );
        let fewer_list_id = layout::numbered_paragraphs(&fewer).len() as u32;
        let fewer_list_text = glyph_text(&fewer_res, fewer_list_id);
        let fewer_expected_glyph_text = format!(
            "{}{}{}",
            fewer_expected[0].label.replace(' ', ""),
            fewer_expected[0].caption,
            fewer_expected[0].page_label
        );
        assert_eq!(
            fewer_list_text, fewer_expected_glyph_text,
            "负控制：图目录必须真的少一条（防'图目录自己数自己'）"
        );
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
}

// ───────────────────────────────────────────────────────────── 判据 2（任务书判据名）

/// 逐条 `(label, caption_text, page_label)` 内容等式 + 两 pass 收敛 ≤ 5 轮。
#[test]
fn test_figure_list_entries_match_figures_and_pages() {
    let Some(()) = with_font(|font| {
        let setup = setup_two_pages();
        let tree = figure_list_tree();
        let resources = two_figure_resources();
        let (res, _) = layout::layout_with_resources(&tree, font, &setup, &resources)
            .expect("图目录文档必须排版成功");
        let expected = expected_entries(&tree, &res);
        // 逐条三元组内容等式：第 i 条 == 第 i 个关联到图的 FigureCaption 的
        // (图标签, 解析文本, 图所在页标签)。
        let list_id = layout::numbered_paragraphs(&tree).len() as u32;
        let mut blocks: Vec<&Block> = res
            .pages
            .iter()
            .flat_map(|page| page.blocks.iter())
            .filter(|block| block.id.0 == list_id)
            .collect();
        blocks.sort_by_key(|block| block.fragment);
        let lines: Vec<&Line> = blocks.iter().flat_map(|block| block.lines.iter()).collect();
        assert_eq!(
            lines.len(),
            expected.len(),
            "图目录条目数必须 == 图数（逐条一行）"
        );
        for (index, (entry, line)) in expected.iter().zip(lines.iter()).enumerate() {
            let got = line_text(line);
            let want = format!(
                "{}{}{}",
                entry.label.replace(' ', ""),
                entry.caption,
                entry.page_label
            );
            assert_eq!(
                got, want,
                "第 {index} 条图目录必须 == (label={:?}, caption={:?}, page={:?})",
                entry.label, entry.caption, entry.page_label
            );
            // 条目里的页码标签 == 该图实际所在页 + 1（与 PageItem::Image 的落页一致）。
            let image_pages: Vec<usize> = images(&res).iter().map(|(page, _)| *page).collect();
            let Some(page_index) = image_pages.get(index).copied() else {
                panic!("第 {index} 张图没有排出 PageItem::Image");
            };
            assert_eq!(
                entry.page_label,
                (page_index + 1).to_string(),
                "第 {index} 条页码标签必须 == 图所在页的标签"
            );
        }
        // 负控制：文档里没有 Figure 节点 → 图目录不产块（也不产空行）。
        let mut no_figures = Doc::new();
        no_figures.block("FigureList", "");
        no_figures.paragraph("只有正文，没有图。");
        let empty_tree = no_figures.tree();
        let empty_res = layout::layout(&empty_tree, font, &setup);
        let has_figure_list_block = empty_res.pages.iter().any(|page| {
            page.blocks
                .iter()
                .any(|block| block.text.starts_with("图 ") || block.text.contains('\u{3000}'))
        });
        assert!(
            !has_figure_list_block,
            "无 Figure 文档不得产图目录块/条目（PRD §7.1：不产空块）"
        );

        // 两 pass 收敛 ≤ 5 轮（无资源入口：标签全为占位 0，机械上仍须跑到不动点）。
        let (_, report) = layout::layout_with_toc_report(&tree, font, &setup);
        assert!(
            report.rounds >= 1,
            "含 FigureList 的文档必须至少迭代一轮（实测 {report:?}）"
        );
        assert!(
            report.rounds <= TOC_MAX_ROUNDS,
            "图目录两 pass 轮数必须 ≤ {TOC_MAX_ROUNDS}（实测 {}）",
            report.rounds
        );
        assert!(
            report.converged,
            "图目录两 pass 必须到达不动点（实测 {report:?}）"
        );
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
}
