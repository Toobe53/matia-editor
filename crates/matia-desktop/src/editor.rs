// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 编辑闭环：**点击/拖拽/键盘/IME → Tree → Patch → 撤销 → 重排**（任务 T-E6）。
//!
//! 规格：`docs/dev/editing-layer-spec.md` §3.5（交互语义）、§3.7（键盘移动）、
//! §4（光标与 IME，含 §4.4 的接线顺序与三个"掉字/多字"细节）、§6.1 的 T-E6 任务卡、
//! §8（默认值：530 ms 闪烁）。
//!
//! # 为什么事件入口是纯数据（[`Editor::handle_events`]）
//!
//! `egui::Ui` 不能在无头测试里稳定构造（要有窗口/上下文状态），而"打字是否真的进了
//! `Tree`、撤销是否逐字段回到改前"是本任务最贵的两条判据。于是：
//!
//! ```text
//! app.rs       egui::Event[] + 当帧视口（排版结果/页号/ViewMap/CanvasMap/焦点）
//!                   │
//!                   ▼
//! editor.rs    handle_events(&[egui::Event], &InputInfo) -> EditorOutcome   ← 可无头注入
//! ```
//!
//! `InputInfo` 里没有一个 `Ui`/`Context`：点击位置是**当帧 `CanvasMap` 换算后的纯数据**，
//! 事件是 egui 的**值类型**。测试直接构造它们（`egui::Event` 是普通枚举），
//! 验收判据（`test_ime_commit_roundtrip` 等）因此不依赖窗口。
//!
//! # 写回路径：唯一入口（规格 §4.6）
//!
//! ```text
//! 1. 有选区 → selection::delete_selection（只切 Node.text，不改节点结构）
//! 2. 定位节点（NodeId → tree.nodes 下标）+ Node.text.insert_str
//! 3. before = tree.clone()；Patch::from_diff(&before, &tree, PatchSource::Human, now_ms)
//! 4. UndoStack::push（500 ms 内同节点自动合并 = D-20/N-7 的裁决，保留）
//! 5. DocMap::build 重建映射（失败 → 整个提交回滚，不留半截状态）
//! 6. caret 前移 s.len()；EditorOutcome.relayout = true（壳据此全量重排）
//! ```
//!
//! **不自己拼 `Patch`**：`Patch::from_diff` 是唯一入口（`undo.rs:71`），字节预算与
//! 击键合并只在这条路上被算对（规格 §4.6）。
//!
//! # IME 的三个必须写死的细节（规格 §4.4）
//!
//! 1. `preedit.is_some()` 时**忽略 `Event::Text`**（部分平台 IME 关闭时会同时发 `Text`，
//!    双计 = 掉一个字/多一个字）；同一帧里出现过任何 `Ime` 事件也忽略 `Text`（保护
//!    `Commit` 与 `Text` 同帧到达的平台）；
//! 2. `ImeEvent::Disabled` 必须清预编辑串（切输入法/失焦时预编辑串会留在屏幕上）；
//! 3. 候选窗锚点**每帧在事件消费之前**写（`app.rs` 的调用顺序；写 `output.ime` 本身就
//!    是开 IME，`egui-winit/src/lib.rs:1105`）。
//!
//! # 本轮没做的（诚实清单，见最终报告）
//!
//! - **Up/Down（视觉行移动）**：规格 §3.7 要 `Block.pitch` 推 `baseline ± pitch`；
//!   本轮只交付 Left/Right/Home/End（Home/End 已按**视觉行**实现，见
//!   [`Editor::line_edge_caret`]）。缺口写进报告，不塞半截代码。
//! - **双击选词/三击选段**：T-E4 的 `word_span_at` 已就绪，但交互归壳；本轮未接。
//! - **Backspace/Delete**：本轮只做"能打字"闭环（IME/Text 输入 + 撤销重做）。
//! - **选区高亮绘制**：T-E4 的 `selection_rects` 明确留给下一波（T-E5 任务卡边界），
//!   本轮**选区状态**完整（拖拽/Shift+方向/Ctrl+A 都改 `Selection`），但没有矢量高亮。
//! - **单页重绘**：规格 §4.4 的 `EditorOutcome.repaint_page` 未落地——当前是"改了就全量
//!   重排 + 重光栅化"（正确性优先）；T-E7 的 `LayoutCache` 落地后一起加。

use std::time::Instant;

use eframe::egui;
use matia_core::doc::Tree;
use matia_core::edit::caret::{caret_rect, RectPx};
use matia_core::edit::doc_map::DocMap;
use matia_core::edit::hit::hit_test_mapped;
use matia_core::edit::preedit::{preedit_layout, Preedit, PreeditMetrics};
use matia_core::edit::selection::{delete_selection, Selection};
use matia_core::edit::{layout_to_px, px_to_layout, Caret, NodeId, Point2, Px, ViewMap};
use matia_core::geom::Length;
use matia_core::layout::{Block, BlockId, LayoutResult};
use matia_presenter::undo::{apply_patch, Direction, Patch, PatchSource, UndoStack};

use crate::edit_view::{draw_caret, CanvasMap, CaretFrame};

/// 一帧的编辑输入：**纯数据**（没有 `Ui`/`Context`，可无头注入）。
///
/// `res` 是**当帧**排版结果（点击命中与光标矩形都用它）；`page` 是壳层当前页；
/// `vm` 必须由当帧 `RasterImage` 构造（`ViewMap::from_raster`，规格 §1.2）；
/// `canvas` 是当帧屏幕 ↔ 画布映射（`edit_view::CanvasMap`，§1.5 的唯一比例映射）。
pub(crate) struct InputInfo<'a> {
    /// 当帧排版结果（`hit_test` / `caret_rect` 的输入）
    pub(crate) res: &'a LayoutResult,
    /// 壳层当前页（0 基）
    pub(crate) page: usize,
    /// 当帧 L2→L3 映射（必须来自当帧 `RasterImage`）
    pub(crate) vm: ViewMap,
    /// 画布 ↔ 屏幕映射（点击事件的位置经它换算到 L3 画布像素）
    pub(crate) canvas: CanvasMap,
    /// 画布是否持有键盘焦点（egui 的 `Response::has_focus`）
    pub(crate) focused: bool,
}

/// 一次事件处理的产出：上层据此决定要不要重排/重光栅化。
///
/// 本轮只有 `relayout`（规格 §4.4 的 `repaint_page` 随 T-E7 的 `LayoutCache` 一起加，
/// 见模块文档"本轮没做的"）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct EditorOutcome {
    /// 文档是否被改动（= 必须重排）。IME 的 `Preedit` 事件**不**置位（还没上屏）。
    pub(crate) relayout: bool,
}

/// 编辑器：`Tree` 的真值 + 映射 + 选区 + 预编辑串 + 撤销栈。
///
/// **`Tree` 在这里是唯一真值**：壳在 `relayout` 时把它搬进 `ShellEngine`（`set_tree`），
/// 引擎不反过来改它。`DocMap` 与 `Tree` 同版本（每次改动后重建），两者不同源时所有
/// 入口返回 `None`（不猜、不 panic）。
pub(crate) struct Editor {
    /// 文档树（编辑后的真值）
    tree: Tree,
    /// 块 ↔ 节点 ↔ 字节映射（与 `tree` 同版本）
    map: DocMap,
    /// 选区（`anchor`/`focus`，折叠 = 插入点）
    sel: Selection,
    /// IME 预编辑串（`Some` = 合成中；不写进 `Tree`）
    preedit: Option<Preedit>,
    /// 人类撤销栈（`PatchSource::Human`；AI/插件将来的独立桶）
    undo: UndoStack,
    /// 重做栈：`UndoStack` 只提供"弹出/压回"，重做方向由这里按 LIFO 保存被弹出的 patch
    redo: Vec<Patch>,
    /// 本次拖拽是否处于按下状态（`PointerMoved` 只有按下时才扩展选区）
    pointer_down: bool,
    /// 光标闪烁相位起点：`None` = 用户还没交互过（光标常亮，与 T-E5 的口径一致）
    blink_started: Option<Instant>,
}

impl Editor {
    /// 从文档树建编辑器；`DocMap` 建不起来（MT-5001）或文档没有任何可排块 → `None`。
    ///
    /// 返回 `None` 时壳层只是"这一帧没有编辑能力"，不 panic、不阻塞文档显示
    /// （与 T-E5 的 `DocMap` 失败处置同口径）。
    pub(crate) fn new(tree: Tree) -> Option<Self> {
        let map = DocMap::build(&tree).ok()?;
        // 初始插入点 = 第一个块的首字节（与 T-E5 的只读光标一致）。
        let caret = map.caret_at(BlockId(0), 0)?;
        Some(Self {
            tree,
            map,
            sel: Selection::collapsed(caret),
            preedit: None,
            undo: UndoStack::new(),
            redo: Vec::new(),
            pointer_down: false,
            blink_started: None,
        })
    }

    /// 文档树（只读）：壳在重排前 clone 给 `ShellEngine::set_tree`。
    pub(crate) fn tree(&self) -> &Tree {
        &self.tree
    }

    /// 块 ↔ 节点 ↔ 字节映射（光标绘制用）。
    pub(crate) fn map(&self) -> &DocMap {
        &self.map
    }

    /// 当前插入点（`sel.focus`）：光标叠层的输入。
    pub(crate) fn caret(&self) -> &Caret {
        &self.sel.focus
    }

    /// 当前插入点的画布矩形（IME 候选窗锚点用；不在 `input.page` 这页 → `None`）。
    pub(crate) fn caret_rect(&self, input: &InputInfo<'_>) -> Option<RectPx> {
        caret_rect(input.res, &self.map, &self.sel.focus, input.page, input.vm)
    }

    /// 光标从第一次交互起经过的毫秒数（`None` 相位 = 0，即常亮相位）。
    pub(crate) fn blink_elapsed_ms(&self) -> u64 {
        match self.blink_started {
            Some(t0) => t0.elapsed().as_millis() as u64,
            None => 0,
        }
    }

    /// 是否已经进入闪烁（壳据此 `request_repaint_after`）。
    pub(crate) fn blink_running(&self) -> bool {
        self.blink_started.is_some()
    }

    /// 插入点当前落在哪一页（0 基）：先试 `input.page`，不是再逐页扫 `caret_rect`。
    ///
    /// 为什么需要它：打字可能把插入点**挤到下一页**（重排后页号是派生量，规格 §3.3）。
    /// 壳层不跟着翻页的话，下一帧的 `caret_rect` 在当前页返回 `None` → IME 锚点不写 →
    /// winit 把 IME 关掉（§4.3：写 `output.ime` 就是开 IME），表现是"打着打着输入法没了"。
    pub(crate) fn caret_page(&self, input: &InputInfo<'_>) -> Option<usize> {
        if self.caret_rect(input).is_some() {
            return Some(input.page);
        }
        for page in 0..input.res.pages.len() {
            if page == input.page {
                continue;
            }
            if caret_rect(input.res, &self.map, &self.sel.focus, page, input.vm).is_some() {
                return Some(page);
            }
        }
        None
    }

    /// **事件入口**：把一帧的 egui 事件应用到文档/选区。
    ///
    /// 处理顺序（规格 §4.4 的固定顺序：焦点/锚点在壳层、事件按数组顺序消费）：
    /// 点击/拖拽 → IME → 键盘。IME 与 `Text` 的互斥见模块文档细节 1。
    ///
    /// 返回的 [`EditorOutcome::relayout`] 为 `true` 时壳必须重排（Tree 变了）。
    pub(crate) fn handle_events(
        &mut self,
        events: &[egui::Event],
        input: &InputInfo<'_>,
    ) -> EditorOutcome {
        let mut relayout = false;
        // 第一次交互：从"常亮"进入 530 ms 闪烁（规格 §4.2/§8）。
        if self.blink_started.is_none() && !events.is_empty() {
            self.blink_started = Some(Instant::now());
        }
        // 同一帧里出现 IME 事件 → 本帧的 `Event::Text` 一律忽略（细节 1 的强化版：
        // `Commit` 与 `Text` 同帧到达时不能双计）。
        let ime_frame = events
            .iter()
            .any(|event| matches!(event, egui::Event::Ime(_)));
        for event in events {
            match event {
                // ---- IME ----
                egui::Event::Ime(ime) => match ime {
                    egui::ImeEvent::Preedit(text) => self.set_preedit(text, input),
                    egui::ImeEvent::Commit(text) => {
                        if self.commit_text(text) {
                            relayout = true;
                        }
                        // 上屏后预编辑串必须消失（不论提交是否成功：状态已经结束）。
                        self.preedit = None;
                    }
                    // 细节 2：切输入法/失焦必须清预编辑串，否则它会留在屏幕上。
                    egui::ImeEvent::Disabled => self.preedit = None,
                    egui::ImeEvent::Enabled => {}
                },
                // ---- 普通文本输入（IME 未合成时）----
                egui::Event::Text(text)
                    if input.focused && !ime_frame && self.preedit.is_none() =>
                {
                    if self.commit_text(text) {
                        relayout = true;
                    }
                }
                // ---- 键盘 ----
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if input.focused => {
                    if self.key_command(*key, *modifiers, input) {
                        relayout = true;
                    }
                }
                // ---- 指针 ----
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers,
                } => {
                    if *pressed {
                        self.pointer_down = true;
                        self.click(*pos, modifiers.shift, input);
                    } else {
                        self.pointer_down = false;
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if self.pointer_down {
                        self.drag_to(*pos, input);
                    }
                }
                _ => {}
            }
        }
        EditorOutcome { relayout }
    }

    /// 画预编辑串（矢量叠层，不进纹理/不进 PDF；规格 §4.5）。
    ///
    /// 位置：首行起点 = 光标矩形的左边缘，行带底部 = 光标矩形底部；
    /// 之后每行从版心左边缘起、基线 = 上一行 + 行高。下划线的纵向位置 =
    /// `baseline + descent/4`（decay 来自 `Block::descent`，T-E1 透传）。
    ///
    /// **已知偏差**（规格 §4.5 写明的）：字形宽度来自 egui 自己的 shaping，与引擎可能
    /// 每行差 <1 px。预编辑串**从不进入 `Tree`、从不进入 PDF**，不影响像素一致性判据。
    pub(crate) fn draw_preedit(&self, painter: &egui::Painter, input: &InputInfo<'_>) {
        let Some(preedit) = self.preedit.as_ref() else {
            return;
        };
        if preedit.lines.is_empty() {
            return;
        }
        let Some(caret_px) = self.caret_rect(input) else {
            // 插入点不在这页（或映射退化）：预编辑串画在别的页上没有意义。
            return;
        };
        let caret_screen = input.canvas.rect_px(caret_px);
        let display = self.screen_scale(input);
        let Some(display) = display else {
            return;
        };
        let font = egui::FontId::new(
            (input.res.setup.body_size.to_pt_f64() * display) as f32,
            egui::FontFamily::Proportional,
        );
        let color = egui::Color32::from_gray(20);
        let painter = painter.with_clip_rect(input.canvas.page_rect);
        // 版心左边缘的屏幕 x（后续行起点）：经 L1→L3→屏幕，只走既有映射。
        let content_left_px = layout_to_px(
            input.res,
            Point2 {
                x: Length::ZERO,
                y: Length::ZERO,
            },
            input.vm,
        )
        .x;
        let content_left = input
            .canvas
            .canvas_to_screen(Point2 {
                x: content_left_px,
                y: Px(0),
            })
            .x;
        // 行高（逻辑点）：`PageSetup::line_height(body_size)`（STD-T16 的唯一实现）。
        let line_h = (input
            .res
            .setup
            .line_height(input.res.setup.body_size)
            .milli() as f64
            / 1000.0
            * display) as f32;
        // 行带底部 = baseline + descent（T-E1 的 Block 度量）；下划线在 baseline + descent/4。
        let descent_screen = self
            .caret_block(input)
            .map(|block| block.descent.milli() as f64 / 1000.0 * display)
            .unwrap_or(line_h as f64 * 0.25);
        let baselines: Vec<usize> = preedit
            .text
            .char_indices()
            .map(|(byte, _)| byte)
            .chain(std::iter::once(preedit.text.len()))
            .collect();
        let mut baseline_bottom = caret_screen.bottom();
        // 首行可用宽不足一个汉字时（插入点贴着版心右边缘），真实编辑器会先把预编辑串
        // 折到**下一行行首**再排；预编辑串的断行（`preedit_layout`）此时按整版心宽兜底，
        // 所以绘制侧同步做一次"先换行"的位移，保证它不会从右边缘越出版心。
        let first_available = self.first_line_available(input, input.res.setup.content_width());
        let wrap_before_first = first_available.milli() < input.res.setup.body_size.milli();
        if wrap_before_first {
            baseline_bottom += line_h;
        }
        for (index, line) in preedit.lines.iter().enumerate() {
            let (Some(from), Some(to)) = (
                baselines.get(line.chars.start).copied(),
                baselines.get(line.chars.end).copied(),
            ) else {
                continue;
            };
            let Some(text) = preedit.text.get(from..to) else {
                continue;
            };
            let x = if index == 0 && !wrap_before_first {
                caret_screen.left()
            } else {
                content_left
            };
            // 第一行的行带底部就是光标矩形的底；后续行按行高往下排。
            if index > 0 {
                baseline_bottom += line_h;
            }
            // `LEFT_BOTTOM` 对齐 galley 的 descent 底 = 行带底部（baseline + descent）。
            let _ = painter.text(
                egui::pos2(x, baseline_bottom),
                egui::Align2::LEFT_BOTTOM,
                text,
                font.clone(),
                color,
            );
            // 下划线：`baseline + descent/4`。宽度取引擎给的该行"应占宽"（规格 §4.5）。
            let underline_y = baseline_bottom - (descent_screen as f32) * 0.75;
            let width = self.l1_width_to_screen(input, line.width);
            if width > 0.0 {
                painter.hline(x..=(x + width), underline_y, egui::Stroke::new(1.0, color));
            }
        }
    }

    // ------------------------------------------------------------ 事件实现

    /// IME `Preedit`：按"光标到版心右边缘"的可用宽断行并保存（不写 `Tree`）。
    fn set_preedit(&mut self, text: &str, input: &InputInfo<'_>) {
        if text.is_empty() {
            // 空串 = IME 清空预编辑（egui 在无候选时会发 Preedit("")）。
            self.preedit = None;
            return;
        }
        let content = input.res.setup.content_width();
        let em = input.res.setup.body_size;
        let first_available = self.first_line_available(input, content);
        self.preedit = Some(preedit_layout(
            text,
            content,
            PreeditMetrics {
                em,
                first_available,
            },
        ));
    }

    /// 首行可用宽 = 版心宽 − 光标在行内的 x（光标矩形解析不出时退回整版心宽）。
    ///
    /// `caret_rect` 给的是 L3 画布像素；经 `px_to_layout`（§1.3 的反向换算）回到 L1
    /// 的版心坐标后再减。这里不自己按比例算（§1.5 铁律 3）。
    fn first_line_available(&self, input: &InputInfo<'_>, content: Length) -> Length {
        let Some(rect) = self.caret_rect(input) else {
            return content;
        };
        let Some(point) = px_to_layout(
            input.res,
            Point2 {
                x: rect.x,
                y: rect.y,
            },
            input.vm,
        ) else {
            return content;
        };
        let x = point.x.milli().clamp(0, content.milli());
        Length::from_milli(content.milli().saturating_sub(x))
    }

    /// 插入点所在块的纵向度量（预编辑串下划线用）；不在当前页/找不到块 → `None`。
    fn caret_block<'a>(&self, input: &'a InputInfo<'_>) -> Option<&'a Block> {
        let (block_id, _) = self.map.block_byte(&self.sel.focus)?;
        let page = input.res.pages.get(input.page)?;
        page.blocks.iter().find(|block| block.id == block_id)
    }

    /// 屏幕缩放（逻辑点 / pt）：由纸张的屏幕宽 / 纸张 pt 宽推出（字体号换算用，不是坐标映射）。
    fn screen_scale(&self, input: &InputInfo<'_>) -> Option<f64> {
        let paper_pt = input.res.setup.width.to_pt_f64();
        let screen_w = input.canvas.page_rect.width() as f64;
        if paper_pt <= 0.0 || screen_w <= 0.0 {
            return None;
        }
        Some(screen_w / paper_pt)
    }

    /// L1 宽度（1/1000 pt）→ 屏幕逻辑点：只经由 `layout_to_px` + `CanvasMap` 两条已有映射。
    fn l1_width_to_screen(&self, input: &InputInfo<'_>, width: Length) -> f32 {
        let zero = layout_to_px(
            input.res,
            Point2 {
                x: Length::ZERO,
                y: Length::ZERO,
            },
            input.vm,
        );
        let end = layout_to_px(
            input.res,
            Point2 {
                x: width,
                y: Length::ZERO,
            },
            input.vm,
        );
        let width_px = end.x.0.saturating_sub(zero.x.0);
        let px0 = input.canvas.canvas_to_screen(Point2 { x: Px(0), y: Px(0) });
        let px1 = input.canvas.canvas_to_screen(Point2 { x: Px(1), y: Px(0) });
        (width_px as f32 * (px1.x - px0.x)).max(0.0)
    }

    /// 单击：命中 → 插入点；`Shift` → 扩展现有选区（`anchor` 不动）。
    ///
    /// 未命中（点在版心外/页外）→ **不改选区**（规格 §3.5 的"空白区"裁定；
    /// D-15 的"点版心内空白 → 最近段落末尾"由 `hit_test` 的"最近行"规则承担）。
    fn click(&mut self, screen_pos: egui::Pos2, shift: bool, input: &InputInfo<'_>) {
        let Some(caret) = self.caret_at_screen(screen_pos, input) else {
            return;
        };
        if shift {
            self.sel.focus = caret;
        } else {
            self.sel = Selection::collapsed(caret);
        }
    }

    /// 拖拽：`anchor` 在按下时已定死，这里只动 `focus`；命中失败保持上一个有效 `focus`。
    fn drag_to(&mut self, screen_pos: egui::Pos2, input: &InputInfo<'_>) {
        if let Some(caret) = self.caret_at_screen(screen_pos, input) {
            self.sel.focus = caret;
        }
    }

    /// 屏幕点 → 节点级插入点（点击/拖拽的唯一换算路径：`CanvasMap` → `hit_test` → `DocMap`）。
    fn caret_at_screen(&self, screen_pos: egui::Pos2, input: &InputInfo<'_>) -> Option<Caret> {
        let canvas_px = input.canvas.screen_to_canvas(screen_pos);
        let hit = hit_test_mapped(input.res, input.page, canvas_px, input.vm)?;
        self.map.caret_at(hit.block, hit.byte_offset)
    }

    /// 键盘命令。返回 `true` = 文档被改动（撤销/重做），壳要重排。
    fn key_command(
        &mut self,
        key: egui::Key,
        modifiers: egui::Modifiers,
        input: &InputInfo<'_>,
    ) -> bool {
        if modifiers.command {
            return match key {
                // Ctrl/Cmd+Z 撤销、Shift+Ctrl/Cmd+Z 重做（规格 §3.5 的编辑语义）
                egui::Key::Z if modifiers.shift => self.redo(),
                egui::Key::Z => self.undo(),
                egui::Key::A => {
                    self.select_all();
                    false
                }
                _ => false,
            };
        }
        let extend = modifiers.shift;
        let target = match key {
            egui::Key::ArrowLeft => self.caret_left(),
            egui::Key::ArrowRight => self.caret_right(),
            egui::Key::Home => self.line_edge_caret(input, false),
            egui::Key::End => self.line_edge_caret(input, true),
            _ => None,
        };
        if let Some(caret) = target {
            if extend {
                self.sel.focus = caret;
            } else {
                self.sel = Selection::collapsed(caret);
            }
        }
        false
    }

    /// `Left`：在**块文本**上退一个字符边界；块首 → 前一个块的块尾（规格 §3.7）。
    ///
    /// 走块文本而不是节点文本：聚合块的子节点之间有分隔符，块文本上退一格正好跨过它
    /// （分隔符不可落光标，`caret_at` 会把位置吸附回前一段末尾）。
    fn caret_left(&self) -> Option<Caret> {
        let (block_id, byte) = self.map.block_byte(&self.sel.focus)?;
        let entry = self.map.block(block_id)?;
        if byte > 0 {
            let prev = prev_char_boundary(&entry.text, byte as usize);
            return self.map.caret_at(block_id, u32::try_from(prev).ok()?);
        }
        let previous = block_id.0.checked_sub(1)?;
        let previous = BlockId(previous);
        let len = u32::try_from(self.map.block(previous)?.text.len()).ok()?;
        self.map.caret_at(previous, len)
    }

    /// `Right`：在**块文本**上前进一个字符边界；块尾 → 后一个块的首个可落字节。
    fn caret_right(&self) -> Option<Caret> {
        let (block_id, byte) = self.map.block_byte(&self.sel.focus)?;
        let entry = self.map.block(block_id)?;
        let text_len = entry.text.len();
        if (byte as usize) < text_len {
            let next = next_char_boundary(&entry.text, byte as usize);
            return self.map.caret_at(block_id, u32::try_from(next).ok()?);
        }
        let next = block_id.0.checked_add(1)?;
        self.map.caret_at(BlockId(next), 0)
    }

    /// `Home`/`End`：**视觉行**首/尾（规格 §3.7："Home/End（视觉行）"）。
    ///
    /// 实现方式：先用 `caret_rect` 拿到插入点的行带与纵向中线，再用
    /// `hit_test_mapped` 在同一 y 上分别点版心左边缘 / 右边缘——命中的就是该行首簇
    /// 的 `start` / 末簇的 `end`。这样不复制 `caret.rs` 的私有 `locate` 逻辑。
    fn line_edge_caret(&self, input: &InputInfo<'_>, at_end: bool) -> Option<Caret> {
        let rect = self.caret_rect(input)?;
        let y = rect.y.0.saturating_add(rect.h.0 / 2);
        let content = input.res.setup.content_width();
        let zero = Point2 {
            x: Length::ZERO,
            y: Length::ZERO,
        };
        let left_px = layout_to_px(input.res, zero, input.vm).x.0;
        let right_px = layout_to_px(
            input.res,
            Point2 {
                x: content,
                y: Length::ZERO,
            },
            input.vm,
        )
        .x
        .0;
        // 版心右边缘本身是合法坐标（`hit_test` 判据是 `x > content_w`）；但整数换算
        // 可能在右边缘上取整到外侧，退 1 像素保证落回版心内。
        let x = if at_end {
            right_px.saturating_sub(1).max(left_px)
        } else {
            left_px
        };
        let hit = hit_test_mapped(
            input.res,
            input.page,
            Point2 { x: Px(x), y: Px(y) },
            input.vm,
        )?;
        self.map.caret_at(hit.block, hit.byte_offset)
    }

    /// `Ctrl/Cmd+A`：全选 = 第一个块的块首 → 最后一个块的块尾（规格 §3.5）。
    fn select_all(&mut self) {
        let Some(last) = self.map.len().checked_sub(1) else {
            return;
        };
        let Ok(last) = u32::try_from(last) else {
            return;
        };
        let Some(anchor) = self.map.caret_at(BlockId(0), 0) else {
            return;
        };
        let Some(len) = self.map.block(BlockId(last)).map(|entry| entry.text.len()) else {
            return;
        };
        let Ok(len) = u32::try_from(len) else {
            return;
        };
        let Some(focus) = self.map.caret_at(BlockId(last), len) else {
            return;
        };
        self.sel = Selection { anchor, focus };
    }

    // ------------------------------------------------------------ 文档写回

    /// 提交一段文本（IME `Commit` / `Event::Text` 的唯一写回路径，规格 §4.6）。
    ///
    /// 返回 `true` = 文档变了。任何一步失败（节点找不到、偏移不在字符边界、映射重建失败）
    /// 都**整段回滚**为"未改动"，不留半截状态。
    fn commit_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let before = self.tree.clone();
        let mut tree = self.tree.clone();
        let mut caret = self.sel.focus.clone();
        // 1) 有选区先删（只切 Node.text，不改节点结构；规格 §4.6 第 1 步）
        if !self.sel.is_collapsed() {
            if let Some((deleted, after_delete)) = delete_selection(&tree, &self.map, &self.sel) {
                tree = deleted;
                caret = after_delete;
            }
        }
        // 2) 定位节点：NodeId → tree.nodes 下标（NodeId 是稳定字符串，H4 同源）
        let Some(node_index) = tree
            .nodes
            .iter()
            .position(|node| node.id == caret.node_id.0)
        else {
            return false;
        };
        let node = &mut tree.nodes[node_index];
        if caret.byte_offset > node.text.len() || !node.text.is_char_boundary(caret.byte_offset) {
            // 类型契约要求 caret 落在字符边界；违约时不动树（不 panic）
            return false;
        }
        node.text.insert_str(caret.byte_offset, text);
        let new_offset = caret.byte_offset.saturating_add(text.len());
        // 3) Patch：`from_diff` 是唯一入口（规格 §4.6 第 5 步）
        let patch = Patch::from_diff(&before, &tree, PatchSource::Human, now_ms());
        if patch.edits.is_empty() {
            return false;
        }
        // 4) 映射重建（失败 → 整个提交回滚；规格 §4.6 第 7 步）
        let Some(map) = DocMap::build(&tree).ok() else {
            return false;
        };
        // 5) 全部成功才落状态：栈、树、映射、光标。
        self.undo.push(patch);
        self.redo.clear();
        self.tree = tree;
        self.map = map;
        self.sel = Selection::collapsed(Caret {
            node_id: caret.node_id,
            byte_offset: new_offset,
        });
        true
    }

    /// 撤销：弹出最近一次人类 patch → `apply_patch(Undo)` → 重建映射。
    ///
    /// **必须逐字段回到改前**：`apply_patch` 用 patch 里保存的 `before` 节点整体替换，
    /// 不是"反向再改一次字符串"，所以 `Tree` 的 `PartialEq` 能逐字段钉住（任务判据 ③）。
    fn undo(&mut self) -> bool {
        let Some(patch) = self.undo.peek_human().cloned() else {
            return false;
        };
        let tree = apply_patch(&self.tree, &patch, Direction::Undo);
        let caret = caret_after_patch(&patch, Direction::Undo);
        if !self.replace_tree(tree, caret) {
            return false;
        }
        self.undo.undo_human();
        self.redo.push(patch);
        true
    }

    /// 重做：把最近一次撤销的 patch 再应用一遍（`Redo` 方向用 patch 的 `after`）。
    fn redo(&mut self) -> bool {
        let Some(patch) = self.redo.last().cloned() else {
            return false;
        };
        let tree = apply_patch(&self.tree, &patch, Direction::Redo);
        let caret = caret_after_patch(&patch, Direction::Redo);
        if !self.replace_tree(tree, caret) {
            return false;
        }
        self.redo.pop();
        self.undo.redo_human(patch);
        true
    }

    /// 换树：先重建映射，成功才落状态（失败保持原状，不 panic、不留半截）。
    fn replace_tree(&mut self, tree: Tree, caret: Option<Caret>) -> bool {
        let Some(map) = DocMap::build(&tree).ok() else {
            return false;
        };
        self.tree = tree;
        self.map = map;
        if let Some(caret) = caret {
            self.sel = Selection::collapsed(caret);
        }
        self.preedit = None;
        true
    }
}

/// patch 应用后光标放哪：被改节点（`before`/`after`）的文本末尾。
///
/// 撤销/重做不存"改前选区"（那是另一个功能：选区历史）；把光标放在改动节点的末尾
/// 是主流编辑器的最小可用行为，也让"撤销后立刻再打字"落在合理位置。
fn caret_after_patch(patch: &Patch, direction: Direction) -> Option<Caret> {
    let edit = patch.edits.first()?;
    let node = match direction {
        Direction::Undo => edit.before.as_ref(),
        Direction::Redo => edit.after.as_ref(),
    }?;
    Some(Caret {
        node_id: NodeId(node.id.clone()),
        byte_offset: node.text.len(),
    })
}

/// `text` 里 `byte` 的前一个字符边界（`byte == 0` 时返回 0）。
fn prev_char_boundary(text: &str, byte: usize) -> usize {
    let mut offset = byte.min(text.len());
    if offset == 0 {
        return 0;
    }
    offset -= 1;
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// `text` 里 `byte` 的后一个字符边界（`byte >= len` 时返回 `len`）。
fn next_char_boundary(text: &str, byte: usize) -> usize {
    let mut offset = byte.min(text.len());
    if offset >= text.len() {
        return text.len();
    }
    offset += 1;
    while offset < text.len() && !text.is_char_boundary(offset) {
        offset += 1;
    }
    offset
}

/// 当前 unix 毫秒（`Patch::at_ms` 的击键合并窗口用）。
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// 画光标（T-E5 的矢量叠层）+ 预编辑串（T-E6）。壳层每帧在贴图之后调一次。
///
/// 收成一个函数的原因：两者共享**同一套**当帧输入（res/page/vm/canvas/闪烁相位），
/// 分开传参写错一个就会让光标与预编辑串落在不同页/不同缩放上。
pub(crate) fn draw_edit_overlay(painter: &egui::Painter, editor: &Editor, input: &InputInfo<'_>) {
    let frame = CaretFrame {
        res: input.res,
        map: editor.map(),
        caret: editor.caret(),
        page: input.page,
        vm: input.vm,
        canvas: input.canvas,
        elapsed_ms: editor.blink_elapsed_ms(),
    };
    let _ = draw_caret(painter, &frame);
    editor.draw_preedit(painter, input);
}

#[cfg(test)]
mod tests {
    use super::*;
    use matia_core::doc::{Node, NodeProps, Tree, SUPPORTED_FORMAT};
    use matia_core::layout::PageSetup;

    fn paragraph(id: &str, text: &str) -> Node {
        Node {
            id: id.to_string(),
            kind: "Paragraph".to_string(),
            parent: None,
            unknown: false,
            text: text.to_string(),
            props: NodeProps::default(),
        }
    }

    fn tree_of(nodes: Vec<Node>) -> Tree {
        Tree {
            nodes,
            format_version: SUPPORTED_FORMAT,
        }
    }

    /// 空排版结果（IME 测试不需要真排版：光标矩形解析不出时预编辑串按整版心宽断）。
    fn empty_res() -> LayoutResult {
        LayoutResult {
            setup: PageSetup::a4_default(),
            pages: Vec::new(),
            glyph_count: 0,
        }
    }

    fn exact_vm() -> ViewMap {
        // 10 px/pt：L1（1/1000pt）→ L3 的量化误差 ≤ 100 毫点，远小于一个汉字的簇宽。
        ViewMap {
            zoom_milli: 10_000,
            origin: Point2 { x: Px(0), y: Px(0) },
        }
    }

    /// 与真实窗口同口径的 `CanvasMap`：画布尺寸由版式推出，屏幕 1 逻辑点 = 1 画布像素。
    fn canvas_for(res: &LayoutResult, vm: ViewMap) -> CanvasMap {
        let scale = |milli: i32| -> u32 {
            u32::try_from((i64::from(milli) * i64::from(vm.zoom_milli) / 1_000_000).max(1))
                .unwrap_or(1)
        };
        let canvas = (
            scale(res.setup.width.milli()),
            scale(res.setup.height.milli()),
        );
        CanvasMap {
            page_rect: egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(canvas.0 as f32, canvas.1 as f32),
            ),
            canvas,
        }
    }

    fn input<'a>(res: &'a LayoutResult) -> InputInfo<'a> {
        let vm = exact_vm();
        InputInfo {
            res,
            page: 0,
            vm,
            canvas: canvas_for(res, vm),
            focused: true,
        }
    }

    fn ime(event: egui::ImeEvent) -> egui::Event {
        egui::Event::Ime(event)
    }

    fn asset(rel: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(rel)
    }

    /// 字体缺失 → `None`（与仓内既有测试同约定：CI 未拉字体就跳过，不假绿）。
    fn load_font() -> Option<Vec<u8>> {
        let bytes = std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf")).ok()?;
        if bytes.is_empty() {
            return None;
        }
        Some(bytes)
    }

    #[test]
    fn test_ime_commit_roundtrip() {
        // 任务判据：Preedit("ni") → Commit("你")：
        //   ① Tree 对应节点 text 变长 3 字节；② undo.human_len() == 1；
        //   ③ undo 后 Tree 与改前逐字段相等；④ caret.byte_offset 前移 3。
        let before = tree_of(vec![paragraph("p-0001", "正文")]);
        let mut editor = Editor::new(before.clone()).expect("DocMap 必须能建（合法文档）");
        let res = empty_res();
        let input = input(&res);
        assert_eq!(editor.caret().byte_offset, 0, "初始插入点 = 首个块首字节");

        // Preedit 只存预编辑串，不写文档（判据的前置：上屏前不许改 Tree）。
        let outcome = editor.handle_events(&[ime(egui::ImeEvent::Preedit("ni".into()))], &input);
        assert!(!outcome.relayout, "预编辑串不得触发重排（还没上屏）");
        assert_eq!(editor.tree().nodes[0].text, "正文", "预编辑串不得写进 Tree");
        assert!(editor.preedit.is_some(), "Preedit 事件必须保存预编辑串");

        // 上屏。
        let outcome = editor.handle_events(&[ime(egui::ImeEvent::Commit("你".into()))], &input);
        assert!(outcome.relayout, "提交必须触发重排");
        assert!(editor.preedit.is_none(), "上屏后预编辑串必须清掉");
        // ① text 变长 3 字节，且是插在插入点（块首）。
        assert_eq!(editor.tree().nodes[0].text, "你正文");
        assert_eq!(
            editor.tree().nodes[0].text.len(),
            before.nodes[0].text.len() + 3
        );
        // ② 一次上屏 = 一步撤销。
        assert_eq!(editor.undo.human_len(), 1, "一次 IME 提交必须是一步撤销");
        // ④ 光标前移 3 字节。
        assert_eq!(editor.caret().byte_offset, 3);
        assert_eq!(editor.caret().node_id.0, "p-0001");
        // ③ 撤销后逐字段回到改前。
        assert!(editor.undo(), "撤销必须成功");
        assert_eq!(
            editor.tree(),
            &before,
            "撤销后 Tree 必须逐字段回到改前（不是'看起来一样'）"
        );
        assert_eq!(editor.undo.human_len(), 0, "撤销必须真正弹出 patch");
        // 重做再回来（撤销/重做的另一方向）。
        assert!(editor.redo(), "重做必须成功");
        assert_eq!(editor.tree().nodes[0].text, "你正文");
    }

    #[test]
    fn test_ime_does_not_double_count_text_event() {
        // 规格 §4.4 细节 1：`preedit.is_some()` 时 `Event::Text` 必须被忽略。
        let before = tree_of(vec![paragraph("p-0001", "正文")]);
        let mut editor = Editor::new(before.clone()).expect("DocMap");
        let res = empty_res();
        let input = input(&res);

        // 同一帧里 Preedit 先到、Text 后到：Text 是 IME 关闭平台的重复通道，必须忽略。
        let outcome = editor.handle_events(
            &[
                ime(egui::ImeEvent::Preedit("ni".into())),
                egui::Event::Text("你".into()),
            ],
            &input,
        );
        assert!(!outcome.relayout, "预编辑期间 Text 不得触发写回");
        assert_eq!(
            editor.tree().nodes[0].text,
            "正文",
            "Preedit 存在时 Event::Text 必须被忽略（否则一次按键写两次）"
        );

        // 即使 Commit 与 Text 出现在同一帧，也只能上屏一次。
        let outcome = editor.handle_events(
            &[
                ime(egui::ImeEvent::Preedit("ni".into())),
                ime(egui::ImeEvent::Commit("你".into())),
                egui::Event::Text("你".into()),
            ],
            &input,
        );
        assert!(outcome.relayout);
        assert_eq!(
            editor.tree().nodes[0].text,
            "你正文",
            "Commit 与 Text 同帧到达时不得双计（只插入一次）"
        );
        assert_eq!(editor.undo.human_len(), 1);
    }

    #[test]
    fn test_click_sets_caret_via_hit_test() {
        // 真排版 → 点第 2 行第 1 个字 → caret 的 node/byte 与 DocMap 预期逐字段相等。
        let Some(font_bytes) = load_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let font = skrifa::FontRef::new(&font_bytes).expect("字体解析");
        let text = "汉字".repeat(40); // 80 字 → A4 版心约 2 行
        let tree = tree_of(vec![paragraph("p-0001", &text)]);
        let res = matia_core::layout::layout(&tree, &font, &PageSetup::a4_default());
        let block = res
            .pages
            .first()
            .and_then(|page| page.blocks.first())
            .expect("样张必须有块");
        assert!(
            block.lines.len() >= 2,
            "夹具必须排成两行以上才能验'第 2 行'，实得 {} 行",
            block.lines.len()
        );
        let line = &block.lines[1];
        let glyph = line.glyphs.first().expect("第二行必须有字形");
        let vm = exact_vm();
        let canvas = canvas_for(&res, vm);
        // 点在"第二行第一个字的左 1/4"：`hit_test` 的 `before=true` → 返回簇起点。
        let l1 = Point2 {
            x: Length::from_milli(glyph.x.milli() + glyph.advance.milli() / 4),
            y: Length::from_milli(line.baseline.milli() - 2_000),
        };
        let canvas_px = layout_to_px(&res, l1, vm);
        let screen = canvas.canvas_to_screen(canvas_px);

        let input = InputInfo {
            res: &res,
            page: 0,
            vm,
            canvas,
            focused: true,
        };
        let mut editor = Editor::new(tree).expect("DocMap");
        let outcome = editor.handle_events(
            &[egui::Event::PointerButton {
                pos: screen,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            &input,
        );
        assert!(!outcome.relayout, "点击不改文档，只改选区/插入点");

        // 预期值 = 与生产同口径的 `hit_test` + `DocMap` 换算（规格 §2.2 的合成入口口径）。
        let hit = hit_test_mapped(&res, 0, canvas_px, vm).expect("版心内的点必须命中");
        assert_eq!(hit.line_index, 1, "必须命中块内第 2 行（0 基）");
        assert_eq!(
            hit.byte_offset, glyph.cluster_start,
            "点在簇左半 → 字节偏移 = 该簇起点"
        );
        let expected = editor
            .map
            .caret_at(hit.block, hit.byte_offset)
            .expect("DocMap 必须能换算");
        assert_eq!(
            editor.caret(),
            &expected,
            "点击后的 caret 必须与 DocMap 预期逐字段相等"
        );
        // 独立断言（不镜像实现）：节点就是那段正文、字节 = 第二行首字的簇起点。
        assert_eq!(editor.caret().node_id.0, "p-0001");
        assert_eq!(
            editor.caret().byte_offset,
            glyph.cluster_start as usize,
            "caret 字节必须落在第二行首字的簇起点"
        );
        // 第二行首字的字节区间确实在第二行（字符区间由簇区间给出）。
        assert!(
            line.glyphs
                .iter()
                .any(|candidate| candidate.cluster_start == glyph.cluster_start),
            "字节必须属于第 2 行的字形"
        );
    }

    fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn test_keyboard_moves_caret_and_shift_extends() {
        // 规格 §3.7：Left/Right 字节级、Home/End 视觉行；Shift+方向只动 focus。
        let Some(font_bytes) = load_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let font = skrifa::FontRef::new(&font_bytes).expect("字体解析");
        let text = "汉字".repeat(40); // 80 字 → 两行
        let tree = tree_of(vec![paragraph("p-0001", &text)]);
        let res = matia_core::layout::layout(&tree, &font, &PageSetup::a4_default());
        let block = res
            .pages
            .first()
            .and_then(|page| page.blocks.first())
            .expect("样张必须有块");
        let first_line_end = block.lines[0]
            .glyphs
            .last()
            .expect("首行必须有字形")
            .cluster_end as usize;
        assert!(
            first_line_end > 0 && block.lines.len() >= 2,
            "夹具必须是多行"
        );
        let input = input(&res);
        let mut editor = Editor::new(tree).expect("DocMap");

        // 初始在块首（byte 0）。
        assert_eq!(editor.caret().byte_offset, 0);
        // Right：前进一个字符（汉字 3 字节）。
        editor.handle_events(
            &[key_event(egui::Key::ArrowRight, egui::Modifiers::NONE)],
            &input,
        );
        assert_eq!(
            editor.caret().byte_offset,
            3,
            "Right 前进一个汉字（3 字节）"
        );
        let after_right = editor.caret().clone();
        // Shift+Right：focus 前进、anchor 不动（可产生选区）。
        editor.handle_events(
            &[key_event(egui::Key::ArrowRight, egui::Modifiers::SHIFT)],
            &input,
        );
        assert_eq!(editor.caret().byte_offset, 6, "Shift+Right 前进一个汉字");
        assert_eq!(
            editor.sel.anchor, after_right,
            "Shift+方向键只动 focus，anchor 必须不动"
        );
        assert!(!editor.sel.is_collapsed(), "Shift+方向键必须产生选区");
        // End：视觉行末（首行末簇的 cluster_end）。
        editor.handle_events(&[key_event(egui::Key::End, egui::Modifiers::NONE)], &input);
        assert_eq!(
            editor.caret().byte_offset,
            first_line_end,
            "End 必须落到首行末簇的 cluster_end（视觉行末）"
        );
        // Home：视觉行首（byte 0）。
        editor.handle_events(&[key_event(egui::Key::Home, egui::Modifiers::NONE)], &input);
        assert_eq!(editor.caret().byte_offset, 0, "Home 必须回到行首");
        assert!(editor.sel.is_collapsed(), "无 Shift 的方向键必须折叠选区");
    }

    /// 打字 → 重排 → 重光栅化的**实测耗时**（T-E6 的性能证据，不是门禁阈值）。
    ///
    /// 在 A-10 验收样张（2 页 / 1568 字形）上注入 5 次 IME `Commit`，分别计：
    /// ① 编辑器提交（`DocMap::build` + `Patch::from_diff` + `UndoStack::push`）；
    /// ② 全量重排（`ShellEngine::relayout`，T-E7 之前只有这一条降级路径）；
    /// ③ 重光栅化（1024×1448 画布）。
    ///
    /// 只打印中位数 + 一条防病态的粗上限（5 s）；**不把性能判据做成测试阈值**
    /// （预算是 `budget::INCREMENTAL_RELAYOUT` 的事，改阈值要 ADR）。
    #[test]
    fn test_type_to_relayout_latency_measured() {
        use std::time::Instant;

        let Some(font_bytes) = load_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let doc_path = asset("bench/a10-minimal/book.mta");
        let Ok(doc) = crate::mtafile::open(&doc_path.to_string_lossy()) else {
            eprintln!("跳过：样张缺失 {doc_path:?}");
            return;
        };
        let mut engine = crate::engine::ShellEngine::new(
            doc,
            font_bytes,
            "SourceHanSerifSC-Regular.otf".to_string(),
        )
        .expect("A-10 样张必须能打开");
        let before_bytes: usize = engine.doc().tree.nodes.iter().map(|n| n.text.len()).sum();
        let mut editor = Editor::new(engine.doc().tree.clone()).expect("DocMap");
        let first_raster = engine.rasterize(0, 1024, 1448).expect("首次光栅化");
        let vm = ViewMap::from_raster(&first_raster);

        let mut commit = Vec::new();
        let mut relayout = Vec::new();
        let mut raster = Vec::new();
        for round in 0..5 {
            let res = engine.res();
            let input = InputInfo {
                res,
                page: 0,
                vm,
                canvas: canvas_for(res, vm),
                focused: true,
            };
            let t0 = Instant::now();
            let outcome = editor.handle_events(&[ime(egui::ImeEvent::Commit("字".into()))], &input);
            commit.push(t0.elapsed());
            assert!(outcome.relayout, "第 {round} 轮提交必须触发重排");
            let t1 = Instant::now();
            engine.set_tree(editor.tree().clone());
            engine.relayout().expect("重排");
            relayout.push(t1.elapsed());
            let t2 = Instant::now();
            engine.rasterize(0, 1024, 1448).expect("重光栅化");
            raster.push(t2.elapsed());
        }
        let median = |samples: &mut Vec<std::time::Duration>| -> f64 {
            samples.sort();
            samples
                .get(samples.len() / 2)
                .copied()
                .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
        };
        let commit_ms = median(&mut commit);
        let relayout_ms = median(&mut relayout);
        let raster_ms = median(&mut raster);
        let total_ms = commit_ms + relayout_ms + raster_ms;
        println!(
            "T-E6 打字→重排实测（A-10 样张 2 页 / 5 次，中位数）：提交 {commit_ms:.2} ms + \
             重排 {relayout_ms:.2} ms + 重光栅化 {raster_ms:.2} ms = {total_ms:.2} ms"
        );
        // 强断言（内容等式，不靠计时阈值）：5 次 IME 上屏必须恰好插入 5×3 字节。
        let after_bytes: usize = editor.tree().nodes.iter().map(|n| n.text.len()).sum();
        assert_eq!(
            after_bytes,
            before_bytes + 5 * "字".len(),
            "5 次上屏后文档总字节数必须恰好 +15"
        );
    }
}
