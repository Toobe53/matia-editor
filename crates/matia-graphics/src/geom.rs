// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 几何辅助：轴对齐边界框与吸附（网格 / 参考线）。
//!
//! 全部使用 [`Length`]（1/1000pt 定点整数），与 ADR-0002 一致。

use crate::math::div_round;
use crate::path::Point;
use matia_core::geom::Length;

/// 把 64 位中间量安全夹回 `i32` 毫点范围。
fn clamp_milli(value: i64) -> Length {
    Length::from_milli(value.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
}

/// 轴对齐边界框（1/1000pt 定点，y 轴向上）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rect {
    /// 左下角（x、y 均取较小值）。
    pub min: Point,
    /// 右上角（x、y 均取较大值）。
    pub max: Point,
}

impl Rect {
    /// 由两个角点构造，自动规范化为 `min ≤ max`。
    pub fn new(a: Point, b: Point) -> Self {
        Self {
            min: Point {
                x: Length::from_milli(a.x.milli().min(b.x.milli())),
                y: Length::from_milli(a.y.milli().min(b.y.milli())),
            },
            max: Point {
                x: Length::from_milli(a.x.milli().max(b.x.milli())),
                y: Length::from_milli(a.y.milli().max(b.y.milli())),
            },
        }
    }

    /// 由点集构造最小外接框；空切片返回 `None`。
    pub fn from_points(points: &[Point]) -> Option<Self> {
        let first = *points.first()?;
        let mut min_x = first.x.milli();
        let mut min_y = first.y.milli();
        let mut max_x = min_x;
        let mut max_y = min_y;
        for point in &points[1..] {
            min_x = min_x.min(point.x.milli());
            min_y = min_y.min(point.y.milli());
            max_x = max_x.max(point.x.milli());
            max_y = max_y.max(point.y.milli());
        }
        Some(Self {
            min: Point {
                x: Length::from_milli(min_x),
                y: Length::from_milli(min_y),
            },
            max: Point {
                x: Length::from_milli(max_x),
                y: Length::from_milli(max_y),
            },
        })
    }

    /// 宽度（`max.x − min.x`）。
    pub fn width(&self) -> Length {
        Length::from_milli(self.max.x.milli().saturating_sub(self.min.x.milli()))
    }

    /// 高度（`max.y − min.y`）。
    pub fn height(&self) -> Length {
        Length::from_milli(self.max.y.milli().saturating_sub(self.min.y.milli()))
    }

    /// 中心点（坐标向零取整）。
    pub fn center(&self) -> Point {
        let cx = ((self.min.x.milli() as i64 + self.max.x.milli() as i64) / 2) as i32;
        let cy = ((self.min.y.milli() as i64 + self.max.y.milli() as i64) / 2) as i32;
        Point {
            x: Length::from_milli(cx),
            y: Length::from_milli(cy),
        }
    }

    /// 点是否在框内（含边界）。
    pub fn contains(&self, point: Point) -> bool {
        point.x.milli() >= self.min.x.milli()
            && point.x.milli() <= self.max.x.milli()
            && point.y.milli() >= self.min.y.milli()
            && point.y.milli() <= self.max.y.milli()
    }

    /// 两个框是否相交（边界接触也算相交）。
    pub fn intersects(&self, other: &Rect) -> bool {
        self.min.x.milli() <= other.max.x.milli()
            && self.max.x.milli() >= other.min.x.milli()
            && self.min.y.milli() <= other.max.y.milli()
            && self.max.y.milli() >= other.min.y.milli()
    }

    /// 向四周扩张 `margin`（负值收缩；收缩越过中心时退化为中心点）。
    pub fn expand(&self, margin: Length) -> Rect {
        let margin = margin.milli() as i64;
        let mut min_x = self.min.x.milli() as i64 - margin;
        let mut max_x = self.max.x.milli() as i64 + margin;
        if min_x > max_x {
            let center = (min_x + max_x) / 2;
            min_x = center;
            max_x = center;
        }
        let mut min_y = self.min.y.milli() as i64 - margin;
        let mut max_y = self.max.y.milli() as i64 + margin;
        if min_y > max_y {
            let center = (min_y + max_y) / 2;
            min_y = center;
            max_y = center;
        }
        Rect {
            min: Point {
                x: clamp_milli(min_x),
                y: clamp_milli(min_y),
            },
            max: Point {
                x: clamp_milli(max_x),
                y: clamp_milli(max_y),
            },
        }
    }

    /// 合并两个框的最小外接框。
    pub fn union(&self, other: &Rect) -> Rect {
        Rect::new(
            Point {
                x: Length::from_milli(self.min.x.milli().min(other.min.x.milli())),
                y: Length::from_milli(self.min.y.milli().min(other.min.y.milli())),
            },
            Point {
                x: Length::from_milli(self.max.x.milli().max(other.max.x.milli())),
                y: Length::from_milli(self.max.y.milli().max(other.max.y.milli())),
            },
        )
    }
}

/// 网格吸附：把坐标吸附到 `step` 的整数倍（四舍五入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SnapGrid {
    /// 网格步长；≤ 0 时吸附为恒等映射。
    pub step: Length,
}

impl SnapGrid {
    /// 用给定步长构造网格吸附器。
    pub fn new(step: Length) -> Self {
        Self { step }
    }

    /// 吸附单个长度（宽度 / 高度 / 半径等）。
    pub fn snap_length(&self, value: Length) -> Length {
        let step = self.step.milli() as i64;
        if step <= 0 {
            return value;
        }
        let snapped = div_round(value.milli() as i64, step).saturating_mul(step);
        clamp_milli(snapped)
    }

    /// 吸附单个点（x、y 各自独立吸附）。
    pub fn snap_point(&self, point: Point) -> Point {
        Point {
            x: self.snap_length(point.x),
            y: self.snap_length(point.y),
        }
    }
}

/// 参考线吸附：把点吸附到容差内最近的候选 x / y 参考线。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SnapGuides {
    /// 竖直参考线的 x 坐标候选。
    pub xs: Vec<Length>,
    /// 水平参考线的 y 坐标候选。
    pub ys: Vec<Length>,
    /// 吸附容差；距离 ≤ 容差才吸附。
    pub tolerance: Length,
}

impl SnapGuides {
    /// 吸附单个点：x、y 各自独立吸附到最近且不超出容差的参考线。
    ///
    /// 距离相等时取坐标较小的一条参考线，保证结果确定。
    pub fn snap_point(&self, point: Point) -> Point {
        let tolerance = self.tolerance.milli().max(0) as i64;
        Point {
            x: snap_axis(point.x, &self.xs, tolerance),
            y: snap_axis(point.y, &self.ys, tolerance),
        }
    }
}

fn snap_axis(value: Length, guides: &[Length], tolerance: i64) -> Length {
    let v = value.milli() as i64;
    let mut best: Option<(i64, i64)> = None;
    for guide in guides {
        let g = guide.milli() as i64;
        let distance = (g - v).abs();
        if distance <= tolerance
            && best.map_or(true, |(best_distance, best_guide)| {
                distance < best_distance || (distance == best_distance && g < best_guide)
            })
        {
            best = Some((distance, g));
        }
    }
    match best {
        Some((_, guide)) => clamp_milli(guide),
        None => value,
    }
}
