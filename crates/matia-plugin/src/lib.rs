// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! Matia 插件引擎：清单、权限、安装仓库及桌面 CPython 文档钩子。
//!
//! [`TierARuntime`] 为明确受信任的桌面插件提供最小文档 RPC（ADR-0028），
//! 不是 OS 沙箱。安装包与执行代码是分开的；[`PluginStore`] 不会自动启动插件。
//! [`runtime`] 保留生命周期端口和测试替身；本 crate 不实现 Tier B 解释器。
//! `matia-plugin → matia-presenter`，presenter 不反向依赖本 crate。
#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod error;
pub mod lifecycle;
pub mod loader;
pub mod manifest;
pub mod permission;
pub mod runtime;
pub mod store;
pub mod tier_a;

pub use error::{PluginError, PluginErrorCode};
pub use lifecycle::WorkerState;
pub use loader::{PluginBundle, UiContributions, MAX_MANIFEST_BYTES, MAX_UI_FILE_BYTES};
pub use manifest::{
    ApiVersion, CommandDecl, HookName, HookTarget, LimitSpec, Platform, PluginId, PluginManifest,
    RuntimeKind, RuntimeTier, SemVer, UiSection, UndoScope, WasmSection, HOST_API_VERSION,
    MAX_UI_PATH_CHARS, PLUGIN_SPEC_VERSION,
};
pub use matia_presenter::ui_desc::UiContribution;
pub use permission::{HostGrants, Permission, PermissionSet};
pub use runtime::{
    boot_plugin, call_plugin_hook, shutdown_worker, BootedWorker, HookBudget, HookOutcome,
    MockUnit, RuntimePort, TierARegexMock, TierBWasmMock,
};
pub use store::{InstalledPlugin, PluginStore};
pub use tier_a::{TierAPlugin, TierARuntime};
