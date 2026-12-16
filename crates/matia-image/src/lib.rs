// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! PNG 编解码、RGBA8 图像变换与有界解码缓存。
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod cache;
mod codec;

pub use cache::ImageCache;
pub use codec::decode_png;

/// PNG 输入字节上限（8 MiB）。
pub const MAX_PNG_BYTES: usize = 8 * 1024 * 1024;
/// 解码与变换的单边像素上限。
pub const MAX_IMAGE_EDGE: u32 = 4096;

/// 图像输入或操作失败。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageError(String);

impl ImageError {
    /// 稳定的图像错误码。
    pub const fn code(&self) -> &'static str {
        "MT-4001"
    }
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} 图像：{}", self.code(), self.0)
    }
}

impl std::error::Error for ImageError {}

/// 已校验的紧密排列 RGBA8 视图，按行存储、左上原点、alpha 未预乘。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbaView<'a> {
    width: u32,
    height: u32,
    pixels: &'a [u8],
}

impl<'a> RgbaView<'a> {
    /// 借用像素。渲染帧可以大于 [`MAX_IMAGE_EDGE`]，需要正尺寸和精确的像素字节数。
    pub fn new(width: u32, height: u32, pixels: &'a [u8]) -> Result<Self, ImageError> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4));
        if pixels.is_empty() || expected != Some(pixels.len()) {
            return Err(ImageError(format!(
                "RGBA8 字节数 {} 与尺寸 {width}×{height} 不符",
                pixels.len()
            )));
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// 生成 PNG，保留原始 RGBA8（包括完全透明像素的 RGB）。
    pub fn encode_png(self) -> Result<Vec<u8>, ImageError> {
        codec::encode_png(self)
    }

    /// 拆出交错 RGB 和可选的独立 8-bit alpha 平面。完全不透明时省略 alpha。
    pub fn split_rgb_alpha(self) -> (Vec<u8>, Option<Vec<u8>>) {
        let mut rgb = Vec::with_capacity(self.pixels.len() / 4 * 3);
        let mut alpha = self
            .pixels
            .chunks_exact(4)
            .any(|px| px[3] != 255)
            .then(|| Vec::with_capacity(self.pixels.len() / 4));
        for px in self.pixels.chunks_exact(4) {
            rgb.extend_from_slice(&px[..3]);
            if let Some(mask) = &mut alpha {
                mask.push(px[3]);
            }
        }
        (rgb, alpha)
    }
}

/// 拥有像素的 RGBA8 图像，单边 1..=[`MAX_IMAGE_EDGE`]。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// 顺时针旋转角度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    /// 四分之一圈。
    Cw90,
    /// 半圈。
    Cw180,
    /// 四分之三圈。
    Cw270,
}

/// 图像镜像方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flip {
    /// 左右翻转。
    Horizontal,
    /// 上下翻转。
    Vertical,
}

impl RgbaImage {
    /// 校验尺寸及字节数后接管 RGBA8 像素。
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, ImageError> {
        check_size(width, height)?;
        RgbaView::new(width, height, &pixels)?;
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// 像素宽。
    pub fn width(&self) -> u32 {
        self.width
    }

    /// 像素高。
    pub fn height(&self) -> u32 {
        self.height
    }

    /// 借用紧密排列的 RGBA8 像素。
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// 借用已校验的像素视图。
    pub fn view(&self) -> RgbaView<'_> {
        RgbaView {
            width: self.width,
            height: self.height,
            pixels: &self.pixels,
        }
    }

    /// 以目标像素中心映射做最近邻缩放，保留每个采样点的完整 RGBA。
    pub fn resize(&self, width: u32, height: u32) -> Result<Self, ImageError> {
        check_size(width, height)?;
        let source_x: Vec<_> = (0..width)
            .map(|x| (2 * x + 1) * self.width / (2 * width))
            .collect();
        Ok(self.remap(width, height, |x, y| {
            (
                source_x[x as usize],
                (2 * y + 1) * self.height / (2 * height),
            )
        }))
    }

    /// 从 `(x, y)` 起裁出 `width × height` 像素。越界或空矩形返回错误。
    pub fn crop(&self, x: u32, y: u32, width: u32, height: u32) -> Result<Self, ImageError> {
        if width == 0
            || height == 0
            || x > self.width
            || width > self.width - x
            || y > self.height
            || height > self.height - y
        {
            return Err(ImageError(format!(
                "裁剪矩形 ({x}, {y}, {width}, {height}) 超出图像或为空"
            )));
        }
        let stride = (self.width * 4) as usize;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for row in self
            .pixels
            .chunks_exact(stride)
            .skip(y as usize)
            .take(height as usize)
        {
            pixels.extend_from_slice(&row[(x * 4) as usize..((x + width) * 4) as usize]);
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// 顺时针旋转。90° 和 270° 交换图像宽高。
    pub fn rotate(&self, rotation: Rotation) -> Self {
        let (w, h) = (self.width, self.height);
        match rotation {
            Rotation::Cw90 => self.remap(h, w, |x, y| (y, h - 1 - x)),
            Rotation::Cw180 => self.remap(w, h, |x, y| (w - 1 - x, h - 1 - y)),
            Rotation::Cw270 => self.remap(h, w, |x, y| (w - 1 - y, x)),
        }
    }

    /// 水平或垂直镜像。
    pub fn flip(&self, direction: Flip) -> Self {
        let (w, h) = (self.width, self.height);
        match direction {
            Flip::Horizontal => self.remap(w, h, |x, y| (w - 1 - x, y)),
            Flip::Vertical => self.remap(w, h, |x, y| (x, h - 1 - y)),
        }
    }

    fn remap(&self, width: u32, height: u32, source: impl Fn(u32, u32) -> (u32, u32)) -> Self {
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let (sx, sy) = source(x, y);
                let i = ((sy * self.width + sx) * 4) as usize;
                pixels.extend_from_slice(&self.pixels[i..i + 4]);
            }
        }
        Self {
            width,
            height,
            pixels,
        }
    }
}

fn check_size(width: u32, height: u32) -> Result<(), ImageError> {
    if !(1..=MAX_IMAGE_EDGE).contains(&width) || !(1..=MAX_IMAGE_EDGE).contains(&height) {
        return Err(ImageError(format!(
            "尺寸 {width}×{height} 非法，单边须为 1..={MAX_IMAGE_EDGE} px"
        )));
    }
    Ok(())
}
