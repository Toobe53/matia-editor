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

use std::collections::{BTreeSet, HashSet};

use skrifa::FontRef;

use crate::doc::resources::ResourceMap;
use crate::doc::Tree;
use crate::edit::doc_map::DocMap;
use crate::error::MatiaError;
use crate::layout::build;
use crate::layout::stack::{self, MaterializedPages, Placement, PlanCheckpoint};
use crate::layout::{
    attach_furniture_with_toc_ids, flows_styled, flows_styled_with_resources, numbering,
    paragraphs_styled, BlockId, BlockStyle, BuiltItem, FurnitureOpts, LayoutDiagnostic,
    LayoutOptions, LayoutResult, PageItem, PageSetup,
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
    /// R-43②：实际**重新落页**的页数（增量落页的收益口径）。
    ///
    /// 全量重建 / 落页回退全量时 `== result().pages.len()`；增量落页时只算重画区间
    /// 里的页——复用旧结果的前缀/后缀页不计（含图页复用因此可观测）。
    pub rebuilt_pages: usize,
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
    /// R-43②：实际重新落页的页数（语义见 [`ReflowStats::rebuilt_pages`]）
    pub rebuilt_pages: usize,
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
    /// R-41③：折算脏块的**来源节点下标**（[`DirtySet::from_changed_nodes`] 记录）。
    ///
    /// 为什么需要它：`DocMap` 的块空间是 `paragraphs_indexed`（**不含**题注块），而
    /// `LayoutCache` 的块空间是 `paragraphs_styled`（含题注块，T-072 起题注是正文块）。
    /// 含图题/表题的文档里两者会错位，若拿 `DocMap` 的块下标直接给缓存用，
    /// 要么误判"文本变了却没标脏"而升级全量（功能退化），要么更糟——标错块。
    /// 于是 `from_changed_nodes` 把来源节点记下来，缓存用**自己的**块空间重新折算
    /// （[`LayoutCache::resolve_changed_nodes`]）。手工 [`DirtySet::mark_block`] 的
    /// 脏集没有来源节点（`None`），按 §5.3 的"块下标"契约口径使用。
    changed_nodes: Option<Vec<usize>>,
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

    /// R-41③：折算脏块的来源节点下标；`None` = 脏集由 [`DirtySet::mark_block`] 直接
    /// 给出块下标（按 §5.3 的契约口径使用）。
    pub fn changed_nodes(&self) -> Option<&[usize]> {
        self.changed_nodes.as_deref()
    }

    /// 是否已升级为全量。
    pub fn escalated(&self) -> bool {
        self.escalated
    }

    /// 升级为全量（插件钩子/未知来源的安全阀，规格 §5.3 的 `escalate()`）。
    pub fn escalate(&mut self) {
        self.escalated = true;
        self.blocks.clear();
        self.changed_nodes = None;
    }

    /// 标脏一个块；已升级时是 no-op。返回是否新标脏。
    pub fn mark_block(&mut self, block: BlockId) -> bool {
        if self.escalated {
            return false;
        }
        // 手工块下标（§5.3 契约口径）与 `from_changed_nodes` 的来源节点混在一起无法
        // 判空间，这里统一切到"块下标"口径；缓存层对两者分别处置。
        self.changed_nodes = None;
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
        // 两侧都带来源节点才能保持"节点口径"；任一侧是手工块下标 → 退回块下标口径
        // （与改前完全一致的合并语义；真实编辑路径两帧都来自 `from_changed_nodes`）。
        match (&mut self.changed_nodes, &other.changed_nodes) {
            (Some(mine), Some(theirs)) => mine.extend_from_slice(theirs),
            _ => self.changed_nodes = None,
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
        // R-41③：记下来源节点，缓存层在自己的块空间重新折算（`DocMap` 是
        // `paragraphs_indexed` 口径，不含题注块；两者在含图题/表题文档里会错位）。
        // 这里仍按原口径把 `blocks` 填好：`blocks()` 的既有观察者（编辑器/测试）
        // 看到的值和改前逐项相同。注意必须在循环之后赋值——`mark_block` 会清掉它。
        dirty.changed_nodes = Some(changed_nodes.to_vec());
        dirty
    }
}

/// 缓存键里的一格资源（R-41③）：名称 + 像素尺寸 + 像素内容哈希。
///
/// 为什么用**内容哈希**而不是 `Arc` 指针：资源表是 `BTreeMap<String, DecodedImage>`，
/// `DecodedImage.rgba` 是普通 `Vec<u8>`（不是 `Arc`），换图必然换字节；而"同一块内存
/// 被原地改写"时指针判据会漏判。FNV-1a 是 shaping 缓存同一个哈希
/// （[`crate::shape::cache::fnv1a64`]）：确定性、无随机种子、跨进程稳定。
#[derive(Debug, Clone, PartialEq, Eq)]
struct ResourceDigest {
    /// 资源名（`Figure.text` 的同一口径）
    name: String,
    /// 像素宽
    width_px: u32,
    /// 像素高
    height_px: u32,
    /// RGBA 字节的 FNV-1a 64
    content_hash: u64,
}

/// furniture 开关/书名（R-41③；`enabled == false` 在键里规范化为 `None`）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct FurnitureDigest {
    /// 书名（偶数页页眉）；`None`/全空白 = 偶数页不印页眉
    doc_title: Option<String>,
}

/// 排版缓存键（R-41③）：**资源表内容 + furniture 开关/书名**。
///
/// 相等才允许复用上一轮的 pass 1 产物与分页计划；任一变化 →
/// [`LayoutCache::relayout_in_place_with_options`] 内部**立即失效并全量重排**
/// （不依赖调用方记得清缓存）。
///
/// 资源表的参与方式是内容而不是身份：名称 + 像素宽高 + RGBA 字节 FNV-1a 哈希。
/// [`ResourceMap`] 是 `BTreeMap`，迭代顺序按资源名稳定，所以同一张表算两次必相等；
/// 换一张**同尺寸但不同像素**的图也会因哈希不同而失效。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LayoutCacheKey {
    /// `resources` 是 `Some(空表)` 还是 `None` 会影响布局诊断（缺图会点名），
    /// 所以两者在键里必须可区分（虽然几何结果相同）。
    resources_present: bool,
    /// 按资源名升序的资源指纹
    resources: Vec<ResourceDigest>,
    /// `None` = 不产页眉页脚（`Some(FurnitureOpts{enabled:false})` 规范化成 `None`）
    furniture: Option<FurnitureDigest>,
}

impl LayoutCacheKey {
    /// 从统一入口的选项算键（[`LayoutOptions`]）。
    ///
    /// 每次重排都会调用：像素哈希是 O(资源字节)，典型 GUI 文档（几张几百 KB 的 PNG）
    /// 在亚毫秒级；换来的是"资源表内容变了但缓存没失效"这类静默错误不可能发生。
    pub fn of(options: &LayoutOptions<'_>) -> Self {
        let (resources_present, resources) = match options.resources {
            None => (false, Vec::new()),
            Some(map) => (
                true,
                map.iter()
                    .map(|(name, image)| ResourceDigest {
                        name: name.clone(),
                        width_px: image.width_px,
                        height_px: image.height_px,
                        content_hash: cache::fnv1a64(&image.rgba),
                    })
                    .collect(),
            ),
        };
        let furniture = match options.furniture {
            Some(opts) if opts.enabled => Some(FurnitureDigest {
                doc_title: opts.doc_title.map(str::to_string),
            }),
            _ => None,
        };
        Self {
            resources_present,
            resources,
            furniture,
        }
    }
}

/// 会话级排版缓存（规格 §5.2）。
///
/// 生命周期 = 打开到关闭：整形器与 shaping 缓存只建一次，编辑路径只重排脏块。
/// **`LayoutResult` 没有加字段**（规格 §5.2 的关键决定）：缓存旁挂在引擎里。
pub struct LayoutCache {
    /// 生效的页面设置（变化 = 全量；`relayout` 不接收新 setup）
    setup: PageSetup,
    /// R-41③ 缓存键：资源表内容 + furniture 开关/书名；变化 = 失效并全量
    key: LayoutCacheKey,
    /// R-41③：TOC 生成块的 `BlockId`（页眉页脚判目录页用；每次全量建流时刷新）
    toc_ids: Vec<BlockId>,
    /// R-41③：最近一次全量建流产出的布局诊断（与 `layout_with_options` 同源）
    diagnostics: Vec<LayoutDiagnostic>,
    /// 每个文本块（与 `paragraphs` 同序）的**归属节点下标**：把 [`DirtySet`] 的来源
    /// 节点折算回本缓存的块空间（`paragraphs_indexed` 与 `paragraphs_styled` 的错位见
    /// [`DirtySet::changed_nodes`] 的文档）
    owners: Vec<usize>,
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
        Self::new_with_options(tree, font, setup, &LayoutOptions::default())
    }

    /// **首次**：按统一入口选项（资源表 + 页眉页脚）全量排版并留下所有中间物。
    ///
    /// `LayoutOptions::default()` 时与 [`LayoutCache::new`] 逐字段相同（无图无 headers
    /// 文档的默认路径零行为变化）。`options.resources` 进 pass 1 的建流（图流），
    /// `options.furniture` 在 pass 2 完成后给每页附页眉页脚；两者都进缓存键。
    ///
    /// # Errors
    ///
    /// 与 [`LayoutCache::new`] 同。
    pub fn new_with_options(
        tree: &Tree,
        font: &FontRef<'_>,
        setup: &PageSetup,
        options: &LayoutOptions<'_>,
    ) -> Result<Self, MatiaError> {
        setup.validate()?;
        let bytes = font.data().as_bytes();
        let font_hash = cache::fnv1a64(bytes);
        let shaper = ShapeFont::new(bytes.to_vec(), font.ttc_index().unwrap_or(0)).ok();
        let mut cache = Self {
            setup: *setup,
            key: LayoutCacheKey::of(options),
            toc_ids: Vec::new(),
            diagnostics: Vec::new(),
            owners: Vec::new(),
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
        // 全量重建（与后续"升级全量"同一实现）：pass 1 建流（含资源表）+ pass 2 分页
        // + 附页眉页脚 + 记下诊断，一步到位。
        cache.rebuild_full(tree, font, options)?;
        Ok(cache)
    }

    /// 最新排版结果（**按引用**；不 clone 每页，规格 §5.2）。
    pub fn result(&self) -> &LayoutResult {
        &self.res
    }

    /// 生效的缓存键（资源表内容 + furniture 开关/书名）。
    ///
    /// 测试用它钉"键差异 → 失效"；生产路径不需要读它（失效在
    /// [`LayoutCache::relayout_in_place_with_options`] 内部自动发生）。
    pub fn key(&self) -> &LayoutCacheKey {
        &self.key
    }

    /// 最近一次**全量**建流产出的布局诊断（与 `layout_with_options` 同源）。
    ///
    /// 增量编辑不重跑建流，但文本块编辑不会改变诊断来源：`Figure` / `CrossRef`
    /// 节点的改动不属于任何文本块，会被升级为全量重排并刷新本表。
    pub fn diagnostics(&self) -> &[LayoutDiagnostic] {
        &self.diagnostics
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
        self.relayout_with_options(tree, dirty, font, &LayoutOptions::default())
    }

    /// [`LayoutCache::relayout`] 的**统一入口选项版**（R-41③）：资源表/页眉页脚参与
    /// 缓存键；结果与 `layout_with_options(.., options)` 逐字段相同。
    ///
    /// # Errors
    ///
    /// 与 [`LayoutCache::relayout_in_place_with_options`] 同。
    pub fn relayout_with_options(
        &mut self,
        tree: &Tree,
        dirty: &DirtySet,
        font: &FontRef<'_>,
        options: &LayoutOptions<'_>,
    ) -> Result<Reflow, MatiaError> {
        let stats = self.relayout_in_place_with_options(tree, dirty, font, options)?;
        Ok(Reflow {
            res: self.res.clone(),
            rebuilt_blocks: stats.rebuilt_blocks,
            rebuilt_pages: stats.rebuilt_pages,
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
        self.relayout_in_place_with_options(tree, dirty, font, &LayoutOptions::default())
    }

    /// [`LayoutCache::relayout_in_place`] 的**统一入口选项版**（R-41③）。
    ///
    /// 资源表内容与 furniture 开关/书名一起进缓存键：任一变化 → 本次**升级全量**
    /// 并用新选项重排（`escalated == true`、`rebuilt_blocks == items.len()`），
    /// 绝不误复用旧结果。键没变时走原增量路径（含图文档的图/题注作为生成块复用）。
    ///
    /// # Errors
    ///
    /// 与 [`LayoutCache::relayout_in_place`] 同。
    pub fn relayout_in_place_with_options(
        &mut self,
        tree: &Tree,
        dirty: &DirtySet,
        font: &FontRef<'_>,
        options: &LayoutOptions<'_>,
    ) -> Result<ReflowStats, MatiaError> {
        let font_changed = !self.same_font(font);
        if font_changed {
            self.refresh_font(font);
        }
        // ---- R-41③ 缓存键：资源表内容 / furniture 开关+书名 任一变化 → 失效并全量 ----
        // 每一击键都算一次键：资源用**内容**哈希（见 [`LayoutCacheKey::of`]），
        // 所以"换了图但忘清缓存"这类静默错误在这里被结构性挡住。
        let key_changed = LayoutCacheKey::of(options) != self.key;
        let (next, next_owners) = styled_paragraphs(tree, &self.setup);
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
        // R-43②：图目录（`FigureList`）的页码标签 = 该图题注块所在页（两 pass 不动点）。
        // 它比 TOC 窄：只有"图题注块换页"或"题注文本变"才会让标签/条目标题过期。
        // 精确判据在计划拼好之后用 [`stack::figure_pages_changed`] 检查（见下），
        // 所以这里**不**把它并进 `has_generated_nodes`（否则带图目录的整本书每次击键
        // 都退化成全量，B1 预算判据会红）。
        let has_figure_list = tree.nodes.iter().any(|n| n.kind == "FigureList");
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
            || key_changed
            || dirty.escalated()
            || has_footnotes
            || had_footnotes
            || next.len() != self.paragraphs.len()
            // 块归属变了（题注被并进图流/块文本清空）→ 块空间变了，不能按旧表增量。
            || next_owners != self.owners
            || next
                .iter()
                .zip(self.paragraphs.iter())
                .any(|(a, b)| a.style != b.style)
            || (has_generated_nodes && !dirty.blocks().is_empty());
        // ---- R-41③ 脏块解析：优先按**来源节点**在本缓存块空间重新折算 ----
        // `DocMap` 的块空间是 `paragraphs_indexed`（不含题注块），含图题/表题文档里
        // 与排版块空间（`paragraphs_styled`）错位；`from_changed_nodes` 记下了来源节点
        // （见 [`DirtySet::changed_nodes`]），这里用本缓存的 `owners` 表折算。
        // 折算不了 = 不知道影响什么 → 升级全量（正确性优先）。
        let resolved = match dirty.changed_nodes() {
            Some(nodes) => match self.resolve_changed_nodes(tree, nodes) {
                Some(blocks) => blocks,
                None => {
                    escalate = true;
                    BTreeSet::new()
                }
            },
            None => dirty.blocks().clone(),
        };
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
                if !resolved.contains(&block) {
                    escalate = true;
                    break;
                }
            }
        }
        if !escalate {
            for &block in &resolved {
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
            return self.rebuild_full(tree, font, options);
        }
        // ---- 增量：只重跑脏块的 pass 1 ----
        let mut rebuilt = 0usize;
        // R-43②：脏块里有没有**图题注块**（题注文本变了 → 图目录的条目标题过期，
        // 增量不重建图目录生成块，必须升级全量）。
        let mut rebuilt_figure_caption = false;
        let mut dirty_slots: Vec<usize> = Vec::with_capacity(resolved.len());
        for &block in &resolved {
            let Some(block_index) = usize::try_from(block).ok() else {
                return self.rebuild_full(tree, font, options);
            };
            let Some(Some(slot)) = self.item_of_block.get(block_index).copied() else {
                return self.rebuild_full(tree, font, options);
            };
            let Some(CachedParagraph { style, text }) = next.get(block_index) else {
                return self.rebuild_full(tree, font, options);
            };
            let old_metrics = match self.items.get(slot) {
                Some(BuiltItem::Lines(built)) => built.metrics,
                // R-43②：图盒的题注也是文本块（`paragraphs_styled` 口径），题注文本编辑
                // 只重建题注行盒；图几何（像素/尺寸/间距）与 `caption_top_offset` 原样保留，
                // 所以"图 + 题注"的原子组关系在增量重建里不会被破坏。
                Some(BuiltItem::Figure(fig)) => fig.caption.metrics,
                _ => return self.rebuild_full(tree, font, options),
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
                return self.rebuild_full(tree, font, options);
            };
            built.space_before = style.space_before;
            built.space_after = style.space_after;
            if let Some(item) = self.items.get_mut(slot) {
                match item {
                    BuiltItem::Lines(lines) => *lines = built,
                    // R-43②：题注槽位是图盒 → 只换题注行盒，图数据原样保留。
                    BuiltItem::Figure(fig) => {
                        fig.caption = built;
                        rebuilt_figure_caption = true;
                    }
                    _ => return self.rebuild_full(tree, font, options),
                }
            }
            rebuilt += 1;
            dirty_slots.push(slot);
        }
        self.paragraphs = next;
        self.owners = next_owners;
        dirty_slots.sort_unstable();
        dirty_slots.dedup();
        let Some(&first_dirty) = dirty_slots.first() else {
            // 脏集非空但一个可重排的块都没有（理论上不可达）——按无变化处理。
            return Ok(ReflowStats {
                rebuilt_blocks: rebuilt,
                rebuilt_pages: 0, // 一个可重排的块都没有 → 一页都没重画
                converged_at: self.items.len(),
                escalated: false,
            });
        };
        // ---- pass 2：从旧检查点续跑，直到与旧检查点逐字段相等 ----
        let Some(start) = self.checkpoints.get(first_dirty).copied() else {
            return self.rebuild_full(tree, font, options);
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
            return self.rebuild_full(tree, font, options);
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
        // ---- R-43② 图目录安全阀：图题注块换页/题注文本变了 → 页码标签或条目标题过期 ----
        // 精细判据（只对带 `FigureList` 的文档生效，无图/无图目录文档零额外行为）：
        // 1. 脏块里有图题注块（标题文本可能变）；
        // 2. 任一图题注块在旧/新计划里落在**不同的页**（页码标签会变）。
        // 命中任一 → 升级全量（重跑两 pass 不动点，图目录标签逐字段正确）。
        if has_figure_list
            && (rebuilt_figure_caption
                || stack::figure_pages_changed(
                    &self.items,
                    &self.plan,
                    &new_plan,
                    &self.page_starts,
                ))
        {
            return self.rebuild_full(tree, font, options);
        }
        // ---- pass 2：增量落页（失败一律回退全量落页）----
        let old_pages = MaterializedPages {
            pages: std::mem::take(&mut self.res.pages),
            glyph_count: self.res.glyph_count,
            page_starts: std::mem::take(&mut self.page_starts),
            page_glyphs: std::mem::take(&mut self.page_glyphs),
            // 旧产物的"重画页数"不再有意义：增量路径会重写它，全量回退会重新统计。
            rebuilt_pages: 0,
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
        // R-41③：增量落页后页眉页脚必须按**整份结果**重算（章名是跨页派生态，
        // 复用后缀页时旧页眉可能已过期；目录页判定也依赖本页 blocks）。
        self.apply_furniture(font);
        Ok(ReflowStats {
            rebuilt_blocks: rebuilt,
            rebuilt_pages: materialized.rebuilt_pages,
            converged_at,
            escalated: false,
        })
    }

    /// 全量重建（升级路径）：重跑所有块的 pass 1 + pass 2，但仍复用整形器与 shaping 缓存。
    ///
    /// 结果与 `layout::layout(tree, font, setup)`（默认选项）或
    /// `layout_with_options(tree, font, setup, options)` 逐字段相同（测试钉住）。
    /// 本函数同时是**缓存键变化时的失效路径**：先刷新键与块表，再用新选项重排。
    fn rebuild_full(
        &mut self,
        tree: &Tree,
        font: &FontRef<'_>,
        options: &LayoutOptions<'_>,
    ) -> Result<ReflowStats, MatiaError> {
        if !self.same_font(font) {
            self.refresh_font(font);
        }
        // 键在**重排之前**更新：`rebuild_pass1/pass2` 用 `self.key` 决定建流资源与
        // 是否附页眉页脚，所以必须先刷新（哪怕本次是失败回退，也不会拿旧键误复用）。
        self.key = LayoutCacheKey::of(options);
        let (paragraphs, owners) = styled_paragraphs(tree, &self.setup);
        self.paragraphs = paragraphs;
        self.owners = owners;
        self.rebuild_pass1(tree, font, options.resources)?;
        self.rebuild_pass2(font)?;
        Ok(ReflowStats {
            rebuilt_blocks: self.items.len(),
            // 全量重建 = 每一页都重新落页（`rebuild_pass2` 走 `materialize_shared`）。
            rebuilt_pages: self.res.pages.len(),
            converged_at: 0,
            escalated: true,
        })
    }

    /// 按 `tree` 重跑 pass 1（全量），留下 `items` / 块映射 / 网格 / 渲染诊断。
    ///
    /// **T-015 起走统一建流**：表格也进 `items`（一行 = 一个表行），于是
    /// `cache.result()` 与 `layout::layout(tree)` 对含表格文档逐字段相等。
    /// **T-019 起目录/页码生成块也进 `items`**（`TOC` → 多行行盒、`PageNumber` → 一行），
    /// 建流内部完成两 pass 不动点，所以首次全量的结果仍与 `layout::layout` 相等。
    /// **R-41③ 起带资源表**：走 `flows_styled_with_resources`（与 `layout_with_options`
    /// 同一条链），图/题注进 `items`、图资源诊断一并收下、TOC 生成块 id 存表供页眉页脚
    /// 判目录页。
    ///
    /// 生成块（表格 / `TOC` / `PageNumber` / `FigureList`）在本缓存里是**静态**的：它们不出现在
    /// `paragraphs`（脏检测以文本块为单位）、也不进 `item_of_block`（生成块 BlockId
    /// ≥ 文本块数，与文本 id 空间不相交）。编辑表格文本会因"节点不属于任何文本块"
    /// 被 `DirtySet::from_changed_nodes` 升级全量；含 `TOC`/`PageNumber` 的文档则由
    /// [`LayoutCache::relayout_in_place`] 的升级判据直接升级全量（T-019）。
    fn rebuild_pass1(
        &mut self,
        tree: &Tree,
        font: &FontRef<'_>,
        resources: Option<&ResourceMap>,
    ) -> Result<(), MatiaError> {
        // 无资源表时走**既有** `flows_styled`（与改前逐字段相同）；有资源表时才走
        // R-41③ 的资源版。两类建流是同一实现的两个入口，诊断同源（无资源表时图不进
        // 排版，所以只剩编号/引用那一路，与 `layout_with_options` 的 `None` 分支一致）。
        let (flows, styles, note_texts, diagnostics) = match resources {
            Some(resources) => {
                flows_styled_with_resources(tree, &self.setup, font, Some(resources))
            }
            None => {
                let (flows, styles, notes) = flows_styled(tree, &self.setup, font);
                (flows, styles, notes, numbering(tree).diagnostics)
            }
        };
        self.diagnostics = diagnostics;
        self.toc_ids = flows
            .iter()
            .filter_map(|flow| match flow {
                build::Flow::Toc(toc) => Some(toc.id),
                _ => None,
            })
            .collect();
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
            // `items[i]` 的块 id（`item_block` 的不变量：长度 == `items.len()`）。
            let block_id = match item {
                BuiltItem::Lines(block) => Some(block.id),
                // R-43②：图盒的文本块 id 是**题注块 id**（图本身不产行，题注走
                // `Page::blocks`）——题注文本编辑据此定位到图盒槽位。
                BuiltItem::Figure(fig) => Some(fig.caption.id),
                BuiltItem::Fixed(b) => Some(b.id),
                BuiltItem::Table(t) => Some(t.id),
                BuiltItem::Float(f) => Some(f.id),
            };
            if let Some(id) = block_id {
                self.item_block.push(id.0);
            }
            // 只有**文本块**有"块下标 → items 下标"映射；生成块（表格 / TOC /
            // PageNumber / FigureList）的 id 在文本 id 空间之外（≥ `paragraphs.len()`，
            // 见 `layout.rs::flows_styled_once` 的 BlockId 契约），不参与脏块映射。
            //
            // 文本块的"文本 id"口径：
            // - 行盒：`block.table.is_none()` 才是文本块（表格块的 id 是生成块 id 空间）；
            // - 图盒（R-43②）：题注行盒的 id 就是题注文本块的 id，图盒本身没有别的
            //   文本 id——题注在 `paragraphs_styled` 里的下标 == `caption.id.0`。
            let text_id = match item {
                BuiltItem::Lines(block) if block.table.is_none() => Some(block.id.0),
                BuiltItem::Figure(fig) => Some(fig.caption.id.0),
                _ => None,
            };
            if let Some(text_id) = text_id {
                if (text_id as usize) < self.paragraphs.len() {
                    if let Some(slot_ref) = self.item_of_block.get_mut(text_id as usize) {
                        *slot_ref = Some(slot);
                    }
                }
            }
        }
        Ok(())
    }

    /// 按当前 `items` 重跑 pass 2（全量），留下 `plan` / `checkpoints` / `res` / 页记账。
    ///
    /// R-41③：落页完成后按缓存键里的 furniture 附页眉页脚（不占版心高、不改分页，
    /// 所以必须在 pass 2 之后；与 `layout_with_options` 的调用顺序一致）。
    fn rebuild_pass2(&mut self, font: &FontRef<'_>) -> Result<(), MatiaError> {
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
        self.apply_furniture(font);
        Ok(())
    }

    /// R-41③：按缓存键里的 furniture 给**整份结果**重算页眉页脚。
    ///
    /// 为什么每次都整份重算而不是只补新页：奇数页页眉 = 该页之前（含该页）最近的
    /// `Heading1` 文本，是**跨页派生态**；增量重排复用的后缀页在脏块含标题时页眉会过期。
    /// 整份重算（先剥掉上一轮附挂的 Furniture 再按页序扫章名）与全量
    /// `layout_with_options` 的 `attach_furniture` 是同一实现、同一顺序，所以结果逐字段相同；
    /// 代价是 O(页数 × 每页块数)，相对 pass 1 的整形成本可忽略。
    ///
    /// 无 furniture（`key.furniture == None`）时是 no-op——无图无 headers 的默认路径
    /// 因此零行为变化（连一次扫描都不做）。
    fn apply_furniture(&mut self, font: &FontRef<'_>) {
        let Some(furniture) = self.key.furniture.as_ref() else {
            return;
        };
        // 增量复用旧页时上一轮的页眉页脚还在页上：先整体剥掉再重算，避免重复。
        for page in &mut self.res.pages {
            page.items
                .retain(|item| !matches!(item, PageItem::Furniture(_)));
        }
        let toc_ids: HashSet<BlockId> = self.toc_ids.iter().copied().collect();
        let opts = FurnitureOpts {
            doc_title: furniture.doc_title.as_deref(),
            enabled: true,
        };
        attach_furniture_with_toc_ids(&mut self.res, &toc_ids, font, &self.setup, &opts);
    }

    /// R-41③：把来源节点下标折算成**本缓存块空间**的脏块集合。
    ///
    /// `None` = 有节点不属于任何文本块（容器/图/表/生成节点）——按 §5.3「不知道影响
    /// 什么就升级全量」处置。折算规则：
    /// 1. 节点自己就是某个文本块的 owner → 该块（普通段落/标题/题注）；
    /// 2. 否则沿 `parent` 向上找第一个 owner 块（聚合块：子节点文本被父块聚合）；
    /// 3. 都没有 → `None`。
    fn resolve_changed_nodes(&self, tree: &Tree, changed_nodes: &[usize]) -> Option<BTreeSet<u32>> {
        let mut blocks = BTreeSet::new();
        for &node in changed_nodes {
            let mut cursor = Some(node);
            // 防御畸形树（父指针成环）：最多走 nodes.len() 步。
            let mut guard = tree.nodes.len().saturating_add(1);
            let mut found = None;
            while let Some(index) = cursor {
                if guard == 0 {
                    break;
                }
                guard -= 1;
                if let Some(block) = self.block_of_owner(index) {
                    found = Some(block);
                    break;
                }
                cursor = tree.nodes.get(index).and_then(|node| node.parent);
            }
            match found {
                Some(block) => {
                    blocks.insert(block.0);
                }
                None => return None,
            }
        }
        Some(blocks)
    }

    /// 归属节点下标 → 本缓存的块下标（`owners` 与 `paragraphs` 同序）。
    fn block_of_owner(&self, owner: usize) -> Option<BlockId> {
        let index = self.owners.iter().position(|&value| value == owner)?;
        u32::try_from(index).ok().map(BlockId)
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

/// 语义树 → 缓存的段落序列 + 每块归属节点下标（块下标 = 序列下标）。
///
/// 用 [`paragraphs_styled`]（**含题注块**，T-072 起题注是正文块）而不是
/// `paragraphs_indexed`：排版流的文本块 id 就是这个顺序，缓存要跟 `items` 对得上。
/// `owners` 供 [`LayoutCache::resolve_changed_nodes`] 把 `DocMap` 口径的来源节点
/// 折算回本缓存块空间。
fn styled_paragraphs(tree: &Tree, setup: &PageSetup) -> (Vec<CachedParagraph>, Vec<usize>) {
    let styled = paragraphs_styled(tree, setup);
    let owners = styled.iter().map(|(owner, _, _)| *owner).collect();
    let paragraphs = styled
        .into_iter()
        .map(|(_, style, text)| CachedParagraph { style, text })
        .collect();
    (paragraphs, owners)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::resources::DecodedImage;
    use crate::doc::{Node, NodeProps, Tree, SUPPORTED_FORMAT};
    use crate::layout::{layout_with_options, FurnitureOpts, LayoutOptions, PageSetup};

    /// 与仓内既有测试同约定：字体缺失就跳过（不假绿）。
    fn load_font() -> Option<Vec<u8>> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("assets/fonts/SourceHanSerifSC-Regular.otf");
        let bytes = std::fs::read(path).ok()?;
        if bytes.is_empty() {
            None
        } else {
            Some(bytes)
        }
    }

    fn black_image(width_px: u32, height_px: u32) -> DecodedImage {
        let mut rgba = Vec::with_capacity(width_px as usize * height_px as usize * 4);
        for _ in 0..width_px as usize * height_px as usize {
            rgba.extend_from_slice(&[0, 0, 0, 255]);
        }
        DecodedImage {
            width_px,
            height_px,
            rgba,
        }
    }

    /// 含图树：Document → 图前正文 / Figure / FigureCaption / 图后正文。
    ///
    /// 题注节点是**文本块**（`paragraphs_styled` 口径），但 `paragraphs_indexed`
    /// 不含它——这正是 `DirtySet` 里的来源节点需要重新折算的场景。
    fn tree_with_figure(resource: &str) -> Tree {
        let nodes = vec![
            Node {
                id: "doc-0001".into(),
                kind: "Document".into(),
                parent: None,
                unknown: false,
                text: String::new(),
                props: NodeProps::default(),
            },
            Node {
                id: "par-0002".into(),
                kind: "Paragraph".into(),
                parent: Some(0),
                unknown: false,
                text: "图前正文。".into(),
                props: NodeProps::default(),
            },
            Node {
                id: "fig-0003".into(),
                kind: "Figure".into(),
                parent: Some(0),
                unknown: false,
                text: resource.into(),
                props: NodeProps::default(),
            },
            Node {
                id: "cap-0004".into(),
                kind: "FigureCaption".into(),
                parent: Some(0),
                unknown: false,
                text: "图说明".into(),
                props: NodeProps::default(),
            },
            Node {
                id: "par-0005".into(),
                kind: "Paragraph".into(),
                parent: Some(0),
                unknown: false,
                text: "图后正文。".into(),
                props: NodeProps::default(),
            },
        ];
        Tree {
            nodes,
            format_version: SUPPORTED_FORMAT,
        }
    }

    /// 改末段一个字（末节点 = 图后正文）。
    fn edit_last_paragraph(tree: &Tree) -> (Tree, usize) {
        let mut edited = tree.clone();
        let last = edited.nodes.len() - 1;
        edited.nodes[last].text.push('。');
        (edited, last)
    }

    fn dirty_for(tree: &Tree, node: usize) -> DirtySet {
        let map = DocMap::build(tree).expect("DocMap::build");
        DirtySet::from_changed_nodes(&map, &[node], false)
    }

    fn full(
        tree: &Tree,
        font: &FontRef<'_>,
        setup: &PageSetup,
        options: &LayoutOptions<'_>,
    ) -> LayoutResult {
        layout_with_options(tree, font, setup, options)
            .expect("全量统一入口排版")
            .0
    }

    /// R-41③：缓存键必须包含**资源表内容**与 **furniture 开关/书名**。
    ///
    /// 判据分两层：① 键类型层面，名称/尺寸/像素/存在性/furniture 任一不同 → 键不等；
    /// ② 行为层面，键不等 → `relayout_in_place_with_options` 升级全量（`escalated ==
    /// true`）且结果 == 全量入口——**绝不误复用**旧资源/旧开关的结果。
    #[test]
    fn test_layout_cache_key_includes_resources_and_furniture() {
        let mut dot = ResourceMap::new();
        dot.insert("figs/dot.png".into(), black_image(96, 48));
        // 同尺寸、同资源名，但一个像素不同（alpha 改为 128）：内容哈希必须变。
        let mut dot_changed = ResourceMap::new();
        let mut changed_pixels = black_image(96, 48);
        changed_pixels.rgba[3] = 128;
        dot_changed.insert("figs/dot.png".into(), changed_pixels);
        // 尺寸不同。
        let mut dot_resized = ResourceMap::new();
        dot_resized.insert("figs/dot.png".into(), black_image(48, 96));

        let base = LayoutOptions {
            resources: Some(&dot),
            furniture: None,
        };
        let furniture = LayoutOptions {
            resources: Some(&dot),
            furniture: Some(FurnitureOpts {
                doc_title: Some("书"),
                enabled: true,
            }),
        };
        let furniture_other_title = LayoutOptions {
            resources: Some(&dot),
            furniture: Some(FurnitureOpts {
                doc_title: Some("另一本书"),
                enabled: true,
            }),
        };
        let furniture_disabled = LayoutOptions {
            resources: Some(&dot),
            furniture: Some(FurnitureOpts {
                doc_title: Some("书"),
                enabled: false,
            }),
        };
        let changed = LayoutOptions {
            resources: Some(&dot_changed),
            furniture: None,
        };
        let resized = LayoutOptions {
            resources: Some(&dot_resized),
            furniture: None,
        };
        let no_resources = LayoutOptions {
            resources: None,
            furniture: None,
        };
        let empty_resources = LayoutOptions {
            resources: Some(&ResourceMap::new()),
            furniture: None,
        };

        assert_eq!(
            LayoutCacheKey::of(&base),
            LayoutCacheKey::of(&base),
            "同一组输入算两次键必须相等（BTreeMap 迭代顺序稳定）"
        );
        assert_ne!(
            LayoutCacheKey::of(&base),
            LayoutCacheKey::of(&furniture),
            "furniture 开关进键：开页眉页脚必须改变键"
        );
        assert_ne!(
            LayoutCacheKey::of(&furniture),
            LayoutCacheKey::of(&furniture_other_title),
            "书名进键：偶数页页眉文本变了必须失效"
        );
        assert_eq!(
            LayoutCacheKey::of(&base),
            LayoutCacheKey::of(&furniture_disabled),
            "`furniture: Some(enabled=false)` 与 `None` 等价（规范化）"
        );
        assert_ne!(
            LayoutCacheKey::of(&base),
            LayoutCacheKey::of(&changed),
            "像素内容进键：同尺寸换像素必须失效"
        );
        assert_ne!(
            LayoutCacheKey::of(&base),
            LayoutCacheKey::of(&resized),
            "像素尺寸进键"
        );
        assert_ne!(
            LayoutCacheKey::of(&no_resources),
            LayoutCacheKey::of(&empty_resources),
            "`resources: None` 与 `Some(空表)` 诊断不同（缺图点名），键必须可区分"
        );

        let Some(font_bytes) = load_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let font = FontRef::new(&font_bytes).expect("字体解析");
        let setup = PageSetup::a4_default();
        let tree = tree_with_figure("figs/dot.png");
        let mut cache =
            LayoutCache::new_with_options(&tree, &font, &setup, &base).expect("首次全量排版");
        assert_eq!(
            cache.result(),
            &full(&tree, &font, &setup, &base),
            "首次全量（含资源表）必须与统一入口逐字段相等"
        );
        // 换资源表 + 开 furniture：键全变 → 必须升级全量（哪怕没有脏块）。
        let stats = cache
            .relayout_in_place_with_options(&tree, &DirtySet::new(), &font, &furniture_other_title)
            .expect("换资源/开页眉页脚重排");
        assert!(
            stats.escalated,
            "缓存键变化（资源表内容/furniture）必须失效并全量，不得误复用（实得 escalated=false）"
        );
        assert_eq!(
            cache.result(),
            &full(&tree, &font, &setup, &furniture_other_title),
            "键变化后的结果必须 == 统一入口全量（新资源/新开关生效）"
        );
        assert_eq!(
            cache.key(),
            &LayoutCacheKey::of(&furniture_other_title),
            "失效后缓存键必须更新为新输入"
        );
    }

    /// R-41③：同一资源表 + 同 furniture 开关 → 允许复用；改一个字只重排 1 块。
    #[test]
    fn test_layout_cache_reuses_with_same_resources() {
        let Some(font_bytes) = load_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let font = FontRef::new(&font_bytes).expect("字体解析");
        let setup = PageSetup::a4_default();
        let tree = tree_with_figure("figs/dot.png");
        let mut resources = ResourceMap::new();
        resources.insert("figs/dot.png".into(), black_image(96, 48));
        let options = LayoutOptions {
            resources: Some(&resources),
            furniture: Some(FurnitureOpts {
                doc_title: Some("含图书"),
                enabled: true,
            }),
        };
        let mut cache =
            LayoutCache::new_with_options(&tree, &font, &setup, &options).expect("首次全量排版");
        assert_eq!(cache.key(), &LayoutCacheKey::of(&options));
        let (edited, last) = edit_last_paragraph(&tree);
        let dirty = dirty_for(&edited, last);
        assert_eq!(
            dirty.changed_nodes(),
            Some([last].as_slice()),
            "`from_changed_nodes` 必须保留来源节点，供缓存重新折算块空间"
        );
        assert_eq!(
            dirty.blocks().iter().copied().collect::<Vec<_>>(),
            vec![1],
            "DocMap（paragraphs_indexed）口径：末段是块 1（不含题注块）"
        );
        let stats = cache
            .relayout_in_place_with_options(&edited, &dirty, &font, &options)
            .expect("增量重排");
        assert!(
            !stats.escalated,
            "同一资源表 + 同 furniture 的文本编辑不得升级全量（escalated = true 说明键误判）"
        );
        assert_eq!(
            stats.rebuilt_blocks, 1,
            "只重排脏块：rebuilt_blocks 必须 == 1（实得 {}）",
            stats.rebuilt_blocks
        );
        assert_eq!(
            cache.key(),
            &LayoutCacheKey::of(&options),
            "键未变时缓存键保持同一值（下一轮仍可复用）"
        );
        assert_eq!(
            cache.result(),
            &full(&edited, &font, &setup, &options),
            "含图 + 页眉页脚的增量结果必须与统一入口全量逐字段相等"
        );
        // 连续第二次编辑：同一资源表仍能复用（命中不是一次性的）。
        let (edited_twice, _) = edit_last_paragraph(&edited);
        let dirty_twice = dirty_for(&edited_twice, last);
        let stats_twice = cache
            .relayout_in_place_with_options(&edited_twice, &dirty_twice, &font, &options)
            .expect("第二次增量重排");
        assert!(
            !stats_twice.escalated,
            "同键连续编辑必须继续复用（第二击键不得升级）"
        );
        assert_eq!(
            cache.result(),
            &full(&edited_twice, &font, &setup, &options),
            "连续增量结果仍必须 == 全量"
        );
    }
}
