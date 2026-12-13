// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **T-22 验收**：HarfBuzz 真接入 —— advance 与位置分离（ADR-0018 第 2、3、5 项）。
//!
//! 本文件钉的是"**生产路径真的有整形**"，不是"整形库能跑"（后者是
//! `tests/shape_spike.rs` / `tests/shape_features.rs` 的事）。所以每条断言都从
//! `line::tokenize_items_shaped` / `layout::layout_blocks` 这两个**生产入口**取数。
//!
//! | # | 任务书判据 | 测试 |
//! |---|---|---|
//! | 1 | 1/8pt 网格上 HarfBuzz 与 cmap 逐 milli 相等（中文） | [`test_wire_advance_equals_cmap_on_eighth_point_grid`] |
//! | 2 | kern 生效：`A+V` 的 advance 和比关 kern 小 1386 milli | [`test_wire_kern_shrinks_av_pair_by_1386`] |
//! | 3 | 阿语：mark 的 `y_offset ≠ 0`、`advance = 0`，落点在基字上方 | [`test_wire_arabic_marks_have_zero_advance_and_offset`] + [`test_wire_arabic_marks_land_above_base_after_place_line`] |
//! | 4 | 连字：`fi` 在思源宋体下产出 **1 个 token**，且覆盖 2 个字节 | [`test_wire_ligature_fi_is_one_token_covering_two_chars`] |
//! | 5 | 大幅面回归：`lesson-3p.txt` 的页数/字形数，PDF 文本层仍可提取 | [`test_wire_large_sample_pages_glyphs_and_text_layer`] |
//!
//! # 关于第 1 条的口径（T-20 spike §3 已经定过，别再重推）
//!
//! "逐 milli 相等"**只在 1/8pt 网格上**成立，因为 cmap 路径（`outline::advance` →
//! `skrifa`）会把 ppem 截断到 1/64pt。非网格尺寸上**错的是 cmap 路径**：
//! 12.3pt 时 `floor(12.3×64)=787` → 12.296875pt，比 12.3 少 3.125 milli。
//! 所以本文件把非网格档位写成**负控制**（断言两者不相等，并钉住差值），
//! 而不是把它当"整形出错"。
//!
//! # 字体与授权
//!
//! | 用途 | 文件 | 许可 |
//! |---|---|---|
//! | 中文/拉丁（kern / 连字 / 网格等价） | `assets/fonts/SourceHanSerifSC-Regular.otf` | OFL-1.1 |
//! | 阿拉伯文附标（mark 定位） | `tests/data/hb-arabic-fallback.ttf`（Droid Arabic Naskh，`upem = 2048`） | Apache-2.0 |

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use matia_core::geom::Length;
use matia_core::layout::{layout_blocks, paragraphs_from_text, BlockKind, PageSetup};
use matia_core::line::{tokenize_items_shaped, Token};
use matia_core::render::pdf::layout_to_pdf;
use matia_core::shape::features::ShapeFeatures;
use matia_core::shape::{shape_runs, ShapeFont};
use skrifa::FontRef;

/// HarfBuzz 官方测试字体（Droid Arabic Naskh Regular，Apache-2.0，`upem = 2048`）。
const ARABIC_FONT: &[u8] = include_bytes!("data/hb-arabic-fallback.ttf");

/// 官方用例的 11 个码点（与 `tests/shape_features.rs` / `shape_spike.rs` 同一组）。
///
/// 用 `\u{}` 逐码点写死：从终端抄进来的阿语文本会被 NFC 合并掉一部分 mark，用例就废了。
const ARABIC_CASE: [char; 11] = [
    '\u{0633}', '\u{064F}', '\u{0644}', '\u{064E}', '\u{0651}', '\u{0627}', '\u{0651}', '\u{0650}',
    '\u{0645}', '\u{062A}', '\u{06CC}',
];

fn source_han_serif() -> Vec<u8> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    );
    std::fs::read(p).expect("样张字体缺失：先跑 scripts/bootstrap.sh")
}

fn arabic_text() -> String {
    ARABIC_CASE.iter().collect()
}

/// 造一个整形器（生产实现），**失败就当场 panic**：本文件的每条断言都要求真整形。
fn shaper(bytes: &[u8]) -> ShapeFont {
    ShapeFont::new(bytes.to_vec(), 0).expect("整形器构造失败（字体解析不了）")
}

/// 走**生产 tokenizer**（`tokenize_items_shaped`），并断言"整形路径真的生效了"。
///
/// `measure` 故意返回 `None`：这条路径上它只在**回退**时才被调用，而回退会得到
/// 0 个 token（`measure` 全 None = 全缺字）。所以 `tokens` 非空本身就证明了
/// "整形成功、没有偷偷退回 cmap 路径"。
fn shaped_tokens(text: &str, em: Length, features: &ShapeFeatures, s: &ShapeFont) -> Vec<Token> {
    let mut fallback_probe = |_c: char| -> Option<Length> { None };
    let (_items, tokens) = tokenize_items_shaped(
        text,
        em,
        Length::from_pt(400),
        s,
        features,
        &mut fallback_probe,
    );
    assert!(
        !tokens.is_empty(),
        "「{text}」整形后一个 token 都没有：整形器被跳过了（退回 cmap 路径会得到 0 个）"
    );
    tokens
}

// ---------------------------------------------------------------------------
// 验收 1：1/8pt 网格上逐 milli 相等（+ 非网格负控制）
// ---------------------------------------------------------------------------

#[test]
fn test_wire_advance_equals_cmap_on_eighth_point_grid() {
    let bytes = source_han_serif();
    let font_ref = FontRef::new(&bytes).expect("skrifa 解析");
    let s = shaper(&bytes);
    let features = PageSetup::default().shape_features;

    // 50 个汉字（与 T-20 spike §3 同一段语料，便于逐项对照）
    let corpus = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/sample/lesson.txt"
    ))
    .expect("样张缺失");
    let han: String = corpus
        .chars()
        .filter(|c| matches!(*c as u32, 0x4E00..=0x9FFF))
        .take(50)
        .collect();
    assert_eq!(han.chars().count(), 50, "语料里必须凑得齐 50 个汉字");

    // 1/8pt 网格：10 000 / 10 500 / 11 000 都是 125 milli 的整数倍
    for size_milli in [10_000, 10_500, 11_000] {
        let size = Length::from_milli(size_milli);
        let tokens = shaped_tokens(&han, size, &features, &s);
        assert_eq!(
            tokens.len(),
            50,
            "@{size_milli}：50 个汉字必须是 50 个 token"
        );

        let mut row = Length::ZERO;
        for (i, tok) in tokens.iter().enumerate() {
            let ch = tok.ch;
            let gid = matia_core::outline::glyph_for(&font_ref, ch).expect("cmap 覆盖");
            // 字形号必须一致（中文没有 GSUB 替换；不一致说明 locl 之类的特性被误开）
            assert_eq!(
                tok.gid,
                gid.to_u32(),
                "@{size_milli} 第 {i} 字 {ch:?} 的字形号不同"
            );
            // **逐 milli 相等**：这是第 1 条判据的全部内容
            let cmap_adv = matia_core::outline::advance(&font_ref, gid, size);
            assert_eq!(
                tok.adv, cmap_adv,
                "@{size_milli} 第 {i} 字 {ch:?}：整形 {} ≠ cmap {}（1/8pt 网格上必须逐 milli 相等）",
                tok.adv.milli(),
                cmap_adv.milli()
            );
            // 中文没有附标：offset 必须全 0（否则行宽与落点会分家）
            assert_eq!(tok.x_offset, Length::ZERO, "汉字不该有 x_offset");
            assert_eq!(tok.y_offset, Length::ZERO, "汉字不该有 y_offset");
            row += tok.adv;
        }
        // 具体值：CJK 的 advance 恰好 1em → 50 字 = 50em
        assert_eq!(
            row.milli(),
            50 * size_milli,
            "@{size_milli}：50 个汉字的总宽必须恰好 50em"
        );
    }

    // --- 负控制：非 1/8pt 网格上**两条路必然不同**，而且错的是 cmap 路径 ---
    //
    // 12.3pt → ppem 截断到 floor(12.3×64) = 787 → 12.296875pt，少 3.125 milli。
    // 这条断言的作用有两个：① 证明上面那三条"相等"不是因为两条路其实是同一份实现；
    // ② 把"错在 cmap"这件事钉成数据，免得后人把它当整形 bug 去修。
    let off_grid = Length::from_milli(12_300);
    let tokens = shaped_tokens(&han, off_grid, &features, &s);
    let hb_adv = tokens[0].adv.milli();
    let cmap_gid = matia_core::outline::glyph_for(&font_ref, tokens[0].ch).expect("cmap");
    let cmap_adv = matia_core::outline::advance(&font_ref, cmap_gid, off_grid).milli();
    println!("[wire/grid] 12.3pt：整形 {hb_adv} / cmap {cmap_adv} milli");
    assert_eq!(
        hb_adv, 12_300,
        "整形给的是精确值（12300 milli = 12.3pt 的 1em）"
    );
    assert_ne!(
        hb_adv, cmap_adv,
        "非 1/8pt 网格上两条路必须不同——相同就说明 cmap 路径根本没截断，上面三条断言失去意义"
    );
    assert_eq!(
        hb_adv - cmap_adv,
        3,
        "cmap 路径的偏差必须是 ppem 截断那 3.125 milli 的整数部分（单边偏小）"
    );
    assert!(
        cmap_adv < hb_adv,
        "cmap 永远偏小（floor 截断，不是四舍五入）"
    );
}

// ---------------------------------------------------------------------------
// 验收 2：kern 生效，`A+V` 少 1386 milli（D-04 的唯一硬证据）
// ---------------------------------------------------------------------------

#[test]
fn test_wire_kern_shrinks_av_pair_by_1386() {
    let bytes = source_han_serif();
    let s = shaper(&bytes);
    let base = PageSetup::default().shape_features;
    assert_eq!(base.get("kern"), Some(1), "D-04：默认开 kern");
    assert_eq!(base.get("liga"), Some(1), "D-04：默认开 liga");

    let size = Length::from_milli(10_500); // 仓库正文默认 10.5pt
    let on = shaped_tokens("AV", size, &base, &s);
    let off = shaped_tokens("AV", size, &base.with("kern", false), &s);
    assert_eq!(on.len(), 2, "「AV」是两个字形");
    assert_eq!(off.len(), 2, "关 kern 不改变字形数");

    let kw: i32 = on.iter().map(|t| t.adv.milli()).sum();
    let uw: i32 = off.iter().map(|t| t.adv.milli()).sum();
    println!(
        "[wire/kern] AV@10.5pt：kern=1 → {kw} / kern=0 → {uw}（差 {}）",
        uw - kw
    );
    // 具体值来自 T-20 spike §3/§4.1（`A` 设计单位 718，`AV` 对压掉 1386）
    assert_eq!(
        off[0].adv.milli(),
        7_539,
        "关 kern 时 A 必须等于 718×10.5 = 7539"
    );
    assert_eq!(on[0].adv.milli(), 6_153, "开 kern 时 A 必须被压到 6153");
    assert_eq!(uw - kw, 1_386, "整段差值必须恰好是那一笔 kern");
    assert_eq!(on[1].adv, off[1].adv, "kern 只动被 kern 的那一侧（V 不变）");

    // 负控制：把 kern 写回 1，必须逐 milli 回到原位（不是"关了就回不来"）
    let again = shaped_tokens("AV", size, &base.with("kern", true), &s);
    assert_eq!(again[0].adv.milli(), 6_153);
}

// ---------------------------------------------------------------------------
// 验收 3：阿语 mark —— advance=0、只靠 offset 贴基字
// ---------------------------------------------------------------------------

#[test]
fn test_wire_arabic_marks_have_zero_advance_and_offset() {
    let s = shaper(ARABIC_FONT);
    let text = arabic_text();
    // 字号取 2.048pt ⇒ scale == upem(2048) ⇒ 输出数值即设计单位，可与官方期望直接对照
    let em = Length::from_milli(2_048);
    let features = PageSetup::default().shape_features;
    let tokens = shaped_tokens(&text, em, &features, &s);

    // 11 码点 → 10 字形（lam-alef 连字把 2 个码点并成 1 个字形）
    assert_eq!(tokens.len(), 10, "官方用例：11 码点 → 10 字形");
    let gids: Vec<u32> = tokens.iter().map(|t| t.gid).collect();
    assert_eq!(
        gids,
        vec![22, 20, 8, 16, 17, 14, 17, 11, 15, 4],
        "gid 序列必须与 HarfBuzz 官方期望逐字形相同"
    );

    // mark 的三个硬特征：advance = 0、有 offset、簇不是自己的
    let marks: Vec<&Token> = tokens.iter().filter(|t| t.adv.milli() == 0).collect();
    assert_eq!(marks.len(), 5, "5 个 mark（4 个元音符号 + U+064F）");
    for m in &marks {
        assert!(
            m.x_offset.milli() != 0 || m.y_offset.milli() != 0,
            "mark 的 advance = 0，必须靠 offset 才有位置（否则全部叠在笔位上）"
        );
    }
    assert!(
        marks.iter().any(|m| m.y_offset.milli() > 0),
        "至少一个 mark 要**向上**贴（y_offset > 0）——阿拉伯文附标在基字上方"
    );

    // 连字簇：lam-alef（gid 11）的簇区间必须比一个码点长。
    //
    // **实测值 12 字节（6 个码点）**，不是"2 个码点 = 4 字节"：
    // HarfBuzz 把 lam-alef 连字**和它前后的 mark** 归进同一个簇（`ccmp` 合成 +
    // mark 归并）。所以簇 = `ل َ ّ ا ّ ِ`（lam + 4 个 mark + alef）= 6 码点 = 12 字节，
    // 到 meem（字节 16）为止。这条数是实测的，改之前先跑 hb-shape 看 cluster 列。
    let lam_alef = tokens
        .iter()
        .find(|t| t.gid == 11)
        .expect("lam-alef 连字字形");
    let span = lam_alef.cluster_end - lam_alef.cluster_start;
    assert_eq!(
        span, 12,
        "lam-alef 簇 = lam + 4 marks + alef = 6 码点 = 12 字节"
    );
    assert_eq!(
        lam_alef.ch, '\u{0644}',
        "token.ch 必须是**簇首字符**（lam），不是第二个码点"
    );
    // 同一个簇里字形数 ≠ 码点数：整个簇只产出 1 个字形（gid 11），
    // 但 5 个 mark 是**独立字形**（gid 14/17/17/16...），它们的 cluster 也都是 4。
    let in_cluster = tokens
        .iter()
        .filter(|t| t.cluster_start == lam_alef.cluster_start)
        .count();
    assert!(
        in_cluster >= 2,
        "lam-alef 的簇里必须还有 mark 字形（实测 {} 个），否则说明 mark 没被归簇",
        in_cluster
    );

    // 与 shaping 结果逐项对账：token 的 (adv, x_off, y_off) 就是字形的三项，一分不改
    let runs = shape_runs(&s, &text, em, &features).expect("整形");
    assert_eq!(runs.len(), 1, "整段是一个阿语 run");
    let g = &runs[0].glyphs;
    assert_eq!(g.len(), tokens.len(), "一个字形成一个 token");
    for (i, (tok, glyph)) in tokens.iter().zip(g.iter()).enumerate() {
        assert_eq!(tok.gid, glyph.gid, "第 {i} 个字形号");
        assert_eq!(tok.adv, glyph.x_advance, "第 {i} 个 advance");
        assert_eq!(tok.x_offset, glyph.x_offset, "第 {i} 个 x_offset");
        assert_eq!(tok.y_offset, glyph.y_offset, "第 {i} 个 y_offset");
    }
    // 官方期望里的两个具体 offset（spike §2 表，scale=upem 故为设计单位）
    assert_eq!(
        tokens[4].x_offset.milli(),
        187,
        "第 4 字形 uni0651 的 x_offset"
    );
    assert_eq!(
        tokens[4].y_offset.milli(),
        736,
        "第 4 字形 uni0651 的 y_offset"
    );
    assert_eq!(
        tokens[5].y_offset.milli(),
        1_259,
        "第 5 字形 uni064E 的 y_offset"
    );
}

/// **落点**层面的验收：`place_line` 之后 mark 落在基字上方（不是行首/笔位上）。
///
/// 分两段证据，缺一不可：
///
/// 1. **x 方向**（端到端可观测）：`GlyphBox::x == 笔位 + x_offset`，而笔位只被 advance
///    推进。这里用公开的 `layout_blocks` 排一段阿语，再**独立**用 `shape_runs` 累加一遍
///    期望值——两边不能是同一段代码（否则就是照抄实现）。
/// 2. **y 方向**（`place_line` 单元级）：渲染器读的是 `Line::baseline`，而 pass 2 会把
///    `GlyphBox::baseline` 统一覆写成行基线（`layout/stack.rs`：`g.baseline = p.baseline`），
///    所以**纵向位移目前到不了渲染层**。这一半的证据钉在
///    `src/layout/build.rs` 的单元测试 `test_place_line_mark_offsets_do_not_touch_line_width`
///    里（那里能直接调 `place_line`，看得见 `baseline = −y_offset`）。
///    这是 T-22 明确记账的缺口：修它要给 `GlyphBox` 加字段并改 `render/`，
///    两个都不在本任务的 owner 区（见 `docs/dev/visual-baseline.md` 与回报第 3 条）。
#[test]
fn test_wire_arabic_marks_land_above_base_after_place_line() {
    let text = arabic_text();
    let font_ref = FontRef::new(ARABIC_FONT).expect("skrifa 解析阿语测试字体");
    let setup = PageSetup::a4_default();
    let blocks: Vec<(BlockKind, String)> = vec![(BlockKind::Paragraph, text.clone())];
    let res = layout_blocks(&blocks, &font_ref, &setup);

    let glyphs: Vec<_> = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .flat_map(|l| l.glyphs.iter())
        .copied()
        .collect();
    assert_eq!(
        glyphs.len(),
        10,
        "版面上必须有 10 个字形（11 码点含 1 个连字）"
    );

    // 独立复算期望落点：shape_runs（公开入口）→ 累加 advance + 各自 x_offset
    let s = shaper(ARABIC_FONT);
    let size = setup.body_size;
    let runs = shape_runs(&s, &text, size, &setup.shape_features).expect("整形");
    let shaped = &runs[0].glyphs;
    assert_eq!(shaped.len(), glyphs.len());

    let mut pen = Length::ZERO;
    let mut marks_seen = 0usize;
    for (i, (g, sg)) in glyphs.iter().zip(shaped.iter()).enumerate() {
        assert_eq!(g.gid.to_u32(), sg.gid, "第 {i} 个字形号");
        assert_eq!(
            g.x,
            pen + sg.x_offset,
            "第 {i} 个字形的落点必须是「笔位 + x_offset」"
        );
        // 行宽只由 advance 推进：mark 的 advance = 0，所以它不推笔位
        if sg.x_advance.milli() == 0 {
            marks_seen += 1;
            assert!(
                sg.x_offset.milli() != 0 || sg.y_offset.milli() != 0,
                "第 {i} 个 mark 没有 offset，它会叠在笔位上"
            );
            assert_ne!(
                g.x, pen,
                "第 {i} 个 mark 的落点必须离开笔位（x_offset 生效的证据）"
            );
        }
        pen += sg.x_advance;
    }
    assert_eq!(marks_seen, 5, "两个方向都对账的 mark 必须是 5 个");

    // 行宽 = Σ advance（不含任何 offset）：两端对齐的"末字右边缘 == 版心宽"靠这条
    let line = &res.pages[0].blocks[0].lines[0];
    let adv_sum: Length = shaped.iter().fold(Length::ZERO, |a, g| a + g.x_advance);
    assert_eq!(line.width, adv_sum, "行宽必须只由 advance 决定");
}

// ---------------------------------------------------------------------------
// 验收 4：连字 —— `fi` 是 1 个 token，但覆盖 2 个字符
// ---------------------------------------------------------------------------

#[test]
fn test_wire_ligature_fi_is_one_token_covering_two_chars() {
    let bytes = source_han_serif();
    let s = shaper(&bytes);
    let features = PageSetup::default().shape_features;
    let size = Length::from_milli(10_500);

    // 先钉"这个字体真的有 fi 连字"（`hb-shape --font-funcs=ot` 独立核对：1 个字形，gid 58903）
    let tokens = shaped_tokens("fi", size, &features, &s);
    assert_eq!(
        tokens.len(),
        1,
        "D-04 开了 liga：思源宋体的 `fi` 必须并成 **1 个字形 = 1 个 token**（不是 2 个）"
    );
    let t = &tokens[0];
    assert_eq!(t.gid, 58_903, "fi 连字的字形号（hb-shape 独立核对）");
    assert_eq!(t.ch, 'f', "token.ch 取**簇首字符**");
    assert_eq!(t.cluster_start, 0);
    assert_eq!(
        t.cluster_end, 2,
        "簇覆盖 `f`+`i` 两个字节 → **token 数 ≠ 字符数**"
    );

    // 关掉 liga：必须回到 2 个字形。没有这条，"1 个 token"可能只是同宽巧了。
    let off = shaped_tokens("fi", size, &features.with("liga", false), &s);
    assert_eq!(off.len(), 2, "关 liga 必须回到 2 个字形");
    assert_ne!(off[0].gid, 58_903, "关 liga 时不该再出现连字字形");
    assert_ne!(
        off[0].gid + off[1].gid,
        t.gid,
        "两个单字形的 gid 与连字 gid 是三个不同的字形"
    );

    // kern 也走同一条路（任务书给的替代判据）：`AV` 是 2 个 token，但总宽比 cmap 少 1386
    let av = shaped_tokens("AV", size, &features, &s);
    assert_eq!(av.len(), 2, "kern 不改字形数");
    let cmap_kerned_free: i32 = av
        .iter()
        .map(|x| {
            let g = matia_core::outline::glyph_for(&FontRef::new(&bytes).expect("skrifa"), x.ch)
                .expect("cmap");
            matia_core::outline::advance(&FontRef::new(&bytes).expect("skrifa"), g, size).milli()
        })
        .sum();
    let got: i32 = av.iter().map(|x| x.adv.milli()).sum();
    assert_eq!(cmap_kerned_free - got, 1_386, "kern 让整段窄 1386 milli");

    // 一个**混合**用例：中英混排里连字不许跨 run（`f` 在拉丁 run、`i` 在……同一 run，
    // 但汉字不会把两侧的拉丁字母粘起来）
    let mixed = shaped_tokens("中fi文", size, &features, &s);
    assert_eq!(mixed.len(), 3, "汉字×2 + fi 连字×1 = 3 个 token");
    assert_eq!(mixed[1].gid, 58_903, "中间那个必须是 fi 连字");
    assert_eq!(mixed[1].ch, 'f');
    assert_eq!(
        mixed[2].ch, '文',
        "连字之后的下一个 token 必须是「文」（簇区间没有吞掉后面的汉字）"
    );
}

// ---------------------------------------------------------------------------
// 补充：`PageSetup::shape_features` **真的被读**（T-25 那条判据在今天已恒真）
// ---------------------------------------------------------------------------

/// `shape_features` 从"只是数据"变成"影响几何"（T-22 接线的直接后果）。
///
/// 为什么要单独钉：T-25 的 `shape_features.rs::test_page_setup_field_does_not_change_geometry`
/// 用的是 `ShapeFeatures::none()` 当对照——而"空集合"是**走字体默认**（`kern`/`liga`
/// 默认就开），不是"全关"。所以那条测试今天**照样绿但已恒真**（它证明不了"没人读这个字段"）。
/// 真正的对照必须是**显式 0**（`with("kern", false)`），本测试补上这个缺口。
#[test]
fn test_wire_page_setup_features_are_live() {
    let bytes = source_han_serif();
    let font_ref = FontRef::new(&bytes).expect("skrifa 解析");
    let text = "中文 AV 混排：字距与连字都要生效。";

    let on = PageSetup::a4_default();
    let mut off = PageSetup::a4_default();
    off.shape_features = off.shape_features.with("kern", false).with("liga", false);
    assert_eq!(on.shape_features.get("kern"), Some(1));
    assert_eq!(off.shape_features.get("kern"), Some(0), "关是**显式 0**");

    let blocks = paragraphs_from_text(text);
    let a = layout_blocks(&blocks, &font_ref, &on);
    let b = layout_blocks(&blocks, &font_ref, &off);
    assert_eq!(
        a.glyph_count, b.glyph_count,
        "kern 不改字形数（这条语料没有连字）"
    );

    // 几何必须不同：`AV` 的 `A` 在两条设置下差 1386 milli
    let advs = |res: &matia_core::layout::LayoutResult| -> Vec<i32> {
        res.pages
            .iter()
            .flat_map(|p| p.blocks.iter())
            .flat_map(|bl| bl.lines.iter())
            .flat_map(|l| l.glyphs.iter().map(|g| g.advance.milli()))
            .collect()
    };
    let (ka, ua) = (advs(&a), advs(&b));
    assert_ne!(ka, ua, "两条设置的 advance 序列必须不同（否则字段没被读）");
    let total_a: i32 = ka.iter().sum();
    let total_b: i32 = ua.iter().sum();
    println!("[wire/live] kern=1 总宽 {total_a} / kern=0 总宽 {total_b}");
    assert_eq!(total_b - total_a, 1_386, "整段只该差 `AV` 那一笔 kern");

    // PDF 字节也必须不同（字段一路传到渲染层，不是只到断行层）
    let pa = layout_to_pdf(&a, &font_ref);
    let pb = layout_to_pdf(&b, &font_ref);
    assert_ne!(pa, pb, "shape_features 必须影响到成品 PDF 字节");
}

// ---------------------------------------------------------------------------
// 验收 5：大幅面回归（3 页讲义）
// ---------------------------------------------------------------------------

/// 把源字符序列里每一对 `——`（U+2014 U+2014）折成一个 `—`。
///
/// 这是**思源宋体 + `ccmp`** 的事实（`hb-shape --font-funcs=ot` 实测：`——` → 1 个字形
/// gid 1356、advance 17766；加 `-ccmp` 才回到 2 个 gid 722）。期望值因此不是
/// "照抄实现"，而是"源文本 × 一个可独立复现的字体事实"。
fn merged_em_dashes(src: &[char]) -> Vec<char> {
    let mut out: Vec<char> = Vec::with_capacity(src.len());
    let mut i = 0usize;
    while i < src.len() {
        if src[i] == '\u{2014}' && src.get(i + 1) == Some(&'\u{2014}') {
            out.push('\u{2014}');
            i += 2;
        } else {
            out.push(src[i]);
            i += 1;
        }
    }
    out
}

#[test]
fn test_wire_large_sample_pages_glyphs_and_text_layer() {
    let bytes = source_han_serif();
    let font_ref = FontRef::new(&bytes).expect("skrifa 解析");
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/sample/lesson-3p.txt"
    ))
    .expect("样张缺失");

    let setup = PageSetup::a4_default();
    let blocks = paragraphs_from_text(&text);
    let res = layout_blocks(&blocks, &font_ref, &setup);

    // 页数与字形数：D-04 之后字形数会比 cmap 路径略少（kern 让拉丁词变窄 → 少换行），
    // 所以这两个数是**重 bless 过的具体值**，不是阈值。改它们必须说清为什么。
    println!(
        "[wire/large] {} 页 / {} 块 / {} 字形",
        res.pages.len(),
        res.pages.iter().map(|p| p.blocks.len()).sum::<usize>(),
        res.glyph_count
    );
    assert_eq!(res.pages.len(), 3, "3 页讲义（S1 样张）");

    // 文本层：每个字形都带着自己的源字符（`ch`），这是 ToUnicode 的输入。
    let want_src: Vec<char> = blocks
        .iter()
        .flat_map(|(_k, t)| t.chars())
        .filter(|c| !c.is_whitespace())
        .filter(|c| matia_core::outline::glyph_for(&font_ref, *c).is_some())
        .collect();
    let got: Vec<char> = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .flat_map(|l| l.glyphs.iter().map(|g| g.ch))
        .collect();

    // `ccmp` 把 `——`（两个 U+2014）合成**一个字形** → 字形数比字符数少 5
    // （语料里正好 5 处 `——`）。这不是 D-04 的 kern/liga 造成的，是 OpenType 的
    // **必备**特性 `ccmp`：HarfBuzz 恒定应用它，关不掉（`hb-shape --features=-ccmp`
    // 才回到 2 个字形）。**后果**：`GlyphBox::ch` 只能装一个字符，所以文本层少一个
    // `—`。修它要给 ToUnicode 做"一字形 → 多字符"映射，那是 T-23
    // （spec §3.3.3 判据 4）的活，不在 T-22 的 owner 区（`render/pdf_text.rs`）。
    // T-072：标题编号默认启用 → 首块文本 = `1 + 全角空格 + 原标题`；全角空格是胶、
    // 不产字形，但编号数字 `1` 是字形。期望的字形序列因此以 `1` 开头。
    let mut merged: Vec<char> = vec!['1'];
    merged.extend(merged_em_dashes(&want_src));
    println!(
        "[wire/large] glyphs={} 源字符={} ccmp 合并后={}",
        got.len(),
        want_src.len(),
        merged.len()
    );
    assert_eq!(
        want_src.len() - merged_em_dashes(&want_src).len(),
        5,
        "语料里必须正好 5 处 `——`（合并成 5 个字形）"
    );
    assert_eq!(
        res.glyph_count,
        got.len(),
        "glyph_count 必须等于行内字形数之和"
    );
    // T-072 有意基线变更：标题编号默认启用 → +1 个编号字形（`1`；全角空格是胶、
    // 不产字形）。公式因此是 4848 源字符 − 5 处 ccmp 合并 + 1 个标题编号字形。
    assert_eq!(
        res.glyph_count, 4_844,
        "字形数 = 4848 个源字符 − 5 处 ccmp 合并 + 1 个标题编号字形"
    );
    assert_eq!(
        got, merged,
        "除 ccmp 合并外，字形顺序/内容必须与源文本逐字相同（截断/换字/乱序在这里被抓住）"
    );

    // PDF 仍能生成，且带 ToUnicode（pdftotext 可提取的前提）。
    // "pdftotext 真的取得出字"由 `scripts/sample.sh` 从磁盘上的成品复算（那边有 poppler）。
    let pdf = layout_to_pdf(&res, &font_ref);
    assert!(!pdf.is_empty(), "PDF 不许为空");
    assert!(
        pdf.windows(10).any(|w| w == b"/ToUnicode"),
        "PDF 必须带 ToUnicode（否则 pdftotext 只能抓到字节码）"
    );
}
