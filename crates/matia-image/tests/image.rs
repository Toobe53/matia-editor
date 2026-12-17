// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors

use matia_image::{
    decode_png, Flip, ImageCache, RgbaImage, RgbaView, Rotation, MAX_IMAGE_EDGE, MAX_PNG_BYTES,
};
use png::{BitDepth, ColorType};
use std::sync::Arc;
use std::time::Instant;

const GRID: [[u8; 4]; 6] = [
    [1, 20, 30, 0],
    [2, 20, 30, 64],
    [3, 20, 30, 128],
    [4, 20, 30, 192],
    [5, 20, 30, 255],
    [6, 20, 30, 255],
];

fn grid() -> RgbaImage {
    RgbaImage::new(3, 2, GRID.concat()).unwrap()
}

fn grid_contents(image: &RgbaImage) -> (u32, u32, &[u8]) {
    (image.width(), image.height(), image.pixels())
}

#[test]
fn png_rgba_roundtrip() {
    let image = grid();
    assert_eq!(
        decode_png(&image.view().encode_png().unwrap()).unwrap(),
        image
    );
}

fn png_fixture(color: ColorType, depth: BitDepth, data: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut enc = png::Encoder::new(&mut bytes, 1, 1);
    enc.set_color(color);
    enc.set_depth(depth);
    if color == ColorType::Indexed {
        enc.set_palette(vec![9, 10, 11, 12, 13, 14]);
        enc.set_trns(vec![255, 17]);
    }
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    bytes
}

#[test]
fn png_normalizes_color_depth_and_transparency() {
    for (kind, depth, raw, expected) in [
        (
            ColorType::Rgb,
            BitDepth::Eight,
            &[1, 2, 3][..],
            [1, 2, 3, 255],
        ),
        (ColorType::Grayscale, BitDepth::One, &[128][..], [255; 4]),
        (
            ColorType::GrayscaleAlpha,
            BitDepth::Eight,
            &[9, 6][..],
            [9, 9, 9, 6],
        ),
        (
            ColorType::Indexed,
            BitDepth::One,
            &[128][..],
            [12, 13, 14, 17],
        ),
        (
            ColorType::Grayscale,
            BitDepth::Sixteen,
            &[9, 50][..],
            [9, 9, 9, 255],
        ),
    ] {
        assert_eq!(
            decode_png(&png_fixture(kind, depth, raw)).unwrap().pixels(),
            expected
        );
    }
}

#[test]
fn resize_samples_nearest_to_pixel_center() {
    for (width, height, positions) in [
        (2, 1, &[3, 5][..]),
        (6, 2, &[0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5][..]),
    ] {
        let expected: Vec<_> = positions.iter().flat_map(|&i| GRID[i]).collect();
        assert_eq!(
            grid_contents(&grid().resize(width, height).unwrap()),
            (width, height, expected.as_slice())
        );
    }
}

#[test]
fn crop_includes_right_and_bottom_edges() {
    assert_eq!(
        grid_contents(&grid().crop(1, 0, 2, 2).unwrap()),
        (
            2,
            2,
            [GRID[1], GRID[2], GRID[4], GRID[5]].concat().as_slice()
        )
    );
    assert_eq!(
        grid_contents(&grid().crop(2, 1, 1, 1).unwrap()),
        (1, 1, GRID[5].as_slice())
    );
}

#[test]
fn rotates_non_square_image() {
    for (rotation, width, height, positions) in [
        (Rotation::Cw90, 2, 3, [3, 0, 4, 1, 5, 2]),
        (Rotation::Cw180, 3, 2, [5, 4, 3, 2, 1, 0]),
        (Rotation::Cw270, 2, 3, [2, 5, 1, 4, 0, 3]),
    ] {
        let expected = positions.map(|i| GRID[i]).concat();
        assert_eq!(
            grid_contents(&grid().rotate(rotation)),
            (width, height, expected.as_slice())
        );
    }
}

#[test]
fn flips_each_axis() {
    for (direction, positions) in [
        (Flip::Horizontal, [2, 1, 0, 5, 4, 3]),
        (Flip::Vertical, [3, 4, 5, 0, 1, 2]),
    ] {
        let expected = positions.map(|i| GRID[i]).concat();
        assert_eq!(
            grid_contents(&grid().flip(direction)),
            (3, 2, expected.as_slice())
        );
    }
}

#[test]
fn alpha_plane_retains_transparency_and_opaque_images_omit_it() {
    let (rgb, alpha) = grid().view().split_rgb_alpha();
    assert_eq!(
        rgb,
        GRID.iter()
            .flat_map(|p| p[..3].iter().copied())
            .collect::<Vec<_>>()
    );
    assert_eq!(alpha, Some(vec![0, 64, 128, 192, 255, 255]));
    let opaque = RgbaView::new(1, 1, &[7, 6, 5, 255]).unwrap();
    assert_eq!(opaque.split_rgb_alpha(), (vec![7, 6, 5], None));
}

#[test]
fn bad_png_reports_mt_4001() {
    let png = grid().view().encode_png().unwrap();
    let mut bad_crc = png.clone();
    *bad_crc.last_mut().unwrap() ^= 1;
    for bad in [&[][..], b"not a PNG", &png[..png.len() - 12], &bad_crc] {
        let error = decode_png(bad).unwrap_err();
        assert_eq!(error.code(), "MT-4001");
        assert!(error.to_string().starts_with("MT-4001 图像："));
    }
}

#[test]
fn dimensions_byte_length_and_crop_bounds_are_checked() {
    assert!(RgbaView::new(u32::MAX, u32::MAX, &[0]).is_err());
    assert!(RgbaImage::new(0, 1, vec![]).is_err());
    assert!(RgbaImage::new(2, 2, vec![0; 15]).is_err());
    assert!(grid().resize(1, MAX_IMAGE_EDGE + 1).is_err());
    assert!(grid().crop(u32::MAX, 0, 2, 1).is_err());
    assert!(grid().crop(1, 1, u32::MAX, 1).is_err());
    assert!(grid().crop(0, 1, 1, 2).is_err());
    assert!(grid().crop(0, 0, 0, 1).is_err());
    assert!(decode_png(&vec![0; MAX_PNG_BYTES + 1]).is_err());
    let pixels = vec![0; (MAX_IMAGE_EDGE as usize + 1) * 4];
    let png = RgbaView::new(MAX_IMAGE_EDGE + 1, 1, &pixels)
        .unwrap()
        .encode_png()
        .unwrap();
    assert!(decode_png(&png).unwrap_err().to_string().contains("4097×1"));
}

#[test]
fn lru_reuses_content_and_evicts_least_recent_hit() {
    let png = |n| {
        RgbaView::new(1, 1, &[n, 0, 0, 255])
            .unwrap()
            .encode_png()
            .unwrap()
    };
    let (a, b, c) = (png(1), png(2), png(3));
    let mut cache = ImageCache::new(2, usize::MAX);
    let a1 = cache.decode_png(&a).unwrap();
    let b1 = cache.decode_png(&b).unwrap();
    let a2 = cache.decode_png(&a.clone()).unwrap();
    assert!(Arc::ptr_eq(&a1, &a2));
    cache.decode_png(&c).unwrap();
    assert!(Arc::ptr_eq(&a1, &cache.decode_png(&a).unwrap()));
    assert!(!Arc::ptr_eq(&b1, &cache.decode_png(&b).unwrap()));
}

#[test]
fn lru_budget_includes_compressed_and_decoded_bytes() {
    let small = grid()
        .crop(0, 0, 1, 1)
        .unwrap()
        .view()
        .encode_png()
        .unwrap();
    let large = grid()
        .resize(100, 100)
        .unwrap()
        .view()
        .encode_png()
        .unwrap();
    let mut cache = ImageCache::new(2, small.len() + 4);
    let retained = cache.decode_png(&small).unwrap();
    let uncached = cache.decode_png(&large).unwrap();
    assert!(!Arc::ptr_eq(&uncached, &cache.decode_png(&large).unwrap()));
    assert!(cache.decode_png(b"bad PNG").is_err());
    assert!(Arc::ptr_eq(&retained, &cache.decode_png(&small).unwrap()));
    let mut disabled = ImageCache::new(0, usize::MAX);
    let uncached = disabled.decode_png(&small).unwrap();
    assert!(!Arc::ptr_eq(
        &uncached,
        &disabled.decode_png(&small).unwrap()
    ));
}

#[test]
#[ignore = "用 release 单独运行，避免编译配置和并行测试干扰计时"]
fn png_4k_decode_timing() {
    let (w, h) = (3840, 2160);
    let mut pixels = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        for x in 0..w {
            pixels.extend([(x / 8) as u8, (y / 8) as u8, (x / 8 + y / 8) as u8, 160]);
        }
    }
    let png = RgbaView::new(w, h, &pixels).unwrap().encode_png().unwrap();
    let mut elapsed = Vec::with_capacity(7);
    for _ in 0..7 {
        let start = Instant::now();
        let decoded = decode_png(&png).unwrap();
        elapsed.push(start.elapsed());
        assert_eq!(decoded.pixels(), pixels);
    }
    elapsed.sort_unstable();
    eprintln!(
        "3840×2160 RGBA8, {} PNG bytes, decode median {:?}, range {:?}–{:?}, target ≤50 ms",
        png.len(),
        elapsed[3],
        elapsed[0],
        elapsed[6]
    );
}
