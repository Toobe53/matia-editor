// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **T-016 注区 v1** 验收（`docs/dev/work-split.md` T-016 行 / `content-format-rules.md` §1）。
//!
//! 判据全部是**内容等式**（从文档树手算期望，与排版产物逐项比较），不是阈值：
//!
//! 1. 同页：每页的引用编号序列 == 该页注文编号序列（引用与注文必须同一页）；
//! 2. 回退：注文多到本页放不下时，正文末行被退回下一页（与"无注文控制文档"逐页比较）；
//! 3. 编号：每页引用编号 == 1..k（跨页重新从 1 开始），注文编号同样；
//! 4. 注区高：逐页 `末行基线 + descent − top <= content_height / 3` 且 > 0；
//! 5. 零行为：无脚注文档的 `pages` / `glyph_count` 与改前钉死值逐项相等。
//!
//! # 公开可观测形态（T-016 契约，见 `layout::FOOTNOTE_AREA_ID`）
//!
//! - 正文里的引用 = 同一 `Block` 里紧跟正文行的**上标行**：字号 = 正文 0.6×（6300）、
//!   基线 = 正文行基线 − 正文 0.35×（3675）。渲染器只读 `Line::baseline`，所以
//!   PDF/HTML/SVG 三渲染器零改动就能画出上标；文本层也能检索到编号。
//! - 页底注区 = `Page::blocks` 末尾一个 `id == FOOTNOTE_AREA_ID` 的 `Block`，
//!   `fragment` = 该页在输出里的页下标；行首是编号（9pt = 9000 milli），
//!   随后是注文（9pt、1.3× 行距、左对齐）。
//!
//! # v1 节点约定（T-016 输入）
//!
//! - `Footnote` = 注文节点（`text` 是注文内容），放在正文块**同级**（不进正文流）；
//! - `FootnoteRef` = 行内引用节点（`text` 为空），按文档顺序与 `Footnote` 1:1 配对；
//!   它必须是某个文本块的**直接子节点**，行内文本用非排版节点（本测试用 `Span`）
//!   表达，排版把编号插在该子节点出现的位置上。
//!
//! 跑：`cargo test -p matia-core --test footnotes`
//!
//! 字体缺失时整组跳过（CI 会拉字体），与既有测试同约定。

use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::geom::Length;
use matia_core::layout::{
    self, layout_blocks, Block, BlockKind, LayoutResult, Line, PageSetup, FOOTNOTE_AREA_ID,
};
use skrifa::FontRef;

/// 正文 10.5pt = 10500 milli；上标 0.6× = 6300；抬升 0.35× = 3675；注文 9pt = 9000。
const BODY_SIZE: i32 = 10_500;
const SUP_SIZE: i32 = 6_300;
const NOTE_SIZE: i32 = 9_000;
const SUP_RAISE: i32 = 3_675;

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

fn font_bytes() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    ))
    .unwrap_or_default()
}

fn with_font<T>(f: impl FnOnce(&FontRef<'_>) -> T) -> Option<T> {
    let bytes = font_bytes();
    if bytes.is_empty() {
        return None;
    }
    let font = FontRef::new(&bytes).ok()?;
    Some(f(&font))
}

/// 版心高可调的小 A4（页宽/边距保持默认，正文约 12 行/页）。
fn setup_with_content_pt(content_pt: i32) -> PageSetup {
    let mut s = PageSetup::a4_default();
    s.height = s.margin + s.margin + Length::from_pt(content_pt);
    s
}

/// 文档构造器：`Document > Section`，段落与注文都是 Section 的直接子节点。
struct Builder {
    nodes: Vec<Node>,
    next_id: usize,
}

impl Builder {
    fn new() -> Self {
        Self {
            nodes: vec![
                node("doc-0001", "Document", None, ""),
                node("sec-0002", "Section", Some(0), ""),
            ],
            next_id: 3,
        }
    }

    fn id(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}-{:04}", self.next_id);
        self.next_id += 1;
        id
    }

    /// 加一段（自身 `text` 为空，文本与引用按 `parts` 顺序成为直接子节点）。
    ///
    /// 行内文本用 `Span`：它不是排版节点（`is_layout_candidate` 只认四类），
    /// 因此不会像 `Text` 子节点那样自己再产出一个块。
    fn paragraph(&mut self, parts: &[Option<&str>]) -> usize {
        let id = self.id("par");
        let index = self.nodes.len();
        self.nodes.push(node(&id, "Paragraph", Some(1), ""));
        for part in parts {
            match part {
                Some(text) => {
                    let child_id = self.id("span");
                    self.nodes.push(node(&child_id, "Span", Some(index), text));
                }
                None => {
                    let child_id = self.id("ref");
                    self.nodes
                        .push(node(&child_id, "FootnoteRef", Some(index), ""));
                }
            }
        }
        index
    }

    /// 加一段单节点文本（自身 `text` 非空）：引用（若有）追加在段末。
    fn plain(&mut self, text: &str, refs: usize) -> usize {
        let id = self.id("par");
        let index = self.nodes.len();
        self.nodes.push(node(&id, "Paragraph", Some(1), text));
        for _ in 0..refs {
            let child_id = self.id("ref");
            self.nodes
                .push(node(&child_id, "FootnoteRef", Some(index), ""));
        }
        index
    }

    /// 加一条注文（Section 的直接子节点：不进任何正文块的文本聚合）。
    fn note(&mut self, text: &str) -> usize {
        let id = self.id("fn");
        let index = self.nodes.len();
        self.nodes.push(node(&id, "Footnote", Some(1), text));
        index
    }

    fn tree(self) -> Tree {
        Tree {
            nodes: self.nodes,
            format_version: 4,
        }
    }
}

// ─────────────────────────────────────────────── 公开产物的内容读取

fn line_text(line: &Line) -> String {
    line.glyphs.iter().map(|g| g.ch).collect()
}

/// 一行是否上标引用行（整行字号都是 6300）。
fn is_superscript(line: &Line) -> bool {
    !line.glyphs.is_empty() && line.glyphs.iter().all(|g| g.size.milli() == SUP_SIZE)
}

/// 上标行里的编号序列：按 x 的连续性分组（一个编号的多位数字连续、字距 = advance）。
fn superscript_numbers(line: &Line) -> Vec<i32> {
    let mut numbers = Vec::new();
    let mut value = 0i32;
    let mut previous_end: Option<Length> = None;
    for glyph in &line.glyphs {
        let boundary = match previous_end {
            Some(end) => glyph.x > end,
            None => true,
        };
        let digit = match glyph.ch.to_digit(10) {
            Some(digit) => digit as i32,
            None => continue,
        };
        if boundary {
            if previous_end.is_some() {
                numbers.push(value);
            }
            value = 0;
        }
        value = value.saturating_mul(10).saturating_add(digit);
        previous_end = Some(glyph.x + glyph.advance);
    }
    if previous_end.is_some() {
        numbers.push(value);
    }
    numbers
}

/// 注文行首的编号（行首连续 ASCII 数字）。
fn leading_number(line: &Line) -> Option<i32> {
    let mut value = 0i32;
    let mut digits = 0usize;
    for glyph in &line.glyphs {
        match glyph.ch.to_digit(10) {
            Some(digit) => {
                value = value.saturating_mul(10).saturating_add(digit as i32);
                digits += 1;
            }
            None => break,
        }
    }
    if digits == 0 {
        None
    } else {
        Some(value)
    }
}

/// 页底注区块（没有注文返回 `None`）。
fn note_block(res: &LayoutResult, page: usize) -> Option<&Block> {
    res.pages
        .get(page)?
        .blocks
        .iter()
        .find(|block| block.id == FOOTNOTE_AREA_ID)
}

/// 逐页：正文引用编号序列（页内阅读顺序：块序 → 行序 → 行内 x 序）。
fn ref_numbers_per_page(res: &LayoutResult) -> Vec<Vec<i32>> {
    res.pages
        .iter()
        .map(|page| {
            let mut numbers = Vec::new();
            for block in page.blocks.iter().filter(|b| b.id != FOOTNOTE_AREA_ID) {
                for line in block.lines.iter().filter(|l| is_superscript(l)) {
                    numbers.extend(superscript_numbers(line));
                }
            }
            numbers
        })
        .collect()
}

/// 逐页：注文编号序列（注区块行序的行首编号）。
fn note_numbers_per_page(res: &LayoutResult) -> Vec<Vec<i32>> {
    (0..res.pages.len())
        .map(|page| match note_block(res, page) {
            Some(block) => block.lines.iter().filter_map(leading_number).collect(),
            None => Vec::new(),
        })
        .collect()
}

/// 注区高度 = 末行基线 + 注文 descent − 注区块 top（页内坐标，与 `Block::top` 同系）。
fn note_area_height(block: &Block) -> Length {
    let last_baseline = block
        .lines
        .last()
        .map(|line| line.baseline)
        .unwrap_or(block.top);
    last_baseline + block.descent - block.top
}

/// 一个块在排版结果里的所有片段（按片段号排序）。
fn fragments_of(res: &LayoutResult, id: u32) -> Vec<&Block> {
    let mut out: Vec<&Block> = res
        .pages
        .iter()
        .flat_map(|page| page.blocks.iter())
        .filter(|block| block.id.0 == id)
        .collect();
    out.sort_by_key(|block| block.fragment);
    out
}

/// 某块**最后一行**落在第几页（页下标 0 起；找不到返回 `None`）。
fn last_line_page(res: &LayoutResult, id: u32) -> Option<usize> {
    for (page_index, page) in res.pages.iter().enumerate().rev() {
        if page
            .blocks
            .iter()
            .any(|block| block.id.0 == id && !block.lines.is_empty())
        {
            return Some(page_index);
        }
    }
    None
}

// ─────────────────────────────────────────────── 段内文本生成

/// 恰好排 `lines` 行的纯汉字正文（版心宽 453.544pt / 10.5pt = 43 字/行）。
///
/// 末行故意短 3 个字（40 字）：两条引用的预留槽（各 3507 毫点）加在段末，
/// 40×10.5pt + 2×3.507pt 仍小于版心宽 —— 于是**有无引用都排 11 行**，
/// 回退只能由注区高度触发（正是本测试要证明的事）。
fn han_text(lines: usize) -> String {
    "填".repeat(lines * 43 - 3)
}

// ─────────────────────────────────────────────── 1. 引用与注文同页

/// 2 页文档：第 0 页 2 个引用（同一行）、第 1 页 1 个引用。
fn two_page_tree() -> Tree {
    let mut b = Builder::new();
    b.plain("第一段填充正文，用来占掉版面的一部分空间。", 0);
    // 同一行里两个引用 → 本页编号 1、2
    b.paragraph(&[
        Some("引用甲"),
        None,
        Some("与乙"),
        None,
        Some("都在这一行。"),
    ]);
    b.note("注文甲：这是第一条脚注。");
    b.note("注文乙：这是第二条脚注。");
    b.plain("第二段填充正文，把带引用的段落推到下一页。", 0);
    b.paragraph(&[Some("第三页引用丙"), None]);
    b.note("注文丙：这是第三条脚注。");
    b.tree()
}

#[test]
fn test_footnote_same_page() {
    let Some(()) = with_font(|font| {
        let tree = two_page_tree();
        let setup = setup_with_content_pt(120);
        let res = layout::layout(&tree, font, &setup);
        // 内容等式：固定夹具必须恰好 2 页（否则下面的逐页断言没有意义）。
        assert_eq!(res.pages.len(), 2, "固定夹具应排 2 页");
        let refs = ref_numbers_per_page(&res);
        let notes = note_numbers_per_page(&res);
        // 引用与注文必须同页：逐页编号序列相等。
        assert_eq!(
            refs, notes,
            "每一页的引用编号必须等于该页注文编号（引用与注文同页），实际 refs={refs:?} notes={notes:?}"
        );
        // 具体内容：第 0 页 [1,2]、第 1 页 [1]（每页重编号）
        assert_eq!(refs, vec![vec![1, 2], vec![1]], "每页引用编号");
        // 引用所在页 == 注文所在页（逐页存在性）
        for (page, numbers) in refs.iter().enumerate() {
            if numbers.is_empty() {
                assert!(
                    note_block(&res, page).is_none(),
                    "第 {page} 页没有引用就不该有注区"
                );
            } else {
                let block = note_block(&res, page)
                    .unwrap_or_else(|| panic!("第 {page} 页有引用却没有注区"));
                assert_eq!(
                    block.fragment as usize, page,
                    "注区块的 fragment 必须是所在页下标"
                );
                assert_eq!(
                    block.lines.len(),
                    numbers.len(),
                    "每条注一行（本夹具注文都不换行）"
                );
            }
        }
        // 注文内容相等：编号 + 注文原文逐字比较（第 0 页甲/乙，第 1 页丙）。
        let page0 = note_block(&res, 0).expect("第 0 页注区");
        let expected0 = vec![
            "1注文甲：这是第一条脚注。".to_string(),
            "2注文乙：这是第二条脚注。".to_string(),
        ];
        let got0: Vec<String> = page0.lines.iter().map(line_text).collect();
        assert_eq!(got0, expected0, "第 0 页注文内容");
        let page1 = note_block(&res, 1).expect("第 1 页注区");
        let expected1 = vec!["1注文丙：这是第三条脚注。".to_string()];
        let got1: Vec<String> = page1.lines.iter().map(line_text).collect();
        assert_eq!(got1, expected1, "第 1 页注文内容");
    }) else {
        return;
    };
}

// ─────────────────────────────────────────────── 2. 注区放不下 → 正文末行回退

/// 控制文档：同样正文、不带引用/注文的 11 行段落。
fn rollback_tree(with_notes: bool) -> Tree {
    let mut b = Builder::new();
    if with_notes {
        b.plain(&han_text(11), 2);
        b.note("注文甲：第一条脚注。");
        b.note("注文乙：第二条脚注。");
    } else {
        b.plain(&han_text(11), 0);
    }
    b.tree()
}

#[test]
fn test_footnote_rollback_when_notes_overflow() {
    let Some(()) = with_font(|font| {
        let setup = setup_with_content_pt(200);
        let control = layout::layout(&rollback_tree(false), font, &setup);
        let with_notes = layout::layout(&rollback_tree(true), font, &setup);
        // 控制文档：11 行正文独占第 0 页（页数 1）。
        assert_eq!(control.pages.len(), 1, "控制文档应 1 页");
        let control_frag = fragments_of(&control, 0);
        assert_eq!(control_frag.len(), 1, "控制文档的正文块不跨页");
        assert_eq!(control_frag[0].lines.len(), 11, "控制文档 11 行在第 0 页");
        // 带注文文档：注区放不下 → 正文末行被退回下一页（页数 2、第 0 页只剩 9 行）。
        assert_eq!(with_notes.pages.len(), 2, "带注文文档应因回退变成 2 页");
        let frags = fragments_of(&with_notes, 0);
        assert_eq!(frags.len(), 2, "正文块应被分页（回退的末行落到第 1 页）");
        assert_eq!(frags[0].fragment, 0);
        assert_eq!(frags[1].fragment, 1);
        assert_eq!(
            frags[0].lines.len(),
            9,
            "第 0 页正文 = 9 行：注区（2 条注 = 25866 毫点）放不下 → 末 2 行回退"
        );
        // 第 1 页正文 = 第 10、11 行 + 两条引用所在的上标行。
        let page1_body: Vec<&Line> = frags[1]
            .lines
            .iter()
            .filter(|l| !is_superscript(l))
            .collect();
        assert_eq!(page1_body.len(), 2, "第 1 页正文应 2 行");
        assert_eq!(
            frags[1].lines.iter().filter(|l| is_superscript(l)).count(),
            1,
            "第 1 页有 1 条上标行（两条引用在同一行）"
        );
        // 末行页号确实变了：控制文档最后一行在第 0 页，带注文文档最后一行在第 1 页。
        assert_eq!(
            last_line_page(&control, 0),
            Some(0),
            "控制文档末行在第 0 页"
        );
        assert_eq!(
            last_line_page(&with_notes, 0),
            Some(1),
            "反向约束：带注文文档的正文末行必须被退到第 1 页"
        );
        // 注区不越界：注区高 ≤ 版心高/3；注文与引用同页。
        let refs = ref_numbers_per_page(&with_notes);
        let notes = note_numbers_per_page(&with_notes);
        assert_eq!(refs, notes, "回退后引用与注文仍必须同页");
        assert_eq!(refs, vec![Vec::new(), vec![1, 2]], "引用编号逐页内容");
        let block = note_block(&with_notes, 1).expect("第 1 页必须有注区");
        let height = note_area_height(block);
        let cap = Length::from_milli(setup.content_height().milli() / 3);
        assert!(
            height <= cap,
            "注区高 {} 超过版心高/3 = {}",
            height.milli(),
            cap.milli()
        );
        assert!(height > Length::ZERO, "有注文的页注区高必须 > 0");
    }) else {
        return;
    };
}

// ─────────────────────────────────────────────── 3. 每页重编号（1..k 连续）

#[test]
fn test_footnote_numbers_contiguous_per_page() {
    let Some(()) = with_font(|font| {
        let tree = two_page_tree();
        let setup = setup_with_content_pt(120);
        let res = layout::layout(&tree, font, &setup);
        let refs = ref_numbers_per_page(&res);
        let notes = note_numbers_per_page(&res);
        // 逐页内容等式：页内编号必须恰好是 1..k（不是抽样、不是"非空"）。
        for (page, numbers) in refs.iter().enumerate() {
            let expected: Vec<i32> = (1..=numbers.len() as i32).collect();
            assert_eq!(
                *numbers, expected,
                "第 {page} 页引用编号必须是 1..k（每页重编号）"
            );
        }
        for (page, numbers) in notes.iter().enumerate() {
            let expected: Vec<i32> = (1..=numbers.len() as i32).collect();
            assert_eq!(
                *numbers, expected,
                "第 {page} 页注文编号必须是 1..k，且与引用编号一致"
            );
        }
        // 跨页重新从 1 开始：两页都有引用时，第 1 页的第一个编号必须又是 1。
        assert_eq!(refs.len(), 2, "固定夹具 2 页");
        assert_eq!(refs[0].first(), Some(&1));
        assert_eq!(refs[1].first(), Some(&1), "跨页必须重新从 1 开始");
        // 上标行本身的几何：字号 = 正文 0.6×、基线 = 正文行基线 − 正文 0.35×。
        let mut checked = 0usize;
        for page in &res.pages {
            for block in page.blocks.iter().filter(|b| b.id != FOOTNOTE_AREA_ID) {
                for (index, line) in block.lines.iter().enumerate() {
                    if !is_superscript(line) {
                        continue;
                    }
                    let body = block
                        .lines
                        .get(index.wrapping_sub(1))
                        .expect("上标行必须紧跟在正文行之后");
                    assert_eq!(
                        line.baseline,
                        body.baseline - Length::from_milli(SUP_RAISE),
                        "上标基线必须比正文行高 0.35× 正文字号"
                    );
                    for glyph in &line.glyphs {
                        assert_eq!(glyph.size.milli(), SUP_SIZE, "上标字号必须是正文 0.6×");
                        assert_eq!(glyph.baseline, line.baseline, "上标字形基线必须同行");
                    }
                    checked += 1;
                }
            }
        }
        assert_eq!(
            checked, 2,
            "固定夹具恰好 2 条上标行（第 0 页 1 行 2 个编号、第 1 页 1 行）"
        );
    }) else {
        return;
    };
}

// ─────────────────────────────────────────────── 4. 注区高 ≤ 版心高/3

#[test]
fn test_note_area_height_within_limit() {
    let Some(()) = with_font(|font| {
        let setup = setup_with_content_pt(200);
        let res = layout::layout(&rollback_tree(true), font, &setup);
        let cap = Length::from_milli(setup.content_height().milli() / 3);
        let mut pages_with_notes = 0usize;
        for page in 0..res.pages.len() {
            match note_block(&res, page) {
                None => {
                    assert!(
                        ref_numbers_per_page(&res)[page].is_empty(),
                        "第 {page} 页没有注区就不该有引用"
                    );
                }
                Some(block) => {
                    pages_with_notes += 1;
                    let height = note_area_height(block);
                    assert!(
                        height <= cap,
                        "第 {page} 页注区高 {} > 版心高/3 = {}",
                        height.milli(),
                        cap.milli()
                    );
                    assert!(height > Length::ZERO, "注区高必须 > 0");
                    // 注区不压正文：top ≥ 本页最后一个正文块的末行行底。
                    let body_bottom = res.pages[page]
                        .blocks
                        .iter()
                        .filter(|b| b.id != FOOTNOTE_AREA_ID)
                        .filter_map(|b| b.lines.last().map(|l| l.baseline + b.descent))
                        .max();
                    if let Some(bottom) = body_bottom {
                        assert!(
                            block.top >= bottom,
                            "注区 top {} 压到了正文行底 {}",
                            block.top.milli(),
                            bottom.milli()
                        );
                    }
                    // 注文字号/行距（T-060 §1）：9pt、1.3×（实测行距 = max(1.3×字号, 墨迹高)）。
                    for line in &block.lines {
                        for glyph in &line.glyphs {
                            assert_eq!(glyph.size.milli(), NOTE_SIZE, "注文字号必须是 9pt");
                        }
                    }
                    assert_eq!(
                        block.ascent + block.descent,
                        block.pitch,
                        "9pt 行距 = 墨迹高兜底"
                    );
                    // 每条注 = 1 段（本夹具注文都 1 行）；行距固定 → 相邻注行基线差 == pitch。
                    for pair in block.lines.windows(2) {
                        assert_eq!(
                            pair[1].baseline - pair[0].baseline,
                            block.pitch,
                            "注文行距必须等于 9pt 行距（1.3× 兜底墨迹）"
                        );
                    }
                }
            }
        }
        assert_eq!(pages_with_notes, 1, "固定夹具的注文只在第 1 页");
    }) else {
        return;
    };
}

// ─────────────────────────────────────────────── 5. 无脚注文档零变化

/// 无脚注文档：`layout(tree)` 与 `layout_blocks(paragraphs_from_text)` 必须逐字段相同。
#[test]
fn test_no_footnote_document_unchanged() {
    let Some(()) = with_font(|font| {
        let sample = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/sample/lesson-3p.txt"
        ))
        .expect("样张缺失");
        let blocks = layout::paragraphs_from_text(&sample);
        let setup = PageSetup::a4_default();
        let from_blocks = layout_blocks(&blocks, font, &setup);
        // T-072 有意基线变更：编号默认启用后每个一级标题多一个编号字形（`1`；
        // 全角空格 U+3000 是 KP 胶、不产字形）→ lesson-3p 的 4843 变 4844。
        assert_eq!(from_blocks.pages.len(), 3, "样张页数");
        assert_eq!(
            from_blocks.glyph_count, 4_844,
            "样张字形总数（4843 + T-072 的 1 个标题编号字形）"
        );
        // 新入口（语义树）与旧入口（段落序列）逐字段相等：树里每段 text 都非空，
        // `paragraphs_indexed` 的块序列与 `paragraphs_from_text` 完全一致。
        let mut nodes = vec![
            node("doc-0001", "Document", None, ""),
            node("sec-0002", "Section", Some(0), ""),
        ];
        for (index, (kind, text)) in blocks.iter().enumerate() {
            let heading = *kind == BlockKind::Heading1;
            let mut n = node(
                &format!("p-{:04}", index),
                if heading { "Heading" } else { "Paragraph" },
                Some(1),
                text,
            );
            n.props.heading_level = if heading { Some(1) } else { None };
            nodes.push(n);
        }
        let tree = Tree {
            nodes,
            format_version: 4,
        };
        let from_tree = layout::layout(&tree, font, &setup);
        assert_eq!(
            from_tree.pages, from_blocks.pages,
            "无脚注文档：语义树排版与段落序列排版必须逐页逐字段相同"
        );
        assert_eq!(from_tree.glyph_count, from_blocks.glyph_count);
        // 无脚注文档绝不产注区块。
        assert!(
            from_tree
                .pages
                .iter()
                .all(|page| page.blocks.iter().all(|block| block.id != FOOTNOTE_AREA_ID)),
            "无引用文档不得产注区块"
        );
        // 只有注文节点、没有引用（B1 压力书的形状）：注文必须完全不影响版面。
        let with_orphan_notes = Tree {
            nodes: vec![
                node("doc-0001", "Document", None, ""),
                node("sec-0002", "Section", Some(0), ""),
                node("par-0003", "Paragraph", Some(1), "一段普通正文，没有引用。"),
                node(
                    "fn-0004",
                    "Footnote",
                    Some(1),
                    "一条没有被引用的注文，不应进版面。",
                ),
            ],
            format_version: 4,
        };
        let plain = Tree {
            nodes: vec![
                node("doc-0001", "Document", None, ""),
                node("sec-0002", "Section", Some(0), ""),
                node("par-0003", "Paragraph", Some(1), "一段普通正文，没有引用。"),
            ],
            format_version: 4,
        };
        let orphan = layout::layout(&with_orphan_notes, font, &setup);
        let plain_res = layout::layout(&plain, font, &setup);
        assert_eq!(
            orphan.pages, plain_res.pages,
            "孤立注文节点（无 FootnoteRef）不得改变任何一页"
        );
        assert_eq!(orphan.glyph_count, plain_res.glyph_count);
    }) else {
        return;
    };
}

/// 反空转：夹具的两页文档确实有引用（防止上面的断言在空结果上"通过"）。
#[test]
fn test_fixture_is_not_vacuous() {
    let Some(()) = with_font(|font| {
        let res = layout::layout(&two_page_tree(), font, &setup_with_content_pt(120));
        let refs = ref_numbers_per_page(&res);
        let total: usize = refs.iter().map(Vec::len).sum();
        assert_eq!(total, 3, "两页夹具必须有恰好 3 个引用");
        assert_eq!(
            res.pages.iter().filter(|p| !p.blocks.is_empty()).count(),
            2,
            "两页夹具必须有 2 个非空页"
        );
        assert_eq!(BODY_SIZE, 10_500, "正文 10.5pt 的定点值");
    }) else {
        return;
    };
}

/// 看门狗（可选判据）：60 条脚注的文档必须在 5s 内排完（终止性 + 无二次复杂度爆炸）。
///
/// 反向约束的撤回是"每次调用最多撤回本页行数 − 1 行、撤完必然换页"，页面数
/// ≤ 总行数 + 1，所以总步数是 `O(总行数 + 换页次数)`；这条测试把该结论钉成
/// 一个宽松但真实的墙钟上界（5s 比实测大两个数量级，不是性能阈值断言）。
#[test]
fn test_many_footnotes_under_watchdog() {
    let Some(()) = with_font(|font| {
        let mut b = Builder::new();
        // 20 段正文、每段 3 条引用 = 60 条脚注（每条注 1 行）。
        for index in 0..20 {
            b.plain(&format!("第{index}段填充正文，用来承载三条引用。"), 3);
            b.note("注文：这是一条很短的脚注。");
            b.note("注文：这是第二条很短的脚注。");
            b.note("注文：这是第三条很短的脚注。");
        }
        let tree = b.tree();
        let setup = setup_with_content_pt(200);
        let started = std::time::Instant::now();
        let res = layout::layout(&tree, font, &setup);
        let elapsed_ms = started.elapsed().as_millis();
        assert!(
            elapsed_ms < 5_000,
            "60 条脚注排版耗时 {elapsed_ms}ms，超过 5s 看门狗"
        );
        // 内容等式：60 个引用全部落版，且每页编号 1..k 连续（每页重编号在极端页数下也成立）。
        let refs = ref_numbers_per_page(&res);
        assert_eq!(refs.iter().map(Vec::len).sum::<usize>(), 60, "60 个引用");
        for (page, numbers) in refs.iter().enumerate() {
            let expected: Vec<i32> = (1..=numbers.len() as i32).collect();
            assert_eq!(*numbers, expected, "第 {page} 页引用编号必须 1..k");
        }
        eprintln!("60 条脚注：{} 页、{elapsed_ms} ms", res.pages.len());
    }) else {
        return;
    };
}

/// 缓存偏离（已批准，与 T-019 同款）：含脚注文档的全量结果必须与 `layout::layout` 逐字段相等，
/// 且任何编辑都必须**升级全量**（增量路径不处理注区/每页重编号）。
#[test]
fn test_footnote_cache_matches_full_layout() {
    let Some(()) = with_font(|font| {
        use matia_core::edit::layout_cache::{DirtySet, LayoutCache};

        let tree = two_page_tree();
        let setup = setup_with_content_pt(120);
        let full = layout::layout(&tree, font, &setup);
        let mut cache = LayoutCache::new(&tree, font, &setup).expect("首次全量排版");
        assert_eq!(
            cache.result(),
            &full,
            "含脚注文档的缓存全量结果必须与 layout::layout 逐字段相等"
        );
        // 任意脏块都必须升级全量：每页重编号依赖整页引用集合，增量无法只重排脏块。
        let mut dirty = DirtySet::new();
        dirty.mark_block(matia_core::layout::BlockId(0));
        let stats = cache.relayout_in_place(&tree, &dirty, font).expect("重排");
        assert!(stats.escalated, "含脚注文档的任何编辑都必须升级全量");
        assert_eq!(
            cache.result(),
            &full,
            "升级全量后结果必须不变（同一份文档）"
        );
    }) else {
        return;
    };
}
