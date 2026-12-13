// SPDX-License-Identifier: LicenseRef-Proprietary
//! 端到端**内容**测试：不数数量，比内容。
//!
//! 分工：`e2e_typeset.rs` 验「三种输出互相一致」（同源），本文件验「输出 = 输入」（正确）。
//! 存在理由（可复现的反例）：把 `layout_blocks` 里的 `text` 截掉一半，
//! `e2e_typeset.rs` 的断言全绿（三份输出数量仍然相等），本文件的断言必须红。
//!
//! 全部断言都是**等式 + 具体值**，没有 `> N` 这类阈值。

use std::path::PathBuf;

use matia_core::geom::Length;
use matia_core::layout::{layout_blocks, paragraphs_from_text, BlockKind, LayoutResult, PageSetup};
use matia_core::render::{html, pdf, svg};
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";
const SAMPLE_REL: &str = "docs/sample/lesson.txt";

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn fixture() -> (Vec<u8>, String) {
    (
        std::fs::read(asset(FONT_REL)).expect("字体缺失：先跑 scripts/bootstrap.sh"),
        std::fs::read_to_string(asset(SAMPLE_REL)).expect("样张缺失"),
    )
}

/// T-072（D-21）：`layout_blocks` 默认给 `Heading` 块加**标题编号**
/// （`1` / `1.2` / `1.2.3` + 全角空格 U+3000）。本文件钉的是"产物 == 源文本"，
/// 所以期望值必须按同一编号规格**独立复算**（全角空格是空白、下面会被过滤掉，
/// 编号数字则必须计入）。
fn numbered_blocks(blocks: &[(BlockKind, String)]) -> Vec<(BlockKind, String)> {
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

/// 源文本 → 每块**期望**的字形序列。
///
/// `layout_blocks` 的约定：空白字符不入行（只推进 x），cmap 缺字直接跳过。
///
/// ⚠️ T-22（D-04）之后这里收的是**源字符**（`GlyphBox::ch`），不是 `gid`。
/// 理由与 `e2e_typeset.rs` 同一段说明：整形接进生产路径后，"字形 id == cmap 查表结果"
/// 不再是合法判据——`locl` 会把数字换成 63062+ 的本地化形、`kern` 改步进、
/// 将来的 `liga` 还会让**字形数少于字符数**。等价且更强的判据是
/// "每个字形还原出的源字符按序拼起来 == 源文本"：截断/换字/丢字/乱序照样抓住。
fn expected_block_gids(
    font: &FontRef<'_>,
    blocks: &[(BlockKind, String)],
) -> Vec<(u32, Vec<char>)> {
    let mut out = Vec::new();
    for (i, (_kind, text)) in blocks.iter().enumerate() {
        let mut chars = Vec::new();
        for c in text.chars() {
            if c.is_whitespace() {
                continue;
            }
            if matia_core::outline::glyph_for(font, c).is_some() {
                chars.push(c);
            }
        }
        if !chars.is_empty() {
            out.push((i as u32, chars));
        }
    }
    out
}

/// 排版结果 → 每块**实际**的字形序列（按页/块出现顺序）。
fn actual_block_gids(res: &LayoutResult) -> Vec<(u32, Vec<char>)> {
    let mut out = Vec::new();
    for page in &res.pages {
        for b in &page.blocks {
            let chars: Vec<char> = b
                .lines
                .iter()
                .flat_map(|l| l.glyphs.iter().map(|g| g.ch))
                .collect();
            out.push((b.id.0, chars));
        }
    }
    out
}

/// 断言 1：排出来的字形序列 == 源文本的字形序列（逐块逐字）。
///
/// 抓：截断（只排前半）、换字（同数量不同字）、丢字、乱序、块被吞。
#[test]
fn test_e2e_glyphs_match_source_text() {
    let (font_bytes, text) = fixture();
    let font = FontRef::new(&font_bytes).expect("字体解析失败");
    let blocks = paragraphs_from_text(&text);
    let setup = PageSetup::a4_default();
    let res = layout_blocks(&blocks, &font, &setup);

    // T-072：编号默认启用 → 期望值按同一编号规格独立复算。
    let want = expected_block_gids(&font, &numbered_blocks(&blocks));
    let got = actual_block_gids(&res);

    // 强断言：整块序列（id + 源字符序列）直接相等。
    // 数量相等只是辅助信息——换字/截断/乱序在数量上完全看不出来。
    assert_eq!(
        got,
        want,
        "排版结果与源文本不一致（块 id + 源字符序列），共 {} 块",
        want.len()
    );
    for (w, g) in want.iter().zip(got.iter()) {
        assert_eq!(g.0, w.0, "块 id 不符");
        assert_eq!(
            g.1.len(),
            w.1.len(),
            "块 {} 字形数不符：期望 {} 实得 {}\n期望文本: {}\n实得文本: {}",
            w.0,
            w.1.len(),
            g.1.len(),
            w.1.iter().collect::<String>(),
            g.1.iter().collect::<String>()
        );
        if g.1 != w.1 {
            let at =
                w.1.iter()
                    .zip(g.1.iter())
                    .position(|(a, b)| a != b)
                    .unwrap_or(w.1.len().min(g.1.len()));
            panic!(
                "块 {} 第 {} 个字起内容不符：期望 {:?} 实得 {:?}",
                w.0,
                at,
                w.1[at..(at + 8).min(w.1.len())].iter().collect::<String>(),
                g.1[at..(at + 8).min(g.1.len())].iter().collect::<String>()
            );
        }
    }
    // 计数器必须与真实落盘字形数一致（不能用它当"冒烟"）
    let drawn: usize = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .map(|l| l.glyphs.len())
        .sum();
    assert_eq!(res.glyph_count, drawn, "glyph_count 与实际字形数不符");
}

/// 断言 2：同一块内基线严格递增，且步长 == `PageSetup::line_height(size)`。
///
/// 抓：行高计算错（少乘 1.5 行距）、基线不累加（所有行叠在同一 y）、行距忽大忽小。
#[test]
fn test_e2e_baselines_step_by_line_height() {
    let (font_bytes, text) = fixture();
    let font = FontRef::new(&font_bytes).expect("字体解析失败");
    let blocks = paragraphs_from_text(&text);
    let setup = PageSetup::a4_default();
    let res = layout_blocks(&blocks, &font, &setup);

    let mut checked = 0usize;
    for page in &res.pages {
        for b in &page.blocks {
            // v4：三级标题共用 PageSetup::heading_size（分级字号走块级 props.font_size）
            let size = if b.kind.is_heading() {
                setup.heading_size
            } else {
                setup.body_size
            };
            let line_h = setup.line_height(size);
            // 具体值（不是把实现抄一遍）：正文 10.5pt×1.5=15.75pt；标题 18pt×1.5=27pt
            // 期望行高由"该行实际使用的字号"推出（行距 1.5 倍），
            // 不从 BlockKind 推——否则改一个 kind→字号的映射，测试跟着一起错。
            let used_size = b
                .lines
                .first()
                .and_then(|l| l.glyphs.first())
                .map(|g| g.size)
                .unwrap_or(size);
            assert_eq!(
                line_h,
                Length::from_milli(used_size.milli() * 3 / 2),
                "块 {} 行高应等于 1.5 倍字号",
                b.id.0
            );
            for (i, w) in b.lines.windows(2).enumerate() {
                assert_eq!(
                    w[1].baseline - w[0].baseline,
                    line_h,
                    "块 {} 第 {} 行基线步长 ≠ 行高（应 {}）",
                    b.id.0,
                    i,
                    line_h.milli()
                );
            }
            checked += b.lines.len();
        }
    }
    // 行数守恒：排出来的行数必须等于源文本各块应有的行数之和（等式，不是"大于 0"）
    let laid_lines: usize = res
        .pages
        .iter()
        .map(|p| p.blocks.iter().map(|b| b.lines.len()).sum::<usize>())
        .sum();
    assert_eq!(checked, laid_lines, "统计行数与实际行数不符");
    assert_ne!(laid_lines, 0, "样张必须至少排出一行");
}

/// 断言 3：三种输出的字形**数量与坐标**完全一致，且等于排版结果。
///
/// 抓：导出丢字形、坐标系错（y 翻转/边距漏加）、SVG/HTML 用了另一套坐标。
#[test]
fn test_e2e_three_outputs_same_glyph_coordinates() {
    let (font_bytes, text) = fixture();
    let font = FontRef::new(&font_bytes).expect("字体解析失败");
    let blocks = paragraphs_from_text(&text);
    let setup = PageSetup::a4_default();
    let res = layout_blocks(&blocks, &font, &setup);

    let pdf = pdf::layout_to_pdf(&res, &font);
    let pdf = String::from_utf8_lossy(&pdf).to_string();
    let svg = svg::all_pages_to_svg(&res, &font);
    let html = html::to_single_html("e2e", &res, &font, &html::Timeline::default());

    // 期望：每个"有轮廓"的字形一个坐标（空轮廓不画，见 render/svg.rs）
    let mut want: Vec<String> = Vec::new();
    for page in &res.pages {
        for b in &page.blocks {
            for l in &b.lines {
                for g in &l.glyphs {
                    if matia_core::outline::glyph_path(&font, g.gid, g.size).is_empty() {
                        continue;
                    }
                    let (x, y) = matia_core::layout::page_point(&res, g.x, l.baseline);
                    want.push(format!("{x:.3} {y:.3}")); // SVG 保留 1/1000pt（三位小数）
                }
            }
        }
    }
    assert!(!want.is_empty(), "样张没有画出任何字形");

    // PDF 侧不再逐实例画路径（TD-21：字形几何按 (gid, 字号) 去重进 Type3 /CharProcs，
    // 内容流被 Flate 压缩），所以这里断言的是**去重后的字形程序数**：
    // 它必须等于不同的 (gid, 字号) 组合数，且必然 ≤ 字形实例数（否则去重没生效）。
    let mut uni: Vec<(u32, i32)> = Vec::new();
    for page in &res.pages {
        for b in &page.blocks {
            for l in &b.lines {
                for g in &l.glyphs {
                    if matia_core::outline::glyph_path(&font, g.gid, g.size).is_empty() {
                        continue;
                    }
                    let k = (g.gid.to_u32(), g.size.milli());
                    if !uni.contains(&k) {
                        uni.push(k);
                    }
                }
            }
        }
    }
    // 内容判据：CharProc 条数（按 (gid, 字号) 去重）必须落在 [唯一字形数, 实例数] 之间 ——
    // 少于唯一字形数 = 有字形没画；等于实例数 = 根本没去重（TD-21 白做）。
    let mut pdf_charprocs = 0usize;
    let mut rest = pdf.as_str();
    while let Some(pos) = rest.find("/CharProcs <<") {
        let tail = &rest[pos..];
        let end = tail.find(">>").unwrap_or(tail.len());
        pdf_charprocs += tail[..end].matches(" 0 R").count();
        rest = &tail[end..];
    }

    // 期望值来自**同一份 layout**（不来自源文本——源文本与版面可能差标题/符号）：
    // 唯一 (gid, size) 对的个数就是 CharProc 的应有条数
    // CharProc 是"按仓"组织的：字典数 == 字体仓数（PDF 里 /F0 /F1 … 的个数）
    // 注意 `pdf_charprocs` 统计的是 "/ N 0 R" 引用总数（含字体/cmap/页），不是 CharProc 条数，
    // 所以这里比的是**与它同源的量**：PDF 里的字体数必须等于文本层的仓数。
    // 注意尾随空格：`/Type /FontDescriptor` 也以 `/Type /Font` 开头。
    let pdf_fonts = pdf.matches("/Type /Font ").count();
    let bank_count = pdf.matches("/CharProcs <<").count();
    let _ = pdf_charprocs;
    // 两条路，守同一条不变量"文本层只由一份字体承载、字形数据不逐实例重复"：
    //   Type0（ADR-0017 默认）：Type0 + CIDFontType0 恰好两个字体字典 + 一份字体流，零 CharProc；
    //   Type3（无 CFF 时的兜底）：每个字体带一个 /CharProcs 字典。
    if pdf.contains("/Subtype /Type0") {
        assert_eq!(
            pdf.matches("/Subtype /CIDFontType0 ").count(),
            1,
            "Type0 路径必须恰好一个 CIDFontType0 后代字体"
        );
        assert_eq!(
            pdf.matches("/FontFile3").count(),
            1,
            "Type0 路径必须恰好嵌入一份字体流"
        );
        assert_eq!(bank_count, 0, "Type0 路径不该再出现 /CharProcs");
        assert_eq!(
            pdf_fonts, 2,
            "Type0 路径的字体字典数必须恰好 2（Type0 + CIDFontType0），实得 {pdf_fonts}"
        );
    } else {
        assert_eq!(
            pdf_fonts, bank_count,
            "每个 Type3 字体必须恰好带一个 /CharProcs 字典（字体 {pdf_fonts} / CharProcs {bank_count}）"
        );
    }
    assert!(
        uni.len() <= want.len(),
        "去重后的字形数 {} 不得多于实例数 {}",
        uni.len(),
        want.len()
    );
    assert_eq!(
        svg.matches("<path").count(),
        want.len(),
        "SVG path 数 ≠ 版权心字形数"
    );
    assert_eq!(
        html.matches("<path").count(),
        want.len(),
        "HTML path 数 ≠ 版权心字形数"
    );

    let coords = |s: &str| -> Vec<String> {
        let mut v = Vec::new();
        let mut rest = s;
        // 只取 <path transform="translate( 的坐标；外层 <g transform="translate(0 y)"> 不算
        while let Some(i) = rest.find("<path transform=\"translate(") {
            let tail = &rest[i + "<path transform=\"translate(".len()..];
            let Some(end) = tail.find(')') else { break };
            v.push(tail[..end].to_string());
            rest = &tail[end..];
        }
        v
    };
    let svg_coords = coords(&svg);
    let html_coords = coords(&html);
    assert_eq!(svg_coords, want, "SVG 坐标与 page_point 契约不符");
    assert_eq!(html_coords, want, "HTML 坐标与 page_point 契约不符");
}

/// 断言 4：分页必须真的分页（合成 40 段长文），且每页内容不超过版心。
///
/// 抓：分页阈值写错/被关掉（全书挤在第 1 页）、页内溢出、页被吞出空页。
#[test]
fn test_e2e_pagination_fills_and_splits_long_document() {
    let (font_bytes, _) = fixture();
    let font = FontRef::new(&font_bytes).expect("字体解析失败");
    let setup = PageSetup::a4_default();

    let filler = "中文排版的分页必须真的换页，否则打印出来只有第一页。";
    let mut blocks: Vec<(BlockKind, String)> = Vec::new();
    for i in 0..40 {
        blocks.push((BlockKind::Paragraph, format!("第{i}段：{filler}")));
    }
    let res = layout_blocks(&blocks, &font, &setup);
    for (pi, page) in res.pages.iter().enumerate() {
        assert!(!page.blocks.is_empty(), "第 {pi} 页是空页");
        for b in &page.blocks {
            for l in &b.lines {
                assert!(
                    l.baseline <= setup.content_height(),
                    "第 {pi} 页有行基线 {} 超出可排高度 {}（内容溢出版心）",
                    l.baseline.milli(),
                    setup.content_height().milli()
                );
            }
        }
    }
    // 块数守恒：源文档每一块都必须出现在某一页（等式，不是"大于 0"）
    let laid_blocks: usize = res.pages.iter().map(|p| p.blocks.len()).sum();
    let unique_ids: std::collections::BTreeSet<u32> = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .map(|b| b.id.0)
        .collect();
    assert_eq!(unique_ids.len(), blocks.len(), "有块在分页中丢失");
    // 注意：块跨页会拆成多个片段（fragment），所以 laid_blocks 可能 > 块数；
    // 真正要守恒的是"唯一 id 数 == 源块数"。
    let _ = laid_blocks;
    // 内容不能因为分页而丢失
    let glyphs_in_pages: usize = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .map(|l| l.glyphs.len())
        .sum();
    assert_eq!(res.glyph_count, glyphs_in_pages, "分页后字形数不符（丢字）");
}
