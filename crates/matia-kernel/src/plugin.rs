// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! plugin 域（插件宿主）——转发 `matia-plugin` 当前公开 API。
//!
//! 目标职责见 `docs/dev/kernel-architecture.md` §2.5 与 ADR-0027：worker 进程 / wasm 沙箱 /
//! 声明式三档运行时、RPC 帧、权限与预算、事务、命令/面板/工作区描述符注册、
//! 生命周期与五域能力 API（全平台能力对等 65 方法，D-23.6）。
//!
//! 实际公开清单/权限/安装存储和桌面 Tier A 钩子接口；该层未提供完整五域能力对等的
//! 插件宿主，也不表示所有运行时已可用。

pub use matia_plugin::*;
