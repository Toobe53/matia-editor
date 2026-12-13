// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **R-45① 空 `FigureCaption` 重复排图 bug 的回归测试**。
//!
//! # bug（tfiginc 定位，本任务修复）
//!
//! `layout.rs::flows_styled_once` 里"题注并入图流"的节点（consumed caption）在主循环
//! **无条件** `text_id += 1`；但**空** `FigureCaption` 不产文本块（`caption_block_text`
//! 对空题注返回 `None`），于是文本 id 空间出现一个**空洞**：
//!
//! ```text
//! 节点:  5 段正文 · Figure · 空 FigureCaption · 5 段正文
//! 文本块: 0..4       (无)      (无，但 text_id 被 +1)   5..9
//!                       ↑ 空洞让最后一个正文块拿到 id = text_total
//! ```
//!
//! 图无题注文本时用 `num.labels[Figure]`（`图 章-序`）兜底，兜底题注块从**生成块
//! id 空间**取 `BlockId(text_total)` —— 恰好撞上最后一个正文块的 id。落页阶段
//! `stack.rs::figure_of` 按**题注块 id** 查图（`figure_entries` 登记题注 id → 图），
//! 于是同 id 的正文块被当成图盒的题注首片段，把**同一张图再 push 一次** →
//! `PageItem::Image` 出现两条（最小复现：`images == 2`，两页各一条同 id 图）。
//!
//! # 判据（全部是内容等式，不是阈值/近似）
//!
//! 1. [`test_empty_figure_caption_does_not_duplicate_image`]：最小复现文档（5 段正文 +
//!    `Figure` + **空** `FigureCaption` + 5 段正文，内容跨页）→ `PageItem::Image`
//!    总数 **== 1**；图的页/rect 内容等式正确（96dpi 定宽、水平居中、题注块顶 ==
//!    图底 + 0.5 行）；`(BlockId, fragment)` 逐对唯一（无重复 id）。
//! 2. [`test_empty_caption_fallback_label_is_unique`]：兜底题注块文本 == `图 章-序`
//!    （本题夹具章号 1、图序 1 → `图 1-1`）；它的 `BlockId` 与所有正文块 id **逐 id
//!    不冲突**（文本 id 空间 == `numbered_paragraphs` 的块数，兜底题注从生成块空间分配）。
//! 3. [`test_nonempty_caption_document_unchanged`]（负控制）：同一文档换成**非空**题注 →
//!    图片数 / 页 / rect / 题注文本与 `BlockId` 契约与改前逐字段相同（题注沿用自己
//!    的文本 id，不因本次修复漂移）。
//!
//! 字体缺失（LFS 未拉取）时按仓内既有约定跳过依赖字体的用例，不伪造排版结果。

use std::collections::BTreeMap;

use matia_core::doc::resources::DecodedImage;
use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::geom::Length;
use matia_core::layout::{
    self, numbered_paragraphs, Block, BlockId, LayoutResult, PageImage, PageItem, PageSetup,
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
}

impl Doc {
    fn new() -> Self {
        Self {
            nodes: vec![
                node("doc-0001", "Document", None, ""),
                node("sec-0002", "Section", Some(0), ""),
            ],
        }
    }

    fn add(&mut self, id: &str, kind: &str, parent: usize, text: &str) -> usize {
        let index = self.nodes.len();
        self.nodes.push(node(id, kind, Some(parent), text));
        index
    }

    fn block(&mut self, id: &str, kind: &str, text: &str) -> usize {
        self.add(id, kind, 1, text)
    }

    fn heading(&mut self, id: &str, text: &str, level: u8) -> usize {
        let index = self.block(id, "Heading", text);
        if let Some(node) = self.nodes.get_mut(index) {
            node.props.heading_level = Some(level);
        }
        index
    }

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
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        }
    }
}

/// 一张 2×2 的 RGBA 图（96dpi 定宽 → 529×529 毫点，内容等式可手算）。
fn image_2x2() -> DecodedImage {
    DecodedImage {
        width_px: 2,
        height_px: 2,
        rgba: vec![
            255, 0, 0, 255, // 左上：红
            0, 255, 0, 255, // 右上：绿
            0, 0, 255, 255, // 左下：蓝
            255, 255, 255, 255, // 右下：白
        ],
    }
}

fn resources() -> BTreeMap<String, DecodedImage> {
    BTreeMap::from([("figs/square.png".to_string(), image_2x2())])
}

const RESOURCE: &str = "figs/square.png";

/// 一段足够长的正文（撑到 2 页，让"最后一个正文块"与图落进不同页 —— bug 触发形状）。
fn long_paragraph(k: usize) -> String {
    format!(
        "第{k}段正文用于撑满页面，验证空题注不会让同一张图被排两次。{}",
        "排版引擎的块 id 必须是文本块序号；".repeat(16)
    )
}

/// 全文档所有 `PageItem::Image`：`(页下标, &PageImage)`。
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

/// 全文档所有块：`(页下标, &Block)`。
fn all_blocks(res: &LayoutResult) -> Vec<(usize, &Block)> {
    let mut out = Vec::new();
    for (page_index, page) in res.pages.iter().enumerate() {
        for block in &page.blocks {
            out.push((page_index, block));
        }
    }
    out
}

/// 按块文本找块：`(页下标, &Block)`。
fn block_with_text<'a>(res: &'a LayoutResult, text: &str) -> Option<(usize, &'a Block)> {
    all_blocks(res)
        .into_iter()
        .find(|(_, block)| block.text == text)
}

/// 最小复现文档（R-45① 原文形状）：章标题 + 5 段正文 + 图 + **空**题注 + 5 段正文。
///
/// 章标题让兜底标签是 `图 1-1`（章 1、图序 1）；空题注节点真实存在于树里
/// （不是"没有题注"），这正是 bug 的必要条件。
fn repro_tree(empty_caption: bool) -> (Tree, usize, usize) {
    let mut doc = Doc::new();
    let heading = doc.heading("h-0003", "第一章", 1);
    assert_eq!(heading, 2, "夹具固定：标题是第 3 个节点");
    for k in 0..5 {
        doc.paragraph(&format!("p-a-{k:04}"), &long_paragraph(k));
    }
    let figure_index = doc.figure("fig-0010", RESOURCE);
    let caption_text = if empty_caption { "" } else { "图说明" };
    let caption_index = doc.caption("cap-0011", caption_text);
    for k in 0..5 {
        doc.paragraph(&format!("p-b-{k:04}"), &long_paragraph(5 + k));
    }
    (doc.tree(), figure_index, caption_index)
}

/// 图的页内 96dpi 定宽几何（内容等式）。
fn expected_image_rect(setup: &PageSetup) -> (i32, i32, i32) {
    let width = 2 * 25_400 / 96; // 2px @96dpi = 529 毫点
    let height = 2 * width / 2; // 等比：529 毫点
    let left = (setup.content_width().milli() - width) / 2; // 水平居中
    (left, width, height)
}

// ───────────────────────────────────────────────────────────── 判据 1

/// 空题注最小复现：`PageItem::Image` 总数 == 1（内容等式），rect/页正确，无重复 id。
#[test]
fn test_empty_figure_caption_does_not_duplicate_image() {
    let Some(()) = with_font(|font| {
        let setup = PageSetup::a4_default();
        let (tree, figure_index, caption_index) = repro_tree(true);
        let (res, diagnostics) = layout::layout_with_resources(&tree, font, &setup, &resources())
            .expect("空题注文档必须排版成功");
        assert!(
            diagnostics.is_empty(),
            "夹具只含受支持的节点，不应有诊断：{diagnostics:?}"
        );

        // —— 内容等式 1：全文档恰好一张图（bug 时 == 2：同 id 的正文块把图再 push 一次）。
        let all = images(&res);
        assert_eq!(
            all.len(),
            1,
            "同一张图必须恰好排一次（实得 {} 条 PageItem::Image，页={:?}）；\
             空图题不得让图 fallback 题注块 id 与正文块 id 撞车",
            all.len(),
            all.iter().map(|(page, _)| *page).collect::<Vec<_>>()
        );

        // —— 内容等式 2：图落页几何 = 96dpi 定宽 + 水平居中 + 落在版心内。
        let (image_page, image) = all[0];
        let (left, width, height) = expected_image_rect(&setup);
        assert_eq!(image.width.milli(), width, "96dpi 定宽 2px → 529 毫点");
        assert_eq!(image.height.milli(), height, "高按比例 2/2 → 529 毫点");
        assert_eq!(image.left.milli(), left, "图水平居中：(版心宽 − 图宽)/2");
        assert!(image.top.milli() >= 0, "图顶不得跑出版心");
        assert!(
            image.top.milli() + image.height.milli() <= setup.content_height().milli(),
            "图底不得越出版心"
        );

        // —— 内容等式 3：跨页形状成立（bug 触发前提：最后一个正文块在后面的页）。
        assert!(
            res.pages.len() >= 2,
            "夹具必须跨页才是 bug 的触发形状（实得 {} 页）",
            res.pages.len()
        );

        // —— 内容等式 4：兜底题注块与图**同页**，题注块顶 == 图底 + 0.5 行。
        let (caption_page, caption) =
            block_with_text(&res, "图 1-1").expect("空题注必须用 `图 章-序` 兜底出一个题注块");
        assert_eq!(
            image_page, caption_page,
            "图与兜底题注必须同页（image_page={image_page}, caption_page={caption_page}）"
        );
        assert_eq!(caption.fragment, 0, "兜底题注未被跨页拆分");
        let gap = Length::from_milli(setup.body_size.milli() / 2);
        assert_eq!(
            caption.top.milli(),
            image.top.milli() + image.height.milli() + gap.milli(),
            "题注块顶 == 图 rect 底 + 0.5 × 正文字号（内容等式）"
        );

        // —— 内容等式 5：无重复 id —— `(BlockId, fragment)` 逐对唯一。
        // bug 时兜底题注块与最后一个正文块共享同一个 BlockId（fragment 都是 0），
        // 这两个片段不同页，所以必须按 (id, fragment) 检查，不能在单页内找。
        let mut seen = std::collections::BTreeSet::new();
        for (page, block) in all_blocks(&res) {
            assert!(
                seen.insert((block.id, block.fragment)),
                "块 id 重复：id={:?} fragment={} 出现在第 {} 页（文本={:?}）；\
                 文本 id 空间出现空洞会让兜底题注块 id 与正文块撞车",
                block.id,
                block.fragment,
                page + 1,
                block.text
            );
        }

        // —— 内容等式 6：兜底题注块 id 必须落在**生成块** id 空间（文本 id 空间之后），
        // 即 == 文本块总数（空题注不产文本块，不占文本 id）。
        let text_total = numbered_paragraphs(&tree).len() as u32;
        assert_eq!(
            text_total, 11,
            "夹具文本块 = 1 标题 + 5 + 5 段正文（空题注不产块）"
        );
        assert_eq!(
            caption.id,
            BlockId(text_total),
            "兜底题注块 id 必须是生成块空间的第一个（文本 id 之后），实得 {:?}",
            caption.id
        );

        // —— 防回归：图节点/题注节点下标固定（夹具前提，避免测试自己漂移）：
        // 0=Document 1=Section 2=Heading 3..7=前 5 段 8=Figure 9=空题注 10..14=后 5 段。
        assert_eq!((figure_index, caption_index), (8, 9));
    }) else {
        return;
    };
}

// ───────────────────────────────────────────────────────────── 判据 2

/// 兜底题注块文本 == `图 章-序`；其 BlockId 与**所有**正文块 id 逐 id 不冲突。
#[test]
fn test_empty_caption_fallback_label_is_unique() {
    let Some(()) = with_font(|font| {
        let setup = PageSetup::a4_default();
        let (tree, _figure_index, caption_index) = repro_tree(true);
        let res = layout::layout_with_resources(&tree, font, &setup, &resources())
            .expect("空题注文档必须排版成功")
            .0;

        // —— 兜底文本内容等式：章号 1、图序 1 → `图 1-1`（不带全角空格：题注原文为空）。
        let (_, caption) = block_with_text(&res, "图 1-1")
            .expect("空题注必须以 `图 章-序` 兜底（图至少有一个可落的题注行）");
        assert_eq!(caption.text, "图 1-1", "兜底标签文本必须逐字 == `图 1-1`");
        assert_eq!(
            caption.kind,
            matia_core::layout::BlockKind::Paragraph,
            "兜底题注是正文块（9pt 题注样式）"
        );

        // —— 逐 id 断言唯一：兜底题注 id 与每个正文块的 id 都不同。
        let caption_id = caption.id;
        let mut body_ids: Vec<BlockId> = Vec::new();
        for (_, block) in all_blocks(&res) {
            if std::ptr::eq(block, caption) {
                continue;
            }
            assert_ne!(
                block.id, caption_id,
                "兜底题注块 id {:?} 与正文块（文本={:?}）撞车 → 同一张图会被排两次",
                caption_id, block.text
            );
            body_ids.push(block.id);
        }
        // 文本块 id 空间 = 0..text_total-1（连续、无空洞）；兜底题注在它之后。
        let text_total = numbered_paragraphs(&tree).len() as u32;
        body_ids.sort_by_key(|id| id.0);
        body_ids.dedup();
        assert_eq!(
            body_ids,
            (0..text_total).map(BlockId).collect::<Vec<_>>(),
            "正文块 id 必须是连续的 0..text_total-1（空题注不得造成 id 空洞）"
        );
        assert_eq!(
            caption_id.0, text_total,
            "兜底题注 id 必须紧接文本 id 空间之后（== {text_total}），实得 {}",
            caption_id.0
        );

        // —— 编号派生量与兜底标签同源：空题注节点的标签仍然是 `图 1-1`（numbering 不因
        // 空文本丢标签），修复不得改变这条既有行为。
        let num = layout::numbering(&tree);
        assert_eq!(
            num.labels
                .get(caption_index)
                .and_then(|label| label.as_deref()),
            Some("图 1-1"),
            "空题注节点的编号标签仍是 `图 1-1`（派生量不因空文本消失）"
        );
    }) else {
        return;
    };
}

// ───────────────────────────────────────────────────────────── 判据 3（负控制）

/// 负控制：同一文档换成**非空**题注 → 图片数/页/rect/题注文本/id 契约与改前逐字段相同。
///
/// 期望值是改前实现（`45a1ce7`）的可观测值：题注节点自己占文本 id（第 7 个文本块 →
/// `BlockId(6)`），图从生成块空间拿 id；修复只动"不产块的题注"，本用例必须逐字段不变。
#[test]
fn test_nonempty_caption_document_unchanged() {
    let Some(()) = with_font(|font| {
        let setup = PageSetup::a4_default();
        let (tree, _figure_index, _caption_index) = repro_tree(false);
        let (res, diagnostics) = layout::layout_with_resources(&tree, font, &setup, &resources())
            .expect("非空题注文档必须排版成功");
        assert!(
            diagnostics.is_empty(),
            "夹具只含受支持的节点，不应有诊断：{diagnostics:?}"
        );

        // —— 图片数：恰好 1（非空题注路径改前就是 1，修复不得把它变成 0/2）。
        let all = images(&res);
        assert_eq!(all.len(), 1, "非空题注文档必须恰好 1 条 PageItem::Image");
        let (image_page, image) = all[0];

        // —— 图 rect 与空题注文档**逐字段相同**（同一张图、同样 96dpi 定宽/居中）。
        let (left, width, height) = expected_image_rect(&setup);
        assert_eq!(image.width.milli(), width, "96dpi 定宽");
        assert_eq!(image.height.milli(), height, "等比高");
        assert_eq!(image.left.milli(), left, "水平居中");

        // —— 题注文本：`图 1-1　图说明`（编号 + 全角空格 + 原文）。
        let (caption_page, caption) = block_with_text(&res, "图 1-1\u{3000}图说明")
            .expect("非空题注必须以 `图 章-序　原文` 落成文本块");
        assert_eq!(
            image_page, caption_page,
            "图与题注必须同页（image_page={image_page}, caption_page={caption_page}）"
        );
        assert_eq!(
            caption.top.milli(),
            image.top.milli() + image.height.milli() + setup.body_size.milli() / 2,
            "题注块顶 == 图 rect 底 + 0.5 行（与改前同一内容等式）"
        );

        // —— BlockId 契约（改前可观测值）：非空题注是第 7 个文本块（下标 6），
        // 沿用**自己的文本 id**；后续正文块从 7 连续排下去 —— 修复不得让它们漂移。
        assert_eq!(
            caption.id,
            BlockId(6),
            "非空题注块 id 沿用自己的文本 id（改前 == 6），实得 {:?}",
            caption.id
        );
        let text_total = numbered_paragraphs(&tree).len() as u32;
        assert_eq!(text_total, 12, "非空题注也占一个文本块（11 正文 + 1 题注）");
        let mut ids: Vec<u32> = all_blocks(&res)
            .into_iter()
            .map(|(_, block)| block.id.0)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(
            ids,
            (0..text_total).collect::<Vec<_>>(),
            "文本块 id 必须是连续的 0..{text_total}-1（题注占位、正文不漂移）"
        );
    }) else {
        return;
    };
}
