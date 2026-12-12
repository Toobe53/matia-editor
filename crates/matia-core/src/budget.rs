// SPDX-License-Identifier: Apache-2.0
//! 性能预算（M5：写死上限，超了算 bug）。
//!
//! 依据 PRD §23.1 与 `docs/dev/bench-machine.md`：
//! **绝对阈值不随机器调整**——机器太慢就换机器，不改阈值。
#![deny(missing_docs)]

/// 一次预算检查的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetVerdict {
    /// 在预算内
    Pass,
    /// 超预算（属于 bug，应提 issue）
    Exceeded,
}

/// 预算项（名称 + 上限）。
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    /// 名称（出现在日志与 CI 输出里）
    pub name: &'static str,
    /// 上限（毫秒）
    pub limit_ms: u64,
}

/// 100 页 B1 文档全量排版上限
pub const B1_100P_TOTAL: Budget = Budget {
    name: "b1-100p-total",
    limit_ms: 3_000,
};
/// 单页排版上限
pub const PAGE_LAYOUT: Budget = Budget {
    name: "page-layout",
    limit_ms: 30,
};
/// 单段断行上限
pub const PARAGRAPH_BREAK: Budget = Budget {
    name: "paragraph-break",
    limit_ms: 1,
};
/// 改一个字后的增量重排上限（M1：按块重排）
pub const INCREMENTAL_RELAYOUT: Budget = Budget {
    name: "incremental-relayout",
    limit_ms: 16,
};
/// 单次导出（PDF）上限
pub const EXPORT_PDF: Budget = Budget {
    name: "export-pdf",
    limit_ms: 10_000,
};

/// 检查一项预算。
pub fn check(b: Budget, measured_ms: u64) -> BudgetVerdict {
    if measured_ms <= b.limit_ms {
        BudgetVerdict::Pass
    } else {
        BudgetVerdict::Exceeded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_budget_limits_match_prd() {
        // PRD §23.1 的绝对阈值：钉死，改这里等于改产品承诺
        assert_eq!(B1_100P_TOTAL.limit_ms, 3_000);
        assert_eq!(PARAGRAPH_BREAK.limit_ms, 1);
        assert_eq!(INCREMENTAL_RELAYOUT.limit_ms, 16, "改一个字 ≤ 1 帧");
        assert_eq!(EXPORT_PDF.limit_ms, 10_000);
    }

    #[test]
    fn test_budget_verdict_boundary() {
        assert_eq!(check(PARAGRAPH_BREAK, 0), BudgetVerdict::Pass);
        assert_eq!(check(PARAGRAPH_BREAK, 1), BudgetVerdict::Pass);
        assert_eq!(check(PARAGRAPH_BREAK, 2), BudgetVerdict::Exceeded);
    }
}
