// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 选区模型（`anchor`/`focus` 两个 caret）与复制/删除的纯函数（任务 T-E4）。
//!
//! 规格：`docs/dev/editing-layer-spec.md` §3.1（类型）、§3.2（跨块）、§3.3（跨页）、
//! §3.5（交互语义）、§3.6（双击分词，实现在 [`super::word`]）。
//!
//! # 选区里没有页号、没有行号
//!
//! 这是设计决定不是省事（规格 §3.3）：页/行是**派生量**，一次重排就可能把同一个
//! 字节偏移挪到另一页；存页号会在打字时立刻失效。所以 [`Selection`] 只有两个
//! **节点级**插入点（[`Caret`]），"跨页"在绘制层表现为"结果里出现 ≥2 个 page 值"。
//!
//! # 复制/删除只在 `Node.text` 上切片（D-07 判据 3）
//!
//! 块文本 ≠ 节点文本（规格 §3.4）：聚合块的块文本 = 子节点 `text` 用 `' '` 连接，
//! 那个空格**不是任何节点的字节**。所以：
//!
//! - [`selection_text`] 经 [`DocMap::node_ranges`] 把块内区间拆回节点级区间，只切
//!   `Node.text`——**从不**从 `LayoutResult` 拼字符（那会撞上连字/缺字），也**不合成**
//!   `Node.text` 里不存在的字符（聚合分隔符 `' '` 不出现；跨块首尾直接相接，
//!   不插换行）。合成字符会让 `delete_selection` 的"删 + 重插 = 原文"失效，也与
//!   §3.2「只在 `Node.text` 上切片」的字面要求冲突；
//! - [`delete_selection`] 同样只对节点 `text` 做 `replace_range`，**不改节点结构**
//!   （跨块删除后中间块保留为空段落，与主流编辑器一致）；聚合块的分隔符本来就不
//!   属于任何节点，自然不会被"删掉"。
//!
//! # 纯函数、无 panic
//!
//! 所有入口对**不可映射的 caret**（未知节点/越界偏移）都返回 `None`/空串，不 panic
//! （H1：core 非测试代码不得 `unwrap`/`expect`，也不得主动 panic）。`Caret::byte_offset` 的
//! 契约要求落在字符边界上（见 [`Caret`] 文档）；调用方违约时本模块按"无效选区"
//! 处理（文本为空/删除失败），不会切在字符中间。
//!
//! # 选区高亮（§3.3）
//!
//! [`selection_rects`] 是"选区 → 每页若干矢量矩形"的**纯几何**投影：按页分组、逐行
//! 求交（行字节区间 = 首簇 `.cluster_start` .. 末簇 `.cluster_end`），竖向用
//! `Block::ascent/descent` 的行带（与 `caret_rect` 同口径），横向取"起始字节所在簇
//! 的左边 → 结束字节所在簇的右边"。它**只读** `LayoutResult`/`DocMap`，不读时钟、
//! 不碰纹理——壳把它画成叠层即可（§4.2：不重光栅化、不进 PDF）。
//!
//! 三击/双击/Shift+点击的**交互**在壳层（§3.5 是壳的行为），本模块只提供它们所需的
//! 纯函数与类型（[`super::word::word_span_at`]、[`selection_range`] 等）。

use std::ops::Range;

use crate::doc::Tree;
use crate::geom::Length;
use crate::layout::{BlockId, LayoutResult, Line};

use super::caret::RectPx;
use super::doc_map::DocMap;
use super::{layout_to_px, Caret, CaretKey, Point2, Px, ViewMap};

/// 选区：`anchor` = 起手点，`focus` = 现在的位置。**不存页号、不存行号**（规格 §3.1）。
///
/// `anchor > focus` 是合法的反向选区：归一化由 [`selection_range`] 做，文本顺序由
/// [`selection_text`] 保证仍是文档序（规格 §3.5「反向选区」行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// 起手点：按下鼠标/开始拖拽时的插入点，拖拽过程中不动（§3.5「拖拽」行）。
    pub anchor: Caret,
    /// 当前点：拖拽/Shift+点击/Range 扩展后的位置；等于 `anchor` 时选区折叠。
    pub focus: Caret,
}

impl Selection {
    /// 折叠选区（= 插入点，没有选中任何字符）。
    pub fn collapsed(c: Caret) -> Self {
        Self {
            anchor: c.clone(),
            focus: c,
        }
    }

    /// 是否折叠（`anchor == focus`）。折叠选区的复制文本为空、删除是 no-op。
    pub fn is_collapsed(&self) -> bool {
        self.anchor == self.focus
    }

    /// 选区方向是否为"反向"（`focus` 在文档序里位于 `anchor` 之前）。
    ///
    /// 只用于绘制方向（规格 §3.1）；归一化区间请用 [`selection_range`]。
    /// 任一端不可映射（未知节点/越界偏移）时返回 `false`——方向是展示量，不该在
    /// 坏数据上 panic，也不该让调用方以为"反向"。
    pub fn reversed(&self, map: &DocMap) -> bool {
        let (Some(anchor), Some(focus)) = (map.key(&self.anchor), map.key(&self.focus)) else {
            return false;
        };
        focus < anchor
    }
}

/// 选区归一化区间 `(min, max)`（文档序，闭区间两端都是 [`CaretKey`]；规格 §3.1）。
///
/// 任一端不可映射（caret 所在节点不是任何块的来源、块内偏移越界）→ `None`。
/// 两端映射到**同一个** key 时返回 `(k, k)`（零长度区间），不是 `None`——折叠选区
/// 也有一个文档序位置。
pub fn selection_range(map: &DocMap, sel: &Selection) -> Option<(CaretKey, CaretKey)> {
    let anchor = map.key(&sel.anchor)?;
    let focus = map.key(&sel.focus)?;
    if anchor <= focus {
        Some((anchor, focus))
    } else {
        Some((focus, anchor))
    }
}

/// 复制/剪切文本：选区的**源文本**（规格 §3.2，D-07 判据 3）。
///
/// 行为：
/// - 折叠选区 → 空串；
/// - 任一端不可映射 → 空串（无效选区，不猜）；
/// - 否则按块枚举 `min..=max`：首块从 `min.byte_offset` 到块尾、末块从块首到
///   `max.byte_offset`、中间块整块；每块经 [`DocMap::node_ranges`] 拆成节点级区间，
///   只切 `Node.text` 并**按文档序**拼接；
/// - 聚合块的 `' '` 分隔符跳过（不属于任何节点，规格 §3.4）；跨块**不插入**任何
///   合成字符（见模块文档）。
///
/// 返回的字符串逐字符都来自 `tree` 的 `Node.text`，与 `LayoutResult` 无关。
pub fn selection_text(map: &DocMap, tree: &Tree, sel: &Selection) -> String {
    selected_text(map, tree, sel).unwrap_or_default()
}

/// [`selection_text`] 的 `Option` 内核：任何一步不合法（不可映射/切片越界/非字符
/// 边界）都返回 `None`，由公开入口折成空串。
fn selected_text(map: &DocMap, tree: &Tree, sel: &Selection) -> Option<String> {
    if sel.is_collapsed() {
        return Some(String::new());
    }
    let (lo, hi) = selection_range(map, sel)?;
    let mut out = String::new();
    for block in lo.block..=hi.block {
        let id = BlockId(block);
        let entry = map.block(id)?;
        let text_len = u32::try_from(entry.text.len()).ok()?;
        let start = if block == lo.block { lo.byte_offset } else { 0 };
        let end = if block == hi.block {
            hi.byte_offset
        } else {
            text_len
        };
        if start >= end {
            continue;
        }
        for (node_index, range) in map.node_ranges(id, start..end) {
            let node = tree.nodes.get(node_index)?;
            out.push_str(node.text.get(range)?);
        }
    }
    Some(out)
}

/// 剪切/替换：删除选区覆盖的**字符**，返回 `(新树, 删除后的折叠 caret)`（规格 §3.1/§3.2）。
///
/// 行为：
/// - 折叠选区 → `None`（没有可删的内容；与规格 §6.1 T-E6 的 `if !sel.is_collapsed()`
///   调用点一致）；
/// - 任一端不可映射 / 某段切片不在字符边界 → `None`（无效选区，不改树、不 panic）；
/// - 否则对每个节点 `text` 做 `replace_range`：首块从 `min.byte_offset`、末块到
///   `max.byte_offset`、中间块整块。**不改节点结构**（跨块删除后中间块留下空
///   `text`，节点数不变），也**不碰聚合分隔符**（它不属于任何节点）；
/// - 返回的 caret 是归一化区间**起点**在删除后的节点级位置（shell 用它把选区折成
///   插入点）。若起点被并进同一节点的删除区间（病态文档：同一节点的文本出现在
///   两个块里），把偏移夹到新文本的合法字符边界上——不 panic、不留非法 caret。
///
/// 同一节点在一次删除里出现多段（病态文档）时，各段按起点排序、重叠段合并、从后
/// 往前删，保证偏移不会因先删前面而失效。
pub fn delete_selection(tree: &Tree, map: &DocMap, sel: &Selection) -> Option<(Tree, Caret)> {
    if sel.is_collapsed() {
        return None;
    }
    let (lo, hi) = selection_range(map, sel)?;

    // 1) 收集 (tree.nodes 下标, 节点 text 内区间)。聚合块经 node_ranges 逐段切。
    let mut deletes: Vec<(usize, Range<usize>)> = Vec::new();
    for block in lo.block..=hi.block {
        let id = BlockId(block);
        let entry = map.block(id)?;
        let text_len = u32::try_from(entry.text.len()).ok()?;
        let start = if block == lo.block { lo.byte_offset } else { 0 };
        let end = if block == hi.block {
            hi.byte_offset
        } else {
            text_len
        };
        if start >= end {
            continue;
        }
        deletes.extend(map.node_ranges(id, start..end));
    }

    // 2) 合法性校验：任一区间越界/不在字符边界 → 整个操作失败（不改树）。
    //    这里不信任调用方的 caret（类型契约要求字符边界，但违约时不许 panic）。
    for (node_index, range) in &deletes {
        let node = tree.nodes.get(*node_index)?;
        if range.start > range.end || range.end > node.text.len() {
            return None;
        }
        if !node.text.is_char_boundary(range.start) || !node.text.is_char_boundary(range.end) {
            return None;
        }
    }

    // 3) 合并同一节点的重叠区间，再从后往前删（偏移从右往左不会失效）。
    deletes.sort_by(|a, b| (a.0, a.1.start, a.1.end).cmp(&(b.0, b.1.start, b.1.end)));
    let mut merged: Vec<(usize, Range<usize>)> = Vec::new();
    for (node_index, range) in deletes {
        if let Some(last) = merged.last_mut() {
            if last.0 == node_index && range.start <= last.1.end {
                if range.end > last.1.end {
                    last.1.end = range.end;
                }
                continue;
            }
        }
        merged.push((node_index, range));
    }
    let mut out = tree.clone();
    for (node_index, range) in merged.into_iter().rev() {
        out.nodes.get_mut(node_index)?.text.replace_range(range, "");
    }

    // 4) 删除点 = 归一化区间起点；夹到新文本的合法字符边界（防御病态文档）。
    let base = map.caret_at(BlockId(lo.block), lo.byte_offset)?;
    let caret = clamp_to_tree(&out, base)?;
    Some((out, caret))
}

/// 选区高亮的矢量矩形（规格 §3.3）：按页分组、**逐行**求交，返回 `(页号, 矩形)`。
///
/// # 规则（规格 §3.3 第 2/3 条的字面实现）
///
/// 1. 折叠选区 / 不可映射 / 退化映射 → 空 `Vec`（不是错误）；
/// 2. 归一化区间 `(lo, hi)` 覆盖块 `lo.block ..= hi.block`；中间块整块选中；
/// 3. 对每页的每个块片段、每一条视觉行：行字节区间 = 首簇 `.cluster_start` ..
///    末簇 `.cluster_end`，与选区区间求交；空交跳过；
/// 4. 横向：`left` = 起始字节**所在簇**的盒左，`right` = 结束字节所在簇的盒右
///    （与 `hit.rs` 的簇合并、零宽继承同口径；见 [`clusters_of`]）；
/// 5. 竖向：`[baseline − block.ascent, baseline + block.descent]`（与 `caret_rect`
///    的行带同源），经 [`layout_to_px`] 换算成 L3 画布像素；
/// 6. 页号是**算出来的**：同一选区跨页时结果里自然出现多个不同 page 值
///    （断言方式：`pages 集合 == {0,1}`），`Selection` 里没有页号（§3.3 第 1 条）。
///
/// 宽/高是**精确几何**：`w` 可以为 0（零宽簇，视觉不可见），不在这里钳到 1 px
/// ——那是光标矩形的规则（§4.1 第 6 步），高亮矩形钳宽会破坏"面积和 == 簇盒面积和"
/// 的验收判据（§3.3 的 `test_selection_rects_cover_exactly`）。`h` 恒 ≥ 1（行带必有高度）。
///
/// 复杂度：`O(页数 × 页内块片段数 × 行数 × 行内字形数)`；壳只在叠层里画当前页，
/// 不触发重排/重光栅化（§4.2）。
pub fn selection_rects(
    res: &LayoutResult,
    map: &DocMap,
    sel: &Selection,
    vm: ViewMap,
) -> Vec<(usize, RectPx)> {
    if sel.is_collapsed() || vm.zoom_milli <= 0 {
        return Vec::new();
    }
    let Some((lo, hi)) = selection_range(map, sel) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (page_index, page) in res.pages.iter().enumerate() {
        for block in &page.blocks {
            let block_index = block.id.0;
            if block_index < lo.block || block_index > hi.block {
                continue;
            }
            let Some(entry) = map.block(block.id) else {
                continue;
            };
            let Ok(text_len) = u32::try_from(entry.text.len()) else {
                continue;
            };
            let start = if block_index == lo.block {
                lo.byte_offset
            } else {
                0
            };
            let end = if block_index == hi.block {
                hi.byte_offset
            } else {
                text_len
            };
            if start >= end {
                continue;
            }
            for line in &block.lines {
                let Some((line_start, line_end)) = line_byte_span(line) else {
                    continue;
                };
                let from = start.max(line_start);
                let to = end.min(line_end);
                if from >= to {
                    continue;
                }
                let clusters = clusters_of(line);
                let Some((left, right)) = selected_cluster_span(&clusters, from, to) else {
                    continue;
                };
                let top_milli = line.baseline.milli().saturating_sub(block.ascent.milli());
                let bottom_milli = line.baseline.milli().saturating_add(block.descent.milli());
                let top = layout_to_px(
                    res,
                    Point2 {
                        x: Length::from_milli(left),
                        y: Length::from_milli(top_milli),
                    },
                    vm,
                );
                let bottom = layout_to_px(
                    res,
                    Point2 {
                        x: Length::from_milli(right),
                        y: Length::from_milli(bottom_milli),
                    },
                    vm,
                );
                let w = bottom.x.0.saturating_sub(top.x.0);
                let h = bottom.y.0.saturating_sub(top.y.0).max(1);
                out.push((
                    page_index,
                    RectPx {
                        x: top.x,
                        y: top.y,
                        w: Px(w),
                        h: Px(h),
                    },
                ));
            }
        }
    }
    out
}

/// 一个视觉行在块文本里的字节闭区间 `[首簇.cluster_start, 末簇.cluster_end]`。
///
/// 与 `caret.rs` 的 `line_span` 同口径（min/max 而不是首尾字形：RTL 行里字形顺序
/// 与字节顺序相反）；没有字形（空行）→ `None`。两个文件各自持有一份是**有意的**
/// 重复（模块所有权边界），规则本身只有三行。
fn line_byte_span(line: &Line) -> Option<(u32, u32)> {
    let mut start: Option<u32> = None;
    let mut end: u32 = 0;
    for glyph in &line.glyphs {
        start = Some(match start {
            Some(s) => s.min(glyph.cluster_start),
            None => glyph.cluster_start,
        });
        end = end.max(glyph.cluster_end);
    }
    let start = start?;
    if end <= start {
        None
    } else {
        Some((start, end))
    }
}

/// 行内一个合并后的**簇盒**（L1，1/1000 pt）。
#[derive(Debug, Clone, Copy)]
struct ClusterBox {
    /// 簇在块文本中的字节起点（含）
    start: u32,
    /// 簇的字节终点（不含）
    end: u32,
    /// 盒左边界（L1）
    left: i32,
    /// 盒右边界（L1）
    right: i32,
}

/// 把行内字形按 `(cluster_start, cluster_end)` 合并成簇盒（与 `hit.rs` 的 §2.3-6
/// 同口径：多字形簇取并盒、零宽簇继承邻居盒）。
fn clusters_of(line: &Line) -> Vec<ClusterBox> {
    let mut clusters: Vec<ClusterBox> = Vec::with_capacity(line.glyphs.len());
    for glyph in &line.glyphs {
        let left = glyph.x.milli();
        let right = left.saturating_add(glyph.advance.milli());
        if let Some(prev) = clusters.last_mut() {
            if prev.start == glyph.cluster_start && prev.end == glyph.cluster_end {
                prev.left = prev.left.min(left);
                prev.right = prev.right.max(right);
                continue;
            }
        }
        clusters.push(ClusterBox {
            start: glyph.cluster_start,
            end: glyph.cluster_end,
            left,
            right,
        });
    }
    inherit_zero_width(&mut clusters);
    clusters
}

/// 零宽簇的盒继承（`hit.rs::inherit_zero_width` 的同一规则）。
fn inherit_zero_width(clusters: &mut [ClusterBox]) {
    for index in 0..clusters.len() {
        if clusters[index].right > clusters[index].left {
            continue;
        }
        let (left, right) = if index > 0 {
            (clusters[index - 1].left, clusters[index - 1].right)
        } else if clusters.len() > 1 {
            (clusters[1].left, clusters[1].right)
        } else {
            (clusters[index].left, clusters[index].right)
        };
        clusters[index].left = left;
        clusters[index].right = right;
    }
}

/// 选中字节区间 `[from, to)` 在行内的横向范围：`(起始簇.left, 结束簇.right)`。
///
/// 与字节区间有非空交集的**第一个**簇给左边、**最后一个**给右边（规格 §3.3 第 3 条）。
/// 行内无交集 → `None`（调用方跳过该行，不产生空矩形）。
fn selected_cluster_span(clusters: &[ClusterBox], from: u32, to: u32) -> Option<(i32, i32)> {
    let first = clusters
        .iter()
        .find(|cluster| cluster.end > from && cluster.start < to)?;
    let last = clusters
        .iter()
        .rev()
        .find(|cluster| cluster.end > from && cluster.start < to)?;
    Some((first.left, last.right))
}

/// 把 caret 夹到 `tree` 里合法位置：节点必须存在；`byte_offset` 夹到 `0..=len`
/// 并向前退到字符边界。正常删除路径上这是恒等变换（删除只发生在起点之后）。
fn clamp_to_tree(tree: &Tree, mut caret: Caret) -> Option<Caret> {
    let node_index = tree
        .nodes
        .iter()
        .position(|node| node.id == caret.node_id.0)?;
    let text = &tree.nodes.get(node_index)?.text;
    let mut offset = caret.byte_offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    caret.byte_offset = offset;
    Some(caret)
}
