// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 把 RGBA8 帧缓冲写成 PNG（冒烟测试的**可复核产物**）。
//!
//! 壳层自己写 PNG 而不是靠窗口系统截图，理由只有一个：**无头环境也要有图**。
//! 评审的人看的是这张 PNG，它必须与窗口里看到的是同一套 UI 代码画出来的
//! （`app.rs::MatiaApp::ui` 两个入口共用，见 `docs/dev/desktop-shell.md` §4）。

/// 一张 RGBA8 图（行主序，`width × height × 4`）。
pub(crate) struct Rgba {
    /// 宽（px）
    pub(crate) width: u32,
    /// 高（px）
    pub(crate) height: u32,
    /// 像素，长度 = `width × height × 4`
    pub(crate) data: Vec<u8>,
}

impl Rgba {
    /// 非白像素数（`channel < 250` 任一通道即算非白）。
    ///
    /// 冒烟测试用它回答「这张图上到底有没有东西」——全白 = 什么都没画。
    pub(crate) fn non_white_pixels(&self) -> usize {
        self.data
            .chunks_exact(4)
            .filter(|p| p[0] < 250 || p[1] < 250 || p[2] < 250)
            .count()
    }

    /// 非白像素比例（0.0..=1.0）。
    pub(crate) fn non_white_ratio(&self) -> f64 {
        let total = (self.width as usize).saturating_mul(self.height as usize);
        if total == 0 {
            return 0.0;
        }
        self.non_white_pixels() as f64 / total as f64
    }

    /// 写 PNG（8bit RGBA，无交错）。父目录不存在时创建。
    pub(crate) fn save_png(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir).map_err(|e| format!("建目录失败 {dir:?}：{e}"))?;
            }
        }
        let file = std::fs::File::create(path).map_err(|e| format!("创建 {path:?} 失败：{e}"))?;
        let w = std::io::BufWriter::new(file);
        let mut enc = png::Encoder::new(w, self.width, self.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc
            .write_header()
            .map_err(|e| format!("写 PNG 头失败：{e}"))?;
        writer
            .write_image_data(&self.data)
            .map_err(|e| format!("写 PNG 数据失败：{e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rgba_non_white_counts_and_ratio() {
        // 4×1：三个白像素 + 一个近黑像素
        let img = Rgba {
            width: 4,
            height: 1,
            data: vec![
                255, 255, 255, 255, 250, 250, 250, 255, 0, 0, 0, 255, 12, 200, 30, 255,
            ],
        };
        assert_eq!(img.non_white_pixels(), 2, "两个像素不到 250 阈值");
        assert!(
            (img.non_white_ratio() - 0.5).abs() < 1e-9,
            "比例应为 2/4，实得 {}",
            img.non_white_ratio()
        );
    }

    #[test]
    fn test_rgba_zero_size_ratio_is_zero_not_nan() {
        let img = Rgba {
            width: 0,
            height: 0,
            data: Vec::new(),
        };
        assert_eq!(img.non_white_pixels(), 0);
        assert_eq!(img.non_white_ratio(), 0.0, "0 像素时不得出现 NaN");
    }
}
