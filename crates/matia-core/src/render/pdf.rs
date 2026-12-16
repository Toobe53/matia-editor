// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 多页 PDF 写出：**Type3 字形程序**（同一 (gid, 字号) 的轮廓只画一次）+ 可见文本层 + Flate 压缩。
//!
//! ## 三种体积/耗时病灶与对应修法（TD-21 / 引擎能力规格 §4.2 级 1+级 2）
//!
//! | 病灶 | 旧做法 | 现在 |
//! |---|---|---|
//! | 同一字形画 8.43 次 | 每个实例内联一遍 `m/l/c` 路径（内容流 1.8 MB/页）| 轮廓进 Type3 `/CharProcs`，按 **(gid, 字号)** 去重，页面流只剩 `TJ` 定位 |
//! | 内容流未压缩 | 明文，`grep -c FlateDecode == 0` | 页面流 + CharProc 流都加 `/Filter /FlateDecode`（自研 fixed-Huffman DEFLATE，0 新依赖）|
//! | 字形重复计算 | 每个实例调一次 `outline::glyph_path` | 每个 (gid, 字号) 调一次（8.43× → 1×）|
//!
//! ## 为什么去重键是 (gid, 字号) 而不是 gid
//!
//! `skrifa` 的轮廓坐标在**采样字号**下被量化到 1/64pt（F26Dot6）。同一字形在 10.5pt
//! 与 18pt 下采样得到的是**两个不同**的近似轮廓。若合并成一个 em 空间轮廓，渲染结果会
//! 与旧版差最多 1/128pt（≈0.033px@300dpi）——肉眼无感，但 `tools/pixel-diff.py` 会
//! 把成片抗锯齿边缘算成差异（实测 0.59% > 0.1% 阈值）。
//! 按 (gid, 字号) 去重则**逐点复现**旧版几何（实测最大坐标差 1e-4pt），视觉逐像素相同；
//! 而 4848 个实例仍只落到 ~590 份轮廓（样张只有 2 个字号）。
//!
//! ## 关键不变量（改动时必须同时成立）
//!
//! 1. **文本层保真**：字形仍由 `TJ` + Type3 `/ToUnicode` 承载，一个字形实例一个码位。
//!    这里只是把文本层从"不可见（`3 Tr`）"改成"可见"，**没有**新增/删除任何字形。
//! 2. **字形位置不变**：`TJ` 的位移量写成**实数**（`-0.375`），不是整数。
//!    整数只有 1/1000 em 的粒度（10.5pt 下 = 0.0105pt），会把每个字形原点吸附到
//!    0.01pt 的格子上；实数把定位误差压到 1e-6 em（≈1e-5pt）。
//! 3. **位移量用前一个字的宽度**：渲染器画完一个字后按**这个字**的 `/Widths` 前进，
//!    用当前字的宽度算出来的位移会让整行错位（中文全是 1000 时看不出来，一进拉丁字母就崩）。
//!
//! ## 印刷级页面框与书签（B-09 / TD-19，T-005）
//!
//! - 每个页对象写 `/TrimBox`（成品裁切框）。今天成品尺寸 == 页面尺寸，所以值与
//!   `/MediaBox` 逐值相同，但**语义是两件事**，不能省：印厂按 `/TrimBox` 裁切。
//! - 有标题时写 `/Outlines` 书签树（深度 == `Heading1/2/3` 层级，`/Dest` 指向标题
//!   首次出现页），并在 `/Catalog` 挂 `/PageMode /UseOutlines`。
//! - `/BleedBox`（出血框，R-07）由 `ExportOpts.bleed` 控制：`Some(x)` 时两条页对象路径
//!   （Type0 生产路径与 Type3 兜底路径）都写 `/BleedBox [-x -x w+x h+x]`；默认 `None`
//!   不写，产物与改前**逐字节相同**。产品值 3mm = `Length::from_mm(3)`（精确 8504 毫 pt）。
//!
//! ## 图像通道（T-075 / R-11 渲染通道 v1）
//!
//! 每条 `PageItem::Image` 写成：
//! 1. 文档级去重的 image XObject（`/Subtype /Image /ColorSpace /DeviceRGB
//!    /BitsPerComponent 8`，RGB 数据用本文件既有的自研 zlib 压缩）；
//! 2. 页内容流里一条 `q {w} 0 0 {h} {x} {y} cm /ImN Do Q`（ImageMatrix 精确映射页内
//!    矩形，坐标只经 `layout::page_point` 与 `to_pdf_space`）；
//! 3. 页资源字典 `/XObject << /ImN … >>`（**没有图的页不写这个子句**，页对象字节因此
//!    与改前逐字节相同）。
//!
//! 两条页对象路径（Type0 主路径与 Type3 兜底）共用同一套 `image_channel` /
//! `image_content_stream` / `write_image_xobject` 实现：纯图文档（无字形）由 Type0
//! 的 `pairs.is_empty()` 让路给 Type3，兜底路径同样画图（`tests/image_pipeline.rs::
//! test_image_xobject_emitted` 两条路径都断言了同一份 ImageMatrix）。
//! **已知缺口（v1 明确记录）**：不写 `/SMask`，alpha 通道丢弃（PNG 半透明像素按不透明
//! 合成）；`/Interpolate` 不写。这不影响"三格式像素同源"——同一份 RGBA 在 PDF 里是
//! 去 alpha 的 RGB，在 SVG/HTML 里是完整 RGBA PNG。
//!
//! 风格：核心非测试代码禁用 `unwrap` / `expect` / 宏式崩溃 / 标准输出打印（开发规范 §3/§4，G2b R2），
//! `render/` 内除 `to_pdf_space` 外禁止自己写 y 翻转（G2b R6）。
#![allow(clippy::doc_markdown)] // 文档里大量 `CharProc`/`TJ`/`gid` 属于 PDF 术语，不逐一双反引号

use crate::geom::Length;
use crate::layout::{Block, GlyphBox, LayoutResult, Line, Page, PageImage, PageItem, PageSetup};
use crate::outline::{to_pdf_ops, PathCmd, Point};
use crate::render::pdf_text::TextLayer;
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// **唯一允许做 y 翻转的地方**（PDF 原点在左下，见 docs/dev/coordinate-contract.md）。
fn to_pdf_space(x: f64, y_down: f64, page_height: f64) -> (f32, f32) {
    (x as f32, (page_height - y_down) as f32)
}

/// 字形步进的 em 千分值：`advance(毫点) * 1000 / size(毫点)`。
///
/// 与 `/Widths`（`TextLayer::widths_array`）用**同一个公式**（同样的整数截断），
/// 否则 `TJ` 的位移量会与字体声明的宽度对不上，每个字形都会偏移 1 个 em 千分。
fn em_width(g: &GlyphBox) -> i32 {
    if g.size.milli() > 0 {
        (g.advance.milli() as i64 * 1000 / g.size.milli() as i64) as i32
    } else {
        1000
    }
}

// ---------------------------------------------------------------------------
// 文本层字符项（T-073 / S-19 / ADR-0024）：块文本 → 每个字形实例的 ToUnicode 映射
// ---------------------------------------------------------------------------

/// 文本层的一个字符项：一个**字形实例**及其要抽取的文本。
///
/// 与 [`GlyphBox`] 的一对一关系由 [`text_items`] 保证（**一个字形实例一个项**，
/// 不增不减）：`tests/pdf_size.rs` 的"文本层码数 == 排版字形实例数"因此继续成立。
/// 与字形不同的只有 `text`：它可能是一个多码点的簇文本（连字 `fi`）或
/// "本字形文本 + 紧跟的空白"（KP 胶不产字形，空白靠这里回填）。
pub(crate) struct TextItem<'a> {
    /// 字形号（Type0 走 CID 分派、Type3 走 TextLayer 登记）
    gid: u16,
    /// ToUnicode 映射文本（空串 = 多字形簇的后续字形，不写映射）
    text: Cow<'a, str>,
    /// 字形步进（1/1000 em；`/Widths`/`TJ` 位移口径）
    advance_milli: i32,
    /// 字形落点 x（L1 排版坐标）
    x: Length,
    /// 字号（1/1000 pt）
    size_milli: i32,
}

/// `s` 行首的连续空白（含 U+3000；空白是 KP 胶、没有字形，要回填进相邻映射）。
fn leading_whitespace(s: &str) -> &str {
    let end = s
        .char_indices()
        .find(|(_, c)| !c.is_whitespace())
        .map(|(i, _)| i)
        .unwrap_or(s.len());
    s.get(..end).unwrap_or("")
}

/// 旧路径：没有块文本时按字形 `ch` 造字符项（生成块/兜底路径，行为与 T-072 之前相同）。
fn glyph_text_items(line: &Line) -> Vec<TextItem<'_>> {
    line.glyphs
        .iter()
        .map(|g| TextItem {
            gid: g.gid.to_u32() as u16,
            text: Cow::Owned(g.ch.to_string()),
            advance_milli: em_width(g),
            x: g.x,
            size_milli: g.size.milli(),
        })
        .collect()
}

/// 一行 → 文本层字符项（**一个字形实例一项**）。规则见 ADR-0024 §3：
///
/// 1. 块文本为空 / 簇区间与文本对不上（含 RTL 的乱序簇）→ 退回字形 `ch`（旧行为）；
/// 2. 同一簇的连续字形共享 `[cluster_start, cluster_end)`：簇文本按**字符序**分摊给
///    该簇的字形（1 字形多码点 = 连字，1 字形 1 码点 = 常规；多字形簇的后续字形分不到
///    字符时映射为空串——内容流里仍占一个码，码数不变量不破）；
/// 3. 两个簇之间的**空白**（KP 胶，源文本里有、字形里没有）挂到**前一个**字形的映射
///    尾部：`"o" + " " → "o "`。行末空白同样挂在行末字形上（下一行首簇之前的空白
///    因此只被前一行消费一次）。
fn text_items<'a>(block: &'a Block, line: &'a Line) -> Vec<TextItem<'a>> {
    if block.text.is_empty() {
        return glyph_text_items(line);
    }
    // 簇起点必须单调不减且落在块文本的字符边界上；否则退回字形反推（旧行为，
    // 不产错序文本）。RTL 的视觉序簇（T-41）走这条兜底。
    let monotonic = line
        .glyphs
        .windows(2)
        .all(|w| w.first().map(|g| g.cluster_start) <= w.get(1).map(|g| g.cluster_start));
    if !monotonic {
        return glyph_text_items(line);
    }
    let glyphs = &line.glyphs;
    let mut out: Vec<TextItem<'a>> = Vec::with_capacity(glyphs.len());
    let mut i = 0usize;
    while i < glyphs.len() {
        let Some(first) = glyphs.get(i) else {
            break;
        };
        let start = first.cluster_start;
        let end = first.cluster_end;
        let mut j = i + 1;
        while let Some(next) = glyphs.get(j) {
            if next.cluster_start == start && next.cluster_end == end {
                j += 1;
            } else {
                break;
            }
        }
        let group_len = j.saturating_sub(i);
        let cluster = block.text.get(start as usize..end as usize);
        // 本簇之后的空白：到本行下一簇起点为止；本行末簇则扫到块文本里第一个非空白。
        let whitespace = match glyphs.get(j).map(|g| g.cluster_start as usize) {
            Some(next_start) => block
                .text
                .get(end as usize..next_start)
                .map(leading_whitespace),
            None => block.text.get(end as usize..).map(leading_whitespace),
        }
        .unwrap_or("");
        let chars: Vec<(usize, char)> = match cluster {
            Some(t) => t.char_indices().collect(),
            None => Vec::new(),
        };
        for k in 0..group_len {
            let Some(g) = glyphs.get(i + k) else {
                continue;
            };
            let piece: Cow<'a, str> = if chars.is_empty() {
                // 区间非法（理论上不可能）：这一格退回字形首字符，不丢字形码。
                Cow::Owned(g.ch.to_string())
            } else if k + 1 < group_len {
                match (chars.get(k), cluster) {
                    (Some(&(off, c)), Some(t)) => {
                        Cow::Borrowed(t.get(off..off + c.len_utf8()).unwrap_or(""))
                    }
                    _ => Cow::Borrowed(""),
                }
            } else {
                match (chars.get(k), cluster) {
                    (Some(&(off, _)), Some(t)) => Cow::Borrowed(t.get(off..).unwrap_or("")),
                    _ => Cow::Borrowed(""),
                }
            };
            let text = if k + 1 == group_len && !whitespace.is_empty() {
                Cow::Owned(format!("{piece}{whitespace}"))
            } else {
                piece
            };
            out.push(TextItem {
                gid: g.gid.to_u32() as u16,
                text,
                advance_milli: em_width(g),
                x: g.x,
                size_milli: g.size.milli(),
            });
        }
        i = j;
    }
    out
}

/// 定点 → pt 字面量（三位小数）。
///
/// 在轮廓里 `Length` 存的是**字形空间毫单位**（1/1000 em），所以这个函数同时也是
/// "毫单位 → 字形空间坐标"的格式化器：`Length(1234)` → `1.234`。
fn pt(v: Length) -> String {
    let milli = v.milli();
    // 必须按符号 + 绝对值拆：`milli/1000` 对 -969 得 0、`milli%1000` 得 -969。
    let (sign, abs) = if milli < 0 {
        ("-", milli.unsigned_abs())
    } else {
        ("", milli as u32)
    };
    format!("{sign}{}.{:03}", abs / 1000, abs % 1000)
}

/// 去掉定点字面量的小数尾零：`121.000` → `121`、`-0.500` → `-0.5`。
///
/// 只为体积：字形空间坐标多是整数（字体 upem=1000 时就是整数单位），
/// 每个数省 4 字节 × 约 6 个数 × 590 个字形 ≈ 14 KB（压缩前）。
fn squash_num(s: &str) -> &str {
    if !s.contains('.') {
        return s;
    }
    let t = s.trim_end_matches('0');
    t.strip_suffix('.').unwrap_or(t)
}

/// 把整段路径算子里每个数的尾零去掉（算子与数字之间全是单空格，`to_pdf_ops` 的约定）。
fn squash_zeros(ops: &str) -> String {
    let mut out = String::with_capacity(ops.len());
    for (i, tok) in ops.split(' ').enumerate() {
        if tok.is_empty() {
            continue;
        }
        if i > 0 {
            out.push(' ');
        }
        out.push_str(squash_num(tok));
    }
    out
}

/// `TJ` 的位移量（1/1000 em）写成**实数**，三位小数，去掉尾随 0。
///
/// 为什么要实数：整数（PDF 里最常见的写法）只有 1/1000 em 的粒度 —— 10.5pt 下
/// 每格 0.0105pt，足以让每个字形原点吸附到 0.01pt 的格子上。
fn tj_num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r.abs() < 0.0005 {
        return "0".to_string();
    }
    let mut s = format!("{r:.3}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

/// 把轮廓从「该字号下的毫点」换算到「字形空间毫单位」（1/1000 em，与 `FontMatrix [0.001]` 对齐）。
///
/// 换算后同一份 CharProc 只为**同一个字号**服务（见文件头：去重键是 (gid, 字号)），
/// 但渲染时乘回 S/1000 就能逐点复现 `glyph_path` 在该字号下的原始量化结果
/// （误差 ≤ 0.5 毫单位 = 5e-4pt，实测远小于 1e-4pt）。
fn to_glyph_space(cmds: &[PathCmd], size_milli: i32) -> Vec<PathCmd> {
    let inv = |p: Point| Point {
        x: Length::from_milli(glyph_unit(p.x.milli(), size_milli)),
        y: Length::from_milli(glyph_unit(p.y.milli(), size_milli)),
    };
    cmds.iter()
        .map(|c| match c {
            PathCmd::MoveTo(p) => PathCmd::MoveTo(inv(*p)),
            PathCmd::LineTo(p) => PathCmd::LineTo(inv(*p)),
            PathCmd::QuadTo(a, b) => PathCmd::QuadTo(inv(*a), inv(*b)),
            PathCmd::CurveTo(a, b, c) => PathCmd::CurveTo(inv(*a), inv(*b), inv(*c)),
            PathCmd::Close => PathCmd::Close,
        })
        .collect()
}

/// 毫点 → 字形空间「毫单位」（1 单位 = 1/1000 em，故 1 毫单位 = 1e-6 em）。
///
/// 推导：`pt = milli/1000`；`字形单位 = pt * 1000 / size_pt = milli * 1e6 / size_milli`。
/// 乘 1e6 是关键的一步 —— `Length` 的存储单位是"毫"，而字形单位要写成 `1.234` 这样的
/// 字面量，中间隔着 1000 倍（少乘就得到 `0.001` 倍大小的字形，整页空白）。
/// i64 中间量防溢出：最坏 milli ≈ 2e5、size_milli ≈ 1000 → 2e8，仍在 i32 内。
fn glyph_unit(milli: i32, size_milli: i32) -> i32 {
    if size_milli <= 0 {
        return milli;
    }
    // 四舍五入必须**对称**（负数减半个分母）：只加 `+ size/2` 会让负坐标系统性偏 1 个单位，
    // 也就是 1e-3 em 的 y 方向偏移 —— 每个字都往下挪一丝，肉眼看不到但像素比对能看到。
    let num = i64::from(milli) * 1_000_000;
    let den = i64::from(size_milli);
    let rounded = if num >= 0 {
        (num + den / 2) / den
    } else {
        (num - den / 2) / den
    };
    rounded as i32
}

/// 遍历轮廓里的所有点（只用于算 FontBBox）。
fn for_each_point(cmds: &[PathCmd], mut f: impl FnMut(Point)) {
    for c in cmds {
        match c {
            PathCmd::MoveTo(p) | PathCmd::LineTo(p) => f(*p),
            PathCmd::QuadTo(a, b) => {
                f(*a);
                f(*b);
            }
            PathCmd::CurveTo(a, b, d) => {
                f(*a);
                f(*b);
                f(*d);
            }
            PathCmd::Close => {}
        }
    }
}

/// 把布局结果写成多页 PDF：**嵌入 CFF 子集**（`Type0` / `Identity-H`），
/// 字体没有 `CFF ` 表时回退到旧的字形程序路径。
///
/// 两条路的差别（ADR-0017）：
///
/// | | Type0 + CFF 子集（默认） | Type3 + `/CharProcs`（兜底） |
/// |---|---|---|
/// | 字形数据 | 一份 CFF 子集（~150 KB） | 每 (gid, 字号) 一个流（3 页样张 593 个） |
/// | 文本层码 | 2 字节 = CID（= 原 gid） | 1 字节 = 仓内码（255 格就分仓） |
/// | `pdffonts` | `emb=yes sub=yes uni=yes` | `emb=yes sub=no uni=yes` |
///
/// 回退条件：字体不是 CID-keyed CFF、CFF 用了我们不展开的特性、或子集自检失败。
/// 回退**不是降级体验**：产物仍然完整（只是体积回到 142 KB/页）。
pub fn layout_to_pdf(res: &LayoutResult, font: &FontRef<'_>) -> Vec<u8> {
    layout_to_pdf_with_bleed(res, font, None)
}

/// 带出血框参数的 PDF 导出入口（R-07）。
///
/// `bleed = Some(x)`：两条页对象路径都写 `/BleedBox [-x -x w+x h+x]`（PDF 用户空间，
/// 单位 pt）；`None`（默认）与 [`layout_to_pdf`] **逐字节相同**。只影响印刷页面框，
/// `/MediaBox` / `/TrimBox`、排版与字形坐标都不变。
pub fn layout_to_pdf_with_bleed(
    res: &LayoutResult,
    font: &FontRef<'_>,
    bleed: Option<Length>,
) -> Vec<u8> {
    if let Some(pdf) = layout_to_pdf_type0(res, font, bleed) {
        return pdf;
    }
    layout_to_pdf_type3(res, font, bleed)
}

/// 从排版结果重建 **PDF 文本层序列**（T-073 / S-19 的公开可观测面）。
///
/// 返回 = 文本层里每个字符项的 ToUnicode 目标串按文档顺序拼接，每行后加 `\n`。
/// 与两条 PDF 写入路径（Type0 / Type3 兜底）**共用同一个字符项来源**
/// [`text_items`]，所以它不是"另算一遍"的平行实现：写进 PDF 的内容流是这个序列的
/// 编码，From `/ToUnicode` 反解回来就得到本函数的结果。
///
/// 契约（`tests/pdf_text_100.rs::test_text_layer_sequence_roundtrip_100pct` 钉着）：
/// 把本函数结果里的 `\n` 去掉，必须与源块文本序列**逐字节相等**——空白（KP 胶）
/// 不丢，连字多码点逐字符还原。生成块（表格/目录/页码）没有块文本，走字形反推
/// 兜底（它们的空白仍可能丢，这是记录在 ADR-0024 §5 的已知边界）。
pub fn to_pdf_text(res: &LayoutResult) -> String {
    let mut out = String::new();
    for page in &res.pages {
        for block in &page.blocks {
            for line in &block.lines {
                let items = text_items(block, line);
                if items.is_empty() {
                    continue;
                }
                for item in &items {
                    out.push_str(item.text.as_ref());
                }
                out.push('\n');
            }
        }
    }
    out
}

/// `#[cfg(test)]` 直通 Type3 兜底路径的测试入口。
///
/// 为什么需要：自动回退只在字体不是 CID-keyed CFF（或 CFF 子集失败）时发生，
/// 仓内两个字体都是 CID-keyed CFF，正常 `layout_to_pdf` 在测试里永远走 Type0——
/// 兜底路径的页对象（`/BleedBox` 等）就没有测试能碰到。本入口只测试可见，不进公开面。
#[cfg(test)]
pub(crate) fn layout_to_pdf_type3_for_test(
    res: &LayoutResult,
    font: &FontRef<'_>,
    bleed: Option<Length>,
) -> Vec<u8> {
    layout_to_pdf_type3(res, font, bleed)
}

/// `/BleedBox` 的坐标子句（R-07）：` /BleedBox [-x -x w+x h+x]`（PDF 用户空间，单位 pt）。
///
/// 出血是**印刷**概念：成品裁切框 `/TrimBox` 外再留一刀，所以四边各外扩 `x`。
/// 坐标全程整数（ADR-0002）：`x` 与 `PageSetup` 宽高都是 `Length` 定点，
/// 只在格式化这一边界走 `to_pt_f64`（与 `/MediaBox` 同一条通道，`{:.3}` 风格一致）。
///
/// 返回值带**前导空格**（调用方把它直接拼在 `/TrimBox ...]` 之后）：`None` 时调用方
/// 传空串，页对象字节与改前完全相同；`Some` 时是 `" /BleedBox [...]"`，两边的空格
/// 由调用方格式串补齐，PDF 关键字不会粘在一起。
fn bleed_box_clause(setup: &PageSetup, bleed: Length) -> String {
    let b = bleed.milli();
    let x0 = Length::from_milli(0_i32.saturating_sub(b)).to_pt_f64();
    let x1 = Length::from_milli(setup.width.milli().saturating_add(b)).to_pt_f64();
    let y1 = Length::from_milli(setup.height.milli().saturating_add(b)).to_pt_f64();
    format!(" /BleedBox [{x0:.3} {x0:.3} {x1:.3} {y1:.3}]")
}

/// 一页的 `PageItem::Rule` / `PageItem::RuleSegment` → **未压缩**的 PDF 内容流
/// （R-11 渲染通道 v1；注区分隔线复用同一条通道）。
///
/// 每条线写成一个**描边线段**（黑色、线宽 = `thickness`，与 [`to_pdf_ops`] 的字形轮廓
/// 无关）：
/// `q 0 0 0 RG {w} w {x0} {y0} m {x1} {y1} l S Q`。
///
/// 坐标口径（`docs/dev/coordinate-contract.md`）：
/// - `top` 与 `Block::top` 同口径（版心左上、y 向下、1/1000pt）；线**中心**在
///   `top + thickness/2`；
/// - 横向：`Rule` 恒为版心左缘 → 版心右缘；`RuleSegment` 为 `left` → `left + width`
///   （注区分隔线 = 版心左缘起、版心宽 30%）；
/// - L1→L2 一律走 [`crate::layout::page_point`]（H3：本文件不自己算页边距偏移），
///   L2→PDF 用户空间一律走 [`to_pdf_space`]（全文件唯一允许翻 y 的地方）。
///
/// 为什么单独一条内容流（而不是并进正文流）：
/// 1. `/Contents` 允许是数组（PDF 32000-1 §7.8.2），渲染顺序 = 数组顺序，所以
///    "正文流之后接规则流"在视觉上就是线压在正文之上，与在正文流末尾追加等价；
/// 2. 与正文流**物理隔离**：文本层（内容流 + 字体子集 + ToUnicode）字节与不带 Rule
///    时逐字节相同，`test_rule_items_do_not_change_text_layer` 直接比对；
/// 3. 不压缩：一条线几十字节，压了省不了体积，却让规则几何无法从成品 PDF 直接
///    逐字符验收（自研 deflate 只写不读）。
///
/// `Page.items` 为空时调用方**不建**这条流，页对象与对象表因此与改前逐字节相同（I2）。
fn rule_content_stream(res: &LayoutResult, page: &Page, page_height: f64) -> String {
    let cw = res.setup.content_width();
    let mut c = String::new();
    for item in &page.items {
        match item {
            // 版心宽横线（三线表框线）：横向范围 = 版心宽。
            PageItem::Rule { top, thickness } => {
                push_rule_line(&mut c, res, page_height, Length::ZERO, cw, *top, *thickness);
            }
            // 任意横向范围横线（注区分隔线，D-20 第 13 条）：同一条描边线段通道。
            PageItem::RuleSegment {
                left,
                width,
                top,
                thickness,
            } => {
                push_rule_line(&mut c, res, page_height, *left, *width, *top, *thickness);
            }
            PageItem::Vector(vector) if !vector.path.is_empty() => {
                let (x, y) = crate::layout::page_point(res, vector.left, vector.top);
                let (x, y) = to_pdf_space(x, y, page_height);
                let width = vector.stroke_width.milli().max(0);
                let _ = write!(
                    c,
                    "q 0 g 0 G {}.{:03} w 1 0 0 1 {x:.3} {y:.3} cm ",
                    width / 1000,
                    width % 1000
                );
                to_pdf_ops(&vector.path, Length::ZERO, Length::ZERO, &mut c);
                let paint = match vector.paint {
                    crate::layout::VectorPaint::Fill => "f",
                    crate::layout::VectorPaint::Stroke => "S",
                    crate::layout::VectorPaint::FillStroke => "B",
                };
                let _ = writeln!(c, "{paint} Q");
            }
            _ => {}
        }
    }
    c
}

/// 写一条水平描边线段（`Rule` 与 `RuleSegment` 共用的**唯一**落笔点）。
///
/// 几何与 [`rule_content_stream`] 文档同源：两端点 `(left, top+thickness/2)` →
/// `(left+width, top+thickness/2)`，L1→L2 走 `page_point`、L2→PDF 走 `to_pdf_space`，
/// 线宽 = `thickness`。两个变体共用本函数 → 同一 `(left,width,top,thickness)` 在
/// PDF 里逐字符相同（`tests/note_separator.rs` 的内容等式据此断言算子）。
fn push_rule_line(
    c: &mut String,
    res: &LayoutResult,
    page_height: f64,
    left: Length,
    width: Length,
    top: Length,
    thickness: Length,
) {
    let (x0, y_down) = crate::layout::page_point(res, left, top);
    let (x1, _) = crate::layout::page_point(res, left + width, top);
    // 线中心 = `top + thickness/2`。定点换 pt 之后再取半，保住半毫点精度
    // （若先在 `Length` 上做整数除二，1 毫点的线宽会丢 0.5 毫点）。
    let y_center = y_down + thickness.to_pt_f64() / 2.0;
    let (_, y) = to_pdf_space(x0, y_center, page_height);
    let line_width = thickness.to_pt_f64();
    // 黑色描边（`RG` 的 0 0 0）+ 线宽 + 两端点 + 描边。
    let _ = writeln!(
        c,
        "q 0 0 0 RG {line_width:.3} w {x0:.3} {y:.3} m {x1:.3} {y:.3} l S Q"
    );
}

// ---------------------------------------------------------------------------
// 页眉页脚通道（TD-16 / T-077）
// ---------------------------------------------------------------------------

/// 一页的 `PageItem::Furniture` 字形 → **未压缩**的 PDF 内容流（TD-16）。
///
/// 页眉页脚画成**字形轮廓填充**（与 Type3 `/CharProcs` 同一份 `glyph_path` →
/// `to_glyph_space` → `to_pdf_ops` 管线），不写 `BT/Tf/TJ` 文本对象：
///
/// - **不进正文文本层**（规格 §2）：`to_pdf_text` 只走 `Page.blocks`，且这里没有
///   `ToUnicode` 映射，所以 `pdftotext` 抽不到页眉页脚——它们不是正文；
/// - **与正文同一字形几何**：轮廓坐标先按 (gid, 字号) 归一化到字形空间（1/1000 em），
///   页内容流用 `cm [S 0 0 S x y]`（`S = 字号pt/1000`）放回字号，再经
///   [`crate::layout::page_point`]（L1→L2）与 [`to_pdf_space`]（L2→PDF，全文件唯一翻 y 处）
///   定位——H3 的同一套纪律，页眉页脚的**负 y / 超版心**坐标不做任何裁剪；
/// - 单独一条内容流（`/Contents` 数组尾部）与 Rule/Image 同一模式：`Page.items` 为空
///   时调用方不建这条流，页对象字节与改前逐字节相同（I2 黄金判据）。
///
/// 几何（与 SVG/HTML/光栅器同口径）：每行基线 = `line.baseline`，字号 = `g.size`
/// （页眉页脚恒 9pt）；同一 (gid, 字号) 的轮廓在本函数内只算一次。
fn furniture_content_stream(
    res: &LayoutResult,
    page: &Page,
    font: &FontRef<'_>,
    page_height: f64,
) -> String {
    let mut c = String::new();
    // (gid, 字号) → 字形空间路径算子串（与 Type3 `/CharProcs` 同一个去重键与同一套换算）
    let mut paths: BTreeMap<(u32, i32), String> = BTreeMap::new();
    for item in &page.items {
        let PageItem::Furniture(block) = item else {
            continue;
        };
        for line in &block.lines {
            for g in &line.glyphs {
                let key = (g.gid.to_u32(), g.size.milli());
                let path = paths.entry(key).or_insert_with(|| {
                    let cmds = crate::outline::glyph_path(font, g.gid, g.size);
                    if cmds.is_empty() {
                        return String::new();
                    }
                    let scaled = to_glyph_space(&cmds, key.1);
                    let mut ops = String::new();
                    to_pdf_ops(&scaled, Length::ZERO, Length::ZERO, &mut ops);
                    squash_zeros(&ops)
                });
                if path.is_empty() {
                    continue;
                }
                // L1（版心左上、y 向下）→ L2（纸张左上、y 向下）→ PDF（左下、y 向上）。
                let (x_pt, y_down) = crate::layout::page_point(res, g.x, line.baseline);
                let (_, y_pdf) = to_pdf_space(x_pt, y_down, page_height);
                // 字形空间 1 单位 = 1/1000 em → 用户空间 pt 的缩放 = 字号pt / 1000。
                let scale = g.size.to_pt_f64() / 1000.0;
                let _ = write!(
                    c,
                    "q 0 g {scale:.6} 0 0 {scale:.6} {x_pt:.3} {y_pdf:.3} cm "
                );
                c.push_str(path);
                c.push_str(" f Q\n");
            }
        }
    }
    c
}

// ---------------------------------------------------------------------------
// 图像通道（T-075 / R-11 渲染通道 v1）
// ---------------------------------------------------------------------------

/// 文档级图像通道规划：页内 `PageItem::Image` → 唯一 XObject 下标 + 每页的引用序列。
///
/// 去重键是 `Arc<[u8]>` 的**指针身份**：同一张图在多页出现共享一份像素，
/// 只写一个 `/XObject`（`/ImN` 编号 = 首次出现的文档序）。遍历顺序固定 →
/// 编号稳定、产物确定（同一输入两次导出逐字节相同）。
struct ImageChannel<'a> {
    /// 文档级唯一图（下标即资源名 `/Im{下标}`）
    images: Vec<&'a PageImage>,
    /// 每页按 `items` 顺序的图下标（同一图同页出现多次 → 重复下标）
    pages: Vec<Vec<usize>>,
}

/// 扫全文档，建立 [`ImageChannel`]。不适格（像素长度与 `px_w × px_h × 4` 不符）的
/// 图**跳过**——正常 `decode_png` 路径不可达，这里只是不让坏数据变成错位的 `/XObject`。
fn image_channel(res: &LayoutResult) -> ImageChannel<'_> {
    let mut images: Vec<&PageImage> = Vec::new();
    let mut seen: BTreeMap<usize, usize> = BTreeMap::new();
    let mut pages: Vec<Vec<usize>> = Vec::with_capacity(res.pages.len());
    for page in &res.pages {
        let mut idxs: Vec<usize> = Vec::new();
        for item in &page.items {
            let PageItem::Image(img) = item else {
                continue;
            };
            if !image_is_well_formed(img) {
                continue;
            }
            let key = img.pixels.as_ptr() as usize;
            let idx = match seen.get(&key) {
                Some(&i) => i,
                None => {
                    let i = images.len();
                    images.push(img);
                    seen.insert(key, i);
                    i
                }
            };
            idxs.push(idx);
        }
        pages.push(idxs);
    }
    ImageChannel { images, pages }
}

/// `pixels.len() == px_w × px_h × 4`（`doc::resources::decode_png` 的输出保证）。
fn image_is_well_formed(img: &PageImage) -> bool {
    let Some(expected) = (img.px_w as usize)
        .checked_mul(img.px_h as usize)
        .and_then(|n| n.checked_mul(4))
    else {
        return false;
    };
    expected > 0 && img.pixels.len() == expected
}

/// 一页的图片段内容流（**未压缩**，与规则流同一策略：成品可逐字符验收几何）。
///
/// 每条图一条 `q {w} 0 0 {h} {x} {y} cm /ImN Do Q`：
/// - `w/h` = 页内绘制尺寸（pt），来自 `PageImage::width/height`；
/// - `x` = 矩形左缘的页面坐标（L1→L2 走 [`crate::layout::page_point`]）；
/// - `y` = 矩形**下边**的 PDF 用户空间坐标（L2→PDF 走 [`to_pdf_space`]，
///   即 `page_point(left, top + height)` 再翻 y；本文件不自己写 `h - y`）。
fn image_content_stream(
    res: &LayoutResult,
    page_index: usize,
    page_height: f64,
    channel: &ImageChannel<'_>,
) -> String {
    let mut c = String::new();
    let Some(idxs) = channel.pages.get(page_index) else {
        return c;
    };
    for &idx in idxs {
        let Some(img) = channel.images.get(idx) else {
            continue;
        };
        let (x, y_down_bottom_unit) =
            crate::layout::page_point(res, img.left, img.top + img.height);
        let (_, y) = to_pdf_space(x, y_down_bottom_unit, page_height);
        let w = img.width.to_pt_f64();
        let h = img.height.to_pt_f64();
        let _ = writeln!(c, "q {w:.3} 0 0 {h:.3} {x:.3} {y:.3} cm /Im{idx} Do Q");
    }
    c
}

/// 一张图 → PDF `/XObject /Image` 流对象号。
///
/// 字典固定 `/Subtype /Image /ColorSpace /DeviceRGB /BitsPerComponent 8`，像素数据是
/// **去掉 alpha 的 RGB**，用本文件既有的自研 zlib 写入器（`deflate::zlib`）压缩。
/// v1 不写 `/SMask`：透明像素按"alpha 丢弃"处理是明确记录的已知缺口
/// （`docs/dev/` 与 T-075 报告；PNG 的 alpha 合成不在 v1 范围）。
fn write_image_xobject(objs: &mut ObjTable, img: &PageImage) -> usize {
    let mut rgb: Vec<u8> = Vec::with_capacity(img.pixels.len() / 4 * 3);
    for px in img.pixels.chunks_exact(4) {
        rgb.extend_from_slice(&px[..3]);
    }
    let dict = format!(
        " /Type /XObject /Subtype /Image /Width {} /Height {} \
/ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode",
        img.px_w, img.px_h
    );
    objs.stream(dict.as_bytes(), &deflate::zlib(&rgb))
}

/// 一页资源字典里的 `/XObject << /ImN {obj} 0 R … >>` 子句。
///
/// 该页没有图 → 空串（页对象字节与改前**逐字节相同**，I2 黄金判据）；
/// 同一张图同页出现多次只登记一次资源（内容流里可有多次 `Do`）。
fn page_xobject_clause(used: &[usize], obj_nos: &[usize]) -> String {
    let mut body = String::new();
    let mut seen: BTreeSet<usize> = BTreeSet::new();
    for &idx in used {
        if !seen.insert(idx) {
            continue;
        }
        if let Some(&no) = obj_nos.get(idx) {
            let _ = write!(body, "/Im{idx} {no} 0 R ");
        }
    }
    if body.is_empty() {
        String::new()
    } else {
        format!("/XObject << {body}>>")
    }
}

/// `/Contents` 子句：无附加流时保持单值引用（与改前逐字节相同）；
/// 有规则/图时写成数组（渲染顺序 = 数组顺序：正文 → 规则 → 图）。
fn contents_clause(
    content_no: usize,
    rule_no: Option<usize>,
    image_no: Option<usize>,
    furniture_no: Option<usize>,
) -> String {
    match (rule_no, image_no, furniture_no) {
        (None, None, None) => format!("/Contents {content_no} 0 R"),
        (rule, image, furniture) => {
            let mut refs = format!("{content_no} 0 R");
            if let Some(no) = rule {
                let _ = write!(refs, " {no} 0 R");
            }
            if let Some(no) = image {
                let _ = write!(refs, " {no} 0 R");
            }
            if let Some(no) = furniture {
                let _ = write!(refs, " {no} 0 R");
            }
            format!("/Contents [{refs}]")
        }
    }
}

/// 子集前缀的 tag。
///
/// **必须全大写字母**：poppler 的 `FontInfo`（`pdffonts` 的 `sub` 列）判断规则是
/// "从头扫到大写字母为止，下一个字符必须是 `+`"——夹进数字就扫不过去，
/// 明明子集化了也报 `sub=no`（实测）。
const SUBSET_TAG: &str = "MATIAP";

/// Type0 / `CIDFontType0` / `Identity-H` 路径（ADR-0017）。
///
/// 返回 `None` = "这条路走不通，请回退 Type3"：字体没有 `CFF ` 表、不是 CID-keyed、
/// CFF 用了我们不展开的特性、或子集自检失败。**任何一条都不该让导出失败**。
fn layout_to_pdf_type0(
    res: &LayoutResult,
    font: &FontRef<'_>,
    bleed: Option<Length>,
) -> Option<Vec<u8>> {
    let s = &res.setup;
    let w = s.width.to_pt_f64();
    let h = s.height.to_pt_f64();
    // R-07：出血框子句。`None` → 空串 → 页对象字节与改前**完全相同**（默认行为不变）。
    let bleed_clause = bleed.map(|b| bleed_box_clause(s, b)).unwrap_or_default();

    // ---- 1) 收集本份文档用到的字形（文档顺序；T-073：映射文本来自块文本）----
    let mut gids: BTreeSet<u16> = BTreeSet::new();
    // (gid, 映射文本, 步进)。映射文本可以是多码点（连字簇 / 带空白的字形），
    // 同一个 gid 因此可能有多个映射 → 后面按 (gid, 文本) 分派 CID。
    let mut pair_instances: Vec<(u16, String, i32)> = Vec::new();
    for page in &res.pages {
        for block in &page.blocks {
            for line in &block.lines {
                for item in text_items(block, line) {
                    gids.insert(item.gid);
                    pair_instances.push((item.gid, item.text.into_owned(), item.advance_milli));
                }
            }
        }
    }
    if pair_instances.is_empty() {
        // 空文档交给 Type3 路径：它在这条输入上的产物已被测试钉住。
        return None;
    }

    // 原字体 gid → charset 里的 CID（读不出来就回退）
    let cid_table = crate::render::cff::cid_table(font.data().as_bytes(), &gids).ok()?;

    // ---- 2) CID 分派：主形用 charset 的 CID；同一字形被第二个**映射文本**引用时另给一个 CID ----
    //
    // 为什么必须分开：`/ToUnicode` 的左侧是**码**，一个码只能映射一个目标串。
    // 若 `-`(U+002D) 与 `−`(U+2212) 落到同一个 glyph，共用一个 CID 就必然丢掉一个字符；
    // T-073 起"目标串"还可能是多码点（连字簇 `fi`、带空白的 `o `），同一 gid 的两种
    // 映射（`o` 与 `o `）也必须分到不同 CID，否则抽取时会互相串。
    // Type3 路径靠 `(gid, 文本)` 双键避开同一问题；这里靠"别名 CID + 同字形的第二份
    // charstring"达到同样效果。
    let mut pair_cid: BTreeMap<u16, Vec<(String, u16)>> = BTreeMap::new();
    let mut primary: BTreeMap<u16, u16> = BTreeMap::new();
    let mut aliases: Vec<(u16, u16)> = Vec::new();
    let mut text_of_cid: BTreeMap<u16, String> = BTreeMap::new();
    let mut width_of_cid: BTreeMap<u16, i32> = BTreeMap::new();
    let mut cids_used: BTreeSet<u16> = cid_table.values().copied().collect();
    let mut next_alias: u16 = u16::MAX;
    for (gid, text, w) in pair_instances {
        let known = pair_cid
            .get(&gid)
            .map(|list| list.iter().any(|(known, _)| *known == text))
            .unwrap_or(false);
        if known {
            continue;
        }
        let cid = match primary.get(&gid).copied() {
            Some(_) => {
                // 别名：从 65535 往下找第一个没被任何主 CID 占用的码。
                let mut found = None;
                while next_alias > 0 {
                    let cand = next_alias;
                    next_alias -= 1;
                    if !cids_used.contains(&cand) {
                        cids_used.insert(cand);
                        found = Some(cand);
                        break;
                    }
                }
                let cid = found?;
                aliases.push((gid, cid));
                cid
            }
            None => {
                let cid = *cid_table.get(&gid)?;
                primary.insert(gid, cid);
                cids_used.insert(cid);
                cid
            }
        };
        pair_cid.entry(gid).or_default().push((text.clone(), cid));
        text_of_cid.insert(cid, text);
        width_of_cid.insert(cid, w);
    }

    // ---- 3) CFF 子集 ----
    let mut glyphs: Vec<(u16, u16)> = primary.iter().map(|(&g, &c)| (g, c)).collect();
    let mut alias_sorted = aliases.clone();
    alias_sorted.sort_unstable();
    glyphs.extend(alias_sorted);
    // 子集前缀：阅读器判断"是否已子集化"看的是**字体内部**的 PostScript 名（实测 poppler），
    // 所以要连 CFF 的 Name INDEX 一起改，不能只改 `/BaseFont`。
    let subset_tagged = format!(
        "{SUBSET_TAG}+{}",
        crate::render::cff::postscript_name(font.data().as_bytes())?
    );
    let sub =
        crate::render::cff::subset_cff_plan(font.data().as_bytes(), &glyphs, Some(&subset_tagged))
            .ok()?;
    // 之后 `/BaseFont` / `/FontName` 用的都是**子集字体里的名字**（同一个字符串），
    // 保证 PDF 字典与嵌入字体自报的名字一致——`pdffonts` 的 `sub` 列看的是后者。
    let base = sub.postscript_name().to_string();

    // ---- 4) 每页内容流：2 字节码 = CID ----
    let mut streams: Vec<Vec<u8>> = Vec::new();
    for page in &res.pages {
        let mut c = String::new();
        for block in &page.blocks {
            for line in &block.lines {
                // T-073：字符项与字形实例**一一对应**（text_items 的不变量），
                // 映射文本来自块文本（多码点/空白都在里面）。
                let items = text_items(block, line);
                if items.is_empty() {
                    continue;
                }
                // 与 Type3 路径同一条铁律：整行一个文本对象、整行一个 `TJ`
                // （逐字 `Tm` 会让 pdftotext 按列序读，行序全乱）。
                c.push_str("BT\n0 g\n");
                let mut arr = String::new();
                let mut cur: Option<i32> = None;
                let mut last: Option<Length> = None;
                let mut last_w = 0i32;
                for item in &items {
                    let Some(cid) = pair_cid.get(&item.gid).and_then(|list| {
                        list.iter()
                            .find(|(text, _)| text.as_str() == item.text.as_ref())
                            .map(|(_, cid)| *cid)
                    }) else {
                        continue;
                    };
                    let sz_milli = item.size_milli;
                    if cur != Some(sz_milli) {
                        if !arr.is_empty() {
                            let _ = writeln!(c, "[{arr}] TJ");
                            arr.clear();
                        }
                        let sz = Length::from_milli(sz_milli).to_pt_f64();
                        let _ = writeln!(c, "/F0 {sz:.4} Tf");
                        let (x, y) = crate::layout::page_point(res, item.x, line.baseline);
                        let (_, py) = to_pdf_space(x, y, h);
                        let _ = writeln!(c, "1 0 0 1 {x:.3} {py:.3} Tm");
                        cur = Some(sz_milli);
                    } else if let Some(pv) = last {
                        let dx = (item.x - pv).milli() as f64;
                        let shift = f64::from(last_w) - 1000.0 * dx / f64::from(sz_milli);
                        if shift.abs() >= 0.0005 {
                            let _ = write!(arr, "{} ", tj_num(shift));
                        }
                    }
                    last = Some(item.x);
                    last_w = *width_of_cid.get(&cid).unwrap_or(&0);
                    let _ = write!(arr, "<{cid:04X}>");
                }
                if !arr.is_empty() {
                    let _ = writeln!(c, "[{arr}] TJ");
                }
                c.push_str("ET\n");
            }
        }
        streams.push(c.into_bytes());
    }
    if streams.is_empty() {
        streams.push(Vec::new());
    }

    // ---- 4b) 每页的 Rule 内容流（R-11）：只有真有 Rule 的页才建一条，
    //          保证 `Page.items` 全空时对象表与页对象字节与改前完全相同（I2 黄金判据）。
    let rule_streams: Vec<String> = res
        .pages
        .iter()
        .map(|page| rule_content_stream(res, page, h))
        .collect();

    // ---- 4c) 图像通道（T-075）：唯一的图各写一个 /XObject，页内容流用 `Do` 引用。
    let channel = image_channel(res);
    let image_streams: Vec<String> = (0..res.pages.len())
        .map(|i| image_content_stream(res, i, h, &channel))
        .collect();

    // ---- 4d) 页眉页脚通道（TD-16）：有 Furniture 的页才建一条未压缩内容流，
    //          几何 = 字形轮廓填充（不进文本层）；无页眉页脚的文档这条流为空。
    let furniture_streams: Vec<String> = res
        .pages
        .iter()
        .map(|page| furniture_content_stream(res, page, font, h))
        .collect();

    // ---- 5) 宽度表：`/DW` 取众数，`/W` 只列与众数不同的 CID ----
    let mut hist: BTreeMap<i32, usize> = BTreeMap::new();
    for wv in width_of_cid.values() {
        *hist.entry(*wv).or_default() += 1;
    }
    let dw = hist
        .iter()
        .max_by_key(|(_, n)| **n)
        .map(|(&wv, _)| wv)
        .unwrap_or(1000);
    let mut w_array = String::new();
    for (&cid, &wv) in &width_of_cid {
        if wv != dw {
            let _ = write!(w_array, "{cid} [{wv}] ");
        }
    }

    // ---- 6) 组装对象表 ----
    let n = streams.len();
    let mut objs = ObjTable::new();
    let catalog_no = objs.reserve();
    let pages_no = objs.reserve();
    let content_nos: Vec<usize> = streams
        .iter()
        .map(|st| objs.stream(b" /Filter /FlateDecode", &deflate::zlib(st)))
        .collect();

    // 规则流：未压缩（`/Contents` 数组的第二条，正文流之后画线）。
    // 没有 Rule 的页 `None` → 页对象保持单值 `/Contents`（字节与改前相同）。
    let rule_nos: Vec<Option<usize>> = rule_streams
        .iter()
        .map(|c| {
            if c.is_empty() {
                None
            } else {
                Some(objs.stream(b"", c.as_bytes()))
            }
        })
        .collect();

    // 图片段流：与规则流同款（未压缩、有图才建）。`None` → 页对象保持单值 `/Contents`。
    let image_nos: Vec<Option<usize>> = image_streams
        .iter()
        .map(|c| {
            if c.is_empty() {
                None
            } else {
                Some(objs.stream(b"", c.as_bytes()))
            }
        })
        .collect();

    // 页眉页脚流：与规则/图片段流同款（未压缩、有 Furniture 才建）。
    // `None` → 页对象保持原来的 `/Contents` 写法，无页眉页脚文档字节不变。
    let furniture_nos: Vec<Option<usize>> = furniture_streams
        .iter()
        .map(|c| {
            if c.is_empty() {
                None
            } else {
                Some(objs.stream(b"", c.as_bytes()))
            }
        })
        .collect();

    // 图像 XObject（文档级唯一）：`/ImN` 的 N 与 `channel.images` 下标一致。
    let image_obj_nos: Vec<usize> = channel
        .images
        .iter()
        .map(|img| write_image_xobject(&mut objs, img))
        .collect();

    // ToUnicode：2 字节码空间（`<0000> <FFFF>`）。与 Type3 路径一致**不压缩**，
    // 让 `grep beginbfchar` 与既有断言保持可诊断。
    let cmap = to_unicode_cmap_2byte(&text_of_cid);
    let cmap_no = objs.stream(b"", cmap.as_bytes());

    // 字体程序：裸 CFF（`/Subtype /CIDFontType0C`），Flate 压缩。
    let font_file_no = objs.stream(
        b" /Subtype /CIDFontType0C /Filter /FlateDecode",
        &deflate::zlib(sub.data()),
    );

    // `/Descent` 按 PDF 规范**必须为负**；而 `vertical_metrics` 返回的是"基线以下的正深度"。
    let (asc, desc) = crate::outline::vertical_metrics(font, Length::from_milli(1000));
    let descent_milli = -desc.milli();
    let cap = cap_height_milli(font).unwrap_or((asc.milli() as f64 * 0.7) as i32);
    let bbox = sub.font_bbox();
    // 子集前缀：poppler/多数校验器把 "ABCDEF+Name" 当作"已子集化"的标志（`pdffonts` 的 sub 列）。
    let descriptor_no = objs.obj(
        format!(
            "<< /Type /FontDescriptor /FontName /{base} /Flags 4 \
/FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 \
/FontFile3 {font_file_no} 0 R >>",
            bbox[0],
            bbox[1],
            bbox[2],
            bbox[3],
            asc.milli(),
            descent_milli,
            cap
        )
        .into_bytes(),
    );
    // 注意：**不写** `/CIDToGIDMap`。PDF 32000-1 Table 116 明确它只对 `CIDFontType2` 有效；
    // `CIDFontType0` 的 CID→GID 由 CFF `charset` 承载，而我们恰恰重排了 GID。
    // 写 `/Identity` 会让实现不严谨的阅读器把 CID 当 GID 用 —— 那是唯一一种能让这份
    // PDF 渲染错的方式，不写就根本不存在这个歧义（ADR-0017 §5）。
    let cid_font_no = objs.obj(
        format!(
            "<< /Type /Font /Subtype /CIDFontType0 /BaseFont /{base} \
/CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
/FontDescriptor {descriptor_no} 0 R /DW {dw} /W [{w_array}] >>"
        )
        .into_bytes(),
    );
    let type0_no = objs.obj(
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{base} /Encoding /Identity-H \
/DescendantFonts [{cid_font_no} 0 R] /ToUnicode {cmap_no} 0 R >>"
        )
        .into_bytes(),
    );

    let mut page_nos: Vec<usize> = Vec::with_capacity(n);
    for (pi, (content_no, rule_no)) in content_nos.iter().zip(&rule_nos).enumerate() {
        // `/TrimBox` = 成品裁切框（印刷级，B-09）。今天的成品尺寸就是页面尺寸，
        // 所以与 `/MediaBox` 同值；用同一处 `{w:.3}/{h:.3}` 格式化，避免两处漂移。
        // `/BleedBox` 由 `ExportOpts.bleed` 控制（R-07）：`Some(x)` 时插进来，
        // `None` 时 `bleed_clause` 为空串 → 产物逐字节不变。
        // `/Contents`：有 Rule 的页写数组 `[正文流 规则流]`（渲染顺序 = 数组顺序，
        // 线因此压在正文之上）；T-075 起有图的页再追加图片段流。三者都没有时
        // 保持单值引用（字节与改前逐字节相同）。
        let image_no = image_nos.get(pi).copied().flatten();
        let furniture_no = furniture_nos.get(pi).copied().flatten();
        let contents = contents_clause(*content_no, *rule_no, image_no, furniture_no);
        // 页资源字典：没有图的页保持改前的 `/Resources << /Font << … >> >>` 字节。
        let xobjects = page_xobject_clause(
            channel.pages.get(pi).map(Vec::as_slice).unwrap_or(&[]),
            &image_obj_nos,
        );
        let resources = if xobjects.is_empty() {
            format!("/Resources << /Font << /F0 {type0_no} 0 R >> >>")
        } else {
            format!("/Resources << /Font << /F0 {type0_no} 0 R >> {xobjects} >>")
        };
        let no = objs.obj(
            format!(
                "<< /Type /Page /Parent {pages_no} 0 R /MediaBox [0 0 {w:.3} {h:.3}] \
/TrimBox [0 0 {w:.3} {h:.3}]{bleed_clause} \
{resources} {contents} >>"
            )
            .into_bytes(),
        );
        page_nos.push(no);
    }
    let kids: Vec<String> = page_nos.iter().map(|no| format!("{no} 0 R")).collect();
    objs.set(
        pages_no,
        format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).into_bytes(),
    );
    let outlines = write_outlines(&mut objs, &outline_entries(res), &page_nos);
    objs.set(catalog_no, catalog_body(pages_no, outlines));
    Some(objs.finish(catalog_no))
}

/// 2 字节码空间的 ToUnicode CMap（码 = CID）。
///
/// 目标串是 **UTF-16BE 的 n 个码元**（T-073）：连字簇 `fi` → `00660069`、
/// 带空白的字形 `o ` → `006F0020`。PDF 32000-1 §9.10.3 允许一个码映射到多字符的
/// 字符串，抽取时逐字符还原。**空映射**（多字形簇的后续字形）不写条目。
fn to_unicode_cmap_2byte(text_of_cid: &BTreeMap<u16, String>) -> String {
    let mut s = String::new();
    s.push_str(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let items: Vec<(&u16, &String)> = text_of_cid
        .iter()
        .filter(|(_, text)| !text.is_empty())
        .collect();
    for chunk in items.chunks(100) {
        let _ = writeln!(s, "{} beginbfchar", chunk.len());
        for (cid, text) in chunk {
            let hex: String = text
                .encode_utf16()
                .map(|u| format!("{u:04X}"))
                .collect::<Vec<_>>()
                .concat();
            let _ = writeln!(s, "<{cid:04X}> <{hex}>");
        }
        s.push_str("endbfchar\n");
    }
    s.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    s
}

/// `cap_height`（1/1000 em）。字体没声明时返回 `None`，调用方按 ascent 的 0.7 估。
fn cap_height_milli(font: &FontRef<'_>) -> Option<i32> {
    let m = font.metrics(
        skrifa::instance::Size::unscaled(),
        skrifa::instance::LocationRef::default(),
    );
    let cap = m.cap_height?;
    if !cap.is_finite() || cap <= 0.0 {
        return None;
    }
    let upem = f64::from(m.units_per_em.max(1));
    Some((f64::from(cap) * 1000.0 / upem).round() as i32)
}

/// Type3 文本层的码位表：`gid → [(映射文本, (仓, 码))]`。
///
/// 一个 gid 可能对应多个映射文本（`-`/`−`、连字/带空白的字形），所以是"一对多"。
type Type3CodeTable = BTreeMap<u16, Vec<(String, (u8, u8))>>;

/// Type3 兜底路径（ADR-0017 之前的行为，逐字节不变）。
///
/// 字形几何在 `Type3` 的 `/CharProcs` 里（每个 (gid, 字号) 一份），页面内容流只有文本
/// 定位算子。自包含、任何阅读器都能开、与 SVG/HTML 用同一份轮廓。
fn layout_to_pdf_type3(res: &LayoutResult, font: &FontRef<'_>, bleed: Option<Length>) -> Vec<u8> {
    let s = &res.setup;
    let w = s.width.to_pt_f64();
    let h = s.height.to_pt_f64();
    // R-07：与 Type0 路径同一个 `bleed_box_clause`（两条路径不重复格式化逻辑）。
    let bleed_clause = bleed.map(|b| bleed_box_clause(s, b)).unwrap_or_default();

    // ---- 1) 登记文本层字形（Type3 字符码 → Unicode/宽度）----
    //
    // 码位按**文档顺序**分配（与旧实现一致），所以同一份输入的码位表逐字节稳定。
    let mut text = TextLayer::new();
    // gid → [(映射文本, (仓, 码))]。文本必须参与键：一个 gid 可能对应多个 Unicode，
    // T-073 起还可能是多码点（连字簇/带空白的字形）。
    let mut code_of: Type3CodeTable = BTreeMap::new();
    // (仓, 字号) → 该字号下用到的码位集合。每个 (仓,字号) 对应一个 Type3 字体。
    let mut used: BTreeMap<(u8, i32), BTreeSet<u8>> = BTreeMap::new();
    for page in &res.pages {
        for block in &page.blocks {
            for line in &block.lines {
                for item in text_items(block, line) {
                    let mapped = code_of
                        .get(&item.gid)
                        .and_then(|list| {
                            list.iter()
                                .find(|(known, _)| known.as_str() == item.text.as_ref())
                                .map(|(_, code)| *code)
                        })
                        .unwrap_or_else(|| {
                            let (bank, code) = text.intern_mapped(
                                item.gid,
                                Length::from_milli(item.advance_milli),
                                item.text.as_ref(),
                            );
                            code_of
                                .entry(item.gid)
                                .or_default()
                                .push((item.text.to_string(), (bank, code)));
                            (bank, code)
                        });
                    used.entry((mapped.0, item.size_milli))
                        .or_default()
                        .insert(mapped.1);
                }
            }
        }
    }
    // 码位 → gid / 宽度（`/Widths` 的唯一事实来源，TJ 位移量也必须用它）
    let mut code_gid: BTreeMap<(u8, u8), u16> = BTreeMap::new();
    let mut code_width: BTreeMap<(u8, u8), i32> = BTreeMap::new();
    for g in text.glyphs() {
        code_gid.insert((g.bank, g.code), g.gid);
        code_width.insert((g.bank, g.code), g.advance.milli());
    }

    // ---- 2) 每个 (gid, 字号) 只取一次轮廓，换算到字形空间；同时累计 FontBBox ----
    let mut paths: BTreeMap<(u16, i32), String> = BTreeMap::new();
    let (mut bx0, mut by0, mut bx1, mut by1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for (&(bank, size_milli), codes) in &used {
        for &code in codes {
            let Some(&gid) = code_gid.get(&(bank, code)) else {
                continue;
            };
            if paths.contains_key(&(gid, size_milli)) {
                continue;
            }
            let cmds = crate::outline::glyph_path(
                font,
                GlyphId::new(gid as u32),
                Length::from_milli(size_milli),
            );
            if cmds.is_empty() {
                paths.insert((gid, size_milli), String::new());
                continue;
            }
            let scaled = to_glyph_space(&cmds, size_milli);
            for_each_point(&scaled, |p| {
                bx0 = bx0.min(p.x.milli());
                by0 = by0.min(p.y.milli());
                bx1 = bx1.max(p.x.milli());
                by1 = by1.max(p.y.milli());
            });
            let mut ops = String::new();
            to_pdf_ops(&scaled, Length::ZERO, Length::ZERO, &mut ops);
            paths.insert((gid, size_milli), squash_zeros(&ops));
        }
    }
    // 没采到任何点（空文档/全空白）时给一个合法的最小框，而不是 i32::MAX。
    let bbox = if bx0 > bx1 {
        (0, 0, 1000, 1000)
    } else {
        (bx0, by0, bx1, by1)
    };

    // ---- 3) 每个「仓 × 字号」一个字体，字体序号按 (仓, 字号) 升序（确定性）----
    let mut font_of: BTreeMap<(u8, i32), usize> = BTreeMap::new();
    for (i, &key) in used.keys().enumerate() {
        font_of.insert(key, i);
    }

    // ---- 4) 每页内容流：只有文本定位（字形本身在 CharProc 里）----
    let mut streams: Vec<Vec<u8>> = Vec::new();
    for page in &res.pages {
        let mut c = String::new();
        for block in &page.blocks {
            for line in &block.lines {
                // T-073：字符项与字形实例一一对应；映射文本来自块文本。
                let items = text_items(block, line);
                if items.is_empty() {
                    continue;
                }
                // 整行一个文本对象、整行一个 `TJ`：逐字 `Tm` 会让 pdftotext 按列序读，
                // 行序全乱（这是踩过的坑）。换字体时才断流并重新定位。
                c.push_str("BT\n0 g\n");
                let mut arr = String::new();
                let mut cur: Option<usize> = None;
                let mut last: Option<Length> = None;
                // **上一步**的宽度（1/1000 em）。渲染器在画完一个字之后按「这个字的
                // /Widths」前进，所以位移量必须用**前一个字**的宽度来算 —— 用当前字的
                // 宽度是错的（中文全是 1000 看不出来，一进拉丁字母就整行错位）。
                let mut last_w = 0i32;
                for item in &items {
                    let Some(&(bank, code)) = code_of.get(&item.gid).and_then(|list| {
                        list.iter()
                            .find(|(known, _)| known.as_str() == item.text.as_ref())
                            .map(|(_, code)| code)
                    }) else {
                        continue;
                    };
                    let sz_milli = item.size_milli;
                    let Some(&fi) = font_of.get(&(bank, sz_milli)) else {
                        continue;
                    };
                    if cur != Some(fi) {
                        if !arr.is_empty() {
                            let _ = writeln!(c, "[{arr}] TJ");
                            arr.clear();
                        }
                        let sz = Length::from_milli(sz_milli).to_pt_f64();
                        let _ = writeln!(c, "/F{fi} {sz:.4} Tf");
                        let (x, y) = crate::layout::page_point(res, item.x, line.baseline);
                        let (_, py) = to_pdf_space(x, y, h);
                        let _ = writeln!(c, "1 0 0 1 {x:.3} {py:.3} Tm");
                        cur = Some(fi);
                    } else if let Some(pv) = last {
                        // 位移量 = 前一个字的声明宽度 − 实际字距（单位：1/1000 em）。
                        // 正数在 PDF 里是**左移**（`TJ` 的数会从当前点减掉），
                        // 所以这里写 `w − 1000·dx/size`：字距比声明宽度大时得负数 → 右移。
                        let dx = (item.x - pv).milli() as f64;
                        let shift = f64::from(last_w) - 1000.0 * dx / f64::from(sz_milli);
                        if shift.abs() >= 0.0005 {
                            let _ = write!(arr, "{} ", tj_num(shift));
                        }
                    }
                    last = Some(item.x);
                    last_w = *code_width.get(&(bank, code)).unwrap_or(&0);
                    let _ = write!(arr, "<{code:02X}>");
                }
                if !arr.is_empty() {
                    let _ = writeln!(c, "[{arr}] TJ");
                }
                c.push_str("ET\n");
            }
        }
        streams.push(c.into_bytes());
    }
    if streams.is_empty() {
        streams.push(Vec::new());
    }

    // ---- 4b) 每页的 Rule 内容流（R-11，与 Type0 路径同一实现）----
    let rule_streams: Vec<String> = res
        .pages
        .iter()
        .map(|page| rule_content_stream(res, page, h))
        .collect();

    // ---- 4c) 图像通道（T-075，与 Type0 路径同一实现）----
    let channel = image_channel(res);
    let image_streams: Vec<String> = (0..res.pages.len())
        .map(|i| image_content_stream(res, i, h, &channel))
        .collect();

    // ---- 4d) 页眉页脚通道（TD-16）：有 Furniture 的页才建一条未压缩内容流，
    //          几何 = 字形轮廓填充（不进文本层）；无页眉页脚的文档这条流为空。
    let furniture_streams: Vec<String> = res
        .pages
        .iter()
        .map(|page| furniture_content_stream(res, page, font, h))
        .collect();

    // ---- 5) 组装对象表 ----
    let n = streams.len();
    let mut objs = ObjTable::new();
    let catalog_no = objs.reserve(); // 1
    let pages_no = objs.reserve(); // 2

    // 内容流（Flate）
    let content_nos: Vec<usize> = streams
        .iter()
        .map(|st| objs.stream(b" /Filter /FlateDecode", &deflate::zlib(st)))
        .collect();

    // 规则流：未压缩、`/Contents` 数组的第二条（正文之后画线）。
    // 没有 Rule 的页 `None` → 页对象保持单值 `/Contents`（字节与改前相同）。
    let rule_nos: Vec<Option<usize>> = rule_streams
        .iter()
        .map(|c| {
            if c.is_empty() {
                None
            } else {
                Some(objs.stream(b"", c.as_bytes()))
            }
        })
        .collect();

    // 图片段流：有图才建（与 Type0 同款，未压缩）。
    let image_nos: Vec<Option<usize>> = image_streams
        .iter()
        .map(|c| {
            if c.is_empty() {
                None
            } else {
                Some(objs.stream(b"", c.as_bytes()))
            }
        })
        .collect();

    // 页眉页脚流：与规则/图片段流同款（未压缩、有 Furniture 才建）。
    // `None` → 页对象保持原来的 `/Contents` 写法，无页眉页脚文档字节不变。
    let furniture_nos: Vec<Option<usize>> = furniture_streams
        .iter()
        .map(|c| {
            if c.is_empty() {
                None
            } else {
                Some(objs.stream(b"", c.as_bytes()))
            }
        })
        .collect();

    // 图像 XObject（文档级唯一，/ImN 与 channel.images 下标一致）。
    let image_obj_nos: Vec<usize> = channel
        .images
        .iter()
        .map(|img| write_image_xobject(&mut objs, img))
        .collect();

    // ToUnicode：每仓一份（同仓的各个字号共用码位表，共享同一个 CMap 对象）
    let mut cmap_of_bank: BTreeMap<u8, usize> = BTreeMap::new();
    for bank in used.keys().map(|&(b, _)| b).collect::<BTreeSet<u8>>() {
        let cmap = text.to_unicode_cmap(bank);
        // ToUnicode **不压缩**：KB 量级，压了省不了多少，却会让 `pdftotext` 的
        // 可诊断性（`grep beginbfchar`）与多处测试断言失效。
        let no = objs.stream(b"", cmap.as_bytes());
        cmap_of_bank.insert(bank, no);
    }

    // 每个「仓 × 字号」一个 Type3 字体
    // 每个「仓 × 字号」一个 Type3 字体；字体名 /F{i} 与上面的 font_of 序号一致。
    let mut font_nos: Vec<usize> = Vec::new();
    for (&(bank, size_milli), codes) in &used {
        // 先占字体对象号：字典正文要引用 CharProc 的对象号，而 CharProc 是后建的。
        let font_no = objs.reserve();
        let used_codes: Vec<u8> = codes.iter().copied().collect();
        let first = used_codes.first().copied().unwrap_or(0);
        let last = used_codes.last().copied().unwrap_or(0);
        let mut widths: Vec<String> = Vec::with_capacity(used_codes.len().max(1));
        // /Widths 必须覆盖 first..=last 的**每一格**（含未用码位），所以按区间填 0。
        let mut wvec: Vec<i32> = vec![0; usize::from(last.saturating_sub(first)) + 1];
        let mut charprocs = String::new();
        let mut encoding = String::new();
        let mut prev_code: Option<u8> = None;
        for &code in &used_codes {
            let gid = code_gid.get(&(bank, code)).copied().unwrap_or(0);
            let path = paths
                .get(&(gid, size_milli))
                .map(String::as_str)
                .unwrap_or("");
            // CharProc = `d0`（宽度）+ 该字形的轮廓 + 填充。
            // 轮廓字符串来自按 (gid, 字号) 的缓存 → 同一个字出现 200 次也只存一份。
            let wx = code_width.get(&(bank, code)).copied().unwrap_or(0);
            let mut body = format!("{wx} 0 d0\n");
            if !path.is_empty() {
                body.push_str(path);
                // 注意：`squash_zeros` 会去掉尾部空格，所以这里必须自己补一个分隔符，
                // 否则 `h` 会和 `f` 粘成 `hf`（PDF 解释器直接报 unknown keyword，整页空白）。
                body.push_str(" f\n");
            }
            let no = objs.stream(b" /Filter /FlateDecode", &deflate::zlib(body.as_bytes()));
            let _ = write!(charprocs, "/c{code:02X} {no} 0 R ");
            // `/Differences [1 /c01 /c02 7 /c07]`：只有**码位不连续**时才重写码号
            // （每次写数码都会重置编码计数器，所以中间跳号必须先写目标码）。
            if prev_code.map(|p| usize::from(p) + 1) != Some(usize::from(code)) {
                let _ = write!(encoding, "{code} ");
            }
            let _ = write!(encoding, "/c{code:02X} ");
            prev_code = Some(code);
            if let Some(slot) = wvec.get_mut(usize::from(code.saturating_sub(first))) {
                *slot = code_width.get(&(bank, code)).copied().unwrap_or(0);
            }
        }
        for v in &wvec {
            widths.push(v.to_string());
        }
        let cmap_no = cmap_of_bank.get(&bank).copied().unwrap_or(0);
        objs.set(
            font_no,
            format!(
                "<< /Type /Font /Subtype /Type3 /Name /F{} \
/FontBBox [{} {} {} {}] \
/FontMatrix [0.001 0 0 0.001 0 0] /CharProcs << {charprocs}>> \
/Encoding << /Type /Encoding /Differences [{first} {encoding}] >> \
/FirstChar {first} /LastChar {last} /Widths [{}] /Resources << >> \
/ToUnicode {cmap_no} 0 R >>",
                font_of.get(&(bank, size_milli)).copied().unwrap_or(0),
                pt(Length::from_milli(bbox.0)),
                pt(Length::from_milli(bbox.1)),
                pt(Length::from_milli(bbox.2)),
                pt(Length::from_milli(bbox.3)),
                widths.join(" ")
            )
            .into_bytes(),
        );
        font_nos.push(font_no);
    }
    let font_res: String = font_nos
        .iter()
        .enumerate()
        .map(|(i, no)| format!("/F{i} {no} 0 R "))
        .collect();

    // 页对象
    let mut page_nos: Vec<usize> = Vec::with_capacity(n);
    for (pi, (content_no, rule_no)) in content_nos.iter().zip(&rule_nos).enumerate() {
        // `/TrimBox` 与 Type0 路径同一语义：成品裁切框（印刷级，B-09）。
        // `/BleedBox` 同 Type0：`ExportOpts.bleed = Some(x)` 时才写（R-07）。
        // `/Contents`：有 Rule/图时写数组（正文流之后接规则流、图片段流），否则单值引用。
        let image_no = image_nos.get(pi).copied().flatten();
        let furniture_no = furniture_nos.get(pi).copied().flatten();
        let contents = contents_clause(*content_no, *rule_no, image_no, furniture_no);
        let xobjects = page_xobject_clause(
            channel.pages.get(pi).map(Vec::as_slice).unwrap_or(&[]),
            &image_obj_nos,
        );
        let resources = if xobjects.is_empty() {
            format!("/Resources << /Font << {font_res}>> >>")
        } else {
            format!("/Resources << /Font << {font_res}>> {xobjects} >>")
        };
        let no = objs.obj(
            format!(
                "<< /Type /Page /Parent {pages_no} 0 R /MediaBox [0 0 {w:.3} {h:.3}] \
/TrimBox [0 0 {w:.3} {h:.3}]{bleed_clause} \
{resources} {contents} >>"
            )
            .into_bytes(),
        );
        page_nos.push(no);
    }
    let kids: Vec<String> = page_nos.iter().map(|no| format!("{no} 0 R")).collect();
    objs.set(
        pages_no,
        format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).into_bytes(),
    );
    let outlines = write_outlines(&mut objs, &outline_entries(res), &page_nos);
    objs.set(catalog_no, catalog_body(pages_no, outlines));

    objs.finish(catalog_no)
}

// ---------------------------------------------------------------------------
// 印刷级：页面裁切框 + 书签树（B-09 / TD-19）
// ---------------------------------------------------------------------------
//
// `/TrimBox` 在两条路径的页对象里都写了（生产路径 Type0 与兜底 Type3 结构不同，
// 页面框语义相同）。`/BleedBox` 由同一处 `bleed_box_clause` 生成、两条路径都写
// （R-07：`ExportOpts.bleed = Some(x)` → `[-x -x w+x h+x]`；默认 `None` 不写）。

/// 一个待写入 `/Outlines` 的书签条目。
struct OutlineEntry {
    /// 标题层级 1..=3（来自 `BlockKind::heading_level`）。
    level: u8,
    /// 标题**首次**出现页在 `res.pages` 里的下标（`/Dest` 指向这一页）。
    page: usize,
    /// 标题文本。**T-073 起优先取 `Block::text`（块文本，逐字保真）**：含空白
    /// （KP 胶不产字形）与连字多码点（一个字形覆盖多个码点）都原样保留。
    ///
    /// 生成块（表格/目录/页码）的块文本为空，标题块永远不会是生成块，所以今天的
    /// 标题都走块文本；`last_cluster` 的字形反推只作为防御兜底保留（万一将来有
    /// 无块文本的标题块，宁可拿旧的不完整标题，也不产出空书签）。
    title: String,
    /// 上一个字形所属簇的起点；同一簇（连字/多字形簇）只取第一个字形的 `ch`。
    ///
    /// `LayoutResult` 的 `Block` 只带字形、**不带块文本**，所以书签标题只能从字形反推
    /// （规则与编辑层一致：`GlyphBox::cluster_start` 相同的字形属于同一簇）。已知限制：
    /// - 一个簇覆盖多个码点（拉丁连字 `fi`）时只能拿到首码点；
    /// - 空白在 KP 里是胶、不产生字形，所以标题里的空格会丢（TD-19 记录的落地限制）。
    last_cluster: Option<u32>,
}

/// 按文档顺序收集书签条目；同一标题块被拆到多页时合并成一条（页取首次出现处）。
fn outline_entries(res: &LayoutResult) -> Vec<OutlineEntry> {
    let mut entries: Vec<OutlineEntry> = Vec::new();
    // `BlockId` → entries 下标。跨页片段的 `Block::id` 不变，所以书签只出一条。
    let mut slot_of: BTreeMap<u32, usize> = BTreeMap::new();
    for (page_idx, page) in res.pages.iter().enumerate() {
        for block in &page.blocks {
            // 非标题块（Paragraph）不是书签：这是"条目数 == Heading 数"的唯一来源。
            let Some(level) = block.kind.heading_level() else {
                continue;
            };
            let slot = match slot_of.get(&block.id.0) {
                Some(&s) => s,
                None => {
                    entries.push(OutlineEntry {
                        level,
                        page: page_idx,
                        title: String::new(),
                        last_cluster: None,
                    });
                    let s = entries.len().saturating_sub(1);
                    slot_of.insert(block.id.0, s);
                    s
                }
            };
            let Some(entry) = entries.get_mut(slot) else {
                continue;
            };
            // T-073 / S-19 / ADR-0024：标题文本取**块文本**——这是"书签标题 == 源标题"
            // 的唯一正确来源（空白、连字多码点都在这份字符串里）。
            if !block.text.is_empty() {
                entry.title = block.text.clone();
                continue;
            }
            // 防御兜底：没有块文本时按簇首字形反推（旧行为；会丢空白与连字尾码点）。
            for line in &block.lines {
                for g in &line.glyphs {
                    if entry.last_cluster == Some(g.cluster_start) {
                        continue; // 同一簇只取一次
                    }
                    entry.last_cluster = Some(g.cluster_start);
                    entry.title.push(g.ch);
                }
            }
        }
    }
    entries
}

/// 标题文本 → PDF 字符串（`/Title` 用）。
///
/// 规则（PDF 32000-1 §7.9.2）：
/// - 纯 ASCII → 字面串 `(...)`，只转义 `\` `(` `)`；
/// - 含非 ASCII（中文必然）→ UTF-16BE 十六进制串，**必须**以 BOM `FEFF` 开头。
///   不这么做阅读器会按 PDFDocEncoding 解码，中文书签变乱码。
fn pdf_text_string(s: &str) -> String {
    if s.is_ascii() {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('(');
        for c in s.chars() {
            match c {
                '(' => out.push_str("\\("),
                ')' => out.push_str("\\)"),
                '\\' => out.push_str("\\\\"),
                _ => out.push(c),
            }
        }
        out.push(')');
        return out;
    }
    let mut out = String::from("<FEFF");
    for unit in s.encode_utf16() {
        let _ = write!(out, "{unit:04X}");
    }
    out.push('>');
    out
}

/// 写 `/Outlines` 书签树，返回根对象号；没有标题时返回 `None`（**不写空壳字典**）。
///
/// 树形状只由**文档顺序**决定：
/// - 深度 == 标题层级（`Heading1/2/3` → 1/2/3）；
/// - 父 = 文档顺序里最近的、层级更小的标题；层级跳级（1→3，中间没有 2）时挂到
///   那个更小的上级下（PDF 不要求层级连续，阅读器照样能展开）；
/// - `/Dest [<该标题首次出现页对象> 0 R /Fit]`，页对象号来自调用方的 `page_nos`。
///
/// `/Count` 按 PDF 32000-1 表 152/153（书签全展开时）：根 = **所有层级**的可见条目
/// 总数；每个条目 = 它下面所有层级的可见后代数（无后代不写）。
fn write_outlines(
    objs: &mut ObjTable,
    entries: &[OutlineEntry],
    page_nos: &[usize],
) -> Option<usize> {
    if entries.is_empty() {
        return None;
    }
    // 先占号再填正文：条目字典互相引用（父/子/前后），必须先把号都拿到。
    let root_no = objs.reserve();
    let item_nos: Vec<usize> = entries.iter().map(|_| objs.reserve()).collect();

    // 1) 父子关系：栈里只保留当前路径；跳级时父就是最近一个层级更小的标题。
    let mut parent: Vec<Option<usize>> = vec![None; entries.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        while let Some(&top) = stack.last() {
            let Some(t) = entries.get(top) else {
                break;
            };
            if t.level < e.level {
                break;
            }
            stack.pop();
        }
        parent[i] = stack.last().copied();
        stack.push(i);
    }

    // 2) 子列表 + 同级前驱/后继
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); entries.len()];
    let mut top: Vec<usize> = Vec::new();
    for (i, p) in parent.iter().enumerate() {
        match *p {
            Some(p) => {
                if let Some(list) = children.get_mut(p) {
                    list.push(i);
                }
            }
            None => top.push(i),
        }
    }
    let mut prev: Vec<Option<usize>> = vec![None; entries.len()];
    let mut next: Vec<Option<usize>> = vec![None; entries.len()];
    {
        let mut link = |siblings: &[usize]| {
            for pair in siblings.windows(2) {
                next[pair[0]] = Some(pair[1]);
                prev[pair[1]] = Some(pair[0]);
            }
        };
        link(&top);
        for list in &children {
            link(list);
        }
    }

    /// 某条目下所有层级的可见后代数（全展开时 = 全部后代）。
    fn descendants(i: usize, children: &[Vec<usize>]) -> usize {
        let Some(list) = children.get(i) else {
            return 0;
        };
        list.iter().map(|&c| 1 + descendants(c, children)).sum()
    }

    // 3) 每个条目一个对象。`/Parent` 必须指向根或父条目（不能缺）。
    for (i, e) in entries.iter().enumerate() {
        let page_no = page_nos.get(e.page).copied().unwrap_or(0);
        let parent_ref = parent[i]
            .and_then(|p| item_nos.get(p).copied())
            .unwrap_or(root_no);
        let mut body = format!(
            "<< /Title {} /Parent {parent_ref} 0 R /Dest [{page_no} 0 R /Fit]",
            pdf_text_string(&e.title)
        );
        if let Some(list) = children.get(i) {
            if let (Some(&first), Some(&last)) = (list.first(), list.last()) {
                if let (Some(&fno), Some(&lno)) = (item_nos.get(first), item_nos.get(last)) {
                    let _ = write!(
                        body,
                        " /First {fno} 0 R /Last {lno} 0 R /Count {}",
                        descendants(i, &children)
                    );
                }
            }
        }
        if let Some(no) = next[i].and_then(|n| item_nos.get(n).copied()) {
            let _ = write!(body, " /Next {no} 0 R");
        }
        if let Some(no) = prev[i].and_then(|p| item_nos.get(p).copied()) {
            let _ = write!(body, " /Prev {no} 0 R");
        }
        body.push_str(" >>");
        if let Some(&no) = item_nos.get(i) {
            objs.set(no, body.into_bytes());
        }
    }

    // 4) 根字典。`/Count` = 所有层级的可见条目总数（PDF 32000-1 表 152）。
    let mut root = String::from("<< /Type /Outlines");
    if let (Some(&first), Some(&last)) = (top.first(), top.last()) {
        if let (Some(&fno), Some(&lno)) = (item_nos.get(first), item_nos.get(last)) {
            let _ = write!(
                root,
                " /First {fno} 0 R /Last {lno} 0 R /Count {}",
                entries.len()
            );
        }
    }
    root.push_str(" >>");
    objs.set(root_no, root.into_bytes());
    Some(root_no)
}

/// 组装 `/Catalog` 正文：有书签时挂 `/Outlines` + `/PageMode /UseOutlines`；
/// 没有标题时**不写**（空壳字典会让"有没有目录"变成猜不出来的事）。
fn catalog_body(pages_no: usize, outlines: Option<usize>) -> Vec<u8> {
    match outlines {
        Some(no) => format!(
            "<< /Type /Catalog /Pages {pages_no} 0 R /Outlines {no} 0 R /PageMode /UseOutlines >>"
        )
        .into_bytes(),
        None => format!("<< /Type /Catalog /Pages {pages_no} 0 R >>").into_bytes(),
    }
}

/// 极简 PDF 对象表：`reserve`/`set` 让对象号与 `xref` 偏移在写盘时一次算清，
/// 避免"先算编号再算偏移"的双份算术（旧实现的对象号是手推的，加一种对象就得改一串）。
struct ObjTable {
    /// 每个元素是一个对象的正文（不含 `N 0 obj` / `endobj` 包装）；`None` = 已预留未填。
    objs: Vec<Option<Vec<u8>>>,
}

impl ObjTable {
    fn new() -> Self {
        Self { objs: Vec::new() }
    }

    /// 预留一个对象号（1 起），返回它。
    fn reserve(&mut self) -> usize {
        self.objs.push(None);
        self.objs.len()
    }

    /// 写入对象正文；对象号必须来自 `reserve`。
    fn set(&mut self, no: usize, body: Vec<u8>) {
        if let Some(slot) = self.objs.get_mut(no.saturating_sub(1)) {
            *slot = Some(body);
        }
    }

    /// 直接追加一个对象并返回对象号。
    fn obj(&mut self, body: Vec<u8>) -> usize {
        let no = self.reserve();
        self.set(no, body);
        no
    }

    /// 追加一个流对象（`/Length` 取 `data` 的**最终**长度：压缩后要传压缩后的字节数）。
    fn stream(&mut self, dict_extra: &[u8], data: &[u8]) -> usize {
        let mut v = format!("<< /Length {}", data.len()).into_bytes();
        v.extend_from_slice(dict_extra);
        v.extend_from_slice(b" >>\nstream\n");
        v.extend_from_slice(data);
        v.extend_from_slice(b"\nendstream");
        self.obj(v)
    }

    /// 写盘：`%PDF-1.4` + 对象体 + `xref` + `trailer`。
    fn finish(self, root: usize) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(b"%PDF-1.4\n");
        let mut offsets: Vec<usize> = Vec::with_capacity(self.objs.len());
        for (i, slot) in self.objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            match slot {
                Some(body) => out.extend_from_slice(body),
                // 预留未填：写一个空字典，保证 xref 偏移仍然指向一个合法对象。
                None => out.extend_from_slice(b"<< >>"),
            }
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", self.objs.len() + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for off in &offsets {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root {root} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                self.objs.len() + 1
            )
            .as_bytes(),
        );
        out
    }
}

/// DEFLATE（RFC 1951）+ zlib 容器（RFC 1950）。
///
/// 为什么自己写而不是引 `miniz_oxide`/`flate2`：`deny.toml` 对新增依赖要审（G3）。
/// 实现两级：
/// - **动态哈夫曼块**（BTYPE=10）：按本次数据统计符号频率再建码 —— 路径算子只有
///   十几个高频字符（数字、空格、`.`, `m`,`l`,`c`,`h`,`f`），动态码能把它们压到 4~5 位，
///   而 fixed 块对 literal 恒给 8 位（实测 fixed 只有 1.81×，动态 2.8×）。
/// - **fixed 块兜底**（BTYPE=01）：哈夫曼树深度超过 15（DEFLATE 上限）或符号不足两个时回退，
///   保证任何输入都能产出合法流。
///
/// 压缩结果用 `zlib.decompress` 独立验证（见 `tests/pdf_size.rs` 的 round-trip 断言）：
/// zlib 容器自带 adler32，解压成功即证明字节正确。
mod deflate {
    /// 最小匹配长度（RFC 1951 §3.2.5 的下限）。
    const MIN_MATCH: usize = 3;
    /// 最大匹配长度。
    const MAX_MATCH: usize = 258;
    /// 窗口（= 最大距离）。
    const WINDOW: usize = 32_768;
    /// 哈希桶位数（32768 个桶）。
    const HASH_BITS: u32 = 15;
    /// 哈希链最大深度。导出是**交互路径**：链深 96→24 实测体积只差 1.5%，耗时差 3 倍。
    const MAX_CHAIN: usize = 24;
    /// 哈夫曼码长上限（RFC 1951 §3.2.7）。
    const MAX_CODE_LEN: u8 = 15;
    /// 码长字母表上限（RFC 1951 §3.2.7：3 位 HCLEN 表用的是 7 位上限）。
    const MAX_CL_LEN: u8 = 7;

    /// RFC 1951 §3.2.6 的长度码表（257..=285）。
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    /// 长度码的额外位数。
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    /// 距离码表（0..=29）。
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    /// 距离码的额外位数。
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    /// 码长字母表的传输顺序（RFC 1951 §3.2.7）。
    const CL_ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];

    /// 位流写入器：DEFLATE 的位序是 **LSB 先**（哈夫曼码本身按 MSB 先写进位流）。
    struct BitWriter {
        out: Vec<u8>,
        acc: u32,
        nbits: u32,
    }

    impl BitWriter {
        fn new() -> Self {
            Self {
                out: Vec::new(),
                acc: 0,
                nbits: 0,
            }
        }

        /// 写 1 位（LSB 先）。
        fn bit(&mut self, on: bool) {
            if on {
                self.acc |= 1 << self.nbits;
            }
            self.nbits += 1;
            if self.nbits == 8 {
                self.out.push(self.acc as u8);
                self.acc = 0;
                self.nbits = 0;
            }
        }

        /// 写 `n` 位原始值（**LSB 先**：额外位、块头都走这个）。
        fn bits(&mut self, value: u32, n: u8) {
            for i in 0..n {
                self.bit((value >> i) & 1 == 1);
            }
        }

        /// 写哈夫曼码（**MSB 先**：RFC 1951 §3.1.1 的 "codes are packed starting with
        /// the most significant bit"）。写反了会产生"能读但解出来全是错的"字节流。
        fn huff(&mut self, code: u32, n: u8) {
            for i in (0..n).rev() {
                self.bit((code >> i) & 1 == 1);
            }
        }

        fn finish(mut self) -> Vec<u8> {
            if self.nbits > 0 {
                self.out.push(self.acc as u8);
            }
            self.out
        }
    }

    /// 一个 LZ77 记号。
    #[derive(Clone, Copy)]
    enum Tok {
        Lit(u8),
        Match { len: u16, dist: u16 },
    }

    /// zlib 的 adler32（RFC 1950 §9）。
    pub(crate) fn adler32(data: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for &x in data {
            a = (a + u32::from(x)) % 65_521;
            b = (b + a) % 65_521;
        }
        (b << 16) | a
    }

    /// 三字节哈希（同 zlib 的取法：乘魔数后取高位）。`bits` 是桶数的位数。
    fn hash3(d: &[u8], i: usize, bits: u32) -> usize {
        let v = u32::from(d[i]) | (u32::from(d[i + 1]) << 8) | (u32::from(d[i + 2]) << 16);
        (v.wrapping_mul(0x9E37_79B1) >> (32 - bits)) as usize
    }

    /// 按输入长度选哈希桶位数：小流（1.5 KB）开 32768 个桶要 memset 128 KB，
    /// 593 个流就是 76 MB 的无谓清零（实测把导出拖慢 15%）。
    fn hash_bits(n: usize) -> u32 {
        let mut bits = 8u32;
        while (1usize << bits) < n && bits < HASH_BITS {
            bits += 1;
        }
        bits
    }

    /// 长度 → 长度码槽位（0..29）。
    fn len_slot(len: usize) -> usize {
        let mut li = LEN_BASE.len() - 1;
        while li > 0 && usize::from(LEN_BASE[li]) > len {
            li -= 1;
        }
        li
    }

    /// 距离 → 距离码（0..29）。
    fn dist_slot(dist: usize) -> usize {
        let mut di = DIST_BASE.len() - 1;
        while di > 0 && usize::from(DIST_BASE[di]) > dist {
            di -= 1;
        }
        di
    }

    /// 在哈希链里找最长匹配（返回 `(长度, 距离)`）。
    fn find_match(data: &[u8], i: usize, head: &[i32], prev: &[i32], bits: u32) -> (usize, usize) {
        let n = data.len();
        if i + MIN_MATCH > n {
            return (0, 0);
        }
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        let limit = MAX_MATCH.min(n - i);
        let mut cand = match head.get(hash3(data, i, bits)) {
            Some(&c) => c,
            None => -1,
        };
        let mut chain = 0usize;
        while cand >= 0 && chain < MAX_CHAIN {
            let j = cand as usize;
            if i - j > WINDOW {
                break;
            }
            // 先比"能不能超过当前最优"，再逐字节比 —— 省掉大量无效比较
            if data[j + best_len] == data[i + best_len] {
                let mut l = 0usize;
                while l < limit && data[j + l] == data[i + l] {
                    l += 1;
                }
                if l > best_len {
                    best_len = l;
                    best_dist = i - j;
                    if l == limit {
                        break;
                    }
                }
            }
            cand = prev[j];
            chain += 1;
        }
        (best_len, best_dist)
    }

    /// LZ77（**惰性匹配**：当前匹配不比下一个位置更好时才落子，同 zlib 的 greedy+lazy）。
    fn lz77(data: &[u8]) -> Vec<Tok> {
        let n = data.len();
        let mut out: Vec<Tok> = Vec::new();
        if n < MIN_MATCH {
            out.extend(data.iter().map(|&b| Tok::Lit(b)));
            return out;
        }
        let bits = hash_bits(n);
        let mut head: Vec<i32> = vec![-1; 1 << bits];
        let mut prev: Vec<i32> = vec![-1; n];
        let insert = |i: usize, head: &mut Vec<i32>, prev: &mut Vec<i32>| {
            if i + MIN_MATCH <= n {
                let hsh = hash3(data, i, bits);
                if let (Some(p), Some(h)) = (prev.get_mut(i), head.get_mut(hsh)) {
                    *p = *h;
                    *h = i as i32;
                }
            }
        };
        let mut i = 0usize;
        while i < n {
            let (l1, d1) = find_match(data, i, &head, &prev, bits);
            if l1 >= MIN_MATCH {
                insert(i, &mut head, &mut prev);
                // 惰性：下一个位置能匹配得更长 → 当前位置先出一个 literal
                if i + 1 < n {
                    let (l2, _) = find_match(data, i + 1, &head, &prev, bits);
                    if l2 > l1 {
                        out.push(Tok::Lit(data[i]));
                        i += 1;
                        continue;
                    }
                }
                out.push(Tok::Match {
                    len: l1 as u16,
                    dist: d1 as u16,
                });
                let end = (i + l1).min(n);
                let mut k = i + 1;
                while k < end {
                    insert(k, &mut head, &mut prev);
                    k += 1;
                }
                i = end;
            } else {
                insert(i, &mut head, &mut prev);
                out.push(Tok::Lit(data[i]));
                i += 1;
            }
        }
        out
    }

    /// 哈夫曼码长（不超过 `max_len`）。符号数 < 2 或树太深时返回 `None`（调用方退回 fixed 块）。
    ///
    /// 用二叉堆合并（O(n log n)）。**别改成每轮线性扫最小值**：593 个 CharProc 流
    /// × 286 个符号的二次循环实测让导出慢了 3 倍（导出是交互路径，不是离线批处理）。
    fn huff_lengths(freqs: &[u32], max_len: u8) -> Option<Vec<u8>> {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;

        let n = freqs.len();
        let mut lens = vec![0u8; n];
        let syms: Vec<usize> = (0..n).filter(|&i| freqs[i] > 0).collect();
        if syms.len() < 2 {
            return None;
        }
        let mut heap: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::with_capacity(syms.len());
        for (k, &sym) in syms.iter().enumerate() {
            heap.push(Reverse((u64::from(freqs[sym]), k)));
        }
        // 叶子节点 0..syms.len()，内部节点从 syms.len() 起；只需要父指针就能算深度。
        let mut parent: Vec<i32> = vec![-1; syms.len()];
        let mut next = syms.len();
        while heap.len() > 1 {
            let Some(Reverse((wa, ia))) = heap.pop() else {
                break;
            };
            let Some(Reverse((wb, ib))) = heap.pop() else {
                break;
            };
            parent.push(-1);
            let new = next;
            next += 1;
            if let Some(slot) = parent.get_mut(ia) {
                *slot = new as i32;
            }
            if let Some(slot) = parent.get_mut(ib) {
                *slot = new as i32;
            }
            heap.push(Reverse((wa + wb, new)));
        }
        let mut deepest = 0u8;
        for (k, &sym) in syms.iter().enumerate() {
            let mut depth = 0u8;
            let mut cur = k;
            while let Some(&p) = parent.get(cur) {
                if p < 0 {
                    break;
                }
                cur = p as usize;
                depth = depth.saturating_add(1);
            }
            deepest = deepest.max(depth);
            lens[sym] = depth.max(1);
        }
        if deepest > max_len {
            return None;
        }
        Some(lens)
    }

    /// 规范化哈夫曼码（RFC 1951 §3.2.2）：给每个符号分配码值。
    fn canon_codes(lens: &[u8]) -> Vec<u32> {
        let maxbits = usize::from(*lens.iter().max().unwrap_or(&0));
        let mut bl_count = vec![0u32; maxbits + 1];
        for &l in lens {
            if l > 0 {
                bl_count[usize::from(l)] += 1;
            }
        }
        let mut next_code = vec![0u32; maxbits + 2];
        let mut code = 0u32;
        for bits in 1..=maxbits {
            code = (code + bl_count[bits - 1]) << 1;
            next_code[bits] = code;
        }
        let mut out = vec![0u32; lens.len()];
        for (i, &l) in lens.iter().enumerate() {
            if l > 0 {
                out[i] = next_code[usize::from(l)];
                next_code[usize::from(l)] += 1;
            }
        }
        out
    }

    /// 把码长序列 RLE 成 `(符号, 额外值, 额外位数)`，并统计 19 个码长符号的频率。
    fn rle_code_lengths(all: &[u8]) -> (Vec<(u8, u32, u8)>, Vec<u32>) {
        let mut out: Vec<(u8, u32, u8)> = Vec::new();
        let mut freq = vec![0u32; 19];
        let mut i = 0usize;
        let push =
            |sym: u8, extra: u32, bits: u8, out: &mut Vec<(u8, u32, u8)>, freq: &mut Vec<u32>| {
                out.push((sym, extra, bits));
                freq[usize::from(sym)] += 1;
            };
        while i < all.len() {
            let v = all[i];
            let mut run = 1usize;
            while i + run < all.len() && all[i + run] == v {
                run += 1;
            }
            if v == 0 {
                let mut r = run;
                while r >= 11 {
                    let take = r.min(138);
                    push(18, (take - 11) as u32, 7, &mut out, &mut freq);
                    r -= take;
                }
                if r >= 3 {
                    push(17, (r - 3) as u32, 3, &mut out, &mut freq);
                    r = 0;
                }
                for _ in 0..r {
                    push(0, 0, 0, &mut out, &mut freq);
                }
            } else {
                push(v, 0, 0, &mut out, &mut freq);
                let mut r = run - 1;
                while r >= 3 {
                    let take = r.min(6);
                    push(16, (take - 3) as u32, 2, &mut out, &mut freq);
                    r -= take;
                }
                for _ in 0..r {
                    push(v, 0, 0, &mut out, &mut freq);
                }
            }
            i += run;
        }
        (out, freq)
    }

    /// 写 literal/长度码（fixed 块，RFC 1951 §3.2.6）。
    fn put_fixed_lit(bw: &mut BitWriter, sym: u32) {
        if sym < 144 {
            bw.huff(0x30 + sym, 8);
        } else if sym < 256 {
            bw.huff(0x190 + (sym - 144), 9);
        } else if sym < 280 {
            bw.huff(sym - 256, 7);
        } else {
            bw.huff(0xC0 + (sym - 280), 8);
        }
    }

    /// 长度码的额外位。**必须紧跟在长度码之后、距离码之前**（RFC 1951 §3.2.5 的顺序：
    /// 长度码 → 长度额外位 → 距离码 → 距离额外位）。顺序写反了，解码器会把长度额外位
    /// 当成距离码读，报 "invalid distance too far back"。
    fn write_len_extra(bw: &mut BitWriter, len: u16) {
        let li = len_slot(usize::from(len));
        let lebits = LEN_EXTRA[li];
        if lebits > 0 {
            bw.bits(u32::from(len) - u32::from(LEN_BASE[li]), lebits);
        }
    }

    /// 距离码的额外位（跟在距离码之后）。
    fn write_dist_extra(bw: &mut BitWriter, dist: u16) {
        let di = dist_slot(usize::from(dist));
        let debit = DIST_EXTRA[di];
        if debit > 0 {
            bw.bits(u32::from(dist) - u32::from(DIST_BASE[di]), debit);
        }
    }

    /// fixed 哈夫曼块（BTYPE=01）：兜底路径。
    fn write_fixed(toks: &[Tok]) -> BitWriter {
        let mut bw = BitWriter::new();
        bw.bit(true); // BFINAL
        bw.bits(1, 2); // BTYPE=01
        for tok in toks {
            match *tok {
                Tok::Lit(b) => put_fixed_lit(&mut bw, u32::from(b)),
                Tok::Match { len, dist } => {
                    put_fixed_lit(&mut bw, 257 + len_slot(usize::from(len)) as u32);
                    write_len_extra(&mut bw, len);
                    // 距离码在 fixed 块里是 5 位原始值
                    bw.huff(dist_slot(usize::from(dist)) as u32, 5);
                    write_dist_extra(&mut bw, dist);
                }
            }
        }
        put_fixed_lit(&mut bw, 256);
        bw
    }

    /// 动态哈夫曼块（BTYPE=10）。任何一步不满足 RFC 约束时返回 `None`。
    fn write_dynamic(toks: &[Tok]) -> Option<BitWriter> {
        let mut lit_freq = vec![0u32; 286];
        let mut dist_freq = vec![0u32; 30];
        for tok in toks {
            match *tok {
                Tok::Lit(b) => lit_freq[usize::from(b)] += 1,
                Tok::Match { len, dist } => {
                    lit_freq[257 + len_slot(usize::from(len))] += 1;
                    dist_freq[dist_slot(usize::from(dist))] += 1;
                }
            }
        }
        lit_freq[256] += 1; // 块结束符
        let lit_len = huff_lengths(&lit_freq, MAX_CODE_LEN)?;
        let dist_len = huff_lengths(&dist_freq, MAX_CODE_LEN)?;
        let hlit = lit_len
            .iter()
            .rposition(|&l| l > 0)
            .map(|i| i + 1)
            .unwrap_or(1)
            .max(257);
        let hdist = dist_len
            .iter()
            .rposition(|&l| l > 0)
            .map(|i| i + 1)
            .unwrap_or(1);
        let mut all: Vec<u8> = Vec::with_capacity(hlit + hdist);
        all.extend_from_slice(&lit_len[..hlit]);
        all.extend_from_slice(&dist_len[..hdist]);
        let (cl_syms, cl_freq) = rle_code_lengths(&all);
        let cl_len = huff_lengths(&cl_freq, MAX_CL_LEN)?;
        let hclen = CL_ORDER
            .iter()
            .rposition(|&s| cl_len[s] > 0)
            .map(|i| i + 1)
            .unwrap_or(4)
            .max(4);
        let lit_code = canon_codes(&lit_len);
        let dist_code = canon_codes(&dist_len);
        let cl_code = canon_codes(&cl_len);

        let mut bw = BitWriter::new();
        bw.bit(true); // BFINAL
        bw.bits(2, 2); // BTYPE=10
        bw.bits((hlit - 257) as u32, 5);
        bw.bits((hdist - 1) as u32, 5);
        bw.bits((hclen - 4) as u32, 4);
        // 注意：HCLEN+4 个码长是**定长 3 位原始值**（不是哈夫曼码）。
        // 写成 `huff(cl_code[s], cl_len[s])` 会让 len=0 的项一位都不写，
        // 解码器的比特流从此错位（zlib 报 "invalid code lengths set"）。
        for &s in CL_ORDER.iter().take(hclen) {
            bw.bits(u32::from(cl_len[s]), 3);
        }
        for &(sym, extra, ebits) in &cl_syms {
            bw.huff(cl_code[usize::from(sym)], cl_len[usize::from(sym)]);
            if ebits > 0 {
                bw.bits(extra, ebits);
            }
        }
        for tok in toks {
            match *tok {
                Tok::Lit(b) => bw.huff(lit_code[usize::from(b)], lit_len[usize::from(b)]),
                Tok::Match { len, dist } => {
                    let ls = 257 + len_slot(usize::from(len));
                    bw.huff(lit_code[ls], lit_len[ls]);
                    write_len_extra(&mut bw, len);
                    let di = dist_slot(usize::from(dist));
                    bw.huff(dist_code[di], dist_len[di]);
                    write_dist_extra(&mut bw, dist);
                }
            }
        }
        bw.huff(lit_code[256], lit_len[256]);
        Some(bw)
    }

    /// 把一个字节流压成 zlib 流（`/FlateDecode` 要的就是这个容器）。
    pub fn zlib(data: &[u8]) -> Vec<u8> {
        // CMF=0x78（deflate, 32K 窗口）、FLG=0x9C（默认级别、无预设字典）：
        // (0x78 << 8 | 0x9C) % 31 == 0，校验位合法。
        let mut out: Vec<u8> = vec![0x78, 0x9C];
        let toks = lz77(data);
        let body = match write_dynamic(&toks) {
            Some(bw) => bw.finish(),
            None => write_fixed(&toks).finish(),
        };
        out.extend_from_slice(&body);
        out.extend_from_slice(&adler32(data).to_be_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_zlib_header_and_adler() {
        let z = deflate::zlib(b"");
        assert_eq!(z[0], 0x78, "zlib CMF");
        assert_eq!(
            (u32::from(z[0]) << 8) | u32::from(z[1]),
            0x789C,
            "zlib CMF+FLG"
        );
        assert_eq!((0x789Cu32) % 31, 0, "zlib FCHECK 必须让整字模 31 为 0");
        assert_eq!(&z[z.len() - 4..], &[0, 0, 0, 1], "adler32(空) 必须是 1");
    }

    #[test]
    fn test_zlib_adler_covers_input() {
        let data = "Matia PDF 体积测试 0123456789".as_bytes();
        let z = deflate::zlib(data);
        let got = u32::from_be_bytes([
            z[z.len() - 4],
            z[z.len() - 3],
            z[z.len() - 2],
            z[z.len() - 1],
        ]);
        assert_eq!(
            got,
            deflate::adler32(data),
            "adler32 必须覆盖原始数据（解压后校验靠它）"
        );
    }

    #[test]
    fn test_tj_num_real_precision() {
        // 整数位移只有 1/1000 em 粒度；这里必须是实数
        assert_eq!(tj_num(-0.375), "-0.375");
        assert_eq!(tj_num(12.5), "12.5");
        assert_eq!(tj_num(0.0), "0");
        assert_eq!(tj_num(-0.000_04), "0", "负零要归一成 0");
        assert_eq!(tj_num(1000.0), "1000");
    }

    #[test]
    fn test_squash_zeros_keeps_value() {
        // 去尾零只改写法，不改值：解析回来必须相等
        let ops = "121.000 191.500 m -0.500 0.000 l h ";
        let s = squash_zeros(ops);
        assert_eq!(s, "121 191.5 m -0.5 0 l h");
        // 数值比较必须把整数也算进来（`121` 和 `121.000` 是同一个数，只是写法不同）
        let nums =
            |t: &str| -> Vec<f64> { t.split(' ').filter_map(|x| x.parse::<f64>().ok()).collect() };
        assert_eq!(nums(ops), nums(&s), "去尾零不得改变任何数值");
    }

    #[test]
    fn test_glyph_unit_is_absolute_em_not_milli_pt() {
        // 10.5pt 下 1 em = 10500 毫点 = 1000 字形单位
        assert_eq!(
            glyph_unit(10_500, 10_500),
            1_000_000,
            "1 em 必须是 1000 单位（存成毫单位）"
        );
        assert_eq!(glyph_unit(5_250, 10_500), 500_000, "半 em = 500 单位");
        // 18pt 下同样的 em 比例：坐标随字号线性缩放
        assert_eq!(
            glyph_unit(9_594, 18_000),
            533_000,
            "9.594pt/18pt = 0.533 em"
        );
        // 负坐标保号（旧实现踩过的坑：y 轴镜像）
        assert_eq!(
            glyph_unit(-969, 18_000),
            -53_833,
            "-0.969pt/18pt = -0.0538 em"
        );
        // 0 号字号不得除零
        assert_eq!(glyph_unit(123, 0), 123);
    }
}
