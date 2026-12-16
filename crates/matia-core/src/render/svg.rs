// SPDX-License-Identifier: Apache-2.0
//! 页面 → SVG（字形为路径，含 `data-block` 以便动效层定位）。
#![deny(missing_docs)]

use crate::geom::Length;
use crate::layout::{LayoutResult, Line, Page, PageItem};
use crate::render::GlyphPathCache;
use skrifa::FontRef;
use std::fmt::Write as _;

/// 一页转成 SVG 字符串（含 `<style>`，可独立打开）。
pub fn page_to_svg(res: &LayoutResult, page_idx: usize, font: &FontRef<'_>) -> String {
    page_to_svg_with(res, page_idx, font, &mut GlyphPathCache::default())
}

/// 同 [`page_to_svg`]，但用调用方给的 `(gid, 字号)` 轮廓缓存。
///
/// 批量导出时把**同一个** `cache` 连传多页，跨页共享同一份轮廓（规格 §4.3 措施 1）。
pub fn page_to_svg_with(
    res: &LayoutResult,
    page_idx: usize,
    font: &FontRef<'_>,
    cache: &mut GlyphPathCache,
) -> String {
    let s = &res.setup;
    let w = s.width.to_pt_f64();
    let h = s.height.to_pt_f64();
    let mut out = String::new();
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.2}\" height=\"{h:.2}\" viewBox=\"0 0 {w:.2} {h:.2}\">\n"
    ));
    out.push_str("<rect width=\"100%\" height=\"100%\" fill=\"#fff\"/>\n");

    let Some(page) = res.pages.get(page_idx) else {
        out.push_str("</svg>\n");
        return out;
    };
    let _ = &s;

    for block in page.blocks.iter() {
        out.push_str(&format!(
            "<g class=\"block\" data-block=\"{}\">\n",
            block.id.0
        ));
        push_glyph_paths(&mut out, res, font, &block.lines, cache);
        out.push_str("</g>\n");
    }
    push_page_images(&mut out, res, page);
    push_page_rules(&mut out, res, page);
    push_page_vectors(&mut out, res, page);
    push_page_furniture(&mut out, res, page, font, cache);
    out.push_str("</svg>\n");
    out
}

/// 全部页合成一个 SVG 文件（纵向排列）。
///
/// 关键：**白底只画一次**。曾经每页各带一个 `<rect width="100%" height="100%">`，
/// 而外层 viewBox 高 = h×页数 → 每页把整张画布刷白，最终只剩最后一页可见。
pub fn all_pages_to_svg(res: &LayoutResult, font: &FontRef<'_>) -> String {
    all_pages_to_svg_with(res, font, &mut GlyphPathCache::default())
}

/// 同 [`all_pages_to_svg`]，但用调用方给的 `(gid, 字号)` 轮廓缓存。
///
/// **一次导出一个缓存**：整份文档的所有页共用一个实例，所以同一字形在
/// 第 1 页与第 12 页只算一次轮廓（不是每页各算一次）。
pub fn all_pages_to_svg_with(
    res: &LayoutResult,
    font: &FontRef<'_>,
    cache: &mut GlyphPathCache,
) -> String {
    let s = &res.setup;
    let w = s.width.to_pt_f64();
    let h = s.height.to_pt_f64();
    let n = res.pages.len().max(1);
    let total_h = h * n as f64;
    let mut out = String::new();
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.3}\" height=\"{total_h:.3}\" viewBox=\"0 0 {w:.3} {total_h:.3}\">\n"
    ));
    // 裁剪区：每页一块，保证内容不越页
    for i in 0..n {
        out.push_str(&format!(
            "<clipPath id=\"pg{i}\"><rect x=\"0\" y=\"{:.3}\" width=\"{w:.3}\" height=\"{h:.3}\"/></clipPath>\n",
            h * i as f64
        ));
    }
    // 白底：整张画布一次
    out.push_str("<rect width=\"100%\" height=\"100%\" fill=\"#fff\"/>\n");
    for i in 0..n {
        out.push_str(&format!(
            "<g clip-path=\"url(#pg{i})\" transform=\"translate(0 {:.3})\">\n",
            h * i as f64
        ));
        out.push_str(&page_body(res, i, font, cache));
        out.push_str("</g>\n");
    }
    out.push_str("</svg>\n");
    out
}

/// 单页的图形内容（不含 `<svg>` 外壳与背景），供单页与多页两种输出复用。
fn page_body(
    res: &LayoutResult,
    page_idx: usize,
    font: &FontRef<'_>,
    cache: &mut GlyphPathCache,
) -> String {
    let s = &res.setup;
    let h = s.height.to_pt_f64();
    let mut out = String::new();
    let Some(page) = res.pages.get(page_idx) else {
        return out;
    };
    for block in page.blocks.iter() {
        out.push_str(&format!(
            "<g class=\"block\" data-block=\"{}-{}\">\n",
            block.id.0, block.fragment
        ));
        push_glyph_paths(&mut out, res, font, &block.lines, cache);
        out.push_str("</g>\n");
    }
    push_page_images(&mut out, res, page);
    push_page_rules(&mut out, res, page);
    push_page_vectors(&mut out, res, page);
    push_page_furniture(&mut out, res, page, font, cache);
    let _ = h;
    out
}

/// 写出定点矢量路径（H-5）：位置经共享的 `layout::page_point` 合同。
pub(crate) fn push_page_vectors(out: &mut String, res: &LayoutResult, page: &Page) {
    use crate::layout::VectorPaint;
    for item in &page.items {
        let PageItem::Vector(vector) = item else {
            continue;
        };
        if vector.path.is_empty() {
            continue;
        }
        let (x, y) = crate::layout::page_point(res, vector.left, vector.top);
        let d = crate::outline::page_path_svg_d(&vector.path);
        let (fill, stroke) = match vector.paint {
            VectorPaint::Fill => ("#000000", "none"),
            VectorPaint::Stroke => ("none", "#000000"),
            VectorPaint::FillStroke => ("#000000", "#000000"),
        };
        let width = vector.stroke_width.milli().max(0);
        let _ = writeln!(
            out,
            "<path class=\"vector\" transform=\"translate({x:.3} {y:.3}) scale(1 -1)\" d=\"{d}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"{}.{:03}\"/>",
            width / 1000,
            width % 1000
        );
    }
}

/// 一页的 `PageItem::Furniture` → `<g class="furniture">` 里的字形路径（TD-16 / T-077）。
///
/// 页眉页脚与正文**同一套字形绘制路径**：轮廓来自共享 `cache`，落点经
/// [`crate::layout::page_point`]（H3；负 y / 超版心不做裁剪——页眉页脚本来就在版心外）。
/// 它不参与块分组/动效：页眉页脚不是正文流，所以只给一个静态 `<g>`，不带 `data-block`
/// 之外的隐喻（两个保留 `BlockId` 见 `layout::FURNITURE_HEADER_ID/FOOTER_ID`）。
fn push_page_furniture(
    out: &mut String,
    res: &LayoutResult,
    page: &Page,
    font: &FontRef<'_>,
    cache: &mut GlyphPathCache,
) {
    for item in &page.items {
        let PageItem::Furniture(block) = item else {
            continue;
        };
        let _ = writeln!(out, "<g class=\"furniture\" data-block=\"{}\">", block.id.0);
        for line in &block.lines {
            for g in &line.glyphs {
                let d = cache.svg_d(font, g.gid, g.size);
                if d.is_empty() {
                    continue;
                }
                let (x, y) = crate::layout::page_point(res, g.x, line.baseline);
                let _ = writeln!(
                    out,
                    "<path transform=\"translate({x:.3} {y:.3}) scale(1 -1)\" d=\"{d}\"/>"
                );
            }
        }
        out.push_str("</g>\n");
    }
}

/// 一页的 `PageItem::Image` → `<image>`（T-075 图像通道 v1）。
///
/// `x/y` 是矩形**左上角**的页面坐标（L2：纸张左上、y 向下、pt），与字形路径同一套
/// `layout::page_point` 换算；`width/height` 是页内绘制尺寸（pt，三位小数）。
/// `href` 是 `data:image/png;base64,…`：SVG 单文件自包含，不引外部资源
/// （像素来自 `PageItem::Image`，由 `render::png_data_uri` 确定性重新编码）。
/// 图填充指定矩形，源图与目标宽高比不同时也和 PDF、光栅几何一致。
fn push_page_images(out: &mut String, res: &LayoutResult, page: &Page) {
    for item in &page.items {
        let PageItem::Image(img) = item else {
            continue;
        };
        let Some(uri) = crate::render::png_data_uri(img.px_w, img.px_h, &img.pixels) else {
            continue;
        };
        let (x, y) = crate::layout::page_point(res, img.left, img.top);
        let w = img.width.to_pt_f64();
        let h = img.height.to_pt_f64();
        let _ = writeln!(
            out,
            "<image x=\"{x:.3}\" y=\"{y:.3}\" width=\"{w:.3}\" height=\"{h:.3}\" href=\"{uri}\" preserveAspectRatio=\"none\"/>"
        );
    }
}

/// 一页的 `PageItem::Rule` / `PageItem::RuleSegment` → `<line>`
/// （R-11 渲染通道 v1；注区分隔线复用同一条通道）。
///
/// 坐标系与字形路径完全相同：`layout::page_point` 给出 L2（纸张左上、y 向下、pt），
/// 所以多页 SVG 的页面 `translate`/`clipPath`、单页 SVG 的 `viewBox` 会一并对线生效。
/// 线中心 = `top + thickness/2`，`stroke-width` = `thickness`（pt，三位小数）。
/// 横向：`Rule` 恒为版心左缘 → 版心右缘；`RuleSegment` 为 `left` → `left + width`
/// （注区分隔线 = 版心左缘起、版心宽 30%）。
fn push_page_rules(out: &mut String, res: &LayoutResult, page: &Page) {
    let cw = res.setup.content_width();
    for item in &page.items {
        match item {
            PageItem::Rule { top, thickness } => {
                push_rule_line(out, res, Length::ZERO, cw, *top, *thickness);
            }
            PageItem::RuleSegment {
                left,
                width,
                top,
                thickness,
            } => {
                push_rule_line(out, res, *left, *width, *top, *thickness);
            }
            _ => {}
        }
    }
}

/// 写一条水平 `<line>`（`Rule` 与 `RuleSegment` 共用的**唯一**落笔点）。
///
/// 几何与 [`push_page_rules`] 文档同源：两端点 `(left, top+thickness/2)` →
/// `(left+width, top+thickness/2)`，L1→L2 走 `page_point`；两个变体共用本函数 →
/// 同一 `(left,width,top,thickness)` 在 SVG 里逐字符相同。
fn push_rule_line(
    out: &mut String,
    res: &LayoutResult,
    left: Length,
    width: Length,
    top: Length,
    thickness: Length,
) {
    let (x1, y_down) = crate::layout::page_point(res, left, top);
    let (x2, _) = crate::layout::page_point(res, left + width, top);
    let y = y_down + thickness.to_pt_f64() / 2.0;
    let line_width = thickness.to_pt_f64();
    let _ = writeln!(
        out,
        "<line x1=\"{x1:.3}\" y1=\"{y:.3}\" x2=\"{x2:.3}\" y2=\"{y:.3}\" \
stroke=\"#000000\" stroke-width=\"{line_width:.3}\"/>"
    );
}

/// 把一个块的行序列写成 `<path>` 元素（单页/多页两条路径共用，保证字节一致）。
///
/// 轮廓取自 `cache`：同一 `(gid, 字号)` 只调一次 `outline::glyph_path`（本文件里
/// **没有**第二个调用点——`tests/export_cache.rs` 有源码级守卫测试盯着这一点）。
fn push_glyph_paths(
    out: &mut String,
    res: &LayoutResult,
    font: &FontRef<'_>,
    lines: &[Line],
    cache: &mut GlyphPathCache,
) {
    for line in lines {
        for g in &line.glyphs {
            // d 属性按 (gid, 字号) 备忘：同一字形出现 8 次只渲染一次
            let d = cache.svg_d(font, g.gid, g.size);
            if d.is_empty() {
                continue;
            }
            let (x, y) = crate::layout::page_point(res, g.x, line.baseline);
            // 直接写进 out：省掉 format! 的临时 String 与一次整段拷贝
            let _ = writeln!(
                out,
                "<path transform=\"translate({x:.3} {y:.3}) scale(1 -1)\" d=\"{d}\"/>"
            );
        }
    }
}
