// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 合规检查规则库转发：`matia_core::verify` 的公开面。
//!
//! 只转发、不含业务；经由本模块与直接调用 `matia_core::verify` 行为一致（H6）。
pub use matia_core::verify::*;
