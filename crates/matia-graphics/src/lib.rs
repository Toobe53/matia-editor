// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! Matia 矢量图形域（ADR-0026）——图形节点与路径类型。
//!
//! 当前只提供最小数据模型：图形节点、路径/路径段，以及从
//! [`matia_core::outline::PathCmd`] 到本 crate [`PathSegment`] 的转换。
//! 坐标一律为 [`matia_core::geom::Length`]（1/1000pt 定点，y 轴向上）。
//!
//! **尚未实现**：参数化图形库、渲染/导出、命中测试、约束校验等。
#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod node;
pub mod path;

pub use node::{GraphicNode, NodeId};
pub use path::{Path, PathError, PathSegment, Point};
