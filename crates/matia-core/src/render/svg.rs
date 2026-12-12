// SPDX-License-Identifier: Apache-2.0
//! 页面 → SVG（字形为路径，含 `data-block` 以便动效层定位）。
#![deny(missing_docs)]

use crate::layout::{LayoutResult, Page};
use crate::outline::to_svg_path;
use skrifa::FontRef;

/// 一页转成 SVG 字符串（含 `<style>`，可独立打开）。
pub fn page_to_svg(res: &LayoutResult, page_idx: usize, font: &FontRef<'_>) -> String {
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
        for line in &block.lines {
            for g in &line.glyphs {
                let cmds = crate::outline::glyph_path(font, g.gid, g.size);
                if cmds.is_empty() {
                    continue;
                }
                let (x, y) = crate::layout::page_point(res, g.x, line.baseline);
                out.push_str(&format!(
                    "<path transform=\"translate({x:.3} {y:.3}) scale(1 -1)\" d=\"{}\"/>\n",
                    to_svg_path(&cmds)
                ));
            }
        }
        out.push_str("</g>\n");
    }
    out.push_str("</svg>\n");
    out
}

/// 全部页合成一个 SVG 文件（纵向排列）。
///
/// 关键：**白底只画一次**。曾经每页各带一个 `<rect width="100%" height="100%">`，
/// 而外层 viewBox 高 = h×页数 → 每页把整张画布刷白，最终只剩最后一页可见。
pub fn all_pages_to_svg(res: &LayoutResult, font: &FontRef<'_>) -> String {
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
        out.push_str(&page_body(res, i, font));
        out.push_str("</g>\n");
    }
    out.push_str("</svg>\n");
    out
}

/// 单页的图形内容（不含 `<svg>` 外壳与背景），供单页与多页两种输出复用。
fn page_body(res: &LayoutResult, page_idx: usize, font: &FontRef<'_>) -> String {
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
        for line in &block.lines {
            for g in &line.glyphs {
                let cmds = crate::outline::glyph_path(font, g.gid, g.size);
                if cmds.is_empty() {
                    continue;
                }
                let (x, y) = crate::layout::page_point(res, g.x, line.baseline);
                out.push_str(&format!(
                    "<path transform=\"translate({x:.3} {y:.3}) scale(1 -1)\" d=\"{}\"/>\n",
                    to_svg_path(&cmds)
                ));
            }
        }
        out.push_str("</g>\n");
    }
    let _ = h;
    out
}

/// 把 `Page` 里的字形数统计出来（冒烟用）。
pub fn count_glyphs(page: &Page) -> usize {
    page.blocks
        .iter()
        .map(|b| b.lines.iter().map(|l| l.glyphs.len()).sum::<usize>())
        .sum()
}
