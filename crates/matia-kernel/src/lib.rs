// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `matia-kernel`：内核五域的组合门面（K0-a/K0-b 骨架已建）。
//!
//! 目标架构见 ADR-0026 与 `docs/dev/kernel-architecture.md`：壳层 / CLI / 插件只经本 crate
//! 访问内核（H6）。本 crate 负责转发与文档来源、快照的编排。
//!
//! 五域现状（写"已支持"前先读这里）：
//!
//! - [`layout`]：排版域，已转发 `matia_core::layout` 的现有公开面；
//! - [`doc`] / [`geom`] / [`line`] / [`render`] / [`mtafile`] / [`container`] /
//!   [`verify`] / [`budget`] / [`facade`]：K0-b 为 CLI 经门面访问内核而增补的纯转发模块，
//!   各自 `pub use` 对应 `matia_core` 模块的公开面，不含业务；
//! - [`document`]：组装保存、排版和导出使用的文档快照；
//! - [`graphics`]：转发 `matia-graphics` 的节点、路径、基本几何与导出原语；
//! - [`image`]：转发 PNG 解码、RGBA8 变换及有界缓存；
//! - [`anim`]：转发单页 beta-1 时间轴、采样、播放交互及 deck API；
//! - [`plugin`]：转发清单、权限、插件存储与现有 Tier A/Mock 接口（非全能力插件宿主）。
//!
//! 口径纪律（AGENTS.md）：各模块只代表其实际转发能力，不得据此声称"五域已完整支持"。
//! ADR-0026 §3.4 的 `Kernel` 实例接口（`open/save/apply/layout/scene/frame/export`）
//! 不在本轮骨架内，后续 K0 任务再落地。
//!
//! 依赖方向（`kernel-architecture.md` §8.1）：`matia-kernel → {core, graphics, image, anim,
//! plugin, presenter}`，禁止反向依赖。当前本 crate 直接依赖并转发 core、graphics、image、anim、plugin；
//! presenter 未作为五域 API 依赖接入。
#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod anim;
pub mod budget;
pub mod container;
pub mod doc;
pub mod document;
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
