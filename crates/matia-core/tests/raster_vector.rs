// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! CPU vector fill/stroke geometry and partial-render equivalence.

use matia_core::geom::Length;
use matia_core::layout::{LayoutResult, Page, PageItem, PageSetup, PageVector, VectorPaint};
use matia_core::outline::{PathCmd, Point};
use matia_core::page::Grid;
use matia_core::raster::{RasterImage, RasterRect, Renderer};

fn point(x: i32, y: i32) -> Point {
    Point {
        x: Length::from_pt(x),
        y: Length::from_pt(y),
    }
}

fn rectangle() -> Vec<PathCmd> {
    vec![
        PathCmd::MoveTo(point(0, 0)),
        PathCmd::LineTo(point(20, 0)),
        PathCmd::LineTo(point(20, 20)),
        PathCmd::LineTo(point(0, 20)),
        PathCmd::Close,
    ]
}

fn layout(path: Vec<PathCmd>, paint: VectorPaint, width: i32) -> LayoutResult {
    let mut setup = PageSetup::a4_default();
    setup.width = Length::from_pt(100);
    setup.height = Length::from_pt(100);
    setup.margin = Length::from_pt(10);
    LayoutResult {
        setup,
        pages: vec![Page {
            blocks: vec![],
            grid: Grid::new(Length::from_pt(5), Length::ZERO),
            items: vec![PageItem::Vector(PageVector {
                left: Length::from_pt(20),
                top: Length::from_pt(40),
                path,
                paint,
                stroke_width: Length::from_pt(width),
            })],
        }],
        glyph_count: 0,
    }
}

fn font() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    ))
    .expect("production raster font fixture")
}

fn pixel(image: &RasterImage, x: usize, y: usize) -> u8 {
    image.gray[y * image.width as usize + x]
}

#[test]
fn test_raster_vector_paint_modes_and_y_up() {
    let bytes = font();
    let renderer = Renderer::new(&bytes).expect("font");
    for mode in [
        VectorPaint::Fill,
        VectorPaint::Stroke,
        VectorPaint::FillStroke,
    ] {
        let image = renderer
            .rasterize(&layout(rectangle(), mode, 4), 0, 100, 100)
            .expect("raster");
        for y in 0..100 {
            for x in 0..100 {
                // page_point(20,40) = (30,50), local +y reaches up to y=30.
                let inside = (30..50).contains(&x) && (30..50).contains(&y);
                let outer = (28..52).contains(&x) && (28..52).contains(&y);
                let inner = (32..48).contains(&x) && (32..48).contains(&y);
                let ink = match mode {
                    VectorPaint::Fill => inside,
                    VectorPaint::Stroke => outer && !inner,
                    VectorPaint::FillStroke => outer,
                };
                assert_eq!(
                    pixel(&image, x, y),
                    if ink { 255 } else { 0 },
                    "{mode:?} ({x},{y})"
                );
            }
        }
    }
}

#[test]
fn test_raster_vector_open_stroke_has_butt_caps() {
    let bytes = font();
    let renderer = Renderer::new(&bytes).expect("font");
    let path = vec![PathCmd::MoveTo(point(0, 0)), PathCmd::LineTo(point(20, 0))];
    let image = renderer
        .rasterize(&layout(path.clone(), VectorPaint::Stroke, 4), 0, 100, 100)
        .expect("raster");
    assert_eq!(image.ink_pixels(0), 80);
    assert_eq!(pixel(&image, 29, 50), 0);
    assert_eq!(pixel(&image, 30, 50), 255);
    assert_eq!(pixel(&image, 49, 50), 255);
    assert_eq!(pixel(&image, 50, 50), 0);
    for width in [0, -4] {
        let image = renderer
            .rasterize(
                &layout(path.clone(), VectorPaint::Stroke, width),
                0,
                100,
                100,
            )
            .expect("raster");
        assert_eq!(image.ink_pixels(0), 0);
    }
}

#[test]
fn test_raster_vector_nonzero_hole_and_open_fill() {
    let bytes = font();
    let renderer = Renderer::new(&bytes).expect("font");
    let mut path = rectangle();
    path.extend([
        PathCmd::MoveTo(point(5, 5)),
        PathCmd::LineTo(point(5, 15)),
        PathCmd::LineTo(point(15, 15)),
        PathCmd::LineTo(point(15, 5)),
        // Filling implicitly closes open subpaths.
    ]);
    let image = renderer
        .rasterize(&layout(path, VectorPaint::Fill, 0), 0, 100, 100)
        .expect("raster");
    assert_eq!(image.ink_pixels(0), 300);
    assert_eq!(pixel(&image, 40, 40), 0);
    assert_eq!(pixel(&image, 31, 31), 255);
}

#[test]
fn test_raster_vector_clips_and_partial_equals_full() {
    let bytes = font();
    let renderer = Renderer::new(&bytes).expect("font");
    let path = vec![
        PathCmd::MoveTo(point(-100, -100)),
        PathCmd::QuadTo(point(0, 100), point(20, 20)),
        PathCmd::CurveTo(point(100, 80), point(100, -80), point(-100, -100)),
        PathCmd::Close,
    ];
    let res = layout(path, VectorPaint::FillStroke, 3);
    // Fractional scale and paper offset exercise clipping outside the paper.
    let full = renderer.rasterize(&res, 0, 157, 113).expect("full");
    assert!(full.ink_pixels(0) > 100);
    for y in 0..113 {
        for x in 0..22 {
            assert_eq!(pixel(&full, x, y), 0, "paper exterior");
            assert_eq!(pixel(&full, 156 - x, y), 0, "paper exterior");
        }
    }
    for rect in [
        RasterRect {
            x: 1,
            y: 1,
            width: 91,
            height: 74,
        },
        RasterRect {
            x: 41,
            y: 25,
            width: 78,
            height: 81,
        },
        RasterRect {
            x: 100,
            y: 2,
            width: 50,
            height: 40,
        },
    ] {
        let partial = renderer
            .rasterize_rect(&res, 0, 157, 113, rect)
            .expect("partial");
        for y in 0..rect.height as usize {
            for x in 0..rect.width as usize {
                assert_eq!(
                    pixel(&partial, x, y),
                    pixel(&full, rect.x as usize + x, rect.y as usize + y)
                );
            }
        }
    }
}
