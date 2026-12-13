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
    LAST_CHARS.with(|c| {
        *c.borrow_mut() = res
            .pages
            .iter()
            .flat_map(|p| p.blocks.iter())
            .flat_map(|b| b.lines.iter())
            .flat_map(|l| l.glyphs.iter())
            .map(|g| g.ch)
            .collect()
    });
    (
        String::from_utf8_lossy(&pdf).to_string(),
        svg,
        html,
        res.glyph_count,
    )
}

thread_local! {
    static LAST_CHARS: std::cell::RefCell<Vec<char>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn res_chars() -> Vec<char> {
    LAST_CHARS.with(|c| c.borrow().clone())
}

/// T-072（D-21）：`layout_blocks` 默认给 `Heading` 块加**标题编号**
/// （`1` / `1.2` / `1.2.3` + 全角空格 U+3000）。本文件钉的是"产物 == 源文本"，
/// 所以期望值必须按同一编号规格**独立复算**（全角空格是空白、下面会被过滤掉，
/// 编号数字则必须计入）。
fn numbered_blocks(
    blocks: &[(matia_core::layout::BlockKind, String)],
) -> Vec<(matia_core::layout::BlockKind, String)> {
    let mut counts = [0u32; 3];
    blocks
        .iter()
        .map(|(kind, text)| {
            let Some(level) = kind.heading_level() else {
                return (*kind, text.clone());
            };
            let slot = usize::from(level - 1);
            if let Some(counter) = counts.get_mut(slot) {
                *counter = counter.saturating_add(1);
            }
            for deeper in counts.iter_mut().skip(slot.saturating_add(1)) {
                *deeper = 0;
            }
            let end = slot.saturating_add(1).min(counts.len());
            let label = counts[..end]
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(".");
            (*kind, format!("{label}\u{3000}{text}"))
        })
        .collect()
}

#[test]
fn test_e2e_three_outputs_share_one_layout() {
    let (pdf, svg, html, glyphs) = pipeline();
    // PDF 侧不再"一个实例一条路径"（TD-21：字形几何按 (gid, 字号) 去重进 CharProc，
    // 内容流被 Flate 压缩），所以这里比的是**去重后的字形程序条数**：
    // 解析每个字体字典的 `/CharProcs << ... >>`，数里面的 `/cXX N 0 R`。
    let mut pdf_charprocs = 0usize;
    let mut rest = pdf.as_str();
    while let Some(pos) = rest.find("/CharProcs <<") {
        let tail = &rest[pos..];
        let end = tail.find(">>").unwrap_or(tail.len());
        let dict = &tail[..end];
        pdf_charprocs += dict.matches(" 0 R").count();
        rest = &tail[end..];
    }
    let svg_paths = svg.matches("<path").count();
    let html_paths = html.matches("<path").count();

    // 与源文本的字形数严格相等（阈值断言已被断言强度门拦下：
    // "> 100" 无法发现"只排了 10 个字"这类错误）
    let font_bytes =
        std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf")).expect("字体");
    let font = skrifa::FontRef::new(&font_bytes).expect("字体解析");
    let text = std::fs::read_to_string(asset("docs/sample/lesson.txt")).expect("样张");
    // T-072：编号默认启用 → 期望值按同一编号规格独立复算（见 `numbered_blocks`）。
    let expected: usize = numbered_blocks(&matia_core::layout::paragraphs_from_text(&text))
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
    assert_eq!(
        glyphs, expected,
        "排版字形数必须等于源文本字形数（期望值来自源文本，不来自引擎）"
    );
    // 内容判据：逐字形**源字符**序列相等（不是数量相等；"把正文换成同长度的『啊』"数量断言照样能过）
    //
    // ⚠️ T-22（D-04）之后这里比的是 `GlyphBox::ch` 而不是 `gid`。原因不是"放宽"，
    // 是**判据本身换了对象**：整形接进生产路径后，引擎输出的是
    //   · `locl` 换过的字形（思源宋体在 Latin 文本下把数字 `1/2/3…` 换成 63062+ 的本地化形），
    //   · kern 改过的步进（`AV` 的 `A` 7539 → 6153），
    //   · 将来的连字（`fi` → 1 个字形，**字形数少于字符数**）。
    // 所以"字形 id == cmap 查表结果"这条判据在整形之后是错的——它对合法的整形结果报红。
    // 等价且更强的那条是："每个字形还原出的源字符，按序拼起来 == 源文本"：
    // 截断/换字/丢字/乱序照样会被抓住，而字体自己的替换（locl/kern/liga）不再误报。
    // 字形 id 的**真实性**由 `tests/shape_wire.rs` 与 `tests/shape_features.rs` 单独钉。
    let src_chars: Vec<char> = numbered_blocks(&matia_core::layout::paragraphs_from_text(&text))
        .iter()
        .flat_map(|(_k, t)| t.chars())
        .filter(|c| !c.is_whitespace())
        .filter(|c| matia_core::outline::glyph_for(&font, *c).is_some())
        .collect();
    let laid_chars: Vec<char> = res_chars();
    assert_eq!(
        laid_chars, src_chars,
        "排版字形的源字符序列必须与源文本逐字相同"
    );

    // 内容断言：排版出来的**源字符序列**必须与源文本逐字对应（顺序也不能变）。
    // 只比数量的话，"把正文换成同长度的『啊』"照样能过——数量不是内容。
    let res = matia_core::layout::layout_blocks(
        &matia_core::layout::paragraphs_from_text(&text),
        &font,
        &matia_core::layout::PageSetup::a4_default(),
    );
    // T-072：编号默认启用 → 期望值按同一编号规格独立复算（见 `numbered_blocks`）。
    let want_chars: Vec<char> = numbered_blocks(&matia_core::layout::paragraphs_from_text(&text))
        .iter()
        .flat_map(|(_k, t)| t.chars().collect::<Vec<char>>())
        .filter(|c| !c.is_whitespace())
        .filter(|c| matia_core::outline::glyph_for(&font, *c).is_some())
        .collect();
    let got_chars: Vec<char> = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .flat_map(|l| l.glyphs.iter().map(|g| g.ch))
        .collect();
    assert_eq!(
        got_chars, want_chars,
        "排版字形的源字符序列必须与源文本逐字对应（期望值来自源文本，不来自引擎）"
    );

    // 内容判据：CharProc 数 == 唯一字形数（不是"有几个就行"）

    // 唯一字形数：源文本里非空白、能测到字形的不同 gid 数
    let unique_glyphs: usize = {
        let mut g: Vec<u32> = text
            .chars()
            .filter(|c| !c.is_whitespace())
            .filter_map(|c| matia_core::outline::glyph_for(&font, c))
            .map(|x| x.to_u32())
            .collect();
        g.sort_unstable();
        g.dedup();
        g.len()
    };
    // 期望值来自**同一份 layout**：CharProc 的去重键是 (gid, 字号)，所以条数必须等于
    // 「唯一 (gid, 字号) 对数」。只用唯一 gid 数不够——同一个字在标题 18pt 与正文 10.5pt
    // 下是两个不同的字形程序（轮廓在各自字号下量化到 1/64pt）。
    let mut pairs: Vec<(u32, i32)> = Vec::new();
    {
        let font_bytes =
            std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf")).expect("字体");
        let font = skrifa::FontRef::new(&font_bytes).expect("字体解析");
        let text = std::fs::read_to_string(asset("docs/sample/lesson.txt")).expect("样张");
        let res = matia_core::layout::layout_blocks(
            &matia_core::layout::paragraphs_from_text(&text),
            &font,
            &matia_core::layout::PageSetup::a4_default(),
        );
        for page in &res.pages {
            for b in &page.blocks {
                for l in &b.lines {
                    for g in &l.glyphs {
                        let k = (g.gid.to_u32(), g.size.milli());
                        if !pairs.contains(&k) {
                            pairs.push(k);
                        }
                    }
                }
            }
        }
    }
    // ADR-0017：有 CFF 就走 Type0（一份字体流、零 CharProc），没有才回退 Type3。
    if pdf.contains("/Subtype /Type0") {
        assert_eq!(pdf_charprocs, 0, "Type0 路径不该再有 CharProc");
        assert_eq!(
            pdf.matches("/FontFile3").count(),
            1,
            "Type0 路径必须恰好嵌入一份字体流（字形数据只存一份）"
        );
        let _ = pairs.len();
    } else {
        assert!(
            pdf_charprocs <= unique_glyphs * 4,
            "CharProc 条数 {pdf_charprocs} 远超唯一字形数 {unique_glyphs}：去重没生效"
        );
        assert_eq!(
            pdf_charprocs,
            pairs.len(),
            "CharProc 条数必须等于唯一 (gid, 字号) 对数（{}）",
            pairs.len()
        );
    }
    assert_eq!(
        svg_paths, glyphs,
        "SVG 必须逐字形实例一条 path（{svg_paths} vs {glyphs}）"
    );
    assert_eq!(svg_paths, html_paths, "SVG 与 HTML 的字形数必须相同");
}

#[test]
fn test_e2e_pdf_is_valid_and_streams_are_flate() {
    // TD-21 之前这条断言是"PDF 必须全 ASCII"——那时因为没压缩才成立。
    // 现在内容流/CharProc 流是 Flate 二进制（体积降 8 倍的前提），所以断言改成：
    // PDF 骨架（头、xref、trailer、页面字典）仍是 ASCII，且流确实带 /FlateDecode。
    let (pdf, _, _, _) = pipeline();
    assert!(pdf.starts_with("%PDF-1.4"));
    assert!(pdf.trim_end().ends_with("%%EOF"));
    let text = pdf.as_bytes();
    let head = String::from_utf8_lossy(&text[..text.len().min(64)]).to_string();
    assert!(head.is_ascii(), "PDF 头必须是 ASCII：{head:?}");
    assert!(
        pdf.contains("/Filter /FlateDecode"),
        "内容流/CharProc 流必须 Flate 压缩（否则体积回到 1.8 MB/页）"
    );
    assert!(
        pdf.contains("/MediaBox [0 0 595.276 841.890]"),
        "页面几何必须仍是 A4"
    );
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
    // 字形数据必须以**其中一种**形式出现（ADR-0017）：Type0 的 `/FontFile3` CFF 子集，
    // 或 Type3 的 `/CharProcs`。两者都没有 = 整页空白。
    // 「字形实例数 == 排版字形数」与「TJ 数组/文本块数 == 排版行数」这两条不变量
    // 放在 `matia-core/tests/pdf_size.rs`：那边解压内容流后逐码计数，比 grep 更硬。
    assert!(
        pdf.contains("/FontFile3") || pdf.contains("/CharProcs"),
        "字形数据缺失（既没有 /FontFile3 也没有 /CharProcs）→ 整页空白"
    );
    let laid_lines: usize = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .map(|b| b.lines.len())
        .sum();
    // 内容等式（源输入 → 排版）：把排出的字形按行序拼回正文，必须**逐字**等于
    // `paragraphs_from_text` 从源文本切出的段落文本（去空白；标题的 `# ` 由解析器剥掉）。
    // 期望值来自源文本的解析路径，不是排版结果自己。
    // 只断言"行数 > 0"的话，把正文换成同字数的「啊」照样能过。
    // T-072：编号默认启用 → 期望值按同一编号规格独立复算。
    let expected: Vec<char> = numbered_blocks(&blocks)
        .iter()
        .flat_map(|(_, t)| t.chars())
        .filter(|c| !c.is_whitespace())
        .collect();
    let drawn: Vec<char> = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .flat_map(|l| l.glyphs.iter())
        .map(|g| g.ch)
        .collect();
    assert_eq!(
        drawn,
        expected,
        "排出的 {} 个字形（{laid_lines} 行）必须逐字等于源文本的 {} 个非空白字符",
        drawn.len(),
        expected.len()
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
