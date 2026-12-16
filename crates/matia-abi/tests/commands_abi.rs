// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 卡面 H-14 验收测试：编辑命令面与事务面经 ABI 闭环。
use matia_abi::{
    matia_apply_txn, matia_command_invoke, matia_command_list, matia_command_state,
    matia_kernel_close, matia_kernel_open, matia_last_error, MATIA_ERR_INVALID,
    MATIA_ERR_NOT_IMPLEMENTED, MATIA_OK,
};

fn open_kernel() -> u64 {
    // SAFETY: 空文档 + 无字体，合法。
    let k = unsafe { matia_kernel_open(std::ptr::null(), 0, std::ptr::null(), 0) };
    assert_ne!(k, 0);
    k
}

fn state_json(k: u64) -> String {
    let id = b"edit.cmd00";
    let mut len = 0u64;
    // SAFETY: 查询长度（out_len=0、out_ptr=null）。
    let rc =
        unsafe { matia_command_state(k, id.as_ptr(), id.len(), std::ptr::null_mut(), &mut len) };
    assert_eq!(rc, MATIA_OK, "查询 command_state 长度失败");
    assert!(len > 0);
    let mut buf = vec![0u8; len as usize];
    // SAFETY: buf 有 len 字节容量。
    let rc = unsafe { matia_command_state(k, id.as_ptr(), id.len(), buf.as_mut_ptr(), &mut len) };
    assert_eq!(rc, MATIA_OK, "读取 command_state 失败");
    String::from_utf8(buf[..len as usize].to_vec()).expect("state JSON 必须 UTF-8")
}

fn invoke(k: u64, id: &str) -> i32 {
    // SAFETY: id 有效。
    unsafe { matia_command_invoke(k, id.as_ptr(), id.len(), std::ptr::null(), 0) }
}

#[test]
fn test_command_list_returns_230_ids_two_phase() {
    let k = open_kernel();
    let mut len = 0u64;
    // SAFETY: 两阶段查询长度。
    let rc = unsafe { matia_command_list(k, std::ptr::null_mut(), &mut len) };
    assert_eq!(rc, MATIA_OK);
    assert!(len > 230 * 8);
    let mut buf = vec![0u8; len as usize];
    // SAFETY: buf 有容量。
    let rc = unsafe { matia_command_list(k, buf.as_mut_ptr(), &mut len) };
    assert_eq!(rc, MATIA_OK);
    let text = String::from_utf8(buf[..len as usize].to_vec()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 230, "命令列表必须恰好 230 条");
    assert_eq!(lines[0], "file.cmd00");
    assert!(lines.contains(&"edit.cmd00"));
    assert!(lines.contains(&"view.cmd00"));
    // 容量不足：返回 -8001，且回写所需长度。
    let mut short_len = 8u64;
    let mut short_buf = [0u8; 8];
    // SAFETY: short_buf 8 字节。
    let rc = unsafe { matia_command_list(k, short_buf.as_mut_ptr(), &mut short_len) };
    assert_eq!(rc, MATIA_ERR_INVALID);
    assert_eq!(short_len, len);
    // SAFETY: 关闭句柄。
    assert_eq!(unsafe { matia_kernel_close(k) }, MATIA_OK);
}

#[test]
fn test_chinese_insert_undo_redo_closed_loop() {
    let k = open_kernel();
    let text = "中文输入闭环";
    // SAFETY: text 有效。
    let rc = unsafe { matia_apply_txn(k, text.as_ptr(), text.len()) };
    assert_eq!(rc, MATIA_OK);
    let s = state_json(k);
    assert!(s.contains("\"text\":\"中文输入闭环\""), "state={s}");
    assert!(s.contains("\"cursor\":18"), "光标应落在 18 字节处: {s}");
    assert!(s.contains("\"undo_depth\":1"), "state={s}");

    assert_eq!(invoke(k, "edit.cmd00"), MATIA_OK, "撤销");
    let s = state_json(k);
    assert!(s.contains("\"text\":\"\""), "撤销后文本应为空: {s}");
    assert!(s.contains("\"redo_depth\":1"), "state={s}");

    assert_eq!(invoke(k, "edit.cmd01"), MATIA_OK, "重做");
    let s = state_json(k);
    assert!(
        s.contains("\"text\":\"中文输入闭环\""),
        "重做后文本应还原: {s}"
    );
    assert!(s.contains("\"undo_depth\":1"), "state={s}");
    // SAFETY: 关闭句柄。
    assert_eq!(unsafe { matia_kernel_close(k) }, MATIA_OK);
}

#[test]
fn test_cursor_selection_and_zoom_commands() {
    let k = open_kernel();
    let text = "中文ab";
    // SAFETY: text 有效。
    assert_eq!(
        unsafe { matia_apply_txn(k, text.as_ptr(), text.len()) },
        MATIA_OK
    );
    // 光标在末尾（8 字节）：左移 → 7（b 的起点）；全选 → [0,8]；放大 → 110。
    assert_eq!(invoke(k, "edit.cmd02"), MATIA_OK);
    let s = state_json(k);
    assert!(s.contains("\"cursor\":7"), "左移一字符应到 b 的起点: {s}");
    assert_eq!(invoke(k, "edit.cmd06"), MATIA_OK, "全选");
    let s = state_json(k);
    assert!(s.contains("\"selection\":[0,8]"), "state={s}");
    assert_eq!(invoke(k, "view.cmd00"), MATIA_OK);
    let s = state_json(k);
    assert!(s.contains("\"zoom_percent\":110"), "state={s}");
    // SAFETY: 关闭句柄。
    assert_eq!(unsafe { matia_kernel_close(k) }, MATIA_OK);
}

#[test]
fn test_unimplemented_and_unknown_commands_report_error_codes() {
    let k = open_kernel();
    assert_eq!(invoke(k, "file.cmd00"), MATIA_ERR_NOT_IMPLEMENTED);
    assert_eq!(unsafe { matia_last_error(k) }, 8002);
    assert_eq!(invoke(k, "no.such.cmd"), MATIA_ERR_INVALID);
    assert_eq!(unsafe { matia_last_error(k) }, 8001);
    let id = b"no.such.cmd";
    let mut len = 0u64;
    // SAFETY: 查询非法 ID。
    let rc =
        unsafe { matia_command_state(k, id.as_ptr(), id.len(), std::ptr::null_mut(), &mut len) };
    assert_eq!(rc, MATIA_ERR_INVALID);
    assert_eq!(unsafe { matia_last_error(k) }, 8001);
    // 非法 UTF-8 事务被拒。
    let bad = [0xFFu8, 0xFE];
    // SAFETY: bad 2 字节。
    let rc = unsafe { matia_apply_txn(k, bad.as_ptr(), bad.len()) };
    assert_eq!(rc, MATIA_ERR_INVALID);
    assert_eq!(unsafe { matia_last_error(k) }, 8001);
    // 未注册句柄也拒绝。
    // SAFETY: 句柄 0 始终非法。
    let rc = unsafe { matia_command_invoke(0, id.as_ptr(), id.len(), std::ptr::null(), 0) };
    assert_eq!(rc, MATIA_ERR_INVALID);
    // SAFETY: 关闭句柄。
    assert_eq!(unsafe { matia_kernel_close(k) }, MATIA_OK);
}
