// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 桌面壳主题系统（S-16）：12 个语义色 token + 亮/暗两套内置主题 + `ui.conf` 持久化。
//!
//! 契约：`docs/dev/shell-ui-spec.md` §1（token 表与亮/暗值、`~/.config/matia/ui.conf`
//! 的 key=value 格式）；token **名字**与 `docs/dev/plugin-ui-extension.md` §1.3 逐字相同
//! （本模块的 [`ThemeTokens::TOKEN_NAMES`] 就是那张表的机器可读副本）。
//!
//! # 边界（ADR-0022 §3.4）
//!
//! **主题只改色**：不改字号/字体/圆角/间距/布局。所以 [`Theme::visuals`] 的基线固定取
//! [`egui::Visuals::light`]（两套主题同一个基线），只覆盖颜色字段；两套主题之间除颜色与
//! `dark_mode` 之外没有差异。这样"亮/暗切换"不可能挪动任何控件位置，
//! 也就不可能触发重排/重光栅化（负控制见 `app.rs` 的
//! `test_theme_switch_does_not_rerasterize_paper`）。
//!
//! # 为什么手写 key=value
//!
//! 不引新依赖（不引 serde/ron/egui 的 persistence feature）。文件小、格式固定，
//! `theme=light|dark`、`sidebar=0|1`、`bottom_panel=0|1` 三行（页眉页脚开启时追加
//! `headers=1` 一行、插件被禁用时追加 `plugins_disabled=id1,id2` 一行；空/默认不写
//! ——**没有开启页眉页脚、没有禁用插件时文件字节与旧版逐字节相同**），
//! 非法值忽略（保留默认），文件不存在/读失败 → 全默认，**不 panic**（H1 精神）。
//!
//! # token → egui `Visuals` 的映射
//!
//! 12 个 token 落到 egui 的语义位上：面板/窗口底色、控件前景/背景、选区、光标、
//! 边框/焦点环、链接（强调色）。光标与选区的映射是给 `crate::edit_view` 用的：
//! 叠层绘制从 `painter.ctx().style().visuals` 取色（`ui.caret` → `text_cursor.stroke.color`，
//! `ui.selection` → `selection.bg_fill`），所以壳层不需要把主题再往里传一层。

use std::path::{Path, PathBuf};

use eframe::egui;
use matia_presenter::ui_desc::{Rgba, ThemeBase, ThemeContribution, ThemeTokenName};

/// 内置主题种类（v1 只有亮/暗两套；未知/缺失 → [`ThemeKind::Light`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ThemeKind {
    /// 亮色（默认）
    #[default]
    Light,
    /// 暗色
    Dark,
}

impl ThemeKind {
    /// `ui.conf` 里的字面值（`light` / `dark`）。
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// 解析 `ui.conf` 的 `theme` 值；未知值 → `None`（调用方保留默认）。
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }

    /// 另一套主题（活动栏的"主题切换"按钮用它）。
    pub(crate) fn toggled(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    /// 对应的 egui 主题语义（决定 `ctx.style()` 取哪份 style）。
    pub(crate) fn egui_theme(self) -> egui::Theme {
        match self {
            Self::Light => egui::Theme::Light,
            Self::Dark => egui::Theme::Dark,
        }
    }
}

/// `ui.conf` 里插件主题选择的引用（`theme=plugin:<plugin_id>:<theme_id>`）。
///
/// 为什么只存两个 id：主题的**完整 token 表**来自插件包（`[ui] themes` 描述符，加载期
/// 已严格校验），配置里重复存 token 会让"插件升级后配置仍旧"变成两个真源；
/// 启动时按 id 回插件表里查（`crate::plugins`），查不到就回退 light 并给状态栏提示
/// （规格 §3.3："禁用/卸载即消失，自动回退 base 内置主题"）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PluginThemeRef {
    /// 归属插件 id（`plugin.<plugin_id>.<name>` 的前缀来源）
    pub(crate) plugin_id: String,
    /// 主题描述符里的 `themes[].id`（`plugin.<plugin_id>.<name>`）
    pub(crate) theme_id: String,
}

impl PluginThemeRef {
    /// 序列化成 `ui.conf` 的 `theme=` 值：`plugin:<plugin_id>:<theme_id>`。
    ///
    /// 三个组件都不含 `:`（plugin_id 是反向域名、theme id 的 `<name>` 只允许
    /// `[a-z0-9_.-]`），所以用两个 `:` 分隔是无歧义的。
    pub(crate) fn encode(&self) -> String {
        format!("plugin:{}:{}", self.plugin_id, self.theme_id)
    }

    /// 从 `ui.conf` 的 `theme=` 值解析插件主题引用；不是插件形式 → `None`。
    ///
    /// **不 panic**：缺前缀/缺分隔符/任一侧为空都返回 `None`（调用方按"未知值"保留默认）。
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let body = raw.trim().strip_prefix("plugin:")?;
        let (plugin_id, theme_id) = body.split_once(':')?;
        if plugin_id.is_empty() || theme_id.is_empty() {
            return None;
        }
        Some(Self {
            plugin_id: plugin_id.to_string(),
            theme_id: theme_id.to_string(),
        })
    }
}

/// 12 个语义色 token（字段名 = spec token 名去掉 `ui.`、`.` 换成 `_`）。
///
/// 名字必须与 `docs/dev/plugin-ui-extension.md` §1.3 一致（见 [`ThemeTokens::TOKEN_NAMES`]），
/// 否则插件主题（T-V2）没法按名字覆盖。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ThemeTokens {
    /// `ui.bg.window`：窗口底色
    pub(crate) bg_window: egui::Color32,
    /// `ui.bg.panel`：面板/侧栏底色
    pub(crate) bg_panel: egui::Color32,
    /// `ui.bg.canvas`：画布（纸张周围）底色
    pub(crate) bg_canvas: egui::Color32,
    /// `ui.fg.primary`：主文字（界面文案）
    pub(crate) fg_primary: egui::Color32,
    /// `ui.fg.secondary`：次要文字
    pub(crate) fg_secondary: egui::Color32,
    /// `ui.fg.disabled`：禁用态文字
    pub(crate) fg_disabled: egui::Color32,
    /// `ui.accent`：强调色（品牌色；光标取它）
    pub(crate) accent: egui::Color32,
    /// `ui.selection`：选区底色（含 alpha；15% 强调色）
    pub(crate) selection: egui::Color32,
    /// `ui.border`：分隔线/边框
    pub(crate) border: egui::Color32,
    /// `ui.focus`：焦点环
    pub(crate) focus: egui::Color32,
    /// `ui.caret`：光标颜色（默认 = accent）
    pub(crate) caret: egui::Color32,
    /// `ui.status`：状态栏文字/提示
    pub(crate) status: egui::Color32,
}

impl ThemeTokens {
    /// token 全集的**名字**，顺序与 `plugin-ui-extension.md` §1.3 的表一致。
    ///
    /// 这是"12 个 token 名字逐字一致"这条契约的机器可读副本；`plugin-ui-extension.md`
    /// 的 JSON 主题解析（T-V2）应当复用这份表。
    ///
    /// 生产代码今天不按名字查 token（内置主题是编译期常量），但它是**契约的一部分**：
    /// `test_theme_tokens_light_dark_differ` 逐字钉住这 12 个名字；T-V2 落地时这是唯一
    /// 的名字清单，删掉会让插件主题的名字校验失去参照。
    #[allow(dead_code)]
    pub(crate) const TOKEN_NAMES: [&'static str; 12] = [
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
}

/// 一套主题：种类 + 12 个 token。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Theme {
    kind: ThemeKind,
    tokens: ThemeTokens,
}

impl Theme {
    /// 亮色主题（spec §1.1 的"亮色建议值"）。
    pub(crate) fn light() -> Self {
        Self {
            kind: ThemeKind::Light,
            tokens: ThemeTokens {
                bg_window: color("#F3F3F3"),
                bg_panel: color("#F8F8F8"),
                bg_canvas: color("#E8E8E8"),
                fg_primary: color("#1F1F1F"),
                fg_secondary: color("#6A6A6A"),
                fg_disabled: color("#A0A0A0"),
                accent: color("#0E639C"),
                selection: color("#0E639C26"),
                border: color("#D4D4D4"),
                focus: color("#0E639C"),
                caret: color("#0E639C"),
                status: color("#3C3C3C"),
            },
        }
    }

    /// 暗色主题（spec §1.1 的"暗色建议值"）。
    pub(crate) fn dark() -> Self {
        Self {
            kind: ThemeKind::Dark,
            tokens: ThemeTokens {
                bg_window: color("#1E1E1E"),
                bg_panel: color("#252526"),
                bg_canvas: color("#2D2D30"),
                fg_primary: color("#CCCCCC"),
                fg_secondary: color("#9D9D9D"),
                fg_disabled: color("#5A5A5A"),
                accent: color("#3794FF"),
                selection: color("#3794FF26"),
                border: color("#3C3C3C"),
                focus: color("#3794FF"),
                caret: color("#3794FF"),
                status: color("#CCCCCC"),
            },
        }
    }

    /// 按种类取内置主题。
    pub(crate) fn for_kind(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::Light => Self::light(),
            ThemeKind::Dark => Self::dark(),
        }
    }

    /// 插件主题 = 内置 `base` + 插件 `tokens` 覆盖（`plugin-ui-extension.md` §4.4：
    /// `内置 base（light/dark） → 插件 tokens（覆盖）`，**只覆盖、不删除**）。
    ///
    /// 为什么不直接调 `matia_presenter::ui_desc::merge_theme`：presenter 的 token 类型是
    /// [`Rgba`]（8 位/通道、非预乘），而本模块的 [`ThemeTokens`] 是 egui `Color32`
    /// （预乘存储）。把内置 base 先转过去再转回来，半透明 token（`ui.selection` 的
    /// `#RRGGBBAA`）会因预乘/反预乘取整而丢 1 个通道值——"未覆盖 token == base"的
    /// 内容等式不再成立。合并规则（只覆盖、不删除）与 presenter 一致，见本函数与
    /// presenter [`matia_presenter::ui_desc::merge_theme`] 的同款文档。
    pub(crate) fn for_plugin(contribution: &ThemeContribution) -> Self {
        let base = match contribution.base {
            ThemeBase::Light => ThemeKind::Light,
            ThemeBase::Dark => ThemeKind::Dark,
        };
        let mut tokens = Self::for_kind(base).tokens;
        for (token, color) in &contribution.tokens {
            set_token(&mut tokens, *token, from_rgba(*color));
        }
        Self { kind: base, tokens }
    }

    /// 主题种类。
    pub(crate) fn kind(&self) -> ThemeKind {
        self.kind
    }

    /// 12 个 token。
    pub(crate) fn tokens(&self) -> &ThemeTokens {
        &self.tokens
    }

    /// 12 个 token → egui 语义位。
    ///
    /// **只改颜色**：基线固定 `Visuals::light()`（与主题种类无关），布局相关字段
    /// （`button_frame` / `expansion` / `indent_has_left_vline` / `window_corner_radius` …）
    /// 全部保持亮色基线值，所以两套主题的形状/位置逐像素一致，只有颜色不同。
    pub(crate) fn visuals(&self) -> egui::Visuals {
        let t = &self.tokens;
        let mut v = egui::Visuals::light();
        v.dark_mode = self.kind == ThemeKind::Dark;
        v.override_text_color = None;
        v.window_fill = t.bg_window;
        v.panel_fill = t.bg_panel;
        v.extreme_bg_color = t.bg_canvas;
        v.code_bg_color = t.bg_panel;
        v.faint_bg_color = t.bg_panel;
        v.window_stroke = egui::Stroke::new(1.0, t.border);
        v.hyperlink_color = t.accent;
        v.weak_text_color = Some(t.fg_secondary);
        v.selection = egui::style::Selection {
            bg_fill: t.selection,
            stroke: egui::Stroke::new(1.0, t.focus),
        };
        v.text_cursor = egui::style::TextCursorStyle {
            // `ui.caret` 的唯一落点：`edit_view::draw_caret` 从这里取色。
            stroke: egui::Stroke::new(2.0, t.caret),
            ..Default::default()
        };
        v.widgets.noninteractive.bg_fill = t.bg_panel;
        v.widgets.noninteractive.weak_bg_fill = t.bg_panel;
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, t.border);
        v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, t.fg_primary);
        v.widgets.inactive.bg_fill = t.bg_panel;
        v.widgets.inactive.weak_bg_fill = t.bg_panel;
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, t.border);
        v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, t.fg_primary);
        v.widgets.hovered.bg_fill = t.selection;
        v.widgets.hovered.weak_bg_fill = t.selection;
        v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, t.focus);
        v.widgets.hovered.fg_stroke = egui::Stroke::new(1.5, t.fg_primary);
        v.widgets.active.bg_fill = t.selection;
        v.widgets.active.weak_bg_fill = t.selection;
        v.widgets.active.bg_stroke = egui::Stroke::new(1.0, t.focus);
        v.widgets.active.fg_stroke = egui::Stroke::new(2.0, t.accent);
        v.widgets.open.bg_fill = t.bg_panel;
        v.widgets.open.weak_bg_fill = t.bg_panel;
        v.widgets.open.bg_stroke = egui::Stroke::new(1.0, t.border);
        v.widgets.open.fg_stroke = egui::Stroke::new(1.0, t.fg_primary);
        v
    }
}

/// 解析 `#RGB` / `#RRGGBB` / `#RRGGBBAA`（十六进制，大小写均可）；非法 → `None`。
///
/// 解析的是 **sRGB 非预乘**值（`#RRGGBBAA` 的 alpha 是 0..255 的不透明度），
/// 存进 `Color32` 时由 `from_rgba_unmultiplied` 预乘——这样 `#0E639C26` 的语义就是
/// "14,99,156 的强调色、15% 不透明度"，与 spec 的"选区底色（含 alpha）"一致。
pub(crate) fn parse_color(raw: &str) -> Option<egui::Color32> {
    let body = raw.trim().strip_prefix('#')?;
    if !body.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match body.len() {
        3 => {
            let r = hex_nibble(body, 0)?.saturating_mul(17);
            let g = hex_nibble(body, 1)?.saturating_mul(17);
            let b = hex_nibble(body, 2)?.saturating_mul(17);
            Some(egui::Color32::from_rgb(r, g, b))
        }
        6 => {
            let r = hex_byte(body, 0)?;
            let g = hex_byte(body, 2)?;
            let b = hex_byte(body, 4)?;
            Some(egui::Color32::from_rgb(r, g, b))
        }
        8 => {
            let r = hex_byte(body, 0)?;
            let g = hex_byte(body, 2)?;
            let b = hex_byte(body, 4)?;
            let a = hex_byte(body, 6)?;
            Some(egui::Color32::from_rgba_unmultiplied(r, g, b, a))
        }
        _ => None,
    }
}

/// 表里的字面色 → `Color32`；解析失败退回黑色。
///
/// 内置主题的 12 个值来自 spec 表（合法值），由 `test_theme_tokens_light_dark_differ`
/// 逐项钉住；这里的 `unwrap_or` 只是"绝不在生产路径 panic"的兜底，不是验收手段。
fn color(raw: &str) -> egui::Color32 {
    parse_color(raw).unwrap_or(egui::Color32::BLACK)
}

/// presenter 的 [`Rgba`]（非预乘 sRGB）→ egui `Color32`（预乘存储）。
///
/// 与 [`parse_color`] 的 `#RRGGBBAA` 分支**同一条语义**（`from_rgba_unmultiplied`），
/// 所以插件主题 JSON 里的同一个字面值经两条路径得到逐字节相同的 `Color32`。
fn from_rgba(color: Rgba) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

/// 用 presenter 的 token 名把单个色写进 [`ThemeTokens`]（名字唯一真源的映射点）。
///
/// 12 个分支与 [`ThemeTokens`] 的 12 个字段一一对应；presenter 侧枚举已保证不会出现
/// 未知 token（未知 token 在描述符校验层就被拒，`MT-7001`）。
fn set_token(tokens: &mut ThemeTokens, token: ThemeTokenName, color: egui::Color32) {
    match token {
        ThemeTokenName::BgWindow => tokens.bg_window = color,
        ThemeTokenName::BgPanel => tokens.bg_panel = color,
        ThemeTokenName::BgCanvas => tokens.bg_canvas = color,
        ThemeTokenName::FgPrimary => tokens.fg_primary = color,
        ThemeTokenName::FgSecondary => tokens.fg_secondary = color,
        ThemeTokenName::FgDisabled => tokens.fg_disabled = color,
        ThemeTokenName::Accent => tokens.accent = color,
        ThemeTokenName::Selection => tokens.selection = color,
        ThemeTokenName::Border => tokens.border = color,
        ThemeTokenName::Focus => tokens.focus = color,
        ThemeTokenName::Caret => tokens.caret = color,
        ThemeTokenName::Status => tokens.status = color,
    }
}

/// 取 `body[start]` 的十六进制半字节（0..=15）；越界 → `None`（不会 panic）。
fn hex_nibble(body: &str, start: usize) -> Option<u8> {
    let c = body.as_bytes().get(start)?;
    let digit = (*c as char).to_digit(16)?;
    Some(digit as u8)
}

/// 取 `body[start..start + 2]` 的十六进制字节；越界/非法 → `None`（不会 panic）。
fn hex_byte(body: &str, start: usize) -> Option<u8> {
    let hi = hex_nibble(body, start)?;
    let lo = hex_nibble(body, start.saturating_add(1))?;
    Some(hi.saturating_mul(16).saturating_add(lo))
}

/// UI 配置（`~/.config/matia/ui.conf`）：主题 + 两块可折叠区域的可见性。
///
/// `theme` 是**生效基线**（light/dark）；`plugin_theme` 非空时表示用户显式选了
/// 某套插件主题（§3.3：用户显式操作才生效），实际配色 = `theme` 基线 + 插件 tokens。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UiConfig {
    /// 主题基线（`light` / `dark`；插件主题生效时 = 它的 `base`）
    pub(crate) theme: ThemeKind,
    /// 叠加的插件主题引用（`None` = 只用内置主题）
    pub(crate) plugin_theme: Option<PluginThemeRef>,
    /// 被用户显式禁用的插件 id（**字典序、去重**；空 = 全部启用）。
    ///
    /// 口径（`plugin-ui-extension.md` §3.3/§3.4）：禁用即移除该插件的全部 UI 贡献
    /// （菜单/命令/主题）；被禁用插件正在生效的主题在禁用那一刻自动回退内置亮色。
    /// 持久化成 `plugins_disabled=id1,id2` 一行；空集合**不写这一行**，
    /// 所以没有禁用插件时 `ui.conf` 与旧版逐字节相同（向后兼容）。
    pub(crate) plugins_disabled: Vec<String>,
    /// 侧栏（大纲）是否显示
    pub(crate) sidebar: bool,
    /// 底部面板是否显示（默认隐藏）
    pub(crate) bottom_panel: bool,
    /// 页眉页脚是否启用（`headers=1`；默认 `0`，**没有这一行也按 0**）。
    ///
    /// 与"文档内容"无关，是这份工作区的导出选项：`1` 时桌面壳打开文档后用
    /// `layout_with_furniture` 排版（书名取 manifest title），GUI 画页眉页脚。
    /// 默认 `0` ⇒ 打开/重排入口与改前逐字段相同（既有字节与时序不变）。
    pub(crate) headers: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: ThemeKind::Light,
            plugin_theme: None,
            plugins_disabled: Vec::new(),
            sidebar: true,
            bottom_panel: false,
            headers: false,
        }
    }
}

impl UiConfig {
    /// 插件 id 是否在禁用名单里（空名单 = 全部启用）。
    pub(crate) fn plugin_disabled(&self, plugin_id: &str) -> bool {
        self.plugins_disabled
            .iter()
            .any(|disabled| disabled == plugin_id)
    }

    /// 设置插件启用状态：禁用 → 插入并保持**字典序、去重**（确定性写盘）；
    /// 启用 → 从名单里删除。返回名单是否真的变了（调用方据此决定是否重算主题/写盘）。
    pub(crate) fn set_plugin_disabled(&mut self, plugin_id: &str, disabled: bool) -> bool {
        let before = self.plugins_disabled.len();
        if disabled {
            if !self.plugin_disabled(plugin_id) {
                self.plugins_disabled.push(plugin_id.to_string());
                self.plugins_disabled.sort();
            }
        } else {
            self.plugins_disabled.retain(|id| id != plugin_id);
        }
        self.plugins_disabled.len() != before
    }

    /// 序列化成 `key=value` 文本（写盘格式；`load` 与它互逆）。
    pub(crate) fn encode(&self) -> String {
        let theme = match &self.plugin_theme {
            Some(reference) => reference.encode(),
            None => self.theme.name().to_string(),
        };
        let mut text = format!(
            "theme={}\nsidebar={}\nbottom_panel={}\n",
            theme,
            u8::from(self.sidebar),
            u8::from(self.bottom_panel)
        );
        // 默认 0 不写行：没有开启页眉页脚时文件字节与旧版**逐字节相同**（向后兼容），
        // `load` 对缺失行按 `false` 处理。顺序固定在 `plugins_disabled` 之前。
        if self.headers {
            text.push_str("headers=1\n");
        }
        // 空集合不写行：没有禁用插件时文件字节与旧版逐字节相同（向后兼容）。
        if !self.plugins_disabled.is_empty() {
            text.push_str(&format!(
                "plugins_disabled={}\n",
                self.plugins_disabled.join(",")
            ));
        }
        text
    }

    /// 读配置：文件不存在/读失败/坏行 → 对应项保留默认值，**不 panic**。
    ///
    /// 逐行解析：只认 `theme` / `sidebar` / `bottom_panel` / `headers`（及
    /// `plugins_disabled`）几个键；未知键、
    /// 空行、`#` 注释、非法值一律忽略。整份文件是垃圾时结果就是 [`UiConfig::default`]。
    pub(crate) fn load(path: &Path) -> Self {
        let mut config = Self::default();
        let Ok(text) = std::fs::read_to_string(path) else {
            return config; // 不存在/读不了：全默认
        };
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            match key {
                "theme" => {
                    if let Some(kind) = ThemeKind::parse(value) {
                        config.theme = kind;
                        config.plugin_theme = None;
                    } else if let Some(reference) = PluginThemeRef::parse(value) {
                        // 基线 kind 要等启动时回插件表里查到主题的 `base` 才同步
                        // （见 `crate::app::MatiaApp::resolve_effective_theme`）。
                        config.plugin_theme = Some(reference);
                    }
                }
                "sidebar" => {
                    if let Some(on) = parse_bool01(value) {
                        config.sidebar = on;
                    }
                }
                "bottom_panel" => {
                    if let Some(on) = parse_bool01(value) {
                        config.bottom_panel = on;
                    }
                }
                "headers" => {
                    if let Some(on) = parse_bool01(value) {
                        config.headers = on;
                    }
                }
                "plugins_disabled" => {
                    // 逗号分隔的插件 id；空片段忽略（`plugins_disabled=` 等价于空名单）。
                    // 读回后排序去重 = 与写盘时同一个不变量（手改乱序文件也不破坏确定性），
                    // 不 panic、不校验 id 形状
                    // （形状非法只影响"这个 id 永不匹配任何插件"，看不到插件所以无副作用）。
                    config.plugins_disabled = value
                        .split(',')
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(str::to_string)
                        .collect();
                    config.plugins_disabled.sort();
                    config.plugins_disabled.dedup();
                }
                _ => {}
            }
        }
        config
    }

    /// 写配置：自动建父目录；失败返回错误字符串（调用方写进状态栏，不 panic）。
    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("建目录 {} 失败：{e}", parent.display()))?;
        }
        std::fs::write(path, self.encode()).map_err(|e| format!("写 {} 失败：{e}", path.display()))
    }

    /// 默认配置路径：`$HOME/.config/matia/ui.conf`；设置了 `XDG_CONFIG_HOME` 时优先用它。
    ///
    /// 拿不到 HOME/XDG 环境变量 → `None`：调用方进入"不持久化"模式（不能 panic）。
    pub(crate) fn default_path() -> Option<PathBuf> {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return Some(PathBuf::from(xdg).join("matia").join("ui.conf"));
            }
        }
        let home = std::env::var_os("HOME")?;
        if home.is_empty() {
            return None;
        }
        Some(
            PathBuf::from(home)
                .join(".config")
                .join("matia")
                .join("ui.conf"),
        )
    }
}

/// `0` / `1` → `Some(bool)`；其它值 → `None`（保留默认）。
fn parse_bool01(raw: &str) -> Option<bool> {
    match raw {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 临时文件路径（不碰 HOME；同一进程内用纳秒去重）。
    fn temp_path(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("matia-tv1-{tag}-{}-{nanos}", std::process::id()))
    }

    fn rgb(r: u8, g: u8, b: u8) -> egui::Color32 {
        egui::Color32::from_rgb(r, g, b)
    }

    #[test]
    fn test_theme_tokens_light_dark_differ() {
        // 期望值来自 spec 表（docs/dev/shell-ui-spec.md §1.1），**逐 token 写死**：
        // 不从 Theme 自己反推，避免"把实现抄成期望值"的同义反复。
        let light = Theme::light();
        let dark = Theme::dark();
        let lt = light.tokens();
        let dt = dark.tokens();
        let want_light = [
            ("ui.bg.window", lt.bg_window, rgb(0xF3, 0xF3, 0xF3)),
            ("ui.bg.panel", lt.bg_panel, rgb(0xF8, 0xF8, 0xF8)),
            ("ui.bg.canvas", lt.bg_canvas, rgb(0xE8, 0xE8, 0xE8)),
            ("ui.fg.primary", lt.fg_primary, rgb(0x1F, 0x1F, 0x1F)),
            ("ui.fg.secondary", lt.fg_secondary, rgb(0x6A, 0x6A, 0x6A)),
            ("ui.fg.disabled", lt.fg_disabled, rgb(0xA0, 0xA0, 0xA0)),
            ("ui.accent", lt.accent, rgb(0x0E, 0x63, 0x9C)),
            (
                "ui.selection",
                lt.selection,
                egui::Color32::from_rgba_unmultiplied(0x0E, 0x63, 0x9C, 0x26),
            ),
            ("ui.border", lt.border, rgb(0xD4, 0xD4, 0xD4)),
            ("ui.focus", lt.focus, rgb(0x0E, 0x63, 0x9C)),
            ("ui.caret", lt.caret, rgb(0x0E, 0x63, 0x9C)),
            ("ui.status", lt.status, rgb(0x3C, 0x3C, 0x3C)),
        ];
        for (name, got, want) in want_light {
            assert_eq!(got, want, "亮色 token {name} 与 spec 表不一致");
        }
        let want_dark = [
            ("ui.bg.window", dt.bg_window, rgb(0x1E, 0x1E, 0x1E)),
            ("ui.bg.panel", dt.bg_panel, rgb(0x25, 0x25, 0x26)),
            ("ui.bg.canvas", dt.bg_canvas, rgb(0x2D, 0x2D, 0x30)),
            ("ui.fg.primary", dt.fg_primary, rgb(0xCC, 0xCC, 0xCC)),
            ("ui.fg.secondary", dt.fg_secondary, rgb(0x9D, 0x9D, 0x9D)),
            ("ui.fg.disabled", dt.fg_disabled, rgb(0x5A, 0x5A, 0x5A)),
            ("ui.accent", dt.accent, rgb(0x37, 0x94, 0xFF)),
            (
                "ui.selection",
                dt.selection,
                egui::Color32::from_rgba_unmultiplied(0x37, 0x94, 0xFF, 0x26),
            ),
            ("ui.border", dt.border, rgb(0x3C, 0x3C, 0x3C)),
            ("ui.focus", dt.focus, rgb(0x37, 0x94, 0xFF)),
            ("ui.caret", dt.caret, rgb(0x37, 0x94, 0xFF)),
            ("ui.status", dt.status, rgb(0xCC, 0xCC, 0xCC)),
        ];
        for (name, got, want) in want_dark {
            assert_eq!(got, want, "暗色 token {name} 与 spec 表不一致");
        }

        // 逐 token 亮/暗必须不同（12/12，不是"大部分不同"）。
        let pairs = [
            ("bg_window", lt.bg_window, dt.bg_window),
            ("bg_panel", lt.bg_panel, dt.bg_panel),
            ("bg_canvas", lt.bg_canvas, dt.bg_canvas),
            ("fg_primary", lt.fg_primary, dt.fg_primary),
            ("fg_secondary", lt.fg_secondary, dt.fg_secondary),
            ("fg_disabled", lt.fg_disabled, dt.fg_disabled),
            ("accent", lt.accent, dt.accent),
            ("selection", lt.selection, dt.selection),
            ("border", lt.border, dt.border),
            ("focus", lt.focus, dt.focus),
            ("caret", lt.caret, dt.caret),
            ("status", lt.status, dt.status),
        ];
        for (name, l, d) in pairs {
            assert_ne!(l, d, "token {name} 的亮/暗值必须不同");
        }

        // 默认配置成立的关系：caret == accent（spec §1.1 "默认 = accent"）。
        let default_theme = Theme::for_kind(UiConfig::default().theme);
        assert_eq!(
            default_theme.tokens().caret,
            default_theme.tokens().accent,
            "默认主题的 ui.caret 必须等于 ui.accent"
        );
        assert_eq!(lt.caret, lt.accent, "亮色主题 ui.caret 必须等于 ui.accent");
        assert_eq!(dt.caret, dt.accent, "暗色主题 ui.caret 必须等于 ui.accent");

        // 选区 = 15% 量级强调色：alpha 0x26 ≈ 15%，且与 accent 同色相。
        assert_eq!(lt.selection.a(), 0x26, "亮色选区 alpha 必须是 0x26（15%）");
        assert_eq!(dt.selection.a(), 0x26, "暗色选区 alpha 必须是 0x26（15%）");
        // 选区的**非 alpha 语义**必须来自 accent（预乘存储值由 ecolor 的 sRGB→linear
        // 查表决定，不在这里手算），所以只钉"暗色选区透明、但确实由 accent 派生"。
        assert!(
            lt.selection != egui::Color32::TRANSPARENT
                && dt.selection != egui::Color32::TRANSPARENT,
            "选区色不得是透明（否则高亮不可见）"
        );

        // token 名字全集与 plugin-ui-extension §1.3 逐字一致（12 个，无增无减）。
        assert_eq!(
            ThemeTokens::TOKEN_NAMES,
            [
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
            ],
            "12 个 token 名字必须与 plugin-ui-extension.md §1.3 逐字相同"
        );

        // 颜色解析：三种合法格式（大小写均可）+ 四种非法输入。
        assert_eq!(parse_color("#FFF"), Some(rgb(0xFF, 0xFF, 0xFF)));
        assert_eq!(parse_color("#0e639c"), Some(rgb(0x0E, 0x63, 0x9C)));
        assert_eq!(
            parse_color("#0E639C26"),
            Some(egui::Color32::from_rgba_unmultiplied(
                0x0E, 0x63, 0x9C, 0x26
            ))
        );
        // 三个合法值都能从 spec 表的字面值解析出来（内置主题用的就是这条路径）。
        for raw in ["#F3F3F3", "#E8E8E8", "#0E639C26"] {
            assert!(
                parse_color(raw).is_some(),
                "spec 里的合法颜色 {raw} 必须能解析"
            );
        }
        for bad in [
            "",
            "#",
            "#12",
            "#12345",
            "#GGGGGG",
            "F3F3F3",
            "#1234567",
            "#123456789",
        ] {
            assert_eq!(parse_color(bad), None, "非法颜色 {bad:?} 必须被拒绝");
        }

        // 主题视觉仍然是"两套主题形状一致、只有颜色不同"：布局相关字段逐项相同。
        let lv = light.visuals();
        let dv = dark.visuals();
        assert_eq!(lv.button_frame, dv.button_frame, "主题不得改控件框架");
        assert_eq!(
            lv.window_corner_radius, dv.window_corner_radius,
            "主题不得改圆角"
        );
        assert_eq!(
            lv.text_cursor.stroke.width, dv.text_cursor.stroke.width,
            "主题不得改光标宽度"
        );
        assert_eq!(lv.indent_has_left_vline, dv.indent_has_left_vline);
        assert_ne!(lv.panel_fill, dv.panel_fill, "两套主题的面板底色必须不同");
        assert_eq!(
            lv.panel_fill, lt.bg_panel,
            "ui.bg.panel 必须落到 panel_fill"
        );
        assert_eq!(
            lv.text_cursor.stroke.color, lt.caret,
            "ui.caret 必须落到 text_cursor.stroke.color"
        );
        assert_eq!(
            lv.selection.bg_fill, lt.selection,
            "ui.selection 必须落到 selection.bg_fill"
        );
        assert_eq!(
            lv.window_fill, lt.bg_window,
            "ui.bg.window 必须落到 window_fill"
        );
    }

    #[test]
    fn test_theme_persist_roundtrip() {
        let dir = temp_path("ui-conf");
        let path = dir.join("matia").join("ui.conf");

        // ① 默认值：theme=light / sidebar=1 / bottom_panel=0。
        assert_eq!(
            UiConfig::default(),
            UiConfig {
                theme: ThemeKind::Light,
                plugin_theme: None,
                plugins_disabled: Vec::new(),
                sidebar: true,
                bottom_panel: false,
                headers: false,
            },
            "默认配置必须是 theme=light sidebar=1 bottom_panel=0"
        );
        assert_eq!(
            UiConfig::default().encode(),
            "theme=light\nsidebar=1\nbottom_panel=0\n"
        );

        // ② 写 → 读：逐字段相等。
        let want = UiConfig {
            theme: ThemeKind::Dark,
            plugin_theme: None,
            plugins_disabled: Vec::new(),
            sidebar: false,
            bottom_panel: true,
            headers: false,
        };
        let saved = want.save(&path);
        assert!(saved.is_ok(), "写 ui.conf 失败：{saved:?}");
        let got = UiConfig::load(&path);
        assert_eq!(got.theme, want.theme, "theme 往返必须相等");
        assert_eq!(got.sidebar, want.sidebar, "sidebar 往返必须相等");
        assert_eq!(
            got.bottom_panel, want.bottom_panel,
            "bottom_panel 往返必须相等"
        );

        // ②b 插件主题选择：`theme=plugin:<plugin_id>:<theme_id>` 必须是同一行的往返，
        // 不能被当成未知值悄悄丢掉（§3.3 的"用户显式选择"必须持久化）。
        let want_plugin = UiConfig {
            theme: ThemeKind::Dark,
            plugin_theme: Some(PluginThemeRef {
                plugin_id: "com.example.jiaofu".to_string(),
                theme_id: "plugin.com.example.jiaofu.theme.slate".to_string(),
            }),
            plugins_disabled: Vec::new(),
            sidebar: true,
            bottom_panel: false,
            headers: false,
        };
        assert_eq!(
            want_plugin.encode(),
            "theme=plugin:com.example.jiaofu:plugin.com.example.jiaofu.theme.slate\n\
             sidebar=1\nbottom_panel=0\n",
            "插件主题必须写成 theme=plugin:<plugin_id>:<theme_id>"
        );
        assert!(want_plugin.save(&path).is_ok());
        let loaded_plugin = UiConfig::load(&path);
        assert_eq!(
            loaded_plugin.plugin_theme, want_plugin.plugin_theme,
            "插件主题引用写→读必须逐字段相等"
        );
        assert_eq!(loaded_plugin.sidebar, want_plugin.sidebar);
        assert_eq!(loaded_plugin.bottom_panel, want_plugin.bottom_panel);
        // 插件行不携带 base（base 来自插件主题描述符，启动时解析）；编码必须逐字节稳定。
        assert_eq!(
            loaded_plugin.encode(),
            want_plugin.encode(),
            "插件主题配置的编码必须逐字节稳定（base 由启动时解析补全）"
        );
        // 非法插件形式：不 panic、不算插件主题（保留默认）。
        assert_eq!(PluginThemeRef::parse("plugin:"), None);
        assert_eq!(PluginThemeRef::parse("plugin::x"), None);
        assert_eq!(PluginThemeRef::parse("light"), None);
        assert_eq!(
            PluginThemeRef::parse("plugin:a:b"),
            Some(PluginThemeRef {
                plugin_id: "a".to_string(),
                theme_id: "b".to_string(),
            })
        );

        // ②c 插件启用/禁用名单（T-V2 第二阶段）：空集合**不写行**（向后兼容），
        // 非空写成 `plugins_disabled=id1,id2`（字典序）且写→读逐字段相等。
        let mut disabled_cfg = UiConfig::default();
        assert_eq!(
            disabled_cfg.encode(),
            "theme=light\nsidebar=1\nbottom_panel=0\n",
            "没有禁用插件时 ui.conf 必须**不出现** plugins_disabled 行（字节级向后兼容）"
        );
        assert!(!disabled_cfg.plugin_disabled("com.example.a"));
        // 乱序插入 → 字典序；重复插入是幂等的且返回"没变"。
        assert!(disabled_cfg.set_plugin_disabled("com.example.b", true));
        assert!(disabled_cfg.set_plugin_disabled("com.example.a", true));
        assert!(
            !disabled_cfg.set_plugin_disabled("com.example.b", true),
            "重复禁用同一个插件必须返回 false（不重复写、名单不变）"
        );
        assert_eq!(
            disabled_cfg.plugins_disabled,
            vec!["com.example.a".to_string(), "com.example.b".to_string()],
            "禁用名单必须按字典序保存（确定性写盘，STD-T02）"
        );
        assert_eq!(
            disabled_cfg.encode(),
            "theme=light\nsidebar=1\nbottom_panel=0\n\
             plugins_disabled=com.example.a,com.example.b\n",
            "禁用名单必须写在一行、逗号分隔、排在末尾"
        );
        assert!(disabled_cfg.save(&path).is_ok());
        assert_eq!(
            UiConfig::load(&path),
            disabled_cfg,
            "plugins_disabled 写→读必须逐字段相等"
        );
        // 重新启用 → 从名单删除并恢复"不写行"。
        assert!(disabled_cfg.set_plugin_disabled("com.example.a", false));
        assert!(!disabled_cfg.plugin_disabled("com.example.a"));
        assert_eq!(
            disabled_cfg.encode(),
            "theme=light\nsidebar=1\nbottom_panel=0\n\
             plugins_disabled=com.example.b\n",
            "启用后只删除对应 id，其它 id 保持"
        );
        // 逗号列表里的空片段/空白必须被忽略（`plugins_disabled=` 等价于空名单）。
        let blank = dir.join("blank-disabled.conf");
        assert!(std::fs::write(&blank, "plugins_disabled= , ,\n").is_ok());
        assert_eq!(
            UiConfig::load(&blank).plugins_disabled,
            Vec::<String>::new(),
            "空片段不得进禁用名单"
        );

        // ③ 损坏文件 → 全默认且不 panic（乱码、非法值、坏行、控制字符都算）。
        let bad = dir.join("bad.conf");
        let bad_text =
            "theme=neon\nsidebar=2\nbottom_panel=maybe\n这不是 key=value\n\u{0}\u{1}=x\n# 注释行\n";
        assert!(std::fs::write(&bad, bad_text).is_ok());
        assert_eq!(
            UiConfig::load(&bad),
            UiConfig::default(),
            "损坏文件必须回落到全默认"
        );

        // ④ 半合法文件：合法的项生效，非法项保留默认。
        let mixed = dir.join("mixed.conf");
        assert!(std::fs::write(&mixed, "theme=dark\nsidebar=???\nunknown=1\n").is_ok());
        let mixed_cfg = UiConfig::load(&mixed);
        assert_eq!(mixed_cfg.theme, ThemeKind::Dark, "合法项必须生效");
        assert!(mixed_cfg.sidebar, "非法值必须保留默认（true）");
        assert!(!mixed_cfg.bottom_panel, "缺失项必须保留默认（false）");

        // ⑤ 文件不存在 → 默认（不是错误、不 panic）。
        assert_eq!(
            UiConfig::load(&dir.join("nope").join("missing.conf")),
            UiConfig::default()
        );

        // ⑥ 写失败路径返回 Err（父目录是个文件），不 panic。
        let blocker = dir.join("blocker");
        assert!(std::fs::write(&blocker, b"x").is_ok());
        let failed = want.save(&blocker.join("ui.conf"));
        assert!(failed.is_err(), "父目录不可建时必须返回 Err");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// V-2：`headers` 开关的读写契约——默认 `0`（不写行、缺行按 0），`1` 才写行；
    /// 非法值忽略保留默认；写→读逐字段相等（与 `theme`/`sidebar` 同一口径）。
    #[test]
    fn test_ui_config_headers_switch_is_opt_in() {
        let dir = temp_path("ui-conf-headers");
        let path = dir.join("matia").join("ui.conf");
        // ① 默认 false，且 encode **不出现** headers 行：既有 ui.conf 字节逐字节不变。
        assert!(!UiConfig::default().headers, "headers 默认必须是 0");
        assert!(
            !UiConfig::default().encode().contains("headers"),
            "默认配置不得写 headers 行（旧版 ui.conf 字节级兼容）"
        );
        // ② 旧文件没有该行 → 按 0（不是错误、不 panic）。
        std::fs::create_dir_all(path.parent().expect("父目录")).expect("建目录");
        std::fs::write(&path, "theme=dark\nsidebar=0\nbottom_panel=1\n").expect("写旧版 ui.conf");
        assert!(!UiConfig::load(&path).headers, "缺 headers 行必须按 0");
        // ③ 手写 headers=1 → 读成 true；写回带该行，写→读逐字段相等。
        std::fs::write(&path, "headers=1\n").expect("写 headers=1");
        let loaded = UiConfig::load(&path);
        assert!(loaded.headers, "headers=1 必须读成 true");
        assert_eq!(
            loaded.encode(),
            "theme=light\nsidebar=1\nbottom_panel=0\nheaders=1\n",
            "headers=1 必须写成独立一行、在 plugins_disabled 之前"
        );
        assert!(loaded.save(&path).is_ok(), "写 headers 配置必须成功");
        assert_eq!(UiConfig::load(&path), loaded, "headers 写→读必须逐字段相等");
        // ④ 非法值忽略（保留默认 false），不 panic。
        std::fs::write(&path, "headers=maybe\n").expect("写非法值");
        assert!(
            !UiConfig::load(&path).headers,
            "非法 headers 值必须保留默认 false"
        );
        // ⑤ headers=1 + 禁用插件：两行都写，headers 在前（确定性顺序）。
        let mut both = UiConfig {
            headers: true,
            ..UiConfig::default()
        };
        assert!(both.set_plugin_disabled("com.example.x", true));
        assert!(
            both.encode()
                .ends_with("headers=1\nplugins_disabled=com.example.x\n"),
            "headers 行必须在 plugins_disabled 之前：{}",
            both.encode()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
