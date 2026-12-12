// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 文本去重/计数（T-068）：插件侧只拿"不同文本 → 次数"的小结果。
//!
//! 典型用途：教辅插件统计"重复题干"、编辑插件统计术语出现次数。整篇文本不搬进
//! Python，分组计数在宿主侧做完。

use std::collections::BTreeMap;

use super::select::Selector;
use crate::doc::Tree;

/// 按文本分组计数（去重）：返回 `(文本, 出现次数)`，按文本**字节序升序**（确定性有序）。
///
/// 口径（与 `tests/compute.rs` 的独立复算逐值对齐）：
/// - 只统计**命中选择器**的节点；
/// - **空文本不参与**：容器节点（`Container`/`Document` 等）的文本是空串，
///   "去重空串"没有意义，而且会让结果随容器数量变多；
/// - 输出条数 = 命中节点里的**不同非空文本数**，与文档节点数无关（结果小）。
pub fn dedup_texts(tree: &Tree, selector: &Selector) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for node in &tree.nodes {
        if !selector.matches(node) || node.text.is_empty() {
            continue;
        }
        let slot = counts.entry(node.text.clone()).or_insert(0);
        *slot = slot.saturating_add(1);
    }
    counts.into_iter().collect()
}
