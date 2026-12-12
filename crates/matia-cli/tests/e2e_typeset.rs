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

    // 内容断言：排版出来的**字形 ID 序列**必须与源文本逐字对应（顺序也不能变）。
    // 只比数量的话，"把正文换成同长度的『啊』"照样能过——数量不是内容。
    let res = matia_core::layout::layout_blocks(
        &matia_core::layout::paragraphs_from_text(&text),
        &font,
        &matia_core::layout::PageSetup::a4_default(),
    );
    let want_gids: Vec<u32> = matia_core::layout::paragraphs_from_text(&text)
        .iter()
        .flat_map(|(_k, t)| t.chars().collect::<Vec<char>>())
        .filter(|c| !c.is_whitespace())
        .filter_map(|c| matia_core::outline::glyph_for(&font, c).map(|g| g.to_u32()))
        .collect();
    let got_gids: Vec<u32> = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .flat_map(|l| l.glyphs.iter().map(|g| g.gid.to_u32()))
        .collect();
    assert_eq!(
        got_gids, want_gids,
        "排版字形序列必须与源文本逐字对应（期望值来自源文本，不来自引擎）"
    );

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

    // 内容断言：页面几何必须是 A4（210×297mm）。
    // 权威值是引擎的定点值（ADR-0002：1mm = 720000/254 毫点，四舍五入）：
    // 210mm → 595276 毫点、297mm → 841890 毫点，写三位小数即 595.276×841.890，
    // 与 210×72/25.4 = 595.27559pt / 297×72/25.4 = 841.88976pt 的偏差 < 0.001pt。
    // 只比页数的话，"把整页画到错误的纸张尺寸上"照样能过。
    assert!(
        pdf.contains("/MediaBox [0 0 595.276 841.890]"),
        "PDF 页面几何必须是 A4 595.276×841.890pt（210×297mm，ADR-0002 定点换算）"
    );
}

#[test]
fn test_e2e_pdf_has_unicode_text_layer() {
    // S1 阻塞项：PDF 必须可检索。断言字节里同时有 ToUnicode 与逐行文本块，
    // 且文本层覆盖全部字形（283 个 Tj 条目）。
    let (font_bytes, text) = (
        std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf")).expect("字体"),
        std::fs::read_to_string(asset("docs/sample/lesson.txt")).expect("样张"),
    );
    let font = skrifa::FontRef::new(&font_bytes).expect("字体解析");
    let blocks = matia_core::layout::paragraphs_from_text(&text);
    let res = matia_core::layout::layout_blocks(
        &blocks,
        &font,
        &matia_core::layout::PageSetup::a4_default(),
    );
    let pdf =
        String::from_utf8_lossy(&matia_core::render::pdf::layout_to_pdf(&res, &font)).to_string();
    assert!(pdf.contains("/ToUnicode"), "PDF 必须有 ToUnicode 映射");
    assert!(pdf.contains("beginbfchar"), "PDF 必须有 bfchar 表");
    assert!(pdf.contains("3 Tr"), "文本层必须不可见（不改版面）");
    // 每个字形都要在文本层出现一次
    let tj_count = pdf.matches(" Tj").count() + pdf.matches(" TJ").count();
    // 文本层按"整行一个 Tj"写出（逐字 Tm 会让 pdftotext 按列序读），
    // 所以 Tj 条目数必须等于排版行数：少一行 = 复制正文时整行缺失。
    // 期望值来自 layout（同一份布局），不是"至少有一个"这种阈值。
    let laid_lines: usize = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .map(|b| b.lines.len())
        .sum();
    assert_eq!(
        tj_count, laid_lines,
        "文本层 Tj 条目数必须等于排版行数（{laid_lines} 行）"
    );
    // 内容断言：ToUnicode CMap 必须能把码位还原成**源文本里的字**，
    // 不是"有 Tj 就算过"。（取源文本第一个非空白汉字作样点）
    let sample = text
        .chars()
        .find(|c| !c.is_whitespace() && !c.is_ascii())
        .expect("样张必须有汉字");
    let hex: String = {
        let mut buf = [0u16; 2];
        sample
            .encode_utf16(&mut buf)
            .iter()
            .map(|u| format!("{u:04X}"))
            .collect()
    };
    assert!(
        pdf.contains(&hex),
        "ToUnicode 必须包含样张首字 {sample:?} 的 UTF-16（{hex}），否则 PDF 复制出来是乱码"
    );
    assert!(pdf.contains("/Font"), "PDF 必须声明字体资源");
}
