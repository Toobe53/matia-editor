// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `matia-plugin`：插件引擎骨架（T-063）。
//!
//! 本轮只落地**与真实运行时无关**的四件事：
//!
//! 1. [`manifest`]：`plugin.toml` 的解析与校验（`docs/dev/plugin-spec.md` §9.2）；
//! 2. [`permission`]：7 个权限 + 默认拒绝 + 主机授权集合（ADR-0019）；
//! 3. [`lifecycle`]：worker 生命周期状态机（`plugin-spec.md` §9.3）；
//! 4. [`runtime`]：Tier A/B 可替换的 [`runtime::RuntimePort`] + 两个 Mock 后端
//!    （真实 pyo3 / wasmi 后端是后续任务，见 T-063 的"未解决风险"）。
//! 5. [`loader`]：插件包加载（`plugin.toml` + `[ui]` 描述符 → [`loader::PluginBundle`]），
//!    把 manifest 与 presenter 的 UI 严格校验器接起来（`plugin-ui-extension.md` §1.4/§2）。
//! 6. [`store`]：插件安装仓库（[`PluginStore`]）——校验 → 安全拷贝 → 原子安装 → 索引 →
//!    升级/移除（`plugin-spec.md` §7/§9.1/§9.2；**v1 只有文件与索引，不起 worker**）。
//!
//! **口径纪律**（AGENTS.md）：这里只有端口与 Mock，**没有真实 Python/wasm 运行时**，
//! 不许据此说"插件系统已可用"。
//!
//! 依赖方向（ADR-0006 / ADR-0019）：`matia-plugin → {core, presenter}`；
//! `presenter` **不得**依赖本 crate。本 crate 自身**零第三方依赖**（不碰
//! pyo3/wasmi/serde/网络）；R-09 起命令/UI **描述符形状**住在
//! [`matia_presenter::plugin_desc`]（§8.3「一份描述符，两个渲染器」），
//! 本 crate 只做清单解析、权限与生命周期。
#![deny(unsafe_code)]
#![deny(missing_docs)]

pub mod error;
pub mod lifecycle;
pub mod loader;
pub mod manifest;
pub mod permission;
pub mod runtime;
pub mod store;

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
