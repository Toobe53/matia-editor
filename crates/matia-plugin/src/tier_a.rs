// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 独立 CPython 进程的桌面文档钩子。宿主负责授权、deadline 和事务提交。
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use matia_presenter::plugin_api::{
    GrantSet, HostDocument, PluginApiCode, PluginApiError, PluginPermission, Tier,
};
use matia_presenter::undo::Patch;
use serde_json::json;

use crate::{
    HookBudget, HookName, HostGrants, Permission, Platform, PluginBundle, PluginError,
    PluginErrorCode as Code, PluginManifest, RuntimeKind,
};

mod rpc;
mod transport;

/// 已授权的单文件插件。清单、权限和源码从同一次加载保持不变。
pub struct TierAPlugin {
    manifest: PluginManifest,
    source: String,
    grants: GrantSet,
}

/// 桌面 CPython 文档钩子的运行配置。每次调用都有独立进程。
pub struct TierARuntime {
    python: PathBuf,
    budget: Duration,
}

impl Default for TierARuntime {
    fn default() -> Self {
        Self::new(
            if cfg!(windows) { "python" } else { "python3" },
            Duration::from_millis(HookBudget::TIER_A.deadline_ms.into()),
        )
    }
}

impl TierARuntime {
    /// 指定宿主信任的 CPython 可执行文件（生产应为绝对路径）与单次调用预算。
    pub fn new(python: impl Into<PathBuf>, budget: Duration) -> Self {
        Self {
            python: python.into(),
            budget,
        }
    }

    /// 加载受信任、加载期间不可被他人改写的桌面插件目录。此入口不提供 OS 沙箱，
    /// 不可用于自动运行任意第三方包。加载不执行 Python。
    pub fn load_trusted(
        &self,
        root: &Path,
        grants: &HostGrants,
    ) -> Result<TierAPlugin, PluginError> {
        let manifest = PluginBundle::load(root)?.manifest;
        Self::load_with_source(manifest, grants, |entry| {
            crate::loader::read_python_source(root, entry)
        })
    }

    /// Load the manifest and Python source embedded by a trusted application's build.
    /// The caller vouches for both strings and must never pass user-installed code.
    pub fn load_embedded(
        &self,
        manifest: &str,
        source: &'static str,
        grants: &HostGrants,
    ) -> Result<TierAPlugin, PluginError> {
        Self::load_with_source(PluginManifest::parse(manifest)?, grants, |_| {
            Ok(source.to_owned())
        })
    }

    fn load_with_source(
        manifest: PluginManifest,
        grants: &HostGrants,
        read_source: impl FnOnce(&str) -> Result<String, PluginError>,
    ) -> Result<TierAPlugin, PluginError> {
        crate::runtime::validate_grants(&manifest, grants)?;
        let platform = match std::env::consts::OS {
            "macos" => Platform::MacOs,
            "linux" if !cfg!(target_env = "ohos") => Platform::Linux,
            "windows" => Platform::Windows,
            _ => {
                return Err(PluginError::new(
                    Code::Incompatible,
                    "Tier A requires desktop CPython",
                ))
            }
        };
        if manifest.runtime != RuntimeKind::Python
            || (!manifest.platforms.is_empty() && !manifest.platforms.contains(&platform))
            || !manifest.requirements.is_empty()
        {
            return Err(PluginError::new(
                Code::Incompatible,
                "single-file desktop Python plug-in required",
            ));
        }
        let path = Path::new(&manifest.entry);
        let module = path.file_stem().and_then(|s| s.to_str());
        if path.extension().and_then(|s| s.to_str()) != Some("py")
            || manifest
                .hooks
                .values()
                .any(|target| Some(target.module.as_str()) != module)
        {
            return Err(PluginError::new(
                Code::ManifestInvalid,
                "hook must name the Python entry module",
            ));
        }
        let source = read_source(&manifest.entry)?;
        let permissions: Vec<_> = [
            (Permission::DocRead, PluginPermission::DocRead),
            (Permission::DocWrite, PluginPermission::DocWrite),
        ]
        .into_iter()
        .filter(|(p, _)| grants.granted().contains(*p))
        .map(|(_, p)| p)
        .collect();
        Ok(TierAPlugin {
            manifest,
            source,
            grants: GrantSet::from_permissions(&permissions),
        })
    }

    /// 仅执行已声明的文档钩子。返回宿主计算的补丁；只读或等价写入返回 `None`。
    pub fn call(
        &self,
        plugin: &TierAPlugin,
        doc: &mut HostDocument,
        hook: HookName,
    ) -> Result<Option<Patch>, PluginError> {
        let target = plugin
            .manifest
            .hooks
            .get(&hook)
            .ok_or_else(|| PluginError::new(Code::PermissionDenied, "undeclared hook"))?;
        if !matches!(
            hook,
            HookName::OnOpen
                | HookName::OnSave
                | HookName::BeforeExport
                | HookName::AfterExport
                | HookName::OnCommand
        ) {
            return Err(PluginError::new(
                Code::Incompatible,
                "not a worker document hook",
            ));
        }
        let deadline = Instant::now()
            + self.budget.min(Duration::from_millis(
                plugin.manifest.limits.timeout_ms.into(),
            ));
        let mut api = doc.api(plugin.manifest.id.as_str(), plugin.grants.clone(), Tier::A);
        if hook == HookName::AfterExport {
            api.enter_readonly_hook(hook.as_str());
        }
        let request = json!({"jsonrpc":"2.0", "id":0, "method":"hook.call", "params":{
            "source":plugin.source, "module":target.module, "function":target.function
        }});
        // Dropping api on any error discards its uncommitted work. Only this call site can commit.
        transport::run(&self.python, deadline, request, |msg| {
            rpc::dispatch(&mut api, msg)
        })?;
        if Instant::now() >= deadline {
            return Err(timeout());
        }
        api.commit().map_err(api_error)
    }
}

fn api_error(error: PluginApiError) -> PluginError {
    let code = match error.code {
        PluginApiCode::PermissionDenied => Code::PermissionDenied,
        PluginApiCode::InvalidReference => Code::InvalidReference,
        PluginApiCode::ReadOnlyHook => Code::ReadOnlyHook,
        PluginApiCode::PatchTooLarge => Code::PatchTooLarge,
        _ => Code::TransactionRejected,
    };
    // Neither attacker-controlled IDs nor document contents belong in logs.
    PluginError::new(code, error.code_str())
}

fn failed() -> PluginError {
    PluginError::new(
        Code::WorkerFailed,
        "invalid CPython worker response or abnormal exit",
    )
}
fn timeout() -> PluginError {
    PluginError::new(Code::Timeout, "CPython hook deadline exceeded")
}
