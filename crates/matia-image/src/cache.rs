// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors

use crate::{decode_png, ImageError, RgbaImage};
use std::{collections::VecDeque, sync::Arc};

/// 小容量 PNG 解码 LRU。按压缩字节精确匹配，命中时共享解码结果。
/// 缓存只持有预算内的原始字节和像素，调用方可继续持有已淘汰的图像。
pub struct ImageCache {
    entries: VecDeque<(Box<[u8]>, Arc<RgbaImage>)>,
    max_entries: usize,
    max_bytes: usize,
    used_bytes: usize,
}

impl ImageCache {
    /// 设置条目上限和累计原始 PNG + RGBA8 字节上限。任一为零即禁用缓存。
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            max_entries,
            max_bytes,
            used_bytes: 0,
        }
    }

    /// 从缓存取图或解码后存入。坏图与单张超预算的图均不占用缓存。
    pub fn decode_png(&mut self, bytes: &[u8]) -> Result<Arc<RgbaImage>, ImageError> {
        if let Some(index) = self.entries.iter().position(|(key, _)| &**key == bytes) {
            if let Some(entry) = self.entries.remove(index) {
                let image = Arc::clone(&entry.1);
                self.entries.push_back(entry);
                return Ok(image);
            }
        }
        let image = Arc::new(decode_png(bytes)?);
        let size = bytes.len() + image.pixels().len();
        if self.max_entries != 0 && size <= self.max_bytes {
            while self.entries.len() >= self.max_entries || self.used_bytes > self.max_bytes - size
            {
                let Some((key, old)) = self.entries.pop_front() else {
                    break;
                };
                self.used_bytes -= key.len() + old.pixels().len();
            }
            self.used_bytes += size;
            self.entries.push_back((bytes.into(), Arc::clone(&image)));
        }
        Ok(image)
    }
}
