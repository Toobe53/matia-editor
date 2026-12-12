// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-063 验收测试：manifest / 权限 / 生命周期 / 双后端运行时端口。
//!
//! 断言一律**按内容相等**（错误码、字段值、后端标识），不用阈值/计数相等。
use matia_plugin::{
    boot_plugin, call_plugin_hook, shutdown_worker, HookBudget, HookName, HookOutcome, HookTarget,
    HostGrants, Permission, PermissionSet, Platform, PluginError, PluginErrorCode, PluginManifest,
    RuntimeKind, RuntimePort, RuntimeTier, TierARegexMock, TierBWasmMock, UndoScope, WasmSection,
    WorkerState,
};

/// 最小合法 Python 清单（带 hooks / commands / platforms / permissions）。
const PYTHON_MANIFEST: &str = r#"
# T-063 验收 fixture
[plugin]
id = "com.example.jiaofu"
name = "教辅排版助手"
version = "1.0.0"
plugin_spec_version = 1
api_version = "1.0"
runtime = "python"
entry = "main.py"
platforms = ["macos", "windows", "linux"]
permissions = ["doc.read", "doc.write", "ui.menu"]

[hooks]
on_load = "main:on_load"
before_export = "main:renumber"

[[commands]]
name = "renumber"
title = { "zh-Hans" = "重编号题目", "en" = "Renumber" }
group = "exercise"
shortcut = "CmdOrCtrl+Alt+R"
when = "doc.has_kind(\"Exercise\")"
"#;

const WASM_SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// 合法 Tier B 清单（wasm 追加校验：artifact + sha256）。
const WASM_MANIFEST: &str = r#"
[plugin]
id = "com.example.rules"
name = "鸿蒙规则插件"
version = "0.2.0"
plugin_spec_version = 1
api_version = "1.0"
runtime = "wasm"
entry = "main.py"
permissions = ["doc.read"]

[wasm]
artifact = "plugin.wasm"
sha256 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"

[hooks]
on_command = "main:on_command"
"#;

/// Tier B 缺 `[wasm]` 段——必须拒绝（§9.2 追加校验）。
const WASM_MANIFEST_WITHOUT_WASM: &str = r#"
[plugin]
id = "com.example.rules"
name = "鸿蒙规则插件"
version = "0.2.0"
plugin_spec_version = 1
api_version = "1.0"
runtime = "wasm"
entry = "main.py"
"#;

fn parse_ok(text: &str) -> PluginManifest {
    match PluginManifest::parse(text) {
        Ok(manifest) => manifest,
        Err(error) => unreachable!("fixture 应通过清单校验，实际：{error}"),
    }
}

fn expect_manifest_error(text: &str) -> PluginError {
    match PluginManifest::parse(text) {
        Ok(manifest) => unreachable!("清单应被拒绝，实际通过：runtime={:?}", manifest.runtime),
        Err(error) => error,
    }
}

// ---------------------------------------------------------------- 1. manifest

#[test]
fn test_plugin_manifest_rejects_unknown_runtime() {
    // `runtime` 枚举之外的取值（含 plugin-harmony-plan 里的同义词）必须拒。
    for synonym in ["native", "builtin", "py", "Python"] {
        let text =
            PYTHON_MANIFEST.replace("runtime = \"python\"", &format!("runtime = \"{synonym}\""));
        let error = expect_manifest_error(&text);
        assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
        assert_eq!(error.code.number(), 7001);
        assert!(
            error.detail.contains(synonym),
            "detail 必须点名非法 runtime：{}",
            error.detail
        );
    }
    // 四个合法值能解析，档位由 runtime 推导（不写进清单）。
    let manifest = parse_ok(PYTHON_MANIFEST);
    assert_eq!(manifest.runtime, RuntimeKind::Python);
    assert_eq!(manifest.runtime.as_str(), "python");
    assert_eq!(manifest.runtime.tier(), RuntimeTier::TierA);
    assert_eq!(
        RuntimeKind::from_name("declarative").map(|kind| kind.tier()),
        Ok(RuntimeTier::TierC)
    );
    assert_eq!(
        RuntimeKind::from_name("native").map_err(|error| error.code),
        Err(PluginErrorCode::ManifestInvalid)
    );
}

#[test]
fn test_plugin_manifest_parses_full_fields() {
    let manifest = parse_ok(PYTHON_MANIFEST);
    assert_eq!(manifest.id.as_str(), "com.example.jiaofu");
    assert_eq!(manifest.name, "教辅排版助手");
    assert_eq!(manifest.version.to_string(), "1.0.0");
    assert_eq!(
        (
            manifest.version.major(),
            manifest.version.minor(),
            manifest.version.patch()
        ),
        (1, 0, 0)
    );
    assert_eq!(manifest.plugin_spec_version, 1);
    assert_eq!(manifest.api_version.to_string(), "1.0");
    assert_eq!(manifest.entry, "main.py");
    assert_eq!(
        manifest.platforms,
        vec![Platform::MacOs, Platform::Windows, Platform::Linux]
    );
    assert_eq!(
        manifest.permissions,
        PermissionSet::from_permissions(&[
            Permission::DocRead,
            Permission::DocWrite,
            Permission::UiMenu,
        ])
    );
    assert_eq!(
        manifest.hooks[&HookName::OnLoad],
        HookTarget {
            module: "main".to_string(),
            function: "on_load".to_string(),
        }
    );
    assert_eq!(
        manifest.hooks.keys().copied().collect::<Vec<_>>(),
        vec![HookName::OnLoad, HookName::BeforeExport]
    );
    assert_eq!(manifest.commands[0].name, "renumber");
    assert_eq!(
        manifest.commands[0]
            .title
            .get("zh-Hans")
            .map(String::as_str),
        Some("重编号题目")
    );
    assert_eq!(
        manifest.commands[0].when.as_deref(),
        Some("doc.has_kind(\"Exercise\")")
    );
    assert_eq!(manifest.limits.timeout_ms, 5_000);
    assert_eq!(manifest.limits.memory_mb, 1_024);
    assert_eq!(manifest.limits.net_allow, Vec::<String>::new());
    assert_eq!(manifest.undo_scope, UndoScope::Global);
    assert_eq!(manifest.wasm, None);
}

#[test]
fn test_plugin_manifest_rejects_bad_plugin_id() {
    for bad_id in ["com", "Com.Example", "com..jiaofu", "com.1jiaofu", ""] {
        let text =
            PYTHON_MANIFEST.replace("id = \"com.example.jiaofu\"", &format!("id = \"{bad_id}\""));
        let error = expect_manifest_error(&text);
        assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
        assert!(
            error.detail.contains("plugin_id"),
            "detail 必须点名 plugin_id：{}",
            error.detail
        );
    }
}

#[test]
fn test_plugin_manifest_rejects_missing_field() {
    let without_api_version = PYTHON_MANIFEST
        .lines()
        .filter(|line| !line.trim_start().starts_with("api_version"))
        .collect::<Vec<_>>()
        .join("\n");
    let error = expect_manifest_error(&without_api_version);
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    assert!(
        error.detail.contains("api_version"),
        "detail 必须点名缺的字段：{}",
        error.detail
    );
}

#[test]
fn test_plugin_manifest_rejects_unknown_permission() {
    let text = PYTHON_MANIFEST.replace(
        "permissions = [\"doc.read\", \"doc.write\", \"ui.menu\"]",
        "permissions = [\"doc.read\", \"process.spawn\"]",
    );
    let error = expect_manifest_error(&text);
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    assert!(
        error.detail.contains("process.spawn"),
        "未知权限必须点名：{}",
        error.detail
    );
}

#[test]
fn test_plugin_manifest_commands_become_presenter_descriptors() {
    // R-09：描述符类型住在 presenter，清单解析把它连同 plugin_id 一起填好；
    // T-064：完整命令 ID 由 presenter 的同一套规则拼出（不在这里重复实现）。
    let manifest = parse_ok(PYTHON_MANIFEST);
    let command = &manifest.commands[0];
    assert_eq!(command.plugin_id, "com.example.jiaofu");
    assert_eq!(
        command.command_id(),
        Ok("plugin.com.example.jiaofu.renumber".to_string())
    );
}

#[test]
fn test_plugin_manifest_rejects_non_declarative_when() {
    // §9.2 校验规则：`when` 表达式解析失败 → MT-7001（安装前拒绝，不留到运行期）。
    let text = PYTHON_MANIFEST.replace(
        "when = \"doc.has_kind(\\\"Exercise\\\")\"",
        "when = \"selection.kind ==\"",
    );
    let error = expect_manifest_error(&text);
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    assert_eq!(error.code.number(), 7001);
    assert!(
        error.detail.contains("when"),
        "detail 必须点明非法 when：{}",
        error.detail
    );
}

#[test]
fn test_plugin_wasm_manifest_requires_artifact_and_hash() {
    let manifest = parse_ok(WASM_MANIFEST);
    assert_eq!(manifest.runtime.tier(), RuntimeTier::TierB);
    assert_eq!(
        manifest.wasm,
        Some(WasmSection {
            artifact: "plugin.wasm".to_string(),
            sha256: WASM_SHA256.to_string(),
        })
    );
    // §9.2：Tier B 的额度被截断到鸿蒙 wasmi 的 2000 ms。
    assert_eq!(manifest.limits.timeout_ms, 2_000);

    let error = expect_manifest_error(WASM_MANIFEST_WITHOUT_WASM);
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    assert!(
        error.detail.contains("[wasm]"),
        "detail 必须点明缺 [wasm] 段：{}",
        error.detail
    );
}

// ---------------------------------------------------------------- 2. 权限

#[test]
fn test_plugin_permission_denied_without_grant() {
    // 七个权限的规范名（内容等式，确保枚举不多不少）。
    let mut names: Vec<&str> = Permission::all()
        .iter()
        .map(|permission| permission.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        vec![
            "doc.read",
            "doc.write",
            "exec",
            "fs.read",
            "fs.write",
            "net",
            "ui.menu",
        ]
    );

    let manifest = parse_ok(PYTHON_MANIFEST);
    // 清单声明了 3 项，用户只授权 doc.read。
    let grants = HostGrants::new(
        manifest.id.clone(),
        PermissionSet::from_permissions(&[Permission::DocRead]),
    );
    assert_eq!(grants.authorize(Permission::DocRead), Ok(()));
    let denied = match grants.authorize(Permission::Net) {
        Ok(()) => unreachable!("net 未授权必须拒绝"),
        Err(error) => error,
    };
    assert_eq!(denied.code, PluginErrorCode::PermissionDenied);
    assert_eq!(denied.code.number(), 7003);
    assert!(
        denied.detail.contains("net"),
        "detail 必须点名权限：{}",
        denied.detail
    );

    // 默认拒绝：空授权集合对 7 个权限全部拒绝。
    let deny_all = HostGrants::new(manifest.id.clone(), PermissionSet::empty());
    for permission in Permission::all() {
        assert_eq!(
            deny_all.authorize(permission).map_err(|error| error.code),
            Err(PluginErrorCode::PermissionDenied)
        );
    }

    // 宿主授权了清单**未声明**的权限 → 启动就被拒（权限集属于被签名内容）。
    let over_granted = HostGrants::new(
        manifest.id.clone(),
        PermissionSet::from_permissions(&[Permission::Net]),
    );
    assert_eq!(
        boot_plugin(&manifest, &over_granted, &mut TierARegexMock::new())
            .map(|_| ())
            .map_err(|error| error.code),
        Err(PluginErrorCode::PermissionDenied)
    );
}

// ---------------------------------------------------------------- 3. 生命周期

#[test]
fn test_plugin_lifecycle_rejects_illegal_transition() {
    use WorkerState::{
        Discovered, Faulted, Granted, Quarantined, Rejected, Running, Skipped, Validated,
    };

    // 合法路径（§9.3）。
    assert_eq!(Discovered.transition(Validated), Ok(Validated));
    assert_eq!(Validated.transition(Granted), Ok(Granted));
    assert_eq!(Granted.transition(Running), Ok(Running));
    assert_eq!(Running.transition(Faulted), Ok(Faulted));
    assert_eq!(Faulted.transition(Running), Ok(Running));
    assert_eq!(Faulted.transition(Quarantined), Ok(Quarantined));
    assert_eq!(Quarantined.transition(Granted), Ok(Granted));

    // 非法路径一律 MT-7007，且不 panic。
    assert_eq!(
        Discovered.transition(Running).map_err(|error| error.code),
        Err(PluginErrorCode::InvalidStateTransition)
    );
    assert_eq!(
        Rejected.transition(Granted).map_err(|error| error.code),
        Err(PluginErrorCode::InvalidStateTransition)
    );
    assert_eq!(
        Quarantined.transition(Running).map_err(|error| error.code),
        Err(PluginErrorCode::InvalidStateTransition)
    );
    let error = match Skipped.transition(Granted) {
        Ok(state) => unreachable!("SKIPPED → GRANTED 应被拒绝，实际 {state}"),
        Err(error) => error,
    };
    assert_eq!(error.code.number(), 7007);
    assert!(
        error.detail.contains("SKIPPED") && error.detail.contains("GRANTED"),
        "detail 必须带两端状态名：{}",
        error.detail
    );

    // §9.3 的"可否执行钩子"表。
    assert!(Running.can_execute_hook());
    assert!(Granted.can_execute_hook());
    assert!(!Validated.can_execute_hook());
    assert!(!Quarantined.can_execute_hook());
    assert!(!Discovered.can_execute_hook());
}

// ---------------------------------------------------------------- 4. 双后端

#[test]
fn test_plugin_skeleton_boots_under_both_backends() {
    let manifest = parse_ok(PYTHON_MANIFEST);
    let grants = HostGrants::new(manifest.id.clone(), manifest.permissions.clone());

    // Tier A（桌面 CPython 的 Mock）
    let mut tier_a = TierARegexMock::new();
    assert_eq!(tier_a.tier(), RuntimeTier::TierA);
    assert_eq!(tier_a.backend_name(), "tier-a-regex");
    let mut worker_a = match boot_plugin(&manifest, &grants, &mut tier_a) {
        Ok(worker) => worker,
        Err(error) => unreachable!("Tier A 应启动成功：{error}"),
    };
    assert_eq!(worker_a.state(), WorkerState::Running);
    assert_eq!(worker_a.plugin_id().as_str(), "com.example.jiaofu");
    assert_eq!(worker_a.module().entry, "main.py");
    assert_eq!(worker_a.instance().entry, "main.py");
    assert_eq!(
        worker_a.instance().hooks,
        vec![HookName::OnLoad, HookName::BeforeExport]
    );
    // T-064：启动时清单里的 [[commands]] 已注册进 presenter 的动态命令表；
    // 它和内置 230 条 registry() 是两张表（N2 的断言在 presenter 侧）。
    assert_eq!(worker_a.commands().len(), 1);
    assert_eq!(
        worker_a.commands().commands()[0].id,
        "plugin.com.example.jiaofu.renumber"
    );
    let outcome_a = match call_plugin_hook(
        &mut worker_a,
        &mut tier_a,
        HookName::OnLoad,
        HookBudget::TIER_A,
    ) {
        Ok(outcome) => outcome,
        Err(error) => unreachable!("Tier A 钩子应成功：{error}"),
    };
    assert_eq!(
        outcome_a,
        HookOutcome {
            hook: HookName::OnLoad,
            backend: "tier-a-regex",
            output: "python:on_load".to_string(),
        }
    );
    assert_eq!(worker_a.state(), WorkerState::Running);
    assert_eq!(
        shutdown_worker(worker_a, &mut tier_a).map_err(|error| error.code),
        Ok(WorkerState::Disabled)
    );

    // Tier B（鸿蒙 wasm 的 Mock）：同一个 manifest、同一套宿主代码，端口可替换。
    let mut tier_b = TierBWasmMock::new();
    assert_eq!(tier_b.tier(), RuntimeTier::TierB);
    assert_eq!(tier_b.backend_name(), "tier-b-wasm");
    let mut worker_b = match boot_plugin(&manifest, &grants, &mut tier_b) {
        Ok(worker) => worker,
        Err(error) => unreachable!("Tier B 应启动成功：{error}"),
    };
    assert_eq!(worker_b.state(), WorkerState::Running);
    assert_eq!(worker_b.instance().entry, "main.py");
    let outcome_b = match call_plugin_hook(
        &mut worker_b,
        &mut tier_b,
        HookName::BeforeExport,
        HookBudget::TIER_B_DESKTOP,
    ) {
        Ok(outcome) => outcome,
        Err(error) => unreachable!("Tier B 钩子应成功：{error}"),
    };
    assert_eq!(
        outcome_b,
        HookOutcome {
            hook: HookName::BeforeExport,
            backend: "tier-b-wasm",
            output: "wasm:before_export".to_string(),
        }
    );
    assert_eq!(worker_b.state(), WorkerState::Running);
    assert_eq!(
        shutdown_worker(worker_b, &mut tier_b).map_err(|error| error.code),
        Ok(WorkerState::Disabled)
    );
}

#[test]
fn test_plugin_tier_b_fuel_budget_stops_runaway_hook() {
    let manifest = parse_ok(PYTHON_MANIFEST);
    let grants = HostGrants::new(manifest.id.clone(), manifest.permissions.clone());
    let mut port = TierBWasmMock::new();
    let mut worker = match boot_plugin(&manifest, &grants, &mut port) {
        Ok(worker) => worker,
        Err(error) => unreachable!("Tier B 应启动成功：{error}"),
    };

    // fuel 不够 → MT-7004，且 worker 进 FAULTED。
    let starved = HookBudget {
        fuel: 100,
        deadline_ms: 2_000,
    };
    let error = match call_plugin_hook(&mut worker, &mut port, HookName::OnLoad, starved) {
        Ok(outcome) => unreachable!("fuel=100 应被第一道闸拦下，实际 {outcome:?}"),
        Err(error) => error,
    };
    assert_eq!(error.code, PluginErrorCode::Timeout);
    assert_eq!(error.code.number(), 7004);
    assert!(
        error.detail.contains("fuel"),
        "detail 必须点明 fuel 闸：{}",
        error.detail
    );
    assert_eq!(worker.state(), WorkerState::Faulted);

    // 退避后重试（Mock 无计时器）：FAULTED → RUNNING。
    let recovered = match call_plugin_hook(
        &mut worker,
        &mut port,
        HookName::OnLoad,
        HookBudget::TIER_B_DESKTOP,
    ) {
        Ok(outcome) => outcome,
        Err(error) => unreachable!("退避后重试应成功：{error}"),
    };
    assert_eq!(recovered.output, "wasm:on_load");
    assert_eq!(worker.state(), WorkerState::Running);
}
