// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 使用页面光栅器生成可独立保存的 PNG。

use crate::error::{Code, MatiaError, Result};
use crate::layout::{LayoutResult, PageItem};
use crate::raster::Renderer;
use matia_image::{ImageError, RgbaView};

/// 光栅化一页并编码成 PNG。沿用预览的灰度、白底和 alpha 合成规则。
/// 不符合 RGBA8 契约的页面图片返回 `MT-4001`。
#[allow(dead_code)] // 当前只有本模块测试调用；ABI 光栅出口接线前保留（H-15）
pub(crate) fn page_to_png(
    renderer: &Renderer<'_>,
    layout: &LayoutResult,
    page_index: usize,
    width: u32,
    height: u32,
) -> Result<Vec<u8>> {
    if let Some(page) = layout.pages.get(page_index) {
        for item in &page.items {
            if let PageItem::Image(image) = item {
                RgbaView::new(image.px_w, image.px_h, &image.pixels).map_err(image_error)?;
            }
        }
    }
    let frame = renderer.rasterize(layout, page_index, width, height)?;
    let pixels = frame.to_rgba8();
    RgbaView::new(frame.width, frame.height, &pixels)
        .and_then(RgbaView::encode_png)
        .map_err(image_error)
}

#[allow(dead_code)] // 与 page_to_png 成对；接线后移除
fn image_error(error: ImageError) -> MatiaError {
    MatiaError::new(Code::ExportUnsupported, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Length;
    use crate::layout::{Page, PageImage, PageSetup};
    use crate::page::Grid;
    use skrifa::FontRef;
    use std::sync::Arc;

    const PIXELS: &[u8] = &[0, 0, 0, 0, 0, 0, 0, 128, 0, 0, 0, 255];

    // 最小示例页：同一源图以不同的矩形尺寸和位置出现两次。
    fn image_page() -> LayoutResult {
        let pt = |n| Length::from_milli(n * 1000);
        let mut setup = PageSetup::a4_default();
        setup.width = pt(24);
        setup.height = pt(16);
        setup.margin = Length::ZERO;
        let png = RgbaView::new(3, 1, PIXELS).unwrap().encode_png().unwrap();
        let image = matia_image::decode_png(&png).unwrap();
        let image = PageImage {
            px_w: image.width(),
            px_h: image.height(),
            pixels: Arc::from(image.pixels().to_vec()),
            left: pt(2),
            top: pt(2),
            width: pt(12),
            height: pt(6),
        };
        let other = PageImage {
            left: pt(14),
            top: pt(8),
            width: pt(6),
            ..image.clone()
        };
        LayoutResult {
            setup,
            glyph_count: 0,
            pages: vec![Page {
                blocks: vec![],
                grid: Grid::new(pt(1), Length::ZERO),
                items: vec![PageItem::Image(image), PageItem::Image(other)],
            }],
        }
    }

    fn font_bytes() -> Option<Vec<u8>> {
        std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        ))
        .ok()
    }

    #[test]
    fn alpha_image_example_page_pdf_svg_and_png() {
        let Some(bytes) = font_bytes() else { return };
        let Ok(font) = FontRef::new(&bytes) else {
            return;
        };
        let renderer = Renderer::new(&bytes).unwrap();
        let page = image_page();

        let pdf = crate::render::pdf::layout_to_pdf(&page, &font);
        let pdf_text = String::from_utf8_lossy(&pdf);
        assert_eq!(
            pdf_text.matches("/Subtype /Image").count(),
            2,
            "1 RGB + 1 soft mask"
        );
        let mask = pdf_text
            .split_once("/SMask ")
            .unwrap()
            .1
            .split_whitespace()
            .next()
            .unwrap();
        assert!(pdf_text.contains(&format!("\n{mask} 0 obj\n<< /Length ")));
        assert!(pdf_text.contains("/Width 3 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8"));
        assert!(pdf_text.contains("q 12.000 0 0 6.000 2.000 8.000 cm /Im0 Do Q"));
        assert!(pdf_text.contains("q 6.000 0 0 6.000 14.000 2.000 cm /Im0 Do Q"));

        let uri = crate::render::png_data_uri(3, 1, PIXELS).unwrap();
        let svg = crate::render::svg::page_to_svg(&page, 0, &font);
        assert_eq!(svg.matches(&uri).count(), 2);
        assert_eq!(svg.matches("preserveAspectRatio=\"none\"").count(), 2);

        let png = page_to_png(&renderer, &page, 0, 24, 16).unwrap();
        let frame = matia_image::decode_png(&png).unwrap();
        assert_eq!((frame.width(), frame.height()), (24, 16));
        let pixel = |x: usize, y: usize| {
            let offset = 4 * (24 * y + x);
            &frame.pixels()[offset..offset + 4]
        };
        assert_eq!(pixel(3, 3), &[255, 255, 255, 255]);
        assert_eq!(pixel(7, 3), &[127, 127, 127, 255]);
        assert_eq!(pixel(13, 3), &[0, 0, 0, 255]);
        assert_eq!(pixel(17, 10), &[127, 127, 127, 255]);
        assert_eq!(pixel(19, 10), &[0, 0, 0, 255]);
        assert_eq!(pixel(20, 10), &[255, 255, 255, 255]);
    }

    #[test]
    fn png_rejects_invalid_page_pixels() {
        let Some(bytes) = font_bytes() else { return };
        let Ok(renderer) = Renderer::new(&bytes) else {
            return;
        };
        let mut page = image_page();
        let PageItem::Image(image) = &mut page.pages[0].items[0] else {
            panic!("PNG fixture")
        };
        image.px_w = 1;
        let error = page_to_png(&renderer, &page, 0, 24, 16).unwrap_err();
        assert_eq!(error.code.to_string(), "MT-4001");
    }
}
