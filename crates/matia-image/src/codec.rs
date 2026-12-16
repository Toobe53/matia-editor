// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors

use crate::{check_size, ImageError, RgbaImage, RgbaView, MAX_PNG_BYTES};
use png::{BitDepth, ColorType};

/// 解码 PNG 为 RGBA8。展开调色板和 tRNS，16-bit 样本取高 8 位。
pub fn decode_png(bytes: &[u8]) -> Result<RgbaImage, ImageError> {
    if bytes.is_empty() || bytes.len() > MAX_PNG_BYTES {
        return Err(ImageError(format!(
            "PNG 字节数 {} 不在 1..={MAX_PNG_BYTES} 内",
            bytes.len()
        )));
    }
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let header = decoder
        .read_header_info()
        .map_err(|e| ImageError(format!("PNG 头部解析失败：{e}")))?;
    let (width, height) = (header.width, header.height);
    check_size(width, height)?;
    let mut reader = decoder
        .read_info()
        .map_err(|e| ImageError(format!("PNG 头部解析失败：{e}")))?;
    let mut pixels = vec![0; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut pixels)
        .map_err(|e| ImageError(format!("PNG 数据解码失败：{e}")))?;
    reader
        .finish()
        .map_err(|e| ImageError(format!("PNG 结束块解析失败：{e}")))?;

    let channels = frame.color_type.samples();
    if frame.width != width
        || frame.height != height
        || frame.bit_depth != BitDepth::Eight
        || frame.line_size != width as usize * channels
        || frame.buffer_size() != pixels.len()
    {
        return Err(ImageError("PNG 解码后的像素尺寸或格式不符".into()));
    }
    if frame.color_type == ColorType::Rgba {
        return RgbaImage::new(width, height, pixels);
    }
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    match frame.color_type {
        ColorType::Rgb => {
            for px in pixels.chunks_exact(3) {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        ColorType::Grayscale => {
            for g in pixels {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        ColorType::GrayscaleAlpha => {
            for px in pixels.chunks_exact(2) {
                rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        other => return Err(ImageError(format!("不支持的 PNG 颜色类型：{other:?}"))),
    }
    RgbaImage::new(width, height, rgba)
}

pub(super) fn encode_png(view: RgbaView<'_>) -> Result<Vec<u8>, ImageError> {
    fn encode(view: RgbaView<'_>) -> Result<Vec<u8>, png::EncodingError> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, view.width, view.height);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(view.pixels)?;
        writer.finish()?;
        Ok(out)
    }
    encode(view).map_err(|e| ImageError(format!("PNG 编码失败：{e}")))
}
