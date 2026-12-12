// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 插件 UI 描述符（声明式 v1）：类型 + **严格校验器** + 主题合并。
//!
//! 规格：`docs/dev/plugin-ui-extension.md` §1（数据形状）、§2（校验规则）、§3（权限语义）、
//! §4（宿主渲染规则的前置数据）；决策：[`docs/adr/0022-plugin-ui-extension.md`]（声明式优先、
//! 宿主渲染、H4 边界、主题不新增权限）。
//!
//! # 本模块的边界（第一阶段：纯 presenter，不接运行时/不接桌面渲染）
//!
//! - **只有纯数据**：`MenuItem` / `ToolbarButton` / `ThemeContribution` 都是 own 值
//!   （`String` / 枚举 / `BTreeMap`），**不含任何 `Tree` / `Node` / 可写句柄 / 函数指针**，
//!   不引用 `matia-plugin`（依赖方向 `matia-plugin → presenter`，ADR-0006 / ADR-0019）。
//! - **不做 manifest 解析**：`plugin.toml` 的 `[ui]` 段（文件名 + 相对路径校验）属于
//!   `crates/matia-plugin` 的 owner；本模块只收**已读进内存的 UTF-8 描述符文本**。
//! - **不做渲染**：egui / ArkTS 渲染器与排序规则（§4.2）不在这里；这里只保证
//!   "同一份 JSON 得到同一份类型化数据"。
//! - **不做权限存储**：调用方把"该插件是否已获 `ui.menu` 授权"作为
//!   [`UiValidationContext::ui_menu_granted`] 传进来；本模块只按 §3.2 拒收，不保存授权状态。
//!
//! # 严格解析（§2.1 三条总则的落地口径）
//!
//! - **未知字段**：出现在描述符顶层 → 整份拒收（`MT-7001`）；出现在单条贡献里 →
//!   只拒该条（`MT-7001`），其它条目仍然生效（§2.1 规则 2 的"单条"粒度）；
//! - **未知 token / 非法颜色 / 未知 icon / 未知命令 id / 未知锚点 / 未知 `when` 形式** →
//!   拒该条贡献（`MT-7001`，必要时 `MT-7025` 用于超限）；
//! - **schema 错、非 JSON、超 64 KiB、菜单/工具栏/主题条数超限** → 整份拒收
//!   （`MT-7001` / `MT-7025`）；无 `ui.menu` 授权 → 整份 `menus`/`toolbar` 拒收（`MT-7003`）。
//!
//! 错误码**不新增 `matia_core::error::Code` 变体**（presenter 不定义 core 之外的全局码表）：
//! [`UiErrorCode`] 按 `plugin-ui-extension.md` §2.5 的编号写成 `u32` 判别值 + `"MT-xxxx"`
//! 字符串，风格与 T-066 的 `plugin_api::PluginApiError` 一致。编号依据见 [`UiErrorCode`]。
//!
//! # `when` 谓词：复用 T-064 的解析器，**没有第二套实现**
//!
//! [`parse_ui_when`] 直接调用 [`crate::plugin_cmds::parse_when`]（T-064 的声明式解析器），
//! 语义错误 [`UiWhenError::Syntax`] 里**原样携带**同一个 [`WhenError`]（含字节偏移）；
//! 本模块只在解析成功之后再加一道 §2.2 的"v1 只允许 3 种单谓词"限制
//! （`selection.kind == "…"` / `doc.has_kind("…")` / `export.format == "…"`）。
//! 判据：`tests/plugin_ui_desc.rs::test_ui_when_reuses_plugin_desc_parser`。
//!
//! # 没有 serde：手写最小 JSON 子集解析
//!
//! presenter 今天只依赖 `matia-core`（无 `serde` / `serde_json`），本任务**不引新依赖**。
//! 因此本模块自带一个最小 JSON 解析器（对象/数组/字符串/整数/布尔/null），规则：
//!
//! - 只接受**整数**数字（顺序字段一律整数；浮点数字面量 → 拒）；
//! - 字符串只接受合法转义（`\" \\ \/ \b \f \n \r \t \uXXXX`，含代理对），拒绝原始控制字符；
//! - **重复对象键 → 拒**（"严格解析"的推论：重复键没有确定语义）；
//! - 嵌套深度 ≤ [`MAX_JSON_DEPTH`]（病态输入不递归爆栈）。
//!
//! 取舍记录：这是"描述符文件的 JSON 子集"，不是通用 JSON 库；manifest 的文件读取、
//! UTF-8 校验与 64 KiB 文件大小上限的**第一道检查**留给 `matia-plugin`（见 §1.4），
//! 本模块收到 `&str` 后仍会按字节数再查一次上限（纵深防御）。
#![deny(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::commands;
use crate::plugin_cmds::{
    parse_when, PluginCommandTable, WhenCompareOp, WhenError, WhenExpr, WhenValue,
};

// ─────────────────────────────────────────────────────────────────────────────
// §2.3 长度与数量上限（常量即契约；测试逐项钉住）
// ─────────────────────────────────────────────────────────────────────────────

/// 单份 UI 描述符的字节上限：**64 KiB**（`plugin-ui-extension.md` §2.3 / §1.4；超限 `MT-7025`）。
///
/// 复用 `plugin-spec.md` §8.2 面板描述符的同一上限；两份上限必须一致。
pub const MAX_UI_DESCRIPTOR_BYTES: usize = 64 * 1024;

/// 每个插件的菜单项上限：**20**（§2.3；超限整份拒收 `MT-7025`）。
pub const MAX_UI_MENU_ITEMS: usize = 20;

/// 每个插件的工具栏按钮上限：**12**（§2.3；超限整份拒收 `MT-7025`）。
pub const MAX_UI_TOOLBAR_BUTTONS: usize = 12;

/// 每个插件的主题上限：**4 套**（§2.3；超限整份拒收 `MT-7025`）。
pub const MAX_UI_THEMES: usize = 4;

/// 菜单项/工具栏按钮的 `title` 每个 locale 文案上限：**64 个字符**（Unicode 标量计数，§2.3）。
pub const MAX_UI_TITLE_CHARS: usize = 64;

/// 主题 `name` 每个 locale 文案上限：**40 个字符**（Unicode 标量计数，§2.3）。
pub const MAX_UI_THEME_NAME_CHARS: usize = 40;

/// `when` 谓词上限：**256 字节**（§2.3；比 T-064 解析器自身的 1024 字节更严）。
pub const MAX_UI_WHEN_BYTES: usize = 256;

/// `icon` 名字上限：**32 个字符**（§2.3；且必须命中 [`UI_ICON_WHITELIST`]）。
pub const MAX_UI_ICON_NAME_CHARS: usize = 32;

/// 菜单项/工具栏按钮 `order` 的最小值：**-1000**（§1.1）。
pub const UI_ORDER_MIN: i32 = -1000;

/// `order` 的最大值：**1000**（§1.1）。
pub const UI_ORDER_MAX: i32 = 1000;

/// `order` 的缺省值：**100**（§1.1）。
pub const UI_ORDER_DEFAULT: i32 = 100;

/// 主题 token 个数：**12**（§1.3 的 v1 全集；改名字要同步 `shell-ui-spec.md` §1.1）。
pub const THEME_TOKEN_COUNT: usize = 12;

/// JSON 嵌套深度上限（本模块的最小解析器的防爆栈保护；合法描述符远小于它）。
pub const MAX_JSON_DEPTH: usize = 64;

/// 12 个主题 token 的**名字**（顺序与 `plugin-ui-extension.md` §1.3 的表一致）。
///
/// 这是"与 desktop `ui_theme::ThemeTokens::TOKEN_NAMES` 逐字一致"这条契约的机器可读副本：
/// 两边都从同一张表派生，插件的 JSON 主题才能按名字覆盖内置主题。
/// 判据：`tests/plugin_ui_desc.rs::test_ui_theme_token_whitelist`（逐名字等式）。
pub const THEME_TOKEN_NAMES: [&str; THEME_TOKEN_COUNT] = [
    "ui.bg.window",
    "ui.bg.panel",
    "ui.bg.canvas",
    "ui.fg.primary",
    "ui.fg.secondary",
    "ui.fg.disabled",
    "ui.accent",
    "ui.selection",
    "ui.border",
    "ui.focus",
    "ui.caret",
    "ui.status",
];

/// v1 的内置 icon 白名单（§2.4 的"建议首批 12 个"；**最终名单由桌面壳 UI 线定稿**）。
///
/// `icon` 是**内置图标表的名字**，不是路径/URL/data URI/emoji 拼接；白名单外的名字一律拒
/// （`MT-7001`）。插件不允许自带位图/矢量图标（外部资源 = 新权限面，§7）。
pub const UI_ICON_WHITELIST: [&str; 12] = [
    "wrench",
    "numbering",
    "table",
    "book",
    "check",
    "export",
    "list",
    "tag",
    "link",
    "theme",
    "run",
    "info",
];

// ─────────────────────────────────────────────────────────────────────────────
// 12 个主题 token（枚举 = 唯一真源；名字与 desktop 逐字一致）
// ─────────────────────────────────────────────────────────────────────────────

/// 12 个语义色 token 之一（`plugin-ui-extension.md` §1.3）。
///
/// 枚举是**类型的唯一真源**：`ThemeContribution::tokens` 的键只能是这 12 个之一，
/// 未知 token 名在解析层就被拒（`MT-7001`），不存在"拼错名字悄悄不生效"的情况。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ThemeTokenName {
    /// `ui.bg.window`：窗口底色
    BgWindow,
    /// `ui.bg.panel`：面板/侧栏底色
    BgPanel,
    /// `ui.bg.canvas`：画布（纸张周围）底色（纸张本身仍由引擎渲染）
    BgCanvas,
    /// `ui.fg.primary`：主文字（界面文案，不是正文）
    FgPrimary,
    /// `ui.fg.secondary`：次要文字（时间/计数）
    FgSecondary,
    /// `ui.fg.disabled`：禁用态文字
    FgDisabled,
    /// `ui.accent`：强调色（品牌色；D-20 的光标 2px 品牌色从这里取）
    Accent,
    /// `ui.selection`：选区底色（含 alpha）
    Selection,
    /// `ui.border`：分隔线/边框
    Border,
    /// `ui.focus`：焦点环
    Focus,
    /// `ui.caret`：光标颜色（默认 = `ui.accent`）
    Caret,
    /// `ui.status`：状态栏文字/提示
    Status,
}

impl ThemeTokenName {
    /// 12 个 token 的枚举全集，顺序与 [`THEME_TOKEN_NAMES`] 一致。
    pub const ALL: [Self; THEME_TOKEN_COUNT] = [
        Self::BgWindow,
        Self::BgPanel,
        Self::BgCanvas,
        Self::FgPrimary,
        Self::FgSecondary,
        Self::FgDisabled,
        Self::Accent,
        Self::Selection,
        Self::Border,
        Self::Focus,
        Self::Caret,
        Self::Status,
    ];

    /// spec 里的**逐字名字**（`"ui.bg.window"` 等）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BgWindow => "ui.bg.window",
            Self::BgPanel => "ui.bg.panel",
            Self::BgCanvas => "ui.bg.canvas",
            Self::FgPrimary => "ui.fg.primary",
            Self::FgSecondary => "ui.fg.secondary",
            Self::FgDisabled => "ui.fg.disabled",
            Self::Accent => "ui.accent",
            Self::Selection => "ui.selection",
            Self::Border => "ui.border",
            Self::Focus => "ui.focus",
            Self::Caret => "ui.caret",
            Self::Status => "ui.status",
        }
    }

    /// 名字 → 枚举；未知名字返回 `None`（调用方按"未知 token 拒该套"处理）。
    fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|token| token.as_str() == name)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 颜色：Rgba（sRGB hex，§1.3）
// ─────────────────────────────────────────────────────────────────────────────

/// sRGB 颜色（8 位/通道，alpha 缺省为不透明）。
///
/// 只从 `#RGB` / `#RRGGBB` / `#RRGGBBAA` 三种十六进制形式解析（大小写均可）；
/// `red` / `#12` / `rgb(…)` / `#RGBA` 一律拒（§1.3 / `shell-ui-spec.md` §1.1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgba {
    /// 红通道
    pub r: u8,
    /// 绿通道
    pub g: u8,
    /// 蓝通道
    pub b: u8,
    /// alpha 通道（`#RGB` / `#RRGGBB` 形式缺省为 `255`）
    pub a: u8,
}

impl Rgba {
    /// 解析 `#RGB` / `#RRGGBB` / `#RRGGBBAA`（大小写均可）；非法返回 `None`。
    ///
    /// `#RGB` 按规范展开为每通道"半字节乘 17"（`#F00` → `(0xFF,0x00,0x00,0xFF)`）。
    /// **不 panic**：所有下标都经 `get`。
    pub fn parse(text: &str) -> Option<Self> {
        let body = text.strip_prefix('#')?;
        let bytes = body.as_bytes();
        match bytes.len() {
            3 => {
                let r = expand_nibble(hex_value(*bytes.first()?)?);
                let g = expand_nibble(hex_value(*bytes.get(1)?)?);
                let b = expand_nibble(hex_value(*bytes.get(2)?)?);
                Some(Self { r, g, b, a: 0xFF })
            }
            6 => Some(Self {
                r: hex_pair(bytes, 0)?,
                g: hex_pair(bytes, 2)?,
                b: hex_pair(bytes, 4)?,
                a: 0xFF,
            }),
            8 => Some(Self {
                r: hex_pair(bytes, 0)?,
                g: hex_pair(bytes, 2)?,
                b: hex_pair(bytes, 4)?,
                a: hex_pair(bytes, 6)?,
            }),
            _ => None,
        }
    }
}

/// 半字节 → 一个字节（`0xF` → `0xFF`）。
fn expand_nibble(nibble: u8) -> u8 {
    nibble * 17
}

/// 一个 ASCII hex 字符 → 值；非法返回 `None`。
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// 从 `bytes[start]` 读两个 hex 字符。
fn hex_pair(bytes: &[u8], start: usize) -> Option<u8> {
    let high = hex_value(*bytes.get(start)?)?;
    let low = hex_value(*bytes.get(start + 1)?)?;
    Some(high * 16 + low)
}

// ─────────────────────────────────────────────────────────────────────────────
// 描述符类型（纯数据；H4：不含 Tree/Node/回调）
// ─────────────────────────────────────────────────────────────────────────────

/// 菜单锚点（§4.1 的宿主契约；v1 只有三个，**不是**插件可自由发挥的字段）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuSlot {
    /// `tools`：顶栏新增的"工具"菜单（有贡献才出现）
    Tools,
    /// `view`：内置"视图"菜单（插件条目追加在内置项之后）
    View,
    /// `help`：内置"帮助"菜单（同上）
    Help,
}

impl MenuSlot {
    /// spec 里的逐字名字。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::View => "view",
            Self::Help => "help",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "tools" => Some(Self::Tools),
            "view" => Some(Self::View),
            "help" => Some(Self::Help),
            _ => None,
        }
    }
}

/// 工具栏按钮的标签形态（§1.2 的 `label` 枚举）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolbarLabel {
    /// `icon`：只显示图标（缺省）
    Icon,
    /// `icon_text`：图标 + `title` 主语言短文案
    IconText,
}

impl ToolbarLabel {
    /// spec 里的逐字名字。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Icon => "icon",
            Self::IconText => "icon_text",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "icon" => Some(Self::Icon),
            "icon_text" => Some(Self::IconText),
            _ => None,
        }
    }
}

/// 主题叠加的内置基线（§1.3 的 `base` 枚举）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeBase {
    /// 叠加在亮色内置主题之上
    Light,
    /// 叠加在暗色内置主题之上
    Dark,
}

impl ThemeBase {
    /// spec 里的逐字名字。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

/// 一条菜单项（§1.1 `matia.ui/1` 的 `menus[]`）。
///
/// `title` 是**数据**（locale → 文案，`"*"` 为最后回落）；`command` 必须是**已注册命令 id**
/// （内置表或插件命令表），点击语义由宿主翻译成"执行该命令 id"（§4.3）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    /// 条目 id：`plugin.<plugin_id>.<name>`（`<name>` 匹配 `^[a-z][a-z0-9_.-]{0,47}$`；全局唯一）
    pub id: String,
    /// 标题：locale → 文案；至少含 `en` 或 `"*"` 之一
    pub title: BTreeMap<String, String>,
    /// 点击要执行的**已注册命令 id**（未知命令 → 该条被拒）
    pub command: String,
    /// 宿主锚点（`tools` / `view` / `help`）
    pub slot: MenuSlot,
    /// 同一锚点内的排序（`-1000..=1000`，缺省 100；同值按 plugin_id 字典序，§4.2）
    pub order: i32,
    /// 内置 icon 白名单里的名字；`None` = 无图标
    pub icon: Option<String>,
    /// `when` 谓词原文（已按 §2.2 的 3 种单谓词校验；求值在宿主侧）
    pub when: Option<String>,
}

/// 一个工具栏按钮（§1.2 `matia.ui/1` 的 `toolbar[]`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolbarButton {
    /// 条目 id：形状与唯一性同 [`MenuItem::id`]
    pub id: String,
    /// 点击要执行的**已注册命令 id**
    pub command: String,
    /// 标题：locale → 文案（也是悬停 tooltip 的标题行；1–64 字符）
    pub title: BTreeMap<String, String>,
    /// 内置 icon 白名单里的名字（**工具栏必须给 icon**）
    pub icon: String,
    /// 同一扩展区内的排序（缺省 100）
    pub order: i32,
    /// `when` 谓词原文（已校验；工具栏 `when=false` 时灰显而不是隐藏，§4.3）
    pub when: Option<String>,
    /// 标签形态（缺省 [`ToolbarLabel::Icon`]）
    pub label: ToolbarLabel,
}

/// 一套插件主题（§1.3 `matia.theme/1` 的 `themes[]`）。
///
/// **不是样式表**：只允许覆盖 §1.3 的 12 个语义色 token；不改字号/字体/圆角/间距/布局/
/// 控件结构（ADR-0022 §3.4）。`tokens` 只做"覆盖"，不做"删除"——缺省 token 继承 `base`
/// 内置主题（合并见 [`merge_theme`]）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeContribution {
    /// 主题 id：`plugin.<plugin_id>.<name>`（全局唯一）
    pub id: String,
    /// 主题显示名：locale → 文案；1–40 字符
    pub name: BTreeMap<String, String>,
    /// 叠加在哪套内置基线之上
    pub base: ThemeBase,
    /// 覆盖的 token（至少 1 个；键只能是 12 个名字之一）
    pub tokens: BTreeMap<ThemeTokenName, Rgba>,
}

/// 一份（或合并后的）UI 贡献：宿主渲染器的**唯一输入形状**。
///
/// 三份 JSON 各自独立（§1.4），但宿主把它们聚合成同一个类型：`menus`/`toolbar` 来自
/// `matia.ui/1`，`themes` 来自 `matia.theme/1`。
///
/// `rejected` 是 §2.1 规则 2 的"只拒该条"产物：非法条目不会出现在 `menus`/`toolbar`/
/// `themes` 里，但会留下一条 [`UiIssue`] 供宿主记结构化日志（插件其余功能不受影响）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UiContribution {
    /// 生效的菜单项（已过滤非法条目）
    pub menus: Vec<MenuItem>,
    /// 生效的工具栏按钮（已过滤非法条目）
    pub toolbar: Vec<ToolbarButton>,
    /// 生效的插件主题（已过滤非法套）
    pub themes: Vec<ThemeContribution>,
    /// 被逐条拒绝的贡献 + 原因（整份拒收的错误走 `Err`，不在这里）
    pub rejected: Vec<UiIssue>,
}

/// 一条被拒绝的单条贡献（§2.1 规则 2；宿主据此写结构化日志）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiIssue {
    /// 错误码（单条层面今天只有 `MT-7001`）
    pub code: UiErrorCode,
    /// 条目 id（能读到就带上；连 `id` 字段都不是字符串时为 `None`）
    pub item_id: Option<String>,
    /// 最小上下文（字段名/数值/名字，不含用户文档内容）
    pub detail: String,
}

// ─────────────────────────────────────────────────────────────────────────────
// 错误码（§2.5；不新增 core Code 变体）
// ─────────────────────────────────────────────────────────────────────────────

/// UI 描述符错误码（`plugin-ui-extension.md` §2.5 给出的编号）。
///
/// 编号依据（**不新增编号**）：
///
/// - `MT-7001` 插件清单非法：manifest/UI 段结构非法、未知字段/未知命令/未知 icon/`when`
///   解析失败（§2.5 第一行；`plugin-spec.md` §9.2 / `engine-capability-spec.md` §9.5）；
/// - `MT-7003` 权限未授予（§2.5；`plugin-security.md` §2.2）：无 `ui.menu` 却注册菜单/工具栏；
/// - `MT-7025` `ui_descriptor_too_large`：64 KiB / 条数超限（§2.5；`plugin-spec.md` §8.2）。
///
/// `MT-7025` 在 `engine-capability-spec.md` §9.5 的补登记是错误码 owner 的待办
/// （`plugin-spec.md` §10.3 已列）；本模块只按规格已写死的语义使用，不自造编号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum UiErrorCode {
    /// `MT-7001` 描述符结构非法 / 未知字段 / 未知 token / 未知 icon / 未知命令 / `when` 非法
    DescriptorInvalid = 7001,
    /// `MT-7003` 无 `ui.menu` 授权却注册菜单或工具栏
    PermissionDenied = 7003,
    /// `MT-7025` `ui_descriptor_too_large`：单份 >64 KiB，或菜单/工具栏/主题条数超限
    DescriptorTooLarge = 7025,
}

impl UiErrorCode {
    /// 编号的数字部分（`MT-` 之后，例如 `7001`）。
    pub fn number(self) -> u32 {
        self as u32
    }

    /// 完整编号字符串（`"MT-7001"` 等），UI/i18n 按它取文案。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DescriptorInvalid => "MT-7001",
            Self::PermissionDenied => "MT-7003",
            Self::DescriptorTooLarge => "MT-7025",
        }
    }
}

/// 带编号的 UI 描述符错误（整份拒收用；单条拒收见 [`UiIssue`]）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiError {
    /// 稳定错误码
    pub code: UiErrorCode,
    /// 最小上下文（字段名/数值/名字；不含用户文档内容）
    pub detail: String,
}

impl UiError {
    /// 内部构造（对外只暴露 [`UiError::code`] / [`UiError::code_str`]）。
    fn new(code: UiErrorCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }

    /// 错误编号的数字部分（`7001` / `7003` / `7025`），测试按它钉住。
    pub fn code(&self) -> u32 {
        self.code.number()
    }

    /// 完整编号字符串（`"MT-7001"` 等）。
    pub fn code_str(&self) -> &'static str {
        self.code.as_str()
    }
}

impl fmt::Display for UiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}：{}", self.code.as_str(), self.detail)
    }
}

impl std::error::Error for UiError {}

// ─────────────────────────────────────────────────────────────────────────────
// when 谓词（复用 T-064 解析器 + §2.2 的 3 种单谓词限制）
// ─────────────────────────────────────────────────────────────────────────────

/// UI 侧 `when` 校验错误。
///
/// [`UiWhenError::Syntax`] **原样携带** T-064 解析器的 [`WhenError`]（同一实现、同一个
/// 字节偏移），这是"没有第二套解析器"的可检证据；另外两种是本模块在**解析成功之后**
/// 按 `plugin-ui-extension.md` §2.2/§2.3 追加的限制。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiWhenError {
    /// 语法错误：直接来自 [`crate::plugin_cmds::parse_when`]
    Syntax(WhenError),
    /// 超过 §2.3 的 256 字节上限（T-064 解析器本身允许到 1024 字节）
    TooLong {
        /// 实际字节数
        bytes: usize,
    },
    /// 语法合法，但不属于 §2.2 允许的 3 种单谓词
    NotSinglePredicate,
}

impl fmt::Display for UiWhenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "{error}"),
            Self::TooLong { bytes } => write!(
                f,
                "when 谓词 {bytes} 字节超过 UI 上限 {MAX_UI_WHEN_BYTES} 字节（§2.3）"
            ),
            Self::NotSinglePredicate => write!(
                f,
                "when 只允许 v1 的 3 种单谓词：selection.kind == \"…\" / \
                 doc.has_kind(\"…\") / export.format == \"…\"（§2.2）"
            ),
        }
    }
}

impl std::error::Error for UiWhenError {}

/// 校验 UI 描述符里的 `when` 谓词（§2.2）：**先调用 T-064 的解析器**，再收窄到 3 种单谓词。
///
/// 解析成功时返回的 AST 与 [`crate::plugin_cmds::parse_when`] 的返回值**逐字段相等**
/// （同一实现，不是复制）；失败时 [`UiWhenError::Syntax`] 里是同一个 [`WhenError`]。
/// **不 panic**：所有失败都是 `Err`。
pub fn parse_ui_when(text: &str) -> Result<WhenExpr, UiWhenError> {
    if text.len() > MAX_UI_WHEN_BYTES {
        return Err(UiWhenError::TooLong { bytes: text.len() });
    }
    let expr = parse_when(text).map_err(UiWhenError::Syntax)?;
    if !is_v1_single_predicate(&expr) {
        return Err(UiWhenError::NotSinglePredicate);
    }
    Ok(expr)
}

/// §2.2 的 v1 允许集：只认 3 种单谓词，其他形态（and/or/not/裸路径/`!=` 等）一律拒。
fn is_v1_single_predicate(expr: &WhenExpr) -> bool {
    match expr {
        WhenExpr::Call { path, .. } => path == "doc.has_kind",
        WhenExpr::Compare {
            path,
            op: WhenCompareOp::Eq,
            value: WhenValue::Str(_),
        } => path == "selection.kind" || path == "export.format",
        _ => false,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 主题合并（只覆盖、不删除）
// ─────────────────────────────────────────────────────────────────────────────

/// 一套**完整**的 12 个语义色 token（宿主合并后的生效值）。
///
/// 字段名 = spec token 名去掉 `ui.`、`.` 换成 `_`（与 desktop `ui_theme::ThemeTokens` 同构）。
/// presenter 不定义内置亮/暗的**颜色值**（那是桌面壳 UI 线/设计交付物的单一真源）：
/// 本类型只作为 [`merge_theme`] 的输入/输出与两端交换的形状。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeTokens {
    /// `ui.bg.window`
    pub bg_window: Rgba,
    /// `ui.bg.panel`
    pub bg_panel: Rgba,
    /// `ui.bg.canvas`
    pub bg_canvas: Rgba,
    /// `ui.fg.primary`
    pub fg_primary: Rgba,
    /// `ui.fg.secondary`
    pub fg_secondary: Rgba,
    /// `ui.fg.disabled`
    pub fg_disabled: Rgba,
    /// `ui.accent`
    pub accent: Rgba,
    /// `ui.selection`
    pub selection: Rgba,
    /// `ui.border`
    pub border: Rgba,
    /// `ui.focus`
    pub focus: Rgba,
    /// `ui.caret`
    pub caret: Rgba,
    /// `ui.status`
    pub status: Rgba,
}

impl ThemeTokens {
    /// 按 token 名取色。
    pub fn get(&self, token: ThemeTokenName) -> Rgba {
        match token {
            ThemeTokenName::BgWindow => self.bg_window,
            ThemeTokenName::BgPanel => self.bg_panel,
            ThemeTokenName::BgCanvas => self.bg_canvas,
            ThemeTokenName::FgPrimary => self.fg_primary,
            ThemeTokenName::FgSecondary => self.fg_secondary,
            ThemeTokenName::FgDisabled => self.fg_disabled,
            ThemeTokenName::Accent => self.accent,
            ThemeTokenName::Selection => self.selection,
            ThemeTokenName::Border => self.border,
            ThemeTokenName::Focus => self.focus,
            ThemeTokenName::Caret => self.caret,
            ThemeTokenName::Status => self.status,
        }
    }

    /// 按 token 名写色。
    pub fn set(&mut self, token: ThemeTokenName, color: Rgba) {
        match token {
            ThemeTokenName::BgWindow => self.bg_window = color,
            ThemeTokenName::BgPanel => self.bg_panel = color,
            ThemeTokenName::BgCanvas => self.bg_canvas = color,
            ThemeTokenName::FgPrimary => self.fg_primary = color,
            ThemeTokenName::FgSecondary => self.fg_secondary = color,
            ThemeTokenName::FgDisabled => self.fg_disabled = color,
            ThemeTokenName::Accent => self.accent = color,
            ThemeTokenName::Selection => self.selection = color,
            ThemeTokenName::Border => self.border = color,
            ThemeTokenName::Focus => self.focus = color,
            ThemeTokenName::Caret => self.caret = color,
            ThemeTokenName::Status => self.status = color,
        }
    }
}

/// 主题合并：`base` 内置主题 + 插件 `tokens`（§4.4 的 `内置 base → 插件 tokens` 两段）。
///
/// 规则（写死）：
///
/// - **只覆盖**贡献里出现的 token，其余逐 token 继承 `base`；
/// - **不做删除**：`ThemeContribution::tokens` 里没有的 token 不可能被"清空/重置"；
/// - 不修改入参（返回新值）。
///
/// 判据：`tests/plugin_ui_desc.rs::test_ui_theme_merge_order`
/// （覆盖值 == 贡献值；未覆盖 token == base，逐 token 等式）。
pub fn merge_theme(base: &ThemeTokens, contribution: &ThemeContribution) -> ThemeTokens {
    let mut merged = *base;
    for (token, color) in &contribution.tokens {
        merged.set(*token, *color);
    }
    merged
}

// ─────────────────────────────────────────────────────────────────────────────
// 校验上下文（命令表 / 插件 id / ui.menu 授权）
// ─────────────────────────────────────────────────────────────────────────────

/// UI 描述符校验上下文：描述符**属于哪个插件**、命令 id 在哪儿查、有没有 `ui.menu` 授权。
///
/// 为什么命令表要外部传入：`menus[].command` / `toolbar[].command` 必须是**已注册命令 id**
/// （内置 230 条或插件命令表），而注册状态是宿主运行期的数据，不能写死在校验器里。
///
/// 为什么 `ui_menu_granted` 缺省 `false`：权限是**默认拒绝**的（`plugin-security.md` §2.1），
/// 调用方必须显式传"已授权"才能解析出菜单/工具栏；主题不依赖 `ui.menu`（§3.2/§3.3），
/// 主题描述符在未授权时也能解析（用户选中插件主题是安装后的显式操作）。
#[derive(Debug, Clone, Copy)]
pub struct UiValidationContext<'a> {
    /// 描述符所属插件的 id（反向域名；`id` 字段的 `plugin.<plugin_id>.` 前缀必须等于它）
    pub plugin_id: &'a str,
    /// 是否已获 `ui.menu` 授权（缺省 `false` = 默认拒绝）
    pub ui_menu_granted: bool,
    /// 已注册的插件命令表（同插件或其它已装插件）；`None` = 只能引用内置命令
    pub plugin_commands: Option<&'a PluginCommandTable>,
}

impl<'a> UiValidationContext<'a> {
    /// 以插件 id 建上下文：**默认拒绝** `ui.menu`、只能引用内置命令。
    pub fn new(plugin_id: &'a str) -> Self {
        Self {
            plugin_id,
            ui_menu_granted: false,
            plugin_commands: None,
        }
    }

    /// 设置 `ui.menu` 授权状态（宿主在加载期把权限结果传进来）。
    pub fn with_ui_menu_granted(self, granted: bool) -> Self {
        Self {
            ui_menu_granted: granted,
            ..self
        }
    }

    /// 挂上插件命令表（菜单/工具栏可引用其中的命令 id）。
    pub fn with_plugin_commands(self, table: &'a PluginCommandTable) -> Self {
        Self {
            plugin_commands: Some(table),
            ..self
        }
    }

    /// 命令 id 是否已注册：内置 [`crate::commands::registry`] 或插件命令表。
    fn command_is_registered(&self, id: &str) -> bool {
        if commands::registry().iter().any(|command| command.id == id) {
            return true;
        }
        self.plugin_commands
            .is_some_and(|table| table.get(id).is_some())
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 最小 JSON 子集解析器（无 serde；见模块头）
// ─────────────────────────────────────────────────────────────────────────────

/// JSON 子集的值（对象保持**插入顺序**，重复键在解析层就是错误）。
#[derive(Debug, Clone, PartialEq, Eq)]
enum JsonValue {
    /// `null`（描述符字段不会接受它，但语法上允许出现）
    Null,
    /// `true` / `false`
    Bool(bool),
    /// 整数（浮点字面量直接拒）
    Int(i64),
    /// 字符串（已解转义）
    Str(String),
    /// 数组
    Array(Vec<JsonValue>),
    /// 对象（键值对按原文顺序）
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    /// 字符串值；其它类型返回 `None`。
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(text) => Some(text),
            _ => None,
        }
    }

    /// 对象值；其它类型返回 `None`。
    fn as_object(&self) -> Option<&[(String, JsonValue)]> {
        match self {
            Self::Object(entries) => Some(entries),
            _ => None,
        }
    }
}

/// 解析一份 UTF-8 描述符 JSON（最小子集；失败一律 `MT-7001`）。
fn parse_json_document(text: &str) -> Result<JsonValue, UiError> {
    let mut parser = JsonParser {
        text,
        bytes: text.as_bytes(),
        pos: 0,
    };
    parser.skip_whitespace();
    let value = parser.parse_value(0)?;
    parser.skip_whitespace();
    if parser.pos != parser.bytes.len() {
        return Err(parser.error("根值之后还有多余内容"));
    }
    Ok(value)
}

/// 手写 JSON 子集解析器（只读、无分配爆炸；不使用 `unwrap`）。
struct JsonParser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    /// 造一个带偏移的 `MT-7001`（detail 不含文档内容，只有位置与原因）。
    fn error(&self, detail: impl Into<String>) -> UiError {
        UiError::new(
            UiErrorCode::DescriptorInvalid,
            format!("JSON 解析失败（字节 {}）：{}", self.pos, detail.into()),
        )
    }

    fn skip_whitespace(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => return,
            }
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, UiError> {
        if depth > MAX_JSON_DEPTH {
            return Err(self.error(format!("嵌套超过 {MAX_JSON_DEPTH} 层")));
        }
        match self.bytes.get(self.pos).copied() {
            None => Err(self.error("意外结束")),
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'"') => self.parse_string().map(JsonValue::Str),
            Some(b't') => self.parse_literal("true", JsonValue::Bool(true)),
            Some(b'f') => self.parse_literal("false", JsonValue::Bool(false)),
            Some(b'n') => self.parse_literal("null", JsonValue::Null),
            Some(byte) if byte == b'-' || byte.is_ascii_digit() => self.parse_int(),
            Some(_) => Err(self.error("非法的值起始字符")),
        }
    }

    /// 解析 `true` / `false` / `null` 字面量（逐字符比较，无 `unwrap`）。
    fn parse_literal(&mut self, literal: &str, value: JsonValue) -> Result<JsonValue, UiError> {
        let end = self.pos + literal.len();
        match self.bytes.get(self.pos..end) {
            Some(slice) if slice == literal.as_bytes() => {
                self.pos = end;
                Ok(value)
            }
            _ => Err(self.error(format!("期望字面量 `{literal}`"))),
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, UiError> {
        self.pos += 1; // '{'
        let mut entries = Vec::new();
        self.skip_whitespace();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(entries));
        }
        loop {
            self.skip_whitespace();
            if self.bytes.get(self.pos) != Some(&b'"') {
                return Err(self.error("对象键必须是字符串"));
            }
            let key = self.parse_string()?;
            if entries.iter().any(|(known, _)| known == &key) {
                return Err(self.error(format!("对象键 `{key}` 重复")));
            }
            self.skip_whitespace();
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err(self.error("对象键之后缺冒号"));
            }
            self.pos += 1;
            self.skip_whitespace();
            let value = self.parse_value(depth)?;
            entries.push((key, value));
            self.skip_whitespace();
            match self.bytes.get(self.pos).copied() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(entries));
                }
                Some(_) => return Err(self.error("对象里期望 `,` 或 `}`")),
                None => return Err(self.error("对象未闭合")),
            }
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, UiError> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            self.skip_whitespace();
            items.push(self.parse_value(depth)?);
            self.skip_whitespace();
            match self.bytes.get(self.pos).copied() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                }
                Some(_) => return Err(self.error("数组里期望 `,` 或 `]`")),
                None => return Err(self.error("数组未闭合")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, UiError> {
        self.pos += 1; // '"'
        let mut out = String::new();
        loop {
            match self.bytes.get(self.pos).copied() {
                None => return Err(self.error("字符串未闭合")),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    self.parse_escape(&mut out)?;
                }
                Some(byte) if byte < 0x20 => {
                    return Err(self.error("字符串里不允许原始控制字符（0x00–0x1F）"));
                }
                Some(_) => {
                    let rest = self
                        .text
                        .get(self.pos..)
                        .ok_or_else(|| self.error("非法 UTF-8"))?;
                    let ch = rest
                        .chars()
                        .next()
                        .ok_or_else(|| self.error("字符串里的非法字符"))?;
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    /// 解析一个反斜杠转义（调用前 `\` 已消费）。
    fn parse_escape(&mut self, out: &mut String) -> Result<(), UiError> {
        match self.bytes.get(self.pos).copied() {
            None => Err(self.error("转义未完成")),
            Some(b'"') => {
                out.push('"');
                self.pos += 1;
                Ok(())
            }
            Some(b'\\') => {
                out.push('\\');
                self.pos += 1;
                Ok(())
            }
            Some(b'/') => {
                out.push('/');
                self.pos += 1;
                Ok(())
            }
            Some(b'b') => {
                out.push('\u{0008}');
                self.pos += 1;
                Ok(())
            }
            Some(b'f') => {
                out.push('\u{000C}');
                self.pos += 1;
                Ok(())
            }
            Some(b'n') => {
                out.push('\n');
                self.pos += 1;
                Ok(())
            }
            Some(b'r') => {
                out.push('\r');
                self.pos += 1;
                Ok(())
            }
            Some(b't') => {
                out.push('\t');
                self.pos += 1;
                Ok(())
            }
            Some(b'u') => {
                self.pos += 1;
                self.parse_unicode_escape(out)
            }
            Some(_) => Err(self.error("不支持的转义字符")),
        }
    }

    /// 解析 `\uXXXX`（含 UTF-16 代理对）；`pos` 指向 `u` 之后的第一个 hex。
    fn parse_unicode_escape(&mut self, out: &mut String) -> Result<(), UiError> {
        let first = self.parse_hex4()?;
        let code = if (0xD800..=0xDBFF).contains(&first) {
            // 高代理：必须紧跟 `\uXXXX` 低代理，否则是非法 UTF-16。
            if self.bytes.get(self.pos) != Some(&b'\\')
                || self.bytes.get(self.pos + 1) != Some(&b'u')
            {
                return Err(self.error("高代理之后缺低代理"));
            }
            self.pos += 2;
            let second = self.parse_hex4()?;
            if !(0xDC00..=0xDFFF).contains(&second) {
                return Err(self.error("低代理不在 0xDC00–0xDFFF"));
            }
            let combined =
                0x1_0000 + ((u32::from(first) - 0xD800) << 10) + (u32::from(second) - 0xDC00);
            char::from_u32(combined).ok_or_else(|| self.error("代理对组合出非法标量"))?
        } else if (0xDC00..=0xDFFF).contains(&first) {
            return Err(self.error("孤立的低代理"));
        } else {
            char::from_u32(u32::from(first)).ok_or_else(|| self.error("非法的 Unicode 标量"))?
        };
        out.push(code);
        Ok(())
    }

    /// 读 4 个 hex 字符（`pos` 指向第一个）。
    fn parse_hex4(&mut self) -> Result<u16, UiError> {
        let mut value: u16 = 0;
        for _ in 0..4 {
            let byte = self
                .bytes
                .get(self.pos)
                .copied()
                .ok_or_else(|| self.error("`\\u` 转义不完整"))?;
            let digit = hex_value(byte).ok_or_else(|| self.error("`\\u` 转义里有非 hex 字符"))?;
            value = value * 16 + u16::from(digit);
            self.pos += 1;
        }
        Ok(value)
    }

    fn parse_int(&mut self) -> Result<JsonValue, UiError> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'0') {
            self.pos += 1;
            if self.bytes.get(self.pos).is_some_and(u8::is_ascii_digit) {
                return Err(self.error("数字不允许前导零"));
            }
        } else {
            while self.bytes.get(self.pos).is_some_and(u8::is_ascii_digit) {
                self.pos += 1;
            }
        }
        if self.pos == digits_start {
            return Err(self.error("数字缺整数部分"));
        }
        match self.bytes.get(self.pos).copied() {
            Some(b'.') | Some(b'e') | Some(b'E') => {
                return Err(self.error("描述符数字必须是整数（不支持浮点/指数）"));
            }
            _ => {}
        }
        self.text
            .get(start..self.pos)
            .ok_or_else(|| self.error("数字切片非法"))?
            .parse::<i64>()
            .map(JsonValue::Int)
            .map_err(|_| self.error("整数越界"))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 校验入口：parse_ui_contribution
// ─────────────────────────────────────────────────────────────────────────────

/// 解析并**严格校验**一份 UI 描述符（`matia.ui/1` 或 `matia.theme/1`），生成 [`UiContribution`]。
///
/// 输入是**已读进内存的 UTF-8 文本**（manifest `[ui]` 段的文件读取/路径校验属于
/// `matia-plugin` 的 owner，见模块头）。返回语义：
///
/// - `Ok(contribution)`：整份描述符结构合法；单条非法贡献已从 `menus`/`toolbar`/`themes`
///   中剔除并记进 `contribution.rejected`（§2.1 规则 2，"失败隔离"）；
/// - `Err(error)`：整份拒收（`schema` 错/非 JSON/未知顶层字段/超 64 KiB/条数超限 → `MT-7001`
///   或 `MT-7025`；无 `ui.menu` 授权却交了 `menus`/`toolbar` → `MT-7003`）。
///
/// **不 panic**：所有失败路径都是 `Result`。
pub fn parse_ui_contribution(
    text: &str,
    context: &UiValidationContext<'_>,
) -> Result<UiContribution, UiError> {
    if text.len() > MAX_UI_DESCRIPTOR_BYTES {
        return Err(UiError::new(
            UiErrorCode::DescriptorTooLarge,
            format!(
                "描述符 {} 字节 > {MAX_UI_DESCRIPTOR_BYTES} 字节上限（§2.3）",
                text.len()
            ),
        ));
    }
    let document = parse_json_document(text)?;
    let Some(root) = document.as_object() else {
        return Err(UiError::new(
            UiErrorCode::DescriptorInvalid,
            "描述符根值必须是 JSON 对象（§1）",
        ));
    };
    let Some(schema_value) = object_field(root, "schema") else {
        return Err(UiError::new(
            UiErrorCode::DescriptorInvalid,
            "描述符缺必填字段 `schema`（§1）",
        ));
    };
    let Some(schema) = schema_value.as_str() else {
        return Err(UiError::new(
            UiErrorCode::DescriptorInvalid,
            "`schema` 必须是字符串（§1）",
        ));
    };
    match schema {
        "matia.ui/1" => parse_ui_schema(root, context),
        "matia.theme/1" => parse_theme_schema(root, context),
        other => Err(UiError::new(
            UiErrorCode::DescriptorInvalid,
            format!("未知 schema `{other}`（只认 matia.ui/1 / matia.theme/1；§1）"),
        )),
    }
}

/// `matia.ui/1`：菜单 + 工具栏（§1.1/§1.2）。
fn parse_ui_schema(
    root: &[(String, JsonValue)],
    context: &UiValidationContext<'_>,
) -> Result<UiContribution, UiError> {
    if let Some(detail) = unknown_field(root, &["schema", "menus", "toolbar"]) {
        return Err(UiError::new(UiErrorCode::DescriptorInvalid, detail));
    }
    let menus_value = object_field(root, "menus");
    let toolbar_value = object_field(root, "toolbar");
    if menus_value.is_none() && toolbar_value.is_none() {
        return Err(UiError::new(
            UiErrorCode::DescriptorInvalid,
            "`matia.ui/1` 必须至少含 `menus` 或 `toolbar` 之一（§1.1/§1.2）",
        ));
    }
    // §3.2：无 `ui.menu` 授权 → 整份 menus/toolbar 拒收（主题不受影响，走另一 schema）。
    if !context.ui_menu_granted {
        return Err(UiError::new(
            UiErrorCode::PermissionDenied,
            "插件未获 `ui.menu` 授权：menus/toolbar 整份拒收（§3.2）",
        ));
    }
    let mut rejected = Vec::new();
    let mut seen_ids = BTreeSet::new();
    let mut menus = Vec::new();
    if let Some(value) = menus_value {
        let items = expect_array(value, "menus")?;
        if items.len() > MAX_UI_MENU_ITEMS {
            return Err(UiError::new(
                UiErrorCode::DescriptorTooLarge,
                format!(
                    "菜单项 {} 项 > {MAX_UI_MENU_ITEMS} 项上限（§2.3）",
                    items.len()
                ),
            ));
        }
        for item in items {
            match parse_menu_item(item, context) {
                Ok(menu) => accept_unique(menu, &mut seen_ids, &mut menus, &mut rejected),
                Err(detail) => rejected.push(UiIssue {
                    code: UiErrorCode::DescriptorInvalid,
                    item_id: item_id_hint(item),
                    detail,
                }),
            }
        }
    }
    let mut toolbar = Vec::new();
    if let Some(value) = toolbar_value {
        let items = expect_array(value, "toolbar")?;
        if items.len() > MAX_UI_TOOLBAR_BUTTONS {
            return Err(UiError::new(
                UiErrorCode::DescriptorTooLarge,
                format!(
                    "工具栏按钮 {} 个 > {MAX_UI_TOOLBAR_BUTTONS} 个上限（§2.3）",
                    items.len()
                ),
            ));
        }
        if items.is_empty() {
            return Err(UiError::new(
                UiErrorCode::DescriptorInvalid,
                "`toolbar` 至少 1 项；无工具栏贡献请省略该字段（§1.2）",
            ));
        }
        for item in items {
            match parse_toolbar_item(item, context) {
                Ok(button) => accept_unique(button, &mut seen_ids, &mut toolbar, &mut rejected),
                Err(detail) => rejected.push(UiIssue {
                    code: UiErrorCode::DescriptorInvalid,
                    item_id: item_id_hint(item),
                    detail,
                }),
            }
        }
    }
    Ok(UiContribution {
        menus,
        toolbar,
        themes: Vec::new(),
        rejected,
    })
}

/// 把已解析的条目放进结果：id 重复（menu/toolbar 全局唯一）→ 拒该条并记 issue。
fn accept_unique<T>(
    item: T,
    seen_ids: &mut BTreeSet<String>,
    accepted: &mut Vec<T>,
    rejected: &mut Vec<UiIssue>,
) where
    T: HasItemId,
{
    if seen_ids.contains(item.item_id()) {
        rejected.push(UiIssue {
            code: UiErrorCode::DescriptorInvalid,
            item_id: Some(item.item_id().to_string()),
            detail: "条目 id 重复（同一插件的 menu/toolbar id 必须全局唯一；§1.1）".to_string(),
        });
        return;
    }
    seen_ids.insert(item.item_id().to_string());
    accepted.push(item);
}

/// 菜单/工具栏条目共有的 id 访问（`accept_unique` 用；不对外公开）。
trait HasItemId {
    fn item_id(&self) -> &str;
}

impl HasItemId for MenuItem {
    fn item_id(&self) -> &str {
        &self.id
    }
}

impl HasItemId for ToolbarButton {
    fn item_id(&self) -> &str {
        &self.id
    }
}

/// `matia.theme/1`：主题（§1.3）。主题**不需要 `ui.menu` 授权**（§3.2/§3.3）。
fn parse_theme_schema(
    root: &[(String, JsonValue)],
    context: &UiValidationContext<'_>,
) -> Result<UiContribution, UiError> {
    if let Some(detail) = unknown_field(root, &["schema", "themes"]) {
        return Err(UiError::new(UiErrorCode::DescriptorInvalid, detail));
    }
    let Some(themes_value) = object_field(root, "themes") else {
        return Err(UiError::new(
            UiErrorCode::DescriptorInvalid,
            "`matia.theme/1` 缺必填字段 `themes`（§1.3）",
        ));
    };
    let items = expect_array(themes_value, "themes")?;
    if items.is_empty() {
        return Err(UiError::new(
            UiErrorCode::DescriptorInvalid,
            "`themes` 至少 1 套（§1.3）",
        ));
    }
    if items.len() > MAX_UI_THEMES {
        return Err(UiError::new(
            UiErrorCode::DescriptorTooLarge,
            format!("主题 {} 套 > {MAX_UI_THEMES} 套上限（§2.3）", items.len()),
        ));
    }
    let mut rejected = Vec::new();
    let mut seen_ids = BTreeSet::new();
    let mut themes = Vec::new();
    for item in items {
        match parse_theme_item(item, context) {
            Ok(theme) => accept_unique(theme, &mut seen_ids, &mut themes, &mut rejected),
            Err(detail) => rejected.push(UiIssue {
                code: UiErrorCode::DescriptorInvalid,
                item_id: item_id_hint(item),
                detail,
            }),
        }
    }
    Ok(UiContribution {
        menus: Vec::new(),
        toolbar: Vec::new(),
        themes,
        rejected,
    })
}

impl HasItemId for ThemeContribution {
    fn item_id(&self) -> &str {
        &self.id
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 单条解析（错误 = 一句可记日志的 detail；整份错误走 UiError）
// ─────────────────────────────────────────────────────────────────────────────

/// 菜单项允许的字段全集（多一个 = 未知字段 → 拒该条）。
const MENU_ITEM_FIELDS: [&str; 7] = ["id", "title", "command", "slot", "order", "icon", "when"];

/// 工具栏按钮允许的字段全集。
const TOOLBAR_ITEM_FIELDS: [&str; 7] = ["id", "command", "title", "icon", "order", "when", "label"];

/// 主题允许的字段全集。
const THEME_ITEM_FIELDS: [&str; 4] = ["id", "name", "base", "tokens"];

/// 解析一条菜单项（§1.1）；任一字段非法 → 该条被拒（detail 说明原因）。
fn parse_menu_item(
    value: &JsonValue,
    context: &UiValidationContext<'_>,
) -> Result<MenuItem, String> {
    let Some(object) = value.as_object() else {
        return Err("menus[] 的元素必须是 JSON 对象（§1.1）".to_string());
    };
    if let Some(detail) = unknown_field(object, &MENU_ITEM_FIELDS) {
        return Err(detail);
    }
    let id = require_string(object, "id")?;
    check_item_id(id, context.plugin_id)?;
    let title = parse_i18n_text(
        require_field(object, "title")?,
        MAX_UI_TITLE_CHARS,
        "menus[].title",
    )?;
    let command = require_string(object, "command")?;
    check_command(command, context)?;
    let slot = MenuSlot::from_name(require_string(object, "slot")?)
        .ok_or_else(|| "menus[].slot 必须是 tools / view / help 之一（§4.1）".to_string())?;
    let order = optional_int(object, "order")?.unwrap_or(UI_ORDER_DEFAULT);
    check_order(order, "menus[].order")?;
    let icon = match optional_string(object, "icon")? {
        Some(name) => {
            check_icon(name)?;
            Some(name.to_string())
        }
        None => None,
    };
    let when = optional_string(object, "when")?;
    if let Some(predicate) = when {
        check_ui_when(predicate, "menus[].when")?;
    }
    Ok(MenuItem {
        id: id.to_string(),
        title,
        command: command.to_string(),
        slot,
        order,
        icon,
        when: when.map(str::to_string),
    })
}

/// 解析一个工具栏按钮（§1.2）；`icon` 必填。
fn parse_toolbar_item(
    value: &JsonValue,
    context: &UiValidationContext<'_>,
) -> Result<ToolbarButton, String> {
    let Some(object) = value.as_object() else {
        return Err("toolbar[] 的元素必须是 JSON 对象（§1.2）".to_string());
    };
    if let Some(detail) = unknown_field(object, &TOOLBAR_ITEM_FIELDS) {
        return Err(detail);
    }
    let id = require_string(object, "id")?;
    check_item_id(id, context.plugin_id)?;
    let command = require_string(object, "command")?;
    check_command(command, context)?;
    let title = parse_i18n_text(
        require_field(object, "title")?,
        MAX_UI_TITLE_CHARS,
        "toolbar[].title",
    )?;
    let icon = require_string(object, "icon")?;
    check_icon(icon)?;
    let order = optional_int(object, "order")?.unwrap_or(UI_ORDER_DEFAULT);
    check_order(order, "toolbar[].order")?;
    let when = optional_string(object, "when")?;
    if let Some(predicate) = when {
        check_ui_when(predicate, "toolbar[].when")?;
    }
    let label = match optional_string(object, "label")? {
        Some(name) => ToolbarLabel::from_name(name)
            .ok_or_else(|| "toolbar[].label 必须是 icon / icon_text 之一（§1.2）".to_string())?,
        None => ToolbarLabel::Icon,
    };
    Ok(ToolbarButton {
        id: id.to_string(),
        command: command.to_string(),
        title,
        icon: icon.to_string(),
        order,
        when: when.map(str::to_string),
        label,
    })
}

/// 解析一套主题（§1.3）；未知 token / 非法颜色 / 空 tokens → 拒该套。
fn parse_theme_item(
    value: &JsonValue,
    context: &UiValidationContext<'_>,
) -> Result<ThemeContribution, String> {
    let Some(object) = value.as_object() else {
        return Err("themes[] 的元素必须是 JSON 对象（§1.3）".to_string());
    };
    if let Some(detail) = unknown_field(object, &THEME_ITEM_FIELDS) {
        return Err(detail);
    }
    let id = require_string(object, "id")?;
    check_item_id(id, context.plugin_id)?;
    let name = parse_i18n_text(
        require_field(object, "name")?,
        MAX_UI_THEME_NAME_CHARS,
        "themes[].name",
    )?;
    let base = ThemeBase::from_name(require_string(object, "base")?)
        .ok_or_else(|| "themes[].base 必须是 light / dark 之一（§1.3）".to_string())?;
    let tokens_value = require_field(object, "tokens")?;
    let Some(token_entries) = tokens_value.as_object() else {
        return Err("themes[].tokens 必须是对象（token 名 → 颜色；§1.3）".to_string());
    };
    if token_entries.is_empty() {
        return Err(format!(
            "themes[].tokens 至少 1 个 token（§1.3；最多 {THEME_TOKEN_COUNT} 个）"
        ));
    }
    let mut tokens = BTreeMap::new();
    for (token_name, color_value) in token_entries {
        let Some(token) = ThemeTokenName::from_name(token_name) else {
            return Err(format!(
                "未知主题 token `{token_name}`（v1 只允许 §1.3 的 {THEME_TOKEN_COUNT} 个名字）"
            ));
        };
        let Some(color_text) = color_value.as_str() else {
            return Err(format!("token `{token_name}` 的值必须是颜色字符串（§1.3）"));
        };
        let Some(color) = Rgba::parse(color_text) else {
            return Err(format!(
                "token `{token_name}` 的颜色 `{color_text}` 非法：只认 #RGB / #RRGGBB / #RRGGBBAA（§1.3）"
            ));
        };
        tokens.insert(token, color);
    }
    Ok(ThemeContribution {
        id: id.to_string(),
        name,
        base,
        tokens,
    })
}

/// 校验条目 id：`plugin.<plugin_id>.<name>`，且插件段必须等于 manifest 的插件 id。
fn check_item_id(id: &str, plugin_id: &str) -> Result<(), String> {
    let prefix = format!("plugin.{plugin_id}.");
    let Some(name) = id.strip_prefix(&prefix) else {
        return Err(format!(
            "条目 id `{id}` 必须以 `plugin.{plugin_id}.` 开头（§1.1）"
        ));
    };
    if !is_valid_item_name(name) {
        return Err(format!(
            "条目名字 `{name}` 不合法：要求 ^[a-z][a-z0-9_.-]{{0,47}}$（§1.1）"
        ));
    }
    Ok(())
}

/// §1.1 的 `<name>` 形状：`^[a-z][a-z0-9_.-]{0,47}$`。
fn is_valid_item_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 48 {
        return false;
    }
    if !bytes[0].is_ascii_lowercase() {
        return false;
    }
    bytes.iter().skip(1).all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'.' | b'-')
    })
}

/// 命令 id 必须是已注册命令（内置 230 条或插件命令表）。
fn check_command(command: &str, context: &UiValidationContext<'_>) -> Result<(), String> {
    if context.command_is_registered(command) {
        Ok(())
    } else {
        Err(format!(
            "命令 id `{command}` 未注册：菜单/工具栏只能引用已注册命令（内置或插件命令表；§1.1）"
        ))
    }
}

/// icon 名：长度上限 + 白名单（§2.4）。
fn check_icon(icon: &str) -> Result<(), String> {
    if icon.chars().count() > MAX_UI_ICON_NAME_CHARS {
        return Err(format!(
            "icon 名 `{icon}` 超过 {MAX_UI_ICON_NAME_CHARS} 字符上限（§2.3）"
        ));
    }
    if UI_ICON_WHITELIST.contains(&icon) {
        Ok(())
    } else {
        Err(format!(
            "未知 icon `{icon}`：只允许内置白名单（§2.4；不接受路径/URL/data URI）"
        ))
    }
}

/// `order` 范围（§1.1）。
fn check_order(order: i32, field: &str) -> Result<(), String> {
    if (UI_ORDER_MIN..=UI_ORDER_MAX).contains(&order) {
        Ok(())
    } else {
        Err(format!(
            "{field} = {order} 越界：只允许 {UI_ORDER_MIN}..={UI_ORDER_MAX}（§1.1）"
        ))
    }
}

/// `when` 谓词：长度（§2.3）+ T-064 解析器 + §2.2 的 3 种单谓词。
fn check_ui_when(predicate: &str, field: &str) -> Result<(), String> {
    parse_ui_when(predicate)
        .map(|_| ())
        .map_err(|error| format!("{field} 非法：{error}"))
}

/// title/name 的 i18n 映射：locale → 文案；每条 1..=max_chars 字符；至少含 `en` 或 `"*"`。
fn parse_i18n_text(
    value: &JsonValue,
    max_chars: usize,
    field: &str,
) -> Result<BTreeMap<String, String>, String> {
    let Some(entries) = value.as_object() else {
        return Err(format!("{field} 必须是 locale → 文案的对象（§1）"));
    };
    if entries.is_empty() {
        return Err(format!("{field} 不能为空对象（§1）"));
    }
    let mut text = BTreeMap::new();
    for (locale, raw) in entries {
        if locale.is_empty() {
            return Err(format!("{field} 里有空的 locale 键（§1）"));
        }
        if locale.chars().any(char::is_control) {
            return Err(format!("{field} 的 locale 键 `{locale}` 含控制字符（§1）"));
        }
        let Some(raw_text) = raw.as_str() else {
            return Err(format!(
                "{field} 的 locale `{locale}` 的值必须是字符串（§1）"
            ));
        };
        if raw_text.is_empty() {
            return Err(format!(
                "{field} 的 locale `{locale}` 文案为空（要求 1–{max_chars} 字符）"
            ));
        }
        if raw_text.chars().count() > max_chars {
            return Err(format!(
                "{field} 的 locale `{locale}` 文案超过 {max_chars} 字符（§2.3）"
            ));
        }
        text.insert(locale.clone(), raw_text.to_string());
    }
    if !text.contains_key("en") && !text.contains_key("*") {
        return Err(format!(
            "{field} 至少含 `en` 或 `\"*\"` 之一（§1.1；否则用户可能看到 id）"
        ));
    }
    Ok(text)
}

// ─────────────────────────────────────────────────────────────────────────────
// JSON 对象上的小工具（全部无 panic：`get` / `match` / `Option`）
// ─────────────────────────────────────────────────────────────────────────────

/// 取对象字段。
fn object_field<'a>(object: &'a [(String, JsonValue)], key: &str) -> Option<&'a JsonValue> {
    object
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

/// 找未知字段：返回第一条 `MT-7001` 的 detail；没有未知字段返回 `None`。
fn unknown_field(object: &[(String, JsonValue)], allowed: &[&str]) -> Option<String> {
    object
        .iter()
        .map(|(name, _)| name)
        .find(|name| !allowed.contains(&name.as_str()))
        .map(|name| {
            format!(
                "未知字段 `{name}`：严格解析只认 {}（§2.1）",
                allowed.join(" / ")
            )
        })
}

/// 必填字段（值必须是字符串）。
fn require_string<'a>(object: &'a [(String, JsonValue)], key: &str) -> Result<&'a str, String> {
    let Some(value) = object_field(object, key) else {
        return Err(format!("缺必填字段 `{key}`（§1）"));
    };
    value
        .as_str()
        .ok_or_else(|| format!("字段 `{key}` 必须是字符串（§1）"))
}

/// 取必填字段的值（任意类型）。
fn require_field<'a>(
    object: &'a [(String, JsonValue)],
    key: &str,
) -> Result<&'a JsonValue, String> {
    object_field(object, key).ok_or_else(|| format!("缺必填字段 `{key}`（§1）"))
}

/// 选填字段（值必须是字符串）。
fn optional_string<'a>(
    object: &'a [(String, JsonValue)],
    key: &str,
) -> Result<Option<&'a str>, String> {
    match object_field(object, key) {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .map(Some)
            .ok_or_else(|| format!("字段 `{key}` 必须是字符串（§1）")),
    }
}

/// 选填整数字段（浮点/字符串 → 拒）。
fn optional_int(object: &[(String, JsonValue)], key: &str) -> Result<Option<i32>, String> {
    match object_field(object, key) {
        None => Ok(None),
        Some(JsonValue::Int(raw)) => i32::try_from(*raw)
            .map(Some)
            .map_err(|_| format!("字段 `{key}` 的整数越界（§1）")),
        Some(_) => Err(format!("字段 `{key}` 必须是整数（§1）")),
    }
}

/// 数组字段（整份错误 `MT-7001`）。
fn expect_array<'a>(value: &'a JsonValue, key: &str) -> Result<&'a [JsonValue], UiError> {
    match value {
        JsonValue::Array(items) => Ok(items),
        _ => Err(UiError::new(
            UiErrorCode::DescriptorInvalid,
            format!("字段 `{key}` 必须是数组（§1）"),
        )),
    }
}

/// 条目 id 的"尽力而为"提取（用于 rejected 日志；读不到就 `None`）。
fn item_id_hint(value: &JsonValue) -> Option<String> {
    let object = value.as_object()?;
    object_field(object, "id")
        .and_then(JsonValue::as_str)
        .map(str::to_string)
}
