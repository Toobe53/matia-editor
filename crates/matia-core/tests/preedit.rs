// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-E6 验收：预编辑串（IME composing text）的断行（D-07 判据 4）。
//!
//! 规格：`docs/dev/editing-layer-spec.md` §4.5 / §6.1 的 T-E6 任务卡。
//!
//! # 判据结构（内容等式，不是阈值）
//!
//! | # | 判据 | 测试 |
//! |---|---|---|
//! | 4a | 200 汉字 + A4 版心 → 断成 5 行（每行 40 字，末行自由宽） | [`test_preedit_lines_wrap_at_content_width`] |
//! | 4c | 字符区间按顺序**无缝覆盖**源串（拼回 == 源串）、换行点是合法字符下标 | 同上 |
//! | 4b | 每行宽 ≤ 版心宽；首行可用宽变小 → 首行更短、行数不减（单调性） | [`test_preedit_lines_first_available_monotonic`] |
//! | 4e | 禁则：预编辑串里的 `，`/`。` 不许出现在行首 | [`test_preedit_lines_kinsoku_not_at_line_start`] |
//!
//! **不依赖字体**：`line::break_paragraph` 的断行只用字号（em）与字符类别，
//! 不读字形（这也是规格 §4.5 选"断行归引擎"的理由之一：合成期没有排版结果）。

use matia_core::edit::preedit::{preedit_layout, Preedit, PreeditMetrics};
use matia_core::geom::Length;
use matia_core::layout::PageSetup;

/// 200 个汉字（预编辑串的"显示不下"场景：A4 版心一行 40 字，共 5 行）。
fn two_hundred_han() -> String {
    "汉".repeat(200)
}

/// `(content_width, em)`：A4 默认版式。
fn a4() -> (Length, Length) {
    let setup = PageSetup::a4_default();
    (setup.content_width(), setup.body_size)
}

/// 逐字符的字节边界集合（判断"换行点是不是合法字符边界"用）。
fn char_boundaries(text: &str) -> Vec<usize> {
    text.char_indices().map(|(byte, _)| byte).collect()
}

/// 字符下标 → 字节下标（`char_idx == char_count` 时 = `text.len()`）。
fn byte_at(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}

/// 断言一个预编辑断行结果满足内容等式 4c：字符区间连续覆盖、换行点是合法字符边界。
fn assert_covers_source(pre: &Preedit) {
    let total = pre.text.chars().count();
    let boundaries = char_boundaries(&pre.text);
    assert!(!pre.lines.is_empty(), "非空串必须至少断出一行");
    let mut next = 0usize;
    for line in &pre.lines {
        assert_eq!(
            line.chars.start, next,
            "行区间必须连续覆盖源串：期望 start={next}，实得 {:?}",
            line.chars
        );
        assert!(
            line.chars.end > line.chars.start,
            "空行不是合法断行结果：{:?}",
            line.chars
        );
        assert!(
            line.chars.end <= total,
            "行末 {} 超过字符总数 {total}",
            line.chars.end
        );
        // 换行点必须是合法字符边界：字符下标直接查 byte 边界表。
        let start_byte = byte_at(&pre.text, line.chars.start);
        let end_byte = byte_at(&pre.text, line.chars.end);
        assert!(
            boundaries.contains(&start_byte),
            "行首不是字符边界：char {} → byte {start_byte}",
            line.chars.start
        );
        assert!(
            line.chars.end == total || boundaries.contains(&end_byte),
            "行末不是字符边界：char {} → byte {end_byte}",
            line.chars.end
        );
        next = line.chars.end;
    }
    assert_eq!(next, total, "断行必须覆盖到源串末尾（拼回 == 源串）");
}

#[test]
fn test_preedit_lines_wrap_at_content_width() {
    // D-07 判据 4：预编辑串显示不下时正确换行（内容等式，不是"行数 > 2"的阈值）。
    let (content_width, em) = a4();
    let text = two_hundred_han();
    let total = text.chars().count();
    assert_eq!(total, 200, "夹具变了");

    // 基准：首行也用整版心宽。
    let baseline = preedit_layout(
        &text,
        content_width,
        PreeditMetrics::from_line_start(em, content_width),
    );
    assert_covers_source(&baseline);
    // 200 个汉字在 A4 默认版心下排成 5 行、每行 40 字（末行 40 字是自由宽）。
    let line_chars: Vec<usize> = baseline
        .lines
        .iter()
        .map(|line| line.chars.end - line.chars.start)
        .collect();
    assert_eq!(
        line_chars,
        vec![40, 40, 40, 40, 40],
        "200 汉字在 A4 版心下的断行字符数必须逐行相等"
    );
    assert_eq!(baseline.lines.len(), 5, "行数必须是 5（拼回源串的强判据）");
    assert_eq!(
        baseline.text, text,
        "preedit_layout 不得改写源串（IME 原文原样保留）"
    );
    // 每行都是原文里的一段连续字符（字符等式）：把行区间切回源串再拼。
    let mut rebuilt = String::new();
    for line in &baseline.lines {
        let from = byte_at(&text, line.chars.start);
        let to = byte_at(&text, line.chars.end);
        rebuilt.push_str(text.get(from..to).unwrap_or(""));
    }
    assert_eq!(rebuilt, text, "各行字符区间拼回来必须等于源串");

    // 空串是合法状态（IME 清空预编辑）：不伪造空行。
    assert!(
        preedit_layout(
            "",
            content_width,
            PreeditMetrics::from_line_start(em, content_width)
        )
        .lines
        .is_empty(),
        "空预编辑串必须产生 0 行"
    );
}

#[test]
fn test_preedit_lines_first_available_monotonic() {
    // 规格 §4.5 的另外两条：每行宽 ≤ 可用宽；首行可用宽变小 → 首行更短、行数不减。
    let (content_width, em) = a4();
    let text = two_hundred_han();
    let baseline = preedit_layout(
        &text,
        content_width,
        PreeditMetrics::from_line_start(em, content_width),
    );
    assert_covers_source(&baseline);
    assert!(
        baseline.lines.len() >= 2,
        "200 个汉字在 A4 版心内必须换行，实得 {} 行",
        baseline.lines.len()
    );
    // 每行宽 ≤ 该行可用宽（整版心宽）。
    for line in &baseline.lines {
        assert!(
            line.width.milli() <= content_width.milli(),
            "行宽 {} 超过版心 {}",
            line.width.milli(),
            content_width.milli()
        );
        assert!(line.width.milli() > 0, "行宽必须为正：{line:?}");
    }
    // 首行可用宽逐步变小：首行不变长、行数不减（单调性）。
    let mut prev_lines = baseline.lines.len();
    let mut prev_first_width = baseline.lines[0].width;
    for avail in [
        Length::from_milli(content_width.milli() / 2),
        Length::from_milli(content_width.milli() / 3),
        Length::from_milli(content_width.milli() / 5),
        em,
    ] {
        let pre = preedit_layout(
            &text,
            content_width,
            PreeditMetrics {
                em,
                first_available: avail,
            },
        );
        assert_covers_source(&pre);
        let first_width = pre.lines[0].width;
        assert!(
            first_width.milli() <= prev_first_width.milli(),
            "首行可用宽变小后首行不能变长：avail={} prev={} now={}",
            avail.milli(),
            prev_first_width.milli(),
            first_width.milli()
        );
        assert!(
            pre.lines.len() >= prev_lines,
            "首行可用宽变小后总行数不能减少：avail={} prev={prev_lines} now={}",
            avail.milli(),
            pre.lines.len()
        );
        // 每行宽 ≤ 该行可用宽（首行 = first_available，其余 = 版心宽）。
        for (index, line) in pre.lines.iter().enumerate() {
            let cap = if index == 0 { avail } else { content_width };
            assert!(
                line.width.milli() <= cap.milli(),
                "第 {index} 行宽 {} 超过可用宽 {}",
                line.width.milli(),
                cap.milli()
            );
        }
        prev_lines = pre.lines.len();
        prev_first_width = first_width;
    }
    // 从行中间开始（可用宽 = 1em）时首行只放得下 1 个汉字、总行数不少于基准。
    let narrow = preedit_layout(
        &text,
        content_width,
        PreeditMetrics {
            em,
            first_available: em,
        },
    );
    assert!(
        narrow.lines.len() > baseline.lines.len(),
        "从行中间开始的预编辑串行数应多于从行首开始（{} vs {}）",
        narrow.lines.len(),
        baseline.lines.len()
    );
    assert!(
        narrow.lines[0].width.milli() <= em.milli(),
        "首行只放得下 1 个汉字"
    );
}

#[test]
fn test_preedit_lines_kinsoku_not_at_line_start() {
    // 禁则继承：`line::break_paragraph` 不许把 `，`/`。` 放在行首（规格 §4.5 第二条验收）。
    let (content_width, em) = a4();
    let text = "汉字测试，标点不落行首。".repeat(12);
    let pre = preedit_layout(
        &text,
        content_width,
        PreeditMetrics::from_line_start(em, content_width),
    );
    assert!(pre.lines.len() >= 2, "夹具必须排成多行才有禁则可言");
    let chars: Vec<char> = text.chars().collect();
    for (index, line) in pre.lines.iter().enumerate() {
        let head = chars.get(line.chars.start).copied();
        let Some(head) = head else {
            continue;
        };
        assert!(
            !matia_core::line::is_head_forbidden(head),
            "第 {index} 行行首是禁则字符 {head:?}（chars={:?}）",
            line.chars
        );
    }
    // 夹具自检：这些行确实是"含标点"的串（否则禁则断言可能空转）。
    assert!(
        pre.text.contains('，') && pre.text.contains('。'),
        "夹具必须含中文标点"
    );
    // 行宽仍然不超过版心（跨行拼接、多行同样成立）。
    for line in &pre.lines {
        assert!(
            line.width.milli() <= content_width.milli(),
            "行宽 {} 超过版心 {}",
            line.width.milli(),
            content_width.milli()
        );
    }
}
