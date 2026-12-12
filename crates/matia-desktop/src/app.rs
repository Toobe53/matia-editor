// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 五个区域的最小可用界面（`docs/dev/product-boundary.md` §2.2 的 R1–R5）。
//!
//! | 区域 | 内容 | 数据来源 |
//! |---|---|---|
//! | R1 顶栏 | 文件/编辑/插入 菜单 + 打开/导出/缩放 | `matia_presenter::commands::registry()` + `matia_i18n::t` |
//! | R2 左栏 | 标题大纲，点击跳页 | `Tree.nodes`（`kind == "Heading"`）+ `LayoutResult.pages[].blocks[].id` |
//! | R3 画布 | 分页版面、滚轮翻页、拖拽平移、缩放重光栅化 | `matia_core::raster::Renderer` → RGBA8 → egui 纹理 |
//! | R4 右栏 | 纸张/页边距/字号/行距 | `PageSetup` + `LayoutEngine::validate_setup` |
//! | R5 底栏 | 页码/字形数/排版耗时/预算判定/字体 | `LayoutResult` + `budget::check(PAGE_LAYOUT, ms)` |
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

/// 窗口标题（`product-boundary.md` §2.1 只要求一个 `Matia`）。
pub(crate) const APP_TITLE: &str = "Matia";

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
    /// 命令面板是否展开
    show_palette: bool,
    /// R4 编辑态
    draft_ui: DraftUi,
    /// 一行提示（导出成功/失败、MT 错误码都在这里）
    note: Option<String>,
    /// 五个区域本轮是否都画到了
    regions_drawn: [bool; 5],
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
            show_palette: false,
            draft_ui,
            note: None,
            regions_drawn: [false; 5],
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

    /// 五个区域是否都画到了（`[R1, R2, R3, R4, R5]`）。
    pub(crate) fn regions_drawn(&self) -> [bool; 5] {
        self.regions_drawn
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
        self.regions_drawn = [false; 5];
        self.top_bar(ui);
        self.outline_panel(ui);
        self.props_panel(ui);
        self.status_bar(ui);
        self.canvas_panel(ui);
        self.open_window(ui);
    }

    // ---------------------------------------------------------------- R1

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("r1_toolbar").show_inside(ui, |ui| {
            self.regions_drawn[0] = true;
            ui.horizontal_wrapped(|ui| {
                for (group, label) in [("file", "文件"), ("edit", "编辑"), ("insert", "插入")]
                {
                    ui.menu_button(label, |ui| self.group_menu(ui, group));
                }
                ui.separator();
                if ui
                    .button(format!("📂 {}", t(self.lang, "file.open")))
                    .clicked()
                {
                    self.open_dialog = Some(self.engine.doc().path.clone());
                }
                if ui
                    .button(format!("📄 {}", t(self.lang, "file.export.pdf")))
                    .clicked()
                {
                    self.export_default();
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
                if ui
                    .selectable_label(self.show_palette, "命令面板")
                    .on_hover_text(t(self.lang, "view.command_palette"))
                    .clicked()
                {
                    self.show_palette = !self.show_palette;
                }
            });
            if self.show_palette {
                // 230 条命令的**证据**：标题全部来自 matia_i18n::t(lang, title_key)。
                // id 仍是占位（file.cmd00），点击无效 —— 需求 S-01，不在这里假装能用。
                ui.label(format!(
                    "命令表 {} 条（id 为占位 {}，S-01 未补规格；标题来自 matia_i18n::t）",
                    registry().len(),
                    registry().first().map(|c| c.id).unwrap_or("-")
                ));
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for cmd in registry() {
                            ui.label(format!("{}  ·  {}", cmd.id, t(self.lang, cmd.title_key)));
                        }
                    });
            }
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
                self.open_dialog = Some(self.engine.doc().path.clone());
            }
            if ui.button(t(self.lang, "file.export.pdf")).clicked() {
                self.export_default();
            }
        }
    }

    // ---------------------------------------------------------------- R2

    fn outline_panel(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("r2_outline")
            .resizable(true)
            .default_size(220.0)
            .show_inside(ui, |ui| {
                self.regions_drawn[1] = true;
                ui.heading("大纲");
                ui.separator();
                let items = self.engine.outline();
                if items.is_empty() {
                    ui.label("（本文档没有标题节点）");
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for item in &items {
                        let selected = item.page == self.page;
                        let label = format!("{}  ·  p{}", item.text, item.page + 1);
                        if ui.selectable_label(selected, label).clicked() {
                            self.goto_page(item.page);
                        }
                    }
                });
                ui.separator();
                ui.label(format!("标题 {} 条", items.len()));
            });
    }

    // ---------------------------------------------------------------- R4

    fn props_panel(&mut self, ui: &mut egui::Ui) {
        egui::Panel::right("r4_props")
            .resizable(true)
            .default_size(240.0)
            .show_inside(ui, |ui| {
                self.regions_drawn[3] = true;
                ui.heading("页面参数");
                ui.separator();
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
            });
    }

    // ---------------------------------------------------------------- R5

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("r5_status").show_inside(ui, |ui| {
            self.regions_drawn[4] = true;
            ui.horizontal_wrapped(|ui| {
                ui.label(self.status_text());
                if let Some(note) = self.note.clone() {
                    ui.separator();
                    ui.label(format!("· {note}"));
                }
            });
        });
    }

    // ---------------------------------------------------------------- R3

    fn canvas_panel(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show_inside(ui, |ui| {
            self.regions_drawn[2] = true;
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
            painter.rect_filled(rect, 0.0, egui::Color32::from_gray(96));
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
        let pos = egui::pos2(500.0, 400.0);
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
        let app = MatiaApp::new(engine, font.to_string_lossy().to_string());
        let ctx = egui::Context::default();
        MatiaApp::install_context(&ctx, app.engine().font_bytes());
        let painter = crate::headless::FramePainter::new();
        Some((app, ctx, painter))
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
}
