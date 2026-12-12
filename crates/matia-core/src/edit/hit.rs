// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `hit_test`：**点击（L3 画布像素）→ 字节偏移**（编辑层规格 §2；任务 T-E2）。
//!
//! # 为什么它是纯几何函数
//!
//! 输入只有排版结果、页号、L3 点、缩放映射；输出**不含坐标**（只有块 id / 片段号 /
//! 块内累计行号 / 块文本字节偏移 / 左右半）。它不碰 `Tree`、不碰字体，所以能脱离
//! 文档与字体做对拍测试（规格 §2.2 的"署名变更备案"），也是 T-E4/T-E6 的真前置。
//!
//! 节点 id 不在本模块出现：`LayoutResult` 只有 [`BlockId`]，而块 ↔ 节点 ↔ 字节的
//! 映射是 [`super::doc_map::DocMap`] 的事。合成入口 [`hit_test_doc`] 在最后一步
//! 才把 [`Hit`] 抬成 [`HitTestResult`]。
//!
//! # 命中优先级（规格 §2.5）
//!
//! **簇 > 行 > 块**，且**先纵后横**：
//!
//! 1. 纵向先定行（行带 = `baseline − ascent .. baseline + descent`，来自 T-E1 的
//!    `Block::ascent/descent`）；
//! 2. 行内按**簇**扫（同一簇的多个字形合并成一个盒，§2.3-6）；
//! 3. 块只是行的容器，不参与竞争。
//!
//! 为什么不是"最近字形"：`ffi` 的 3 个字节里 2 个不是簇边界，最近字形会让光标
//! 停在字中间；簇优先从根本上排除这一类（规格 §2.5）。
//!
//! # 纪律
//!
//! 全部整数：比较一律在 **L1（1/1000 pt）** 上做；浮点类型 0 命中（ADR-0002，
//! 规格 §1.6）；无 unwrap/expect/panic（H1）。
#![deny(missing_docs)]

use crate::layout::{BlockId, LayoutResult};

use super::doc_map::DocMap;
use super::{px_to_layout, NodeId, Point2, Px, ViewMap};

/// 一次命中的**纯几何**结果。**不含坐标**，只含 id、行号与字节偏移（规格 §1.4）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// 命中的块（`LayoutResult` 的稳定 id；`BlockId.0` = `paragraphs_indexed` 的位置）
    pub block: BlockId,
    /// 跨页片段号（`Block::fragment`）
    pub fragment: u16,
    /// **块内**行号，0 基，**跨片段累计**（不是片段内相对行号，规格 §2.4-e）。
    /// 几何层用 `u32`；合成层 [`HitTestResult::line_index`] 用 `usize`。
    pub line_index: u32,
    /// **块文本**的 UTF-8 字节偏移（块文本 = `paragraphs_indexed` 的第 3 项，
    /// 聚合块是"子节点 text 用空格拼接"后的串，**不是** `Node.text`）。
    /// 等于行末时表示"行末之后"。
    pub byte_offset: u32,
    /// 落在簇的左半（`true`）还是右半（`false`）——决定插入点在该簇字节区间的前端还是后端。
    pub before: bool,
}

/// 需求书形状的合成命中结果：节点级坐标（规格 §2.2）。
///
/// `node_id` 与插件文档 API 的 `NodeId` 是同一个字符串（H4）；`byte_offset` 是**节点
/// `text` 内**的字节偏移，不是块文本偏移——两者在聚合块上不同（规格 §3.4）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HitTestResult {
    /// 命中的节点 id
    pub node_id: NodeId,
    /// 在该节点 `text` 内的字节偏移（`0..=len`）
    pub byte_offset: usize,
    /// 块内累计行号（与 [`Hit::line_index`] 相同，只是换成需求书的 `usize`）
    pub line_index: usize,
    /// 簇的左半/右半（与 [`Hit::before`] 同义）
    pub before: bool,
}

/// 需求书给定的入口（规格 §2.2）：`zoom` = **`ViewMap::zoom_milli`**（千分之一
/// px/pt，整数）；`origin` 视为 `(0,0)`——只对"画布与纸张等比且四舍五入为 0"的调用合法。
///
/// 生产入口是 [`hit_test_mapped`]（origin 从当帧 `RasterImage` 来）；本函数只是它的
/// `origin = (0,0)` 简写，两者**逐字段相同**（测试 `test_hit_test_matches_mapped_at_zero_origin`）。
pub fn hit_test(res: &LayoutResult, page: usize, px: Point2<Px>, zoom: i32) -> Option<Hit> {
    hit_test_mapped(
        res,
        page,
        px,
        ViewMap {
            zoom_milli: zoom,
            origin: Point2 { x: Px(0), y: Px(0) },
        },
    )
}

/// **生产入口**：`px` 是 L3 画布像素，`vm` 是当帧的 L2→L3 映射（必须由
/// `ViewMap::from_raster` 构造，规格 §1.2）。
///
/// 算法逐条对应规格 §2.3：
///
/// 1. 页号越界 → `None`（空文档 / 越界与 `raster.rs` 同口径）；
/// 2. L3 → L1，`zoom_milli <= 0` → `None`；
/// 3. 版心外（`x ∉ [0, content_width]` 或 `y ∉ [0, content_height]`）→ `None`；
/// 4. 收集本页所有行带（页内块序 = 阅读顺序）；
/// 5. 纵向选行：落在某行带内 → 它；否则取到行带距离最近者，**平局取后面那条**；
/// 6. 行内把字形按 `(cluster_start, cluster_end)` 合并成簇盒（零宽簇继承邻居盒）；
/// 7. 横向扫簇：左半/右半决定 `before`，簇外点吸附到相邻簇（隙中平局取左，§2.4-a）；
/// 8. `p.x > 末簇右` → 行末吸附（`byte = 末簇.cluster_end`, `before = false`）；
/// 9. 行号加上前序片段的函数：`line_index = 片段内行号 + Σ(同块更早片段的行数)`。
///
/// 全部整数运算；返回 `None` 是**有定义的**答案（"没点中文本"），不是错误。
pub fn hit_test_mapped(
    res: &LayoutResult,
    page: usize,
    px: Point2<Px>,
    vm: ViewMap,
) -> Option<Hit> {
    // 1. 页号越界
    let page_ref = res.pages.get(page)?;
    // 2. L3 → L1（zoom 非法 → None，不 panic）
    let p = px_to_layout(res, px, vm)?;
    // 3. 版心外：页边距、纸外、负坐标都不是"点中文本"
    let x = p.x.milli();
    let y = p.y.milli();
    let content_w = res.setup.content_width().milli();
    let content_h = res.setup.content_height().milli();
    if x < 0 || x > content_w || y < 0 || y > content_h {
        return None;
    }

    // 4. 收集本页的行带：页内块序即阅读顺序（`layout/stack.rs` 的 materialize 保证）
    let mut bands: Vec<LineBand> = Vec::new();
    for (block_index, block) in page_ref.blocks.iter().enumerate() {
        for (line_index, line) in block.lines.iter().enumerate() {
            let Ok(line_index) = u32::try_from(line_index) else {
                // 单块 > u32::MAX 行不在设计范围内；防御性跳过而不是 panic（H1）
                continue;
            };
            bands.push(LineBand {
                block_index,
                line_index,
                block: block.id,
                fragment: block.fragment,
                // 行带 = [基线 − ascent, 基线 + descent]；相邻行带按 Block::top 契约不重叠
                top: line.baseline.milli().saturating_sub(block.ascent.milli()),
                bottom: line.baseline.milli().saturating_add(block.descent.milli()),
            });
        }
    }
    if bands.is_empty() {
        // 版心内但没有可命中的行（空页）：与空文档同口径，`None`
        return None;
    }

    // 5. 纵向选行（§2.3-5）
    let band = pick_band(&bands, y);
    let block = page_ref.blocks.get(band.block_index)?;
    let line = block.lines.get(band.line_index as usize)?;

    // 6. 行内合并成簇盒（§2.3-6）
    let clusters = cluster_boxes(line);
    // 7./8. 横向扫簇
    let (byte_offset, before) = scan_clusters(&clusters, x)?;

    // 9. 跨片段累计行号（§2.3-9 / §2.4-e）
    let origin = block_line_origin(res, page, band.block, band.fragment);
    Some(Hit {
        block: band.block,
        fragment: band.fragment,
        line_index: origin.saturating_add(band.line_index),
        byte_offset,
        before,
    })
}

/// 合成入口（规格 §2.2）：几何命中 + `DocMap` 的块 ↔ 节点 ↔ 字节换算。
///
/// 返回**节点级**坐标；块内字节落在聚合分隔符/块尾时由
/// [`DocMap::caret_at`](super::doc_map::DocMap::caret_at) 按规格 §3.4/§3.5 吸附，
/// 几何层不重复发明吸附规则。`zoom <= 0` / 越界 / 版心外 → `None`。
pub fn hit_test_doc(
    map: &DocMap,
    res: &LayoutResult,
    page: usize,
    px: Point2<Px>,
    zoom: i32,
) -> Option<HitTestResult> {
    let hit = hit_test(res, page, px, zoom)?;
    let caret = map.caret_at(hit.block, hit.byte_offset)?;
    let line_index = usize::try_from(hit.line_index).ok()?;
    Some(HitTestResult {
        node_id: caret.node_id,
        byte_offset: caret.byte_offset,
        line_index,
        before: hit.before,
    })
}

/// 一条行带：`[top, bottom]`（L1，页内绝对 y，向下为正）与它所属的块/行下标。
#[derive(Debug, Clone, Copy)]
struct LineBand {
    /// 本页 `blocks` 里的下标
    block_index: usize,
    /// 片段内行号
    line_index: u32,
    /// 块 id
    block: BlockId,
    /// 片段号
    fragment: u16,
    /// 行带顶（= 基线 − ascent）
    top: i32,
    /// 行带底（= 基线 + descent）
    bottom: i32,
}

/// 纵向选行（规格 §2.3-5）：包含 `y` 的行带优先；否则取距离最近者，**平局取后面那条**。
///
/// 行带按构造严格递增（`Block::top` 契约 + 行距 ≥ ascent+descent），所以"首行之上"
/// 与"末行之下"自动落到首/末行，不需要单独分支。
fn pick_band(bands: &[LineBand], y: i32) -> &LineBand {
    let mut chosen = &bands[0];
    let mut best = i64::MAX;
    for band in bands {
        if band.top <= y && y <= band.bottom {
            return band;
        }
        let clamped = y.clamp(band.top, band.bottom);
        let distance = (i64::from(y) - i64::from(clamped)).abs();
        // `<=`：平局保留**后面**那条（往下点 → 下一行）
        if distance <= best {
            best = distance;
            chosen = band;
        }
    }
    chosen
}

/// 行内一个**簇**的横向盒（L1）。
#[derive(Debug, Clone, Copy)]
struct ClusterBox {
    /// 簇在块文本中的字节起点
    start: u32,
    /// 簇在块文本中的字节终点（不含）
    end: u32,
    /// 盒左边界（L1）
    left: i32,
    /// 盒右边界（L1）
    right: i32,
}

/// 把行内字形按 `(cluster_start, cluster_end)` **合并**成簇盒（规格 §2.3-6）。
///
/// - 多字形簇（阿语 `لا` = 5 字形同簇）合并成一个盒：`[min(x), max(x + advance)]`；
/// - **宽度 ≤ 0 的簇**（零宽附标）继承前一个簇的盒；若它是本行第一个 → 继承后一个的盒。
///
/// 返回的簇按字形顺序；生产语料（LTR）里盒也是 x 单调的。
fn cluster_boxes(line: &crate::layout::Line) -> Vec<ClusterBox> {
    let mut clusters: Vec<ClusterBox> = Vec::with_capacity(line.glyphs.len());
    for glyph in &line.glyphs {
        let left = glyph.x.milli();
        let right = left.saturating_add(glyph.advance.milli());
        if let Some(last) = clusters.last_mut() {
            if last.start == glyph.cluster_start && last.end == glyph.cluster_end {
                last.left = last.left.min(left);
                last.right = last.right.max(right);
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

/// 零宽簇（`right <= left`）的盒继承（规格 §2.3-6 的后半句）。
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
            // 整行只有一个零宽簇：没有可继承的邻居，保留零宽盒（扫描时按"左边界"处理）
            (clusters[index].left, clusters[index].right)
        };
        clusters[index].left = left;
        clusters[index].right = right;
    }
}

/// 横向扫簇（规格 §2.3-7/8 与 §2.4-a）：
///
/// - 点在某个簇盒内 → 左半 `(p.x − left) × 2 < (right − left)` 决定 `before`；
/// - 点在簇与簇之间的**隙**里 → 吸附到较近的簇；**平局取左**（前簇的 `cluster_end`，
///   `before = false`，§2.4-a 的裁定）；
/// - 点在首簇左 → 首簇 `start`（`before = true`）；
/// - 点在末簇右 → 末簇 `end`（`before = false`，行末吸附，§2.4-f）。
///
/// 隙里的"最近簇"规则是对 §2.3-7 字面规则（`p.x < 簇.left` 一律返回该簇 start）的
/// **细化**：§2.4-a 明确裁定了中点返回前簇 `cluster_end` 且 `before = false`，只有
/// "最近 + 平局取左"能同时满足两者。两种读法在非中点隙里的差别只是"吸到左还是右"，
/// 中点这一条由测试钉住。
fn scan_clusters(clusters: &[ClusterBox], x: i32) -> Option<(u32, bool)> {
    clusters.first()?; // 空行（无字形）没有可命中的簇：防御性返回 None
    for (index, cluster) in clusters.iter().enumerate() {
        if x < cluster.left {
            if index == 0 {
                return Some((cluster.start, true));
            }
            let prev = &clusters[index - 1];
            let to_left = i64::from(x) - i64::from(prev.right);
            let to_right = i64::from(cluster.left) - i64::from(x);
            return if to_left <= to_right {
                Some((prev.end, false))
            } else {
                Some((cluster.start, true))
            };
        }
        if x <= cluster.right {
            let before = (i64::from(x) - i64::from(cluster.left)) * 2
                < i64::from(cluster.right) - i64::from(cluster.left);
            return if before {
                Some((cluster.start, true))
            } else {
                Some((cluster.end, false))
            };
        }
    }
    // 末簇右侧（含行末空白与段后距的横向投影）：行末吸附
    Some((clusters.last()?.end, false))
}

/// `block_line_origin`：扫**当前页之前**的页，把同块更早片段的行数累加（规格 §2.3-9）。
///
/// 为什么不需要给 `Block` 加"首行号"字段：`materialize` 保证行严格按计划顺序搬入
/// （`lines` 是 `flat_map` 出的单迭代器），所以"前面片段的行数之和"就是本片段首行的
/// 块内序号。复杂度 `O(页数 × 页内块数)`，100 页 × 20 块 = 2000 次整数加法。
fn block_line_origin(res: &LayoutResult, page: usize, id: BlockId, fragment: u16) -> u32 {
    let mut origin: u32 = 0;
    for earlier_page in res.pages.iter().take(page) {
        for block in &earlier_page.blocks {
            if block.id == id && block.fragment < fragment {
                let lines = u32::try_from(block.lines.len()).unwrap_or(u32::MAX);
                origin = origin.saturating_add(lines);
            }
        }
    }
    origin
}
