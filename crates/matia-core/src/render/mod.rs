// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 导出层（PDF / SVG / HTML）。
//!
//! **一种格式"能装下什么"只说一次**：`registry::Exporter::capabilities()` 返回的
//! `Capabilities` 是唯一事实来源，导出前的检查也只在 `Registry::export` 里做一次。
//! 原本这里还有一份「导出计划」结构体（文本层/书签/字体数/出血/裁切框五个字段），
//! 它把同一批能力用**常量字段**又声明了一遍，既会和真实产物漂移、
//! 也没有任何生产路径调用它（TD-03）——已删除，
//! 对应的不变量测试改为断言真实导出行为（见 `registry.rs` 的 `test_render_*`）。
#![deny(missing_docs)]

use std::collections::HashMap;

use crate::geom::Length;
use crate::outline::PathCmd;
use skrifa::{FontRef, GlyphId};

/// 一次导出内共享的 `(gid, 字号)` 字形轮廓缓存。
///
/// **模式与 `pdf.rs` 的 `/CharProcs` 去重一致**（`render/pdf.rs` 的「每个 (gid, 字号) 只取
/// 一次轮廓」）：同一个字形在不同字号下轮廓不同（`outline::glyph_path` 按字号
/// `Size::new(..)` 缩放后量化到 1/1000pt），所以去重键必须是 **`(gid, 字号毫点)`**
/// 而不是 `gid`。样张实测 4848 个字形实例 / 593 对唯一键 = **8.18×**：不缓存就要把同一份
/// 轮廓算 8.18 遍（`docs/dev/engine-capability-spec.md` §4.3 措施 1、§4.4 V7）。
///
/// **不是全局可变状态**：缓存按「一次导出一个实例」以 `&mut` 传进渲染函数，
/// 同一进程并发导出两个文档互不影响，也不需要 `static mut`（`#![deny(unsafe_code)]`）。
#[derive(Default)]
pub struct GlyphPathCache {
    /// `(gid, 字号毫点)` → 轮廓指令（`Length` 定点，ADR-0002）
    paths: HashMap<(u16, i32), Vec<PathCmd>>,
    /// `(gid, 字号毫点)` → 已渲染的 SVG `d` 属性。
    ///
    /// 第二级备忘：`outline::to_svg_path` 每个坐标点都要 `format!` 一次并在 `pt()` 里
    /// **分配一个 `String`**（单个字形约 140 次小分配），4848 个实例 = 68 万次分配。
    /// 而 `d` 完全由 `(gid, 字号)` 决定（`to_svg_path` 是纯函数），所以按同一个键备忘即可。
    /// 实测（3 页 / 4848 实例 / 593 对唯一键）：只缓存一级 = SVG 87.1 ms、HTML 84.7 ms；
    /// 再加这一级 = 16.6 / 16.7 ms。**这一级才是大头**（见 `tests/export_cache.rs` 的 bench 输出）。
    d_svg: HashMap<(u16, i32), String>,
    /// 实际调用 `outline::glyph_path` 的次数。
    ///
    /// `svg`/`html` 里**唯一的**轮廓来源就是 [`GlyphPathCache::glyph`]，所以这个计数
    /// 就是 `glyph_path` 的真实调用次数（规格 §4.4 V7 的判据，由
    /// `tests/export_cache.rs` 断言，不靠"看起来快了"）。
    pub calls: usize,
    /// 实际调用 `outline::to_svg_path` 的次数。恒有 `d_calls == calls == len()`。
    pub d_calls: usize,
    /// [`GlyphPathCache::svg_d`] 被调用的总次数（= 走过缓存的字形实例数）。
    pub lookups: usize,
    /// 其中直接命中、没有再算轮廓的次数。恒有 `lookups == hits + d_calls`。
    pub hits: usize,
}

impl GlyphPathCache {
    /// 取 `(gid, 字号)` 的轮廓；未命中时调 `outline::glyph_path` 并**只存一份**。
    ///
    /// 返回借用而不返回 `Vec` 副本：调用方只读不写，`clone` 会把这笔节省又还回去。
    pub(crate) fn glyph(&mut self, font: &FontRef<'_>, gid: GlyphId, size: Length) -> &[PathCmd] {
        let key = (gid.to_u32() as u16, size.milli());
        // 拆字段借用：`paths.entry` 的可变借用与 `calls` 的自增不重叠，
        // 因此整条路径只有一次哈希查找、零次 `Vec` 拷贝。
        let Self { paths, calls, .. } = self;
        let slot = match paths.entry(key) {
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => {
                *calls += 1;
                v.insert(crate::outline::glyph_path(font, gid, size))
            }
        };
        slot.as_slice()
    }

    /// 取 `(gid, 字号)` 的 SVG `d` 属性（已渲染字符串），未命中时才走 `to_svg_path`。
    ///
    /// 空串 == 该字形没有轮廓（白空格等），调用方据此跳过整个 `<path>`。
    pub(crate) fn svg_d(&mut self, font: &FontRef<'_>, gid: GlyphId, size: Length) -> &str {
        let key = (gid.to_u32() as u16, size.milli());
        self.lookups += 1;
        if !self.d_svg.contains_key(&key) {
            // 先取轮廓（走一级缓存），再渲染；两步都只在未命中时发生一次。
            let cmds = self.glyph(font, gid, size);
            let d = crate::outline::to_svg_path(cmds);
            self.d_calls += 1;
            self.d_svg.insert(key, d);
        } else {
            self.hits += 1;
        }
        // 上一步刚插入过，`get` 必然命中；`unwrap_or("")` 只为不引入 panic 路径
        // （AGENTS.md 硬禁令：core 非测试代码不得 unwrap/expect）。
        self.d_svg.get(&key).map(String::as_str).unwrap_or("")
    }

    /// 已缓存的 `(gid, 字号)` 对数（= 唯一字形数）。
    ///
    /// 与 [`Self::calls`] 相等是本缓存的正确性不变量：每个键**只**在未命中时插入一次。
    pub fn len(&self) -> usize {
        self.paths.len()
    }

    /// 缓存是否为空（空文档 / 全是白空格字形时会成立）。
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }
}

/// CFF 字体子集器（ADR-0017）：保留 CID 编号、密排 GID、展开 subr。
pub mod cff;
pub mod html;
/// 多页 PDF 写出（可见字形轮廓 + 不可见文本层）。
pub mod pdf;
/// PDF 文本层（不可见 Type3 + ToUnicode）。
pub mod pdf_text;
/// 导出器注册表（唯一扩展点）。
pub mod registry;
pub mod svg;

/// 把一张 RGBA8 图重新编码成 `data:image/png;base64,…`（SVG/HTML 共用的资源内联）。
///
/// **为什么重新编码而不是内联原始 PNG**：`PageItem::Image` 只携带**解码后**的 RGBA
/// 像素（PDF 需要 RGB、SVG/HTML 需要 PNG，一条像素来源三种投影）；重新编码用已批准
/// 的纯 Rust `png` crate，零新依赖。编码是确定性的（同一像素 → 同一字节），
/// 所以三个导出格式对同一份 `LayoutResult` 仍然逐字节可复现。
///
/// 返回 `None` = `px_w/px_h` 与 `rgba.len()` 不自洽（`decode_png` 的输出不会出现；
/// 手搓的防御性输入），调用方跳过该图而不是写出一个坏引用。
pub(crate) fn png_data_uri(px_w: u32, px_h: u32, rgba: &[u8]) -> Option<String> {
    let expected = (px_w as usize).checked_mul(px_h as usize)?.checked_mul(4)?;
    if expected == 0 || rgba.len() != expected {
        return None;
    }
    let mut png: Vec<u8> = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png, px_w, px_h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    let mut out = String::with_capacity(22 + png.len().div_ceil(3) * 4);
    out.push_str("data:image/png;base64,");
    base64_encode(&png, &mut out);
    Some(out)
}

/// 标准 base64（RFC 4648，含 `=` 补齐）。
///
/// 手写而不是引 `base64` crate：一条内联用不到第三方实现，`deny.toml` 也不欢迎
/// 为 20 行编码新增依赖。正确性由 `tests/image_pipeline.rs` 的 data URI 解码断言钉住。
fn base64_encode(data: &[u8], out: &mut String) {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        let triple = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(ALPHABET[((triple >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((triple >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((triple >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(triple & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
}
