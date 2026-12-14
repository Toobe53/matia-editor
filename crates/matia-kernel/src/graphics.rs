// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! graphics 域（矢量）——占位模块，尚未接入 `matia_graphics`。
//!
//! 目标职责见 `docs/dev/kernel-architecture.md` §2.2：路径（SVG path 子集）、参数化图形、
//! 标注/箭头/尺寸线、吸附与对齐、路径导出，以及素材库/属性/约束校验（D-23.4）。
//!
//! **当前状态**：`matia-kernel` 门面骨架已建（K0-a/K0-b）；`matia-graphics` 仅节点/路径骨架
//! （K1-a，未接渲染/PageItem/导出），本模块仍为占位、没有任何公开项，尚未转发
//! `matia_graphics` 的公开面。今天 core 里只有 `PageItem::Rule`（水平线）、
//! `PageItem::RuleSegment`、`PageItem::Image` 与 `outline.rs::PathCmd` 的路径算子雏形；
//! 不得据此声称"图形域已支持"。
//! 落地后本模块只转发 `matia_graphics` 的公开面，本 crate 仍不含业务。
