// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! HarfBuzz 接入 spike（T-20）：**验证用**，不是生产路径。
//!
//! 本模块只回答两件事，回答完就交给 T-21/T-22 重写：
//!
//! 1. `harfrust`（HarfBuzz 的纯 Rust 移植）能不能编进本仓库、能不能真的排出阿拉伯文；
//! 2. 26.6 与 1/1000pt 两套单位在 HarfBuzz 边界上**怎么换算才不丢精度**。
//!
//! # 单位约定（实测结论，别再照抄"HB 内部是 26.6 定点"）
//!
//! `hb_font_set_scale(font, S, S)` 之后，HarfBuzz 输出的位置是
//! `round(设计单位 × S / upem)` —— 结果是一个**普通整数**，"26.6" 不是 HarfBuzz 的
//! 固有属性，而是**调用方把 S 设成 `字号(pt) × 64`** 之后才出现的一种特例。
//!
//! 所以本模块把 S 设成 `size.milli()`（1/1000pt）：
//!
//! ```text
//! 位置 = round(du × size_milli / upem)   →  已经是 1/1000pt，直接就是 Length
//! ```
//!
//! 边界上**零次除法、零次浮点、零次二次舍入**，与 `outline::advance`（cmap 路径）
//! 逐 milli 相等。反例是把 S 设成 `size×64` 再走 [`hb266_to_milli`]：
//! HarfBuzz 会先把 `du×S/upem` 舍入到 1/64pt，半格 = 7.8125 milli-pt，
//! 西文字形实测差 7.75 milli（`A` @10.5pt：7539 vs 7531）。
//! 中文之所以"看起来没问题"，是因为几乎所有 CJK 字形的 advance 恰好是整 em，
//! 而 `1em × 10.5pt = 672` 个 1/64pt 刚好整除 —— **纯中文用例抓不到这个坑**。
//!
//! 测量数据与复现命令见 `docs/dev/harfbuzz-spike-result.md`。
//!
//! [`hb266_to_milli`]: crate::shape::units::hb266_to_milli

use crate::geom::Length;
use harfrust::{shape, Buffer, Feature, ShapeOptions, ShaperFont};

/// 一次 shaping 产出的单个字形。
///
/// 字段与 HarfBuzz 的 `hb_glyph_info_t` + `hb_glyph_position_t` 一一对应，
/// 但单位已经换成 [`Length`]（1/1000pt）——`shape/` 内部不保留第二套定点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpikeGlyph {
    /// 字形号
    pub gid: u32,
    /// 簇起点（对 `&str` 输入是 **UTF-8 字节**索引，不是字符索引）
    pub cluster: u32,
    /// 水平步进
    pub x_advance: Length,
    /// 垂直步进（横排恒为 0）
    pub y_advance: Length,
    /// 水平偏移（mark 定位/复合字形用）
    pub x_offset: Length,
    /// 垂直偏移
    pub y_offset: Length,
}

/// 一次 shaping 的全部字形（按 HarfBuzz 输出顺序，RTL 文本是视觉逆序）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpikeRun {
    /// 字形序列
    pub glyphs: Vec<SpikeGlyph>,
}

/// spike 的失败原因。**不 panic**：字体坏了是数据问题，不是程序错误。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpikeError {
    /// 字体字节解析不了（坏文件/不支持的格式）
    FontUnreadable,
    /// 字号非正（`size.milli() <= 0`），HarfBuzz 在这种 scale 下没有意义
    BadSize,
    /// HarfBuzz 拒绝整形（缺 direction/script 或缺 shaper）
    ShapeFailed,
}

/// spike 用的字体句柄：**自己持有**字体字节，所以没有生命周期纠缠、也不拷贝字形数据。
pub struct SpikeFont {
    font: harfrust::Font,
}

impl SpikeFont {
    /// 从字体文件字节构造。`index` 是 TTC/OTC 容器内的字体序号（单字体传 0）。
    ///
    /// # Errors
    ///
    /// 字节不是可解析的 SFNT/Type1 时返回 [`SpikeError::FontUnreadable`]。
    pub fn new(bytes: Vec<u8>, index: u32) -> Result<Self, SpikeError> {
        harfrust::Font::new(bytes, index)
            .map(|font| Self { font })
            .ok_or(SpikeError::FontUnreadable)
    }

    /// 字体设计单位的 em 大小（思源是 1000，Droid Arabic Naskh 是 2048）。
    #[must_use]
    pub fn units_per_em(&self) -> u16 {
        self.font.units_per_em()
    }

    /// 整形 `text`，字号 `size`，外加 HarfBuzz feature 列表。
    ///
    /// `features` 用 HarfBuzz 语义：空切片 = 字体默认特性（中文默认带 `kern`/`liga`，
    /// 阿语由 shaper 自动开 `init/medi/fina/isol/rlig`）。
    ///
    /// # Errors
    ///
    /// - [`SpikeError::BadSize`]：`size.milli() <= 0`
    /// - [`SpikeError::ShapeFailed`]：HarfBuzz 报错（方向/脚本推不出来等）
    pub fn shape(
        &self,
        text: &str,
        size: Length,
        features: &[Feature],
    ) -> Result<SpikeRun, SpikeError> {
        if size.milli() <= 0 {
            return Err(SpikeError::BadSize);
        }
        // S = 1/1000pt：输出的整数直接就是 Length 的 milli，边界上不做任何换算。
        let shaper = ShaperFont::new(&self.font).with_scale(size.milli());
        let mut buffer = Buffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        let options = ShapeOptions::new().features(features);
        shape(&shaper, &mut buffer, options).map_err(|_| SpikeError::ShapeFailed)?;

        let infos = buffer.glyph_infos();
        let positions = buffer.glyph_positions();
        let mut glyphs = Vec::with_capacity(infos.len());
        for (info, pos) in infos.iter().zip(positions.iter()) {
            glyphs.push(SpikeGlyph {
                gid: info.glyph_id,
                cluster: info.cluster,
                x_advance: Length::from_milli(pos.x_advance),
                y_advance: Length::from_milli(pos.y_advance),
                x_offset: Length::from_milli(pos.x_offset),
                y_offset: Length::from_milli(pos.y_offset),
            });
        }
        Ok(SpikeRun { glyphs })
    }
}
