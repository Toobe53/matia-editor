//! 功能层（闭源）：所有功能只写在这里（ADR-0006）。
//!
//! 壳层（shells/*）不得包含业务逻辑；本 crate 不依赖任何具体 UI 框架。
#![deny(unsafe_code)] // 开发规范 §8：默认禁止 unsafe（FFI 层除外）
#![deny(missing_docs)]

pub mod commands;
pub mod undo;

/// 版本
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
