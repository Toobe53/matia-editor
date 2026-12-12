// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 块 ↔ 节点 ↔ 字节映射（规格 `docs/dev/editing-layer-spec.md` §3.4，任务 T-E3）。
//!
//! # 为什么需要它：块文本 ≠ 节点文本
//!
//! `layout::paragraphs_indexed` 是排版侧过滤规则的**全仓唯一实现**（R-02）：
//! 节点自身 `text` 为空时，它把**直接子节点**的非空 `text` 用 `' '` 连接成块文本。
//! 于是：
//!
//! ```text
//! 块文本 = "第一句 第二句"       ← 布局真正排的字符串（簇字节偏移以它为基准）
//! node(父).text = ""             ← 空
//! node(子A).text = "第一句"       ← 真正的可编辑节点
//! node(子B).text = "第二句"       ← 真正的可编辑节点
//!                   ↑ 这个空格不是任何节点的字节
//! ```
//!
//! 编辑层若把块文本直接写回 `parent.text`，子节点文本会被静默吃掉（内容丢失）；
//! 若把块内字节当节点内字节，会写到错误的节点里。本模块就是把"块文本的每一段
//! 来自哪个节点、第几个字节"记下来，并提供两个方向的换算。
//!
//! # "规则复制两遍"为什么不危险
//!
//! [`DocMap::build`] 按与 `paragraphs_indexed` **相同**的规则重建 `spans`，
//! 然后从重建结果反推块文本、与 `paragraphs_indexed` 的第 3 项**逐字节**比较：
//! 不等 → `MT-5001`（`Code::InternalInvariant`），绝不静默错位。这条自证把
//! "两份规则漂移"变成一次构建就能发现的错误，而不是等用户丢字（R-02 之前的教训）。
//!
//! # 纪律
//!
//! 只做整数运算：块内偏移一律 UTF-8 字节（`u32`），不出现浮点（ADR-0002）。

use std::collections::HashMap;
use std::ops::Range;

use crate::doc::Tree;
use crate::error::{Code, MatiaError};
use crate::layout::{paragraphs_indexed, BlockId};

use super::{Caret, CaretKey, NodeId};

/// 块文本的一个来源分段。
///
/// 单节点块恰好一段；聚合块按子节点顺序 N 段。两段之间是分隔符 `' '`，
/// 它**不属于任何节点**（见 [`BlockEntry::separators`]）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSpan {
    /// 来源节点在 `tree.nodes` 里的下标。
    pub node_index: usize,
    /// 在**块文本**中的字节区间。
    pub block_range: Range<u32>,
    /// 在**该节点 `text`** 中的字节区间（长度与 `block_range` 相同）。
    pub node_range: Range<u32>,
}

/// 一个排版块的映射记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockEntry {
    /// 块 id（`BlockId.0` = 该块在 [`DocMap::block`] 里的位置下标）
    pub id: BlockId,
    /// 块归属节点（= `paragraphs_indexed` 的第 1 项）
    pub owner: usize,
    /// 块文本（**必须**与 `paragraphs_indexed` 的第 3 项逐字节相同，否则 MT-5001）
    pub text: String,
    /// 来源分段：单节点块 = 1 段；聚合块 = N 段（按子节点顺序）
    pub spans: Vec<TextSpan>,
    /// 聚合分隔符（`' '`）在块文本中的字节位置。**不可落光标**
    /// （`caret_at` 会吸附到前一段末尾，规格 §3.5 规则 3）
    pub separators: Vec<u32>,
}

/// 块 ↔ 节点 ↔ 字节的映射表。**一次排版构建一次**，随 `Tree` 版本失效。
///
/// 内部索引（都是私有字段，不对外承诺）：
/// - `by_owner`：节点下标 → 块下标。聚合块里**每个来源子节点**都指回父块
///   （规格 §5.3：改聚合块里的子节点 → 该子节点 → 其父块，用于脏块传播）；
/// - `by_node_id`：`NodeId` 字符串 → 节点下标（`block_byte`/`key` 的入口）；
/// - `node_ids`：节点下标 → `NodeId`（`caret_at` 要由内部分段反查输出 id）。
#[derive(Debug, Clone)]
pub struct DocMap {
    blocks: Vec<BlockEntry>,
    by_owner: HashMap<usize, u32>,
    by_node_id: HashMap<String, usize>,
    node_ids: Vec<NodeId>,
}

impl DocMap {
    /// 从树构建。**唯一实现**：内部调 [`crate::layout::paragraphs_indexed`]，
    /// 然后按同一规则重建 `spans` 并**自证**（重建的块文本必须逐字节等于第 3 项；
    /// 不等 → `MT-5001`，绝不静默错位）。
    ///
    /// 冲突规则（病态文档才触发，正常文档里聚合块的子节点不在四类排版节点内）：
    /// 一个节点既作为聚合来源、又自己产出块时（例如空 `Heading` 聚合了一个
    /// 本身就是 `Text` 的子节点），**文档序里先出现的块优先**——父聚合块先于子节点
    /// 自己的块，这正是规格 §5.3「子节点 → 其父块」要的方向。
    pub fn build(tree: &Tree) -> Result<Self, MatiaError> {
        let items = paragraphs_indexed(tree);

        let mut node_ids = Vec::with_capacity(tree.nodes.len());
        let mut by_node_id = HashMap::with_capacity(tree.nodes.len());
        for (index, node) in tree.nodes.iter().enumerate() {
            // 节点 id 重复是坏数据：首个映射生效，不 panic、不猜（H1）
            by_node_id.entry(node.id.clone()).or_insert(index);
            node_ids.push(NodeId(node.id.clone()));
        }

        let mut blocks = Vec::with_capacity(items.len());
        for (block_index, (owner, _kind, layout_text)) in items.iter().enumerate() {
            let id = u32::try_from(block_index)
                .map_err(|_| invariant(format!("块下标超出 u32：{block_index}")))?;
            let owner_node = tree
                .nodes
                .get(*owner)
                .ok_or_else(|| invariant(format!("块 {block_index} 的归属节点越界：{owner}")))?;

            // 按 paragraphs_indexed 的规则重建来源分段。
            let (spans, separators) = if owner_node.text.is_empty() {
                aggregate_spans(tree, *owner)?
            } else {
                let len = u32::try_from(owner_node.text.len())
                    .map_err(|_| invariant(format!("节点 {owner} 的 text 超出 u32 字节")))?;
                (
                    vec![TextSpan {
                        node_index: *owner,
                        block_range: 0..len,
                        node_range: 0..len,
                    }],
                    Vec::new(),
                )
            };

            // 自证：从 spans + separators 反推块文本，必须与排版侧的字符串逐字节相同。
            let rebuilt = rebuild_text(tree, &spans, &separators, block_index)?;
            if rebuilt.as_bytes() != layout_text.as_bytes() {
                return Err(invariant(format!(
                    "DocMap 重建块文本与 layout::paragraphs_indexed 不一致（block={block_index}, \
                     owner={owner}, layout_len={}, rebuilt_len={}）",
                    layout_text.len(),
                    rebuilt.len()
                )));
            }

            blocks.push(BlockEntry {
                id: BlockId(id),
                owner: *owner,
                text: layout_text.clone(),
                spans,
                separators,
            });
        }

        let mut by_owner = HashMap::with_capacity(blocks.len());
        for entry in &blocks {
            by_owner.entry(entry.owner).or_insert(entry.id.0);
            for span in &entry.spans {
                by_owner.entry(span.node_index).or_insert(entry.id.0);
            }
        }

        Ok(Self {
            blocks,
            by_owner,
            by_node_id,
            node_ids,
        })
    }

    /// 按 id 取块记录；id 超出范围返回 `None`。
    pub fn block(&self, id: BlockId) -> Option<&BlockEntry> {
        let entry = self.blocks.get(id.0 as usize)?;
        // 位置下标 == id 是 build 的构造保证；再比一次，防止将来有人乱塞
        if entry.id == id {
            Some(entry)
        } else {
            None
        }
    }

    /// 块数（== `paragraphs_indexed` 结果的长度）。
    ///
    /// 不提供 `is_empty`：规格 §3.4 冻结了这组签名；空文档的判据是 `len() == 0`
    /// 还是"没有页"属于上层语义，不该在这里分叉。
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    /// 块内字节 → 节点级 caret。
    ///
    /// 规则（规格 §3.4/§3.5）：
    /// - 落在某个分段内 → 该节点里等距的字节偏移；
    /// - 落在**分隔符**上 → 吸附到**前一段末尾**（两个节点之间的缝不是文本，不可落光标）；
    /// - 落在块尾（`== text.len()`）→ 最后一段的末尾；
    /// - 其余（越界/不可达位置）→ `None`。
    ///
    /// 不额外吸附字符边界：生产路径上 `byte` 来自 `hit_test` 的**簇边界**，天然是
    /// UTF-8 字符边界；本方法对非边界字节按分段线性换算（规格只定义了分隔符/块尾
    /// 两种吸附，多出来的吸附规则会改变簇语义，不在这里发明）。
    pub fn caret_at(&self, id: BlockId, byte: u32) -> Option<Caret> {
        let entry = self.block(id)?;
        if byte as usize > entry.text.len() {
            return None;
        }
        // 分隔符：吸附到前一段末尾。分隔符的位置恒等于前一段 block_range.end。
        if entry.separators.binary_search(&byte).is_ok() {
            let prev = entry.spans.iter().find(|s| s.block_range.end == byte)?;
            return self.caret_of_span(prev, prev.node_range.end);
        }
        for span in &entry.spans {
            if span.block_range.start <= byte && byte < span.block_range.end {
                let offset = span.node_range.start + (byte - span.block_range.start);
                return self.caret_of_span(span, offset);
            }
        }
        // 块尾：最后一段末尾。放在分段循环之后，避免"不可达内部字节"被静默吸到段尾。
        if byte as usize == entry.text.len() {
            let last = entry.spans.last()?;
            return self.caret_of_span(last, last.node_range.end);
        }
        None
    }

    /// 节点级 caret → (块, 块内字节)。
    ///
    /// caret 所在节点不是任何块的来源（容器节点、空节点、未知 id）→ `None`。
    pub fn block_byte(&self, caret: &Caret) -> Option<(BlockId, u32)> {
        let node_index = *self.by_node_id.get(&caret.node_id.0)?;
        let block_index = *self.by_owner.get(&node_index)?;
        let entry = self.block(BlockId(block_index))?;
        let offset = u32::try_from(caret.byte_offset).ok()?;
        for span in &entry.spans {
            if span.node_index != node_index {
                continue;
            }
            if offset < span.node_range.start || offset > span.node_range.end {
                continue;
            }
            let byte = span
                .block_range
                .start
                .checked_add(offset - span.node_range.start)?;
            return Some((entry.id, byte));
        }
        None
    }

    /// 节点级 caret → 文档序键（规格 §3.1 的 [`CaretKey`]）。
    pub fn key(&self, caret: &Caret) -> Option<CaretKey> {
        let (id, byte_offset) = self.block_byte(caret)?;
        Some(CaretKey {
            block: id.0,
            byte_offset,
        })
    }

    /// 取块内区间对应的**节点级**片段（供复制/删除；可能跨多个节点）。
    ///
    /// 返回 `(tree.nodes 下标, 该节点 text 内的字节区间)`，按块内顺序、只含与 `r`
    /// 有非空交集的段。分隔符字节不属于任何节点，**被跳过**（不会产生空区间）。
    /// 越界区间被夹到块文本长度；`id` 不存在或空区间 → 空 `Vec`。
    pub fn node_ranges(&self, id: BlockId, r: Range<u32>) -> Vec<(usize, Range<usize>)> {
        let Some(entry) = self.block(id) else {
            return Vec::new();
        };
        let Ok(text_len) = u32::try_from(entry.text.len()) else {
            return Vec::new();
        };
        let lo = r.start.min(text_len);
        let hi = r.end.min(text_len);
        if lo >= hi {
            return Vec::new();
        }
        let mut out = Vec::new();
        for span in &entry.spans {
            let start = lo.max(span.block_range.start);
            let end = hi.min(span.block_range.end);
            if start >= end {
                continue;
            }
            let node_start = span.node_range.start + (start - span.block_range.start);
            let node_end = span.node_range.start + (end - span.block_range.start);
            out.push((span.node_index, node_start as usize..node_end as usize));
        }
        out
    }

    /// 分段 + 节点内偏移 → `Caret`。
    fn caret_of_span(&self, span: &TextSpan, node_offset: u32) -> Option<Caret> {
        Some(Caret {
            node_id: self.node_ids.get(span.node_index)?.clone(),
            byte_offset: node_offset as usize,
        })
    }
}

/// `paragraphs_indexed` 的聚合规则照抄：直接子节点、非空 `text`、按 `tree.nodes`
/// 顺序、段间一个 `' '`。返回 `(spans, separators)`。
///
/// 这里**只实现一次**；是否与排版侧一致由 [`DocMap::build`] 的逐字节自证兜底。
fn aggregate_spans(tree: &Tree, owner: usize) -> Result<(Vec<TextSpan>, Vec<u32>), MatiaError> {
    let mut spans = Vec::new();
    let mut separators = Vec::new();
    let mut cursor = 0u32;
    for (child_index, child) in tree.nodes.iter().enumerate() {
        if child.parent != Some(owner) || child.text.is_empty() {
            continue;
        }
        let len = u32::try_from(child.text.len())
            .map_err(|_| invariant(format!("节点 {child_index} 的 text 超出 u32 字节")))?;
        if !spans.is_empty() {
            separators.push(cursor);
            cursor = cursor.checked_add(1).ok_or_else(|| {
                invariant(format!("聚合块（owner={owner}）的块文本超出 u32 字节"))
            })?;
        }
        let end = cursor
            .checked_add(len)
            .ok_or_else(|| invariant(format!("聚合块（owner={owner}）的块文本超出 u32 字节")))?;
        spans.push(TextSpan {
            node_index: child_index,
            block_range: cursor..end,
            node_range: 0..len,
        });
        cursor = end;
    }
    Ok((spans, separators))
}

/// 从 `spans` + `separators` 反推块文本（自证用）：逐段校验 `block_range` 与
/// `node_range` 的对应关系、分隔符位置，再从节点 `text` 切片拼接。
///
/// 任何不一致 → `MT-5001`（内部不变量被破坏），错误里只放下标/长度，不放文档内容
/// （`error.rs`：detail 不得含用户文档内容）。
fn rebuild_text(
    tree: &Tree,
    spans: &[TextSpan],
    separators: &[u32],
    block_index: usize,
) -> Result<String, MatiaError> {
    if separators.len() != spans.len().saturating_sub(1) {
        return Err(invariant(format!(
            "块 {block_index} 的分隔符数 {} != 分段数 {} − 1",
            separators.len(),
            spans.len()
        )));
    }
    let mut out = String::new();
    for (index, span) in spans.iter().enumerate() {
        if index > 0 {
            let expected = spans[index - 1].block_range.end;
            if separators.get(index - 1).copied() != Some(expected) {
                return Err(invariant(format!(
                    "块 {block_index} 的第 {index} 个分隔符位置与上一段末尾不一致"
                )));
            }
            out.push(' ');
        }
        let node = tree.nodes.get(span.node_index).ok_or_else(|| {
            invariant(format!(
                "块 {block_index} 的分段指向越界节点 {}",
                span.node_index
            ))
        })?;
        let from = span.node_range.start as usize;
        let to = span.node_range.end as usize;
        let part = node.text.get(from..to).ok_or_else(|| {
            invariant(format!(
                "块 {block_index} 的节点 {} 切片越界/不在字符边界",
                span.node_index
            ))
        })?;
        let at = out.len();
        let expected_start = span.block_range.start as usize;
        let expected_end = span.block_range.end as usize;
        if expected_start != at || expected_end != at + part.len() {
            return Err(invariant(format!(
                "块 {block_index} 第 {index} 段的 block_range 与自己拼出的文本长度不一致"
            )));
        }
        out.push_str(part);
    }
    Ok(out)
}

/// 构造一个内部不变量错误（`MT-5001`）。
fn invariant(detail: String) -> MatiaError {
    MatiaError::new(Code::InternalInvariant, detail)
}
