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

/// 基线网格：所有基线落在 `origin + k·pitch` 上（`k` 为整数网格行号）。
///
/// 网格步长取"正文行距与标题行距的最大公约数"，两种字号都正好占整数个网格行，
/// 于是行距既不被量化误差吃掉，跨块/跨页的基线又严格对齐（STD-T17）。
///
/// 本类型只用定点整数（ADR-0002）：`pitch`/`origin` 是 1/1000pt。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Grid {
    /// 网格步长（> 0；0 或负数按 1 毫点处理，避免除零）
    pub pitch: Length,
    /// 第 0 条网格线 = 正文首基线
    pub origin: Length,
}

impl Grid {
    /// 用步长与原点构造网格。
    pub fn new(pitch: Length, origin: Length) -> Self {
        let p = if pitch.milli() > 0 {
            pitch
        } else {
            Length::from_milli(1)
        };
        Self { pitch: p, origin }
    }

    /// 第 `k` 条网格线的 y（`k` 可为负，越界饱和而不是溢出）。
    pub fn baseline(&self, k: i64) -> Length {
        let y = self.origin.milli() as i64 + k.saturating_mul(self.pitch.milli() as i64);
        Length::from_milli(y.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
    }

    /// 把 y **向上**贴到网格线：返回 ≥ `y` 的最小网格线；`y` 在原点之上时返回原点。
    pub fn snap_up(&self, y: Length) -> Length {
        let d = y.milli() as i64 - self.origin.milli() as i64;
        if d <= 0 {
            return self.origin;
        }
        let rows = self.lines_for(Length::from_milli(d.min(i32::MAX as i64) as i32));
        self.baseline(rows as i64)
    }

    /// 容纳 `height` 需要几个网格行（≥ 1，0 高度按 1 行算）。
    pub fn lines_for(&self, height: Length) -> u32 {
        let p = self.pitch.milli() as i64;
        let h = (height.milli() as i64).max(0);
        let rows = if h == 0 { 1 } else { (h + p - 1) / p };
        rows.min(u32::MAX as i64) as u32
    }

    /// `y` 是否正好落在某条网格线上。
    pub fn is_on_grid(&self, y: Length) -> bool {
        let p = self.pitch.milli() as i64;
        p > 0 && (y.milli() as i64 - self.origin.milli() as i64) % p == 0
    }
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
        // T-015：逐项内容等式（不是抽样）。合法 ⟺
        //   1 <= at < total  且  at >= min_side  且  total - at >= min_side
        // 覆盖 at=0 / at>=total 的边界、total < 2*min_side 的"无合法切点"整表下移区，
        // 以及两侧分别不足 min_side 的行数。
        for total in 0..=8usize {
            for min_side in 0..=3usize {
                for at in 0..=9usize {
                    let expected =
                        at != 0 && at < total && at >= min_side && total - at >= min_side;
                    assert_eq!(
                        table_split_allowed(total, at, min_side),
                        expected,
                        "table_split_allowed(total={total}, at={at}, min_side={min_side})"
                    );
                }
            }
        }
        // 规格实例钉值（原断言保留）：10 行表、断点两侧各至少 2 行。
        assert!(
            !table_split_allowed(10, 1, 2),
            "断点前只有 1 行 → 孤行，禁止"
        );
        assert!(table_split_allowed(10, 2, 2), "两侧各 2 行 → 合法");
        assert!(
            !table_split_allowed(10, 9, 2),
            "断点后只有 1 行 → 孤行，禁止"
        );
        assert!(
            !table_split_allowed(3, 1, 2),
            "total=3 < 2*min_side 时不存在合法切点（整表下移/硬切）"
        );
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

    #[test]
    fn test_grid_snap_up_and_lines_for() {
        // A4 实例值：正文行距 15.75pt、首基线 12.416pt（思源宋体 hhea 1151/-286）
        let g = Grid::new(Length::from_milli(15_750), Length::from_milli(12_416));
        assert_eq!(g.baseline(0), Length::from_milli(12_416), "第 0 条线即原点");
        assert_eq!(
            g.baseline(3),
            Length::from_milli(59_666),
            "第 3 条线 = 原点+3 步长"
        );
        assert_eq!(
            g.snap_up(Length::from_milli(12_000)),
            Length::from_milli(12_416),
            "在原点之上：贴原点，不产生负网格行"
        );
        assert_eq!(
            g.snap_up(Length::from_milli(12_416)),
            Length::from_milli(12_416),
            "已在网格线上：不动"
        );
        assert_eq!(
            g.snap_up(Length::from_milli(12_417)),
            Length::from_milli(28_166),
            "刚越过网格线：落到下一条线"
        );
        assert_eq!(
            g.lines_for(Length::from_milli(15_750)),
            1,
            "正好一行高的高度占 1 行"
        );
        assert_eq!(
            g.lines_for(Length::from_milli(15_751)),
            2,
            "多 1 毫点就要占 2 行"
        );
        assert_eq!(g.lines_for(Length::ZERO), 1, "0 高度按 1 行算，不得返回 0");
        assert!(g.is_on_grid(g.baseline(7)), "第 7 条线必须在网格上");
        assert!(
            !g.is_on_grid(Length::from_milli(12_417)),
            "不在网格上的值必须被判为不在网格"
        );
    }
}
