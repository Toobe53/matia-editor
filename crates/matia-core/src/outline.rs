// SPDX-License-Identifier: Apache-2.0
//! 字形轮廓：把字形变成路径指令（与输出格式无关的中间形式）。
//!
//! **坐标一律 `Length`（1/1000pt 定点）**，与 ADR-0002 一致。
//! 浮点只出现在与 skrifa 交互的两个入口（`glyph_path`/`advance`），
//! 且进入本模块时立即量化，之后全程整数。
#![deny(missing_docs)]

use crate::geom::Length;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

/// 路径点（1/1000pt 定点，y 轴向上）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Point {
    /// x（1/1000pt）
    pub x: Length,
    /// y（1/1000pt）
    pub y: Length,
}

/// 一条路径指令。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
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

/// f32(pt) → 定点。**唯一**的浮点入定点通道。
#[inline]
fn q(pt: f32) -> Length {
    // pt * 1000 后四舍五入；NaN/Inf 归零（字体数据异常不应导致 panic）
    if pt.is_finite() {
        Length::from_milli((pt * 1000.0).round() as i32)
    } else {
        Length::ZERO
    }
}

/// 收集轮廓的画笔（内部用）。
#[derive(Default)]
pub struct PathPen {
    /// 已收集的指令
    pub cmds: Vec<PathCmd>,
}

impl OutlinePen for PathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.cmds.push(PathCmd::MoveTo(Point { x: q(x), y: q(y) }));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.cmds.push(PathCmd::LineTo(Point { x: q(x), y: q(y) }));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.cmds.push(PathCmd::QuadTo(
            Point {
                x: q(cx0),
                y: q(cy0),
            },
            Point { x: q(x), y: q(y) },
        ));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.cmds.push(PathCmd::CurveTo(
            Point {
                x: q(cx0),
                y: q(cy0),
            },
            Point {
                x: q(cx1),
                y: q(cy1),
            },
            Point { x: q(x), y: q(y) },
        ));
    }
    fn close(&mut self) {
        self.cmds.push(PathCmd::Close);
    }
}

/// 取某个字形在指定字号下的轮廓（坐标单位 1/1000pt，y 向上，原点在基线左端）。
pub fn glyph_path(font: &FontRef<'_>, gid: skrifa::GlyphId, size: Length) -> Vec<PathCmd> {
    let Some(glyph) = font.outline_glyphs().get(gid) else {
        return Vec::new();
    };
    let mut pen = PathPen::default();
    let settings =
        DrawSettings::unhinted(Size::new(size.to_pt_f64() as f32), LocationRef::default());
    let _ = glyph.draw(settings, &mut pen);
    pen.cmds
}

/// 取字形步进（定点）。
pub fn advance(font: &FontRef<'_>, gid: skrifa::GlyphId, size: Length) -> Length {
    let gm = font.glyph_metrics(Size::new(size.to_pt_f64() as f32), LocationRef::default());
    q(gm.advance_width(gid).unwrap_or(0.0))
}

/// 字符 → 字形。
pub fn glyph_for(font: &FontRef<'_>, c: char) -> Option<skrifa::GlyphId> {
    font.charmap().map(c)
}

/// 定点 → pt 字面量（三位小数，保留 1/1000pt 精度，**不得降到两位**）。
fn pt(v: Length) -> String {
    let milli = v.milli();
    // 必须按符号 + 绝对值拆：`milli/1000` 对 -969 得 0、`milli%1000` 得 -969，
    // 拼起来会把 -0.969 写成 0.969（y 轴镜像）。这是 12.5% 轮廓点被翻转的根因。
    let (sign, abs) = if milli < 0 {
        ("-", milli.unsigned_abs())
    } else {
        ("", milli as u32)
    };
    format!("{sign}{}.{:03}", abs / 1000, abs % 1000)
}

/// 把轮廓转成 SVG 的 `d` 属性。
pub fn to_svg_path(cmds: &[PathCmd]) -> String {
    let mut s = String::new();
    for c in cmds {
        match c {
            PathCmd::MoveTo(p) => {
                s.push_str(&format!("M{} {} ", pt(p.x), pt(p.y)));
            }
            PathCmd::LineTo(p) => {
                s.push_str(&format!("L{} {} ", pt(p.x), pt(p.y)));
            }
            PathCmd::QuadTo(a, b) => {
                s.push_str(&format!(
                    "Q{} {} {} {} ",
                    pt(a.x),
                    pt(a.y),
                    pt(b.x),
                    pt(b.y)
                ));
            }
            PathCmd::CurveTo(a, b, d) => {
                s.push_str(&format!(
                    "C{} {} {} {} {} {} ",
                    pt(a.x),
                    pt(a.y),
                    pt(b.x),
                    pt(b.y),
                    pt(d.x),
                    pt(d.y)
                ));
            }
            PathCmd::Close => s.push_str("Z "),
        }
    }
    s.trim_end().to_string()
}

/// 把轮廓转成 PDF 内容流片段（PDF 的 y 轴向上，与轮廓一致）。
///
/// `x`/`y` 是字形原点在页面上的位置（定点）。**全程整数相加**，只在写出时转 pt。
/// 二次曲线按 TeX/PostScript 标准换算为三次：C1 = P0 + ⅔(C−P0)，C2 = P2 + ⅔(C−P2)。
pub fn to_pdf_ops(cmds: &[PathCmd], x: Length, y: Length, out: &mut String) {
    let at = |p: Point| (x + p.x, y + p.y);
    let mut cur = Point {
        x: Length::ZERO,
        y: Length::ZERO,
    };
    let mut sub_start = cur;
    for c in cmds {
        match c {
            PathCmd::MoveTo(p) => {
                sub_start = *p;
                cur = *p;
                let (a, b) = at(*p);
                out.push_str(&format!("{} {} m ", pt(a), pt(b)));
            }
            PathCmd::LineTo(p) => {
                cur = *p;
                let (a, b) = at(*p);
                out.push_str(&format!("{} {} l ", pt(a), pt(b)));
            }
            PathCmd::QuadTo(cp, end) => {
                // 二次 → 三次：控制点各在 2/3 处（整数运算，i64 中间量防溢出）
                let lerp = |from: Point, to: Point| Point {
                    x: Length::from_milli(
                        (from.x.milli() as i64
                            + (to.x.milli() as i64 - from.x.milli() as i64) * 2 / 3)
                            as i32,
                    ),
                    y: Length::from_milli(
                        (from.y.milli() as i64
                            + (to.y.milli() as i64 - from.y.milli() as i64) * 2 / 3)
                            as i32,
                    ),
                };
                let c1 = lerp(cur, *cp);
                let c2 = lerp(*end, *cp);
                let (a0, a1) = at(c1);
                let (b0, b1) = at(c2);
                let (e0, e1) = at(*end);
                out.push_str(&format!(
                    "{} {} {} {} {} {} c ",
                    pt(a0),
                    pt(a1),
                    pt(b0),
                    pt(b1),
                    pt(e0),
                    pt(e1)
                ));
                cur = *end;
            }
            PathCmd::CurveTo(a, b, d) => {
                cur = *d;
                let (a0, a1) = at(*a);
                let (b0, b1) = at(*b);
                let (d0, d1) = at(*d);
                out.push_str(&format!(
                    "{} {} {} {} {} {} c ",
                    pt(a0),
                    pt(a1),
                    pt(b0),
                    pt(b1),
                    pt(d0),
                    pt(d1)
                ));
            }
            PathCmd::Close => {
                cur = sub_start;
                out.push_str("h ");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_outline_coordinates_are_fixed_point() {
        // 铁律：轮廓坐标必须是 1/1000pt 定点，不得回落浮点
        let cmds = vec![PathCmd::MoveTo(Point {
            x: Length::from_milli(12_345),
            y: Length::from_milli(-6_789),
        })];
        let svg = to_svg_path(&cmds);
        assert_eq!(svg, "M12.345 -6.789", "SVG 必须保留三位小数（1/1000pt）");
    }

    #[test]
    fn test_outline_pt_keeps_sign_below_one_pt() {
        // 回归：负坐标 < 1pt 时曾丢符号（-0.969 → 0.969），导致 12.5% 轮廓点 y 镜像
        assert_eq!(pt(Length::from_milli(-969)), "-0.969");
        assert_eq!(pt(Length::from_milli(-1)), "-0.001");
        assert_eq!(pt(Length::from_milli(-1000)), "-1.000");
        assert_eq!(pt(Length::from_milli(-6789)), "-6.789");
        assert_eq!(pt(Length::from_milli(0)), "0.000");
        assert_eq!(pt(Length::from_milli(969)), "0.969");
        assert_eq!(pt(Length::from_milli(i32::MIN)), "-2147483.648");
    }

    #[test]
    fn test_outline_quantization_roundtrip() {
        // f32(pt) → 定点：±1/1000pt 内可逆，且不会因 NaN/Inf 崩溃
        assert_eq!(q(10.5).milli(), 10_500);
        assert_eq!(q(0.000_49).milli(), 0);
        assert_eq!(q(f32::NAN).milli(), 0);
        assert_eq!(q(f32::INFINITY).milli(), 0);
    }

    #[test]
    fn test_outline_quad_to_cubic_is_correct() {
        // 二次 P0=(0,0) C=(30,30) P2=(60,0) →
        // C1 = P0 + ⅔(C−P0) = (20,20)；C2 = P2 + ⅔(C−P2) = (40,20)
        let cmds = vec![
            PathCmd::MoveTo(Point {
                x: Length::ZERO,
                y: Length::ZERO,
            }),
            PathCmd::QuadTo(
                Point {
                    x: Length::from_milli(30_000),
                    y: Length::from_milli(30_000),
                },
                Point {
                    x: Length::from_milli(60_000),
                    y: Length::ZERO,
                },
            ),
        ];
        let mut out = String::new();
        to_pdf_ops(&cmds, Length::ZERO, Length::ZERO, &mut out);
        assert!(
            out.contains("20.000 20.000 40.000 20.000 60.000 0.000 c"),
            "二次转三次控制点错误：{out}"
        );
    }

    #[test]
    fn test_outline_glyph_counter_not_filled() {
        // "回"字的轮廓必须包含两个子路径（外框 + 内圈），否则填充会糊死
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        let Ok(bytes) = std::fs::read(p) else {
            return; // 字体缺失时跳过
        };
        let font = FontRef::new(&bytes).expect("字体");
        let gid = glyph_for(&font, '回').expect("回 必须存在");
        let cmds = glyph_path(&font, gid, Length::from_milli(48_000));
        let moves = cmds
            .iter()
            .filter(|c| matches!(c, PathCmd::MoveTo(_)))
            .count();
        // 实测：思源宋体的"回"有 4 条轮廓（外框、内框各含正反两段）。
        // 字体由 sha256 钉死，所以这里写精确值；换字体要同步改。
        assert_eq!(moves, 4, "回 的轮廓数（实测 4）");
    }
}
