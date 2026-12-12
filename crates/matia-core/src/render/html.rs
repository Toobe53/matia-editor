// SPDX-License-Identifier: Apache-2.0
//! 单文件 HTML（投屏/动效）：同一份 `LayoutResult` 的第二种投影。
//!
//! 动效模型（恢复 v1 PRD 的 "Matia Time" 定义）：
//! **动效 = 布局在时间上的采样**。t 固定是 PDF；对块序列施加时间偏移就是演示。
//! 所以这里不写第二套排版逻辑，只给已有的块加 CSS 时间轴。
#![deny(missing_docs)]

use crate::layout::LayoutResult;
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
        out.push_str("</svg>\n</div>\n");
    }

    out.push_str(&format!(
        "<div class=\"hint\">Matia 骨架导出 · {} 页 · {} 个块 · 每块延迟 {}ms · 双击离线可看</div>\n</div></body></html>\n",
        res.pages.len(),
        block_index,
        tl.stagger_ms
    ));
    out
}
