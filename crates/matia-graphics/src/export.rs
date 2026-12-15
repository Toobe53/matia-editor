// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 路径导出原语：SVG `d` 字符串与 PDF 路径算子（`m`/`l`/`c`/`h` + 填充/描边）。
//!
//! 坐标一律按路径自身坐标系输出（y 轴向上），页面级变换由渲染层负责。
//! 定点长度（1/1000pt）格式化为最多 3 位小数的十进制磅值，去掉末尾的 0。

use crate::math::div_round;
use crate::path::{Path, PathSegment, Point};
use matia_core::geom::Length;

/// PDF 路径的绘制方式（决定收尾算子）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Paint {
    /// 非零环绕填充：`f`。
    Fill,
    /// 描边：`S`。
    Stroke,
    /// 填充并描边：`B`。
    FillStroke,
    /// 仅结束路径、不绘制：`n`。
    None,
}

impl Paint {
    /// 对应的 PDF 收尾算子。
    pub fn pdf_operator(self) -> &'static str {
        match self {
            Paint::Fill => "f",
            Paint::Stroke => "S",
            Paint::FillStroke => "B",
            Paint::None => "n",
        }
    }
}

/// 把 1/1000pt 定点长度格式化为磅值字符串（最多 3 位小数，无多余尾零）。
pub fn format_length(value: Length) -> String {
    let milli = value.milli();
    if milli == 0 {
        return "0".to_string();
    }
    let sign = if milli < 0 { "-" } else { "" };
    let abs = (milli as i64).abs();
    let whole = abs / 1_000;
    let frac = abs % 1_000;
    if frac == 0 {
        format!("{sign}{whole}")
    } else {
        let mut frac_text = format!("{frac:03}");
        while frac_text.ends_with('0') {
            frac_text.pop();
        }
        format!("{sign}{whole}.{frac_text}")
    }
}

impl Path {
    /// 导出 SVG 路径 `d` 字符串（`M/L/Q/C/Z` 子集）。
    ///
    /// 空路径返回空字符串；坐标保留路径坐标系（y 轴向上）。
    pub fn to_svg_d(&self) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(self.segments.len());
        for segment in &self.segments {
            match *segment {
                PathSegment::MoveTo(point) => parts.push(format!(
                    "M{} {}",
                    format_length(point.x),
                    format_length(point.y)
                )),
                PathSegment::LineTo(point) => parts.push(format!(
                    "L{} {}",
                    format_length(point.x),
                    format_length(point.y)
                )),
                PathSegment::QuadTo(control, end) => parts.push(format!(
                    "Q{} {} {} {}",
                    format_length(control.x),
                    format_length(control.y),
                    format_length(end.x),
                    format_length(end.y)
                )),
                PathSegment::CurveTo(c1, c2, end) => parts.push(format!(
                    "C{} {} {} {} {} {}",
                    format_length(c1.x),
                    format_length(c1.y),
                    format_length(c2.x),
                    format_length(c2.y),
                    format_length(end.x),
                    format_length(end.y)
                )),
                PathSegment::Close => parts.push("Z".to_string()),
            }
        }
        parts.join(" ")
    }

    /// 导出 PDF 路径构造算子（`m`/`l`/`c`/`h`），每行一个算子，不含填充/描边收尾。
    ///
    /// 二次贝塞尔按标准整数换算拆成三次：`C1 = P0 + 2/3(Q − P0)`、`C2 = P1 + 2/3(Q − P1)`。
    pub fn to_pdf_path_ops(&self) -> String {
        let mut out = String::new();
        let mut cursor = Point::default();
        let mut subpath_start = Point::default();
        for segment in &self.segments {
            match *segment {
                PathSegment::MoveTo(point) => {
                    out.push_str(&format!(
                        "{} {} m\n",
                        format_length(point.x),
                        format_length(point.y)
                    ));
                    cursor = point;
                    subpath_start = point;
                }
                PathSegment::LineTo(point) => {
                    out.push_str(&format!(
                        "{} {} l\n",
                        format_length(point.x),
                        format_length(point.y)
                    ));
                    cursor = point;
                }
                PathSegment::QuadTo(control, end) => {
                    let c1 = quad_to_cubic_control(cursor, control);
                    let c2 = quad_to_cubic_control(end, control);
                    out.push_str(&format!(
                        "{} {} {} {} {} {} c\n",
                        format_length(c1.x),
                        format_length(c1.y),
                        format_length(c2.x),
                        format_length(c2.y),
                        format_length(end.x),
                        format_length(end.y)
                    ));
                    cursor = end;
                }
                PathSegment::CurveTo(c1, c2, end) => {
                    out.push_str(&format!(
                        "{} {} {} {} {} {} c\n",
                        format_length(c1.x),
                        format_length(c1.y),
                        format_length(c2.x),
                        format_length(c2.y),
                        format_length(end.x),
                        format_length(end.y)
                    ));
                    cursor = end;
                }
                PathSegment::Close => {
                    out.push_str("h\n");
                    cursor = subpath_start;
                }
            }
        }
        out
    }

    /// 导出完整 PDF 路径绘制算子：路径构造 + `paint` 收尾（`f`/`S`/`B`/`n`）。
    pub fn to_pdf_ops(&self, paint: Paint) -> String {
        let mut out = self.to_pdf_path_ops();
        out.push_str(paint.pdf_operator());
        out.push('\n');
        out
    }
}

/// 二次贝塞尔控制点到三次控制点的整数换算：`from + round(2/3 × (control − from))`。
fn quad_to_cubic_control(from: Point, control: Point) -> Point {
    let x = from.x.milli() as i64
        + div_round(2 * (control.x.milli() as i64 - from.x.milli() as i64), 3);
    let y = from.y.milli() as i64
        + div_round(2 * (control.y.milli() as i64 - from.y.milli() as i64), 3);
    Point {
        x: Length::from_milli(x as i32),
        y: Length::from_milli(y as i32),
    }
}
