// SPDX-License-Identifier: Apache-2.0
//! 字形轮廓：把字形变成路径指令（与输出格式无关的中间形式）。
//!
//! 同一份路径同时喂给 PDF / SVG / HTML（ADR-0011 第 1 层的"同源"要求）。
#![deny(missing_docs)]

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

/// 路径点（已是目标字号下的坐标，y 轴向上）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// x
    pub x: f32,
    /// y
    pub y: f32,
}

/// 一条路径指令。
#[derive(Debug, Clone, PartialEq)]
pub enum PathCmd {
    /// 移动到
    MoveTo(Point),
    /// 直线到
    LineTo(Point),
    /// 二次贝塞尔（控制点, 终点）
    QuadTo(Point, Point),
    /// 三次贝塞尔（控制点1, 控制点2, 终点）
    CurveTo(Point, Point, Point),
    /// 闭合子路径
    Close,
}

/// 收集轮廓的画笔。
#[derive(Default)]
pub struct PathPen {
    /// 已收集的指令
    pub cmds: Vec<PathCmd>,
}

impl OutlinePen for PathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.cmds.push(PathCmd::MoveTo(Point { x, y }));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.cmds.push(PathCmd::LineTo(Point { x, y }));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.cmds
            .push(PathCmd::QuadTo(Point { x: cx0, y: cy0 }, Point { x, y }));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.cmds.push(PathCmd::CurveTo(
            Point { x: cx0, y: cy0 },
            Point { x: cx1, y: cy1 },
            Point { x, y },
        ));
    }
    fn close(&mut self) {
        self.cmds.push(PathCmd::Close);
    }
}

/// 取某个字形在指定字号下的轮廓（坐标单位为 pt，y 向上，原点在基线左端）。
pub fn glyph_path(font: &FontRef<'_>, gid: skrifa::GlyphId, size_pt: f32) -> Vec<PathCmd> {
    let Some(glyph) = font.outline_glyphs().get(gid) else {
        return Vec::new();
    };
    let mut pen = PathPen::default();
    let settings = DrawSettings::unhinted(Size::new(size_pt), LocationRef::default());
    let _ = glyph.draw(settings, &mut pen);
    pen.cmds
}

/// 取字形宽度（pt）。
pub fn advance_pt(font: &FontRef<'_>, gid: skrifa::GlyphId, size_pt: f32) -> f32 {
    let m = font.metrics(Size::new(size_pt), LocationRef::default());
    let _ = m;
    let gm = font.glyph_metrics(Size::new(size_pt), LocationRef::default());
    gm.advance_width(gid).unwrap_or(0.0)
}

/// 字符 → 字形。
pub fn glyph_for(font: &FontRef<'_>, c: char) -> Option<skrifa::GlyphId> {
    font.charmap().map(c)
}

/// 把轮廓转成 SVG 的 `d` 属性。
pub fn to_svg_path(cmds: &[PathCmd]) -> String {
    let mut s = String::new();
    for c in cmds {
        match *c {
            PathCmd::MoveTo(p) => s.push_str(&format!("M{:.2} {:.2} ", p.x, p.y)),
            PathCmd::LineTo(p) => s.push_str(&format!("L{:.2} {:.2} ", p.x, p.y)),
            PathCmd::QuadTo(a, b) => {
                s.push_str(&format!("Q{:.2} {:.2} {:.2} {:.2} ", a.x, a.y, b.x, b.y))
            }
            PathCmd::CurveTo(a, b, d) => s.push_str(&format!(
                "C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} ",
                a.x, a.y, b.x, b.y, d.x, d.y
            )),
            PathCmd::Close => s.push_str("Z "),
        }
    }
    s.trim_end().to_string()
}

/// 把轮廓转成 PDF 内容流片段（PDF 的 y 轴向上，与轮廓一致，只需平移）。
///
/// `x`/`y` 是字形原点在页面上的位置（pt）。
pub fn to_pdf_ops(cmds: &[PathCmd], x: f32, y: f32, out: &mut String) {
    for c in cmds {
        match *c {
            PathCmd::MoveTo(p) => out.push_str(&format!("{:.2} {:.2} m ", x + p.x, y + p.y)),
            PathCmd::LineTo(p) => out.push_str(&format!("{:.2} {:.2} l ", x + p.x, y + p.y)),
            PathCmd::QuadTo(a, b) => {
                // PDF 只支持三次贝塞尔：二次转三次（控制点在 2/3 处）
                let (c1, c2) = quad_to_cubic(x, y, a.x, a.y, b.x, b.y);
                out.push_str(&format!(
                    "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c ",
                    c1.0,
                    c1.1,
                    c2.0,
                    c2.1,
                    b.x + x,
                    b.y + y
                ));
            }
            PathCmd::CurveTo(a, b, d) => out.push_str(&format!(
                "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c ",
                a.x + x,
                a.y + y,
                b.x + x,
                b.y + y,
                d.x + x,
                d.y + y
            )),
            PathCmd::Close => out.push_str("h "),
        }
    }
}

fn quad_to_cubic(ox: f32, oy: f32, cx: f32, cy: f32, ex: f32, ey: f32) -> ((f32, f32), (f32, f32)) {
    let c1 = (ox + 2.0 / 3.0 * (cx - ox), oy + 2.0 / 3.0 * (cy - oy));
    let c2 = (ex + 2.0 / 3.0 * (cx - ex), ey + 2.0 / 3.0 * (cy - ey));
    (c1, c2)
}
