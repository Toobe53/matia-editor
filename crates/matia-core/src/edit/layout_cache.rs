// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 会话级增量重排缓存（T-E7，规格 `docs/dev/editing-layer-spec.md` §5）。
//!
//! # 一句话
//!
//! 编辑只把"被改节点所属的块"标脏并**只重跑该块**的 pass 1；pass 2 从脏块的
//! [`PageCursor`] 检查点续跑，直到分页状态与上一轮**逐字段相等**（收敛点），
//! 之后整段复用旧计划与旧页面。**块集合变了就升级为全量**（规格 §5.3 的规则表）。
//!
//! # 结构（§5.2，但跟随 T-008/T-009 后的实际代码）
//!
//! 规格 §5.2 写的是 `blocks: Vec<BuiltBlock>`；T-008 之后 pass 1 的产物是和类型
//! `Vec<BuiltItem>`（今天全是 `BuiltItem::Lines`），所以本缓存持有 `items`。
//! 相应地 `built` 块的 id 由 `item_block`（`items[i] → BlockId`）与
//! `item_of_block`（`BlockId → items 下标`，跳过块为 `None`）两张表维护。
//!
//! 检查点 [`Checkpoint`] = `PageCursor` + `at_page_start` + 计划长度：
//! 规格 §5.2 的 `PageCursor` 四字段（page/cursor_y/page_has_block/fragment）在
//! T-008 之后演化成了 `layout.rs::PageCursor`（`used`/`has_content`/`frag_lines`/
//! `fragment`），本文件的检查点直接复用后者，**不另造一套状态**。
//!
//! # 收敛判据（§5.4）
//!
//! pass 2 的每块放置只依赖 `(检查点状态, 块的行数/度量)`；所以新检查点与旧检查点
//! [`PlanCheckpoint::same_state`] 时，该块之后的所有计划条目**逐字段相同**，
//! 旧页从该块所在页起可整段复用。实现里把"计划后缀"直接拼旧值，并用
//! `debug_assert!` 钉住拼接长度自洽（release 版由 `incremental == full` 测试兜底）。
//!
//! # 崩溃/异常路径
//!
//! 以下任一情况**升级全量**，绝不静默丢内容：
//! - `DirtySet.escalated()`、块数变化、块样式变化（字号/行距/段距/类型）；
//! - 脏块重建后**产不出盒子**（文本清空/全缺字）或脏块原本没有盒子；
//! - 缓存的页/计划记账自相矛盾（`materialize_incremental` 返回 `None`）；
//! - 字体换了（`font_hash` 变）——同时重建整形器与 shaping 缓存（§5.5）。
//!
//! # 纪律
//!
//! 本文件在 `edit/` 下：只有整数运算，不出现 f32/f64（ADR-0002）；非测试代码
//! 不 `unwrap`/`expect`/panic/println（AGENTS.md H1 的禁令；这里连宏名都不写进注释，
//! 因为 R2 的扫描不剥文档注释）。

use std::collections::BTreeSet;

use skrifa::FontRef;

use crate::doc::Tree;
use crate::edit::doc_map::DocMap;
use crate::error::MatiaError;
use crate::layout::build;
use crate::layout::stack::{self, MaterializedPages, Placement, PlanCheckpoint};
use crate::layout::{
    flows_styled, paragraphs_styled, BlockId, BlockStyle, BuiltItem, LayoutResult, PageSetup,
};
use crate::page::Grid;
use crate::shape::cache::{self, ShapeCache};
use crate::shape::{ShapeFont, Shaper};

/// 一个排版块的缓存记录（脏检测用）。
///
/// `style` 参与比较：字号/行距/段距/类型任一变化都会改网格或段距，规格 §5.3 判定
/// 必须**全量**——所以这里比较到"逐字段相等"为止，不尝试推断"只影响某块"。
#[derive(Debug, Clone, PartialEq, Eq)]
struct CachedParagraph {
    /// 生效样式（`BlockStyle` 是 `Copy + Eq`）
    style: BlockStyle,
    /// 块文本（`paragraphs_indexed` 的第 3 项；聚合块是子节点文本拼接）
    text: String,
}

/// 块边界检查点（规格 §5.2 的 `checkpoints: Vec<PageCursor>` 的落地形态）。
///
/// `checkpoints[i]` = 放 `items[i]` **之前**的 pass 2 状态；长度 = `items.len() + 1`。
type Checkpoint = PlanCheckpoint;

/// 增量重排的诊断信息（§5.2 的 `Reflow` 去掉 `res` 的那一半，供生产路径用）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReflowStats {
    /// 实际重跑 pass 1 的块数（验收要看它 == 1）
    pub rebuilt_blocks: usize,
    /// 收敛位置：从哪一块（`items` 下标）起分页状态与上次相同；
    /// `== 块数` 表示一路重算到文末（无收敛），`0` 表示本次是全量重建
    pub converged_at: usize,
    /// 是否被迫全量
    pub escalated: bool,
}

/// 增量重排的完整产出（§5.2）：新结果 + 诊断。
///
/// **`res` 是 `LayoutResult` 的克隆**：生产路径请用 [`LayoutCache::relayout_in_place`]
/// （零克隆），本结构服务于验收判据（`cache.relayout(..).res == layout::layout(..)`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reflow {
    /// 本次排版结果
    pub res: LayoutResult,
    /// 实际重跑 pass 1 的块数
    pub rebuilt_blocks: usize,
    /// 收敛位置（语义见 [`ReflowStats::converged_at`]）
    pub converged_at: usize,
    /// 是否被迫全量
    pub escalated: bool,
}

/// 脏块集合（规格 §5.3）。
///
/// 单位是**块下标**（`BlockId.0` = `paragraphs_indexed` 的位置下标）。从
/// [`Patch`](matia_presenter::undo::Patch) 推导需要 `matia-presenter` 的 `Patch` 类型，
/// 而 `matia-core` 是它的上游（依赖方向：presenter → core），所以这里提供
/// 与来源无关的入口 [`DirtySet::from_changed_nodes`]：壳层把 `Patch::edits` 的节点
/// 下标与"是否结构改动"两个信息传进来即可（见 `crates/matia-desktop/src/editor.rs`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DirtySet {
    /// 脏块下标（升序，去重）
    blocks: BTreeSet<u32>,
    /// 是否升级全量（未知来源/结构改动/插件钩子的安全阀）
    escalated: bool,
}

impl DirtySet {
    /// 空脏集。
    pub fn new() -> Self {
        Self::default()
    }

    /// 已标脏的块下标（升序）。
    pub fn blocks(&self) -> &BTreeSet<u32> {
        &self.blocks
    }

    /// 是否已升级为全量。
    pub fn escalated(&self) -> bool {
        self.escalated
    }

    /// 升级为全量（插件钩子/未知来源的安全阀，规格 §5.3 的 `escalate()`）。
    pub fn escalate(&mut self) {
        self.escalated = true;
        self.blocks.clear();
    }

    /// 标脏一个块；已升级时是 no-op。返回是否新标脏。
    pub fn mark_block(&mut self, block: BlockId) -> bool {
        if self.escalated {
            return false;
        }
        self.blocks.insert(block.0)
    }

    /// 合并另一份脏集（一帧内多次编辑：并集；任一侧升级则升级）。
    pub fn merge(&mut self, other: &Self) {
        if other.escalated {
            self.escalate();
            return;
        }
        if self.escalated {
            return;
        }
        for &block in &other.blocks {
            self.blocks.insert(block);
        }
    }

    /// **按规格 §5.3 的表**把"改动的节点"折算成脏块。
    ///
    /// - 单节点块：节点就是块 owner → 该块脏；
    /// - 聚合块：子节点 → 其父块（`DocMap` 的 `spans`/`owner` 已把两条都指向父块）；
    /// - `structural == true`（有节点新增/删除）→ **升级全量**（块下标会整体前移）；
    /// - 节点不属于任何块（容器节点/未知 id）→ **升级全量**（不猜）。
    ///
    /// 每个节点下标扫一遍块表（`DocMap::block(i)` + `owner`/`spans`）：一份文档的块数
    /// 是百级、一次编辑涉及的节点是个位数，线性扫描比维护反向索引更简单，也不会
    /// 在 `DocMap` 重建后失效。
    pub fn from_changed_nodes(map: &DocMap, changed_nodes: &[usize], structural: bool) -> Self {
        let mut dirty = Self::new();
        if structural {
            dirty.escalate();
            return dirty;
        }
        for &node_index in changed_nodes {
            let mut found = None;
            for block_index in 0..map.len() {
                let Ok(block_index) = u32::try_from(block_index) else {
                    dirty.escalate();
                    return dirty;
                };
                let Some(entry) = map.block(BlockId(block_index)) else {
                    continue;
                };
                if entry.owner == node_index
                    || entry.spans.iter().any(|span| span.node_index == node_index)
                {
                    found = Some(BlockId(block_index));
                    break;
                }
            }
            match found {
                Some(block) => {
                    dirty.mark_block(block);
                }
                // 节点不属于任何块：不是"没影响"，而是"我不知道影响什么"——升级全量。
                None => {
                    dirty.escalate();
                    return dirty;
                }
            }
        }
        dirty
    }
}

/// 会话级排版缓存（规格 §5.2）。
///
/// 生命周期 = 打开到关闭：整形器与 shaping 缓存只建一次，编辑路径只重排脏块。
/// **`LayoutResult` 没有加字段**（规格 §5.2 的关键决定）：缓存旁挂在引擎里。
pub struct LayoutCache {
    /// 生效的页面设置（变化 = 全量；`relayout` 不接收新 setup）
    setup: PageSetup,
    /// 字体字节哈希（`ShapeKey::font_hash` 的来源，换字体 = 全部失效）
    font_hash: u64,
    /// 最近一次见到的字体字节地址/长度：用于**免哈希**判断"还是不是同一份字体"
    /// （每次击键都哈希 10.4 MB 是不可接受的；地址+长度相同即同一份字节）
    font_ptr: usize,
    font_len: usize,
    /// 整形器（**一次构建**，不再每次拷字体字节）
    shaper: Option<ShapeFont>,
    /// shaping 结果缓存（T-24；键含 `font_hash`，换字体整份重建）
    shape_cache: ShapeCache,
    /// T-016：pass 1 的脚注数据（注文布局 + 上标数字表）。含脚注文档一律全量（见升级判据）。
    note_section: build::NoteSection,
    /// T-016：每个 pass 1 盒子的脚注引用落点（与 `items` 等长）。
    block_refs: Vec<Vec<build::RefSite>>,
    /// 每段（块）的文本与样式：脏检测 + 块集合校验
    paragraphs: Vec<CachedParagraph>,
    /// pass 1 产物（与 `paragraphs` 同序，但跳过"产不出盒子"的块）
    items: Vec<BuiltItem>,
    /// `items[i]` 的块下标
    item_block: Vec<u32>,
    /// 块下标 → `items` 下标（`None` = 该块没有盒子）
    item_of_block: Vec<Option<usize>>,
    /// 基线网格（pass 1 产出；样式不变则不变）
    grid: Grid,
    /// pass 2 计划（一行一条；下标 == 全局行号）
    plan: Vec<Placement>,
    /// 块边界检查点（长度 = `items.len() + 1`）
    checkpoints: Vec<Checkpoint>,
    /// 最新排版结果
    res: LayoutResult,
    /// `res.pages[i]` 的计划起点
    page_starts: Vec<usize>,
    /// `res.pages[i]` 的字形数
    page_glyphs: Vec<usize>,
}

impl LayoutCache {
    /// **首次**：全量排版并留下所有中间物（规格 §5.2）。
    ///
    /// 整形器在这里构建一次（拷一次字体字节，10.4 MB），之后的 [`LayoutCache::relayout_in_place`]
    /// 不再拷。
    ///
    /// # Errors
    ///
    /// `PageSetup::validate` 失败（MT-2002 等）时返回错误；本函数不产空结果。
    pub fn new(tree: &Tree, font: &FontRef<'_>, setup: &PageSetup) -> Result<Self, MatiaError> {
        setup.validate()?;
        let bytes = font.data().as_bytes();
        let font_hash = cache::fnv1a64(bytes);
        let shaper = ShapeFont::new(bytes.to_vec(), font.ttc_index().unwrap_or(0)).ok();
        let mut cache = Self {
            setup: *setup,
            font_hash,
            font_ptr: bytes.as_ptr() as usize,
            font_len: bytes.len(),
            shaper,
            shape_cache: ShapeCache::new(font_hash),
            note_section: build::NoteSection::default(),
            block_refs: Vec::new(),
            paragraphs: Vec::new(),
            items: Vec::new(),
            item_block: Vec::new(),
            item_of_block: Vec::new(),
            // 占位网格：紧接着的 `rebuild_pass1` 会按真实字体度量覆盖它。
            grid: crate::page::Grid::new(crate::geom::Length::ZERO, crate::geom::Length::ZERO),
            plan: Vec::new(),
            checkpoints: Vec::new(),
            res: LayoutResult {
                setup: *setup,
                pages: Vec::new(),
                glyph_count: 0,
            },
            page_starts: Vec::new(),
            page_glyphs: Vec::new(),
        };
        debug_assert_eq!(
            cache.shape_cache.font_hash(),
            font_hash,
            "shaping 缓存的字体哈希必须与 LayoutCache 同源"
        );
        cache.paragraphs = cached_paragraphs(tree, setup);
        cache.rebuild_pass1(tree, font)?;
        cache.rebuild_pass2()?;
        Ok(cache)
    }

    /// 最新排版结果（**按引用**；不 clone 每页，规格 §5.2）。
    pub fn result(&self) -> &LayoutResult {
        &self.res
    }

    /// 规格 §5.2 的 `relayout`：增量重排并返回**完整**新结果 + 诊断。
    ///
    /// 生产路径（引擎每帧渲染）用 [`LayoutCache::relayout_in_place`] 避免结果克隆；
    /// 本方法服务于验收判据：`assert_eq!(cache.relayout(..).res, layout::layout(..))`。
    ///
    /// # Errors
    ///
    /// 与 [`LayoutCache::relayout_in_place`] 同。
    pub fn relayout(
        &mut self,
        tree: &Tree,
        dirty: &DirtySet,
        font: &FontRef<'_>,
    ) -> Result<Reflow, MatiaError> {
        let stats = self.relayout_in_place(tree, dirty, font)?;
        Ok(Reflow {
            res: self.res.clone(),
            rebuilt_blocks: stats.rebuilt_blocks,
            converged_at: stats.converged_at,
            escalated: stats.escalated,
        })
    }

    /// **增量重排**（规格 §5.3/§5.4）：只重跑脏块 pass 1，pass 2 从检查点续跑。
    ///
    /// **不变量**：`dirty` 非空且未升级时，`items[i]`（i ∉ 脏块）逐个未变；只有
    /// 脏块所在页与跨页影响到的页会被重画，收敛点之后的页整段复用旧结果。
    /// 任何无法安全增量的输入（块集合变化/样式变化/记账不自洽）都**升级全量**，
    /// 且升级后结果仍与全量排版逐字段相同。
    ///
    /// # Errors
    ///
    /// 只在全量重建时可能返回错误（`PageSetup::validate` 已通过，实际是 `MT-2002`
    /// 这类分页错误）；增量路径失败一律回退全量，不在这里报错。
    pub fn relayout_in_place(
        &mut self,
        tree: &Tree,
        dirty: &DirtySet,
        font: &FontRef<'_>,
    ) -> Result<ReflowStats, MatiaError> {
        let font_changed = !self.same_font(font);
        if font_changed {
            self.refresh_font(font);
        }
        let next = cached_paragraphs(tree, &self.setup);
        // ---- 升级判据（§5.3 的规则表）----
        // T-019（临时语义，留给 T-E7 owner 后续优化）：含 `TOC`/`PageNumber` 的文档
        // **不做增量**。目录标签依赖全篇分页（两 pass 不动点），而增量重排只保证
        // 脏块所在的页/计划正确，无法保证"改一个标题后目录标签仍与全页一致"；
        // 所以有任何脏块就升级全量（`rebuild_full` 内部走 `flows_styled` 的不动点）。
        // 性能代价：TOC 文档每次编辑全量重排；正确性优先，优化留给 T-E7。
        let has_generated_nodes = tree
            .nodes
            .iter()
            .any(|n| n.kind == "TOC" || n.kind == "PageNumber");
        // T-016（批准过的缓存偏离，与 T-019 同款）：含脚注的文档**不做增量**。
        // 注区高由"本页引用到哪些注"决定，而增量重排只保证脏块所在页正确；且每页
        // 重编号依赖整页引用集合，跨页撤回会改变前一页的注区。首次全量仍走同一
        // `flows_styled` 路径，结果与 `layout::layout` 逐字段相等（测试钉着）。
        // 只看**引用**：`Footnote` 注文节点在没有 `FootnoteRef` 时根本不进版面
        //（没有注区），对分页零影响，不该让这类文档失去增量重排（B1 压力书就有
        // 24 个孤立 `Footnote`、0 个 `FootnoteRef`——见 tests/incremental_relayout.rs）。
        let has_footnotes = tree.nodes.iter().any(|n| n.kind == "FootnoteRef");
        let had_footnotes = self.block_refs.iter().any(|refs| !refs.is_empty());
        let mut escalate = font_changed
            || dirty.escalated()
            || has_footnotes
            || had_footnotes
            || next.len() != self.paragraphs.len()
            || next
                .iter()
                .zip(self.paragraphs.iter())
                .any(|(a, b)| a.style != b.style)
            || (has_generated_nodes && !dirty.blocks().is_empty());
        if !escalate {
            for (index, (new, old)) in next.iter().zip(self.paragraphs.iter()).enumerate() {
                if new.text == old.text {
                    continue;
                }
                // 文本变了却没被标脏：来源不明的改动 → 升级全量（不静默丢改动）。
                let Ok(block) = u32::try_from(index) else {
                    escalate = true;
                    break;
                };
                if !dirty.blocks().contains(&block) {
                    escalate = true;
                    break;
                }
            }
        }
        if !escalate {
            for &block in dirty.blocks() {
                let slot = usize::try_from(block)
                    .ok()
                    .and_then(|index| self.item_of_block.get(index).copied().flatten());
                if slot.is_none() {
                    // 脏块没有盒子：文本被清空/变成全缺字（块消失，§5.3 升级规则）。
                    escalate = true;
                    break;
                }
            }
        }
        if escalate {
            return self.rebuild_full(tree, font);
        }
        // ---- 增量：只重跑脏块的 pass 1 ----
        let mut rebuilt = 0usize;
        let mut dirty_slots: Vec<usize> = Vec::with_capacity(dirty.blocks().len());
        for &block in dirty.blocks() {
            let Some(block_index) = usize::try_from(block).ok() else {
                return self.rebuild_full(tree, font);
            };
            let Some(Some(slot)) = self.item_of_block.get(block_index).copied() else {
                return self.rebuild_full(tree, font);
            };
            let Some(CachedParagraph { style, text }) = next.get(block_index) else {
                return self.rebuild_full(tree, font);
            };
            let old_metrics = match self.items.get(slot) {
                Some(BuiltItem::Lines(built)) => built.metrics,
                _ => return self.rebuild_full(tree, font),
            };
            let shaper: Option<&dyn Shaper> = self.shaper.as_ref().map(|s| s as &dyn Shaper);
            let built = build::build_one_block(
                BlockId(block),
                style.kind,
                text,
                font,
                &self.setup,
                old_metrics,
                shaper,
                Some(&mut self.shape_cache),
            );
            let Some(mut built) = built else {
                // 块文本清空/全缺字 → 块消失，块集合变了 → 全量（§5.3）。
                return self.rebuild_full(tree, font);
            };
            built.space_before = style.space_before;
            built.space_after = style.space_after;
            if let Some(item) = self.items.get_mut(slot) {
                *item = BuiltItem::Lines(built);
            }
            rebuilt += 1;
            dirty_slots.push(slot);
        }
        self.paragraphs = next;
        dirty_slots.sort_unstable();
        dirty_slots.dedup();
        let Some(&first_dirty) = dirty_slots.first() else {
            // 脏集非空但一个可重排的块都没有（理论上不可达）——按无变化处理。
            return Ok(ReflowStats {
                rebuilt_blocks: rebuilt,
                converged_at: self.items.len(),
                escalated: false,
            });
        };
        // ---- pass 2：从旧检查点续跑，直到与旧检查点逐字段相等 ----
        let Some(start) = self.checkpoints.get(first_dirty).copied() else {
            return self.rebuild_full(tree, font);
        };
        // T-016：含脚注文档在上面的升级判据里已全量；这里传空注文数据（与改前同路径）。
        let empty_notes = build::NoteSection::default();
        let empty_refs: Vec<Vec<build::RefSite>> = self.items.iter().map(|_| Vec::new()).collect();
        let (segment_plan, segment_checkpoints) = stack::plan_placements_from(
            &self.items,
            &empty_refs,
            &self.setup,
            self.grid,
            &empty_notes,
            Some(start),
            first_dirty,
        )?;
        let base = start.plan_len;
        let mut converged_at = self.items.len();
        let mut splice: Option<(usize, usize)> = None; // (新计划下标, 旧计划下标)
        for (offset, checkpoint) in segment_checkpoints.iter().enumerate() {
            let item_index = first_dirty + offset;
            if item_index <= first_dirty {
                continue;
            }
            if checkpoint.same_state(&self.checkpoints[item_index]) {
                converged_at = item_index;
                splice = Some((checkpoint.plan_len, self.checkpoints[item_index].plan_len));
                break;
            }
        }
        // 计划拼接：旧前缀 + 段内新条目 +（收敛时）旧后缀。
        let new_len = match splice {
            Some((new_start, _)) => new_start,
            None => base + segment_plan.len(),
        };
        let new_entries = new_len.saturating_sub(base);
        if new_entries > segment_plan.len() {
            return self.rebuild_full(tree, font);
        }
        let mut new_plan: Vec<Placement> =
            Vec::with_capacity(new_entries + self.plan.len().saturating_sub(base));
        new_plan.extend_from_slice(&self.plan[..base.min(self.plan.len())]);
        new_plan.extend_from_slice(&segment_plan[..new_entries]);
        // 检查点拼接：旧前缀 + 段内（到收敛块为止）+ 旧后缀。
        // `segment_checkpoints[k]` = 放 `items[first_dirty + k]` 之前的状态，
        // 所以到收敛块 `converged_at` 为止要取 `keep + 1` 条（`converged_at` 之前的
        // 最后一条正好是"放收敛块之前"）。
        let keep = converged_at.saturating_sub(first_dirty);
        let mut new_checkpoints: Vec<Checkpoint> = self.checkpoints[..first_dirty].to_vec();
        new_checkpoints.extend(segment_checkpoints.iter().take(keep + 1));
        if let Some((new_start, old_start)) = splice {
            new_plan.extend_from_slice(&self.plan[old_start.min(self.plan.len())..]);
            debug_assert_eq!(
                new_plan.len(),
                new_start
                    + self
                        .plan
                        .len()
                        .saturating_sub(old_start.min(self.plan.len())),
                "计划拼接长度必须自洽"
            );
            new_checkpoints.extend_from_slice(
                &self.checkpoints[(converged_at + 1).min(self.checkpoints.len())..],
            );
        }
        debug_assert_eq!(
            new_checkpoints.len(),
            self.items.len() + 1,
            "检查点条数必须 = 块数 + 1"
        );
        // ---- pass 2：增量落页（失败一律回退全量落页）----
        let old_pages = MaterializedPages {
            pages: std::mem::take(&mut self.res.pages),
            glyph_count: self.res.glyph_count,
            page_starts: std::mem::take(&mut self.page_starts),
            page_glyphs: std::mem::take(&mut self.page_glyphs),
        };
        let (suffix_new, suffix_old) = match splice {
            Some((new_start, old_start)) => (Some(new_start), Some(old_start)),
            None => (None, None),
        };
        let materialized = match stack::materialize_incremental(
            &self.items,
            &new_plan,
            self.grid,
            old_pages,
            base,
            suffix_new,
            suffix_old,
            &empty_refs,
            &empty_notes,
        ) {
            Some(materialized) => materialized,
            None => stack::materialize_shared(
                &self.items,
                &empty_refs,
                &new_plan,
                self.grid,
                self.setup.content_height(),
                &empty_notes,
            ),
        };
        self.plan = new_plan;
        self.checkpoints = new_checkpoints;
        self.res = LayoutResult {
            setup: self.setup,
            pages: materialized.pages,
            glyph_count: materialized.glyph_count,
        };
        self.page_starts = materialized.page_starts;
        self.page_glyphs = materialized.page_glyphs;
        Ok(ReflowStats {
            rebuilt_blocks: rebuilt,
            converged_at,
            escalated: false,
        })
    }

    /// 全量重建（升级路径）：重跑所有块的 pass 1 + pass 2，但仍复用整形器与 shaping 缓存。
    ///
    /// 结果与 `layout::layout(tree, font, setup)` 逐字段相同（测试 ②③ 钉住）。
    fn rebuild_full(&mut self, tree: &Tree, font: &FontRef<'_>) -> Result<ReflowStats, MatiaError> {
        if !self.same_font(font) {
            self.refresh_font(font);
        }
        self.paragraphs = cached_paragraphs(tree, &self.setup);
        self.rebuild_pass1(tree, font)?;
        self.rebuild_pass2()?;
        Ok(ReflowStats {
            rebuilt_blocks: self.items.len(),
            converged_at: 0,
            escalated: true,
        })
    }

    /// 按 `tree` 重跑 pass 1（全量），留下 `items` / 块映射 / 网格。
    ///
    /// **T-015 起走 [`flows_styled`]**：表格也进 `items`（一行 = 一个表行），于是
    /// `cache.result()` 与 `layout::layout(tree)` 对含表格文档逐字段相等。
    /// **T-019 起目录/页码生成块也进 `items`**（`TOC` → 多行行盒、`PageNumber` → 一行），
    /// `flows_styled` 内部完成两 pass 不动点，所以首次全量的结果仍与 `layout::layout` 相等。
    ///
    /// 生成块（表格 / `TOC` / `PageNumber`）在本缓存里是**静态**的：它们不出现在
    /// `paragraphs`（脏检测以文本块为单位）、也不进 `item_of_block`（生成块 BlockId
    /// ≥ 文本块数，与文本 id 空间不相交）。编辑表格文本会因"节点不属于任何文本块"
    /// 被 `DirtySet::from_changed_nodes` 升级全量；含 `TOC`/`PageNumber` 的文档则由
    /// [`LayoutCache::relayout_in_place`] 的升级判据直接升级全量（T-019）。
    fn rebuild_pass1(&mut self, tree: &Tree, font: &FontRef<'_>) -> Result<(), MatiaError> {
        let (flows, styles, note_texts) = flows_styled(tree, &self.setup, font);
        let shaper: Option<&dyn Shaper> = self.shaper.as_ref().map(|s| s as &dyn Shaper);
        let built = build::build_flows_shaped(
            &flows,
            &styles,
            font,
            &self.setup,
            &note_texts,
            shaper,
            &mut self.shape_cache,
        );
        self.grid = built.grid;
        self.items = built.items;
        self.block_refs = built.block_refs;
        self.note_section = built.notes;
        self.item_block = Vec::with_capacity(self.items.len());
        self.item_of_block = vec![None; self.paragraphs.len()];
        for (slot, item) in self.items.iter().enumerate() {
            if let BuiltItem::Lines(block) = item {
                self.item_block.push(block.id.0);
                // 只有**文本块**有"块下标 → items 下标"映射；生成块（表格 / TOC /
                // PageNumber）的 id 在文本 id 空间之外（≥ `paragraphs.len()`，
                // 见 `layout.rs::flows_styled_once` 的 BlockId 契约），不参与脏块映射。
                let is_text_block =
                    block.table.is_none() && (block.id.0 as usize) < self.paragraphs.len();
                if is_text_block {
                    if let Some(slot_ref) = self.item_of_block.get_mut(block.id.0 as usize) {
                        *slot_ref = Some(slot);
                    }
                }
            }
        }
        Ok(())
    }

    /// 按当前 `items` 重跑 pass 2（全量），留下 `plan` / `checkpoints` / `res` / 页记账。
    fn rebuild_pass2(&mut self) -> Result<(), MatiaError> {
        let (plan, checkpoints) = stack::plan_placements(
            &self.items,
            &self.block_refs,
            &self.setup,
            self.grid,
            &self.note_section,
        )?;
        let materialized = stack::materialize_shared(
            &self.items,
            &self.block_refs,
            &plan,
            self.grid,
            self.setup.content_height(),
            &self.note_section,
        );
        self.plan = plan;
        self.checkpoints = checkpoints;
        self.res = LayoutResult {
            setup: self.setup,
            pages: materialized.pages,
            glyph_count: materialized.glyph_count,
        };
        self.page_starts = materialized.page_starts;
        self.page_glyphs = materialized.page_glyphs;
        Ok(())
    }

    /// 还是不是同一份字体字节（免哈希判据：地址 + 长度；不同才真算哈希）。
    fn same_font(&self, font: &FontRef<'_>) -> bool {
        let bytes = font.data().as_bytes();
        if bytes.as_ptr() as usize == self.font_ptr && bytes.len() == self.font_len {
            return true;
        }
        cache::fnv1a64(bytes) == self.font_hash
    }

    /// 换字体：重算哈希、重建整形器与 shaping 缓存（§5.5 的失效规则）。
    fn refresh_font(&mut self, font: &FontRef<'_>) {
        let bytes = font.data().as_bytes();
        self.font_hash = cache::fnv1a64(bytes);
        self.font_ptr = bytes.as_ptr() as usize;
        self.font_len = bytes.len();
        self.shaper = ShapeFont::new(bytes.to_vec(), font.ttc_index().unwrap_or(0)).ok();
        self.shape_cache = ShapeCache::new(self.font_hash);
    }
}

/// 语义树 → 缓存的段落序列（块下标 = 序列下标 = `paragraphs_indexed` 的位置）。
fn cached_paragraphs(tree: &Tree, setup: &PageSetup) -> Vec<CachedParagraph> {
    paragraphs_styled(tree, setup)
        .into_iter()
        .map(|(_owner, style, text)| CachedParagraph { style, text })
        .collect()
}
