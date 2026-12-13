// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! FFI 跨端通路的端到端验收（TD-22）：`.mta → 排版 → 帧缓冲里有真实字形`。
//!
//! # 这条测试要证明什么
//!
//! 修复前 `matia_layout` 直接 `return Status::Ok`，帧缓冲全零——**任何外部壳层
//! （鸿蒙/桌面）接上只会看到黑屏**。所以这里不能只断言"没崩"，必须断言：
//!
//! 1. `width`/`height`/`stride`/`len` 与请求的像素尺寸一致；
//! 2. 帧缓冲里**有墨**（非白字节数 ≥ 一个只有真排版才可能达到的下限）；
//! 3. **已知有字的一行**（坐标取自独立的 `LayoutResult`）落墨，
//!    而**页边距**里一个墨点都没有——两者像素值必须不同；
//! 4. FFI 交出的帧与"同参数、同字体、独立走 `matia_core` 一遍"的光栅化结果
//!    **逐字节相同**：证明 FFI 真的排版了这份文档，而不是填了个占位矩形；
//! 5. 多页文档能翻页，且第二页也有墨。
//!
//! # 为什么测试自带一个 zip 读取
//!
//! 为了拿到**独立的** ground truth（`content.canonical`）去重建 `LayoutResult`。
//! 复用 FFI 的容器解析会变成"同源 bug 自证"——FFI 解错了，测试跟着错。
//! 所以这里用 20 行 STORE 解析，故意不和生产实现共享代码。
//!
//! # 产物
//!
//! 跑完会在 `$CARGO_TARGET_DIR/pgm/`（默认 `target/f3/pgm/`）写：
//! - `a10-page0.pgm`：FFI 帧的灰度（P5，可脚本读、可人工看）
//! - `a10-page1.pgm`：第二页
//! - `a10-page0.bmp`：同一帧的 BMP（macOS Preview / 任何看图器直接打开）

use matia_core::doc::Tree;
use matia_core::geom::Length;
use matia_core::layout::{LayoutResult, PageSetup};
use matia_core::raster::{RasterImage, Renderer};
use matia_ffi::{
    matia_acquire_frame, matia_free, matia_last_error, matia_layout, matia_open, matia_open_font,
    matia_page_count, matia_page_size_px, matia_release_frame, matia_set_font, matia_set_page,
    MatiaHandle, Status,
};
use std::path::{Path, PathBuf};

/// **实测基线**：A-10 第一页在 794×1123 帧里的"非白字节数"（值 `< 250` 的字节）。
///
/// 实测 263_577（dev 构建，见跑测输出），这里取下限 = 实测的一半，
/// 既能挡住"全零/全白/占位矩形"回归，又不会因为抗锯齿细节变动而抖动。
/// 参考量级：整帧 794×1123×4 = 3_566_648 字节，白纸 255 把"非零字节"占满，
/// 所以**"非零"不是有内容的证据，"非白"才是**——这条注释就是当年黑屏能过测的原因。
const MIN_INK_BYTES: usize = 131_000;

/// `bench/a10-minimal/book.mta` 的页数（README 与 `pdfinfo` 都是 2）
const A10_PAGES: u32 = 2;

/// `bench/a10-minimal/book.mta` 的字形数。旧基线是 README 的「2 页 / 19 块 / 1568 字形」；
/// **T-072（D-21）编号默认启用**后有意的基线变更：a10 的 5 个标题各多一个编号字形
/// （`1` / `1.1` / `2`…；编号与标题之间的全角空格是 KP 胶、不产字形）→ 1568 + 5 = 1573。
/// 期望值仍是"文档契约 + 编号规格"的派生量，不是被测函数自报。
const A10_GLYPHS: usize = 1573;

/// 满覆盖黑（灰度 0）。「白纸黑字」契约里"墨"就是这个值。
const INK_FULL: u8 = 0;

/// 仓根（crates/matia-ffi → ../..）
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn font_bytes() -> Vec<u8> {
    let p = repo_root().join("assets/fonts/SourceHanSerifSC-Regular.otf");
    std::fs::read(&p).unwrap_or_else(|e| panic!("字体必须存在（{}）：{e}", p.display()))
}

fn a10_bytes() -> Vec<u8> {
    let p = repo_root().join("bench/a10-minimal/book.mta");
    std::fs::read(&p).unwrap_or_else(|e| panic!("A-10 样张必须存在（{}）：{e}", p.display()))
}

/// 独立的最小 zip 读取（只支持 STORE，与本测试的用途匹配）。
///
/// 故意不复用 `matia-ffi` 里的实现：这是 ground truth 通道。
fn read_zip_entry(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let last = bytes.len().checked_sub(22)?;
    let start = last.saturating_sub(0xFFFF);
    let mut eocd = None;
    for i in (start..=last).rev() {
        if bytes.get(i..i + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]) {
            eocd = Some(i);
            break;
        }
    }
    let eocd = eocd?;
    let u16_at = |off: usize| -> Option<usize> {
        Some(u16::from_le_bytes(bytes.get(off..off + 2)?.try_into().ok()?) as usize)
    };
    let u32_at = |off: usize| -> Option<usize> {
        Some(u32::from_le_bytes(bytes.get(off..off + 4)?.try_into().ok()?) as usize)
    };
    let count = u16_at(eocd + 10)?;
    let mut off = u32_at(eocd + 16)?;
    for _ in 0..count {
        if bytes.get(off..off + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return None;
        }
        let method = u16_at(off + 10)?;
        let comp_size = u32_at(off + 20)?;
        let fn_len = u16_at(off + 28)?;
        let ex_len = u16_at(off + 30)?;
        let cm_len = u16_at(off + 32)?;
        let local_off = u32_at(off + 42)?;
        let fname = std::str::from_utf8(bytes.get(off + 46..off + 46 + fn_len)?).ok()?;
        if fname == name {
            if method != 0 {
                return None; // 本测试只处理 STORE（构造函数就是这么写的）
            }
            if bytes.get(local_off..local_off + 4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
                return None;
            }
            let lfn = u16_at(local_off + 26)?;
            let lex = u16_at(local_off + 28)?;
            let s = local_off + 30 + lfn + lex;
            return bytes.get(s..s + comp_size).map(|v| v.to_vec());
        }
        off += 46 + fn_len + ex_len + cm_len;
    }
    None
}

/// 产物目录：`$CARGO_TARGET_DIR/pgm`，没有就用 `target/f3/pgm`。
fn out_dir() -> PathBuf {
    let base = std::env::var("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| repo_root().join("target/f3"));
    let dir = if base.is_absolute() {
        base.join("pgm")
    } else {
        repo_root().join(base).join("pgm")
    };
    std::fs::create_dir_all(&dir).ok();
    dir
}

/// RGBA8 → 灰度（取 R 通道：白纸黑字下 R=G=B，抗锯齿也一样）。
fn rgba_to_gray(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks_exact(4).map(|c| c[0]).collect()
}

fn write_pgm(path: &Path, w: u32, h: u32, gray: &[u8]) {
    let mut out = Vec::with_capacity(gray.len() + 24);
    out.extend_from_slice(format!("P5\n{w} {h}\n255\n").as_bytes());
    out.extend_from_slice(gray);
    std::fs::write(path, out).unwrap_or_else(|e| panic!("写 {} 失败：{e}", path.display()));
}

/// 24 位 BMP（人工看一眼用；PGM 很多看图器不认）。
fn write_bmp(path: &Path, w: u32, h: u32, gray: &[u8]) {
    let row_bytes = (w as usize) * 3;
    let pad = (4 - row_bytes % 4) % 4;
    let stride = row_bytes + pad;
    let data_len = stride * h as usize;
    let mut out = Vec::with_capacity(54 + data_len);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((54 + data_len) as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes()); // 正数 = 自底向上
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for y in (0..h as usize).rev() {
        for x in 0..w as usize {
            let v = gray.get(y * w as usize + x).copied().unwrap_or(255);
            out.extend_from_slice(&[v, v, v]);
        }
        out.extend(std::iter::repeat_n(0u8, pad));
    }
    std::fs::write(path, out).unwrap_or_else(|e| panic!("写 {} 失败：{e}", path.display()));
}

/// A-10 的独立 ground truth：canonical 文本 + 语义树。
fn a10_ground_truth() -> (Vec<u8>, String, Tree) {
    let mta = a10_bytes();
    let canonical = read_zip_entry(&mta, "content.canonical")
        .expect("A-10 必须含 content.canonical（测试自带解析，失败说明样张变了）");
    let text = String::from_utf8(canonical).expect("content.canonical 是 UTF-8");
    let tree = Tree::from_canonical(&text).expect("canonical 必须能被核心解析");
    (mta, text, tree)
}

/// 一段矩形区域内的墨统计（像素值 < threshold 记一个墨点）。
fn ink_in_box(gray: &[u8], w: u32, h: u32, x0: u32, y0: u32, x1: u32, y1: u32) -> (usize, u8) {
    let mut count = 0usize;
    let mut darkest = 255u8;
    for y in y0.min(h)..y1.min(h) {
        for x in x0.min(w)..x1.min(w) {
            if let Some(&v) = gray.get(y as usize * w as usize + x as usize) {
                if v < darkest {
                    darkest = v;
                }
                if v < 250 {
                    count += 1;
                }
            }
        }
    }
    (count, darkest)
}

/// 帧内容指纹（FNV-1a 64）。
///
/// 断言的判据是**内容哈希相等**，不是"像素数够多"：期望值来自另一条独立路径
/// （直调 `matia_core` 重排重画）或源输入，不来自被测函数自己。
fn frame_digest(rgba: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in rgba {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// 逐个字形核对"排版说它在哪 → 那里必须真有墨"（只核对被光栅化的那一页）。
///
/// 返回**没落墨**的字形清单（空 = 一个都没漏）。空白字符没有轮廓，跳过。
/// 这是内容等式：期望值是 `LayoutResult` 里这一页的每一个非空白字形（来源：canonical 文本 +
/// 字体度量），换字/换序/丢字/错位都会变红；"像素够多"这类阈值断言抓不到这些。
fn glyph_ink_misses(
    res: &LayoutResult,
    page: usize,
    img: &RasterImage,
    gray: &[u8],
) -> Vec<String> {
    let mut misses: Vec<String> = Vec::new();
    let Some(pg) = res.pages.get(page) else {
        return misses;
    };
    for block in &pg.blocks {
        for (li, line) in block.lines.iter().enumerate() {
            for (gi, g) in line.glyphs.iter().enumerate() {
                if g.ch.is_whitespace() {
                    continue;
                }
                // em 框：横向 [x, x+advance]，纵向 [基线−0.95em, 基线+0.15em]
                let up = Length::from_milli((g.size.milli() as f64 * 0.95) as i32);
                let down = Length::from_milli((g.size.milli() as f64 * 0.15) as i32);
                let (x0, y0) = img.page_to_px(res, g.x, line.baseline - up);
                let (x1, y1) = img.page_to_px(res, g.x + g.advance, line.baseline + down);
                let (ink, _) = ink_in_box(
                    gray,
                    img.width,
                    img.height,
                    x0.floor().max(0.0) as u32,
                    y0.floor().max(0.0) as u32,
                    x1.ceil().max(0.0) as u32,
                    y1.ceil().max(0.0) as u32,
                );
                if ink == 0 {
                    misses.push(format!(
                        "p{page} block{} line{li} glyph{gi} {:?} gid={}",
                        block.id.0,
                        g.ch,
                        g.gid.to_u32()
                    ));
                }
            }
        }
    }
    misses
}

/// 一页里"非白像素 / 纸面像素"（按纸面归一，不受画布多余空白影响）。
fn page_ink_ratio(res: &LayoutResult, img: &RasterImage, gray: &[u8]) -> f64 {
    let ink = gray.iter().filter(|v| **v < 250).count() as f64;
    let page_px =
        (res.setup.width.to_pt_f64() * img.scale) * (res.setup.height.to_pt_f64() * img.scale);
    if page_px <= 0.0 {
        return 0.0;
    }
    ink / page_px
}

#[test]
fn test_ffi_a10_layout_rasterizes_real_glyphs() {
    let (mta, canonical, tree) = a10_ground_truth();
    let font = font_bytes();
    assert!(
        canonical.contains("第一章"),
        "A-10 的 ground truth 里应有章节标题（样张变了？）"
    );

    // ---------- 1) 打开：容器 + 字体 ----------
    let h: *mut MatiaHandle =
        unsafe { matia_open_font(mta.as_ptr(), mta.len(), font.as_ptr(), font.len()) };
    assert!(!h.is_null(), "打开 A-10 不得失败");
    assert_eq!(
        unsafe { matia_last_error(h) },
        0,
        "打开成功后不该有残留错误"
    );

    // ---------- 2) 真排版 ----------
    let t0 = std::time::Instant::now();
    let st = unsafe { matia_layout(h) };
    let layout_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(st, Status::Ok, "matia_layout 必须成功");
    assert_eq!(
        unsafe { matia_page_count(h) },
        A10_PAGES,
        "A-10 必须是 {A10_PAGES} 页（README/pdfinfo 同口径）"
    );

    // ---------- 3) 帧尺寸契约 ----------
    let (nat_w, nat_h) = {
        let mut w = 0u32;
        let mut hh = 0u32;
        assert_eq!(
            unsafe { matia_page_size_px(h, 96, &mut w, &mut hh) },
            Status::Ok
        );
        (w, hh)
    };
    // A4 = 595.276 × 841.89 pt → @96dpi = 794 × 1123 px
    assert_eq!((nat_w, nat_h), (794, 1123), "A4 自然像素尺寸");

    let view = unsafe { matia_acquire_frame(h, nat_w, nat_h) };
    assert!(!view.is_null(), "排版后必须能借出帧");
    let (rgba_len, stride, width, height) = unsafe {
        let v = &*view;
        assert_eq!(v.abi, matia_ffi::MATIA_ABI_VERSION, "ABI 版本必须匹配");
        assert_eq!(v.width, nat_w, "FrameView.width 必须等于请求宽");
        assert_eq!(v.height, nat_h, "FrameView.height 必须等于请求高");
        assert_eq!(v.stride, nat_w * 4, "stride 必须 = width × 4（RGBA8）");
        assert_eq!(
            v.len,
            nat_w as u64 * nat_h as u64 * 4,
            "len 必须 = w × h × 4"
        );
        (v.len as usize, v.stride, v.width, v.height)
    };
    let ffi_rgba: Vec<u8> = unsafe { std::slice::from_raw_parts((*view).data, rgba_len) }.to_vec();
    assert_eq!(unsafe { matia_release_frame(h, view) }, Status::Ok);

    // ---------- 4) 真值先在另一条路径上算一遍（期望值不来自被测函数）----------
    // 直调 matia_core：同一个 canonical（测试自带 zip 解析独立取出）+ 同一个字体字节。
    // 后面所有"内容"断言都以它的结果为准。
    let font_ok = Renderer::new(&font).expect("字体可解析");
    let res: LayoutResult = font_ok
        .layout(&tree, &PageSetup::a4_default())
        .expect("独立 ground truth 必须能排版");
    let img: RasterImage = font_ok
        .rasterize(&res, 0, nat_w, nat_h)
        .expect("独立 ground truth 必须能光栅化");
    let reference = img.to_rgba8();

    // ---------- 5) 缓冲区非全零/非全白：真有墨 ----------
    let total = ffi_rgba.len();
    let nonzero_bytes = ffi_rgba.iter().filter(|b| **b != 0).count();
    let ink_bytes = ffi_rgba.iter().filter(|b| **b < 250).count();
    let gray = rgba_to_gray(&ffi_rgba);
    let ink_pixels = gray.iter().filter(|v| **v < 250).count();
    let ink_ratio = ink_pixels as f64 * 100.0 / (width as f64 * height as f64);
    println!(
        "A-10 p0 @{width}×{height}: 非零字节 {nonzero_bytes}/{total}, \
         非白字节 {ink_bytes} ({:.2}%), 墨像素 {ink_pixels} ({ink_ratio:.2}%), \
         排版+光栅化 {layout_ms:.1}ms, stride={stride}",
        ink_bytes as f64 * 100.0 / total as f64
    );
    assert!(
        ink_bytes >= MIN_INK_BYTES,
        "帧缓冲里非白字节只有 {ink_bytes}（下限 {MIN_INK_BYTES}）—— \
         排版/光栅化没接上，外部壳层会看到白屏或黑屏"
    );
    // **判据是内容等式**：FFI 交出的帧必须与直调 core 的光栅化是**同一份内容**（逐字节）。
    // 期望值来自另一条独立路径，所以"填一块占位矩形/画个黑底"这类假实现过不了这里。
    let ffi_digest = frame_digest(&ffi_rgba);
    let core_digest = frame_digest(&reference);
    let diff = ffi_rgba
        .iter()
        .zip(reference.iter())
        .filter(|(a, b)| a != b)
        .count();
    println!("帧内容指纹 ffi={ffi_digest:#018x} core={core_digest:#018x}，不同字节 {diff}");
    assert_eq!(
        ffi_digest, core_digest,
        "FFI 帧内容指纹 {ffi_digest:#018x} ≠ 直调 core {core_digest:#018x}\
         （{diff} 字节不同）：FFI 排的不是这份文档/这套字体"
    );

    // 负控制：空白页（白纸）的墨像素必须是 0 —— 证明上面的度量真的能区分
    let font_ok = Renderer::new(&font).expect("字体可解析");
    let blank = font_ok
        .rasterize(
            &LayoutResult {
                setup: PageSetup::a4_default(),
                pages: Vec::new(),
                glyph_count: 0,
            },
            0,
            nat_w,
            nat_h,
        )
        .expect("白纸也要能出图");
    assert_eq!(
        blank.ink_pixels(250),
        0,
        "负控制失败：空白页居然有墨，说明墨判据不是「有内容」的证据"
    );

    // ---------- 6) 每个非空白字形都必须真的落墨（逐字形内容等式）----------
    // 期望值 = `LayoutResult` 里每一个非空白字形（来自源输入 canonical + 文档契约 1568 字形），
    // 不是"像素数够多"。丢字/错位/占位矩形都会在这里红。
    let non_blank_glyphs = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .flat_map(|l| l.glyphs.iter())
        .filter(|g| !g.ch.is_whitespace())
        .count();
    let misses = glyph_ink_misses(&res, 0, &img, &gray);
    println!(
        "逐字形核对：全文字形 {} / 非空白字形 {non_blank_glyphs}，没落墨 {}",
        res.glyph_count,
        misses.len()
    );
    assert_eq!(
        res.glyph_count, A10_GLYPHS,
        "A-10 应排 {A10_GLYPHS} 个字形（bench/a10-minimal/README.md 的验收基线）"
    );
    assert_eq!(
        misses,
        Vec::<String>::new(),
        "{} 个非空白字形没落墨（前 5 个：{:?}）—— 字形没落在 LayoutResult 说的位置",
        misses.len(),
        &misses[..misses.len().min(5)]
    );

    // 已知有字的一行 vs 页边距：两处像素值必须不同（有字 = 满覆盖黑，边距 = 纯白）
    let page0 = &res.pages[0];
    let block0 = &page0.blocks[0];
    let line0 = &block0.lines[0];
    let g0 = &line0.glyphs[0];
    // 坐标一律经 page_point（img.page_to_px 内部就是它），不自算偏移
    let (gx, gy) = img.page_to_px(&res, g0.x, line0.baseline);
    let em_px = g0.size.to_pt_f64() * img.scale;
    let (gx1, gy1) = img.page_to_px(
        &res,
        g0.x + g0.advance,
        line0.baseline - Length::from_milli((g0.size.milli() as f64 * 0.95) as i32),
    );
    let text_box = (
        gx.floor().max(0.0) as u32,
        gy1.floor().max(0.0) as u32,
        gx1.ceil().max(0.0) as u32,
        gy.ceil().max(0.0) as u32,
    );
    let (text_ink, text_darkest) = ink_in_box(
        &gray, width, height, text_box.0, text_box.1, text_box.2, text_box.3,
    );
    // 页边距（版心之上 20pt 处，x 取版心左缘）：必须纯白
    let (mx, my) = img.page_to_px(&res, Length::ZERO, Length::from_milli(-20_000));
    let margin_box = (
        mx.floor().max(0.0) as u32,
        my.floor().max(0.0) as u32,
        (mx + 40.0) as u32,
        (my + 12.0) as u32,
    );
    let (margin_ink, margin_darkest) = ink_in_box(
        &gray,
        width,
        height,
        margin_box.0,
        margin_box.1,
        margin_box.2,
        margin_box.3,
    );
    println!(
        "有字框 {text_box:?}（em={em_px:.1}px）：墨点 {text_ink}、最暗 {text_darkest}；\
         页边距 {margin_box:?}：墨点 {margin_ink}、最暗 {margin_darkest}"
    );
    assert_eq!(
        margin_ink, 0,
        "页边距 ({margin_box:?}) 里有 {margin_ink} 个墨点（最暗 {margin_darkest}）——\
         版心与纸张的坐标契约被破坏"
    );
    assert_eq!(margin_darkest, 255, "页边距必须是纯白纸");
    // 「墨是黑、纸是白」这条契约的直接等式：有字框里必须出现满覆盖像素，边距必然是 255
    assert_eq!(
        text_darkest, INK_FULL,
        "有字框 {text_box:?} 的最暗像素是 {text_darkest}，不是满覆盖（{INK_FULL}）——\
         笔画被冲淡或字形没落在这里"
    );
    assert_ne!(
        text_darkest, margin_darkest,
        "有字区域({text_darkest}) 与空白区域({margin_darkest}) 的像素值必须不同"
    );

    // ---------- 7) 多页：翻到第 2 页也必须有墨 ----------
    assert_eq!(
        unsafe { matia_set_page(h, 1) },
        Status::Ok,
        "A-10 有 2 页，set_page(1) 必须成功"
    );
    let view2 = unsafe { matia_acquire_frame(h, nat_w, nat_h) };
    assert!(!view2.is_null());
    let rgba2 =
        unsafe { std::slice::from_raw_parts((*view2).data, (*view2).len as usize) }.to_vec();
    assert_eq!(unsafe { matia_release_frame(h, view2) }, Status::Ok);
    let ink2 = rgba2.iter().filter(|b| **b < 250).count();
    println!("A-10 p1: 非白字节 {ink2}");
    assert!(
        ink2 as usize >= MIN_INK_BYTES / 2,
        "第 2 页也必须有墨（实得 {ink2}）"
    );
    assert_ne!(rgba2, ffi_rgba, "两页内容必须不同（否则页码没生效）");

    // ---------- 8) 端到端产物：PGM + BMP ----------
    let dir = out_dir();
    let pgm0 = dir.join("a10-page0.pgm");
    let pgm1 = dir.join("a10-page1.pgm");
    let bmp0 = dir.join("a10-page0.bmp");
    write_pgm(&pgm0, width, height, &gray);
    write_pgm(&pgm1, width, height, &rgba_to_gray(&rgba2));
    write_bmp(&bmp0, width, height, &gray);
    println!(
        "产物：{} / {} / {}",
        pgm0.display(),
        pgm1.display(),
        bmp0.display()
    );
    println!(
        "非零像素比例 = {:.2}%（非零字节 = {}）",
        ink_ratio, nonzero_bytes
    );
    // 产物必须真的落盘且**内容**正确：PGM = 头 + 帧灰度，逐字节相等
    let mut want_pgm = format!("P5\n{width} {height}\n255\n").into_bytes();
    want_pgm.extend_from_slice(&gray);
    assert_eq!(
        std::fs::read(&pgm0).expect("PGM 必须写完"),
        want_pgm,
        "PGM 内容必须逐字节等于「头 + FFI 帧灰度」（人工看图看的必须就是这一帧）"
    );

    assert_eq!(unsafe { matia_free(h) }, Status::Ok);
}

#[test]
fn test_ffi_acquire_frame_matches_requested_size_for_any_viewport() {
    // 窗口缩放：换视口**只改像素密度，不改内容**。
    // 判据是两条内容等式，不是"墨要多于某个数"：
    //   ① 同一尺寸下，FFI 帧的内容指纹必须等于直调 core 的光栅化（期望值来自另一条路径）；
    //   ② 换分辨率后，**每一个非空白字形仍然必须落墨**（期望清单来自 LayoutResult）。
    let (mta, _, tree) = a10_ground_truth();
    let font = font_bytes();
    let h = unsafe { matia_open_font(mta.as_ptr(), mta.len(), font.as_ptr(), font.len()) };
    assert!(!h.is_null());
    assert_eq!(unsafe { matia_layout(h) }, Status::Ok);

    let font_ok = Renderer::new(&font).expect("字体可解析");
    let res = font_ok
        .layout(&tree, &PageSetup::a4_default())
        .expect("独立 ground truth 必须能排版");

    // 三种分辨率下都按**纸面归一**统计非白占比，供最后的"同尺度内容不变"判据用。
    let mut ratios: Vec<f64> = Vec::new();
    for (w, hh) in [(400u32, 566u32), (794, 1123), (1600, 1131)] {
        let t = std::time::Instant::now();
        let view = unsafe { matia_acquire_frame(h, w, hh) };
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        assert!(!view.is_null(), "{w}×{hh} 借帧失败");
        let ffi_rgba = unsafe {
            let v = &*view;
            assert_eq!((v.width, v.height, v.stride), (w, hh, w * 4));
            std::slice::from_raw_parts(v.data, v.len as usize).to_vec()
        };
        assert_eq!(unsafe { matia_release_frame(h, view) }, Status::Ok);

        // ① 同尺寸内容等式：FFI 交出的帧 == 直调 core 在同一尺寸下的光栅化
        let img = font_ok
            .rasterize(&res, 0, w, hh)
            .expect("直调 core 光栅化必须成功");
        let ffi_digest = frame_digest(&ffi_rgba);
        let core_digest = frame_digest(&img.to_rgba8());
        assert_eq!(
            ffi_digest, core_digest,
            "{w}×{hh}: FFI 帧内容指纹 {ffi_digest:#018x} ≠ 直调 core {core_digest:#018x}"
        );

        // ② 内容不变：每个非空白字形在这个分辨率下也必须落墨
        let gray = rgba_to_gray(&ffi_rgba);
        let misses = glyph_ink_misses(&res, 0, &img, &gray);
        let ratio = page_ink_ratio(&res, &img, &gray);
        ratios.push(ratio);
        println!(
            "acquire_frame {w}×{hh}（含光栅化）：{ms:.1}ms，内容指纹 {ffi_digest:#018x}，\
             非白占比 {:.2}%，没落墨字形 {}",
            ratio * 100.0,
            misses.len()
        );
        assert_eq!(
            misses,
            Vec::<String>::new(),
            "{w}×{hh}: {} 个字形没落墨（前 5 个：{:?}）—— 换分辨率丢了内容",
            misses.len(),
            &misses[..misses.len().min(5)]
        );
    }

    // ③ 分辨率更高但**缩放相同**的两种视口下，纸面墨覆盖率必须一致（容差 0.5 个百分点）。
    //
    // 为什么只比这两个：400×566 的缩放只有 0.672，10.5pt 正文在那里约 7px 高、笔画不足 1px，
    // 抗锯齿把墨摊到更多像素上，覆盖率会系统性偏高（实测 14.0% vs 9.85%）——那是**像素化误差**，
    // 不是内容差异。794×1123 与 1600×1131 的缩放几乎相同（1.334 vs 1.343），
    // 同一份内容在同一尺度下覆盖率只允许差 0.5 个百分点。
    // （内容本身由 ①② 的内容等式钉住；这条只兜"换视口时整页错位/漏画"。）
    let delta = (ratios[1] - ratios[2]).abs();
    println!(
        "纸面墨覆盖率：400×566={:.2}% / 794×1123={:.2}% / 1600×1131={:.2}%；同尺度差 {:.2} 个百分点",
        ratios[0] * 100.0,
        ratios[1] * 100.0,
        ratios[2] * 100.0,
        delta * 100.0
    );
    assert!(
        (ratios[1] - ratios[2]).abs() < 0.005,
        "794×1123({:.2}%) 与 1600×1131({:.2}%) 缩放几乎相同（1.334 vs 1.343），\
         纸面墨覆盖率不应差 {:.2} 个百分点（容差 0.5）——内容随视口变了",
        ratios[1] * 100.0,
        ratios[2] * 100.0,
        (ratios[1] - ratios[2]).abs() * 100.0
    );

    assert_eq!(unsafe { matia_free(h) }, Status::Ok);
}

#[test]
fn test_ffi_layout_writes_frame_even_when_only_matia_open_was_used() {
    // 老壳层路径：matia_open（不带字体）→ layout 必须老实报 NoFont，而不是 Ok + 黑屏
    let (mta, _, _) = a10_ground_truth();
    let h = unsafe { matia_open(mta.as_ptr(), mta.len()) };
    assert!(!h.is_null(), "不带字体也要能打开文档（向后兼容）");
    assert_eq!(
        unsafe { matia_layout(h) },
        Status::NoFont,
        "没有字体时必须报 NoFont，不能假装排版成功"
    );
    assert_eq!(
        unsafe { matia_last_error(h) },
        3001,
        "对应 MT-3001（字体读不到）"
    );
    // 补上字体后必须立刻能排
    let font = font_bytes();
    assert_eq!(
        unsafe { matia_set_font(h, font.as_ptr(), font.len()) },
        Status::Ok
    );
    assert_eq!(unsafe { matia_layout(h) }, Status::Ok);
    assert_eq!(unsafe { matia_free(h) }, Status::Ok);
}
