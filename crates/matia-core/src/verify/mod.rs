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

/// 从节点 id 序列抽出引用编号（`ref-0007` → 7），按**首次出现**去重保序。
///
/// 编号来源用规范 §3 已有的 id 约定（`前缀-4位序号`）：**不新造文本语法、
/// 不新增节点类型**（M2 前冻结）。抽取结果直接喂给 [`rule_ref_order`]——
/// 「文献按首次引用顺序编号」在 id 层面就是「首次出现的序号递增」。
pub fn citation_ids_from_node_ids(ids: &[&str]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for id in ids {
        let Some(rest) = id.strip_prefix("ref-") else {
            continue;
        };
        let Ok(n) = rest.parse::<u32>() else {
            continue;
        };
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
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

    #[test]
    fn test_verify_citation_ids_keep_first_occurrence_order() {
        // 正文里 ref-0002 先出现、ref-0001 后出现 → 引用顺序错，规则必须报。
        let ids = ["fig-0001", "ref-0002", "par-0003", "ref-0002", "ref-0001"];
        let cites = citation_ids_from_node_ids(&ids);
        assert_eq!(cites, vec![2, 1], "重复引用只记首次出现");
        let v = rule_ref_order(&cites).expect("顺序错必须报违规");
        assert_eq!(v.rule, "ref.order");
        assert_eq!(v.severity, Severity::Error);
    }

    #[test]
    fn test_verify_citation_ids_ascending_passes() {
        let ids = ["ref-0001", "ref-0001", "ref-0002", "ref-0003"];
        let cites = citation_ids_from_node_ids(&ids);
        assert_eq!(cites, vec![1, 2, 3]);
        assert!(rule_ref_order(&cites).is_none(), "递增顺序不该报");
        // 没有 ref- 节点（如 B1 压力书）→ 空序列 → 不误报
        assert!(citation_ids_from_node_ids(&["h-0001", "par-0002"]).is_empty());
        assert!(rule_ref_order(&[]).is_none());
    }
}
