// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! property test：给三个"输入空间巨大、手写用例必漏"的模块上不变量。
//!
//! 为什么是这三个（优先级 = 出错后用户看得见 × 手写用例覆盖不了）：
//!   1. `page::paginate`   —— 分页装箱；例子里永远只有 12 个等高块。
//!   2. `line`（断行）      —— 行宽/禁则/覆盖；中文标点组合爆炸。
//!   3. `geom::Length`     —— 定点长度；溢出与四舍五入是长尾 bug 的温床。
//!
//! 与单元测试的分工：单元测试钉**具体值**（回归），property test 钉**不变量**（发现新错）。
//!
//! 依赖：matia-core/Cargo.toml
//! ```toml
//! [dev-dependencies]
//! proptest = "1"
//! ```

use matia_core::geom::Length;
use matia_core::layout::PageSetup;
use matia_core::line::{break_paragraph, is_head_forbidden, is_tail_forbidden};
use matia_core::page::paginate;
use proptest::prelude::*;

// ── 1. page::paginate ────────────────────────────────────────────────────────
proptest! {
    /// 不变量：块不重、不漏、顺序不变（分页只允许切分，不允许重排）。
    #[test]
    fn prop_paginate_is_a_partition(
        heights in prop::collection::vec(1u16..=200, 0..40),
        page_pt in 50u16..=800,
    ) {
        let hs: Vec<Length> = heights.iter().map(|h| Length::from_pt(*h as i32)).collect();
        let pages = paginate(&hs, Length::from_pt(page_pt as i32));
        let flat: Vec<usize> = pages.iter().flatten().copied().collect();
        let want: Vec<usize> = (0..hs.len()).collect();
        prop_assert_eq!(flat, want, "分页后块序列必须是 0..n 的一个排列");
    }

    /// 不变量：没有空页；除"单块高于整页"外，每页总高不超过页高。
    #[test]
    fn prop_paginate_never_overflows(
        heights in prop::collection::vec(1u16..=200, 0..40),
        page_pt in 50u16..=800,
    ) {
        let page = Length::from_pt(page_pt as i32);
        let hs: Vec<Length> = heights.iter().map(|h| Length::from_pt(*h as i32)).collect();
        let pages = paginate(&hs, page);
        for (i, p) in pages.iter().enumerate() {
            prop_assert!(!p.is_empty(), "第 {} 页是空页", i);
            let total: i64 = p.iter().map(|&b| hs[b].milli() as i64).sum();
            let has_oversized = p.len() == 1 && hs[p[0]].milli() as i64 > page.milli() as i64;
            if !has_oversized {
                prop_assert!(
                    total <= page.milli() as i64,
                    "第 {} 页内容 {} 超过页高 {}", i, total, page.milli()
                );
            }
        }
    }

    /// 不变量：单块高于整页时独占一页（不得把后续块塞进同一页）。
    #[test]
    fn prop_paginate_oversized_block_gets_its_own_page(
        big in 1u16..=500,
        small in 1u16..=40,
        page_pt in 50u16..=200,
    ) {
        let page = Length::from_pt(page_pt as i32);
        if Length::from_pt(big as i32) <= page { return Ok(()); }
        let hs = vec![Length::from_pt(small as i32), Length::from_pt(big as i32), Length::from_pt(small as i32)];
        let pages = paginate(&hs, page);
        let idx = pages.iter().position(|p| p.contains(&1)).expect("超大块必须出现");
        prop_assert_eq!(pages[idx].as_slice(), &[1][..], "超大块必须独占一页");
    }
}

// ── 2. line::break_paragraph ─────────────────────────────────────────────────

/// 生成"汉字 + 禁则标点 + 拉丁词 + 空格"的有毒混合串。
fn text_strategy() -> impl Strategy<Value = String> {
    let atoms = vec![
        "中", "文", "排", "版", "字", "距", "，", "。", "、", "；", "：", "？", "！",
        "（", "）", "「", "」", "《", "》", "Latin", "abc", " ", "  ", "x1", "2026",
    ];
    prop::collection::vec(prop::sample::select(atoms), 1..30)
        .prop_map(|v| v.concat())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// 不变量：断行结果**覆盖全文且不重叠**（丢字/重复是排版最严重的错）。
    #[test]
    fn prop_break_covers_whole_text(text in text_strategy(), avail_pt in 20u16..=400) {
        let avail = Length::from_pt(avail_pt as i32);
        let spans = break_paragraph(&text, avail, Length::from_pt(10));
        let n = text.chars().count();
        prop_assert!(!spans.is_empty(), "非空文本必须有断行结果：{:?}", text);
        prop_assert_eq!(spans[0].start, 0, "第一行必须从 0 开始");
        for w in spans.windows(2) {
            prop_assert_eq!(w[0].end, w[1].start, "行之间不得有缝/重叠：{:?}", text);
        }
        prop_assert_eq!(spans.last().unwrap().end, n, "最后一行必须到文末：{:?}", text);
    }

    /// 不变量：行首不是禁头字符、行尾不是禁尾字符（避头尾）。
    ///
    /// 前提 `avail ≥ 6em`：行宽只有 2 个字时，禁则与"每行至少 2 字"物理上冲突
    /// （这种情况属悬挂标点/压缩标点的范畴，见 PRD §7.2 后续里程碑）。
    #[test]
    fn prop_break_respects_kinsoku(text in text_strategy(), avail_pt in 60u16..=400) {
        let spans = break_paragraph(&text, Length::from_pt(avail_pt as i32), Length::from_pt(10));
        let chars: Vec<char> = text.chars().collect();
        for (i, s) in spans.iter().enumerate() {
            // 第 0 行的行首 = 原文首字，禁则也得照排（悬挂是另一层功能）；只要求断行产生的行首
            if i > 0 {
                if let Some(c) = chars.get(s.start) {
                    prop_assert!(!is_head_forbidden(*c), "第 {} 行行首是禁则字符 {:?}（行宽 {}pt）", i, c, avail_pt);
                }
            }
            // 段末行的行尾 = 原文末字，禁则也得照排（无断点可用）→ 豁免；单字行同理
            let is_last = i + 1 == spans.len();
            if !is_last && s.end > s.start + 1 {
                if let Some(c) = chars.get(s.end - 1) {
                    prop_assert!(!is_tail_forbidden(*c), "第 {} 行行尾是禁则字符 {:?}", i, c);
                }
            }
        }
    }

    /// 不变量：每行宽度不超过可用宽度（除应急硬切的单字符超宽情形）。
    #[test]
    fn prop_break_never_exceeds_measure(text in text_strategy(), avail_pt in 20u16..=400) {
        let avail = Length::from_pt(avail_pt as i32);
        let em = Length::from_pt(10);
        let spans = break_paragraph(&text, avail, em);
        for s in &spans {
            // 应急断行允许单字宽于整行（em > avail），此时只要求"一行一字"
            if em <= avail {
                // ADR-0012：行宽误差 ≤ 0.5%（不是现有单测里的 5%）
                prop_assert!(
                    Length::from_milli(s.width.milli()).within_ratio(avail, 5)
                        || s.width.milli() <= avail.milli(),
                    "行宽 {} 超出可用宽度 {} 的 0.5%（{:?}）",
                    s.width.milli(), avail.milli(), text
                );
            }
        }
    }

    /// 不变量：同一输入两次断行完全相同（跨端一致性的前提）。
    #[test]
    fn prop_break_is_deterministic(text in text_strategy(), avail_pt in 20u16..=400) {
        let avail = Length::from_pt(avail_pt as i32);
        let em = Length::from_pt(10);
        prop_assert_eq!(break_paragraph(&text, avail, em), break_paragraph(&text, avail, em));
    }
}

// ── 3. geom::Length（定点长度）───────────────────────────────────────────────
proptest! {
    /// 不变量：pt ↔ 毫点 往返无损；from_mm 单调；from_em_per_mille 不超过 1em（p ≤ 1000）。
    #[test]
    fn prop_length_fixed_point(pt in -1000i32..=1000, per_mille in 0i32..=1000, em_pt in 1i32..=200) {
        prop_assert_eq!(Length::from_pt(pt).milli(), pt.saturating_mul(1000));
        prop_assert_eq!(Length::from_milli(Length::from_pt(pt).milli()), Length::from_pt(pt));
        prop_assert!(Length::from_mm(pt) >= Length::from_mm(pt - 1), "from_mm 必须单调");
        let em = Length::from_pt(em_pt);
        prop_assert!(
            Length::from_em_per_mille(em, per_mille).milli() <= em.milli(),
            "0..=1000‰ 的 em 换算不得超过 1em"
        );
    }

    /// 不变量：`within_ratio` 自反；容差判定与实际比值一致。
    #[test]
    fn prop_within_ratio(a in 0i32..=100_000, b in 0i32..=100_000, tol in 0i32..=100) {
        let (la, lb) = (Length::from_milli(a), Length::from_milli(b));
        prop_assert!(la.within_ratio(la, tol), "自反性：任何长度都在自己的容差内");
        let base = b.unsigned_abs().max(1) as i64;
        let diff = (a as i64 - b as i64).unsigned_abs() as i64;
        let expect = diff * 1000 <= base * tol as i64;
        prop_assert_eq!(la.within_ratio(lb, tol), expect, "容差判定与定义不符");
    }

    /// 不变量：加减法在极端值上饱和而不 panic（排版不能因超大输入崩）。
    #[test]
    fn prop_length_saturates(a in i32::MIN..=i32::MAX, b in i32::MIN..=i32::MAX) {
        let (la, lb) = (Length::from_milli(a), Length::from_milli(b));
        // 溢出时饱和到 i32 边界，而不是回绕成负数（回绕会让行宽变成负的）
        let want_add = (a as i64 + b as i64).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        let want_sub = (a as i64 - b as i64).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        prop_assert_eq!((la + lb).milli(), want_add, "加法必须饱和");
        prop_assert_eq!((la - lb).milli(), want_sub, "减法必须饱和");
        prop_assert_eq!(la.milli(), a, "运算不能改动操作数");
        prop_assert_eq!(lb.milli(), b, "运算不能改动操作数");
    }

    /// 不变量：PageSetup::validate 与 content_width 一致（合法 setup 的版心必须 > 0）。
    #[test]
    fn prop_page_setup_validate_matches_content(width_mm in 10i32..=1000, margin_mm in 1i32..=100) {
        let mut s = PageSetup::a4_default();
        s.width = Length::from_mm(width_mm);
        s.height = Length::from_mm(width_mm * 2);
        s.margin = Length::from_mm(margin_mm);
        let ok = s.validate().is_ok();
        let has_room = s.content_width().milli() > 0 && s.content_height().milli() > 0;
        prop_assert_eq!(ok, has_room, "validate 通过 ⟺ 版心为正（{}mm/{}mm）", width_mm, margin_mm);
    }
}
