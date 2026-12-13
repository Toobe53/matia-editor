// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 文档资源解码（T-075 图像管线 v1：PNG）。
//!
//! # 为什么资源解码在 `doc/` 而不是 `render/`
//!
//! 图像是**文档内容**，不是导出格式的细节：同一个 `DecodedImage` 要同时喂给 PDF
//! （`/XObject`，解压后的 RGB 数据）、SVG（`data:image/png`）与 HTML（`<img>`）。
//! 解码只在「文档读入」这一步做一次，三个渲染器消费**同一份**像素；
//! 若放进 `render/`，要么三个渲染器各解码一遍，要么渲染层反向依赖文档层。
//!
//! # 限制（v1 明确值，不是"尽量"）
//!
//! | 限制 | 值 | 理由 |
//! |---|---|---|
//! | 输入 PNG 字节 | ≤ [`MAX_PNG_BYTES`]（8 MiB） | 单图进内存前的第一道闸 |
//! | 单边像素 | ≤ [`MAX_IMAGE_EDGE`]（4096） | 4K 长边足够印刷；再大是排版事故 |
//! | 解码后 RGBA | ≤ [`MAX_DECODED_BYTES`]（64 MiB） | 4096×4096×4 恰好 64 MiB，与上一条同界 |
//!
//! 所有失败路径都返回**明确错误**（`MT-4001` + 中文 detail），不 panic、不 unwrap：
//! 被夹带的坏图或超大图是用户输入，不是引擎 bug。
//!
//! # 像素格式
//!
//! 内部统一 **RGBA8**（每像素 4 字节，行间无 padding）：PDF 用 RGB（W-3 通道丢弃
//! alpha），SVG/HTML 用 RGBA 重新编码 PNG。8-bit RGB/RGBA/灰度/灰度+alpha 全部接受；
//! 调色板与 tRNS 由 `png` crate 的归一化变换展开；16-bit 样本按 `png` 的
//! `normalize_to_color8()` 截到 8 bit（v1 的规格只承诺 8-bit，截断是有意的"能读"而非"精确"）。
#![deny(missing_docs)]

use std::io::Cursor;

use crate::error::{Code, MatiaError};

/// 容器里附属资源的条目前缀（`.mta` 的 `resources/**`）。
pub const RESOURCE_ENTRY_PREFIX: &str = "resources/";

/// 单边像素上限（4096 px）。
pub const MAX_IMAGE_EDGE: u32 = 4096;
/// 输入 PNG 字节上限（8 MiB，含容器开销）。
pub const MAX_PNG_BYTES: usize = 8 * 1024 * 1024;
/// 解码后 RGBA8 字节上限（64 MiB；= `MAX_IMAGE_EDGE² × 4`）。
pub const MAX_DECODED_BYTES: usize = 64 * 1024 * 1024;

/// 解码后的 RGBA8 位图（`rgba.len() == width_px * height_px * 4`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    /// 像素宽（1..=[`MAX_IMAGE_EDGE`]）
    pub width_px: u32,
    /// 像素高（1..=[`MAX_IMAGE_EDGE`]）
    pub height_px: u32,
    /// RGBA8 像素，逐行紧密排列（无行 padding、无 alpha 预乘）
    pub rgba: Vec<u8>,
}

/// 资源名 → 解码后的位图（T-017 图排版的输入表）。
///
/// 键 = **资源名**（[`RESOURCE_ENTRY_PREFIX`] 之后的相对路径，如 `figs/flow.png`），
/// 与语义树 `Figure` 节点的 `text` 同一口径——排版层只用这一张表，不碰容器/文件系统。
pub type ResourceMap = std::collections::BTreeMap<String, DecodedImage>;

/// 构造一条带稳定编号的图像错误。
///
/// 编号选 `MT-4001`（"目标格式装不下文档的某个特性"）：v1 的引擎**装不下**这张图
/// （坏数据/超限/颜色类型不支持）时，导出一张残缺件比明确报错更坏。文案里同时写
/// `MT-4001 图像`，让用户/日志能一眼区分"图像资源失败"与其他导出门禁。
fn image_error(detail: impl core::fmt::Display) -> MatiaError {
    MatiaError::new(Code::ExportUnsupported, format!("MT-4001 图像：{detail}"))
}

/// 把一个 PNG 字节流解码成 RGBA8。
///
/// 支持 8-bit RGB / RGBA / 灰度 / 灰度+alpha（调色板与 tRNS 由 `png` crate 展开）。
/// 失败原因（空输入 / 超过 [`MAX_PNG_BYTES`] / 坏 PNG / 尺寸超限 / 不支持的颜色类型）
/// 一律返回 `MT-4001` + 明确指出是哪一条的 detail。
///
/// **不 panic**：`png` crate 的每次调用都是 `Result`，这里全部转成 [`MatiaError`]；
/// 解码缓冲区按头部声明的尺寸一次性分配（先做上限检查，再分配），不会因恶意头部爆内存。
pub fn decode_png(bytes: &[u8]) -> Result<DecodedImage, MatiaError> {
    if bytes.is_empty() {
        return Err(image_error("PNG 数据为空"));
    }
    if bytes.len() > MAX_PNG_BYTES {
        return Err(image_error(format!(
            "PNG 数据过大：{} 字节 > 上限 {} 字节",
            bytes.len(),
            MAX_PNG_BYTES
        )));
    }

    // 归一化：调色板 → RGB(A)、tRNS → alpha、16-bit → 8-bit、<8-bit 灰度 → 8-bit。
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder
        .read_info()
        .map_err(|e| image_error(format!("PNG 头部解析失败：{e}")))?;

    // 先看头部再做任何大分配：尺寸上限是防"声明 100 万 × 100 万"的恶意图。
    let (width_px, height_px) = {
        let info = reader.info();
        (info.width, info.height)
    };
    if width_px == 0 || height_px == 0 {
        return Err(image_error(format!("PNG 尺寸非法：{width_px}×{height_px}")));
    }
    if width_px > MAX_IMAGE_EDGE || height_px > MAX_IMAGE_EDGE {
        return Err(image_error(format!(
            "PNG 尺寸超限：{width_px}×{height_px}，单边上限 {MAX_IMAGE_EDGE} px"
        )));
    }
    let decoded_bytes = u64::from(width_px) * u64::from(height_px) * 4;
    if decoded_bytes > MAX_DECODED_BYTES as u64 {
        return Err(image_error(format!(
            "PNG 解码后过大：{decoded_bytes} 字节 > 上限 {MAX_DECODED_BYTES} 字节"
        )));
    }

    // 分配与解码。`output_buffer_size()` 只按已校验的头部尺寸计算，不会超过上限。
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|e| image_error(format!("PNG 图像数据解码失败：{e}")))?;
    let (w, h) = (frame.width as usize, frame.height as usize);
    let channels: usize = match frame.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        other => {
            return Err(image_error(format!(
                "不支持的 PNG 颜色类型：{other:?}（v1 只支持 8-bit RGB/RGBA/灰度）"
            )))
        }
    };
    let row_bytes = w
        .checked_mul(channels)
        .ok_or_else(|| image_error("PNG 行字节数溢出"))?;
    let src_bytes = row_bytes
        .checked_mul(h)
        .ok_or_else(|| image_error("PNG 解码后字节数溢出"))?;
    let pixels = buf
        .get(..src_bytes)
        .ok_or_else(|| image_error("PNG 解码缓冲区不足（声明尺寸与实际数据不一致）"))?;

    // 统一转 RGBA8。`channels` 与 `frame.line_size` 必须一致（8-bit 紧密排列），
    // 不一致说明 png crate 的变换输出不符合预期 → 明确报错而不是错位着色。
    if frame.line_size != row_bytes {
        return Err(image_error(format!(
            "PNG 行跨距异常：line_size={} 期望 {}（8-bit 紧密排列）",
            frame.line_size, row_bytes
        )));
    }
    // 变换后只可能是下面四种颜色类型；`channels` 已按此匹配。
    let mut rgba: Vec<u8> = Vec::with_capacity(w * h * 4);
    match channels {
        4 => rgba.extend_from_slice(pixels),
        3 => {
            for px in pixels.chunks_exact(3) {
                rgba.extend_from_slice(px);
                rgba.push(255);
            }
        }
        1 => {
            for &g in pixels {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        _ => {
            // channels == 2：灰度 + alpha
            for px in pixels.chunks_exact(2) {
                rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
    }
    if rgba.len() != w * h * 4 {
        return Err(image_error(format!(
            "RGBA 转换后字节数不符：{} != {}×{}×4",
            rgba.len(),
            w,
            h
        )));
    }
    Ok(DecodedImage {
        width_px: frame.width,
        height_px: frame.height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// 模块级负控制：坏 magic 必须是 Err 而不是 panic（与集成测试 `test_invalid_image_rejected`
    /// 同一判据，但放在单元层保证 `doc::resources` 单测可独立跑）。
    #[test]
    fn test_decode_png_rejects_bad_magic_here() {
        let err = decode_png(b"not a png").expect_err("坏 magic 必须报错");
        assert_eq!(err.code, Code::ExportUnsupported);
        assert!(err.to_string().contains("MT-4001"), "{err}");
        assert!(err.detail.contains("图像"), "{err}");
        assert_eq!(
            decode_png(&encode_png(1, 1, png::ColorType::Rgb, &[1, 2, 3]))
                .expect("合法 1×1 必须解码成功")
                .rgba,
            vec![1, 2, 3, 255],
            "RGB → RGBA 必须补 alpha=255"
        );
    }
}
