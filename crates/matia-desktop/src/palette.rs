// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 命令面板（D-20 第 4 条）：状态机 + 过滤 + 执行规则 + 快捷键常量。
//!
//! 契约：`docs/dev/shell-ui-spec.md` §3。
//!
//! - **快捷键**：`Ctrl/Cmd+Shift+P` 打开/关闭；`Esc` 关闭（[`is_open_shortcut`] /
//!   [`is_close_shortcut`] 是唯一判定点，壳层不许另写一套）。
//! - **候选**：`matia_presenter::commands::registry()` 的 230 条占位命令，**加上**
//!   今天已实现的 4 条命令（`file.open` / `file.export.pdf` / `file.save` /
//!   `file.save_as`）—— 这些是活动栏/菜单的按钮动作，不在 230 条占位表里；不加进
//!   候选的话，命令面板永远执行不到"已实现"命令。
//!   插件命令（`PluginCommandTable`）追加在内置命令之后：**不进** 230 条内置表
//!   （ADR-0019 / T-064），只在过滤命中时出现。
//! - **过滤**：`id` 与本地化标题的**大小写不敏感子串**匹配（无新依赖、不做模糊打分）；
//!   最多 [`MAX_VISIBLE`] 条；空输入取前 [`MAX_VISIBLE`] 条。
//! - **执行**：已实现命令执行对应动作；其余占位命令**不静默失败**——面板关闭并给出
//!   [`NOT_IMPLEMENTED_NOTICE`] 提示（由壳层写进状态栏/底部面板）。插件命令**运行时
//!   未接入**（S-20）：面板同样关闭，但提示逐字是 [`PLUGIN_RUNTIME_UNAVAILABLE_NOTICE`]，
//!   **不假装执行成功**。

use eframe::egui;
use matia_i18n::{t, Lang};
use matia_presenter::commands::{registry, Command};
use matia_presenter::plugin_cmds::PluginCommand;

/// 命令面板最多显示的条数（spec §3）。
pub(crate) const MAX_VISIBLE: usize = 12;

/// 打开/关闭命令面板的快捷键文案（与 [`is_open_shortcut`] 的语义一一对应）。
///
/// 语义 = "命令键 + Shift + P"：macOS 上命令键是 ⌘、其它平台是 Ctrl，
/// 统一用 egui 的 `Modifiers::command` 表达（不区分平台）。
pub(crate) const OPEN_SHORTCUT_LABEL: &str = "Ctrl/Cmd+Shift+P";

/// 打开/关闭命令面板的键（与 [`OPEN_SHORTCUT_LABEL`] 配套）。
pub(crate) const OPEN_SHORTCUT_KEY: egui::Key = egui::Key::P;

/// 关闭命令面板的键（spec §3：Esc 关闭）。
pub(crate) const CLOSE_SHORTCUT_KEY: egui::Key = egui::Key::Escape;

/// 占位命令的提示（spec §3：**不静默失败**）。
pub(crate) const NOT_IMPLEMENTED_NOTICE: &str = "未实现（占位命令）";

/// 插件命令的提示（任务书：真实 Python/wasm 运行时未接入，见 S-20；**不静默**）。
pub(crate) const PLUGIN_RUNTIME_UNAVAILABLE_NOTICE: &str = "插件运行时未接入（S-20）";

/// 今天已实现的命令（不在 230 条占位表里；`title_key` 直接就是 i18n 键）。
///
/// `file.save_as` 今天**没有** i18n 键（`matia-i18n` 的 8 条壳文案只到 `file.save`；
/// 该 crate 不在 R-50 写域，由 i18n owner 补 5 语键）。缺键时 `t()` 回退成键名，
/// 面板会显示 `file.save_as` 字面量——这是**已知的显式缺口**，不静默假装有译文。
pub(crate) const IMPLEMENTED_COMMANDS: [Command; 4] = [
    Command {
        id: "file.open",
        title_key: "file.open",
    },
    Command {
        id: "file.export.pdf",
        title_key: "file.export.pdf",
    },
    Command {
        id: "file.save",
        title_key: "file.save",
    },
    Command {
        id: "file.save_as",
        title_key: "file.save_as",
    },
];

/// 命令面板的一条候选项：内置命令（'static 注册表）或插件命令（运行期数据）。
///
/// 插件命令是**借用**的（`&PluginCommand` 的生命周期跟插件表走），所以不能像内置命令
/// 那样返回 `&'static`：过滤结果的类型必须同时承载两种来源。
#[derive(Debug, Clone, Copy)]
pub(crate) enum PaletteCommand<'a> {
    /// 内置命令（`IMPLEMENTED_COMMANDS` 或 `registry()` 的 230 条占位命令）
    Builtin(&'static Command),
    /// 已加载插件的命令（`PluginCommandTable`）
    Plugin(&'a PluginCommand),
}

impl<'a> PaletteCommand<'a> {
    /// 命令 id（插件命令是 `plugin.<plugin_id>.<name>` 形状，T-064）。
    pub(crate) fn id(self) -> &'a str {
        match self {
            Self::Builtin(command) => command.id,
            Self::Plugin(command) => &command.id,
        }
    }

    /// 本地化标题：内置命令走 i18n 表；插件命令按 `locale → en → "*" → id` 回落。
    pub(crate) fn title(self, lang: Lang) -> String {
        match self {
            Self::Builtin(command) => t(lang, command.title_key).to_string(),
            Self::Plugin(command) => command.title_for(locale(lang)).to_string(),
        }
    }

    /// 执行类别（内置命令按 id；插件命令一律"运行时未接入"，S-20）。
    pub(crate) fn action(self) -> CommandAction {
        match self {
            Self::Builtin(command) => action_for(command),
            Self::Plugin(_) => CommandAction::PluginRuntimeUnavailable,
        }
    }
}

/// `matia_i18n::Lang` → 插件命令标题里的 locale 标签（§8.1 的回落键）。
fn locale(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhHans => "zh-Hans",
        Lang::En => "en",
        Lang::Ja => "ja",
        Lang::Ko => "ko",
        Lang::Ar => "ar",
    }
}

/// 过滤是否命中：`id` 或本地化标题含 `needle`（大小写不敏感）。
fn matches(cmd: &Command, needle: &str, lang: Lang) -> bool {
    if needle.is_empty() {
        return true;
    }
    cmd.id.to_lowercase().contains(needle) || t(lang, cmd.title_key).to_lowercase().contains(needle)
}

/// 插件命令是否命中：`id` 或本地化标题含 `needle`（大小写不敏感，与内置命令同口径）。
fn matches_plugin(cmd: &PluginCommand, needle: &str, lang: Lang) -> bool {
    if needle.is_empty() {
        return true;
    }
    cmd.id.to_lowercase().contains(needle)
        || cmd.title_for(locale(lang)).to_lowercase().contains(needle)
}

/// 命令面板候选过滤（纯函数，无状态）：内容 = 已实现 4 条 + `registry()` 230 条
/// + 传入的插件命令（追加在内置命令之后）。
///
/// 顺序确定：已实现命令在前（空输入时用户先看到能用的命令），随后按 `registry()` 的
/// 固定顺序（`file.cmd00` → …），最后是插件命令（按插件表注册顺序）。最多
/// [`MAX_VISIBLE`] 条（空输入时 12 条会被内置命令占满——插件命令靠**搜索**命中）。
pub(crate) fn filter_commands<'a>(
    query: &str,
    lang: Lang,
    plugin_commands: &'a [&'a PluginCommand],
) -> Vec<PaletteCommand<'a>> {
    let needle = query.trim().to_lowercase();
    let mut out: Vec<PaletteCommand<'a>> = Vec::with_capacity(MAX_VISIBLE);
    for cmd in IMPLEMENTED_COMMANDS.iter().chain(registry().iter()) {
        if out.len() >= MAX_VISIBLE {
            return out;
        }
        if matches(cmd, &needle, lang) {
            out.push(PaletteCommand::Builtin(cmd));
        }
    }
    for &cmd in plugin_commands {
        if out.len() >= MAX_VISIBLE {
            break;
        }
        if matches_plugin(cmd, &needle, lang) {
            out.push(PaletteCommand::Plugin(cmd));
        }
    }
    out
}

/// 命令的执行类别（spec §3 的执行规则）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommandAction {
    /// `file.open`：打开文档（壳层动作）
    OpenDocument,
    /// `file.export.pdf`：导出 PDF（壳层动作）
    ExportPdf,
    /// `file.save`：保存当前文档（壳层动作，Ctrl/Cmd+S 同一条落点）
    Save,
    /// `file.save_as`：另存为（壳层动作，打开壳内路径输入框）
    SaveAs,
    /// 占位命令：不执行，只给 [`NOT_IMPLEMENTED_NOTICE`]
    NotImplemented,
    /// 插件命令：真实运行时未接入（S-20），只给 [`PLUGIN_RUNTIME_UNAVAILABLE_NOTICE`]
    PluginRuntimeUnavailable,
}

/// 按命令 id 决定执行类别（**只认这四个已实现 id**）。
pub(crate) fn action_for(cmd: &Command) -> CommandAction {
    match cmd.id {
        "file.open" => CommandAction::OpenDocument,
        "file.export.pdf" => CommandAction::ExportPdf,
        "file.save" => CommandAction::Save,
        "file.save_as" => CommandAction::SaveAs,
        _ => CommandAction::NotImplemented,
    }
}

/// 快捷键判定：`key` + `modifiers` 是否是"打开/关闭命令面板"（Ctrl/Cmd+Shift+P）。
///
/// 只认 `command`（跨平台语义），**不认**单独的 `ctrl`：在 macOS 上 Ctrl+Shift+P
/// 不该触发（那是 emacs 风格的按键，不是命令面板的约定值）。
pub(crate) fn is_open_shortcut(key: egui::Key, modifiers: &egui::Modifiers) -> bool {
    key == OPEN_SHORTCUT_KEY && modifiers.command && modifiers.shift && !modifiers.alt
}

/// 快捷键判定：是否是"关闭命令面板"（Esc）。
pub(crate) fn is_close_shortcut(key: egui::Key) -> bool {
    key == CLOSE_SHORTCUT_KEY
}

/// 命令面板状态机：开/关 + 输入串 + 高亮行。
///
/// **不是** UI 代码：壳层（`app.rs`）负责把它的状态画出来；这里只维护不变量
/// （输入变化 → 高亮归零；执行/关闭 → 清空输入）。
#[derive(Debug, Clone, Default)]
pub(crate) struct CommandPalette {
    open: bool,
    query: String,
    selected: usize,
}

impl CommandPalette {
    /// 关闭态的空面板。
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// 是否展开。
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// 当前输入串（只读）。
    pub(crate) fn query(&self) -> &str {
        &self.query
    }

    /// 当前高亮行下标（始终在 `0..results.len()` 内；空结果时是 0）。
    pub(crate) fn selected(&self) -> usize {
        self.selected
    }

    /// 打开（清空输入与高亮）。
    pub(crate) fn open(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
    }

    /// 关闭（清空输入与高亮）。
    pub(crate) fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.selected = 0;
    }

    /// 改输入串：高亮归零（过滤结果变了，旧下标没有意义）。
    pub(crate) fn set_query(&mut self, query: &str) {
        if self.query != query {
            self.query.clear();
            self.query.push_str(query);
            self.selected = 0;
        }
    }

    /// 设置高亮行（会被夹到合法范围）。
    pub(crate) fn set_selected(&mut self, index: usize) {
        self.selected = index;
    }

    /// 上下移动高亮（`len` = 当前过滤结果条数；空结果不动）。
    pub(crate) fn move_selection(&mut self, delta: isize, len: usize) {
        if len == 0 {
            self.selected = 0;
            return;
        }
        let last = len.saturating_sub(1);
        self.selected = self.selected.min(last);
        let next = if delta < 0 {
            self.selected.saturating_sub(delta.unsigned_abs())
        } else {
            self.selected.saturating_add(delta as usize).min(last)
        };
        self.selected = next.min(last);
    }

    /// 当前过滤结果（顺序由 [`filter_commands`] 决定）。
    pub(crate) fn results<'a>(
        &self,
        lang: Lang,
        plugin_commands: &'a [&'a PluginCommand],
    ) -> Vec<PaletteCommand<'a>> {
        filter_commands(&self.query, lang, plugin_commands)
    }

    /// 当前高亮的命令（高亮下标越界 → `None`，不 panic）。
    pub(crate) fn selected_command<'a>(
        &self,
        lang: Lang,
        plugin_commands: &'a [&'a PluginCommand],
    ) -> Option<PaletteCommand<'a>> {
        self.results(lang, plugin_commands)
            .get(self.selected)
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids<'a>(cmds: &'a [PaletteCommand<'a>]) -> Vec<&'a str> {
        cmds.iter().map(|c| c.id()).collect()
    }

    #[test]
    fn test_command_palette_shortcut_registered() {
        // 文案常量 == "Ctrl/Cmd+Shift+P"（语义：command + shift + P）。
        assert_eq!(
            OPEN_SHORTCUT_LABEL, "Ctrl/Cmd+Shift+P",
            "命令面板快捷键文案必须是 Ctrl/Cmd+Shift+P"
        );
        assert_eq!(OPEN_SHORTCUT_KEY, egui::Key::P);
        assert_eq!(CLOSE_SHORTCUT_KEY, egui::Key::Escape);

        // 正例：Command+Shift+P（mac ⌘ / 其它平台 Ctrl 都映射到 `command`）。
        assert!(is_open_shortcut(
            egui::Key::P,
            &egui::Modifiers {
                command: true,
                shift: true,
                ..egui::Modifiers::NONE
            }
        ));
        // 负控制：缺 Shift / 缺 command / 带 Alt / 换键 —— 一律不触发。
        assert!(
            !is_open_shortcut(egui::Key::P, &egui::Modifiers::COMMAND),
            "缺 Shift 不得打开命令面板（那是 Ctrl+P = 打印/文件跳转的位）"
        );
        assert!(
            !is_open_shortcut(
                egui::Key::P,
                &egui::Modifiers {
                    shift: true,
                    ..egui::Modifiers::NONE
                }
            ),
            "缺命令键不得打开命令面板"
        );
        assert!(
            !is_open_shortcut(
                egui::Key::P,
                &egui::Modifiers {
                    command: true,
                    shift: true,
                    alt: true,
                    ..egui::Modifiers::NONE
                }
            ),
            "带 Alt 不得打开命令面板"
        );
        assert!(
            !is_open_shortcut(
                egui::Key::O,
                &egui::Modifiers {
                    command: true,
                    shift: true,
                    ..egui::Modifiers::NONE
                }
            ),
            "Ctrl/Cmd+Shift+O 不得打开命令面板"
        );
        // Esc 关闭；别的键不关闭。
        assert!(is_close_shortcut(egui::Key::Escape));
        for key in [
            egui::Key::Enter,
            egui::Key::P,
            egui::Key::ArrowDown,
            egui::Key::Space,
        ] {
            assert!(!is_close_shortcut(key), "{key:?} 不得关闭命令面板");
        }
    }

    #[test]
    fn test_command_palette_filter_contents() {
        // 空输入 = 前 12 条（已实现 4 条 + registry 前 8 条；R-50③ 扩了 save/save_as）。
        let all = filter_commands("", Lang::ZhHans, &[]);
        assert_eq!(all.len(), MAX_VISIBLE, "空输入的候选必须正好 12 条");
        assert_eq!(
            ids(&all),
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
            "空输入的 12 条必须是已实现 4 条 + file 组前 8 条"
        );

        // 标题过滤（中文）："导出" 只能命中 Export PDF 这一条（内容等式，不是数量）。
        let exported = filter_commands("导出", Lang::ZhHans, &[]);
        assert_eq!(
            ids(&exported),
            vec!["file.export.pdf"],
            "过滤\"导出\"必须只命中 file.export.pdf"
        );
        // 大小写不敏感：PDF / pdf / pDf 结果相同。
        for q in ["PDF", "pdf", "pDf"] {
            assert_eq!(
                ids(&filter_commands(q, Lang::ZhHans, &[])),
                vec!["file.export.pdf"],
                "查询 {q:?} 必须大小写不敏感地命中 file.export.pdf"
            );
        }
        // id 过滤：file.open 的 id 命中。
        assert_eq!(
            ids(&filter_commands("file.open", Lang::ZhHans, &[])),
            vec!["file.open"]
        );

        // 标题过滤（英文，证明查的是本地化标题而不是硬编码中文）。
        let english = filter_commands("export pdf", Lang::En, &[]);
        assert_eq!(ids(&english), vec!["file.export.pdf"], "英文标题必须可过滤");
        let en_file = filter_commands("file command 00", Lang::En, &[]);
        assert_eq!(
            ids(&en_file),
            vec!["file.cmd00"],
            "英文标题 file command 00 必须命中"
        );

        // 不存在的查询 → 空（不是"退回全部"）。
        assert!(filter_commands("没有任何命令叫这个名字", Lang::ZhHans, &[]).is_empty());

        // 上限：宽查询命中 >12 条时只取前 12；且前两条是已实现命令。
        let file_cmds = filter_commands("file.", Lang::ZhHans, &[]);
        assert_eq!(file_cmds.len(), MAX_VISIBLE, "结果必须被截到 12 条");
        assert_eq!(file_cmds[0].id(), "file.open");
        assert_eq!(file_cmds[1].id(), "file.export.pdf");
    }

    #[test]
    fn test_command_palette_state_machine() {
        let mut palette = CommandPalette::new();
        assert!(!palette.is_open(), "初始必须是关闭态");
        palette.open();
        assert!(palette.is_open());
        assert_eq!(palette.query(), "", "打开时必须清空输入");
        assert_eq!(palette.selected(), 0);

        // 输入变化 → 高亮归零；越界的 set_selected 在 move 时被夹回。
        palette.set_selected(5);
        palette.set_query("导出");
        assert_eq!(palette.selected(), 0, "输入变化必须让高亮归零");
        let results = palette.results(Lang::ZhHans, &[]);
        assert_eq!(ids(&results), vec!["file.export.pdf"]);
        assert_eq!(
            palette.selected_command(Lang::ZhHans, &[]).map(|c| c.id()),
            Some("file.export.pdf"),
            "高亮命令必须是当前过滤结果里的那一条"
        );
        palette.move_selection(1, results.len());
        assert_eq!(palette.selected(), 0, "只有 1 条结果时下移不得越界");
        palette.move_selection(-1, results.len());
        assert_eq!(palette.selected(), 0, "只有 1 条结果时上移不得越界");

        // 多结果上下移动 + 两端夹取。
        palette.set_query("");
        let n = palette.results(Lang::ZhHans, &[]).len();
        palette.move_selection(1, n);
        assert_eq!(palette.selected(), 1);
        palette.move_selection(3, n);
        assert_eq!(palette.selected(), 4);
        palette.move_selection(-100, n);
        assert_eq!(palette.selected(), 0, "上移必须在 0 处夹住");
        palette.move_selection(1000, n);
        assert_eq!(palette.selected(), n - 1, "下移必须在末条夹住");

        // 关闭清空输入；再打开是干净状态。
        palette.set_query("abc");
        palette.close();
        assert!(!palette.is_open());
        assert_eq!(palette.query(), "", "关闭必须清空输入");
        palette.open();
        assert!(palette.is_open());
        assert_eq!(palette.query(), "", "重新打开必须是干净输入");
        assert_eq!(palette.selected(), 0);

        // 执行类别：只有两个已实现 id 不是占位。
        let cmd = |id: &'static str| Command { id, title_key: id };
        assert_eq!(action_for(&cmd("file.open")), CommandAction::OpenDocument);
        assert_eq!(
            action_for(&cmd("file.export.pdf")),
            CommandAction::ExportPdf
        );
        assert_eq!(
            action_for(&cmd("file.cmd00")),
            CommandAction::NotImplemented
        );
        assert_eq!(
            action_for(&cmd("edit.cmd03")),
            CommandAction::NotImplemented
        );
        assert_eq!(NOT_IMPLEMENTED_NOTICE, "未实现（占位命令）");
        // 已实现命令必须真的在候选里（否则面板执行不到它们）。
        let all = filter_commands("", Lang::ZhHans, &[]);
        assert!(
            all.iter().any(|c| c.id() == "file.open")
                && all.iter().any(|c| c.id() == "file.export.pdf"),
            "已实现命令必须出现在命令面板候选里"
        );

        // 插件命令：能过滤到、标题按 locale 回落、执行类别是"运行时未接入"（不静默）。
        let plugin_command = PluginCommand {
            id: "plugin.com.example.jiaofu.renumber".to_string(),
            plugin_id: "com.example.jiaofu".to_string(),
            title: std::collections::BTreeMap::from([
                ("zh-Hans".to_string(), "重编号题目".to_string()),
                ("en".to_string(), "Renumber".to_string()),
            ]),
            group: None,
            icon: None,
            shortcut: None,
            when: None,
        };
        let plugin_refs = [&plugin_command];
        let hit = filter_commands("renumber", Lang::ZhHans, &plugin_refs);
        assert_eq!(
            ids(&hit),
            vec!["plugin.com.example.jiaofu.renumber"],
            "插件命令必须能被命令面板过滤到（id 子串）"
        );
        assert_eq!(
            hit[0].title(Lang::ZhHans),
            "重编号题目",
            "插件命令标题必须按 locale 回落取到中文文案"
        );
        assert_eq!(
            hit[0].action(),
            CommandAction::PluginRuntimeUnavailable,
            "插件命令的执行类别必须是 PluginRuntimeUnavailable"
        );
        assert_eq!(
            PLUGIN_RUNTIME_UNAVAILABLE_NOTICE, "插件运行时未接入（S-20）",
            "插件命令的提示文案必须逐字等于任务书要求"
        );
    }
}
