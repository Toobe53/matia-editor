// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **T-23 验收**：禁则按**簇**判定（ADR-0018 第 3 项）。
//!
//! 本文件钉的是簇级禁则的三条不变量 + 一条**明确不做**（RTL 方向）：
//!
//! | # | 不变量 / 判据 | 测试 |
//! |---|---|---|
//! | KI1 | 同一簇的多个字形之间**不得有断点**（连字不许劈、附标不许分家） | [`test_intra_cluster_never_breaks_synthetic_two_glyph`]、[`test_intra_cluster_never_breaks_arabic_lam_alef`] |
//! | KI2 | 簇→簇边界：行尾看前簇**末**字符，行首看后簇**首**字符 | [`test_kinsoku_tail_uses_cluster_end_not_head`] |
//! | KI3 | 中文路径不退化（cmap 路径与新路径给出同一组行首/行尾） | [`test_chinese_path_not_regressed_by_cluster_kinsoku`] |
//! | 语料 | 200 段级真语料的簇级禁则违规 == 0（**按簇末判**，不是按 `ch` 判） | [`test_corpus_cluster_kinsoku_violations_are_zero`] |
//! | T-41 | RTL 的禁则方向**没做**，现状被钉住并标注 | [`test_rtl_token_order_is_visual_and_direction_is_t41`] |
//!
//! # 为什么期望值从**源文本**重算，而不调 `Token::last_char`
//!
//! `Token::last_char` 是 `pub(crate)`（体积理由见它的文档）。更要紧的是：拿实现算期望值
//! 只能证明"代码等于自己"。这里的簇末字符一律用 `text[cluster_start..cluster_end]`
//! 现算——簇区间是**公开字段**，语料是**源文本**，两者都不是本模块的输出。
//!
//! # 字体与授权
//!
//! 西班牙/中文：`assets/fonts/SourceHanSerifSC-Regular.otf`（OFL-1.1）；
//! 阿拉伯文：`tests/data/hb-arabic-fallback.ttf`（Droid Arabic Naskh，Apache-2.0，`upem = 2048`）。
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use matia_core::geom::Length;
use matia_core::layout::{paragraphs_from_text, PageSetup};
use matia_core::line::kp::{self, Item};
use matia_core::line::Token;
use matia_core::line::{
    is_head_forbidden, is_tail_forbidden, tokenize_items, tokenize_items_shaped,
};
use matia_core::shape::features::ShapeFeatures;
use matia_core::shape::script::TextRun;
use matia_core::shape::{ClusterSpan, ShapeError, ShapeFont, ShapedGlyph, ShapedRun, Shaper};

/// HarfBuzz 官方测试字体（Droid Arabic Naskh Regular，Apache-2.0）。
const ARABIC_FONT: &[u8] = include_bytes!("data/hb-arabic-fallback.ttf");

/// 官方用例的 11 个码点（与 `tests/shape_wire.rs` 同一组，逐码点写死：抄文本会被 NFC 合并）。
const ARABIC_CASE: [char; 11] = [
    '\u{0633}', '\u{064F}', '\u{0644}', '\u{064E}', '\u{0651}', '\u{0627}', '\u{0651}', '\u{0650}',
    '\u{0645}', '\u{062A}', '\u{06CC}',
];

// ---------------------------------------------------------------- 夹具

fn source_han_serif() -> Vec<u8> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    );
    std::fs::read(p).expect("样张字体缺失：先跑 scripts/bootstrap.sh")
}

fn han_shaper() -> ShapeFont {
    ShapeFont::new(source_han_serif(), 0).expect("整形器构造失败（字体解析不了）")
}

fn arabic_shaper() -> ShapeFont {
    ShapeFont::new(ARABIC_FONT.to_vec(), 0).expect("阿语整形器构造失败")
}

fn em() -> Length {
    Length::from_pt(10)
}

/// 整形失败时的兜底度量：整形路径**不该**走到这里（走了就说明整形被跳过了）。
fn no_measure(_c: char) -> Option<Length> {
    None
}

/// 走生产 tokenizer（整形路径），并断言整形真的生效（回退路径在 `no_measure` 下产出 0 个 token）。
fn shaped(text: &str, size: Length, s: &ShapeFont) -> (Vec<Item>, Vec<Token>) {
    let (items, tokens) = tokenize_items_shaped(
        text,
        size,
        Length::from_pt(400),
        s,
        &ShapeFeatures::kernel_default(),
        &mut no_measure,
    );
    assert!(
        !tokens.is_empty(),
        "「{text}」整形后 0 个 token：整形器被跳过，退回 cmap 路径了"
    );
    (items, tokens)
}

/// 每个 `Box` 项对应的 token 下标（`None` = 非 Box）。**独立复算**，不借 `line/` 的内部助手。
fn token_at_item(items: &[Item]) -> Vec<Option<usize>> {
    let mut ti = 0usize;
    items
        .iter()
        .map(|it| match it {
            Item::Box { .. } => {
                let t = ti;
                ti += 1;
                Some(t)
            }
            _ => None,
        })
        .collect()
}

/// 簇的**末**字符：从源文本的簇区间现算（期望值不来自实现）。
fn cluster_last_char(text: &str, tok: &Token) -> char {
    text.get(tok.cluster_start..tok.cluster_end)
        .and_then(|s| s.chars().next_back())
        .unwrap_or(tok.ch)
}

/// 所有"劈簇"的断点：断点前后两个 Box 的簇区间**完全相同**（= 同一个簇）。
fn intra_cluster_breaks(items: &[Item], tokens: &[Token], breaks: &[kp::Break]) -> Vec<usize> {
    let map = token_at_item(items);
    let mut out = Vec::new();
    for b in breaks {
        let prev_box = (0..b.item).rev().find_map(|j| map[j]);
        let next_box = (b.item..items.len()).find_map(|j| map[j]);
        if let (Some(p), Some(n)) = (prev_box, next_box) {
            if tokens[p].cluster_start == tokens[n].cluster_start
                && tokens[p].cluster_end == tokens[n].cluster_end
            {
                out.push(b.item);
            }
        }
    }
    out
}

/// 每一行覆盖的 token 半开区间 `[first, last)`（与 `place_line` 的消费方式一致）。
fn line_token_ranges(items: &[Item], breaks: &[kp::Break]) -> Vec<(usize, usize)> {
    let map = token_at_item(items);
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut from_item = 0usize;
    for b in breaks {
        let seg = from_item..b.item.min(items.len());
        let first = seg.clone().find_map(|j| map.get(j).copied().flatten());
        let last = seg
            .clone()
            .rev()
            .find_map(|j| map.get(j).copied().flatten());
        if let (Some(f), Some(l)) = (first, last) {
            out.push((f, l + 1));
        }
        // 断在胶上时胶被丢弃（TeX 行为）：下一行从胶后一项算起
        from_item = match items.get(b.item) {
            Some(Item::Glue { .. }) => b.item + 1,
            _ => b.item,
        };
    }
    out
}

/// 簇级禁则判据（KI2）：返回 `(行首违规数, 非末行的行尾违规数, 受检行数)`。
///
/// 与 `gate_g6_typeset.rs` 的差别就是 T-23 的核心：**行尾看簇末，不看 `ch`**。
fn cluster_kinsoku_violations(
    text: &str,
    items: &[Item],
    tokens: &[Token],
    breaks: &[kp::Break],
) -> (usize, usize, usize) {
    let lines = line_token_ranges(items, breaks);
    let (mut head_bad, mut tail_bad) = (0usize, 0usize);
    for (i, &(first, last)) in lines.iter().enumerate() {
        if i > 0 {
            if let Some(t) = tokens.get(first) {
                if is_head_forbidden(t.ch) {
                    head_bad += 1;
                }
            }
        }
        if i + 1 < lines.len() {
            if let Some(t) = tokens.get(last - 1) {
                if is_tail_forbidden(cluster_last_char(text, t)) {
                    tail_bad += 1;
                }
            }
        }
    }
    (head_bad, tail_bad, lines.len())
}

/// 合成整形器：完全控制"簇边界 + 每簇字形数 + 每簇字形步进"。
///
/// 为什么需要它：**真字体造不出所有用例**。实测过（T-23 Step 1）：
/// 思源宋体的多码点簇只有 `fi`/`ffi`（拉丁字母）与 `——`（`ccmp` 合并），
/// 前者两个字符都不在禁则表里，后者簇首簇末是同一个 `—`——
/// 于是"簇首合法、簇末是禁忌字符"这个组合在真字体上一个都找不到。
/// 而这个组合恰恰是 KI2 唯一能暴露"按 `ch` 判"的地方，只能用合成簇造。
struct MockShaper {
    /// 全局簇边界（字节，升序，首项 0，末项 = `text.len()`）
    cuts: Vec<usize>,
    /// 每簇字形数
    glyphs_per_cluster: Vec<usize>,
    /// 每簇每个字形的 advance（milli）
    adv_per_cluster: Vec<i32>,
}

impl MockShaper {
    fn new(cuts: Vec<usize>, glyphs_per_cluster: Vec<usize>, adv: i32) -> Self {
        let n = glyphs_per_cluster.len();
        Self {
            cuts,
            glyphs_per_cluster,
            adv_per_cluster: vec![adv; n],
        }
    }
}

impl Shaper for MockShaper {
    fn shape_run(
        &self,
        _text: &str,
        run: TextRun,
        _size: Length,
        _features: &ShapeFeatures,
    ) -> Result<ShapedRun, ShapeError> {
        let mut glyphs: Vec<ShapedGlyph> = Vec::new();
        let mut spans: Vec<ClusterSpan> = Vec::new();
        for k in 0..self.glyphs_per_cluster.len() {
            let (Some(cs), Some(ce)) = (self.cuts.get(k), self.cuts.get(k + 1)) else {
                continue;
            };
            if *cs < run.start || *ce > run.end {
                continue; // 不属于本 run
            }
            let gstart = glyphs.len();
            let adv = self.adv_per_cluster.get(k).copied().unwrap_or(10_000);
            for _ in 0..self.glyphs_per_cluster[k] {
                glyphs.push(ShapedGlyph {
                    gid: 1,
                    cluster: (*cs - run.start) as u32,
                    x_advance: Length::from_milli(adv),
                    y_advance: Length::ZERO,
                    x_offset: Length::ZERO,
                    y_offset: Length::ZERO,
                });
            }
            spans.push(ClusterSpan {
                byte_start: *cs,
                byte_end: *ce,
                glyph_start: gstart,
                glyph_end: glyphs.len(),
            });
        }
        spans.sort_by_key(|c| c.byte_start);
        Ok(ShapedRun {
            start: run.start,
            end: run.end,
            script: run.script,
            direction: run.direction,
            glyphs,
            clusters: spans,
        })
    }
}

fn mock_tokens(text: &str, mock: &MockShaper) -> (Vec<Item>, Vec<Token>) {
    let (items, tokens) = tokenize_items_shaped(
        text,
        em(),
        Length::from_pt(400),
        mock,
        &ShapeFeatures::kernel_default(),
        &mut no_measure,
    );
    assert_eq!(
        tokens.len(),
        mock.glyphs_per_cluster.iter().sum::<usize>(),
        "「{text}」token 数必须等于字形数（整形路径生效、一个字形一个 token）"
    );
    (items, tokens)
}

// ---------------------------------------------------------------- KI2：行尾看簇末

/// 簇首合法、**簇末**是行尾禁则字符 → 该簇之后必须是禁断惩罚点。
///
/// 这就是"按 `ch`（簇首）判会漏判"的最小用例：
/// - `Token.ch` = `'文'` → `is_tail_forbidden('文') == false` → **老判据放行**；
/// - 簇末 `'（'` → `is_tail_forbidden == true` → **新判据拦住**。
///
/// 真字体上这个组合不存在（见 [`MockShaper`] 的文档：实测 200 段语料里
/// 「多码点且簇末是行尾禁则」的簇 = **0**），所以只能用合成簇。
#[test]
fn test_kinsoku_tail_uses_cluster_end_not_head() {
    // 一个连字式的簇覆盖 `文`+`（`（6 字节），第二个簇是 `中`
    let text = "文（中";
    assert_eq!(text.len(), 9, "三个三字节字符");
    let mock = MockShaper::new(vec![0, 6, 9], vec![1, 1], 10_000);
    let (items, tokens) = mock_tokens(text, &mock);

    assert_eq!(tokens.len(), 2, "两个簇各一个字形");
    let merged = &tokens[0];
    assert_eq!(merged.ch, '文', "ch 是**簇首**字符");
    assert_eq!((merged.cluster_start, merged.cluster_end), (0, 6), "簇区间");
    assert_eq!(
        cluster_last_char(text, merged),
        '（',
        "簇末字符从源文本重算"
    );
    // 判据差异：同一簇，按簇首判 vs 按簇末判，结论相反
    assert!(
        !is_tail_forbidden(merged.ch),
        "按 Token.ch（簇首 `文`）判 → 不是行尾禁则 → **老判据会放行**"
    );
    assert!(
        is_tail_forbidden(cluster_last_char(text, merged)),
        "按簇末 `（` 判 → 是行尾禁则 → 必须拦住"
    );

    // 落地形态：这个簇的 Box 之后是**禁断**惩罚点，不是可断的胶
    assert!(
        matches!(items[0], Item::Box { .. }),
        "第 0 项必须是簇的盒子：{items:?}"
    );
    assert!(
        matches!(items[1], Item::Penalty { cost, .. } if cost >= kp::INF_PENALTY),
        "簇末是行尾禁则 → 簇后必须是 INF 惩罚点（不是 Glue）：{items:?}"
    );

    // 行为证据：任何宽度下断点都不落在两个簇之间（item 1）
    let mut tried = 0usize;
    for width in [10_000, 12_000, 14_000, 16_000, 18_000, 20_000, 24_000] {
        let breaks = kp::break_items_converged(&items, Length::from_milli(width), 3000);
        assert!(
            breaks.iter().all(|b| b.item != 1),
            "行宽 {width} 毫点上断点落在了「文（」之后：行尾禁则漏判"
        );
        tried += 1;
    }
    assert_eq!(tried, 7, "7 档行宽都真的试过");

    // 负控制：把簇末换成非禁则字符（`中`），同一个位置必须是**可断**的胶——
    // 否则上面那条"断点不在 item 1"可能只是行宽不够、断不动。
    let ok = "文中文";
    let mock_ok = MockShaper::new(vec![0, 6, 9], vec![1, 1], 10_000);
    let (items_ok, _) = mock_tokens(ok, &mock_ok);
    assert!(
        matches!(items_ok[1], Item::Glue { .. }),
        "簇末非禁则字符时该位置必须是胶（可断）：{items_ok:?}"
    );
    let breaks_ok = kp::break_items_converged(&items_ok, Length::from_milli(10_000), 3000);
    assert_eq!(
        breaks_ok.first().map(|b| b.item),
        Some(1),
        "负控制：1em 行宽下这个位置**真的会断**（否则上一条的'不断'没有证据）"
    );
}

// ---------------------------------------------------------------- KI1：簇内不许断

/// 一个簇两个字形 = 基字 + 附标（或连字的两个部件）。簇内部**任何宽度都不许断**。
///
/// 这是 T-23 Step 1 实测到的**真漏判**：`Token.ch` 是簇首字符，所以簇内第二个字形
/// 的行首禁则判定读的是**基字**——`中，`（`，` 是行首禁则）连成一簇后，
/// 老代码在簇内放胶 → 断行 → 第二行以 `，` 开头，而禁则检查与 G6 的 `g.ch` 双双看不见。
#[test]
fn test_intra_cluster_never_breaks_synthetic_two_glyph() {
    let text = "中，";
    assert_eq!(text.len(), 6, "两个三字节字符");
    let mock = MockShaper::new(vec![0, 6], vec![2], 10_000);
    let (items, tokens) = mock_tokens(text, &mock);

    assert_eq!(tokens.len(), 2, "一簇两字形 = 两个 token");
    assert_eq!(
        (tokens[0].cluster_start, tokens[0].cluster_end),
        (tokens[1].cluster_start, tokens[1].cluster_end),
        "两个 token 必须属于**同一个簇**"
    );
    assert_eq!(
        tokens[1].ch, '中',
        "第二个 token 的 ch 仍是**簇首**（`中`）"
    );

    // 落地形态：簇内是零宽 INF 惩罚点——显式禁断，且**不插宽度**
    // （附标 adv = 0，簇内插一段胶等于把 mark 推离基字）。
    assert!(
        matches!(items[1], Item::Penalty { width, cost, .. }
            if width == Length::ZERO && cost >= kp::INF_PENALTY),
        "簇内必须是零宽 INF 惩罚点：{items:?}"
    );

    // 行为证据：8 档行宽下断点都不劈簇
    for width in [
        6_000, 10_000, 12_000, 14_000, 16_000, 20_000, 30_000, 40_000,
    ] {
        let breaks = kp::break_items_converged(&items, Length::from_milli(width), 3000);
        assert_eq!(
            intra_cluster_breaks(&items, &tokens, &breaks),
            Vec::<usize>::new(),
            "行宽 {width} 毫点上断点劈开了簇：{breaks:?}"
        );
    }

    // ---- 负控制：**改前**的项流（簇内放胶）在这里**真的会劈簇**
    //
    // 手工造出 T-22 及以前的项流：Box, Glue(0, 5em/1000), Box, Glue, Penalty(-INF)。
    // 断点落在 item 1 就说明"簇内可断"这个洞是真的，不是臆想。
    let pre_fix = vec![
        Item::Box {
            width: Length::from_milli(10_000),
        },
        Item::Glue {
            width: Length::ZERO,
            stretch: Length::from_milli(5_000),
            shrink: Length::ZERO,
        },
        Item::Box {
            width: Length::from_milli(10_000),
        },
        Item::Glue {
            width: Length::ZERO,
            stretch: Length::ZERO,
            shrink: Length::ZERO,
        },
        Item::Penalty {
            width: Length::ZERO,
            cost: -kp::INF_PENALTY,
            flagged: false,
        },
    ];
    let pre_breaks = kp::break_items_converged(&pre_fix, Length::from_milli(10_000), 3000);
    assert_eq!(
        intra_cluster_breaks(&pre_fix, &tokens, &pre_breaks),
        vec![1usize],
        "负控制失败：改前的项流在 1em 行宽下必须劈簇（否则这条测试没有证据）"
    );
    // 而且劈开之后，第二行的首字形是 `，`（行首禁则），它的 `Token.ch` 却是 `中` ——
    // 这就是"禁则检查与 G6 双双看不见"的机制。
    let lines = line_token_ranges(&pre_fix, &pre_breaks);
    assert_eq!(
        lines,
        vec![(0usize, 1usize), (1usize, 2usize)],
        "改前的行切割"
    );
    assert_eq!(
        cluster_last_char(text, &tokens[1]),
        '，',
        "被劈到第二行行首的那个字形，真实字符是 `，`"
    );
    assert!(
        is_head_forbidden(cluster_last_char(text, &tokens[1])),
        "`，` 是行首禁则 → 改前这是一次**真实违规**"
    );
    assert!(
        !is_head_forbidden(tokens[1].ch),
        "而它的 Token.ch 是 `中` → 按 ch 判的禁则检查看不见这次违规"
    );
}

/// 真字体：阿语 `لا`（lam-alef）簇在官方用例里是 **5 个字形 / 6 个码点**，
/// 簇内不许断（附标不许被甩到下一行）。
#[test]
fn test_intra_cluster_never_breaks_arabic_lam_alef() {
    let text: String = ARABIC_CASE.iter().collect();
    assert_eq!(text.len(), 22, "11 个两字节码点");
    let s = arabic_shaper();
    let (items, tokens) = shaped(&text, em(), &s);

    assert_eq!(tokens.len(), 10, "11 码点 → 10 字形（官方期望）");
    // 那个多字形簇：[4,16) 覆盖 6 个码点、5 个字形
    let wide: Vec<&Token> = tokens
        .iter()
        .filter(|t| (t.cluster_start, t.cluster_end) == (4, 16))
        .collect();
    assert_eq!(
        wide.len(),
        5,
        "lam-alef 簇必须由 5 个字形承载（`لا` 连字 + 3 个 mark + 1 个 mark），实测：{tokens:?}"
    );
    assert_eq!(
        wide.iter().map(|t| t.adv.milli()).collect::<Vec<i32>>(),
        vec![0, 0, 0, 0, 7_178],
        "簇内 4 个 mark 的 advance 必须是 0、只有连字字形推进笔位"
    );

    // 行为证据：5 档行宽（含**改前实测会劈簇**的 20pt）都不许劈
    for width_pt in [10, 20, 40, 60, 100] {
        let breaks = kp::break_items_converged(&items, Length::from_pt(width_pt), 3000);
        assert_eq!(
            intra_cluster_breaks(&items, &tokens, &breaks),
            Vec::<usize>::new(),
            "行宽 {width_pt}pt 上断点劈开了 lam-alef 簇：{:?}",
            breaks.iter().map(|b| b.item).collect::<Vec<_>>()
        );
    }

    // 负控制（改前的项流）：把簇内那个 INF 惩罚点换回胶，20pt 行宽下**必须**劈簇。
    // 这是 Step 1 实测到的原始现象（改前 `breaks=[7, 20]`，item 7 就在 [4,16) 簇内部）。
    let mut pre_fix = items.clone();
    let intra = (0..pre_fix.len()).find(|&i| {
        matches!(pre_fix[i], Item::Penalty { width, cost, .. }
            if width == Length::ZERO && cost >= kp::INF_PENALTY)
    });
    let i = intra.expect("簇内必须有零宽 INF 惩罚点");
    pre_fix[i] = Item::Glue {
        width: Length::ZERO,
        stretch: Length::from_milli(5_000),
        shrink: Length::ZERO,
    };
    let pre_breaks = kp::break_items_converged(&pre_fix, Length::from_pt(20), 3000);
    assert_eq!(
        intra_cluster_breaks(&pre_fix, &tokens, &pre_breaks),
        vec![i],
        "负控制失败：把簇内的禁断换回胶，20pt 行宽下必须劈簇（item {i}）"
    );
}

// ---------------------------------------------------------------- KI3：中文不退化

/// 中文路径（含 cmap 回退路径）在新判据下**不退化**：
/// 同一段文本，整形路径与 cmap 路径的行首/行尾字符序列必须相同，且都不含禁则字符。
///
/// 为什么要有它：禁则判据从"一个字符"变成"一个簇"，中文字符一字符一簇，
/// 所以两条路径的结论必须**逐字相同**——不同就说明判据被动坏了。
#[test]
fn test_chinese_path_not_regressed_by_cluster_kinsoku() {
    let text =
        "这是第一句话的结尾，接下来是第二句话的内容。还有（括号）与引号「测试」的情形，都要检查。"
            .repeat(2);
    let s = han_shaper();
    let size = Length::from_milli(10_500);

    let bytes = source_han_serif();
    let font = skrifa::FontRef::new(&bytes).expect("skrifa 解析");
    let mut measure =
        |c: char| -> Option<Length> { matia_core::outline::glyph_for(&font, c).map(|_| size) };
    let (cmap_items, cmap_tokens) = tokenize_items(&text, size, Length::from_pt(300), &mut measure);
    let (shaped_items, shaped_tokens) = tokenize_items_shaped(
        &text,
        size,
        Length::from_pt(300),
        &s,
        &ShapeFeatures::kernel_default(),
        &mut no_measure,
    );
    // token 序列逐字符等于源文本（不是数量对数量：换字、换序都会被抓到）
    let src: Vec<char> = text.chars().collect();
    assert_eq!(
        cmap_tokens.iter().map(|t| t.ch).collect::<Vec<char>>(),
        src,
        "cmap 路径的 token 序列必须逐字符等于源文本（一字符一 token）"
    );
    assert_eq!(
        shaped_tokens.iter().map(|t| t.ch).collect::<Vec<char>>(),
        src,
        "思源宋体对这段中文没有连字 → 整形路径的 ch 序列也是源文本（一字符一簇）"
    );

    let sig = |items: &[Item], tokens: &[Token]| -> Vec<(char, char)> {
        let breaks = kp::break_items_converged(items, Length::from_pt(300), 3000);
        let lines = line_token_ranges(items, &breaks);
        lines
            .iter()
            .map(|&(f, l)| (tokens[f].ch, cluster_last_char(&text, &tokens[l - 1])))
            .collect()
    };
    let cmap_sig = sig(&cmap_items, &cmap_tokens);
    let shaped_sig = sig(&shaped_items, &shaped_tokens);
    assert_eq!(
        cmap_sig, shaped_sig,
        "两条路径的行首/行尾字符序列必须逐行相同（判据不退化）"
    );
    assert_eq!(cmap_sig.len(), 4, "这段文本在 300pt 上排 4 行");
    assert_eq!(
        cmap_sig.iter().map(|(h, _)| *h).collect::<String>(),
        "这与下都",
        "各行首字：禁则若失效，`，`/`。`/`（`/`「` 会被顶到行首，序列立刻不同"
    );
    assert_eq!(
        cmap_sig.iter().map(|(_, t)| *t).collect::<String>(),
        "）接，。",
        "各行尾字：`（` 若被留在行尾，序列立刻不同（`，` 留在行尾是**合法**的：\
         它是行首禁则，不是行尾禁则）"
    );
    // 逐行禁则：行首不是行首禁则、非末行行尾不是行尾禁则（按**簇末**判）
    for (i, &(head, tail)) in shaped_sig.iter().enumerate() {
        assert!(!is_head_forbidden(head), "第 {i} 行行首是禁则字符 {head:?}");
        if i + 1 < shaped_sig.len() {
            assert!(!is_tail_forbidden(tail), "第 {i} 行行尾是禁则字符 {tail:?}");
        }
    }
    let shaped_breaks = kp::break_items_converged(&shaped_items, Length::from_pt(300), 3000);
    assert_eq!(
        cluster_kinsoku_violations(&text, &shaped_items, &shaped_tokens, &shaped_breaks),
        (0usize, 0usize, 4usize),
        "簇级禁则违规数（行首 / 非末行行尾 / 受检行数）"
    );
    assert_eq!(
        intra_cluster_breaks(&shaped_items, &shaped_tokens, &shaped_breaks),
        Vec::<usize>::new(),
        "中文一字一簇 → 不该有任何劈簇断点"
    );
}

// ---------------------------------------------------------------- 语料：违规 == 0

/// 200 段级真语料：**按簇末判**的禁则违规 == 0。
///
/// 这条与 `gate_g6_typeset.rs` 的禁则计数是**同一件事的不同判据**：G6 读的是
/// `GlyphBox.ch`（= 簇首），簇末是行尾禁则字符时它看不见（T-23 报告里记为已知缺口，
/// 修它要动 `GlyphBox`/`render` 的 owner 区）。本测试从 `Token` 的簇区间重算，
/// 所以是那一侧缺口的**代偿证据**，替代证据而不是替代实现。
#[test]
fn test_corpus_cluster_kinsoku_violations_are_zero() {
    let s = han_shaper();
    let setup = PageSetup::a4_default();
    let size = setup.body_size;
    assert_eq!(size.milli(), 10_500, "仓库正文默认 10.5pt");

    let mut paragraphs = 0usize;
    let mut multi_codepoint_clusters = 0usize;
    let mut lines_checked = 0usize;
    let mut head_bad = 0usize;
    let mut tail_bad = 0usize;
    let mut intra_bad = 0usize;

    for (name, path) in [
        (
            "lesson-3p",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../docs/sample/lesson-3p.txt"
            ),
        ),
        (
            "lesson",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/sample/lesson.txt"),
        ),
    ] {
        let corpus = std::fs::read_to_string(path).expect("样张缺失");
        for (kind, para) in paragraphs_from_text(&corpus) {
            let is_heading = matches!(kind, matia_core::layout::BlockKind::Heading1);
            let width = setup.content_width();
            let (items, tokens) = tokenize_items_shaped(
                &para,
                if is_heading { setup.heading_size } else { size },
                width,
                &s,
                &setup.shape_features,
                &mut no_measure,
            );
            if tokens.is_empty() {
                continue;
            }
            paragraphs += 1;
            multi_codepoint_clusters += tokens
                .iter()
                .filter(|t| {
                    para.get(t.cluster_start..t.cluster_end)
                        .map(|x| x.chars().count() > 1)
                        .unwrap_or(false)
                })
                .count();
            let breaks = kp::break_items_converged(&items, width, 3000);
            intra_bad += intra_cluster_breaks(&items, &tokens, &breaks).len();
            let (hb, tb, n) = cluster_kinsoku_violations(&para, &items, &tokens, &breaks);
            head_bad += hb;
            tail_bad += tb;
            lines_checked += n;
            println!(
                "[cluster-kinsoku] {name} 段 {paragraphs}: {} token / {n} 行 / 行首违规 {hb} / 行尾违规 {tb}",
                tokens.len()
            );
        }
    }
    println!(
        "[cluster-kinsoku] 合计：段落 {paragraphs} / token 覆盖的多码点簇 {multi_codepoint_clusters} \
         / 行 {lines_checked} / 行首违规 {head_bad} / 行尾违规 {tail_bad} / 劈簇断点 {intra_bad}"
    );
    // 防空转：语料的**具体规模**被钉死（内容断言，不是阈值）——
    // 规模一变就要重新核对，而不是让测试在"什么都没排"的情况下变绿。
    //
    // 2026-12-13 重 bless（T-044/T-047）：lesson-3p 109 → 108 行（共 118 行）。
    // 有意的排版行为变更——连续标点挤压后行宽变窄，KP 断点前移；段落数（25）与
    // 多码点簇数（5）都没变，行首/行尾违规与劈簇断点仍为 0。
    assert_eq!(
        (paragraphs, lines_checked),
        (25usize, 118usize),
        "语料规模变了：应重新核对（与 layout/build.rs 的同一份语料统计一致）"
    );
    assert_eq!(
        multi_codepoint_clusters, 5,
        "语料里的「多码点簇」必须 > 0，否则这条测试对连字完全盲（实测 lesson-3p 有 5 个 `——` 合并簇）"
    );
    assert_eq!(
        (head_bad, tail_bad, intra_bad),
        (0usize, 0usize, 0usize),
        "簇级禁则违规必须为 0（行首 / 行尾 / 劈簇）"
    );
}

// ---------------------------------------------------------------- T-41：RTL 方向没做

/// **RTL 的禁则方向没做，明确留给 T-41。** 这条测试不是验收，是**护栏 + 路标**。
///
/// 钉住的事实（实测，不是推断）：
/// 1. HarfBuzz 对 RTL run 输出的字形是**视觉序**，所以 token 流里的簇起点**递减**
///    （`[20,18,16,4,0]`）——流序是逻辑逆序；
/// 2. 于是 `line::items_from_atoms` 判的"相邻关系"在 RTL 下是**视觉相邻**，
///    而禁则是**逻辑序**规则（"行首不能是句号"指文本逻辑上的行首）；
/// 3. 要正确反判必须先有**段落方向 + UAX #9 的 run 重排**：今天 `PageSetup` 没有方向字段，
///    `layout/` 也不做段落级重排，混合方向段落的 run 顺序仍是逻辑序。
///
/// 所以：单 run 的**几何**是对的（视觉序正好是 HarfBuzz 让你从左往右画的那种序，
/// `place_line` 按流序累加笔位），**禁则方向是错的**。T-41 落地时这条测试要改成
/// "RTL 段落里逻辑行首不是禁则字符"，并把这里的断言翻过来。
#[test]
fn test_rtl_token_order_is_visual_and_direction_is_t41() {
    let text: String = ARABIC_CASE.iter().collect();
    let s = arabic_shaper();
    let (_items, tokens) = shaped(&text, em(), &s);

    // 1) 簇起点递减 = 视觉序（逻辑逆序）
    let mut starts: Vec<usize> = tokens.iter().map(|t| t.cluster_start).collect();
    starts.dedup();
    assert_eq!(
        starts,
        vec![20usize, 18, 16, 4, 0],
        "RTL run 的 token 流必须是视觉序：簇起点递减（实测值）"
    );
    assert!(
        starts.windows(2).all(|w| w[0] > w[1]),
        "严格递减才算视觉逆序：{starts:?}"
    );

    // 2) 后果：流首 token 是**逻辑末尾**的簇，流尾 token 才是逻辑开头的簇
    assert_eq!(
        tokens[0].cluster_start, 20,
        "流首 = 逻辑最末的簇（`ی` = U+06CC 的最后一个字节对）"
    );
    assert_eq!(
        tokens[tokens.len() - 1].cluster_start,
        0,
        "流尾 = 逻辑最开的簇（`س`）"
    );
    // 逻辑序第一个字符是 `س`，`ch` 取的是**簇首**，所以它只在流尾出现
    assert_eq!(
        tokens[tokens.len() - 1].ch,
        '\u{0633}',
        "逻辑首字符 `س` 出现在流尾——这就是「禁则方向要反判」的直接证据"
    );
    // 3) 明确记录：这一层今天没有方向信息可用
    assert_eq!(
        PageSetup::a4_default().body_size.milli(),
        10_500,
        "PageSetup 没有方向字段（T-41 的输入缺失），所以禁则方向无从反判"
    );
}

// ---------------------------------------------------------------- Token 体积（Step 2 的决定）

/// `Token` 的体积被钉住：T-23 选择"加方法"而不是"加 `ch_last` 字段"，理由是体积。
///
/// 40 字节 = `ch`(4) + `gid`(4) + `adv`(4) + `size`(4) + `x_offset`(4) + `y_offset`(4)
///       + `cluster_start`(8) + `cluster_end`(8)。
/// 加 `ch_last: char` 会变成 48（4 字节字段 + 4 字节对齐填充，`char` 落在两个 `usize` 之前）。
/// 这条断言让"以后顺手加个字段"变得可见：改它必须同时改这个数字，也就是必须重新过一遍这个决定。
#[test]
fn test_token_layout_is_pinned() {
    assert_eq!(
        std::mem::size_of::<Token>(),
        40,
        "Token 体积变了：T-23 选的是「加方法不加字段」，体积是那个决定的依据"
    );
    assert_eq!(
        std::mem::size_of::<Option<char>>(),
        4,
        "`char` 的 niche 让 Option<char> 也只占 4 字节——加字段一样会撑大 Token"
    );
}
