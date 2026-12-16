// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! anim 域（动画）——转发 `matia-anim` 当前公开 API。
//!
//! 目标职责见 `docs/dev/kernel-architecture.md` §2.4 与 D-23.5：多页多轨时间轴、关键帧、
//! 缓动、运动路径、蒙版、符号嵌套、触发器、`sample(t)` 采样器、`.mdeck` 打包与
//! `anim.json` 元数据导出（规范见 `docs/dev/mta-animation-spec.md`）。
//!
//! 实际公开单页 beta-1 时间轴 JSON 校验、整数毫秒采样、播放交互及 `.mdeck` 能力；
//! 不表示多轨/规范目标功能均已实现。

pub use matia_anim::*;
