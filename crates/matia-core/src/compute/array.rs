// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 整数数组运算（T-068）：鸿蒙没有 `numpy` 时，插件做"一列数"统计的宿主侧替代物。
//!
//! 输入输出全是 `i64`，**零浮点**；内部用 `i128` 累加、结果饱和回 `i64`
//! （不 panic、不 wrap，见 `super::clamp_i64`）。`mean_floor` 是**整数地板除**
//! （负数向下取整），不会因为"均分"把整数精度换成浮点。

use super::clamp_i64;

/// 求和（空数组 = 0；`i128` 累加后饱和到 `i64`）。
pub fn sum(values: &[i64]) -> i64 {
    clamp_i64(values.iter().map(|&v| i128::from(v)).sum())
}

/// 最小值（空数组 = `None`）。
pub fn min(values: &[i64]) -> Option<i64> {
    values.iter().copied().min()
}

/// 最大值（空数组 = `None`）。
pub fn max(values: &[i64]) -> Option<i64> {
    values.iter().copied().max()
}

/// 整数**地板**平均：`floor(sum / len)`，空数组 = `None`。
///
/// 用 `i128::div_euclid`（除数为正时即地板除），所以 `[-3, -2]` 得到 `-3`
/// 而不是截断除法的 `-2`；结果饱和到 `i64`。
pub fn mean_floor(values: &[i64]) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    let total: i128 = values.iter().map(|&v| i128::from(v)).sum();
    Some(clamp_i64(total.div_euclid(values.len() as i128)))
}

/// 前缀和：`out[i] = sum(values[0..=i])`（空数组 = 空 `Vec`）。
///
/// 累加用 `i128`，**每个输出值**饱和到 `i64`（宁可钉在边界，也不 panic）。
pub fn prefix_sums(values: &[i64]) -> Vec<i64> {
    let mut acc: i128 = 0;
    let mut out = Vec::with_capacity(values.len());
    for &value in values {
        acc = acc.saturating_add(i128::from(value));
        out.push(clamp_i64(acc));
    }
    out
}
