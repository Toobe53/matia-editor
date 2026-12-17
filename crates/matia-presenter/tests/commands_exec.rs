// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 卡面 H-4 P0-8-a 验收测试：命令执行框架 + 首批 8 条编辑命令 + 占位语义。
use matia_presenter::commands::{registry, COMMAND_COUNT, GROUPS};
use matia_presenter::commands_exec::{
    execute, CommandOutcome, EditorState, EXECUTABLE_COMMANDS, ZOOM_MAX, ZOOM_STEP,
};

// ------------------------------------------------------------ 8 条真实命令各 1 用例

#[test]
fn test_undo_command_restores_previous_state() {
    let mut state = EditorState::with_document("正文", 1);
    state.insert("前");
    assert_eq!(state.text(), "前正文");
    assert_eq!(state.cursor(), 3);
    assert_eq!(state.undo_depth(), 1);

    assert_eq!(execute("edit.cmd00", &mut state), CommandOutcome::Done);
    assert_eq!(state.text(), "正文", "撤销必须还原插入前文本");
    assert_eq!(state.cursor(), 0, "撤销必须还原插入前光标");
    assert_eq!(state.undo_depth(), 0);
    assert_eq!(state.redo_depth(), 1);

    // 空撤销栈：命令仍算已执行，但状态不变（不 panic）。
    assert_eq!(execute("edit.cmd00", &mut state), CommandOutcome::Done);
    assert_eq!(state.text(), "正文");
    assert_eq!(state.cursor(), 0);
}

#[test]
fn test_redo_command_reapplies_undone_insert() {
    let mut state = EditorState::with_document("正文", 1);
    state.insert("前");
    assert_eq!(execute("edit.cmd00", &mut state), CommandOutcome::Done);
    assert_eq!(state.text(), "正文");

    assert_eq!(execute("edit.cmd01", &mut state), CommandOutcome::Done);
    assert_eq!(state.text(), "前正文", "重做必须重放被撤销的插入");
    assert_eq!(state.cursor(), 3, "重做必须还原插入后光标");
    assert_eq!(state.undo_depth(), 1);
    assert_eq!(state.redo_depth(), 0);

    // 空重做栈：状态不变。
    assert_eq!(execute("edit.cmd01", &mut state), CommandOutcome::Done);
    assert_eq!(state.text(), "前正文");
}

#[test]
fn test_cursor_left_command_moves_by_char() {
    let mut state = EditorState::with_document("中文ab", 1);
    // 用右移把光标放到"b"之后（字节偏移 7）。
    assert_eq!(execute("edit.cmd03", &mut state), CommandOutcome::Done);
    assert_eq!(execute("edit.cmd03", &mut state), CommandOutcome::Done);
    assert_eq!(execute("edit.cmd03", &mut state), CommandOutcome::Done);
    assert_eq!(state.cursor(), 7);

    assert_eq!(execute("edit.cmd02", &mut state), CommandOutcome::Done);
    assert_eq!(state.cursor(), 6, "左移一字符（'b' 的起点）");
    // 选区折叠到选区起点。
    state.select_all();
    assert_eq!(state.selection(), Some((0, 8)));
    assert_eq!(execute("edit.cmd02", &mut state), CommandOutcome::Done);
    assert_eq!(state.cursor(), 0);
    assert_eq!(state.selection(), None);
}

#[test]
fn test_cursor_right_command_moves_by_char() {
    let mut state = EditorState::with_document("中文ab", 1);
    assert_eq!(state.cursor(), 0);

    assert_eq!(execute("edit.cmd03", &mut state), CommandOutcome::Done);
    assert_eq!(state.cursor(), 3, "右移一字符（中文占 3 字节）");
    assert_eq!(execute("edit.cmd03", &mut state), CommandOutcome::Done);
    assert_eq!(state.cursor(), 6);
    assert_eq!(execute("edit.cmd03", &mut state), CommandOutcome::Done);
    assert_eq!(state.cursor(), 7);
    assert_eq!(execute("edit.cmd03", &mut state), CommandOutcome::Done);
    assert_eq!(state.cursor(), 8, "到文末后停住");
    assert_eq!(execute("edit.cmd03", &mut state), CommandOutcome::Done);
    assert_eq!(state.cursor(), 8);
}

#[test]
fn test_page_up_command_clamps_at_first_page() {
    let mut state = EditorState::with_document("", 5);
    assert_eq!(state.page(), 0);
    for _ in 0..2 {
        assert_eq!(execute("edit.cmd05", &mut state), CommandOutcome::Done);
    }
    assert_eq!(state.page(), 2);

    assert_eq!(execute("edit.cmd04", &mut state), CommandOutcome::Done);
    assert_eq!(state.page(), 1);
    assert_eq!(execute("edit.cmd04", &mut state), CommandOutcome::Done);
    assert_eq!(state.page(), 0);
    // 首页再上翻必须停在 0。
    assert_eq!(execute("edit.cmd04", &mut state), CommandOutcome::Done);
    assert_eq!(state.page(), 0);
}

#[test]
fn test_page_down_command_clamps_at_last_page() {
    let mut state = EditorState::with_document("", 3);
    assert_eq!(execute("edit.cmd05", &mut state), CommandOutcome::Done);
    assert_eq!(state.page(), 1);
    assert_eq!(execute("edit.cmd05", &mut state), CommandOutcome::Done);
    assert_eq!(state.page(), 2);
    // 末页再下翻必须停在 2。
    assert_eq!(execute("edit.cmd05", &mut state), CommandOutcome::Done);
    assert_eq!(state.page(), 2);
}

#[test]
fn test_select_all_command_selects_whole_document() {
    let mut state = EditorState::with_document("中文", 1);
    assert_eq!(state.selection(), None);
    assert_eq!(execute("edit.cmd06", &mut state), CommandOutcome::Done);
    assert_eq!(state.selection(), Some((0, 6)), "选区覆盖全部字节");
    assert_eq!(state.cursor(), 6, "光标移到文末");
}

#[test]
fn selected_text_is_replaced_in_one_undoable_edit() {
    let original = "原文🌙abc";
    let mut state = EditorState::with_document(original, 1);
    assert_eq!(execute("edit.cmd06", &mut state), CommandOutcome::Done);
    state.insert("新字🦀");
    assert_eq!(state.text(), "新字🦀");
    assert_eq!(state.cursor(), "新字🦀".len());
    assert_eq!(state.selection(), None);
    assert_eq!(state.undo_depth(), 1);
    assert!(state.undo());
    assert_eq!(state.text(), original);
    assert_eq!(state.selection(), Some((0, original.len())));
    assert_eq!(state.cursor(), original.len());
    assert!(state.redo());
    assert_eq!(state.text(), "新字🦀");
    assert_eq!(state.selection(), None);
    assert!(state.undo());
    state.insert("另一次");
    assert_eq!(state.text(), "另一次");
    assert!(!state.redo());
}

#[test]
fn test_zoom_in_command_steps_and_clamps() {
    let mut state = EditorState::new();
    assert_eq!(state.zoom_percent(), 100);
    assert_eq!(execute("view.cmd00", &mut state), CommandOutcome::Done);
    assert_eq!(state.zoom_percent(), 100 + ZOOM_STEP);
    for _ in 0..1000 {
        assert_eq!(execute("view.cmd00", &mut state), CommandOutcome::Done);
    }
    assert_eq!(state.zoom_percent(), ZOOM_MAX, "缩放上限必须钉死");
}

// ------------------------------------------------------------ 占位语义与未知 ID

#[test]
fn test_unimplemented_placeholder_for_remaining_commands() {
    let mut state = EditorState::with_document("正文", 3);
    state.insert("前");
    state.select_all();
    let before = state.clone();

    let mut done = 0usize;
    let mut unimplemented = 0usize;
    for cmd in registry() {
        let outcome = execute(cmd.id, &mut state);
        if EXECUTABLE_COMMANDS.contains(&cmd.id) {
            assert_eq!(outcome, CommandOutcome::Done, "{} 应已接通", cmd.id);
            done += 1;
        } else {
            assert_eq!(
                outcome,
                CommandOutcome::Unimplemented { id: cmd.id },
                "{} 应保持未接通占位语义",
                cmd.id
            );
            unimplemented += 1;
        }
    }
    assert_eq!(done, 8, "真实接通命令恰好 8 条");
    assert_eq!(unimplemented, 222, "其余 222 条必须全部返回占位结果");

    // 占位命令不得修改编辑态：只跑未接通的 222 条再做快照对比。
    let mut untouched = before.clone();
    for cmd in registry() {
        if !EXECUTABLE_COMMANDS.contains(&cmd.id) {
            assert_eq!(
                execute(cmd.id, &mut untouched),
                CommandOutcome::Unimplemented { id: cmd.id }
            );
        }
    }
    assert_eq!(untouched, before, "未接通命令不得改动编辑态");
}

#[test]
fn test_unknown_command_id_rejected() {
    let mut state = EditorState::with_document("正文", 1);
    let before = state.clone();

    for id in ["file.cmd18", "nobody.cmd00", "", "plugin.com.example.x"] {
        assert_eq!(
            execute(id, &mut state),
            CommandOutcome::Unknown { id: id.to_string() },
            "{id} 不在 230 条注册表内，必须返回 Unknown"
        );
    }
    assert_eq!(state, before, "未知 ID 不得改动编辑态");
}

// ------------------------------------------------------------ registry 快照不变

#[test]
fn test_registry_snapshot_unchanged() {
    assert_eq!(COMMAND_COUNT, 230);
    assert_eq!(registry().len(), 230);
    let sum: usize = GROUPS.iter().map(|(_, n)| *n).sum();
    assert_eq!(sum, 230, "GROUPS 之和不变");

    let ids: Vec<&str> = registry().iter().map(|cmd| cmd.id).collect();
    assert_eq!(ids.first().copied(), Some("file.cmd00"), "首条不变");
    assert_eq!(ids.last().copied(), Some("help.cmd11"), "末条不变");
    let mut expected = Vec::new();
    for (group, n) in GROUPS {
        for i in 0..*n {
            expected.push(format!("{group}.cmd{i:02}"));
        }
    }
    let expected: Vec<&str> = expected.iter().map(String::as_str).collect();
    assert_eq!(ids, expected, "ID 与顺序必须与 GROUPS 推导完全一致");

    // 8 条真实命令都必须是注册表里的合法 ID 且互不重复。
    let mut real: Vec<&str> = EXECUTABLE_COMMANDS.to_vec();
    assert_eq!(real.len(), 8);
    for id in &real {
        assert!(ids.contains(id), "{id} 必须在 230 条注册表内");
    }
    real.sort_unstable();
    real.dedup();
    assert_eq!(real.len(), 8, "8 条真实命令 ID 必须互不重复");
}
