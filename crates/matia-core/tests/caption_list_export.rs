// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **表题 / 图目录四端导出 e2e**（只新增测试，不改任何 `src`）。
//!
//! 这个文件钉住的是"排版产物 → 输出端"的**端到端内容等式**：表题（`TableCaption`，TD-17）
//! 与图目录（`FigureList`，TD-17）在 `LayoutResult` 里都只是 `Page::blocks` 的普通行块
//! （文本层走 R-33 的 `Block::text` 通道、字形走既有 text 路径），因此三个矢量导出器 +
//! GUI 光栅器必须**逐端**可见——否则"布局测试绿了但导出丢内容"这类回归没有任何东西能拦。
//!
//! # 四端的内容等式口径
//!
//! | 端 | 观测面 | 等式 |
//! |---|---|---|
//! | PDF | [`to_pdf_text`] 的逐行序列 | 表题行 / 图目录第 i 行 == 独立构造的期望行（`图 1-1` + 全角空格 + 题注 + 页码），且**行号** == 该块之前的布局行数（顺序等式，不是"包含即过"） |
//! | SVG | `<g class="block" data-block="{id}-{fragment}">` 组内的 `<path>` 序列 | 路径数 == 该块可见字形数；逐个 `transform` == `page_point` 手算值；逐个 `d` == 同文本单独排一行后参考导出的 `d`（"这段文字 → 这组轮廓"的内容等式） |
//! | HTML | 同上（组头还带 `animation-delay`） | 同上 + `animation-delay` == 该块在页块序列中的序号 × `Timeline::stagger_ms` |
//! | raster | 按块 `top`/`pitch` 换算出的画布行带 | 带内有墨；把该块从 `LayoutResult` 移除后同带**纯白**；两版逐像素差分全部落在该带内，且"多出来的墨像素数" == 全版该带墨像素数（精确等式） |
//!
//! # 为什么 SVG/HTML 用"组 + 路径序列"而不是字面文本
//!
//! 三个矢量渲染器里只有 PDF 有可检索文本层；SVG/HTML 的"文本"表示就是**字形轮廓路径**
//! （`render/svg.rs` / `render/html.rs` 的文档：字形 → `<path d=…>`，按 `data-block` 分组）。
//! 所以"SVG 含题注文字"的可观测形式 = 该块 id 的分组里恰好是该块字形的路径：条数、顺序、
//! 落点、轮廓四者都与独立复算对齐。`d` 的独立复算方法是**参考导出**——把同一段文字单独
//! 排一个段落（同字号）再导出，取它的 `d` 序列（`d` 只由 `(gid, 字号)` 决定，与落点无关）。
//! 这样既不必在测试里复制 `to_svg_path` 的实现，又确实是"这段文字 → 这组轮廓"的等式。
//!
//! # 负控制（每个测试都带）
//!
//! - 表题：删掉 `TableCaption` 节点 → PDF 文本层无该串；SVG/HTML 可见字形数**恰好**少
//!   表题字形数（差分等式）；raster 端把表题块从 `LayoutResult` 移除（**只去渲染、
//!   不重排**——文档级删节点会重排，无法把同一画布区域隔离出来，口径见 §raster 测试）
//!   → 该带纯白；
//! - 图目录：负控制 A（导出级）= 去掉 `FigureList` 节点 → 图目录块/条目全部消失、
//!   三端字形数恰好少图目录字形数；负控制 B（文档级）= 没有 `Figure` 的文档**不产**
//!   任何生成块（块数 == 文本块数、块 id 全部落在文本块 id 区间）。
//!
//! 字体缺失（LFS 未拉取）时与仓内既有集成测试同约定跳过，不伪造排版结果。
//!
//! 跑：`cargo test -p matia-core --test caption_list_export`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::ops::Range;

use matia_core::doc::resources::DecodedImage;
use matia_core::doc::{Node, NodeProps, Tree, SUPPORTED_FORMAT};
use matia_core::geom::Length;
use matia_core::layout::{
    self, page_point, Block, GlyphBox, LayoutResult, PageImage, PageItem, PageSetup,
};
use matia_core::outline::glyph_path;
use matia_core::raster::{RasterImage, Renderer};
use matia_core::render::html::{to_single_html, Timeline};
use matia_core::render::pdf::to_pdf_text;
use matia_core::render::svg::all_pages_to_svg;
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";
const HTML_TITLE: &str = "表题与图目录四端导出验收";
/// 光栅画布：桌面壳层常用值（A4 近似满幅），与 `tests/combo_export.rs` 同口径。
const CANVAS_W: u32 = 1024;
const CANVAS_H: u32 = 1448;

// ───────────────────────────────────────────────────────────── 基础设施

fn asset(rel: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 字体缺失时返回 `None`（CI 会拉字体；本地缺字体时与既有测试同约定跳过）。
fn font_bytes() -> Option<Vec<u8>> {
    let bytes = std::fs::read(asset(FONT_REL)).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(bytes)
}

fn with_font<T>(f: impl FnOnce(&[u8], &FontRef<'_>) -> T) -> Option<T> {
    let bytes = font_bytes()?;
    let font = FontRef::new(&bytes).ok()?;
    Some(f(&bytes, &font))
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

    fn table_caption(&mut self, text: &str) -> usize {
        self.block("TableCaption", text)
    }

    fn figure(&mut self, resource: &str) -> usize {
        self.block("Figure", resource)
    }

    fn figure_caption(&mut self, text: &str) -> usize {
        self.block("FigureCaption", text)
    }

    fn figure_list(&mut self) -> usize {
        self.block("FigureList", "")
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
            format_version: SUPPORTED_FORMAT,
        }
    }
}

/// 一张 2×2 的 RGBA 图（图目录夹具只要求资源存在）。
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

// ───────────────────────────────────────────────────────────── 排版产物读取

/// 全文档页块序列（页序 → 页内块序）。
fn page_blocks(res: &LayoutResult) -> Vec<&Block> {
    res.pages
        .iter()
        .flat_map(|page| page.blocks.iter())
        .collect()
}

/// 按**块文本**找块（首次出现）。
fn find_block<'a>(res: &'a LayoutResult, text: &str) -> Option<&'a Block> {
    page_blocks(res)
        .into_iter()
        .find(|block| block.text == text)
}

/// 某块首次落在哪一页（页下标 0 起）。
fn page_index_of_block(res: &LayoutResult, block: &Block) -> usize {
    res.pages
        .iter()
        .position(|page| {
            page.blocks
                .iter()
                .any(|candidate| candidate.id == block.id && candidate.fragment == block.fragment)
        })
        .expect("块必须落在某一页上")
}

/// 该块首行在"每行一条"的 PDF 文本层里的行号（= 它之前所有块的布局行数之和）。
fn block_line_index(res: &LayoutResult, block: &Block) -> usize {
    let mut count = 0usize;
    for candidate in page_blocks(res) {
        if candidate.id == block.id && candidate.fragment == block.fragment {
            return count;
        }
        count += candidate.lines.len();
    }
    panic!("块不在布局结果里");
}

/// 布局行总数（PDF 文本层的行数应与之相等：一行一条）。
fn total_layout_lines(res: &LayoutResult) -> usize {
    page_blocks(res).iter().map(|block| block.lines.len()).sum()
}

/// 该块在页块序列里的位置（HTML 的动画序号口径）。
fn html_block_delay(res: &LayoutResult, block: &Block) -> u32 {
    let position = page_blocks(res)
        .iter()
        .position(|candidate| candidate.id == block.id && candidate.fragment == block.fragment)
        .expect("块必须在页块序列里");
    position as u32 * Timeline::default().stagger_ms
}

/// 有轮廓的字形（== SVG/HTML 会写 `<path>`、光栅器会落墨的那些字形）。
fn visible_glyphs<'a>(font: &FontRef<'_>, block: &'a Block) -> Vec<&'a GlyphBox> {
    block
        .lines
        .iter()
        .flat_map(|line| line.glyphs.iter())
        .filter(|glyph| !glyph_path(font, glyph.gid, glyph.size).is_empty())
        .collect()
}

fn total_visible_glyphs(font: &FontRef<'_>, res: &LayoutResult) -> usize {
    page_blocks(res)
        .iter()
        .map(|block| visible_glyphs(font, block).len())
        .sum()
}

/// 该块每个可见字形的 SVG `transform` 期望值（L1→L2 走公开的 [`page_point`]）。
fn expected_transforms(res: &LayoutResult, block: &Block, font: &FontRef<'_>) -> Vec<String> {
    let mut out = Vec::new();
    for line in &block.lines {
        for glyph in &line.glyphs {
            if glyph_path(font, glyph.gid, glyph.size).is_empty() {
                continue;
            }
            let (x, y) = page_point(res, glyph.x, line.baseline);
            out.push(format!("translate({x:.3} {y:.3}) scale(1 -1)"));
        }
    }
    out
}

// ───────────────────────────────────────────────────────────── SVG / HTML 观测

/// 抽 `data-block="{key}"` 的那个 `<g>` 组内的全部 `<path …/>` 行（按出现顺序）。
///
/// SVG 多页导出的 key 是 `{id}-{fragment}`，HTML 是 `{id}`（无 fragment）。
fn block_path_lines(document: &str, key: &str) -> Option<Vec<String>> {
    let needle = format!("data-block=\"{key}\"");
    let at = document.find(&needle)?;
    let body_at = document.get(at..)?.find(">\n")? + at + 2;
    let body_end = document.get(body_at..)?.find("</g>\n")? + body_at;
    Some(
        document
            .get(body_at..body_end)?
            .lines()
            .filter(|line| line.starts_with("<path "))
            .map(str::to_string)
            .collect(),
    )
}

/// 取一行 `<path … />` 的某个属性值（`transform` / `d`）。
fn path_attr<'a>(path_line: &'a str, attr: &str) -> Option<&'a str> {
    let needle = format!("{attr}=\"");
    let start = path_line.find(&needle)? + needle.len();
    let end = path_line.get(start..)?.find('"')? + start;
    path_line.get(start..end)
}

/// 一组 `<path>` 行的 `d` 序列（= 轮廓序列）。
fn d_sequence(path_lines: &[String]) -> Vec<String> {
    path_lines
        .iter()
        .map(|line| {
            let d = path_attr(line, "d").expect("每个 <path> 都必须有 d 属性");
            assert!(!d.is_empty(), "有轮廓的字形其 d 不能为空串：{line}");
            d.to_string()
        })
        .collect()
}

/// 把一段文字**单独排一行**（可指定字号）再导出 SVG，返回它的轮廓 `d` 序列（参考导出）。
///
/// `d` 只由 `(gid, 字号)` 决定，与落点/行宽无关，所以"同文本 → 同 d 序列"是内容等式。
fn reference_svg_ds(font: &FontRef<'_>, text: &str, font_size: Option<Length>) -> Vec<String> {
    let mut doc = Doc::new();
    let index = doc.paragraph(text);
    if let Some(size) = font_size {
        if let Some(node) = doc.nodes.get_mut(index) {
            node.props.font_size = Some(size);
        }
    }
    let tree = doc.tree();
    let setup = PageSetup::a4_default();
    let res = layout::layout(&tree, font, &setup);
    let block =
        find_block(&res, text).unwrap_or_else(|| panic!("参考段落 {text:?} 必须落成一个文本块"));
    let svg = all_pages_to_svg(&res, font);
    let key = format!("{}-{}", block.id.0, block.fragment);
    let paths = block_path_lines(&svg, &key)
        .unwrap_or_else(|| panic!("参考段落 {text:?} 必须在 SVG 里成组"));
    let ds = d_sequence(&paths);
    assert_eq!(
        ds.len(),
        visible_glyphs(font, block).len(),
        "参考段落的路径数必须 == 可见字形数"
    );
    ds
}

// ───────────────────────────────────────────────────────────── raster 观测

/// 行带（半开区间）；上下各外扩 1px 吸收 L2→L3 量化（`{:.3}` pt × scale 的取整）。
fn band_rows(height: u32, top_px: f64, bottom_px: f64) -> Range<usize> {
    let start = ((top_px.floor() as i64) - 1).max(0) as usize;
    let end = ((bottom_px.ceil() as i64) + 1).clamp(0, i64::from(height)) as usize;
    assert!(start < end, "行带为空：top={top_px} bottom={bottom_px}");
    start..end
}

/// 把"块内第 `from_line..to_line` 行"的页内纵向区间换算成画布行带。
fn line_rows(
    img: &RasterImage,
    res: &LayoutResult,
    block: &Block,
    from_line: usize,
    to_line: usize,
) -> Range<usize> {
    let offset = |line: usize| {
        Length::from_milli(
            block
                .pitch
                .milli()
                .saturating_mul(i32::try_from(line).unwrap_or(i32::MAX)),
        )
    };
    let (_, top_px) = img.page_to_px(res, Length::ZERO, block.top + offset(from_line));
    let (_, bottom_px) = img.page_to_px(res, Length::ZERO, block.top + offset(to_line));
    band_rows(img.height, top_px, bottom_px)
}

/// 块占的整个行带（`lines.len()` 行）。
fn block_band(img: &RasterImage, res: &LayoutResult, block: &Block) -> Range<usize> {
    line_rows(img, res, block, 0, block.lines.len())
}

/// 画布行带内的墨像素数（灰度 > 0）。
fn band_ink(img: &RasterImage, rows: Range<usize>) -> usize {
    let w = img.width as usize;
    rows.flat_map(|row| img.gray[row * w..(row + 1) * w].iter())
        .filter(|value| **value > 0)
        .count()
}

/// 行带内"连续墨行"的分段（每段 = 一段连续的有墨行）。
fn inked_row_runs(img: &RasterImage, rows: Range<usize>) -> Vec<Range<usize>> {
    let w = img.width as usize;
    let mut runs: Vec<Range<usize>> = Vec::new();
    let mut start: Option<usize> = None;
    for row in rows.clone() {
        let inked = img.gray[row * w..(row + 1) * w]
            .iter()
            .any(|value| *value > 0);
        match (inked, start) {
            (true, None) => start = Some(row),
            (false, Some(first)) => {
                runs.push(first..row);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(first) = start {
        runs.push(first..rows.end);
    }
    runs
}

/// `base` = 从同一 `LayoutResult` 里移除某块后的光栅版；`full` = 完整版。
///
/// 内容等式：移除块只能**减墨**（逐像素 `base <= full`）；差分像素全部落在该块的行带内；
/// 且差分像素数 == `full` 在该带内的墨像素数（精确等式：带内的墨全部来自被移除的块）。
fn assert_block_only_ink(full: &RasterImage, base: &RasterImage, band: Range<usize>, what: &str) {
    assert_eq!(
        (full.width, full.height),
        (base.width, base.height),
        "{what}：差分要求两张画布同尺寸"
    );
    let width = full.width as usize;
    let mut diff = 0usize;
    let (mut min_row, mut max_row) = (usize::MAX, 0usize);
    for (index, (&base_value, &full_value)) in base.gray.iter().zip(full.gray.iter()).enumerate() {
        assert!(
            base_value <= full_value,
            "{what}：移除块后像素不得反而变多墨（index={index}）"
        );
        if base_value != full_value {
            diff += 1;
            let row = index / width;
            min_row = min_row.min(row);
            max_row = max_row.max(row);
        }
    }
    assert!(diff > 0, "{what}：被移除的块必须真的落墨（差分像素数为 0）");
    assert!(
        band.contains(&min_row) && band.contains(&max_row),
        "{what}：差分必须全部落在该块的行带 {band:?} 内（实测行 {min_row}..={max_row}）"
    );
    let band_ink_full = band_ink(full, band);
    assert_eq!(
        diff, band_ink_full,
        "{what}：多出的墨像素数 {diff} == 全版该行带墨像素数 {band_ink_full}（精确等式）"
    );
}

// ───────────────────────────────────────────────────────────── 表题夹具

/// 表题落版文本：`表 1-1` + 全角空格（U+3000）+ 原文（T-071 编号 + TD-17 题注规则）。
const TABLE_CAPTION_TEXT: &str = "表 1-1\u{3000}第一表说明";
const TABLE_ROWS: usize = 3;
const TABLE_CELLS: (&str, &str) = ("甲", "乙");

fn table_block_text() -> String {
    format!("{} {}", TABLE_CELLS.0, TABLE_CELLS.1).repeat(TABLE_ROWS)
}

fn table_caption_tree() -> Tree {
    let mut doc = Doc::new();
    doc.heading("第一章", 1);
    doc.table_caption("第一表说明");
    doc.table(TABLE_ROWS, TABLE_CELLS);
    doc.paragraph("表后正文。");
    doc.tree()
}

/// 负控制：同夹具删掉 `TableCaption` 节点（其余节点/文本逐字不变）。
fn table_tree_without_caption() -> Tree {
    let mut doc = Doc::new();
    doc.heading("第一章", 1);
    doc.table(TABLE_ROWS, TABLE_CELLS);
    doc.paragraph("表后正文。");
    doc.tree()
}

// ───────────────────────────────────────────────────────────── 图目录夹具

const FIG_A: &str = "figs/a.png";
const FIG_B: &str = "figs/b.png";

/// 两页图目录文档：图目录 + 两章各一张图（图 + 题注）。
fn figure_list_tree() -> Tree {
    let mut doc = Doc::new();
    doc.figure_list();
    doc.heading("第一章", 1);
    doc.paragraph("第一章正文。");
    doc.figure(FIG_A);
    doc.figure_caption("甲图说明");
    doc.heading("第二章", 1);
    doc.figure(FIG_B);
    doc.figure_caption("乙图说明");
    doc.paragraph("第二章正文。");
    doc.tree()
}

/// 负控制 A（导出级）：同夹具去掉 `FigureList` 节点（图/题注都保留）。
fn figure_list_tree_without_list() -> Tree {
    let mut doc = Doc::new();
    doc.heading("第一章", 1);
    doc.paragraph("第一章正文。");
    doc.figure(FIG_A);
    doc.figure_caption("甲图说明");
    doc.heading("第二章", 1);
    doc.figure(FIG_B);
    doc.figure_caption("乙图说明");
    doc.paragraph("第二章正文。");
    doc.tree()
}

/// 负控制 B（文档级）：保留 `FigureList` 节点，但一个 `Figure` 都没有。
fn figure_list_tree_without_figures() -> Tree {
    let mut doc = Doc::new();
    doc.figure_list();
    doc.heading("第一章", 1);
    doc.paragraph("第一章正文。");
    doc.heading("第二章", 1);
    doc.paragraph("第二章正文。");
    doc.tree()
}

/// 小页几何：让两张图分到两页（"页码 == 图所在页"这条判据才有区分度）。
fn setup_two_pages() -> PageSetup {
    let mut setup = PageSetup::a4_default();
    setup.height = setup.margin + setup.margin + Length::from_pt(200);
    setup
}

fn figure_list_resources() -> BTreeMap<String, DecodedImage> {
    resources(&[FIG_A, FIG_B])
}

/// 全文档 `PageItem::Image`：`(页下标, &PageImage)`（文档顺序 == 图出现顺序）。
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

/// 一条图目录条目的期望：`(图标签, 题注原文, 页码标签)`。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    label: String,
    caption: String,
    page_label: String,
}

/// 从 `Tree` + 排版结果**独立复算**图目录条目（不复用 `layout::numbering` 的产物）。
///
/// 图标签按编号规格复算（章号 = 之前最近一级标题的序号、章内图序从 1）；页码 = 该图
/// `PageItem::Image` 所在页 + 1（图的落页是渲染事实，不是重算量）。
fn expected_entries(tree: &Tree, res: &LayoutResult) -> Vec<Entry> {
    let image_pages: Vec<usize> = images(res).iter().map(|(page, _)| *page).collect();
    let figure_indices: Vec<usize> = tree
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.kind == "Figure")
        .map(|(index, _)| index)
        .collect();
    let mut chapter = 0u32;
    let mut figure_seq = 0u32;
    let mut seen_owners: Vec<usize> = Vec::new();
    let mut out: Vec<Entry> = Vec::new();
    for (index, node) in tree.nodes.iter().enumerate() {
        if node.kind == "Heading" && node.props.heading_level == Some(1) {
            chapter = chapter.saturating_add(1);
            figure_seq = 0;
            continue;
        }
        if node.kind != "FigureCaption" {
            continue;
        }
        // 题注宿主 = 同父前一个兄弟 `Figure`（与实现同一条关联规则的独立复算）。
        let parent = node.parent;
        let owner = (0..index).rev().find(|&candidate| {
            tree.nodes
                .get(candidate)
                .map(|candidate| candidate.kind == "Figure" && candidate.parent == parent)
                .unwrap_or(false)
        });
        let Some(owner) = owner else {
            continue; // 孤立题注不进图目录
        };
        if seen_owners.contains(&owner) {
            continue; // 每图至多一条题注
        }
        let Some(ordinal) = figure_indices.iter().position(|index| *index == owner) else {
            continue;
        };
        let Some(page_index) = image_pages.get(ordinal).copied() else {
            continue; // 缺资源：图没排出来，页码无法确定
        };
        seen_owners.push(owner);
        figure_seq = figure_seq.saturating_add(1);
        out.push(Entry {
            label: format!("图 {chapter}-{figure_seq}"),
            caption: node.text.clone(),
            page_label: (page_index + 1).to_string(),
        });
    }
    out
}

/// 图目录条目的落版行文本：`图 章-序` + 全角空格 + 题注 + 页码标签（直接相接）。
fn entry_line(entry: &Entry) -> String {
    format!(
        "{}\u{3000}{}{}",
        entry.label, entry.caption, entry.page_label
    )
}

// ═════════════════════════════════════════════════════════════ 判据 1：表题四端

/// 表题：PDF 文本层 / SVG 路径组 / HTML 路径组 / raster 行带四端逐端可见。
///
/// 内容等式（不是"包含即过"）：
/// - 前提：`表首块顶 == 题注块顶 + 行盒高 + 0.5 行`、同页、9pt 行距（与
///   `tests/table_caption.rs` 同一条等式）；
/// - PDF：文本层行号 == 该块之前的布局行数，该行**逐字等于** `表 1-1　第一表说明`；
/// - SVG：组内路径数 == 可见字形数、每个 `transform` == `page_point` 手算、
///   `d` 序列 == 同文本 9pt 参考导出；
/// - HTML：路径行与 SVG **逐行相同**、组头 `animation-delay` == 块序号 × 400ms；
/// - raster：行带有墨；移除表题块后同带纯白；差分墨 == 全版该带墨（精确等式）；
/// - 负控制：无 `TableCaption` 文档四端都不含题注文字（SVG/HTML 为字形数差分等式）。
#[test]
fn test_table_caption_exported_in_four_outputs() {
    let Some(()) = with_font(|bytes, font| {
        let setup = PageSetup::a4_default();
        let tree = table_caption_tree();
        let res = layout::layout(&tree, font, &setup);

        // ── 前提（与 tests/table_caption.rs 同一条内容等式，这里只作为导出前提） ──
        let caption = find_block(&res, TABLE_CAPTION_TEXT)
            .expect("表题必须作为文本块落页（R-33 块文本：编号 + 全角空格 + 原文）");
        let table = find_block(&res, &table_block_text()).expect("表必须作为行块落页");
        assert_eq!(caption.lines.len(), 1, "夹具前提：表题单行");
        assert_eq!(
            caption.pitch.milli(),
            12_933,
            "表题行距 = max(9pt × 1.3, ascent + descent) = 12933（D-20 第 14 条）"
        );
        let half_line = setup.body_size.milli() / 2;
        assert_eq!(half_line, 5_250, "A4 正文 10.5pt 的 0.5 行 = 5250");
        assert_eq!(
            table.top.milli(),
            caption.top.milli() + caption.pitch.milli() * caption.lines.len() as i32 + half_line,
            "表首块顶 == 题注块顶 + 题注行盒高 + 0.5 行（内容等式）"
        );
        assert!(caption.top < table.top, "表题必须在表上方");
        let caption_page = page_index_of_block(&res, caption);
        assert_eq!(
            caption_page,
            page_index_of_block(&res, table),
            "表题与表必须同页"
        );

        // ── ① PDF：文本层逐行序列（行号 + 逐字内容等式） ──
        let pdf = to_pdf_text(&res);
        let pdf_lines: Vec<&str> = pdf.lines().collect();
        assert_eq!(
            pdf_lines.len(),
            total_layout_lines(&res),
            "文本层行数 == 布局行数（每行一条，不丢行/不多行）"
        );
        let caption_line_index = block_line_index(&res, caption);
        assert_eq!(
            pdf_lines.get(caption_line_index).copied(),
            Some(TABLE_CAPTION_TEXT),
            "PDF 文本层第 {caption_line_index} 行（该块之前的布局行数）必须逐字等于表题"
        );
        assert!(
            !pdf.contains("表1-1第一表说明"),
            "文本层必须走 Block::text 通道（空白不丢），不能退化成字形反推"
        );

        // ── ② SVG：data-block 组内的路径序列 ──
        let svg = all_pages_to_svg(&res, font);
        let svg_key = format!("{}-{}", caption.id.0, caption.fragment);
        let svg_paths = block_path_lines(&svg, &svg_key)
            .expect("表题块必须在 SVG 里以 <g class=block data-block=…> 成组");
        let visible = visible_glyphs(font, caption);
        // 防"0 个字形也比得过"的空断言：表题是单行中文 + 数字/连字符，可见字形数
        // 必须 == 非空白字符数（9）。
        let caption_chars = TABLE_CAPTION_TEXT
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .count();
        assert_eq!(
            visible.len(),
            caption_chars,
            "表题可见字形数 == 非空白字符数（{TABLE_CAPTION_TEXT:?}）"
        );
        assert_eq!(
            svg_paths.len(),
            visible.len(),
            "SVG 表题组路径数 == 表题可见字形数"
        );
        let want_transforms = expected_transforms(&res, caption, font);
        assert_eq!(want_transforms.len(), visible.len());
        for (index, (path_line, want)) in svg_paths.iter().zip(want_transforms.iter()).enumerate() {
            assert_eq!(
                path_attr(path_line, "transform"),
                Some(want.as_str()),
                "SVG 表题第 {index} 个字形的 transform == page_point 手算值"
            );
        }
        let svg_ds = d_sequence(&svg_paths);
        let caption_ds =
            reference_svg_ds(font, TABLE_CAPTION_TEXT, Some(Length::from_milli(9_000)));
        assert_eq!(
            svg_ds, caption_ds,
            "SVG 表题的轮廓 d 序列 == 同文本 9pt 参考导出的 d 序列（逐字形内容等式）"
        );

        // ── ③ HTML：同一套路径 + 块动画序号 ──
        let html = to_single_html(HTML_TITLE, &res, font, &Timeline::default());
        let delay = html_block_delay(&res, caption);
        let header = format!(
            "<g class=\"block\" data-block=\"{}\" style=\"animation-delay:{delay}ms\">",
            caption.id.0
        );
        assert!(
            html.contains(&header),
            "HTML 表题块组头（data-block + animation-delay）缺失：{header}"
        );
        let html_paths =
            block_path_lines(&html, &caption.id.0.to_string()).expect("HTML 表题块必须成组");
        assert_eq!(
            html_paths, svg_paths,
            "HTML 与 SVG 的表题字形路径必须逐行相同（同一字形绘制通道）"
        );
        assert_eq!(
            d_sequence(&html_paths),
            caption_ds,
            "HTML 表题轮廓 d 序列 == 参考导出"
        );

        // ── ④ raster：表题行带有墨；无表题版同带纯白（逐像素差分） ──
        let renderer = Renderer::new(bytes).expect("字体必须可光栅化");
        let full = renderer
            .rasterize(&res, caption_page, CANVAS_W, CANVAS_H)
            .expect("表题页必须能整页光栅化");
        let band = block_band(&full, &res, caption);
        assert!(
            band_ink(&full, band.clone()) > 0,
            "raster 表题行带必须落墨（把页面渲染出来，表题不能只存在于布局里）"
        );
        let mut without_caption = res.clone();
        for page in &mut without_caption.pages {
            page.blocks
                .retain(|block| !(block.id == caption.id && block.fragment == caption.fragment));
        }
        let base = renderer
            .rasterize(&without_caption, caption_page, CANVAS_W, CANVAS_H)
            .expect("无表题版必须能整页光栅化");
        assert_eq!(
            band_ink(&base, band.clone()),
            0,
            "无题注版（同一 LayoutResult 去掉表题块，不重排）该行带必须纯白"
        );
        assert_block_only_ink(&full, &base, band, "表题 raster 差分");

        // ── 负控制（文档级）：无 TableCaption 文档四端都不含题注文字 ──
        let plain_tree = table_tree_without_caption();
        let plain = layout::layout(&plain_tree, font, &setup);
        assert!(
            find_block(&plain, TABLE_CAPTION_TEXT).is_none(),
            "负控制：无 TableCaption 文档不得产生表题块"
        );
        let plain_pdf = to_pdf_text(&plain);
        assert!(
            !plain_pdf.contains("第一表说明") && !plain_pdf.contains("表 1-1"),
            "负控制：无表题文档 PDF 文本层不得含题注文字"
        );
        let plain_svg = all_pages_to_svg(&plain, font);
        let plain_html = to_single_html(HTML_TITLE, &plain, font, &Timeline::default());
        assert_eq!(
            plain_svg.matches("<path ").count(),
            total_visible_glyphs(font, &plain),
            "SVG 路径数 == 布局可见字形数（不丢字形）"
        );
        assert_eq!(
            svg.matches("<path ").count(),
            plain_svg.matches("<path ").count() + visible.len(),
            "负控制：SVG 可见字形数差分必须恰好 == 表题字形数（精确等式）"
        );
        assert_eq!(
            html.matches("<path ").count(),
            plain_html.matches("<path ").count() + visible.len(),
            "负控制：HTML 可见字形数差分必须恰好 == 表题字形数（精确等式）"
        );
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
}

// ═════════════════════════════════════════════════════════════ 判据 2：图目录三格式

/// 图目录：PDF 文本层按**条目顺序**逐行相等；SVG/HTML 每行的轮廓 d 序列 == 参考导出。
///
/// 内容等式：
/// - 条目 `(图标签, 题注, 页码)` 从文档树 + `PageItem::Image` 落页独立复算；
/// - PDF：图目录块行号 == 该块之前的布局行数（夹具里是 0），第 i 行逐字等于第 i 条；
/// - SVG/HTML：组内路径数 == 逐行可见字形数之和；每个 `transform` == `page_point` 手算；
///   第 i 行的 `d` 序列 == `图 i` 条目文本单独排一行的参考导出；
/// - 负控制 A（导出级）：去掉 `FigureList` 节点 → 三端字形数恰好少图目录字形数，
///   文本层不再出现条目行；负控制 B（文档级）：无 `Figure` 文档不产任何生成块。
#[test]
fn test_figure_list_exported_in_three_formats() {
    let Some(()) = with_font(|_bytes, font| {
        let setup = setup_two_pages();
        let tree = figure_list_tree();
        let resources = figure_list_resources();
        let (res, diagnostics) = layout::layout_with_resources(&tree, font, &setup, &resources)
            .expect("图 + 图目录文档必须排版成功");
        assert!(diagnostics.is_empty(), "正常图不应有诊断：{diagnostics:?}");

        // ── 夹具前提：两张图、分属两页（页码才有区分度） ──
        let image_list = images(&res);
        assert_eq!(image_list.len(), 2, "夹具必须排出两张图");
        assert_ne!(
            image_list[0].0, image_list[1].0,
            "夹具必须让两张图跨页（页码标签才有区分度）"
        );

        // ── 期望条目：编号/题注/页码独立复算 ──
        let expected = expected_entries(&tree, &res);
        assert_eq!(
            expected.len(),
            2,
            "条目数 == Figure 数 == 关联 FigureCaption 数"
        );
        assert_eq!(expected[0].label, "图 1-1");
        assert_eq!(expected[1].label, "图 2-1");
        let entry_lines: Vec<String> = expected.iter().map(entry_line).collect();
        assert!(
            entry_lines[0].starts_with("图 1-1\u{3000}甲图说明"),
            "第 0 条 = 图 1-1 + 全角空格 + 甲图说明 + 页码：{:?}",
            entry_lines[0]
        );
        assert!(
            entry_lines[1].starts_with("图 2-1\u{3000}乙图说明"),
            "第 1 条 = 图 2-1 + 全角空格 + 乙图说明 + 页码：{:?}",
            entry_lines[1]
        );
        assert_eq!(
            entry_lines[0].strip_suffix(&expected[0].page_label),
            Some("图 1-1\u{3000}甲图说明"),
            "第 0 条的页码标签必须 == 图所在页 + 1"
        );
        assert_eq!(
            entry_lines[1].strip_suffix(&expected[1].page_label),
            Some("图 2-1\u{3000}乙图说明"),
            "第 1 条的页码标签必须 == 图所在页 + 1"
        );
        let list_text: String = entry_lines.concat();

        let list_block =
            find_block(&res, &list_text).expect("图目录块必须落页（块文本 = 条目逐条相接）");
        assert_eq!(
            list_block.lines.len(),
            expected.len(),
            "图目录一条目一行（行数 == 条目数）"
        );
        assert_eq!(
            list_block.id.0 as usize,
            layout::numbered_paragraphs(&tree).len(),
            "图目录块 id == 生成块 id 空间首块（紧随文本块之后）"
        );
        let flat = page_blocks(&res);
        assert_eq!(
            flat.first().map(|block| block.id),
            Some(list_block.id),
            "图目录是文档首块 → 必须排在第 1 页首块"
        );
        assert_eq!(page_index_of_block(&res, list_block), 0, "图目录在第 1 页");

        // ── ① PDF：抽取顺序 == 条目顺序（逐行内容等式） ──
        let pdf = to_pdf_text(&res);
        let pdf_lines: Vec<&str> = pdf.lines().collect();
        assert_eq!(
            pdf_lines.len(),
            total_layout_lines(&res),
            "文本层行数 == 布局行数（每行一条）"
        );
        let start = block_line_index(&res, list_block);
        assert_eq!(start, 0, "图目录是首块 → 条目从文本层第 0 行开始");
        for (index, want) in entry_lines.iter().enumerate() {
            assert_eq!(
                pdf_lines.get(start + index).copied(),
                Some(want.as_str()),
                "PDF 文本层第 {} 行 == 第 {index} 条图目录（顺序 + 内容等式）",
                start + index
            );
        }
        // 顺序等式：两条相邻且第 0 条在前（== 上面逐行等式的直接含义，这里显式钉住方向）。
        assert!(
            entry_lines[0].starts_with("图 1-1") && entry_lines[1].starts_with("图 2-1"),
            "条目顺序必须是 图 1-1 → 图 2-1"
        );

        // ── ② SVG：组 + 逐行路径序列 == 参考导出 ──
        let svg = all_pages_to_svg(&res, font);
        let list_key = format!("{}-{}", list_block.id.0, list_block.fragment);
        let svg_paths = block_path_lines(&svg, &list_key).expect("图目录块必须在 SVG 里成组");
        let visible_per_line: Vec<usize> = list_block
            .lines
            .iter()
            .map(|line| {
                line.glyphs
                    .iter()
                    .filter(|glyph| !glyph_path(font, glyph.gid, glyph.size).is_empty())
                    .count()
            })
            .collect();
        let list_chars = list_text.chars().filter(|ch| !ch.is_whitespace()).count();
        assert_eq!(
            visible_per_line.iter().sum::<usize>(),
            list_chars,
            "图目录可见字形数 == 条目文本非空白字符数（防空断言）"
        );
        assert_eq!(
            visible_per_line.len(),
            expected.len(),
            "图目录行数 == 条目数"
        );
        assert_eq!(
            svg_paths.len(),
            visible_per_line.iter().sum::<usize>(),
            "SVG 图目录组路径数 == 逐行可见字形数之和"
        );
        let want_transforms = expected_transforms(&res, list_block, font);
        for (index, (path_line, want)) in svg_paths.iter().zip(want_transforms.iter()).enumerate() {
            assert_eq!(
                path_attr(path_line, "transform"),
                Some(want.as_str()),
                "SVG 图目录第 {index} 个可见字形的 transform == page_point 手算值"
            );
        }
        let mut offset = 0usize;
        for (index, want_line) in entry_lines.iter().enumerate() {
            let count = visible_per_line[index];
            let got = d_sequence(&svg_paths[offset..offset + count]);
            let want = reference_svg_ds(font, want_line, None);
            assert_eq!(
                got, want,
                "SVG 图目录第 {index} 行（{want_line:?}）的轮廓 d 序列 == 同文本参考导出（逐字形内容等式）"
            );
            offset += count;
        }
        assert_eq!(offset, svg_paths.len(), "逐行路径切分必须恰好用完整个组");

        // ── ③ HTML：同一套路径 + 块组头 ──
        let html = to_single_html(HTML_TITLE, &res, font, &Timeline::default());
        let delay = html_block_delay(&res, list_block);
        let header = format!(
            "<g class=\"block\" data-block=\"{}\" style=\"animation-delay:{delay}ms\">",
            list_block.id.0
        );
        assert!(
            html.contains(&header),
            "HTML 图目录块组头（data-block + animation-delay）缺失：{header}"
        );
        let html_paths =
            block_path_lines(&html, &list_block.id.0.to_string()).expect("HTML 图目录块必须成组");
        assert_eq!(
            html_paths, svg_paths,
            "HTML 与 SVG 的图目录字形路径必须逐行相同（同一字形绘制通道）"
        );

        // ── 负控制 A（导出级）：去掉 FigureList 节点 → 图目录块/条目全部消失 ──
        let without_list = figure_list_tree_without_list();
        let (plain, plain_diagnostics) =
            layout::layout_with_resources(&without_list, font, &setup, &resources)
                .expect("去掉图目录节点后仍必须排版成功");
        assert!(
            plain_diagnostics.is_empty(),
            "图本身正常，不应有诊断：{plain_diagnostics:?}"
        );
        assert!(
            find_block(&plain, &list_text).is_none(),
            "负控制：无 FigureList 节点不得产生图目录块"
        );
        let text_block_count = layout::numbered_paragraphs(&without_list).len();
        assert!(
            page_blocks(&plain)
                .iter()
                .all(|block| (block.id.0 as usize) < text_block_count),
            "负控制：无 FigureList 节点不得产生成块 id（所有块 id 必须落在文本块区间）"
        );
        let plain_pdf = to_pdf_text(&plain);
        for want in &entry_lines {
            assert!(
                !plain_pdf.lines().any(|line| line == want),
                "负控制：无图目录节点时文本层不得出现条目行 {want:?}"
            );
        }
        let plain_svg = all_pages_to_svg(&plain, font);
        let plain_html = to_single_html(HTML_TITLE, &plain, font, &Timeline::default());
        let list_visible = visible_glyphs(font, list_block).len();
        assert_eq!(
            svg.matches("<path ").count(),
            plain_svg.matches("<path ").count() + list_visible,
            "负控制 A：SVG 路径数差分必须恰好 == 图目录字形数（精确等式）"
        );
        assert_eq!(
            html.matches("<path ").count(),
            plain_html.matches("<path ").count() + list_visible,
            "负控制 A：HTML 路径数差分必须恰好 == 图目录字形数（精确等式）"
        );

        // ── 负控制 B（文档级）：无 Figure 的文档不产图目录块 ──
        let no_figures_tree = figure_list_tree_without_figures();
        let no_resources: BTreeMap<String, DecodedImage> = BTreeMap::new();
        let (no_figures, no_figure_diagnostics) =
            layout::layout_with_resources(&no_figures_tree, font, &setup, &no_resources)
                .expect("无 Figure 文档必须排版成功");
        assert!(
            no_figure_diagnostics.is_empty(),
            "无 Figure 文档不应有诊断：{no_figure_diagnostics:?}"
        );
        let text_count = layout::numbered_paragraphs(&no_figures_tree).len();
        let blocks = page_blocks(&no_figures);
        assert_eq!(
            blocks.len(),
            text_count,
            "负控制 B：无 Figure 文档的块数必须 == 文本块数（图目录节点不产空块）"
        );
        assert!(
            blocks
                .iter()
                .all(|block| (block.id.0 as usize) < text_count),
            "负控制 B：无 Figure 文档不得产生任何生成块 id"
        );
        assert!(
            find_block(&no_figures, &list_text).is_none(),
            "负控制 B：无 Figure 文档不得产图目录块"
        );
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
}

// ═════════════════════════════════════════════════════════════ 判据 3：图目录 raster

/// 图目录 raster：行带有墨，且比"无图目录版"多墨——**多出的墨全部落在图目录行带内**。
///
/// 口径（写清，避免"阈值即过"）：
/// - 画布行带按块 `top` + `pitch × 行数` 换算（L1→L3 走 `page_to_px`），上下各外扩 1px
///   吸收量化；
/// - "无图目录版" = **同一 `LayoutResult` 去掉图目录块**（只去渲染、不重排）：文档级删
///   `FigureList` 节点会重排，无法把同一画布区域隔离出来，所以文档级负控制的观测点
///   放在"不产块"（判据 2 的负控制 B），raster 端的隔离放在"去块不重排"；
/// - 差分墨带行数 == 条目数：每个条目行有且只有**一段连续墨行**（两段互不越行界），
///   这是"两行图目录都画出来了"的内容等式，不是"墨 > 0"的弱判据；
/// - 多出的墨像素数 == 全版该行带墨像素数（精确等式）。
#[test]
fn test_figure_list_raster_has_rows_ink() {
    let Some(()) = with_font(|bytes, font| {
        let setup = setup_two_pages();
        let tree = figure_list_tree();
        let resources = figure_list_resources();
        let (res, diagnostics) = layout::layout_with_resources(&tree, font, &setup, &resources)
            .expect("图 + 图目录文档必须排版成功");
        assert!(diagnostics.is_empty(), "正常图不应有诊断：{diagnostics:?}");

        let expected = expected_entries(&tree, &res);
        assert_eq!(expected.len(), 2, "条目数 == Figure 数");
        let entry_lines: Vec<String> = expected.iter().map(entry_line).collect();
        let list_text: String = entry_lines.concat();
        let list_block = find_block(&res, &list_text).expect("图目录块必须落页");
        assert_eq!(
            page_index_of_block(&res, list_block),
            0,
            "图目录在第 1 页（raster 只看第 1 页）"
        );

        let renderer = Renderer::new(bytes).expect("字体必须可光栅化");
        let full = renderer
            .rasterize(&res, 0, CANVAS_W, CANVAS_H)
            .expect("图目录页必须能整页光栅化");
        let band = block_band(&full, &res, list_block);
        assert!(
            band_ink(&full, band.clone()) > 0,
            "raster 图目录行带必须落墨"
        );

        // 无图目录版：同一 LayoutResult 去掉图目录块（不重排）。
        let mut without_list = res.clone();
        for page in &mut without_list.pages {
            page.blocks.retain(|block| {
                !(block.id == list_block.id && block.fragment == list_block.fragment)
            });
        }
        let base = renderer
            .rasterize(&without_list, 0, CANVAS_W, CANVAS_H)
            .expect("无图目录版必须能整页光栅化");
        assert_eq!(
            band_ink(&base, band.clone()),
            0,
            "无图目录版（同一 LayoutResult 去掉图目录块）该行带必须纯白"
        );
        assert_block_only_ink(&full, &base, band.clone(), "图目录 raster 差分");

        // 差分墨带行数 == 条目数：每个条目行一段连续墨行，两段互不越行界。
        let runs = inked_row_runs(&full, band);
        assert_eq!(
            runs.len(),
            expected.len(),
            "差分墨带行数（连续墨行段数）== 条目数 {}（实测 {runs:?}）",
            expected.len()
        );
        for (index, entry) in expected.iter().enumerate() {
            let line_band = line_rows(&full, &res, list_block, index, index + 1);
            let hits = runs
                .iter()
                .filter(|run| run.start < line_band.end && line_band.start < run.end)
                .count();
            assert_eq!(
                hits, 1,
                "第 {index} 条（{}）必须有且只有一段连续墨行落在自己的行带 {line_band:?} 内（实测 runs={runs:?}）",
                entry.label
            );
        }
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
}
