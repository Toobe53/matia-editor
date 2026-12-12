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
//! 不画**选区**（要 T-E4 的 `selection_rects`，下一波）；不做多窗口；不做 AI 面板；
//! 不做 RTL 界面排布（阿语文案已能切换，方向翻转属 M2）。
//!
//! # 光标（T-E5）
//!
//! 光标是**矢量叠层**（`crate::edit_view`），画在引擎纹理之上、纸张矩形之内，
//! 不进纹理、不进 PDF（编辑层规格 §4.2）。本轮插入点是只读展示：打开文档时放在
//! 第一个块的首字节；点击定位（`hit_test_doc`）与 IME/键盘移动在 T-E6 接。

use eframe::egui;
use matia_core::budget;
use matia_core::edit::doc_map::DocMap;
use matia_core::edit::{Caret, ViewMap};
use matia_core::layout::BlockId;
use matia_i18n::{t, Lang};
use matia_presenter::commands::{registry, GROUPS};

use crate::edit_view::{next_blink_wait_ms, CanvasMap};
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
    /// 文档 ↔ 块 ↔ 字节映射（`DocMap` 只依赖 `Tree`，打开/重建文档时刷新）
    doc_map: Option<DocMap>,
    /// 当前插入点（本轮只读展示：打开文档时置块 0 首字节；T-E6 接点击/IME）
    caret: Option<Caret>,
    /// 光标闪烁的相位起点：`None` = 用户还没交互过（光标常亮），
    /// `Some(t)` = 从 `t` 起按 530 ms 周期闪（规格 §4.2 / §8）。
    blink_started: Option<std::time::Instant>,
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
            doc_map: None,
            caret: None,
            blink_started: None,
        };
        app.reset_edit_state();
        app
    }

    /// 重建编辑层状态：`DocMap` + 初始插入点（光标叠层的输入）。
    ///
    /// 本轮（T-E5）只做"插入点 → 矩形 → 矢量叠层"，插入点固定在第一个块的首字节；
    /// 点击定位与键盘移动在 T-E6 接（spec §6.1）。
    ///
    /// `DocMap::build` 失败（MT-5001：内部规则漂移）时退化为"没有光标"：
    /// 不 panic、不阻塞已打开的文档——排版本身已经成功，只是编辑层这一帧不画。
    fn reset_edit_state(&mut self) {
        self.doc_map = DocMap::build(&self.engine.doc().tree).ok();
        self.caret = self
            .doc_map
            .as_ref()
            .and_then(|map| map.caret_at(BlockId(0), 0));
        // 映射随当帧 RasterImage 重建；旧页的映射不能拿来画新页。
        self.view_map = None;
        // 打开/重建文档后重新进入"常亮"相位（第一次交互后才开始闪）。
        self.blink_started = None;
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

            // 尺寸/页变了才重光栅化（窗口缩放、缩放滑杆、翻页都走这一条路径）
            if self.tex.is_none() || self.tex_key != (self.page, tw, th) {
                match self.engine.rasterize(self.page, tw, th) {
                    Ok(img) => {
                        self.last_ink = img.ink_pixels(16);
                        // 光标叠层的 L2→L3 映射必须来自当帧 `RasterImage`
                        // （规格 §1.2 的唯一构造入口；壳不许自己按 display 算一套）。
                        self.view_map = Some(ViewMap::from_raster(&img));
                        let rgba = img.to_rgba8();
                        let color = egui::ColorImage::from_rgba_unmultiplied(
                            [tw as usize, th as usize],
                            &rgba,
                        );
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

            let (rect, resp) = ui.allocate_exact_size(avail, egui::Sense::click_and_drag());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0.0, egui::Color32::from_gray(96));
            if let Some(tex) = self.tex.clone() {
                let size = egui::vec2(pw as f32 * display, ph as f32 * display);
                let center = rect.center() + self.pan;
                let page_rect = egui::Rect::from_center_size(center, size);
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

                // 光标叠层：矢量画在纹理之上、纸张矩形之内，不进纹理/不进 PDF（§4.2）。
                // 本轮只画光标；选区高亮等 T-E4 的 `selection_rects` 下一波做。
                if let (Some(vm), Some(map), Some(caret)) =
                    (self.view_map, self.doc_map.as_ref(), self.caret.as_ref())
                {
                    let canvas = CanvasMap {
                        page_rect,
                        canvas: (tw, th),
                    };
                    // 闪烁相位：用户第一次交互前**常亮**（打开文档第一眼就看得到；也让
                    // `--smoke-test` 的无头截图确定可见），首次交互后按 530 ms 周期闪。
                    // 交互判据用 egui 的原始事件表（无头自检永远为空 → 常亮）。
                    if self.blink_started.is_none() && ui.input(|i| !i.events.is_empty()) {
                        self.blink_started = Some(std::time::Instant::now());
                    }
                    let elapsed_ms = match self.blink_started {
                        Some(t0) => t0.elapsed().as_millis() as u64,
                        None => 0,
                    };
                    let frame = crate::edit_view::CaretFrame {
                        res: self.engine.res(),
                        map,
                        caret,
                        page: self.page,
                        vm,
                        canvas,
                        elapsed_ms,
                    };
                    let _ = crate::edit_view::draw_caret(&painter, &frame);
                    // 闪烁：到下一个相位翻转点再重绘。egui 空闲时不出帧，不排这一下
                    // 光标会停在当前相位不动（只在进入闪烁后需要）。
                    if self.blink_started.is_some() {
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(
                                next_blink_wait_ms(elapsed_ms),
                            ));
                    }
                }
            }

            // 滚轮翻页（§2.2 R3 的要求）；拖拽平移
            if resp.hovered() {
                let wheel = ui.input(|i| i.smooth_scroll_delta.y);
                if wheel < -1.0 {
                    self.next_page();
                } else if wheel > 1.0 {
                    self.prev_page();
                }
            }
            if resp.dragged() {
                self.pan += resp.drag_delta();
            }
            // 键盘翻页
            if ui.input(|i| {
                i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::PageDown)
            }) {
                self.next_page();
            }
            if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::PageUp))
            {
                self.prev_page();
            }
        });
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
}
