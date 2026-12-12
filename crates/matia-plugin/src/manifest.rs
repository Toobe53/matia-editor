// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `plugin.toml` 清单：解析 + 校验（`docs/dev/plugin-spec.md` §9.2）。
//!
//! 本轮**零外部依赖**：manifest 用最小 TOML 子集手写解析（单行字符串/整数/
//! 字符串数组/内联表 + `[table]` / `[[array-of-table]]`），只支持 spec 必需的
//! 字段与全部"必须拒绝"的判据。不支持多行数组、浮点、日期、布尔。
//!
//! 一条硬规则（§9.2）：**`runtime` 枚举之外的取值一律拒绝**，不许当"未知值"放过；
//! `native`/`builtin` 是 `plugin-harmony-plan.md` 里的同义词，**同义词不许进 manifest**。
use std::collections::BTreeMap;
use std::fmt;

use matia_presenter::plugin_cmds::PluginCommandTable;

use crate::error::{PluginError, PluginErrorCode};
use crate::permission::{Permission, PermissionSet};

/// 本轮宿主实现的清单格式版本（`plugin.toml` 的 `plugin_spec_version`）。
pub const PLUGIN_SPEC_VERSION: u32 = 1;

/// 宿主插件 API 版本（`api_version` 兼容门基准，§6.2/§6.3）。
pub const HOST_API_VERSION: ApiVersion = ApiVersion { major: 1, minor: 0 };

/// 钩子默认超时（毫秒；`plugin-spec.md` §9.2 的 `[limits] timeout_ms` 默认 5000）。
const DEFAULT_TIMEOUT_MS: u32 = 5_000;
/// 钩子超时上限（毫秒；§9.2 `[limits] timeout_ms` 上限 30000）。
const MAX_HOOK_TIMEOUT_MS: u32 = 30_000;
/// worker 默认内存配额（MiB；§5.6 默认 1024，可申请到 4096）。
const DEFAULT_MEMORY_MB: u32 = 1024;
/// worker 内存配额上限（MiB）。
const MAX_MEMORY_MB: u32 = 4096;

/// `[ui]` 单个描述符路径的字符上限：**256**（`plugin-ui-extension.md` §1.4 的路径限制；
/// 该小节没给数字，本实现取与 `when` 谓词上限同量级的保守值，拒绝病态长度的清单）。
pub const MAX_UI_PATH_CHARS: usize = 256;

/// 反向域名形式的插件 id（`^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)+$`）。
///
/// 字段私有：**只能经 [`PluginId::parse`] 构造**，所以"存在即合法"。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PluginId(String);

impl PluginId {
    /// 校验并构造；形状非法返回 `MT-7001`（不 panic）。
    pub fn parse(text: &str) -> Result<Self, PluginError> {
        let segments: Vec<&str> = text.split('.').collect();
        let valid = segments.len() >= 2 && segments.iter().all(|segment| valid_segment(segment));
        if valid {
            Ok(Self(text.to_string()))
        } else {
            Err(manifest_err(format!(
                "非法 plugin_id `{text}`（要求反向域名 \
                 ^[a-z][a-z0-9_]*(\\.[a-z][a-z0-9_]*)+$）"
            )))
        }
    }

    /// 规范字符串。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PluginId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// 每段：首字符 `[a-z]`，之后 `[a-z0-9_]`。
fn valid_segment(segment: &str) -> bool {
    let mut chars = segment.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {
            chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        }
        _ => false,
    }
}

/// SemVer（本轮只接受 `MAJOR.MINOR.PATCH` 三段数字，拒绝预发布/构建后缀）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SemVer {
    major: u32,
    minor: u32,
    patch: u32,
}

impl SemVer {
    /// 解析 `1.2.3`；非法返回 `MT-7001`。
    pub fn parse(text: &str) -> Result<Self, PluginError> {
        let parts: Vec<&str> = text.split('.').collect();
        if parts.len() != 3 {
            return Err(manifest_err(format!(
                "非法 version `{text}`（要求 SemVer 三段 MAJOR.MINOR.PATCH）"
            )));
        }
        Ok(Self {
            major: parse_component(parts[0], "version.MAJOR")?,
            minor: parse_component(parts[1], "version.MINOR")?,
            patch: parse_component(parts[2], "version.PATCH")?,
        })
    }

    /// MAJOR
    pub fn major(&self) -> u32 {
        self.major
    }

    /// MINOR
    pub fn minor(&self) -> u32 {
        self.minor
    }

    /// PATCH
    pub fn patch(&self) -> u32 {
        self.patch
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// 插件 API 版本（§6.2：只有 `MAJOR.MINOR` 两个整数）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ApiVersion {
    major: u32,
    minor: u32,
}

impl ApiVersion {
    /// 解析 `1.0`；非法返回 `MT-7001`。
    pub fn parse(text: &str) -> Result<Self, PluginError> {
        let parts: Vec<&str> = text.split('.').collect();
        if parts.len() != 2 {
            return Err(manifest_err(format!(
                "非法 api_version `{text}`（要求 MAJOR.MINOR 两个整数）"
            )));
        }
        Ok(Self {
            major: parse_component(parts[0], "api_version.MAJOR")?,
            minor: parse_component(parts[1], "api_version.MINOR")?,
        })
    }

    /// MAJOR
    pub fn major(&self) -> u32 {
        self.major
    }

    /// MINOR
    pub fn minor(&self) -> u32 {
        self.minor
    }

    /// 是否严格晚于 `other`（用于 `api_version > api_max` 的自洽检查）。
    fn is_after(&self, other: &ApiVersion) -> bool {
        (self.major, self.minor) > (other.major, other.minor)
    }
}

impl fmt::Display for ApiVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// 运行时档位（ADR-0021 §2 / §6）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeTier {
    /// Tier A：桌面 CPython / .NET（重能力）
    TierA,
    /// Tier B：wasm 上的 RustPython（纯 Python 包 + 规则级，禁止数据加工）
    TierB,
    /// Tier C：声明式规则（宿主 Rust 解释器，四端一致）
    TierC,
}

/// 清单 `runtime` 的合法取值（§9.2 单一真源：只认这四个）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeKind {
    /// `"python"`（Tier A）
    Python,
    /// `"wasm"`（Tier B，见 ADR-0021 §6）
    Wasm,
    /// `"dotnet"`（Tier A 的第二个客户端，只承诺桌面）
    DotNet,
    /// `"declarative"`（Tier C）
    Declarative,
}

impl RuntimeKind {
    /// 从清单名字解析；**未知取值（含 `native`/`builtin` 同义词）一律拒绝**。
    pub fn from_name(name: &str) -> Result<Self, PluginError> {
        match name {
            "python" => Ok(RuntimeKind::Python),
            "wasm" => Ok(RuntimeKind::Wasm),
            "dotnet" => Ok(RuntimeKind::DotNet),
            "declarative" => Ok(RuntimeKind::Declarative),
            other => Err(manifest_err(format!(
                "未知 runtime `{other}`（合法值只有 python/wasm/dotnet/declarative；\
                 同义词如 native/builtin 不许进 manifest）"
            ))),
        }
    }

    /// 规范名。
    pub fn as_str(self) -> &'static str {
        match self {
            RuntimeKind::Python => "python",
            RuntimeKind::Wasm => "wasm",
            RuntimeKind::DotNet => "dotnet",
            RuntimeKind::Declarative => "declarative",
        }
    }

    /// 由 `runtime` 推导档位（档位不写进 manifest，避免两处定义）。
    pub fn tier(self) -> RuntimeTier {
        match self {
            RuntimeKind::Python | RuntimeKind::DotNet => RuntimeTier::TierA,
            RuntimeKind::Wasm => RuntimeTier::TierB,
            RuntimeKind::Declarative => RuntimeTier::TierC,
        }
    }
}

/// 事件钩子（`plugin-spec.md` §4.2 的 11 个）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HookName {
    /// `on_load`：插件启用、无文档（S0）
    OnLoad,
    /// `on_unload`：插件禁用/应用退出（S1）
    OnUnload,
    /// `on_open`：文档打开、首次排版前（S2）
    OnOpen,
    /// `on_save`：保存写盘前（S2）
    OnSave,
    /// `before_layout`：每次排版前（进程内，50 ms 预算）
    BeforeLayout,
    /// `after_layout`：排版完成后（S1，只读注解）
    AfterLayout,
    /// `before_export`：导出渲染前（S2）
    BeforeExport,
    /// `after_export`：文件已写出（S1）
    AfterExport,
    /// `on_command`：插件命令被触发（S2）
    OnCommand,
    /// `on_document_change`：文档语义变化后（S1，节流）
    OnDocumentChange,
    /// `on_selection_change`：选区变化（S1，节流）
    OnSelectionChange,
}

impl HookName {
    /// 从清单 `[hooks]` 的键解析；未知钩子拒绝。
    pub fn from_name(name: &str) -> Result<Self, PluginError> {
        match name {
            "on_load" => Ok(HookName::OnLoad),
            "on_unload" => Ok(HookName::OnUnload),
            "on_open" => Ok(HookName::OnOpen),
            "on_save" => Ok(HookName::OnSave),
            "before_layout" => Ok(HookName::BeforeLayout),
            "after_layout" => Ok(HookName::AfterLayout),
            "before_export" => Ok(HookName::BeforeExport),
            "after_export" => Ok(HookName::AfterExport),
            "on_command" => Ok(HookName::OnCommand),
            "on_document_change" => Ok(HookName::OnDocumentChange),
            "on_selection_change" => Ok(HookName::OnSelectionChange),
            other => Err(manifest_err(format!(
                "未知钩子 `{other}`（合法钩子是 plugin-spec.md §4.2 的 11 个）"
            ))),
        }
    }

    /// 规范名。
    pub fn as_str(self) -> &'static str {
        match self {
            HookName::OnLoad => "on_load",
            HookName::OnUnload => "on_unload",
            HookName::OnOpen => "on_open",
            HookName::OnSave => "on_save",
            HookName::BeforeLayout => "before_layout",
            HookName::AfterLayout => "after_layout",
            HookName::BeforeExport => "before_export",
            HookName::AfterExport => "after_export",
            HookName::OnCommand => "on_command",
            HookName::OnDocumentChange => "on_document_change",
            HookName::OnSelectionChange => "on_selection_change",
        }
    }
}

impl fmt::Display for HookName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 钩子目标：`模块:函数`（例如 `main:on_load`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookTarget {
    /// 模块（允许点号，如 `pkg.mod`）
    pub module: String,
    /// 函数名（Python 标识符形状）
    pub function: String,
}

impl HookTarget {
    /// 解析 `模块:函数`；形状错返回 `MT-7001`。
    fn parse(text: &str) -> Result<Self, PluginError> {
        let Some((module, function)) = text.split_once(':') else {
            return Err(manifest_err(format!(
                "钩子目标 `{text}` 不是 `模块:函数` 形状"
            )));
        };
        let module_ok = !module.is_empty() && module.split('.').all(valid_ident);
        let function_ok = valid_ident(function);
        if module_ok && function_ok {
            Ok(Self {
                module: module.to_string(),
                function: function.to_string(),
            })
        } else {
            Err(manifest_err(format!(
                "钩子目标 `{text}` 非法（模块/函数必须是标识符，模块可带点号）"
            )))
        }
    }
}

/// Python 标识符形状（本解析器只做形状校验，不检查文件是否真的存在）。
fn valid_ident(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {
            chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        _ => false,
    }
}

/// 宿主平台名（§9.2 的 `platforms` 数组）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Platform {
    /// `macos`
    MacOs,
    /// `windows`
    Windows,
    /// `linux`
    Linux,
    /// `ohos`（鸿蒙）
    Ohos,
}

impl Platform {
    /// 从清单名字解析；未知平台拒绝。
    fn from_name(name: &str) -> Result<Self, PluginError> {
        match name {
            "macos" => Ok(Platform::MacOs),
            "windows" => Ok(Platform::Windows),
            "linux" => Ok(Platform::Linux),
            "ohos" => Ok(Platform::Ohos),
            other => Err(manifest_err(format!(
                "未知平台 `{other}`（合法值只有 macos/windows/linux/ohos）"
            ))),
        }
    }
}

/// `[[commands]]` 的一项。**类型已下沉到 presenter**（R-09）：
/// `plugin-spec.md` §8.3「一份描述符，两个渲染器」——egui 与 ArkTS 吃同一份数据，
/// 而 presenter 不能反向依赖本 crate。这里保留 `CommandDecl` 别名，清单侧的
/// 公开名字不变（避免下游按类型名迁移）。
pub use matia_presenter::plugin_desc::PluginCommandDecl as CommandDecl;

/// 从 `[[commands]]` 表构造一条命令声明（把归属插件 id 一并写进描述符）。
///
/// 形状与 `when` 语法**不在本函数校验**：清单 `validate()` 会走 presenter 的
/// [`PluginCommandTable::register_all`]，与运行期注册**同一套校验**（单一真源）。
fn command_decl_from_table(
    table: &RawTable,
    plugin_id: &PluginId,
) -> Result<CommandDecl, PluginError> {
    let name = table.require_str("name", "[[commands]]")?.to_string();
    let title = match table.value("title") {
        None => BTreeMap::new(),
        Some(RawValue::InlineMap(map)) => map.clone(),
        Some(_) => {
            return Err(manifest_err(
                "[[commands]] `title` 必须是内联表（locale → 文案）",
            ))
        }
    };
    let group = table.opt_str("group", "[[commands]]")?.map(str::to_string);
    let icon = table.opt_str("icon", "[[commands]]")?.map(str::to_string);
    let shortcut = table
        .opt_str("shortcut", "[[commands]]")?
        .map(str::to_string);
    let when = table.opt_str("when", "[[commands]]")?.map(str::to_string);
    Ok(CommandDecl {
        plugin_id: plugin_id.as_str().to_string(),
        name,
        title,
        group,
        icon,
        shortcut,
        when,
    })
}

/// `[limits]`：钩子超时、内存配额、网络主机白名单（§9.2 / §5.6 / §3.9）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitSpec {
    /// 钩子默认超时（毫秒，已按 runtime 生效：wasm 超 2000 截断）
    pub timeout_ms: u32,
    /// worker 地址空间配额（MiB）
    pub memory_mb: u32,
    /// `net` 权限的主机白名单（空 = 该权限无实际用途）
    pub net_allow: Vec<String>,
}

/// `[wasm]`：Tier B 的内容寻址信息（§9.2 追加校验）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasmSection {
    /// wasm 产物相对路径
    pub artifact: String,
    /// 产物 sha256（64 位十六进制）
    pub sha256: String,
}

/// `[ui]`：插件 UI 贡献的**静态声明文件**（`plugin-ui-extension.md` §1.4）。
///
/// 三个字段都是"相对插件包根的只读 JSON 路径"，全部可选；文件在**加载期**由
/// [`crate::loader::PluginBundle::load`] 一次性读取，交 presenter 的
/// `ui_desc::parse_ui_contribution` 严格校验；运行期不重读（确定性，STD-T02）。
///
/// 路径形状由 [`PluginManifest::validate`] 校验：必须是包内相对路径
/// （不许绝对路径 / Windows 盘符 / `..` / 反斜杠 / 空段），且 ≤ [`MAX_UI_PATH_CHARS`] 字符。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UiSection {
    /// `menus = "ui/menus.json"`：菜单 + 工具栏描述符（`matia.ui/1`）
    pub menus: Option<String>,
    /// `toolbar = "ui/toolbar.json"`：工具栏描述符（`matia.ui/1`）
    pub toolbar: Option<String>,
    /// `themes = "ui/themes.json"`：主题描述符（`matia.theme/1`）
    pub themes: Option<String>,
}

/// 撤销作用域（§5.9）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoScope {
    /// `"global"`：与人类操作共用全局顺序
    Global,
    /// `"isolated"`：独立撤销桶
    Isolated,
}

/// 一份通过校验的 `plugin.toml`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginManifest {
    /// 反向域名插件 id
    pub id: PluginId,
    /// 展示名
    pub name: String,
    /// 插件自身版本（SemVer）
    pub version: SemVer,
    /// 清单格式版本（宿主只认 [`PLUGIN_SPEC_VERSION`]）
    pub plugin_spec_version: u32,
    /// 插件需要的 API 版本（`MAJOR.MINOR`）
    pub api_version: ApiVersion,
    /// 可选 API 上限
    pub api_max: Option<ApiVersion>,
    /// 运行时（只认四个合法值）
    pub runtime: RuntimeKind,
    /// 入口文件（包内相对路径；`declarative` 时是规则文件）
    pub entry: String,
    /// 平台（由静态 import 扫描生成）
    pub platforms: Vec<Platform>,
    /// 作者
    pub author: Option<String>,
    /// 许可证
    pub license: Option<String>,
    /// 描述
    pub description: Option<String>,
    /// 声明的权限（**默认拒绝**：缺省为空集合）
    pub permissions: PermissionSet,
    /// 钩子 → 目标函数
    pub hooks: BTreeMap<HookName, HookTarget>,
    /// 命令声明
    pub commands: Vec<CommandDecl>,
    /// `[ui]` 段：静态 UI 描述符文件（可选；`plugin-ui-extension.md` §1.4）
    pub ui: Option<UiSection>,
    /// 第三方依赖（Tier B 必须为空）
    pub requirements: Vec<String>,
    /// 带 hash 的依赖锁文件
    pub requirements_lock: Option<String>,
    /// 限制
    pub limits: LimitSpec,
    /// Tier B 的 wasm 段（`runtime = "wasm"` 时必填）
    pub wasm: Option<WasmSection>,
    /// 撤销作用域
    pub undo_scope: UndoScope,
}

impl PluginManifest {
    /// 解析并校验 `plugin.toml`。**不 panic**：所有非法输入都返回 [`PluginError`]。
    pub fn parse(text: &str) -> Result<Self, PluginError> {
        let doc = RawDoc::parse(text)?;
        let plugin = doc
            .table("plugin")
            .ok_or_else(|| manifest_err("plugin.toml 缺 `[plugin]` 表"))?;

        let id = PluginId::parse(plugin.require_str("id", "[plugin]")?)?;
        let name = plugin.require_str("name", "[plugin]")?.to_string();
        let version = SemVer::parse(plugin.require_str("version", "[plugin]")?)?;
        let spec_version = plugin.require_int("plugin_spec_version", "[plugin]")?;
        let plugin_spec_version = u32::try_from(spec_version)
            .map_err(|_| manifest_err(format!("plugin_spec_version 越界：{spec_version}")))?;
        let api_version = ApiVersion::parse(plugin.require_str("api_version", "[plugin]")?)?;
        let api_max = match plugin.opt_str("api_max", "[plugin]")? {
            Some(text) => Some(ApiVersion::parse(text)?),
            None => None,
        };
        let runtime = RuntimeKind::from_name(plugin.require_str("runtime", "[plugin]")?)?;
        let entry = plugin.require_str("entry", "[plugin]")?.to_string();
        let platforms = match plugin.value("platforms") {
            None => Vec::new(),
            Some(RawValue::StrArray(items)) => items
                .iter()
                .map(|item| Platform::from_name(item))
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => return Err(manifest_err("`[plugin] platforms` 必须是字符串数组")),
        };
        let author = plugin.opt_str("author", "[plugin]")?.map(str::to_string);
        let license = plugin.opt_str("license", "[plugin]")?.map(str::to_string);
        let description = plugin
            .opt_str("description", "[plugin]")?
            .map(str::to_string);
        let permissions = match plugin.value("permissions") {
            None => PermissionSet::empty(),
            Some(RawValue::StrArray(names)) => {
                let mut parsed = Vec::with_capacity(names.len());
                for name in names {
                    parsed.push(Permission::from_name(name)?);
                }
                PermissionSet::from_permissions(&parsed)
            }
            Some(_) => return Err(manifest_err("`[plugin] permissions` 必须是字符串数组")),
        };
        let requirements = match plugin.value("requirements") {
            None => Vec::new(),
            Some(RawValue::StrArray(items)) => items.clone(),
            Some(_) => return Err(manifest_err("`[plugin] requirements` 必须是字符串数组")),
        };
        let requirements_lock = plugin
            .opt_str("requirements_lock", "[plugin]")?
            .map(str::to_string);

        let hooks = match doc.table("hooks") {
            None => BTreeMap::new(),
            Some(table) => {
                let mut hooks = BTreeMap::new();
                for (key, value) in &table.entries {
                    let hook = HookName::from_name(key)?;
                    let RawValue::Str(target) = value else {
                        return Err(manifest_err(format!(
                            "钩子 `{key}` 的值必须是 \"模块:函数\" 字符串"
                        )));
                    };
                    hooks.insert(hook, HookTarget::parse(target)?);
                }
                hooks
            }
        };
        let commands = doc
            .all_tables("commands")
            .into_iter()
            .map(|table| command_decl_from_table(table, &id))
            .collect::<Result<Vec<_>, _>>()?;
        let ui = match doc.table("ui") {
            None => None,
            Some(table) => Some(parse_ui_section(table)?),
        };

        let (mut timeout_ms, mut memory_mb, mut net_allow) =
            (DEFAULT_TIMEOUT_MS, DEFAULT_MEMORY_MB, Vec::new());
        if let Some(limits) = doc.table("limits") {
            if let Some(value) = limits.opt_int("timeout_ms", "[limits]")? {
                timeout_ms = u32::try_from(value)
                    .map_err(|_| manifest_err(format!("limits.timeout_ms 越界：{value}")))?;
            }
            if let Some(value) = limits.opt_int("memory_mb", "[limits]")? {
                memory_mb = u32::try_from(value)
                    .map_err(|_| manifest_err(format!("limits.memory_mb 越界：{value}")))?;
            }
            match limits.value("net_allow") {
                None => {}
                Some(RawValue::StrArray(items)) => net_allow = items.clone(),
                Some(_) => return Err(manifest_err("`[limits] net_allow` 必须是字符串数组")),
            }
        }
        // §9.2：Tier B 的钩子预算不得超过鸿蒙 wasmi 的 2000 ms，超了按 2000 截断。
        let tier_b_deadline_ms = crate::runtime::HookBudget::TIER_B_OHOS.deadline_ms;
        if runtime == RuntimeKind::Wasm && timeout_ms > tier_b_deadline_ms {
            timeout_ms = tier_b_deadline_ms;
        }

        let wasm = match doc.table("wasm") {
            None => None,
            Some(table) => {
                let artifact = table.require_str("artifact", "[wasm]")?.to_string();
                let sha256 = table.require_str("sha256", "[wasm]")?.to_string();
                if !is_sha256_hex(&sha256) {
                    return Err(manifest_err(format!(
                        "[wasm] sha256 必须是 64 位十六进制（实际长度 {}）",
                        sha256.len()
                    )));
                }
                Some(WasmSection { artifact, sha256 })
            }
        };

        let undo_scope = match doc.table("undo") {
            None => UndoScope::Global,
            Some(table) => match table.opt_str("scope", "[undo]")? {
                None | Some("global") => UndoScope::Global,
                Some("isolated") => UndoScope::Isolated,
                Some(other) => {
                    return Err(manifest_err(format!(
                        "`[undo] scope` 只认 global/isolated，实际 `{other}`"
                    )))
                }
            },
        };

        let manifest = Self {
            id,
            name,
            version,
            plugin_spec_version,
            api_version,
            api_max,
            runtime,
            entry,
            platforms,
            author,
            license,
            description,
            permissions,
            hooks,
            commands,
            ui,
            requirements,
            requirements_lock,
            limits: LimitSpec {
                timeout_ms,
                memory_mb,
                net_allow,
            },
            wasm,
            undo_scope,
        };
        manifest.validate()?;
        Ok(manifest)
    }

    /// 跨字段校验（`parse` 末尾与 [`crate::runtime::boot_plugin`] 都会调用）。
    pub fn validate(&self) -> Result<(), PluginError> {
        if self.plugin_spec_version != PLUGIN_SPEC_VERSION {
            return Err(manifest_err(format!(
                "plugin_spec_version={} 不受支持（宿主只认 {}）",
                self.plugin_spec_version, PLUGIN_SPEC_VERSION
            )));
        }
        if self.name.trim().is_empty() {
            return Err(manifest_err("`[plugin] name` 不能为空"));
        }
        if !is_safe_entry(&self.entry) {
            return Err(manifest_err(format!(
                "entry `{}` 必须是包内相对路径（不许绝对路径 / `..` / 反斜杠 / 盘符）",
                self.entry
            )));
        }
        if let Some(api_max) = &self.api_max {
            if self.api_version.is_after(api_max) {
                return Err(manifest_err(format!(
                    "api_version {} 高于 api_max {}（清单自相矛盾）",
                    self.api_version, api_max
                )));
            }
        }
        // T-064：命令 ID 形状 / `when` 声明式谓词语法 / 同插件内重名，
        // 全部走 presenter 的命令表校验——运行期注册与清单校验是**同一套**规则。
        let mut command_table = PluginCommandTable::new();
        command_table
            .register_all(&self.commands)
            .map_err(|error| manifest_err(format!("[[commands]]: {error}")))?;
        if let Some(ui) = &self.ui {
            validate_ui_section(ui)?;
        }
        if self.limits.timeout_ms == 0 || self.limits.timeout_ms > MAX_HOOK_TIMEOUT_MS {
            return Err(manifest_err(format!(
                "limits.timeout_ms={} 越界（要求 1..={MAX_HOOK_TIMEOUT_MS}）",
                self.limits.timeout_ms
            )));
        }
        if self.limits.memory_mb == 0 || self.limits.memory_mb > MAX_MEMORY_MB {
            return Err(manifest_err(format!(
                "limits.memory_mb={} 越界（要求 1..={MAX_MEMORY_MB}）",
                self.limits.memory_mb
            )));
        }
        if self.runtime == RuntimeKind::Wasm {
            if self.wasm.is_none() {
                return Err(manifest_err(
                    "runtime=\"wasm\" 必须声明 [wasm] artifact + sha256（内容寻址）",
                ));
            }
            if !self.requirements.is_empty() {
                return Err(manifest_err(
                    "runtime=\"wasm\" 禁止非空 requirements（Tier B 不装包）",
                ));
            }
        }
        if self.runtime == RuntimeKind::DotNet && self.platforms.contains(&Platform::Ohos) {
            return Err(PluginError::new(
                PluginErrorCode::Incompatible,
                "runtime=\"dotnet\" 只承诺桌面，platforms 不得含 ohos（安装前拒绝）",
            ));
        }
        Ok(())
    }

    /// `api_version` 兼容门（§6.3：同 MAJOR 且 MINOR 不高于宿主才兼容）。
    pub fn check_host_api(&self, host: ApiVersion) -> Result<(), PluginError> {
        let required = &self.api_version;
        let compatible = required.major == host.major && required.minor <= host.minor;
        if compatible {
            Ok(())
        } else {
            Err(PluginError::new(
                PluginErrorCode::Incompatible,
                format!(
                    "api_version {} 与宿主 {} 不兼容（要求同 MAJOR、MINOR 不高于宿主）",
                    required, host
                ),
            ))
        }
    }
}

// ---------------------------------------------------------------- 最小 TOML 子集

/// 解析期的值类型（只覆盖清单用得到的四种）。
#[derive(Debug, Clone)]
enum RawValue {
    /// 字符串
    Str(String),
    /// 整数
    Int(i64),
    /// 字符串数组
    StrArray(Vec<String>),
    /// 内联表（本轮只用于 `title` 的 locale → 文案）
    InlineMap(BTreeMap<String, String>),
}

/// 一张表（`[name]` 或 `[[name]]`）。
#[derive(Debug)]
struct RawTable {
    name: String,
    entries: Vec<(String, RawValue)>,
    /// 是否由 `[[name]]` 声明（array-of-tables 允许同名重复）
    array: bool,
    lineno: usize,
}

impl RawTable {
    fn new(name: &str, array: bool, lineno: usize) -> Self {
        Self {
            name: name.to_string(),
            entries: Vec::new(),
            array,
            lineno,
        }
    }

    fn value(&self, key: &str) -> Option<&RawValue> {
        self.entries
            .iter()
            .find(|(entry_key, _)| entry_key == key)
            .map(|(_, value)| value)
    }

    fn require_str(&self, key: &str, section: &str) -> Result<&str, PluginError> {
        match self.value(key) {
            None => Err(manifest_err(format!(
                "plugin.toml 缺 {section} 必填字段 `{key}`"
            ))),
            Some(RawValue::Str(text)) => Ok(text),
            Some(_) => Err(manifest_err(format!(
                "plugin.toml 的 {section} `{key}` 不是字符串"
            ))),
        }
    }

    fn opt_str(&self, key: &str, section: &str) -> Result<Option<&str>, PluginError> {
        match self.value(key) {
            None => Ok(None),
            Some(RawValue::Str(text)) => Ok(Some(text)),
            Some(_) => Err(manifest_err(format!(
                "plugin.toml 的 {section} `{key}` 不是字符串"
            ))),
        }
    }

    fn require_int(&self, key: &str, section: &str) -> Result<i64, PluginError> {
        match self.value(key) {
            None => Err(manifest_err(format!(
                "plugin.toml 缺 {section} 必填字段 `{key}`"
            ))),
            Some(RawValue::Int(value)) => Ok(*value),
            Some(_) => Err(manifest_err(format!(
                "plugin.toml 的 {section} `{key}` 不是整数"
            ))),
        }
    }

    fn opt_int(&self, key: &str, section: &str) -> Result<Option<i64>, PluginError> {
        match self.value(key) {
            None => Ok(None),
            Some(RawValue::Int(value)) => Ok(Some(*value)),
            Some(_) => Err(manifest_err(format!(
                "plugin.toml 的 {section} `{key}` 不是整数"
            ))),
        }
    }
}

/// 解析出的一整份 TOML 子集（保序，供按表名取用）。
#[derive(Debug)]
struct RawDoc {
    tables: Vec<RawTable>,
}

impl RawDoc {
    fn parse(text: &str) -> Result<Self, PluginError> {
        let mut tables: Vec<RawTable> = Vec::new();
        let mut current: Option<RawTable> = None;
        for (index, raw_line) in text.lines().enumerate() {
            let lineno = index + 1;
            let line = strip_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(name) = line
                .strip_prefix("[[")
                .and_then(|rest| rest.strip_suffix("]]"))
            {
                let name = name.trim();
                if name.is_empty() {
                    return Err(manifest_err(format!("plugin.toml:{lineno} 空表头")));
                }
                if let Some(table) = current.take() {
                    push_table(&mut tables, table)?;
                }
                current = Some(RawTable::new(name, true, lineno));
            } else if let Some(name) = line
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
            {
                let name = name.trim();
                if name.is_empty() {
                    return Err(manifest_err(format!("plugin.toml:{lineno} 空表头")));
                }
                if let Some(table) = current.take() {
                    push_table(&mut tables, table)?;
                }
                current = Some(RawTable::new(name, false, lineno));
            } else {
                let (key, value) = parse_key_value(line, lineno)?;
                let Some(table) = current.as_mut() else {
                    return Err(manifest_err(format!(
                        "plugin.toml:{lineno} 键 `{key}` 出现在任何表之前"
                    )));
                };
                if table.entries.iter().any(|(entry_key, _)| entry_key == &key) {
                    return Err(manifest_err(format!("plugin.toml:{lineno} 重复键 `{key}`")));
                }
                table.entries.push((key, value));
            }
        }
        if let Some(table) = current {
            push_table(&mut tables, table)?;
        }
        Ok(Self { tables })
    }

    fn table(&self, name: &str) -> Option<&RawTable> {
        self.tables.iter().find(|table| table.name == name)
    }

    fn all_tables(&self, name: &str) -> Vec<&RawTable> {
        self.tables
            .iter()
            .filter(|table| table.name == name)
            .collect()
    }
}

/// 压入一张表；非 array-of-tables 的同名重复表是非法 TOML。
fn push_table(tables: &mut Vec<RawTable>, table: RawTable) -> Result<(), PluginError> {
    if !table.array && tables.iter().any(|known| known.name == table.name) {
        return Err(manifest_err(format!(
            "plugin.toml:{} 重复的表 `[{}]`",
            table.lineno, table.name
        )));
    }
    tables.push(table);
    Ok(())
}

/// 去掉 `#` 注释（引号内的 `#` 不算），返回行首到注释之间的切片。
fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in line.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
        } else if ch == '#' {
            return &line[..index];
        }
    }
    line
}

/// 找到引号外的第一个分隔符。
fn find_separator(text: &str, separator: char) -> Option<usize> {
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in text.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
        } else if ch == separator {
            return Some(index);
        }
    }
    None
}

fn parse_key_value(line: &str, lineno: usize) -> Result<(String, RawValue), PluginError> {
    let Some(separator) = find_separator(line, '=') else {
        return Err(manifest_err(format!(
            "plugin.toml:{lineno} 行不是 `键 = 值`：{line}"
        )));
    };
    let key = parse_key(line[..separator].trim(), lineno)?;
    let value = parse_value(line[separator + 1..].trim(), lineno)?;
    Ok((key, value))
}

fn parse_key(text: &str, lineno: usize) -> Result<String, PluginError> {
    if text.is_empty() {
        return Err(manifest_err(format!("plugin.toml:{lineno} 缺键名")));
    }
    if text.starts_with('"') {
        let (key, rest) = parse_quoted(text, lineno)?;
        if rest.trim().is_empty() {
            Ok(key)
        } else {
            Err(manifest_err(format!(
                "plugin.toml:{lineno} 键名后有多余内容：{rest}"
            )))
        }
    } else if text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        Ok(text.to_string())
    } else {
        Err(manifest_err(format!(
            "plugin.toml:{lineno} 非法键名 `{text}`"
        )))
    }
}

/// 解析带引号的字符串，返回（解码后的值，剩余输入）。
fn parse_quoted(text: &str, lineno: usize) -> Result<(String, &str), PluginError> {
    let Some(rest) = text.strip_prefix('"') else {
        return Err(manifest_err(format!(
            "plugin.toml:{lineno} 期望字符串：{text}"
        )));
    };
    let mut value = String::new();
    let mut chars = rest.char_indices();
    while let Some((index, ch)) = chars.next() {
        match ch {
            '"' => return Ok((value, &rest[index + 1..])),
            '\\' => {
                let Some((_, escaped)) = chars.next() else {
                    return Err(manifest_err(format!(
                        "plugin.toml:{lineno} 字符串以反斜杠结尾"
                    )));
                };
                match escaped {
                    '"' => value.push('"'),
                    '\\' => value.push('\\'),
                    'n' => value.push('\n'),
                    't' => value.push('\t'),
                    other => {
                        return Err(manifest_err(format!(
                            "plugin.toml:{lineno} 不支持的转义 \\{other}"
                        )))
                    }
                }
            }
            other => value.push(other),
        }
    }
    Err(manifest_err(format!("plugin.toml:{lineno} 字符串未闭合")))
}

fn parse_value(text: &str, lineno: usize) -> Result<RawValue, PluginError> {
    if text.is_empty() {
        return Err(manifest_err(format!("plugin.toml:{lineno} 缺值")));
    }
    if text.starts_with('"') {
        let (value, rest) = parse_quoted(text, lineno)?;
        if rest.trim().is_empty() {
            Ok(RawValue::Str(value))
        } else {
            Err(manifest_err(format!(
                "plugin.toml:{lineno} 字符串后有多余内容：{rest}"
            )))
        }
    } else if text.starts_with('[') {
        parse_string_array(text, lineno)
    } else if text.starts_with('{') {
        parse_inline_map(text, lineno)
    } else {
        let value: i64 = text.parse().map_err(|_| {
            manifest_err(format!(
                "plugin.toml:{lineno} 无法解析的值 `{text}`\
                 （只支持字符串/整数/字符串数组/内联表）"
            ))
        })?;
        Ok(RawValue::Int(value))
    }
}

fn parse_string_array(text: &str, lineno: usize) -> Result<RawValue, PluginError> {
    let Some(mut rest) = text.strip_prefix('[') else {
        return Err(manifest_err(format!("plugin.toml:{lineno} 期望 `[`")));
    };
    let mut items = Vec::new();
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix(']') {
            rest = after;
            break;
        }
        if !rest.starts_with('"') {
            return Err(manifest_err(format!(
                "plugin.toml:{lineno} 数组元素只支持字符串：{rest}"
            )));
        }
        let (item, after_item) = parse_quoted(rest, lineno)?;
        items.push(item);
        rest = after_item.trim_start();
        if let Some(after) = rest.strip_prefix(',') {
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix(']') {
            rest = after;
            break;
        }
        return Err(manifest_err(format!(
            "plugin.toml:{lineno} 数组缺少 `,` 或 `]`：{rest}"
        )));
    }
    if rest.trim().is_empty() {
        Ok(RawValue::StrArray(items))
    } else {
        Err(manifest_err(format!(
            "plugin.toml:{lineno} 数组后有多余内容：{rest}"
        )))
    }
}

fn parse_inline_map(text: &str, lineno: usize) -> Result<RawValue, PluginError> {
    let Some(mut rest) = text.strip_prefix('{') else {
        return Err(manifest_err(format!("plugin.toml:{lineno} 期望 `{{`")));
    };
    let mut map = BTreeMap::new();
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix('}') {
            rest = after;
            break;
        }
        let (key, after_key) = if rest.starts_with('"') {
            parse_quoted(rest, lineno)?
        } else {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '=' || c == ',' || c == '}')
                .unwrap_or(rest.len());
            (rest[..end].to_string(), &rest[end..])
        };
        let after_key = after_key.trim_start();
        let Some(after_eq) = after_key.strip_prefix('=') else {
            return Err(manifest_err(format!(
                "plugin.toml:{lineno} 内联表缺 `=`：{after_key}"
            )));
        };
        let (value, after_value) = parse_quoted(after_eq.trim_start(), lineno)?;
        map.insert(key, value);
        rest = after_value.trim_start();
        if let Some(after) = rest.strip_prefix(',') {
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix('}') {
            rest = after;
            break;
        }
        return Err(manifest_err(format!(
            "plugin.toml:{lineno} 内联表缺少 `,` 或 `}}`：{rest}"
        )));
    }
    if rest.trim().is_empty() {
        Ok(RawValue::InlineMap(map))
    } else {
        Err(manifest_err(format!(
            "plugin.toml:{lineno} 内联表后有多余内容：{rest}"
        )))
    }
}

// ---------------------------------------------------------------- 形状辅助

fn manifest_err(detail: impl Into<String>) -> PluginError {
    PluginError::new(PluginErrorCode::ManifestInvalid, detail)
}

/// 十进制无前导零的 u32。
fn parse_component(text: &str, what: &str) -> Result<u32, PluginError> {
    if text.is_empty()
        || (text.len() > 1 && text.starts_with('0'))
        || !text.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(manifest_err(format!(
            "{what} 非法：`{text}`（要求十进制且无前导零）"
        )));
    }
    text.parse::<u32>()
        .map_err(|_| manifest_err(format!("{what} 越界：`{text}`")))
}

/// 入口必须是包内相对路径。
fn is_safe_entry(entry: &str) -> bool {
    !entry.is_empty()
        && !entry.starts_with('/')
        && !entry.contains('\\')
        && !entry.contains(':')
        && entry
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

/// 解析 `[ui]` 表（`plugin-ui-extension.md` §1.4）：三个可选字符串字段，**未知字段
/// 拒收整份 UI 段**（`MT-7001`，与 §2.1 的严格解析同一条纪律）。
fn parse_ui_section(table: &RawTable) -> Result<UiSection, PluginError> {
    const ALLOWED: [&str; 3] = ["menus", "toolbar", "themes"];
    if let Some((key, _)) = table
        .entries
        .iter()
        .find(|(key, _)| !ALLOWED.contains(&key.as_str()))
    {
        return Err(manifest_err(format!(
            "[ui] 未知字段 `{key}`（只允许 menus / toolbar / themes；\
             §1.4 未知字段拒收整份 UI 段）"
        )));
    }
    Ok(UiSection {
        menus: table.opt_str("menus", "[ui]")?.map(str::to_string),
        toolbar: table.opt_str("toolbar", "[ui]")?.map(str::to_string),
        themes: table.opt_str("themes", "[ui]")?.map(str::to_string),
    })
}

/// `[ui]` 段的三条路径逐条校验（`parse` 末尾与 [`PluginManifest::validate`] 都会走）。
fn validate_ui_section(ui: &UiSection) -> Result<(), PluginError> {
    for (key, path) in [
        ("menus", &ui.menus),
        ("toolbar", &ui.toolbar),
        ("themes", &ui.themes),
    ] {
        if let Some(path) = path {
            validate_ui_path(key, path)?;
        }
    }
    Ok(())
}

/// 单条 `[ui]` 路径：插件包内相对路径，且长度/字符集受控（§1.4 路径限制的第一道闸）。
fn validate_ui_path(key: &str, path: &str) -> Result<(), PluginError> {
    let invalid = path.is_empty()
        || path.chars().count() > MAX_UI_PATH_CHARS
        || path.chars().any(char::is_control)
        || !is_safe_entry(path);
    if invalid {
        return Err(manifest_err(format!(
            "[ui] {key} 路径 `{path}` 非法：必须是插件包内相对路径\
             （不许绝对路径 / `..` / 反斜杠 / 盘符），且非空、\
             不超过 {MAX_UI_PATH_CHARS} 字符、不含控制字符（§1.4）"
        )));
    }
    Ok(())
}

/// 64 位十六进制（sha256）。
fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}
