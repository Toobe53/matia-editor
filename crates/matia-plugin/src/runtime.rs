// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 运行时端口：Tier A / Tier B 可替换的最小面（ADR-0021 §6）。
//!
//! 本轮**只交付端口与两个 Mock 后端**：
//!
//! - Tier A 的真实实现是 pyo3 内嵌 CPython（后续任务）；
//! - Tier B 的真实实现是 wasmi / wasmtime 上的 RustPython，且必须带
//!   **fuel 指令预算 + wall-clock deadline 双闸**（ADR-0021 §6.1-2/§6.3）；
//! - 本文件的 [`TierBWasmMock`] 只**模拟**双闸的形状（超预算返回 `MT-7004`），
//!   不是真实隔离——真实后端缺位是 T-063 报告的"未解决风险"。
use matia_presenter::plugin_cmds::PluginCommandTable;

use crate::error::{PluginError, PluginErrorCode};
use crate::lifecycle::WorkerState;
use crate::manifest::{HookName, PluginId, PluginManifest, RuntimeTier, HOST_API_VERSION};
use crate::permission::{HostGrants, Permission};

/// Mock 后端每毫秒折算的 fuel（只为让"fuel 与 deadline 两个闸"都可被测到）。
const MOCK_FUEL_PER_MS: u64 = 1_000;
/// Mock 后端每个钩子名字符折算的 fuel（确定性，不依赖真实指令数）。
const MOCK_FUEL_PER_HOOK_CHAR: u64 = 1_000;

/// 钩子预算：**fuel 指令级 + wall-clock deadline 双闸**（ADR-0021 §6.1-2/§6.3）。
///
/// Tier A（桌面 CPython）没有 fuel，只看 deadline；Tier B 必须两个都看。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookBudget {
    /// 指令级预算（wasm fuel；Tier A 忽略）
    pub fuel: u64,
    /// 墙钟上限（毫秒）
    pub deadline_ms: u32,
}

impl HookBudget {
    /// Tier A（桌面 CPython）：无 fuel，钩子 5 s 预算（§4.2 worker 通道）
    pub const TIER_A: HookBudget = HookBudget {
        fuel: u64::MAX,
        deadline_ms: 5_000,
    };
    /// Tier B（桌面 wasmtime）：200 ms（ADR-0021 §6.1-2）
    pub const TIER_B_DESKTOP: HookBudget = HookBudget {
        fuel: 5_000_000,
        deadline_ms: 200,
    };
    /// Tier B（鸿蒙 wasmi）：2000 ms（ADR-0021 §6.1-2）
    pub const TIER_B_OHOS: HookBudget = HookBudget {
        fuel: 5_000_000,
        deadline_ms: 2_000,
    };
}

/// 一次钩子调用的结果（**按内容相等断言**，Mock 后端也走同一结构）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookOutcome {
    /// 被调用的钩子
    pub hook: HookName,
    /// 后端标识（`tier-a-regex` / `tier-b-wasm`；真实后端替换它）
    pub backend: &'static str,
    /// 钩子输出（本轮 Mock 只回确定性字符串）
    pub output: String,
}

/// 运行时端口：Tier A / Tier B 都必须能实现的最小面。
///
/// **不含任何文档内存**（H4）：端口只经清单与钩子名交互，真实实现里跨进程
/// 传的是 RPC 帧，不是 `&mut Tree`。
pub trait RuntimePort {
    /// 已加载的模块句柄（真实后端：pyo3 模块 / 未实例化的 wasm module）
    type Module;
    /// 运行中的实例句柄（真实后端：Python 解释器上下文 / wasm Store + Instance）
    type Instance;

    /// 档位（Tier A/B/C，ADR-0021 §2）
    fn tier(&self) -> RuntimeTier;

    /// 后端标识（测试按内容等式断言它可替换）
    fn backend_name(&self) -> &'static str;

    /// 按清单加载入口模块（Tier B 应在这里验 `[wasm] sha256`）
    fn load(&mut self, manifest: &PluginManifest) -> Result<Self::Module, PluginError>;

    /// 实例化（Tier B 在这里建 Store 并设 fuel）
    fn instantiate(&mut self, module: &Self::Module) -> Result<Self::Instance, PluginError>;

    /// 调用钩子；宿主必须把双闸预算传进来（Tier B 必须同时检查 fuel 与 deadline）
    fn call_hook(
        &mut self,
        instance: &mut Self::Instance,
        hook: HookName,
        budget: HookBudget,
    ) -> Result<HookOutcome, PluginError>;

    /// 终止并回收（杀 worker / drop Store）
    fn terminate(&mut self, instance: Self::Instance) -> Result<(), PluginError>;
}

/// Mock 后端的"已加载模块 / 实例"句柄（真实后端替换成自己的句柄类型）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockUnit {
    /// 入口文件
    pub entry: String,
    /// 清单里声明的钩子（按 `HookName` 排序，确定性）
    pub hooks: Vec<HookName>,
}

/// Tier A 的 Mock 后端：行为模拟 CPython（**没有 pyo3**，不隔离、无 fuel）。
#[derive(Debug, Default)]
pub struct TierARegexMock;

impl TierARegexMock {
    /// 构造
    pub fn new() -> Self {
        Self
    }
}

impl RuntimePort for TierARegexMock {
    type Module = MockUnit;
    type Instance = MockUnit;

    fn tier(&self) -> RuntimeTier {
        RuntimeTier::TierA
    }

    fn backend_name(&self) -> &'static str {
        "tier-a-regex"
    }

    fn load(&mut self, manifest: &PluginManifest) -> Result<Self::Module, PluginError> {
        Ok(MockUnit {
            entry: manifest.entry.clone(),
            hooks: manifest.hooks.keys().copied().collect(),
        })
    }

    fn instantiate(&mut self, module: &Self::Module) -> Result<Self::Instance, PluginError> {
        Ok(module.clone())
    }

    fn call_hook(
        &mut self,
        _instance: &mut Self::Instance,
        hook: HookName,
        _budget: HookBudget,
    ) -> Result<HookOutcome, PluginError> {
        // Tier A 的墙钟闸在 worker 进程外（SIGTERM→SIGKILL），Mock 不模拟。
        Ok(HookOutcome {
            hook,
            backend: self.backend_name(),
            output: format!("python:{}", hook.as_str()),
        })
    }

    fn terminate(&mut self, _instance: Self::Instance) -> Result<(), PluginError> {
        Ok(())
    }
}

/// Tier B 的 Mock 后端：行为模拟 wasm 沙箱（**没有 wasmi**，但**真的查双闸形状**）。
#[derive(Debug, Default)]
pub struct TierBWasmMock;

impl TierBWasmMock {
    /// 构造
    pub fn new() -> Self {
        Self
    }
}

impl RuntimePort for TierBWasmMock {
    type Module = MockUnit;
    type Instance = MockUnit;

    fn tier(&self) -> RuntimeTier {
        RuntimeTier::TierB
    }

    fn backend_name(&self) -> &'static str {
        "tier-b-wasm"
    }

    fn load(&mut self, manifest: &PluginManifest) -> Result<Self::Module, PluginError> {
        Ok(MockUnit {
            entry: manifest.entry.clone(),
            hooks: manifest.hooks.keys().copied().collect(),
        })
    }

    fn instantiate(&mut self, module: &Self::Module) -> Result<Self::Instance, PluginError> {
        Ok(module.clone())
    }

    fn call_hook(
        &mut self,
        _instance: &mut Self::Instance,
        hook: HookName,
        budget: HookBudget,
    ) -> Result<HookOutcome, PluginError> {
        // 第一道闸：fuel（指令级）。真实 wasmi 用 `wasm trap: all fuel consumed`。
        let fuel_cost = mock_fuel_cost(hook);
        if fuel_cost > budget.fuel {
            return Err(PluginError::new(
                PluginErrorCode::Timeout,
                format!(
                    "tier-b fuel 耗尽：hook={hook} cost={fuel_cost} fuel={}",
                    budget.fuel
                ),
            ));
        }
        // 第二道闸：wall-clock deadline。
        let elapsed_ms = fuel_cost / MOCK_FUEL_PER_MS;
        if elapsed_ms > u64::from(budget.deadline_ms) {
            return Err(PluginError::new(
                PluginErrorCode::Timeout,
                format!(
                    "tier-b deadline 超限：hook={hook} elapsed_ms={elapsed_ms} \
                     deadline_ms={}",
                    budget.deadline_ms
                ),
            ));
        }
        Ok(HookOutcome {
            hook,
            backend: self.backend_name(),
            output: format!("wasm:{}", hook.as_str()),
        })
    }

    fn terminate(&mut self, _instance: Self::Instance) -> Result<(), PluginError> {
        Ok(())
    }
}

/// Mock 的确定性 fuel 折算（真实后端由 wasmi 的指令计数器给）。
fn mock_fuel_cost(hook: HookName) -> u64 {
    hook.as_str().len() as u64 * MOCK_FUEL_PER_HOOK_CHAR
}

/// 已启动的 worker：生命周期状态 + 模块/实例句柄 + 已注册的插件命令表。
#[derive(Debug)]
pub struct BootedWorker<M, I> {
    plugin_id: PluginId,
    state: WorkerState,
    module: M,
    instance: I,
    /// 启动时从清单**注册**进 presenter 动态命令表的命令（T-064）。
    /// 与内置 230 条 `registry()` 分属两张表，互不相干。
    commands: PluginCommandTable,
}

impl<M, I> BootedWorker<M, I> {
    /// 当前生命周期状态（§9.3）
    pub fn state(&self) -> WorkerState {
        self.state
    }

    /// 插件 id
    pub fn plugin_id(&self) -> &PluginId {
        &self.plugin_id
    }

    /// 已加载的模块句柄（真实后端可据此做热重载）
    pub fn module(&self) -> &M {
        &self.module
    }

    /// 运行中的实例句柄
    pub fn instance(&self) -> &I {
        &self.instance
    }

    /// 本插件注册的插件命令表（与内置 `commands::registry()` 并列，不混）。
    pub fn commands(&self) -> &PluginCommandTable {
        &self.commands
    }
}

/// 启动插件 worker：清单校验 → API 兼容门 → 授权集合校验 → load → instantiate。
///
/// 状态按 §9.3 走 `DISCOVERED → VALIDATED → GRANTED → RUNNING`；任一步失败都返回
/// [`PluginError`]，**不留下半启动的 worker**。
pub fn boot_plugin<P: RuntimePort>(
    manifest: &PluginManifest,
    grants: &HostGrants,
    port: &mut P,
) -> Result<BootedWorker<P::Module, P::Instance>, PluginError> {
    manifest.validate()?;
    manifest.check_host_api(HOST_API_VERSION)?;

    if grants.plugin_id() != &manifest.id {
        return Err(PluginError::new(
            PluginErrorCode::PermissionDenied,
            format!(
                "授权记录属于插件 {}，与清单 {} 不一致",
                grants.plugin_id(),
                manifest.id
            ),
        ));
    }
    if !grants.granted().is_subset_of(&manifest.permissions) {
        let undeclared: Vec<&str> = Permission::all()
            .iter()
            .filter(|permission| {
                grants.granted().contains(**permission)
                    && !manifest.permissions.contains(**permission)
            })
            .map(|permission| permission.as_str())
            .collect();
        return Err(PluginError::new(
            PluginErrorCode::PermissionDenied,
            format!(
                "宿主授权了清单未声明的权限：{}（权限集属于被签名内容）",
                undeclared.join("/")
            ),
        ));
    }

    // T-064：命令在**启动时**注册进 presenter 的动态命令表（与内置 230 条并列）。
    // 清单 `validate()` 已用同一张表校验过一遍；这里是运行期的真实注册点。
    let mut commands = PluginCommandTable::new();
    commands.register_all(&manifest.commands).map_err(|error| {
        PluginError::new(
            PluginErrorCode::ManifestInvalid,
            format!("[[commands]]: {error}"),
        )
    })?;

    let state = WorkerState::Discovered
        .transition(WorkerState::Validated)?
        .transition(WorkerState::Granted)?
        .transition(WorkerState::Running)?;
    let module = port.load(manifest)?;
    let instance = port.instantiate(&module)?;
    Ok(BootedWorker {
        plugin_id: manifest.id.clone(),
        state,
        module,
        instance,
        commands,
    })
}

/// 调用一个钩子（宿主侧唯一入口）：状态校验 → 端口调用 → 故障进 `FAULTED`。
pub fn call_plugin_hook<P: RuntimePort>(
    worker: &mut BootedWorker<P::Module, P::Instance>,
    port: &mut P,
    hook: HookName,
    budget: HookBudget,
) -> Result<HookOutcome, PluginError> {
    if !worker.state.can_execute_hook() {
        return Err(PluginError::new(
            PluginErrorCode::InvalidStateTransition,
            format!("state={} 不可执行钩子（hook={hook}）", worker.state),
        ));
    }
    if worker.state != WorkerState::Running {
        // FAULTED ──退避──► RUNNING（退避计时器是后续任务）
        worker.state = worker.state.transition(WorkerState::Running)?;
    }
    match port.call_hook(&mut worker.instance, hook, budget) {
        Ok(outcome) => Ok(outcome),
        Err(error) => {
            worker.state = worker.state.transition(WorkerState::Faulted)?;
            Err(error)
        }
    }
}

/// 停用 worker：终止实例并进入 `DISABLED`（用户禁用/拒绝授权，§9.3）。
pub fn shutdown_worker<P: RuntimePort>(
    worker: BootedWorker<P::Module, P::Instance>,
    port: &mut P,
) -> Result<WorkerState, PluginError> {
    port.terminate(worker.instance)?;
    worker.state.transition(WorkerState::Disabled)
}
