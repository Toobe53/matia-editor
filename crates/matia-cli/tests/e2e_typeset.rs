// SPDX-License-Identifier: LicenseRef-Proprietary
//! 端到端交付测试：一份输入 → 三份输出 → 三者一致。
//!
//! 这是"交付率"的护栏：单元测试保证零件，这里保证**成品**。

use std::path::PathBuf;

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn pipeline() -> (String, String, String, usize) {
    let font_bytes = std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf"))
        .expect("字体缺失：先跑 scripts/bootstrap.sh");
    let font = skrifa::FontRef::new(&font_bytes).expect("字体解析失败");
    let text = std::fs::read_to_string(asset("docs/sample/lesson.txt")).expect("样张缺失");

    let setup = matia_core::layout::PageSetup::a4_default();
    let blocks = matia_core::layout::paragraphs_from_text(&text);
    let res = matia_core::layout::layout_blocks(&blocks, &font, &setup);

    let pdf = matia_core::render::pdf::layout_to_pdf(&res, &font);
    let svg = matia_core::render::svg::all_pages_to_svg(&res, &font);
    let html = matia_core::render::html::to_single_html(
        "e2e",
        &res,
        &font,
        &matia_core::render::html::Timeline::default(),
    );
    (
        String::from_utf8_lossy(&pdf).to_string(),
        svg,
        html,
        res.glyph_count,
    )
}

#[test]
fn test_e2e_three_outputs_share_one_layout() {
    let (pdf, svg, html, glyphs) = pipeline();
    let pdf_paths = pdf.matches(" f\n").count();
    let svg_paths = svg.matches("<path").count();
    let html_paths = html.matches("<path").count();

    // 与源文本的字形数严格相等（阈值断言已被断言强度门拦下：
    // "> 100" 无法发现"只排了 10 个字"这类错误）
    let font_bytes =
        std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf")).expect("字体");
    let font = skrifa::FontRef::new(&font_bytes).expect("字体解析");
    let text = std::fs::read_to_string(asset("docs/sample/lesson.txt")).expect("样张");
    let expected: usize = matia_core::layout::paragraphs_from_text(&text)
        .iter()
        .flat_map(|(_k, t)| t.chars())
        .filter(|c| !c.is_whitespace())
        .filter(|c| matia_core::outline::glyph_for(&font, *c).is_some())
        .count();
    let _unused: usize = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .filter(|c| matia_core::outline::glyph_for(&font, *c).is_some())
        .count();
    assert_eq!(glyphs, expected, "排版字形数必须等于源文本字形数");
    assert_eq!(pdf_paths, svg_paths, "PDF 与 SVG 的字形数必须相同");
    assert_eq!(svg_paths, html_paths, "SVG 与 HTML 的字形数必须相同");
}

#[test]
fn test_e2e_pdf_is_valid_and_ascii() {
    let (pdf, _, _, _) = pipeline();
    assert!(pdf.starts_with("%PDF-1.4"));
    assert!(pdf.trim_end().ends_with("%%EOF"));
    assert!(pdf.is_ascii(), "PDF 必须全 ASCII（含字形路径）");
}

#[test]
fn test_e2e_html_is_self_contained() {
    let (_, _, html, _) = pipeline();
    let external = html
        .match_indices("http")
        .filter(|(i, _)| !html[*i..].starts_with("http://www.w3.org"))
        .count();
    assert_eq!(external, 0, "HTML 不得引用任何外部资源");
    assert!(html.contains("animation-delay"), "HTML 应含时间轴");
}

#[test]
fn test_e2e_deterministic_across_runs() {
    let a = pipeline();
    let b = pipeline();
    assert_eq!(a.0, b.0, "PDF 两次生成必须字节相同");
    assert_eq!(a.1, b.1, "SVG 两次生成必须字节相同");
}

#[test]
fn test_e2e_dual_layout_identical_glyph_sequence() {
    // 双版式契约：块数与"每块的字形 ID 序列"必须完全相同（位置可不同）
    let font_bytes =
        std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf")).expect("字体");
    let font = skrifa::FontRef::new(&font_bytes).expect("字体解析");
    let text = std::fs::read_to_string(asset("docs/sample/lesson.txt")).expect("样张");
    let blocks = matia_core::layout::paragraphs_from_text(&text);
    let handout = matia_core::layout::layout_blocks(
        &blocks,
        &font,
        &matia_core::layout::PageSetup::a4_default(),
    );
    let deck = matia_core::layout::layout_slides(
        &blocks,
        &font,
        &matia_core::layout::PageSetup::slide_16x9(),
    );
    let seq = |r: &matia_core::layout::LayoutResult| -> Vec<(u32, Vec<u32>)> {
        r.pages
            .iter()
            .flat_map(|p| p.blocks.iter())
            .map(|b| {
                (
                    b.id.0,
                    b.lines
                        .iter()
                        .flat_map(|l| l.glyphs.iter().map(|g| g.gid.to_u32()))
                        .collect(),
                )
            })
            .collect()
    };
    assert_eq!(
        seq(&handout),
        seq(&deck),
        "两版块 id 与字形序列必须完全一致"
    );
}

#[test]
fn test_e2e_pdf_page_count_matches_layout() {
    // 页数契约：PDF 的 /Count 必须等于 layout 的页数（防止"导出丢页"）
    let font_bytes =
        std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf")).expect("字体");
    let font = skrifa::FontRef::new(&font_bytes).expect("字体解析");
    let text = std::fs::read_to_string(asset("docs/sample/lesson.txt")).expect("样张");
    let blocks = matia_core::layout::paragraphs_from_text(&text);
    let res = matia_core::layout::layout_blocks(
        &blocks,
        &font,
        &matia_core::layout::PageSetup::a4_default(),
    );
    let pdf =
        String::from_utf8_lossy(&matia_core::render::pdf::layout_to_pdf(&res, &font)).to_string();
    let count = pdf
        .split("/Count ")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse::<usize>().ok())
        .expect("PDF 必须有 /Count");
    assert_eq!(count, res.pages.len(), "PDF 页数必须等于排版页数");
}
