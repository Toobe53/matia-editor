// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 矢量路径的数据模型，以及从字形轮廓指令到路径的转换。
//!
//! 坐标全部使用 [`Length`]（1/1000pt 定点），与 ADR-0002 一致。

use crate::geom::Rect;
use crate::math::div_round_i128;
use matia_core::geom::Length;
use matia_core::outline::{PathCmd, Point as OutlinePoint};

/// 图形坐标点（1/1000pt 定点，y 轴向上，与轮廓坐标同向）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Point {
    /// x（1/1000pt）
    pub x: Length,
    /// y（1/1000pt）
    pub y: Length,
}

impl From<OutlinePoint> for Point {
    fn from(point: OutlinePoint) -> Self {
        Self {
            x: point.x,
            y: point.y,
        }
    }
}

/// 一条路径段（SVG path 的 M/L/Q/C/Z 子集）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PathSegment {
    /// 移动到：开启一条新的子路径。
    MoveTo(Point),
    /// 直线到指定点。
    LineTo(Point),
    /// 二次贝塞尔曲线（控制点, 终点）。
    QuadTo(Point, Point),
    /// 三次贝塞尔曲线（控制点1, 控制点2, 终点）。
    CurveTo(Point, Point, Point),
    /// 闭合当前子路径。
    Close,
}

/// 路径转换错误。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathError {
    /// 首条指令不是 `MoveTo`，无法确定子路径起点。
    FirstCommandNotMove,
    /// 第 `index` 条指令之前没有处于打开状态的子路径（尚未 `MoveTo`，或上一条
    /// `Close` 之后没有再 `MoveTo`）。
    MissingMoveTo {
        /// 违规指令在输入中的下标。
        index: usize,
    },
}

/// 一条矢量路径：若干按顺序排列的路径段。
///
/// 通过 [`Path::from_path_cmds`] 构造的路径保证：非空路径以 `MoveTo` 开头，
/// 每条子路径在 `Close` 之后必须重新 `MoveTo` 才能继续绘制。
///
/// `segments` 字段仅 crate 内可见，外部无法绕过 [`Path::from_path_cmds`]
/// 直接拼出违反上述不变量的序列。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Path {
    /// 按顺序排列的路径段。
    pub(crate) segments: Vec<PathSegment>,
}

impl Path {
    /// Convert this y-up local path into page-path commands whose coordinates are
    /// relative to the supplied page position. The core stores placement in
    /// page coordinates (y-down), while path commands remain local and y-up.
    pub fn to_page_path(&self) -> Vec<PathCmd> {
        self.segments
            .iter()
            .map(|segment| match *segment {
                PathSegment::MoveTo(p) => PathCmd::MoveTo(OutlinePoint { x: p.x, y: p.y }),
                PathSegment::LineTo(p) => PathCmd::LineTo(OutlinePoint { x: p.x, y: p.y }),
                PathSegment::QuadTo(a, b) => PathCmd::QuadTo(
                    OutlinePoint { x: a.x, y: a.y },
                    OutlinePoint { x: b.x, y: b.y },
                ),
                PathSegment::CurveTo(a, b, c) => PathCmd::CurveTo(
                    OutlinePoint { x: a.x, y: a.y },
                    OutlinePoint { x: b.x, y: b.y },
                    OutlinePoint { x: c.x, y: c.y },
                ),
                PathSegment::Close => PathCmd::Close,
            })
            .collect()
    }

    /// 空路径。
    pub fn empty() -> Self {
        Self::default()
    }

    /// 从字形轮廓指令转换。
    ///
    /// 边界与错误处理：
    /// - 空输入返回空路径（不是错误）。
    /// - 首条指令不是 `MoveTo` 返回 [`PathError::FirstCommandNotMove`]。
    /// - `Close` 之后没有新的 `MoveTo` 就继续绘制或再次 `Close`，返回
    ///   [`PathError::MissingMoveTo`]，并带上违规指令的下标。
    pub fn from_path_cmds(cmds: &[PathCmd]) -> Result<Self, PathError> {
        let mut segments = Vec::with_capacity(cmds.len());
        let mut subpath_open = false;

        for (index, cmd) in cmds.iter().enumerate() {
            let segment = match cmd {
                PathCmd::MoveTo(point) => {
                    subpath_open = true;
                    PathSegment::MoveTo(Point::from(*point))
                }
                PathCmd::LineTo(point) => {
                    if !subpath_open {
                        return Err(missing_move_error(index));
                    }
                    PathSegment::LineTo(Point::from(*point))
                }
                PathCmd::QuadTo(control, end) => {
                    if !subpath_open {
                        return Err(missing_move_error(index));
                    }
                    PathSegment::QuadTo(Point::from(*control), Point::from(*end))
                }
                PathCmd::CurveTo(c1, c2, end) => {
                    if !subpath_open {
                        return Err(missing_move_error(index));
                    }
                    PathSegment::CurveTo(Point::from(*c1), Point::from(*c2), Point::from(*end))
                }
                PathCmd::Close => {
                    if !subpath_open {
                        return Err(missing_move_error(index));
                    }
                    subpath_open = false;
                    PathSegment::Close
                }
            };
            segments.push(segment);
        }

        Ok(Self { segments })
    }

    /// 路径段数量。
    pub fn len(&self) -> usize {
        self.segments.len()
    }

    /// 是否为空路径。
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    /// 由段序列直接构造路径（crate 内构造器使用，调用方需保证段不变量）。
    pub(crate) fn from_segments(segments: Vec<PathSegment>) -> Self {
        Self { segments }
    }

    /// 把路径展开为折线（每条子路径一个点序列），曲线按固定步数采样。
    pub(crate) fn flatten(&self) -> Vec<Vec<Point>> {
        const QUAD_STEPS: i64 = 8;
        const CUBIC_STEPS: i64 = 12;
        let mut subpaths: Vec<Vec<Point>> = Vec::new();
        let mut current: Vec<Point> = Vec::new();
        let mut start = Point::default();
        let mut cursor = Point::default();
        for segment in &self.segments {
            match *segment {
                PathSegment::MoveTo(point) => {
                    if !current.is_empty() {
                        subpaths.push(std::mem::take(&mut current));
                    }
                    start = point;
                    cursor = point;
                    current.push(point);
                }
                PathSegment::LineTo(point) => {
                    current.push(point);
                    cursor = point;
                }
                PathSegment::QuadTo(control, end) => {
                    let p0 = cursor;
                    for i in 1..=QUAD_STEPS {
                        let w0 = (QUAD_STEPS - i) * (QUAD_STEPS - i);
                        let w1 = 2 * i * (QUAD_STEPS - i);
                        let w2 = i * i;
                        let denominator = (QUAD_STEPS * QUAD_STEPS) as i128;
                        current.push(weighted_point(
                            &[(w0, p0), (w1, control), (w2, end)],
                            denominator,
                        ));
                    }
                    cursor = end;
                }
                PathSegment::CurveTo(c1, c2, end) => {
                    let p0 = cursor;
                    for i in 1..=CUBIC_STEPS {
                        let a = CUBIC_STEPS - i;
                        let w0 = a * a * a;
                        let w1 = 3 * i * a * a;
                        let w2 = 3 * i * i * a;
                        let w3 = i * i * i;
                        let denominator = (CUBIC_STEPS * CUBIC_STEPS * CUBIC_STEPS) as i128;
                        current.push(weighted_point(
                            &[(w0, p0), (w1, c1), (w2, c2), (w3, end)],
                            denominator,
                        ));
                    }
                    cursor = end;
                }
                PathSegment::Close => {
                    if let Some(first) = current.first().copied() {
                        if current.last().copied() != Some(first) {
                            current.push(first);
                        }
                    }
                    cursor = start;
                    if !current.is_empty() {
                        subpaths.push(std::mem::take(&mut current));
                    }
                }
            }
        }
        if !current.is_empty() {
            subpaths.push(current);
        }
        subpaths
    }

    /// 轴对齐边界框；空路径返回 `None`。
    ///
    /// 曲线按固定步数展开为折线，边界为采样点的外接框。
    pub fn bounds(&self) -> Option<Rect> {
        let mut points: Vec<Point> = Vec::new();
        for subpath in self.flatten() {
            points.extend(subpath);
        }
        Rect::from_points(&points)
    }

    /// 命中测试（填充）：按奇偶规则判断点是否在路径内部。
    pub fn hit_test_fill(&self, point: Point) -> bool {
        let mut inside = false;
        for polyline in self.flatten() {
            if point_in_polygon(&polyline, point) {
                inside = !inside;
            }
        }
        inside
    }

    /// 命中测试（描边）：点到路径折线的距离是否不超过 `tolerance`。
    ///
    /// `tolerance` 为负时恒为 `false`；曲线按折线近似。
    pub fn hit_test_stroke(&self, point: Point, tolerance: Length) -> bool {
        let tolerance_milli = tolerance.milli();
        if tolerance_milli < 0 {
            return false;
        }
        let tolerance_sq = (tolerance_milli as i128) * (tolerance_milli as i128);
        for polyline in self.flatten() {
            if polyline.len() == 1 {
                let dx = polyline[0].x.milli() as i128 - point.x.milli() as i128;
                let dy = polyline[0].y.milli() as i128 - point.y.milli() as i128;
                if dx * dx + dy * dy <= tolerance_sq {
                    return true;
                }
            }
            for pair in polyline.windows(2) {
                if point_to_segment_within(point, pair[0], pair[1], tolerance_sq) {
                    return true;
                }
            }
        }
        false
    }
}

fn weighted_point(weights: &[(i64, Point)], denominator: i128) -> Point {
    let mut x = 0i128;
    let mut y = 0i128;
    for &(weight, point) in weights {
        let weight = weight as i128;
        x += weight * point.x.milli() as i128;
        y += weight * point.y.milli() as i128;
    }
    Point {
        x: Length::from_milli(div_round_i128(x, denominator) as i32),
        y: Length::from_milli(div_round_i128(y, denominator) as i32),
    }
}

/// 奇偶规则：点是否在多边形内（水平射线法，全程整数比较）。
fn point_in_polygon(polyline: &[Point], point: Point) -> bool {
    if polyline.len() < 3 {
        return false;
    }
    let px = point.x.milli() as i128;
    let py = point.y.milli() as i128;
    let mut inside = false;
    let count = polyline.len();
    for i in 0..count {
        let a = polyline[i];
        let b = polyline[(i + 1) % count];
        let ax = a.x.milli() as i128;
        let ay = a.y.milli() as i128;
        let bx = b.x.milli() as i128;
        let by = b.y.milli() as i128;
        if (ay > py) != (by > py) {
            let lhs = (px - ax) * (by - ay);
            let rhs = (py - ay) * (bx - ax);
            let crosses_right = if by > ay { lhs < rhs } else { lhs > rhs };
            if crosses_right {
                inside = !inside;
            }
        }
    }
    inside
}

/// 点到线段距离是否不超过容差（整数平方比较，不做开方）。
fn point_to_segment_within(point: Point, a: Point, b: Point, tolerance_sq: i128) -> bool {
    let px = point.x.milli() as i128;
    let py = point.y.milli() as i128;
    let ax = a.x.milli() as i128;
    let ay = a.y.milli() as i128;
    let bx = b.x.milli() as i128;
    let by = b.y.milli() as i128;
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    let qx = px - ax;
    let qy = py - ay;
    if len_sq == 0 {
        return qx * qx + qy * qy <= tolerance_sq;
    }
    let dot = qx * dx + qy * dy;
    if dot <= 0 {
        return qx * qx + qy * qy <= tolerance_sq;
    }
    if dot >= len_sq {
        let rx = px - bx;
        let ry = py - by;
        return rx * rx + ry * ry <= tolerance_sq;
    }
    let cross = dx * qy - dy * qx;
    cross * cross <= tolerance_sq * len_sq
}

/// 下标 0 归为“首条指令不是 MoveTo”，其余归为“缺少 MoveTo”。
fn missing_move_error(index: usize) -> PathError {
    if index == 0 {
        PathError::FirstCommandNotMove
    } else {
        PathError::MissingMoveTo { index }
    }
}

impl TryFrom<&[PathCmd]> for Path {
    type Error = PathError;

    fn try_from(cmds: &[PathCmd]) -> Result<Self, Self::Error> {
        Self::from_path_cmds(cmds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outline_pt(milli_x: i32, milli_y: i32) -> OutlinePoint {
        OutlinePoint {
            x: Length::from_milli(milli_x),
            y: Length::from_milli(milli_y),
        }
    }

    fn point(milli_x: i32, milli_y: i32) -> Point {
        Point {
            x: Length::from_milli(milli_x),
            y: Length::from_milli(milli_y),
        }
    }

    #[test]
    fn converts_move_line_quad_curve_close() {
        let cmds = [
            PathCmd::MoveTo(outline_pt(0, 0)),
            PathCmd::LineTo(outline_pt(10_000, 0)),
            PathCmd::QuadTo(outline_pt(12_000, 5_000), outline_pt(10_000, 10_000)),
            PathCmd::CurveTo(
                outline_pt(8_000, -2_000),
                outline_pt(2_000, -2_000),
                outline_pt(0, 10_000),
            ),
            PathCmd::Close,
        ];

        let path = Path::from_path_cmds(&cmds);
        let expected = Path {
            segments: vec![
                PathSegment::MoveTo(point(0, 0)),
                PathSegment::LineTo(point(10_000, 0)),
                PathSegment::QuadTo(point(12_000, 5_000), point(10_000, 10_000)),
                PathSegment::CurveTo(point(8_000, -2_000), point(2_000, -2_000), point(0, 10_000)),
                PathSegment::Close,
            ],
        };

        assert_eq!(path, Ok(expected));
    }

    #[test]
    fn preserves_fixed_point_coordinates_exactly() {
        let path = Path::from_path_cmds(&[
            PathCmd::MoveTo(outline_pt(-1, 3)),
            PathCmd::LineTo(outline_pt(999, -1_000)),
            PathCmd::CurveTo(
                outline_pt(123_456, -654_321),
                outline_pt(7, 8),
                outline_pt(-9, 10),
            ),
        ]);

        let expected = Ok(Path {
            segments: vec![
                PathSegment::MoveTo(point(-1, 3)),
                PathSegment::LineTo(point(999, -1_000)),
                PathSegment::CurveTo(point(123_456, -654_321), point(7, 8), point(-9, 10)),
            ],
        });
        assert_eq!(path, expected);
    }

    #[test]
    fn empty_commands_become_empty_path() {
        let path = Path::from_path_cmds(&[]);
        assert_eq!(path, Ok(Path::empty()));
        let empty = Path::empty();
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);
        assert!(empty.segments.is_empty());
    }

    #[test]
    fn first_command_must_be_move_to() {
        let invalid = [
            PathCmd::LineTo(outline_pt(1, 2)),
            PathCmd::QuadTo(outline_pt(1, 2), outline_pt(3, 4)),
            PathCmd::CurveTo(outline_pt(1, 2), outline_pt(3, 4), outline_pt(5, 6)),
            PathCmd::Close,
        ];

        for cmd in invalid {
            assert_eq!(
                Path::from_path_cmds(&[cmd]),
                Err(PathError::FirstCommandNotMove)
            );
        }
    }

    #[test]
    fn commands_after_close_require_new_move_to() {
        let cmds = [
            PathCmd::MoveTo(outline_pt(0, 0)),
            PathCmd::LineTo(outline_pt(100, 100)),
            PathCmd::Close,
            PathCmd::LineTo(outline_pt(200, 200)),
        ];
        assert_eq!(
            Path::from_path_cmds(&cmds),
            Err(PathError::MissingMoveTo { index: 3 })
        );

        let double_close = [
            PathCmd::MoveTo(outline_pt(0, 0)),
            PathCmd::Close,
            PathCmd::Close,
        ];
        assert_eq!(
            Path::from_path_cmds(&double_close),
            Err(PathError::MissingMoveTo { index: 2 })
        );

        let reopened = [
            PathCmd::MoveTo(outline_pt(0, 0)),
            PathCmd::Close,
            PathCmd::MoveTo(outline_pt(50, 50)),
            PathCmd::LineTo(outline_pt(60, 60)),
        ];
        assert_eq!(Path::from_path_cmds(&reopened).map(|p| p.len()), Ok(4));
    }

    #[test]
    fn try_from_slice_matches_conversion() {
        let cmds = [
            PathCmd::MoveTo(outline_pt(0, 0)),
            PathCmd::LineTo(outline_pt(1, 1)),
        ];
        assert_eq!(Path::try_from(cmds.as_slice()), Path::from_path_cmds(&cmds));
    }
}
