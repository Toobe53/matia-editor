// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 按数字字段排序（T-068）：插件侧只拿 id 列表，不拿节点。
//!
//! 排序是纯整数比较，规则写死成全序（同值 → id 字典序），因此**同一输入两次调用
//! 结果逐值相同**——不依赖哈希表迭代序、不依赖浮点比较。

use std::cmp::Ordering;

use super::aggregate::NumberField;
use super::select::Selector;
use crate::doc::Tree;

/// 排序方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    /// 升序
    Asc,
    /// 降序
    Desc,
}

/// 按数字字段对选择器命中的节点排序，返回 **id 列表**。
///
/// 规则（全部确定性）：
/// 1. 按字段值升/降序；
/// 2. **同值**的节点按 id 字典序**升序** tie-break（这一条独立于方向）；
/// 3. 该字段**缺值**的节点一律排在**最后**（升序、降序都一样），彼此也按 id 字典序；
/// 4. 只比较整数，无浮点；返回值只有 id，规模 O(命中数)。
pub fn sort_by(
    tree: &Tree,
    selector: &Selector,
    field: NumberField,
    order: SortOrder,
) -> Vec<String> {
    let mut rows: Vec<(Option<i64>, String)> = tree
        .nodes
        .iter()
        .filter(|node| selector.matches(node))
        .map(|node| (field.value(&node.props), node.id.clone()))
        .collect();
    rows.sort_by(|a, b| {
        let by_value = match (a.0, b.0) {
            (Some(x), Some(y)) => match order {
                SortOrder::Asc => x.cmp(&y),
                SortOrder::Desc => y.cmp(&x),
            },
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        };
        by_value.then_with(|| a.1.cmp(&b.1))
    });
    rows.into_iter().map(|(_, id)| id).collect()
}
