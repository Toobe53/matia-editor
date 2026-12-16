// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! Matia 排版引擎（开源 Apache-2.0）。
//!
//! 只做计算，不做 IO、不依赖 UI。上层（presenter / 壳）负责喂数据。
#![deny(unsafe_code)] // 开发规范 §8：默认禁止 unsafe（FFI 层除外）
#![deny(missing_docs)]

pub mod assets;
pub mod budget;
pub mod compute;
pub mod container;
pub mod doc;
pub mod edit;
pub mod error;
pub mod facade;
pub mod font;
pub mod geom;
pub mod layout;
pub mod line;
pub mod migrate;
pub mod mtafile;
pub mod outline;
pub mod page;
pub mod raster;
pub mod render;
pub mod shape;
pub mod verify;

/// 引擎版本（与 `Cargo.toml` 一致，供 `.mta` 的 `engine_version` 使用）。
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");
