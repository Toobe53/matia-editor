// SPDX-License-Identifier: Apache-2.0
//! T-075 图像管线 v1（png 解码 + `PageItem::Image` + PDF/SVG/HTML 三格式渲染）。
//!
//! 测试口径（全部是**内容等式**，不是阈值/近似）：
//! 1. `test_png_decode_roundtrip`：`png` crate 编码已知像素 → `decode_png` 后逐字节比较 RGBA。
//!    灰度/RGB/RGBA 三种颜色类型 + 坏 magic/超大输入/超大尺寸的明确错误。
//! 2. `test_image_xobject_emitted`：构造 1 页 `LayoutResult` + 一条 `PageItem::Image`，
//!    断言 PDF 里 `/Subtype /Image`、宽高、颜色空间、**精确 ImageMatrix**（手算 pt 三位小数）
//!    与 `/XObject` 资源字典；并单独断言 Type3 兜底路径（纯图文档 → 无字形 → 走 Type3）
//!    也能画图、不 panic。
//! 3. `test_image_rendered_svg_html`：SVG `<image>` 的 x/y/width/height 精确、HTML `<img>`
//!    的百分比位置精确、两份 data URI 解码回来的 PNG 像素与输入**逐字节相等**。
//! 4. `test_invalid_image_rejected`：坏输入 → `Err`（`MT-4001` + 文案含"图像"），且导出
//!    不 panic（含"像素长度不自洽"的防御性路径）。
//! 5. `test_no_image_document_unchanged`：**无图样张**三格式 sha256 与改前逐字节相同
//!    （I2 黄金判据的 T-075 复验；值来自 `docs/dev/visual-baseline.md` §9.2 与 CLI 实跑）。
//!
//! 字体缺失时（LFS 未拉取）按仓内既有约定跳过依赖字体的用例，而不是伪造排版结果。

use std::path::PathBuf;
use std::sync::Arc;

use matia_core::doc::resources::{decode_png, DecodedImage, MAX_IMAGE_EDGE, MAX_PNG_BYTES};
use matia_core::geom::Length;
use matia_core::layout::{
    layout_blocks, paragraphs_from_text, BlockKind, LayoutResult, PageImage, PageItem, PageSetup,
};
use matia_core::render::html::{to_single_html, Timeline};
use matia_core::render::registry::{Capabilities, ExportOpts, ExporterId, Registry};
use matia_core::render::svg::{all_pages_to_svg, page_to_svg};
use skrifa::FontRef;

// ---------------------------------------------------------------- 夹具

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 字体（缺字体时返回 None，测试跳过；bootstrap.sh / git lfs pull 会拉）。
fn font_bytes() -> Option<Vec<u8>> {
    std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf")).ok()
}

/// 已知像素的 2×2 测试图（RGB，编码成真 PNG 再走 `decode_png`）。
fn fixture_rgb_png() -> Vec<u8> {
    // 行优先：红、绿 / 蓝、白
    encode_png(
        2,
        2,
        png::ColorType::Rgb,
        &[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255],
    )
}

fn fixture_decoded() -> DecodedImage {
    decode_png(&fixture_rgb_png()).expect("夹具 PNG 必须解码成功")
}

fn encode_png(width: u32, height: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(color);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("测试编码器写头部");
        writer.write_image_data(data).expect("测试编码器写像素");
    }
    out
}

/// 一页 A4 真实排版结果 + 追加一条 `PageItem::Image`（rect 单位：Length，版心坐标）。
fn a4_with_image(font: &FontRef<'_>, img: PageImage) -> LayoutResult {
    let mut res = layout_blocks(
        &[(BlockKind::Paragraph, "图像通道测试正文。".to_string())],
        font,
        &PageSetup::a4_default(),
    );
    assert_eq!(res.pages.len(), 1, "夹具必须是单页 A4");
    res.pages[0].items.push(PageItem::Image(img));
    res
}

/// 页面坐标（L2：纸张左上、y 向下、pt）——测试侧**独立**用 `page_point` 求值，
/// 与渲染器同一个坐标契约（H3），不是从产物回读。
fn page_xy(res: &LayoutResult, x: Length, y: Length) -> (f64, f64) {
    matia_core::layout::page_point(res, x, y)
}

/// 测试图在页内的目标矩形（版心坐标，1/1000pt）：left=30mm、top=40mm、50mm × 30mm。
fn image_rect() -> (Length, Length, Length, Length) {
    (
        Length::from_mm(30),
        Length::from_mm(40),
        Length::from_mm(50),
        Length::from_mm(30),
    )
}

fn page_image_like(img: &DecodedImage) -> PageImage {
    let (left, top, width, height) = image_rect();
    PageImage {
        px_w: img.width_px,
        px_h: img.height_px,
        pixels: Arc::from(img.rgba.clone().into_boxed_slice()),
        left,
        top,
        width,
        height,
    }
}

// ---------------------------------------------------------------- PDF 流扫描器（测试专用）

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}

/// 把成品 PDF 切成 `(对象字典, 流载荷)`（只服务本文件断言；生产代码从不读自己的 PDF）。
fn pdf_streams(pdf: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(rel) = find(&pdf[i..], b"stream\n") {
        let at = i + rel;
        let data_start = at + "stream\n".len();
        let Some(end_rel) = find(&pdf[data_start..], b"\nendstream") else {
            break;
        };
        let data_end = data_start + end_rel;
        let obj_start = rfind(&pdf[..at], b"obj\n").map(|p| p + 4).unwrap_or(0);
        let dict = String::from_utf8_lossy(&pdf[obj_start..at]).to_string();
        out.push((dict, pdf[data_start..data_end].to_vec()));
        i = data_end + "\nendstream".len();
    }
    out
}

/// 除"图内容流 / 规则流 / 图像 XObject"之外的流（正文内容流 + 字体程序 + ToUnicode……）。
fn pdf_non_graphic_streams(pdf: &[u8]) -> Vec<Vec<u8>> {
    pdf_streams(pdf)
        .into_iter()
        .filter(|(dict, payload)| !dict.contains("/Subtype /Image") && !payload.starts_with(b"q "))
        .map(|(_, payload)| payload)
        .collect()
}

// ---------------------------------------------------------------- SHA-256（自足，无新依赖）

/// SHA-256（FIPS 180-4）；正确性由"与 `shasum -a 256` 结果逐字符相等"的金标常量保证。
fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let b = &chunk[i * 4..i * 4 + 4];
            *slot = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

// ---------------------------------------------------------------- base64 解码（测试侧校验 data URI）

fn base64_decode(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut nbits = 0u32;
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            other => panic!("data URI 里出现非法 base64 字符: {other}"),
        };
        acc = (acc << 6) | u32::from(v);
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
        }
    }
    out
}

fn default_need() -> Capabilities {
    Capabilities::NONE
}

// ---------------------------------------------------------------- 1) 解码

#[test]
fn test_png_decode_roundtrip() {
    // ---- RGB → RGBA（alpha 补 255）----
    let decoded = fixture_decoded();
    assert_eq!((decoded.width_px, decoded.height_px), (2, 2));
    assert_eq!(decoded.rgba.len(), 2 * 2 * 4, "RGBA 字节数必须 = w×h×4");
    assert_eq!(
        decoded.rgba,
        vec![
            255, 0, 0, 255, // 红
            0, 255, 0, 255, // 绿
            0, 0, 255, 255, // 蓝
            255, 255, 255, 255, // 白
        ],
        "RGB 2×2 必须逐像素转成 RGBA（alpha=255）"
    );

    // ---- RGBA 原样（alpha 不丢）----
    let rgba_px = [
        10u8, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160,
    ];
    let rgba_png = encode_png(2, 2, png::ColorType::Rgba, &rgba_px);
    let rgba = decode_png(&rgba_png).expect("RGBA PNG 必须解码成功");
    assert_eq!(rgba.rgba, rgba_px.to_vec(), "RGBA 必须逐字节保留 alpha");

    // ---- 8-bit 灰度 → RGBA（r=g=b=灰，alpha=255）----
    let gray_px = [0u8, 85, 170, 255];
    let gray_png = encode_png(2, 2, png::ColorType::Grayscale, &gray_px);
    let gray = decode_png(&gray_png).expect("灰度 PNG 必须解码成功");
    assert_eq!(
        gray.rgba,
        vec![0, 0, 0, 255, 85, 85, 85, 255, 170, 170, 170, 255, 255, 255, 255, 255],
        "8-bit 灰度必须展开成 RGBA"
    );

    // ---- 灰度 + alpha → RGBA ----
    let ga_px = [7u8, 200, 9, 100];
    let ga_png = encode_png(2, 1, png::ColorType::GrayscaleAlpha, &ga_px);
    let ga = decode_png(&ga_png).expect("灰度+alpha PNG 必须解码成功");
    assert_eq!(
        ga.rgba,
        vec![7, 7, 7, 200, 9, 9, 9, 100],
        "灰度+alpha 必须展开成 RGBA"
    );

    // ---- 明确错误：坏 magic / 超长输入 / 超大尺寸（不 panic、不 unwrap）----
    let err = decode_png(b"not a png at all").expect_err("坏 magic 必须报错");
    assert_eq!(err.code, matia_core::error::Code::ExportUnsupported);
    assert!(err.to_string().contains("MT-4001"), "{err}");
    assert!(
        err.detail.contains("图像"),
        "detail 必须点名图像资源：{err}"
    );

    let oversized = vec![0u8; MAX_PNG_BYTES + 1];
    let err = decode_png(&oversized).expect_err("超过 8 MiB 的输入必须报错");
    assert_eq!(err.code, matia_core::error::Code::ExportUnsupported);
    assert!(
        err.detail.contains("过大"),
        "超长输入必须点名长度限制：{err}"
    );

    // 单边 4097（> 4096）必须被头部检查挡住，而不是先分配 4097×1 的缓冲。
    let too_wide = encode_png(
        MAX_IMAGE_EDGE + 1,
        1,
        png::ColorType::Rgb,
        &vec![0u8; 3 * 4097],
    );
    let err = decode_png(&too_wide).expect_err("宽 4097px 必须报错");
    assert!(
        err.detail.contains("尺寸超限"),
        "超尺寸必须点名单边上限：{err}"
    );
    let too_tall = encode_png(
        1,
        MAX_IMAGE_EDGE + 1,
        png::ColorType::Rgb,
        &vec![0u8; 3 * 4097],
    );
    let err = decode_png(&too_tall).expect_err("高 4097px 必须报错");
    assert!(err.detail.contains("尺寸超限"), "{err}");

    // 空输入也是明确错误（不是 panic）。
    assert!(decode_png(&[]).is_err(), "空输入必须报错");
}

// ---------------------------------------------------------------- 2) PDF /XObject

#[test]
fn test_image_xobject_emitted() {
    let Some(fb) = font_bytes() else { return };
    let Ok(font) = FontRef::new(&fb) else { return };
    let img = fixture_decoded();
    let page_img = page_image_like(&img);
    let res = a4_with_image(&font, page_img.clone());
    let (left, top, width, height) = image_rect();
    assert_eq!(
        (res.pages[0].items.len(), res.glyph_count > 0),
        (1, true),
        "夹具必须同时有正文与一条 Image（文本层不受影响才有对照）"
    );

    let registry = Registry::with_builtin();
    let opts = ExportOpts::default();
    let pdf = registry
        .export(ExporterId::Pdf, &res, &font, &opts, &default_need())
        .expect("R-11 v2：Image 变体必须放行（PDF 已接 /XObject /Image）");
    let text = String::from_utf8_lossy(&pdf);

    // ---- XObject 字典内容等式 ----
    assert!(
        text.contains("/Subtype /Image"),
        "PDF 必须真的产出 image XObject"
    );
    assert_eq!(
        text.matches("/Subtype /Image").count(),
        1,
        "一张唯一图只许一个 image XObject（去重）"
    );
    assert!(
        text.contains("/Width 2 /Height 2"),
        "XObject 宽高必须等于像素尺寸"
    );
    assert!(text.contains("/ColorSpace /DeviceRGB"), "v1 固定 DeviceRGB");
    assert!(text.contains("/BitsPerComponent 8"), "8-bit 分量");
    assert!(
        text.contains("/Filter /FlateDecode"),
        "像素数据必须 Flate 压缩"
    );

    // ---- 精确 ImageMatrix（独立手算：A4 210×297mm、margin 25mm、Length 定点三位小数）----
    //
    //   page_point(left, top)          = (70.866 + 85.039, 70.866 + 113.386) = (155.905, 184.252)
    //   矩形下边（y 向下）              = 184.252 + 85.039 = 269.291
    //   PDF y（原点左下，to_pdf_space）= 841.890 - 269.291 = 572.599
    //   w/h = 50mm/30mm                = 141.732 / 85.039
    let (x0, y_top) = page_xy(&res, left, top);
    let (_, y_bottom_down) = page_xy(&res, left, top + height);
    let y_pdf = res.setup.height.to_pt_f64() - y_bottom_down;
    assert_eq!(
        (
            format!("{x0:.3}"),
            format!("{y_top:.3}"),
            format!("{y_pdf:.3}")
        ),
        (
            "155.905".to_string(),
            "184.252".to_string(),
            "572.599".to_string()
        ),
        "手算页面几何必须钉死"
    );
    let expected_op = format!(
        "q {:.3} 0 0 {:.3} {:.3} {:.3} cm /Im0 Do Q",
        width.to_pt_f64(),
        height.to_pt_f64(),
        x0,
        y_pdf
    );
    assert_eq!(
        expected_op,
        "q 141.732 0 0 85.039 155.905 572.599 cm /Im0 Do Q".to_string(),
        "预期算子本身必须与手算值一致"
    );
    assert!(
        text.contains(&expected_op),
        "PDF 图片段内容流必须恰好是手算 ImageMatrix：{expected_op}"
    );

    // ---- 资源字典 /Contents 关联 ----
    assert!(
        text.contains("/XObject << /Im0 "),
        "页资源字典必须登记 /XObject << /Im0 … >>"
    );
    assert!(
        text.contains("/Im0 Do"),
        "内容流必须用 /Im0 Do 引用 XObject"
    );
    assert_eq!(
        text.matches("/Contents [").count(),
        1,
        "有图的一页必须写 /Contents 数组（正文流 + 图片段流）"
    );
    assert_eq!(
        text.matches("/Subtype /Type0").count(),
        1,
        "有正文的文档必须走 Type0 主路径（否则下面的覆盖不是主路径）"
    );

    // ---- 文本层不受影响：除图内容流/图像 XObject 外的每个流逐字节相同 ----
    let mut clean = res.clone();
    clean.pages[0].items.clear();
    let pdf_clean = registry
        .export(ExporterId::Pdf, &clean, &font, &opts, &default_need())
        .expect("无图对照必须导出成功");
    assert!(
        !pdf_non_graphic_streams(&pdf).is_empty(),
        "对照里必须真的扫到正文/字体/CMap 流（否则下面的相等无信息量）"
    );
    assert_eq!(
        pdf_non_graphic_streams(&pdf),
        pdf_non_graphic_streams(&pdf_clean),
        "图改变了文本层/字体流字节（它只许新增图内容流与 XObject）"
    );

    // ---- 确定性：同一输入两次导出逐字节相同 ----
    let pdf2 = registry
        .export(ExporterId::Pdf, &res, &font, &opts, &default_need())
        .expect("重复导出必须成功");
    assert_eq!(pdf, pdf2, "同一 LayoutResult 两次 PDF 导出必须逐字节相同");

    // ---- Type3 兜底路径：纯图文档（无字形 → Type0 回退 Type3）也必须画图、不 panic ----
    let mut image_only = res.clone();
    for page in &mut image_only.pages {
        page.blocks.clear();
    }
    image_only.glyph_count = 0;
    image_only.pages[0].items.clear();
    image_only.pages[0].items.push(PageItem::Image(page_img));
    let pdf3 = registry
        .export(ExporterId::Pdf, &image_only, &font, &opts, &default_need())
        .expect("Type3 兜底路径必须支持 Image（不得报 MT-4001、不得 panic）");
    let text3 = String::from_utf8_lossy(&pdf3);
    // 纯图文档没有字形 → Type0 主路径在 `pairs.is_empty()` 处让路，产物里因此**没有**
    // 任何 Type0/ToUnicode 对象（Type3 字体对象也只在有字形时才建）。用"没有主路径的
    // 痕迹"证明走的是兜底路径，比找 `/Subtype /Type3` 更可靠：零字形的兜底产物里
    // 本就不会出现 Type3 字体字典。
    assert!(
        !text3.contains("/Subtype /Type0") && !text3.contains("/ToUnicode"),
        "纯图文档（无字形）必须由 Type3 兜底路径接管（不得出现 Type0 主路径对象）"
    );
    assert!(
        pdf3.starts_with(b"%PDF-1.4") && text3.contains("/Type /Page"),
        "Type3 兜底产物必须是结构完整的 PDF"
    );
    assert!(
        text3.contains("/Subtype /Image"),
        "Type3 兜底路径同样必须产出 image XObject"
    );
    assert!(
        text3.contains(&expected_op),
        "Type3 兜底路径的 ImageMatrix 必须与 Type0 主路径一致：{expected_op}"
    );
}

// ---------------------------------------------------------------- 3) SVG / HTML

#[test]
fn test_image_rendered_svg_html() {
    let Some(fb) = font_bytes() else { return };
    let Ok(font) = FontRef::new(&fb) else { return };
    let img = fixture_decoded();
    let page_img = page_image_like(&img);
    let res = a4_with_image(&font, page_img);
    let (left, top, width, height) = image_rect();
    let (x, y) = page_xy(&res, left, top);
    let expected_svg = format!(
        "<image x=\"{x:.3}\" y=\"{y:.3}\" width=\"{:.3}\" height=\"{:.3}\" href=\"data:image/png;base64,",
        width.to_pt_f64(),
        height.to_pt_f64()
    );
    assert_eq!(
        (format!("{x:.3}"), format!("{y:.3}")),
        ("155.905".to_string(), "184.252".to_string()),
        "SVG 的 x/y 必须与手算页面坐标一致"
    );

    // ---- SVG（单页与多页两条输出路径都要画）----
    let single = page_to_svg(&res, 0, &font);
    let multi = all_pages_to_svg(&res, &font);
    for (name, svg) in [("single", single), ("multi", multi)] {
        assert_eq!(
            svg.matches("<image ").count(),
            1,
            "{name} SVG 必须恰好一条 <image>"
        );
        assert!(
            svg.contains(&expected_svg),
            "{name} SVG 的 <image> 几何必须精确：{expected_svg}"
        );
        let start = svg.find(&expected_svg).expect("上一条断言已保证存在");
        let payload_start = start + expected_svg.len();
        let payload_end = payload_start
            + svg[payload_start..]
                .find('"')
                .expect("data URI 必须有闭合引号");
        let payload = &svg[payload_start..payload_end];
        assert!(!payload.is_empty(), "SVG 必须内联非空 PNG data URI");
        // data URI 解回来的 PNG 必须逐像素等于输入（三格式同一份像素来源）。
        let png_bytes = base64_decode(payload);
        let roundtrip = decode_png(&png_bytes).expect("SVG data URI 必须是合法 PNG");
        assert_eq!(
            roundtrip, img,
            "{name} SVG 内联的 PNG 像素必须与解码后的输入逐字节相等"
        );
    }

    // ---- HTML ----
    let html = to_single_html("图像管线", &res, &font, &Timeline::default());
    let page_w = res.setup.width.to_pt_f64();
    let page_h = res.setup.height.to_pt_f64();
    let left_pct = x / page_w * 100.0;
    let top_pct = y / page_h * 100.0;
    let width_pct = width.to_pt_f64() / page_w * 100.0;
    let height_pct = height.to_pt_f64() / page_h * 100.0;
    let expected_img = format!(
        "<img class=\"image\" data-x-pt=\"{x:.3}\" data-page-y=\"{y:.3}\" \
data-width-pt=\"{:.3}\" data-ht-pt=\"{:.3}\" \
style=\"position:absolute;left:{left_pct:.4}%;top:{top_pct:.4}%;\
width:{width_pct:.4}%;height:{height_pct:.4}%\" src=\"data:image/png;base64,",
        width.to_pt_f64(),
        height.to_pt_f64()
    );
    assert_eq!(html.matches("<img ").count(), 1, "HTML 必须恰好一条 <img>");
    assert!(
        html.contains(&expected_img),
        "HTML 的 <img> 定位必须精确（百分比 + 页面坐标原值）：{expected_img}"
    );
    let start = html.find(&expected_img).expect("上一条断言已保证存在");
    let payload_start = start + expected_img.len();
    let payload_end = payload_start
        + html[payload_start..]
            .find('"')
            .expect("HTML data URI 必须有闭合引号");
    let payload = &html[payload_start..payload_end];
    assert!(!payload.is_empty(), "HTML 必须内联非空 PNG data URI");
    let roundtrip = decode_png(&base64_decode(payload)).expect("HTML data URI 必须是合法 PNG");
    assert_eq!(roundtrip, img, "HTML 内联的 PNG 像素必须与输入逐字节相等");

    // ---- 无图文档的 SVG/HTML 不得出现图像元素（负控制）----
    let mut clean = res.clone();
    clean.pages[0].items.clear();
    assert_eq!(
        page_to_svg(&clean, 0, &font).matches("<image ").count(),
        0,
        "无图文档的 SVG 不得出现 <image>"
    );
    assert_eq!(
        to_single_html("图像管线", &clean, &font, &Timeline::default())
            .matches("<img ")
            .count(),
        0,
        "无图文档的 HTML 不得出现 <img>"
    );
}

// ---------------------------------------------------------------- 4) 非法输入

#[test]
fn test_invalid_image_rejected() {
    use matia_core::error::Code;

    // ---- 解码层：非法/超限输入必须 Err，码与文案内容等式 ----
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("坏 magic", b"definitely not a png".to_vec()),
        ("空输入", Vec::new()),
        ("超长输入", vec![0u8; MAX_PNG_BYTES + 1]),
        (
            "超宽",
            encode_png(
                MAX_IMAGE_EDGE + 1,
                1,
                png::ColorType::Rgb,
                &vec![0u8; 3 * 4097],
            ),
        ),
        (
            "超高",
            encode_png(
                1,
                MAX_IMAGE_EDGE + 1,
                png::ColorType::Rgb,
                &vec![0u8; 3 * 4097],
            ),
        ),
    ];
    for (case, bytes) in cases {
        let err = decode_png(&bytes).expect_err(case);
        assert_eq!(
            err.code,
            Code::ExportUnsupported,
            "{case} 必须用既有 image 类码（MT-4001）"
        );
        assert_eq!(err.code.to_string(), "MT-4001", "{case} 稳定编号不得换");
        let msg = err.to_string();
        assert!(
            msg.contains("MT-4001 图像"),
            "{case} 文案必须点名 MT-4001 图像：{msg}"
        );
        assert!(
            err.detail.contains("图像"),
            "{case} detail 必须点名图像：{err}"
        );
    }

    // ---- 渲染层：坏 PageImage（像素长度与 px_w×px_h×4 不自洽）不得 panic ----
    // 正常 `decode_png` 不会产出这种值；这里钉住的是"渲染器遇到坏数据跳过而不是崩"。
    let Some(fb) = font_bytes() else { return };
    let Ok(font) = FontRef::new(&fb) else { return };
    let mut res = layout_blocks(
        &[(BlockKind::Paragraph, "坏图像防御测试。".to_string())],
        &font,
        &PageSetup::a4_default(),
    );
    res.pages[0].items.push(PageItem::Image(PageImage {
        px_w: 2,
        px_h: 2,
        // 期望 16 字节，这里只给 3 字节 → 防御性跳过
        pixels: Arc::from(vec![1u8, 2, 3].into_boxed_slice()),
        left: Length::from_mm(10),
        top: Length::from_mm(10),
        width: Length::from_mm(10),
        height: Length::from_mm(10),
    }));
    let registry = Registry::with_builtin();
    let opts = ExportOpts::default();
    for id in [ExporterId::Pdf, ExporterId::Svg, ExporterId::Html] {
        let out = registry
            .export(id, &res, &font, &opts, &default_need())
            .expect("坏像素长度只许跳过该图，不许 panic/报错");
        let text = String::from_utf8_lossy(&out);
        assert!(
            !text.contains("/Subtype /Image")
                && !text.contains("<image ")
                && !text.contains("<img "),
            "{id} 对不自洽像素必须跳过而不是写出坏图"
        );
        assert!(
            text.contains("/Type /Page") || text.contains("<svg") || text.contains("<!doctype"),
            "{id} 跳过坏图后其余输出必须正常"
        );
    }
}

// ---------------------------------------------------------------- 5) 无图文档零变化

#[test]
fn test_no_image_document_unchanged() {
    // I2 黄金判据的 T-075 复验：**无图**样张的三格式产物与改前逐字节相同。
    // 金标来自 CLI 实跑（`matia typeset docs/sample/lesson-3p.txt --font …`）的三份 sha256。
    // T-072 有意义地重 bless：标题编号默认启用 → 标题块多一个编号字形（`1`；全角空格
    // 是 KP 胶、不产字形），字形数 4843→4844，三格式字节因此全变（PDF +3661 B）。
    // 判据本身（无图文档 items 全空、三格式 sha 与磁盘产物一致）一条没动。
    const GOLDEN_PDF: &str = "175883f948830aa6ddc07c42fc06361e5890d3e51bbd13f349b4c7470af8f39e";
    const GOLDEN_SVG: &str = "2157bec76f44e4788ad69374c5d347f30c6c830c26a03620e609957b931b3258";
    const GOLDEN_HTML: &str = "9965415ad7b9c2cfee43dde325368ddc726bfd262c196eefb362b7bc1a9c5510";

    let Some(fb) = font_bytes() else { return };
    let Ok(font) = FontRef::new(&fb) else { return };
    let text = std::fs::read_to_string(asset("docs/sample/lesson-3p.txt"))
        .expect("样张缺失：docs/sample/lesson-3p.txt");
    let setup = PageSetup::a4_default();
    let blocks = paragraphs_from_text(&text);
    let res = layout_blocks(&blocks, &font, &setup);
    assert_eq!(res.pages.len(), 3, "样张必须仍是 3 页");
    assert!(
        res.pages.iter().all(|p| p.items.is_empty()),
        "样张是无图/无表格文档：items 必须全空（T-075 不得在排版侧新增构造点）"
    );

    let registry = Registry::with_builtin();
    let opts = ExportOpts::new("lesson-3p".to_string());
    let need = default_need();
    let pdf = registry
        .export(ExporterId::Pdf, &res, &font, &opts, &need)
        .expect("样张 PDF 导出必须成功");
    let svg = registry
        .export(ExporterId::Svg, &res, &font, &opts, &need)
        .expect("样张 SVG 导出必须成功");
    let html = registry
        .export(ExporterId::Html, &res, &font, &opts, &need)
        .expect("样张 HTML 导出必须成功");

    assert_eq!(
        sha256(&pdf),
        GOLDEN_PDF,
        "无图样张 PDF 必须与改前逐字节相同"
    );
    assert_eq!(
        sha256(&svg),
        GOLDEN_SVG,
        "无图样张 SVG 必须与改前逐字节相同"
    );
    assert_eq!(
        sha256(&html),
        GOLDEN_HTML,
        "无图样张 HTML 必须与改前逐字节相同"
    );
    // 字节数一并钉住：hash 与 size 同时相等才是"逐字节相同"的强证据。
    assert_eq!(pdf.len(), 169_150, "PDF 字节数必须与基线一致");
    assert_eq!(svg.len(), 4_257_712, "SVG 字节数必须与基线一致");
    assert_eq!(html.len(), 4_259_248, "HTML 字节数必须与基线一致");
}
