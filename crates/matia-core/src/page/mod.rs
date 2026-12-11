// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 分页层（ADR-0001）：孤行/寡行、跨页表格、浮动体、栏平衡。
#![deny(missing_docs)]

use crate::geom::Length;

/// 是否允许在段落的第 `at` 行处断页。
///
/// 规则：断点前至少 `orphan` 行、断点后至少 `widow` 行（PRD §7.2）。
pub fn para_split_allowed(total: usize, at: usize, widow: usize, orphan: usize) -> bool {
    if at == 0 || at >= total {
        return false;
    }
    at >= orphan && (total - at) >= widow
}

/// 是否允许在表格第 `at` 行处断开（断点前后各至少 `min_side` 行）。
pub fn table_split_allowed(total: usize, at: usize, min_side: usize) -> bool {
    if at == 0 || at >= total {
        return false;
    }
    at >= min_side && (total - at) >= min_side
}

/// 贪心分页：按块高度填页，返回每页包含的块下标。
pub fn paginate(heights: &[Length], page_height: Length) -> Vec<Vec<usize>> {
    let mut pages: Vec<Vec<usize>> = Vec::new();
    let mut cur: Vec<usize> = Vec::new();
    let mut used = Length::ZERO;
    for (i, h) in heights.iter().enumerate() {
        if *h > page_height {
            // 单块高于整页：独占一页（并应由上层给出警告）
            if !cur.is_empty() {
                pages.push(std::mem::take(&mut cur));
                used = Length::ZERO;
            }
            pages.push(vec![i]);
            continue;
        }
        if used + *h > page_height && !cur.is_empty() {
            pages.push(std::mem::take(&mut cur));
            used = Length::ZERO;
        }
        cur.push(i);
        used += *h;
    }
    if !cur.is_empty() {
        pages.push(cur);
    }
    pages
}

/// 单页浮动体总面积是否在允许比例内（千分比）。
pub fn float_area_ok(page_height: Length, floats: &[Length], ratio_per_mille: i32) -> bool {
    let total = floats.iter().copied().fold(Length::ZERO, |a, b| a + b);
    let limit = Length::from_em_per_mille(page_height, ratio_per_mille);
    total <= limit
}

/// 多栏平衡：贪心把块分配到当前最矮的栏。
pub fn balance_columns(heights: &[Length], columns: usize) -> Vec<Length> {
    let mut cols = vec![Length::ZERO; columns.max(1)];
    for h in heights {
        let idx = cols
            .iter()
            .enumerate()
            .min_by_key(|(_, v)| v.0)
            .map(|(i, _)| i)
            .unwrap_or(0);
        cols[idx] += *h;
    }
    cols
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_widow_levels() {
        // 总 10 行，widow=2：断在第 9 行后只剩 1 行 → 不允许
        assert!(!para_split_allowed(10, 9, 2, 2));
        assert!(para_split_allowed(10, 8, 2, 2));
    }

    #[test]
    fn test_orphan_levels() {
        // 断在第 1 行后，前面只有 1 行 → 寡行，不允许
        assert!(!para_split_allowed(10, 1, 2, 2));
        assert!(para_split_allowed(10, 2, 2, 2));
    }

    #[test]
    fn test_table_span_min_rows() {
        assert!(!table_split_allowed(10, 1, 2));
        assert!(table_split_allowed(10, 2, 2));
        assert!(!table_split_allowed(10, 9, 2));
    }

    #[test]
    fn test_paginate_deterministic() {
        let h = [Length::from_pt(100); 12];
        let page = Length::from_pt(400);
        let a = paginate(&h, page);
        let b = paginate(&h, page);
        assert_eq!(a, b);
        assert_eq!(a.len(), 3);
        assert_eq!(a[0].len(), 4);
    }

    #[test]
    fn test_float_area_limit() {
        let page = Length::from_pt(700);
        let ok = [Length::from_pt(200), Length::from_pt(200)];
        let too_much = [Length::from_pt(300), Length::from_pt(300)];
        assert!(float_area_ok(page, &ok, 700));
        assert!(!float_area_ok(page, &too_much, 700));
    }

    #[test]
    fn test_multicolumn_balance() {
        let h = [Length::from_pt(100); 6];
        let cols = balance_columns(&h, 2);
        assert_eq!(cols.len(), 2);
        assert_eq!(cols[0], cols[1], "两栏应平衡");
    }
}
