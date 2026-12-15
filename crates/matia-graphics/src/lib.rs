// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! Matia 矢量图形域（ADR-0026）——图形节点与路径类型。
//!
//! 提供图形节点、路径/路径段、从 [`matia_core::outline::PathCmd`] 到本 crate
//! [`PathSegment`] 的转换、SVG/PDF 导出原语、12 类参数化图形构造器，
//! 以及边界框 / 吸附 / 命中测试最小几何 API。
//! 坐标一律为 [`matia_core::geom::Length`]（1/1000pt 定点，y 轴向上）。
//!
//! **尚未实现**：渲染器接入（`PageItem::Vector`）、素材库约束校验、图形编辑器 UI。
#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod export;
pub mod geom;
mod math;
pub mod node;
pub mod path;
pub mod shapes;

pub use export::{format_length, Paint};
pub use geom::{Rect, SnapGrid, SnapGuides};
pub use node::{GraphicNode, NodeId};
pub use path::{Path, PathError, PathSegment, Point};
