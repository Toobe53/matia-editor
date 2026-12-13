// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 坐标契约：排版坐标（版心左上、y 向下）→ 页面坐标（纸张左上、pt）。
#![deny(missing_docs)]

use crate::geom::Length;

use super::LayoutResult;

/// **坐标契约（docs/dev/coordinate-contract.md）**
///
/// 把排版坐标（版心左上、y 向下）换算成页面坐标（纸张左上、y 向下、单位 pt）。
/// **渲染器只允许通过这里取坐标**，禁止自己写 `h - y`。
pub fn page_point(res: &LayoutResult, x: Length, baseline: Length) -> (f64, f64) {
    let m = res.setup.margin.to_pt_f64();
    (m + x.to_pt_f64(), m + baseline.to_pt_f64())
}
