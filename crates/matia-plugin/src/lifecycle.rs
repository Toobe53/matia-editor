// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! worker 生命周期状态机（`docs/dev/plugin-spec.md` §9.3）。
//!
//! ```text
//! DISCOVERED ──校验清单──► VALIDATED ──用户授权──► GRANTED ──spawn worker──► RUNNING
//!      │                       │                    │                        │
//!      ▼                       ▼                    ▼                        ▼
//!   SKIPPED                REJECTED             DISABLED                 FAULTED ──退避──► RUNNING
//!                                                                           │
//!                                                                     3 次故障/10min
//!                                                                           ▼
//!                                                                      QUARANTINED（需用户手动重试）
//! ```
//!
//! 本轮只落地**状态与合法转移表**；退避计时器、熔断窗口（3 次/10 min）与
//! 用户手动重试的 UI 是后续任务（T-064/T-066）。
use std::fmt;

use crate::error::{PluginError, PluginErrorCode};

/// worker 生命周期状态（§9.3 的九个状态）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkerState {
    /// 已发现插件包（还没校验清单）
    Discovered,
    /// 清单已校验通过（列表里显示"需要授权 N 项"）
    Validated,
    /// 用户已授权（可以执行钩子，首次调用起 worker）
    Granted,
    /// worker 已启动、可执行钩子
    Running,
    /// 崩溃/超时（退避后可回 RUNNING）
    Faulted,
    /// 熔断：3 次故障/10 分钟内，需用户手动重试
    Quarantined,
    /// 用户禁用/拒绝授权（灰显 + 原因）
    Disabled,
    /// 清单非法被拒
    Rejected,
    /// 跳过（如平台不匹配）
    Skipped,
}

impl WorkerState {
    /// 状态转移：合法返回新状态，非法返回 `MT-7007`（**不 panic**）。
    pub fn transition(self, next: Self) -> Result<Self, PluginError> {
        if Self::is_legal_transition(self, next) {
            Ok(next)
        } else {
            Err(PluginError::new(
                PluginErrorCode::InvalidStateTransition,
                format!("worker 生命周期非法转移：{self} → {next}"),
            ))
        }
    }

    /// 该状态下能否执行钩子（§9.3 的表：VALIDATED/DISABLED/QUARANTINED 等不能）。
    pub fn can_execute_hook(self) -> bool {
        matches!(
            self,
            WorkerState::Granted | WorkerState::Running | WorkerState::Faulted
        )
    }

    /// 合法转移表（唯一一份；`transition` 与测试都读它）。
    fn is_legal_transition(from: Self, to: Self) -> bool {
        matches!(
            (from, to),
            (
                WorkerState::Discovered,
                WorkerState::Validated
                    | WorkerState::Skipped
                    | WorkerState::Rejected
                    | WorkerState::Disabled
            ) | (
                WorkerState::Validated,
                WorkerState::Granted | WorkerState::Rejected | WorkerState::Disabled
            ) | (
                WorkerState::Granted,
                WorkerState::Running | WorkerState::Disabled
            ) | (
                WorkerState::Running,
                WorkerState::Faulted | WorkerState::Quarantined | WorkerState::Disabled
            ) | (
                WorkerState::Faulted,
                WorkerState::Running | WorkerState::Quarantined | WorkerState::Disabled
            ) | (
                WorkerState::Quarantined,
                WorkerState::Granted | WorkerState::Disabled
            ) | (WorkerState::Disabled, WorkerState::Discovered)
        )
    }
}

impl fmt::Display for WorkerState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            WorkerState::Discovered => "DISCOVERED",
            WorkerState::Validated => "VALIDATED",
            WorkerState::Granted => "GRANTED",
            WorkerState::Running => "RUNNING",
            WorkerState::Faulted => "FAULTED",
            WorkerState::Quarantined => "QUARANTINED",
            WorkerState::Disabled => "DISABLED",
            WorkerState::Rejected => "REJECTED",
            WorkerState::Skipped => "SKIPPED",
        };
        f.write_str(name)
    }
}
