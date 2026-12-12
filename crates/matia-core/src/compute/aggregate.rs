// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 分组统计：`sum_by` / `group_by`（T-068：插件侧只拿 O(1)/O(分组数) 的结果）。
//!
//! 数值**只取既有 `NodeProps` 的六个定长字段**（不新造属性通道，理由见
//! [`NumberField`]）；聚合在宿主侧完成，插件侧永远看不到节点。

use std::collections::BTreeMap;

use super::clamp_i64;
use super::select::Selector;
use crate::doc::{Node, NodeProps, Tree};

/// 可聚合的数字字段：**只覆盖 `NodeProps` 已有的六个定长字段**。
///
/// 为什么不做"任意属性名"：`plugin-spec.md` §3.13 的 v1 决定不给插件任意属性通道，
/// 而 `NodeProps` 是**排版契约**（六个定长字段），不是插件属性的第二个来源。
/// 需要新字段时先改 `NodeProps`（核心契约）再在这里加变体——**不允许从本模块绕开
/// 文档模型**（那会造第二个属性来源，见 `NodeProps` 的类型文档）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberField {
    /// 字号覆盖，单位 1/1000pt（`NodeProps::font_size` 的 `milli()`）。
    FontSize,
    /// 行距千分比（`NodeProps::line_height`，1500 = 1.5 倍）。
    LineHeight,
    /// 标题层级（`NodeProps::heading_level`，1/2/3）。
    HeadingLevel,
    /// 段前距，单位 1/1000pt（`NodeProps::space_before`）。
    SpaceBefore,
    /// 段后距，单位 1/1000pt（`NodeProps::space_after`）。
    SpaceAfter,
    /// 首行缩进，单位 1/1000pt（`NodeProps::indent_first`，**只存不排**）。
    IndentFirst,
}

impl NumberField {
    /// 取节点在该字段上的整数值；`None` = 该字段未设置 → **不参与统计**。
    pub(crate) fn value(self, props: &NodeProps) -> Option<i64> {
        match self {
            Self::FontSize => props.font_size.map(|v| i64::from(v.milli())),
            Self::LineHeight => props.line_height.map(i64::from),
            Self::HeadingLevel => props.heading_level.map(i64::from),
            Self::SpaceBefore => props.space_before.map(|v| i64::from(v.milli())),
            Self::SpaceAfter => props.space_after.map(|v| i64::from(v.milli())),
            Self::IndentFirst => props.indent_first.map(|v| i64::from(v.milli())),
        }
    }
}

/// 一次 `sum_by` 的结果：**两个整数，O(1)**。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SumResult {
    /// 命中节点上该字段之和（缺字段的节点不计；`i128` 累加后饱和到 `i64`）。
    pub sum: i64,
    /// **参与求和**的节点数（缺该字段的节点不计——不是选择器命中的节点数）。
    pub count: usize,
}

/// 分组键（`group_by` 用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKey {
    /// 按节点类型（`Node::kind`）分组。
    Kind,
    /// 按标题层级分组；**没有 `heading_level` 的节点记作 `"0"`**
    /// （= 非标题，与 `NodeProps::heading_level` 的"0 表示不是标题"语义一致）。
    HeadingLevel,
}

impl GroupKey {
    /// 节点在该键上的分组名（`String`：既有类型名，也有层级的十进制串）。
    fn key_of(self, node: &Node) -> String {
        match self {
            Self::Kind => node.kind.clone(),
            Self::HeadingLevel => match node.props.heading_level {
                Some(level) => level.to_string(),
                None => "0".to_string(),
            },
        }
    }
}

/// 一个分组的统计值（形状与 [`SumResult`] 相同：和 + 参与个数）。
pub type GroupStat = SumResult;

/// 按选择器命中的节点求某数字字段之和与参与个数（**O(n)，结果 O(1)**）。
///
/// 口径（与 `tests/compute.rs` 的独立复算逐值对齐）：
/// - 只统计**命中选择器**且**设置了该字段**的节点；
/// - `count` 是参与求和的节点数（缺字段的节点不计）；
/// - 没有命中节点时返回 `SumResult { sum: 0, count: 0 }`。
pub fn sum_by(tree: &Tree, selector: &Selector, field: NumberField) -> SumResult {
    let mut sum: i128 = 0;
    let mut count = 0usize;
    for node in &tree.nodes {
        if !selector.matches(node) {
            continue;
        }
        if let Some(value) = field.value(&node.props) {
            sum = sum.saturating_add(i128::from(value));
            count = count.saturating_add(1);
        }
    }
    SumResult {
        sum: clamp_i64(sum),
        count,
    }
}

/// 按 `key` 分组统计 `field`（**O(n log g)**，结果 O(g)；`BTreeMap` 保证确定性有序）。
///
/// 口径（与 `tests/compute.rs` 的独立复算逐值对齐）：
/// - 只要选择器命中某组至少一个节点，该组**一定出现**（此时 `count` 可能为 0，
///   表示组里没人设置该字段）；
/// - `count` 只数**有该字段**的节点，`sum` 只加这些节点的值；
/// - 结果按分组键的**字符串序**升序（`BTreeMap<String, _>`）：同一输入两次调用逐值相同；
///   注意这是字典序不是数值序（层级键只有 `"0".."3"`，不歧义）。
pub fn group_by(
    tree: &Tree,
    selector: &Selector,
    key: GroupKey,
    field: NumberField,
) -> BTreeMap<String, GroupStat> {
    let mut acc: BTreeMap<String, (i128, usize)> = BTreeMap::new();
    for node in &tree.nodes {
        if !selector.matches(node) {
            continue;
        }
        let slot = acc.entry(key.key_of(node)).or_insert((0, 0));
        if let Some(value) = field.value(&node.props) {
            slot.0 = slot.0.saturating_add(i128::from(value));
            slot.1 = slot.1.saturating_add(1);
        }
    }
    acc.into_iter()
        .map(|(group, (sum, count))| {
            (
                group,
                GroupStat {
                    sum: clamp_i64(sum),
                    count,
                },
            )
        })
        .collect()
}
