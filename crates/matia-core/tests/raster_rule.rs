// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **R-29①：GUI 光栅器消费 `PageItem::Rule`**（三线表框线在软件窗口可见）。
//!
//! 这条验收链的四个判据：
//! 1. [`test_raster_rule_is_drawn`]：已知 Rule → 指定的像素行有墨、行上下无墨、
//!    左右边界精确；Rule 移除后 ink 回到基线（纯白）；
//! 2. [`test_raster_rule_matches_export_geometry`]：raster 的墨行与导出几何同口径
//!    （L1→L2 走 `layout::page_point`、线中心 = `top + thickness/2`），手算值对照；
//! 3. [`test_raster_partial_equals_full_with_rules`]：**局部矩形光栅化 == 整页光栅化
//!    同区域逐字节**（与 T-E7 局部重绘的既有不变量一致），且含 Rule；
//! 4. [`test_raster_without_items_unchanged`]：`items` 为空的样张（`bench/a10-minimal`）
//!    像素与改前基线逐字节相同（I2：无表格文档产物零变化）。
//!
//! 坐标口径见 `docs/dev/coordinate-contract.md`：L1（版心左上、y 向下、1/1000pt）
//! → L2（纸张左上、y 向下、pt）→ L3（画布像素）。测试里的"手算"一律只依赖
//! **公开契约**（`page_point`、`PageSetup` 与"scale=min(宽比,高比)、纸张居中"），
//! 不调用任何光栅器内部函数。

use matia_core::container::MtaArchive;
use matia_core::doc::{Node, NodeProps, Tree, SUPPORTED_FORMAT};
use matia_core::geom::Length;
use matia_core::layout::{page_point, LayoutResult, Page, PageItem, PageSetup};
use matia_core::page::Grid;
use matia_core::raster::{RasterImage, RasterRect, Renderer};
use std::path::{Path, PathBuf};

/// 画布尺寸取桌面壳层常用值（1024×1448，A4 近似满幅）。
const CANVAS_W: u32 = 1024;
const CANVAS_H: u32 = 1448;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 生产字体（`assets/fonts/FONTS.md` 的正文中文字体）。缺字体时返回 `None`，
/// 测试**跳过**（与 `raster.rs` 既有单测同一惯例；CI 有字体时必须真跑）。
fn font_bytes() -> Option<Vec<u8>> {
    let bytes =
        std::fs::read(repo_root().join("assets/fonts/SourceHanSerifSC-Regular.otf")).ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

/// 一页的 `LayoutResult`（无块、只有指定的 Rule）——把光栅器从排版里隔离出来。
fn one_page_with_rules(setup: PageSetup, rules: &[(Length, Length)]) -> LayoutResult {
    let items = rules
        .iter()
        .map(|&(top, thickness)| PageItem::Rule { top, thickness })
        .collect();
    LayoutResult {
        setup,
        pages: vec![Page {
            blocks: Vec::new(),
            grid: Grid::new(Length::from_milli(5_000), Length::ZERO),
            items,
        }],
        glyph_count: 0,
    }
}

/// 一段正文 → 语义树（真实排版，用来测"文字 + Rule"的局部重绘一致性）。
fn paragraph_tree(text: &str) -> Tree {
    Tree {
        nodes: vec![Node {
            id: "par-0001".into(),
            kind: "Paragraph".into(),
            parent: None,
            unknown: false,
            text: text.into(),
            props: NodeProps::default(),
        }],
        format_version: SUPPORTED_FORMAT,
    }
}

/// **手算 L2→L3**（`docs/dev/coordinate-contract.md` §1.5）：纸张等比缩放后居中。
///
/// 只依赖页面设置与画布尺寸，不读任何光栅器状态——这是"独立手算"的落点。
fn l2_to_px(setup: &PageSetup, w: u32, h: u32, x_pt: f64, y_pt: f64) -> (f64, f64) {
    let page_w = setup.width.to_pt_f64();
    let page_h = setup.height.to_pt_f64();
    let scale = (f64::from(w) / page_w).min(f64::from(h) / page_h);
    let origin_x = (f64::from(w) - page_w * scale) * 0.5;
    let origin_y = (f64::from(h) - page_h * scale) * 0.5;
    (origin_x + x_pt * scale, origin_y + y_pt * scale)
}

/// 手算一条 Rule 的 **L2 线带**（与 `render/pdf.rs`、`render/svg.rs` 同一条公式）：
/// `x ∈ [margin, margin+content_width]`、`y ∈ [margin+top, margin+top+thickness]`。
///
/// 返回 `(x0_pt, y_band_top_pt, x1_pt, y_band_bottom_pt)`。
fn l2_rule_band(setup: &PageSetup, top: Length, thickness: Length) -> (f64, f64, f64, f64) {
    let margin = setup.margin.to_pt_f64();
    let content_w = setup.content_width().to_pt_f64();
    (
        margin,
        margin + top.to_pt_f64(),
        margin + content_w,
        margin + top.to_pt_f64() + thickness.to_pt_f64(),
    )
}

/// 手算一条 Rule 的**像素行带**：`(x0_px, x1_px, top_px, rows)`。
///
/// 取整口径是 R-29① 的公开契约（见 `raster::draw_rule` 文档）：
/// 线宽 `rows = round(thickness × scale)`（下限 1px），整条像素带在真实线带内居中，
/// 左右缘各自四舍五入。
fn expected_px_band(
    setup: &PageSetup,
    w: u32,
    h: u32,
    top: Length,
    thickness: Length,
) -> (i64, i64, i64, i64) {
    let (x0_pt, y0_pt, x1_pt, y1_pt) = l2_rule_band(setup, top, thickness);
    let (x0_px, _) = l2_to_px(setup, w, h, x0_pt, 0.0);
    let (x1_px, _) = l2_to_px(setup, w, h, x1_pt, 0.0);
    let (_, top_px) = l2_to_px(setup, w, h, 0.0, y0_pt);
    let (_, bottom_px) = l2_to_px(setup, w, h, 0.0, y1_pt);
    let band_h = bottom_px - top_px;
    let rows = (band_h.round() as i64).max(1);
    let top_rounded = (top_px + (band_h - rows as f64) * 0.5).round() as i64;
    (
        x0_px.round() as i64,
        x1_px.round() as i64,
        top_rounded,
        rows,
    )
}

/// 有墨（灰度 > 0，不看阈值）的行号。
fn ink_rows(img: &RasterImage) -> Vec<usize> {
    let w = img.width as usize;
    (0..img.height as usize)
        .filter(|&y| img.gray[y * w..(y + 1) * w].iter().any(|&v| v > 0))
        .collect()
}

/// 指定行里"整行宽度范围内"有墨的列号。
fn ink_cols(img: &RasterImage, y: usize) -> Vec<usize> {
    let w = img.width as usize;
    (0..w).filter(|&x| img.gray[y * w + x] > 0).collect()
}

/// 整页图里 `rect` 区域的灰度子块（局部 == 整页逐字节比较的另一半）。
fn sub_gray(full: &RasterImage, rect: RasterRect) -> Vec<u8> {
    let mut out = Vec::with_capacity(rect.width as usize * rect.height as usize);
    for row in 0..rect.height as usize {
        let y = rect.y as usize + row;
        let start = y * full.width as usize + rect.x as usize;
        out.extend_from_slice(&full.gray[start..start + rect.width as usize]);
    }
    out
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

// ---------------------------------------------------------------------------
// 判据 1：Rule 真的画出来了，且像素位置/边界可手算
// ---------------------------------------------------------------------------

/// **Rule 落墨**：A4 上一条已知 `(top, thickness)` 必须落在手算的像素行/列上。
///
/// 断言链（任何一条红都说明 GUI 里三线表的线位置或粗细错了）：
/// - 有墨的行**恰好**是手算的 `rows` 行（`rows = round(thickness × scale)`）→ 行上下无墨；
/// - 每个墨行里 `[x0, x1)` 全部 **255**（实心黑，与导出的实心线一致），
///   列 `x0-1` / `x1` 是 0 → 左右边界精确；
/// - 墨像素总数 = `rows × (x1-x0)`（没有半覆盖灰阶，整行整列）；
/// - 移除这条 Rule 后与改前基线（空页纯白）**逐字节相同**。
#[test]
fn test_raster_rule_is_drawn() {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let r = Renderer::new(&bytes).expect("字体必须可解析");
    let setup = PageSetup::a4_default();
    // A4 默认：210×297mm、边距 25mm。Rule：版心内 70pt 处、1.5pt 粗的一整条。
    let top = Length::from_milli(70_000);
    let thickness = Length::from_milli(1_500);

    let empty = one_page_with_rules(setup, &[]);
    let baseline = r
        .rasterize(&empty, 0, CANVAS_W, CANVAS_H)
        .expect("空页必须能出图");
    assert_eq!(baseline.ink_pixels(0), 0, "前提：基线空页必须纯白");

    let mut ruled = empty.clone();
    ruled.pages[0].items.push(PageItem::Rule { top, thickness });
    let img = r
        .rasterize(&ruled, 0, CANVAS_W, CANVAS_H)
        .expect("含 Rule 的页必须能出图");

    let (x0, x1, row0, rows) = expected_px_band(&setup, CANVAS_W, CANVAS_H, top, thickness);
    assert!(
        x0 > 0 && x1 < i64::from(CANVAS_W) && row0 > 0 && row0 + rows < i64::from(CANVAS_H),
        "夹具前提：整条 Rule（含前后各一行）必须落在画布内，实得 x=[{x0},{x1}) y=[{row0},{}]",
        row0 + rows
    );
    assert!(
        rows >= 2,
        "夹具前提：1.5pt 在 A4@1024×1448 下应至少 2px 高（实得 {rows}）"
    );

    // ① 有墨的行恰好是手算行带（多一行少一行都不行）
    let expected_rows: Vec<usize> = (row0..row0 + rows).map(|y| y as usize).collect();
    assert_eq!(
        ink_rows(&img),
        expected_rows,
        "有墨的行必须恰好是手算的行带 {row0}..{}（上下不得有墨）",
        row0 + rows
    );

    // ② 行上下无墨：行带上一行、下一行逐像素确认
    for y in [row0 - 1, row0 + rows] {
        let y = y as usize;
        for x in 0..CANVAS_W as usize {
            assert_eq!(
                img.gray[y * CANVAS_W as usize + x],
                0,
                "行带外的行 {y} 不得有墨（列 {x}）"
            );
        }
    }

    // ③ 左右边界精确 + 实心黑
    for y in row0..row0 + rows {
        let y = y as usize;
        for x in x0..x1 {
            assert_eq!(
                img.gray[y * CANVAS_W as usize + x as usize],
                255,
                "线内像素必须是全墨（行 {y}、列 {x}）"
            );
        }
        assert_eq!(
            ink_cols(&img, y).first().copied(),
            Some(x0 as usize),
            "行 {y} 的左边界必须是手算的 {x0}"
        );
        assert_eq!(
            ink_cols(&img, y).last().copied(),
            Some(x1 as usize - 1),
            "行 {y} 的右边界必须是手算的 {}",
            x1 - 1
        );
    }

    // ④ 墨像素总数 = 行数 × 列数（整行整列、无半覆盖像素）
    let expected_ink = (rows * (x1 - x0)) as usize;
    assert!(
        expected_ink > 900,
        "夹具前提：线长应接近版心宽（实得 {expected_ink}）"
    );
    assert_eq!(
        img.ink_pixels(0),
        expected_ink,
        "墨像素数必须 = 行数({rows}) × 列数({})",
        x1 - x0
    );

    // ⑤ 移除 Rule → 回到改前基线（逐字节；ink 数自然相等）
    let removed = one_page_with_rules(setup, &[]);
    let after_remove = r
        .rasterize(&removed, 0, CANVAS_W, CANVAS_H)
        .expect("移除 Rule 后必须能出图");
    assert_eq!(
        after_remove.ink_pixels(0),
        baseline.ink_pixels(0),
        "Rule 移除后 ink 数必须回到基线"
    );
    assert_eq!(
        after_remove.gray, baseline.gray,
        "Rule 移除后必须与基线逐字节相同"
    );
}

// ---------------------------------------------------------------------------
// 判据 2：raster 的 Rule 几何与导出同口径（page_point + top+thickness/2）
// ---------------------------------------------------------------------------

/// **与导出的 Rule 几何一致**：墨像素带必须落在 `page_point(res, 0, top) + thickness/2`
/// 经坐标契约换算出的位置上（PDF/SVG 的线中心公式）。
///
/// 这里不读任何光栅器内部量：L2 来自公开的 `layout::page_point`，L2→L3 用本文件
/// 独立实现的"scale=min(宽比,高比)、纸张居中"公式，再用像素扫描反查墨的行/列。
#[test]
fn test_raster_rule_matches_export_geometry() {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let r = Renderer::new(&bytes).expect("字体必须可解析");
    let setup = PageSetup::a4_default();
    let top = Length::from_milli(120_000); // 版心内 120pt
    let thickness = Length::from_milli(1_000); // 1pt
    let res = one_page_with_rules(setup, &[(top, thickness)]);

    // 换一个画布尺寸（800×1131，约 97 DPI）再验一次：几何不能依赖某个固定缩放。
    let (cw, ch) = (800u32, 1131u32);
    let img = r.rasterize(&res, 0, cw, ch).expect("整页光栅化");

    // ① 手算（导出同口径）：L1→L2 用 page_point，线中心 = L2 线带顶 + thickness/2
    let (l2_x0, l2_y_band) = page_point(&res, Length::ZERO, top);
    let (l2_x1, _) = page_point(&res, res.setup.content_width(), top);
    let center_pt = l2_y_band + thickness.to_pt_f64() * 0.5;
    let (exp_x0, exp_center) = l2_to_px(&setup, cw, ch, l2_x0, center_pt);
    let (exp_x1, _) = l2_to_px(&setup, cw, ch, l2_x1, center_pt);
    let (_, exp_top) = l2_to_px(&setup, cw, ch, 0.0, center_pt - thickness.to_pt_f64() * 0.5);
    let (_, exp_bottom) = l2_to_px(&setup, cw, ch, 0.0, center_pt + thickness.to_pt_f64() * 0.5);

    // ② 墨行扫描（不读实现）：行数 = round(线宽 px)；中心与手算差 ≤ 0.5px
    let rows = ink_rows(&img);
    let exp_rows = ((exp_bottom - exp_top).round() as i64).max(1);
    assert_eq!(
        rows.len() as i64,
        exp_rows,
        "墨行数必须 = round(thickness × scale) = {exp_rows}"
    );
    let first = *rows.first().expect("必须有墨行") as f64;
    let measured_center = first + rows.len() as f64 * 0.5;
    assert!(
        (measured_center - exp_center).abs() <= 0.5,
        "墨带中心 {measured_center} 必须与导出几何的线中心 {exp_center} 差 ≤ 0.5px"
    );

    // ③ x 方向：版心左缘 → 右缘（左右各差 ≤ 1px 的取整）
    let cols = ink_cols(&img, rows[0]);
    let col_first = *cols.first().expect("线必须有左端点") as f64;
    let col_last = *cols.last().expect("线必须有右端点") as f64;
    assert!(
        (col_first - exp_x0).abs() <= 1.0,
        "线左缘 {col_first} 必须与 page_point 手算的 {exp_x0} 差 ≤ 1px"
    );
    assert!(
        (col_last - (exp_x1 - 1.0)).abs() <= 1.0,
        "线右缘 {col_last} 必须与 page_point 手算的 {} 差 ≤ 1px",
        exp_x1 - 1.0
    );
    // 线带中心上下各留 1px 之外不得有墨（纵向没有第二处墨）
    assert_eq!(
        rows,
        (rows[0]..rows[0] + rows.len()).collect::<Vec<_>>(),
        "墨行必须连续（一条水平线）"
    );
}

// ---------------------------------------------------------------------------
// 判据 3：局部矩形光栅化 == 整页光栅化的同区域（逐字节），且 Rule 参与其中
// ---------------------------------------------------------------------------

/// **局部重绘不变量**：同一页（含文字 + 3 条 Rule）的 `rasterize_rect(rect)` 必须与
/// 整页 `rasterize` 的该矩形**逐字节相同**——4 种矩形：整条线、线内横向裁剪、
/// 文字+线的跨内容区、纸边白区。
///
/// 负控制价值：若 Rule 在局部路径里被跳过（或按子画布相对坐标画错位），这里立刻红。
#[test]
fn test_raster_partial_equals_full_with_rules() {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let r = Renderer::new(&bytes).expect("字体必须可解析");
    let setup = PageSetup::a4_default();
    let tree = paragraph_tree("含表格三线框线的页面，局部重绘必须与整页逐字节一致。");
    let mut res = r.layout(&tree, &setup).expect("正常排版必须成功");
    assert_eq!(res.pages.len(), 1, "夹具前提：这段正文只排 1 页");

    // 三条不同 top/thickness 的 Rule（模拟三线表的顶线/表头下线/底线）
    let rules = [
        (Length::from_milli(120_000), Length::from_milli(1_000)),
        (Length::from_milli(300_000), Length::from_milli(1_500)),
        (Length::from_milli(500_000), Length::from_milli(750)),
    ];
    for &(top, thickness) in &rules {
        res.pages[0].items.push(PageItem::Rule { top, thickness });
    }

    let full = r
        .rasterize(&res, 0, CANVAS_W, CANVAS_H)
        .expect("整页光栅化");
    // 不含 Rule 的同一页：用于证明"多出来的墨"恰好是线本身
    let mut text_only = res.clone();
    text_only.pages[0].items.clear();
    let base = r
        .rasterize(&text_only, 0, CANVAS_W, CANVAS_H)
        .expect("纯文字页光栅化");
    assert!(base.ink_pixels(0) > 0, "前提：正文必须真的有墨");
    let mut rule_ink = 0usize;
    for &(top, thickness) in &rules {
        let (x0, x1, row0, rows) = expected_px_band(&setup, CANVAS_W, CANVAS_H, top, thickness);
        assert!(
            row0 > 0 && row0 + rows < i64::from(CANVAS_H),
            "夹具前提：Rule 必须整条落在画布内"
        );
        // 每条线的像素必须全是 255（在文字页的基础上新增的墨就是这三条线）
        for y in row0..row0 + rows {
            for x in x0..x1 {
                assert_eq!(
                    full.gray[y as usize * CANVAS_W as usize + x as usize],
                    255,
                    "Rule 像素必须是全墨（行 {y}、列 {x}）"
                );
            }
        }
        rule_ink += (rows * (x1 - x0)) as usize;
    }
    assert_eq!(
        full.ink_pixels(0) - base.ink_pixels(0),
        rule_ink,
        "整页多出来的墨必须恰好是 3 条 Rule 的像素"
    );

    // 4 种矩形（至少 3 种；覆盖"线内裁剪"与"跨内容"两种最容易错位的边界）
    let (x0, x1, row0, rows) = expected_px_band(&setup, CANVAS_W, CANVAS_H, rules[0].0, rules[0].1);
    let first_base = res.pages[0].blocks[0].lines[0].baseline;
    let (_, text_y) = l2_to_px(
        &setup,
        CANVAS_W,
        CANVAS_H,
        res.setup.margin.to_pt_f64(),
        res.setup.margin.to_pt_f64() + first_base.to_pt_f64(),
    );
    let rects: [(&str, RasterRect); 4] = [
        (
            "整条线",
            RasterRect {
                x: 0,
                y: (row0 - 3) as u32,
                width: CANVAS_W,
                height: (rows + 6) as u32,
            },
        ),
        (
            "线内横向裁剪",
            RasterRect {
                x: (x0 + 13) as u32,
                y: (row0 - 2) as u32,
                width: (x1 - x0 - 37) as u32,
                height: (rows + 4) as u32,
            },
        ),
        (
            "文字+线（跨内容）",
            RasterRect {
                x: 0,
                y: (text_y - 30.0).max(0.0) as u32,
                width: CANVAS_W,
                height: (row0 + rows + 6) as u32 - (text_y - 30.0).max(0.0) as u32,
            },
        ),
        (
            "纸边白区",
            RasterRect {
                x: 0,
                y: 0,
                width: 300,
                height: 60,
            },
        ),
    ];
    assert!(rects.len() >= 3, "至少 3 种矩形");
    let mut inked = 0usize;
    for (name, rect) in rects {
        let partial = r
            .rasterize_rect(&res, 0, CANVAS_W, CANVAS_H, rect)
            .unwrap_or_else(|e| panic!("矩形光栅化失败（{name}）：{e}"));
        assert_eq!(
            (partial.width, partial.height),
            (rect.width, rect.height),
            "{name}：局部图尺寸必须等于矩形"
        );
        if partial.ink_pixels(0) > 0 {
            inked += 1;
        }
        assert_eq!(
            partial.gray,
            sub_gray(&full, rect),
            "{name}：局部光栅化必须与整页光栅化的同区域逐字节相同"
        );
    }
    assert!(
        inked >= 2,
        "至少 2 个矩形必须真的含墨（否则逐字节相等是空对空）"
    );
}

// ---------------------------------------------------------------------------
// 判据 4：items 为空的样张像素零变化（I2 黄金判据）
// ---------------------------------------------------------------------------

/// **无 items 的样张逐字节不变**：`bench/a10-minimal/book.mta`（无 Table 节点 →
/// `items` 恒空）经真实排版 + 光栅化后，墨像素数与改前基线完全相等。
///
/// 基线录制条件：`HEAD=5856ed0`（2026-12-13 因 T-072 编号默认启用、A-10 标题多一个编号字形，
/// 按 1573 字形重采一次；判据未放宽，仍是逐像素指纹）、`PageSetup::a4_default()`、画布 1024×1448、
/// `ink_pixels(1/16/127/254)`、灰度总和与 FNV-1a 64（最后两个是"逐字节"的强指纹：
/// 改动任何像素都会红）。
///
/// **注意**：若将来有意改光栅算法（比如换抗锯齿），这组常数需要像 `baselines/`
/// 一样**有意识地重采**——不许为了让测试变绿而放宽本断言。
#[test]
fn test_raster_without_items_unchanged() {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let r = Renderer::new(&bytes).expect("字体必须可解析");
    let a10 = std::fs::read(repo_root().join("bench/a10-minimal/book.mta")).expect("a10 语料缺失");
    let archive = MtaArchive::open(&a10).expect("a10 容器必须可读");
    let canonical = archive.canonical().expect("a10 必须有 canonical");
    let text = std::str::from_utf8(canonical).expect("canonical 必须是 UTF-8");
    let tree = Tree::from_canonical(text).expect("a10 canonical 必须可解析");
    let res = r
        .layout(&tree, &PageSetup::a4_default())
        .expect("a10 必须能排版");
    // 前提（改前基线）：2 页、1568 字形、所有页 items 为空（Rule 只属于表格片）
    assert_eq!(res.pages.len(), 2, "改前基线：a10-minimal = 2 页");
    assert_eq!(
        res.glyph_count, 1_573,
        "基线（T-072 编号默认后重采）：a10-minimal 字形总数"
    );
    assert!(
        res.pages.iter().all(|page| page.items.is_empty()),
        "A-10 没有 Table 节点 → items 必须全空"
    );

    // (页, ink1, ink16, ink127, ink254, graysum, fnv1a64)
    let baseline = [
        (
            0usize,
            134_210usize,
            122_439usize,
            66_378usize,
            6_482usize,
            16_058_201u64,
            0x1a48_8ee4_b798_7b94u64,
        ),
        (
            1,
            78_219,
            71_866,
            39_400,
            4_050,
            9_499_984,
            0xb621_e627_3fbe_1a7du64,
        ),
    ];
    for (page, ink1, ink16, ink127, ink254, gray_sum, fnv) in baseline {
        let img = r
            .rasterize(&res, page, CANVAS_W, CANVAS_H)
            .unwrap_or_else(|e| panic!("a10 第 {page} 页光栅化失败：{e}"));
        assert_eq!(
            img.ink_pixels(1),
            ink1,
            "改前基线：第 {page} 页 ink(1)（items 为空时像素零变化）"
        );
        assert_eq!(img.ink_pixels(16), ink16, "改前基线：第 {page} 页 ink(16)");
        assert_eq!(
            img.ink_pixels(127),
            ink127,
            "改前基线：第 {page} 页 ink(127)"
        );
        assert_eq!(
            img.ink_pixels(254),
            ink254,
            "改前基线：第 {page} 页 ink(254)"
        );
        let sum: u64 = img.gray.iter().map(|&v| u64::from(v)).sum();
        assert_eq!(
            sum, gray_sum,
            "改前基线：第 {page} 页灰度总和（逐像素强度指纹）"
        );
        assert_eq!(
            fnv1a(&img.gray),
            fnv,
            "改前基线：第 {page} 页灰度逐字节指纹（FNV-1a 64）"
        );
    }
}
