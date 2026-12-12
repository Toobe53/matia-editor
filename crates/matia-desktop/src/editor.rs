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
//! # 键盘/鼠标交互的完整清单（本轮补齐 T-E6 的"未做"）
//!
//! | 操作 | 语义 | 实现 |
//! |---|---|---|
//! | 单击 | 插入点（Shift = 扩展选区） | [`Editor::click`] |
//! | 双击 | 选中 §3.6 的"可选单元"（中文 = 一个字） | [`Editor::word_selection`] |
//! | 三击 | 选中整个块（聚合块 = 首个子节点起点 → 末个子节点末尾） | [`Editor::block_selection`] |
//! | 左键拖选 | `anchor` 按下时定死，拖动只动 `focus` | [`Editor::drag_to`] |
//! | Left/Right/Up/Down/Home/End | §3.7 的视觉行移动（Up/Down 保列） | `edit::caret::move_caret` |
//! | Ctrl/Cmd+Left/Right | §3.6 的单元级移动 | `edit::caret::move_caret` |
//! | Ctrl/Cmd+Home/End | 文档首/尾 | `edit::caret::move_caret` |
//! | Backspace / Delete | 有选区删选区；无选区删前/后一个可删单元 | [`Editor::delete_step`] |
//! | Ctrl/Cmd+A | 全选 | [`Editor::select_all`] |
//! | Ctrl/Cmd+Z / Shift+Z | 撤销 / 重做 | [`Editor::undo`] / [`Editor::redo`] |
//!
//! 删除与输入走**同一条** Patch/undo 通道（[`Editor::commit_tree`]）：`Patch::from_diff`
//! 是唯一入口，连续击键仍按 500 ms 同节点合并（D-20/N-7）。
//!
//! # 还是没做的（写进报告，不硬塞半截代码）
//!
//! - ~~单页重绘~~ **已落地**（见 `app.rs::RepaintPlan` / `engine.rs::dirty_rect_on_page`）：
//!   编辑器只产出"树 + 脏块集"，**不知道页与像素矩形**（那要等重排完成），所以
//!   `EditorOutcome` 不新增 `repaint_page` 字段；判据由壳在重排后按"新旧
//!   `LayoutResult` 差分出的脏矩形"算（规格 §4.4 的 `repaint_page` 语义落在
//!   `app.rs::edit_frame` → `plan_after_edit`）。选区/光标/预编辑串仍是矢量叠层，
//!   **不**触发重光栅化（§4.2）。
//! - **跨块的节点合并删除**：Backspace 在块首删除前一块的最后一个单元，但**不合并**
//!   两个节点/块（设计上 `delete_selection` 不改节点结构，§3.2/§4.6）；主流编辑器
//!   会合并段落，那是"改结构"的功能，不在本任务。

use std::time::Instant;

use eframe::egui;
use matia_core::doc::Tree;
use matia_core::edit::caret::{caret_rect, move_caret, CaretMove, RectPx};
use matia_core::edit::doc_map::DocMap;
use matia_core::edit::hit::hit_test_mapped;
use matia_core::edit::layout_cache::DirtySet;
use matia_core::edit::preedit::{preedit_layout, Preedit, PreeditMetrics};
use matia_core::edit::selection::{delete_selection, selection_text, Selection};
use matia_core::edit::word::word_span_at;
use matia_core::edit::{layout_to_px, px_to_layout, Caret, NodeId, Point2, Px, ViewMap};
use matia_core::geom::Length;
use matia_core::layout::{Block, BlockId, LayoutResult};
use matia_presenter::undo::{apply_patch, Direction, Patch, PatchSource, UndoStack};

use crate::edit_view::{draw_caret, draw_selection, CanvasMap, CaretFrame};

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
/// 只有 `relayout`：编辑器不知道"哪一页/哪块像素变了"（页号是重排后的派生量，
/// 见模块文档）；局部重绘的页/矩形由壳层在重排后按 `LayoutResult` 差分决定。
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
    /// 上一次主键按下的时间与位置：**双击/三击检测**（egui 的 `Event` 里没有
    /// click count，`Response::double_clicked` 也只覆盖"按下后同帧释放"的路径）。
    last_press: Option<(Instant, egui::Pos2)>,
    /// 连续点击计数：1 = 单击、2 = 双击选词、3 = 三击选段（`0` = 还没点过）。
    click_count: u8,
    /// 光标闪烁相位起点：`None` = 用户还没交互过（光标常亮，与 T-E5 的口径一致）
    blink_started: Option<Instant>,
    /// 待写进系统剪贴板的文本（`Event::Copy` / `Event::Cut` 产生；壳层每帧取走后调
    /// `ctx.copy_text`。编辑器本身不持有 `egui::Context`，事件入口才能保持无头可测）。
    clipboard: Option<String>,
    /// 本帧改动折算出的脏块集（T-E7：壳层取走后走 `ShellEngine::relayout_dirty`）。
    /// 一帧内多次编辑会**合并**（`DirtySet::merge`），不会被后一次覆盖。
    pending_dirty: Option<DirtySet>,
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
            last_press: None,
            click_count: 0,
            blink_started: None,
            clipboard: None,
            pending_dirty: None,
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

    /// 当前选区（`anchor`/`focus`）：**选区高亮叠层**的输入（§3.3/§4.2）。
    ///
    /// 壳层每帧拿它调 `edit::selection::selection_rects` 画矢量高亮；选区变化**不**
    /// 触发重排/重光栅化（§4.2）。
    pub(crate) fn selection(&self) -> &Selection {
        &self.sel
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
                // ---- 剪贴板（egui-winit 把 Ctrl/Cmd+C/X/V 合成为 `Copy`/`Cut`/`Paste`
                //      三个事件，**不会**再发对应的 `Key` 事件；见 egui-winit 0.34
                //      `is_cut_command`/`is_copy_command`/`is_paste_command` 分支）----
                egui::Event::Copy if input.focused => {
                    self.clipboard = self.copy_selection();
                }
                egui::Event::Cut if input.focused => {
                    let cut = self.cut_selection();
                    if cut.is_some() {
                        relayout = true;
                    }
                    self.clipboard = cut;
                }
                egui::Event::Paste(text)
                    if input.focused && !ime_frame && self.preedit.is_none() =>
                {
                    if self.paste_text(text) {
                        relayout = true;
                    }
                }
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
                        let count = self.bump_click_count(*pos);
                        self.click(*pos, modifiers.shift, count, input);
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

    /// 双击判定窗口（毫秒）：两次按下间隔超过它 → 重新从单击计数。
    ///
    /// 500 ms 是主流编辑器的双击窗口量级（egui 自己的 `double_click` 默认也是 300 ms，
    /// 这里放宽到 500 ms 让无头测试的两次 `handle_events` 调用不会因调度抖动而失效）。
    const DOUBLE_CLICK_MS: u64 = 500;
    /// 双击判定的位置容差（逻辑点）：两次按下相距超过它 → 不算同一次连击。
    const DOUBLE_CLICK_DIST: f32 = 6.0;

    /// 连续点击计数：同位置、短间隔内按 1 → 2 → 3，第 4 次回到 1。
    ///
    /// 为什么自己数：`egui::Event::PointerButton` 只有 `pressed`，没有 click count；
    /// `Response::double_clicked()` 依赖 egui 自己维护的 click 状态，而本模块的事件入口
    /// 是**纯数据**（`handle_events(&[Event])`，可无头注入），不能依赖 `Response`。
    fn bump_click_count(&mut self, pos: egui::Pos2) -> u8 {
        let repeated = match self.last_press {
            Some((at, previous)) => {
                at.elapsed().as_millis() as u64 <= Self::DOUBLE_CLICK_MS
                    && (pos - previous).length() <= Self::DOUBLE_CLICK_DIST
            }
            None => false,
        };
        self.click_count = if repeated {
            (self.click_count % 3) + 1
        } else {
            1
        };
        self.last_press = Some((Instant::now(), pos));
        self.click_count
    }

    /// 单击/双击/三击：命中 → 插入点（`Shift` → 扩展 focus）。
    ///
    /// 未命中（点在版心外/页外）→ **不改选区**（规格 §3.5 的"空白区"裁定；
    /// D-15 的"点版心内空白 → 最近段落末尾"由 `hit_test` 的"最近行"规则承担）。
    ///
    /// `count` 来自 [`Editor::bump_click_count`]：
    /// - 1 = 单击（折叠到最后命中的插入点）；
    /// - 2 = 双击选词（[`Editor::word_selection`]，§3.6 的单元）；
    /// - 3 = 三击选段（[`Editor::block_selection`]，整个块）。
    ///
    /// `Shift` 优先于连击计数：Shift+点击的语义是"扩展 focus"（§3.5），不因连击改变。
    fn click(&mut self, screen_pos: egui::Pos2, shift: bool, count: u8, input: &InputInfo<'_>) {
        let Some(caret) = self.caret_at_screen(screen_pos, input) else {
            return;
        };
        if shift {
            self.sel.focus = caret;
            return;
        }
        match count {
            1 => self.sel = Selection::collapsed(caret),
            2 => match self.word_selection(&caret) {
                Some((anchor, focus)) => self.sel = Selection { anchor, focus },
                None => self.sel = Selection::collapsed(caret),
            },
            _ => match self.block_selection(&caret) {
                Some((anchor, focus)) => self.sel = Selection { anchor, focus },
                None => self.sel = Selection::collapsed(caret),
            },
        }
    }

    /// 双击选词：命中 caret 所在的 §3.6 "可选单元"（中文按**字**，拉丁/数字按连续段）。
    fn word_selection(&self, caret: &Caret) -> Option<(Caret, Caret)> {
        let (block_id, byte) = self.map.block_byte(caret)?;
        let entry = self.map.block(block_id)?;
        let span = word_span_at(&entry.text, byte as usize)?;
        let start = u32::try_from(span.start).ok()?;
        let end = u32::try_from(span.end).ok()?;
        Some((
            self.map.caret_at(block_id, start)?,
            self.map.caret_at(block_id, end)?,
        ))
    }

    /// 三击选段：整个块（聚合块 → 首个子节点起点 → 末个子节点末尾，§3.5）。
    ///
    /// 用块文本的 `0` / `text.len()` 经 `DocMap::caret_at` 换算，所以聚合块天然落在
    /// **子节点边界**（首段起点 / 末段末尾），不会包含那个不属于任何节点的分隔符。
    fn block_selection(&self, caret: &Caret) -> Option<(Caret, Caret)> {
        let (block_id, _) = self.map.block_byte(caret)?;
        let text_len = u32::try_from(self.map.block(block_id)?.text.len()).ok()?;
        Some((
            self.map.caret_at(block_id, 0)?,
            self.map.caret_at(block_id, text_len)?,
        ))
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

    /// 键盘命令。返回 `true` = 文档被改动（输入/删除/撤销/重做），壳要重排。
    ///
    /// 移动类按键一律走 core 的 [`move_caret`]（§3.7 的 10 个变体的唯一实现），
    /// 壳只决定"用哪个变体、要不要扩展选区"。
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
                // §3.7 的单元级 / 文档级移动（Ctrl/Cmd 修饰）
                egui::Key::ArrowLeft => {
                    self.apply_move(CaretMove::WordLeft, modifiers.shift, input);
                    false
                }
                egui::Key::ArrowRight => {
                    self.apply_move(CaretMove::WordRight, modifiers.shift, input);
                    false
                }
                egui::Key::Home => {
                    self.apply_move(CaretMove::DocStart, modifiers.shift, input);
                    false
                }
                egui::Key::End => {
                    self.apply_move(CaretMove::DocEnd, modifiers.shift, input);
                    false
                }
                _ => false,
            };
        }
        // 删除：有选区删选区；无选区删前/后一个"可删单元"（Backspace/Delete）。
        match key {
            egui::Key::Backspace => return self.delete_step(false),
            egui::Key::Delete => return self.delete_step(true),
            _ => {}
        }
        let mv = match key {
            egui::Key::ArrowLeft => CaretMove::Left,
            egui::Key::ArrowRight => CaretMove::Right,
            egui::Key::ArrowUp => CaretMove::LineUp,
            egui::Key::ArrowDown => CaretMove::LineDown,
            egui::Key::Home => CaretMove::LineStart,
            egui::Key::End => CaretMove::LineEnd,
            _ => return false,
        };
        self.apply_move(mv, modifiers.shift, input);
        false
    }

    /// 应用一次移动：`extend` = Shift 按下 → 只动 `focus`（§3.5），否则折叠选区。
    fn apply_move(&mut self, mv: CaretMove, extend: bool, input: &InputInfo<'_>) {
        let caret = move_caret(&self.map, input.res, &self.sel.focus, mv, input.vm);
        if extend {
            self.sel.focus = caret;
        } else {
            self.sel = Selection::collapsed(caret);
        }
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

    // ------------------------------------------------------------ 剪贴板（Ctrl/Cmd+C/X/V）

    /// 复制选区 → 待写进系统剪贴板的文本（`None` = 选区折叠/不可映射/空串）。
    ///
    /// **纯方法**：不碰 `egui::Context`，无头测试可直接断言返回值；壳层拿到返回值后
    /// 调 `ui.ctx().copy_text(text)`（egui 0.34.3 的剪贴板入口）。
    pub(crate) fn copy_selection(&self) -> Option<String> {
        let text = selection_text(&self.map, &self.tree, &self.sel);
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }

    /// 剪切 = 复制 + 删除选区（**同一条 Patch/undo 通道**：一步撤销回到剪切前）。
    ///
    /// 返回待写进剪贴板的文本；删除失败（选区不可映射等）时返回 `None` 且文档不变。
    pub(crate) fn cut_selection(&mut self) -> Option<String> {
        let text = self.copy_selection()?;
        if !self.apply_deletion(&self.sel.clone()) {
            return None;
        }
        Some(text)
    }

    /// 粘贴：在插入点插入文本（有选区先删）。与输入走**同一条** `commit_text` 通道
    /// ——一次 Patch、一步撤销（规格 §4.6）。返回是否改了文档。
    pub(crate) fn paste_text(&mut self, text: &str) -> bool {
        self.commit_text(text)
    }

    /// 取走待写进系统剪贴板的文本（壳层每帧调用；取走后清空）。
    pub(crate) fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard.take()
    }

    /// 取走本帧合并后的脏块集（壳层用于 `ShellEngine::relayout_dirty`，T-E7）。
    pub(crate) fn take_dirty(&mut self) -> Option<DirtySet> {
        self.pending_dirty.take()
    }

    /// 记录一次改动的脏块集：一帧内多次编辑**合并**，不覆盖前一次。
    fn record_dirty(&mut self, dirty: DirtySet) {
        match self.pending_dirty.as_mut() {
            Some(pending) => pending.merge(&dirty),
            None => self.pending_dirty = Some(dirty),
        }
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
        // 3) 统一写回：Patch/undo/映射/光标（`from_diff` 是唯一入口，规格 §4.6 第 5 步）
        self.commit_tree(
            &before,
            tree,
            Caret {
                node_id: caret.node_id,
                byte_offset: new_offset,
            },
        )
    }

    /// 删除一步：有选区删选区；无选区按 `forward` 删前/后一个"可删单元"。
    ///
    /// 返回 `true` = 文档变了（壳据此重排 + 重光栅化）。无选区时的删除范围由
    /// [`Editor::deletion_selection`] 在**块文本**上求，聚合块的分隔符（不属于任何
    /// 节点）被跳过：退格删前一个子节点的末字，Delete 删后一个子节点的首字。
    fn delete_step(&mut self, forward: bool) -> bool {
        let selection = if self.sel.is_collapsed() {
            self.deletion_selection(forward)
        } else {
            Some(self.sel.clone())
        };
        let Some(selection) = selection else {
            return false;
        };
        self.apply_deletion(&selection)
    }

    /// 无选区删除的**待删区间**（`Selection` 形态，走同一条 `delete_selection`）。
    ///
    /// 规则：区间两端都落在块文本的字符边界上，且区间内**至少有一个属于节点的字节**
    /// （`DocMap::node_ranges` 非空）——这样聚合分隔符既不产生"删了但没变"的空操作，
    /// 也能被一次退格跨过。块首退格 / 块尾 Delete 跨到相邻块，删相邻块的末/首单元。
    fn deletion_selection(&self, forward: bool) -> Option<Selection> {
        let (block_id, byte) = self.map.block_byte(&self.sel.focus)?;
        let entry = self.map.block(block_id)?;
        let text_len = u32::try_from(entry.text.len()).ok()?;
        if !forward {
            if let Some((from_block, from_byte)) = self.previous_deletable(block_id, byte) {
                return Some(Selection {
                    anchor: self.map.caret_at(from_block, from_byte)?,
                    focus: self.map.caret_at(block_id, byte)?,
                });
            }
            if byte != 0 {
                return None;
            }
            // 块首：删前一个块最后一个可删单元（前一块是聚合块 → 末个子节点的末字）。
            let previous = BlockId(block_id.0.checked_sub(1)?);
            let len = u32::try_from(self.map.block(previous)?.text.len()).ok()?;
            let (from_block, from_byte) = self.previous_deletable(previous, len)?;
            Some(Selection {
                anchor: self.map.caret_at(from_block, from_byte)?,
                focus: self.map.caret_at(block_id, 0)?,
            })
        } else {
            if let Some((to_block, to_byte)) = self.next_deletable(block_id, byte) {
                return Some(Selection {
                    anchor: self.map.caret_at(block_id, byte)?,
                    focus: self.map.caret_at(to_block, to_byte)?,
                });
            }
            if byte < text_len {
                return None;
            }
            // 块尾：删后一个块第一个可删单元（后一块是聚合块 → 首个子节点的首字）。
            let next = BlockId(block_id.0.checked_add(1)?);
            let (to_block, to_byte) = self.next_deletable(next, 0)?;
            Some(Selection {
                anchor: self.map.caret_at(block_id, text_len)?,
                focus: self.map.caret_at(to_block, to_byte)?,
            })
        }
    }

    /// 从 `byte` 往前找**可删**区间 `[from, byte)` 的起点：跳过聚合分隔符，直到区间里
    /// 至少有一个属于节点的字节；`byte == 0` → `None`。
    fn previous_deletable(&self, block_id: BlockId, byte: u32) -> Option<(BlockId, u32)> {
        let entry = self.map.block(block_id)?;
        let mut from = byte as usize;
        loop {
            if from == 0 {
                return None;
            }
            from = prev_char_boundary(&entry.text, from);
            let from_u32 = u32::try_from(from).ok()?;
            if !self.map.node_ranges(block_id, from_u32..byte).is_empty() {
                return Some((block_id, from_u32));
            }
        }
    }

    /// 从 `byte` 往后找**可删**区间 `[byte, to)` 的终点（跳过聚合分隔符）；`byte == len` → `None`。
    fn next_deletable(&self, block_id: BlockId, byte: u32) -> Option<(BlockId, u32)> {
        let entry = self.map.block(block_id)?;
        let text_len = u32::try_from(entry.text.len()).ok()?;
        let mut to = byte as usize;
        loop {
            if to >= text_len as usize {
                return None;
            }
            to = next_char_boundary(&entry.text, to);
            let to_u32 = u32::try_from(to).ok()?;
            if !self.map.node_ranges(block_id, byte..to_u32).is_empty() {
                return Some((block_id, to_u32));
            }
        }
    }

    /// 应用一次删除（选区 → `delete_selection` → 同一条 Patch/undo 通道）。
    ///
    /// 只覆盖分隔符（`node_ranges` 为空）时 `delete_selection` 返回"没删任何字节"，
    /// 这里按**未改动**处理（不 push 空 patch、不重排）。
    fn apply_deletion(&mut self, selection: &Selection) -> bool {
        if selection.is_collapsed() {
            return false;
        }
        let before = self.tree.clone();
        let Some((tree, caret)) = delete_selection(&self.tree, &self.map, selection) else {
            return false;
        };
        if tree == before {
            return false;
        }
        self.commit_tree(&before, tree, caret)
    }

    /// **唯一写回入口**（输入与删除共用）：算 Patch → 重建映射 → 落树/栈/光标。
    ///
    /// 任何一步失败（空 patch、映射建不起来）都保持原状并返回 `false`，
    /// **不 push patch、不留半截状态**（规格 §4.6 第 7 步）。
    fn commit_tree(&mut self, before: &Tree, tree: Tree, caret: Caret) -> bool {
        let patch = Patch::from_diff(before, &tree, PatchSource::Human, now_ms());
        if patch.edits.is_empty() {
            return false;
        }
        let Some(map) = DocMap::build(&tree).ok() else {
            return false;
        };
        // T-E7：把 patch 折成脏块集（§5.3 的表；结构改动 = 升级全量）。
        let dirty = dirty_from_patch(&map, &patch);
        self.undo.push(patch);
        self.redo.clear();
        self.tree = tree;
        self.map = map;
        self.sel = Selection::collapsed(caret);
        self.preedit = None;
        self.record_dirty(dirty);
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
        let dirty = dirty_from_patch(&self.map, &patch);
        self.undo.undo_human();
        self.redo.push(patch);
        self.record_dirty(dirty);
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
        let dirty = dirty_from_patch(&self.map, &patch);
        self.redo.pop();
        self.undo.redo_human(patch);
        self.record_dirty(dirty);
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

/// 由一次 `Patch` 折算脏块集（T-E7 的接线点）。
///
/// `matia-core` 的 `DirtySet::from_changed_nodes` 只认"节点下标 + 是否结构改动"，
/// 因为 `matia-core` 不能依赖 `matia-presenter` 的 `Patch` 类型（依赖方向：presenter → core）。
/// 壳层在这里把 `Patch::edits` 折成那两个信息，规则与规格 §5.3 的表逐条对应：
///
/// - `before`/`after` 任一为 `None` = 节点新增/删除 → 结构改动 → **升级全量**；
/// - 否则 = 改 `Node.text`/`props` → 节点所属块（聚合块经 `DocMap` 指向父块）。
fn dirty_from_patch(map: &DocMap, patch: &Patch) -> DirtySet {
    let structural = patch
        .edits
        .iter()
        .any(|edit| edit.before.is_none() || edit.after.is_none());
    let nodes: Vec<usize> = patch.edits.iter().map(|edit| edit.index).collect();
    DirtySet::from_changed_nodes(map, &nodes, structural)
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
    // 1) 选区高亮（最底层，画在纹理之上、纸张之内；不进纹理/不进 PDF，§4.2）。
    //    只画当前页的矩形，**不触发重排/重光栅化**（选区变化是纯叠层变化）。
    let _ = draw_selection(
        painter,
        input.res,
        editor.map(),
        editor.selection(),
        input.page,
        input.vm,
        input.canvas,
    );
    // 2) 光标（矢量叠层，T-E5）。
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
    // 3) IME 预编辑串（T-E6）。
    editor.draw_preedit(painter, input);
}

#[cfg(test)]
mod tests {
    use super::*;
    use matia_core::doc::{Node, NodeProps, Tree, SUPPORTED_FORMAT};
    use matia_core::edit::selection::Selection;
    use matia_core::layout::{BlockId, PageSetup};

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

    /// 真排版夹具：单段落文本 → `(Tree, LayoutResult)`；字体缺失 → `None`（不假绿）。
    fn layout_of(text: &str) -> Option<(Tree, LayoutResult)> {
        let font_bytes = load_font()?;
        let font = skrifa::FontRef::new(&font_bytes).ok()?;
        let tree = tree_of(vec![paragraph("p-0001", text)]);
        let res = matia_core::layout::layout(&tree, &font, &PageSetup::a4_default());
        Some((tree, res))
    }

    /// 第 `line_index` 行第 `glyph_index` 个字形**左 1/4** 的屏幕点（落在簇左半 → 插入点
    /// 在该簇起点；`hit_test` 的 `before=true`，规格 §2.3-7）。
    fn glyph_screen_pos(
        res: &LayoutResult,
        line_index: usize,
        glyph_index: usize,
        vm: ViewMap,
        canvas: CanvasMap,
    ) -> egui::Pos2 {
        let line = &res.pages[0].blocks[0].lines[line_index];
        let glyph = &line.glyphs[glyph_index];
        let l1 = Point2 {
            x: Length::from_milli(glyph.x.milli() + glyph.advance.milli() / 4),
            y: Length::from_milli(line.baseline.milli() - 2_000),
        };
        canvas.canvas_to_screen(layout_to_px(res, l1, vm))
    }

    fn press(pos: egui::Pos2, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers,
        }
    }

    fn release(pos: egui::Pos2) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// 在 `pos` 上连按 `count` 次（每次按下后释放）：1 = 单击、2 = 双击、3 = 三击。
    fn click_times(editor: &mut Editor, input: &InputInfo<'_>, pos: egui::Pos2, count: u8) {
        for _ in 0..count {
            editor.handle_events(&[press(pos, egui::Modifiers::NONE)], input);
            editor.handle_events(&[release(pos)], input);
        }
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

    // ------------------------------------------------------------ 双击/三击/Shift+点击（§3.5/§3.6）

    #[test]
    fn test_double_click_selects_word() {
        // §3.6 的裁定：中文按"一个字"。双击"排"必须只选中"排"，不是整段。
        use matia_core::edit::selection::selection_text;
        let Some((tree, res)) = layout_of("中文排版引擎") else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let vm = exact_vm();
        let canvas = canvas_for(&res, vm);
        let input = InputInfo {
            res: &res,
            page: 0,
            vm,
            canvas,
            focused: true,
        };
        let pos = glyph_screen_pos(&res, 0, 2, vm, canvas);
        let mut editor = Editor::new(tree).expect("DocMap");
        click_times(&mut editor, &input, pos, 2);
        assert!(!editor.sel.is_collapsed(), "双击必须产生选区");
        // 内容等式：选区文本 == 被双击的那个汉字（不是整段、不是空串）。
        assert_eq!(
            selection_text(&editor.map, editor.tree(), &editor.sel),
            "排",
            "双击中文必须选中一个字（§3.6：不是按词）"
        );
        assert_eq!(
            (
                editor.sel.anchor.node_id.0.as_str(),
                editor.sel.anchor.byte_offset
            ),
            ("p-0001", 6),
            "双击选区 anchor 必须落在被双击字的起点"
        );
        assert_eq!(
            (
                editor.sel.focus.node_id.0.as_str(),
                editor.sel.focus.byte_offset
            ),
            ("p-0001", 9),
            "双击选区 focus 必须落在被双击字的终点"
        );
    }

    #[test]
    fn test_triple_click_selects_block() {
        // §3.5：三击选中整个块（anchor = 块首、focus = 块尾）。
        use matia_core::edit::selection::selection_text;
        let Some((tree, res)) = layout_of("中文排版引擎") else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let vm = exact_vm();
        let canvas = canvas_for(&res, vm);
        let input = InputInfo {
            res: &res,
            page: 0,
            vm,
            canvas,
            focused: true,
        };
        let pos = glyph_screen_pos(&res, 0, 2, vm, canvas);
        let mut editor = Editor::new(tree).expect("DocMap");
        click_times(&mut editor, &input, pos, 3);
        assert!(!editor.sel.is_collapsed(), "三击必须产生选区");
        assert_eq!(
            selection_text(&editor.map, editor.tree(), &editor.sel),
            "中文排版引擎",
            "三击必须选中整个块（不是只选中一个字）"
        );
        assert_eq!(
            (
                editor.sel.anchor.node_id.0.as_str(),
                editor.sel.anchor.byte_offset
            ),
            ("p-0001", 0),
            "三击 anchor 必须是块首"
        );
        assert_eq!(
            (
                editor.sel.focus.node_id.0.as_str(),
                editor.sel.focus.byte_offset
            ),
            ("p-0001", 18),
            "三击 focus 必须是块尾（6 个汉字 = 18 字节）"
        );
    }

    #[test]
    fn test_shift_click_extends() {
        // §3.5：Shift+点击只动 focus、anchor 不动（可反向）。
        use matia_core::edit::selection::selection_text;
        let Some((tree, res)) = layout_of("中文排版引擎") else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let vm = exact_vm();
        let canvas = canvas_for(&res, vm);
        let input = InputInfo {
            res: &res,
            page: 0,
            vm,
            canvas,
            focused: true,
        };
        let first = glyph_screen_pos(&res, 0, 0, vm, canvas);
        let third = glyph_screen_pos(&res, 0, 2, vm, canvas);
        let mut editor = Editor::new(tree).expect("DocMap");
        click_times(&mut editor, &input, first, 1);
        assert!(editor.sel.is_collapsed(), "单击必须折叠选区");
        let anchor_before = editor.sel.anchor.clone();
        editor.handle_events(&[press(third, egui::Modifiers::SHIFT)], &input);
        editor.handle_events(&[release(third)], &input);
        assert!(!editor.sel.is_collapsed(), "Shift+点击必须产生选区");
        assert_eq!(
            editor.sel.anchor, anchor_before,
            "Shift+点击的 anchor 必须保持单击时的插入点不动"
        );
        assert_eq!(
            editor.sel.focus.byte_offset, 6,
            "Shift+点击的 focus 必须落在被点字的起点"
        );
        assert_eq!(
            selection_text(&editor.map, editor.tree(), &editor.sel),
            "中文",
            "Shift+点击的选区文本必须是被扩展的源文本"
        );
    }

    // ------------------------------------------------------------ Backspace / Delete（§3.5/§4.6）

    #[test]
    fn test_backspace_deletes_char_or_selection() {
        // 同一测试两条断言（任务判据）：
        //   ① 无选区退格 → 删前一个字（同一 Patch/undo 通道）；
        //   ② 有选区退格 → 删整个选区，一次撤销可回。
        let tree = tree_of(vec![paragraph("p-0001", "正文")]);
        let res = empty_res();
        let input = input(&res);
        let mut editor = Editor::new(tree.clone()).expect("DocMap");

        // ① 无选区：插入点在第 2 个字之前（字节 3），退格删"正"。
        editor.sel = Selection::collapsed(Caret {
            node_id: NodeId("p-0001".to_string()),
            byte_offset: 3,
        });
        let outcome = editor.handle_events(
            &[key_event(egui::Key::Backspace, egui::Modifiers::NONE)],
            &input,
        );
        assert!(outcome.relayout, "退格删字必须触发重排");
        assert_eq!(
            editor.tree().nodes[0].text,
            "文",
            "无选区退格必须删前一个字"
        );
        assert_eq!(
            editor.caret(),
            &Caret {
                node_id: NodeId("p-0001".to_string()),
                byte_offset: 0
            },
            "退格后插入点必须落到被删区间的起点"
        );
        assert_eq!(editor.undo.human_len(), 1, "一次退格必须是一步撤销");
        assert!(editor.undo(), "撤销必须成功");
        assert_eq!(editor.tree(), &tree, "撤销后必须逐字段回到改前");

        // ② 有选区：全选（Ctrl/Cmd+A）后退格 → 删整个选区。
        editor.handle_events(&[key_event(egui::Key::A, egui::Modifiers::COMMAND)], &input);
        assert!(!editor.sel.is_collapsed(), "Ctrl/Cmd+A 必须全选");
        let outcome = editor.handle_events(
            &[key_event(egui::Key::Backspace, egui::Modifiers::NONE)],
            &input,
        );
        assert!(outcome.relayout, "有选区退格必须触发重排");
        assert_eq!(
            editor.tree().nodes[0].text,
            "",
            "有选区退格必须删整个选区（不是只删一个字）"
        );
        assert_eq!(
            editor.caret().byte_offset,
            0,
            "删完整选区后插入点必须落在块首"
        );
    }

    #[test]
    fn test_delete_selection_removes_text() {
        // Delete 有选区 → 删选区；无选区 → 删后一个字（两条都是同一 Patch/undo 通道）。
        // 夹具：甲乙丙丁戊 = 15 字节（每字 3 字节），字节 3..6 = 乙、6..9 = 丙。
        let tree = tree_of(vec![paragraph("p-0001", "甲乙丙丁戊")]);
        let res = empty_res();
        let input = input(&res);
        let mut editor = Editor::new(tree).expect("DocMap");
        let caret_at = |byte: usize| Caret {
            node_id: NodeId("p-0001".to_string()),
            byte_offset: byte,
        };

        // 选区 [3, 9) = "乙丙"，Delete 后剩 "甲丁戊"。
        editor.sel = Selection {
            anchor: caret_at(3),
            focus: caret_at(9),
        };
        let outcome = editor.handle_events(
            &[key_event(egui::Key::Delete, egui::Modifiers::NONE)],
            &input,
        );
        assert!(outcome.relayout, "Delete 删选区必须触发重排");
        assert_eq!(
            editor.tree().nodes[0].text,
            "甲丁戊",
            "Delete 必须删掉选区覆盖的源文本 [3,9) = 乙丙"
        );
        assert_eq!(
            editor.caret(),
            &caret_at(3),
            "删除后插入点必须落在被删区间起点"
        );
        assert_eq!(editor.undo.human_len(), 1, "一次删除必须是一步撤销");
        assert!(editor.undo());
        assert_eq!(
            editor.tree().nodes[0].text,
            "甲乙丙丁戊",
            "撤销必须恢复原文"
        );

        // 无选区：插入点在"乙"（字节 3）处 Delete → 删后一个字"乙" → "甲丙丁戊"。
        editor.sel = Selection::collapsed(caret_at(3));
        let outcome = editor.handle_events(
            &[key_event(egui::Key::Delete, egui::Modifiers::NONE)],
            &input,
        );
        assert!(outcome.relayout, "无选区 Delete 必须触发重排");
        assert_eq!(
            editor.tree().nodes[0].text,
            "甲丙丁戊",
            "无选区 Delete 必须删后一个字（不是退格）"
        );
        assert_eq!(editor.caret(), &caret_at(3), "Delete 后插入点留在原处");
    }

    // ------------------------------------------------------------ Up/Down 保列（§3.7，壳级）

    #[test]
    fn test_arrow_up_down_keep_column() {
        // editor 级判据：连按 ↓ 后，caret 所在块的字节对应 x 不变、y 递增。
        let Some((tree, res)) = layout_of(&"汉字".repeat(80)) else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let block = res
            .pages
            .first()
            .and_then(|page| page.blocks.first())
            .expect("样张必须有块");
        assert!(
            block.lines.len() >= 3,
            "夹具必须排成 3 行以上才能验连按 ↓，实得 {} 行",
            block.lines.len()
        );
        assert_eq!(block.id, BlockId(0), "夹具前提：首块 = 文档唯一段落");
        let vm = exact_vm();
        let canvas = canvas_for(&res, vm);
        let input = InputInfo {
            res: &res,
            page: 0,
            vm,
            canvas,
            focused: true,
        };
        let mut editor = Editor::new(tree).expect("DocMap");
        // 起点 = 首行第 2 个汉字的簇起点（字节 3）。
        editor.sel = Selection::collapsed(Caret {
            node_id: NodeId("p-0001".to_string()),
            byte_offset: 3,
        });
        let first = editor.caret_rect(&input).expect("起点必须有矩形");
        let mut previous_y = first.y;
        for step in 1..=2usize {
            editor.handle_events(
                &[key_event(egui::Key::ArrowDown, egui::Modifiers::NONE)],
                &input,
            );
            // 内容等式：第 step 行的第 2 个字符（字节 = 该行第 2 个字形的簇起点）。
            let expected = Caret {
                node_id: NodeId("p-0001".to_string()),
                byte_offset: block.lines[step].glyphs[1].cluster_start as usize,
            };
            assert_eq!(
                editor.caret(),
                &expected,
                "第 {step} 次 ↓ 必须落到第 {step} 行的同一列"
            );
            let rect = editor.caret_rect(&input).expect("落点必须有矩形");
            assert_eq!(
                rect.x, first.x,
                "第 {step} 次 ↓ 后 caret 的块内字节对应 x 必须不变（保列）"
            );
            assert!(rect.y > previous_y, "连按 ↓ 的 y 必须递增");
            previous_y = rect.y;
        }
        // ↑ 回上一行同一列。
        editor.handle_events(
            &[key_event(egui::Key::ArrowUp, egui::Modifiers::NONE)],
            &input,
        );
        assert_eq!(
            editor.caret().byte_offset,
            block.lines[1].glyphs[1].cluster_start as usize,
            "↑ 必须回到上一视觉行的同一列"
        );
    }

    // ------------------------------------------------------------ 剪贴板（Ctrl/Cmd+C/X/V，T-E7 最后缺口）

    /// 把编辑器选区设成块 0 的 `[from, to)` 字节区间（测试夹具：绕开鼠标）。
    fn select_block0(editor: &mut Editor, from: u32, to: u32) {
        let anchor = editor.map.caret_at(BlockId(0), from).expect("选区起点");
        let focus = editor.map.caret_at(BlockId(0), to).expect("选区终点");
        editor.sel = Selection { anchor, focus };
    }

    /// Ctrl/Cmd+C → 选区文本进剪贴板；文档不变、不触发重排。
    ///
    /// egui-winit 把 Cmd/Ctrl+C 合成为 `Event::Copy`（不是 `Key` 事件），壳层在
    /// `app.rs` 取走 `take_clipboard()` 后调 `ctx.copy_text`；本测试钉住"取走的内容"。
    #[test]
    fn test_copy_selection_writes_clipboard() {
        let before = tree_of(vec![paragraph("p-0001", "中文正文")]);
        let mut editor = Editor::new(before.clone()).expect("DocMap");
        let res = empty_res();
        let input = input(&res);
        select_block0(&mut editor, 0, 3); // "中"
        let outcome = editor.handle_events(&[egui::Event::Copy], &input);
        assert!(!outcome.relayout, "复制不得改文档/触发重排");
        assert_eq!(
            editor.take_clipboard().as_deref(),
            Some("中"),
            "复制必须把选区文本交给壳层（壳层再写系统剪贴板）"
        );
        assert_eq!(editor.tree(), &before, "复制不得改文档");
        assert!(
            editor.take_dirty().is_none(),
            "复制不产生 Patch，不得产生脏块集"
        );
        // 取走后清空：同一帧不会写两次剪贴板。
        assert_eq!(editor.take_clipboard(), None, "剪贴板文本取走后必须清空");
        // 折叠选区 → 空串，不写剪贴板。
        let caret = editor.map.caret_at(BlockId(0), 0).expect("caret");
        editor.sel = Selection::collapsed(caret);
        editor.handle_events(&[egui::Event::Copy], &input);
        assert_eq!(editor.take_clipboard(), None, "折叠选区复制必须无输出");
    }

    /// Ctrl/Cmd+X → 复制 + 删除选区，**一步撤销**回到剪切前。
    #[test]
    fn test_cut_removes_and_copies() {
        let before = tree_of(vec![paragraph("p-0001", "中文正文")]);
        let mut editor = Editor::new(before.clone()).expect("DocMap");
        let res = empty_res();
        let input = input(&res);
        select_block0(&mut editor, 0, 3); // "中"
        let outcome = editor.handle_events(&[egui::Event::Cut], &input);
        assert!(outcome.relayout, "剪切改了文档，必须触发重排");
        assert_eq!(
            editor.take_clipboard().as_deref(),
            Some("中"),
            "剪切必须先把选中文本交给剪贴板"
        );
        assert_eq!(editor.tree().nodes[0].text, "文正文", "剪切必须删掉选区");
        // 剪切 = 同一个 Patch/undo 通道：一步撤销。
        assert_eq!(editor.undo.human_len(), 1, "剪切必须是一步撤销");
        let dirty = editor.take_dirty().expect("剪切必须产生脏块集");
        assert_eq!(
            dirty.blocks().iter().copied().collect::<Vec<_>>(),
            vec![0],
            "剪切只改块 0 → 只标脏块 0（T-E7 增量入口）"
        );
        assert!(editor.undo(), "撤销必须成功");
        assert_eq!(
            editor.tree(),
            &before,
            "撤销后 Tree 必须逐字段回到剪切前（不是'看起来一样'）"
        );
    }

    /// Ctrl/Cmd+V → `Event::Paste(String)` 在插入点插入，**一步撤销**。
    #[test]
    fn test_paste_inserts_text_at_caret() {
        let before = tree_of(vec![paragraph("p-0001", "正文")]);
        let mut editor = Editor::new(before.clone()).expect("DocMap");
        let res = empty_res();
        let input = input(&res);
        // 初始插入点在块首（见 Editor::new）。
        let outcome = editor.handle_events(&[egui::Event::Paste("你".to_string())], &input);
        assert!(outcome.relayout, "粘贴改了文档，必须触发重排");
        assert_eq!(editor.tree().nodes[0].text, "你正文", "粘贴必须插在插入点");
        assert_eq!(editor.caret().byte_offset, 3, "插入点必须前移 3 字节");
        assert_eq!(editor.undo.human_len(), 1, "一次粘贴必须是一步撤销");
        assert_eq!(
            editor
                .take_dirty()
                .and_then(|d| d.blocks().iter().next().copied()),
            Some(0),
            "粘贴必须产生块 0 的脏块集"
        );
        assert!(editor.undo(), "撤销必须成功");
        assert_eq!(editor.tree(), &before, "撤销后 Tree 必须逐字段回到粘贴前");
        // 有选区时粘贴 = 先删选区再插入（与输入同一通道，仍是一步撤销）。
        select_block0(&mut editor, 0, 3); // "正"
        let outcome = editor.handle_events(&[egui::Event::Paste("你".to_string())], &input);
        assert!(outcome.relayout);
        assert_eq!(
            editor.tree().nodes[0].text,
            "你文",
            "有选区时粘贴必须替换选区（先删后插）"
        );
        assert_eq!(editor.undo.human_len(), 1, "替换式粘贴仍是一步撤销");

        // 纯方法路径（无头可注入）：`paste_text` 与 `Event::Paste` 是同一个 `commit_text`，
        // 壳层若把平台事件换掉（例如自定义快捷键），行为不变。
        assert!(editor.paste_text("补"), "paste_text 纯方法必须能插入文本");
        assert_eq!(editor.tree().nodes[0].text, "你补文");
        assert_eq!(
            editor.caret().byte_offset,
            6,
            "插入点必须落在新插入文本之后"
        );
    }

    // ------------------------------------------------------------ 脏块集接线（T-E7）

    /// 打字产生的脏块集必须交给壳层（`app.rs` 用它走 `relayout_dirty`）。
    #[test]
    fn test_text_edit_yields_dirty_blocks() {
        let tree = tree_of(vec![
            paragraph("p-0001", "第一段"),
            paragraph("p-0002", "第二段"),
        ]);
        let mut editor = Editor::new(tree).expect("DocMap");
        let res = empty_res();
        let input = input(&res);
        // 初始插入点在块 0 首字节；打一个字 → 只有块 0 脏。
        editor.handle_events(&[egui::Event::Text("补".to_string())], &input);
        let dirty = editor.take_dirty().expect("文本编辑必须产生脏块集");
        assert!(!dirty.escalated(), "纯文本编辑不得升级全量");
        assert_eq!(
            dirty.blocks().iter().copied().collect::<Vec<_>>(),
            vec![0],
            "只改块 0 时脏集必须只有块 0"
        );
        assert!(
            editor.take_dirty().is_none(),
            "取走后必须清空（避免重复重排）"
        );
    }
}
