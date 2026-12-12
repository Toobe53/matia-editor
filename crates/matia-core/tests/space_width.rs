// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-044（标点挤压接线）与 T-047（空格分类宽度）的**排版面**验收。
//!
//! 断言只走公开 API：`layout::layout_blocks` 的 `Line`/`GlyphBox`，以及
//! `line::tokenize_items` 产出的项流。**不读** `line/` 内部任何中间结构——
//! "函数正确"不算数，这里证明的是"排版里真的生效"。
//!
//! # E-7 的规格冲突（T-047 偏离处，交付报告里逐条列明）
//!
//! `engine-capability-spec.md` §3.3.7 #6 说"三种空格产出的 PDF 内容流必须不同"，
//! 但 `work-split.md` §2.3 T-047 行只给 U+3000/U+0020/U+00A0/U+2009 定了宽度，
//! TAB 属"其它空白按现状"（0.25em 胶）。本文件按 **work-split 的可执行规格**落地：
//! - U+3000 = 1em、U+0020 = 0.25em：两者行宽必须差 **0.75em**（不同）；
//! - TAB 与 U+0020 同宽（都是 0.25em）→ 行宽/断行/落点逐字段相同（"同宽度等价"的内容等式）；
//! - 三种空格都不改字形序列（空白不产字形）→ 内容不丢。

use matia_core::geom::Length;
use matia_core::layout::{layout_blocks, BlockKind, GlyphBox, LayoutResult, PageSetup};
use matia_core::line::kp::{Item, INF_PENALTY};
use matia_core::line::tokenize_items;
use skrifa::FontRef;

const FONT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
);

fn font_bytes() -> Vec<u8> {
    std::fs::read(FONT)
        .unwrap_or_else(|e| panic!("需要样张字体 {FONT}（scripts/bootstrap.sh 会拉）：{e}"))
}

fn layout_text(text: &str, setup: &PageSetup) -> LayoutResult {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析失败");
    layout_blocks(&[(BlockKind::Paragraph, text.to_string())], &font, setup)
}

/// 取**唯一一行**（夹具自检：短句必须一行排得下，否则下面的宽度等式没有意义）。
///
/// 返回克隆：调用点写 `single_line(&layout_text(...))` 时临时 `LayoutResult` 不会活到
/// 借用结束之后（Rust 的临时值生命周期），克隆让夹具写法保持一行。
fn single_line(res: &LayoutResult, text: &str) -> matia_core::layout::Line {
    assert_eq!(res.pages.len(), 1, "夹具 {text:?} 必须只排一页");
    let blocks = &res.pages[0].blocks;
    assert_eq!(blocks.len(), 1, "夹具 {text:?} 必须只排一块");
    assert_eq!(
        blocks[0].lines.len(),
        1,
        "夹具 {text:?} 必须一行排得下（版心 {:?} 太窄？）",
        res.setup.content_width()
    );
    blocks[0].lines[0].clone()
}

fn glyph_chars(glyphs: &[GlyphBox]) -> String {
    glyphs.iter().map(|g| g.ch).collect()
}

/// 全文的字形序列（跨页/块/行按输出顺序拼接）——内容等式的唯一依据。
fn all_glyph_chars(res: &LayoutResult) -> String {
    res.pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .flat_map(|l| l.glyphs.iter())
        .map(|g| g.ch)
        .collect()
}

/// 版心宽 = `em_times × 正文字号`（窄版心把断点逼出来，与 `kinsoku_whitespace.rs` 同法）。
fn setup_with_measure(em_times: i32) -> PageSetup {
    let mut setup = PageSetup::a4_default();
    let content = Length::from_milli(setup.body_size.milli() * em_times);
    setup.width = content + setup.margin + setup.margin;
    setup
}

// ---------------------------------------------------------------------------
// T-047：空格分类宽度
// ---------------------------------------------------------------------------

/// `中文　测试` 的行宽 == `中文测试` + **恰好 1 em**（U+3000 全角空格）。
#[test]
fn test_line_fullwidth_space_is_one_em() {
    let setup = PageSetup::a4_default();
    let em = setup.body_size;

    let base = single_line(&layout_text("中文测试", &setup), "中文测试");
    let full = single_line(&layout_text("中文　测试", &setup), "中文　测试");

    // 内容等式：空白不产字形，两段的字形序列必须逐字相同（不丢字、不重排）。
    assert_eq!(
        glyph_chars(&full.glyphs),
        glyph_chars(&base.glyphs),
        "全角空格不得改动字形/文本层"
    );
    // 宽度等式：只差那一个全角空格 = 1em。
    assert_eq!(
        full.width,
        base.width + em,
        "U+3000 全角空格必须贡献恰好 1em：全角行宽 {:?} vs 基准 {:?} + em {:?}",
        full.width,
        base.width,
        em
    );
}

/// U+0020 半角空格 = 1/4 em（与 `between_gap` 的中西文间距同宽，这是回归对照）。
#[test]
fn test_line_halfwidth_space_is_quarter_em() {
    let setup = PageSetup::a4_default();
    let em = setup.body_size;
    let base = single_line(&layout_text("中文测试", &setup), "中文测试");
    let half = single_line(&layout_text("中文 测试", &setup), "中文 测试");
    assert_eq!(glyph_chars(&half.glyphs), glyph_chars(&base.glyphs));
    assert_eq!(
        half.width,
        base.width + Length::from_em_per_mille(em, 250),
        "U+0020 半角空格必须贡献恰好 1/4 em"
    );
}

/// U+2009 THIN SPACE = 1/5 em。
#[test]
fn test_line_thin_space_is_one_fifth_em() {
    let setup = PageSetup::a4_default();
    let em = setup.body_size;
    let base = single_line(&layout_text("中文测试", &setup), "中文测试");
    let thin = single_line(&layout_text("中文\u{2009}测试", &setup), "中文<U+2009>测试");
    assert_eq!(glyph_chars(&thin.glyphs), glyph_chars(&base.glyphs));
    assert_eq!(
        thin.width,
        base.width + Length::from_em_per_mille(em, 200),
        "U+2009 THIN SPACE 必须贡献恰好 1/5 em"
    );
}

/// E-7 的"同宽度等价"判据：TAB 属"其它空白按现状"（0.25em），与 U+0020 产出的
/// 行宽/断行/字形落点必须**逐字段相同**（内容等式），而 U+3000 必须不同。
#[test]
fn test_line_tab_matches_halfwidth_space() {
    let setup = PageSetup::a4_default();
    let em = setup.body_size;

    // 三份输入：只差空格字符（列数相同，避免"内容不同"混进比较）。
    let space = "中文 测试 中文 测试";
    let tab = "中文\t测试\t中文\t测试";
    let fullwidth = "中文　测试　中文　测试";

    let half_line = single_line(&layout_text(space, &setup), space);
    let tab_line = single_line(&layout_text(tab, &setup), tab);

    // 1) 内容等式：字形序列相同
    assert_eq!(
        glyph_chars(&tab_line.glyphs),
        glyph_chars(&half_line.glyphs),
        "TAB 与 U+0020 都是空白，不产字形，字形序列必须相同"
    );
    // 2) 同宽度等价：行宽逐毫点相同（两个 0.25em 空格 = 0.5em，与 TAB 相同）
    assert_eq!(
        tab_line.width, half_line.width,
        "TAB 按'其它空白按现状'与 U+0020 同宽（E-7 的同宽度等价判据）"
    );
    // 3) 断行/落点同一：逐字形 x 位置相同
    let xs = |l: &matia_core::layout::Line| l.glyphs.iter().map(|g| g.x).collect::<Vec<_>>();
    assert_eq!(
        xs(&tab_line),
        xs(&half_line),
        "TAB 与 U+0020 的字形落点必须相同"
    );

    // 4) 对照：全角空格必须**不同**——行宽差 0.75em/个（1em vs 0.25em）
    let full_line = single_line(&layout_text(fullwidth, &setup), fullwidth);
    assert_eq!(
        full_line.width,
        half_line.width + Length::from_em_per_mille(em, 2_250),
        "三个 U+3000 与三个 U+0020 的行宽必须差 3 × 0.75em"
    );
    assert_eq!(
        glyph_chars(&full_line.glyphs),
        glyph_chars(&half_line.glyphs),
        "空格种类不得改动字形/文本层"
    );
}

/// U+00A0 不换行空格：**保留宽度（1/4 em）**，但胶后不得断行（项流里是零宽 INF 惩罚点）。
#[test]
fn test_line_nbsp_is_kept_but_never_breaks() {
    let em = Length::from_pt(10);
    let quarter = Length::from_em_per_mille(em, 250);
    let mut measure = |_c: char| -> Option<Length> { Some(em) };

    let (items, tokens) =
        tokenize_items("中文\u{00A0}测试", em, Length::from_pt(200), &mut measure);
    assert_eq!(
        tokens.iter().map(|t| t.ch).collect::<String>(),
        "中文测试",
        "U+00A0 不是字形，不得变成 token"
    );

    // NBSP 的胶是唯一一根 0.25em 宽的胶（汉字之间是 0 宽胶）。
    let glue_at = items
        .iter()
        .position(|it| matches!(it, Item::Glue { width, .. } if *width == quarter))
        .expect("U+00A0 必须产出一根 1/4 em 的胶（保留宽度）");
    // 其后必须是零宽 INF 惩罚点：`kp::legal_break` 的"胶 + Box 才可断"与惩罚值两道判据
    // 同时拒绝，所以此处断不了（不可断）。
    assert!(
        matches!(
            items.get(glue_at + 1),
            Some(Item::Penalty { width, cost, .. }) if *width == Length::ZERO && *cost >= INF_PENALTY
        ),
        "U+00A0 的胶后必须紧跟零宽 INF 惩罚点（不可断）：{:?}",
        items.get(glue_at..glue_at + 3)
    );

    // 对照：同样位置换半角空格，胶后必须直接是 Box（可以断）。
    let (items2, _) = tokenize_items("中文 测试", em, Length::from_pt(200), &mut measure);
    let glue_at2 = items2
        .iter()
        .position(|it| matches!(it, Item::Glue { width, .. } if *width == quarter))
        .expect("半角空格必须产出一根 1/4 em 的胶");
    assert!(
        matches!(items2.get(glue_at2 + 1), Some(Item::Box { .. })),
        "半角空格的胶后必须直接是 Box（此处可断）"
    );
}

// ---------------------------------------------------------------------------
// T-044：连续标点挤压接线（真实断行里 `。」` 串总宽 ≤ 1em）
// ---------------------------------------------------------------------------

/// 真实断行里的连续标点挤压：`。」` 这一串的总宽 ≤ 1 em，且内容一个不少。
///
/// 复算方式只用公开 API：同一条 `Line` 里相邻两个字形 `g0.ch == '。'`、`g1.ch == '」'`，
/// 则串宽 = `g1.x + g1.advance - g0.x`（字形落点 + 笔位推进量，都是 `GlyphBox` 的公开字段）。
/// 未接线时这一串是两个 1em 全角标点 = 2em，本断言会红。
#[test]
fn test_line_punct_compress_in_paragraph() {
    // 14em 窄版心 → 真实多行断行；句子本身含 `。」` 与 `？」` 两处连续标点。
    let setup = setup_with_measure(14);
    let em = setup.body_size;
    let text =
        "老师问他：「这句话应该怎么断行？」他回答：「先看标点，再看行宽。」说完继续读下一句。";
    let res = layout_text(text, &setup);

    // 1) 内容等式：跨行拼接的字形序列 == 源文本去掉空白（不断行吞字/重排）。
    let want: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    assert_eq!(all_glyph_chars(&res), want, "断行/挤压不得改动字形与文本层");
    // 夹具自检：这段文本必须真的排出多行，否则"真实断行"不成立。
    let line_count: usize = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .map(|b| b.lines.len())
        .sum();
    assert!(
        line_count >= 2,
        "夹具必须排出多行（14em 版心），实际 {line_count} 行"
    );

    // 2) 断言：所有出现 `。」` 的地方，串总宽 ≤ 1 em。
    let mut checked = 0usize;
    for page in &res.pages {
        for block in &page.blocks {
            for line in &block.lines {
                for pair in line.glyphs.windows(2) {
                    let (a, b) = (&pair[0], &pair[1]);
                    if a.ch != '。' || b.ch != '」' {
                        continue;
                    }
                    let run_width = (b.x + b.advance) - a.x;
                    assert!(
                        run_width <= em,
                        "真实断行里 `。」` 的总宽必须 ≤ 1em：{run_width:?} > {em:?}（行宽 {:?}）",
                        line.width
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(
        checked >= 1,
        "夹具里必须出现至少一处 `。」`（否则本测试空转）：{text:?}"
    );
}
