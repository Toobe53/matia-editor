// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! plugin 域（插件宿主）——占位模块，尚未接入。
//!
//! 目标职责见 `docs/dev/kernel-architecture.md` §2.5 与 ADR-0027：worker 进程 / wasm 沙箱 /
//! 声明式三档运行时、RPC 帧、权限与预算、事务、命令/面板/工作区描述符注册、
//! 生命周期与五域能力 API（全平台能力对等 65 方法，D-23.6）。
//!
//! **当前状态**：`matia-plugin` 只有 manifest / 权限 / 生命周期 + Mock 运行时端口骨架，
//! 真实运行时与宿主 RPC 尚未实现（K4），本模块没有任何公开项；不得据此声称
//! "插件系统已可用"或"插件可调用引擎全部能力"。落地后本模块只转发插件宿主的公开面，
//! 本 crate 仍不含业务。
