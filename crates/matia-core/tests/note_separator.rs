// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **注区分隔线（30% 版心宽 / 0.5pt / 注区顶上方 0.5 行）验收**：
//! D-20 第 13 条 / T-060 规格 `docs/dev/content-format-rules.md` §1。
//!
//! 判据全部是**内容等式**（从 `PageSetup` 与注区块几何手算期望，与排版/导出/光栅产物
//! 逐项比较），不是阈值：
//!
//! | # | 断言 | 测试 |
//! |---|---|---|
//! | 1 | `RuleSegment{left,width,top,thickness}` 四个字段的内容等式（宽 == 版心宽×3/10、`left == 0`、`top == 注区块顶 − 正文字号/2`、`thickness == 500`） | [`test_note_separator_geometry`] |
//! | 2 | 无脚注文档 / 无注页**零行为**：不产 `RuleSegment`、`Page.items` 全空 | [`test_note_separator_not_on_pages_without_notes`] |
//! | 3 | 四端真渲染：PDF 描边算子逐字符、SVG `<line>` 逐字符、HTML 绝对定位 div 逐字符、GUI 光栅墨带与手算像素带逐像素；+ 局部矩形 == 整页同区域逐字节 | [`test_note_separator_four_outputs_rendered`] |
//! | 4 | 顺序：`Page.items` 里的 `RuleSegment` 在注区文本（`Page.blocks` 的注区块）**上方**（y 关系），无注页排在其后 | [`test_note_separator_order_above_notes`] |
//! | 5 | 负控制：无脚注样张（`docs/sample/lesson-3p.txt`）三形态 sha 与改前逐字节相同（`175883f9…`/`2157bec7…`/`9965415a…`） | [`test_note_separator_negative_sample_unchanged`] |
//!
//! # 规格口径（`content-format-rules.md` §1 与 D-20 第 13 条）
//!
//! | 参数 | 值 | 来源 |
//! |---|---|---|
//! | 横向范围 | **版心宽 30%**（`content_width × 3 / 10`，整数除法） | 规格明文 |
//! | 水平起点 | **版心左缘**（`left == 0`；规格未给水平对齐，取左对齐） | 任务口径（规格缺失项） |
//! | 纵向位置 | **注区块顶上方 0.5 行**（`top == 注区块 top − body_size/2`） | 规格"位于注区顶部、与正文之间留 0.5 行" |
//! | 线宽 | **0.5 pt = 500 毫点** | 任务口径（规格未给线宽） |
//!
//! 坐标口径见 `docs/dev/coordinate-contract.md`：`PageItem` 的 `left/top` 是**版心左上**
//! 为原点、y 向下、1/1000pt 的页内绝对坐标；线带占 `[top, top+thickness]`。
//!
//! 跑：`cargo test -p matia-core --test note_separator`
//!
//! 字体缺失时整组跳过（CI 会拉字体），与既有测试同约定。

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use matia_core::doc::{Node, NodeProps, Tree, SUPPORTED_FORMAT};
use matia_core::geom::Length;
use matia_core::layout::{
    layout, layout_blocks, page_point, paragraphs_from_text, Block, LayoutResult, Page, PageItem,
    PageSetup, FOOTNOTE_AREA_ID,
};
use matia_core::raster::{RasterImage, RasterRect, Renderer};
use matia_core::render::registry::{Capabilities, ExportOpts, ExporterId, Registry};
use skrifa::FontRef;
use std::path::{Path, PathBuf};

/// 画布尺寸取桌面壳层常用值（1024×1448，A4 近似满幅），与 `tests/raster_rule.rs` 同口径。
const CANVAS_W: u32 = 1024;
const CANVAS_H: u32 = 1448;

// ---------------------------------------------------------------------------
// 夹具
// ---------------------------------------------------------------------------

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn asset(rel: &str) -> PathBuf {
    repo_root().join(rel)
}

/// 正文中文字体（缺少时整组跳过）。
fn font_bytes() -> Option<Vec<u8>> {
    let bytes = std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf")).ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

fn with_font<T>(f: impl FnOnce(&FontRef<'_>) -> T) -> Option<T> {
    let bytes = font_bytes()?;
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

/// 版心高可调的小 A4（页宽/边距保持默认；小版心 → 少量正文就能翻页）。
fn setup_with_content_pt(content_pt: i32) -> PageSetup {
    let mut s = PageSetup::a4_default();
    s.height = s.margin + s.margin + Length::from_pt(content_pt);
    s
}

/// 文档构造器：`Document > Section`，段落与注文都是 Section 的直接子节点
/// （与 `tests/footnotes.rs` 的 v1 节点约定相同）。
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

    /// 加一条注文（Section 的直接子节点：不进任何正文块）。
    fn note(&mut self, text: &str) -> usize {
        let id = self.id("fn");
        let index = self.nodes.len();
        self.nodes.push(node(&id, "Footnote", Some(1), text));
        index
    }

    fn tree(self) -> Tree {
        Tree {
            nodes: self.nodes,
            format_version: SUPPORTED_FORMAT,
        }
    }
}

/// 一页里的注区分隔线（`RuleSegment`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Seg {
    left: Length,
    width: Length,
    top: Length,
    thickness: Length,
}

fn segments(page: &Page) -> Vec<Seg> {
    page.items
        .iter()
        .filter_map(|item| match item {
            PageItem::RuleSegment {
                left,
                width,
                top,
                thickness,
            } => Some(Seg {
                left: *left,
                width: *width,
                top: *top,
                thickness: *thickness,
            }),
            _ => None,
        })
        .collect()
}

/// 页底注区块（`Page.blocks` 里 `id == FOOTNOTE_AREA_ID` 的那条）。
fn note_block(res: &LayoutResult, page: usize) -> Option<&Block> {
    res.pages
        .get(page)?
        .blocks
        .iter()
        .find(|block| block.id == FOOTNOTE_AREA_ID)
}

/// 逐页判断：该页有没有注区块；返回与 `res.pages` 等长的 bool 序列。
fn pages_with_notes(res: &LayoutResult) -> Vec<bool> {
    (0..res.pages.len())
        .map(|page| note_block(res, page).is_some())
        .collect()
}

// ---------------------------------------------------------------------------
// 坐标/像素手算（只依赖公开契约，不调用渲染器内部函数）
// ---------------------------------------------------------------------------

/// **手算 L2→L3**（`docs/dev/coordinate-contract.md` §1.5）：纸张等比缩放后居中。
fn l2_to_px(setup: &PageSetup, w: u32, h: u32, x_pt: f64, y_pt: f64) -> (f64, f64) {
    let page_w = setup.width.to_pt_f64();
    let page_h = setup.height.to_pt_f64();
    let scale = (f64::from(w) / page_w).min(f64::from(h) / page_h);
    let origin_x = (f64::from(w) - page_w * scale) * 0.5;
    let origin_y = (f64::from(h) - page_h * scale) * 0.5;
    (origin_x + x_pt * scale, origin_y + y_pt * scale)
}

/// 手算一条 `RuleSegment` 的**像素行带**：`(x0_px, x1_px, row0, rows)`。
///
/// 取整口径与 `raster::ItemCanvas::draw_rule_band` 的公开契约相同：
/// 线宽 `rows = round(thickness × scale)`（下限 1px）、整条像素带在真实线带内居中、
/// 左右缘各自四舍五入。
fn expected_px_band(setup: &PageSetup, w: u32, h: u32, seg: Seg) -> (i64, i64, i64, i64) {
    let margin = setup.margin.to_pt_f64();
    let x0_pt = margin + seg.left.to_pt_f64();
    let x1_pt = margin + (seg.left + seg.width).to_pt_f64();
    let y0_pt = margin + seg.top.to_pt_f64();
    let y1_pt = y0_pt + seg.thickness.to_pt_f64();
    let (x0_px, _) = l2_to_px(setup, w, h, x0_pt, 0.0);
    let (x1_px, _) = l2_to_px(setup, w, h, x1_pt, 0.0);
    let (_, top_px) = l2_to_px(setup, w, h, 0.0, y0_pt);
    let (_, bottom_px) = l2_to_px(setup, w, h, 0.0, y1_pt);
    let band_h = bottom_px - top_px;
    let rows = (band_h.round() as i64).max(1);
    let row0 = (top_px + (band_h - rows as f64) * 0.5).round() as i64;
    (x0_px.round() as i64, x1_px.round() as i64, row0, rows)
}

/// 有墨（灰度 > 0，不看阈值）的行号。
fn ink_rows(img: &RasterImage) -> Vec<usize> {
    let w = img.width as usize;
    (0..img.height as usize)
        .filter(|&y| img.gray[y * w..(y + 1) * w].iter().any(|&v| v > 0))
        .collect()
}

/// `rect` 区域的灰度子块。
fn sub_gray(full: &RasterImage, rect: RasterRect) -> Vec<u8> {
    let mut out = Vec::with_capacity(rect.width as usize * rect.height as usize);
    for row in 0..rect.height as usize {
        let y = rect.y as usize + row;
        let start = y * full.width as usize + rect.x as usize;
        out.extend_from_slice(&full.gray[start..start + rect.width as usize]);
    }
    out
}

/// 期望的分隔线几何（**独立手算**，只吃 `PageSetup` 与注区块 top；不读 `RuleSegment`）。
///
/// - `left = 0`（版心左缘）；
/// - `width = content_width × 3 / 10`（30% 版心宽，整数除法）；
/// - `top = 注区块 top − body_size / 2`（注区顶上方 0.5 行）；
/// - `thickness = 500`（0.5 pt）。
fn expected_seg(setup: &PageSetup, note_block_top: Length) -> Seg {
    Seg {
        left: Length::ZERO,
        width: Length::from_milli(setup.content_width().milli() * 3 / 10),
        top: Length::from_milli(note_block_top.milli() - setup.body_size.milli() / 2),
        thickness: Length::from_milli(500),
    }
}

// ---------------------------------------------------------------------------
// 判据 1：四个字段的内容等式（宽 == 版心宽×3/10、left==0、top 与注区块顶的关系、
//          thickness==500）
// ---------------------------------------------------------------------------

/// **`RuleSegment` 几何内容等式**：真实排版产出的分隔线，四个字段逐个等于规格手算值。
///
/// 断言链：
/// - 一页有注 → 恰好 1 条 `RuleSegment`；
/// - `width.milli() == content_width.milli() * 3 / 10`（30% 版心宽，**不是**"差不多窄"）；
/// - `left == 0`（版心左缘）；
/// - `top + body_size/2 == 注区块 top`（注区顶上方 0.5 行），且线带底 ≤ 注区块顶
///   （不压注文）；
/// - `thickness.milli() == 500`（0.5pt）；
/// - 换一个正文字号（12pt）再验一次：`half_line` 随**正文字号**变（== 6000），
///   证明它是"0.5 行"而不是某个写死的数。
#[test]
fn test_note_separator_geometry() {
    let Some(()) = with_font(|font| {
        let mut b = Builder::new();
        b.plain("这一段正文带一条脚注引用，用来验证注区分隔线几何。", 1);
        b.note("这是一条很短的脚注。");
        let tree = b.tree();

        // ① A4 默认（正文 10.5pt = 10500）。
        let setup = PageSetup::a4_default();
        let res = layout(&tree, font, &setup);
        assert_eq!(res.pages.len(), 1, "夹具前提：这段内容只排 1 页");
        let segs = segments(&res.pages[0]);
        assert_eq!(
            segs.len(),
            1,
            "有注页必须恰好产 1 条 RuleSegment（实得 {segs:?}）"
        );
        let seg = segs[0];
        let note = note_block(&res, 0).expect("有注页必须有注区块（FOOTNOTE_AREA_ID）");
        let expected = expected_seg(&setup, note.top);
        assert_eq!(
            seg.width.milli(),
            setup.content_width().milli() * 3 / 10,
            "分隔线宽必须 == 版心宽×3/10（版心宽 {} milli，实得 {} milli）",
            setup.content_width().milli(),
            seg.width.milli()
        );
        assert_eq!(
            seg.width,
            expected.width,
            "分隔线宽必须 == 独立手算的 30% 版心宽（{} milli）",
            expected.width.milli()
        );
        assert_eq!(
            seg.left,
            Length::ZERO,
            "分隔线必须从版心左缘起（left == 0）"
        );
        assert_eq!(
            seg.top.milli() + setup.body_size.milli() / 2,
            note.top.milli(),
            "分隔线带顶 + 正文字号/2 必须 == 注区块 top（注区顶上方 0.5 行的内容等式；\
             seg.top={}、注区块 top={}、正文字号={}）",
            seg.top.milli(),
            note.top.milli(),
            setup.body_size.milli()
        );
        assert_eq!(
            seg.top,
            expected.top,
            "分隔线 top 必须 == 注区块 top − body_size/2（独立手算 {} milli）",
            expected.top.milli()
        );
        assert_eq!(
            seg.thickness.milli(),
            500,
            "分隔线线宽必须 == 0.5pt = 500 milli（D-20 的既定口径）"
        );
        // 几何样例落进测试日志（`--nocapture` 可读；与报告里的实测值同源）。
        eprintln!(
            "注区分隔线几何：left={} width={} top={} thickness={}（版心宽 {}、注区块 top {}、正文字号 {}）",
            seg.left.milli(),
            seg.width.milli(),
            seg.top.milli(),
            seg.thickness.milli(),
            setup.content_width().milli(),
            note.top.milli(),
            setup.body_size.milli()
        );
        // 不压注文：线带（top..top+thickness）整体在注区块顶之上。
        assert!(
            seg.top.milli() + seg.thickness.milli() <= note.top.milli(),
            "分隔线带不得压进注区块：线带底 {} 必须 ≤ 注区块顶 {}",
            seg.top.milli() + seg.thickness.milli(),
            note.top.milli()
        );

        // ② 换正文字号 12pt（12000）：「0.5 行」必须跟着变（6000），版心宽不变。
        let mut setup12 = PageSetup::a4_default();
        setup12.body_size = Length::from_milli(12_000);
        let res12 = layout(&tree, font, &setup12);
        let segs12 = segments(&res12.pages[0]);
        assert_eq!(segs12.len(), 1, "12pt 正文的含注页同样恰好 1 条");
        let note12 = note_block(&res12, 0).expect("12pt 正文的含注页必须有注区块");
        assert_eq!(
            segs12[0].top.milli() + 6_000,
            note12.top.milli(),
            "half_line 必须 == 正文字号/2 = 6000（不是写死的 5250）"
        );
        assert_eq!(
            segs12[0].width.milli(),
            setup12.content_width().milli() * 3 / 10,
            "30% 版心宽不随正文字号变"
        );
    }) else {
        return;
    };
}

// ---------------------------------------------------------------------------
// 判据 2：无脚注文档 / 无注页零行为
// ---------------------------------------------------------------------------

/// **负控制：没有注文本产不出分隔线**。
///
/// 两个形状：
/// 1. 完全无脚注的文档（真实排版 + 多页）→ 所有页 `items` 全空（没有 `RuleSegment`）；
/// 2. 只有第 1 页带引用的多页文档 → 只有第 1 页有注区块且有 1 条 `RuleSegment`，
///    其余无注页 `items` 全空（"有注页才产、无注页不产"的逐页等价）。
#[test]
fn test_note_separator_not_on_pages_without_notes() {
    let Some(()) = with_font(|font| {
        // ① 完全无脚注：长正文排成多页。
        let mut text = String::new();
        for i in 0..24 {
            text.push_str(&format!("第{i}段无脚注正文，用来铺满多页验证零行为。\n\n"));
        }
        let blocks = paragraphs_from_text(&text);
        let no_note = layout_blocks(&blocks, font, &PageSetup::a4_default());
        assert!(
            no_note.pages.len() >= 2,
            "夹具前提：无脚注长文必须多页（实得 {} 页）",
            no_note.pages.len()
        );
        for (page_index, page) in no_note.pages.iter().enumerate() {
            assert!(
                page.items.is_empty(),
                "无脚注文档第 {page_index} 页不得有任何 PageItem（实得 {:?}）",
                page.items
            );
            assert!(
                segments(page).is_empty(),
                "无脚注文档第 {page_index} 页不得有 RuleSegment"
            );
            assert!(
                note_block(&no_note, page_index).is_none(),
                "无脚注文档第 {page_index} 页不得有注区块"
            );
        }

        // ② 只有第 1 页带一条引用：多页正文，注只落第 1 页。
        let mut b = Builder::new();
        b.plain("第一页正文带一条脚注引用。", 1);
        b.note("这条注只应出现在第一页。");
        for i in 0..24 {
            b.plain(&format!("第{i}段无引用正文，只占页不产注。"), 0);
        }
        let tree = b.tree();
        let mixed = layout(&tree, font, &setup_with_content_pt(120));
        assert!(
            mixed.pages.len() >= 2,
            "夹具前提：混合文档必须多页（实得 {} 页）",
            mixed.pages.len()
        );
        let with_notes = pages_with_notes(&mixed);
        assert_eq!(
            with_notes,
            {
                let mut v = vec![false; mixed.pages.len()];
                v[0] = true;
                v
            },
            "夹具前提：只有第 1 页有注（实得 {with_notes:?}）"
        );
        for (page_index, page) in mixed.pages.iter().enumerate() {
            let want = usize::from(with_notes[page_index]);
            assert_eq!(
                segments(page).len(),
                want,
                "第 {page_index} 页的 RuleSegment 数必须 == 该页是否含注（{want}；实得 {:?}）",
                segments(page)
            );
            if !with_notes[page_index] {
                assert!(
                    page.items.is_empty(),
                    "无注页第 {page_index} 页不得有任何 PageItem（零行为）"
                );
            }
        }
    }) else {
        return;
    };
}

// ---------------------------------------------------------------------------
// 判据 3：四端真渲染（PDF / SVG / HTML / GUI 光栅器）
// ---------------------------------------------------------------------------

/// **同一份 `LayoutResult` 在四个输出端都能画出注区分隔线**（R-11 门禁不许"声明支持
/// 但画不出来"）。
///
/// 断言链（期望值全部**独立手算**，只依赖 `PageSetup`、注区块 top 与公开的
/// `page_point`）：
/// - PDF：规则内容流里有一条描边算子，坐标/线宽逐字符等于手算值
///   （`q 0 0 0 RG 0.500 w x0 y m x1 y l S Q`，y 已翻成 PDF 空间）；
/// - SVG：一条 `<line>` 的 x1/y1/x2/y2/stroke-width 逐字符等于手算值；
/// - HTML：一个 `class="rule"` 绝对定位 div，`data-*` 原值逐字符等于手算值；
/// - GUI 光栅器：分隔线像素带**有墨**且**恰好**是手算行带×列带、整条 255；
///   无分隔线版（同一排版删掉 items）在同一行带**无墨**（"正文不带"）→ 两者差异
///   **只**出现在预期行带内（逐行逐字节比较）；局部矩形光栅化与整页同区域逐字节相同。
#[test]
fn test_note_separator_four_outputs_rendered() {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体必须可解析");
    let mut b = Builder::new();
    b.plain("这一段正文带一条脚注引用，用来验证四端渲染。", 1);
    b.note("这是一条很短的脚注。");
    let tree = b.tree();
    let setup = PageSetup::a4_default();
    let res = layout(&tree, &font, &setup);
    assert_eq!(res.pages.len(), 1, "夹具前提：只排 1 页");
    let note = note_block(&res, 0).expect("含注页必须有注区块");
    let seg = expected_seg(&setup, note.top);
    assert_eq!(
        segments(&res.pages[0]),
        vec![seg],
        "排版产出的分隔线必须等于独立手算几何（四端断言的前提）"
    );

    // 期望的页面坐标（L2：纸张左上、y 向下、pt）。
    let (x0_pt, y_band_pt) = page_point(&res, seg.left, seg.top);
    let (x1_pt, _) = page_point(&res, seg.left + seg.width, seg.top);
    let y_center_pt = y_band_pt + seg.thickness.to_pt_f64() / 2.0;
    let width_pt = seg.width.to_pt_f64();
    let line_width_pt = seg.thickness.to_pt_f64();

    // ---- ① PDF：描边算子逐字符 ----
    let registry = Registry::with_builtin();
    let opts = ExportOpts::new("note-separator".to_string());
    let need = Capabilities::NONE;
    let pdf = registry
        .export(ExporterId::Pdf, &res, &font, &opts, &need)
        .expect("含注文档 PDF 导出必须成功（R-11 门禁已放行 RuleSegment）");
    let pdf_y = setup.height.to_pt_f64() - y_center_pt;
    let expected_pdf = format!(
        "q 0 0 0 RG {line_width_pt:.3} w {x0_pt:.3} {pdf_y:.3} m {x1_pt:.3} {pdf_y:.3} l S Q"
    );
    let pdf_text = String::from_utf8_lossy(&pdf);
    assert!(
        pdf_text.contains(&expected_pdf),
        "PDF 必须含分隔线描边算子（期望 {expected_pdf:?}）"
    );

    // ---- ② SVG：`<line>` 逐字符 ----
    let svg = registry
        .export(ExporterId::Svg, &res, &font, &opts, &need)
        .expect("含注文档 SVG 导出必须成功");
    let expected_svg = format!(
        "<line x1=\"{x0_pt:.3}\" y1=\"{y_center_pt:.3}\" x2=\"{x1_pt:.3}\" \
y2=\"{y_center_pt:.3}\" stroke=\"#000000\" stroke-width=\"{line_width_pt:.3}\"/>"
    );
    let svg_text = String::from_utf8_lossy(&svg);
    assert!(
        svg_text.contains(&expected_svg),
        "SVG 必须含分隔线 <line>（期望 {expected_svg:?}）"
    );

    // ---- ③ HTML：绝对定位 div（data-* 原值逐字符） ----
    let html = registry
        .export(ExporterId::Html, &res, &font, &opts, &need)
        .expect("含注文档 HTML 导出必须成功");
    let expected_html_prefix = format!(
        "class=\"rule\" data-x-pt=\"{x0_pt:.3}\" data-page-y=\"{y_band_pt:.3}\" \
data-width-pt=\"{width_pt:.3}\" data-thickness-pt=\"{line_width_pt:.3}\""
    );
    let html_text = String::from_utf8_lossy(&html);
    assert!(
        html_text.contains(&expected_html_prefix),
        "HTML 必须含分隔线的绝对定位元素（期望 {expected_html_prefix:?}）"
    );
    assert!(
        html_text.contains("position:absolute;"),
        "HTML 分隔线必须是绝对定位元素（与 Rule 同一风格）"
    );

    // ---- ④ GUI 光栅器：墨带逐像素 + 与无分隔线版逐字节比较 ----
    let renderer = Renderer::new(&bytes).expect("字体必须可解析（光栅器）");
    let full = renderer
        .rasterize(&res, 0, CANVAS_W, CANVAS_H)
        .expect("整页光栅化必须成功");
    let mut without = res.clone();
    without.pages[0].items.clear();
    let base = renderer
        .rasterize(&without, 0, CANVAS_W, CANVAS_H)
        .expect("无分隔线版光栅化必须成功");

    let (x0_px, x1_px, row0, rows) = expected_px_band(&setup, CANVAS_W, CANVAS_H, seg);
    assert!(
        x0_px > 0 && x1_px < i64::from(CANVAS_W) && row0 > 0 && row0 + rows < i64::from(CANVAS_H),
        "夹具前提：整条分隔线（含前后各一行）必须落在画布内，实得 x=[{x0_px},{x1_px}) \
y=[{row0},{}]",
        row0 + rows
    );
    assert!(
        x1_px - x0_px > 60,
        "夹具前提：30% 版心宽在 A4@1024 下应 ~82px（实得 {}）",
        x1_px - x0_px
    );
    assert!(rows >= 1, "夹具前提：0.5pt 至少占 1px（实得 {rows}）");

    // ④a 无分隔线版在同一行带必须**无墨**（"正文不带"）。
    for y in row0..row0 + rows {
        let y = y as usize;
        let row = &base.gray[y * CANVAS_W as usize..(y + 1) * CANVAS_W as usize];
        assert!(
            row.iter().all(|&v| v == 0),
            "无分隔线版第 {y} 行必须无墨（分隔线的墨只能来自 RuleSegment）"
        );
    }
    // ④b 有墨的行恰好是手算行带，且行带内 x 范围恰好是 [x0,x1)、像素是全墨 255。
    for y in row0..row0 + rows {
        let y_usize = y as usize;
        let full_row = &full.gray[y_usize * CANVAS_W as usize..(y_usize + 1) * CANVAS_W as usize];
        for (x, &got) in full_row.iter().enumerate() {
            let want = if (x0_px..x1_px).contains(&(x as i64)) {
                255
            } else {
                0
            };
            assert_eq!(
                got, want,
                "分隔线像素必须恰好落在手算行带/列带内（行 {y}、列 {x}）"
            );
        }
    }
    // ④c 差异**只**在预期行带：其余每一行与无分隔线版逐字节相同。
    for y in 0..CANVAS_H as usize {
        if (row0..row0 + rows).contains(&(y as i64)) {
            continue;
        }
        let start = y * CANVAS_W as usize;
        let end = start + CANVAS_W as usize;
        assert_eq!(
            &full.gray[start..end],
            &base.gray[start..end],
            "行 {y} 不在分隔线行带内，像素必须与无分隔线版逐字节相同"
        );
    }
    // ④d 墨像素总数差 == 行数 × 列数（没有半覆盖灰阶）。
    let expected_ink = (rows * (x1_px - x0_px)) as usize;
    assert_eq!(
        full.ink_pixels(0) - base.ink_pixels(0),
        expected_ink,
        "整页多出来的墨必须恰好 = 分隔线 {rows} 行 × {} 列",
        x1_px - x0_px
    );
    // ④e 分隔线真的落在那几行（不是别处也画了一条）。
    let seg_rows: Vec<usize> = (row0..row0 + rows).map(|y| y as usize).collect();
    assert!(
        seg_rows.iter().all(
            |y| full.gray[y * CANVAS_W as usize..(y + 1) * CANVAS_W as usize]
                .iter()
                .any(|&v| v > 0)
        ),
        "分隔线的每个手算行都必须有墨"
    );
    // ④f 局部矩形光栅化 == 整页同区域逐字节（T-E7 不变量对 RuleSegment 同样成立）。
    let rect = RasterRect {
        x: (x0_px - 6) as u32,
        y: (row0 - 2) as u32,
        width: (x1_px - x0_px + 12) as u32,
        height: (rows + 4) as u32,
    };
    let partial = renderer
        .rasterize_rect(&res, 0, CANVAS_W, CANVAS_H, rect)
        .expect("局部矩形光栅化必须成功");
    assert_eq!(
        (partial.width, partial.height),
        (rect.width, rect.height),
        "局部图尺寸必须等于矩形"
    );
    assert_eq!(
        partial.gray,
        sub_gray(&full, rect),
        "局部光栅化必须与整页光栅化的同区域逐字节相同（含 RuleSegment）"
    );
    assert!(
        partial.ink_pixels(0) > 0,
        "分隔线矩形必须真的含墨（否则逐字节相等是空对空）"
    );
    // 负控制：正文行带（远离分隔线）没有多出来的墨。
    let body_ink_rows = ink_rows(&base);
    assert!(!body_ink_rows.is_empty(), "前提：正文必须有墨");
    for y in &body_ink_rows {
        assert!(
            !(row0..row0 + rows).contains(&(*y as i64)),
            "正文墨行 {y} 不得与分隔线行带重叠（否则四端断言不独立）"
        );
    }
}

// ---------------------------------------------------------------------------
// 判据 4：顺序（线在注区文本上方）
// ---------------------------------------------------------------------------

/// **顺序判据**：`Page.items` 里的 `RuleSegment` 必须在注区文本**上方**。
///
/// 注区文本今天走 `Page.blocks`（`FOOTNOTE_AREA_ID` 的块），所以"顺序"的可观测形态是
/// **y 坐标关系**：分隔线带底 `top + thickness` ≤ 注区块顶 `block.top`，即线在注文
/// 之前（上方）。同时钉住：有注页的 `items` 里恰好一条分隔线，且它排在其它 item
/// （若有）之后不影响"上方"关系——这里用真实含注页逐项检查。
#[test]
fn test_note_separator_order_above_notes() {
    let Some(()) = with_font(|font| {
        let mut b = Builder::new();
        b.plain(
            "这一段正文带两条脚注引用，用来验证分隔线与注文的上下关系。",
            2,
        );
        b.note("这是第一条很短的脚注。");
        b.note("这是第二条很短的脚注。");
        let tree = b.tree();
        let setup = PageSetup::a4_default();
        let res = layout(&tree, font, &setup);
        assert_eq!(res.pages.len(), 1, "夹具前提：只排 1 页");
        let page = &res.pages[0];

        let seg_index = page
            .items
            .iter()
            .position(|item| matches!(item, PageItem::RuleSegment { .. }))
            .expect("含注页必须有 RuleSegment");
        let note_index = page
            .blocks
            .iter()
            .position(|block| block.id == FOOTNOTE_AREA_ID)
            .expect("含注页必须有注区块");
        assert_eq!(
            page.blocks
                .iter()
                .filter(|block| block.id == FOOTNOTE_AREA_ID)
                .count(),
            1,
            "一页恰好一个注区块"
        );
        assert_eq!(segments(page).len(), 1, "一页恰好一条分隔线");

        let seg = segments(page)[0];
        let note = &page.blocks[note_index];
        assert_eq!(
            seg.top,
            expected_seg(&setup, note.top).top,
            "顺序判据的前提：分隔线 top == 注区块顶 − body_size/2"
        );
        assert!(
            seg.top.milli() + seg.thickness.milli() <= note.top.milli(),
            "分隔线（items 下标 {seg_index}，线带 [{}..{}]）必须在注区文本块\
             （blocks 下标 {note_index}，顶 {}）上方",
            seg.top.milli(),
            seg.top.milli() + seg.thickness.milli(),
            note.top.milli()
        );
        // 注区块里有行 → 注区文本真的存在（不是空块）。
        assert!(
            !note.lines.is_empty(),
            "注区块必须真的有注文行（否则上方关系无意义）"
        );
        // 注区块是页底最后一块：所有正文块都在它之前（注区在最下）。
        assert_eq!(
            note_index,
            page.blocks.len() - 1,
            "注区块必须是页底最后一块（y 向下：它最靠下）"
        );
        // 逐条注文行再核一次：第一条注文基线在分隔线下方。
        let first_baseline = note.lines[0].baseline;
        assert!(
            first_baseline.milli() > seg.top.milli(),
            "注文首行基线 {first_baseline:?} 必须在分隔线上方（y 向下：更大）"
        );
    }) else {
        return;
    };
}

// ---------------------------------------------------------------------------
// 判据 5（负控制）：无脚注样张三形态 sha 与改前逐字节相同
// ---------------------------------------------------------------------------

/// **无脚注样张零字节变化**：`docs/sample/lesson-3p.txt`（无表/无图/无注）经真实排版 +
/// 三个内置导出器后，PDF/SVG/HTML 的 SHA-256 与改前基线逐字节相同。
///
/// 金标 = `tests/pdf_text_100.rs::test_no_generated_block_document_unchanged` 与
/// `tests/image_pipeline.rs` 使用的同一组值（T-072 有意重 bless 后的样张基线，
/// 见 `docs/dev/visual-baseline.md`）。含注文档才产 `RuleSegment`，所以样张的
/// `Page.items` 必须仍全空 —— 这是"分隔线不改任何既有产物"的黄金判据。
#[test]
fn test_note_separator_negative_sample_unchanged() {
    const GOLDEN_PDF: &str = "175883f948830aa6ddc07c42fc06361e5890d3e51bbd13f349b4c7470af8f39e";
    const GOLDEN_SVG: &str = "2157bec76f44e4788ad69374c5d347f30c6c830c26a03620e609957b931b3258";
    const GOLDEN_HTML: &str = "9965415ad7b9c2cfee43dde325368ddc726bfd262c196eefb362b7bc1a9c5510";

    let Some(font_bytes) = font_bytes() else {
        return;
    };
    let font = FontRef::new(&font_bytes).expect("样张字体必须可解析");
    let text = std::fs::read_to_string(asset("docs/sample/lesson-3p.txt"))
        .expect("样张缺失：docs/sample/lesson-3p.txt");
    let blocks = paragraphs_from_text(&text);
    let res = layout_blocks(&blocks, &font, &PageSetup::a4_default());
    assert_eq!(res.pages.len(), 3, "样张必须仍是 3 页");
    assert!(
        res.pages.iter().all(|page| page.items.is_empty()),
        "无脚注样张不得有 PageItem（分隔线只能产在有注页）：{:?}",
        res.pages.iter().map(|page| &page.items).collect::<Vec<_>>()
    );

    let registry = Registry::with_builtin();
    let opts = ExportOpts::new("lesson-3p".to_string());
    let need = Capabilities::NONE;
    let pdf = registry
        .export(ExporterId::Pdf, &res, &font, &opts, &need)
        .expect("样张 PDF 导出必须成功");
    let svg = registry
        .export(ExporterId::Svg, &res, &font, &opts, &need)
        .expect("样张 SVG 导出必须成功");
    let html = registry
        .export(ExporterId::Html, &res, &font, &opts, &need)
        .expect("样张 HTML 导出必须成功");
    assert_eq!(
        sha256(&pdf),
        GOLDEN_PDF,
        "无脚注样张 PDF 必须逐字节不变（分隔线不得改变既有产物）"
    );
    assert_eq!(
        sha256(&svg),
        GOLDEN_SVG,
        "无脚注样张 SVG 必须逐字节不变（分隔线不得改变既有产物）"
    );
    assert_eq!(
        sha256(&html),
        GOLDEN_HTML,
        "无脚注样张 HTML 必须逐字节不变（分隔线不得改变既有产物）"
    );
}

// ---------------------------------------------------------------- SHA-256

/// SHA-256（FIPS 180-4）；正确性由上面的三个金标常量（与 `shasum -a 256` 一致）保证。
fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let b = &chunk[i * 4..i * 4 + 4];
            *slot = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|value| format!("{value:08x}")).collect()
}
