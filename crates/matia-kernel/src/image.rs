// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! image 域（图像）——占位模块，尚未实现。
//!
//! 目标职责见 `docs/dev/kernel-architecture.md` §2.3 与 D-23.3：PNG/JPEG/WebP 解码、
//! 缩放、ICC→sRGB、裁剪、蒙版、alpha/SMask、DPI、资源缓存，以及调整/滤镜/批处理。
//!
//! **当前状态**：`matia-image` crate 尚未建立（K2），本模块没有任何公开项。
//! 今天只有 `matia-core` 内的 PNG 解码与 `PageItem::Image`；不得据此声称"图像域已支持"。
//! 落地后本模块只转发 `matia_image` 的公开面，本 crate 仍不含业务。
