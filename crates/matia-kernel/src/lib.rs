// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `matia-kernel`：内核五域的组合门面（K0-a/K0-b 骨架已建）。
//!
//! 目标架构见 ADR-0026 与 `docs/dev/kernel-architecture.md`：壳层 / CLI / 插件只经本 crate
//! 访问内核（H6）。本 crate **只做转发、不含业务**，不改变任何排版、导出或序列化行为。
//!
//! 五域现状（写"已支持"前先读这里）：
//!
//! - [`layout`]：排版域，已转发 `matia_core::layout` 的现有公开面；
//! - [`doc`] / [`geom`] / [`line`] / [`render`] / [`mtafile`] / [`container`] /
//!   [`verify`] / [`budget`] / [`facade`]：K0-b 为 CLI 经门面访问内核而增补的纯转发模块，
//!   各自 `pub use` 对应 `matia_core` 模块的公开面，不含业务；
//! - [`graphics`]：矢量域，占位模块（`matia-kernel` 门面骨架已建（K0-a/K0-b），
//!   `matia-graphics` 仅节点/路径骨架（K1-a，未接渲染/PageItem/导出），
//!   本模块仍为占位）；
//! - [`image`]：图像域，占位模块（`matia-image` 尚未建立，K2）；
//! - [`anim`]：动画域，占位模块（`matia-anim` 尚未建立，K3）；
//! - [`plugin`]：插件宿主域，占位模块（宿主并入 `matia-plugin` 与五域能力 API 尚未建立，K4）。
//!
//! 口径纪律（AGENTS.md）：今天只有 layout 域可用（graphics 仅有节点/路径骨架 K1-a，
//! kernel 的 graphics 模块仍为占位）；不得据此声称"五域已支持"。
//! ADR-0026 §3.4 的 `Kernel` 实例接口（`open/save/apply/layout/scene/frame/export`）
//! 不在本轮骨架内，后续 K0 任务再落地。
//!
//! 依赖方向（`kernel-architecture.md` §8.1）：`matia-kernel → {core, graphics, image, anim,
//! plugin, presenter}`，禁止反向依赖。当前骨架只依赖 `matia-core`（graphics 模块仍占位，
//! 尚未接入 `matia-graphics` 依赖）。
#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod anim;
pub mod budget;
pub mod container;
pub mod doc;
pub mod facade;
pub mod geom;
pub mod graphics;
pub mod image;
pub mod layout;
pub mod line;
pub mod mtafile;
pub mod plugin;
pub mod render;
pub mod verify;
