// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **D-13 验收：缺字显示方框 □（`.notdef`），不再静默跳过。**
//!
//! 老板拍板的行为改变（`Matia-开工决策台账.md` D-13）：字体里没有的字
//! （生僻字、日文假名、希腊字母……）以前被 `tokenize_items`/`shaped_atoms`
//! 直接 `continue` 掉，位置留空，用户以为软件漏字。现在必须产出一个
//! `gid == 0` 的 `.notdef` token，让方框出现在页面上。
//!
//! # 五条判据（与任务书 Step 3 一一对应）
//!
//! | # | 判据 | 测试 |
//! |---|---|---|
//! | 1 | 含缺字的文本：字形数 == 源字符数（非空白），不再少 | [`test_missing_glyphs_are_not_dropped`] |
//! | 2 | 缺字位置的字形 `gid == 0` | [`test_missing_glyphs_keep_gid_zero_after_layout`] |
//! | 3 | 页面上该位置**有墨**（不是空白） | [`test_missing_glyph_leaves_ink_on_page`] |
//! | 4 | 不含缺字的文本：token 流与改动前的算法逐字段相同 | [`test_no_missing_text_token_stream_unchanged`] |
//! | 5 | 全缺字的段落：不 panic、不无线循环、行宽正确 | [`test_all_missing_paragraph_terminates_and_fills_width`] |
//!
//! 另附 [`test_source_han_notdef_outline_is_a_visible_box`]：实测思源宋体的
//! `.notdef` 到底长什么样（**不是空的**：外框 + 内部叉，advance = 1em）。
//!
//! # 为什么缺字标记是 `gid == 0`，不是 `Token::missing: bool`
//!
//! 1. `Token` 的体积被 `tests/cluster_kinsoku.rs::test_token_layout_is_pinned` 钉在
//!    **40 字节**。加一个 `bool` 会因 8 字节对齐把体积推到 48 字节（每个字形都付一次），
//!    而那个测试不在本任务的独占文件里，不能改。
//! 2. `line/` **不认识字体**：cmap 路径本来就产 `gid = 0`，由 `layout/build.rs`
//!    按 `glyph_for(ch)` 回填；缺字回填不到，**留在 0**。所以"回填后仍为 0"就是
//!    "字体里没有"的准确判据，不需要第二个事实源。
//! 3. `.notdef` 的语义在 PDF 侧也是 gid 0（→ CID 0），渲染器本来就按这个取字形；
//!    再加一个标记反而要在 `layout/`、`render/` 各引一次，跨模块同步风险更大。
//!
//! 代价写在这里：整形路径若因**非缺字**原因（GSUB 失败等）给出 `.notdef`，
//! `build.rs` 的回填会用 `ch` 的 cmap 结果把它救回来——这正是我们想要的兜底；
//! 而真正的缺字 `ch` 没有 cmap 项，救不回来，保持 0。
//!
//! # 已知边界：PDF 的 gid-0 别名 CID（R-05，不在本任务的独占文件里）
//!
//! **同一份 PDF 里第 2 个及以后**的缺字，在当前导出路径上是空白：
//! `render/pdf.rs` 为第二个「同 gid 不同字符」分配别名 CID（`<FFFF>`、`<FFFE>`），
//! 但 `render/cff.rs::subset_cff_plan` 的 `if gid == 0 { continue }` 把 gid 0 的别名
//! 从子集里丢了，PDF 引用了子集里不存在的 CID。**引擎自己的光栅化是对的**
//! （`RasterImage` 直接用 `gid` 取轮廓，本文件判据 3 逐字检查），坏的只是 PDF 的
//! Type0 文本路径。一行修法（去掉该循环里的 `|| gid == 0`，即允许 gid 0 的别名
//! charstring 复制）已在独立树里实测：3 个缺字全部出方框，`pdftotext` 仍保留
//! `𝔄 😀 Ⴀ` 原字符。该文件属于 D-R，已登记 `docs/dev/worker-requests.md` R-05。
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use matia_core::geom::Length;
use matia_core::layout::{layout_blocks, BlockKind, LayoutResult, PageSetup};
use matia_core::line::{tokenize_items, tokenize_items_shaped, Token};
use matia_core::outline::{advance, glyph_for, glyph_path, vertical_metrics, PathCmd, Point};
use matia_core::raster::{RasterImage, Renderer};
use matia_core::render::pdf::layout_to_pdf;
use matia_core::shape::features::ShapeFeatures;
use matia_core::shape::ShapeFont;
use skrifa::{FontRef, GlyphId};

/// 𝔄 MATHEMATICAL FRAKTUR CAPITAL A（U+1D504）：思源宋体 SC 没有。
const MISSING_FRAKTUR: char = '\u{1D504}';
/// 😀 GRINNING FACE（U+1F600）：思源宋体 SC 没有（BMP 外，cluster 是 4 字节）。
const MISSING_EMOJI: char = '\u{1F600}';

fn font_bytes() -> Vec<u8> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    );
    std::fs::read(p).expect("样张字体缺失：先跑 scripts/bootstrap.sh")
}

/// 带两个缺字的短段：缺(0) 字(1) 𝔄(2) 测(3) 试(4) 😀(5) 完(6)。
fn mixed_text() -> String {
    format!("缺字{MISSING_FRAKTUR}测试{MISSING_EMOJI}完")
}

fn nonspace_chars(text: &str) -> Vec<char> {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

fn setup() -> PageSetup {
    PageSetup::a4_default()
}

fn all_glyphs(res: &LayoutResult) -> Vec<(usize, usize, matia_core::layout::GlyphBox)> {
    let mut out = Vec::new();
    for (pi, page) in res.pages.iter().enumerate() {
        for (bi, block) in page.blocks.iter().enumerate() {
            for line in &block.lines {
                for g in &line.glyphs {
                    out.push((pi, bi, *g));
                }
            }
        }
    }
    out
}

fn bbox(cmds: &[PathCmd]) -> (i32, i32, i32, i32) {
    let mut b = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    let mut visit = |p: Point| {
        b.0 = b.0.min(p.x.milli());
        b.1 = b.1.min(p.y.milli());
        b.2 = b.2.max(p.x.milli());
        b.3 = b.3.max(p.y.milli());
    };
    for c in cmds {
        match c {
            PathCmd::MoveTo(p) | PathCmd::LineTo(p) => visit(*p),
            PathCmd::QuadTo(a, d) => {
                visit(*a);
                visit(*d);
            }
            PathCmd::CurveTo(a, b2, d) => {
                visit(*a);
                visit(*b2);
                visit(*d);
            }
            PathCmd::Close => {}
        }
    }
    b
}

/// 统计矩形区域内覆盖率 > `threshold` 的像素数。区域参数是**画布像素**。
fn count_ink(img: &RasterImage, x: f64, y: f64, w: f64, h: f64, threshold: u8) -> usize {
    let x0 = x.floor().max(0.0) as u32;
    let y0 = y.floor().max(0.0) as u32;
    let x1 = (x + w).ceil().min(img.width as f64) as u32;
    let y1 = (y + h).ceil().min(img.height as f64) as u32;
    let mut n = 0usize;
    for py in y0..y1 {
        for px in x0..x1 {
            let v = img.gray[(py as usize) * (img.width as usize) + (px as usize)];
            if v > threshold {
                n += 1;
            }
        }
    }
    n
}

// ---------------------------------------------------------------------------
// 探针：把实测值打出来（--nocapture 时可见），同时兜住基本不变量
// ---------------------------------------------------------------------------

#[test]
fn test_notdef_probe_dump() {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let em = Length::from_milli(10_500);

    let cmds = glyph_path(&font, GlyphId::new(0), em);
    let (x0, y0, x1, y1) = bbox(&cmds);
    let notdef_adv = advance(&font, GlyphId::new(0), em);
    let (asc, desc) = vertical_metrics(&font, em);
    println!(
        "[probe] .notdef cmds={} bbox={}x{} ({}..{} , {}..{}) milli | advance={} milli (em={}) | asc={} desc={}",
        cmds.len(),
        x1 - x0,
        y1 - y0,
        x0,
        x1,
        y0,
        y1,
        notdef_adv.milli(),
        em.milli(),
        asc.milli(),
        desc.milli()
    );

    let text = mixed_text();
    let src = nonspace_chars(&text);
    let mut measure = |c: char| glyph_for(&font, c).map(|g| advance(&font, g, em));
    let (_, cmap_tokens) = tokenize_items(&text, em, Length::from_pt(300), &mut measure);

    let shaper = ShapeFont::new(bytes.clone(), 0).expect("整形器");
    let mut no_measure = |_c: char| -> Option<Length> { None };
    let (_, shaped_tokens) = tokenize_items_shaped(
        &text,
        em,
        Length::from_pt(300),
        &shaper,
        &ShapeFeatures::kernel_default(),
        &mut no_measure,
    );
    println!(
        "[probe] 源文本非空白字符={} | cmap token={} | shaped token={}",
        src.len(),
        cmap_tokens.len(),
        shaped_tokens.len()
    );
    for t in &shaped_tokens {
        println!(
            "[probe] shaped ch={:?} U+{:04X} gid={} adv={} milli",
            t.ch,
            t.ch as u32,
            t.gid,
            t.adv.milli()
        );
    }

    // 探针本身也要有硬断言：缺字必须在，且 .notdef 不是空轮廓。
    assert!(src.contains(&MISSING_FRAKTUR) && src.contains(&MISSING_EMOJI));
    assert!(
        !cmds.is_empty(),
        ".notdef 轮廓不能为空（否则页面上没有方框）"
    );
}

// ---------------------------------------------------------------------------
// 判据 1：字形数 == 源字符数
// ---------------------------------------------------------------------------

#[test]
fn test_missing_glyphs_are_not_dropped() {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let em = Length::from_milli(10_500);
    let text = mixed_text();
    let src = nonspace_chars(&text);

    // (a) cmap 回退路径：缺字不再 `continue`。
    let mut measure = |c: char| glyph_for(&font, c).map(|g| advance(&font, g, em));
    let (items, cmap_tokens) = tokenize_items(&text, em, Length::from_pt(300), &mut measure);
    assert_eq!(
        cmap_tokens.len(),
        src.len(),
        "cmap 路径缺字被跳过：{} 个源字符只产出 {} 个 token",
        src.len(),
        cmap_tokens.len()
    );
    // 一个 token 恰好一个 Box（`items_from_atoms` 的契约）。
    let boxes = items
        .iter()
        .filter(|it| matches!(it, matia_core::line::kp::Item::Box { .. }))
        .count();
    assert_eq!(boxes, cmap_tokens.len(), "token 数必须等于 Box 数");

    // (b) HarfBuzz 整形路径（生产路径）。
    let shaper = ShapeFont::new(bytes.clone(), 0).expect("整形器");
    let mut no_measure = |_c: char| -> Option<Length> { None };
    let (shaped_items, shaped_tokens) = tokenize_items_shaped(
        &text,
        em,
        Length::from_pt(300),
        &shaper,
        &ShapeFeatures::kernel_default(),
        &mut no_measure,
    );
    assert_eq!(
        shaped_tokens.len(),
        src.len(),
        "整形路径缺字被跳过：{} 个源字符只产出 {} 个 token",
        src.len(),
        shaped_tokens.len()
    );
    let shaped_boxes = shaped_items
        .iter()
        .filter(|it| matches!(it, matia_core::line::kp::Item::Box { .. }))
        .count();
    assert_eq!(shaped_boxes, shaped_tokens.len());

    // (c) 端到端：排版结果里的字形数 == 源字符数。
    let res = layout_blocks(&[(BlockKind::Paragraph, text.clone())], &font, &setup());
    assert_eq!(
        res.glyph_count,
        src.len(),
        "排版丢了缺字：{} 个源字符只排出 {} 个字形",
        src.len(),
        res.glyph_count
    );
    let glyphs = all_glyphs(&res);
    assert_eq!(glyphs.len(), src.len());
    for (i, (_, _, g)) in glyphs.iter().enumerate() {
        assert_eq!(
            g.ch, src[i],
            "第 {i} 个字形对应错字符（顺序必须与源文本一致）"
        );
    }
}

// ---------------------------------------------------------------------------
// 判据 2：缺字位置 gid == 0（回填后仍为 0）
// ---------------------------------------------------------------------------

#[test]
fn test_missing_glyphs_keep_gid_zero_after_layout() {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let text = mixed_text();
    let src = nonspace_chars(&text);
    let res = layout_blocks(&[(BlockKind::Paragraph, text.clone())], &font, &setup());
    let glyphs = all_glyphs(&res);
    assert_eq!(glyphs.len(), src.len());

    for (i, (_, _, g)) in glyphs.iter().enumerate() {
        let missing = matches!(src[i], MISSING_FRAKTUR | MISSING_EMOJI);
        if missing {
            assert_eq!(
                g.gid.to_u32(),
                0,
                "缺字 U+{:04X} 的 gid 必须是 0（.notdef），实际 {}",
                src[i] as u32,
                g.gid.to_u32()
            );
            assert_eq!(
                g.advance.milli(),
                g.size.milli(),
                "缺字的步进必须是 1em（.notdef 的 advance），实际 {} / em {}",
                g.advance.milli(),
                g.size.milli()
            );
        } else {
            assert_ne!(
                g.gid.to_u32(),
                0,
                "正常字符 U+{:04X} 的 gid 不应是 0（回填失败？）",
                src[i] as u32
            );
        }
    }

    // 体积决策的证据：`Token` 仍是 40 字节（gid==0 标记不改变布局）。
    assert_eq!(
        std::mem::size_of::<Token>(),
        40,
        "Token 体积变了：D-13 选的是「不新增字段、靠 gid==0 标记缺字」"
    );
}

// ---------------------------------------------------------------------------
// 判据 3：页面上该位置有墨（光栅化正/负控制）
// ---------------------------------------------------------------------------

#[test]
fn test_missing_glyph_leaves_ink_on_page() {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let text = mixed_text();
    let src = nonspace_chars(&text);
    let setup = setup();
    let res = layout_blocks(&[(BlockKind::Paragraph, text)], &font, &setup);
    assert_eq!(res.glyph_count, src.len(), "缺字必须进排版（不能静默丢）");

    let page = &res.pages[0];
    let line = &page.blocks[0].lines[0];
    assert_eq!(line.glyphs.len(), src.len());

    let renderer = Renderer::new(&bytes).expect("光栅化器");
    let img = renderer.rasterize(&res, 0, 600, 800).expect("光栅化失败");
    let (asc, desc) = vertical_metrics(&font, line.glyphs[0].size);
    let height_px = (asc + desc).to_pt_f64() * img.scale;
    let top_off = asc.to_pt_f64() * img.scale;

    // 逐个字形查墨：**每一个缺字**都必须有方框，不能只有第一个有。
    let mut missing_cells = 0usize;
    for (i, g) in line.glyphs.iter().enumerate() {
        let em_px = g.size.to_pt_f64() * img.scale;
        let (bx, by) = img.page_to_px(&res, g.x, line.baseline);
        // 阈值取 32 而不是 128：思源宋体的 `.notdef` 是**细线方框 + 叉**，
        // 10.5pt/600px 画布下笔画只有约 1px 宽，抗锯齿后覆盖率大部分落在
        // 32..128 之间；128 会把可见的方框误判成空白。
        let ink = count_ink(&img, bx, by - top_off, em_px, height_px, 32);
        println!(
            "[ink] glyph[{i}] ch={:?} U+{:04X} gid={} cell={:.1}px ink={ink}",
            g.ch,
            g.ch as u32,
            g.gid.to_u32(),
            em_px
        );
        assert_ne!(ink, 0, "第 {i} 个字形（U+{:04X}）位置是空白", g.ch as u32);
        if g.gid.to_u32() == 0 {
            missing_cells += 1;
        }
    }
    assert_eq!(missing_cells, 2, "mixed_text 里应有两个缺字（𝔄 与 😀）");

    // 负控制：同一行、同一高度的空白区（最后一个字形右移 2em，行已结束）必须零墨。
    let last = line.glyphs[line.glyphs.len() - 1];
    let (lx, ly) = img.page_to_px(&res, last.x, line.baseline);
    let ctrl = count_ink(
        &img,
        lx + 2.0 * last.size.to_pt_f64() * img.scale,
        ly - top_off,
        last.size.to_pt_f64() * img.scale,
        height_px,
        0,
    );
    assert_eq!(
        ctrl, 0,
        "负控制失败：行尾空白区不该有墨（数到 {} 像素）",
        ctrl
    );

    // 同一段落再导出 PDF：不 panic，且字体程序与文本层都真的写出来了。
    let pdf = layout_to_pdf(&res, &font);
    assert!(pdf.starts_with(b"%PDF-"), "PDF 头错误");
    let raw = String::from_utf8_lossy(&pdf);
    assert!(raw.contains("/CIDFontType0"), "缺字 PDF 没嵌入 CID 字体");
    assert!(raw.contains("/ToUnicode"), "缺字 PDF 没有文本层映射");
}

// ---------------------------------------------------------------------------
// 判据 4：不含缺字的文本，token 流与改动前逐字段相同
// ---------------------------------------------------------------------------

/// 改动前的 `tokenize_items` 循环（逐字抄自 D-13 之前的实现）。
/// 只用于"不含缺字"的输入：那时新旧代码走的是同一条分支。
fn old_tokenize(
    text: &str,
    em: Length,
    measure: &mut dyn FnMut(char) -> Option<Length>,
) -> Vec<Token> {
    let mut tokens = Vec::new();
    for (bidx, c) in text.char_indices() {
        if c.is_whitespace() {
            continue;
        }
        let Some(adv) = measure(c) else {
            continue;
        };
        tokens.push(Token {
            ch: c,
            gid: 0,
            adv,
            size: em,
            x_offset: Length::ZERO,
            y_offset: Length::ZERO,
            cluster_start: bidx,
            cluster_end: bidx + c.len_utf8(),
        });
    }
    tokens
}

#[test]
fn test_no_missing_text_token_stream_unchanged() {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let em = Length::from_milli(10_500);
    // 不含任何缺字：汉字 / 拉丁 / 全角标点 / 空白 / 换行。
    let text =
        "排版引擎的第一条不变量：版心必须被填满，末行除外。\nLatin 123 (A+B) —— 完。".repeat(3);

    let mut new_measure = |c: char| glyph_for(&font, c).map(|g| advance(&font, g, em));
    let (_, new_tokens) = tokenize_items(&text, em, Length::from_pt(300), &mut new_measure);

    let mut old_measure = |c: char| glyph_for(&font, c).map(|g| advance(&font, g, em));
    let old_tokens = old_tokenize(&text, em, &mut old_measure);

    assert_eq!(
        new_tokens, old_tokens,
        "不含缺字时 token 流必须与改动前逐字段相同（防回归）"
    );

    // 端到端：同一份输入排两次，PDF 必须逐字节相同（确定性没有被动坏）。
    let blocks = [(BlockKind::Paragraph, text.clone())];
    let a = layout_blocks(&blocks, &font, &setup());
    let b = layout_blocks(&blocks, &font, &setup());
    assert_eq!(layout_to_pdf(&a, &font), layout_to_pdf(&b, &font));
    assert_eq!(a.glyph_count, b.glyph_count);
}

// ---------------------------------------------------------------------------
// 判据 5：全缺字段落不 panic、不无线循环、行宽正确
// ---------------------------------------------------------------------------

#[test]
fn test_all_missing_paragraph_terminates_and_fills_width() {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let setup = setup();
    // 400 个缺字、无空白 → 必须跨多行；每字 1em，版心约 453pt。
    let text = MISSING_FRAKTUR.to_string().repeat(400);
    let res = layout_blocks(&[(BlockKind::Paragraph, text)], &font, &setup);

    assert_eq!(res.glyph_count, 400, "全缺字段落丢了字形");
    assert!(!res.pages.is_empty(), "全缺字段落没产出页面");

    let mut lines = 0usize;
    let cw = setup.content_width();
    for page in &res.pages {
        for block in &page.blocks {
            let total = block.lines.len();
            for (li, line) in block.lines.iter().enumerate() {
                lines += 1;
                assert!(!line.glyphs.is_empty(), "空行（排版进入死循环或丢行？）");
                // 契约与 line 层一致：非末行两端对齐后落在版心 0.5% 内；
                // 末行不拉伸（parfillskip），只需不超宽。
                if li + 1 == total {
                    assert!(
                        line.width.milli() <= cw.milli(),
                        "末行超宽：{} > 版心 {}",
                        line.width.milli(),
                        cw.milli()
                    );
                } else {
                    assert!(
                        line.width.within_ratio(cw, 5),
                        "非末行行宽 {} 偏离版心 {} 超过 0.5%（行 {lines}）",
                        line.width.milli(),
                        cw.milli()
                    );
                }
                for g in &line.glyphs {
                    assert_eq!(g.gid.to_u32(), 0);
                    assert_eq!(g.ch, MISSING_FRAKTUR);
                }
            }
        }
    }
    // 400 个 1em 缺字 / 版心 453.544pt → 每行 43 个，恰好 10 行（末行 13 个）。
    // 这是从"每字 1em + 版心宽"算出来的，不是测出来的阈值。
    assert_eq!(lines, 10, "全缺字段落的行数不对");

    // 导出不 panic、字体程序真的写出来了。
    let pdf = layout_to_pdf(&res, &font);
    assert!(pdf.starts_with(b"%PDF-"));
    let raw = String::from_utf8_lossy(&pdf);
    assert!(raw.contains("/CIDFontType0"), "全缺字 PDF 没嵌入字体");
    assert!(raw.contains("/ToUnicode"), "全缺字 PDF 没有文本层");
}

// ---------------------------------------------------------------------------
// 附：思源宋体的 .notdef 到底长什么样
// ---------------------------------------------------------------------------

#[test]
fn test_source_han_notdef_outline_is_a_visible_box() {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let em = Length::from_milli(10_500);
    let gid = GlyphId::new(0);

    // advance：思源宋体 .notdef = 1000/1000 em。
    assert_eq!(
        advance(&font, gid, em),
        em,
        ".notdef 的 advance 必须是 1em（方框才占一个字的位置）"
    );

    let cmds = glyph_path(&font, gid, em);
    assert!(!cmds.is_empty(), ".notdef 轮廓为空：必须自己画方框");
    let (x0, y0, x1, y1) = bbox(&cmds);
    // 字体由 sha256 钉死（`assets/fonts/SHA256SUMS`），所以轮廓指令与 bbox 写精确值：
    // 21 条指令 / 5 条子路径（外框 + 内部叉的 4 笔）/ bbox 8406 × 10500 毫点。
    // 换字体要同步改这里（与 `outline.rs::test_outline_glyph_counter_not_filled` 同一口径）。
    assert_eq!(cmds.len(), 21, ".notdef 指令数（实测 21）");
    assert_eq!(
        (x1 - x0, y1 - y0),
        (8_406, 10_500),
        ".notdef 的 bbox 必须是 0.8em × 1.0em（实测 8406 × 10500 毫点）"
    );
    // 至少两条子路径：思源宋体是「外框 + 内部叉」，空字体才会有 0 条。
    let moves = cmds
        .iter()
        .filter(|c| matches!(c, PathCmd::MoveTo(_)))
        .count();
    assert_eq!(moves, 5, ".notdef 子路径数（外框 + 叉的 4 笔，实测 5）");
    println!(
        "[notdef] cmds={} moves={} bbox={}x{} milli",
        cmds.len(),
        moves,
        x1 - x0,
        y1 - y0
    );
}
