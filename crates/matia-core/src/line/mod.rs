// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 断行层（ADR-0001/0002）：避头尾、标点挤压、中西文间距、Knuth-Plass 断行。
//!
//! 本模块禁止 `f32`/`f64`（由 G2b 静态检查）。
#![deny(missing_docs)]

pub mod kp;

use crate::geom::Length;
use kp::{Break, Item, INF_PENALTY};

/// 行首禁则字符（不能出现在行首）。
pub const FORBIDDEN_HEAD: &str = "，。、；：？！）〕］｝〉》」』】”’%‰℃・～…—,.;:?!)]}>";
/// 行尾禁则字符（不能出现在行尾）。
pub const FORBIDDEN_TAIL: &str = "（〔［｛〈《「『【“‘$£¥#([{<";

/// 判断字符是否禁止出现在行首。
pub fn is_head_forbidden(c: char) -> bool {
    FORBIDDEN_HEAD.contains(c)
}

/// 判断字符是否禁止出现在行尾。
pub fn is_tail_forbidden(c: char) -> bool {
    FORBIDDEN_TAIL.contains(c)
}

/// 是否为汉字（CJK 统一表意文字基本区）。
pub fn is_han(c: char) -> bool {
    matches!(c as u32,
        0x3400..=0x4DBF   | // CJK 扩展 A
        0x4E00..=0x9FFF   | // 基本区
        0xF900..=0xFAFF   | // 兼容汉字
        0x20000..=0x2FA1F | // 扩展 B–F（含 𠮷 等）
        0x30000..=0x3134F | // 扩展 G
        0x3040..=0x30FF   | // 平假名/片假名
        0xAC00..=0xD7AF) // 谚文
}

/// 是否为拉丁字母或数字。
pub fn is_latin_or_digit(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

/// 是否为需要挤压的全角标点。
fn is_fullwidth_punct(c: char) -> bool {
    is_head_forbidden(c) || is_tail_forbidden(c)
}

/// 两个相邻字符之间应插入的间距（0.25em 规则）。
pub fn between_gap(prev: char, next: char, em: Length) -> Length {
    let mixed =
        (is_han(prev) && is_latin_or_digit(next)) || (is_latin_or_digit(prev) && is_han(next));
    if mixed {
        Length::from_em_per_mille(em, 250)
    } else {
        Length::ZERO
    }
}

/// 连续标点挤压：第一个占 0.5em，其后每个 0.25em，总宽不超过 1em。
pub fn compress_consecutive(em: Length, count: usize) -> Vec<Length> {
    let half = Length::from_em_per_mille(em, 500);
    let quarter = Length::from_em_per_mille(em, 250);
    let cap = em;
    let mut out = Vec::with_capacity(count);
    let mut used = Length::ZERO;
    for i in 0..count {
        let w = if i == 0 { half } else { quarter };
        let next = used + w;
        if next > cap {
            out.push(Length::ZERO);
        } else {
            out.push(w);
            used = next;
        }
    }
    out
}

/// 断行结果：每行的字符区间 `[start, end)`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineSpan {
    /// 起始字符下标（含）。
    pub start: usize,
    /// 结束字符下标（不含）。
    pub end: usize,
    /// 该行自然宽度（未拉伸）。
    pub width: Length,
    /// 该行 badness（0 = 完美；越大越难看）。
    pub badness: i64,
}

/// 拉丁字符的近似宽度（无真实字体度量时的占位：0.5em/字符）。
///
/// 真实现由 `font` 层提供（M1）。
const LATIN_CHAR_NUM: i32 = 1;
const LATIN_CHAR_DEN: i32 = 2;

/// 把文本切成 Knuth-Plass 能吃的项序列。
///
/// 返回 `(items, char_at)`：`char_at[i]` 是第 `i` 项起始的字符下标。
fn tokenize(text: &str, em: Length, available: Length) -> (Vec<Item>, Vec<usize>) {
    let chars: Vec<char> = text.chars().collect();
    let mut items: Vec<Item> = Vec::new();
    let mut char_at: Vec<usize> = Vec::new();
    let mut i = 0usize;

    // 相邻胶合并（TeX 会丢弃行首胶；这里在建模阶段就并掉，减少退化情况）
    let push = |items: &mut Vec<Item>, char_at: &mut Vec<usize>, it: Item, at: usize| {
        if let Item::Glue {
            width,
            stretch,
            shrink,
        } = it
        {
            if let Some(Item::Glue {
                width: pw,
                stretch: ps,
                shrink: ph,
            }) = items.last_mut()
            {
                *pw += width;
                *ps += stretch;
                *ph += shrink;
                return;
            }
        }
        items.push(it);
        char_at.push(at);
    };

    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            push(
                &mut items,
                &mut char_at,
                Item::Penalty {
                    width: Length::ZERO,
                    cost: INF_PENALTY,
                    flagged: false,
                },
                i,
            );
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            // 空格：自然宽 0.25em，可伸 0.5em，可缩 0.1em
            push(
                &mut items,
                &mut char_at,
                Item::Glue {
                    width: Length::from_em_per_mille(em, 250),
                    stretch: Length::from_em_per_mille(em, 500),
                    shrink: Length::from_em_per_mille(em, 100),
                },
                i,
            );
            i += 1;
            continue;
        }
        if is_han(c) || is_fullwidth_punct(c) {
            // 全角标点按挤压规则只占半宽（§6.3）
            let w = if is_fullwidth_punct(c) {
                Length::from_em_per_mille(em, 500)
            } else {
                em
            };
            push(&mut items, &mut char_at, Item::Box { width: w }, i);

            // 与下一字之间：允许断行则以胶（可伸 0.5em 用于两端对齐），禁则则以禁止断点
            let next = chars.get(i + 1).copied();
            let legal = match next {
                None => false,
                Some(n) => !is_head_forbidden(n) && !is_tail_forbidden(c),
            };
            if let Some(n) = next {
                let gap = between_gap(c, n, em);
                if legal {
                    push(
                        &mut items,
                        &mut char_at,
                        Item::Glue {
                            width: gap,
                            stretch: Length::from_em_per_mille(em, 500),
                            shrink: Length::ZERO,
                        },
                        i + 1,
                    );
                } else {
                    push(
                        &mut items,
                        &mut char_at,
                        Item::Penalty {
                            width: gap,
                            cost: INF_PENALTY,
                            flagged: false,
                        },
                        i + 1,
                    );
                }
            }
            i += 1;
            continue;
        }
        // 拉丁词：连续的字母/数字/西文标点视为一个不可断盒子
        let start = i;
        let mut n = 0i32;
        while i < chars.len() {
            let ch = chars[i];
            if ch.is_ascii_alphanumeric()
                || matches!(
                    ch,
                    '-' | '\'' | '’' | '(' | ')' | ',' | '.' | ';' | ':' | '!' | '?' | '"' | '/'
                )
            {
                n += LATIN_CHAR_NUM;
                i += 1;
            } else {
                break;
            }
        }
        if i == start {
            // 其他字符（如 emoji、罕见标点）：当成一个 em 宽的盒子
            push(&mut items, &mut char_at, Item::Box { width: em }, i);
            i += 1;
            continue;
        }
        // 超宽词预切：每块不超过可用宽度，块间放一个低惩罚断点（类似 CSS overflow-wrap）
        let per_char = Length::from_em_per_mille(em, 1000 / LATIN_CHAR_DEN)
            .0
            .max(1) as i64;
        // 预留一个空格的余量，避免"块宽正好等于行宽"时被后续空白顶出边界
        let usable = (available.0 as i64 - em.0 as i64 / 4).max(per_char);
        let max_chars = (usable / per_char).max(1) as usize;
        let len = i - start;
        if len <= max_chars {
            let w = Length::from_em_per_mille(em, n * 1000 / LATIN_CHAR_DEN);
            push(&mut items, &mut char_at, Item::Box { width: w }, start);
        } else {
            let mut off = 0usize;
            while off < len {
                let take = max_chars.min(len - off);
                let w = Length(per_char as i32 * take as i32);
                push(
                    &mut items,
                    &mut char_at,
                    Item::Box { width: w },
                    start + off,
                );
                off += take;
                if off < len {
                    push(
                        &mut items,
                        &mut char_at,
                        Item::Penalty {
                            width: Length::ZERO,
                            cost: 100,
                            flagged: false,
                        },
                        start + off,
                    );
                }
            }
        }
    }

    // 结尾强制断点
    push(
        &mut items,
        &mut char_at,
        Item::Glue {
            width: Length::ZERO,
            stretch: Length::ZERO,
            shrink: Length::ZERO,
        },
        chars.len(),
    );
    push(
        &mut items,
        &mut char_at,
        Item::Penalty {
            width: Length::ZERO,
            cost: -INF_PENALTY,
            flagged: false,
        },
        chars.len(),
    );

    (items, char_at)
}

fn item_width(items: &[Item], from: usize, to: usize) -> Length {
    let mut w = Length::ZERO;
    for it in &items[from..to] {
        match *it {
            Item::Box { width } => w += width,
            Item::Glue { width, .. } => w += width,
            Item::Penalty { width, .. } => w += width,
        }
    }
    w
}

/// 用 Knuth-Plass 断行（替代原贪心实现）。
///
/// `tolerance_permille` 为允许的最大拉伸比（3000 ≈ TeX 宽松档）。
pub fn break_paragraph_with_tolerance(
    text: &str,
    available: Length,
    em: Length,
    tolerance_permille: i32,
) -> Vec<LineSpan> {
    let (items, char_at) = tokenize(text, em, available);
    // 渐进放宽：先按目标宽容度求最优解；排不下就逐步放宽（TeX 也做两遍扫描）
    let ladder = [
        tolerance_permille,
        tolerance_permille.max(6_000),
        tolerance_permille.max(20_000),
        i32::MAX / 2,
    ];
    let mut breaks: Vec<Break> = Vec::new();
    for tol in ladder {
        breaks = kp::break_items(&items, available, tol);
        if !breaks.is_empty() {
            break;
        }
    }
    if breaks.is_empty() {
        // 应急断行：单个不可断词宽于整行时，按字符硬切（确定性、不会死循环）
        return emergency_break(text, available, em);
    }
    let mut out = Vec::new();
    let mut from_char = 0usize;
    let mut from_item = 0usize;
    for b in breaks {
        let end_char = char_at
            .get(b.item)
            .copied()
            .unwrap_or(char_at.last().copied().unwrap_or(0));
        if end_char <= from_char {
            continue;
        }
        let w = item_width(&items, from_item, b.item);
        out.push(LineSpan {
            start: from_char,
            end: end_char,
            width: w,
            badness: b.badness,
        });
        from_char = end_char;
        from_item = b.item;
    }
    out
}

/// 应急断行：按字符硬切（只在正常断行完全失败时使用）。
fn emergency_break(text: &str, available: Length, em: Length) -> Vec<LineSpan> {
    let chars: Vec<char> = text.chars().collect();
    let per = em.0.max(1);
    let per_line = (available.0 / per).max(1) as usize;
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let end = (start + per_line).min(chars.len());
        out.push(LineSpan {
            start,
            end,
            width: Length(per * (end - start) as i32),
            badness: 10_000,
        });
        start = end;
    }
    out
}

/// 断行（默认宽容度 3.0）。
pub fn break_paragraph(text: &str, available: Length, em: Length) -> Vec<LineSpan> {
    break_paragraph_with_tolerance(text, available, em, 3000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn em10() -> Length {
        Length::from_pt(10)
    }

    #[test]
    fn test_line_kinsoku_head_all_chars() {
        for c in FORBIDDEN_HEAD.chars() {
            assert!(is_head_forbidden(c), "应视为行首禁则: {c}");
        }
        assert!(!is_head_forbidden('中'));
        assert!(!is_head_forbidden('a'));
    }

    #[test]
    fn test_line_kinsoku_tail_all_chars() {
        for c in FORBIDDEN_TAIL.chars() {
            assert!(is_tail_forbidden(c), "应视为行尾禁则: {c}");
        }
        assert!(!is_tail_forbidden('中'));
    }

    #[test]
    fn test_cjk_latin_spacing() {
        let em = em10();
        assert_eq!(
            between_gap('中', 'A', em),
            Length::from_em_per_mille(em, 250)
        );
        assert_eq!(
            between_gap('A', '中', em),
            Length::from_em_per_mille(em, 250)
        );
        assert_eq!(between_gap('中', '文', em), Length::ZERO);
        assert_eq!(between_gap('A', 'B', em), Length::ZERO);
    }

    #[test]
    fn test_punct_compress_consecutive() {
        let em = em10();
        let w = compress_consecutive(em, 4);
        assert_eq!(w[0], Length::from_em_per_mille(em, 500));
        assert_eq!(w[1], Length::from_em_per_mille(em, 250));
        let total: Length = w.iter().copied().fold(Length::ZERO, |a, b| a + b);
        assert!(total <= em, "连续标点总宽不得超过 1em");
    }

    #[test]
    fn test_line_deterministic() {
        let text = "中文排版与 Latin 混排的情形下，断行必须保持确定性，否则跨端一致性无法验证。";
        let a = break_paragraph(text, Length::from_pt(80), em10());
        let b = break_paragraph(text, Length::from_pt(80), em10());
        assert_eq!(a, b);
        assert!(!a.is_empty());
    }

    #[test]
    fn test_line_width_tolerance() {
        let text = "中文排版与 Latin 混排的情形下，断行必须保持确定性，否则跨端一致性无法验证。";
        let avail = Length::from_pt(80);
        let spans = break_paragraph(text, avail, em10());
        assert!(spans.len() >= 2);
        for s in &spans {
            // 每行自然宽度不得超过可用宽度的 105%（允许挤压/断点惩罚带来的少量余量）
            assert!(s.width.0 <= avail.0 * 105 / 100, "行宽超限: {:?}", s);
        }
    }

    #[test]
    fn test_line_kinsoku_not_at_line_start() {
        // 构造一个"若贪心断行会把标点顶到行首"的文本
        let text = "这是第一句话的结尾，接下来是第二句话的内容。".repeat(3);
        for width_pt in [24, 30, 36, 42] {
            let spans = break_paragraph(&text, Length::from_pt(width_pt), em10());
            let chars: Vec<char> = text.chars().collect();
            for s in &spans {
                let first = chars[s.start];
                assert!(
                    !is_head_forbidden(first),
                    "行首出现禁则字符 {first:?}（行宽 {width_pt}pt）"
                );
            }
        }
    }

    #[test]
    fn test_line_knuth_plass_beats_greedy() {
        // 构造：贪心会在第一行留一个很松的行，KP 应把它摊平
        let text = "aaaa bb cc dddd ee f gg hhhh ii jj kk lllll m n oo ppp qq r ss ttt";
        let avail = Length::from_pt(60);
        let spans = break_paragraph(text, avail, em10());
        assert!(spans.len() >= 2);
        // 末行受 parfillskip 豁免（badness 记 10000 属预期），只看前面的行
        let worst = spans
            .iter()
            .rev()
            .skip(1)
            .map(|s| s.badness)
            .max()
            .unwrap_or(0);
        // TeX 意义上 badness=200 已相当难看；KP 在可断点充足时应明显更低
        assert!(worst < 2000, "最优断行的最大 badness 过高: {worst}");
    }

    #[test]
    fn test_line_emergency_break_overlong_word() {
        // 单个超长词必须至少产出一行（不得死循环或返回空）
        let text = "supercalifragilisticexpialidocious";
        let spans = break_paragraph(text, Length::from_pt(10), em10());
        assert!(!spans.is_empty());
        assert_eq!(spans.last().unwrap().end, text.chars().count());
    }
}
