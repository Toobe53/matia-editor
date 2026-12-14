// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 矢量路径的数据模型，以及从字形轮廓指令到路径的转换。
//!
//! 坐标全部使用 [`Length`]（1/1000pt 定点），与 ADR-0002 一致。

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
