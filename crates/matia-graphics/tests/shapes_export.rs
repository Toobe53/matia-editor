// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! H-2 (K1-c) 验收测试：12 类参数化图形、SVG/PDF 导出、边界框、吸附、命中测试。

use matia_core::geom::Length;
use matia_core::outline::{PathCmd, Point as OutlinePoint};
use matia_graphics::shapes::{
    arc, arrow, bezier, callout, circle, composite, ellipse, polygon, polyline, rect, rounded_rect,
    star,
};
use matia_graphics::{format_length, Paint, Path, PathSegment, Point, Rect, SnapGrid, SnapGuides};

fn p(x_milli: i32, y_milli: i32) -> Point {
    Point {
        x: Length::from_milli(x_milli),
        y: Length::from_milli(y_milli),
    }
}

fn outline(x_milli: i32, y_milli: i32) -> OutlinePoint {
    OutlinePoint {
        x: Length::from_milli(x_milli),
        y: Length::from_milli(y_milli),
    }
}

#[test]
fn rect_exports_svg_pdf_and_bounds() {
    let path = rect(p(0, 0), Length::from_pt(100), Length::from_pt(50));
    assert_eq!(path.len(), 5);
    assert_eq!(path.to_svg_d(), "M0 0 L100 0 L100 50 L0 50 Z");
    assert_eq!(
        path.to_pdf_path_ops(),
        "0 0 m\n100 0 l\n100 50 l\n0 50 l\nh\n"
    );
    assert_eq!(
        path.to_pdf_ops(Paint::Fill),
        format!("{}f\n", path.to_pdf_path_ops())
    );
    let bounds = path.bounds().expect("rect has bounds");
    assert_eq!(bounds.min, p(0, 0));
    assert_eq!(bounds.max, p(100_000, 50_000));
    assert!(path.hit_test_fill(p(50_000, 25_000)));
    assert!(!path.hit_test_fill(p(100_001, 25_000)));
}

#[test]
fn circle_is_four_cubic_beziers_with_exact_cardinal_bounds() {
    let path = circle(p(100_000, 100_000), Length::from_pt(50));
    assert_eq!(path.len(), 6);
    let bounds = path.bounds().expect("circle has bounds");
    assert_eq!(bounds.min, p(50_000, 50_000));
    assert_eq!(bounds.max, p(150_000, 150_000));
    let svg = path.to_svg_d();
    assert!(svg.starts_with("M150 100 C150 127.614"), "svg = {svg}");
    assert!(svg.ends_with(" Z"), "svg = {svg}");
    assert!(
        svg.contains("C127.614 150 100 150") || svg.contains("127.614 150 100 150 C"),
        "svg = {svg}"
    );
    assert!(circle(p(0, 0), Length::from_milli(0)).is_empty());
}

#[test]
fn ellipse_bounds_and_invalid() {
    let path = ellipse(p(1_000, 2_000), Length::from_pt(40), Length::from_pt(20));
    assert_eq!(path.len(), 6);
    let bounds = path.bounds().expect("ellipse has bounds");
    assert_eq!(bounds.min, p(1_000 - 40_000, 2_000 - 20_000));
    assert_eq!(bounds.max, p(1_000 + 40_000, 2_000 + 20_000));
    assert!(ellipse(p(0, 0), Length::from_milli(-1), Length::from_pt(10)).is_empty());
}

#[test]
fn rounded_rect_curves_and_clamping() {
    let path = rounded_rect(
        p(0, 0),
        Length::from_pt(100),
        Length::from_pt(50),
        Length::from_pt(10),
    );
    assert_eq!(path.len(), 10);
    let bounds = path.bounds().expect("rounded rect has bounds");
    assert_eq!(bounds.min, p(0, 0));
    assert_eq!(bounds.max, p(100_000, 50_000));
    // 半径夹到 min(宽, 高) / 2 = 25pt。
    let clamped = rounded_rect(
        p(0, 0),
        Length::from_pt(100),
        Length::from_pt(50),
        Length::from_pt(30),
    );
    let max_radius = rounded_rect(
        p(0, 0),
        Length::from_pt(100),
        Length::from_pt(50),
        Length::from_pt(25),
    );
    assert_eq!(clamped, max_radius);
    // 半径 0 退化为直角矩形。
    assert_eq!(
        rounded_rect(
            p(0, 0),
            Length::from_pt(100),
            Length::from_pt(50),
            Length::ZERO
        ),
        rect(p(0, 0), Length::from_pt(100), Length::from_pt(50))
    );
}

#[test]
fn polygon_square_and_invalid() {
    let path = polygon(p(0, 0), Length::from_pt(10), 4);
    assert_eq!(path.len(), 5);
    assert_eq!(
        path.segments_for_test(),
        vec![
            PathSegment::MoveTo(p(10_000, 0)),
            PathSegment::LineTo(p(0, 10_000)),
            PathSegment::LineTo(p(-10_000, 0)),
            PathSegment::LineTo(p(0, -10_000)),
            PathSegment::Close,
        ]
    );
    let bounds = path.bounds().expect("polygon has bounds");
    assert_eq!(bounds.min, p(-10_000, -10_000));
    assert_eq!(bounds.max, p(10_000, 10_000));
    assert!(polygon(p(0, 0), Length::from_pt(10), 2).is_empty());
}

#[test]
fn star_alternates_outer_inner_vertices() {
    let path = star(p(0, 0), Length::from_pt(10), Length::from_pt(4), 5);
    assert_eq!(path.len(), 11);
    let bounds = path.bounds().expect("star has bounds");
    assert_eq!(bounds.max.y.milli(), 10_000);
    // 5 角星最下方是 234° / 306° 的两个外顶点：-10pt × sin54° ≈ -8090。
    assert!(
        (bounds.min.y.milli() + 8_090).abs() <= 3,
        "min.y = {}",
        bounds.min.y.milli()
    );
    assert!(bounds.max.x.milli() > 9_400 && bounds.max.x.milli() < 9_600);
    assert!((bounds.min.x.milli() + bounds.max.x.milli()).abs() <= 2);
    assert!(star(p(0, 0), Length::from_pt(10), Length::from_pt(4), 1).is_empty());
    assert!(star(p(0, 0), Length::from_pt(4), Length::from_pt(10), 3).is_empty());
}

#[test]
fn arrow_vertices_along_axis() {
    let path = arrow(
        p(0, 0),
        p(100_000, 0),
        Length::from_pt(10),
        Length::from_pt(20),
        Length::from_pt(20),
    );
    assert_eq!(path.len(), 6);
    assert_eq!(
        path.segments_for_test(),
        vec![
            PathSegment::MoveTo(p(0, 5_000)),
            PathSegment::LineTo(p(80_000, 10_000)),
            PathSegment::LineTo(p(100_000, 0)),
            PathSegment::LineTo(p(80_000, -10_000)),
            PathSegment::LineTo(p(0, -5_000)),
            PathSegment::Close,
        ]
    );
    let bounds = path.bounds().expect("arrow has bounds");
    assert_eq!(bounds.min.x.milli(), 0);
    assert_eq!(bounds.max.x.milli(), 100_000);
    assert_eq!(bounds.max.y.milli(), 10_000);
    assert_eq!(bounds.min.y.milli(), -10_000);
    assert!(arrow(
        p(0, 0),
        p(0, 0),
        Length::from_pt(10),
        Length::from_pt(20),
        Length::from_pt(20)
    )
    .is_empty());
}

#[test]
fn callout_inside_and_outside() {
    let box_origin = p(0, 0);
    let width = Length::from_pt(100);
    let height = Length::from_pt(50);
    let tail = Length::from_pt(20);
    let inside = callout(p(10_000, 10_000), box_origin, width, height, tail);
    assert_eq!(inside, rect(box_origin, width, height));
    let below = callout(p(50_000, -20_000), box_origin, width, height, tail);
    assert_eq!(below.len(), 8);
    let bounds = below.bounds().expect("callout has bounds");
    assert_eq!(bounds.min, p(0, -20_000));
    assert_eq!(bounds.max, p(100_000, 50_000));
    assert!(below.hit_test_fill(p(50_000, -10_000)));
}

#[test]
fn polyline_is_open() {
    let path = polyline(&[p(0, 0), p(10_000, 0), p(10_000, 10_000)]);
    assert_eq!(path.len(), 3);
    assert_eq!(path.to_svg_d(), "M0 0 L10 0 L10 10");
    let bounds = path.bounds().expect("polyline has bounds");
    assert_eq!(bounds.min, p(0, 0));
    assert_eq!(bounds.max, p(10_000, 10_000));
    assert!(polyline(&[]).is_empty());
}

#[test]
fn arc_quarter_and_full_circle() {
    let quarter = arc(p(0, 0), Length::from_pt(100), 0, 90);
    assert_eq!(quarter.len(), 2);
    let PathSegment::MoveTo(start) = quarter.segments_for_test()[0] else {
        panic!("arc must start with MoveTo");
    };
    assert_eq!(start, p(100_000, 0));
    let PathSegment::CurveTo(_, _, end) = quarter.segments_for_test()[1] else {
        panic!("arc must continue with CurveTo");
    };
    assert!((end.x.milli()).abs() <= 400, "end.x = {}", end.x.milli());
    assert!(
        (end.y.milli() - 100_000).abs() <= 400,
        "end.y = {}",
        end.y.milli()
    );
    let bounds = quarter.bounds().expect("arc has bounds");
    assert!(bounds.max.x.milli() - 100_000 <= 400);
    assert!(bounds.max.y.milli() - 100_000 <= 400);
    let full = arc(p(0, 0), Length::from_pt(100), 0, 360);
    assert_eq!(full.len(), 6);
    assert_eq!(full.segments_for_test().last(), Some(&PathSegment::Close));
    assert!(arc(p(0, 0), Length::from_pt(100), 0, 0).is_empty());
}

#[test]
fn bezier_variants() {
    let line = bezier(&[p(0, 0), p(10_000, 0)]);
    assert_eq!(
        line.segments_for_test(),
        vec![
            PathSegment::MoveTo(p(0, 0)),
            PathSegment::LineTo(p(10_000, 0))
        ]
    );
    let quad = bezier(&[p(0, 0), p(5_000, 10_000), p(10_000, 0)]);
    assert_eq!(quad.len(), 2);
    assert!(matches!(
        quad.segments_for_test()[1],
        PathSegment::QuadTo(_, _)
    ));
    let cubic = bezier(&[p(0, 0), p(2_000, 10_000), p(8_000, 10_000), p(10_000, 0)]);
    assert_eq!(cubic.len(), 2);
    assert!(matches!(
        cubic.segments_for_test()[1],
        PathSegment::CurveTo(_, _, _)
    ));
    let sampled = bezier(&[
        p(0, 0),
        p(25_000, 0),
        p(25_000, 25_000),
        p(0, 25_000),
        p(0, 0),
    ]);
    assert_eq!(sampled.len(), 17);
    let bounds = sampled.bounds().expect("bezier has bounds");
    assert_eq!(bounds.min, p(0, 0));
    assert!(bounds.max.x.milli() <= 25_000 && bounds.max.x.milli() > 0);
    assert!(bounds.max.y.milli() <= 25_000 && bounds.max.y.milli() > 0);
    assert!(bezier(&[]).is_empty());
    assert!(bezier(&[p(0, 0)]).is_empty());
    let too_many: Vec<Point> = (0..17).map(|i| p(i * 1_000, 0)).collect();
    assert!(bezier(&too_many).is_empty());
}

#[test]
fn composite_even_odd_fill_and_stroke_hit_test() {
    let outer = rect(p(0, 0), Length::from_pt(100), Length::from_pt(100));
    let inner = rect(p(25_000, 25_000), Length::from_pt(50), Length::from_pt(50));
    let path = composite(&[outer, inner]);
    assert_eq!(path.len(), 10);
    // 奇偶规则：内孔中心在外面一次 + 里面一次 → 外部。
    assert!(!path.hit_test_fill(p(50_000, 50_000)));
    assert!(path.hit_test_fill(p(10_000, 10_000)));
    assert!(!path.hit_test_fill(p(200_000, 0)));
    // 描边命中：容差 1pt，距左边界 0.5pt 命中，2pt 不命中。
    assert!(path.hit_test_stroke(p(0, 50_000), Length::from_pt(1)));
    assert!(path.hit_test_stroke(p(-500, 50_000), Length::from_pt(1)));
    assert!(!path.hit_test_stroke(p(-2_000, 50_000), Length::from_pt(1)));
    assert!(!path.hit_test_stroke(p(0, 50_000), Length::from_milli(-1)));
    assert!(!path.hit_test_stroke(p(50_000, 50_000), Length::from_pt(1)));
}

#[test]
fn format_length_and_paint_operators() {
    assert_eq!(format_length(Length::from_milli(0)), "0");
    assert_eq!(format_length(Length::from_pt(1)), "1");
    assert_eq!(format_length(Length::from_milli(-500)), "-0.5");
    assert_eq!(format_length(Length::from_milli(1_500)), "1.5");
    assert_eq!(format_length(Length::from_milli(1)), "0.001");
    assert_eq!(format_length(Length::from_milli(-1_234)), "-1.234");
    assert_eq!(format_length(Length::from_milli(1_200)), "1.2");
    assert_eq!(Paint::Fill.pdf_operator(), "f");
    assert_eq!(Paint::Stroke.pdf_operator(), "S");
    assert_eq!(Paint::FillStroke.pdf_operator(), "B");
    assert_eq!(Paint::None.pdf_operator(), "n");
}

#[test]
fn svg_and_pdf_curves_and_close() {
    let path = Path::from_path_cmds(&[
        PathCmd::MoveTo(outline(0, 0)),
        PathCmd::LineTo(outline(10_000, 0)),
        PathCmd::QuadTo(outline(50_000, 100_000), outline(100_000, 0)),
        PathCmd::CurveTo(outline(0, 0), outline(2_000, 3_000), outline(4_000, 5_000)),
        PathCmd::Close,
    ])
    .expect("valid path");
    assert_eq!(path.to_svg_d(), "M0 0 L10 0 Q50 100 100 0 C0 0 2 3 4 5 Z");
    assert_eq!(
        path.to_pdf_path_ops(),
        "0 0 m\n10 0 l\n36.667 66.667 66.667 66.667 100 0 c\n0 0 2 3 4 5 c\nh\n"
    );
    assert_eq!(
        path.to_pdf_ops(Paint::FillStroke),
        format!("{}B\n", path.to_pdf_path_ops())
    );
    assert!(Path::empty().to_svg_d().is_empty());
    assert!(Path::empty().to_pdf_path_ops().is_empty());
}

#[test]
fn snap_grid_and_guides() {
    let grid = SnapGrid::new(Length::from_pt(10));
    assert_eq!(grid.snap_point(p(12_000, 28_000)), p(10_000, 30_000));
    assert_eq!(grid.snap_point(p(15_000, -12_000)), p(20_000, -10_000));
    assert_eq!(
        grid.snap_length(Length::from_milli(14_000)),
        Length::from_pt(10)
    );
    let identity = SnapGrid::new(Length::ZERO);
    assert_eq!(identity.snap_point(p(12_345, -6_789)), p(12_345, -6_789));

    let guides = SnapGuides {
        xs: vec![Length::from_pt(10), Length::from_pt(30)],
        ys: vec![Length::from_milli(-5_000)],
        tolerance: Length::from_pt(2),
    };
    assert_eq!(guides.snap_point(p(12_000, -6_000)), p(10_000, -5_000));
    assert_eq!(guides.snap_point(p(12_001, -2_500)), p(12_001, -2_500));
    let tie = SnapGuides {
        xs: vec![Length::from_pt(10), Length::from_pt(14)],
        ys: vec![],
        tolerance: Length::from_pt(5),
    };
    // 等距时取较小参考线，保证确定性。
    assert_eq!(tie.snap_point(p(12_000, 7_000)), p(10_000, 7_000));
}

#[test]
fn rect_geometry_helpers() {
    let rect = Rect::new(p(100_000, 0), p(0, 50_000));
    assert_eq!(rect.min, p(0, 0));
    assert_eq!(rect.max, p(100_000, 50_000));
    assert_eq!(rect.width(), Length::from_pt(100));
    assert_eq!(rect.height(), Length::from_pt(50));
    assert_eq!(rect.center(), p(50_000, 25_000));
    assert!(rect.contains(p(0, 0)));
    assert!(rect.contains(p(100_000, 50_000)));
    assert!(!rect.contains(p(100_001, 0)));
    let other = Rect::new(p(100_000, 50_000), p(200_000, 80_000));
    assert!(rect.intersects(&other));
    assert!(!rect.intersects(&Rect::new(p(100_001, 0), p(200_000, 1))));
    let expanded = rect.expand(Length::from_pt(5));
    assert_eq!(expanded.min, p(-5_000, -5_000));
    assert_eq!(expanded.max, p(105_000, 55_000));
    let collapsed = rect.expand(Length::from_pt(-60));
    assert_eq!(collapsed.min, collapsed.max);
    let union = rect.union(&other);
    assert_eq!(union.min, p(0, 0));
    assert_eq!(union.max, p(200_000, 80_000));
    assert_eq!(Rect::from_points(&[]), None);
    assert_eq!(
        Rect::from_points(&[p(1, 2), p(-3, 8)]),
        Some(Rect::new(p(-3, 2), p(1, 8)))
    );
}

#[test]
fn curves_bounds_and_stroke_on_arc() {
    let full_circle = circle(p(0, 0), Length::from_pt(10));
    let bounds = full_circle.bounds().expect("circle bounds");
    assert_eq!(bounds.width(), Length::from_pt(20));
    assert_eq!(bounds.height(), Length::from_pt(20));
    // 圆上一点在描边容差内；圆心不在描边上。
    assert!(full_circle.hit_test_stroke(p(10_000, 0), Length::from_milli(500)));
    assert!(full_circle.hit_test_stroke(p(0, 10_000), Length::from_milli(500)));
    assert!(!full_circle.hit_test_stroke(p(0, 0), Length::from_pt(1)));
    assert!(full_circle.hit_test_fill(p(0, 0)));
    assert!(!full_circle.hit_test_fill(p(11_000, 0)));
}

/// 读取路径段（用于逐段断言）。
trait SegmentsForTest {
    fn segments_for_test(&self) -> Vec<PathSegment>;
}

impl SegmentsForTest for Path {
    fn segments_for_test(&self) -> Vec<PathSegment> {
        let svg = self.to_svg_d();
        let mut segments = Vec::new();
        let mut tokens: Vec<&str> = Vec::new();
        for token in svg.split_whitespace() {
            if token.len() > 1 && token.as_bytes()[0].is_ascii_alphabetic() {
                tokens.push(&token[..1]);
                tokens.push(&token[1..]);
            } else {
                tokens.push(token);
            }
        }
        let mut tokens = tokens.into_iter();
        while let Some(token) = tokens.next() {
            match token {
                "M" | "L" => {
                    let x = parse_pt(tokens.next().expect("x"));
                    let y = parse_pt(tokens.next().expect("y"));
                    let point = Point { x, y };
                    segments.push(if token == "M" {
                        PathSegment::MoveTo(point)
                    } else {
                        PathSegment::LineTo(point)
                    });
                }
                "Q" => {
                    let c = Point {
                        x: parse_pt(tokens.next().expect("cx")),
                        y: parse_pt(tokens.next().expect("cy")),
                    };
                    let end = Point {
                        x: parse_pt(tokens.next().expect("x")),
                        y: parse_pt(tokens.next().expect("y")),
                    };
                    segments.push(PathSegment::QuadTo(c, end));
                }
                "C" => {
                    let c1 = Point {
                        x: parse_pt(tokens.next().expect("c1x")),
                        y: parse_pt(tokens.next().expect("c1y")),
                    };
                    let c2 = Point {
                        x: parse_pt(tokens.next().expect("c2x")),
                        y: parse_pt(tokens.next().expect("c2y")),
                    };
                    let end = Point {
                        x: parse_pt(tokens.next().expect("x")),
                        y: parse_pt(tokens.next().expect("y")),
                    };
                    segments.push(PathSegment::CurveTo(c1, c2, end));
                }
                "Z" => segments.push(PathSegment::Close),
                other => panic!("unexpected token: {other}"),
            }
        }
        segments
    }
}

fn parse_pt(text: &str) -> Length {
    let negative = text.starts_with('-');
    let text = text.trim_start_matches('-');
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, frac),
        None => (text, ""),
    };
    let mut milli: i64 = whole.parse::<i64>().expect("whole part") * 1_000;
    let frac_digits = frac.as_bytes();
    let mut scale = 100i64;
    for digit in frac_digits {
        milli += (digit - b'0') as i64 * scale;
        scale /= 10;
    }
    if negative {
        milli = -milli;
    }
    Length::from_milli(milli as i32)
}
