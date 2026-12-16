#!/usr/bin/env bash
# 卡面 H-14 中文输入闭环冒烟：Rust ABI 事务面（中文插入→撤销→重做）+ Flutter 编辑工作区（IME 提交/命令映射/快捷键）。
set -euo pipefail
cd "$(dirname "$0")/.."
echo "== Rust：matia-abi 命令面/事务面闭环 =="
cargo test -p matia-abi --test commands_abi test_chinese_insert_undo_redo_closed_loop -- --nocapture
echo "== Rust：matia-presenter 命令执行框架（H-4 8 条 + 222 占位） =="
cargo test -p matia-presenter --test commands_exec
echo "== Flutter：编辑工作区（中文 IME 提交/撤销重做/工具栏/快捷键） =="
( cd flutter && flutter test test/editor_workspace_test.dart )
echo "✅ 编辑闭环冒烟通过"
