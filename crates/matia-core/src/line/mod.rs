//! 断行层（ADR-0001）：避头尾、标点挤压、中西文间距、断行。
//!
//! 本模块禁止 `f32`/`f64`（ADR-0002，由 CI 静态检查）。
#![deny(missing_docs)]

use crate::geom::Length;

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

/// 判断字符是否为汉字（简化判断：CJK 统一表意文字基本区）。
pub fn is_han(c: char) -> bool {
    matches!(c as u32, 0x4E00..=0x9FFF)
}

/// 判断字符是否为拉丁字母或数字。
pub fn is_latin_or_digit(c: char) -> bool {
    c.is_ascii_alphanumeric()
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
    /// 该行自然宽度。
    pub width: Length,
}

/// 贪心断行（骨架实现：M1 前替换为 Knuth-Plass 变体）。
///
/// 规则：按字符逐字累加；遇到禁则字符时把该字符捆绑到下一行；
/// 相同输入必须得到相同输出（确定性）。
pub fn break_paragraph(text: &str, available: Length, em: Length) -> Vec<LineSpan> {
    let chars: Vec<char> = text.chars().collect();
    let mut spans = Vec::new();
    let mut start = 0usize;
    let mut width = Length::ZERO;
    let per_char = Length::from_em_per_mille(em, 1000);

    for (i, &c) in chars.iter().enumerate() {
        let gap = if i > start {
            between_gap(chars[i - 1], c, em)
        } else {
            Length::ZERO
        };
        let w = per_char + gap;
        if width + w > available && i > start {
            // 若断点会落在行首禁则字符上，则把前一个字一起带走
            let mut cut = i;
            if is_head_forbidden(c) && cut - 1 > start {
                cut -= 1;
            }
            let line_w = per_char * (cut - start) as i32;
            spans.push(LineSpan {
                start,
                end: cut,
                width: line_w,
            });
            start = cut;
            width = per_char * (i + 1 - start) as i32;
            continue;
        }
        width += w;
    }
    if start < chars.len() {
        spans.push(LineSpan {
            start,
            end: chars.len(),
            width,
        });
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn em12() -> Length {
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
        let em = em12();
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
        let em = em12();
        let w = compress_consecutive(em, 4);
        assert_eq!(w[0], Length::from_em_per_mille(em, 500));
        assert_eq!(w[1], Length::from_em_per_mille(em, 250));
        let total: Length = w.iter().copied().fold(Length::ZERO, |a, b| a + b);
        assert!(total <= em, "连续标点总宽不得超过 1em");
    }

    #[test]
    fn test_line_deterministic() {
        let text = "中文排版与 Latin 混排的情形下，断行必须保持确定性，否则跨端一致性无法验证。";
        let a = break_paragraph(text, Length::from_pt(80), em12());
        let b = break_paragraph(text, Length::from_pt(80), em12());
        assert_eq!(a, b);
        assert!(!a.is_empty());
    }

    #[test]
    fn test_line_width_tolerance() {
        let text = "中文排版与 Latin 混排的情形下，断行必须保持确定性，否则跨端一致性无法验证。";
        let avail = Length::from_pt(80);
        let spans = break_paragraph(text, avail, em12());
        for s in &spans {
            assert!(
                s.width.within_ratio(avail, 1000) || s.width <= avail,
                "行宽超限: {:?}",
                s
            );
        }
        // 至少应断成两行以上
        assert!(spans.len() >= 2);
    }
}
