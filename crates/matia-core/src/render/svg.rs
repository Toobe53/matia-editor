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
    let ox = s.margin.to_pt_f64();
    let top = s.margin.to_pt_f64();

    for (bi, block) in page.blocks.iter().enumerate() {
        out.push_str(&format!("<g class=\"block\" data-block=\"{bi}\">\n"));
        for line in &block.lines {
            for g in &line.glyphs {
                let cmds = crate::outline::glyph_path(font, g.gid, g.size.to_pt_f64() as f32);
                if cmds.is_empty() {
                    continue;
                }
                let x = ox + g.x.to_pt_f64();
                // 屏幕坐标：y 向下，所以 page_height - (top + baseline)
                let y = h - (top + line.baseline.to_pt_f64());
                out.push_str(&format!(
                    "<path transform=\"translate({x:.2} {y:.2}) scale(1 -1)\" d=\"{}\"/>\n",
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
pub fn all_pages_to_svg(res: &LayoutResult, font: &FontRef<'_>) -> String {
    let s = &res.setup;
    let w = s.width.to_pt_f64();
    let h = s.height.to_pt_f64();
    let n = res.pages.len().max(1) as f64;
    let mut out = String::new();
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.2}\" height=\"{:.2}\" viewBox=\"0 0 {w:.2} {:.2}\">\n",
        h * n,
        h * n
    ));
    for (i, _p) in res.pages.iter().enumerate() {
        let inner = page_to_svg(res, i, font);
        // 去掉外层 svg 标签，改成 g + 位移
        if let Some(start) = inner.find('>') {
            let body = &inner[start + 1..];
            let body = body.rsplit_once("</svg>").map(|(b, _)| b).unwrap_or(body);
            out.push_str(&format!(
                "<g transform=\"translate(0 {:.2})\">{body}</g>\n",
                h * i as f64
            ));
        }
    }
    out.push_str("</svg>\n");
    out
}

/// 把 `Page` 里的字形数统计出来（冒烟用）。
pub fn count_glyphs(page: &Page) -> usize {
    page.blocks
        .iter()
        .map(|b| b.lines.iter().map(|l| l.glyphs.len()).sum::<usize>())
        .sum()
}
