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

use crate::container::MtaArchive;
use crate::error::{Code, MatiaError};

mod vector;
pub(crate) use vector::VectorResource;
pub use vector::{decode_vectors, VectorMap};

/// 容器里附属资源的条目前缀（`.mta` 的 `resources/**`）。
pub const RESOURCE_ENTRY_PREFIX: &str = "resources/";

/// 单边像素上限（4096 px）。
pub const MAX_IMAGE_EDGE: u32 = 4096;
/// 输入 PNG 字节上限（8 MiB，含容器开销）。
pub const MAX_PNG_BYTES: usize = 8 * 1024 * 1024;
/// 解码后 RGBA8 字节上限（64 MiB；= `MAX_IMAGE_EDGE² × 4`）。
pub const MAX_DECODED_BYTES: usize = 64 * 1024 * 1024;
/// 单份 `.mta` 里图像资源的**条数**上限（64 张）。
///
/// 超过的部分逐条记 [`ResourceIssue`] 并跳过：这是"这份容器不像一本带图的书"
/// 的档位，不是要拒绝整份文档——无图内容照常排版。
pub const MAX_RESOURCE_COUNT: usize = 64;
/// 单份 `.mta` 里全部图像资源的**原始 PNG 字节**总量上限（32 MiB）。
///
/// 口径是容器内**压缩前/解压后条目字节**（即 [`decode_png`] 的输入长度），
/// 不是解码后的 RGBA 体积——解码后内存另由 [`MAX_DECODED_BYTES`]（单图 64 MiB）
/// 与 `MAX_IMAGE_EDGE` 控制。逐条累计、超限的那一条跳过，不整体拒绝。
pub const MAX_RESOURCES_TOTAL_BYTES: usize = 32 * 1024 * 1024;

/// 一条**被跳过**的图像资源（`decode_resources` 的非致命失败）。
///
/// 字段是给调用方做"点名提示"用的：CLI 打到 stderr、桌面壳可在状态栏/对话框显示。
/// 跳过不等于静默：表里每个条目都有对应的一条 issue。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceIssue {
    /// 资源名（[`RESOURCE_ENTRY_PREFIX`] 之后的相对路径，如 `figs/flow.png`）
    pub name: String,
    /// 中文说明（含 `MT-xxxx` 编号 / 触发的上限值）
    pub message: String,
}

impl core::fmt::Display for ResourceIssue {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}：{}", self.name, self.message)
    }
}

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

/// 从一份 `.mta` 容器字节里解码全部图像资源（`resources/**` 条目 → [`ResourceMap`]）。
///
/// 键 = [`RESOURCE_ENTRY_PREFIX`] 之后的相对路径（与语义树 `Figure.text` 同一口径），
/// 值 = [`decode_png`] 的 RGBA8 结果。这是 CLI/桌面壳"读容器 → 建资源表 → 调
/// [`crate::layout::layout_with_resources`]"这条生产链路的唯一入口。
///
/// # 容器侧
///
/// 用 [`MtaArchive::open`] 取中央目录里的**全部条目名**（这是 core 里既有的可枚举
/// 接口），再用 [`crate::container::read_entry`] 逐条读字节——与 `layout_with_resources`
/// 文档里约定的容器通道同源。容器打不开（缺 `manifest.json`/`content.canonical` 等）
/// 时返回空表 + 空诊断：那是调用方的**容器错误**通道（`MtaArchive::open` 的 `MT-1001`/
/// `MT-1004`），不是"资源坏了"。
///
/// # 语义
///
/// - 没有 `resources/` 条目（或全部不是 `.png`）→ 空表、无 issue：无图文档**零行为变化**；
/// - 目录条目（名字以 `/` 结尾）跳过；非 `.png` 的附属资源（将来字体/样式）跳过，
///   **不算**图像、不记 issue；
/// - 单图原始字节 > [`MAX_PNG_BYTES`]（8 MiB）、总量 > [`MAX_RESOURCES_TOTAL_BYTES`]
///   （32 MiB）、条数 > [`MAX_RESOURCE_COUNT`]（64）、解码失败 → 该条记
///   [`ResourceIssue`] 并跳过，**不 panic、不阻断**其余资源与文档排版；
/// - 名字先排序再处理：上限触顶时"保留哪 64 张"不依赖 zip 中央目录的声明顺序
///   （同一份容器的结果确定）。
///
/// # 例
///
/// ```
/// let bytes = std::fs::read("../../bench/a10-minimal/book.mta").unwrap_or_default();
/// if !bytes.is_empty() {
///     let (resources, issues) = matia_core::doc::resources::decode_resources(&bytes);
///     assert!(resources.is_empty(), "A-10 样张没有 resources/ 条目");
///     assert!(issues.is_empty(), "没有资源就没有诊断");
/// }
/// ```
pub fn decode_resources(container_bytes: &[u8]) -> (ResourceMap, Vec<ResourceIssue>) {
    let mut resources = ResourceMap::new();
    let mut issues = Vec::new();
    // 容器打不开 = 调用方该走容器错误通道；这里退化为空表（不是资源问题）。
    let Ok(archive) = MtaArchive::open(container_bytes) else {
        return (resources, issues);
    };
    let mut names: Vec<String> = archive
        .entries()
        .into_iter()
        .filter_map(|name| name.strip_prefix(RESOURCE_ENTRY_PREFIX))
        .filter(|rel| !rel.is_empty() && !rel.ends_with('/'))
        .map(str::to_string)
        .collect();
    // 确定性：上限触顶时保留哪些条目与中央目录顺序无关。
    names.sort();

    let mut image_count = 0usize;
    let mut total_bytes = 0usize;
    for name in names {
        if !name.to_ascii_lowercase().ends_with(".png") {
            // 非 PNG 的 `resources/**` 不是图像（将来可能有字体/样式附属资源）：
            // 不是错误，不占图像配额，也不产诊断。
            continue;
        }
        if image_count >= MAX_RESOURCE_COUNT {
            issues.push(ResourceIssue {
                name,
                message: format!(
                    "MT-4001 图像：资源条数超过上限 {MAX_RESOURCE_COUNT}，已跳过（其余资源照常解码）"
                ),
            });
            continue;
        }
        image_count = image_count.saturating_add(1);
        let entry = format!("{RESOURCE_ENTRY_PREFIX}{name}");
        let Some(bytes) = crate::container::read_entry(container_bytes, &entry) else {
            issues.push(ResourceIssue {
                name,
                message: "MT-4001 图像：容器条目读取/解压失败".to_string(),
            });
            continue;
        };
        if bytes.len() > MAX_PNG_BYTES {
            issues.push(ResourceIssue {
                name,
                message: format!(
                    "MT-4001 图像：PNG 数据过大：{} 字节 > 单图上限 {} 字节",
                    bytes.len(),
                    MAX_PNG_BYTES
                ),
            });
            continue;
        }
        let Some(next_total) = total_bytes.checked_add(bytes.len()) else {
            issues.push(ResourceIssue {
                name,
                message: "MT-4001 图像：资源总量溢出".to_string(),
            });
            continue;
        };
        if next_total > MAX_RESOURCES_TOTAL_BYTES {
            issues.push(ResourceIssue {
                name,
                message: format!(
                    "MT-4001 图像：资源总量超过上限 {} 字节，已跳过",
                    MAX_RESOURCES_TOTAL_BYTES
                ),
            });
            continue;
        }
        // 总量按"读进来的条目字节"累计：坏图也占读入预算（先算预算再解码，
        // 与单图上限同一顺序），否则一批坏图可以绕过总量闸门把内存吃光。
        total_bytes = next_total;
        match decode_png(&bytes) {
            Ok(image) => {
                resources.insert(name, image);
            }
            Err(e) => issues.push(ResourceIssue {
                name,
                message: e.to_string(),
            }),
        }
    }
    (resources, issues)
}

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

    /// 8×8 不透明黑 PNG（74 字节，测试夹具；`png` crate 编码后的固定字节）。
    const DOT_PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 8, 0, 0, 0, 8, 8, 6,
        0, 0, 0, 196, 15, 190, 139, 0, 0, 0, 17, 73, 68, 65, 84, 120, 218, 99, 96, 96, 96, 248, 79,
        0, 143, 4, 5, 0, 130, 72, 63, 193, 149, 116, 84, 103, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66,
        96, 130,
    ];

    const MANIFEST: &[u8] = br#"{"title":"resource-test","format_version":3}"#;
    const CANONICAL: &[u8] = b"format_version\t3\ndoc-0001\tDocument\t-\t0\t\n";

    /// 最小 STORE zip 写入器（容器层不校验 CRC；测试只为造 `.mta`，不引新依赖）。
    fn store_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = out.len() as u32;
            let name_len = name.len() as u16;
            let size = data.len() as u32;
            // 本地文件头
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes()); // version needed
            out.extend_from_slice(&[0, 0]); // flags
            out.extend_from_slice(&[0, 0]); // method = STORE
            out.extend_from_slice(&[0, 0, 0, 0]); // time + date
            out.extend_from_slice(&[0, 0, 0, 0]); // crc（容器层不校验）
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&[0, 0]); // extra len
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            // 中央目录条目
            central.extend_from_slice(b"PK\x01\x02");
            central.extend_from_slice(&20u16.to_le_bytes()); // version made by
            central.extend_from_slice(&20u16.to_le_bytes()); // version needed
            central.extend_from_slice(&[0, 0]); // flags
            central.extend_from_slice(&[0, 0]); // method
            central.extend_from_slice(&[0, 0, 0, 0]); // time + date
            central.extend_from_slice(&[0, 0, 0, 0]); // crc
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&[0, 0]); // extra len
            central.extend_from_slice(&[0, 0]); // comment len
            central.extend_from_slice(&[0, 0]); // disk start
            central.extend_from_slice(&[0, 0]); // internal attrs
            central.extend_from_slice(&[0, 0, 0, 0]); // external attrs
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let central_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&[0, 0]); // this disk
        out.extend_from_slice(&[0, 0]); // central disk
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&central_offset.to_le_bytes());
        out.extend_from_slice(&[0, 0]); // comment len
        out
    }

    /// 一份带任意资源的 `.mta`（manifest + canonical 固定，附加条目由调用方给）。
    fn container(extra: &[(&str, &[u8])]) -> Vec<u8> {
        let mut entries: Vec<(&str, &[u8])> = vec![
            ("manifest.json", MANIFEST),
            ("content.canonical", CANONICAL),
        ];
        entries.extend_from_slice(extra);
        store_zip(&entries)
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

    /// 生产链路的正样本：`resources/**` 条目 → 键 = 前缀后相对路径、值 = 解码像素。
    #[test]
    fn test_decode_resources_reads_png_entries() {
        let bytes = container(&[
            ("resources/figs/dot.png", DOT_PNG),
            // 非 PNG 附属资源不是图像：不进行、不占配额、不产诊断
            ("resources/styles/theme.json", b"{}"),
            // 目录条目不是文件
            ("resources/figs/", b""),
        ]);
        let (resources, issues) = decode_resources(&bytes);
        assert!(issues.is_empty(), "合法资源不该有诊断：{issues:?}");
        assert_eq!(resources.len(), 1, "只有 dot.png 是图像资源");
        let image = resources.get("figs/dot.png").expect("键 = 前缀后相对路径");
        assert_eq!((image.width_px, image.height_px), (8, 8));
        assert_eq!(image.rgba.len(), 8 * 8 * 4);
        assert_eq!(
            &image.rgba[..4],
            &[0, 0, 0, 255],
            "夹具是 8×8 不透明黑：RGBA 首像素必须逐字节相等"
        );
    }

    /// 无 `resources/` 条目 → 空表、空诊断（无图文档零行为变化的前提）。
    #[test]
    fn test_decode_resources_without_resources_is_empty() {
        let (resources, issues) = decode_resources(&container(&[]));
        assert!(resources.is_empty());
        assert!(issues.is_empty());
        // 根本不是容器的字节也不能 panic：调用方的容器错误通道负责报错。
        let (resources, issues) = decode_resources(b"not a zip");
        assert!(resources.is_empty());
        assert!(issues.is_empty());
    }

    /// 坏图：跳过并保留诊断，其余资源/文档不受影响（不 panic、不阻断）。
    #[test]
    fn test_decode_resources_bad_png_is_issue_not_panic() {
        let bytes = container(&[
            ("resources/figs/bad.png", b"not a png"),
            ("resources/figs/dot.png", DOT_PNG),
        ]);
        let (resources, issues) = decode_resources(&bytes);
        assert_eq!(resources.len(), 1, "好图必须照常解码");
        assert!(resources.contains_key("figs/dot.png"));
        assert_eq!(issues.len(), 1, "坏图恰好一条诊断：{issues:?}");
        assert_eq!(issues[0].name, "figs/bad.png");
        assert!(
            issues[0].message.contains("MT-4001") && issues[0].message.contains("图像"),
            "诊断必须带稳定编号与「图像」字样：{}",
            issues[0].message
        );
    }

    /// 条数上限：第 65 张起逐条记诊断并跳过，前 64 张照常解码。
    #[test]
    fn test_decode_resources_count_limit() {
        let mut entries: Vec<(String, &[u8])> = Vec::new();
        for i in 0..(MAX_RESOURCE_COUNT + 2) {
            entries.push((format!("resources/figs/p{i:03}.png"), DOT_PNG));
        }
        let borrowed: Vec<(&str, &[u8])> = entries
            .iter()
            .map(|(name, data)| (name.as_str(), *data))
            .collect();
        let bytes = container(&borrowed);
        let (resources, issues) = decode_resources(&bytes);
        assert_eq!(
            resources.len(),
            MAX_RESOURCE_COUNT,
            "只保留前 {MAX_RESOURCE_COUNT} 张图"
        );
        assert_eq!(issues.len(), 2, "超出的 2 张必须各有一条诊断");
        for issue in &issues {
            assert!(
                issue.message.contains(&MAX_RESOURCE_COUNT.to_string()),
                "诊断必须点名条数上限：{}",
                issue.message
            );
        }
    }

    /// 总量上限：累计原始字节 > 32 MiB 的条目跳过并记诊断，不整体拒绝。
    #[test]
    fn test_decode_resources_total_bytes_limit() {
        // 5 × 7 MiB 伪 PNG（每张单图 < 8 MiB 上限；总量 35 MiB > 32 MiB）。
        let chunk = vec![0u8; 7 * 1024 * 1024];
        let entries: Vec<(String, &[u8])> = (0..5)
            .map(|i| (format!("resources/figs/big{i}.png"), chunk.as_slice()))
            .collect();
        let borrowed: Vec<(&str, &[u8])> = entries
            .iter()
            .map(|(name, data)| (name.as_str(), *data))
            .collect();
        let bytes = container(&borrowed);
        let (resources, issues) = decode_resources(&bytes);
        assert!(resources.is_empty(), "伪 PNG 都解码失败，不该产图");
        assert!(
            issues.iter().any(|issue| issue
                .message
                .contains(&MAX_RESOURCES_TOTAL_BYTES.to_string())),
            "必须有一条诊断点名总量上限 {}：{issues:?}",
            MAX_RESOURCES_TOTAL_BYTES
        );
    }
}
