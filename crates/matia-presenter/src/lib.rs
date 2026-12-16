//! 功能层（闭源）：所有功能只写在这里（ADR-0006）。
//!
//! 壳层（shells/*）不得包含业务逻辑；本 crate 不依赖任何具体 UI 框架。
//!
//! 插件相关：命令 / UI 描述符（[`plugin_desc`]）与动态命令表（[`plugin_cmds`]）
//! 住在这一层——依赖方向是 `matia-plugin → presenter`，**presenter 不得依赖
//! `matia-plugin`**（ADR-0006 / ADR-0019），否则 CLI / FFI 会被迫背 Python 运行时。
#![deny(unsafe_code)] // 开发规范 §8：默认禁止 unsafe（FFI 层除外）
#![deny(missing_docs)]

pub mod capability_api;
pub mod commands;
pub mod commands_exec;
pub mod plugin_api;
pub mod plugin_cmds;
pub mod plugin_desc;
pub mod ui_desc;
pub mod undo;

/// 版本
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
