// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! image 域（图像）——转发 `matia-image` 当前公开 API。
//!
//! 目标职责见 `docs/dev/kernel-architecture.md` §2.3 与 D-23.3：PNG/JPEG/WebP 解码、
//! 缩放、ICC→sRGB、裁剪、蒙版、alpha/SMask、DPI、资源缓存，以及调整/滤镜/批处理。
//!
//! 实际提供 PNG 解码、RGBA8 图像变换与有界缓存；不声称 JPEG/WebP 等未实现能力。

pub use matia_image::*;
