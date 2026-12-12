// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 不变量属性测试（proptest，每条 256 cases）。
//!
//! 为什么不是又一堆手写 case：`break_paragraph` / `paginate` 的契约是全称命题
//! （"任何输入下都不出现禁则违规"），枚举样例证明不了它。这里用随机输入逼反例，
//! 反例一旦出现就缩成最小样例，再决定是测试问题还是代码 bug。
//!
//! 三条契约（ADR-0012）：
//! - `page::paginate`：分区性（`0..n` 的排列）、无空页、除超页块外不溢出；
//! - `line::break_paragraph`：覆盖全文不重叠、行首/行尾禁则、非末行行宽误差 ≤ 0.5%、
//!   两次断行结果相同；
//! - `geom::Length`：`from_pt` 饱和、`within_ratio` 与定义一致、加减饱和、
//!   `PageSetup::validate()` ⟺ 版心为正。

use matia_core::geom::Length;
use matia_core::layout::PageSetup;
use matia_core::line::kp::LINE_WIDTH_TOL_PER_MILLE;
use matia_core::line::{break_paragraph, is_head_forbidden, is_tail_forbidden};
use matia_core::page;
use proptest::prelude::*;

/// 正文字号 10pt（与 A4 预设同量级）。
const EM: Length = Length::from_milli(10_000);

/// 可用行宽：4em..=40em（窄到一行 4 个字，宽到一行 40 个字）。
fn avail() -> impl Strategy<Value = Length> {
    (4i32..=40).prop_map(|k| Length::from_milli(EM.milli() * k))
}

/// 文本片段：汉字 / 拉丁词 / 空白 / 行首禁则 / 行尾禁则 / 换行 / 超长词。
fn fragment() -> impl Strategy<Value = String> {
    let han = proptest::sample::select(vec!['中', '文', '排', '版', '字', '体', '断', '行']);
    let head = proptest::sample::select(vec![
        '，', '。', '、', '；', '：', '？', '！', '）', '》', '”',
    ]);
    let tail = proptest::sample::select(vec!['（', '《', '“', '【']);
    let latin = proptest::collection::vec(
        proptest::sample::select(
            "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789()-"
                .chars()
                .collect::<Vec<char>>(),
        ),
        1..8,
    )
    .prop_map(|v| v.into_iter().collect::<String>());
    prop_oneof![
        6 => han.prop_map(|c| c.to_string()),
        4 => latin,
        3 => Just(" ".to_string()),
        1 => Just("  ".to_string()),
        3 => head.prop_map(|c| c.to_string()),
        2 => tail.prop_map(|c| c.to_string()),
        1 => Just("\n".to_string()),
        1 => Just("supercalifragilisticexpialidocious".to_string()),
        // 超长词内含禁则标点 → 逼出「超长词预切」的切点禁则分支
        1 => Just("aa(aa,aa)aa(aa,aa)aa(aa,aa)aa".to_string()),
        // 连续 20 个行尾兼行首禁则字符 → 逼出「应急硬切」分支（KP 无合法断点）
        1 => Just("（（（（（（（（（（（（（（（（（（（（".to_string()),
    ]
}

/// 段落文本（0..24 个片段拼接）。
fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(fragment(), 0..24).prop_map(|v| v.concat())
}

/// 块高序列（0..24 块，含 0 与负值：负高不该把分页搞崩）。
fn heights() -> impl Strategy<Value = Vec<Length>> {
    prop::collection::vec(-400i32..=400, 0..24)
        .prop_map(|v| v.into_iter().map(|h| Length::from_milli(h * 100)).collect())
}

/// 页高（0.1pt..=80pt）。
fn page_height() -> impl Strategy<Value = Length> {
    (1i32..=800).prop_map(|pt| Length::from_milli(pt * 100))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    // ---------- page::paginate ----------

    /// 分区性：每个块下标恰好出现一次，且保持原顺序（不能丢块、不能重排）。
    #[test]
    fn test_prop_paginate_is_a_partition(heights in heights(), page in page_height()) {
        let pages = page::paginate(&heights, page);
        let flat: Vec<usize> = pages.iter().flatten().copied().collect();
        // 期望值由输入长度直接造出来，且两侧都不是"量词对量词"
        // （量词比量词只证明数量相等，证明不了内容/顺序）
        let n = heights.len();
        prop_assert_eq!(flat, (0..n).collect::<Vec<usize>>());
    }

    /// 无空页：分页结果里不允许出现「不含任何块」的页。
    #[test]
    fn test_prop_paginate_has_no_empty_page(heights in heights(), page in page_height()) {
        let pages = page::paginate(&heights, page);
        for (i, p) in pages.iter().enumerate() {
            prop_assert!(!p.is_empty(), "第 {i} 页是空页（块高 {:?}，页高 {:?}）", heights, page);
        }
    }

    /// 除「单块高于整页」这一物理例外外，页内块高之和不得超过页高。
    #[test]
    fn test_prop_paginate_never_overflows(heights in heights(), page in page_height()) {
        for (i, p) in page::paginate(&heights, page).iter().enumerate() {
            let sum = p.iter().fold(Length::ZERO, |acc, &b| acc + heights[b]);
            let over_tall = p.len() == 1 && heights[p[0]] > page;
            prop_assert!(
                over_tall || sum <= page,
                "第 {i} 页溢出：页内 {:?} 之和 {:?} > 页高 {:?}",
                p, sum, page
            );
        }
    }

    // ---------- line::break_paragraph ----------

    /// 覆盖全文、不重叠、不产出空行。
    #[test]
    fn test_prop_line_covers_text_exactly(t in text(), avail in avail()) {
        let chars: Vec<char> = t.chars().collect();
        let spans = break_paragraph(&t, avail, EM);
        if chars.is_empty() {
            prop_assert!(spans.is_empty(), "空文本不该产出行");
            return Ok(());
        }
        prop_assert!(!spans.is_empty(), "非空文本必须至少排出一行：{t:?}");
        prop_assert_eq!(spans[0].start, 0, "首行必须从第 0 个字符开始");
        for (i, w) in spans.windows(2).enumerate() {
            prop_assert_eq!(
                w[0].end, w[1].start,
                "第 {} 行与第 {} 行不相接（重叠或留空）",
                i,
                i + 1
            );
        }
        prop_assert_eq!(
            spans.last().map(|s| s.end),
            Some(chars.len()),
            "末行必须覆盖到全文末尾（长度 {}）",
            chars.len()
        );
        for (i, s) in spans.iter().enumerate() {
            prop_assert!(s.end > s.start, "第 {i} 行是空行：{s:?}");
        }
    }

    /// 行首禁则：除首行外，任何一行都不得以禁则字符开头。
    #[test]
    fn test_prop_line_head_forbidden_never_starts_line(t in text(), avail in avail()) {
        let chars: Vec<char> = t.chars().collect();
        let spans = break_paragraph(&t, avail, EM);
        // 首行的行首是段首字符，排版无法选择，豁免
        for (i, s) in spans.iter().enumerate().skip(1) {
            let first = chars[s.start];
            prop_assert!(
                !is_head_forbidden(first),
                "第 {i} 行以行首禁则字符 {:?} 开头（行宽 {:?}）：{t:?}",
                first, avail
            );
        }
    }

    /// 行尾禁则：除末行外，任何一行都不得以禁则字符结尾。
    #[test]
    fn test_prop_line_tail_forbidden_never_ends_line(t in text(), avail in avail()) {
        let chars: Vec<char> = t.chars().collect();
        let spans = break_paragraph(&t, avail, EM);
        // 末行的行尾是段尾字符，豁免
        for (i, s) in spans.iter().enumerate() {
            if i + 1 == spans.len() {
                break;
            }
            let last = chars[s.end - 1];
            prop_assert!(
                !is_tail_forbidden(last),
                "第 {i} 行以行尾禁则字符 {:?} 结尾（行宽 {:?}）：{t:?}",
                last, avail
            );
        }
    }

    /// 行宽契约：非末行两端对齐后必须落在版心 0.5% 内（`within_ratio`，容差 5‰）。
    ///
    /// 例外只有一种：本行没有任何可伸量（超长词被硬切、或一行只有一个字），
    /// 那样物理上填不满——下一用例证明"例外就是它，不多不少"。
    #[test]
    fn test_prop_line_width_within_half_percent(t in text(), avail in avail()) {
        let spans = break_paragraph(&t, avail, EM);
        let mut checked = 0usize;
        for (i, s) in spans.iter().enumerate() {
            if i + 1 == spans.len() || s.stretch == Length::ZERO {
                continue;
            }
            prop_assert!(
                s.justified.within_ratio(avail, LINE_WIDTH_TOL_PER_MILLE),
                "第 {i} 行实现宽度 {:?} 偏离版心 {:?} 超过 0.5%（自然宽 {:?}，可伸量 {:?}）：{t:?}",
                s.justified, avail, s.width, s.stretch
            );
            checked += 1;
        }
        // 反空转：只要有一行**落在契约范围内且可伸**（非末行 + 有胶），就必须真的量到它。
        // 整段没有任何胶（如一个超长拉丁词被硬切）时物理上填不满，不要求量到——
        // 那种行由下一个用例逐条刻画，不容许它们混进来。
        let stretchable = spans
            .iter()
            .enumerate()
            .any(|(i, s)| i + 1 != spans.len() && s.stretch > Length::ZERO);
        if stretchable {
            prop_assert!(checked > 0, "有可伸行却一条都没被量到，属性失去意义：{t:?}");
        }
    }

    /// 例外刻画：凡是没落在 0.5% 内的非末行，必须**恰好**是可伸量为 0 的行。
    ///
    /// 这条是给上面那条兜底的：不许用"放宽断言"掩盖真 bug，
    /// 只允许一类有物理原因的行逃过行宽契约。
    #[test]
    fn test_prop_line_width_exception_is_exactly_unstretchable(t in text(), avail in avail()) {
        let spans = break_paragraph(&t, avail, EM);
        for (i, s) in spans.iter().enumerate() {
            if i + 1 == spans.len() {
                continue;
            }
            if !s.justified.within_ratio(avail, LINE_WIDTH_TOL_PER_MILLE) {
                prop_assert_eq!(
                    s.stretch, Length::ZERO,
                    "第 {} 行有可伸量 {:?} 却没排满（实现 {:?} / 版心 {:?}）：{:?}",
                    i, s.stretch, s.justified, avail, t
                );
            }
        }
    }

    /// 确定性：同一段文本断两次，结果必须逐字段相同（跨端一致性的前提）。
    #[test]
    fn test_prop_line_break_is_deterministic(t in text(), avail in avail()) {
        let a = break_paragraph(&t, avail, EM);
        let b = break_paragraph(&t, avail, EM);
        prop_assert_eq!(a, b);
    }

    // ---------- geom::Length ----------

    /// `from_pt` 饱和：不做 1000 倍乘法溢出（i32 极值下必须夹住，不能回绕）。
    #[test]
    fn test_prop_length_from_pt_saturates(pt in any::<i32>()) {
        prop_assert_eq!(Length::from_pt(pt).milli(), pt.saturating_mul(1000));
    }

    /// `within_ratio` 与定义一致：`|a-b| * 1000 <= max(|b|,1) * tol‰`。
    #[test]
    fn test_prop_length_within_ratio_matches_definition(
        a in any::<i32>(),
        b in any::<i32>(),
        tol in 0i32..=1000,
    ) {
        let got = Length::from_milli(a).within_ratio(Length::from_milli(b), tol);
        let want = (a as i64 - b as i64).abs() * 1000 <= (b as i64).abs().max(1) * tol as i64;
        prop_assert_eq!(got, want, "a={} b={} tol={}", a, b, tol);
    }

    /// 加减饱和：不回绕、不 panic（`i32` 极值相减是未定义级别的事故来源）。
    #[test]
    fn test_prop_length_add_sub_saturate(a in any::<i32>(), b in any::<i32>()) {
        prop_assert_eq!(
            (Length::from_milli(a) + Length::from_milli(b)).milli(),
            a.saturating_add(b)
        );
        prop_assert_eq!(
            (Length::from_milli(a) - Length::from_milli(b)).milli(),
            a.saturating_sub(b)
        );
        prop_assert_eq!(
            (Length::from_milli(a) * b).milli(),
            a.saturating_mul(b)
        );
    }

    /// `PageSetup::validate()` ⟺ 版心为正（宽高都要为正才算合法）。
    #[test]
    fn test_prop_page_setup_validate_iff_content_positive(
        w in 0i32..=10_000_000,
        h in 0i32..=10_000_000,
        m in 0i32..=10_000_000,
        body in 1i32..=200_000,
        lh in 100i32..=10_000,
    ) {
        // PageSetup 是 #[non_exhaustive]：外部 crate 不能写字面量，只能改默认值的字段
        let mut s = PageSetup::a4_default();
        s.width = Length::from_milli(w);
        s.height = Length::from_milli(h);
        s.margin = Length::from_milli(m);
        s.body_size = Length::from_milli(body);
        s.heading_size = Length::from_milli(body.saturating_mul(2));
        s.line_height_permille = lh;

        let positive = s.content_width().milli() > 0 && s.content_height().milli() > 0;
        prop_assert_eq!(
            s.validate().is_ok(),
            positive,
            "validate 与「版心为正」不等价：w={} h={} margin={}",
            w, h, m
        );
    }

    /// 行距千分比越界时，无论版心多正，`validate()` 都必须报错。
    #[test]
    fn test_prop_page_setup_rejects_bad_line_height(
        lh in prop_oneof![0i32..100, 10_001i32..=1_000_000],
        w in 1i32..=10_000_000,
        h in 1i32..=10_000_000,
    ) {
        let mut s = PageSetup::a4_default();
        s.width = Length::from_milli(w);
        s.height = Length::from_milli(h);
        s.margin = Length::ZERO; // 版心一定为正
        s.line_height_permille = lh;
        prop_assert!(s.content_width().milli() > 0 && s.content_height().milli() > 0);
        prop_assert!(s.validate().is_err(), "行距 {lh}‰ 越界必须报错");
    }
}
