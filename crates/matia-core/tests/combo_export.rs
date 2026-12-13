// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **R-41④ 组合场景四端 e2e**：同一个 `LayoutResult` 里**同一页同时有**
//! `PageItem::Image` 与 `PageItem::Furniture`，分别过 PDF / SVG / HTML 导出与 GUI 光栅器。
//!
//! 为什么要有这个文件：图（T-075）与页眉页脚（TD-16/T-077）各自有一条独立的四端验收，
//! 但 `layout_with_options`（R-39）之前两条路径只能二选一。统一入口让它们同页共存后，
//! "两条渲染通道互不吞掉对方"必须由**同一个** `LayoutResult` 端到端钉住，否则单通道测试
//! 各自全绿而组合产物丢一半（例如 PDF 的 `/Contents` 数组漏挂 furniture 流）。
//!
//! 判据全部是**内容等式**，不是阈值/近似：
//!
//! 1. [`test_combo_pdf_has_image_and_furniture`]：PDF 字节里 `/Subtype /Image` 数量
//!    == `PageItem::Image` 数量；9pt 页眉算子 `0.009000 0 0 0.009000` 数量 ==
//!    Furniture 字形数（每个字形一条 `cm`）；XObject 宽高 == 像素尺寸。
//! 2. [`test_combo_svg_has_image_and_furniture`]：SVG `<image ` 数量 == Image 数量，
//!    `class="furniture"` 分组数 == Furniture 块数（页眉 + 页脚各一组）。
//! 3. [`test_combo_html_has_image_and_furniture`]：HTML `<img ` 与 `class="furniture"`
//!    的数量同上。
//! 4. [`test_combo_raster_has_image_and_header_ink`]：GUI 光栅器里页眉带/页脚带都有墨
//!    （且仅资源版这两带**纯白**）；图的目标像素矩形由 `page_point` + 独立的
//!    "scale=min、纸张居中" 手算得到，与"同一 `LayoutResult` 去掉 Image 后的差分包围盒"
//!    逐边相差 ≤1px，矩形内（内缩 1px）每个像素都有墨。
//!
//! 负控制（各自断言在对应测试里）：
//! - 仅 resources（`furniture.enabled = false`）→ 无页眉带/无 furniture 标记/无 9pt 算子；
//! - 仅 furniture（`resources = None`）→ 无 image XObject / 无 `<image `/`<img `。
//!
//! 字体缺失（LFS 未拉取）时按仓内既有约定跳过依赖字体的用例，而不是伪造排版结果。
//!
//! 跑：`cargo test -p matia-core --test combo_export`

use std::collections::BTreeMap;

use matia_core::doc::resources::DecodedImage;
use matia_core::doc::{Node, NodeProps, Tree, SUPPORTED_FORMAT};
use matia_core::geom::Length;
use matia_core::layout::{
    self, page_point, FurnitureOpts, GlyphBox, LayoutOptions, LayoutResult, PageImage, PageItem,
    PageSetup, FURNITURE_HEADER_ID,
};
use matia_core::raster::{RasterImage, Renderer};
use matia_core::render::html::{to_single_html, Timeline};
use matia_core::render::registry::{Capabilities, ExportOpts, ExporterId, Registry};
use matia_core::render::svg::all_pages_to_svg;
use skrifa::FontRef;

/// 书名（容器 manifest `title`）：偶数页页眉用；夹具是单页（奇数页），所以只用于导出标题。
const DOC_TITLE: &str = "组合四端验收书名";
/// `Figure` 节点的 `text` = 资源名（T-017 输入契约）。
const FIGURE_RESOURCE: &str = "figs/combo.png";
/// 光栅器画布：桌面壳层常用值（A4 近似满幅），与 `tests/raster_image.rs` 同口径。
const CANVAS_W: u32 = 1024;
const CANVAS_H: u32 = 1448;
const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";

// ---------------------------------------------------------------- 夹具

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

/// 组合夹具：`Document > Section > [Heading1, Paragraph, Figure, Caption, Paragraph]`。
///
/// 单页 A4 上同时出现 `PageItem::Image` 与 `PageItem::Furniture`（页眉 = `第一章`、
/// 页脚 = 页码 `1`），正好覆盖"同页两条非正文通道共存"。
fn combo_tree() -> Tree {
    let mut heading = node("h-0003", "Heading", Some(1), "第一章");
    heading.props.heading_level = Some(1);
    Tree {
        nodes: vec![
            node("doc-0001", "Document", None, ""),
            node("sec-0002", "Section", Some(0), ""),
            heading,
            node(
                "p-0004",
                "Paragraph",
                Some(1),
                "组合场景验收：同一页上同时有图与页眉页脚。",
            ),
            node("fig-0005", "Figure", Some(1), FIGURE_RESOURCE),
            node("cap-0006", "FigureCaption", Some(1), "组合图说明"),
            node(
                "p-0007",
                "Paragraph",
                Some(1),
                "图后的正文，保证页面上有正文流。",
            ),
        ],
        format_version: SUPPORTED_FORMAT,
    }
}

/// 200×150 全不透明深色图：光栅化后目标矩形内每个像素墨值都 > 0，
/// 于是"去掉 Image 后与整页的差分包围盒"就是图的目标矩形（不会被纸白像素削弱边界）。
fn image_200x150() -> DecodedImage {
    let (width_px, height_px) = (200u32, 150u32);
    DecodedImage {
        width_px,
        height_px,
        rgba: [32u8, 32, 32, 255].repeat((width_px * height_px) as usize),
    }
}

fn image_resources() -> BTreeMap<String, DecodedImage> {
    let mut map = BTreeMap::new();
    map.insert(FIGURE_RESOURCE.to_string(), image_200x150());
    map
}

fn furniture_enabled() -> FurnitureOpts<'static> {
    FurnitureOpts {
        doc_title: Some(DOC_TITLE),
        enabled: true,
    }
}

fn furniture_disabled() -> FurnitureOpts<'static> {
    FurnitureOpts {
        doc_title: Some(DOC_TITLE),
        enabled: false,
    }
}

/// 组合入口：图资源表 + 页眉页脚**同时**生效（`layout_with_options`）。
fn layout_combined(font: &FontRef<'_>) -> LayoutResult {
    let setup = PageSetup::a4_default();
    let tree = combo_tree();
    let resources = image_resources();
    let options = LayoutOptions {
        resources: Some(&resources),
        furniture: Some(furniture_enabled()),
    };
    let (res, diagnostics) = layout::layout_with_options(&tree, font, &setup, &options)
        .expect("组合入口（图 + 页眉页脚）必须成功");
    assert!(
        diagnostics.is_empty(),
        "组合场景的合法夹具不得有诊断：{diagnostics:?}"
    );
    assert_combo_premises(&res, font);
    res
}

/// 负控制 A：只有 resources，`furniture.enabled = false`（与"无页眉页脚"入口级等价）。
fn layout_resources_only(font: &FontRef<'_>) -> LayoutResult {
    let setup = PageSetup::a4_default();
    let tree = combo_tree();
    let resources = image_resources();
    let options = LayoutOptions {
        resources: Some(&resources),
        furniture: Some(furniture_disabled()),
    };
    let (res, diagnostics) =
        layout::layout_with_options(&tree, font, &setup, &options).expect("仅资源入口必须成功");
    assert!(
        diagnostics.is_empty(),
        "仅资源版不得有诊断：{diagnostics:?}"
    );
    assert_eq!(
        furniture_item_count(&res),
        0,
        "furniture.enabled=false 不得产 PageItem::Furniture"
    );
    assert_eq!(image_item_count(&res), 1, "仅资源版仍必须有 1 张图");
    res
}

/// 负控制 B：只有 furniture（`resources = None`），`Figure` 不进排版。
fn layout_furniture_only(font: &FontRef<'_>) -> LayoutResult {
    let setup = PageSetup::a4_default();
    let tree = combo_tree();
    let options = LayoutOptions {
        resources: None,
        furniture: Some(furniture_enabled()),
    };
    let (res, diagnostics) =
        layout::layout_with_options(&tree, font, &setup, &options).expect("仅页眉页脚入口必须成功");
    assert!(
        diagnostics.is_empty(),
        "仅 furniture 版不得有诊断：{diagnostics:?}"
    );
    assert_eq!(
        image_item_count(&res),
        0,
        "resources=None 不得产 PageItem::Image"
    );
    assert_eq!(
        furniture_item_count(&res),
        2,
        "仅 furniture 版仍必须有页眉 + 页脚两条 PageItem::Furniture"
    );
    res
}

// ---------------------------------------------------------------- 断言助手

/// 全文档 `PageItem::Image`：`(页下标, &PageImage)`。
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

fn image_item_count(res: &LayoutResult) -> usize {
    images(res).len()
}

/// 全文档 `PageItem::Furniture` 块数（页眉 + 页脚各一条 = 2）。
fn furniture_item_count(res: &LayoutResult) -> usize {
    res.pages
        .iter()
        .flat_map(|page| page.items.iter())
        .filter(|item| matches!(item, PageItem::Furniture(_)))
        .count()
}

/// 全文档 Furniture（页眉/页脚）的字形，按渲染器的遍历顺序。
fn furniture_glyphs(res: &LayoutResult) -> Vec<&GlyphBox> {
    res.pages
        .iter()
        .flat_map(|page| page.items.iter())
        .filter_map(|item| match item {
            PageItem::Furniture(block) => Some(block),
            _ => None,
        })
        .flat_map(|block| block.lines.iter())
        .flat_map(|line| line.glyphs.iter())
        .collect()
}

/// 夹具前提（内容等式）：1 页、同页同时有 Image 与 Furniture 页眉、Furniture 字形数可手算。
fn assert_combo_premises(res: &LayoutResult, font: &FontRef<'_>) {
    assert_eq!(
        res.pages.len(),
        1,
        "组合夹具必须恰好 1 页（否则'同页'断言没有内容）"
    );
    let page = &res.pages[0];
    assert_eq!(
        image_item_count(res),
        1,
        "组合夹具必须恰好 1 条 PageItem::Image"
    );
    assert_eq!(
        furniture_item_count(res),
        2,
        "组合夹具必须恰好 2 条 PageItem::Furniture（页眉 + 页脚）"
    );
    assert!(
        page.items
            .iter()
            .any(|item| matches!(item, PageItem::Image(_))),
        "第 1 页必须有 PageItem::Image"
    );
    assert!(
        page.items.iter().any(
            |item| matches!(item, PageItem::Furniture(block) if block.id == FURNITURE_HEADER_ID)
        ),
        "第 1 页必须有页眉 PageItem::Furniture"
    );
    let glyphs = furniture_glyphs(res);
    // 页眉 = 章名「第一章」（3 字形，自动编号前缀已剥）+ 页脚 = 页码「1」（1 字形）。
    assert_eq!(glyphs.len(), 4, "Furniture 字形数 = 页眉 3 + 页脚 1 = 4");
    let with_outline = glyphs
        .iter()
        .filter(|glyph| !matia_core::outline::glyph_path(font, glyph.gid, glyph.size).is_empty())
        .count();
    assert_eq!(
        with_outline,
        glyphs.len(),
        "页眉页脚每个字形都必须有轮廓（PDF 9pt 算子数量等式的前提）"
    );
}

/// 有墨像素（灰度 > 0）计数：`rows` 是画布行区间（半开）。
fn band_ink(img: &RasterImage, rows: core::ops::Range<usize>) -> usize {
    let w = img.width as usize;
    rows.flat_map(|row| img.gray[row * w..(row + 1) * w].iter())
        .filter(|value| **value > 0)
        .count()
}

/// 两张同尺寸画布的**逐像素差分包围盒**（含边界、闭区间），没有差异返回 `None`。
fn diff_bbox(left: &RasterImage, right: &RasterImage) -> Option<(i64, i64, i64, i64)> {
    assert_eq!(
        (left.width, left.height),
        (right.width, right.height),
        "差分要求两张画布同尺寸"
    );
    let w = left.width as usize;
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for y in 0..left.height as usize {
        for x in 0..w {
            if left.gray[y * w + x] != right.gray[y * w + x] {
                x0 = x0.min(x as i64);
                y0 = y0.min(y as i64);
                x1 = x1.max(x as i64);
                y1 = y1.max(y as i64);
            }
        }
    }
    (x0 <= x1).then_some((x0, y0, x1, y1))
}

/// 手算 L2→L3（`docs/dev/coordinate-contract.md` §1.5）：纸张等比缩放后居中。
///
/// 只依赖页面设置与画布尺寸，不读任何光栅器状态——这是"独立手算"的落点。
fn l2_to_px(setup: &PageSetup, w: u32, h: u32, x_pt: f64, y_pt: f64) -> (f64, f64) {
    let page_w = setup.width.to_pt_f64();
    let page_h = setup.height.to_pt_f64();
    let scale = (f64::from(w) / page_w).min(f64::from(h) / page_h);
    let origin_x = (f64::from(w) - page_w * scale) * 0.5;
    let origin_y = (f64::from(h) - page_h * scale) * 0.5;
    (origin_x + x_pt * scale, origin_y + y_pt * scale)
}

/// 手算一张图的目标像素矩形 `(x0, y0, x1, y1)`（半开区间）：
/// L1→L2 走公开的 [`page_point`]（与四个渲染器同一条公式），L2→L3 用上面的独立公式，
/// 四个边四舍五入到整数像素（光栅器的公开量化口径）。
fn expected_image_px_rect(
    res: &LayoutResult,
    img: &PageImage,
    w: u32,
    h: u32,
) -> (i64, i64, i64, i64) {
    let (x0_pt, y0_pt) = page_point(res, img.left, img.top);
    let (x1_pt, y1_pt) = page_point(res, img.left + img.width, img.top + img.height);
    let (x0, y0) = l2_to_px(&res.setup, w, h, x0_pt, y0_pt);
    let (x1, y1) = l2_to_px(&res.setup, w, h, x1_pt, y1_pt);
    (
        x0.round() as i64,
        y0.round() as i64,
        x1.round() as i64,
        y1.round() as i64,
    )
}

// ---------------------------------------------------------------- 1) PDF

#[test]
fn test_combo_pdf_has_image_and_furniture() {
    let Some(got) = with_font(|font| {
        let res = layout_combined(font);
        let image_count = image_item_count(&res);
        let glyph_count = furniture_glyphs(&res).len();
        let registry = Registry::with_builtin();
        let opts = ExportOpts::new(DOC_TITLE.to_string());
        let need = Capabilities::NONE;
        let export = |res: &LayoutResult| {
            registry
                .export(ExporterId::Pdf, res, font, &opts, &need)
                .expect("PDF 导出必须成功")
        };
        let combined = export(&res);
        let resources_only = export(&layout_resources_only(font));
        let furniture_only = export(&layout_furniture_only(font));
        (
            combined,
            resources_only,
            furniture_only,
            image_count,
            glyph_count,
        )
    }) else {
        return;
    };
    let (pdf, pdf_resources_only, pdf_furniture_only, image_count, glyph_count) = got;
    let text = String::from_utf8_lossy(&pdf);

    // 判据 1a：每个 PageItem::Image 一个 image XObject（本夹具唯一图 → 1 个）。
    assert_eq!(
        text.matches("/Subtype /Image").count(),
        image_count,
        "PDF 的 image XObject 数量必须 == PageItem::Image 数量"
    );
    assert!(
        text.contains("/Width 200 /Height 150"),
        "XObject 宽高必须等于像素尺寸 200×150"
    );
    // 判据 1b：9pt 页眉页脚 = 字形轮廓 + `cm [9/1000 0 0 9/1000 x y]`，一个字形一条。
    let nine_pt_operator = "0.009000 0 0 0.009000";
    assert_eq!(
        text.matches(nine_pt_operator).count(),
        glyph_count,
        "9pt 页眉算子数量必须 == Furniture 字形数（每个字形一条 cm）"
    );

    // 负控制 A：仅 resources（furniture disabled）→ 没有 9pt 页眉算子，但图仍在。
    let resources_only = String::from_utf8_lossy(&pdf_resources_only);
    assert_eq!(
        resources_only.matches(nine_pt_operator).count(),
        0,
        "furniture.enabled=false 时不得出现 9pt 页眉算子"
    );
    assert_eq!(
        resources_only.matches("/Subtype /Image").count(),
        image_count,
        "仅资源版仍必须有 image XObject"
    );
    // 负控制 B：仅 furniture（resources 空）→ 没有 image XObject，但页眉页脚仍在。
    let furniture_only = String::from_utf8_lossy(&pdf_furniture_only);
    assert_eq!(
        furniture_only.matches("/Subtype /Image").count(),
        0,
        "resources=None 时不得出现 /Subtype /Image"
    );
    assert_eq!(
        furniture_only.matches(nine_pt_operator).count(),
        glyph_count,
        "仅 furniture 版的 9pt 页眉算子数量必须不变"
    );
}

// ---------------------------------------------------------------- 2) SVG

#[test]
fn test_combo_svg_has_image_and_furniture() {
    let Some(got) = with_font(|font| {
        let res = layout_combined(font);
        let combined = all_pages_to_svg(&res, font);
        let resources_only = all_pages_to_svg(&layout_resources_only(font), font);
        let furniture_only = all_pages_to_svg(&layout_furniture_only(font), font);
        (
            combined,
            resources_only,
            furniture_only,
            image_item_count(&res),
            furniture_item_count(&res),
        )
    }) else {
        return;
    };
    let (svg, svg_resources_only, svg_furniture_only, image_count, furniture_count) = got;

    // 判据 2a：`<image>` 数量 == PageItem::Image 数量；`class="furniture"` 分组数
    // == PageItem::Furniture 块数（页眉/页脚各一个 `<g>`）。
    assert_eq!(
        svg.matches("<image ").count(),
        image_count,
        "SVG 的 <image> 数量必须 == PageItem::Image 数量"
    );
    assert_eq!(
        svg.matches("class=\"furniture\"").count(),
        furniture_count,
        "SVG 的 furniture 分组数必须 == PageItem::Furniture 块数"
    );
    // 判据 2b：同一份 SVG 里两者必须同时出现（同页共存）。
    assert!(
        svg.contains("<image ") && svg.contains("class=\"furniture\""),
        "同一份 SVG 里 <image> 与 furniture 分组必须同时出现"
    );

    // 负控制 A：仅 resources → 无 furniture 标记，图仍在。
    assert_eq!(
        svg_resources_only.matches("class=\"furniture\"").count(),
        0,
        "furniture.enabled=false 时 SVG 不得有 furniture 分组"
    );
    assert_eq!(
        svg_resources_only.matches("<image ").count(),
        image_count,
        "仅资源版 SVG 仍必须有 <image>"
    );
    // 负控制 B：仅 furniture → 无 <image>，furniture 分组仍在。
    assert_eq!(
        svg_furniture_only.matches("<image ").count(),
        0,
        "resources=None 时 SVG 不得有 <image>"
    );
    assert_eq!(
        svg_furniture_only.matches("class=\"furniture\"").count(),
        furniture_count,
        "仅 furniture 版 SVG 的 furniture 分组数必须不变"
    );
}

// ---------------------------------------------------------------- 3) HTML

#[test]
fn test_combo_html_has_image_and_furniture() {
    let Some(got) = with_font(|font| {
        let res = layout_combined(font);
        let timeline = Timeline::default();
        let combined = to_single_html(DOC_TITLE, &res, font, &timeline);
        let resources_only =
            to_single_html(DOC_TITLE, &layout_resources_only(font), font, &timeline);
        let furniture_only =
            to_single_html(DOC_TITLE, &layout_furniture_only(font), font, &timeline);
        (
            combined,
            resources_only,
            furniture_only,
            image_item_count(&res),
            furniture_item_count(&res),
        )
    }) else {
        return;
    };
    let (html, html_resources_only, html_furniture_only, image_count, furniture_count) = got;

    // 判据 3a：`<img>` 数量 == PageItem::Image 数量；furniture 分组数 == Furniture 块数。
    assert_eq!(
        html.matches("<img ").count(),
        image_count,
        "HTML 的 <img> 数量必须 == PageItem::Image 数量"
    );
    assert_eq!(
        html.matches("class=\"furniture\"").count(),
        furniture_count,
        "HTML 的 furniture 分组数必须 == PageItem::Furniture 块数"
    );
    // 判据 3b：同一份 HTML 里两者必须同时出现（同页共存）。
    assert!(
        html.contains("<img ") && html.contains("class=\"furniture\""),
        "同一份 HTML 里 <img> 与 furniture 分组必须同时出现"
    );

    // 负控制 A：仅 resources → 无 furniture 标记，图仍在。
    assert_eq!(
        html_resources_only.matches("class=\"furniture\"").count(),
        0,
        "furniture.enabled=false 时 HTML 不得有 furniture 分组"
    );
    assert_eq!(
        html_resources_only.matches("<img ").count(),
        image_count,
        "仅资源版 HTML 仍必须有 <img>"
    );
    // 负控制 B：仅 furniture → 无 <img>，furniture 分组仍在。
    assert_eq!(
        html_furniture_only.matches("<img ").count(),
        0,
        "resources=None 时 HTML 不得有 <img>"
    );
    assert_eq!(
        html_furniture_only.matches("class=\"furniture\"").count(),
        furniture_count,
        "仅 furniture 版 HTML 的 furniture 分组数必须不变"
    );
}

// ---------------------------------------------------------------- 4) GUI 光栅器

#[test]
fn test_combo_raster_has_image_and_header_ink() {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };
    let res = layout_combined(&font);
    let renderer = Renderer::new(&bytes).expect("字体必须可解析");
    let full = renderer
        .rasterize(&res, 0, CANVAS_W, CANVAS_H)
        .expect("组合页必须能整页光栅化");
    assert_eq!((full.width, full.height), (CANVAS_W, CANVAS_H));

    // ---- 页眉带：版心顶之上的行必须有墨（页眉在页边距区、负 y 不裁剪）----
    let (_, content_top_y) = full.page_to_px(&res, Length::ZERO, Length::ZERO);
    let header_band_end = content_top_y.ceil() as usize;
    assert!(
        header_band_end > 0 && header_band_end < CANVAS_H as usize,
        "夹具前提：版心顶必须落在画布内（实得 y={content_top_y}）"
    );
    assert!(
        band_ink(&full, 0..header_band_end) > 0,
        "GUI 光栅器必须画出页眉字形（版心顶之上有墨）"
    );
    // ---- 页脚带：版心底之下的行必须有墨 ----
    let (_, content_bottom_y) = full.page_to_px(&res, Length::ZERO, res.setup.content_height());
    let footer_top = content_bottom_y.ceil() as usize + 1;
    assert!(
        footer_top < CANVAS_H as usize,
        "夹具前提：版心底必须落在画布内（实得 y={content_bottom_y}）"
    );
    assert!(
        band_ink(&full, footer_top..CANVAS_H as usize) > 0,
        "GUI 光栅器必须画出页脚页码字形（版心底之下有墨）"
    );

    // ---- 负控制：仅 resources（furniture disabled）→ 页眉带/页脚带纯白 ----
    let resources_only = layout_resources_only(&font);
    let plain = renderer
        .rasterize(&resources_only, 0, CANVAS_W, CANVAS_H)
        .expect("仅资源版必须能光栅化");
    assert_eq!(
        band_ink(&plain, 0..header_band_end),
        0,
        "furniture.enabled=false 时页眉带必须纯白"
    );
    assert_eq!(
        band_ink(&plain, footer_top..CANVAS_H as usize),
        0,
        "furniture.enabled=false 时页脚带必须纯白"
    );

    // ---- 图的目标像素矩形：page_point + 独立 L2→L3 手算 ----
    let all = images(&res);
    assert_eq!(all.len(), 1, "组合夹具必须恰好 1 张图");
    let (page_index, img) = all[0];
    assert_eq!(page_index, 0, "图必须落在第 1 页（与页眉页脚同页）");
    // 图几何的独立手算（T-017 契约：96dpi 定宽 + 超版心等比缩 + 水平居中）。
    assert_eq!(img.width.milli(), 200 * 25_400 / 96, "96dpi 定宽 = 52916");
    assert_eq!(
        img.height.milli(),
        150 * img.width.milli() / 200,
        "高按像素比例缩放 = 39687"
    );
    assert_eq!(
        img.left.milli(),
        (res.setup.content_width().milli() - img.width.milli()) / 2,
        "图水平居中"
    );
    // 目标像素矩形 = page_point（公开契约）+ "scale=min、纸张居中"（独立手算）。
    let (ex0, ey0, ex1, ey1) = expected_image_px_rect(&res, img, CANVAS_W, CANVAS_H);
    assert!(
        ex0 > 0 && ey0 > 0 && ex1 < i64::from(CANVAS_W) && ey1 < i64::from(CANVAS_H),
        "夹具前提：图必须整幅落在画布内（实得 [{ex0},{ex1})×[{ey0},{ey1})）"
    );

    // ---- 同一 LayoutResult 去掉 Image items → 差分包围盒 == 图目标矩形（误差 ≤1px）----
    let mut without_image = res.clone();
    for page in &mut without_image.pages {
        page.items
            .retain(|item| !matches!(item, PageItem::Image(_)));
    }
    let base = renderer
        .rasterize(&without_image, 0, CANVAS_W, CANVAS_H)
        .expect("去掉 Image 后必须能光栅化");
    let Some((bx0, by0, bx1, by1)) = diff_bbox(&full, &base) else {
        panic!("图必须真的在光栅器里落墨（差分包围盒为空）");
    };
    for (name, measured, expected) in [
        ("左缘", bx0, ex0),
        ("上缘", by0, ey0),
        ("右缘（含）", bx1, ex1 - 1),
        ("下缘（含）", by1, ey1 - 1),
    ] {
        assert!(
            (measured - expected).abs() <= 1,
            "{name}：图差分包围盒实测 {measured} 与 page_point 手算 {expected} 相差 > 1px"
        );
    }
    // 图目标矩形内（内缩 1px）必须每个像素都有墨（不是只有一条边落墨）。
    let inside_pixels = (ex1 - ex0 - 2) * (ey1 - ey0 - 2);
    assert!(inside_pixels > 0, "夹具前提：目标矩形必须 > 2×2 像素");
    let mut inked = 0i64;
    for y in (ey0 + 1)..(ey1 - 1) {
        for x in (ex0 + 1)..(ex1 - 1) {
            if full.gray[y as usize * CANVAS_W as usize + x as usize] > 0 {
                inked += 1;
            }
        }
    }
    assert_eq!(
        inked, inside_pixels,
        "图目标矩形内（内缩 1px）必须每个像素都有墨"
    );
}
