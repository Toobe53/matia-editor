// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 几何与定点数（ADR-0002）：所有排版长度用 1/1000pt 的 `i32`。
#![deny(missing_docs)]

use std::ops::{Add, AddAssign, Mul, Sub};

/// 长度，单位 1/1000 pt（定点整数）。
///
/// 禁止用 `f32`/`f64` 参与布局计算（见 ADR-0002）。
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug, Default, Hash)]
pub struct Length(pub i32);

impl Length {
    /// 零长度。
    pub const ZERO: Length = Length(0);
    /// 读出口：毫点（1/1000pt）。**唯一**读取内部值的公开方法。
    pub const fn milli(self) -> i32 {
        self.0
    }
    /// 由整磅构造。
    pub const fn from_pt(pt: i32) -> Self {
        Length(pt.saturating_mul(1000))
    }
    /// 由千分之一磅构造。
    pub const fn from_milli(milli: i32) -> Self {
        Length(milli)
    }
    /// 由毫米构造（1mm ≈ 2.8346pt）。
    pub fn from_mm(mm: i32) -> Self {
        // 精确换算：1mm = 72/25.4 pt = 2.8346456692… pt
        // 定点实现：milli-pt = mm × 720000 / 254，四舍五入（+127）
        // 用 2835 近似会让 A4 变成 210.026×297.11mm，印刷不可接受。
        Length(((mm as i64 * 720_000 + 127) / 254) as i32)
    }
    /// 由 em 的千分值构造：`per_mille=250` 表示 0.25em，`em` 为字号。
    pub const fn from_em_per_mille(em: Length, per_mille: i32) -> Self {
        Length(((em.0 as i64 * per_mille as i64) / 1000) as i32)
    }
    /// 转磅（仅允许在渲染边界使用）。
    pub fn to_pt_f64(self) -> f64 {
        self.0 as f64 / 1000.0
    }
    /// 绝对值。
    pub fn abs(self) -> Self {
        Length(self.0.saturating_abs())
    }
    /// 与另一个长度之差是否在千分比容差内（`tol_per_mille=5` 表示 0.5%）。
    pub fn within_ratio(self, other: Length, tol_per_mille: i32) -> bool {
        let base = other.0.abs().max(1) as i64;
        let diff = (self.0 as i64 - other.0 as i64).abs();
        diff * 1000 <= base * tol_per_mille as i64
    }
}

impl Add for Length {
    type Output = Length;
    fn add(self, rhs: Length) -> Length {
        Length(self.0.saturating_add(rhs.0))
    }
}

impl AddAssign for Length {
    fn add_assign(&mut self, rhs: Length) {
        self.0 = self.0.saturating_add(rhs.0);
    }
}

impl Sub for Length {
    type Output = Length;
    fn sub(self, rhs: Length) -> Length {
        Length(self.0.saturating_sub(rhs.0))
    }
}

impl Mul<i32> for Length {
    type Output = Length;
    fn mul(self, rhs: i32) -> Length {
        Length(self.0.saturating_mul(rhs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_geom_pt_mm_conversion() {
        assert_eq!(Length::from_pt(12), Length::from_milli(12_000));
        // 25mm = 25 × 720000/254 = 70866.14 → 70866 milli-pt（旧近似 70875 偏差 0.009pt）
        assert_eq!(Length::from_mm(25), Length::from_milli(70_866));
    }

    #[test]
    fn test_geom_em_per_mille() {
        let em = Length::from_pt(10);
        assert_eq!(
            Length::from_em_per_mille(em, 250),
            Length::from_milli(2_500)
        );
    }
}
