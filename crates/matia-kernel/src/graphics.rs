// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! graphics 域（矢量）——转发 `matia-graphics` 当前公开 API。
//!
//! 目标职责见 `docs/dev/kernel-architecture.md` §2.2：路径（SVG path 子集）、参数化图形、
//! 标注/箭头/尺寸线、吸附与对齐、路径导出，以及素材库/属性/约束校验（D-23.4）。
//!
//! 实际转发节点/路径/基本几何与 Paint、SVG/PDF 导出原语；仍不含素材约束校验或编辑 UI。

pub use matia_graphics::*;
