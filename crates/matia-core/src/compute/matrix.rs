// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 矩阵基本运算（T-068）：`mat_mul` / `transpose`，鸿蒙没有 `numpy` 的宿主侧替代物。
//!
//! 输入输出全是 `i64`，**零浮点**；累加用 `i128`、写回时饱和到 `i64`
//! （不 panic、不 wrap）。**形状不合法一律返回 `None`**，不做隐式广播、不猜。

use super::clamp_i64;

/// 是否矩形（所有行的长度相同；空矩阵视为矩形）。
fn is_rectangular(matrix: &[Vec<i64>]) -> bool {
    match matrix.first() {
        None => true,
        Some(first) => matrix.iter().all(|row| row.len() == first.len()),
    }
}

/// 矩阵乘法：`a`（m×k）乘 `b`（k×n），返回 m×n。
///
/// 形状规则（**不 panic**，不合法 → `None`）：
/// - 任一输入不是矩形（行长不一）→ `None`；
/// - `a` 的列数 ≠ `b` 的行数 → `None`；
/// - 空矩阵按 0 行处理：`a = []` 视为 0×0（因此只能乘 `[]`）；`b = []` 视为 k×0
///   （结果 m×0）；`a = [[]]`（1×0）乘 `[]`（0×0）→ `[[ ]]`（1×0）；
/// - 乘法/累加用 `i128`，写回时饱和到 `i64`（不 panic、不 wrap）。
pub fn mat_mul(a: &[Vec<i64>], b: &[Vec<i64>]) -> Option<Vec<Vec<i64>>> {
    if !is_rectangular(a) || !is_rectangular(b) {
        return None;
    }
    let cols = a.first().map_or(0, Vec::len);
    if b.len() != cols {
        return None;
    }
    let out_cols = b.first().map_or(0, Vec::len);
    let mut out = Vec::with_capacity(a.len());
    for row in a {
        let mut out_row = Vec::with_capacity(out_cols);
        for col in 0..out_cols {
            let mut acc: i128 = 0;
            for (b_row, &a_value) in b.iter().zip(row) {
                acc =
                    acc.saturating_add(i128::from(a_value).saturating_mul(i128::from(b_row[col])));
            }
            out_row.push(clamp_i64(acc));
        }
        out.push(out_row);
    }
    Some(out)
}

/// 转置；**非矩形输入 → `None`**（与 [`mat_mul`] 同一"形状不合法不 panic"纪律）。
///
/// 空矩阵：`[]`（0×0）→ `[]`；`[[], []]`（2×0）→ `[]`（0×2）。
pub fn transpose(matrix: &[Vec<i64>]) -> Option<Vec<Vec<i64>>> {
    if !is_rectangular(matrix) {
        return None;
    }
    let cols = matrix.first().map_or(0, Vec::len);
    let mut out: Vec<Vec<i64>> = (0..cols)
        .map(|_| Vec::with_capacity(matrix.len()))
        .collect();
    for row in matrix {
        for (col, &value) in row.iter().enumerate() {
            out[col].push(value);
        }
    }
    Some(out)
}
