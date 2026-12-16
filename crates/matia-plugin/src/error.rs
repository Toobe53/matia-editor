// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 插件错误模型（`MT-7xxx`）。
//!
//! **不碰 `matia_core::error::Code`**：插件错误码住在自己的 [`PluginErrorCode`] 里。
//! 编号语义沿用 `docs/dev/engine-capability-spec.md` §9.5；其中 7007 是
//! `docs/dev/plugin-spec.md` §10.3 预留段（`MT-7007..7034`）里的**临时占用**，
//! 待 owner 正式追加进 §9.5 的单一真源表（见 T-063 报告的"偏离规格"）。
use std::fmt;

/// 插件错误编号（`MT-7xxx`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum PluginErrorCode {
    /// MT-7001 清单非法（缺字段 / 未知 runtime / 非法 plugin_id / 未知权限 / 钩子形状错）
    ManifestInvalid = 7001,
    /// MT-7002 API 版本或平台不兼容（§6.3 兼容矩阵 / 鸿蒙装 .NET 插件）
    Incompatible = 7002,
    /// MT-7003 权限未授予（**默认拒绝**：授权集合里没有就是没有）
    PermissionDenied = 7003,
    /// MT-7004 超时 / fuel 耗尽
    Timeout = 7004,
    /// MT-7005 插件异常、协议错误或 worker 非正常退出
    WorkerFailed = 7005,
    /// MT-7006 宿主拒绝不合法的事务/参数
    TransactionRejected = 7006,
    /// MT-7007 生命周期非法转移（§9.5 预留段，待 owner 正式分配）
    InvalidStateTransition = 7007,
    /// MT-7010 文档或节点引用非法（沿用 presenter）
    InvalidReference = 7010,
    /// MT-7017 只读钩子试图写文档（沿用 presenter）
    ReadOnlyHook = 7017,
    /// MT-7018 宿主拒绝过大的 Patch（沿用 presenter）
    PatchTooLarge = 7018,
}

impl PluginErrorCode {
    /// 数字部分（日志与 i18n 文案映射用）。
    pub fn number(self) -> u16 {
        self as u16
    }

    /// i18n 分类 key（**本 crate 不写中文文案**，文案由 UI 层按编号取）。
    fn category_key(self) -> &'static str {
        "error.cat.plugin"
    }
}

impl fmt::Display for PluginErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MT-{}", self.number())
    }
}

/// 带编号的插件错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginError {
    /// 稳定编号（`MT-7xxx`，一旦发布不得复用/改语义）
    pub code: PluginErrorCode,
    /// 最小上下文（字段名/数值/权限名；**不得含用户文档内容**）
    pub detail: String,
}

impl PluginError {
    /// 构造
    pub fn new(code: PluginErrorCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}（{}）：{}",
            self.code,
            self.code.category_key(),
            self.detail
        )
    }
}

impl std::error::Error for PluginError {}
