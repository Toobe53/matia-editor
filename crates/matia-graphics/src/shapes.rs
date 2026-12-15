// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 12 类参数化图形构造器（全部定点整数，返回 [`Path`]）。
//!
//! 圆 / 椭圆 / 矩形 / 圆角矩形 / 多边形 / 星形 / 箭头 / 标注 / 折线 / 弧 /
//! 贝塞尔 / 组合。尺寸或参数非法时返回空路径（不 panic）；调用方按空路径处理即可。
//! 角度以度为单位，逆时针为正，y 轴向上。

use crate::math::{
    deg_to_micro, div_round, div_round_i128, isqrt, sin_cos_micro, FULL_TURN_MICRO, Q30,
};
use crate::path::{Path, PathSegment, Point};
use matia_core::geom::Length;

/// 圆的四次贝塞尔控制点比例：4/3 × (√2 − 1) ≈ 0.5522847。
const KAPPA_NUM: i64 = 5_522_847;
const KAPPA_DEN: i64 = 10_000_000;

fn clamp_i32(value: i64) -> i32 {
    value.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

fn pt(x: i64, y: i64) -> Point {
    Point {
        x: Length::from_milli(clamp_i32(x)),
        y: Length::from_milli(clamp_i32(y)),
    }
}

/// `value_milli × unit_micro / 1e6`（四舍五入）。
fn mul_micro(value_milli: i64, unit_micro: i64) -> i64 {
    div_round_i128(value_milli as i128 * unit_micro as i128, 1_000_000) as i64
}

/// `value_milli × unit_q30 / 2^30`（四舍五入）。
fn mul_q30(value_milli: i64, unit_q30: i64) -> i64 {
    div_round_i128(value_milli as i128 * unit_q30 as i128, Q30 as i128) as i64
}

fn closed_polygon(points: &[Point]) -> Path {
    if points.is_empty() {
        return Path::empty();
    }
    let mut segments = Vec::with_capacity(points.len() + 1);
    segments.push(PathSegment::MoveTo(points[0]));
    for &point in &points[1..] {
        segments.push(PathSegment::LineTo(point));
    }
    segments.push(PathSegment::Close);
    Path::from_segments(segments)
}

fn open_polyline(points: &[Point]) -> Path {
    if points.is_empty() {
        return Path::empty();
    }
    let mut segments = Vec::with_capacity(points.len());
    segments.push(PathSegment::MoveTo(points[0]));
    for &point in &points[1..] {
        segments.push(PathSegment::LineTo(point));
    }
    Path::from_segments(segments)
}

/// 圆：`center` 为圆心，`radius` 为半径（四次贝塞尔近似，逆时针）。
pub fn circle(center: Point, radius: Length) -> Path {
    ellipse(center, radius, radius)
}

/// 椭圆：`center` 为中心，`rx`/`ry` 为半轴；任一 ≤ 0 返回空路径。
pub fn ellipse(center: Point, rx: Length, ry: Length) -> Path {
    let rx_m = rx.milli() as i64;
    let ry_m = ry.milli() as i64;
    if rx_m <= 0 || ry_m <= 0 {
        return Path::empty();
    }
    let cx = center.x.milli() as i64;
    let cy = center.y.milli() as i64;
    let kx = div_round(rx_m * KAPPA_NUM, KAPPA_DEN);
    let ky = div_round(ry_m * KAPPA_NUM, KAPPA_DEN);
    Path::from_segments(vec![
        PathSegment::MoveTo(pt(cx + rx_m, cy)),
        PathSegment::CurveTo(
            pt(cx + rx_m, cy + ky),
            pt(cx + kx, cy + ry_m),
            pt(cx, cy + ry_m),
        ),
        PathSegment::CurveTo(
            pt(cx - kx, cy + ry_m),
            pt(cx - rx_m, cy + ky),
            pt(cx - rx_m, cy),
        ),
        PathSegment::CurveTo(
            pt(cx - rx_m, cy - ky),
            pt(cx - kx, cy - ry_m),
            pt(cx, cy - ry_m),
        ),
        PathSegment::CurveTo(
            pt(cx + kx, cy - ry_m),
            pt(cx + rx_m, cy - ky),
            pt(cx + rx_m, cy),
        ),
        PathSegment::Close,
    ])
}

/// 矩形：`origin` 为左下角，向右向上展开；宽或高 ≤ 0 返回空路径。
pub fn rect(origin: Point, width: Length, height: Length) -> Path {
    let w = width.milli() as i64;
    let h = height.milli() as i64;
    if w <= 0 || h <= 0 {
        return Path::empty();
    }
    let x = origin.x.milli() as i64;
    let y = origin.y.milli() as i64;
    closed_polygon(&[pt(x, y), pt(x + w, y), pt(x + w, y + h), pt(x, y + h)])
}

/// 圆角矩形：`radius` 会被夹到 `[0, min(宽, 高) / 2]`；半径 0 退化为直角矩形。
pub fn rounded_rect(origin: Point, width: Length, height: Length, radius: Length) -> Path {
    let w = width.milli() as i64;
    let h = height.milli() as i64;
    if w <= 0 || h <= 0 {
        return Path::empty();
    }
    let r = (radius.milli() as i64).clamp(0, w.min(h) / 2);
    if r == 0 {
        return rect(origin, width, height);
    }
    let x = origin.x.milli() as i64;
    let y = origin.y.milli() as i64;
    let k = div_round(r * KAPPA_NUM, KAPPA_DEN);
    Path::from_segments(vec![
        PathSegment::MoveTo(pt(x + r, y)),
        PathSegment::LineTo(pt(x + w - r, y)),
        PathSegment::CurveTo(pt(x + w - r + k, y), pt(x + w, y + r - k), pt(x + w, y + r)),
        PathSegment::LineTo(pt(x + w, y + h - r)),
        PathSegment::CurveTo(
            pt(x + w, y + h - r + k),
            pt(x + w - r + k, y + h),
            pt(x + w - r, y + h),
        ),
        PathSegment::LineTo(pt(x + r, y + h)),
        PathSegment::CurveTo(pt(x + r - k, y + h), pt(x, y + h - r + k), pt(x, y + h - r)),
        PathSegment::LineTo(pt(x, y + r)),
        PathSegment::CurveTo(pt(x, y + r - k), pt(x + r - k, y), pt(x + r, y)),
        PathSegment::Close,
    ])
}

/// 正多边形：`sides` 为边数（< 3 返回空路径），从正右方（0°）起逆时针排布。
pub fn polygon(center: Point, radius: Length, sides: u32) -> Path {
    let r = radius.milli() as i64;
    if r <= 0 || sides < 3 {
        return Path::empty();
    }
    let cx = center.x.milli() as i64;
    let cy = center.y.milli() as i64;
    let mut vertices = Vec::with_capacity(sides as usize);
    for i in 0..sides {
        let angle = div_round(i as i64 * FULL_TURN_MICRO, sides as i64);
        let (sin, cos) = sin_cos_micro(angle);
        vertices.push(pt(cx + mul_micro(r, cos), cy + mul_micro(r, sin)));
    }
    closed_polygon(&vertices)
}

/// 星形：`points` 个尖角（< 2 返回空路径），外半径 ≥ 内半径 > 0，从正上方起逆时针排布。
pub fn star(center: Point, outer_radius: Length, inner_radius: Length, points: u32) -> Path {
    let outer = outer_radius.milli() as i64;
    let inner = inner_radius.milli() as i64;
    if points < 2 || outer <= 0 || inner <= 0 || inner > outer {
        return Path::empty();
    }
    let cx = center.x.milli() as i64;
    let cy = center.y.milli() as i64;
    let total = points * 2;
    let start = FULL_TURN_MICRO / 4;
    let mut vertices = Vec::with_capacity(total as usize);
    for i in 0..total {
        let angle = start + div_round(i as i64 * FULL_TURN_MICRO, total as i64);
        let (sin, cos) = sin_cos_micro(angle);
        let radius = if i % 2 == 0 { outer } else { inner };
        vertices.push(pt(cx + mul_micro(radius, cos), cy + mul_micro(radius, sin)));
    }
    closed_polygon(&vertices)
}

/// 箭头：从 `from` 指向 `to`，`shaft_width` 为杆宽，`head_length` / `head_width` 为箭头长度与宽度。
///
/// `head_length` 超过总长时夹到总长；参数非法或 `from == to` 返回空路径。
pub fn arrow(
    from: Point,
    to: Point,
    shaft_width: Length,
    head_length: Length,
    head_width: Length,
) -> Path {
    let ax = from.x.milli() as i64;
    let ay = from.y.milli() as i64;
    let bx = to.x.milli() as i64;
    let by = to.y.milli() as i64;
    let shaft = shaft_width.milli() as i64;
    let head_len = head_length.milli() as i64;
    let head_w = head_width.milli() as i64;
    let dx = bx - ax;
    let dy = by - ay;
    let dist_sq = dx * dx + dy * dy;
    if dist_sq == 0 || shaft <= 0 || head_len <= 0 || head_w <= 0 {
        return Path::empty();
    }
    let dist = isqrt(dist_sq as u64) as i64;
    if dist == 0 {
        return Path::empty();
    }
    let ux = div_round_i128(dx as i128 * Q30 as i128, dist as i128) as i64;
    let uy = div_round_i128(dy as i128 * Q30 as i128, dist as i128) as i64;
    let perp_x = -uy;
    let perp_y = ux;
    let half_shaft = shaft / 2;
    let half_head = head_w / 2;
    let head = head_len.min(dist);
    let base_dist = dist - head;
    let base_x = ax + mul_q30(base_dist, ux);
    let base_y = ay + mul_q30(base_dist, uy);
    let vertices = [
        pt(
            ax + mul_q30(half_shaft, perp_x),
            ay + mul_q30(half_shaft, perp_y),
        ),
        pt(
            base_x + mul_q30(half_head, perp_x),
            base_y + mul_q30(half_head, perp_y),
        ),
        pt(bx, by),
        pt(
            base_x - mul_q30(half_head, perp_x),
            base_y - mul_q30(half_head, perp_y),
        ),
        pt(
            ax - mul_q30(half_shaft, perp_x),
            ay - mul_q30(half_shaft, perp_y),
        ),
    ];
    closed_polygon(&vertices)
}

/// 标注气泡：矩形框 `origin`/`width`/`height`，尾巴指向 `anchor`。
///
/// `anchor` 在框内（含边界）时退化为纯矩形；否则在最近的一边拉出三角形尾巴，
/// 尾巴底宽为 `tail_width`（夹到该边长度）。尺寸非法返回空路径。
pub fn callout(
    anchor: Point,
    box_origin: Point,
    width: Length,
    height: Length,
    tail_width: Length,
) -> Path {
    let x = box_origin.x.milli() as i64;
    let y = box_origin.y.milli() as i64;
    let w = width.milli() as i64;
    let h = height.milli() as i64;
    if w <= 0 || h <= 0 {
        return Path::empty();
    }
    let ax = anchor.x.milli() as i64;
    let ay = anchor.y.milli() as i64;
    let tail = tail_width.milli() as i64;
    if tail <= 0 || (ax > x && ax < x + w && ay > y && ay < y + h) {
        return rect(box_origin, width, height);
    }
    if ay <= y {
        let half = tail.min(w) / 2;
        let center = ax.clamp(x + half, x + w - half);
        return closed_polygon(&[
            pt(x, y),
            pt(center - half, y),
            pt(ax, ay),
            pt(center + half, y),
            pt(x + w, y),
            pt(x + w, y + h),
            pt(x, y + h),
        ]);
    }
    if ay >= y + h {
        let half = tail.min(w) / 2;
        let center = ax.clamp(x + half, x + w - half);
        return closed_polygon(&[
            pt(x, y),
            pt(x + w, y),
            pt(x + w, y + h),
            pt(center + half, y + h),
            pt(ax, ay),
            pt(center - half, y + h),
            pt(x, y + h),
        ]);
    }
    if ax <= x {
        let half = tail.min(h) / 2;
        let center = ay.clamp(y + half, y + h - half);
        return closed_polygon(&[
            pt(x, y),
            pt(x + w, y),
            pt(x + w, y + h),
            pt(x, y + h),
            pt(x, center + half),
            pt(ax, ay),
            pt(x, center - half),
        ]);
    }
    let half = tail.min(h) / 2;
    let center = ay.clamp(y + half, y + h - half);
    closed_polygon(&[
        pt(x, y),
        pt(x + w, y),
        pt(x + w, center - half),
        pt(ax, ay),
        pt(x + w, center + half),
        pt(x + w, y + h),
        pt(x, y + h),
    ])
}

/// 折线：按顺序连成开放折线（不闭合）；空点集返回空路径。
pub fn polyline(points: &[Point]) -> Path {
    open_polyline(points)
}

/// 圆弧：`center` 为圆心，`start_deg` 为起始角，`sweep_deg` 为扫过角度（夹到 ±360）。
///
/// 按 ≤ 90° 一段拆成三次贝塞尔；扫过 ±360 时闭合。半径为 0 或扫角为 0 返回空路径。
pub fn arc(center: Point, radius: Length, start_deg: i32, sweep_deg: i32) -> Path {
    let r = radius.milli() as i64;
    if r <= 0 {
        return Path::empty();
    }
    let sweep_deg = sweep_deg.clamp(-360, 360);
    if sweep_deg == 0 {
        return Path::empty();
    }
    let cx = center.x.milli() as i64;
    let cy = center.y.milli() as i64;
    let start = deg_to_micro(start_deg as i64);
    let sweep = deg_to_micro(sweep_deg as i64);
    let count = ((sweep_deg.abs() as i64) + 89) / 90;
    let count = count.max(1);
    let (sin0, cos0) = sin_cos_micro(start);
    let mut segments = Vec::with_capacity(count as usize + 2);
    segments.push(PathSegment::MoveTo(pt(
        cx + mul_micro(r, cos0),
        cy + mul_micro(r, sin0),
    )));
    let mut from_angle = start;
    for k in 1..=count {
        let to_angle = if k == count {
            start + sweep
        } else {
            start + div_round(sweep * k, count)
        };
        let theta = to_angle - from_angle;
        let (sin4, cos4) = sin_cos_micro(div_round(theta, 4));
        let handle = if cos4 == 0 {
            0
        } else {
            div_round_i128(4 * r as i128 * sin4 as i128, 3 * cos4 as i128) as i64
        };
        let (sin_a, cos_a) = sin_cos_micro(from_angle);
        let (sin_b, cos_b) = sin_cos_micro(to_angle);
        let p0x = cx + mul_micro(r, cos_a);
        let p0y = cy + mul_micro(r, sin_a);
        let p1x = cx + mul_micro(r, cos_b);
        let p1y = cy + mul_micro(r, sin_b);
        let c1x = p0x - mul_micro(handle, sin_a);
        let c1y = p0y + mul_micro(handle, cos_a);
        let c2x = p1x + mul_micro(handle, sin_b);
        let c2y = p1y - mul_micro(handle, cos_b);
        segments.push(PathSegment::CurveTo(
            pt(c1x, c1y),
            pt(c2x, c2y),
            pt(p1x, p1y),
        ));
        from_angle = to_angle;
    }
    if sweep_deg.abs() == 360 {
        segments.push(PathSegment::Close);
    }
    Path::from_segments(segments)
}

/// 贝塞尔曲线：2 点为直线、3 点为二次、4 点为三次；更多控制点按 16 段折线采样近似。
///
/// 控制点少于 2 个或超过 16 个返回空路径。
pub fn bezier(points: &[Point]) -> Path {
    match points.len() {
        0 | 1 => Path::empty(),
        2 => Path::from_segments(vec![
            PathSegment::MoveTo(points[0]),
            PathSegment::LineTo(points[1]),
        ]),
        3 => Path::from_segments(vec![
            PathSegment::MoveTo(points[0]),
            PathSegment::QuadTo(points[1], points[2]),
        ]),
        4 => Path::from_segments(vec![
            PathSegment::MoveTo(points[0]),
            PathSegment::CurveTo(points[1], points[2], points[3]),
        ]),
        n if n <= 16 => {
            const STEPS: i64 = 16;
            let mut segments = Vec::with_capacity(STEPS as usize + 1);
            segments.push(PathSegment::MoveTo(points[0]));
            for step in 1..=STEPS {
                segments.push(PathSegment::LineTo(evaluate_bezier(points, step, STEPS)));
            }
            Path::from_segments(segments)
        }
        _ => Path::empty(),
    }
}

/// 组合：把多条路径的子路径按顺序拼接成一条路径（每段保留各自的 `MoveTo` 起始）。
pub fn composite(parts: &[Path]) -> Path {
    let total: usize = parts.iter().map(|part| part.segments.len()).sum();
    let mut segments = Vec::with_capacity(total);
    for part in parts {
        segments.extend_from_slice(&part.segments);
    }
    Path::from_segments(segments)
}

fn binomial(n: usize, k: usize) -> i128 {
    let mut result = 1i128;
    let k = k.min(n - k);
    for i in 0..k {
        result = result * (n - i) as i128 / (i as i128 + 1);
    }
    result
}

/// 用 Bernstein 多项式在 `step / steps` 处求任意阶贝塞尔曲线上的点（整数定点）。
fn evaluate_bezier(points: &[Point], step: i64, steps: i64) -> Point {
    let degree = points.len() - 1;
    let t = step as i128;
    let mt = (steps - step) as i128;
    let mut denominator = 1i128;
    for _ in 0..degree {
        denominator *= steps as i128;
    }
    let mut x = 0i128;
    let mut y = 0i128;
    for (k, point) in points.iter().enumerate() {
        let mut weight = binomial(degree, k);
        for _ in 0..(degree - k) {
            weight *= mt;
        }
        for _ in 0..k {
            weight *= t;
        }
        x += weight * point.x.milli() as i128;
        y += weight * point.y.milli() as i128;
    }
    pt(
        div_round_i128(x, denominator) as i64,
        div_round_i128(y, denominator) as i64,
    )
}
