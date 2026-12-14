// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 门面层转发：`matia_core::facade` 的公开面（`LayoutEngine` 等）。
//!
//! 只转发、不含业务；经由本模块与直接调用 `matia_core::facade` 行为一致（H6）。
pub use matia_core::facade::*;
