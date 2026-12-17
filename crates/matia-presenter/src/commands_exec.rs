//! 230 条内置命令的执行框架与最小编辑态（卡面 H-4 P0-8-a）。
//!
//! 内置命令表仍由 [`crate::commands`] 固定（ID / 顺序 / 总数不变）；本模块只提供
//! 统一分发入口 [`execute`]、结果类型 [`CommandOutcome`] 与不依赖任何 UI 的
//! [`EditorState`]。当前 8 条编辑/视图命令接通真实 handler，
//! 其余 222 条返回 [`CommandOutcome::Unimplemented`]（占位语义）。
#![deny(missing_docs)]

use crate::commands::registry;

/// 缩放步长（百分点）。
pub const ZOOM_STEP: u16 = 10;
/// 最大缩放比例（百分点）。
pub const ZOOM_MAX: u16 = 500;
/// 默认缩放比例（百分点）。
pub const DEFAULT_ZOOM: u16 = 100;

/// 已接通真实 handler 的 8 条命令 ID（均存在于 230 条注册表内）。
pub const EXECUTABLE_COMMANDS: [&str; 8] = [
    "edit.cmd00", // 撤销
    "edit.cmd01", // 重做
    "edit.cmd02", // 光标左移
    "edit.cmd03", // 光标右移
    "edit.cmd04", // 上一页
    "edit.cmd05", // 下一页
    "edit.cmd06", // 全选
    "view.cmd00", // 放大
];

/// 一条命令的执行结果（所有 230 条命令共用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandOutcome {
    /// 命令已由真实 handler 执行（状态变化见调用方持有的 [`EditorState`]）。
    Done,
    /// 命令存在于注册表但尚未接通真实 handler（占位语义，状态不变）。
    Unimplemented {
        /// 未接通的命令 ID。
        id: &'static str,
    },
    /// 命令 ID 不在 230 条注册表内（非法 ID，状态不变）。
    Unknown {
        /// 调用方传入的未知 ID。
        id: String,
    },
}

/// 编辑态快照（撤销/重做的单位）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    text: String,
    cursor: usize,
    selection: Option<(usize, usize)>,
}

/// 最小编辑态：文档文本、光标、选区、页码与缩放；不依赖任何 UI。
///
/// 光标与选区都用文档字节偏移表示，始终落在 UTF-8 字符边界上。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorState {
    text: String,
    cursor: usize,
    selection: Option<(usize, usize)>,
    page: usize,
    page_count: usize,
    zoom_percent: u16,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
}

impl Default for EditorState {
    fn default() -> Self {
        Self::new()
    }
}

impl EditorState {
    /// 新建空文档（1 页、缩放 100%、光标在开头）。
    pub fn new() -> Self {
        Self::with_document("", 1)
    }

    /// 用指定文本与页数新建编辑态（页数至少为 1，光标在开头）。
    pub fn with_document(text: impl Into<String>, page_count: usize) -> Self {
        Self {
            text: text.into(),
            cursor: 0,
            selection: None,
            page: 0,
            page_count: page_count.max(1),
            zoom_percent: DEFAULT_ZOOM,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    /// 当前文档文本。
    pub fn text(&self) -> &str {
        &self.text
    }

    /// 当前光标字节偏移。
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// 当前选区（`(start, end)` 字节偏移，`start <= end`）；无选区为 `None`。
    pub fn selection(&self) -> Option<(usize, usize)> {
        self.selection
    }

    /// 当前页码（0 起始）。
    pub fn page(&self) -> usize {
        self.page
    }

    /// 页数（至少为 1）。
    pub fn page_count(&self) -> usize {
        self.page_count
    }

    /// 当前缩放比例（百分点）。
    pub fn zoom_percent(&self) -> u16 {
        self.zoom_percent
    }

    /// 撤销栈深度。
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    /// 重做栈深度。
    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    /// 取当前状态快照。
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.text.clone(),
            cursor: self.cursor,
            selection: self.selection,
        }
    }

    /// 恢复到快照。
    fn restore(&mut self, snapshot: Snapshot) {
        self.text = snapshot.text;
        self.cursor = snapshot.cursor;
        self.selection = snapshot.selection;
    }

    /// 在光标处插入或替换选区。一次撤销同时恢复原文、选区和光标。
    pub fn insert(&mut self, text: &str) {
        let (start, end) = self.selection.unwrap_or((self.cursor, self.cursor));
        if text.is_empty() || self.text.get(start..end).is_none() {
            return;
        }
        let before = self.snapshot();
        self.undo_stack.push(before);
        self.redo_stack.clear();
        self.text.replace_range(start..end, text);
        self.cursor = start + text.len();
        self.selection = None;
    }

    /// 撤销最近一次插入；撤销栈为空时状态不变并返回 `false`。
    pub fn undo(&mut self) -> bool {
        let Some(snapshot) = self.undo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.redo_stack.push(current);
        self.restore(snapshot);
        true
    }

    /// 重做最近一次被撤销的插入；重做栈为空时状态不变并返回 `false`。
    pub fn redo(&mut self) -> bool {
        let Some(snapshot) = self.redo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.undo_stack.push(current);
        self.restore(snapshot);
        true
    }

    /// 光标左移一个字符；有选区时折叠到选区起点。
    pub fn cursor_left(&mut self) {
        if let Some((start, _)) = self.selection.take() {
            self.cursor = start;
            return;
        }
        self.cursor = self
            .text
            .char_indices()
            .rev()
            .find(|(index, _)| *index < self.cursor)
            .map_or(0, |(index, _)| index);
    }

    /// 光标右移一个字符；有选区时折叠到选区终点。
    pub fn cursor_right(&mut self) {
        if let Some((_, end)) = self.selection.take() {
            self.cursor = end;
            return;
        }
        self.cursor = self
            .text
            .char_indices()
            .find(|(index, _)| *index > self.cursor)
            .map_or(self.text.len(), |(index, _)| index);
    }

    /// 上一页（已在首页则不变）。
    pub fn page_up(&mut self) {
        self.page = self.page.saturating_sub(1);
    }

    /// 下一页（已在末页则不变）。
    pub fn page_down(&mut self) {
        let last = self.page_count.saturating_sub(1);
        self.page = self.page.saturating_add(1).min(last);
    }

    /// 全选：选区覆盖整篇文档，光标移到文末。
    pub fn select_all(&mut self) {
        let end = self.text.len();
        self.cursor = end;
        self.selection = Some((0, end));
    }

    /// 放大一档（上限 [`ZOOM_MAX`]）。
    pub fn zoom_in(&mut self) {
        self.zoom_percent = self.zoom_percent.saturating_add(ZOOM_STEP).min(ZOOM_MAX);
    }
}

/// 执行一条内置命令，返回统一结果。
///
/// - 已接通的 8 条命令（见 [`EXECUTABLE_COMMANDS`]）改动 `state` 并返回
///   [`CommandOutcome::Done`]；
/// - 其余已注册命令返回 [`CommandOutcome::Unimplemented`]，不改 `state`；
/// - 不在 230 条注册表内的 ID 返回 [`CommandOutcome::Unknown`]，不改 `state`。
pub fn execute(cmd_id: &str, state: &mut EditorState) -> CommandOutcome {
    let Some(command) = registry().iter().find(|command| command.id == cmd_id) else {
        return CommandOutcome::Unknown {
            id: cmd_id.to_string(),
        };
    };
    match command.id {
        "edit.cmd00" => {
            state.undo();
            CommandOutcome::Done
        }
        "edit.cmd01" => {
            state.redo();
            CommandOutcome::Done
        }
        "edit.cmd02" => {
            state.cursor_left();
            CommandOutcome::Done
        }
        "edit.cmd03" => {
            state.cursor_right();
            CommandOutcome::Done
        }
        "edit.cmd04" => {
            state.page_up();
            CommandOutcome::Done
        }
        "edit.cmd05" => {
            state.page_down();
            CommandOutcome::Done
        }
        "edit.cmd06" => {
            state.select_all();
            CommandOutcome::Done
        }
        "view.cmd00" => {
            state.zoom_in();
            CommandOutcome::Done
        }
        other => CommandOutcome::Unimplemented { id: other },
    }
}
