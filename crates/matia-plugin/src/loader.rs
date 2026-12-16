// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 插件包加载（第一阶段）：读 `plugin.toml` + `[ui]` 描述符，产出 [`PluginBundle`]。
//!
//! 规格：`docs/dev/plugin-spec.md` §7（包目录）/§9.2（manifest 校验）、
//! `docs/dev/plugin-ui-extension.md` §1.4（`[ui]` 段：menus/toolbar/themes 是相对
//! 插件包根的只读 JSON 路径）与 §2（严格校验）；决策：[`docs/adr/0022-plugin-ui-extension.md`]。
//!
//! # 分层（**不做的事**）
//!
//! - 本模块是 `matia-plugin` 的**加载胶水**：读写文件、路径安全、把 manifest 与
//!   presenter 的严格校验器接起来；描述符的**数据形状与逐字段规则**没有第二套实现，
//!   全部走 [`matia_presenter::ui_desc::parse_ui_contribution`]（T-V2 前置已落地）。
//! - **不启动 worker**：真实 Tier A/B 运行时是 [`crate::runtime`] 的端口层，本阶段不接。
//! - **不读 `entry`/wasm 产物**：只读 `plugin.toml` 与 `[ui]` 声明的三份 JSON。
//! - **H4 不变**：本模块的产物全是 own 的纯数据（`String`/枚举/`BTreeMap`），
//!   不含 `Tree`/`Node`/可写句柄/回调；插件拿不到宿主文档内存。
//!
//! # 安全边界（写死；对应 `plugin-ui-extension.md` §1.4 与 `plugin-security.md` §2.3）
//!
//! 1. **路径形状**：`[ui]` 路径在 manifest 层与 loader 层**各校验一次**（纵深防御）：
//!    非空、无绝对路径 / 盘符 / 反斜杠 / `..` / 空段、
//!    ≤ [`crate::manifest::MAX_UI_PATH_CHARS`] 字符。
//! 2. **符号链接逃逸**：读文件前对**解析后的真实路径**做 `canonicalize`，再检查
//!    `starts_with(包根)`——包内符号链接指向包外一律拒绝，绝不读到包外文件。
//! 3. **体积上限**：`plugin.toml` ≤ [`MAX_MANIFEST_BYTES`]；每份 UI 描述符
//!    ≤ [`MAX_UI_FILE_BYTES`]（= presenter 的 64 KiB 契约值），**按文件字节数**先查。
//! 4. **失败即 `Result::Err`，不 panic**：文件不存在/不可读、非 UTF-8、非法 JSON、
//!    未知字段/未知 token/未知命令、权限不足、超限——全部转成带**文件路径**与
//!    `MT-7xxx` 码的 [`PluginError`]。
//!
//! # 单条拒绝 vs 整份拒收
//!
//! presenter 的校验器按 `plugin-ui-extension.md` §2.1 规则 2 做**单条失败隔离**
//! （坏条目不进结果，但留在 `rejected` 里）。本加载器的口径：
//!
//! - 文件里**至少有一条**通过校验 → 保留通过的条目，把 `rejected` 原样带在
//!   [`UiContribution::rejected`] 里（detail 前缀文件路径，供宿主写结构化日志）；
//! - 文件**一条都没通过**（声明了文件却零贡献，或 schema 与 `[ui]` 键不匹配）→
//!   **整份文件拒收**并让加载失败：声明指向一个不产生贡献的文件，等价于清单写错。
//!
//! 为什么不做"单条被拒也继续用"：第一阶段没有运行期日志通道，安装期失败比
//! "用户看到一个少了按钮的菜单"更容易定位坏插件；第二阶段接线时若需要放宽，
//! 只改这里的错误分支，presenter 的类型与校验不需要动。
//!
//! # 零第三方依赖
//!
//! 只用 `std`（`fs`/`path`/`collections`），不引 `serde`/`toml`/`walkdir`。
use std::collections::BTreeSet;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use matia_presenter::plugin_cmds::PluginCommandTable;
use matia_presenter::ui_desc::{
    parse_ui_contribution, UiContribution, UiError, UiErrorCode, UiIssue, UiValidationContext,
    MAX_UI_DESCRIPTOR_BYTES,
};

use crate::error::{PluginError, PluginErrorCode};
use crate::manifest::{PluginManifest, UiSection};
use crate::permission::Permission;

/// `plugin.toml` 的字节上限：**64 KiB**。
///
/// `plugin-spec.md` §9.2 只规定字段与校验规则，**没有给清单体积数字**；本实现取与
/// UI 描述符同量级的保守上限（正常清单 < 4 KiB），防止病态文件在加载期占住内存。
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;

/// 单份 UI 描述符的字节上限：**64 KiB**（`plugin-ui-extension.md` §1.4/§2.3）。
///
/// 与 presenter [`MAX_UI_DESCRIPTOR_BYTES`] 是**同一个契约值**（这里直接取它，
/// 不写第二份数字）；超限按 spec §2.5 的 `MT-7025 ui_descriptor_too_large` 语义报错。
pub const MAX_UI_FILE_BYTES: usize = MAX_UI_DESCRIPTOR_BYTES;

/// 一个通过校验的插件包：清单 + 命令表 + UI 贡献（全部是 own 纯数据；H4）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginBundle {
    /// 解析并跨字段校验过的 `plugin.toml`
    pub manifest: PluginManifest,
    /// 清单 `[[commands]]` 的注册结果（ID 已带 `plugin.<plugin_id>.` 前缀）。
    ///
    /// 与 UI 校验共用同一张表：菜单/工具栏的 `command` 只能引用这里或宿主内置命令。
    pub commands: PluginCommandTable,
    /// `[ui]` 三份描述符的校验结果；未声明 `[ui]` 时是[`UiContribution::default`]（空贡献）。
    pub ui: UiContributions,
}

/// UI 贡献的聚合类型：**原样**复用 presenter 的 [`UiContribution`]。
///
/// 加载器只把三份文件里通过校验的条目并进同一个值，不复制/不改写 presenter 的
/// 类型——`plugin-spec.md` §8.3「一份描述符，两个渲染器」要求壳层直接吃 presenter 类型，
/// 中间再套一层只会让 egui / ArkTS 两端各多一次转换。
pub type UiContributions = UiContribution;

/// `[ui]` 的三个键（也决定该文件期望的 JSON schema）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UiFileRole {
    /// `menus = "…"`：期望 `matia.ui/1`
    Menus,
    /// `toolbar = "…"`：期望 `matia.ui/1`
    Toolbar,
    /// `themes = "…"`：期望 `matia.theme/1`
    Themes,
}

impl UiFileRole {
    /// `plugin.toml` 里的键名（错误文案用）。
    fn key(self) -> &'static str {
        match self {
            Self::Menus => "menus",
            Self::Toolbar => "toolbar",
            Self::Themes => "themes",
        }
    }

    /// 该角色期望的 JSON schema 名（错误文案用）。
    fn expected_schema(self) -> &'static str {
        match self {
            Self::Menus | Self::Toolbar => "matia.ui/1",
            Self::Themes => "matia.theme/1",
        }
    }
}

impl PluginBundle {
    /// 加载一个插件包目录（`root` 是插件包根，内含 `plugin.toml`）。
    ///
    /// 读哪些文件：`<root>/plugin.toml` + manifest `[ui]` 声明的三份 JSON
    /// （`menus`/`toolbar`/`themes`）。**不读入口代码/wasm 产物**（真实运行时的加载
    /// 属于后续任务的运行时端口层）。
    ///
    /// 错误（全部 `Result::Err`，不 panic；detail 带文件路径与 `MT-7xxx` 码）：
    ///
    /// - 包根/`plugin.toml`/`[ui]` 文件不存在或不可读 → `MT-7001`；
    /// - `[ui]` 路径逃逸（绝对路径/`..`/符号链接出包）→ `MT-7001`；
    /// - manifest / UI 描述符超过体积上限 → `MT-7001` / `MT-7025`（见 detail）；
    /// - 非 UTF-8、非法 JSON、未知字段/未知 token/未知命令 → `MT-7001`；
    /// - 声明了 `menus`/`toolbar` 却没有 `ui.menu` 权限 → `MT-7003`。
    pub fn load(root: &Path) -> Result<Self, PluginError> {
        let root = canonical_root(root)?;
        let manifest_text =
            read_package_text(&root, "plugin.toml", MAX_MANIFEST_BYTES, FileKind::Manifest)?;
        let manifest = PluginManifest::parse(&manifest_text)?;
        let mut commands = PluginCommandTable::new();
        commands.register_all(&manifest.commands).map_err(|error| {
            PluginError::new(
                PluginErrorCode::ManifestInvalid,
                format!("`plugin.toml`：[[commands]] 注册失败：{error}"),
            )
        })?;

        let mut ui = UiContribution::default();
        if let Some(section) = &manifest.ui {
            collect_ui_contributions(&root, section, &manifest, &commands, &mut ui)?;
        }
        Ok(Self {
            manifest,
            commands,
            ui,
        })
    }
}

// ------------------------------------------------------------------ 路径与读取

/// 文件类别（只影响超限错误的编号/文案）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileKind {
    /// `plugin.toml`（`MT-7001`）
    Manifest,
    /// UI 描述符（`MT-7025`）
    UiDescriptor,
    /// 桌面 CPython 入口源码（`MT-7001`）。
    PythonSource,
}

pub(crate) fn read_python_source(root: &Path, relative: &str) -> Result<String, PluginError> {
    read_package_text(
        &canonical_root(root)?,
        relative,
        64 * 1024,
        FileKind::PythonSource,
    )
}

/// 把包根解析成真实路径；包根不存在 → `MT-7001`（带路径）。
fn canonical_root(root: &Path) -> Result<PathBuf, PluginError> {
    fs::canonicalize(root)
        .map_err(|error| io_error("插件包根", &root.display().to_string(), &error))
}

/// 读一份包内文本文件：形状校验 → canonicalize（拒符号链接逃逸）→ 体积上限 → UTF-8。
fn read_package_text(
    root: &Path,
    relative: &str,
    limit: usize,
    kind: FileKind,
) -> Result<String, PluginError> {
    let resolved = resolve_in_package(root, relative)?;
    let metadata = fs::metadata(&resolved).map_err(|error| io_error("文件", relative, &error))?;
    if !metadata.is_file() {
        return Err(PluginError::new(
            PluginErrorCode::ManifestInvalid,
            "包成员不是普通文件",
        ));
    }
    if metadata.len() > limit as u64 {
        return Err(too_large_error(relative, metadata.len(), limit, kind));
    }
    let mut bytes = Vec::new();
    fs::File::open(&resolved)
        .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|error| io_error("文件", relative, &error))?;
    // 纵深防御：metadata 与 read 之间文件可能被替换（TOCTOU），按实际读到的字节数再查一次。
    if bytes.len() > limit {
        return Err(too_large_error(relative, bytes.len() as u64, limit, kind));
    }
    String::from_utf8(bytes).map_err(|_| {
        PluginError::new(
            PluginErrorCode::ManifestInvalid,
            format!("`{relative}` 不是合法 UTF-8 文本（MT-7001 插件包加载失败）"),
        )
    })
}

/// 把包内相对路径解析成真实路径，并保证**仍在包根内**。
///
/// 路径形状在这里再查一次（manifest 层已查过一次，这是纵深防御）；随后
/// `canonicalize` 会展开符号链接——凡是跑出包根的都会被 `starts_with(root)` 拒绝。
fn resolve_in_package(root: &Path, relative: &str) -> Result<PathBuf, PluginError> {
    if !is_safe_relative_path(relative) {
        return Err(PluginError::new(
            PluginErrorCode::ManifestInvalid,
            format!(
                "路径 `{relative}` 非法：必须是插件包内相对路径\
                 （不许绝对路径 / `..` / 反斜杠 / 盘符；§1.4）"
            ),
        ));
    }
    let candidate = root.join(relative);
    let resolved = fs::canonicalize(&candidate).map_err(|error| match error.kind() {
        ErrorKind::NotFound => PluginError::new(
            PluginErrorCode::ManifestInvalid,
            format!("文件 `{relative}` 不存在（MT-7001 插件包加载失败）"),
        ),
        _ => io_error("文件", relative, &error),
    })?;
    if !resolved.starts_with(root) {
        return Err(PluginError::new(
            PluginErrorCode::ManifestInvalid,
            format!(
                "路径 `{relative}` 逃逸出插件包根（解析到 `{}`；符号链接不得出包，§1.4）",
                resolved.display()
            ),
        ));
    }
    Ok(resolved)
}

/// 包内相对路径形状（与 `manifest::is_safe_entry` 同一套判据 + 控制字符检查）。
fn is_safe_relative_path(relative: &str) -> bool {
    !relative.is_empty()
        && !relative.starts_with('/')
        && !relative.contains('\\')
        && !relative.contains(':')
        && !relative.chars().any(char::is_control)
        && relative
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

/// I/O 失败 → `MT-7001`（detail 带对象/路径与原始错误）。
fn io_error(what: &str, path: &str, error: &std::io::Error) -> PluginError {
    PluginError::new(
        PluginErrorCode::ManifestInvalid,
        format!("{what} `{path}` 不可读：{error}（MT-7001 插件包加载失败）"),
    )
}

/// 体积超限 → manifest 用 `MT-7001`，UI 描述符用 spec 的 `MT-7025` 文案。
fn too_large_error(relative: &str, actual: u64, limit: usize, kind: FileKind) -> PluginError {
    match kind {
        FileKind::PythonSource => PluginError::new(
            PluginErrorCode::ManifestInvalid,
            format!("入口 `{relative}` 大小 {actual} 字节 > {limit} 字节上限"),
        ),
        FileKind::Manifest => PluginError::new(
            PluginErrorCode::ManifestInvalid,
            format!("`{relative}` 大小 {actual} 字节 > {limit} 字节上限（MT-7001 清单超限）"),
        ),
        FileKind::UiDescriptor => PluginError::new(
            PluginErrorCode::ManifestInvalid,
            format!(
                "UI 描述符 `{relative}` 大小 {actual} 字节 > {limit} 字节上限\
                 （MT-7025 ui_descriptor_too_large；§1.4/§2.3）"
            ),
        ),
    }
}

// ------------------------------------------------------------------ UI 贡献收集

/// 读 `[ui]` 声明的三份文件、校验并聚合进 `ui`。
///
/// 读取顺序固定为 `menus → toolbar → themes`（确定性，STD-T02）；`None` 的键不读文件。
fn collect_ui_contributions(
    root: &Path,
    section: &UiSection,
    manifest: &PluginManifest,
    commands: &PluginCommandTable,
    ui: &mut UiContribution,
) -> Result<(), PluginError> {
    // 授权口径（`plugin-ui-extension.md` §3.2/§3.3）：`ui.menu` 覆盖菜单/工具栏；
    // 主题随安装授权、不依赖 `ui.menu`——presenter 的 theme schema 不看该标志。
    let context = UiValidationContext::new(manifest.id.as_str())
        .with_ui_menu_granted(manifest.permissions.contains(Permission::UiMenu))
        .with_plugin_commands(commands);
    let declared = [
        (UiFileRole::Menus, &section.menus),
        (UiFileRole::Toolbar, &section.toolbar),
        (UiFileRole::Themes, &section.themes),
    ];
    // menu/toolbar 的 id 共享一个命名空间（§1.1/§1.2）；跨文件也必须全局唯一。
    let mut seen_item_ids = BTreeSet::new();
    let mut seen_theme_ids = BTreeSet::new();

    for (role, relative) in declared {
        let Some(relative) = relative else {
            continue;
        };
        let text = read_package_text(root, relative, MAX_UI_FILE_BYTES, FileKind::UiDescriptor)?;
        let parsed = parse_ui_contribution(&text, &context)
            .map_err(|error| map_ui_error(relative, &error))?;
        let UiContribution {
            menus,
            toolbar,
            themes,
            rejected,
        } = parsed;

        match role {
            UiFileRole::Themes => {
                if !menus.is_empty() || !toolbar.is_empty() {
                    return Err(role_mismatch_error(relative, role));
                }
                if themes.is_empty() {
                    return Err(empty_contribution_error(relative, role, &rejected));
                }
                for theme in themes {
                    check_unique(&mut seen_theme_ids, &theme.id, relative, "主题")?;
                    ui.themes.push(theme);
                }
            }
            UiFileRole::Menus | UiFileRole::Toolbar => {
                if !themes.is_empty() {
                    return Err(role_mismatch_error(relative, role));
                }
                if menus.is_empty() && toolbar.is_empty() {
                    return Err(empty_contribution_error(relative, role, &rejected));
                }
                for menu in menus {
                    check_unique(&mut seen_item_ids, &menu.id, relative, "菜单/工具栏")?;
                    ui.menus.push(menu);
                }
                for button in toolbar {
                    check_unique(&mut seen_item_ids, &button.id, relative, "菜单/工具栏")?;
                    ui.toolbar.push(button);
                }
            }
        }

        // 至少一条通过校验的文件：把单条拒绝原样带出去（§2.1 规则 2 的失败隔离），
        // detail 前缀文件路径，宿主可直接写结构化日志。
        for mut issue in rejected {
            issue.detail = format!("{relative}: {}", issue.detail);
            ui.rejected.push(issue);
        }
    }
    Ok(())
}

/// presenter 的整份拒收错误 → 带文件路径与本 crate 错误码的 [`PluginError`]。
///
/// `MT-7001`/`MT-7003` 直接映射；`MT-7025` 在 [`PluginErrorCode`] 里还没有对应变体
/// （本任务的写域不含 `error.rs`），统一用 `MT-7001` 承载、detail 里保留 presenter 的
/// `MT-7025` 原文——加载器自己的 64 KiB 闸门会先触发，这条分支是纵深防御。
fn map_ui_error(relative: &str, error: &UiError) -> PluginError {
    let code = match error.code {
        UiErrorCode::DescriptorInvalid | UiErrorCode::DescriptorTooLarge => {
            PluginErrorCode::ManifestInvalid
        }
        UiErrorCode::PermissionDenied => PluginErrorCode::PermissionDenied,
    };
    PluginError::new(code, format!("`{relative}`：{error}"))
}

/// `[ui]` 键与文件实际 schema 不匹配（例如 `themes` 指向 `matia.ui/1`）。
fn role_mismatch_error(relative: &str, role: UiFileRole) -> PluginError {
    PluginError::new(
        PluginErrorCode::ManifestInvalid,
        format!(
            "`{relative}`：`[ui] {}` 声明的文件不是 {}（§1.4；一个键只收对应 schema 的描述符）",
            role.key(),
            role.expected_schema()
        ),
    )
}

/// 声明了文件但一条贡献都没通过校验 → 整份拒收（避免"清单指向空/坏文件"悄悄生效）。
fn empty_contribution_error(relative: &str, role: UiFileRole, rejected: &[UiIssue]) -> PluginError {
    let first = rejected
        .first()
        .map(|issue| format!("；首条原因 {}：{}", issue.code.as_str(), issue.detail))
        .unwrap_or_default();
    PluginError::new(
        PluginErrorCode::ManifestInvalid,
        format!(
            "`{relative}`：`[ui] {}` 声明的文件没有产生任何 {} 贡献{first}\
             （整份拒收，MT-7001）",
            role.key(),
            role.expected_schema()
        ),
    )
}

/// 跨文件 id 唯一性（presenter 只在单个文件内查重）。
fn check_unique(
    seen: &mut BTreeSet<String>,
    id: &str,
    relative: &str,
    kind: &str,
) -> Result<(), PluginError> {
    if seen.insert(id.to_string()) {
        Ok(())
    } else {
        Err(PluginError::new(
            PluginErrorCode::ManifestInvalid,
            format!("`{relative}`：{kind} id `{id}` 与前面 UI 文件里的条目重复（id 跨文件必须全局唯一；§1.1）"),
        ))
    }
}
