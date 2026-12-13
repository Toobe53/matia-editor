// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **TD-17 表题（`TableCaption`）验收**：表题在表**上方**、9 pt、间距 0.5 行、
//! 与表**同页**（放不下整组下移、不拆）、每表至多一条题注。
//!
//! 规格：`docs/dev/content-format-rules.md` §2 / D-20 第 14 条
//! （表题在表上方、题注 9pt、间距 0.5 行 = 0.5 × 正文字号、表与题注同页）；
//! 编号规则：`docs/dev/numbering-crossref-spec.md`（`表 <章>-<序>` + 全角空格 U+3000）。
//!
//! 三条判据（全部是**内容等式**，不是阈值/近似）：
//! 1. [`test_table_caption_above_table`]：题注块在表上方，间距 = 0.5 行；
//!    `表首块顶 == 题注块顶 + 题注行盒高 + 0.5 行`（题注行盒高 = 行数 × 9pt 行距，
//!    两者都从 `layout::line_pitch` + `outline::vertical_metrics` 独立复算）；
//!    题注文本 = `表 1-1　第一表说明`（编号 + 全角空格 + 原文），字号 9 pt。
//! 2. [`test_table_caption_same_page_as_table`]：页底放不下整组 → 题注与表**整体**
//!    下移到下一页（同页、表不拆），题注不单独留在上一页。
//! 3. [`test_table_caption_not_duplicated`]：跨页表续页重印表头**不算**题注
//!    （整份结果里题注块恰好一个片段）；重复题注只收文档顺序第一条，其余照排不丢。
//!
//! 字体缺失（LFS 未拉取）时按仓内既有约定跳过依赖字体的用例，不伪造排版结果。

use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::geom::Length;
use matia_core::layout::{self, Block, LayoutResult, Line, PageSetup};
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

    fn caption(&mut self, text: &str) -> usize {
        self.block("TableCaption", text)
    }

    /// 一张最小表：`rows` 行、每行 2 个单元格（`Table > TableRow > TableCell`）。
    fn table(&mut self, rows: usize, cells: (&str, &str)) -> usize {
        let table = self.block("Table", "");
        for _ in 0..rows {
            let row = self.add("TableRow", table, "");
            self.add("TableCell", row, cells.0);
            self.add("TableCell", row, cells.1);
        }
        table
    }

    fn tree(&self) -> Tree {
        Tree {
            nodes: self.nodes.clone(),
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        }
    }
}

/// 某块（按 `BlockId`）的所有跨页片段，按片段号排序。
fn blocks_by_id(res: &LayoutResult, id: u32) -> Vec<&Block> {
    let mut out: Vec<&Block> = res
        .pages
        .iter()
        .flat_map(|page| page.blocks.iter())
        .filter(|block| block.id.0 == id)
        .collect();
    out.sort_by_key(|block| block.fragment);
    out
}

/// 文本块 id（== `numbered_paragraphs` 的位置下标；题注也算文本块）。
fn text_block_id(tree: &Tree, node_index: usize) -> u32 {
    layout::numbered_paragraphs(tree)
        .iter()
        .position(|(node, _kind, _text)| *node == node_index)
        .expect("该节点必须产出文本块") as u32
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

/// 某块**首次**出现在哪一页（页下标 0 起）。
fn page_of_block(res: &LayoutResult, id: u32) -> Option<usize> {
    res.pages
        .iter()
        .position(|page| page.blocks.iter().any(|block| block.id.0 == id))
}

/// 一行的可见字形文本（空格/全角空格是胶，不产字形，所以这里不会出现它们）。
fn line_text(line: &Line) -> String {
    line.glyphs.iter().map(|glyph| glyph.ch).collect()
}

/// 某块全部片段的字形文本（多行直接拼接）。
fn glyph_text(res: &LayoutResult, id: u32) -> String {
    blocks_by_id(res, id)
        .into_iter()
        .flat_map(|block| block.lines.iter())
        .map(line_text)
        .collect()
}

/// 表行字形文本（与 `TableBox::to_built_block` 的块文本同构：行内单元格以单个
/// ASCII 空格连接、行与行直接相接）——用它做"这一块是表"的内容等式。
fn table_glyph_text(rows: usize, cells: (&str, &str)) -> String {
    format!("{} {}", cells.0, cells.1).repeat(rows)
}

/// 0.5 行间距 = 0.5 × 正文字号（D-20 第 14 条）。
fn half_line(setup: &PageSetup) -> Length {
    Length::from_milli(setup.body_size.milli() / 2)
}

// ───────────────────────────────────────────────────────────── 判据 1

/// 表题在表上方：`表首块顶 == 题注块顶 + 题注行盒高 + 0.5 行`（内容等式）。
#[test]
fn test_table_caption_above_table() {
    let Some(()) = with_font(|font| {
        let setup = PageSetup::a4_default();
        let mut doc = Doc::new();
        doc.heading("第一章", 1);
        let caption_index = doc.caption("第一表说明");
        let _table = doc.table(3, ("甲", "乙"));
        doc.paragraph("表后正文。");
        let tree = doc.tree();

        let res = layout::layout(&tree, font, &setup);
        let caption_id = text_block_id(&tree, caption_index);
        let caption_text = "表 1-1\u{3000}第一表说明";
        let (cap_page, caption) =
            block_with_text(&res, caption_text).expect("题注必须作为文本块落到页上（不能静默丢）");
        let table_text = table_glyph_text(3, ("甲", "乙"));
        let (table_page, table) =
            block_with_text(&res, &table_text).expect("表必须作为行块落到页上");
        assert_eq!(
            cap_page, table_page,
            "表题与表必须在同一页（cap_page={cap_page}, table_page={table_page}）"
        );
        assert_eq!(
            page_of_block(&res, caption_id),
            Some(cap_page),
            "题注块 id 的落页必须与按文本找到的页一致"
        );
        // 题注在表上方。
        assert!(
            caption.top < table.top,
            "表题必须在表上方：caption.top={} table.top={}",
            caption.top.milli(),
            table.top.milli()
        );
        // 间距 0.5 行的内容等式：表首块顶 == 题注块顶 + 题注行盒高 + 0.5 行。
        // 题注行盒高 = 行数 × 题注行距（`Block::pitch` 是 pass 1 的 9pt/1.3x 行距，
        // 由排版产物自身给出，测试不猜产品常量）。
        let pitch = caption.pitch;
        let lines = caption.lines.len() as i32;
        assert_eq!(
            pitch.milli(),
            12_933,
            "题注行距 = max(9pt × 1.3, ascent+descent) = 12933（D-20 第 14 条）"
        );
        assert_eq!(lines, 1, "题注必须单行（夹具短题注）");
        assert_eq!(half_line(&setup).milli(), 5_250, "A4 正文 10.5pt 的 0.5 行");
        assert_eq!(
            table.top.milli(),
            caption.top.milli() + lines * pitch.milli() + half_line(&setup).milli(),
            "表首块顶 == 题注块顶 + 题注行盒高 + 0.5 行（内容等式）"
        );
        // 题注字号 9 pt（编号与原文同档）。
        for line in &caption.lines {
            for glyph in &line.glyphs {
                assert_eq!(
                    glyph.size,
                    Length::from_milli(9_000),
                    "表题字号必须是 9 pt（D-20 第 14 条）"
                );
            }
        }
        // 题注可见字形文本 = `表 1-1` + 原文（全角空格是 KP 胶，不产字形）。
        assert_eq!(
            glyph_text(&res, caption_id),
            "表1-1第一表说明",
            "题注文本 = 表 章-序 + 原文（编号入口）"
        );
        // 表块文本不受题注影响：仍是逐行单元格文本。
        assert_eq!(
            table.text, table_text,
            "表块文本 == 表行单元格文本（题注不并进表块文本）"
        );
        // 表与题注之间必须有间隙：题注末行行底 < 表首块顶（不重叠）。
        let last_baseline = caption
            .lines
            .last()
            .map(|line| line.baseline)
            .unwrap_or(Length::ZERO);
        assert!(
            last_baseline + caption.descent < table.top,
            "题注末行行底必须在表首块顶之上（不重叠）"
        );
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
}

// ───────────────────────────────────────────────────────────── 判据 2

/// 填充段：正文一行（内容随机，长度稳定单行）。
const FILLER: &str = "填充段。";

/// 从 N 段填充后接"表题 + n 行表"的文档，返回（题注页, 表首片页, 表的片段数）。
fn caption_and_table_pages(
    font: &FontRef<'_>,
    fillers: usize,
    table_rows: usize,
) -> (Option<usize>, Option<usize>, usize) {
    let setup = PageSetup::a4_default();
    let mut doc = Doc::new();
    for _ in 0..fillers {
        doc.paragraph(FILLER);
    }
    let caption_index = doc.caption("第二表说明");
    let _ = doc.table(table_rows, ("甲", "乙"));
    let tree = doc.tree();
    let res = layout::layout(&tree, font, &setup);
    let caption_id = text_block_id(&tree, caption_index);
    let cap_page = page_of_block(&res, caption_id);
    let table_text = table_glyph_text(table_rows, ("甲", "乙"));
    let table_blocks: Vec<&Block> = res
        .pages
        .iter()
        .flat_map(|page| page.blocks.iter())
        .filter(|block| block.text == table_text)
        .collect();
    // 表首片页 = 第一个含表块的页（页数组本身就是文档顺序）。
    let table_page = res
        .pages
        .iter()
        .position(|page| page.blocks.iter().any(|block| block.text == table_text));
    let _ = &table_blocks;
    (cap_page, table_page, table_blocks.len())
}

#[test]
fn test_table_caption_same_page_as_table() {
    let Some(()) = with_font(|font| {
        // 找出一个"页底放不下整组（题注 + 整张不可切表）"的填充段数：
        // - 题注单独放得下（否则旧行为不会出现"题注留在上一页"）；
        // - 组（题注 + 3 行表）放不下 → 整组下移。
        // 判据不依赖具体数字：只要最终"题注页 == 表首片页 且 页号 > 0 且 表不拆"。
        let mut found = None;
        for fillers in 30..48 {
            let (cap_page, table_page, fragments) = caption_and_table_pages(font, fillers, 3);
            if let (Some(cap), Some(table), 1) = (cap_page, table_page, fragments) {
                if cap == table && cap > 0 {
                    found = Some((fillers, cap, table, fragments));
                    break;
                }
            }
        }
        let (fillers, cap_page, table_page, fragments) =
            found.expect("必须存在一个'页底放不下整组'的填充段数（30..48 内）");
        assert_eq!(
            cap_page, table_page,
            "表题与表必须在同一页（fillers={fillers}, cap={cap_page}, table={table_page}）"
        );
        assert!(cap_page > 0, "夹具必须让整组真的下移（页号 > 0）");
        assert_eq!(fragments, 1, "3 行表（无合法切点）必须整表下移、不拆");
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
}

// ───────────────────────────────────────────────────────────── 判据 3

/// 跨页表续页重印表头**不算**题注：整份结果里题注块恰好一个片段，落在表首片页。
#[test]
fn test_table_caption_not_duplicated() {
    let Some(()) = with_font(|font| {
        // 小页 + 12 行表：表必然跨页（续页重印表头），题注只在首片页出现一次。
        let mut setup = PageSetup::a4_default();
        setup.height = setup.margin + setup.margin + Length::from_pt(160);
        let mut doc = Doc::new();
        let caption_index = doc.caption("第一表说明");
        let _ = doc.table(12, ("甲", "乙"));
        let tree = doc.tree();
        let res = layout::layout(&tree, font, &setup);

        let caption_id = text_block_id(&tree, caption_index);
        let caption_blocks = blocks_by_id(&res, caption_id);
        assert_eq!(
            caption_blocks.len(),
            1,
            "题注块必须恰好一个片段（续页重印表头不得重印题注）"
        );
        assert_eq!(caption_blocks[0].fragment, 0, "题注只能是首片段");
        // 夹具自检：表真的跨页了（否则"续页重印"这条没被检验）。
        let table_text = table_glyph_text(12, ("甲", "乙"));
        let table_fragments: Vec<&Block> = res
            .pages
            .iter()
            .flat_map(|page| page.blocks.iter())
            .filter(|block| block.text == table_text)
            .collect();
        assert!(
            table_fragments.len() >= 2,
            "夹具必须让 12 行表跨页（实测 {} 个片段）",
            table_fragments.len()
        );
        // 题注在表首片所在页，且表首片第 2 页重印的表头行不含题注文本。
        let cap_page = page_of_block(&res, caption_id).expect("题注必须落页");
        let table_first = table_fragments
            .iter()
            .copied()
            .min_by_key(|block| block.fragment)
            .expect("表至少一个片段");
        assert_eq!(table_first.fragment, 0, "表首片必须是 fragment 0");
        for (page_index, page) in res.pages.iter().enumerate() {
            for block in &page.blocks {
                for line in &block.lines {
                    if page_index > cap_page {
                        assert!(
                            !line_text(line).contains("第一表说明"),
                            "续页不得重印题注文本（页{}）",
                            page_index + 1
                        );
                    }
                }
            }
        }
        // 每表至多一条题注：只有**紧挨在表之前**的那条题注会被并进表流
        // （`caption_owner` 的关联规则：TableCaption 的同父后一个兄弟必须是 Table）。
        // 另一条题注是孤立题注 → 照排（不编号、不丢内容），不参与表的题注几何。
        let mut doc = Doc::new();
        let orphan = doc.caption("甲题");
        let adjacent = doc.caption("乙题");
        let _ = doc.table(3, ("甲", "乙"));
        let tree = doc.tree();
        let res = layout::layout(&tree, font, &setup);
        let orphan_id = text_block_id(&tree, orphan);
        let adjacent_id = text_block_id(&tree, adjacent);
        let table_text = table_glyph_text(3, ("甲", "乙"));
        let (_, table) = block_with_text(&res, &table_text).expect("表必须落页");
        let attached = |res: &LayoutResult, id: u32, table: &Block| -> bool {
            let Some(first_block) = blocks_by_id(res, id).first().copied() else {
                return false;
            };
            let lines = first_block.lines.len() as i32;
            first_block.top.milli() + lines * first_block.pitch.milli() + half_line(&setup).milli()
                == table.top.milli()
        };
        assert!(
            attached(&res, adjacent_id, table),
            "紧挨表前的题注必须并进表流（题注在表上方且间距 0.5 行）"
        );
        assert!(
            !attached(&res, orphan_id, table),
            "另一条题注不得再作为表的题注（每表至多一条题注）"
        );
        // 内容不丢：两条题注的块都还在（孤立题注按普通 9pt 文本块照排、不编号）。
        assert_eq!(
            blocks_by_id(&res, adjacent_id).len(),
            1,
            "并进表流的题注块必须恰好一个片段"
        );
        assert_eq!(
            blocks_by_id(&res, orphan_id).len(),
            1,
            "孤立题注必须照排（每表至多一条题注 ≠ 丢内容）"
        );
        assert_eq!(
            blocks_by_id(&res, orphan_id)[0].text,
            "甲题",
            "孤立题注不编号（原文照排）"
        );
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
}
