// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **R-34①：GUI 光栅器消费 `PageItem::Image`**（软件窗口里也能看到图）。
//!
//! 判据（与 `tests/raster_rule.rs`（R-29①）同一套坐标纪律）：
//! 1. [`test_raster_image_is_drawn`]：1:1 画布（scale=1、origin=0）上，已知 2×2 RGBA
//!    图按已知矩形放大 → **每个像素的墨覆盖率都是手算值**（颜色→灰度→alpha 混白，
//!    全整数公式）、矩形外纯白、移除 Image 后逐字节回基线；
//! 2. [`test_raster_image_matches_page_rect`]：目标像素矩形与
//!    `page_point(rect.left/top)+宽高` 的**独立手算值**一致（整数误差 ≤1px），
//!    两种画布尺寸各验一次（几何不依赖某个固定缩放）；源列边界落在最近邻的
//!    中心映射位置（±1px）；
//! 3. [`test_raster_image_partial_equals_full`]：同一页 **文字 + Image + Rule**
//!    （三种 `PageItem` 内容混排）→ `rasterize_rect` 与整页同区域**逐字节相同**
//!    （4 种矩形）；图的像素改动全部落在手算目标矩形内（Image 不覆盖错位）；
//!    图与线都真的画出来了；
//! 4. [`test_raster_without_images_unchanged`]：无图样张（`bench/a10-minimal`，`items`
//!    恒空）加一条**退化 Image**（零宽/零高/像素长度不自洽/在页面左外侧）后像素
//!    **逐字节不变**。完整的逐页 ink/FNV 指纹基线由
//!    `tests/raster_rule.rs::test_raster_without_items_unchanged` 钉住（T-072 后 1573
//!    字形）——本文件**不重复钉**同一组常数，避免改光栅算法时两处各重采一次。
//!
//! 坐标口径见 `docs/dev/coordinate-contract.md`：L1（版心左上、y 向下、1/1000pt）
//! → L2（纸张左上、y 向下、pt）→ L3（画布像素）。测试里的"手算"只依赖公开契约
//! （`page_point`、`PageSetup` 与"scale=min(宽比,高比)、纸张居中"），不读光栅器内部量。

use matia_core::container::MtaArchive;
use matia_core::doc::{Node, NodeProps, Tree, SUPPORTED_FORMAT};
use matia_core::geom::Length;
use matia_core::layout::{page_point, LayoutResult, Page, PageImage, PageItem, PageSetup};
use matia_core::page::Grid;
use matia_core::raster::{RasterImage, RasterRect, Renderer};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 画布尺寸取桌面壳层常用值（1024×1448，A4 近似满幅）。
const CANVAS_W: u32 = 1024;
const CANVAS_H: u32 = 1448;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 生产字体（`assets/fonts/FONTS.md` 的正文中文字体）。缺字体时返回 `None`，
/// 测试**跳过**（与现有光栅测试同一惯例；CI 有字体时必须真跑）。
fn font_bytes() -> Option<Vec<u8>> {
    let bytes =
        std::fs::read(repo_root().join("assets/fonts/SourceHanSerifSC-Regular.otf")).ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

/// 一页的 `LayoutResult`（无块、只有指定的 items）——把光栅器从排版里隔离出来。
fn one_page_with_items(setup: PageSetup, items: Vec<PageItem>) -> LayoutResult {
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

/// 200pt 见方、边距 20pt 的页面设置：配合 200×200 画布时
/// `scale = min(200/200, 200/200) = 1`、纸张居中 → `origin = (0, 0)`，
/// 于是"版心坐标 + 20pt"就是像素坐标，手算全是整数。
fn square_setup() -> PageSetup {
    let mut setup = PageSetup::a4_default();
    setup.width = Length::from_pt(200);
    setup.height = Length::from_pt(200);
    setup.margin = Length::from_pt(20);
    setup
}

/// 一段正文 → 语义树（真实排版，用来测"文字 + 图 + 线"的局部重绘一致性）。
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

/// 2×2 测试图的 RGBA8 像素（行优先）：
///
/// | 源位置 | RGBA | 手算 luma | 手算墨覆盖率 |
/// |---|---|---|---|
/// | (0,0) 红 | (255,0,0,255) | (255×299)/1000 = 76 | 255−76 = **179** |
/// | (0,1) 绿半透明 | (0,255,0,128) | (255×587)/1000 = 149 | ((255−149)×128+127)/255 = **53** |
/// | (1,0) 蓝 | (0,0,255,255) | (255×114)/1000 = 29 | 255−29 = **226** |
/// | (1,1) 白 | (255,255,255,255) | 255 | 0（与纸白一致） |
fn image_rgba() -> Vec<u8> {
    vec![
        255, 0, 0, 255, // 红（不透明）
        0, 255, 0, 128, // 绿（半透明，验 alpha 整数混合）
        0, 0, 255, 255, // 蓝（不透明）
        255, 255, 255, 255, // 白（不透明 → 墨 0）
    ]
}

/// 2×2 全不透明测试图（红/绿/蓝/黑）：四种墨值都 > 0，方便用"有墨像素的包围盒"
/// 反查目标矩形（白色像素与纸白不可区分，不能用来定位）。
fn image_rgba_opaque() -> Vec<u8> {
    vec![
        255, 0, 0, 255, // 红 → 墨 179
        0, 255, 0, 255, // 绿 → 墨 106
        0, 0, 255, 255, // 蓝 → 墨 226
        0, 0, 0, 255, // 黑 → 墨 255
    ]
}

/// 组装一张 `PageImage`：像素 `src`（2×2 RGBA8）+ 页内矩形（版心坐标，L1）。
fn page_image(src: &[u8], rect: (Length, Length, Length, Length)) -> PageImage {
    let (left, top, width, height) = rect;
    PageImage {
        px_w: 2,
        px_h: 2,
        pixels: Arc::from(src.to_vec().into_boxed_slice()),
        left,
        top,
        width,
        height,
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

/// 手算一张图的目标像素矩形 `(x0, y0, x1, y1)`（半开区间）：
/// L1→L2 走公开的 `layout::page_point`（与导出器同一条公式），L2→L3 用本文件独立
/// 实现的缩放/居中公式，四个边四舍五入到整数像素（光栅器的公开量化口径）。
fn expected_image_px_rect(
    res: &LayoutResult,
    img: &PageImage,
    w: u32,
    h: u32,
) -> (i64, i64, i64, i64) {
    let (x0_pt, y0_pt) = page_point(res, img.left, img.top);
    let (x1_pt, y1_pt) = page_point(res, img.left + img.width, img.top + img.height);
    let (x0, y0) = l2_to_px(&res.setup, w, h, x0_pt, y0_pt);
    let (x1, y1) = l2_to_px(&res.setup, w, h, x1_pt, y1_pt);
    (
        x0.round() as i64,
        y0.round() as i64,
        x1.round() as i64,
        y1.round() as i64,
    )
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

/// 有墨像素（灰度 > 0）的包围盒 `(x0, y0, x1, y1)`（含边界，闭区间）。
fn ink_bbox(img: &RasterImage) -> Option<(i64, i64, i64, i64)> {
    let w = img.width as usize;
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for y in 0..img.height as usize {
        for x in 0..w {
            if img.gray[y * w + x] > 0 {
                x0 = x0.min(x as i64);
                x1 = x1.max(x as i64);
                y0 = y0.min(y as i64);
                y1 = y1.max(y as i64);
            }
        }
    }
    (x0 <= x1).then_some((x0, y0, x1, y1))
}

fn pixel(img: &RasterImage, x: u32, y: u32) -> u8 {
    img.gray[y as usize * img.width as usize + x as usize]
}

// ---------------------------------------------------------------------------
// 判据 1：Image 真的画出来了，且每个像素的颜色/位置可手算
// ---------------------------------------------------------------------------

/// **Image 落墨**：1:1 画布上 2×2 RGBA 图均匀放大到 40×20 像素 →
/// 每个目标像素的墨覆盖率都是手算值，矩形外纯白，移除 Image 后逐字节回基线。
///
/// 手算（见 [`image_rgba`] 与 `raster::ItemCanvas::draw_image` 的整数公式）：
/// 目标矩形 `x ∈ [30,70)`、`y ∈ [40,60)`；最近邻的中心映射把源图 2×2 均匀铺开：
/// 列 `[30,50)` = 源列 0、`[50,70)` = 源列 1；行 `[40,50)` = 源行 0、`[50,60)` = 源行 1。
/// → 四个象限的墨覆盖率 = 179 / 53（半透明绿）/ 226 / 0（白）。
#[test]
fn test_raster_image_is_drawn() {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let r = Renderer::new(&bytes).expect("字体必须可解析");
    let setup = square_setup();
    // 图矩形（L1）：left=10pt、top=20pt、40×20pt。画布 1:1 →
    // L2 左上 = page_point(10, 20) = (20+10, 20+20) = (30, 40)（pt 即 px）。
    let rect = (
        Length::from_pt(10),
        Length::from_pt(20),
        Length::from_pt(40),
        Length::from_pt(20),
    );
    let res = one_page_with_items(
        setup,
        vec![PageItem::Image(page_image(&image_rgba(), rect))],
    );
    let img = r.rasterize(&res, 0, 200, 200).expect("整页光栅化");
    assert_eq!((img.width, img.height), (200, 200), "画布尺寸");
    assert_eq!(
        (img.scale, img.origin_x, img.origin_y),
        (1.0, 0.0, 0.0),
        "夹具前提：200pt 页 + 200×200 画布必须 1:1 且无居中偏移"
    );

    // 手算目标像素矩形与象限边界（见本测试文档）。
    let (x0, x1) = (30u32, 70u32);
    let (y0, y1) = (40u32, 60u32);
    let (split_x, split_y) = (50u32, 50u32);
    let expected = [[179u8, 53u8], [226u8, 0u8]];

    // ① 逐像素等式：矩形内是手算墨值，矩形外是纸白。
    for y in 0..200u32 {
        for x in 0..200u32 {
            let want = if (x0..x1).contains(&x) && (y0..y1).contains(&y) {
                let col = usize::from(x >= split_x);
                let row = usize::from(y >= split_y);
                expected[row][col]
            } else {
                0
            };
            assert_eq!(pixel(&img, x, y), want, "像素 ({x},{y}) 的墨覆盖率不对");
        }
    }

    // ② 数量与强度指纹：三个可见象限各 20×10 = 200 像素；
    //    总墨量 = (179+53+226+0) × 200 = 91_600。
    assert_eq!(img.ink_pixels(0), 600, "墨像素数 = 3 个可见象限 × 200");
    let sum: u64 = img.gray.iter().map(|&v| u64::from(v)).sum();
    assert_eq!(sum, 91_600, "灰度总和 = 458 × 200（逐像素强度指纹）");

    // ③ 移除 Image → 逐字节回到基线（纯白页）。
    let baseline = r
        .rasterize(
            &one_page_with_items(square_setup(), Vec::new()),
            0,
            200,
            200,
        )
        .expect("空页必须能出图");
    assert_eq!(baseline.ink_pixels(0), 0, "前提：基线空页必须纯白");
    let removed = r
        .rasterize(
            &one_page_with_items(square_setup(), Vec::new()),
            0,
            200,
            200,
        )
        .expect("移除 Image 后必须能出图");
    assert_eq!(
        removed.gray, baseline.gray,
        "移除 Image 后必须与改前基线逐字节相同"
    );
    // 负控制：有图页与基线必须不同（否则上面的"回基线"是空对空）。
    assert_ne!(img.gray, baseline.gray, "有图页与无图基线必须不同");
}

// ---------------------------------------------------------------------------
// 判据 2：目标像素矩形与 page_point 手算值一致（两种画布尺寸）
// ---------------------------------------------------------------------------

/// **与导出同口径的矩形**：A4、图矩形 left=30mm/top=40mm/50mm×30mm 时，
/// 有墨像素包围盒必须与 `page_point` + "scale=min、居中" 独立手算出的像素矩形
/// 逐边相差 ≤1px；源列/源行的分界落在最近邻中心映射的位置（±1px）。
///
/// 两种画布（1024×1448 与 800×1131）各验一次：目标矩形的换算不能依赖某个固定缩放。
#[test]
fn test_raster_image_matches_page_rect() {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let r = Renderer::new(&bytes).expect("字体必须可解析");
    let setup = PageSetup::a4_default();
    let rect_l1 = (
        Length::from_mm(30),
        Length::from_mm(40),
        Length::from_mm(50),
        Length::from_mm(30),
    );
    let img = page_image(&image_rgba_opaque(), rect_l1);
    let res = one_page_with_items(setup, vec![PageItem::Image(img.clone())]);

    for (cw, ch) in [(CANVAS_W, CANVAS_H), (800u32, 1131u32)] {
        let raster = r
            .rasterize(&res, 0, cw, ch)
            .unwrap_or_else(|e| panic!("整页光栅化失败（{cw}×{ch}）：{e}"));
        let (ex0, ey0, ex1, ey1) = expected_image_px_rect(&res, &img, cw, ch);
        assert!(
            ex0 > 0 && ey0 > 0 && ex1 < i64::from(cw) && ey1 < i64::from(ch),
            "夹具前提：图必须整幅落在画布内（{cw}×{ch} 实得 [{ex0},{ex1})×[{ey0},{ey1})）"
        );

        // ① 有墨包围盒（= 目标像素矩形）与手算值逐边差 ≤ 1px。
        let Some((bx0, by0, bx1, by1)) = ink_bbox(&raster) else {
            panic!("图必须真的落墨（{cw}×{ch}）");
        };
        for (name, measured, expected) in [
            ("左缘", bx0, ex0),
            ("上缘", by0, ey0),
            ("右缘（含）", bx1, ex1 - 1),
            ("下缘（含）", by1, ey1 - 1),
        ] {
            assert!(
                (measured - expected).abs() <= 1,
                "{cw}×{ch}：{name} 实测 {measured} 与 page_point 手算 {expected} 差 > 1px"
            );
        }

        // ② 四种手算墨值都必须出现（证明颜色→灰度→alpha 公式在真实缩放下也对）。
        for want in [179u8, 106, 226, 255] {
            assert!(
                raster.gray.contains(&want),
                "{cw}×{ch}：图内必须出现手算墨值 {want}"
            );
        }

        // ③ 最近邻分界：源列 0（红 179）→ 源列 1（绿 106）的分界列 = 矩形中心。
        //    2×2 源图 + 目标宽 dst_w：目标像素中心映射公式给出 dx = dst_w/2 起取源列 1。
        let dst_w = ex1 - ex0;
        let dst_h = ey1 - ey0;
        let split_x = ex0 + dst_w / 2;
        let split_y = ey0 + dst_h / 2;
        let top_row = (ey0 + dst_h / 4) as u32; // 上象限内的一行
        let first_right = (ex0..ex1)
            .find(|&x| pixel(&raster, x as u32, top_row) == 106)
            .expect("上象限右半必须是绿（墨 106）");
        assert!(
            (first_right - split_x).abs() <= 1,
            "{cw}×{ch}：源列分界实测 {first_right} 与最近邻手算 {split_x} 差 > 1px"
        );
        let left_col = (ex0 + dst_w / 4) as u32; // 左象限内的一列
        let first_bottom = (ey0..ey1)
            .find(|&y| pixel(&raster, left_col, y as u32) == 226)
            .expect("左象限下半必须是蓝（墨 226）");
        assert!(
            (first_bottom - split_y).abs() <= 1,
            "{cw}×{ch}：源行分界实测 {first_bottom} 与最近邻手算 {split_y} 差 > 1px"
        );
    }
}

// ---------------------------------------------------------------------------
// 判据 3：局部矩形光栅化 == 整页同区域（逐字节），且文字/图/线混排
// ---------------------------------------------------------------------------

/// **局部重绘不变量 + 混排**：同一页（正文 + Image + Rule）的
/// `rasterize_rect(rect)` 必须与整页 `rasterize` 的该矩形**逐字节相同**（4 种矩形：
/// 图内裁剪、跨图左上边界、正文+图跨内容、纸边白区）。
///
/// 另外三条负控制价值：
/// - Image 相对"只有线"的像素改动**全部**落在手算目标矩形内（错位/覆盖别的内容即红）；
/// - 图与线都真的画出来了（ink 递增）；
/// - 图内出现手算的 4 种墨值。
#[test]
fn test_raster_image_partial_equals_full() {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let r = Renderer::new(&bytes).expect("字体必须可解析");
    let setup = PageSetup::a4_default();
    let tree = paragraph_tree("含图片与表格线的页面，局部重绘必须与整页逐字节一致。");
    let mut res = r.layout(&tree, &setup).expect("正常排版必须成功");
    assert_eq!(res.pages.len(), 1, "夹具前提：这段正文只排 1 页");

    // 版面：正文在页顶（y≈90pt）、Rule 在 100mm、图在 150mm —— 三者互不重叠。
    let rule_top = Length::from_mm(100);
    let rule_thickness = Length::from_pt(1);
    let rect_l1 = (
        Length::from_mm(30),
        Length::from_mm(150),
        Length::from_mm(50),
        Length::from_mm(30),
    );
    let img = page_image(&image_rgba(), rect_l1);
    let (ex0, ey0, ex1, ey1) = expected_image_px_rect(&res, &img, CANVAS_W, CANVAS_H);
    assert!(
        ey0 > 700,
        "夹具前提：图必须整幅落在正文下方（实得 y0={ey0}）"
    );

    res.pages[0].items.push(PageItem::Image(img));
    res.pages[0].items.push(PageItem::Rule {
        top: rule_top,
        thickness: rule_thickness,
    });

    // 三份参照：正文 → 正文+线 → 正文+线+图。
    let mut base_res = res.clone();
    base_res.pages[0].items.clear();
    let base = r
        .rasterize(&base_res, 0, CANVAS_W, CANVAS_H)
        .expect("正文页光栅化");
    let mut rule_res = base_res.clone();
    rule_res.pages[0].items.push(PageItem::Rule {
        top: rule_top,
        thickness: rule_thickness,
    });
    let rule_only = r
        .rasterize(&rule_res, 0, CANVAS_W, CANVAS_H)
        .expect("正文+线光栅化");
    let full = r
        .rasterize(&res, 0, CANVAS_W, CANVAS_H)
        .expect("正文+线+图光栅化");

    assert!(base.ink_pixels(0) > 0, "前提：正文必须真的有墨");
    assert!(
        rule_only.ink_pixels(0) > base.ink_pixels(0),
        "Rule 必须画出来（线在正文之外）"
    );
    assert!(
        full.ink_pixels(0) > rule_only.ink_pixels(0),
        "Image 必须画出来（图在正文/线之外）"
    );

    // ① Image 的像素改动必须全部落在手算目标矩形内（含 0px 容差：两者都按公开
    //    量化口径 round，错位/半径错误会立刻越界）。
    let stride = CANVAS_W as usize;
    let mut changed_inside = 0usize;
    let mut changed_outside = 0usize;
    for y in 0..CANVAS_H as usize {
        for x in 0..CANVAS_W as usize {
            let i = y * stride + x;
            if full.gray[i] != rule_only.gray[i] {
                let inside = (ex0..ex1).contains(&(x as i64)) && (ey0..ey1).contains(&(y as i64));
                if inside {
                    changed_inside += 1;
                } else {
                    changed_outside += 1;
                }
            }
        }
    }
    assert!(changed_inside > 0, "Image 必须真的改变目标矩形内的像素");
    assert_eq!(
        changed_outside, 0,
        "Image 的像素改动必须全部落在手算目标矩形 [{ex0},{ex1})×[{ey0},{ey1}) 内（错位即红）"
    );

    // ② 手算的三种非零墨值（红 179 / 绿半透明 53 / 蓝 226）必须都出现。
    for want in [179u8, 53, 226] {
        assert!(full.gray.contains(&want), "图内必须出现手算墨值 {want}");
    }

    // ③ 局部 == 整页逐字节（4 种矩形；全部用公开坐标手算）。
    let dst_w = (ex1 - ex0) as u32;
    let dst_h = (ey1 - ey0) as u32;
    let rects: [(&str, RasterRect); 4] = [
        (
            "图内裁剪",
            RasterRect {
                x: ex0 as u32 + 10,
                y: ey0 as u32 + 5,
                width: dst_w - 20,
                height: dst_h - 10,
            },
        ),
        (
            "跨图左上边界",
            RasterRect {
                x: ex0 as u32 - 25,
                y: ey0 as u32 - 25,
                width: 60,
                height: 60,
            },
        ),
        (
            "正文+图跨内容",
            RasterRect {
                x: 0,
                y: 100,
                width: CANVAS_W,
                height: ey1 as u32 + 10 - 100,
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
    let mut inked_rects = 0usize;
    for (name, rect) in rects {
        assert!(rect.width > 0 && rect.height > 0, "{name}：矩形必须非空");
        let partial = r
            .rasterize_rect(&res, 0, CANVAS_W, CANVAS_H, rect)
            .unwrap_or_else(|e| panic!("矩形光栅化失败（{name}）：{e}"));
        assert_eq!(
            (partial.width, partial.height),
            (rect.width, rect.height),
            "{name}：局部图尺寸必须等于矩形"
        );
        assert_eq!(
            partial.gray,
            sub_gray(&full, rect),
            "{name}：局部光栅化必须与整页光栅化的同区域逐字节相同"
        );
        if partial.ink_pixels(0) > 0 {
            inked_rects += 1;
        }
    }
    assert!(
        inked_rects >= 3,
        "至少 3 个矩形必须真的含墨（否则逐字节相等是空对空），实得 {inked_rects}"
    );
}

// ---------------------------------------------------------------------------
// 判据 4：无图样张像素零变化（Image 通道不给无图页添墨）
// ---------------------------------------------------------------------------

/// **无图样张逐字节不变**：`bench/a10-minimal/book.mta`（无 Table 节点 → `items` 恒空）
/// 经真实排版 + 光栅化后，再往每页追加一条**退化 Image**（零宽 / 零高 / 像素长度不自洽 /
/// 在页面左外侧）——像素必须与"没有这条 Image"逐字节相同（Image 绘制路径对这些坏输入
/// 零写入，也不得 panic/越界）。
///
/// 完整的逐页 ink/FNV 指纹基线由 `tests/raster_rule.rs::test_raster_without_items_unchanged`
/// 钉住（改前 = T-072 后的 1573 字形）；本文件**不重复钉**同一组常数。
#[test]
fn test_raster_without_images_unchanged() {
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
    assert!(!res.pages.is_empty(), "a10 必须至少 1 页");
    assert!(
        res.pages.iter().all(|page| page.items.is_empty()),
        "A-10 没有 Table/图节点 → items 必须全空（本测试的前提）"
    );

    // 退化 Image 的四种构造：都应零写入（正常解码路径产不出这些形态）。
    let good = PageImage {
        px_w: 2,
        px_h: 2,
        pixels: Arc::from(vec![0u8; 16].into_boxed_slice()),
        left: Length::from_pt(10),
        top: Length::from_pt(10),
        width: Length::from_pt(10),
        height: Length::from_pt(10),
    };
    let zero_w = PageImage {
        width: Length::ZERO,
        ..good.clone()
    };
    let zero_h = PageImage {
        height: Length::ZERO,
        ..good.clone()
    };
    let bad_len = PageImage {
        pixels: Arc::from(vec![0u8; 3].into_boxed_slice()), // 应为 2×2×4=16
        ..good.clone()
    };
    let off_page = PageImage {
        left: Length::from_pt(-500), // 页面左外侧 → 与画布无交集
        ..good.clone()
    };

    for page in 0..res.pages.len() {
        let base = r
            .rasterize(&res, page, CANVAS_W, CANVAS_H)
            .unwrap_or_else(|e| panic!("第 {page} 页基线光栅化失败：{e}"));
        assert!(
            base.ink_pixels(0) > 0,
            "前提：a10 第 {page} 页正文必须真的有墨"
        );
        for (name, bad) in [
            ("零宽", zero_w.clone()),
            ("零高", zero_h.clone()),
            ("像素长度不自洽", bad_len.clone()),
            ("页面左外侧", off_page.clone()),
        ] {
            let mut with_bad = res.clone();
            with_bad.pages[page].items.push(PageItem::Image(bad));
            let after = r
                .rasterize(&with_bad, page, CANVAS_W, CANVAS_H)
                .unwrap_or_else(|e| panic!("第 {page} 页（{name}）光栅化失败：{e}"));
            assert_eq!(
                after.gray, base.gray,
                "第 {page} 页加退化 Image（{name}）后必须与无图基线逐字节相同"
            );
        }
    }
}
