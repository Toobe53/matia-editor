// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! H-5：12 类参数化图形 → `matia-core::layout::PageItem::Vector` → SVG / PDF / HTML 三格式。
//!
//! 断言每个图形经 `Path::to_page_path()` 转成 core 路径后，在三种渲染器里都真实输出矢量
//! （SVG/HTML `<path class="vector"`、PDF 内容流路径算子），并把样例产物写到 `out/beta/k1d/`。

use std::fs;
use std::path::{Path as FsPath, PathBuf};

use matia_core::geom::Length;
use matia_core::layout::{LayoutResult, Page, PageItem, PageSetup, PageVector, VectorPaint};
use matia_core::page::Grid;
use matia_core::render::html::{self, Timeline};
use matia_core::render::{pdf, svg};
use matia_graphics::{shapes, Point};
use skrifa::FontRef;

fn milli(v: i32) -> Length {
    Length::from_milli(v)
}

fn pt(x: i32, y: i32) -> Point {
    Point {
        x: milli(x),
        y: milli(y),
    }
}

fn repo_root() -> PathBuf {
    FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn font_bytes() -> Option<Vec<u8>> {
    let bytes = fs::read(repo_root().join("assets/fonts/SourceHanSerifSC-Regular.otf")).ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

fn samples() -> Vec<(&'static str, PageVector)> {
    let vector = |path_cmds: Vec<matia_core::outline::PathCmd>, paint: VectorPaint| PageVector {
        left: milli(60_000),
        top: milli(80_000),
        path: path_cmds,
        paint,
        stroke_width: milli(1_500),
    };
    let p = |path: matia_graphics::Path| path.to_page_path();
    vec![
        (
            "circle",
            vector(
                p(shapes::circle(pt(0, 0), milli(20_000))),
                VectorPaint::Fill,
            ),
        ),
        (
            "ellipse",
            vector(
                p(shapes::ellipse(pt(0, 0), milli(24_000), milli(14_000))),
                VectorPaint::Fill,
            ),
        ),
        (
            "rect",
            vector(
                p(shapes::rect(
                    pt(-15_000, -10_000),
                    milli(30_000),
                    milli(20_000),
                )),
                VectorPaint::Fill,
            ),
        ),
        (
            "rounded_rect",
            vector(
                p(shapes::rounded_rect(
                    pt(-15_000, -10_000),
                    milli(30_000),
                    milli(20_000),
                    milli(4_000),
                )),
                VectorPaint::Stroke,
            ),
        ),
        (
            "polygon",
            vector(
                p(shapes::polygon(pt(0, 0), milli(18_000), 6)),
                VectorPaint::Fill,
            ),
        ),
        (
            "star",
            vector(
                p(shapes::star(pt(0, 0), milli(20_000), milli(9_000), 5)),
                VectorPaint::FillStroke,
            ),
        ),
        (
            "arrow",
            vector(
                p(shapes::arrow(
                    pt(-20_000, 0),
                    pt(20_000, 0),
                    milli(4_000),
                    milli(12_000),
                    milli(10_000),
                )),
                VectorPaint::Fill,
            ),
        ),
        (
            "callout",
            vector(
                p(shapes::callout(
                    pt(-22_000, -14_000),
                    pt(-12_000, 2_000),
                    milli(28_000),
                    milli(14_000),
                    milli(4_000),
                )),
                VectorPaint::Stroke,
            ),
        ),
        (
            "polyline",
            vector(
                p(shapes::polyline(&[
                    pt(-20_000, 0),
                    pt(-8_000, 10_000),
                    pt(4_000, -6_000),
                    pt(20_000, 8_000),
                ])),
                VectorPaint::Stroke,
            ),
        ),
        (
            "arc",
            vector(
                p(shapes::arc(pt(0, 0), milli(18_000), 0, 270)),
                VectorPaint::Stroke,
            ),
        ),
        (
            "bezier",
            vector(
                p(shapes::bezier(&[
                    pt(-20_000, -8_000),
                    pt(-10_000, 12_000),
                    pt(8_000, -12_000),
                    pt(20_000, 8_000),
                ])),
                VectorPaint::Stroke,
            ),
        ),
        (
            "composite",
            vector(
                p(shapes::composite(&[
                    shapes::rect(pt(-14_000, -10_000), milli(28_000), milli(20_000)),
                    shapes::circle(pt(0, 0), milli(7_000)),
                ])),
                VectorPaint::FillStroke,
            ),
        ),
    ]
}

fn layout_for(items: Vec<PageItem>) -> LayoutResult {
    LayoutResult {
        setup: PageSetup::a4_default(),
        pages: vec![Page {
            blocks: Vec::new(),
            grid: Grid::new(milli(5_000), Length::ZERO),
            items,
        }],
        glyph_count: 0,
    }
}

struct Rendered {
    svg: String,
    pdf: Vec<u8>,
    html: String,
}

fn render(res: &LayoutResult, font: &FontRef<'_>) -> Rendered {
    Rendered {
        svg: svg::page_to_svg(res, 0, font),
        pdf: pdf::layout_to_pdf(res, font),
        html: html::to_single_html("H-5 vector12", res, font, &Timeline::default()),
    }
}

fn write_artifacts(name: &str, r: &Rendered) {
    let dir = repo_root().join("out/beta/k1d");
    fs::create_dir_all(&dir).expect("创建 out/beta/k1d");
    fs::write(dir.join(format!("vector12-{name}.svg")), r.svg.as_bytes()).expect("写 svg");
    fs::write(dir.join(format!("vector12-{name}.pdf")), &r.pdf).expect("写 pdf");
    fs::write(dir.join(format!("vector12-{name}.html")), r.html.as_bytes()).expect("写 html");
}

#[test]
fn test_twelve_shapes_render_in_svg_pdf_html() {
    let Some(bytes) = font_bytes() else {
        eprintln!("跳过：缺少 assets/fonts/SourceHanSerifSC-Regular.otf");
        return;
    };
    let font = FontRef::new(&bytes).expect("解析 SourceHanSerifSC");
    let list = samples();
    assert_eq!(list.len(), 12, "必须覆盖 12 类参数化图形");

    let pdf_text = |pdf: &[u8]| String::from_utf8_lossy(pdf).into_owned();

    for (name, vector) in &list {
        assert!(
            !vector.path.is_empty(),
            "{name}: 12 类图形之一生成了空路径（构造参数非法）"
        );
        let res = layout_for(vec![PageItem::Vector(vector.clone())]);
        let r = render(&res, &font);
        assert!(
            r.svg.contains("<path class=\"vector\""),
            "{name}: SVG 缺少 <path class=\"vector\">"
        );
        assert!(
            r.svg.contains(" d=\"M") || r.svg.contains(" d=\"m"),
            "{name}: SVG 路径缺少 d 数据"
        );
        assert!(
            r.html.contains("<svg class=\"vectors\"") && r.html.contains("<path class=\"vector\""),
            "{name}: HTML 缺少内联矢量 overlay"
        );
        let text = pdf_text(&r.pdf);
        assert!(r.pdf.starts_with(b"%PDF-"), "{name}: PDF 头不对");
        assert!(
            text.contains(" cm ")
                && (text.contains("f Q") || text.contains("S Q") || text.contains("B Q")),
            "{name}: PDF 内容流缺少矢量路径算子"
        );
        write_artifacts(name, &r);
    }

    // 四形状共页组合样张：三类绘制方式（Fill / Stroke / FillStroke）同页，计数与算子齐全。
    let items: Vec<PageItem> = list
        .iter()
        .take(4)
        .map(|(_, v)| PageItem::Vector(v.clone()))
        .collect();
    let res = layout_for(items);
    let r = render(&res, &font);
    assert_eq!(
        r.svg.matches("<path class=\"vector\"").count(),
        4,
        "四形状共页：SVG 路径数"
    );
    assert_eq!(
        r.html.matches("<path class=\"vector\"").count(),
        4,
        "四形状共页：HTML 路径数"
    );
    let text = pdf_text(&r.pdf);
    assert!(
        text.contains("f Q") && text.contains("S Q"),
        "四形状共页：PDF 填充/描边算子都要在"
    );
    let dir = repo_root().join("out/beta/k1d");
    fs::create_dir_all(&dir).expect("创建 out/beta/k1d");
    fs::write(dir.join("vector12.svg"), r.svg.as_bytes()).expect("写总 svg");
    fs::write(dir.join("vector12.pdf"), &r.pdf).expect("写总 pdf");
    fs::write(dir.join("vector12.html"), r.html.as_bytes()).expect("写总 html");
}

#[test]
fn test_vector_page_point_contract() {
    let Some(bytes) = font_bytes() else {
        eprintln!("跳过：缺少字体");
        return;
    };
    let font = FontRef::new(&bytes).expect("解析字体");
    let list = samples();
    let (_, vector) = list.first().expect("至少 1 个样例");
    let res = layout_for(vec![PageItem::Vector(vector.clone())]);
    let r = render(&res, &font);
    // H3/R6：位置经 layout::page_point；A4 margin=25mm=70.866pt → (60+70.866, 80+70.866)pt。
    let (x, y) = matia_core::layout::page_point(&res, vector.left, vector.top);
    assert_eq!(
        (format!("{x:.3}"), format!("{y:.3}")),
        ("130.866".to_string(), "150.866".to_string())
    );
    assert!(r.svg.contains("translate(130.866 150.866)"));
    // 局部 y 向上 → SVG scale(1 -1) 翻转；PDF 内容流以 y-up cm 平移。
    assert!(r.svg.contains("scale(1 -1)"));
    let text = String::from_utf8_lossy(&r.pdf);
    assert!(
        text.contains("1 0 0 1 130.866 691.024 cm"),
        "PDF 原点 y=841.890-150.866=691.024"
    );
}
