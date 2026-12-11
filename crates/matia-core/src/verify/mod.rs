// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 合规检查（规则库骨架）。
#![deny(missing_docs)]

use crate::geom::Length;

/// 规则严重级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// 错误：不通过不允许导出
    Error,
    /// 警告
    Warning,
}

/// 一条检查结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// 规则 ID
    pub rule: &'static str,
    /// 级别
    pub severity: Severity,
    /// 说明
    pub detail: String,
}

/// 检查章标题字号是否符合模板要求。
pub fn rule_heading_style(actual: Length, expected: Length) -> Option<Violation> {
    if actual == expected {
        None
    } else {
        Some(Violation {
            rule: "heading.font",
            severity: Severity::Error,
            detail: format!("章标题字号应为 {expected:?}，实际 {actual:?}"),
        })
    }
}

/// 检查参考文献是否按正文引用顺序编号。
pub fn rule_ref_order(citation_ids: &[u32]) -> Option<Violation> {
    let mut sorted = citation_ids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    if citation_ids == sorted {
        None
    } else {
        Some(Violation {
            rule: "ref.order",
            severity: Severity::Error,
            detail: "参考文献未按正文引用顺序编号".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_verify_rule_heading_style() {
        let ok = rule_heading_style(Length::from_pt(16), Length::from_pt(16));
        assert!(ok.is_none());
        let bad = rule_heading_style(Length::from_pt(14), Length::from_pt(16));
        assert!(bad.is_some());
        assert_eq!(bad.unwrap().severity, Severity::Error);
    }

    #[test]
    fn test_verify_rule_ref_order() {
        assert!(rule_ref_order(&[1, 2, 3]).is_none());
        assert!(rule_ref_order(&[2, 1, 3]).is_some());
    }
}
