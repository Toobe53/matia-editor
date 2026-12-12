// SPDX-License-Identifier: Apache-2.0
//! 统一错误模型（M3：全书统一编号）。
//!
//! 规则：
//! 1. 每个错误有**稳定编号** `MT-xxxx`，用户报错时可检索（PRD 附录 D）；
//! 2. 编号一旦发布**不得复用、不得改语义**；
//! 3. 文案与建议由 UI 层按编号取，core 只给编号与最小上下文。
#![deny(missing_docs)]

use core::fmt;

/// 错误分类与编号。编号区间固定，新增只能往后加。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Code {
    // ---- MT-1xxx 文档读写 ----
    /// MT-1001 文件读不到（路径错/无权限）
    DocUnreadable = 1001,
    /// MT-1002 文档格式错误（不是合法的 `.mta`）
    DocMalformed = 1002,
    /// MT-1003 版本不支持（太新，或早于 当前-2）
    DocVersionUnsupported = 1003,
    /// MT-1004 容器损坏（zip 条目缺失/CRC 错）
    DocContainerBroken = 1004,
    /// MT-1005 文档要求了本版本不支持的特性（mta-spec §2：必须拒绝打开）
    DocFeatureUnsupported = 1005,

    // ---- MT-2xxx 排版 ----
    /// MT-2001 找不到任何可用断点（段落无法排入给定栏宽）
    LayoutNoBreakpoint = 2001,
    /// MT-2002 版心高度不足以容纳单行
    LayoutPageTooShort = 2002,
    /// MT-2003 单个块超过一整页（表格/图过大）
    LayoutBlockOverflow = 2003,

    // ---- MT-3xxx 字体 ----
    /// MT-3001 字体文件读不到或解析失败
    FontUnreadable = 3001,
    /// MT-3002 字体缺少必要表（cmap/hmtx）
    FontMissingTable = 3002,
    /// MT-3003 文档要求了字体里没有的字形
    FontGlyphMissing = 3003,

    // ---- MT-4xxx 导出 ----
    /// MT-4001 目标格式装不下文档的某个特性
    ExportUnsupported = 4001,
    /// MT-4002 写出失败（磁盘满/无权限）
    ExportWriteFailed = 4002,

    // ---- MT-5xxx 内部 ----
    /// MT-5001 内部不变量被破坏（属于 bug）
    InternalInvariant = 5001,
}

impl Code {
    /// 数字部分，用于日志与文案映射
    pub fn number(self) -> u16 {
        self as u16
    }
    /// i18n key（**core 不写中文文案**，开发文档 §28 第 3 条）
    pub(crate) fn category_key(self) -> &'static str {
        match self.number() / 1000 {
            1 => "error.cat.doc",
            2 => "error.cat.layout",
            3 => "error.cat.font",
            4 => "error.cat.export",
            _ => "error.cat.internal",
        }
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MT-{}", self.number())
    }
}

/// 带编号的错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatiaError {
    /// 稳定编号
    pub code: Code,
    /// 最小上下文（**不得含用户文档内容**，只放路径/字段名/数值）
    pub detail: String,
}

impl MatiaError {
    /// 构造
    pub(crate) fn new(code: Code, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for MatiaError {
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

impl std::error::Error for MatiaError {}

/// core 内部统一的 Result。
pub type Result<T> = core::result::Result<T, MatiaError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_codes_are_stable_and_unique() {
        // 编号一旦发布不得改：这里把已分配的编号钉死
        assert_eq!(Code::DocUnreadable.number(), 1001);
        assert_eq!(Code::DocVersionUnsupported.number(), 1003);
        assert_eq!(Code::LayoutBlockOverflow.number(), 2003);
        assert_eq!(Code::FontGlyphMissing.number(), 3003);
        assert_eq!(Code::ExportUnsupported.number(), 4001);
        assert_eq!(Code::InternalInvariant.number(), 5001);
    }

    #[test]
    fn test_error_display_contains_code() {
        let e = MatiaError::new(Code::FontUnreadable, "assets/fonts/x.otf");
        let s = e.to_string();
        assert!(s.contains("MT-3001"), "{s}");
        assert!(s.contains("error.cat.font"), "core 不得写中文文案：{s}");
    }

    #[test]
    fn test_error_category_keys() {
        assert_eq!(Code::DocMalformed.category_key(), "error.cat.doc");
        assert_eq!(Code::LayoutNoBreakpoint.category_key(), "error.cat.layout");
        assert_eq!(Code::ExportWriteFailed.category_key(), "error.cat.export");
        assert_eq!(Code::InternalInvariant.category_key(), "error.cat.internal");
    }
}
