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
//! | 0 菜单栏 | 文件/编辑/插入/视图 菜单 + 打开/导出/缩放 | `matia_presenter::commands::registry()` + `matia_i18n::t` |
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
//! 已实现命令（`file.open` / `file.export.pdf`）真的执行；230 条占位命令**不静默失败**：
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
//! （`ShellEngine::set_tree`）并**全量重排**，然后重光栅化、换纹理。预编辑串与光标
//! 都是矢量叠层（不重光栅化文字像素）。
//!
//! **选区高亮**（§3.3/§4.2）也是矢量叠层：`edit_view::draw_selection` 把
//! `selection::selection_rects` 的矩形画在纹理之上、纸张之内——选区/光标变化**不**
//! 重排、**不**重光栅化；只有插入点**换页**时才换页纹理（滚动跟随光标页）。
//!
//! 降级路径（规格 §6.1 T-E6 要求写进代码）：当前是全量 `ShellEngine::relayout`，
//! **T-E7 的 `LayoutCache` 落地后只换这一行**（`edit_frame` 里的注释标明切换点）。

use eframe::egui;
use matia_core::budget;
use matia_core::edit::ViewMap;
use matia_i18n::{t, Lang};
use matia_presenter::commands::{registry, GROUPS};

use crate::edit_view::{next_blink_wait_ms, CanvasMap};
use crate::editor::{draw_edit_overlay, Editor, InputInfo};
use crate::engine::{length_from_pt, ShellEngine};
use crate::palette::{self, CommandAction, CommandPalette, NOT_IMPLEMENTED_NOTICE};
use crate::ui_theme::{Theme, ThemeKind, UiConfig};

/// 窗口标题（`product-boundary.md` §2.1 只要求一个 `Matia`）。
pub(crate) const APP_TITLE: &str = "Matia";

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
    /// 打开对话框里的路径（`Some` = 对话框显示中）
    open_dialog: Option<String>,
    /// R4 编辑态
    draft_ui: DraftUi,
    /// 一行提示（导出成功/失败、MT 错误码都在这里）
    note: Option<String>,
    /// 六个区域本轮是否都处理到了（折叠态也算"处理"；可见性见 `regions_visible`）
    regions_drawn: [bool; 6],
    /// 主题（12 token；窗口 chrome 与光标/选区叠层的唯一颜色来源）
    theme: Theme,
    /// 已经应用到 egui 的主题（`None` = 还没应用；变化时才 `set_style`）
    applied_theme: Option<ThemeKind>,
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
    /// 新建（不做 IO）。
    pub(crate) fn new(engine: ShellEngine, font_path: String) -> Self {
        let draft_ui = DraftUi::from_setup(engine.draft());
        // 配置在创建时读一次；拿不到路径（无 HOME）就只用默认值，不报错。
        let ui_conf_path = UiConfig::default_path();
        let ui_config = ui_conf_path
            .as_deref()
            .map(UiConfig::load)
            .unwrap_or_default();
        let mut app = Self {
            engine,
            lang: Lang::ZhHans,
            page: 0,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            tex: None,
            tex_key: (usize::MAX, 0, 0),
            last_ink: 0,
            open_dialog: None,
            draft_ui,
            note: None,
            regions_drawn: [false; 6],
            theme: Theme::for_kind(ui_config.theme),
            applied_theme: None,
            ui_config,
            ui_conf_path,
            dispatch: DispatchCounts::default(),
            palette: CommandPalette::new(),
            record_only_actions: false,
            font_path,
            shot: None,
            view_map: None,
            editor: None,
        };
        app.reset_edit_state();
        app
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
        let kind = self.ui_config.theme;
        if self.applied_theme == Some(kind) {
            return;
        }
        let theme = Theme::for_kind(kind);
        let visuals = theme.visuals();
        let ctx = ui.ctx().clone();
        ctx.all_styles_mut(|style| style.visuals = visuals.clone());
        ctx.set_theme(kind.egui_theme());
        ui.style_mut().visuals = visuals;
        ctx.request_repaint();
        self.applied_theme = Some(theme.kind());
        self.theme = theme;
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

    /// 主题翻转：换 token 表 + 立即写回 `ui.conf`（写失败只进状态栏）。
    fn dispatch_theme_toggle(&mut self) {
        self.dispatch.theme_toggle = self.dispatch.theme_toggle.saturating_add(1);
        self.ui_config.theme = self.ui_config.theme.toggled();
        self.theme = Theme::for_kind(self.ui_config.theme);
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
        let (open_palette, close_palette, up, down, enter, sidebar, bottom) = ui.input(|i| {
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
        if self.palette.is_open() {
            let lang = self.lang;
            let len = palette::filter_commands(self.palette.query(), lang).len();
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
    /// 已实现命令（`file.open` / `file.export.pdf`）执行真实动作（`record_only_actions`
    /// 时只记账）；占位命令**不执行**、关闭面板并给出 [`NOT_IMPLEMENTED_NOTICE`]。
    pub(crate) fn execute_palette_selected(&mut self) -> Option<CommandAction> {
        let cmd = self.palette.selected_command(self.lang)?;
        let action = palette::action_for(cmd);
        self.close_command_palette();
        match action {
            CommandAction::OpenDocument => self.dispatch_open(),
            CommandAction::ExportPdf => self.dispatch_export(),
            CommandAction::NotImplemented => {
                self.note = Some(NOT_IMPLEMENTED_NOTICE.to_string());
            }
        }
        Some(action)
    }

    /// R5 状态栏文本（与 `ShellEngine::status_text` 同源，另加当前页与缩放）。
    pub(crate) fn status_text(&self) -> String {
        let pages = self.engine.res().pages.len();
        let shown = if pages == 0 { 1 } else { self.page + 1 };
        format!(
            "第 {shown}/{pages} 页 · {} · 缩放 {:.0}%",
            self.engine.status_text(),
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
        match crate::open_document(path, Some(&font)) {
            Ok(engine) => {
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
                self.note = Some(format!("已打开 {path}"));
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
    }

    // ---------------------------------------------------------------- 区域 0：菜单栏

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("r1_toolbar").show_inside(ui, |ui| {
            self.regions_drawn[0] = true;
            ui.horizontal_wrapped(|ui| {
                for (group, label) in [
                    ("file", "文件"),
                    ("edit", "编辑"),
                    ("insert", "插入"),
                    ("view", "视图"),
                ] {
                    ui.menu_button(label, |ui| self.group_menu(ui, group));
                }
                ui.separator();
                if ui
                    .button(format!("📂 {}", t(self.lang, "file.open")))
                    .clicked()
                {
                    self.dispatch_activity(ActivityButton::Open);
                }
                if ui
                    .button(format!("📄 {}", t(self.lang, "file.export.pdf")))
                    .clicked()
                {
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
        });
    }

    fn group_menu(&mut self, ui: &mut egui::Ui, group: &str) {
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
            if ui.button(t(self.lang, "file.export.pdf")).clicked() {
                self.dispatch_activity(ActivityButton::Export);
            }
        }
    }

    // ---------------------------------------------------------------- 区域 1：活动栏

    /// 活动栏（左侧窄条）：打开 / 导出 / 主题切换 / 命令面板 4 个按钮（spec §2.1）。
    ///
    /// 按钮只调 [`MatiaApp::dispatch_activity`]，所以按钮接线可被无头测试逐个调用
    /// （`test_activity_bar_buttons_dispatch`）。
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
                let icon = |emoji: &str| egui::Button::new(emoji).min_size(egui::vec2(36.0, 34.0));
                let open = ui.add(icon("📂")).on_hover_text(format!(
                    "{}（{}）",
                    t(self.lang, "file.open"),
                    palette::OPEN_SHORTCUT_LABEL
                ));
                if open.clicked() {
                    self.dispatch_activity(ActivityButton::Open);
                }
                let export = ui.add(icon("📄")).on_hover_text(format!(
                    "{}（导出到 out/i1/）",
                    t(self.lang, "file.export.pdf")
                ));
                if export.clicked() {
                    self.dispatch_activity(ActivityButton::Export);
                }
                let theme = ui
                    .add(icon("◐"))
                    .on_hover_text(format!("主题：{:?}（点击切换）", self.ui_config.theme));
                if theme.clicked() {
                    self.dispatch_activity(ActivityButton::Theme);
                }
                let commands = ui.add(icon("⌘")).on_hover_text(format!(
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
                if let Some(note) = self.note.clone() {
                    ui.separator();
                    ui.colored_label(tokens.fg_secondary, format!("· {note}"));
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
                let line = match self.note.clone() {
                    Some(note) => note,
                    None => self.engine.status_text(),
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
            if self.edit_frame(ui, &resp, page_rect, tw, th) {
                // 文档变了：重排已在 `edit_frame` 内完成，贴图必须重做（文字像素变了）。
                self.tex_key = (usize::MAX, 0, 0);
                self.sync_texture(ui, tw, th);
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
                self.note = Some(e);
            }
        }
    }

    /// 一帧编辑：焦点 → IME 锚点（**早于事件消费**，§4.4 细节 3）→ 事件 → 文档改动时重排。
    ///
    /// 返回 `true` = 文档被改动（调用方必须重光栅化）。
    fn edit_frame(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        page_rect: egui::Rect,
        tw: u32,
        th: u32,
    ) -> bool {
        let Some(vm) = self.view_map else {
            return false; // 没有贴图 = 这一帧没有坐标映射，不消费事件（避免错页命中）
        };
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
        let Some(editor) = self.editor.as_mut() else {
            return false;
        };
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
                        self.tex_key = (usize::MAX, 0, 0);
                        self.sync_texture(ui, tw, th);
                        return true;
                    }
                }
            }
            return false;
        }
        // 4. 文档改动 → 把编辑器的 `Tree`（真值）搬进引擎并重排。
        //    **T-E7 的一行切换**（规格 §6.1 T-E6 的"降级路径"）：
        //      有脏块集 → `relayout_dirty`（只重排脏块；缓存不可用/升级时内部回退全量）
        //      没有（未知来源）→ `relayout`（全量兜底，永远可用）
        let tree = editor.tree().clone();
        self.engine.set_tree(tree);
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
                true
            }
            Err(e) => {
                // 重排失败（MT-2002/3001）：旧版面还在，报错但不 panic。
                self.note = Some(e);
                false
            }
        }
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
                    let results = palette::filter_commands(&query, lang);
                    let selected = self.palette.selected().min(results.len().saturating_sub(1));
                    if results.is_empty() {
                        ui.colored_label(tokens.fg_secondary, "没有匹配的命令");
                    }
                    for (index, cmd) in results.iter().enumerate() {
                        let implemented = palette::action_for(cmd) != CommandAction::NotImplemented;
                        let color = if index == selected {
                            tokens.accent
                        } else if implemented {
                            tokens.fg_primary
                        } else {
                            tokens.fg_disabled
                        };
                        let title = t(lang, cmd.title_key);
                        let label = egui::RichText::new(format!("{title}    {}", cmd.id))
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
                        "Enter 执行高亮项 · ↑/↓ 移动 · 灰色为占位命令（未实现）",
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
}

/// 窗口入口必须实现这个 trait；界面本体在 [`MatiaApp::draw`]。
///
/// egui/eframe 0.34 把 `App::update(&Context)` 换成了 **`App::ui(&mut Ui)`**
/// （面板从 `ctx` 上搬到 Ui 里）。这里跟的是新接口：`update` 已经带
/// `#[deprecated]`，用它 `clippy -D warnings` 当场红。
impl eframe::App for MatiaApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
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
        let doc = repo_path("bench/a10-minimal/book.mta");
        let font = repo_path("assets/fonts/SourceHanSerifSC-Regular.otf");
        if !doc.exists() || !font.exists() {
            eprintln!("跳过：样张/字体缺失（scripts/bootstrap.sh 未拉）");
            return None;
        }
        let engine = crate::open_document(&doc.to_string_lossy(), Some(&font.to_string_lossy()))
            .expect("A-10 样张必须能打开");
        let mut app = MatiaApp::new(engine, font.to_string_lossy().to_string());
        // 测试不读真实 `~/.config/matia/ui.conf`（否则本机配置会让布局/主题断言变环境函数）。
        app.ui_config = UiConfig::default();
        app.theme = Theme::for_kind(app.ui_config.theme);
        app.applied_theme = None;
        app.ui_conf_path = None;
        let ctx = egui::Context::default();
        MatiaApp::install_context(&ctx, app.engine().font_bytes());
        let painter = crate::headless::FramePainter::new();
        Some((app, ctx, painter))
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
        let got: Vec<&str> = app.palette.results(app.lang).iter().map(|c| c.id).collect();
        assert_eq!(
            got,
            vec!["file.export.pdf"],
            "过滤\"导出\"的结果内容必须逐项等于 [file.export.pdf]"
        );

        // 大小写不敏感的 id/标题过滤："PDF" 与 "pdf" 结果相同。
        app.palette.set_query("PDF");
        let upper: Vec<&str> = app.palette.results(app.lang).iter().map(|c| c.id).collect();
        app.palette.set_query("pdf");
        let lower: Vec<&str> = app.palette.results(app.lang).iter().map(|c| c.id).collect();
        assert_eq!(upper, lower, "过滤必须大小写不敏感");
        assert_eq!(upper, vec!["file.export.pdf"]);

        // 空输入 = 前 12 条（已实现 2 条 + registry 前 10 条，顺序确定）。
        app.palette.set_query("");
        let first12: Vec<&str> = app.palette.results(app.lang).iter().map(|c| c.id).collect();
        assert_eq!(first12.len(), 12, "空输入必须正好 12 条");
        assert_eq!(
            &first12[..3],
            &["file.open", "file.export.pdf", "file.cmd00"],
            "前 3 条必须是已实现 2 条 + registry 首条"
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
            .selected_command(app.lang)
            .expect("file.open 必须在候选里");
        assert_eq!(open_cmd.id, "file.open");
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
            .selected_command(app.lang)
            .expect("file.cmd00 必须在候选里");
        assert_eq!(placeholder.id, "file.cmd00");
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
        assert_eq!(app.applied_theme, Some(ThemeKind::Light));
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
        assert_eq!(app.applied_theme, Some(ThemeKind::Dark));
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
        assert_eq!(app.applied_theme, Some(ThemeKind::Light));
        assert_eq!(
            ctx.global_style().visuals.panel_fill,
            Theme::light().tokens().bg_panel
        );
        let _ = std::fs::remove_file(&conf);
    }
}
