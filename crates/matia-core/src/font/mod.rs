// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 字体层（ADR-0001）：run 切分、shaping 骨架、字体缺失判定、子集覆盖。
#![deny(missing_docs)]

use crate::geom::Length;

/// 脚本分类（M1 只区分中/英/数字/标点/空白）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    /// 汉字
    Han,
    /// 拉丁字母或数字
    Latin,
    /// 标点
    Punct,
    /// 空白
    Space,
}

/// 一个 run：同一脚本的连续字符区间 `[start, end)`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// 起始字符下标（含）。
    pub start: usize,
    /// 结束字符下标（不含）。
    pub end: usize,
    /// 脚本
    pub script: Script,
}

/// 字体缺失错误（缺字时**显式报错**，不静默替换）。
#[derive(Debug, PartialEq, Eq)]
pub struct MissingFont(pub String);

/// 把一个字符归类。
pub fn classify(c: char) -> Script {
    if crate::line::is_han(c) {
        Script::Han
    } else if c.is_ascii_alphanumeric() {
        Script::Latin
    } else if c.is_whitespace() {
        Script::Space
    } else {
        Script::Punct
    }
}

/// 把文本切成 run 序列。
pub fn split_runs(text: &str) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for (i, c) in text.chars().enumerate() {
        let s = classify(c);
        match out.last_mut() {
            Some(r) if r.script == s => r.end = i + 1,
            _ => out.push(Run {
                start: i,
                end: i + 1,
                script: s,
            }),
        }
    }
    out
}

/// 字形（骨架）：字形 ID 与步进。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glyph {
    /// 字形 ID
    pub id: u32,
    /// 步进
    pub advance: Length,
}

/// shaping 骨架：对确定的输入返回确定的字形序列。
///
/// 真实实现（M1）会读 OpenType 表；此处保证**确定性**与接口形状。
pub fn shape(text: &str, em: Length) -> Result<Vec<Glyph>, MissingFont> {
    if text.is_empty() {
        return Ok(Vec::new());
    }
    if text.chars().any(|c| c == '\u{FFFD}') {
        return Err(MissingFont("文本含替换字符，字体可能缺失".into()));
    }
    let adv = Length::from_em_per_mille(em, 1000);
    Ok(text
        .chars()
        .map(|c| Glyph {
            id: c as u32,
            advance: adv,
        })
        .collect())
}

/// 计算文档实际用到的字符集合（用于字体子集化）。
pub fn used_chars(text: &str) -> std::collections::BTreeSet<char> {
    text.chars().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_run_split_mixed() {
        let runs = split_runs("中文ABC 123。");
        assert_eq!(runs[0].script, Script::Han);
        assert!(runs.iter().any(|r| r.script == Script::Latin));
        // 覆盖全文
        assert_eq!(runs.last().unwrap().end, "中文ABC 123。".chars().count());
    }

    #[test]
    fn test_shape_deterministic() {
        let em = Length::from_pt(10);
        let a = shape("排版", em).unwrap();
        let b = shape("排版", em).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 2);
    }

    #[test]
    fn test_font_missing_is_error() {
        let em = Length::from_pt(10);
        assert!(shape("\u{FFFD}", em).is_err(), "缺字必须报错而不是静默替换");
    }

    #[test]
    fn test_font_subset_covers_used_glyphs() {
        let text = "排版排版abcabc";
        let used = used_chars(text);
        assert_eq!(used.len(), 5, "去重后应为 排/版/a/b/c");
        let glyphs = shape(text, Length::from_pt(10)).unwrap();
        for c in used {
            assert!(glyphs.iter().any(|g| g.id == c as u32), "子集必须覆盖 {c}");
        }
    }
}
