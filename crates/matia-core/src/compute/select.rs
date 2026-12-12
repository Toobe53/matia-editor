// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 节点选择器（T-068）：Tier B 的"插件给选择器，宿主干活"落点。
//!
//! 插件不遍历文档、不拿节点，只声明"我要哪些节点"；本模块在宿主侧**单趟扫**
//! `Tree::nodes` 完成筛选，返回 **id 字符串**列表。id 是插件与宿主之间唯一的节点地址
//! （`plugin-spec.md` §3.0 P5），拿 id 之后要内容也必须再走 `matia.compute` 的聚合 API，
//! 而不是让宿主把节点搬过去（§3.15.1 的"搬运量"禁令）。

use crate::doc::{Node, Tree};

/// 节点选择器：三个条件是 **AND**，`None` = 该条件不限。
///
/// 选择器是**纯数据**（`String`/`u8` 的 own 值），可以安全地跨 RPC 边界；
/// 它只描述"选什么"，不含任何节点引用。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selector {
    /// 节点类型精确匹配（如 `"Exercise"`；`None` = 不限）。
    pub kind: Option<String>,
    /// 节点 id 前缀匹配（如 `"ex-"`；`None` = 不限）。
    ///
    /// id 契约见 `docs/mta-spec.md`（`前缀-4位序号`），前缀即节点类别。
    pub id_prefix: Option<String>,
    /// 标题层级精确匹配（1/2/3，对应 `NodeProps::heading_level`）。
    ///
    /// **精确匹配存储值**：`Some(0)` 只命中"存了 0"的节点（语义上 0 表示不是标题，
    /// 见 `NodeProps::heading_level` 文档）；`None` = 不限。
    pub heading_level: Option<u8>,
}

impl Selector {
    /// 节点是否命中本选择器（给出的所有条件同时成立）。
    pub(crate) fn matches(&self, node: &Node) -> bool {
        if let Some(kind) = self.kind.as_deref() {
            if node.kind != kind {
                return false;
            }
        }
        if let Some(prefix) = self.id_prefix.as_deref() {
            if !node.id.starts_with(prefix) {
                return false;
            }
        }
        if let Some(level) = self.heading_level {
            if node.props.heading_level != Some(level) {
                return false;
            }
        }
        true
    }
}

/// 返回选择器命中的节点 **id** 列表（保持文档顺序；只读、O(n)）。
///
/// 返回的是 id 字符串（每个 id 一个小 `String`），**不是节点快照**：插件侧拿到的
/// 数据量与"命中数 k"成正比，与文档节点数 n 无关。
pub fn select(tree: &Tree, selector: &Selector) -> Vec<String> {
    tree.nodes
        .iter()
        .filter(|node| selector.matches(node))
        .map(|node| node.id.clone())
        .collect()
}
