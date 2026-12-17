// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `.mta` 读写转发，包括旧容器的属性读取和写回前检查。
//!
//! 只转发、不含业务；经由本模块与直接调用 `matia_core::mtafile` 行为一致（H6）。
pub use matia_core::migrate::{can_drop_content_json, read_tree_with_json_props};
pub use matia_core::mtafile::*;
