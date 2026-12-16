// SPDX-License-Identifier: Apache-2.0
//! 单文件 HTML（投屏/动效）：同一份 `LayoutResult` 的第二种投影。
//!
//! 动效模型（恢复 v1 PRD 的 "Matia Time" 定义）：
//! **动效 = 布局在时间上的采样**。t 固定是 PDF；对块序列施加时间偏移就是演示。
//! 所以这里不写第二套排版逻辑，只给已有的块加 CSS 时间轴。
#![deny(missing_docs)]

use crate::geom::Length;
use crate::layout::{LayoutResult, Page, PageItem};
use crate::render::GlyphPathCache;
use skrifa::FontRef;
use std::fmt::Write as _;

/// 时间轴参数。
#[derive(Debug, Clone, Copy)]
pub struct Timeline {
    /// 每个块出现的间隔（毫秒）
    pub stagger_ms: u32,
    /// 单个块动画时长（毫秒）
    pub duration_ms: u32,
    /// 位移距离（px）
    pub rise_px: u32,
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            stagger_ms: 400,
            duration_ms: 500,
            rise_px: 10,
        }
    }
}

/// HTML 文本转义（标题可能含 `&`/`<`，单文件会被直接分发，必须转义）。
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// 生成单文件 HTML（资源全内联：SVG 路径 + CSS，无外部请求）。
pub fn to_single_html(
    title: &str,
    res: &LayoutResult,
    font: &FontRef<'_>,
    tl: &Timeline,
) -> String {
    to_single_html_with(title, res, font, tl, &mut GlyphPathCache::default())
}

/// 同 [`to_single_html`]，但用调用方给的 `(gid, 字号)` 轮廓缓存。
///
/// **一次导出一个缓存**：所有页共用同一个实例，同一字形在整份文档里只算一次轮廓
/// （与 `svg`/`pdf` 同一条去重策略，规格 §4.3 措施 1）。
pub fn to_single_html_with(
    title: &str,
    res: &LayoutResult,
    font: &FontRef<'_>,
    tl: &Timeline,
    cache: &mut GlyphPathCache,
) -> String {
    let s = &res.setup;
    let w = s.width.to_pt_f64();
    let h = s.height.to_pt_f64();
    let mut out = String::new();

    out.push_str(&format!(
        "<!doctype html><html lang=\"zh-Hans\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>{}</title>\n<style>\n\
:root{{--rise:{rise}px;--dur:{dur}ms}}\n\
html,body{{margin:0;padding:0;background:#222;font-family:system-ui,-apple-system,\"PingFang SC\",sans-serif}}\n\
.deck{{display:flex;flex-direction:column;align-items:center;gap:24px;padding:24px}}\n\
.slide{{position:relative;background:#fff;box-shadow:0 8px 32px rgba(0,0,0,.4);width:min(92vw,{w:.0}px)}}\n\
.slide svg{{display:block;width:100%;height:auto}}\n\
.block{{opacity:0;transform:translateY(var(--rise));animation:rise var(--dur) ease-out forwards}}\n\
@keyframes rise{{to{{opacity:1;transform:translateY(0)}}}}\n\
.hint{{color:#888;font-size:12px;text-align:center;padding:8px}}\n\
@media print{{.deck{{gap:0;padding:0}}.slide{{box-shadow:none;width:100%}}.block{{opacity:1;transform:none;animation:none}}.hint{{display:none}}}}\n\
</style></head><body>\n<div class=\"deck\">\n",
        esc(title),
        rise = tl.rise_px,
        dur = tl.duration_ms,
        w = w
    ));

    let mut block_index = 0u32;
    for (pi, page) in res.pages.iter().enumerate() {
        out.push_str(&format!(
            "<div class=\"slide\" data-page=\"{pi}\">\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w:.2} {h:.2}\">\n<rect width=\"100%\" height=\"100%\" fill=\"#fff\"/>\n"
        ));
        let _ = &s;
        for block in &page.blocks {
            let delay = block_index * tl.stagger_ms;
            out.push_str(&format!(
                "<g class=\"block\" data-block=\"{}\" style=\"animation-delay:{delay}ms\">\n",
                block.id.0
            ));
            for line in &block.lines {
                for g in &line.glyphs {
                    // d 属性按 (gid, 字号) 从共享缓存取（本文件里唯一的取轮廓点）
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
            block_index += 1;
        }
        push_page_furniture(&mut out, res, page, font, cache);
        out.push_str("</svg>\n");
        push_page_images(&mut out, res, page);
        push_page_rules(&mut out, res, page);
        if page
            .items
            .iter()
            .any(|item| matches!(item, PageItem::Vector(_)))
        {
            let _ = writeln!(out, "<svg class=\"vectors\" xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w:.3} {h:.3}\" style=\"position:absolute;left:0;top:0;width:100%;height:100%;pointer-events:none\">");
            super::svg::push_page_vectors(&mut out, res, page);
            out.push_str("</svg>\n");
        }
        out.push_str("</div>\n");
    }

    out.push_str(&format!(
        "<div class=\"hint\">Matia 骨架导出 · {} 页 · {} 个块 · 每块延迟 {}ms · 双击离线可看</div>\n</div></body></html>\n",
        res.pages.len(),
        block_index,
        tl.stagger_ms
    ));
    out
}

/// 一页的 `PageItem::Furniture` → `<g class="furniture">` 里的字形路径（TD-16 / T-077）。
///
/// 与正文同一套字形绘制路径（共享 `cache` + [`crate::layout::page_point`]，H3），但
/// **不参与块动画/文本层**：页眉页脚是页边距里的静态文字，不是演示时间轴上的块。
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

/// 一页的 `PageItem::Image` → 绝对定位 `<img>`（T-075 图像通道 v1）。
///
/// **单位口径**与 [`push_page_rules`] 完全相同：`style` 里的 left/top/width/height 用
/// **百分比**（相对 `.slide` 容器），因此与内部 `<svg viewBox>` 同步缩放，任意屏宽都
/// 不会与字形错位；页面坐标原值（pt，三位小数）另存 `data-*-pt` 属性供测试/诊断逐字符核对。
/// `src` 是内联 `data:image/png;base64,…`（单文件自包含，无外部请求）。
fn push_page_images(out: &mut String, res: &LayoutResult, page: &Page) {
    let s = &res.setup;
    let page_w = s.width.to_pt_f64();
    let page_h = s.height.to_pt_f64();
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
        let left = x / page_w * 100.0;
        let top_pct = y / page_h * 100.0;
        let width = w / page_w * 100.0;
        let height = h / page_h * 100.0;
        let _ = writeln!(
            out,
            "<img class=\"image\" data-x-pt=\"{x:.3}\" data-page-y=\"{y:.3}\" \
data-width-pt=\"{w:.3}\" data-ht-pt=\"{h:.3}\" \
style=\"position:absolute;left:{left:.4}%;top:{top_pct:.4}%;width:{width:.4}%;\
height:{height:.4}%\" src=\"{uri}\"/>"
        );
    }
}

/// 一页的 `PageItem::Rule` / `PageItem::RuleSegment` → 绝对定位 `<div>`
/// （R-11 渲染通道 v1；注区分隔线复用同一条通道）。
///
/// **单位口径**：`.slide` 是响应式容器（`width:min(92vw,{w}px)`），内部 `<svg>` 用
/// `viewBox="0 0 {w} {h}"` 等比缩放。若 `left/top` 写 pt，窄屏（`92vw < {w}px`）时
/// 不会跟着 SVG 的 viewBox 一起缩放，线会与字形错位；这里用**百分比**（相对页面容器），
/// 它与 viewBox 的比例映射一致，任意屏宽下都与字形同比例对齐。
/// 页面坐标原值另存 `data-x-pt`/`data-page-y`/`data-width-pt`/`data-thickness-pt`
/// （与 `layout::page_point` 同口径、三位小数），供诊断与测试逐字符核对。
///
/// 横向：`Rule` 恒为版心宽（`left = 0`、`width = content_width`）；`RuleSegment` 用
/// 自己的 `left`/`width`（注区分隔线 = 版心左缘起、版心宽 30%），`data-width-pt`
/// 写的是**该线自己的宽度**（不是版心宽）。
fn push_page_rules(out: &mut String, res: &LayoutResult, page: &Page) {
    let s = &res.setup;
    let w = s.width.to_pt_f64();
    let h = s.height.to_pt_f64();
    let content_w = s.content_width();
    for item in &page.items {
        match item {
            PageItem::Rule { top, thickness } => {
                push_rule_div(out, res, w, h, Length::ZERO, content_w, *top, *thickness);
            }
            PageItem::RuleSegment {
                left,
                width,
                top,
                thickness,
            } => {
                push_rule_div(out, res, w, h, *left, *width, *top, *thickness);
            }
            _ => {}
        }
    }
}

/// 写一条绝对定位的 `.rule` `<div>`（`Rule` 与 `RuleSegment` 共用的**唯一**落笔点）。
///
/// 单位口径见 [`push_page_rules`] 文档（百分比 + `data-*-pt` 原值）；两个变体共用本
/// 函数 → 同一 `(left,width,top,thickness)` 在 HTML 里逐字符相同。
#[allow(clippy::too_many_arguments)] // 页面宽高（百分比换算）+ 线的四个几何量（两条变体共用）
fn push_rule_div(
    out: &mut String,
    res: &LayoutResult,
    page_w_pt: f64,
    page_h_pt: f64,
    left: Length,
    width: Length,
    top: Length,
    thickness: Length,
) {
    let (x, y) = crate::layout::page_point(res, left, top);
    let line_width = thickness.to_pt_f64();
    let x_pct = x / page_w_pt * 100.0;
    let top_pct = y / page_h_pt * 100.0;
    let width_pt = width.to_pt_f64();
    let width_pct = width_pt / page_w_pt * 100.0;
    let height = line_width / page_h_pt * 100.0;
    let _ = writeln!(
        out,
        "<div class=\"rule\" data-x-pt=\"{x:.3}\" data-page-y=\"{y:.3}\" \
data-width-pt=\"{width_pt:.3}\" data-thickness-pt=\"{line_width:.3}\" \
style=\"position:absolute;left:{x_pct:.4}%;top:{top_pct:.4}%;width:{width_pct:.4}%;\
height:{height:.4}%;background:#000000\"></div>"
    );
}
