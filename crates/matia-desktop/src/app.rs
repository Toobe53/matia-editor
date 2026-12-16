// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 桌面壳界面：**6 区布局**（VS Code 式）+ 主题系统 + 命令面板。
//!
//! 布局契约：`docs/dev/shell-ui-spec.md` §2（活动栏/侧栏/画布/底部面板/状态栏 + 菜单栏）；
//! 主题契约：同文档 §1（12 token，亮/暗两套，配置进 `~/.config/matia/ui.conf`）；
//! 命令面板：同文档 §3（Ctrl/Cmd+Shift+P，Esc 关闭，12 条上限）。
//!
//! | 区域 | 内容 | 数据来源 |
//! |---|---|---|
//! | 0 菜单栏 | 文件/编辑/插入/视图/**插件** 菜单 + 打开/导出/缩放 | `matia_presenter::commands::registry()` + `matia_i18n::t` + 插件 `[ui] menus` |
//! | 1 活动栏 | 打开/导出/主题切换/命令面板 4 个按钮（`ctrl/cmd+B`、`ctrl/cmd+J` 折叠） | 本模块的 dispatch |
//! | 2 侧栏 | 标题大纲（点击跳页）+ 页面参数 | `Tree.nodes` + `PageSetup` |
//! | 3 画布 | 分页版面、滚轮翻页、中键平移、缩放重光栅化 | `matia_core::raster::Renderer` → RGBA8 → egui 纹理 |
//! | 4 底部面板 | 一行状态/日志（**默认隐藏**，Ctrl/Cmd+J 展开） | `note` / `ShellEngine::status_text` |
//! | 5 状态栏 | 页码/字形数/排版耗时/预算判定/字体 | `LayoutResult` + `budget::check(PAGE_LAYOUT, ms)` |
//!
//! 区域可见性：`sidebar` / `bottom_panel` 存在 `ui.conf` 里（[`crate::ui_theme::UiConfig`]），
//! 切换后立即写回；写失败只进状态栏提示（不 panic）。6 区是否**处理**到记在
//! `regions_drawn`（折叠态也算处理，冒烟断言靠它）；**可见性**是
//! [`MatiaApp::regions_visible`]（`test_layout_regions_visibility` 靠它）。
//!
//! # 主题
//!
//! 主题只有颜色（12 个 token，`crate::ui_theme`）：字号/字体/圆角/间距/布局全部不动
//! （ADR-0022 §3.4）。每帧 `draw()` 顶部把当前主题应用到 `egui::Context`（只在变化时
//! `set_style`，避免每帧重建 style）；光标/选区叠层从 `Visuals` 取色（`edit_view`），
//! 所以**主题切换不重排、不重光栅化**（负控制 `test_theme_switch_does_not_rerasterize_paper`）。
//!
//! # 命令面板
//!
//! 状态机与过滤在 `crate::palette`（纯逻辑），本模块负责快捷键（`handle_shortcuts`）、
//! 顶部居中浮层绘制（`command_palette`）与执行（`execute_palette_selected`）。
//! 已实现命令（`file.open` / `file.export.pdf` / `file.save` / `file.save_as`）真的执行；
//! 230 条占位命令**不静默失败**：
//! 面板关闭 + 状态栏"未实现（占位命令）"。
//!
//! # 与窗口的关系
//!
//! [`MatiaApp::ui`] 是**唯一**的界面代码。窗口入口（`eframe::App::update`）与无头入口
//! （`smoke.rs` 用 `egui::Context::run` 调它）走的是同一个函数，所以无头 PNG 里看到的
//! 就是窗口里看到的（见 `headless.rs` 模块文档）。
//!
//! # 刻意没做的（§2.5）
//!
//! 不做多窗口；不做 AI 面板；不做 RTL 界面排布（阿语文案已能切换，方向翻转属 M2）。
//!
//! # 光标（T-E5）
//!
//! 光标是**矢量叠层**（`crate::edit_view`），画在引擎纹理之上、纸张矩形之内，
//! 不进纹理、不进 PDF（编辑层规格 §4.2）。T-E6 起插入点由编辑事件驱动（点击定位 /
//! 键盘移动 / IME 提交），插入点的**真值**在 `crate::editor::Editor`（节点 id + 字节）。
//!
//! # 编辑闭环（T-E6 + 本轮补齐）
//!
//! 画布把指针/键盘/IME 事件交给 [`crate::editor::Editor`]（可无头注入的事件入口，
//! 规格 §4.4）；`EditorOutcome.relayout == true` 时把编辑器的 `Tree` 搬进引擎
//! （`ShellEngine::set_tree`）并重排（有脏块集走增量 `relayout_dirty`，否则全量）。预编辑串
//! 与光标都是矢量叠层（不重光栅化文字像素）。
//!
//! **选区高亮**（§3.3/§4.2）也是矢量叠层：`edit_view::draw_selection` 把
//! `selection::selection_rects` 的矩形画在纹理之上、纸张之内——选区/光标变化**不**
//! 重排、**不**重光栅化；只有插入点**换页**时才换页纹理（滚动跟随光标页）。
//!
//! **局部重绘**（编辑层规格 §4.4 的 `repaint_page`）：重排后若"页号/页数/页布局没变、
//! 且脏矩形 ≤ 页面 35%"，只重光栅化脏矩形并用 `TextureHandle::set_partial` 局部上传；
//! 否则（翻页/缩放/改版式/块集合或页数变化/表格通道非空）退回整页重光栅化。判据与
//! 执行分别在 [`MatiaApp::plan_after_edit`] 与 [`MatiaApp::apply_repaint`]。
//!
//! # 插件 UI 贡献（T-V2）
//!
//! 启动时从插件目录（[`crate::plugins::Plugins::discover`]）加载 `PluginBundle` 的
//! **纯数据**，不启动任何运行时（真实 Python/wasm 后端见 S-20）：
//!
//! - **菜单**（第二/三阶段）：插件 `menus[]` 按 `slot` 锚点分派到宿主既有菜单（§4.1）：
//!   `slot="view"` 追加到"视图"菜单；宿主没有对应菜单的 slot（今天的 `tools`/`help`）
//!   与未知 slot 收进顶层「插件」菜单（兜底 + 启用/禁用/重新加载入口）。同一宿主菜单内
//!   按 `order` 升序**稳定**排序（同 order 保持插件发现序→描述符序，任务书口径）；
//!   标签按 `ui_desc` 的 i18n 形状回落（当前语言 → 语言主标签 → `en` → `"*"` → id）。
//!   点击 → 交给**命令面板同一个执行分类**：插件命令 → 状态栏"插件运行时未接入（S-20）"；
//!   内置命令 id → 既有执行入口（`file.open`/`file.export.pdf` 真的执行，其余占位提示）。
//!   没有启用插件贡献任何菜单时，菜单里有一个禁用项"（未发现插件）"。
//! - **工具栏**（第三阶段）：插件 `toolbar[]` 按钮渲染到菜单栏下方的第二行（同一顶栏
//!   面板内，**不新增 region id**）；无按钮贡献时整行不画（零高度）→ 无插件时布局/像素
//!   与旧版一致。顺序 = 插件发现顺序 → 描述符顺序；点击走**与插件菜单同一个执行入口**。
//! - **主题**：视图菜单 →「插件主题」子菜单列出内置亮/暗 + 每个插件主题；选中后
//!   `Theme = 内置 base + 插件 tokens 覆盖`（`ui_theme::Theme::for_plugin`），并立即写回
//!   `ui.conf` 的 `theme=plugin:<plugin_id>:<theme_id>`；再次启动按 id 恢复，找不到 →
//!   回退亮色并在状态栏说明。
//! - **命令面板**：插件命令追加在内置候选之后（可搜索）；执行它们**不静默**——
//!   面板关闭 + 状态栏"插件运行时未接入（S-20）"，不假装成功。命令级 `when=false`
//!   的插件命令**不进候选**（§4.3 隐藏口径，R-28 收口）。
//! - **`when` 谓词**（R-28③）：菜单/工具栏条目与**命令面板的插件命令**在**构造行数据时**
//!   按 `plugin-ui-extension.md` §2.2 求值——复用 presenter 的**同一套**声明式解析器/求值器
//!   （`plugin_cmds::when_visible` / `PluginCommandTable::visible_commands`，不 eval 代码、
//!   不碰文档）；上下文由 [`MatiaApp::plugin_when_context`] 从当前 app 状态构造（光标所在
//!   块类型 / 文档里存在的节点类型 / 当前导出格式），三个落点共用这一份。可见性口径按
//!   §4.3 **写死**：菜单项与命令面板候选 `when=false` → **隐藏**（不占位）；工具栏按钮
//!   `when=false` → **灰显禁用**（占位、不可点，避免布局跳动）。没有 `when` 字段 → 恒可见。
//! - **启用/禁用热更新**（第二阶段）：「插件」菜单 →「已安装插件」子菜单每个插件一行勾选；
//!   切换立即生效（菜单/命令面板按新状态重算），若当前插件主题属于被禁用插件 → 立即回退
//!   内置亮色并写回 `ui.conf`；禁用名单持久化成 `plugins_disabled=id1,id2`（空则不写）。
//! - **重新加载**：菜单项「重新加载插件」重新 `discover`（开发期放入新插件后不重启），
//!   随后应用启用状态与主题回退规则。
//! - **坏插件包**：加载失败只进 `Plugins::errors`，启动不崩；状态栏显示
//!   `插件加载失败：<目录名>（<码>）`。

use eframe::egui;
use matia_core::budget;
use matia_core::edit::ViewMap;
use matia_core::geom::Length;
use matia_core::raster::{CanvasGeometry, RasterImage, RasterRect};
use matia_i18n::{t, Lang};
use matia_plugin::PluginBundle;
use matia_presenter::commands::{registry, GROUPS};
use matia_presenter::plugin_cmds::{when_visible, PluginCommand, WhenContext};
use matia_presenter::ui_desc::ThemeContribution;

use crate::edit_view::{next_blink_wait_ms, CanvasMap};
use crate::editor::{draw_edit_overlay, Editor, InputInfo};
use crate::engine::{
    length_from_pt, JournalState, ShellEngine, CACHED_DIAGNOSTICS_NOTE, MAX_DIAGNOSTIC_ITEMS,
};
use crate::palette::{
    self, CommandAction, CommandPalette, NOT_IMPLEMENTED_NOTICE, PLUGIN_RUNTIME_UNAVAILABLE_NOTICE,
};
use crate::plugins::{menu_title, theme_title, toolbar_title, Plugins};
use crate::ui_theme::{PluginThemeRef, Theme, ThemeKind, UiConfig};

/// 窗口标题（`product-boundary.md` §2.1 只要求一个 `Matia`）。
pub(crate) const APP_TITLE: &str = "Matia";

/// 插件 `when` 求值里的"当前导出格式"（`export.format == "…"` 的真值来源，§2.2）。
///
/// 本壳今天**只有一个导出目标**：`file.export.pdf`（core 的 render registry 虽然注册了
/// PDF/SVG/HTML 三种 exporter，但桌面壳只接了 PDF）。所以菜单/工具栏上下文里的"当前导出
/// 目标格式"恒为 `"pdf"`；将来壳里加导出格式选择时，改这里从**当前导出目标**取，
/// 不要让各调用点自己猜（那是"宿主各自解释一套"的入口）。
const PLUGIN_WHEN_EXPORT_FORMAT: &str = "pdf";

/// 工具栏按钮 `when=false` 时的禁用态悬停提示（§4.3 写死："当前上下文不可用"）。
const PLUGIN_WHEN_DISABLED_HOVER: &str = "当前上下文不可用";

/// 局部重绘允许的最大脏矩形面积（**页面**面积的千分比）：超过就整页重光栅化。
///
/// 35% 是任务书的判据：一行的行带占 A4 约 7%，一段（≈5 行）≈ 35%；再大就说明
/// 版面确实大范围动了，整页重画反而更稳（且不会更慢多少）。
const PARTIAL_REPAINT_MAX_AREA_PERMILLE: u64 = 350;

/// 脏矩形 L1→L3 换算后的外扩像素（吸收取整误差与抗锯齿旁瓣）。
const DIRTY_RECT_PAD_PX: f64 = 3.0;

/// 一帧编辑后的**重绘计划**（`edit_frame` 产出，`apply_repaint` 执行）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RepaintPlan {
    /// 整页重光栅化：页号/尺寸/版式/页数变化，或脏矩形过大。
    Full,
    /// 文档变了但**当前页的可见像素没变**：不动纹理（例如改动落在别的页）。
    Skip,
    /// 局部重绘：只重画这个画布像素矩形并局部上传。
    Partial(RasterRect),
}

/// 最近一次重绘的**实测数据**（性能报告与测试读它；不参与渲染）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RepaintStats {
    /// 走了哪条路径
    pub(crate) plan: RepaintPlanKind,
    /// 页下标
    pub(crate) page: usize,
    /// 局部路径的上传矩形（整页/跳过为 `None`）
    pub(crate) rect: Option<RasterRect>,
    /// 实际交给 egui 的像素数（整页路径 = 画布像素数）
    pub(crate) upload_pixels: usize,
    /// 画布像素数
    pub(crate) canvas_pixels: usize,
    /// 本次编辑的重排耗时（`ShellEngine::layout_ms`）
    pub(crate) relayout_ms: u64,
    /// 光栅化耗时（µs）：局部路径只含矩形，整页路径含整页
    pub(crate) rasterize_us: u128,
    /// 纹理上传耗时（µs）
    pub(crate) upload_us: u128,
    /// CPU 镜像打补丁 + `last_ink` 增量维护耗时（µs；测试/诊断设施，不参与渲染）
    pub(crate) mirror_us: u128,
}

/// [`RepaintStats::plan`] 的路径枚举（`RepaintPlan` 里带矩形，统计里只要种类）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RepaintPlanKind {
    /// 整页
    Full,
    /// 局部
    Partial,
    /// 不动纹理
    Skip,
}

/// 已经应用到 `egui::Context` 的主题身份（只在变化时才 `set_style`）。
///
/// 身份 = 生效基线 kind + 可选插件主题引用；两套内置主题之间、内置 ↔ 插件主题之间
/// 都是**不同的身份**，所以切换只重建 style、不重排/不重光栅化（负控制见
/// `test_theme_switch_does_not_rerasterize_paper`）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct AppliedTheme {
    /// 生效基线（插件主题时 = 它的 `base`）
    kind: ThemeKind,
    /// 叠加的插件主题引用（`None` = 纯内置主题）
    plugin: Option<PluginThemeRef>,
}

/// 视图菜单「插件主题」的一行（own 数据：菜单闭包里不借用 `Plugins`）。
struct PluginThemeMenuEntry {
    /// 归属插件 id
    plugin_id: String,
    /// 归属插件展示名
    plugin_name: String,
    /// 主题 id（`plugin.<plugin_id>.<name>`）
    theme_id: String,
    /// 主题本地化显示名
    theme_label: String,
}

/// 顶层「插件」菜单的一行（own 数据：菜单闭包里不借用 `Plugins`）。
///
/// 同一个宿主菜单里的顺序口径（任务书）：先按 `order` 升序，同 `order` **稳定**保持
/// 收集顺序（= 插件发现顺序（目录名字典序）→ 同一插件内描述符顺序）。
/// `plugin_id`/`plugin_name` 只用于悬停提示（开发期定位是哪家插件的哪条命令），
/// 不进入可见文案——可见文案就是本地化 `label`。
struct PluginMenuEntry {
    /// 归属插件 id
    plugin_id: String,
    /// 归属插件展示名
    plugin_name: String,
    /// 本地化标签（`locale → 语言主标签 → en → "*" → id`）
    label: String,
    /// 点击要执行的命令 id（插件命令或内置命令）
    command: String,
}

/// 插件菜单条目可以挂到的**宿主菜单**（§4.1 的锚点表落到本壳的 4 个内容菜单 + 兜底）。
///
/// 插件描述符里的 `slot` 是字符串锚点；由 [`host_menu_for_slot`] 决定落到哪个宿主菜单。
/// 表里没有的 slot（= 宿主今天没有对应菜单的锚点）→ [`HostMenu::Plugin`] 兜底。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostMenu {
    /// 内置"文件"菜单
    File,
    /// 内置"编辑"菜单
    Edit,
    /// 内置"插入"菜单
    Insert,
    /// 内置"视图"菜单
    View,
    /// 顶层"插件"菜单：兜底 + 启用/禁用/重新加载入口
    Plugin,
}

/// 宿主锚点表：插件 `slot` 名 → 宿主菜单（§4.1）。
///
/// 判据是**既有宿主菜单**：本壳今天有"文件/编辑/插入/视图"四个内容菜单，插件描述符
/// 里的 slot 逐字命中哪个就挂到哪个；表里没有的 slot（含 presenter 将来新增、但本壳
/// 还没建菜单的锚点）一律收进兜底「插件」菜单（任务书口径；§4.1 要求的"工具/帮助"
/// 菜单属另一批桌面壳 UI 工作）。这张表是**宿主契约**：加锚点先加宿主菜单、再改这里，
/// 并补一条映射测试（`test_plugin_menu_slot_mapping_and_order`）。
fn host_menu_for_slot(slot: &str) -> HostMenu {
    match slot {
        "file" => HostMenu::File,
        "edit" => HostMenu::Edit,
        "insert" => HostMenu::Insert,
        "view" => HostMenu::View,
        _ => HostMenu::Plugin,
    }
}

/// 菜单栏顶层的 4 个内容菜单组名 → 宿主菜单（`GROUPS` 的第一列）。
///
/// 只映射本壳真有的菜单组；`None` = 该组没有插件锚点（今天的实际输入是 4 个都有）。
fn host_menu_for_group(group: &str) -> Option<HostMenu> {
    match group {
        "file" => Some(HostMenu::File),
        "edit" => Some(HostMenu::Edit),
        "insert" => Some(HostMenu::Insert),
        "view" => Some(HostMenu::View),
        _ => None,
    }
}

/// 插件工具栏按钮的一行（own 数据：渲染闭包里不借用 `Plugins`）。
///
/// 顺序口径（任务书）：插件发现顺序（目录名字典序）→ 同一插件内描述符顺序；
/// **不**按 `order` 重排（`order` 只用于菜单锚点内的排序）。
struct PluginToolbarEntry {
    /// 归属插件 id
    plugin_id: String,
    /// 归属插件展示名
    plugin_name: String,
    /// 本地化标签（与菜单同一个 i18n 解析器；宿主无内置 icon 表 → 只显示 label）
    label: String,
    /// 点击要执行的命令 id（插件命令或内置命令）
    command: String,
    /// `when` 求值结果（§4.3：`false` = **灰显禁用**，工具栏不隐藏，避免布局跳动）
    when_satisfied: bool,
}

/// 插件 `when` 求值上下文的**装配结果**（借当前文档树里的 kind 字符串）。
///
/// 拆成两步（[`Self::as_when_context`]）是因为 [`WhenContext`] 里的 `doc_kinds` 是切片，
/// 必须借用一块活着的 `Vec`；把 `Vec` 与切片拆开就能"一次扫描、多条谓词复用"。
struct PluginWhenContext<'a> {
    /// 文档里存在的节点 kind（去重；`doc.has_kind` 的包含查询集）
    doc_kinds: Vec<&'a str>,
    /// 当前光标所在块的节点 kind（`selection.kind == "…"` 的真值来源）
    selection_kind: Option<&'a str>,
    /// 当前导出格式（`export.format == "…"` 的真值来源）
    export_format: Option<&'a str>,
}

impl PluginWhenContext<'_> {
    /// 转成 presenter 的求值上下文（不复制 kind 字符串，只借用本结构里的 `Vec`）。
    fn as_when_context(&self) -> WhenContext<'_> {
        WhenContext {
            selection_kind: self.selection_kind,
            doc_kinds: &self.doc_kinds,
            export_format: self.export_format,
        }
    }
}

/// 「已安装插件」子菜单的一行：每个插件一个勾选框（启用/禁用热更新的唯一 UI 入口）。
struct InstalledPluginEntry {
    /// 插件 id（写进 `plugins_disabled` 的键）
    plugin_id: String,
    /// 插件展示名（勾选框文案）
    plugin_name: String,
    /// 当前是否启用（= 不在 `plugins_disabled` 里）
    enabled: bool,
}

/// 活动栏的 4 个按钮（spec §2.1：打开 / 导出 / 主题切换 / 命令面板）。
///
/// 抽成枚举是为了让「按钮 → 动作」的接线可测：`activity_bar` 调用
/// [`MatiaApp::dispatch_activity`]，测试调用同一个入口（`test_activity_bar_buttons_dispatch`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActivityButton {
    /// 打开文档（`file.open`）
    Open,
    /// 导出 PDF（`file.export.pdf`）
    Export,
    /// 亮/暗主题翻转
    Theme,
    /// 打开命令面板
    Palette,
}

/// 活动栏 4 个按钮的**纯文字**标签（D-21 第三批裁决：v1 用纯文字按钮，不引图标资产/
/// 字体，R-16 的 emoji 豆腐块由此消失）。
///
/// 顺序与 [`ActivityButton`] 一一对应。宽度按 48px 活动栏算过：内容宽 = 48 − 2×4px
/// 内边距 = 40px；两个汉字在默认按钮字号（14pt，汉字全角）下占 28px，加 2×4px
/// 按钮内边距 = 36px，放得下。完整命令名/快捷键仍在悬停提示里。
pub(crate) const ACTIVITY_BAR_LABELS: [&str; 4] = ["打开", "导出", "主题", "命令"];

/// 活动栏/命令面板动作的调用计数（无头测试用：动作真的被调用了几次）。
///
/// 字段与 [`ActivityButton`] 一一对应；`palette_open` 是"命令面板被打开"的次数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DispatchCounts {
    /// 打开动作次数
    pub(crate) open: u32,
    /// 导出动作次数
    pub(crate) export: u32,
    /// 主题翻转次数
    pub(crate) theme_toggle: u32,
    /// 命令面板打开次数
    pub(crate) palette_open: u32,
}

/// R4 面板的编辑态（浮点只存在于 UI 边界，落盘/排版一律回定点，ADR-0002）。
struct DraftUi {
    margin_pt: f32,
    body_pt: f32,
    heading_pt: f32,
    line_height_permille: i32,
}

impl DraftUi {
    fn from_setup(setup: &matia_core::layout::PageSetup) -> Self {
        Self {
            margin_pt: setup.margin.to_pt_f64() as f32,
            body_pt: setup.body_size.to_pt_f64() as f32,
            heading_pt: setup.heading_size.to_pt_f64() as f32,
            line_height_permille: setup.line_height_permille,
        }
    }
}

/// 壳的主状态。
pub(crate) struct MatiaApp {
    engine: ShellEngine,
    lang: Lang,
    /// 当前页（0 基）
    page: usize,
    /// 显示缩放（乘在「fit」之上）
    zoom: f32,
    /// 画布平移（拖拽）
    pan: egui::Vec2,
    /// 画布纹理与它的键 `(页, 宽, 高)`：变了才重光栅化
    tex: Option<egui::TextureHandle>,
    tex_key: (usize, u32, u32),
    /// 最近一次光栅化的墨像素数（`ink_pixels(16)`，冒烟断言用）
    last_ink: usize,
    /// CPU 侧整页灰度镜像：整页光栅化时保存，局部重绘时把矩形块打补丁。
    ///
    /// 两个消费者：① 局部重绘后的 `last_ink` **增量**更新（O(脏矩形)，不重扫整页）；
    /// ② 测试直接比对"纹理当前应有的内容"（`page_image()`），不依赖 GPU 回读。
    page_img: Option<RasterImage>,
    /// 最近一次重绘的实测数据（整页/局部各自的耗时与上传面积）
    last_repaint: Option<RepaintStats>,
    /// 打开对话框里的路径（`Some` = 对话框显示中）
    open_dialog: Option<String>,
    /// R4 编辑态
    draft_ui: DraftUi,
    /// 一行提示（导出成功/失败、MT 错误码都在这里）
    note: Option<String>,
    /// 「文档诊断」详情窗口是否打开（R-48：视图菜单/状态栏按钮的唯一可见性真值）。
    diagnostics_open: bool,
    /// 文档是否有**未保存改动**（V-5 保存闭环的脏状态真值）。
    ///
    /// 置位：`edit_frame` 的编辑成功一帧（文档内容真的变了）；清除：保存成功、打开文档。
    /// 窗口标题星号、状态栏"未保存"、保存失败后"脏状态保留"都只读它——不另算第二套判据。
    dirty: bool,
    /// 另存为对话框里的路径（`Some` = 对话框显示中；无 rfd 依赖，最小实现见
    /// [`MatiaApp::save_window`]）。
    save_dialog: Option<String>,
    /// 崩溃恢复（R-50②）：启动/打开文档时发现 journal 比原文件新 → `Some(journal 路径)`，
    /// 画恢复对话框；用户选「恢复」或「丢弃」后清空。`None` = 没有待处理恢复。
    pending_recovery: Option<std::path::PathBuf>,
    /// 自动保存（R-50①）计时起点 = **第一次未保存编辑**的时刻。
    ///
    /// 只在无计时时置位（连续打字不重置，否则永远到不了 30s）；保存成功/失败重试时更新。
    /// `None` = 当前没有在计时的未保存编辑。
    autosave_armed_at: Option<std::time::Instant>,
    /// 崩溃恢复 journal 的写开关（R-50②）：生产默认开；无头测试夹具默认关
    /// （不在仓库样张目录留下隐藏文件），journal 用例显式打开。
    journal_enabled: bool,
    /// 最近一次实际发到窗口的标题（变了才发 `ViewportCommand::Title`，不每帧发命令）
    last_window_title: Option<String>,
    /// 六个区域本轮是否都处理到了（折叠态也算"处理"；可见性见 `regions_visible`）
    regions_drawn: [bool; 6],
    /// 主题（12 token；窗口 chrome 与光标/选区叠层的唯一颜色来源）
    theme: Theme,
    /// 已经应用到 egui 的主题（`None` = 还没应用；变化时才 `set_style`）
    applied_theme: Option<AppliedTheme>,
    /// 从插件目录发现的插件（主题 / 命令）；加载失败记录在 `errors` 里，不阻塞启动
    plugins: Plugins,
    /// 插件发现目录（`None` = 按环境变量/默认用户目录；「重新加载插件」用它重新 discover）
    plugin_dir: Option<std::path::PathBuf>,
    /// 持久化 UI 配置（主题 + 侧栏/底部面板可见性）
    ui_config: UiConfig,
    /// `ui.conf` 路径（`None` = HOME 不可用 → 不持久化；测试注入临时路径）
    ui_conf_path: Option<std::path::PathBuf>,
    /// 活动栏 4 个按钮 / 命令面板打开的动作计数
    dispatch: DispatchCounts,
    /// 命令面板状态机（开/关 + 输入 + 高亮）
    palette: CommandPalette,
    /// 无头动作模式：只记账、不真的弹对话框/写 PDF（测试用；窗口/冒烟默认 `false`）
    record_only_actions: bool,
    /// 字体路径（打开新文档时沿用）
    font_path: String,
    /// 窗口截图请求（只有窗口入口会设）
    shot: Option<ShotRequest>,
    /// 当帧画布映射的 L2→L3 参数（由当帧 `RasterImage` 构造；没有贴图时 `None`）
    view_map: Option<ViewMap>,
    /// 编辑层状态（T-E6）：`Tree` 的真值 + `DocMap` + 选区 + 预编辑串 + 撤销栈。
    ///
    /// `None` = 文档没有任何可排块 / `DocMap` 建不起来（MT-5001）：编辑不可用，
    /// 但排版结果照常显示（不 panic、不阻塞打开）。
    editor: Option<Editor>,
}

/// 窗口截图请求：`Screenshot` 是**异步**的，命令发出去后要等下一帧的回执事件。
struct ShotRequest {
    path: std::path::PathBuf,
    /// 已发出截图命令
    requested: bool,
    /// 到点就关窗（不无限等）
    deadline: std::time::Instant,
}

impl MatiaApp {
    /// 新建（生产入口）：读 `ui.conf`、发现插件目录、恢复主题；不做其它 IO。
    pub(crate) fn new(engine: ShellEngine, font_path: String) -> Self {
        Self::new_with_plugins(engine, font_path, None, UiConfig::default_path())
    }

    /// 新建（可注入插件目录与 `ui.conf` 路径；无头测试用，不碰真实 HOME/环境变量）。
    ///
    /// `plugin_dir = None` → 按环境变量 [`crate::plugins::PLUGIN_DIR_ENV`] / 默认用户目录
    /// 发现；`Some(dir)` 是任务书的"显式参数"（优先级最高；测试夹具与未来 CLI 用）。
    /// `conf_path = None` → 不持久化（测试注入临时路径；生产传 `UiConfig::default_path()`）。
    fn new_with_plugins(
        engine: ShellEngine,
        font_path: String,
        plugin_dir: Option<&std::path::Path>,
        conf_path: Option<std::path::PathBuf>,
    ) -> Self {
        let draft_ui = DraftUi::from_setup(engine.draft());
        // 配置在创建时读一次；拿不到路径（无 HOME）就只用默认值，不报错。
        let ui_config = conf_path.as_deref().map(UiConfig::load).unwrap_or_default();
        // V-2：`ui.conf` 的 `headers=1` → 打开文档后立刻按页眉页脚入口重排
        // （默认 `0`：不调、不重排，结果与时序与改前相同）。
        // 失败不阻断打开：保留无页眉页脚的版面，错误并进状态栏。
        let mut engine = engine;
        let headers_error = if ui_config.headers {
            engine.set_headers(true).err()
        } else {
            None
        };
        let plugin_dir: Option<std::path::PathBuf> = plugin_dir.map(std::path::Path::to_path_buf);
        let plugins = Plugins::discover(plugin_dir.as_deref());
        let mut app = Self {
            engine,
            lang: Lang::ZhHans,
            page: 0,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            tex: None,
            tex_key: (usize::MAX, 0, 0),
            last_ink: 0,
            page_img: None,
            last_repaint: None,
            open_dialog: None,
            draft_ui,
            note: None,
            diagnostics_open: false,
            dirty: false,
            save_dialog: None,
            pending_recovery: None,
            autosave_armed_at: None,
            journal_enabled: true,
            last_window_title: None,
            regions_drawn: [false; 6],
            theme: Theme::for_kind(ui_config.theme),
            applied_theme: None,
            plugins,
            plugin_dir,
            ui_config,
            ui_conf_path: conf_path,
            dispatch: DispatchCounts::default(),
            palette: CommandPalette::new(),
            record_only_actions: false,
            font_path,
            shot: None,
            view_map: None,
            editor: None,
        };
        app.reset_edit_state();
        app.restore_startup_state();
        // R-50②：启动时检测崩溃恢复 journal（只读；坏 journal 只进状态栏，不阻塞启动）。
        app.detect_journal();
        if let Some(error) = headers_error {
            let note = format!("页眉页脚启用失败：{error}");
            app.note = match app.note.take() {
                Some(existing) => Some(format!("{existing}；{note}")),
                None => Some(note),
            };
        }
        app
    }

    /// 启动时恢复状态；坏输入只进状态栏，不 panic、不阻塞启动。
    ///
    /// ① 按 `ui.conf` 恢复主题（含插件主题）；插件主题找不到（插件被删/禁用/升级改名）
    /// → 回退亮色并记原因（`plugin-ui-extension.md` §3.3：禁用/卸载即消失，回退 base）；
    /// ② 插件加载失败 → 状态栏"插件加载失败：<目录名>（<码>）"，**不中断其它插件**。
    fn restore_startup_state(&mut self) {
        let (theme, theme_note) = self.resolve_effective_theme();
        self.theme = theme;
        self.applied_theme = None;
        let load_note = self
            .plugins
            .errors()
            .first()
            .map(|error| format!("插件加载失败：{}（{}）", error.dir_name, error.code));
        self.note = match (load_note, theme_note) {
            (Some(load), Some(theme)) => Some(format!("{load}；{theme}")),
            (Some(load), None) => Some(load),
            (None, Some(theme)) => Some(theme),
            (None, None) => None,
        };
    }

    /// 重建编辑层状态：`Editor`（`Tree` 的真值 + `DocMap` + 初始插入点）。
    ///
    /// `Editor::new` 在文档没有任何可排块 / `DocMap` 建不起来（MT-5001）时返回 `None`：
    /// 不 panic、不阻塞已打开的文档——排版本身已经成功，只是编辑层这一帧不画。
    fn reset_edit_state(&mut self) {
        // 编辑器持有树的一份拷贝；此后 Tree 的真值在 `self.editor`，引擎只在重排前被喂。
        self.editor = Editor::new(self.engine.doc().tree.clone());
        // 映射随当帧 RasterImage 重建；旧页的映射不能拿来画新页。
        self.view_map = None;
    }

    /// 每帧都要先装一次：字体（与正文同一个 .otf）+ 浅色主题。
    ///
    /// 用文档字体当界面字体是有意的：中文 UI 文案必须有字形，而 ngui 自带的
    /// Ubuntu-Light 不含 CJK（会画成一排豆腐块）。ADR-0003 只禁止用 egui 画**正文**，
    /// 界面文案走 egui 是许可的（`product-boundary.md` N-13）。
    pub(crate) fn install_context(ctx: &egui::Context, font_bytes: &[u8]) {
        if !font_bytes.is_empty() {
            let mut defs = egui::FontDefinitions::default();
            defs.font_data.insert(
                "matia-doc".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(font_bytes.to_vec())),
            );
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                defs.families
                    .entry(family)
                    .or_default()
                    .insert(0, "matia-doc".to_owned());
            }
            ctx.set_fonts(defs);
        }
        ctx.set_visuals(egui::Visuals::light());
    }

    /// 引擎（只读）
    pub(crate) fn engine(&self) -> &ShellEngine {
        &self.engine
    }

    /// 请求「截图后自动关窗」（窗口入口用；`hold_ms` 是最长停留时间）。
    pub(crate) fn request_window_screenshot(&mut self, path: std::path::PathBuf, hold_ms: u64) {
        self.shot = Some(ShotRequest {
            path,
            requested: false,
            deadline: std::time::Instant::now() + std::time::Duration::from_millis(hold_ms),
        });
    }

    /// 窗口侧动作：发截图命令、收截图回执、到点关窗（无头路径不调）。
    fn window_tick(&mut self, ctx: &egui::Context) {
        let Some(shot) = self.shot.as_mut() else {
            return;
        };
        if !shot.requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            shot.requested = true;
            ctx.request_repaint();
            return;
        }
        let images: Vec<std::sync::Arc<egui::ColorImage>> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
                .collect()
        });
        if let Some(img) = images.first() {
            let [w, h] = img.size;
            let mut data = Vec::with_capacity(w.saturating_mul(h) * 4);
            for px in &img.pixels {
                data.extend_from_slice(&px.to_array());
            }
            let rgba = crate::pngout::Rgba {
                width: w as u32,
                height: h as u32,
                data,
            };
            let path = shot.path.clone();
            if let Err(e) = rgba.save_png(&path) {
                self.note = Some(format!("窗口截图写盘失败 {path:?}：{e}"));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if std::time::Instant::now() > shot.deadline {
            self.note = Some("窗口截图超时（没等到 Screenshot 回执）".to_string());
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        ctx.request_repaint();
    }

    /// 当前画布的墨像素数（供冒烟测试断言「画布不是全白」）。
    pub(crate) fn last_ink(&self) -> usize {
        self.last_ink
    }

    /// CPU 侧整页灰度镜像（`None` = 还没有过整页光栅化）。
    ///
    /// 局部重绘会把它同步打补丁，所以它**始终等于当前纹理应有的内容**——测试用它
    /// 比对"局部上传后的纹理"与"整页重光栅化"是否逐字节一致，不需要 GPU 回读。
    #[cfg(test)]
    pub(crate) fn page_image(&self) -> Option<&RasterImage> {
        self.page_img.as_ref()
    }

    /// 最近一次重绘的实测数据（整页 vs 局部、各阶段耗时、上传面积）。
    #[cfg(test)]
    pub(crate) fn last_repaint(&self) -> Option<&RepaintStats> {
        self.last_repaint.as_ref()
    }

    /// 六个区域本帧是否都**处理**到了：`[菜单, 活动栏, 侧栏, 画布, 底部面板, 状态栏]`。
    ///
    /// "处理"包括折叠态：侧栏 Ctrl/Cmd+B 收起时也算处理过（壳明确知道它当前不可见）。
    /// 冒烟自检（`smoke.rs`）用 `[0]..=[4]` 的 old R1–R5 断言"界面起来了"；**可见性**
    /// 要用 [`MatiaApp::regions_visible`]（`test_layout_regions_visibility`）。
    pub(crate) fn regions_drawn(&self) -> [bool; 6] {
        self.regions_drawn
    }

    /// 六个区域的**可见性**（顺序与 `regions_drawn` 相同）。
    ///
    /// 菜单/活动栏/画布/状态栏 v1 不可隐藏；侧栏与底部面板由 `ui.conf` 决定
    /// （默认：侧栏显示、底部面板隐藏，spec §2.1）。
    pub(crate) fn regions_visible(&self) -> [bool; 6] {
        [
            true,
            true,
            self.ui_config.sidebar,
            true,
            self.ui_config.bottom_panel,
            true,
        ]
    }

    /// 把当前主题应用到 `egui::Context`（**只在主题变化时**真正写 style）。
    ///
    /// 两套主题共用同一个 `Visuals::light()` 基线、只换颜色（`Theme::visuals`），所以
    /// 这里不会改动任何布局字段。`all_styles_mut` 覆盖亮/暗两份 style：系统主题偏好
    /// 变化不会把界面切回 egui 自带配色；根 `Ui` 建于本方法之前，`ui.style_mut()`
    /// 保证**同帧**创建的 panel 子 Ui 也用新配色（窗口入口下一帧走 `ctx` style）。
    fn apply_theme(&mut self, ui: &mut egui::Ui) {
        // 先做**零拷贝**的身份比较：每帧都解析插件主题 token 会白白 clone 描述符。
        let changed = match &self.applied_theme {
            None => true,
            Some(applied) => {
                applied.kind != self.ui_config.theme
                    || applied.plugin.as_ref() != self.ui_config.plugin_theme.as_ref()
            }
        };
        if !changed {
            return;
        }
        let (theme, note) = self.resolve_effective_theme();
        if let Some(note) = note {
            self.note = Some(note);
        }
        let kind = theme.kind();
        let visuals = theme.visuals();
        let ctx = ui.ctx().clone();
        ctx.all_styles_mut(|style| style.visuals = visuals.clone());
        ctx.set_theme(kind.egui_theme());
        ui.style_mut().visuals = visuals;
        ctx.request_repaint();
        self.applied_theme = Some(AppliedTheme {
            kind,
            plugin: self.ui_config.plugin_theme.clone(),
        });
        self.theme = theme;
    }

    /// 按 `ui_config` 解析**当前生效主题**：内置主题直接取；插件主题回插件表查
    /// `themes[].id`，按 §4.4 合并（内置 base → 插件 tokens 覆盖）。
    ///
    /// 查不到（插件被删/禁用/主题被移除）→ 清掉选择、回退亮色，并把原因作为第二个
    /// 返回值（调用方写进状态栏；**不 panic、不阻塞启动**）。
    fn resolve_effective_theme(&mut self) -> (Theme, Option<String>) {
        let Some(reference) = self.ui_config.plugin_theme.clone() else {
            return (Theme::for_kind(self.ui_config.theme), None);
        };
        let Some((_, contribution)) = self.find_plugin_theme(&reference) else {
            self.ui_config.plugin_theme = None;
            self.ui_config.theme = ThemeKind::Light;
            return (
                Theme::light(),
                Some(format!(
                    "插件主题 {} 不可用（插件未安装/未启用），已回退亮色",
                    reference.theme_id
                )),
            );
        };
        let theme = Theme::for_plugin(contribution);
        // 生效基线以主题描述符的 `base` 为准（§4.4 的第一段），并同步回配置：
        // 下次内置切换/持久化都从同一基线出发。
        self.ui_config.theme = theme.kind();
        (theme, None)
    }

    /// 在已加载插件里按 id 找主题描述符（找不到 → `None`，调用方回退）。
    ///
    /// **禁用插件的主题按"找不到"处理**（§3.3/§3.4：禁用即从列表移除、正在用的回退），
    /// 这样禁用一个插件后 `refresh_theme` 会立刻走回退分支，不需要第二套回退逻辑。
    fn find_plugin_theme(&self, reference: &PluginThemeRef) -> Option<(&str, &ThemeContribution)> {
        for bundle in self.plugins.bundles() {
            if bundle.manifest.id.as_str() != reference.plugin_id {
                continue;
            }
            if self.ui_config.plugin_disabled(bundle.manifest.id.as_str()) {
                continue; // 插件被禁用：它的主题视为不可用（回退由调用方做）
            }
            if let Some(theme) = bundle
                .ui
                .themes
                .iter()
                .find(|theme| theme.id == reference.theme_id)
            {
                return Some((bundle.manifest.name.as_str(), theme));
            }
        }
        None
    }

    /// 活动栏 4 个按钮的统一入口（界面与测试走同一条路径）。
    pub(crate) fn dispatch_activity(&mut self, button: ActivityButton) {
        match button {
            ActivityButton::Open => self.dispatch_open(),
            ActivityButton::Export => self.dispatch_export(),
            ActivityButton::Theme => self.dispatch_theme_toggle(),
            ActivityButton::Palette => self.open_command_palette(),
        }
    }

    /// `file.open` 动作：计数 + 打开对话框（无头记账模式只计数）。
    fn dispatch_open(&mut self) {
        self.dispatch.open = self.dispatch.open.saturating_add(1);
        if !self.record_only_actions {
            self.open_dialog = Some(self.engine.doc().path.clone());
        }
    }

    /// `file.export.pdf` 动作：计数 + 导出到默认位置（无头记账模式只计数）。
    fn dispatch_export(&mut self) {
        self.dispatch.export = self.dispatch.export.saturating_add(1);
        if !self.record_only_actions {
            self.export_default();
        }
    }

    /// `file.save`（Ctrl/Cmd+S）：保存到当前文档路径；没有可写路径（内存文档）时退化为另存为。
    fn dispatch_save(&mut self) {
        let path = self.engine.doc_path().to_string();
        if path.is_empty() || path.starts_with("mem://") {
            self.dispatch_save_as();
            return;
        }
        let _ = self.save_to(std::path::Path::new(&path));
    }

    /// `file.save_as`：打开壳内"另存为"路径输入框（无新依赖；见 [`MatiaApp::save_window`]）。
    ///
    /// 默认路径 = 当前文档同目录的 `<原名>-另存为.mta`；内存文档落到 `out/未命名.mta`。
    fn dispatch_save_as(&mut self) {
        let current = self.engine.doc_path();
        let suggested = if current.is_empty() || current.starts_with("mem://") {
            std::path::PathBuf::from("out").join("未命名.mta")
        } else {
            let path = std::path::Path::new(current);
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "未命名".to_string());
            let name = format!("{stem}-另存为.mta");
            match path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent.join(name),
                _ => std::path::PathBuf::from(name),
            }
        };
        self.save_dialog = Some(suggested.to_string_lossy().to_string());
    }

    /// 当前是否有**未保存改动**（窗口标题星号与状态栏"未保存"的唯一真值）。
    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// 窗口标题：脏 = `*<书名> - Matia`；干净 = `<书名> - Matia`。
    ///
    /// 书名取 manifest 的 title；无标题文档显示短名"未命名"（占位名不冒充书名，
    /// 与页眉页脚口径一致）。
    pub(crate) fn window_title(&self) -> String {
        let title = self.engine.doc().title.as_str();
        let title = if title == crate::mtafile::UNTITLED {
            "未命名"
        } else {
            title
        };
        if self.is_dirty() {
            format!("*{title} - {APP_TITLE}")
        } else {
            format!("{title} - {APP_TITLE}")
        }
    }

    /// 保存当前文档到 `path`（Ctrl/Cmd+S、另存为、无头测试共用的**唯一落点**）。
    ///
    /// - 成功：清脏 + 状态栏 `已保存 <路径>（N 条 / M 字节）`；
    /// - 失败：状态栏原样显示 `MT-xxxx`，**脏状态保留**（改动还在内存里）、原文件不变
    ///   （原子写保证：core 的临时文件→rename 在失败时清理 tmp）。
    pub(crate) fn save_to(&mut self, path: &std::path::Path) -> Result<usize, String> {
        match self.engine.save_to(path) {
            Ok(report) => {
                self.dirty = false;
                // R-50①：手动保存也算"已落盘"，自动保存计时器作废（下次编辑重新计时）。
                self.autosave_armed_at = None;
                let mut note = format!(
                    "已保存 {}（{} 条 / {} 字节）",
                    path.display(),
                    report.entries,
                    report.bytes
                );
                for diagnostic in &report.diagnostics {
                    note.push_str("；警告：");
                    note.push_str(diagnostic);
                }
                self.note = Some(note);
                Ok(report.bytes)
            }
            Err(e) => {
                self.note = Some(e.clone());
                Err(e)
            }
        }
    }

    /// 自动保存间隔（R-50①：外部审查要求 30s 级；测试用 `maybe_autosave(fake_now)` 注入）。
    pub(crate) const AUTOSAVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);

    /// **自动保存（R-50①）**：距第一次未保存编辑 ≥ [`Self::AUTOSAVE_INTERVAL`] 且仍脏
    /// → 原子写回当前文档路径。
    ///
    /// 返回 `true` = 本次真的保存成功（脏状态清、状态栏 `已自动保存 …`）；
    /// `false` = 未到点 / 不脏 / 文档没有可写路径 / 写失败。
    ///
    /// 失败语义（任务卡）：**脏状态保留**（改动还在内存）+ 状态栏点名失败原因；
    /// 计时器重臂，30s 后重试——不静默放弃。`now` 是注入时钟：窗口路径每帧传
    /// `Instant::now()`，测试传构造出来的时刻，不需要真的等 30s。
    pub(crate) fn maybe_autosave(&mut self, now: std::time::Instant) -> bool {
        let Some(armed) = self.autosave_armed_at else {
            return false;
        };
        if !self.is_dirty() {
            // 脏状态已被别的路径清掉（手动保存/丢弃）：计时器没有意义。
            self.autosave_armed_at = None;
            return false;
        }
        if now.saturating_duration_since(armed) < Self::AUTOSAVE_INTERVAL {
            return false;
        }
        let path = self.engine.doc_path().to_string();
        if path.is_empty() || path.starts_with("mem://") {
            // 内存文档没有保存落点：明确提示一次，等"另存为"之后重新计时。
            self.autosave_armed_at = None;
            self.note = Some("自动保存跳过：当前文档没有可写路径（另存为之后启用）".to_string());
            return false;
        }
        match self.engine.save_to(std::path::Path::new(&path)) {
            Ok(report) => {
                self.dirty = false;
                self.autosave_armed_at = None;
                let mut note = format!(
                    "已自动保存 {}（{} 条 / {} 字节）",
                    path, report.entries, report.bytes
                );
                for diagnostic in &report.diagnostics {
                    note.push_str("；警告：");
                    note.push_str(diagnostic);
                }
                self.note = Some(note);
                true
            }
            Err(e) => {
                // 写失败：脏状态保留；重臂 → 30s 后重试（状态栏明确，不静默）。
                self.autosave_armed_at = Some(now);
                self.note = Some(format!("自动保存失败：{e}（未保存改动仍在内存，稍后重试）"));
                false
            }
        }
    }

    /// 每帧驱动自动保存。**只在真窗口路径**（`eframe::App::ui`）调用：无头 `draw` 路径
    /// 不跑，测试用 [`MatiaApp::maybe_autosave`] 注入时钟——测试不会因跑得久意外写盘。
    fn tick_autosave(&mut self) {
        let _ = self.maybe_autosave(std::time::Instant::now());
    }

    /// 编辑成功后的崩溃防护（R-50②）：把未保存内容写进同目录 journal + 臂上自动保存计时。
    ///
    /// journal 写失败只进状态栏、**不清脏**：它只是崩溃防护，不影响用户继续编辑/手动保存。
    fn journal_after_edit(&mut self) {
        if self.journal_enabled {
            if let Err(e) = self.engine.write_journal() {
                self.note = Some(e);
            }
        }
        if self.autosave_armed_at.is_none() {
            self.autosave_armed_at = Some(std::time::Instant::now());
        }
    }

    /// 检测崩溃恢复 journal（启动 / 打开另一个文档时调用；只读，不阻塞启动）。
    ///
    /// - 可恢复 → `pending_recovery` + 状态栏提示 + 恢复对话框；
    /// - 陈旧（内容与当前树一致 / 比原文件旧）→ 安全清理 + 状态栏说明；
    /// - 损坏 → **明确忽略 + 诊断，原文件与 journal 都不动**（留给人工排查）。
    fn detect_journal(&mut self) {
        if !self.journal_enabled {
            return;
        }
        match self.engine.journal_state() {
            JournalState::None => {}
            JournalState::Recoverable { path } => {
                self.pending_recovery = Some(path.clone());
                self.append_note(format!(
                    "检测到崩溃前的未保存修改（journal：{}）——可恢复或丢弃（原文件未改动）",
                    path.display()
                ));
            }
            JournalState::Stale { reason, .. } => {
                let cleanup = self.engine.discard_journal();
                let text = match cleanup {
                    Ok(()) => format!("已忽略并清理陈旧崩溃恢复 journal：{reason}"),
                    Err(e) => format!("已忽略陈旧崩溃恢复 journal：{reason}；清理失败：{e}"),
                };
                self.append_note(text);
            }
            JournalState::Corrupt { path, reason } => {
                self.append_note(format!(
                    "检测到损坏的崩溃恢复 journal {}：{reason}；已忽略，原文件未改动",
                    path.display()
                ));
            }
        }
    }

    /// 状态栏 note 追加一条（多条信息用 `；` 连接，不覆盖已有反馈）。
    fn append_note(&mut self, text: String) {
        self.note = Some(match self.note.take() {
            Some(previous) if !previous.is_empty() => format!("{previous}；{text}"),
            _ => text,
        });
    }

    /// 应用崩溃恢复 journal（R-50②，用户点「恢复」/测试直接调）：
    /// 换树 → 全量重排 → 重建编辑层 → 标记脏（保存后才写回原文件）。
    ///
    /// 恢复失败（journal 在检测后被删/损坏）返回 `Err`：**原文件不动**，journal 保留。
    pub(crate) fn recover_journal(&mut self) -> Result<(), String> {
        match self.engine.recover_journal() {
            Ok(nodes) => {
                self.pending_recovery = None;
                self.reset_edit_state();
                self.tex = None;
                self.tex_key = (usize::MAX, 0, 0);
                self.last_ink = 0;
                // 恢复出来的内容是"未保存修改"：脏状态 + 窗口标题星号 + 自动保存计时。
                self.dirty = true;
                self.autosave_armed_at = None;
                self.note = Some(format!(
                    "已恢复崩溃前的未保存修改（{nodes} 个节点）；保存（Ctrl/Cmd+S）后写回原文件"
                ));
                Ok(())
            }
            Err(e) => {
                self.note = Some(e.clone());
                Err(e)
            }
        }
    }

    /// 丢弃崩溃恢复 journal（用户点「丢弃」）：只删 journal，原文件不动。
    fn discard_recovery(&mut self) {
        match self.engine.discard_journal() {
            Ok(()) => {
                self.pending_recovery = None;
                self.note = Some("已丢弃崩溃恢复 journal（原文件未改动）".to_string());
            }
            Err(e) => self.note = Some(e),
        }
    }

    /// 主题翻转：换 token 表 + 立即写回 `ui.conf`（写失败只进状态栏）。
    ///
    /// 若当前叠加着插件主题：先回到它的 base 内置主题，再翻到另一套（活动栏按钮是
    /// "亮/暗翻转"，不负责选插件主题；插件主题只能从视图菜单显式选，§3.3）。
    fn dispatch_theme_toggle(&mut self) {
        self.dispatch.theme_toggle = self.dispatch.theme_toggle.saturating_add(1);
        self.ui_config.theme = self.ui_config.theme.toggled();
        self.ui_config.plugin_theme = None;
        self.refresh_theme();
        self.persist_ui_config();
    }

    /// 选中内置亮/暗主题（视图菜单用）：清掉插件叠加并立即生效 + 持久化。
    fn select_builtin_theme(&mut self, kind: ThemeKind) {
        self.ui_config.theme = kind;
        self.ui_config.plugin_theme = None;
        self.refresh_theme();
        self.persist_ui_config();
    }

    /// 选中一套插件主题（视图菜单用）：记引用 → 立即按 §4.4 合并生效 → 持久化。
    ///
    /// 引用不存在时（理论上菜单只列已加载主题）`resolve_effective_theme` 会回退亮色并
    /// 把原因写进状态栏——不会 panic。
    fn select_plugin_theme(&mut self, reference: PluginThemeRef) {
        self.ui_config.plugin_theme = Some(reference);
        self.refresh_theme();
        self.persist_ui_config();
    }

    /// 重新解析并应用当前主题（窗口 chrome 在下一帧 `apply_theme` 里真正 `set_style`）。
    fn refresh_theme(&mut self) {
        let (theme, note) = self.resolve_effective_theme();
        self.theme = theme;
        if let Some(note) = note {
            self.note = Some(note);
        }
        self.applied_theme = None;
    }

    /// 主题的显示名（活动栏悬停提示用；插件主题优先显示"插件名 · 主题名"）。
    fn theme_label(&self) -> String {
        let Some(reference) = &self.ui_config.plugin_theme else {
            return format!("{:?}", self.ui_config.theme);
        };
        self.find_plugin_theme(reference)
            .map(|(plugin_name, theme)| {
                format!("{plugin_name} · {}", theme_title(theme, self.lang))
            })
            .unwrap_or_else(|| reference.theme_id.clone())
    }

    /// 视图菜单「插件主题」的行数据（own；菜单闭包只读这份快照）。
    ///
    /// 只列**启用**插件的主题：禁用插件 → 它的主题从菜单消失（§3.4 的"禁用/卸载即消失"）。
    fn plugin_theme_menu_entries(&self) -> Vec<PluginThemeMenuEntry> {
        self.plugins
            .plugin_themes()
            .into_iter()
            .filter(|(plugin_id, _, _)| !self.ui_config.plugin_disabled(plugin_id))
            .map(|(plugin_id, plugin_name, theme)| PluginThemeMenuEntry {
                plugin_id: plugin_id.to_string(),
                plugin_name: plugin_name.to_string(),
                theme_id: theme.id.clone(),
                theme_label: theme_title(theme, self.lang).to_string(),
            })
            .collect()
    }

    /// 命令面板/快捷键过滤要用的插件命令表（按加载顺序摊平；空表 = 只有内置命令）。
    ///
    /// 返回借用（`&PluginCommand`），由调用方在本帧内用掉；不 clone 命令数据。
    /// **只用启用插件**：禁用即从命令面板候选里移除（§3.4，热更新第二阶段的验收点）。
    ///
    /// **命令级 `when` 过滤（R-28 收口，plugin-ui-extension §4.3 括号语义）**：命令自身
    /// `when` 求值为 `false` → **隐藏**（不进候选，面板/快捷键都不可达；与菜单项同一"隐藏"
    /// 口径，区别于工具栏的"灰显禁用"）。求值走 presenter 的唯一入口
    /// [`PluginCommandTable::visible_commands`]（内部复用 `when_visible`/`eval_when`）。
    ///
    /// **上下文与插件菜单/工具栏同一份**：统一由 [`MatiaApp::plugin_when_context`] 从当前
    /// app 状态装配（光标所在块 kind / 文档里存在的 kind 集 / 当前导出格式），命令面板
    /// **不新造**第二套真值来源。上下文**按需装配**：启用插件的命令表里一个 `when` 都没有
    /// 时走零扫描路径（不遍历文档树），与菜单/工具栏的懒装配口径相同。
    fn palette_commands(&self) -> Vec<&PluginCommand> {
        let bundles = self.enabled_bundles();
        let has_when = bundles.iter().any(|bundle| {
            bundle
                .commands
                .commands()
                .iter()
                .any(|command| command.when.is_some())
        });
        if !has_when {
            return bundles
                .iter()
                .flat_map(|bundle| bundle.commands.commands().iter())
                .collect();
        }
        let context = self.plugin_when_context();
        let when_context = context.as_when_context();
        bundles
            .iter()
            .flat_map(|bundle| bundle.commands.visible_commands(&when_context))
            .collect()
    }

    // --------------------------------------------------- 插件菜单 / 启用禁用（T-V2 第二阶段）

    /// 当前**启用**（未被用户禁用）的插件包，顺序 = 发现顺序（目录名字典序）。
    fn enabled_bundles(&self) -> Vec<&PluginBundle> {
        self.plugins
            .bundles()
            .iter()
            .filter(|bundle| !self.ui_config.plugin_disabled(bundle.manifest.id.as_str()))
            .collect()
    }

    /// 某个宿主菜单里的插件条目（own；菜单闭包只读这份快照）。
    ///
    /// 收集顺序 = 插件发现顺序（目录名字典序）→ 同一插件内描述符顺序；
    /// 只保留 `slot` 经 [`host_menu_for_slot`] 映射到 `target` 的条目（§4.1 锚点分派）。
    /// 排序 = `order` 升序、**稳定**（`sort_by_key` 是稳定排序）：同 `order` 保持收集
    /// 顺序，即任务书的"同 order 保持插件发现序→描述符序"（**不**用 plugin_id 字典序
    /// 做 tie-break，那是 spec §4.2 的旧口径，本批任务书明确改为稳定序）。
    /// 只含启用插件：禁用 → 该插件的条目立即从所有宿主菜单消失。
    ///
    /// **`when` 过滤（§2.2/§4.3，R-28③）**：`when` 求值为 `false` 的菜单项**不出现**在
    /// 返回清单里——`plugin_menu_items` 因此不画它、不占位，点击也不可达（"隐藏"口径；
    /// 与工具栏的"灰显禁用"不同：§4.3 对菜单项写死的就是隐藏，让菜单里只剩当前真正
    /// 可用的动作）。命令面板列的是**命令表**条目（命令自身的 `when`）：同一个
    /// [`MatiaApp::plugin_when_context`] 上下文，由 [`MatiaApp::palette_commands`] 按
    /// [`PluginCommandTable::visible_commands`] 过滤（R-28 收口，隐藏口径与菜单一致）。
    /// 求值上下文**按需装配**：只有当启用插件里真有 `when` 时才扫描一次文档树
    /// （无 `when` 的插件目录/无插件场景 = 与旧版逐字节相同的零开销路径）。
    fn plugin_menu_entries_for(&self, target: HostMenu) -> Vec<PluginMenuEntry> {
        let mut collected: Vec<(i32, PluginMenuEntry)> = Vec::new();
        let mut when_ctx: Option<PluginWhenContext<'_>> = None;
        for bundle in self.enabled_bundles() {
            for menu in &bundle.ui.menus {
                if host_menu_for_slot(menu.slot.as_str()) != target {
                    continue;
                }
                if let Some(when) = menu.when.as_deref() {
                    let context = when_ctx.get_or_insert_with(|| self.plugin_when_context());
                    if !when_visible(Some(when), &context.as_when_context()) {
                        continue;
                    }
                }
                collected.push((
                    menu.order,
                    PluginMenuEntry {
                        plugin_id: bundle.manifest.id.as_str().to_string(),
                        plugin_name: bundle.manifest.name.clone(),
                        label: menu_title(menu, self.lang).to_string(),
                        command: menu.command.clone(),
                    },
                ));
            }
        }
        collected.sort_by_key(|(order, _)| *order);
        collected.into_iter().map(|(_, entry)| entry).collect()
    }

    /// 顶层「插件」菜单的行数据 = 兜底锚点（[`HostMenu::Plugin`]）的条目。
    ///
    /// 宿主没有对应菜单的 slot（今天的 `tools`/`help`）都在这里；排序同
    /// [`Self::plugin_menu_entries_for`]。
    fn plugin_menu_entries(&self) -> Vec<PluginMenuEntry> {
        self.plugin_menu_entries_for(HostMenu::Plugin)
    }

    /// 插件工具栏按钮（§1.2 `toolbar[]`）：全部**启用**插件，顺序 = 插件发现顺序 →
    /// 同一插件内描述符顺序（任务书口径；工具栏扩展区不按 `order` 重排）。
    ///
    /// 禁用插件 → 按钮立即消失（与菜单同一启用/禁用热更新口径）。
    ///
    /// **`when` 求值（§4.3，R-28③）**：`false` 的按钮**保留在清单里**、只把
    /// [`PluginToolbarEntry::when_satisfied`] 置 `false`——渲染层据此 `add_enabled(false)`
    /// 灰显（占位但不可点，tooltip "当前上下文不可用"），避免可用态每帧变化时工具栏按钮
    /// 位置跳动。注意与菜单项的区别：菜单 `when=false` 是**隐藏**（不占位）。
    /// 上下文同样按需装配（无 `when` 时零扫描）。
    fn plugin_toolbar_entries(&self) -> Vec<PluginToolbarEntry> {
        let mut entries = Vec::new();
        let mut when_ctx: Option<PluginWhenContext<'_>> = None;
        for bundle in self.enabled_bundles() {
            for button in &bundle.ui.toolbar {
                let when_satisfied = match button.when.as_deref() {
                    None => true,
                    Some(when) => {
                        let context = when_ctx.get_or_insert_with(|| self.plugin_when_context());
                        when_visible(Some(when), &context.as_when_context())
                    }
                };
                entries.push(PluginToolbarEntry {
                    plugin_id: bundle.manifest.id.as_str().to_string(),
                    plugin_name: bundle.manifest.name.clone(),
                    label: toolbar_title(button, self.lang).to_string(),
                    command: button.command.clone(),
                    when_satisfied,
                });
            }
        }
        entries
    }

    /// 装配当前 `when` 求值上下文（§2.2 的真值来源；**取不到的字段留 `None`**）。
    ///
    /// 数据来源（全部来自 app 现有状态，不新增文档扫描通道）：
    ///
    /// - `doc_kinds`：**编辑树**的节点 `kind` 去重集（`self.editor.tree()` 是编辑后的真值）；
    ///   没有编辑层（文档没有可排块 / `DocMap` 建不起来）时退回引擎文档树
    ///   （`self.engine.doc().tree`，排版用的那份）。只做一次线性扫描、只存 `&str`，
    ///   不复制字符串、不碰节点文本。
    /// - `selection_kind`：当前插入点（`selection.focus`）经 `DocMap` 换算到块 → 取块
    ///   **归属节点**的 `kind`（`selection.kind == "…"` 的"光标所在块的节点类型"口径）。
    ///   没有编辑层/插入点不在任何块上 → `None`（该谓词求值 `false`，§2.2）。
    /// - `export_format`：本壳只有一个导出目标 → 恒
    ///   [`PLUGIN_WHEN_EXPORT_FORMAT`]（`"pdf"`）；不是"取不到"。
    fn plugin_when_context(&self) -> PluginWhenContext<'_> {
        let tree = match &self.editor {
            Some(editor) => editor.tree(),
            None => &self.engine.doc().tree,
        };
        let mut doc_kinds: Vec<&str> = Vec::new();
        for node in &tree.nodes {
            let kind = node.kind.as_str();
            if !doc_kinds.contains(&kind) {
                doc_kinds.push(kind);
            }
        }
        PluginWhenContext {
            doc_kinds,
            selection_kind: self.plugin_selection_kind(tree),
            export_format: Some(PLUGIN_WHEN_EXPORT_FORMAT),
        }
    }

    /// 当前插入点所在块的**归属节点 kind**（`selection.kind == "…"` 的真值来源）。
    ///
    /// 走 `DocMap::block_byte` → `BlockEntry::owner`（`paragraphs_indexed` 的节点下标）→
    /// `Tree.nodes[owner].kind`；任何一步取不到（无编辑层/映射失效/下标越界）都返回
    /// `None`，绝不 panic、不猜。
    fn plugin_selection_kind<'a>(&self, tree: &'a matia_core::doc::Tree) -> Option<&'a str> {
        let editor = self.editor.as_ref()?;
        let (block, _byte) = editor.map().block_byte(editor.caret())?;
        let owner = editor.map().block(block)?.owner;
        tree.nodes.get(owner).map(|node| node.kind.as_str())
    }

    /// 在菜单里画一组插件条目（点击写进 `clicked`；关菜单由调用方负责）。
    ///
    /// 不同插件之间强制一条分隔线 + 一个弱化分组标题（= 插件展示名，§4.1"分组标题 =
    /// `<插件名>`"）；条目悬停提示带插件 id 与命令 id（开发期定位数据来源）。
    /// 「插件」兜底菜单与各宿主菜单共用这套画法，保证两种落点观感/顺序一致。
    fn plugin_menu_items(
        ui: &mut egui::Ui,
        entries: &[PluginMenuEntry],
        clicked: &mut Option<String>,
    ) {
        let mut previous_plugin: Option<&str> = None;
        for entry in entries {
            if let Some(previous) = previous_plugin {
                if previous != entry.plugin_id.as_str() {
                    ui.separator();
                    previous_plugin = None;
                }
            }
            if previous_plugin.is_none() {
                ui.label(
                    egui::RichText::new(entry.plugin_name.as_str())
                        .small()
                        .weak(),
                );
                previous_plugin = Some(entry.plugin_id.as_str());
            }
            let response = ui.button(entry.label.as_str()).on_hover_text(format!(
                "{}（{}）· {}",
                entry.plugin_name, entry.plugin_id, entry.command
            ));
            if response.clicked() {
                *clicked = Some(entry.command.clone());
                ui.close();
            }
        }
    }

    /// 「已安装插件」子菜单的行数据（**含被禁用的**：勾选状态就是启用/禁用开关）。
    fn installed_plugin_entries(&self) -> Vec<InstalledPluginEntry> {
        self.plugins
            .bundles()
            .iter()
            .map(|bundle| {
                let plugin_id = bundle.manifest.id.as_str().to_string();
                let enabled = !self.ui_config.plugin_disabled(&plugin_id);
                InstalledPluginEntry {
                    plugin_id,
                    plugin_name: bundle.manifest.name.clone(),
                    enabled,
                }
            })
            .collect()
    }

    /// 插件菜单点击的命令类别：插件命令（任一启用插件）→ 运行时未接入；否则走内置命令分类。
    ///
    /// 内置 id 先回 [`palette::IMPLEMENTED_COMMANDS`] / [`registry`] 找到同一条
    /// `&'static Command`，再交给 [`palette::action_for`]——与命令面板是**同一套**分类
    /// 实现，插件菜单**不重复实现动作**（任务书"交给既有命令执行入口"的落点）。
    fn plugin_menu_command_action(&self, command: &str) -> CommandAction {
        let is_plugin_command = self
            .enabled_bundles()
            .iter()
            .any(|bundle| bundle.commands.get(command).is_some());
        if is_plugin_command {
            return CommandAction::PluginRuntimeUnavailable;
        }
        palette::IMPLEMENTED_COMMANDS
            .iter()
            .chain(registry().iter())
            .find(|cmd| cmd.id == command)
            .map(palette::action_for)
            .unwrap_or(CommandAction::NotImplemented)
    }

    /// 插件菜单点击的统一入口（测试也走它）：分类 → 既有执行落点（不重复实现动作）。
    fn dispatch_plugin_menu_command(&mut self, command: &str) -> Option<CommandAction> {
        let action = self.plugin_menu_command_action(command);
        self.execute_command_action(action);
        Some(action)
    }

    /// 启用/禁用插件（「已安装插件」子菜单）：**立即生效**并写回 `ui.conf`。
    ///
    /// 生效范围：① 插件菜单/「插件主题」子菜单按新状态重算；② 命令面板候选同步；
    /// ③ 若当前插件主题属于被禁用插件 → `refresh_theme` 立即回退内置亮色并给出状态栏
    /// 说明；④ 禁用名单持久化成 `plugins_disabled=id1,id2`。
    fn set_plugin_enabled(&mut self, plugin_id: &str, enabled: bool) {
        if !self.ui_config.set_plugin_disabled(plugin_id, !enabled) {
            return; // 状态没变：不重算主题、不写盘（幂等）
        }
        self.refresh_theme();
        self.persist_ui_config();
    }

    /// 「重新加载插件」：重新发现目录 + 应用启用状态 + 主题回退规则（开发期免重启）。
    ///
    /// 找不到/坏插件不 panic：失败只进 `Plugins::errors` 并写状态栏（与启动同口径）。
    /// 耗时只用于交付报告（不设阈值：CI 机器噪声会让阈值门假红）。
    fn reload_plugins(&mut self) {
        self.plugins = Plugins::discover(self.plugin_dir.as_deref());
        let (theme, theme_note) = self.resolve_effective_theme();
        self.theme = theme;
        self.applied_theme = None;
        let count = self.plugins.bundles().len();
        let load_note = self
            .plugins
            .errors()
            .first()
            .map(|error| format!("插件加载失败：{}（{}）", error.dir_name, error.code));
        self.note = match (load_note, theme_note) {
            (Some(load), Some(theme)) => Some(format!("{load}；{theme}")),
            (Some(load), None) => Some(load),
            (None, Some(theme)) => Some(theme),
            (None, None) => Some(format!("插件已重新加载（{count} 个插件）")),
        };
        // 主题回退可能改了 `ui.conf` 的内容（插件主题已不可用）：与禁用同一口径立即写回。
        self.persist_ui_config();
    }

    /// 打开命令面板（活动栏按钮 / Ctrl/Cmd+Shift+P 共用）。
    pub(crate) fn open_command_palette(&mut self) {
        if self.palette.is_open() {
            return; // 已展开：不重复计数
        }
        self.palette.open();
        self.dispatch.palette_open = self.dispatch.palette_open.saturating_add(1);
    }

    /// 关闭命令面板。
    fn close_command_palette(&mut self) {
        self.palette.close();
    }

    /// Ctrl/Cmd+B：侧栏折叠切换（立即写回 `ui.conf`）。
    fn toggle_sidebar(&mut self) {
        self.ui_config.sidebar = !self.ui_config.sidebar;
        self.persist_ui_config();
    }

    /// Ctrl/Cmd+J：底部面板折叠切换（立即写回 `ui.conf`）。
    fn toggle_bottom_panel(&mut self) {
        self.ui_config.bottom_panel = !self.ui_config.bottom_panel;
        self.persist_ui_config();
    }

    /// 把当前 UI 配置写回 `ui.conf`；失败只写状态栏，不 panic、不阻塞界面。
    fn persist_ui_config(&mut self) {
        let Some(path) = self.ui_conf_path.clone() else {
            return; // 拿不到 HOME：本会话可用，不持久化
        };
        if let Err(e) = self.ui_config.save(&path) {
            self.note = Some(format!("保存界面配置失败：{e}"));
        }
    }

    /// 键盘快捷键（唯一判定点见 `crate::palette`）：
    /// Ctrl/Cmd+Shift+P 开/关命令面板、Esc 关闭、↑/↓ 移动高亮、Enter 执行；
    /// Ctrl/Cmd+B 侧栏、Ctrl/Cmd+J 底部面板。
    fn handle_shortcuts(&mut self, ui: &egui::Ui) {
        let (open_palette, close_palette, up, down, enter, sidebar, bottom, save, save_as) = ui
            .input(|i| {
                let key = |k: egui::Key| i.key_pressed(k);
                (
                    // 判定函数只认 `events` 里的 Key（修饰键语义完整），不另写一套组合键逻辑。
                    i.events.iter().any(|event| match event {
                        egui::Event::Key {
                            key,
                            pressed: true,
                            modifiers,
                            ..
                        } => palette::is_open_shortcut(*key, modifiers),
                        _ => false,
                    }),
                    i.events.iter().any(|event| match event {
                        egui::Event::Key {
                            key, pressed: true, ..
                        } => palette::is_close_shortcut(*key),
                        _ => false,
                    }),
                    key(egui::Key::ArrowUp),
                    key(egui::Key::ArrowDown),
                    key(egui::Key::Enter),
                    // Ctrl/Cmd+B / Ctrl/Cmd+J：`command` 在 macOS 上是 ⌘、其它平台是 Ctrl；
                    // 再兼容显式 Ctrl（spec 写的是"Ctrl+B"，两类按键都接受，避免平台差异）。
                    key(egui::Key::B)
                        && (i.modifiers.command || i.modifiers.ctrl)
                        && !i.modifiers.shift
                        && !i.modifiers.alt,
                    key(egui::Key::J)
                        && (i.modifiers.command || i.modifiers.ctrl)
                        && !i.modifiers.shift
                        && !i.modifiers.alt,
                    // V-5 保存闭环：Ctrl/Cmd+S = `file.save`；Ctrl/Cmd+Shift+S = `file.save_as`。
                    // `command` 覆盖 macOS ⌘ 与其它平台 Ctrl；同时兼容显式 Ctrl（同 B/J 口径）。
                    key(egui::Key::S)
                        && (i.modifiers.command || i.modifiers.ctrl)
                        && !i.modifiers.shift
                        && !i.modifiers.alt,
                    key(egui::Key::S)
                        && (i.modifiers.command || i.modifiers.ctrl)
                        && i.modifiers.shift
                        && !i.modifiers.alt,
                )
            });
        if open_palette {
            if self.palette.is_open() {
                self.close_command_palette();
            } else {
                self.open_command_palette();
            }
        }
        if sidebar {
            self.toggle_sidebar();
        }
        if bottom {
            self.toggle_bottom_panel();
        }
        // 保存快捷键与命令面板互斥（面板打开时 S 是输入字符，不是命令）。
        if !self.palette.is_open() {
            if save {
                self.dispatch_save();
            } else if save_as {
                self.dispatch_save_as();
            }
        }
        if self.palette.is_open() {
            let lang = self.lang;
            let len = {
                let plugin_commands = self.palette_commands();
                palette::filter_commands(self.palette.query(), lang, &plugin_commands).len()
            };
            if close_palette {
                self.close_command_palette();
            } else if up {
                self.palette.move_selection(-1, len);
            } else if down {
                self.palette.move_selection(1, len);
            } else if enter {
                let _ = self.execute_palette_selected();
            }
        }
    }

    /// 执行命令面板当前高亮项（窗口 / 无头 / 测试共用的唯一执行入口）。
    ///
    /// 已实现命令（open / export / save / save_as）执行真实动作（`record_only_actions`
    /// 时只记账）；占位命令**不执行**、关闭面板并给出 [`NOT_IMPLEMENTED_NOTICE`]；
    /// 插件命令**运行时未接入**（S-20）：同样关面板，但提示逐字是
    /// [`PLUGIN_RUNTIME_UNAVAILABLE_NOTICE`]，**不假装执行成功**。
    pub(crate) fn execute_palette_selected(&mut self) -> Option<CommandAction> {
        let lang = self.lang;
        let action = {
            let plugin_commands = self.palette_commands();
            self.palette
                .selected_command(lang, &plugin_commands)?
                .action()
        };
        self.close_command_palette();
        self.execute_command_action(action);
        Some(action)
    }

    /// 执行一个命令类别的**唯一落点**：命令面板与「插件」菜单共用，避免两套动作实现。
    ///
    /// 已实现命令执行真实动作（`record_only_actions` 时只记账）；占位命令/插件命令
    /// **不静默失败**——只写状态栏对应提示（`NOT_IMPLEMENTED_NOTICE` /
    /// `PLUGIN_RUNTIME_UNAVAILABLE_NOTICE`），不假装执行成功。
    fn execute_command_action(&mut self, action: CommandAction) {
        match action {
            CommandAction::OpenDocument => self.dispatch_open(),
            CommandAction::ExportPdf => self.dispatch_export(),
            CommandAction::Save => self.dispatch_save(),
            CommandAction::SaveAs => self.dispatch_save_as(),
            CommandAction::NotImplemented => {
                self.note = Some(NOT_IMPLEMENTED_NOTICE.to_string());
            }
            CommandAction::PluginRuntimeUnavailable => {
                self.note = Some(PLUGIN_RUNTIME_UNAVAILABLE_NOTICE.to_string());
            }
        }
    }

    /// 状态栏/底部面板要显示的 note：**瞬态操作反馈 + 引擎诊断摘要**（V-2 通道）。
    ///
    /// 独立成方法而不是直接改 `self.note`：诊断是**文档状态**（坏图/缺图/图超高），
    /// note 是**操作反馈**（"已打开 x"/"已按新参数重排"）。混在一起会让诊断被下一条
    /// 消息覆盖、或在每次重排时重复拼接。无诊断时返回原 note（正常文档 note 不变）。
    fn status_note(&self) -> Option<String> {
        // R-54：用带缓存标注的展示摘要（缓存复用 → 状态栏与详情窗口同一句「缓存结果」文案）；
        // 无诊断时仍是 `None`，正常文档 note 逐字节不变。
        match (self.note.clone(), self.engine.diagnostics_display_summary()) {
            (None, None) => None,
            (Some(note), None) => Some(note),
            (None, Some(diagnostics)) => Some(diagnostics),
            (Some(note), Some(diagnostics)) => Some(format!("{note}；{diagnostics}")),
        }
    }

    /// 打开「文档诊断」详情窗口（视图菜单/状态栏按钮的唯一落点；无头测试直接调）。
    fn open_diagnostics_window(&mut self) {
        self.diagnostics_open = true;
    }

    /// 「文档诊断」窗口是否可见（测试断言入口接线；窗口关闭由 egui 的 × 写回）。
    fn diagnostics_window_open(&self) -> bool {
        self.diagnostics_open
    }

    /// 诊断详情窗口的只读行（与状态栏摘要**同源**：`ShellEngine::recent_diagnostics` 登记 API）。
    ///
    /// 空 = 当前文档没有诊断（窗口显示"没有诊断"，不留一份过期列表）。
    fn diagnostics_lines(&self) -> Vec<String> {
        self.engine
            .recent_diagnostics()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    /// 「文档诊断」窗口（R-48 最小实现）：**只读**列表，不提供自动修复/跳转。
    ///
    /// 内容每帧从引擎重算（编辑/重开文档后自动更新）；窗口关闭时把 × 写回
    /// [`MatiaApp::diagnostics_open`]（与打开/保存对话框的可见性同一套记账）。
    fn diagnostics_window(&mut self, ui: &mut egui::Ui) {
        if !self.diagnostics_window_open() {
            return;
        }
        let ctx = ui.ctx().clone();
        let lines = self.diagnostics_lines();
        let total = lines.len();
        let cached = self.engine.diagnostics_cached;
        let tokens = *self.theme.tokens();
        let mut open = true;
        egui::Window::new("文档诊断")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(560.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(&ctx, |ui| {
                if lines.is_empty() {
                    ui.label("当前文档没有诊断。");
                    return;
                }
                ui.label(format!(
                    "共 {total} 条（状态栏摘要最多显示 {MAX_DIAGNOSTIC_ITEMS} 条 + 「另 N 条」计数）"
                ));
                if cached {
                    ui.colored_label(
                        tokens.fg_secondary,
                        // 与状态栏摘要**同一句文案**（R-54 ④）：文案只有 engine 一处真值。
                        format!("{CACHED_DIAGNOSTICS_NOTE}。"),
                    );
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for line in &lines {
                            ui.label(line);
                        }
                    });
            });
        if !open {
            self.diagnostics_open = false;
        }
    }

    /// R5 状态栏文本（与 `ShellEngine::status_text(page)` 同源，另加当前页与缩放）。
    ///
    /// 当前页真值只有 `self.page`：前缀「第 x/y 页」与引擎摘要「页码 x/y」都从它派生，
    /// 翻页（`goto_page` 是唯一收口）后两边同一帧更新——R-57① 修复点。
    pub(crate) fn status_text(&self) -> String {
        let pages = self.engine.res().pages.len();
        // 夹取口径与 `ShellEngine::status_text(page)` 一致：空文档 1/0；越界页写末页。
        let shown = self.page.saturating_add(1).clamp(1, pages.max(1));
        // 最近一次重绘的诊断（局部重绘落地后才有意义；没有编辑时为空串）。
        let paint = match self.last_repaint {
            None => String::new(),
            Some(stats) => {
                let share = if stats.canvas_pixels == 0 {
                    0
                } else {
                    stats.upload_pixels * 1000 / stats.canvas_pixels
                };
                match stats.plan {
                    RepaintPlanKind::Full => " · 绘制 整页".to_string(),
                    RepaintPlanKind::Skip => " · 绘制 不重绘（当前页像素未变）".to_string(),
                    RepaintPlanKind::Partial => format!(
                        " · 绘制 局部 {}.{}% · 光栅 {}µs · 上传 {}µs",
                        share / 10,
                        share % 10,
                        stats.rasterize_us,
                        stats.upload_us
                    ),
                }
            }
        };
        // V-2：页眉页脚开着时在状态栏标出来（`ui.conf` 的 `headers=1` 生效的可见证据）。
        // 默认关 → 这段是空串，R5 文本与改前逐字节相同（冒烟断言的对象不变）。
        let furniture = if self.engine.headers() {
            " · 页眉页脚"
        } else {
            ""
        };
        // V-5 脏状态：未保存时状态栏明确标出（与窗口标题的 `*` 同一真值）；
        // 干净文档这段是空串 → 既有状态栏文本逐字节不变（冒烟断言的对象不变）。
        let unsaved = if self.is_dirty() {
            " · 未保存（Ctrl/Cmd+S 保存）"
        } else {
            ""
        };
        format!(
            "第 {shown}/{pages} 页 · {} · 缩放 {:.0}%{paint}{furniture}{unsaved}",
            self.engine.status_text(self.page),
            self.zoom * 100.0
        )
    }

    /// 导出 PDF 到指定路径，并把结果写进提示行。
    pub(crate) fn export_to(&mut self, path: &std::path::Path) -> Result<usize, String> {
        match self.engine.export_pdf_to(path) {
            Ok(n) => {
                self.note = Some(format!("已导出 {path:?}（{} 字节）", n));
                Ok(n)
            }
            Err(e) => {
                self.note = Some(e.clone());
                Err(e)
            }
        }
    }

    /// 导出到默认位置：`out/i1/<文档名>.pdf`。
    fn export_default(&mut self) {
        let stem = std::path::Path::new(&self.engine.doc().path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "matia".to_string());
        let path = std::path::PathBuf::from(format!("out/i1/{stem}.pdf"));
        let _ = self.export_to(&path);
    }

    /// 打开另一个文档（重建引擎；失败时保留旧文档并报错）。
    fn open_path(&mut self, path: &str) {
        let font = self.font_path.clone();
        let headers = self.ui_config.headers;
        match crate::open_document(path, Some(&font)) {
            Ok(mut engine) => {
                // V-2：新文档沿用当前工作区的页眉页脚开关（默认 0 = 不重排）。
                let headers_error = if headers {
                    engine.set_headers(true).err()
                } else {
                    None
                };
                self.engine = engine;
                self.page = 0;
                self.pan = egui::Vec2::ZERO;
                self.tex = None;
                self.tex_key = (usize::MAX, 0, 0);
                self.last_ink = 0;
                self.draft_ui = DraftUi::from_setup(self.engine.draft());
                // 新文档 = 新的 Tree：DocMap 与插入点必须重建（光标不能沿用旧文档的节点）
                self.reset_edit_state();
                self.open_dialog = None;
                // V-5：打开新文档 = 内存内容与磁盘一致，脏状态清零。
                self.dirty = false;
                self.autosave_armed_at = None;
                self.note = Some(match headers_error {
                    Some(error) => format!("已打开 {path}；页眉页脚启用失败：{error}"),
                    None => format!("已打开 {path}"),
                });
                // R-50②：打开另一个文档也要检测它的崩溃恢复 journal。
                self.pending_recovery = None;
                self.detect_journal();
            }
            Err(e) => self.note = Some(e),
        }
    }

    fn page_count(&self) -> usize {
        self.engine.res().pages.len()
    }

    fn goto_page(&mut self, page: usize) {
        let n = self.page_count();
        if n == 0 {
            self.page = 0;
            return;
        }
        self.page = page.min(n - 1);
        self.pan = egui::Vec2::ZERO;
    }

    fn next_page(&mut self) {
        let p = self.page.saturating_add(1);
        self.goto_page(p);
    }

    fn prev_page(&mut self) {
        self.goto_page(self.page.saturating_sub(1));
    }

    /// 画整窗（窗口与无头共用）。
    ///
    /// 入参是 `&mut Ui` 而不是 `&Context`：egui 0.34 起面板是「Ui 里的容器」，
    /// 顶层 Ui 由 `eframe::App::ui` / `Context::run_ui` 提供。
    pub(crate) fn draw(&mut self, ui: &mut egui::Ui) {
        self.regions_drawn = [false; 6];
        // 主题必须在任何控件创建之前生效：本帧的 panel 子 Ui 继承根 Ui 的 style。
        self.apply_theme(ui);
        self.handle_shortcuts(ui);
        // 布局顺序 = 区域顺序：先占边缘（菜单/活动栏/状态栏），再画中央画布。
        let visible = self.regions_visible();
        self.menu_bar(ui);
        self.activity_bar(ui);
        if visible[2] {
            self.sidebar(ui);
        } else {
            self.regions_drawn[2] = true; // 折叠态也算"处理过"
        }
        self.status_bar(ui);
        if visible[4] {
            self.bottom_panel(ui);
        } else {
            self.regions_drawn[4] = true; // 默认隐藏：仍是一个被正确处理的区域
        }
        self.canvas_panel(ui);
        self.command_palette(ui);
        self.open_window(ui);
        self.save_window(ui);
        self.recovery_window(ui);
        self.diagnostics_window(ui);
        // V-5：脏状态变化 → 窗口标题（`*书名 - Matia`）同步；只在变化时发命令。
        self.sync_window_title(ui);
    }

    // ---------------------------------------------------------------- 区域 0：菜单栏

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("r1_toolbar").show_inside(ui, |ui| {
            self.regions_drawn[0] = true;
            // 本帧被点击的命令 id：菜单栏（含各宿主菜单里的插件条目）与插件工具栏共用
            // **一个**执行入口（[`Self::dispatch_plugin_menu_command`]），闭包结束后统一派发。
            let mut clicked: Option<String> = None;
            ui.horizontal_wrapped(|ui| {
                for (group, label) in [
                    ("file", "文件"),
                    ("edit", "编辑"),
                    ("insert", "插入"),
                    ("view", "视图"),
                ] {
                    ui.menu_button(label, |ui| self.group_menu(ui, group, &mut clicked));
                }
                self.plugin_menu(ui);
                ui.separator();
                // D-21：纯文字按钮（emoji 在思源宋体里无字形 → 无头 PNG 豆腐块，R-16）
                if ui.button(t(self.lang, "file.open")).clicked() {
                    self.dispatch_activity(ActivityButton::Open);
                }
                if ui.button(t(self.lang, "file.export.pdf")).clicked() {
                    self.dispatch_activity(ActivityButton::Export);
                }
                ui.separator();
                if ui.button("◀").on_hover_text("上一页").clicked() {
                    self.prev_page();
                }
                if ui.button("▶").on_hover_text("下一页").clicked() {
                    self.next_page();
                }
                ui.add(
                    egui::Slider::new(&mut self.zoom, 0.5..=3.0)
                        .text("缩放")
                        .fixed_decimals(2)
                        .suffix("×"),
                );
                ui.separator();
                egui::ComboBox::from_id_salt("lang")
                    .selected_text(lang_label(self.lang))
                    .show_ui(ui, |ui| {
                        for (lang, label) in LANGS {
                            ui.selectable_value(&mut self.lang, lang, label);
                        }
                    });
            });
            // 第三阶段：插件工具栏按钮（§1.2 `toolbar[]`）。
            //
            // 位置 = 菜单栏**下方**一条横向工具栏，仍在既有顶栏面板（region 0）内——
            // 不新增 region id，[`MatiaApp::regions_visible`] / region 断言不变。
            // 无启用插件贡献按钮时**整行不画**（连 `horizontal_wrapped` 都不调）→
            // 面板高度 / 像素与无插件时逐字节相同（任务书"工具栏零高度"）。
            // 按钮文案 = i18n 解析后的 label（宿主没有内置 icon 表，所以图标位留空，
            // 任务书："icon 无图标表则只显示 label"）；悬停提示插件名/插件 id/命令 id。
            let toolbar = self.plugin_toolbar_entries();
            if !toolbar.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for entry in &toolbar {
                        // §4.3：`when=false` 的按钮**灰显禁用**（占位、不可点、tooltip
                        // "当前上下文不可用"），不隐藏——工具栏位置固定，避免可用态变化
                        // 时按钮跳动。菜单项的 `when=false` 则是隐藏（见
                        // [`Self::plugin_menu_entries_for`]）。
                        let response = ui.add_enabled(
                            entry.when_satisfied,
                            egui::Button::new(entry.label.as_str()),
                        );
                        let response = if entry.when_satisfied {
                            response.on_hover_text(format!(
                                "{}（{}）· {}",
                                entry.plugin_name, entry.plugin_id, entry.command
                            ))
                        } else {
                            response.on_disabled_hover_text(PLUGIN_WHEN_DISABLED_HOVER)
                        };
                        if response.clicked() {
                            clicked = Some(entry.command.clone());
                        }
                    }
                });
            }
            // 点击（菜单项或工具栏按钮）→ 与命令面板同一个执行分类/落点。
            if let Some(command) = clicked {
                let _ = self.dispatch_plugin_menu_command(&command);
            }
        });
    }

    fn group_menu(&mut self, ui: &mut egui::Ui, group: &str, clicked: &mut Option<String>) {
        let count = GROUPS
            .iter()
            .find(|(g, _)| *g == group)
            .map(|(_, n)| *n)
            .unwrap_or(0);
        for (shown, cmd) in registry()
            .iter()
            .filter(|c| c.id.starts_with(group))
            .enumerate()
        {
            if shown >= count {
                break;
            }
            ui.add_enabled(
                false,
                egui::Button::new(t(self.lang, cmd.title_key)).min_size(egui::vec2(200.0, 0.0)),
            )
            .on_disabled_hover_text(format!("{}（占位命令，S-01 未补规格）", cmd.id));
        }
        ui.separator();
        if group == "file" {
            if ui.button(t(self.lang, "file.open")).clicked() {
                self.dispatch_activity(ActivityButton::Open);
            }
            // V-5 保存闭环：Ctrl/Cmd+S 与 Ctrl/Cmd+Shift+S 的菜单入口。
            // `file.save_as` 没有 i18n 键（i18n 表不在本任务写域），硬编码中文——
            // 与 R4 面板"重新排版/重置"同口径；补齐五语后改成 `t()`。
            if ui.button(t(self.lang, "file.save")).clicked() {
                self.dispatch_save();
            }
            if ui.button("另存为…").clicked() {
                self.dispatch_save_as();
            }
            if ui.button(t(self.lang, "file.export.pdf")).clicked() {
                self.dispatch_activity(ActivityButton::Export);
            }
        }
        if group == "view" {
            self.view_theme_menu(ui);
            // R-54：诊断详情入口**只在有诊断时渲染**——无诊断时整项消失（不再留 disabled
            // 占位项）。状态栏那条 `· …` 旁边的入口用同一判据（`diagnostics_summary()`）。
            if self.engine.diagnostics_summary().is_some()
                && ui
                    .add(egui::Button::new("诊断详情…").min_size(egui::vec2(200.0, 0.0)))
                    .clicked()
            {
                self.open_diagnostics_window();
            }
        }
        // 插件菜单条目按 slot 锚点挂到**本组宿主菜单**末尾（§4.1：内置项之后 + 分隔线）。
        // 今天 presenter 的 `MenuSlot` 只有 tools/view/help，所以实际只有"视图"菜单可能
        // 有内容；文件/编辑/插入也走同一条代码路径（空清单不画），presenter 将来加锚点时
        // 只需改 [`host_menu_for_slot`] 的表 + 补映射测试。
        if let Some(target) = host_menu_for_group(group) {
            let entries = self.plugin_menu_entries_for(target);
            if !entries.is_empty() {
                ui.separator();
                Self::plugin_menu_items(ui, &entries, clicked);
            }
        }
    }

    /// 视图菜单里的「插件主题」子菜单：内置亮/暗 + 每个插件主题（显示插件名 + 主题名）。
    ///
    /// 菜单只**收集**点击（`chosen`），关闭菜单后再改状态/写盘：避免在菜单闭包里
    /// 同时持有 `self.plugins` 的借用与 `&mut self`（egui 闭包不允许）。
    fn view_theme_menu(&mut self, ui: &mut egui::Ui) {
        let entries = self.plugin_theme_menu_entries();
        let current_plugin = self.ui_config.plugin_theme.clone();
        let current_kind = self.ui_config.theme;
        let mut chosen_plugin: Option<PluginThemeRef> = None;
        let mut chosen_builtin: Option<ThemeKind> = None;
        ui.menu_button("插件主题", |ui| {
            let builtin_selected =
                |kind: ThemeKind| current_plugin.is_none() && current_kind == kind;
            if ui
                .selectable_label(builtin_selected(ThemeKind::Light), "内置亮色（Light）")
                .clicked()
            {
                chosen_builtin = Some(ThemeKind::Light);
                ui.close();
            }
            if ui
                .selectable_label(builtin_selected(ThemeKind::Dark), "内置暗色（Dark）")
                .clicked()
            {
                chosen_builtin = Some(ThemeKind::Dark);
                ui.close();
            }
            ui.separator();
            if entries.is_empty() {
                ui.add_enabled(false, egui::Button::new("（未发现插件主题）"));
            }
            for entry in &entries {
                let selected = current_plugin.as_ref().is_some_and(|reference| {
                    reference.plugin_id == entry.plugin_id && reference.theme_id == entry.theme_id
                });
                let label = format!("{} · {}", entry.plugin_name, entry.theme_label);
                if ui.selectable_label(selected, label).clicked() {
                    chosen_plugin = Some(PluginThemeRef {
                        plugin_id: entry.plugin_id.clone(),
                        theme_id: entry.theme_id.clone(),
                    });
                    ui.close();
                }
            }
        });
        if let Some(reference) = chosen_plugin {
            self.select_plugin_theme(reference);
        } else if let Some(kind) = chosen_builtin {
            self.select_builtin_theme(kind);
        }
    }

    /// 顶层「插件」菜单（T-V2 第二/三阶段）：**兜底锚点**的插件菜单项 + 「已安装插件」
    /// 勾选 + 重新加载。
    ///
    /// 第三阶段起，能挂到宿主既有菜单（如"视图"）的条目由 [`Self::group_menu`] 负责；
    /// 本菜单只收 `slot` 映射到 [`HostMenu::Plugin`] 的条目（`tools`/`help`/未知 slot），
    /// 同时保留启用/禁用与重新加载入口。
    ///
    /// 与 `view_theme_menu` 同一手法：闭包里只**收集**点击/切换（own 数据），关掉闭包
    /// 再改状态——避免同时持有 `self.plugins` 的借用与 `&mut self`。
    /// 没有启用插件贡献菜单时仍显示菜单；真的没有插件包时里面是一个禁用项"（未发现插件）"。
    fn plugin_menu(&mut self, ui: &mut egui::Ui) {
        let entries = self.plugin_menu_entries();
        let installed = self.installed_plugin_entries();
        let mut clicked: Option<String> = None;
        let mut toggled: Option<(String, bool)> = None;
        let mut reload = false;
        ui.menu_button("插件", |ui| {
            // "（未发现插件）"只在**真的没有插件包**时出现；有插件但没贡献兜底菜单
            // （例如只贡献 toolbar 或只挂到"视图"菜单）不算"未发现插件"。
            if entries.is_empty() && installed.is_empty() {
                ui.add_enabled(false, egui::Button::new("（未发现插件）"));
            }
            Self::plugin_menu_items(ui, &entries, &mut clicked);
            if !entries.is_empty() {
                ui.separator();
            }
            ui.menu_button("已安装插件", |ui| {
                if installed.is_empty() {
                    ui.add_enabled(false, egui::Button::new("（未发现插件）"));
                }
                for plugin in &installed {
                    let mut checked = plugin.enabled;
                    let response = ui
                        .checkbox(&mut checked, plugin.plugin_name.as_str())
                        .on_hover_text(format!(
                            "{}（{}）：勾选 = 启用，取消 = 禁用（立即生效）",
                            plugin.plugin_name, plugin.plugin_id
                        ));
                    if response.changed() {
                        toggled = Some((plugin.plugin_id.clone(), checked));
                    }
                }
            });
            if ui.button("重新加载插件").clicked() {
                reload = true;
                ui.close();
            }
        });
        // 闭包结束后再改状态：点击菜单项 = 走命令执行入口；勾选 = 启用/禁用热更新。
        if let Some(command) = clicked {
            let _ = self.dispatch_plugin_menu_command(&command);
        }
        if let Some((plugin_id, enabled)) = toggled {
            self.set_plugin_enabled(&plugin_id, enabled);
        }
        if reload {
            self.reload_plugins();
        }
    }

    // ---------------------------------------------------------------- 区域 1：活动栏

    /// 活动栏（左侧窄条）：打开 / 导出 / 主题切换 / 命令面板 4 个按钮（spec §2.1）。
    ///
    /// 按钮只调 [`MatiaApp::dispatch_activity`]，所以按钮接线可被无头测试逐个调用
    /// （`test_activity_bar_buttons_dispatch`）。
    ///
    /// 标签是**纯文字**（D-21：v1 不引图标资产/字体）：活动栏只有 48px 宽，两个汉字
    /// 正好放得下（见 [`ACTIVITY_BAR_LABELS`]）；完整命令名/快捷键走悬停提示。
    fn activity_bar(&mut self, ui: &mut egui::Ui) {
        let tokens = *self.theme.tokens();
        let frame = egui::Frame::new()
            .fill(tokens.bg_panel)
            .inner_margin(egui::Margin::symmetric(4, 8));
        egui::Panel::left("r1_activity_bar")
            .exact_size(48.0)
            .frame(frame)
            .show_inside(ui, |ui| {
                self.regions_drawn[1] = true;
                ui.spacing_mut().item_spacing.y = 8.0;
                let button = |text: &str| egui::Button::new(text).min_size(egui::vec2(36.0, 34.0));
                let open = ui
                    .add(button(ACTIVITY_BAR_LABELS[0]))
                    .on_hover_text(format!(
                        "{}（{}）",
                        t(self.lang, "file.open"),
                        palette::OPEN_SHORTCUT_LABEL
                    ));
                if open.clicked() {
                    self.dispatch_activity(ActivityButton::Open);
                }
                let export = ui
                    .add(button(ACTIVITY_BAR_LABELS[1]))
                    .on_hover_text(format!(
                        "{}（导出到 out/i1/）",
                        t(self.lang, "file.export.pdf")
                    ));
                if export.clicked() {
                    self.dispatch_activity(ActivityButton::Export);
                }
                let theme = ui
                    .add(button(ACTIVITY_BAR_LABELS[2]))
                    .on_hover_text(format!("主题：{}（点击切换）", self.theme_label()));
                if theme.clicked() {
                    self.dispatch_activity(ActivityButton::Theme);
                }
                let commands = ui
                    .add(button(ACTIVITY_BAR_LABELS[3]))
                    .on_hover_text(format!(
                        "{}（{}）",
                        t(self.lang, "view.command_palette"),
                        palette::OPEN_SHORTCUT_LABEL
                    ));
                if commands.clicked() {
                    self.dispatch_activity(ActivityButton::Palette);
                }
            });
    }

    // ---------------------------------------------------------------- 区域 2：侧栏

    /// 侧栏（默认显示，Ctrl/Cmd+B 折叠）：标题大纲 + 页面参数。
    ///
    /// 6 区布局（spec §2.1）没有右栏，原 R4 的页面参数并进侧栏的"页面参数"折叠段，
    /// 功能不丢、区域数符合契约。
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let tokens = *self.theme.tokens();
        egui::Panel::left("r2_sidebar")
            .resizable(true)
            .default_size(240.0)
            .min_size(160.0)
            .show_inside(ui, |ui| {
                self.regions_drawn[2] = true;
                ui.add_space(2.0);
                ui.heading(egui::RichText::new("大纲").color(tokens.fg_primary));
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("sidebar_scroll")
                    .show(ui, |ui| {
                        let items = self.engine.outline();
                        if items.is_empty() {
                            ui.colored_label(tokens.fg_secondary, "（本文档没有标题节点）");
                        }
                        for item in &items {
                            let selected = item.page == self.page;
                            let label = format!("{}  ·  p{}", item.text, item.page + 1);
                            if ui.selectable_label(selected, label).clicked() {
                                self.goto_page(item.page);
                            }
                        }
                        ui.separator();
                        ui.colored_label(tokens.fg_secondary, format!("标题 {} 条", items.len()));
                        ui.separator();
                        egui::CollapsingHeader::new("页面参数")
                            .default_open(true)
                            .show(ui, |ui| self.page_settings(ui));
                    });
            });
    }

    /// 页面参数编辑（原 R4 右栏的内容，现放在侧栏折叠段里）。
    fn page_settings(&mut self, ui: &mut egui::Ui) {
        let (pw, ph) = paper_pt(&self.engine);
        ui.label(format!(
            "纸张：A4 {:.1} × {:.1} mm",
            pw / 2.834_646,
            ph / 2.834_646
        ));
        ui.add(
            egui::DragValue::new(&mut self.draft_ui.margin_pt)
                .speed(0.5)
                .fixed_decimals(1)
                .range(0.0..=120.0)
                .suffix(" pt")
                .prefix("页边距 "),
        );
        ui.add(
            egui::DragValue::new(&mut self.draft_ui.body_pt)
                .speed(0.1)
                .fixed_decimals(1)
                .range(4.0..=48.0)
                .suffix(" pt")
                .prefix("正文 "),
        );
        ui.add(
            egui::DragValue::new(&mut self.draft_ui.heading_pt)
                .speed(0.1)
                .fixed_decimals(1)
                .range(6.0..=96.0)
                .suffix(" pt")
                .prefix("标题 "),
        );
        ui.add(
            egui::DragValue::new(&mut self.draft_ui.line_height_permille)
                .speed(10)
                .range(1000..=2400)
                .suffix(" ‰")
                .prefix("行距 "),
        );
        ui.horizontal(|ui| {
            if ui.button("重新排版").clicked() {
                let draft = self.engine.draft_mut();
                draft.margin = length_from_pt(self.draft_ui.margin_pt);
                draft.body_size = length_from_pt(self.draft_ui.body_pt);
                draft.heading_size = length_from_pt(self.draft_ui.heading_pt);
                draft.line_height_permille = self.draft_ui.line_height_permille;
                match self.engine.relayout() {
                    Ok(()) => {
                        self.page = 0;
                        self.tex = None;
                        self.tex_key = (usize::MAX, 0, 0);
                        self.note = Some("已按新参数重排".to_string());
                    }
                    Err(e) => {
                        // 参数非法（MT-2002/5001）：保住旧版面，只报告
                        self.engine.reset_draft();
                        self.draft_ui = DraftUi::from_setup(self.engine.draft());
                        self.note = Some(e);
                    }
                }
            }
            if ui.button("重置").clicked() {
                self.draft_ui = DraftUi::from_setup(self.engine.setup());
            }
        });
        ui.separator();
        // 口径警告（product-boundary.md §0）：PAGE_LAYOUT 是**每页**预算。
        // 用整份文档的耗时去比 30 ms 会得出「2 页 55 ms = 超预算」的假结论。
        let pages = self.engine.res().pages.len().max(1) as u64;
        let per_page = self.engine.layout_ms() / pages;
        ui.label(format!(
            "引擎排版：{} ms（{per_page} ms/页）",
            self.engine.layout_ms()
        ));
        ui.label(match budget::check(budget::PAGE_LAYOUT, per_page) {
            budget::BudgetVerdict::Pass => "预算：通过（每页 ≤ 30 ms）",
            budget::BudgetVerdict::Exceeded => "预算：超（每页 > 30 ms）",
        });
    }

    // ---------------------------------------------------------------- 区域 5：状态栏

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let tokens = *self.theme.tokens();
        egui::Panel::bottom("r5_status").show_inside(ui, |ui| {
            self.regions_drawn[5] = true;
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(self.status_text()).color(tokens.status));
                if let Some(note) = self.status_note() {
                    ui.separator();
                    ui.colored_label(tokens.fg_secondary, format!("· {note}"));
                    // R-48：有诊断时给一个最小入口（状态栏 → 只读诊断列表窗口）。
                    if self.engine.diagnostics_summary().is_some()
                        && ui.small_button("诊断详情").clicked()
                    {
                        self.open_diagnostics_window();
                    }
                }
            });
        });
    }

    // ---------------------------------------------------------------- 区域 4：底部面板

    /// 底部面板（**默认隐藏**，Ctrl/Cmd+J 展开）：一行状态/日志；v1 不可拖高（spec §2.1）。
    fn bottom_panel(&mut self, ui: &mut egui::Ui) {
        let tokens = *self.theme.tokens();
        egui::Panel::bottom("r4_bottom_panel")
            .resizable(false)
            .default_size(96.0)
            .show_inside(ui, |ui| {
                self.regions_drawn[4] = true;
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.colored_label(tokens.fg_primary, "输出");
                    ui.colored_label(tokens.fg_secondary, "Ctrl/Cmd+J 收起");
                });
                ui.separator();
                let line = match self.status_note() {
                    Some(note) => note,
                    None => self.engine.status_text(self.page),
                };
                ui.colored_label(tokens.fg_secondary, line);
            });
    }

    // ---------------------------------------------------------------- 区域 3：画布

    fn canvas_panel(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show_inside(ui, |ui| {
            self.regions_drawn[3] = true;
            let avail = ui.available_size();
            if avail.x < 8.0 || avail.y < 8.0 {
                return; // 窗口缩到几乎没有：跳过本帧，不重光栅化
            }
            let (pw, ph) = paper_pt(&self.engine);
            let fit = (avail.x / pw as f32).min(avail.y / ph as f32).max(0.01);
            let display = fit * self.zoom;
            let ppp = ui.ctx().pixels_per_point();
            let tw = ((pw as f32 * display * ppp).round() as i64).clamp(16, 4096) as u32;
            let th = ((ph as f32 * display * ppp).round() as i64).clamp(16, 4096) as u32;

            // 先分配画布区域：指针/键盘事件与焦点都是"画布这个控件"的（§4.4 第 1 步）。
            let (rect, resp) = ui.allocate_exact_size(avail, egui::Sense::click_and_drag());
            let size = egui::vec2(pw as f32 * display, ph as f32 * display);
            let page_rect = egui::Rect::from_center_size(rect.center() + self.pan, size);

            // 尺寸/页变了才重光栅化（窗口缩放、缩放滑杆、翻页都走这一条路径）
            self.sync_texture(ui, tw, th);

            // 编辑：焦点 → IME 锚点 → 事件 → （有改动）全量重排。必须在贴图/叠层之前跑：
            // ① 候选窗锚点要用本帧光栅化出来的 `ViewMap`；② 打字后同一帧就能看到新文字。
            if let Some(plan) = self.edit_frame(ui, &resp, page_rect, tw, th) {
                // 文档变了：重排已在 `edit_frame` 内完成。重绘走局部（只上传脏矩形）
                // 或整页（页/尺寸/版式变化）——判据在 `edit_frame` 末尾算好。
                self.apply_repaint(ui, plan, tw, th);
            }

            let painter = ui.painter_at(rect);
            // 纸张周围底色取主题 `ui.bg.canvas`（纸张本身仍是引擎纹理，主题不改纸色）。
            painter.rect_filled(rect, 0.0, self.theme.tokens().bg_canvas);
            if let Some(tex) = self.tex.clone() {
                painter.rect_filled(
                    page_rect.translate(egui::vec2(4.0, 4.0)),
                    0.0,
                    egui::Color32::from_black_alpha(56),
                );
                painter.image(
                    tex.id(),
                    page_rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );

                // 编辑叠层（矢量画在纹理之上、纸张矩形之内，不进纹理/不进 PDF，§4.2）：
                // 光标（T-E5 的 `draw_caret`）+ 预编辑串（T-E6 的 `draw_preedit`）。
                // 选区高亮等 T-E4 的 `selection_rects` 下一波做（本轮选区状态完整、无高亮）。
                if let (Some(vm), Some(editor)) = (self.view_map, self.editor.as_ref()) {
                    let input = InputInfo {
                        res: self.engine.res(),
                        page: self.page,
                        vm,
                        canvas: CanvasMap {
                            page_rect,
                            canvas: (tw, th),
                        },
                        focused: resp.has_focus(),
                    };
                    draw_edit_overlay(&painter, editor, &input);
                    // 闪烁：到下一个相位翻转点再重绘。egui 空闲时不出帧，不排这一下
                    // 光标会停在当前相位不动（只在进入闪烁后需要）。
                    if editor.blink_running() {
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(
                                next_blink_wait_ms(editor.blink_elapsed_ms()),
                            ));
                    }
                }
            }

            // 滚轮翻页（§2.2 R3 的要求）
            if resp.hovered() {
                let wheel = ui.input(|i| i.smooth_scroll_delta.y);
                if wheel < -1.0 {
                    self.next_page();
                } else if wheel > 1.0 {
                    self.prev_page();
                }
            }
            // 平移画布：左键拖拽从 T-E6 起是**选文本**（规格 §3.5），平移改用中键拖拽。
            if resp.dragged_by(egui::PointerButton::Middle) {
                self.pan += resp.drag_delta();
            }
            // 键盘翻页：画布有编辑焦点时 ←/→ 归编辑器（移动插入点），翻页只用 PageUp/PageDown。
            let canvas_focused = resp.has_focus();
            if ui.input(|i| {
                i.key_pressed(egui::Key::PageDown)
                    || (!canvas_focused && i.key_pressed(egui::Key::ArrowRight))
            }) {
                self.next_page();
            }
            if ui.input(|i| {
                i.key_pressed(egui::Key::PageUp)
                    || (!canvas_focused && i.key_pressed(egui::Key::ArrowLeft))
            }) {
                self.prev_page();
            }
        });
    }

    /// 按 `(页, 宽, 高)` 同步贴图：没变就不重光栅化。
    ///
    /// 光栅化是整页 CPU 工作（`engine.rs::rasterize`），所以光标闪烁/选区拖拽**不**走
    /// 这条路径（§4.2：叠层不重光栅化）；只有翻页、缩放、编辑后的重排才重做。
    fn sync_texture(&mut self, ui: &egui::Ui, tw: u32, th: u32) {
        if self.tex.is_some() && self.tex_key == (self.page, tw, th) {
            return;
        }
        match self.engine.rasterize(self.page, tw, th) {
            Ok(img) => {
                self.last_ink = img.ink_pixels(16);
                // 光标/预编辑叠层的 L2→L3 映射必须来自当帧 `RasterImage`
                // （规格 §1.2 的唯一构造入口；壳不许自己按 display 算一套）。
                self.view_map = Some(ViewMap::from_raster(&img));
                // 留一份 CPU 镜像：局部重绘打补丁、测试比对纹理内容都要它。
                self.page_img = Some(img.clone());
                let rgba = img.to_rgba8();
                let color =
                    egui::ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &rgba);
                self.tex = Some(ui.ctx().load_texture(
                    format!("page-{}-{}x{}", self.page, tw, th),
                    color,
                    egui::TextureOptions::LINEAR,
                ));
                self.tex_key = (self.page, tw, th);
            }
            Err(e) => {
                self.last_ink = 0;
                self.view_map = None;
                self.page_img = None;
                self.note = Some(e);
            }
        }
    }

    /// 应用一次重绘计划：整页重光栅化 / 局部光栅化 + `TextureHandle::set_partial` / 不动。
    ///
    /// **局部路径的前提**（任何一条不满足就退回整页，不允许半截）：
    /// 1. 纹理正是"当前页 × 当前画布尺寸"（`tex_key` 命中）；
    /// 2. `engine.rasterize_rect` 成功（参数/字体错误 → 整页路径仍会报错并保留旧版面）；
    /// 3. 上传矩形面积 ≤ 页面面积的 35%（判据在 `edit_frame::plan_after_edit` 里算）。
    ///
    /// 局部路径会同步更新 CPU 镜像 `page_img`（并增量维护 `last_ink`），所以
    /// "纹理内容 == 整页光栅化" 这条不变量对调用方永远成立。
    fn apply_repaint(&mut self, ui: &egui::Ui, plan: RepaintPlan, tw: u32, th: u32) {
        let relayout_ms = self.engine.layout_ms();
        let canvas_pixels = (tw as usize).saturating_mul(th as usize);
        // 闭包只捕获值（不能借 `self`：下面要 `&mut self` 调 sync_texture）。
        let page = self.page;
        let stats = |plan: RepaintPlanKind,
                     rect: Option<RasterRect>,
                     rasterize_us,
                     upload_us,
                     mirror_us| {
            RepaintStats {
                plan,
                page,
                rect,
                upload_pixels: match rect {
                    Some(rect) => (rect.width as usize).saturating_mul(rect.height as usize),
                    None => {
                        if matches!(plan, RepaintPlanKind::Full) {
                            canvas_pixels
                        } else {
                            0
                        }
                    }
                },
                canvas_pixels,
                relayout_ms,
                rasterize_us,
                upload_us,
                mirror_us,
            }
        };
        match plan {
            RepaintPlan::Skip => {
                self.last_repaint = Some(stats(RepaintPlanKind::Skip, None, 0, 0, 0));
            }
            RepaintPlan::Full => {
                let t0 = std::time::Instant::now();
                self.tex_key = (usize::MAX, 0, 0);
                self.sync_texture(ui, tw, th);
                self.last_repaint = Some(stats(
                    RepaintPlanKind::Full,
                    None,
                    t0.elapsed().as_micros(),
                    0,
                    0,
                ));
            }
            RepaintPlan::Partial(rect) => {
                let texture_ready = self.tex.is_some() && self.tex_key == (self.page, tw, th);
                if !texture_ready {
                    // 理论不可达（本帧 `sync_texture` 刚跑过）；真发生就退回整页，不丢内容。
                    self.last_repaint = Some(stats(RepaintPlanKind::Skip, None, 0, 0, 0));
                    return self.apply_repaint(ui, RepaintPlan::Full, tw, th);
                }
                let t_raster = std::time::Instant::now();
                let partial = self.engine.rasterize_rect(self.page, tw, th, rect);
                let rasterize_us = t_raster.elapsed().as_micros();
                let img = match partial {
                    Ok(img) => img,
                    Err(e) => {
                        // 局部失败 → 整页（整页仍失败时 sync_texture 会保留旧版面并报错）。
                        self.note = Some(e);
                        self.last_repaint =
                            Some(stats(RepaintPlanKind::Skip, Some(rect), rasterize_us, 0, 0));
                        return self.apply_repaint(ui, RepaintPlan::Full, tw, th);
                    }
                };
                let t_upload = std::time::Instant::now();
                let rgba = img.to_rgba8();
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [rect.width as usize, rect.height as usize],
                    &rgba,
                );
                if let Some(tex) = self.tex.as_mut() {
                    // egui 0.34.3 的局部更新：`(pos, ImageData)` 只上传子块
                    // （`epaint-0.34.3/src/texture_handle.rs:78`），`pos` 是纹理像素坐标。
                    tex.set_partial(
                        [rect.x as usize, rect.y as usize],
                        color,
                        egui::TextureOptions::LINEAR,
                    );
                }
                let upload_us = t_upload.elapsed().as_micros();
                let t_mirror = std::time::Instant::now();
                self.patch_page_image(rect, &img);
                let mirror_us = t_mirror.elapsed().as_micros();
                self.last_repaint = Some(stats(
                    RepaintPlanKind::Partial,
                    Some(rect),
                    rasterize_us,
                    upload_us,
                    mirror_us,
                ));
            }
        }
    }

    /// 把局部重绘结果打进 CPU 镜像，并**增量**维护 `last_ink`（只扫脏矩形，不重扫整页）。
    fn patch_page_image(&mut self, rect: RasterRect, patch: &RasterImage) {
        let Some(page_img) = self.page_img.as_mut() else {
            return; // 没有整页镜像（首帧前/整页失败）→ 不做增量维护
        };
        if patch.width != rect.width || patch.height != rect.height {
            return;
        }
        let dst_w = page_img.width as usize;
        let mut ink_before = 0usize;
        let mut ink_after = 0usize;
        for row in 0..rect.height as usize {
            let dy = rect.y as usize + row;
            let dx = rect.x as usize;
            let Some(dst) = page_img.gray.get_mut(
                dy.saturating_mul(dst_w) + dx..dy.saturating_mul(dst_w) + dx + rect.width as usize,
            ) else {
                return;
            };
            let src_start = row * rect.width as usize;
            let Some(src) = patch.gray.get(src_start..src_start + rect.width as usize) else {
                return;
            };
            for (old, new) in dst.iter_mut().zip(src.iter()) {
                if *old > 16 {
                    ink_before += 1;
                }
                if *new > 16 {
                    ink_after += 1;
                }
                *old = *new;
            }
        }
        self.last_ink = (self.last_ink + ink_after).saturating_sub(ink_before);
    }

    /// 一帧编辑：焦点 → IME 锚点（**早于事件消费**，§4.4 细节 3）→ 事件 → 文档改动时重排。
    ///
    /// 返回 `Some(plan)` = 需要重绘（plan 可能是整页/局部/不动纹理）；`None` = 本帧无事。
    fn edit_frame(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        page_rect: egui::Rect,
        tw: u32,
        th: u32,
    ) -> Option<RepaintPlan> {
        // 没有贴图 = 这一帧没有坐标映射，不消费事件（避免错页命中）。
        let vm = self.view_map?;
        // 重绘判据之一：**插入点换页**（页号是派生量，§3.3）。编辑前后页号不同时，
        // 纹理键 `(page, tw, th)` 已经变了，局部重绘无从谈起 → 只能整页。
        let page_before = self.page;
        // 1. 焦点：点画布 → 请求键盘焦点。焦点是 IME 的隐式开关（§4.3）。
        if resp.clicked() {
            resp.request_focus();
        }
        let focused = resp.has_focus();
        let events: Vec<egui::Event> = ui.input(|i| i.events.clone());
        let input = InputInfo {
            res: self.engine.res(),
            page: self.page,
            vm,
            canvas: CanvasMap {
                page_rect,
                canvas: (tw, th),
            },
            focused,
        };
        // 2. IME 锚点：**每帧都要写，且早于事件消费**（§4.4 细节 3）。
        //    写 `output.ime` 本身就是开 IME（`egui-winit/src/lib.rs:1105`：`allow_ime =
        //    ime.is_some()`）；失去焦点时本帧不写 → winit 自动关。
        if focused {
            if let Some(caret_px) = self
                .editor
                .as_ref()
                .and_then(|editor| editor.caret_rect(&input))
            {
                let caret_egui = input.canvas.rect_px(caret_px);
                ui.ctx().output_mut(|output| {
                    output.ime = Some(egui::output::IMEOutput {
                        rect: caret_egui,
                        cursor_rect: caret_egui,
                    });
                });
            }
        }
        // 3. 事件消费（必须遍历 `input.events`，不能只看 `key_pressed`：IME 是事件不是按键）。
        //    编辑前的插入点留一份：纯移动/选区变化不重排，但插入点可能被键盘移到别的页
        //    （↓ 跨页、Ctrl/Cmd+End），壳要**滚动跟随光标页**（规格 §3.3：页是派生量）。
        let caret_before = self.editor.as_ref().map(|editor| editor.caret().clone());
        let editor = self.editor.as_mut()?;
        let outcome = editor.handle_events(&events, &input);
        let caret_after = editor.caret().clone();
        // 3.5 剪贴板：`Event::Copy`/`Cut` 的文本由编辑器给出（无头可测的纯方法），
        //     壳层负责写进系统剪贴板（egui 0.34.3 的 `Context::copy_text`）。
        //     粘贴走 `Event::Paste(String)`（egui-winit 已从系统剪贴板取内容），
        //     在 `handle_events` 内直接插入，不需要壳层再读剪贴板。
        if let Some(text) = editor.take_clipboard() {
            ui.ctx().copy_text(text);
        }
        // 3.6 本帧改动折算出的脏块集（T-E7）：与树一起交给引擎走增量。
        let dirty = editor.take_dirty();
        if !outcome.relayout {
            // 文档没变 = 只可能变了插入点/选区：不重排、不重光栅化文字；只有"插入点换了页"
            // 才需要换一张页纹理（滚动跟随光标页）。
            if caret_before.as_ref() != Some(&caret_after) {
                let follow = InputInfo {
                    res: self.engine.res(),
                    page: self.page,
                    vm,
                    canvas: CanvasMap {
                        page_rect,
                        canvas: (tw, th),
                    },
                    focused,
                };
                if let Some(page) = self.editor.as_ref().and_then(|ed| ed.caret_page(&follow)) {
                    if page != self.page {
                        self.page = page;
                        // 换页 = 换纹理，没有"局部"可谈（也不该丢内容）。
                        return Some(RepaintPlan::Full);
                    }
                }
            }
            return None;
        }
        // 4. 文档改动 → 把编辑器的 `Tree`（真值）搬进引擎并重排。
        //    **T-E7 的一行切换**（规格 §6.1 T-E6 的"降级路径"）：
        //      有脏块集 → `relayout_dirty`（只重排脏块；缓存不可用/升级时内部回退全量）
        //      没有（未知来源）→ `relayout`（全量兜底，永远可用）
        let tree = editor.tree().clone();
        self.engine.set_tree(tree);
        // V-5 脏状态：文档内容确实变了（不管重排是否成功——树变了就是"未保存"）。
        self.dirty = true;
        // R-50②：编辑后立刻把未保存内容写进 journal（原子写），在重排之前完成——
        // 即使紧接着重排失败/进程崩掉，未保存内容也已经可恢复。
        self.journal_after_edit();
        let reflow = match dirty {
            Some(dirty) => self.engine.relayout_dirty(&dirty),
            None => self.engine.relayout(),
        };
        match reflow {
            Ok(()) => {
                // 编辑可能让页数变少（删字）：把当前页夹回合法范围。
                let pages = self.engine.res().pages.len();
                if pages == 0 {
                    self.page = 0;
                } else if self.page >= pages {
                    self.page = pages - 1;
                }
                // 打字可能把插入点挤到下一页（页号是派生量，规格 §3.3）：当前页跟过去。
                // 否则下一帧 `caret_rect` 在当前页返回 `None` → IME 锚点不写 → 输入法被关。
                let follow = InputInfo {
                    res: self.engine.res(),
                    page: self.page,
                    vm,
                    canvas: CanvasMap {
                        page_rect,
                        canvas: (tw, th),
                    },
                    focused,
                };
                if let Some(editor) = self.editor.as_ref() {
                    if let Some(page) = editor.caret_page(&follow) {
                        self.page = page;
                    }
                }
                Some(self.plan_after_edit(page_before, tw, th))
            }
            Err(e) => {
                // 重排失败（MT-2002/3001）：旧版面还在，报错但不 panic。
                self.note = Some(e);
                None
            }
        }
    }

    /// 重排成功后的重绘判据（规格 §4.4 的 `repaint_page` 落地）。
    ///
    /// 走局部重绘的**全部前提**（缺一即退回整页）：
    /// 1. 插入点没有换页（`page_before == self.page`）；
    /// 2. 引擎给出了局部信息（`dirty_pages() != None`：增量且未升级，页数/页设置/块集合
    ///    都没变——全量重排、改字号、块消失、表格通道非空都会让它返回 `None`）；
    /// 3. 当前页确实变了；当前页没变 → `Skip`（连纹理都不用动）；
    /// 4. 脏矩形换算成像素后非空，且面积 ≤ 页面面积的 35%。
    ///
    /// 任一条件不满足 → `RepaintPlan::Full`（整页重光栅化，结果永远正确）。
    fn plan_after_edit(&self, page_before: usize, tw: u32, th: u32) -> RepaintPlan {
        if self.page != page_before {
            return RepaintPlan::Full;
        }
        let Some(pages) = self.engine.dirty_pages() else {
            return RepaintPlan::Full;
        };
        if !pages.iter().any(|dirty| dirty.page == self.page) {
            // 文档变了但当前页的可见像素没变（比如改动落在别的页）→ 不动纹理。
            return RepaintPlan::Skip;
        }
        let Some((x, y, width, height)) = self.engine.dirty_rect_on_page(self.page) else {
            // 自相矛盾（说这页变了却给不出矩形）→ 保守整页。
            return RepaintPlan::Full;
        };
        let Some(rect) = self.dirty_to_px(x, y, width, height, tw, th) else {
            return RepaintPlan::Full;
        };
        // 面积上限按**页面**面积算（画布可能有纸外留白，按画布算会低估脏区占比）。
        let Ok(geom) = CanvasGeometry::for_canvas(self.engine.res(), tw, th) else {
            return RepaintPlan::Full;
        };
        let page_area_px = (self.engine.res().setup.width.to_pt_f64() * geom.scale)
            * (self.engine.res().setup.height.to_pt_f64() * geom.scale);
        let dirty_area_px = f64::from(rect.width) * f64::from(rect.height);
        if page_area_px <= 0.0
            || dirty_area_px * 1000.0 > page_area_px * PARTIAL_REPAINT_MAX_AREA_PERMILLE as f64
        {
            return RepaintPlan::Full;
        }
        RepaintPlan::Partial(rect)
    }

    /// 脏矩形（L1 版心坐标，1/1000 pt）→ 画布像素矩形（向外取整 + 外扩 + 夹到画布）。
    ///
    /// 换算只走 [`CanvasGeometry`]（与光栅化同一份仿射参数）；向外取整保证
    /// "脏矩形覆盖整页光栅化里变化的所有像素"不会因为取整被切掉半列。
    fn dirty_to_px(
        &self,
        x: Length,
        y: Length,
        width: Length,
        height: Length,
        tw: u32,
        th: u32,
    ) -> Option<RasterRect> {
        let res = self.engine.res();
        let geom = CanvasGeometry::for_canvas(res, tw, th).ok()?;
        let margin_pt = res.setup.margin.to_pt_f64();
        let (px0, py0) = geom.page_pt_to_px(margin_pt + x.to_pt_f64(), margin_pt + y.to_pt_f64());
        let (px1, py1) = geom.page_pt_to_px(
            margin_pt + x.to_pt_f64() + width.to_pt_f64(),
            margin_pt + y.to_pt_f64() + height.to_pt_f64(),
        );
        let pad = DIRTY_RECT_PAD_PX;
        let x0 = (px0.floor() - pad).clamp(0.0, f64::from(tw)) as u32;
        let y0 = (py0.floor() - pad).clamp(0.0, f64::from(th)) as u32;
        let x1 = (px1.ceil() + pad).clamp(0.0, f64::from(tw)) as u32;
        let y1 = (py1.ceil() + pad).clamp(0.0, f64::from(th)) as u32;
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        Some(RasterRect {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        })
    }

    // ---------------------------------------------------------------- 命令面板浮层

    /// 命令面板（spec §3）：顶部居中浮层，底色/文字/高亮/边框全部取主题 token。
    ///
    /// 只画不跑逻辑：过滤/高亮/执行都在 `crate::palette` 与
    /// [`MatiaApp::execute_palette_selected`]；点击行 = 高亮该行并执行。
    fn command_palette(&mut self, ui: &mut egui::Ui) {
        if !self.palette.is_open() {
            return;
        }
        let lang = self.lang;
        let tokens = *self.theme.tokens();
        // TextEdit 要 `&mut String`；与状态机比对后再回写，保证"输入变 → 高亮归零"。
        let mut query = self.palette.query().to_string();
        let mut clicked: Option<usize> = None;
        let mut hovered: Option<usize> = None;
        // 插件命令借用 `self.plugins`；本帧内只读，悬停/点击结果延后到闭包外再改状态。
        let plugin_commands = self.palette_commands();
        let selected_before = self.palette.selected();
        let area = egui::Area::new(egui::Id::new("command_palette"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 64.0));
        area.show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(tokens.bg_panel)
                .stroke(egui::Stroke::new(1.0, tokens.border))
                .corner_radius(egui::CornerRadius::same(4))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_min_width(560.0);
                    let edit = ui.add(egui::TextEdit::singleline(&mut query).hint_text(format!(
                        "过滤命令…（{} 开/关，Esc 关闭）",
                        palette::OPEN_SHORTCUT_LABEL
                    )));
                    if !edit.has_focus() {
                        edit.request_focus();
                    }
                    ui.separator();
                    let results = palette::filter_commands(&query, lang, &plugin_commands);
                    let selected = selected_before.min(results.len().saturating_sub(1));
                    if results.is_empty() {
                        ui.colored_label(tokens.fg_secondary, "没有匹配的命令");
                    }
                    for (index, cmd) in results.iter().enumerate() {
                        // 只有已实现的 4 条内置命令（open/export/save/save_as）不是灰色；
                        // 占位命令与插件命令都还没有真实执行路径（插件命令的提示见 §S-20）。
                        let available = matches!(
                            cmd.action(),
                            CommandAction::OpenDocument
                                | CommandAction::ExportPdf
                                | CommandAction::Save
                                | CommandAction::SaveAs
                        );
                        let color = if index == selected {
                            tokens.accent
                        } else if available {
                            tokens.fg_primary
                        } else {
                            tokens.fg_disabled
                        };
                        let title = cmd.title(lang);
                        let label = egui::RichText::new(format!("{title}    {}", cmd.id()))
                            .color(color)
                            .size(14.0);
                        // 高亮行底色 = `ui.selection`（15% accent）；面板底色 = `ui.bg.panel`。
                        let row = egui::Button::new(label)
                            .fill(if index == selected {
                                tokens.selection
                            } else {
                                tokens.bg_panel
                            })
                            .stroke(egui::Stroke::NONE)
                            .min_size(egui::vec2(ui.available_width(), 0.0));
                        let response = ui.add(row);
                        if response.hovered() {
                            hovered = Some(index);
                        }
                        if response.clicked() {
                            clicked = Some(index);
                        }
                    }
                    ui.separator();
                    ui.colored_label(
                        tokens.fg_secondary,
                        "Enter 执行高亮项 · ↑/↓ 移动 · 灰色为占位命令或插件命令（运行时未接入）",
                    );
                });
        });
        // 鼠标悬停与键盘高亮是同一个状态（悬停过的行，键盘从它继续移动）。
        if let Some(index) = clicked.or(hovered) {
            self.palette.set_selected(index);
        }
        if clicked.is_some() {
            let _ = self.execute_palette_selected();
        } else {
            self.palette.set_query(&query);
        }
    }

    // ---------------------------------------------------------------- 打开对话框

    fn open_window(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(mut path) = self.open_dialog.clone() else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        egui::Window::new("打开 .mta")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(&ctx, |ui| {
                ui.label("路径（相对仓根或绝对路径）：");
                ui.add(egui::TextEdit::singleline(&mut path).desired_width(420.0));
                ui.horizontal(|ui| {
                    if ui.button("打开").clicked() {
                        confirm = true;
                    }
                    if ui.button("取消").clicked() {
                        self.open_dialog = None;
                    }
                });
            });
        if confirm {
            self.open_path(&path);
        } else if !open {
            self.open_dialog = None;
        } else {
            self.open_dialog = Some(path);
        }
    }

    /// 「另存为」对话框：**最小实现**——壳内路径输入框（与「打开」同款控件）。
    ///
    /// 取舍：生产级"另存为"该用系统文件对话框（rfd / 平台原生 API），但本仓
    /// **不引新依赖**（任务硬规则），且"打开"在 v0 已经用同一种壳内路径框。
    /// 所以这里与既有交互保持一致：输入路径 → 保存。无头测试不经过 UI，直接调
    /// [`MatiaApp::save_to`]（保存落点与 Ctrl/Cmd+S 完全相同）。
    fn save_window(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(mut path) = self.save_dialog.clone() else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        egui::Window::new("另存为 .mta")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(&ctx, |ui| {
                ui.label("保存路径（相对仓根或绝对路径）：");
                ui.add(egui::TextEdit::singleline(&mut path).desired_width(420.0));
                ui.horizontal(|ui| {
                    if ui.button("保存").clicked() {
                        confirm = true;
                    }
                    if ui.button("取消").clicked() {
                        self.save_dialog = None;
                    }
                });
            });
        if confirm {
            self.save_dialog = None;
            let _ = self.save_to(std::path::Path::new(&path));
        } else if !open {
            self.save_dialog = None;
        } else {
            self.save_dialog = Some(path);
        }
    }

    /// 崩溃恢复对话框（R-50②）：**发现未保存修改时显式询问**，不自动覆盖、不静默丢弃。
    ///
    /// 「恢复」= 把 journal 的树换进内存并重排（原文件不动，保存后才写回）；
    /// 「丢弃」= 只删 journal，原文件不动。恢复失败（journal 被删/损坏）只进状态栏。
    fn recovery_window(&mut self, ui: &mut egui::Ui) {
        let Some(journal) = self.pending_recovery.clone() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let mut choice: Option<bool> = None;
        egui::Window::new("发现未保存的修改（崩溃恢复）")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(&ctx, |ui| {
                ui.label(format!(
                    "上次退出前有未保存的修改（journal：{}）。",
                    journal.display()
                ));
                ui.label(
                    "「恢复」把修改读回编辑器（原文件不动，保存后才写回）；「丢弃」只删日志。",
                );
                ui.horizontal(|ui| {
                    if ui.button("恢复未保存修改").clicked() {
                        choice = Some(true);
                    }
                    if ui.button("丢弃").clicked() {
                        choice = Some(false);
                    }
                });
            });
        match choice {
            Some(true) => {
                let _ = self.recover_journal();
            }
            Some(false) => self.discard_recovery(),
            None => {}
        }
    }

    /// 把当前窗口标题（含 `*` 脏标记）同步到真实窗口；**只在变化时**发命令。
    ///
    /// 无头路径（测试/冒烟）里 `ViewportCommand` 只是被 egui 收下，无副作用；
    /// 有头路径下一帧 winit 改标题。标题文案由 [`MatiaApp::window_title`] 唯一决定。
    fn sync_window_title(&mut self, ui: &egui::Ui) {
        let title = self.window_title();
        if self.last_window_title.as_deref() == Some(title.as_str()) {
            return;
        }
        self.last_window_title = Some(title.clone());
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Title(title));
    }
}

/// 窗口入口必须实现这个 trait；界面本体在 [`MatiaApp::draw`]。
///
/// egui/eframe 0.34 把 `App::update(&Context)` 换成了 **`App::ui(&mut Ui)`**
/// （面板从 `ctx` 上搬到 Ui 里）。这里跟的是新接口：`update` 已经带
/// `#[deprecated]`，用它 `clippy -D warnings` 当场红。
impl eframe::App for MatiaApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // R-50①：真窗口路径每帧驱动自动保存（无头 `draw` 路径不跑，测试用注入时钟）。
        self.tick_autosave();
        self.draw(ui);
        let ctx = ui.ctx().clone();
        self.window_tick(&ctx);
    }
}

/// 纸张尺寸（pt）。
fn paper_pt(engine: &ShellEngine) -> (f64, f64) {
    let setup = engine.setup();
    (setup.width.to_pt_f64(), setup.height.to_pt_f64())
}

/// 五语言下拉的选项（顺序与 `matia_i18n::ALL` 一致）。
const LANGS: [(Lang, &str); 5] = [
    (Lang::ZhHans, "简体中文"),
    (Lang::En, "English"),
    (Lang::Ja, "日本語"),
    (Lang::Ko, "한국어"),
    (Lang::Ar, "العربية"),
];

fn lang_label(lang: Lang) -> &'static str {
    LANGS
        .iter()
        .find(|(l, _)| *l == lang)
        .map(|(_, s)| *s)
        .unwrap_or("简体中文")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lang_label_covers_all_five_languages() {
        // 五语言下拉不能漏语言（PRD §20 / C-11）
        for lang in matia_i18n::ALL {
            let label = lang_label(lang);
            assert!(!label.is_empty(), "{lang:?} 的下拉标签为空");
        }
        assert_eq!(lang_label(Lang::En), "English");
    }

    #[test]
    fn test_draft_ui_roundtrips_through_page_setup() {
        // UI 的浮点编辑态 → 定点 PageSetup → 回读，必须稳定（ADR-0002）
        let setup = matia_core::layout::PageSetup::a4_default();
        let draft = DraftUi::from_setup(&setup);
        assert_eq!(draft.body_pt, setup.body_size.to_pt_f64() as f32);
        assert_eq!(draft.margin_pt, setup.margin.to_pt_f64() as f32);
        assert_eq!(draft.heading_pt, setup.heading_size.to_pt_f64() as f32);
        assert_eq!(draft.line_height_permille, setup.line_height_permille);
        // 写回后逐字段相等
        assert_eq!(
            length_from_pt(draft.body_pt),
            setup.body_size,
            "正文号回写必须等于原值"
        );
    }

    #[test]
    fn test_command_groups_have_expected_sizes() {
        // R1 的三个菜单直接读 GROUPS：条数被 ADR-0006 钉死，壳不许自己数错
        for (group, expected) in [("file", 18usize), ("edit", 16), ("insert", 26)] {
            let n = GROUPS
                .iter()
                .find(|(g, _)| *g == group)
                .map(|(_, n)| *n)
                .unwrap_or(0);
            assert_eq!(n, expected, "{group} 组条数与 ADR-0006 不一致");
            let listed = registry()
                .iter()
                .filter(|c| c.id.starts_with(group))
                .take(expected + 1)
                .count();
            assert_eq!(listed, expected, "{group} 组实际命令数必须等于 {expected}");
        }
    }

    /// 端到端（无头 UI）：注入 IME `Preedit` → `Commit`，走 `MatiaApp::draw` 的真实路径，
    /// 断言 ① 编辑器文档树变化；② 引擎的树被替换（重排吃的是编辑后的树）；③ 画布重光栅化。
    ///
    /// 与 `editor.rs` 的单元测试分工：那边测"事件 → Tree/Patch"的纯逻辑，这里测 **app.rs
    /// 接线**（edit_frame 的 relayout → set_tree → sync_texture 链路）。
    fn repo_path(rel: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(rel)
    }

    /// 跑一帧无头 UI（与 `headless.rs` 的冒烟路径同构：同一份 `draw` + CPU 光栅化）。
    fn run_frame(
        ctx: &egui::Context,
        app: &mut MatiaApp,
        painter: &mut crate::headless::FramePainter,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            max_texture_side: Some(8192),
            ..Default::default()
        };
        // 键盘事件的修饰键**同时**写进 `RawInput.modifiers`：真实 winit 路径两者一致，
        // 而壳层的 Ctrl/Cmd+B、Ctrl/Cmd+J 读的是 `i.modifiers`（事件级判定用于 P/Esc）。
        input.modifiers = events
            .iter()
            .rev()
            .find_map(|event| match event {
                egui::Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        input.events = events;
        let mut out = ctx.run_ui(input, |ui| app.draw(ui));
        painter.paint(ctx, &mut out, 1280, 800);
        out
    }

    #[test]
    fn test_app_ime_commit_roundtrip_headless() {
        let doc = repo_path("bench/a10-minimal/book.mta");
        let font = repo_path("assets/fonts/SourceHanSerifSC-Regular.otf");
        if !doc.exists() || !font.exists() {
            eprintln!("跳过：样张/字体缺失（scripts/bootstrap.sh 未拉）");
            return;
        }
        let engine = crate::open_document(&doc.to_string_lossy(), Some(&font.to_string_lossy()))
            .expect("A-10 样张必须能打开");
        let mut app = MatiaApp::new(engine, font.to_string_lossy().to_string());
        // R-50②：本用例编辑的是**仓库样张**——崩溃恢复 journal 是文档同目录隐藏文件，
        // 写进 bench/ 会污染仓库树并影响其它用例；此处关闭（journal 用例在临时目录里测）。
        app.journal_enabled = false;
        let ctx = egui::Context::default();
        MatiaApp::install_context(&ctx, app.engine().font_bytes());
        let mut painter = crate::headless::FramePainter::new();

        // 第一帧：建画布纹理（无事件）。
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        assert!(app.last_ink() > 0, "首帧画布必须落墨");

        // 第二、三帧：点一下画布拿键盘焦点（焦点 = IME 的隐式开关，§4.3）。
        // 坐标在纸张版心内（6 区布局后画布左界 = 活动栏 48 + 侧栏 240，纸张随可用宽度居中）。
        let pos = egui::pos2(640.0, 400.0);
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let focused_frame = run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        // 画布拿到焦点后必须写 `output.ime`——**写它就是开 IME**（`egui-winit` 的
        // `allow_ime = ime.is_some()`，规格 §4.3），同时也把候选窗锚到插入点。
        assert!(
            focused_frame.platform_output.ime.is_some(),
            "画布获得焦点后必须写 PlatformOutput.ime（否则 IME 永远不会被打开）"
        );

        // 点击定位后：目标节点 = 当前插入点所在节点（点击会改插入点，这是 T-E2/T-E6 的行为）。
        let node_id = app
            .editor
            .as_ref()
            .expect("A-10 样张必须有编辑层")
            .caret()
            .node_id
            .0
            .clone();
        let node_text = |app: &MatiaApp| -> String {
            app.editor
                .as_ref()
                .expect("editor")
                .tree()
                .nodes
                .iter()
                .find(|node| node.id == node_id)
                .map(|node| node.text.clone())
                .expect("节点必须在树里")
        };
        let before = node_text(&app);
        let caret_after_click = app.editor.as_ref().expect("editor").caret().clone();
        // 点击必须真的改了插入点（否则命中链路断了，下面的"插在插入点"断言会退化成插在块首）。
        assert!(
            caret_after_click.byte_offset > 0,
            "点画布中部后插入点必须在文本中间（hit_test → DocMap 链路），实得 {}",
            caret_after_click.byte_offset
        );
        let expected = format!(
            "{}{}{}",
            before
                .get(..caret_after_click.byte_offset)
                .expect("字符边界"),
            "你",
            before
                .get(caret_after_click.byte_offset..)
                .expect("字符边界")
        );

        // 第四帧：注入 IME Preedit → Commit（同一帧），必须走 app 的编辑 → 重排 → 重光栅化。
        let committed_frame = run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![
                egui::Event::Ime(egui::ImeEvent::Preedit("ni".into())),
                egui::Event::Ime(egui::ImeEvent::Commit("你".into())),
            ],
        );
        let after = node_text(&app);
        assert_eq!(after.len(), before.len() + 3, "上屏必须让节点变长 3 字节");
        assert_eq!(
            after, expected,
            "上屏文本必须插在点击得到的插入点（不是块首）"
        );

        // 引擎侧：排版用的树已经是编辑后的树（app 接线无误才会成立）。
        let engine_node = app
            .engine()
            .doc()
            .tree
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .map(|node| node.text.clone())
            .expect("引擎树里必须有同一节点");
        assert_eq!(
            engine_node, after,
            "ShellEngine::set_tree 必须拿到编辑后的树"
        );
        // 重光栅化：画布仍有墨（文字像素来自编辑后的树）。
        assert!(app.last_ink() > 0, "编辑后画布必须重新落墨");
        // 候选窗锚点仍然每帧都写（打字时候选窗跟手，§4.4 细节 3）。
        assert!(
            committed_frame.platform_output.ime.is_some(),
            "编辑帧也必须写 PlatformOutput.ime（候选窗锚点每帧刷新）"
        );
    }

    /// A-10 样张 + 无头上下文的公共夹具（返回 `None` = 样张/字体缺，按仓库惯例跳过）。
    fn open_sample() -> Option<(MatiaApp, egui::Context, crate::headless::FramePainter)> {
        open_sample_at(None)
    }

    /// 测试用"没有插件"的目录（不存在 → `Plugins::discover` 返回空集合，不读真实 HOME）。
    fn empty_plugin_dir() -> std::path::PathBuf {
        std::env::temp_dir().join("matia-tv2r-no-such-plugin-dir")
    }

    /// A-10 样张的无头夹具：`plugin_dir = Some(夹具根)` 时注入插件目录（测试确定性，
    /// 不读真实 `~/.local/share/matia/plugins` / `MATIA_PLUGIN_DIR`）。
    fn open_sample_at(
        plugin_dir: Option<&std::path::Path>,
    ) -> Option<(MatiaApp, egui::Context, crate::headless::FramePainter)> {
        let doc = repo_path("bench/a10-minimal/book.mta");
        let font = repo_path("assets/fonts/SourceHanSerifSC-Regular.otf");
        if !doc.exists() || !font.exists() {
            eprintln!("跳过：样张/字体缺失（scripts/bootstrap.sh 未拉）");
            return None;
        }
        let engine = open_engine_at(&doc, &font);
        let dir = plugin_dir
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(empty_plugin_dir);
        let mut app = MatiaApp::new_with_plugins(
            engine,
            font.to_string_lossy().to_string(),
            Some(&dir),
            None,
        );
        // 测试不读真实 `~/.config/matia/ui.conf`（否则本机配置会让布局/主题断言变环境函数）。
        app.ui_config = UiConfig::default();
        app.theme = Theme::for_kind(app.ui_config.theme);
        app.applied_theme = None;
        app.ui_conf_path = None;
        // R-50②：无头夹具默认不写崩溃恢复 journal（不在仓库样张目录留隐藏文件）；
        // 测 journal 的用例显式打开并断言文件内容/时间线。
        app.journal_enabled = false;
        app.pending_recovery = None;
        let ctx = egui::Context::default();
        MatiaApp::install_context(&ctx, app.engine().font_bytes());
        let painter = crate::headless::FramePainter::new();
        Some((app, ctx, painter))
    }

    /// A-10 样张 → 排好版的引擎（插件测试要造第二个 app 时复用）。
    fn open_engine_at(doc: &std::path::Path, font: &std::path::Path) -> ShellEngine {
        let engine = crate::open_document(&doc.to_string_lossy(), Some(&font.to_string_lossy()))
            .expect("A-10 样张必须能打开");
        engine
    }

    /// 测试用独立 `ui.conf` 路径（临时目录，不碰 HOME；同一进程内用纳秒去重）。
    fn test_conf_path(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "matia-tv1-app-{tag}-{}-{nanos}.conf",
            std::process::id()
        ))
    }

    /// 把 UI 配置重置成默认值、注入临时 `ui.conf`、进入无头记账模式（动作只计数不落盘）。
    fn reset_ui(app: &mut MatiaApp, conf: &std::path::Path) {
        app.ui_config = UiConfig::default();
        app.theme = Theme::for_kind(app.ui_config.theme);
        app.applied_theme = None;
        app.ui_conf_path = Some(conf.to_path_buf());
        app.dispatch = DispatchCounts::default();
        app.palette.close();
        app.record_only_actions = true;
        app.journal_enabled = false;
        app.pending_recovery = None;
    }

    /// 一个"按下"的键盘事件（修饰键随事件走，与 winit 一致）。
    fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// 内置主题的 applied 身份（无插件叠加）。
    fn applied_builtin(kind: ThemeKind) -> AppliedTheme {
        AppliedTheme { kind, plugin: None }
    }

    /// 拖选是**纯叠层变化**：文档不变 → 不重排、不重光栅化（`tex_key` 与墨像素数都不变），
    /// 只把选区画进矢量叠层（§4.2/§3.3）。这是"选区不得触发重光栅化"的机器判据。
    #[test]
    fn test_drag_select_does_not_rerasterize() {
        let Some((mut app, ctx, mut painter)) = open_sample() else {
            return;
        };
        // 预热两帧：egui 的可调面板尺寸在首帧后才稳定，纹理会因可用尺寸变化而合法
        // 重做一次——必须在两帧**之后**再记录"拖选前的纹理键"，否则测的是面板落位。
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        assert!(app.last_ink() > 0, "预热帧画布必须落墨");
        let ink_before = app.last_ink();
        let tex_key_before = app.tex_key;
        let tree_before = app.engine().doc().tree.clone();

        // 第二帧：在画布上按下 → 拖到另一点（同一帧内 press + move，不释放）。
        let from = egui::pos2(500.0, 400.0);
        let to = egui::pos2(600.0, 500.0);
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![
                egui::Event::PointerButton {
                    pos: from,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerMoved(to),
            ],
        );

        // ① 选区真的产生了（否则"不重光栅化"是空对空）。
        let editor = app.editor.as_ref().expect("A-10 样张必须有编辑层");
        assert!(
            !editor.selection().is_collapsed(),
            "按下 + 拖动必须产生非折叠选区"
        );
        assert!(
            editor.selection().anchor != editor.selection().focus,
            "拖选必须让 anchor/focus 落在不同插入点"
        );
        // ② 文档未被改动。
        assert_eq!(
            app.engine().doc().tree,
            tree_before,
            "选区变化不得改动文档树"
        );
        // ③ 没有重光栅化：纹理键与墨像素数都不变（只重画叠层）。
        assert_eq!(
            app.tex_key, tex_key_before,
            "拖选不得触发重光栅化（tex_key 必须不变）"
        );
        assert_eq!(
            app.last_ink(),
            ink_before,
            "拖选不得触发重光栅化（墨像素数必须不变）"
        );
    }

    /// 滚动跟随光标页：Ctrl/Cmd+End 把插入点移到文档尾，壳层当前页必须跟到末页
    /// （页是派生量，§3.3；否则下一帧 `caret_rect` 在当前页返回 None → IME 锚点丢）。
    #[test]
    fn test_keyboard_follows_caret_page() {
        let Some((mut app, ctx, mut painter)) = open_sample() else {
            return;
        };
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        let pages = app.engine().res().pages.len();
        if pages < 2 {
            eprintln!("跳过：A-10 样张只有 {pages} 页，跨页跟随没有信息量");
            return;
        }
        assert_eq!(app.page, 0, "夹具前提：打开文档停在第 1 页");

        // 让画布拿到键盘焦点（点击 = 请求焦点，焦点是事件入口的开关）。
        let pos = egui::pos2(500.0, 400.0);
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );

        // Ctrl/Cmd+End = 文档尾（§3.7 的 `DocEnd`）。
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![egui::Event::Key {
                key: egui::Key::End,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
        );
        assert_eq!(
            app.page,
            pages - 1,
            "Ctrl/Cmd+End 后壳层当前页必须跟到插入点所在页（末页）"
        );
        let editor = app.editor.as_ref().expect("A-10 样张必须有编辑层");
        let last_len = app
            .engine()
            .doc()
            .tree
            .nodes
            .iter()
            .rev()
            .find(|node| !node.text.is_empty())
            .map(|node| node.text.len())
            .unwrap_or(0);
        assert_eq!(
            editor.caret().byte_offset,
            last_len,
            "Ctrl/Cmd+End 必须把插入点放到文档最后一个可编辑节点的末尾"
        );
    }

    /// 6 区布局（S-17）：默认可见性 + Ctrl/Cmd+B / Ctrl/Cmd+J 翻转 + 立即写回 `ui.conf`。
    #[test]
    fn test_layout_regions_visibility() {
        let Some((mut app, ctx, mut painter)) = open_sample() else {
            return;
        };
        let conf = test_conf_path("layout");
        reset_ui(&mut app, &conf);
        let res_before = app.engine().res().clone();
        let layout_ms_before = app.engine().layout_ms();

        // 默认：菜单/活动栏/侧栏/画布/状态栏显示，底部面板**隐藏**（spec §2.1）。
        assert_eq!(
            app.regions_visible(),
            [true, true, true, true, false, true],
            "默认 6 区可见性必须逐项等于 spec §2.1"
        );
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        assert_eq!(
            app.regions_drawn(),
            [true; 6],
            "默认布局下 6 个区域都必须被处理（冒烟断言依赖它）"
        );

        // Ctrl/Cmd+B：折叠侧栏（画布变宽；区域仍被"处理"）。
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![key_event(egui::Key::B, egui::Modifiers::COMMAND)],
        );
        assert_eq!(
            app.regions_visible(),
            [true, true, false, true, false, true],
            "Ctrl/Cmd+B 之后侧栏必须不可见"
        );
        assert_eq!(
            app.regions_drawn(),
            [true; 6],
            "折叠侧栏后其余区域仍必须被处理"
        );
        // 布局切换**不重排**：折叠只改可用宽度（页是派生量，spec §2.1 尾注）。
        assert_eq!(
            *app.engine().res(),
            res_before,
            "Ctrl/Cmd+B 折叠侧栏不得重排（LayoutResult 逐字段不变）"
        );
        assert_eq!(
            app.engine().layout_ms(),
            layout_ms_before,
            "Ctrl/Cmd+B 折叠侧栏不得触发排版"
        );

        // Ctrl/Cmd+J：展开底部面板。
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![key_event(egui::Key::J, egui::Modifiers::COMMAND)],
        );
        assert_eq!(
            app.regions_visible(),
            [true, true, false, true, true, true],
            "Ctrl/Cmd+J 之后底部面板必须可见"
        );

        // 折叠状态必须**立即**写回 ui.conf（不是退出时写）。
        let saved = UiConfig::load(&conf);
        assert!(!saved.sidebar, "侧栏折叠必须写回 ui.conf");
        assert!(saved.bottom_panel, "底部面板展开必须写回 ui.conf");

        // 两个开关互相独立：同帧再翻一次必须回到默认可见性。
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![
                key_event(egui::Key::B, egui::Modifiers::COMMAND),
                key_event(egui::Key::J, egui::Modifiers::COMMAND),
            ],
        );
        assert_eq!(
            app.regions_visible(),
            [true, true, true, true, false, true],
            "再次 Ctrl/Cmd+B / Ctrl/Cmd+J 必须逐项恢复默认可见性"
        );
        assert_eq!(
            *app.engine().res(),
            res_before,
            "Ctrl/Cmd+J 展开底部面板不得重排（LayoutResult 逐字段不变）"
        );
        assert_eq!(
            app.engine().layout_ms(),
            layout_ms_before,
            "Ctrl/Cmd+J 展开底部面板不得触发排版"
        );
        let _ = std::fs::remove_file(&conf);
    }

    /// 活动栏 4 个按钮：每个动作都必须被调用一次（打开/导出计数、主题翻转、面板打开）。
    #[test]
    fn test_activity_bar_buttons_dispatch() {
        let Some((mut app, _ctx, _painter)) = open_sample() else {
            return;
        };
        let conf = test_conf_path("activity");
        reset_ui(&mut app, &conf);
        assert_eq!(
            app.dispatch,
            DispatchCounts::default(),
            "夹具前提：计数从 0 开始"
        );
        assert_eq!(app.ui_config.theme, ThemeKind::Light);

        // 四个按钮各点一次（活动栏按钮 → dispatch_activity 的**同一入口**）。
        for button in [
            ActivityButton::Open,
            ActivityButton::Export,
            ActivityButton::Theme,
            ActivityButton::Palette,
        ] {
            app.dispatch_activity(button);
        }
        assert_eq!(
            app.dispatch,
            DispatchCounts {
                open: 1,
                export: 1,
                theme_toggle: 1,
                palette_open: 1,
            },
            "4 个活动栏按钮的动作必须各被调用一次"
        );

        // 打开/导出动作在无头记账模式下不产生 IO（测试不弹对话框、不写 PDF）。
        assert!(
            app.open_dialog.is_none(),
            "无头记账模式不得真的弹打开对话框"
        );
        // 主题按钮：亮 → 暗，token 表整体换成暗色，并立即写回 ui.conf。
        assert_eq!(
            app.ui_config.theme,
            ThemeKind::Dark,
            "主题按钮必须把亮色翻成暗色"
        );
        assert_eq!(
            app.theme.tokens(),
            Theme::dark().tokens(),
            "主题 token 必须整体换成暗色表"
        );
        let saved = UiConfig::load(&conf);
        assert_eq!(saved.theme, ThemeKind::Dark, "主题切换必须立即写回 ui.conf");
        // 命令面板按钮：面板必须打开。
        assert!(app.palette.is_open(), "命令面板按钮必须把面板打开");

        // 幂等性：主题再点一次翻回亮色；面板已开时再点不得重复计数。
        app.dispatch_activity(ActivityButton::Theme);
        app.dispatch_activity(ActivityButton::Palette);
        assert_eq!(app.ui_config.theme, ThemeKind::Light);
        assert_eq!(app.dispatch.theme_toggle, 2, "第二次主题点击必须再计一次");
        assert_eq!(
            app.dispatch.palette_open, 1,
            "面板已展开时再次点按钮不得重复计数"
        );
        let _ = std::fs::remove_file(&conf);
    }

    /// D-21「v1 用纯文字按钮」的回归钉：活动栏 4 个标签必须是纯文字，且放得下 48px 活动栏。
    ///
    /// 为什么钉字符类别而不是像素：豆腐块也是墨，冒烟的「PNG 非白比例 > 0.5%」抓不到
    /// R-16；无头截图只能证明"画了东西"，这里从源头证明"画的是文字而不是 emoji 图标"。
    /// 宽度判据与 [`ACTIVITY_BAR_LABELS`] 的文档同口径（内容宽 40px、按钮内边距 2×4px、
    /// 默认按钮字号 14pt 下汉字全角 14px）。
    #[test]
    fn test_activity_bar_labels_are_plain_text() {
        const PANEL_CONTENT_WIDTH: f32 = 48.0 - 2.0 * 4.0; // exact_size − 左右内边距
        const BUTTON_PADDING_X2: f32 = 2.0 * 4.0; // egui 默认 button_padding.x = 4
        const CJK_GLYPH_WIDTH: f32 = 14.0; // TextStyle::Button 默认 14pt，汉字全角
        for label in ACTIVITY_BAR_LABELS {
            assert!(!label.is_empty(), "活动栏按钮不得有无字标签");
            assert!(
                label
                    .chars()
                    .all(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
                "D-21：活动栏标签必须是纯文字（不得含 emoji/图标字形）：{label:?}"
            );
            let width = label.chars().count() as f32 * CJK_GLYPH_WIDTH + BUTTON_PADDING_X2;
            assert!(
                width <= PANEL_CONTENT_WIDTH,
                "活动栏标签 {label:?} 宽 {width}px 超出 48px 活动栏内容宽 {PANEL_CONTENT_WIDTH}px"
            );
        }
    }

    /// 命令面板：过滤结果内容等式 + Esc 关闭（快捷键走真实事件路径）。
    #[test]
    fn test_command_palette_filter_and_escape() {
        let Some((mut app, ctx, mut painter)) = open_sample() else {
            return;
        };
        let conf = test_conf_path("palette-filter");
        reset_ui(&mut app, &conf);

        // Ctrl/Cmd+Shift+P 打开（事件级判定：修饰键语义完整）。
        let open_mods = egui::Modifiers {
            command: true,
            shift: true,
            ..egui::Modifiers::NONE
        };
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![key_event(egui::Key::P, open_mods)],
        );
        assert!(app.palette.is_open(), "Ctrl/Cmd+Shift+P 必须打开命令面板");
        assert_eq!(app.dispatch.palette_open, 1, "快捷键打开也要计数");

        // 过滤"导出"：结果内容**逐项**等于 [file.export.pdf]（不是"数量 > 0"）。
        app.palette.set_query("导出");
        let got: Vec<&str> = app
            .palette
            .results(app.lang, &[])
            .iter()
            .map(|c| c.id())
            .collect();
        assert_eq!(
            got,
            vec!["file.export.pdf"],
            "过滤\"导出\"的结果内容必须逐项等于 [file.export.pdf]"
        );

        // 大小写不敏感的 id/标题过滤："PDF" 与 "pdf" 结果相同。
        app.palette.set_query("PDF");
        let upper: Vec<&str> = app
            .palette
            .results(app.lang, &[])
            .iter()
            .map(|c| c.id())
            .collect();
        app.palette.set_query("pdf");
        let lower: Vec<&str> = app
            .palette
            .results(app.lang, &[])
            .iter()
            .map(|c| c.id())
            .collect();
        assert_eq!(upper, lower, "过滤必须大小写不敏感");
        assert_eq!(upper, vec!["file.export.pdf"]);

        // 空输入 = 前 12 条（已实现 4 条 + registry 前 8 条，顺序确定）。
        // R-50③：save/save_as 进入已实现命令表（palette.rs 的 IMPLEMENTED_COMMANDS
        // 由 2 条扩到 4 条），面板候选序列按"已实现命令在前"的既有规则前移。
        app.palette.set_query("");
        let first12: Vec<&str> = app
            .palette
            .results(app.lang, &[])
            .iter()
            .map(|c| c.id())
            .collect();
        assert_eq!(first12.len(), 12, "空输入必须正好 12 条");
        assert_eq!(
            first12,
            vec![
                "file.open",
                "file.export.pdf",
                "file.save",
                "file.save_as",
                "file.cmd00",
                "file.cmd01",
                "file.cmd02",
                "file.cmd03",
                "file.cmd04",
                "file.cmd05",
                "file.cmd06",
                "file.cmd07",
            ],
            "空输入前 12 条必须是已实现 4 条 + registry 前 8 条（顺序确定）"
        );

        // Esc 关闭（真实键盘事件路径，不是直接调 close）。
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![key_event(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        assert!(!app.palette.is_open(), "Esc 必须关闭命令面板");
        let _ = std::fs::remove_file(&conf);
    }

    /// 命令面板执行：只有已实现命令真的执行；占位命令不执行、给出逐字提示。
    #[test]
    fn test_command_palette_execute_implemented_only() {
        use crate::palette::{CommandAction, NOT_IMPLEMENTED_NOTICE};

        let Some((mut app, _ctx, _painter)) = open_sample() else {
            return;
        };
        let conf = test_conf_path("palette-exec");
        reset_ui(&mut app, &conf);

        // file.export.pdf → ExportPdf 动作计数 +1。
        app.open_command_palette();
        app.palette.set_query("导出");
        app.palette.set_selected(0);
        let action = app.execute_palette_selected();
        assert_eq!(
            action,
            Some(CommandAction::ExportPdf),
            "高亮 file.export.pdf 必须解析成 ExportPdf"
        );
        assert_eq!(
            app.dispatch.export, 1,
            "file.export.pdf 的导出动作计数必须 +1"
        );
        assert!(!app.palette.is_open(), "执行后面板必须关闭");

        // file.open → OpenDocument 动作计数 +1。
        app.open_command_palette();
        app.palette.set_query("file.open");
        let open_cmd = app
            .palette
            .selected_command(app.lang, &[])
            .expect("file.open 必须在候选里");
        assert_eq!(open_cmd.id(), "file.open");
        assert_eq!(
            app.execute_palette_selected(),
            Some(CommandAction::OpenDocument)
        );
        assert_eq!(app.dispatch.open, 1, "file.open 的打开动作计数必须 +1");

        // 占位命令（file.cmd00）→ 不执行任何已实现动作，提示逐字相等。
        app.open_command_palette();
        app.palette.set_query("file.cmd00");
        let placeholder = app
            .palette
            .selected_command(app.lang, &[])
            .expect("file.cmd00 必须在候选里");
        assert_eq!(placeholder.id(), "file.cmd00");
        let action = app.execute_palette_selected();
        assert_eq!(
            action,
            Some(CommandAction::NotImplemented),
            "占位命令必须解析成 NotImplemented"
        );
        assert_eq!(app.dispatch.export, 1, "占位命令不得执行导出动作");
        assert_eq!(app.dispatch.open, 1, "占位命令不得执行打开动作");
        assert_eq!(
            app.note.as_deref(),
            Some(NOT_IMPLEMENTED_NOTICE),
            "占位命令的提示必须逐字等于常量"
        );
        assert_eq!(
            app.note.as_deref(),
            Some("未实现（占位命令）"),
            "占位命令的提示必须逐字等于\"未实现（占位命令）\""
        );
        assert!(
            !app.palette.is_open(),
            "占位命令也必须关闭面板（不静默失败）"
        );
        let _ = std::fs::remove_file(&conf);
    }

    /// **负控制**（spec §4）：亮/暗切换只改界面 chrome，**不重排、不重光栅化纸面**。
    ///
    /// 判据：引擎纹理键 `tex_key`、画布墨像素数、`LayoutResult`（逐字段 `PartialEq`）、
    /// 排版耗时四项在切换前后全部不变；同时断言 chrome 颜色**真的**换了
    /// （否则"不变"可能只是主题没生效）。
    #[test]
    fn test_theme_switch_does_not_rerasterize_paper() {
        let Some((mut app, ctx, mut painter)) = open_sample() else {
            return;
        };
        let conf = test_conf_path("theme-negative");
        reset_ui(&mut app, &conf);

        // 预热三帧：egui 的可调面板尺寸在首帧后才稳定（与拖选测试同口径），
        // 并且让亮色主题完成第一次 apply。
        for _ in 0..3 {
            run_frame(&ctx, &mut app, &mut painter, Vec::new());
        }
        assert!(app.last_ink() > 0, "预热帧画布必须落墨");
        assert_eq!(app.applied_theme, Some(applied_builtin(ThemeKind::Light)));
        let tex_key_before = app.tex_key;
        let ink_before = app.last_ink();
        let res_before = app.engine().res().clone();
        let setup_before = *app.engine().setup();
        let layout_ms_before = app.engine().layout_ms();

        // 同一条件下先量一帧"不换主题"的基线帧，再量切换后的首帧（公平对比）。
        let t_base = std::time::Instant::now();
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        let baseline_frame_ms = t_base.elapsed().as_secs_f64() * 1000.0;

        // 亮 → 暗：只换 token 表，不该碰引擎。
        let t_apply = std::time::Instant::now();
        app.dispatch_activity(ActivityButton::Theme);
        let apply_ms = t_apply.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(app.ui_config.theme, ThemeKind::Dark);
        let t0 = std::time::Instant::now();
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        let switch_frame_ms = t0.elapsed().as_secs_f64() * 1000.0;
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        eprintln!(
            "主题切换实测：dispatch/apply {apply_ms:.3} ms；切换后首帧 {switch_frame_ms:.1} ms vs 基线帧 {baseline_frame_ms:.1} ms（同为整帧 chrome 重绘；不重排/不重光栅化纸面）"
        );

        // 纸面：纹理键、墨像素数、LayoutResult、页面设置、排版耗时逐项不变。
        assert_eq!(
            app.tex_key, tex_key_before,
            "主题切换不得换纸纹理（tex_key 不变）"
        );
        assert_eq!(
            app.last_ink(),
            ink_before,
            "主题切换不得重光栅化纸面（墨像素数不变）"
        );
        assert_eq!(
            *app.engine().res(),
            res_before,
            "主题切换不得重排（LayoutResult 逐字段不变）"
        );
        assert_eq!(
            *app.engine().setup(),
            setup_before,
            "主题切换不得改页面设置"
        );
        assert_eq!(
            app.engine().layout_ms(),
            layout_ms_before,
            "主题切换不得触发排版（layout_ms 不变）"
        );
        // chrome：确实换成暗色（不是"主题没生效所以没变化"）。
        assert_eq!(app.applied_theme, Some(applied_builtin(ThemeKind::Dark)));
        assert_eq!(
            ctx.global_style().visuals.panel_fill,
            Theme::dark().tokens().bg_panel,
            "暗色主题必须真的落到 egui chrome（panel_fill = ui.bg.panel）"
        );
        assert_eq!(
            ctx.global_style().visuals.window_fill,
            Theme::dark().tokens().bg_window,
            "暗色主题必须真的落到 egui chrome（window_fill = ui.bg.window）"
        );

        // 暗 → 亮：再验一次（不是"第一次切换恰好没触发"）。
        app.dispatch_activity(ActivityButton::Theme);
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        assert_eq!(app.tex_key, tex_key_before, "切回亮色也不得换纸纹理");
        assert_eq!(app.last_ink(), ink_before, "切回亮色也不得重光栅化纸面");
        assert_eq!(
            *app.engine().res(),
            res_before,
            "切回亮色也不得重排（LayoutResult 逐字段不变）"
        );
        assert_eq!(app.applied_theme, Some(applied_builtin(ThemeKind::Light)));
        assert_eq!(
            ctx.global_style().visuals.panel_fill,
            Theme::light().tokens().bg_panel
        );
        let _ = std::fs::remove_file(&conf);
    }

    // ─────────────────────────────────────────────────────────────────────
    // 局部重绘（repaint_page）：引擎脏矩形 + 矩形光栅化 + 纹理局部上传
    // ─────────────────────────────────────────────────────────────────────

    use matia_core::layout::{Block, LayoutResult};

    /// 把整页灰度图的矩形子块拷出来（行主序；测试比对用）。
    fn sub_gray(img: &RasterImage, rect: RasterRect) -> Vec<u8> {
        let w = rect.width as usize;
        let mut out = Vec::with_capacity(w * rect.height as usize);
        for row in 0..rect.height as usize {
            let start = (rect.y as usize + row) * img.width as usize + rect.x as usize;
            out.extend_from_slice(&img.gray[start..start + w]);
        }
        out
    }

    /// 整页灰度图的矩形子块 → RGBA8（与 `RasterImage::to_rgba8` 同口径）。
    fn sub_rgba(img: &RasterImage, rect: RasterRect) -> Vec<[u8; 4]> {
        sub_gray(img, rect)
            .into_iter()
            .map(|a| {
                let ink = 255u8.saturating_sub(a);
                [ink, ink, ink, 255]
            })
            .collect()
    }

    /// 测试专用：行带 → 画布像素矩形（L1 baseline ± 2×(ascent+descent)，与引擎同口径）。
    fn line_band_rect(
        res: &LayoutResult,
        block: &Block,
        first: usize,
        last: usize,
        tw: u32,
        th: u32,
    ) -> RasterRect {
        let geom = CanvasGeometry::for_canvas(res, tw, th).expect("画布几何");
        let pad = 2.0 * (block.ascent.to_pt_f64() + block.descent.to_pt_f64());
        let margin = res.setup.margin.to_pt_f64();
        let y0 = geom
            .page_pt_to_px(0.0, margin + block.lines[first].baseline.to_pt_f64() - pad)
            .1;
        let y1 = geom
            .page_pt_to_px(0.0, margin + block.lines[last].baseline.to_pt_f64() + pad)
            .1;
        let y0 = y0.floor().clamp(0.0, f64::from(th)) as u32;
        let y1 = y1.ceil().clamp(0.0, f64::from(th)) as u32;
        RasterRect {
            x: 0,
            y: y0,
            width: tw,
            height: (y1.saturating_sub(y0)).max(1),
        }
    }

    /// 两帧灰度图**不同像素**的包围盒 `(x0, y0, x1, y1)`（半开区间）；完全相同返回 `None`。
    fn changed_bbox(old: &[u8], new: &[u8], width: u32) -> Option<(i64, i64, i64, i64)> {
        assert_eq!(old.len(), new.len(), "比较的两张图尺寸必须相同");
        let w = width as i64;
        let mut bbox: Option<(i64, i64, i64, i64)> = None;
        for (index, (a, b)) in old.iter().zip(new.iter()).enumerate() {
            if a == b {
                continue;
            }
            let x = index as i64 % w;
            let y = index as i64 / w;
            bbox = Some(match bbox {
                None => (x, y, x + 1, y + 1),
                Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)),
            });
        }
        bbox
    }

    /// 跑一帧但**不**交给 `FramePainter`：返回 `FullOutput`，测试检查本帧真正发给
    /// egui 的纹理增量（`textures_delta`）——这是"局部上传"最硬的证据。
    fn run_frame_output(
        ctx: &egui::Context,
        app: &mut MatiaApp,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            max_texture_side: Some(8192),
            ..Default::default()
        };
        input.modifiers = events
            .iter()
            .rev()
            .find_map(|event| match event {
                egui::Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        input.events = events;
        ctx.run_ui(input, |ui| app.draw(ui))
    }

    /// 让画布拿到键盘焦点（点击 = 请求焦点，焦点是编辑事件入口的开关）。
    fn focus_canvas(
        ctx: &egui::Context,
        app: &mut MatiaApp,
        painter: &mut crate::headless::FramePainter,
    ) {
        let pos = egui::pos2(500.0, 400.0);
        run_frame(
            ctx,
            app,
            painter,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        run_frame(
            ctx,
            app,
            painter,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }

    /// **不变量**：矩形光栅化 == 整页光栅化的同区域（逐字节），覆盖边界/跨行/多块三类矩形。
    ///
    /// 负控制价值：`rasterize_rect` 若在落点取整、行级粗筛或 `max` 合成上引入任何差异，
    /// 这里会逐字节红；"全白相等"的空对空由"至少一个矩形有墨"堵住。
    #[test]
    fn test_partial_repaint_equals_full_repaint() {
        let Some((app, _ctx, _painter)) = open_sample() else {
            return;
        };
        let (tw, th) = (1024u32, 1448u32);
        let res = app.engine().res();
        let full = app.engine().rasterize(0, tw, th).expect("整页光栅化");
        assert!(full.ink_pixels(16) > 0, "前提：第一页必须有墨");
        let page = &res.pages[0];
        assert!(!page.blocks.is_empty(), "前提：第一页必须有块");

        let mut rects: Vec<(String, RasterRect)> = Vec::new();
        // ① 画布边界：左上角起、覆盖首行行带（含纸外白边与"贴着画布顶"的字形裁剪）。
        let first_band = line_band_rect(res, &page.blocks[0], 0, 0, tw, th);
        rects.push((
            "左上边界".to_string(),
            RasterRect {
                x: 0,
                y: 0,
                width: tw,
                height: first_band.y + first_band.height,
            },
        ));
        // ② 画布右下边界（贴边，纸外区域纯白也要逐字节相等）。
        rects.push((
            "右下边界".to_string(),
            RasterRect {
                x: tw - 101,
                y: th - 77,
                width: 101,
                height: 77,
            },
        ));
        // ③ 跨行：找同一块里至少 3 行的段落，取第 2~3 行的行带。
        let multi_line = page
            .blocks
            .iter()
            .find(|block| block.lines.len() >= 3)
            .expect("A-10 样张应有 ≥3 行的段落");
        rects.push((
            "跨行".to_string(),
            line_band_rect(res, multi_line, 1, 2, tw, th),
        ));
        // ④ 多块：从第 1 块首行到第 3 块末行的整段（跨块边界）。
        if page.blocks.len() >= 3 {
            let top = line_band_rect(res, &page.blocks[0], 0, 0, tw, th);
            let last_block = &page.blocks[2];
            let bottom = line_band_rect(
                res,
                last_block,
                last_block.lines.len() - 1,
                last_block.lines.len() - 1,
                tw,
                th,
            );
            rects.push((
                "多块".to_string(),
                RasterRect {
                    x: 0,
                    y: top.y,
                    width: tw,
                    height: bottom.y + bottom.height - top.y,
                },
            ));
        }
        assert!(rects.len() >= 4, "至少 4 种脏矩形（边界×2/跨行/多块）");

        let mut inked = 0usize;
        for (name, rect) in &rects {
            let partial = app
                .engine()
                .rasterize_rect(0, tw, th, *rect)
                .unwrap_or_else(|e| panic!("矩形光栅化失败（{name}）：{e}"));
            assert_eq!(
                (partial.width, partial.height),
                (rect.width, rect.height),
                "{name}：局部图尺寸必须等于矩形"
            );
            if partial.ink_pixels(16) > 0 {
                inked += 1;
            }
            assert_eq!(
                partial.gray,
                sub_gray(&full, *rect),
                "{name}：局部光栅化必须与整页光栅化的同区域逐字节相同"
            );
        }
        assert!(inked > 0, "至少一个脏矩形必须真的含墨（否则相等是空对空）");
    }

    /// **判据**：改 1 字后走局部贴图更新——上传面积 < 整页 35%、`tex_key`（页/尺寸）不变、
    /// 上传像素 == 整页重光栅化的同区域，且 CPU 镜像 == 整页重光栅化（纹理其余区域没坏）。
    #[test]
    fn test_edit_frame_uses_partial_texture_update() {
        let Some((mut app, ctx, mut painter)) = open_sample() else {
            return;
        };
        // 预热两帧：面板尺寸在首帧后才稳定（同 `test_drag_select_does_not_rerasterize`）。
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        assert_eq!(app.page, 0, "夹具前提：打开文档停在第 1 页");
        focus_canvas(&ctx, &mut app, &mut painter);
        // Ctrl/Cmd+End → 末页（换页本身必须整页重绘；这里也顺带预热末页纹理）。
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![key_event(egui::Key::End, egui::Modifiers::COMMAND)],
        );
        let (page, tw, th) = app.tex_key;
        assert_eq!(page, app.page, "Ctrl/Cmd+End 后纹理页必须跟到插入点所在页");
        let old_full = app.engine().rasterize(page, tw, th).expect("编辑前整页");

        // 改 1 字（删掉文档末尾一个字；只影响末行，页数/页布局不变）。
        let out = run_frame_output(
            &ctx,
            &mut app,
            vec![key_event(egui::Key::Backspace, egui::Modifiers::NONE)],
        );
        let stats = *app
            .last_repaint()
            .expect("编辑帧必须记录重绘统计（RepaintStats）");
        assert_eq!(
            stats.plan,
            RepaintPlanKind::Partial,
            "改 1 字应走局部重绘；实际 {:?}（relayout={} ms）",
            stats.plan,
            stats.relayout_ms
        );
        let rect = stats.rect.expect("局部重绘必须带上传矩形");
        assert_eq!(
            app.tex_key,
            (page, tw, th),
            "局部重绘不得换纹理：页/尺寸必须不变"
        );
        // 上传面积上限：画布像素数的 35%（用显式 limit 变量比较，面积上限是
        // 由策略常量算出来的值，不在断言里重复魔法数）。
        let upload_limit = stats.canvas_pixels * PARTIAL_REPAINT_MAX_AREA_PERMILLE as usize / 1000;
        assert!(
            stats.upload_pixels <= upload_limit,
            "上传面积必须 ≤ 画布 35%：{} 像素 > 上限 {} 像素",
            stats.upload_pixels,
            upload_limit
        );

        // egui 这一帧真的收到"局部"纹理增量：pos = 脏矩形左上，图尺寸 = 矩形尺寸。
        let page_tex = app.tex.as_ref().expect("画布纹理必须存在").id();
        let delta = out
            .textures_delta
            .set
            .iter()
            .find(|(id, _)| *id == page_tex)
            .map(|(_, delta)| delta)
            .expect("编辑帧必须向画布纹理上传像素（否则屏幕不会更新）");
        assert_eq!(
            delta.pos,
            Some([rect.x as usize, rect.y as usize]),
            "必须是局部上传（pos=脏矩形左上角），不是整页 set"
        );
        // egui 0.34.3 的 `ImageData` 只有 Color 一个变体（epaint-0.34.3/src/image.rs）。
        let egui::ImageData::Color(image) = &delta.image;
        assert_eq!(
            image.size,
            [rect.width as usize, rect.height as usize],
            "上传子图尺寸必须等于脏矩形尺寸"
        );

        // 上传内容 == 整页重光栅化的同区域；CPU 镜像 == 整页重光栅化（逐字节）。
        let new_full = app.engine().rasterize(page, tw, th).expect("编辑后整页");
        let expected = sub_rgba(&new_full, rect);
        for (index, pixel) in image.pixels.iter().enumerate() {
            assert_eq!(
                pixel.to_array(),
                expected[index],
                "上传的第 {index} 个像素与整页光栅化不一致"
            );
        }
        assert_eq!(
            app.page_image().expect("整页 CPU 镜像").gray,
            new_full.gray,
            "局部重绘后的纹理内容必须与整页重光栅化逐字节相同"
        );

        // 完整性：真正的像素变化必须全部落在脏矩形内（否则纹理某处是旧像素）。
        let (x0, y0, x1, y1) = changed_bbox(&old_full.gray, &new_full.gray, old_full.width)
            .expect("删 1 字必须改变像素");
        let (rx0, ry0) = (i64::from(rect.x), i64::from(rect.y));
        let (rx1, ry1) = (rx0 + i64::from(rect.width), ry0 + i64::from(rect.height));
        assert!(
            x0 >= rx0 && y0 >= ry0 && x1 <= rx1 && y1 <= ry1,
            "像素变化范围 [{x0},{y0}..{x1},{y1}] 越出脏矩形 [{rx0},{ry0}..{rx1},{ry1}]"
        );
    }

    /// **判据**：编辑导致页数变化 → 必须整页重光栅化（不吃局部路径），且结果正确（不丢内容）。
    #[test]
    fn test_edit_frame_falls_back_on_page_change() {
        let Some((mut app, ctx, mut painter)) = open_sample() else {
            return;
        };
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        focus_canvas(&ctx, &mut app, &mut painter);
        let pages_before = app.engine().res().pages.len();
        assert!(
            pages_before >= 2,
            "前提：A-10 样张 ≥2 页（否则页数变化测不出来）"
        );
        let tex_key_before = app.tex_key;

        // Ctrl/Cmd+A → Backspace：清空全文（块集合消失 → 增量升级 → 页数必变）。
        let out = run_frame_output(
            &ctx,
            &mut app,
            vec![
                key_event(egui::Key::A, egui::Modifiers::COMMAND),
                key_event(egui::Key::Backspace, egui::Modifiers::NONE),
            ],
        );
        let pages_after = app.engine().res().pages.len();
        assert_ne!(
            pages_before, pages_after,
            "负控制前提：清空全文必须让页数变化（{pages_before} → {pages_after}）"
        );
        let stats = *app.last_repaint().expect("编辑帧必须记录重绘统计");
        assert_eq!(
            stats.plan,
            RepaintPlanKind::Full,
            "页数变化必须退回整页重光栅化；实际 {:?}",
            stats.plan
        );
        // 页数变了 → 当前页/尺寸可能变（这里是页数变少，纹理尺寸不变）：
        // 无论纹理键是否变化，内容必须等于新版面的整页光栅化（不丢内容）。
        let (page, tw, th) = app.tex_key;
        let expected = app.engine().rasterize(page, tw, th).expect("整页重光栅化");
        assert_eq!(
            app.page_image().expect("整页 CPU 镜像").gray,
            expected.gray,
            "回退整页后纹理内容必须等于新版面"
        );
        // 这一帧必须真的整页上传过（不是什么都没贴）。
        let whole_page_delta = out.textures_delta.set.iter().any(|(_, delta)| {
            delta.pos.is_none() && delta.image.size() == [tw as usize, th as usize]
        });
        assert!(whole_page_delta, "页数变化的帧必须整页上传画布纹理");
        let _ = tex_key_before;
    }

    /// **判据**：b1 样张改 1 字的局部重绘性能——打印重排/光栅化/上传各阶段实测；
    /// 断言局部光栅化显著快于整页、上传面积 < 35%；release 构建另断言总耗时 ≤ 16 ms
    /// （`budget::INCREMENTAL_RELAYOUT`，不为达标放宽任何既有阈值）。
    #[test]
    fn test_partial_repaint_perf_budget() {
        let doc = repo_path("bench/b1-stress-book/book.mta");
        let font = repo_path("assets/fonts/SourceHanSerifSC-Regular.otf");
        if !doc.exists() || !font.exists() {
            eprintln!("跳过：bench/b1-stress-book 或字体缺失（scripts/bootstrap.sh 未拉）");
            return;
        }
        // b1 是 v3 压力书，manifest 声明了 `crossref` 特性：桌面壳的**特性门**会按规范
        // 拒绝打开（MT-1005）。性能测试要的是它的**真实语料与分页规模**，所以这里走
        // core 的迁移入口（v3 → v4 Tree），绕开"本版本不支持 crossref"的门——排版/光栅化
        // 路径与打开真实文档完全相同（`ShellEngine::new`），只是不进容器解码。
        let bytes = std::fs::read(&doc).expect("读 b1 容器");
        let tree = matia_core::migrate::v3_to_v4(&bytes).expect("b1 v3 → v4 迁移");
        let font_bytes = std::fs::read(&font).expect("读字体");
        let engine = ShellEngine::new(
            crate::mtafile::MtaDoc {
                path: doc.to_string_lossy().to_string(),
                title: "B1 压力书".to_string(),
                tree,
                manifest: Vec::new(),
                passthrough: Vec::new(),
            },
            font_bytes,
            font.to_string_lossy().to_string(),
        )
        .expect("b1 样张必须能排版");
        let mut app = MatiaApp::new(engine, font.to_string_lossy().to_string());
        // R-50②：b1 的 path 指向仓库样张（manifest 为空，journal 写不出去但会白试）；
        // 性能用例不测 journal，显式关闭避免无关 IO/状态栏噪声。
        app.journal_enabled = false;
        let ctx = egui::Context::default();
        MatiaApp::install_context(&ctx, app.engine().font_bytes());
        let mut painter = crate::headless::FramePainter::new();
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        focus_canvas(&ctx, &mut app, &mut painter);
        // 到文档尾（换页 → 整页重绘末页，作为"改前"的基线页）。
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![key_event(egui::Key::End, egui::Modifiers::COMMAND)],
        );
        let (page, tw, th) = app.tex_key;
        // 改前基线：**冷启动**整页光栅化（新 Renderer、无会话字形缓存）——
        // 这正是"改前每次编辑都会付的 ~90ms 整页代价"。
        let cold_renderer =
            matia_core::raster::Renderer::new(app.engine().font_bytes()).expect("字体可解析");
        let t_cold = std::time::Instant::now();
        let cold_full = cold_renderer
            .rasterize(app.engine().res(), page, tw, th)
            .expect("冷启动整页光栅化");
        let full_raster_us = t_cold.elapsed().as_micros();
        // 会话缓存预热后的整页（说明缓存也顺带让"回退整页"变快，但不是本任务的判据）。
        let t_warm = std::time::Instant::now();
        let _warm_full = app
            .engine()
            .rasterize(page, tw, th)
            .expect("整页（缓存热）");
        let warm_raster_us = t_warm.elapsed().as_micros();

        // 改 1 字：删掉文档末尾一个字（末行局部变化，页数不变）。
        let out = run_frame_output(
            &ctx,
            &mut app,
            vec![key_event(egui::Key::Backspace, egui::Modifiers::NONE)],
        );
        let stats = *app.last_repaint().expect("编辑帧必须记录重绘统计");
        assert_eq!(
            stats.plan,
            RepaintPlanKind::Partial,
            "b1 末页改 1 字应走局部重绘；实际 {:?}",
            stats.plan
        );
        let _rect = stats.rect.expect("局部重绘必须带上传矩形");
        let share = stats.upload_pixels as f64 / stats.canvas_pixels as f64;
        let upload_limit = stats.canvas_pixels * PARTIAL_REPAINT_MAX_AREA_PERMILLE as usize / 1000;
        assert!(
            stats.upload_pixels <= upload_limit,
            "上传面积必须 ≤ 画布 35%：{} 像素 > 上限 {} 像素",
            stats.upload_pixels,
            upload_limit
        );
        assert!(
            stats.rasterize_us * 4 < full_raster_us,
            "局部光栅化必须显著快于整页：局部 {}µs vs 整页（冷）{full_raster_us}µs",
            stats.rasterize_us
        );
        // 编辑帧里真的有局部上传（不是"算完没用"）。
        let page_tex = app.tex.as_ref().expect("画布纹理").id();
        assert!(
            out.textures_delta
                .set
                .iter()
                .any(|(id, delta)| *id == page_tex && delta.pos.is_some()),
            "性能路径必须真的走局部纹理上传"
        );
        // 结果正确（局部贴图后的纹理 == 整页重光栅化）。
        let new_full = app.engine().rasterize(page, tw, th).expect("编辑后整页");
        assert_eq!(
            app.page_image().expect("整页 CPU 镜像").gray,
            new_full.gray,
            "局部重绘后的纹理内容必须与整页重光栅化逐字节相同"
        );

        let total_us = stats.rasterize_us
            + stats.upload_us
            + stats.mirror_us
            + u128::from(stats.relayout_ms) * 1000;
        println!(
            "partial-repaint perf（b1，1 字编辑）：重排 {} ms · 光栅化 {} µs · 上传 {} µs · 镜像 {} µs · 合计 {} µs · 上传面积 {:.1}%\n  整页光栅化（冷）{} µs /（缓存热）{} µs · debug={}",
            stats.relayout_ms,
            stats.rasterize_us,
            stats.upload_us,
            stats.mirror_us,
            total_us,
            share * 100.0,
            full_raster_us,
            warm_raster_us,
            cfg!(debug_assertions),
        );
        // debug 构建下绝对毫秒数受未优化影响，只做"显著优于整页"的断言；
        // release 构建断言任务目标：改 1 字总耗时 ≤ 16 ms（一帧预算）。
        if cfg!(debug_assertions) {
            // debug 无优化：给 2× 预算的余量（量级判据），实测约 4 ms（见报告）。
            assert!(
                total_us <= 32_000,
                "debug 下改 1 字总耗时 {total_us} µs 必须 ≤ 32 ms（2× 预算，量级判据）"
            );
        } else {
            assert!(
                total_us <= 16_000,
                "release 下改 1 字总耗时 {total_us} µs 必须 ≤ 16 ms（INCREMENTAL_RELAYOUT）"
            );
        }
        // 负控制：整页基线确实远大于局部（避免"样张本来就是空页"导致假绿）。
        assert!(cold_full.ink_pixels(16) > 0, "前提：基线页必须有墨");
    }

    // ─────────────────────────────────────────────────────────────────────
    // 插件 UI 贡献（T-V2 第一阶段）：主题 / 持久化 / 命令面板 / 坏插件
    // ─────────────────────────────────────────────────────────────────────

    /// 插件主题 = 内置 base + 插件 tokens 覆盖（§4.4）：逐 token 内容等式——
    /// 覆盖值 **==** 插件 JSON 字面值；未覆盖 token **==** 内置 base（只覆盖不删除）。
    #[test]
    fn test_plugin_theme_applied() {
        use crate::plugins::test_fixtures::PluginFixture;

        let fixture = PluginFixture::new("theme-applied");
        let theme_id = fixture.add_theme_plugin(
            "jiaofu",
            "com.example.jiaofu",
            "教辅排版助手",
            "light",
            r##"{ "ui.accent": "#0969DA", "ui.bg.panel": "#ECECE8" }"##,
        );
        let Some((mut app, ctx, mut painter)) = open_sample_at(Some(fixture.root())) else {
            return;
        };
        let conf = test_conf_path("plugin-theme-applied");
        reset_ui(&mut app, &conf);

        let reference = PluginThemeRef {
            plugin_id: "com.example.jiaofu".to_string(),
            theme_id,
        };
        app.select_plugin_theme(reference.clone());
        assert_eq!(
            app.ui_config.plugin_theme,
            Some(reference.clone()),
            "选中插件主题必须记进 UiConfig（它是写 ui.conf 的唯一真源）"
        );

        // 12 个 token 逐项内容等式：2 个覆盖值 == 插件 JSON；其余 10 个 == 内置 light 基线。
        let got = *app.theme.tokens();
        let base = *Theme::light().tokens();
        assert_eq!(
            got.accent,
            egui::Color32::from_rgb(0x09, 0x69, 0xDA),
            "ui.accent 必须等于插件覆盖值 #0969DA"
        );
        assert_eq!(
            got.bg_panel,
            egui::Color32::from_rgb(0xEC, 0xEC, 0xE8),
            "ui.bg.panel 必须等于插件覆盖值 #ECECE8"
        );
        for (name, got_token, base_token) in [
            ("ui.bg.window", got.bg_window, base.bg_window),
            ("ui.bg.canvas", got.bg_canvas, base.bg_canvas),
            ("ui.fg.primary", got.fg_primary, base.fg_primary),
            ("ui.fg.secondary", got.fg_secondary, base.fg_secondary),
            ("ui.fg.disabled", got.fg_disabled, base.fg_disabled),
            ("ui.selection", got.selection, base.selection),
            ("ui.border", got.border, base.border),
            ("ui.focus", got.focus, base.focus),
            ("ui.caret", got.caret, base.caret),
            ("ui.status", got.status, base.status),
        ] {
            assert_eq!(
                got_token, base_token,
                "未覆盖 token {name} 必须逐字节等于内置 light 基线（只覆盖不删除）"
            );
        }
        assert_eq!(
            app.ui_config.theme,
            ThemeKind::Light,
            "插件主题的 base=light 必须同步成生效基线"
        );

        // 应用链路：跑两帧后 applied 身份 = 基线 light + 插件引用，egui chrome 真的换了色。
        for _ in 0..2 {
            run_frame(&ctx, &mut app, &mut painter, Vec::new());
        }
        assert_eq!(
            app.applied_theme,
            Some(AppliedTheme {
                kind: ThemeKind::Light,
                plugin: Some(reference),
            }),
            "插件主题必须被 apply_theme 应用（身份 = 基线 + 插件引用）"
        );
        assert_eq!(
            ctx.global_style().visuals.panel_fill,
            got.bg_panel,
            "ui.bg.panel 必须落到 egui chrome（panel_fill）"
        );
        let _ = std::fs::remove_file(&conf);
    }

    /// 插件主题持久化：选中 → 写 `ui.conf`（`theme=plugin:<id>:<theme>`）→ 重新
    /// `UiConfig::load` → 重启恢复同一套 token（roundtrip）。
    #[test]
    fn test_plugin_theme_persist() {
        use crate::plugins::test_fixtures::PluginFixture;

        let doc = repo_path("bench/a10-minimal/book.mta");
        let font = repo_path("assets/fonts/SourceHanSerifSC-Regular.otf");
        if !doc.exists() || !font.exists() {
            eprintln!("跳过：样张/字体缺失（scripts/bootstrap.sh 未拉）");
            return;
        }
        let fixture = PluginFixture::new("theme-persist");
        let theme_id = fixture.add_theme_plugin(
            "jiaofu",
            "com.example.jiaofu",
            "教辅排版助手",
            "dark",
            r##"{ "ui.accent": "#0969DA" }"##,
        );
        let reference = PluginThemeRef {
            plugin_id: "com.example.jiaofu".to_string(),
            theme_id: theme_id.clone(),
        };
        let conf = test_conf_path("plugin-theme-persist");
        let font_text = font.to_string_lossy().to_string();

        // ① 第一次启动：选中插件主题 → 立即写盘。
        let mut app = MatiaApp::new_with_plugins(
            open_engine_at(&doc, &font),
            font_text.clone(),
            Some(fixture.root()),
            Some(conf.clone()),
        );
        app.select_plugin_theme(reference.clone());
        let saved_text = std::fs::read_to_string(&conf).expect("选中插件主题后必须立即写 ui.conf");
        assert!(
            saved_text.contains(&format!(
                "theme=plugin:{}:{}",
                reference.plugin_id, reference.theme_id
            )),
            "ui.conf 必须写成 theme=plugin:<plugin_id>:<theme_id>：{saved_text}"
        );

        // ② UiConfig::load roundtrip：插件主题引用逐字段相等。
        let loaded = UiConfig::load(&conf);
        assert_eq!(
            loaded.plugin_theme,
            Some(reference.clone()),
            "UiConfig 写→读必须恢复同一个插件主题引用"
        );

        // ③ 重启（同插件目录 + 同 ui.conf）：主题必须恢复成同一套 token，且不报错。
        let app2 = MatiaApp::new_with_plugins(
            open_engine_at(&doc, &font),
            font_text,
            Some(fixture.root()),
            Some(conf.clone()),
        );
        assert_eq!(
            app2.ui_config.plugin_theme,
            Some(reference),
            "启动必须按 ui.conf 恢复插件主题选择"
        );
        assert_eq!(
            app2.ui_config.theme,
            ThemeKind::Dark,
            "恢复后基线必须等于插件主题声明的 base=dark"
        );
        assert_eq!(
            app2.theme.tokens(),
            app.theme.tokens(),
            "重启后的 12 token 必须与保存时逐 token 相等"
        );
        assert_eq!(app2.note, None, "插件主题存在时启动不得报错");
        let _ = std::fs::remove_file(&conf);
    }

    /// 配置里的插件主题找不到（插件被删/禁用）：回退内亮色 + 状态栏 note，不 panic、不阻塞启动。
    #[test]
    fn test_plugin_theme_missing_falls_back_with_note() {
        let doc = repo_path("bench/a10-minimal/book.mta");
        let font = repo_path("assets/fonts/SourceHanSerifSC-Regular.otf");
        if !doc.exists() || !font.exists() {
            eprintln!("跳过：样张/字体缺失（scripts/bootstrap.sh 未拉）");
            return;
        }
        let conf = test_conf_path("plugin-theme-missing");
        std::fs::write(
            &conf,
            "theme=plugin:com.example.gone:plugin.com.example.gone.theme.slate\nsidebar=1\nbottom_panel=0\n",
        )
        .expect("写夹具 ui.conf");
        let empty = empty_plugin_dir();
        let app = MatiaApp::new_with_plugins(
            open_engine_at(&doc, &font),
            font.to_string_lossy().to_string(),
            Some(&empty),
            Some(conf.clone()),
        );
        assert_eq!(
            app.theme.tokens(),
            Theme::light().tokens(),
            "插件主题找不到必须回退内置亮色"
        );
        assert_eq!(
            app.ui_config.plugin_theme, None,
            "找不到的插件主题必须从配置清掉（否则每帧重试）"
        );
        let note = app.note.as_deref().expect("必须给出状态栏 note");
        assert!(
            note.contains("插件主题") && note.contains("回退"),
            "note 必须说明插件主题不可用并回退：{note}"
        );
        let _ = std::fs::remove_file(&conf);
    }

    /// 命令面板接入插件命令：能按 id / 中文标题搜到；执行时**不静默**——面板关闭 +
    /// note 逐字 `插件运行时未接入（S-20）`，且不执行任何已实现动作。
    #[test]
    fn test_plugin_commands_in_palette() {
        use crate::plugins::test_fixtures::PluginFixture;

        let fixture = PluginFixture::new("palette-commands");
        let command_id = fixture.add_command_plugin(
            "jiaofu",
            "com.example.jiaofu",
            "教辅排版助手",
            "renumber",
            r##"{ "zh-Hans" = "重编号题目", "en" = "Renumber exercises" }"##,
        );
        let Some((mut app, _ctx, _painter)) = open_sample_at(Some(fixture.root())) else {
            return;
        };
        let conf = test_conf_path("plugin-palette");
        reset_ui(&mut app, &conf);

        // ① 候选（与命令面板同一个过滤函数）：id 与本地化标题都能搜到，内容等式。
        let plugin_commands = app.palette_commands();
        let by_id = palette::filter_commands("renumber", app.lang, &plugin_commands);
        assert_eq!(
            by_id.iter().map(|c| c.id()).collect::<Vec<_>>(),
            vec![command_id.as_str()],
            "插件命令必须按 id 出现在命令面板候选里"
        );
        let by_title = palette::filter_commands("重编号", app.lang, &plugin_commands);
        assert_eq!(
            by_title.iter().map(|c| c.id()).collect::<Vec<_>>(),
            vec![command_id.as_str()],
            "插件命令必须按 zh-Hans 标题出现在命令面板候选里"
        );
        assert_eq!(
            by_id[0].title(app.lang),
            "重编号题目",
            "面板标题必须是插件命令的 zh-Hans 文案"
        );

        // ② 执行：不静默，note 逐字相等；不执行已实现动作。
        app.open_command_palette();
        app.palette.set_query(&command_id);
        app.palette.set_selected(0);
        let action = app.execute_palette_selected();
        assert_eq!(
            action,
            Some(CommandAction::PluginRuntimeUnavailable),
            "插件命令必须解析成 PluginRuntimeUnavailable（不假装执行成功）"
        );
        assert!(
            !app.palette.is_open(),
            "执行插件命令后面板必须关闭（不静默）"
        );
        assert_eq!(
            app.note.as_deref(),
            Some("插件运行时未接入（S-20）"),
            "插件命令的执行提示必须逐字等于任务书文案"
        );
        assert_eq!(
            app.dispatch,
            DispatchCounts {
                palette_open: 1,
                ..DispatchCounts::default()
            },
            "插件命令不得执行任何已实现的打开/导出动作（只有打开面板那一次计数）"
        );
        let _ = std::fs::remove_file(&conf);
    }

    /// 坏插件包（非法 UI JSON）：启动不崩、好插件仍加载、错误列表含插件目录名，
    /// 状态栏 note 逐字 `插件加载失败：<目录名>（<码>）`。
    #[test]
    fn test_invalid_plugin_bundle_does_not_crash() {
        use crate::plugins::test_fixtures::PluginFixture;

        let fixture = PluginFixture::new("invalid-bundle");
        let good_command = fixture.add_command_plugin(
            "good",
            "com.example.good",
            "好插件",
            "run",
            r##"{ "en" = "Run Good Plugin" }"##,
        );
        fixture.add_invalid_ui_plugin("bad", "com.example.bad", "坏插件");
        let Some((app, _ctx, _painter)) = open_sample_at(Some(fixture.root())) else {
            return;
        };

        // 启动没崩（能走到这里）+ 坏插件不影响好插件。
        assert_eq!(app.plugins.bundles().len(), 1, "坏插件不得影响合法插件加载");
        assert_eq!(
            app.plugins.bundles()[0].manifest.id.as_str(),
            "com.example.good",
            "合法插件必须是 com.example.good"
        );
        // 错误列表：非空且含插件目录名与错误码。
        let errors = app.plugins.errors();
        assert_eq!(errors.len(), 1, "非法 UI JSON 的插件必须进错误列表");
        assert_eq!(errors[0].dir_name, "bad", "错误必须含插件目录名");
        assert_eq!(errors[0].code, "MT-7001", "非法 UI 描述符必须报 MT-7001");
        // 状态栏 note：逐字等式；坏插件不阻塞启动（合法插件命令仍可搜到）。
        assert_eq!(
            app.note.as_deref(),
            Some("插件加载失败：bad（MT-7001）"),
            "启动状态栏必须点名坏插件目录与错误码"
        );
        let plugin_commands = app.palette_commands();
        assert!(
            plugin_commands.iter().any(|c| c.id == good_command),
            "好插件的命令必须仍能被命令面板搜到"
        );
    }

    // ───────────────────────── T-V2 第二阶段：插件菜单 + 启用/禁用热更新 ─────────────────────────

    /// 12 个 token 与内置 light 主题逐 token 相等（"回退 light"的内容等式，不是只比个数）。
    fn assert_tokens_are_builtin_light(token: &crate::ui_theme::ThemeTokens) {
        let light = Theme::light();
        let want = light.tokens();
        for (name, got, want) in [
            ("ui.bg.window", token.bg_window, want.bg_window),
            ("ui.bg.panel", token.bg_panel, want.bg_panel),
            ("ui.bg.canvas", token.bg_canvas, want.bg_canvas),
            ("ui.fg.primary", token.fg_primary, want.fg_primary),
            ("ui.fg.secondary", token.fg_secondary, want.fg_secondary),
            ("ui.fg.disabled", token.fg_disabled, want.fg_disabled),
            ("ui.accent", token.accent, want.accent),
            ("ui.selection", token.selection, want.selection),
            ("ui.border", token.border, want.border),
            ("ui.focus", token.focus, want.focus),
            ("ui.caret", token.caret, want.caret),
            ("ui.status", token.status, want.status),
        ] {
            assert_eq!(got, want, "回退后 token {name} 必须逐字节等于内置 light");
        }
    }

    /// 「插件」菜单渲染（任务书交付物 1）：夹具插件含 2 条菜单项 → 菜单条目内容等式
    /// （label 顺序 / 命令 id / i18n 回落）；点击第一条 → 既有执行入口给出逐字 S-20 提示。
    #[test]
    fn test_plugin_menus_rendered() {
        use crate::plugins::test_fixtures::PluginFixture;

        let fixture = PluginFixture::new("plugin-menus");
        let commands = fixture.add_menu_plugin(
            "jiaofu",
            "com.example.jiaofu",
            "教辅排版助手",
            &[
                (
                    "renumber",
                    "renumber",
                    &[("zh-Hans", "重编号题目"), ("en", "Renumber exercises")],
                ),
                (
                    "check",
                    "check",
                    &[("zh-Hans", "检查格式"), ("en", "Check format")],
                ),
            ],
        );
        let Some((mut app, _ctx, _painter)) = open_sample_at(Some(fixture.root())) else {
            return;
        };
        let conf = test_conf_path("plugin-menus-rendered");
        reset_ui(&mut app, &conf);

        // ① 内容等式：夹具故意给**降序** `order`（300 / 200）——第三阶段起同一锚点内按
        //    `order` 升序**稳定**排序（task-35），所以渲染顺序 = 200 那条在前、300 那条在后；
        //    label 按当前语言（zh-Hans）解析、command 逐条等于插件命令 id。
        let entries = app.plugin_menu_entries();
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>(),
            vec!["检查格式", "重编号题目"],
            "插件菜单 label 必须按 order 升序 + zh-Hans 文案"
        );
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.command.as_str())
                .collect::<Vec<_>>(),
            vec![commands[1].as_str(), commands[0].as_str()],
            "插件菜单命令 id 必须逐条等于夹具里的命令 id（order 升序）"
        );
        assert!(
            entries
                .iter()
                .all(|entry| entry.plugin_id == "com.example.jiaofu"
                    && entry.plugin_name == "教辅排版助手"),
            "每条菜单项必须带归属插件 id/名（悬停提示的数据来源）"
        );

        // ② i18n 回落：切到英文 → 取 `en` 文案；切回中文不影响后面断言。
        app.lang = Lang::En;
        assert_eq!(
            app.plugin_menu_entries()
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>(),
            vec!["Check format", "Renumber exercises"],
            "英文界面必须回落到菜单 title 的 en 文案"
        );
        app.lang = Lang::ZhHans;

        // ③ 点击第一条 = 调菜单的点击落点 → 插件命令走既有执行分类，提示逐字 S-20。
        let action = app.dispatch_plugin_menu_command(&commands[0]);
        assert_eq!(
            action,
            Some(CommandAction::PluginRuntimeUnavailable),
            "插件命令必须解析成 PluginRuntimeUnavailable（不假装执行成功）"
        );
        assert_eq!(
            app.note.as_deref(),
            Some("插件运行时未接入（S-20）"),
            "点击插件菜单项的提示必须逐字等于任务书文案"
        );
        assert_eq!(
            app.dispatch,
            DispatchCounts::default(),
            "插件菜单命令不得执行打开/导出等已实现动作"
        );

        // ④ 内置命令 id → 交给既有执行入口（不在插件菜单里重复实现动作）。
        assert_eq!(
            app.dispatch_plugin_menu_command("file.open"),
            Some(CommandAction::OpenDocument),
            "内置 file.open 必须解析成 OpenDocument"
        );
        assert_eq!(
            app.dispatch.open, 1,
            "内置 file.open 必须真的走 dispatch_open（既有命令执行入口）"
        );
        assert_eq!(
            app.dispatch_plugin_menu_command("file.cmd00"),
            Some(CommandAction::NotImplemented),
            "占位内置命令必须解析成 NotImplemented"
        );
        assert_eq!(
            app.note.as_deref(),
            Some(NOT_IMPLEMENTED_NOTICE),
            "占位内置命令必须给既有占位提示（不静默）"
        );
        let _ = std::fs::remove_file(&conf);
    }

    /// 启用/禁用热更新（任务书交付物 2）：先启用并选中该插件主题 → 禁用 → 菜单条目消失、
    /// 命令面板候选同步、theme token 逐项 == 内置 light、ui.conf 写 plugins_disabled 且
    /// theme 不再是插件主题；再启用 → 菜单/命令立即回来。
    #[test]
    fn test_plugin_disable_hides_menus_and_falls_back_theme() {
        use crate::plugins::test_fixtures::PluginFixture;

        let fixture = PluginFixture::new("plugin-disable");
        let (commands, theme_id) = fixture.add_menu_and_theme_plugin(
            "jiaofu",
            "com.example.jiaofu",
            "教辅排版助手",
            &[
                (
                    "renumber",
                    "renumber",
                    &[("zh-Hans", "重编号题目"), ("en", "Renumber exercises")],
                ),
                (
                    "check",
                    "check",
                    &[("zh-Hans", "检查格式"), ("en", "Check format")],
                ),
            ],
            "light",
            r##"{ "ui.accent": "#0969DA", "ui.bg.panel": "#ECECE8" }"##,
        );
        let Some((mut app, _ctx, _painter)) = open_sample_at(Some(fixture.root())) else {
            return;
        };
        let conf = test_conf_path("plugin-disable-hot");
        reset_ui(&mut app, &conf);

        // 前置：启用状态下菜单 2 条、命令面板有该插件的命令、插件主题已选中并生效。
        assert_eq!(
            app.plugin_menu_entries().len(),
            2,
            "启用插件的 2 条菜单必须出现在「插件」菜单里"
        );
        assert_eq!(
            app.palette_commands().len(),
            2,
            "启用插件的 2 条命令必须进命令面板候选"
        );
        let reference = PluginThemeRef {
            plugin_id: "com.example.jiaofu".to_string(),
            theme_id: theme_id.clone(),
        };
        app.select_plugin_theme(reference.clone());
        assert_eq!(
            app.theme.tokens().accent,
            egui::Color32::from_rgb(0x09, 0x69, 0xDA),
            "前置：插件主题的 ui.accent 必须已生效"
        );
        assert_eq!(app.ui_config.plugin_theme, Some(reference.clone()));

        // 禁用：立即生效（不重启、不等待下一帧）。
        app.set_plugin_enabled("com.example.jiaofu", false);

        // ① 菜单条目消失（内容等式：空清单）。
        assert!(
            app.plugin_menu_entries().is_empty(),
            "禁用后该插件的菜单条目必须立即消失，实得 {:?}",
            app.plugin_menu_entries()
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>()
        );
        // ② 命令面板候选同步：该插件命令一条不剩（过滤也搜不到）。
        assert!(
            app.palette_commands().is_empty(),
            "禁用后该插件的命令必须从命令面板候选里移除"
        );
        // ③ 主题逐 token 回退内置 light。
        assert_tokens_are_builtin_light(app.theme.tokens());
        assert_eq!(
            app.ui_config.plugin_theme, None,
            "禁用后必须清掉插件主题选择（否则每帧重试回退）"
        );
        assert_eq!(
            app.ui_config.theme,
            ThemeKind::Light,
            "回退后的生效基线必须是内置亮色"
        );
        // ④ ui.conf：禁用名单含该 id；theme 行不再是 plugin: 形式。
        let saved = std::fs::read_to_string(&conf).expect("禁用插件后必须立即写 ui.conf");
        assert!(
            saved
                .lines()
                .any(|line| line == "plugins_disabled=com.example.jiaofu"),
            "ui.conf 必须写 `plugins_disabled=com.example.jiaofu`：{saved}"
        );
        let theme_line = saved
            .lines()
            .find(|line| line.starts_with("theme="))
            .expect("ui.conf 必须有 theme 行");
        assert_eq!(
            theme_line, "theme=light",
            "回退亮色后 ui.conf 的 theme 必须是 light（不得残留 plugin: 引用）"
        );

        // ⑤ 重新启用 → 菜单/命令立即回来（热更新双向），ui.conf 不再写禁用名单。
        app.set_plugin_enabled("com.example.jiaofu", true);
        assert_eq!(
            app.plugin_menu_entries()
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>(),
            vec!["检查格式", "重编号题目"],
            "重新启用后菜单条目必须立即恢复（同顺序同文案：order 升序稳定）"
        );
        assert_eq!(
            app.palette_commands()
                .iter()
                .map(|command| command.id.as_str())
                .collect::<Vec<_>>(),
            vec![commands[0].as_str(), commands[1].as_str()],
            "重新启用后插件命令必须回到命令面板候选"
        );
        let saved = std::fs::read_to_string(&conf).expect("重新启用后必须立即写 ui.conf");
        assert!(
            !saved.contains("plugins_disabled="),
            "启用后禁用名单清空、ui.conf 不得再写 plugins_disabled 行：{saved}"
        );
        let _ = std::fs::remove_file(&conf);
    }

    /// 「重新加载插件」（任务书交付物 3）：启动时目录为空 → 写入新插件目录 → reload →
    /// 菜单/命令出现且内容等式（开发期免重启）。
    #[test]
    fn test_plugin_reload_discovers_new_plugin() {
        use crate::plugins::test_fixtures::PluginFixture;

        let fixture = PluginFixture::new("plugin-reload");
        let Some((mut app, _ctx, _painter)) = open_sample_at(Some(fixture.root())) else {
            return;
        };
        let conf = test_conf_path("plugin-reload");
        reset_ui(&mut app, &conf);

        // 启动时目录为空：没有菜单条目、没有已安装插件、命令面板里没有插件命令。
        assert!(
            app.plugin_menu_entries().is_empty(),
            "启动时插件目录为空必须没有插件菜单条目"
        );
        assert!(app.installed_plugin_entries().is_empty());
        assert!(app.palette_commands().is_empty());

        // 开发期把新插件放进目录（不重启应用），然后点「重新加载插件」。
        let commands = fixture.add_menu_plugin(
            "xin",
            "com.example.xin",
            "新插件",
            &[(
                "insert",
                "insert",
                &[("zh-Hans", "插入习题"), ("en", "Insert exercise")],
            )],
        );
        let started = std::time::Instant::now();
        app.reload_plugins();
        let elapsed = started.elapsed();

        // 内容等式：菜单条目 / 已安装插件清单 / 命令面板候选。
        let entries = app.plugin_menu_entries();
        assert_eq!(entries.len(), 1, "reload 后新插件的菜单条目必须出现");
        assert_eq!(
            entries[0].label, "插入习题",
            "菜单 label 必须按 zh-Hans 解析"
        );
        assert_eq!(
            entries[0].command, commands[0],
            "菜单命令 id 必须等于新插件声明的命令 id"
        );
        assert_eq!(entries[0].plugin_id, "com.example.xin");
        assert_eq!(entries[0].plugin_name, "新插件");
        let installed = app.installed_plugin_entries();
        assert_eq!(installed.len(), 1, "reload 后必须发现 1 个插件");
        assert_eq!(installed[0].plugin_id, "com.example.xin");
        assert!(installed[0].enabled, "新发现的插件默认启用");
        assert_eq!(
            app.palette_commands()
                .iter()
                .map(|command| command.id.as_str())
                .collect::<Vec<_>>(),
            vec![commands[0].as_str()],
            "reload 后新插件的命令必须进命令面板候选"
        );
        assert_eq!(
            app.note.as_deref(),
            Some("插件已重新加载（1 个插件）"),
            "reload 成功后状态栏必须给出重新加载提示"
        );
        // 性能：耗时只打印（不设阈值断言，避免机器噪声假红；交付报告引用实测值）。
        println!("插件重新加载耗时：{elapsed:?}（1 个插件包，含 manifest + menus JSON 全量校验）");
        let _ = std::fs::remove_file(&conf);
    }

    // ───────────────────────── T-V2 第三阶段：工具栏 + 菜单 slot/order ─────────────────────────

    /// 工具栏按钮渲染（任务书交付物 1）：夹具插件含 2 个 `toolbar[]` 按钮 → 按钮数据
    /// 内容等式（label 顺序 + 命令 id + 归属插件）；点击 → 与插件菜单**同一个**执行入口
    /// （插件命令逐字 S-20、不执行打开/导出；内置命令走既有执行入口）；无插件时没有
    /// 工具栏按钮（整行不画 = 零高度，region 契约不变）。
    #[test]
    fn test_plugin_toolbar_buttons_rendered() {
        use crate::plugins::test_fixtures::PluginFixture;

        let fixture = PluginFixture::new("plugin-toolbar");
        // `order` 故意降序（40 → 20）：工具栏顺序 = 描述符顺序（任务书口径），不按 order 排。
        let commands = fixture.add_toolbar_plugin(
            "jiaofu",
            "com.example.jiaofu",
            "教辅排版助手",
            &[
                (
                    "renumber",
                    &[("zh-Hans", "重编号"), ("en", "Renumber")],
                    "numbering",
                    40,
                ),
                (
                    "check",
                    &[("zh-Hans", "检查格式"), ("en", "Check format")],
                    "check",
                    20,
                ),
            ],
        );
        let Some((mut app, _ctx, _painter)) = open_sample_at(Some(fixture.root())) else {
            return;
        };
        let conf = test_conf_path("plugin-toolbar-rendered");
        reset_ui(&mut app, &conf);

        // ① 内容等式：label 顺序 + 命令 id + 归属插件（悬停提示的数据来源）。
        let buttons = app.plugin_toolbar_entries();
        assert_eq!(
            buttons
                .iter()
                .map(|button| button.label.as_str())
                .collect::<Vec<_>>(),
            vec!["重编号", "检查格式"],
            "工具栏按钮 label 必须是描述符顺序 + zh-Hans 文案"
        );
        assert_eq!(
            buttons
                .iter()
                .map(|button| button.command.as_str())
                .collect::<Vec<_>>(),
            vec![commands[0].as_str(), commands[1].as_str()],
            "工具栏按钮命令 id 必须逐条等于夹具里的命令 id（描述符顺序）"
        );
        assert!(
            buttons
                .iter()
                .all(|button| button.plugin_id == "com.example.jiaofu"
                    && button.plugin_name == "教辅排版助手"),
            "每个工具栏按钮必须带归属插件 id/名（悬停提示的数据来源）"
        );

        // ② i18n 回落与菜单同一实现：切英文 → 取 `en` 文案。
        app.lang = Lang::En;
        assert_eq!(
            app.plugin_toolbar_entries()
                .iter()
                .map(|button| button.label.as_str())
                .collect::<Vec<_>>(),
            vec!["Renumber", "Check format"],
            "英文界面必须回落到工具栏 title 的 en 文案"
        );
        app.lang = Lang::ZhHans;

        // ③ 点击按钮 = 调工具栏按钮的点击落点 → **与插件菜单完全一致**的执行入口：
        //    插件命令给逐字 S-20，不执行打开/导出动作。
        let action = app.dispatch_plugin_menu_command(&commands[0]);
        assert_eq!(
            action,
            Some(CommandAction::PluginRuntimeUnavailable),
            "工具栏上的插件命令必须解析成 PluginRuntimeUnavailable（不假装执行成功）"
        );
        assert_eq!(
            app.note.as_deref(),
            Some("插件运行时未接入（S-20）"),
            "点击工具栏按钮的提示必须逐字等于任务书文案"
        );
        assert_eq!(
            app.dispatch,
            DispatchCounts::default(),
            "点击工具栏按钮不得执行打开/导出等已实现动作"
        );

        // ④ 内置命令 id → 交给既有执行入口（与插件菜单同一个落点，不重复实现动作）。
        assert_eq!(
            app.dispatch_plugin_menu_command("file.open"),
            Some(CommandAction::OpenDocument),
            "工具栏上的内置 file.open 必须解析成 OpenDocument"
        );
        assert_eq!(
            app.dispatch.open, 1,
            "工具栏上的内置 file.open 必须真的走 dispatch_open（既有命令执行入口）"
        );

        // ⑤ 无插件时不得有工具栏按钮：整行不画（零高度）→ 6 区可见性/处理契约不变。
        let empty_dir = empty_plugin_dir();
        let Some((empty_app, _ctx2, _painter2)) = open_sample_at(Some(&empty_dir)) else {
            return;
        };
        assert!(
            empty_app.plugin_toolbar_entries().is_empty(),
            "无插件时不得有工具栏按钮（该行不画 = 零高度）"
        );
        assert_eq!(
            empty_app.regions_visible(),
            [true, true, true, true, false, true],
            "工具栏零高度时 6 区可见性必须逐项等于既有布局契约"
        );
        let _ = std::fs::remove_file(&conf);
    }

    /// 菜单 slot 锚点 + order 排序（任务书交付物 2）：两个插件、多个 slot/order（含同
    /// order）→ 每个宿主菜单/兜底菜单的条目顺序内容等式（order 升序、**稳定**：同 order
    /// 保持插件发现序→描述符序）；宿主没有对应菜单的 slot 与未知 slot → 兜底「插件」菜单。
    #[test]
    fn test_plugin_menu_slot_mapping_and_order() {
        use crate::plugins::test_fixtures::PluginFixture;

        // ① 锚点表本身：本壳 4 个既有内容菜单都能被 slot 名命中；没有对应宿主菜单的
        //    slot（presenter 今天的 tools/help）与未知 slot → 兜底「插件」菜单。
        assert_eq!(host_menu_for_slot("file"), HostMenu::File);
        assert_eq!(host_menu_for_slot("edit"), HostMenu::Edit);
        assert_eq!(host_menu_for_slot("insert"), HostMenu::Insert);
        assert_eq!(host_menu_for_slot("view"), HostMenu::View);
        assert_eq!(host_menu_for_slot("tools"), HostMenu::Plugin);
        assert_eq!(host_menu_for_slot("help"), HostMenu::Plugin);
        assert_eq!(
            host_menu_for_slot("no-such-slot"),
            HostMenu::Plugin,
            "未知 slot 必须收进兜底「插件」菜单"
        );

        // ② 两个插件：目录名字典序 a-first < b-second = 插件发现顺序；
        //    插件 id 故意反向（zeta > alpha）——用来证明同 order 的 tie-break 是
        //    **插件发现序→描述符序**，而不是 spec §4.2 旧口径的 plugin_id 字典序。
        let fixture = PluginFixture::new("slot-order");
        let first = fixture.add_slot_menu_plugin(
            "a-first",
            "com.example.zeta",
            "甲插件",
            &[
                (
                    "vlow",
                    "vlow",
                    &[("zh-Hans", "甲·视图低"), ("en", "A view low")],
                    "view",
                    10,
                ),
                (
                    "vhigh",
                    "vhigh",
                    &[("zh-Hans", "甲·视图高"), ("en", "A view high")],
                    "view",
                    20,
                ),
                (
                    "tools",
                    "tools",
                    &[("zh-Hans", "甲·工具"), ("en", "A tools")],
                    "tools",
                    5,
                ),
                (
                    "help",
                    "help",
                    &[("zh-Hans", "甲·帮助"), ("en", "A help")],
                    "help",
                    1,
                ),
            ],
        );
        let second = fixture.add_slot_menu_plugin(
            "b-second",
            "com.example.alpha",
            "乙插件",
            &[
                (
                    "vsame",
                    "vsame",
                    &[("zh-Hans", "乙·视图同序"), ("en", "B view same")],
                    "view",
                    10,
                ),
                (
                    "tools",
                    "tools",
                    &[("zh-Hans", "乙·工具"), ("en", "B tools")],
                    "tools",
                    5,
                ),
                (
                    "help",
                    "help",
                    &[("zh-Hans", "乙·帮助"), ("en", "B help")],
                    "help",
                    0,
                ),
            ],
        );
        let Some((mut app, _ctx, _painter)) = open_sample_at(Some(fixture.root())) else {
            return;
        };
        let conf = test_conf_path("plugin-slot-order");
        reset_ui(&mut app, &conf);

        // ③ 视图菜单：order 升序 10 / 10 / 20；同 order=10 按发现顺序 → 甲的 vlow 在乙的
        //    vsame 之前（若按 plugin_id 字典序 alpha < zeta 会反过来）。
        let view = app.plugin_menu_entries_for(HostMenu::View);
        assert_eq!(
            view.iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>(),
            vec!["甲·视图低", "乙·视图同序", "甲·视图高"],
            "视图菜单 label 顺序 = order 升序 + 同 order 稳定（发现序）"
        );
        assert_eq!(
            view.iter()
                .map(|entry| entry.command.as_str())
                .collect::<Vec<_>>(),
            vec![first[0].as_str(), second[0].as_str(), first[1].as_str()],
            "视图菜单命令 id 必须逐条等于夹具命令 id（order 升序 + 稳定 tie-break）"
        );

        // ④ 兜底「插件」菜单：tools/help 都收在这里；order 升序 0 / 1 / 5 / 5；
        //    同 order=5 按发现顺序 → 甲的工具在乙的工具之前。
        let fallback = app.plugin_menu_entries();
        assert_eq!(
            fallback
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>(),
            vec!["乙·帮助", "甲·帮助", "甲·工具", "乙·工具"],
            "兜底「插件」菜单 label 顺序 = order 升序 + 同 order 稳定（发现序）"
        );
        assert_eq!(
            fallback
                .iter()
                .map(|entry| entry.command.as_str())
                .collect::<Vec<_>>(),
            vec![
                second[2].as_str(),
                first[3].as_str(),
                first[2].as_str(),
                second[1].as_str()
            ],
            "兜底「插件」菜单命令 id 必须逐条等于夹具命令 id（tools/help 全在兜底）"
        );

        // ⑤ 宿主文件/编辑/插入菜单：presenter 今天没有能映射过去的 slot → 空清单
        //    （渲染时整段不画，不影响内置菜单）。
        for target in [HostMenu::File, HostMenu::Edit, HostMenu::Insert] {
            assert!(
                app.plugin_menu_entries_for(target).is_empty(),
                "{target:?} 菜单今天不得有插件条目（presenter 没有对应 slot）"
            );
        }

        // ⑥ 禁用甲插件 → 视图/兜底里的甲条目立即消失（slot 分派同样吃启用状态热更新）。
        app.set_plugin_enabled("com.example.zeta", false);
        assert_eq!(
            app.plugin_menu_entries_for(HostMenu::View)
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>(),
            vec!["乙·视图同序"],
            "禁用甲插件后视图菜单必须只剩乙的条目"
        );
        assert_eq!(
            app.plugin_menu_entries()
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>(),
            vec!["乙·帮助", "乙·工具"],
            "禁用甲插件后兜底菜单必须只剩乙的条目"
        );
        app.set_plugin_enabled("com.example.zeta", true);
        let _ = std::fs::remove_file(&conf);
    }

    // ───────────────────────── R-28③：插件 `when` 按上下文过滤（§2.2/§4.3） ─────────────────────────

    /// 菜单/工具栏按 `when` 求值过滤（R-28③）：同一份夹具在**两种上下文**下菜单条目
    /// 内容等式变化；工具栏 `when=false` 灰显（`when_satisfied=false`）而不消失。
    ///
    /// 上下文来源（真实 app 状态，不 mock）：
    /// - `selection.kind == "…"` ← 光标所在块的归属节点 kind（a10 样张首块 = `Heading`、
    ///   末块 = `Paragraph`）；这里注入点击 + Ctrl/Cmd+End，真的把插入点从首块移到末块；
    /// - `doc.has_kind("…")` ← 文档里存在的节点 kind 集（a10 有 `Heading`/`Paragraph`，
    ///   没有 `Table`）；
    /// - `export.format == "…"` ← 本壳唯一导出目标（PDF，见 `PLUGIN_WHEN_EXPORT_FORMAT`）。
    #[test]
    fn test_plugin_menu_when_filters_by_context() {
        use crate::plugins::test_fixtures::PluginFixture;

        let plugin_id = "com.example.whenctx";
        let fixture = PluginFixture::new("plugin-when-ctx");
        fixture.write(
            "whenctx/plugin.toml",
            r#"[plugin]
id = "com.example.whenctx"
name = "上下文插件"
version = "1.0.0"
plugin_spec_version = 1
api_version = "1.0"
runtime = "python"
entry = "main.py"
permissions = ["doc.read", "ui.menu"]

[[commands]]
name = "always"
title = { "zh-Hans" = "始终可见", "en" = "Always" }
group = "exercise"

[[commands]]
name = "heading_only"
title = { "zh-Hans" = "标题专用", "en" = "Heading only" }
group = "exercise"

[[commands]]
name = "paragraph_only"
title = { "zh-Hans" = "段落专用", "en" = "Paragraph only" }
group = "exercise"

[[commands]]
name = "table_only"
title = { "zh-Hans" = "表格专用", "en" = "Table only" }
group = "exercise"

[[commands]]
name = "pdf_only"
title = { "zh-Hans" = "导出 PDF", "en" = "Export PDF" }
group = "exercise"

[[commands]]
name = "html_only"
title = { "zh-Hans" = "导出 HTML", "en" = "Export HTML" }
group = "exercise"

[[commands]]
name = "pdf_button"
title = { "zh-Hans" = "导出PDF", "en" = "Export PDF" }
group = "exercise"

[[commands]]
name = "table_button"
title = { "zh-Hans" = "表格工具", "en" = "Table tools" }
group = "exercise"

[ui]
menus = "ui/menus.json"
toolbar = "ui/toolbar.json"
"#,
        );
        // 菜单：无 when（恒可见）+ 5 条单谓词（selection 正/反、doc.has_kind 假、
        // export.format 真/假）。order 升序 = 期望可见顺序的数据来源。
        fixture.write(
            "whenctx/ui/menus.json",
            r#"{ "schema": "matia.ui/1", "menus": [
  { "id": "plugin.com.example.whenctx.menu.always", "title": { "zh-Hans": "始终可见", "en": "Always" }, "command": "plugin.com.example.whenctx.always", "slot": "tools", "order": 0 },
  { "id": "plugin.com.example.whenctx.menu.heading", "title": { "zh-Hans": "标题专用", "en": "Heading only" }, "command": "plugin.com.example.whenctx.heading_only", "slot": "tools", "order": 10, "when": "selection.kind == \"Heading\"" },
  { "id": "plugin.com.example.whenctx.menu.paragraph", "title": { "zh-Hans": "段落专用", "en": "Paragraph only" }, "command": "plugin.com.example.whenctx.paragraph_only", "slot": "tools", "order": 20, "when": "selection.kind == \"Paragraph\"" },
  { "id": "plugin.com.example.whenctx.menu.table", "title": { "zh-Hans": "表格专用", "en": "Table only" }, "command": "plugin.com.example.whenctx.table_only", "slot": "tools", "order": 30, "when": "doc.has_kind(\"Table\")" },
  { "id": "plugin.com.example.whenctx.menu.pdf", "title": { "zh-Hans": "导出 PDF", "en": "Export PDF" }, "command": "plugin.com.example.whenctx.pdf_only", "slot": "tools", "order": 40, "when": "export.format == \"pdf\"" },
  { "id": "plugin.com.example.whenctx.menu.html", "title": { "zh-Hans": "导出 HTML", "en": "Export HTML" }, "command": "plugin.com.example.whenctx.html_only", "slot": "tools", "order": 50, "when": "export.format == \"html\"" }
] }"#,
        );
        // 工具栏：一条 when 恒真（可用）+ 一条 when 恒假（灰显占位，§4.3 不隐藏）。
        fixture.write(
            "whenctx/ui/toolbar.json",
            r#"{ "schema": "matia.ui/1", "toolbar": [
  { "id": "plugin.com.example.whenctx.toolbar.pdf", "title": { "zh-Hans": "导出PDF", "en": "Export PDF" }, "command": "plugin.com.example.whenctx.pdf_button", "icon": "export", "order": 0, "when": "export.format == \"pdf\"" },
  { "id": "plugin.com.example.whenctx.toolbar.table", "title": { "zh-Hans": "表格工具", "en": "Table tools" }, "command": "plugin.com.example.whenctx.table_button", "icon": "table", "order": 10, "when": "doc.has_kind(\"Table\")" }
] }"#,
        );
        let Some((mut app, ctx, mut painter)) = open_sample_at(Some(fixture.root())) else {
            return;
        };
        let conf = test_conf_path("plugin-when-ctx");
        reset_ui(&mut app, &conf);

        /// 当前可见菜单项的 (label, command) 序列（内容等式用）。
        fn visible_menu(app: &MatiaApp) -> Vec<(String, String)> {
            app.plugin_menu_entries()
                .iter()
                .map(|entry| (entry.label.clone(), entry.command.clone()))
                .collect()
        }
        let command = |name: &str| format!("plugin.{plugin_id}.{name}");

        // ① 初始上下文：插入点在首块（a10 首块 = `Heading`）→ selection 谓词放行"标题专用"；
        //    文档里没有 Table、导出目标 = pdf → 隐藏"表格专用"与"导出 HTML"。
        //    判据是**条目内容等式**（label + 命令 id 逐条相等），不是只数条数。
        assert_eq!(
            visible_menu(&app),
            vec![
                ("始终可见".to_string(), command("always")),
                ("标题专用".to_string(), command("heading_only")),
                ("导出 PDF".to_string(), command("pdf_only")),
            ],
            "初始上下文下可见菜单项 = 无 when 项 + selection=Heading + export=pdf（order 升序）"
        );

        // 工具栏口径（§4.3）：`when=false` **不消失**（占位），只把 `when_satisfied` 置 false
        // （渲染层据此 `add_enabled(false)` 灰显 + 禁用态 tooltip）。判据是内容等式。
        let toolbar = |app: &MatiaApp| -> Vec<(String, bool)> {
            app.plugin_toolbar_entries()
                .iter()
                .map(|entry| (entry.label.clone(), entry.when_satisfied))
                .collect()
        };
        assert_eq!(
            toolbar(&app),
            vec![
                ("导出PDF".to_string(), true),
                ("表格工具".to_string(), false),
            ],
            "工具栏 when 求值：export=pdf 可用、doc.has_kind(Table) 灰显（不隐藏，§4.3）"
        );

        // ② 切换上下文：走真实画布事件链——点画布拿键盘焦点，再 Ctrl/Cmd+End 把插入点移到
        //    文档末尾（末块 = `Paragraph`）。上下文不是测试直接塞的常量。
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        let pos = egui::pos2(640.0, 400.0);
        for pressed in [true, false] {
            run_frame(
                &ctx,
                &mut app,
                &mut painter,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![key_event(egui::Key::End, egui::Modifiers::COMMAND)],
        );

        // ③ 切换后：光标所在块变 `Paragraph` → "标题专用"消失、"段落专用"出现；其它上下文位
        //    （doc.has_kind / export.format）没变 → 那两条维持原结果。判据仍是内容等式。
        assert_eq!(
            visible_menu(&app),
            vec![
                ("始终可见".to_string(), command("always")),
                ("段落专用".to_string(), command("paragraph_only")),
                ("导出 PDF".to_string(), command("pdf_only")),
            ],
            "光标移到 Paragraph 后可见菜单项必须变化（同一份 when / 不同上下文）"
        );

        // ④ 工具栏在这两次上下文切换里不变（两个 when 的真值来源都没被这次切换改动）：
        //    内容相等证明工具栏求值不是被菜单路径顺带改写的。
        assert_eq!(
            toolbar(&app),
            vec![
                ("导出PDF".to_string(), true),
                ("表格工具".to_string(), false),
            ],
            "工具栏按钮的 when 结果不得随 selection 上下文变化（真值来源不同）"
        );

        // ⑤ 性能：菜单行数据每帧构造（菜单开着时），批量实测后打印（不设阈值断言，避免机器
        //    噪声假红；`when` 存在时每次调用只扫描一次文档树）。
        let rounds = 200u32;
        let started = std::time::Instant::now();
        for _ in 0..rounds {
            assert_eq!(
                app.plugin_menu_entries().len(),
                3,
                "批量求值期间可见菜单项数必须稳定为 3"
            );
        }
        println!(
            "插件菜单 when 过滤耗时：{:?}/次（a10 样张 {} 节点、3 条可见/6 条描述符）",
            started.elapsed() / rounds,
            app.engine().doc().tree.nodes.len()
        );
        // 上下文装配单独计时：它只在"启用插件里真出现 when"时才发生，复杂度 O(文档节点数)。
        let started = std::time::Instant::now();
        for _ in 0..rounds {
            let context = app.plugin_when_context();
            assert!(
                !context.doc_kinds.is_empty(),
                "a10 样张的上下文装配必须产出非空 kind 集"
            );
        }
        println!(
            "when 上下文装配耗时：{:?}/次（a10 样张 {} 节点）",
            started.elapsed() / rounds,
            app.engine().doc().tree.nodes.len()
        );
        let _ = std::fs::remove_file(&conf);
    }

    // ───────────────────── R-28 收口：命令面板按命令级 `when` 过滤（§4.3 括号语义） ─────────────────────

    /// 命令面板按**命令级** `when` 过滤（R-28 收口）：夹具插件 3 条命令——一条无 `when`
    /// （负控制：恒在）、两条互补单谓词（`selection.kind == Heading` / `Paragraph`）。
    ///
    /// 判据是**候选内容等式**（命令 id 逐条相等，不是只数条数）：
    /// - 初始上下文（a10 首块 = `Heading`）→ 面板只剩 `always` + `heading_only`；
    /// - 切上下文（真实事件链：点画布 + Ctrl/Cmd+End 把插入点移到末块 `Paragraph`）→
    ///   面板只剩 `always` + `paragraph_only`，同一份 `when` 的可见集整体翻面；
    /// - 隐藏项**不可达**：搜它的 id 没有任何候选，执行返回 `None`（不静默成功）；
    /// - 插件菜单与命令面板在两种上下文下都给出**同一组**可见命令 → 证明两份 UI 落点
    ///   用的是同一个 [`MatiaApp::plugin_when_context`] 装配（不是第二套真值来源）。
    #[test]
    fn test_palette_filters_plugin_commands_by_when() {
        use crate::plugins::test_fixtures::PluginFixture;

        let plugin_id = "com.example.palwhen";
        let fixture = PluginFixture::new("palette-when");
        fixture.write(
            "palwhen/plugin.toml",
            r#"[plugin]
id = "com.example.palwhen"
name = "面板上下文插件"
version = "1.0.0"
plugin_spec_version = 1
api_version = "1.0"
runtime = "python"
entry = "main.py"
permissions = ["doc.read", "ui.menu"]

[[commands]]
name = "always"
title = { "zh-Hans" = "始终可见", "en" = "Always" }
group = "exercise"

[[commands]]
name = "heading_only"
title = { "zh-Hans" = "标题专用", "en" = "Heading only" }
group = "exercise"
when = "selection.kind == \"Heading\""

[[commands]]
name = "paragraph_only"
title = { "zh-Hans" = "段落专用", "en" = "Paragraph only" }
group = "exercise"
when = "selection.kind == \"Paragraph\""

[ui]
menus = "ui/menus.json"
"#,
        );
        fixture.write(
            "palwhen/ui/menus.json",
            r#"{ "schema": "matia.ui/1", "menus": [
  { "id": "plugin.com.example.palwhen.menu.always", "title": { "zh-Hans": "始终可见", "en": "Always" }, "command": "plugin.com.example.palwhen.always", "slot": "tools", "order": 0 },
  { "id": "plugin.com.example.palwhen.menu.heading", "title": { "zh-Hans": "标题专用", "en": "Heading only" }, "command": "plugin.com.example.palwhen.heading_only", "slot": "tools", "order": 10, "when": "selection.kind == \"Heading\"" },
  { "id": "plugin.com.example.palwhen.menu.paragraph", "title": { "zh-Hans": "段落专用", "en": "Paragraph only" }, "command": "plugin.com.example.palwhen.paragraph_only", "slot": "tools", "order": 20, "when": "selection.kind == \"Paragraph\"" }
] }"#,
        );
        let Some((mut app, ctx, mut painter)) = open_sample_at(Some(fixture.root())) else {
            return;
        };
        let conf = test_conf_path("palette-when");
        reset_ui(&mut app, &conf);

        let command = |name: &str| format!("plugin.{plugin_id}.{name}");
        // 面板候选里的插件命令 id（内容等式用）：查询串命中本插件全部命令 id。
        let palette_ids = |app: &MatiaApp| -> Vec<String> {
            let plugin_commands = app.palette_commands();
            palette::filter_commands(&command(""), app.lang, &plugin_commands)
                .iter()
                .map(|candidate| candidate.id().to_string())
                .collect()
        };
        // 插件菜单的可见命令 id（同一上下文下应与面板候选逐条相等）。
        let menu_commands = |app: &MatiaApp| -> Vec<String> {
            app.plugin_menu_entries()
                .iter()
                .map(|entry| entry.command.clone())
                .collect()
        };

        // ① 初始上下文（插入点在 a10 首块 = Heading）：
        //    无 when 恒在（负控制）+ Heading 谓词真实 → 只剩这两条；Paragraph 谓词假 → 隐藏。
        assert_eq!(
            palette_ids(&app),
            vec![command("always"), command("heading_only")],
            "命令面板候选必须只含 when 求值为 true 的插件命令（§4.3 隐藏口径）"
        );
        assert_eq!(
            palette_ids(&app),
            menu_commands(&app),
            "插件菜单与命令面板必须使用同一份 when 上下文（两种上下文都不许漂移）"
        );

        // ② 切上下文：真实画布事件链（点画布拿焦点 + Ctrl/Cmd+End 到文档末尾 = Paragraph）。
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        let pos = egui::pos2(640.0, 400.0);
        for pressed in [true, false] {
            run_frame(
                &ctx,
                &mut app,
                &mut painter,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        run_frame(
            &ctx,
            &mut app,
            &mut painter,
            vec![key_event(egui::Key::End, egui::Modifiers::COMMAND)],
        );

        // ③ 同一份 when / 不同上下文 → 可见集整体翻面；无 when 的负控制仍在。
        assert_eq!(
            palette_ids(&app),
            vec![command("always"), command("paragraph_only")],
            "光标移到 Paragraph 后命令面板候选必须变化（heading 隐藏、paragraph 出现）"
        );
        assert_eq!(
            palette_ids(&app),
            menu_commands(&app),
            "上下文切换后插件菜单与命令面板仍必须逐条相等（同一装配）"
        );

        // ④ 隐藏项不可达：搜已隐藏命令的 id 没有任何候选，执行返回 None 且面板不关
        //    （面板列的候选 = 可执行集合，隐藏项不许"搜得到但点不了"）。
        app.open_command_palette();
        app.palette.set_query(&command("heading_only"));
        app.palette.set_selected(0);
        let hidden_query = command("heading_only");
        let plugin_commands = app.palette_commands();
        assert!(
            palette::filter_commands(&hidden_query, app.lang, &plugin_commands).is_empty(),
            "when=false 的插件命令不得出现在命令面板候选里（隐藏 = 不可达）"
        );
        assert_eq!(
            app.execute_palette_selected(),
            None,
            "没有候选时执行必须返回 None（不静默执行隐藏命令）"
        );
        assert!(
            app.palette.is_open(),
            "没有可执行候选时不得关面板假装成功（不静默）"
        );
        app.palette.close();

        // ⑤ 性能（打印、不设阈值断言避免机器噪声假红）：面板候选构造 = 启用插件命令表
        //    过滤 + 每帧一次上下文装配（只在存在 when 时发生）。批量实测后打印。
        let rounds = 200u32;
        let started = std::time::Instant::now();
        for _ in 0..rounds {
            assert_eq!(
                app.palette_commands().len(),
                2,
                "批量过滤期间候选数必须稳定"
            );
        }
        println!(
            "命令面板 when 过滤耗时：{:?}/次（a10 样张 {} 节点、2 条可见/3 条命令）",
            started.elapsed() / rounds,
            app.engine().doc().tree.nodes.len()
        );
        let _ = std::fs::remove_file(&conf);
    }

    /// 命令面板的**内置候选不受插件 when 过滤影响**（内容等式，R-28 收口回归锁）。
    ///
    /// 夹具插件的命令全部 `when=false`（a10 上下文里恒假：无 Table、导出目标是 pdf），
    /// 用来证明：① 插件命令被隐藏时**不会**连带裁掉内置候选；② 内置 230 条注册表 +
    /// 今天已实现的 4 条保持原样（空输入 = 已实现 4 条 + file 组前 8 条，与 `palette.rs`
    /// 钉死的序列逐条相等）；③ 隐藏的插件命令按 id / 标题都搜不到。
    #[test]
    fn test_palette_keeps_builtin_commands() {
        use crate::plugins::test_fixtures::PluginFixture;

        let fixture = PluginFixture::new("palette-builtin");
        fixture.write(
            "palhidden/plugin.toml",
            r#"[plugin]
id = "com.example.palhidden"
name = "隐藏命令插件"
version = "1.0.0"
plugin_spec_version = 1
api_version = "1.0"
runtime = "python"
entry = "main.py"
permissions = ["doc.read"]

[[commands]]
name = "table_only"
title = { "zh-Hans" = "隐藏插件命令", "en" = "Hidden plugin command" }
group = "exercise"
when = "doc.has_kind(\"Table\")"

[[commands]]
name = "html_only"
title = { "zh-Hans" = "隐藏导出命令", "en" = "Hidden export command" }
group = "exercise"
when = "export.format == \"html\""
"#,
        );
        let Some((mut app, _ctx, _painter)) = open_sample_at(Some(fixture.root())) else {
            return;
        };
        let conf = test_conf_path("palette-builtin");
        reset_ui(&mut app, &conf);

        // ① 插件命令全部隐藏（候选里只剩内置命令）。
        let plugin_commands = app.palette_commands();
        assert!(
            plugin_commands.is_empty(),
            "when=false 的插件命令必须全部被隐藏，实得 {} 条",
            plugin_commands.len()
        );

        let builtin_ids = |query: &str| -> Vec<String> {
            palette::filter_commands(query, app.lang, &plugin_commands)
                .iter()
                .map(|candidate| candidate.id().to_string())
                .collect()
        };
        // ② 空输入 = 已实现 4 条 + registry 前 8 条（与 palette.rs 的钉死序列逐条相等）。
        assert_eq!(
            builtin_ids(""),
            vec![
                "file.open",
                "file.export.pdf",
                "file.save",
                "file.save_as",
                "file.cmd00",
                "file.cmd01",
                "file.cmd02",
                "file.cmd03",
                "file.cmd04",
                "file.cmd05",
                "file.cmd06",
                "file.cmd07",
            ],
            "插件 when 过滤不得改变内置候选序列（已实现 4 条 + file 组前 8 条）"
        );
        // ③ 230 条内置注册表与已实现命令表本身不受影响（R-50③：2 → 4 条）。
        assert_eq!(
            registry().len(),
            matia_presenter::commands::COMMAND_COUNT,
            "内置命令表条数必须仍等于钉死的 COMMAND_COUNT"
        );
        assert_eq!(
            matia_presenter::commands::COMMAND_COUNT,
            230,
            "内置命令总数被 ADR-0006 钉死为 230"
        );
        assert_eq!(
            palette::IMPLEMENTED_COMMANDS.len(),
            4,
            "已实现命令表 = 4 条（file.open / file.export.pdf / file.save / file.save_as）"
        );
        assert_eq!(
            builtin_ids("导出"),
            vec!["file.export.pdf"],
            "标题过滤结果不得受插件 when 影响"
        );
        assert_eq!(
            builtin_ids("file.open"),
            vec!["file.open"],
            "id 过滤结果不得受插件 when 影响"
        );
        // ④ 隐藏的插件命令按 id / 标题都搜不到（不在候选里 = 不可达）。
        assert!(
            builtin_ids("palhidden").is_empty(),
            "隐藏插件命令的 id 不得出现在面板候选里"
        );
        assert!(
            builtin_ids("隐藏插件命令").is_empty(),
            "隐藏插件命令的标题不得出现在面板候选里"
        );
        let _ = std::fs::remove_file(&conf);
    }
    // ─────────────────────────────────────────────────────────────
    // V-2：`ui.conf` 的 headers 开关 / 诊断通道 → 状态栏 note
    // ─────────────────────────────────────────────────────────────

    use matia_core::layout::PageItem;

    /// 临时目录（测试自建自清，不碰 HOME/真实配置）。
    fn app_test_dir(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("matia-app-v2-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        dir
    }

    /// 最小 STORE zip 写入器（测试专用；与 CLI e2e / engine 测试同款）。
    fn store_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = out.len() as u32;
            let name_len = name.len() as u16;
            let size = data.len() as u32;
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(&[0, 0]); // STORE
            out.extend_from_slice(&[0, 0, 0, 0]);
            out.extend_from_slice(&[0, 0, 0, 0]); // crc
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            central.extend_from_slice(b"PK\x01\x02");
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&[0, 0]);
            central.extend_from_slice(&[0, 0]);
            central.extend_from_slice(&[0, 0, 0, 0]);
            central.extend_from_slice(&[0, 0, 0, 0]); // crc
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&[0, 0]); // extra
            central.extend_from_slice(&[0, 0]); // comment
            central.extend_from_slice(&[0, 0]); // disk
            central.extend_from_slice(&[0, 0]); // internal attrs
            central.extend_from_slice(&[0, 0, 0, 0]); // external attrs
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let central_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&central_offset.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    /// 造一个测试 `.mta`（manifest + canonical + 可选 `resources/**`）。
    fn write_test_container(
        dir: &std::path::Path,
        name: &str,
        canonical: &[u8],
        title: Option<&str>,
        resources: &[(&str, &[u8])],
    ) -> std::path::PathBuf {
        let manifest = match title {
            Some(title) => format!("{{\"title\":\"{title}\",\"format_version\":3}}").into_bytes(),
            None => br#"{"format_version":3}"#.to_vec(),
        };
        let mut entries: Vec<(&str, &[u8])> = vec![
            ("manifest.json", manifest.as_slice()),
            ("content.canonical", canonical),
        ];
        entries.extend_from_slice(resources);
        let path = dir.join(name);
        std::fs::write(&path, store_zip(&entries)).expect("写测试 .mta");
        path
    }

    /// 默认样张 + 字体（缺失则整条测试跳过，与既有测试同约定）。
    fn sample_paths() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
        let doc = repo_path("bench/a10-minimal/book.mta");
        let font = repo_path("assets/fonts/SourceHanSerifSC-Regular.otf");
        if !doc.exists() || !font.exists() {
            return None;
        }
        if std::fs::metadata(&font).map(|m| m.len()).unwrap_or(0) == 0 {
            return None;
        }
        Some((doc, font))
    }

    /// 注入 `ui.conf` 的 `headers` 开关：1 → 引擎用 `layout_with_furniture`、GUI 光栅页眉带
    /// 有墨；缺行/0 → 引擎与改前逐字段相同（R5 文本也不多"页眉页脚"）。
    #[test]
    fn test_ui_conf_headers_switch_drives_engine_and_raster() {
        let Some((doc, font)) = sample_paths() else {
            eprintln!("跳过：样张/字体缺失（scripts/bootstrap.sh 未拉）");
            return;
        };
        let dir = app_test_dir("headers");
        let plugins = dir.join("plugins");
        std::fs::create_dir_all(&plugins).expect("建插件目录");
        let conf_on = dir.join("on.conf");
        std::fs::write(&conf_on, "theme=light\nheaders=1\n").expect("写 ui.conf");
        let conf_off = dir.join("off.conf");
        std::fs::write(&conf_off, "theme=light\n").expect("写 ui.conf");

        let engine = crate::open_document(&doc.to_string_lossy(), Some(&font.to_string_lossy()))
            .expect("样张必须能打开");
        let plain = crate::open_document(&doc.to_string_lossy(), Some(&font.to_string_lossy()))
            .expect("样张必须能打开");
        let app = MatiaApp::new_with_plugins(
            engine,
            font.to_string_lossy().to_string(),
            Some(&plugins),
            Some(conf_on),
        );
        // ① `ui.conf` 的 headers=1 必须落到引擎：开关打开、R5 文本标出、items 有 Furniture。
        assert!(app.engine().headers(), "headers=1 必须驱动引擎开关");
        assert!(
            app.status_text().contains("页眉页脚"),
            "R5 文本必须标出页眉页脚已开：{}",
            app.status_text()
        );
        let res = app.engine().res();
        let furniture: usize = res
            .pages
            .iter()
            .flat_map(|page| page.items.iter())
            .filter(|item| matches!(item, PageItem::Furniture(_)))
            .count();
        assert!(
            furniture > 0,
            "headers=1 必须产 Furniture（GUI 才有页眉页脚可画）"
        );
        // ② 页数/正文档流不变（页眉页脚不占版心高）。
        assert_eq!(
            res.pages.len(),
            plain.res().pages.len(),
            "页眉页脚不得改变页数"
        );
        for (with, base) in res.pages.iter().zip(plain.res().pages.iter()) {
            assert_eq!(with.blocks, base.blocks, "页眉页脚不得进正文档流");
        }
        // ③ GUI 光栅器（app 画布用的同一入口）：页眉带开时有墨、关时纯白。
        let (w, h) = (600u32, 848u32);
        let with_ink = app.engine().rasterize(0, w, h).expect("有页眉页脚光栅化");
        let without = plain.rasterize(0, w, h).expect("无页眉页脚光栅化");
        let margin = i64::from(app.engine().setup().margin.milli());
        let offset = if margin >= 0 {
            (margin * 6 + 5) / 10
        } else {
            (margin * 6 - 5) / 10
        };
        let (_, header_y) = with_ink.page_to_px(
            app.engine().res(),
            Length::ZERO,
            Length::from_milli(-offset as i32),
        );
        let rows = 0..(header_y.ceil() as usize + 1);
        let band_ink = |img: &RasterImage, rows: std::ops::Range<usize>| {
            let width = img.width as usize;
            rows.map(|row| &img.gray[row * width..(row + 1) * width])
                .flat_map(|line| line.iter())
                .filter(|value| **value > 0)
                .count()
        };
        assert_eq!(
            band_ink(&without, rows.clone()),
            0,
            "headers=0 时页眉带必须纯白"
        );
        assert!(
            band_ink(&with_ink, rows) > 0,
            "headers=1 时 GUI 光栅器必须画出页眉字形"
        );

        // ④ 缺 headers 行 → 按 0：开关关、items 为空、R5 文本与改前一致。
        let off_engine =
            crate::open_document(&doc.to_string_lossy(), Some(&font.to_string_lossy()))
                .expect("样张必须能打开");
        let off_app = MatiaApp::new_with_plugins(
            off_engine,
            font.to_string_lossy().to_string(),
            Some(&plugins),
            Some(conf_off),
        );
        assert!(!off_app.engine().headers(), "缺 headers 行必须按 0");
        assert!(
            off_app
                .engine()
                .res()
                .pages
                .iter()
                .all(|page| page.items.is_empty()),
            "headers=0 时 Page.items 必须为空（与改前逐字段相同）"
        );
        assert!(
            !off_app.status_text().contains("页眉页脚"),
            "headers=0 时 R5 文本不得多出开关标记：{}",
            off_app.status_text()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// GUI 诊断通道：坏图/缺图 → 状态栏 note 点名资源与 MT-4001；正常文档 note 不变、
    /// 旧诊断不残留。
    #[test]
    fn test_status_note_carries_diagnostics_and_is_clean_for_normal_document() {
        let Some((doc, font)) = sample_paths() else {
            eprintln!("跳过：样张/字体缺失（scripts/bootstrap.sh 未拉）");
            return;
        };
        let dir = app_test_dir("diagnostics");
        let plugins = dir.join("plugins");
        std::fs::create_dir_all(&plugins).expect("建插件目录");
        let conf = dir.join("ui.conf");
        std::fs::write(&conf, "theme=light\n").expect("写 ui.conf");

        let engine = crate::open_document(&doc.to_string_lossy(), Some(&font.to_string_lossy()))
            .expect("样张必须能打开");
        let mut app = MatiaApp::new_with_plugins(
            engine,
            font.to_string_lossy().to_string(),
            Some(&plugins),
            Some(conf),
        );
        // ① 正常文档：无诊断，note 保持原样（"已打开 <路径>" 后面不追加任何东西）。
        assert!(
            app.engine().diagnostics_summary().is_none(),
            "正常样张不得有诊断"
        );
        assert_eq!(app.status_note(), None, "正常文档的 note 必须保持原样");
        app.open_path(&doc.to_string_lossy());
        assert_eq!(
            app.status_note(),
            Some(format!("已打开 {}", doc.display())),
            "正常文档 note 不变"
        );

        // ② 坏图容器：资源 issue 必须点名文件 + MT-4001。
        let bad_canonical = "format_version\t3\n\
                             doc-0001\tDocument\t-\t0\t\n\
                             par-0002\tParagraph\t0\t0\t坏图容器：正文照排。\n";
        let bad = write_test_container(
            &dir,
            "bad.mta",
            bad_canonical.as_bytes(),
            Some("bad"),
            &[("resources/figs/bad.png", b"not a png")],
        );
        app.open_path(&bad.to_string_lossy());
        let note = app.status_note().expect("坏图必须出现在状态栏 note");
        assert!(
            note.contains("已打开") && note.contains("figs/bad.png") && note.contains("MT-4001"),
            "坏图 note 必须点名资源名 + MT-4001：{note}"
        );

        // ③ 缺图容器：Figure 指向不存在的资源 → 布局诊断 MT-4001 点名。
        let missing_canonical = "format_version\t3\n\
                                 doc-0001\tDocument\t-\t0\t\n\
                                 par-0002\tParagraph\t0\t0\t图前正文。\n\
                                 fig-0003\tFigure\t0\t0\tfigs/absent.png\n\
                                 cap-0004\tFigureCaption\t0\t0\t图说明\n";
        let missing = write_test_container(
            &dir,
            "missing.mta",
            missing_canonical.as_bytes(),
            Some("missing"),
            &[],
        );
        app.open_path(&missing.to_string_lossy());
        let note = app.status_note().expect("缺图必须出现在状态栏 note");
        assert!(
            note.contains("figs/absent.png") && note.contains("MT-4001"),
            "缺图 note 必须点名资源名 + MT-4001：{note}"
        );

        // ④ 重新打开正常文档：诊断不残留（note 恰好回到"已打开 <路径>"）。
        app.open_path(&doc.to_string_lossy());
        assert_eq!(
            app.status_note(),
            Some(format!("已打开 {}", doc.display())),
            "正常文档的 note 不得残留旧诊断"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ─────────────────────────────────────────────────────────────
    // R-48：桌面诊断展示（状态栏摘要 + 诊断详情窗口 + 缓存默认路径）
    // ─────────────────────────────────────────────────────────────

    /// R-48 夹具：canonical + 可选 resources → 打开成 app（无插件、不读真实 HOME）。
    ///
    /// 返回 `(app, ctx, painter, 容器路径)`；临时目录由调用方从容器父目录清掉。
    fn open_container_app(
        tag: &str,
        canonical: &[u8],
        title: Option<&str>,
        resources: &[(&str, &[u8])],
    ) -> Option<(
        MatiaApp,
        egui::Context,
        crate::headless::FramePainter,
        std::path::PathBuf,
    )> {
        let (_, font) = sample_paths()?;
        let dir = app_test_dir(tag);
        let plugins = dir.join("plugins");
        std::fs::create_dir_all(&plugins).expect("建插件目录");
        let conf = dir.join("ui.conf");
        std::fs::write(&conf, "theme=light\n").expect("写 ui.conf");
        let path = write_test_container(&dir, "book.mta", canonical, title, resources);
        let engine = crate::open_document(&path.to_string_lossy(), Some(&font.to_string_lossy()))
            .expect("测试容器必须能打开");
        let mut app = MatiaApp::new_with_plugins(
            engine,
            font.to_string_lossy().to_string(),
            Some(&plugins),
            Some(conf),
        );
        // 与既有无头夹具同口径：不写崩溃恢复 journal（临时目录也不留垃圾）。
        app.journal_enabled = false;
        let ctx = egui::Context::default();
        MatiaApp::install_context(&ctx, app.engine().font_bytes());
        let painter = crate::headless::FramePainter::new();
        Some((app, ctx, painter, path))
    }

    /// R-48：V-6 不支持节点（`Formula`）→ 状态栏摘要**点类型 + 数量 + MT-2005**；
    /// 诊断详情窗口（只读列表）同源可见；缓存默认路径（无资源/无 headers）也覆盖。
    #[test]
    fn test_unsupported_node_diagnostic_shown_in_status() {
        let canonical = "format_version\t3\n\
                         doc-0001\tDocument\t-\t0\t\n\
                         par-0002\tParagraph\t0\t0\t公式之间的正文。\n\
                         formula-0003\tFormula\t0\t0\tx + y = z\n\
                         formula-0004\tFormula\t0\t0\ta = b\n";
        let Some((mut app, ctx, mut painter, path)) = open_container_app(
            "r48-unsupported",
            canonical.as_bytes(),
            Some("unsupported"),
            &[],
        ) else {
            return;
        };
        // ① 引擎摘要：MT-2005 + 类型 + 数量（同类合并，不是每节点一条）。
        let summary = app
            .engine()
            .diagnostics_summary()
            .expect("不支持的 Formula 节点必须产诊断");
        assert!(
            summary.contains("MT-2005") && summary.contains("Formula") && summary.contains("2 个"),
            "摘要必须点名 MT-2005 + 类型 + 数量：{summary}"
        );
        // ② 状态栏 note：操作反馈不吞诊断（"已打开"后面追加摘要）。
        app.open_path(&path.to_string_lossy());
        let note = app.status_note().expect("状态栏必须显示诊断");
        assert!(
            note.contains("已打开") && note.contains("MT-2005") && note.contains("Formula"),
            "状态栏 note 必须保留操作反馈并追加诊断：{note}"
        );
        // ③ 诊断详情入口：最小只读列表窗口，内容与摘要同源。
        assert!(!app.diagnostics_window_open(), "诊断窗口默认不弹");
        app.open_diagnostics_window();
        assert!(app.diagnostics_window_open(), "入口必须打开诊断窗口");
        let lines = app.diagnostics_lines();
        assert!(
            lines.iter().any(|line| line.contains("MT-2005")
                && line.contains("Formula")
                && line.contains("2 个")),
            "详情列表必须列出 MT-2005 / 类型 / 数量：{lines:?}"
        );
        // 窗口真的画出来（无头一帧；不 panic 即过）。
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        let dir = path.parent().expect("容器路径有父目录").to_path_buf();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// R-48：缺图资源（`Figure` 指向资源表里没有的图）→ MT-4001 必须出现在状态栏
    /// 与诊断详情里（点名资源名）。
    #[test]
    fn test_missing_figure_diagnostic_shown() {
        let canonical = "format_version\t3\n\
                         doc-0001\tDocument\t-\t0\t\n\
                         par-0002\tParagraph\t0\t0\t图前正文。\n\
                         fig-0003\tFigure\t0\t0\tfigs/absent.png\n\
                         cap-0004\tFigureCaption\t0\t0\t图说明\n";
        let Some((mut app, ctx, mut painter, path)) =
            open_container_app("r48-missing", canonical.as_bytes(), Some("missing"), &[])
        else {
            return;
        };
        app.open_path(&path.to_string_lossy());
        let note = app.status_note().expect("缺图必须出现在状态栏 note");
        assert!(
            note.contains("已打开") && note.contains("figs/absent.png") && note.contains("MT-4001"),
            "缺图 note 必须点名资源名 + MT-4001：{note}"
        );
        let lines = app.diagnostics_lines();
        assert!(
            lines
                .iter()
                .any(|line| line.contains("figs/absent.png") && line.contains("MT-4001")),
            "详情列表必须点名缺图资源 + MT-4001：{lines:?}"
        );
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        let dir = path.parent().expect("容器路径有父目录").to_path_buf();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// R-48 负控制：正常文档（A-10 样张）状态栏 note 保持原样、诊断详情为空，
    /// 不因新增诊断通道多出任何一段文本。
    #[test]
    fn test_normal_document_status_unchanged() {
        let Some((mut app, ctx, mut painter)) = open_sample() else {
            return;
        };
        let doc = repo_path("bench/a10-minimal/book.mta");
        // ① 引擎无诊断；状态栏 note 仍为 None（打开前没有任何提示）。
        assert_eq!(
            app.engine().diagnostics_summary(),
            None,
            "正常样张不得有诊断"
        );
        assert!(
            app.engine().recent_diagnostics().is_empty(),
            "正常样张的诊断列表必须为空"
        );
        assert_eq!(app.status_note(), None, "正常文档 note 必须保持原样");
        assert!(app.diagnostics_lines().is_empty());
        // ② 打开样张：note 恰好是"已打开 <路径>"，不追加诊断（逐字符相等）。
        app.open_path(&doc.to_string_lossy());
        assert_eq!(
            app.status_note(),
            Some(format!("已打开 {}", doc.display())),
            "正常文档 note 不得多出诊断段"
        );
        // ③ R5 状态栏文本保持稳定（诊断不污染 status_text）。
        let before = app.status_text();
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        assert_eq!(app.status_text(), before, "正常文档 R5 文本必须不变");
        // ④ 诊断详情窗口：可以是空态，但不得出现任何诊断行（不残留旧诊断）。
        app.open_diagnostics_window();
        assert!(
            app.diagnostics_lines().is_empty(),
            "正常文档详情列表必须为空"
        );
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        assert!(
            app.diagnostics_window_open(),
            "空态窗口仍可打开（显示『当前文档没有诊断』）"
        );
    }

    /// R-57①：翻页（PageUp/PageDown/◀▶/滚轮/大纲跳转的共同收口是 `goto_page`）后，
    /// 状态栏的**引擎摘要**必须跟当前页更新——不只是 app 前缀「第 x/y 页」。
    #[test]
    fn test_status_text_updates_after_page_navigation() {
        let Some((mut app, ctx, mut painter)) = open_sample() else {
            return;
        };
        run_frame(&ctx, &mut app, &mut painter, Vec::new());
        let pages = app.engine().res().pages.len();
        if pages < 2 {
            eprintln!("跳过：样张只有 {pages} 页，翻页没有信息量");
            return;
        }

        // 负控制：未翻页 → 前缀与摘要都是第 1 页。
        let first = app.status_text();
        assert!(
            first.contains(&format!("第 1/{pages} 页")),
            "未翻页前缀必须是 第 1/{pages} 页：{first}"
        );
        assert!(
            first.contains(&format!("页码 1/{pages}")),
            "未翻页摘要必须是 页码 1/{pages}：{first}"
        );

        // next_page = PageDown / 滚轮下 / ▶ 的收口 → 第 2 页。
        app.next_page();
        let second = app.status_text();
        assert!(
            second.contains(&format!("第 2/{pages} 页")),
            "翻页后前缀必须是 第 2/{pages} 页：{second}"
        );
        assert!(
            second.contains(&format!("页码 2/{pages}")),
            "翻页后引擎摘要必须跟到 页码 2/{pages}（R-57① 缺陷：写死 1）：{second}"
        );

        // prev_page = PageUp / 滚轮上 / ◀ 的收口 → 回第 1 页。
        app.prev_page();
        assert!(
            app.status_text().contains(&format!("页码 1/{pages}")),
            "prev_page 后摘要必须回 页码 1/{pages}：{}",
            app.status_text()
        );

        // goto_page = 大纲跳转的收口 → 末页。
        app.goto_page(pages - 1);
        assert!(
            app.status_text().contains(&format!("页码 {pages}/{pages}")),
            "大纲跳到末页后摘要必须是 页码 {pages}/{pages}：{}",
            app.status_text()
        );
    }

    /// R-48：**缓存默认路径**（无资源/无 headers → `LayoutCache` 增量）编辑后
    /// "最近一次诊断"不丢——MT-2005 在重排前后都在状态栏与详情里。
    #[test]
    fn test_cached_document_diagnostics_survive_relayout() {
        let canonical = "format_version\t3\n\
                         doc-0001\tDocument\t-\t0\t\n\
                         par-0002\tParagraph\t0\t0\t正文第一段。\n\
                         formula-0003\tFormula\t0\t0\tx + y = z\n\
                         formula-0004\tFormula\t0\t0\ta = b\n";
        let Some((mut app, ctx, mut painter, path)) =
            open_container_app("r48-cache", canonical.as_bytes(), Some("cached"), &[])
        else {
            return;
        };
        let before_summary = app
            .engine()
            .diagnostics_summary()
            .expect("打开即应显示最近一次诊断");
        assert!(
            before_summary.contains("MT-2005"),
            "打开时的摘要必须含 MT-2005：{before_summary}"
        );
        // 编辑一个字：默认缓存路径 → 增量重排；诊断必须原样保留（不是"重排后清空"）。
        focus_and_type_one_char(&mut app, &ctx, &mut painter);
        assert!(
            app.is_dirty(),
            "夹具必须真的改了文档（否则这条测试不证明缓存路径）"
        );
        let after = app.engine().recent_diagnostics();
        assert!(
            after.iter().any(|entry| entry.code == "MT-2005"
                && entry.message.contains("Formula")
                && entry.message.contains('2')),
            "编辑后 MT-2005 不得消失：{after:?}"
        );
        assert_eq!(
            app.engine().diagnostics_summary().as_deref(),
            Some(before_summary.as_str()),
            "缓存路径重排前后摘要必须逐字相同"
        );
        let note = app.status_note().expect("状态栏仍必须显示诊断");
        assert!(
            note.contains("MT-2005") && note.contains("Formula"),
            "编辑后状态栏必须仍显示 MT-2005：{note}"
        );
        let dir = path.parent().expect("容器路径有父目录").to_path_buf();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 一帧 `FullOutput` 里**真正画出来**的所有文本（按钮/标签/菜单项都落成 TextShape）。
    fn rendered_texts(output: &egui::FullOutput) -> Vec<String> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect()
    }

    /// 渲染内置「视图」菜单组（生产路径 `group_menu`），返回该帧画出的文本。
    ///
    /// 直接调渲染函数而不模拟"点开菜单"：菜单项文本是否出现只取决于 `group_menu` 的
    /// 分支，不需要真菜单层的开合状态；这样断言的是**渲染结果**，不是某个内部布尔。
    fn rendered_view_menu_texts(ctx: &egui::Context, app: &mut MatiaApp) -> Vec<String> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            max_texture_side: Some(8192),
            ..Default::default()
        };
        let mut clicked = None;
        let output = ctx.run_ui(input, |ui| app.group_menu(ui, "view", &mut clicked));
        rendered_texts(&output)
    }

    /// R-54①：视图菜单**只在有诊断时**渲染「诊断详情…」入口——无诊断时整项消失
    /// （不再渲染 disabled 占位项）；有诊断时同一渲染路径必须出现该入口（正控制）。
    #[test]
    fn test_diagnostics_menu_hidden_when_clean() {
        // ① 干净文档（A-10 样张）：视图菜单里不得出现「诊断详情…」。
        let Some((mut app, ctx, _painter)) = open_sample() else {
            return;
        };
        assert_eq!(
            app.engine().diagnostics_summary(),
            None,
            "A-10 样张必须无诊断（否则本用例的干净前提不成立）"
        );
        let clean_texts = rendered_view_menu_texts(&ctx, &mut app);
        // 负控制的**正前提**：菜单确实渲染了（否则"没找到"是空帧假绿）。
        assert!(
            clean_texts.iter().any(|text| text.contains("插件主题")),
            "视图菜单必须真的渲染出来（空帧会让『没有诊断详情』变成假阴性）：{clean_texts:?}"
        );
        assert!(
            !clean_texts.iter().any(|text| text.contains("诊断详情")),
            "无诊断时视图菜单不得渲染「诊断详情…」占位项：{clean_texts:?}"
        );

        // ② 正控制：同一渲染路径 + 有诊断的文档 → 「诊断详情…」必须出现。
        let canonical = "format_version\t3\n\
                         doc-0001\tDocument\t-\t0\t\n\
                         par-0002\tParagraph\t0\t0\t公式之前的正文。\n\
                         formula-0003\tFormula\t0\t0\tx + y = z\n";
        let Some((mut diag_app, diag_ctx, _painter, path)) =
            open_container_app("r54-menu", canonical.as_bytes(), Some("menu"), &[])
        else {
            return;
        };
        assert!(
            diag_app.engine().diagnostics_summary().is_some(),
            "Formula 节点必须产诊断（正控制前提）"
        );
        let diag_texts = rendered_view_menu_texts(&diag_ctx, &mut diag_app);
        assert!(
            diag_texts.iter().any(|text| text.contains("插件主题")),
            "正控制的视图菜单也必须真的渲染：{diag_texts:?}"
        );
        assert!(
            diag_texts.iter().any(|text| text.contains("诊断详情")),
            "有诊断时视图菜单必须渲染「诊断详情…」入口：{diag_texts:?}"
        );
        let dir = path.parent().expect("容器路径有父目录").to_path_buf();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// V-5 保存闭环的桌面无头夹具：聚焦画布 + IME 上屏一个字（文档真的变了）。
    fn focus_and_type_one_char(
        app: &mut MatiaApp,
        ctx: &egui::Context,
        painter: &mut crate::headless::FramePainter,
    ) {
        // 预热一帧：建画布纹理（无事件）。
        run_frame(ctx, app, painter, Vec::new());
        let pos = egui::pos2(640.0, 400.0);
        run_frame(
            ctx,
            app,
            painter,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        run_frame(
            ctx,
            app,
            painter,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        // 上屏：Preedit → Commit（走 app 的编辑 → set_tree → 重排真实路径）。
        run_frame(
            ctx,
            app,
            painter,
            vec![
                egui::Event::Ime(egui::ImeEvent::Preedit("ni".into())),
                egui::Event::Ime(egui::ImeEvent::Commit("你".into())),
            ],
        );
    }

    /// **V-5 桌面保存闭环**：编辑 → 脏（标题 `*` / 状态栏未保存）→ 保存 → 清脏 →
    /// 重开内容一致（语义树逐字段 + canonical 逐字节 + manifest 标题保留）。
    #[test]
    fn test_save_clears_dirty_and_reopens_identical() {
        let Some((mut app, ctx, mut painter)) = open_sample() else {
            return;
        };
        let dir = app_test_dir("save-roundtrip");
        let out = dir.join("saved.mta");
        let title_before = app.engine().doc().title.clone();

        // 打开即干净：标题无星号、状态栏无"未保存"。
        assert!(!app.is_dirty(), "刚打开的文档必须是干净态");
        assert!(
            !app.window_title().starts_with('*'),
            "干净文档标题不得有星号：{}",
            app.window_title()
        );
        assert!(
            app.window_title().contains(&title_before),
            "窗口标题必须含 manifest 书名：{}",
            app.window_title()
        );
        assert!(
            !app.status_text().contains("未保存"),
            "干净文档状态栏不得有未保存：{}",
            app.status_text()
        );

        // 编辑一个字 → 必须变脏（标题星号 / 状态栏 / is_dirty 三处同一真值）。
        focus_and_type_one_char(&mut app, &ctx, &mut painter);
        let tree_before = app.engine().doc().tree.clone();
        assert!(app.is_dirty(), "编辑后必须变脏");
        assert!(
            app.window_title().starts_with('*'),
            "脏标题必须带星号：{}",
            app.window_title()
        );
        assert!(
            app.status_text().contains("未保存"),
            "脏状态栏必须标未保存：{}",
            app.status_text()
        );

        // 保存 → 清脏 + 报告。
        let bytes = app.save_to(&out).expect("保存必须成功");
        assert!(bytes > 0, "保存必须报告写出字节数");
        assert!(!app.is_dirty(), "保存成功必须清脏");
        assert!(
            !app.window_title().starts_with('*'),
            "保存后标题必须去星号：{}",
            app.window_title()
        );
        let note = app.status_note().expect("保存成功必须有状态栏 note");
        assert!(
            note.contains("已保存") && note.contains("条 /") && note.contains("字节"),
            "状态栏必须报告 `已保存 …（N 条 / M 字节）`：{note}"
        );
        assert_eq!(
            app.engine().doc_path(),
            out.to_string_lossy().as_ref(),
            "保存成功后文档路径必须指向新文件"
        );

        // 重开文件：内容一致（容器 canonical == 编辑后的树 == 重开后的树）。
        let saved = std::fs::read(&out).expect("读保存结果");
        let archive = matia_core::container::MtaArchive::open(&saved).expect("保存结果必须能打开");
        assert_eq!(
            archive.canonical(),
            Some(tree_before.to_canonical().as_bytes()),
            "容器里的 canonical 必须等于编辑后的语义树序列化"
        );
        let reopened = crate::open_document(&out.to_string_lossy(), Some(app.font_path.as_str()))
            .expect("保存结果必须能重新打开");
        assert_eq!(
            reopened.doc().tree,
            tree_before,
            "重开后语义树必须逐字段相等"
        );
        assert_eq!(
            reopened.doc().tree.to_canonical(),
            tree_before.to_canonical(),
            "重开后 canonical 必须逐字节相等"
        );
        assert_eq!(
            reopened.doc().title,
            title_before,
            "重开后 manifest 标题必须保留"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **V-5 保存失败**：脏状态保留、状态栏显示 `MT-xxxx`、原文件字节不变、无 tmp 残留。
    ///
    /// 两种注入：① 父路径是文件（确定性，不依赖权限）；② 只读目录（真实不可写目标，
    /// 根用户下跳过并说明）。
    #[test]
    fn test_save_failure_keeps_dirty_and_original() {
        let Some((mut app, ctx, mut painter)) = open_sample() else {
            return;
        };
        let dir = app_test_dir("save-failure");
        // 把样张复制到临时目录：失败注入不能改仓库里的样张。
        let target = dir.join("doc.mta");
        let original = std::fs::read(repo_path("bench/a10-minimal/book.mta")).expect("读样张");
        std::fs::write(&target, &original).expect("写临时样张");
        app.open_path(&target.to_string_lossy());
        assert!(!app.is_dirty(), "打开复制的样张后应是干净态");
        focus_and_type_one_char(&mut app, &ctx, &mut painter);
        assert!(app.is_dirty(), "编辑后必须变脏");

        // ① 确定性失败：目标路径的父路径是文件。
        let err = app
            .save_to(&target.join("sub.mta"))
            .expect_err("父路径是文件时必须失败");
        assert!(err.contains("MT-4002"), "写失败必须带 MT-4002：{err}");
        assert!(app.is_dirty(), "保存失败后脏状态必须保留");
        let note = app.status_note().expect("失败必须有状态栏 note");
        assert_eq!(note, err, "状态栏必须原样显示保存错误（不吞 MT 码）");
        assert_eq!(
            std::fs::read(&target).expect("原文件必须还在"),
            original,
            "保存失败后原文件字节必须不变"
        );

        // ② 只读目录：真实不可写目标（chmod 0555 后建临时文件失败）。
        // 仅 Unix：Windows 没有 chmod 位等价物（目录只读属性不阻止在目录内建文件），
        // 跨平台硬失败断言由上面的 ① 承担。
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555))
                .expect("chmod 只读目录");
            let probe = dir.join(".probe-write");
            let can_write = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&probe)
                .is_ok();
            if can_write {
                let _ = std::fs::remove_file(&probe);
                std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).ok();
                eprintln!("跳过只读目录断言：当前用户可写 0555 目录（如 root）");
                let _ = std::fs::remove_dir_all(&dir);
                return;
            }
            let err = app.save_to(&target).expect_err("只读目录下保存必须失败");
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755))
                .expect("恢复目录权限");
            assert!(err.contains("MT-4002"), "只读目录失败必须带 MT-4002：{err}");
            assert!(app.is_dirty(), "只读目录失败后脏状态必须保留");
            assert_eq!(
                std::fs::read(&target).expect("原文件必须还在"),
                original,
                "只读目录失败后原文件字节必须不变"
            );
            let names: Vec<String> = std::fs::read_dir(&dir)
                .expect("列目录")
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect();
            assert_eq!(
                names,
                vec!["doc.mta".to_string()],
                "保存失败后不得留临时文件：{names:?}"
            );
        }
        #[cfg(not(unix))]
        eprintln!("跳过只读目录断言：非 Unix 平台没有 chmod 0555 夹具");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ─────────────────────────────────────────────────────────────────────
    // R-50 保存收尾：自动保存 / 崩溃恢复 / 命令面板保存
    // ─────────────────────────────────────────────────────────────────────

    /// R-50 测试夹具：把 A-10 样张复制到临时目录，返回 `(临时目录, 临时样张路径)`。
    ///
    /// 保存/journal 测试**不能**碰 `bench/` 里的样张：保存会原地改文件，journal 是
    /// 同目录隐藏文件——写进仓库树会变成测试污染（也会让并行的其它测试看到异常文件）。
    fn copy_sample_for_save(tag: &str) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
        let src = repo_path("bench/a10-minimal/book.mta");
        let font = repo_path("assets/fonts/SourceHanSerifSC-Regular.otf");
        if !src.exists() || !font.exists() {
            eprintln!("跳过：样张/字体缺失（scripts/bootstrap.sh 未拉）");
            return None;
        }
        let dir = app_test_dir(tag);
        let target = dir.join("doc.mta");
        std::fs::write(&target, std::fs::read(&src).expect("读样张")).expect("写临时样张");
        Some((dir, target))
    }

    /// 从磁盘上的 `.mta` 建一个无头 app（不读真实 HOME/ui.conf；R-50 测试共用）。
    fn headless_app_for_doc(
        target: &std::path::Path,
        tag: &str,
    ) -> (MatiaApp, egui::Context, crate::headless::FramePainter) {
        let font = repo_path("assets/fonts/SourceHanSerifSC-Regular.otf");
        let engine = crate::open_document(&target.to_string_lossy(), Some(&font.to_string_lossy()))
            .expect("临时样张必须能打开");
        let mut app = MatiaApp::new_with_plugins(
            engine,
            font.to_string_lossy().to_string(),
            Some(&empty_plugin_dir()),
            None,
        );
        let _ = tag;
        app.ui_config = UiConfig::default();
        app.theme = Theme::for_kind(app.ui_config.theme);
        app.applied_theme = None;
        app.ui_conf_path = None;
        let ctx = egui::Context::default();
        MatiaApp::install_context(&ctx, app.engine().font_bytes());
        let painter = crate::headless::FramePainter::new();
        (app, ctx, painter)
    }

    /// **R-50① 自动保存（30s 间隔，注入时钟）**：
    ///
    /// 时间线：编辑 → 脏 + journal 落盘 → 29s 不写 → 30s 自动保存成功（清脏 + 删 journal
    /// + 磁盘内容 == 编辑后的树）→ 再编辑 → 目标不可写（目标路径变成目录，确定性失败）
    ///   → 30s 后自动保存**失败**：脏状态保留、状态栏点名、原文件不被破坏。
    #[test]
    fn test_autosave_after_edit_interval() {
        let Some((dir, target)) = copy_sample_for_save("autosave") else {
            return;
        };
        let (mut app, ctx, mut painter) = headless_app_for_doc(&target, "autosave");
        app.journal_enabled = true;
        focus_and_type_one_char(&mut app, &ctx, &mut painter);
        assert!(app.is_dirty(), "编辑后必须变脏");
        let edited_canonical = app.engine().doc().tree.to_canonical();
        let journal = app
            .engine()
            .journal_path()
            .expect("临时文档必须有 journal 路径");
        assert!(
            journal.exists(),
            "编辑后必须立刻写崩溃恢复 journal：{journal:?}"
        );
        let saved_before = std::fs::read(&target).expect("读原文件");
        let armed = app
            .autosave_armed_at
            .expect("第一次未保存编辑必须臂上自动保存计时");

        // 未到 30s：不写盘、脏状态保留（负控制：不能"一编辑就自动保存"）。
        assert!(
            !app.maybe_autosave(armed + std::time::Duration::from_secs(29)),
            "29s 时不得触发自动保存"
        );
        assert!(app.is_dirty(), "未到点自动保存不得清脏");
        assert_eq!(
            std::fs::read(&target).expect("读原文件"),
            saved_before,
            "未到 30s 时磁盘内容必须一个字节都不变"
        );

        // 到 30s：自动保存成功 → 清脏 + 内容 == 编辑后的树 + journal 清理。
        assert!(
            app.maybe_autosave(armed + MatiaApp::AUTOSAVE_INTERVAL),
            "距第一次编辑 30s 必须自动保存"
        );
        assert!(!app.is_dirty(), "自动保存成功必须清脏");
        assert!(
            !journal.exists(),
            "自动保存成功后必须清理 journal：{journal:?}"
        );
        let saved = std::fs::read(&target).expect("读自动保存结果");
        let archive =
            matia_core::container::MtaArchive::open(&saved).expect("自动保存结果必须能打开");
        assert_eq!(
            archive.canonical(),
            Some(edited_canonical.as_bytes()),
            "自动保存写出的 canonical 必须等于编辑后的树（内容等式）"
        );
        let note = app.status_note().expect("自动保存必须有状态栏反馈");
        assert!(
            note.contains("已自动保存") && note.contains("条 /") && note.contains("字节"),
            "状态栏必须报告自动保存结果：{note}"
        );

        // 再编辑 → 目标不可写（把目标文件换成目录：原子 rename 必然失败，确定性注入）。
        focus_and_type_one_char(&mut app, &ctx, &mut painter);
        assert!(app.is_dirty(), "第二次编辑后必须再次变脏");
        std::fs::remove_file(&target).expect("移除目标文件");
        std::fs::create_dir(&target).expect("目标路径改成目录（注入写失败）");
        let armed = app
            .autosave_armed_at
            .expect("第二次未保存编辑必须重新臂上计时");
        assert!(
            !app.maybe_autosave(armed + MatiaApp::AUTOSAVE_INTERVAL),
            "目标不可写时自动保存必须返回 false"
        );
        assert!(app.is_dirty(), "自动保存失败后脏状态必须保留");
        let note = app.status_note().expect("自动保存失败必须有状态栏反馈");
        assert!(
            note.contains("自动保存失败") && note.contains("MT-4002"),
            "状态栏必须点名自动保存失败与 MT 码：{note}"
        );
        assert!(
            app.autosave_armed_at.is_some(),
            "自动保存失败后必须重臂（30s 后重试，不静默放弃）"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **R-50② 崩溃恢复（内容等式 + 原文件不被破坏 + 损坏 journal 明确忽略）**：
    ///
    /// 时间线：编辑（journal 落盘）→ 模拟 kill -9（不保存、丢弃进程内状态）→
    /// 重开同一文件 → 启动检测到可恢复 journal（原文件字节仍不变）→ 恢复 →
    /// 内存内容 == 崩溃前未保存内容 → 保存后写回、journal 清理。
    #[test]
    fn test_crash_recovery_restores_unsaved_changes() {
        let Some((dir, target)) = copy_sample_for_save("crash-recovery") else {
            return;
        };
        let font = repo_path("assets/fonts/SourceHanSerifSC-Regular.otf");
        // ① 打开 + 编辑：journal 必须含"未保存内容"（不是空壳）。
        let (mut app, ctx, mut painter) = headless_app_for_doc(&target, "crash-a");
        app.journal_enabled = true;
        focus_and_type_one_char(&mut app, &ctx, &mut painter);
        assert!(app.is_dirty(), "编辑后必须变脏");
        let edited_tree = app.engine().doc().tree.clone();
        let edited_canonical = edited_tree.to_canonical();
        let original_bytes = std::fs::read(&target).expect("读原文件");
        let journal = app.engine().journal_path().expect("临时文档必须有 journal");
        let journal_bytes = std::fs::read(&journal).expect("编辑后 journal 必须已落盘");
        let journal_archive = matia_core::container::MtaArchive::open(&journal_bytes)
            .expect("journal 必须是合法容器");
        assert_eq!(
            journal_archive.canonical(),
            Some(edited_canonical.as_bytes()),
            "journal 里的 canonical 必须等于崩溃前未保存的树（内容等式）"
        );
        drop(app); // 模拟 kill -9：不保存、进程内状态全丢，只剩磁盘上的原文件 + journal。

        // ② 重开同一文件：启动检测到可恢复 journal，且**原文件字节不变**。
        let server_font = font.to_string_lossy().to_string();
        let engine = crate::open_document(&target.to_string_lossy(), Some(&server_font))
            .expect("原文件必须仍可打开（journal 不破坏原文件）");
        let mut app =
            MatiaApp::new_with_plugins(engine, server_font, Some(&empty_plugin_dir()), None);
        app.ui_config = UiConfig::default();
        app.theme = Theme::for_kind(app.ui_config.theme);
        app.applied_theme = None;
        app.ui_conf_path = None;
        assert!(
            app.pending_recovery.is_some(),
            "启动时必须检测到可恢复 journal"
        );
        let note = app.status_note().expect("检测到 journal 必须有状态栏提示");
        assert!(
            note.contains("检测到崩溃前的未保存修改"),
            "状态栏必须明确提示可恢复：{note}"
        );
        assert!(!app.is_dirty(), "刚打开的原文件必须是干净态");
        assert_eq!(
            std::fs::read(&target).expect("原文件必须还在"),
            original_bytes,
            "检测 journal 不得改动原文件"
        );

        // ③ 恢复：内存内容 == 崩溃前未保存内容；保存前原文件仍不变。
        app.recover_journal().expect("恢复必须成功");
        assert!(app.is_dirty(), "恢复出来的内容是未保存修改，必须标记脏");
        assert_eq!(
            app.engine().doc().tree.to_canonical(),
            edited_canonical,
            "恢复后的树必须逐字节等于崩溃前的未保存内容（内容等式）"
        );
        assert_eq!(
            app.editor
                .as_ref()
                .expect("恢复后编辑层必须重建")
                .tree()
                .to_canonical(),
            edited_canonical,
            "编辑层也必须拿到恢复后的树（否则无法继续编辑）"
        );
        assert_eq!(
            std::fs::read(&target).expect("原文件必须还在"),
            original_bytes,
            "恢复只改内存，保存前不得改动原文件"
        );

        // ④ 保存 → 写回 + journal 清理。
        app.save_to(&target).expect("恢复后保存必须成功");
        assert!(!app.is_dirty(), "保存成功必须清脏");
        assert!(!journal.exists(), "保存成功后必须清理 journal");
        let saved = std::fs::read(&target).expect("读保存结果");
        let archive = matia_core::container::MtaArchive::open(&saved).expect("保存结果必须能打开");
        assert_eq!(
            archive.canonical(),
            Some(edited_canonical.as_bytes()),
            "保存结果必须包含恢复出来的未保存内容"
        );

        // ⑤ 损坏 journal：明确忽略 + 诊断，原文件一个字节都不动。
        std::fs::write(&journal, b"this is not a matia container").expect("写损坏 journal");
        let bytes_before_corrupt = std::fs::read(&target).expect("读原文件");
        let font = repo_path("assets/fonts/SourceHanSerifSC-Regular.otf");
        let engine = crate::open_document(&target.to_string_lossy(), Some(&font.to_string_lossy()))
            .expect("原文件必须仍可打开");
        let app_corrupt = MatiaApp::new_with_plugins(
            engine,
            font.to_string_lossy().to_string(),
            Some(&empty_plugin_dir()),
            None,
        );
        assert!(
            app_corrupt.pending_recovery.is_none(),
            "损坏 journal 不得被当成可恢复内容"
        );
        let note = app_corrupt.status_note().expect("损坏 journal 必须有诊断");
        assert!(
            note.contains("损坏") && note.contains("已忽略") && note.contains("原文件未改动"),
            "损坏 journal 必须明确忽略并说明原文件未动：{note}"
        );
        assert_eq!(
            std::fs::read(&target).expect("原文件必须还在"),
            bytes_before_corrupt,
            "损坏 journal 不得改动原文件"
        );
        let _ = std::fs::remove_file(&journal);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **R-50③ 命令面板执行 file.save / file.save_as**（整条链：候选 → 选中 → 执行 → 清脏）。
    ///
    /// 非测试注入 dispatch：走真实的命令面板过滤 + `execute_palette_selected` 执行入口；
    /// 断言保存结果的内容等式（磁盘 canonical == 编辑后的树）与状态栏反馈。
    /// 另测"未命名/内存文档"：file.save 明确打开另存为对话框（不静默丢弃）。
    #[test]
    fn test_palette_executes_file_save() {
        use crate::palette::CommandAction;

        let Some((dir, target)) = copy_sample_for_save("palette-save") else {
            return;
        };
        let (mut app, ctx, mut painter) = headless_app_for_doc(&target, "palette-save");
        focus_and_type_one_char(&mut app, &ctx, &mut painter);
        assert!(app.is_dirty(), "编辑后必须变脏（保存前的前提）");
        let edited_canonical = app.engine().doc().tree.to_canonical();

        // ① 候选里真的有 file.save（过滤链与执行链是同一个面板候选表）。
        app.open_command_palette();
        app.palette.set_query("file.save");
        let ids: Vec<String> = app
            .palette
            .results(app.lang, &[])
            .iter()
            .map(|candidate| candidate.id().to_string())
            .collect();
        assert_eq!(
            ids,
            vec!["file.save".to_string(), "file.save_as".to_string()],
            "按 id 过滤必须命中 file.save 与 file.save_as（顺序确定）"
        );
        app.palette.set_selected(0);
        assert_eq!(
            app.execute_palette_selected(),
            Some(CommandAction::Save),
            "高亮 file.save 必须解析成 Save 动作"
        );
        assert!(!app.palette.is_open(), "执行后面板必须关闭");
        assert!(!app.is_dirty(), "file.save 执行成功必须清脏");
        let note = app.status_note().expect("保存必须有状态栏反馈");
        assert!(
            note.contains("已保存") && note.contains(&target.to_string_lossy()[..]),
            "状态栏必须点名保存路径：{note}"
        );
        let saved = std::fs::read(&target).expect("读保存结果");
        let archive = matia_core::container::MtaArchive::open(&saved).expect("保存结果必须能打开");
        assert_eq!(
            archive.canonical(),
            Some(edited_canonical.as_bytes()),
            "命令面板保存写出的 canonical 必须等于编辑后的树（内容等式）"
        );

        // ② file.save_as：执行后打开壳内路径输入框（保存落点与 Ctrl/Cmd+S 相同）。
        app.open_command_palette();
        app.palette.set_query("file.save_as");
        app.palette.set_selected(0);
        assert_eq!(
            app.execute_palette_selected(),
            Some(CommandAction::SaveAs),
            "高亮 file.save_as 必须解析成 SaveAs 动作"
        );
        assert!(
            app.save_dialog.is_some(),
            "file.save_as 必须打开另存为对话框（不静默）"
        );
        assert!(!app.palette.is_open(), "执行后面板必须关闭");
        app.save_dialog = None;

        // ③ 未命名/内存文档：file.save 没有可写路径 → 明确退化为另存为对话框，不静默。
        let font_path = repo_path("assets/fonts/SourceHanSerifSC-Regular.otf");
        let font_bytes = std::fs::read(&font_path).expect("读字体");
        let fixture_tree = {
            let fixture = std::fs::read(&target).expect("读临时样张");
            let archive =
                matia_core::container::MtaArchive::open(&fixture).expect("样张必须能打开");
            matia_core::doc::Tree::from_canonical_bytes(
                archive.canonical().expect("样张必须有 canonical"),
            )
            .expect("canonical 必须可解析")
        };
        let engine = ShellEngine::new(
            crate::mtafile::MtaDoc {
                path: "mem://未命名".to_string(),
                title: "未命名".to_string(),
                tree: fixture_tree,
                manifest: Vec::new(),
                passthrough: Vec::new(),
            },
            font_bytes,
            font_path.to_string_lossy().to_string(),
        )
        .expect("内存文档必须能排版");
        let mut mem_app = MatiaApp::new_with_plugins(
            engine,
            font_path.to_string_lossy().to_string(),
            Some(&empty_plugin_dir()),
            None,
        );
        mem_app.ui_config = UiConfig::default();
        mem_app.theme = Theme::for_kind(mem_app.ui_config.theme);
        mem_app.applied_theme = None;
        mem_app.ui_conf_path = None;
        mem_app.journal_enabled = false;
        mem_app.open_command_palette();
        mem_app.palette.set_query("file.save");
        mem_app.palette.set_selected(0);
        assert_eq!(
            mem_app.execute_palette_selected(),
            Some(CommandAction::Save),
            "内存文档 file.save 仍是 Save 动作"
        );
        assert!(
            mem_app.save_dialog.is_some(),
            "内存文档 file.save 必须打开另存为对话框（明确提示，不静默丢弃改动）"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
