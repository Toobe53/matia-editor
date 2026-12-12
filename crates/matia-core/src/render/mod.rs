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

pub mod html;
/// 多页 PDF 写出（可见字形轮廓 + 不可见文本层）。
pub mod pdf;
/// PDF 文本层（不可见 Type3 + ToUnicode）。
pub mod pdf_text;
/// 导出器注册表（唯一扩展点）。
pub mod registry;
pub mod svg;
