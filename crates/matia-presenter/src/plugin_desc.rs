//! 插件命令 / UI 描述符（R-09：从 `matia-plugin` 下沉到 presenter）。
//!
//! 为什么住在 presenter，而不是插件运行时 crate：
//!
//! - 依赖方向（ADR-0006 / ADR-0019）：`matia-plugin → {core, presenter}`，
//!   **presenter 不得依赖 `matia-plugin`**——否则 CLI / FFI 会被迫背 Python 运行时；
//! - `plugin-spec.md` §8.3「一份描述符，两个渲染器」：egui 壳与 ArkTS 壳消费**同一份数据**，
//!   所以数据形状必须住在双方都能依赖的 presenter 里，而不是住在插件引擎里；
//! - `plugin-spec.md` §8.1 / §9.2：命令与面板的声明是**数据**（`[[commands]]` / `[ui.panel]`），
//!   本模块给出宿主与壳层共用的 Rust 形状。
//!
//! 本模块只做**形状与形状校验**，不做注册（注册见 [`crate::plugin_cmds::PluginCommandTable`]），
//! 也不做 `when` 语法解析（见 [`crate::plugin_cmds::parse_when`]）。
use std::collections::BTreeMap;
use std::fmt;

/// 插件命令 ID 的固定前缀（`plugin.<plugin_id>.<name>`，T-064 的命名空间）。
pub const PLUGIN_COMMAND_PREFIX: &str = "plugin.";

/// 插件 id 形状：`^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)+$`（反向域名）。
///
/// 与 `plugin.toml` 的 `[plugin] id` 同一规则（`plugin-spec.md` §9.2）；
/// `matia-plugin` 的 `PluginId::parse` 是清单侧的唯一入口，这里保留一份形状判定
/// 是为了让 presenter 能独立校验「宿主传来的描述符」，不需要反向依赖插件 crate。
fn is_valid_plugin_id(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut segments = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        if segments > 0 {
            if bytes[index] != b'.' {
                return false;
            }
            index += 1;
        }
        if index >= bytes.len() || !bytes[index].is_ascii_lowercase() {
            return false;
        }
        index += 1;
        while index < bytes.len()
            && (bytes[index].is_ascii_lowercase()
                || bytes[index].is_ascii_digit()
                || bytes[index] == b'_')
        {
            index += 1;
        }
        segments += 1;
    }
    segments >= 2
}

/// 命令名形状：`[a-z][a-z0-9_.-]{0,47}`（拼进完整 ID 后仍要满足 T-064 的 ID 形状）。
fn is_valid_command_name(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > 48 {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes.iter().all(|byte| is_command_name_byte(*byte))
}

fn is_command_name_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'.' | b'-')
}

/// 完整命令 ID 形状：`^plugin\.[a-z][a-z0-9_]{1,31}\.[a-z][a-z0-9_.-]{0,47}$`（T-064）。
///
/// 注意：正则的第一段只允许**单个**反向域名的首段（2..=32 字符），
/// 完整的反向域名（含点号）由后面的 name 段一并容纳——这是 T-064 的工作拆分里
/// 给定的机检形状，本实现逐字符等价（见 `test_plugin_command_id_prefixed`）。
fn is_valid_command_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix(PLUGIN_COMMAND_PREFIX) else {
        return false;
    };
    let bytes = rest.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_lowercase() {
        return false;
    }
    let mut index = 1usize;
    while index < bytes.len()
        && (bytes[index].is_ascii_lowercase()
            || bytes[index].is_ascii_digit()
            || bytes[index] == b'_')
    {
        index += 1;
    }
    // 正则首段 `[a-z][a-z0-9_]{1,31}`：总长 2..=32。
    if !(2..=32).contains(&index) {
        return false;
    }
    if index >= bytes.len() || bytes[index] != b'.' {
        return false;
    }
    index += 1;
    let name = &bytes[index..];
    if name.is_empty() || name.len() > 48 || !name[0].is_ascii_lowercase() {
        return false;
    }
    name.iter().all(|byte| is_command_name_byte(*byte))
}

/// 描述符形状错误（`plugin_id` / 命令名 / 完整 ID）。
///
/// `when` 谓词的**语法**错误不在本类型里，见 [`crate::plugin_cmds::WhenError`]。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginDescError {
    /// `plugin_id` 不是反向域名形状（`^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)+$`）
    PluginIdShape {
        /// 非法的插件 id
        plugin_id: String,
    },
    /// 命令名不是 `[a-z][a-z0-9_.-]{0,47}` 形状
    CommandNameShape {
        /// 非法的命令名
        name: String,
    },
    /// 拼出的完整命令 ID 不满足 T-064 的 ID 形状
    CommandIdShape {
        /// 拼出的完整命令 ID
        id: String,
    },
}

impl fmt::Display for PluginDescError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PluginDescError::PluginIdShape { plugin_id } => write!(
                f,
                "plugin_id `{plugin_id}` 不是反向域名形状（^[a-z][a-z0-9_]*(\\.[a-z][a-z0-9_]*)+$）"
            ),
            PluginDescError::CommandNameShape { name } => {
                write!(f, "命令名 `{name}` 不合法（要求 [a-z][a-z0-9_.-]{{0,47}}）")
            }
            PluginDescError::CommandIdShape { id } => write!(
                f,
                "命令 ID `{id}` 不合法（要求 \
                 ^plugin\\.[a-z][a-z0-9_]{{1,31}}\\.[a-z][a-z0-9_.-]{{0,47}}$）"
            ),
        }
    }
}

impl std::error::Error for PluginDescError {}

/// `[[commands]]` 的一项（`plugin-spec.md` §9.2 / §8.1）+ 归属的插件 id。
///
/// 字段与清单一一对应；`title` 是**数据**（locale → 文案，`"*"` 为回落），
/// 不是构建期的 i18n key——插件文案不进 `matia-i18n` 的键集合（§8.5）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCommandDecl {
    /// 归属插件 id（反向域名；命令 ID 的前缀来源）
    pub plugin_id: String,
    /// 命令名（`plugin.<plugin_id>.<name>` 的 `<name>` 段）
    pub name: String,
    /// 标题：locale → 文案；`"*"` 是回落的最后一级（缺 en 与 `"*"` 时安装告警）
    pub title: BTreeMap<String, String>,
    /// 归到内置分组（菜单位置）或 `None` = 自己的子菜单
    pub group: Option<String>,
    /// 图标名（白名单校验在 UI 渲染侧）
    pub icon: Option<String>,
    /// 快捷键（`"CmdOrCtrl+Alt+R"` 形式；冲突时插件让路）
    pub shortcut: Option<String>,
    /// 可用性条件：**只允许声明式谓词**（语法见 [`crate::plugin_cmds::parse_when`]）
    pub when: Option<String>,
}

impl PluginCommandDecl {
    /// 拼出并校验完整命令 ID（`plugin.<plugin_id>.<name>`，T-064 形状）。
    ///
    /// 校验顺序：`plugin_id` 形状 → 命令名形状 → 拼出的完整 ID 形状。
    /// 非法返回 [`PluginDescError`]，**不 panic**。
    pub fn command_id(&self) -> Result<String, PluginDescError> {
        if !is_valid_plugin_id(&self.plugin_id) {
            return Err(PluginDescError::PluginIdShape {
                plugin_id: self.plugin_id.clone(),
            });
        }
        if !is_valid_command_name(&self.name) {
            return Err(PluginDescError::CommandNameShape {
                name: self.name.clone(),
            });
        }
        let id = format!("{PLUGIN_COMMAND_PREFIX}{}.{}", self.plugin_id, self.name);
        if !is_valid_command_id(&id) {
            return Err(PluginDescError::CommandIdShape { id });
        }
        Ok(id)
    }
}

/// `plugin.toml` 的 `[ui.panel]`（`plugin-spec.md` §9.2）。
///
/// 为什么也住在 presenter：§8.3 要求 egui 与 ArkTS 消费**同一份描述符**；
/// 面板是声明式数据（§8.2），不是插件代码。`side` 由渲染器解释——规格只给了
/// `"right"` 一例，没有枚举，所以这里保留字符串而不是自造枚举。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginPanelDecl {
    /// 归属插件 id
    pub plugin_id: String,
    /// 面板 id（§8.2 的 `panel.id` 由它决定）
    pub id: String,
    /// 停靠边（规格示例为 `"right"`；渲染器自行映射）
    pub side: String,
    /// 面板标题：locale → 文案（回落规则同命令标题）
    pub title: BTreeMap<String, String>,
    /// 同一停靠边内的排序（小的靠前）
    pub order: u32,
}
