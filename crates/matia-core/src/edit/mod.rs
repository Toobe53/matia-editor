// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 编辑层坐标类型（D-07 方案 A；规格 `docs/dev/editing-layer-spec.md` §2.2/§3.1）。
//!
//! 本模块只有**类型**：没有 IO、没有 UI、没有浮点（ADR-0002 的整数长度纪律）。
//! 块 ↔ 节点 ↔ 字节的实际映射在 [`doc_map`]。
//!
//! # 为什么 `NodeId` 是字符串包装而不是 `tree.nodes` 下标
//!
//! 它与插件文档 API 的节点标识是**同一个**（`engine-capability-spec.md` §9.2、
//! ADR-0021 的 H4）：插件跨进程只拿得到字符串 id，不持有节点指针。反之，
//! 引擎内部的节点下标会随文档编辑抖动（插入节点会重排后面所有下标），
//! 字符串 id 才是可存档、可跨事务的稳定锚。

pub mod doc_map;

/// 节点标识。与插件文档 API 的 `NodeId` 同一个字符串（H4：插件只碰 id，不碰指针）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub String);

/// 一个插入点：**节点级**坐标（节点 id + 该节点 `text` 内的 UTF-8 字节偏移）。
///
/// 它是编辑层唯一的"光标真值"：块内字节偏移是派生量（经
/// [`DocMap::block_byte`](doc_map::DocMap::block_byte) 换算），页号/行号一律不存 ——
/// 一次重排就可能让同一个插入点换页（规格 §3.3）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Caret {
    /// 节点 id
    pub node_id: NodeId,
    /// 在该节点 `text` 内的字节偏移（`0..=len`；必须落在字符边界上）
    pub byte_offset: usize,
}

/// 文档序排序键：`(块下标, 块内字节)`（规格 §3.1）。
///
/// **必须**用块序而不是节点下标排序：聚合块的子节点下标在父节点之后，
/// 但它们的文本属于**同一个块**（规格 §3.4），用节点下标排序会把同一段劈成两截
/// ——选区跨过它时会先"选到父节点之后"再"回到子节点"，文本顺序全乱。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CaretKey {
    /// 块下标（`BlockId.0` = `paragraphs_indexed` 的位置下标）
    pub block: u32,
    /// 块文本内的 UTF-8 字节偏移
    pub byte_offset: u32,
}
