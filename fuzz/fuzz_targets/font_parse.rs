// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! fuzz 目标 `font_parse`（R-49 ④ / 开发文档 §6.5）：
//! 把**任意字节**当字体文件喂给引擎，要求只返回 `Err`、**绝不 panic**。
//!
//! 为什么是"真目标"而不是形状上的占位：
//!   - 入口 `ShapeFont::new` 是生产整形主路径的字体构造器
//!     （`layout/build.rs` 排版时用同一构造器；内部走整形引擎的字体解析）；
//!   - 解析成功后立刻走 `shape_runs`（ADR-0018 T-22 的正式整形入口），
//!     覆盖 cmap/GSUB/GPOS 表读取 + run 切分 + 特性展开；
//!   - 再补一个非法字号（0）的负分支：生产契约是返回 `ShapeError::BadSize` 而不是 panic。
//!
//! 运行：`cargo +nightly fuzz run font_parse`（cargo-fuzz 见 `fuzz/Cargo.toml` 文件头）。
//! 本地没有 nightly 时用 `bash tools/fuzz-smoke.sh`（会打印 SKIP 并跑降级样本，不伪造结果）。
#![no_main]

use libfuzzer_sys::fuzz_target;
use matia_core::geom::Length;
use matia_core::shape::features::ShapeFeatures;
use matia_core::shape::ShapeFont;

/// 覆盖中/拉丁/标点/空白/阿拉伯文/组合符：整形器的不同 shaper 分支都走到。
const TEXT: &str = "中文 Ab1，。 \u{627}\u{644}\u{633} mo\u{0301}";

fuzz_target!(|data: &[u8]| {
    // TTC 容器内字体序号：单字体应命中 index=0，越界 index 应返回 Err（不 panic）。
    for index in [0u32, 1] {
        let Ok(font) = ShapeFont::new(data.to_vec(), index) else {
            continue;
        };
        // 生产入口：切 script run → 逐 run 整形。成功/失败都允许，只要求不 panic。
        let features = ShapeFeatures::kernel_default();
        let _ = matia_core::shape::shape_runs(&font, TEXT, Length::from_milli(10_000), &features);
        // 契约负分支：字号非正 → Err(BadSize)，不是 panic（见 ShapeError 文档）。
        let _ = matia_core::shape::shape_runs(&font, TEXT, Length::from_milli(0), &features);
        // 空文本：0 个 run，返回 Ok(空)，不 panic。
        let _ = matia_core::shape::shape_runs(&font, "", Length::from_milli(10_000), &features);
    }
});
