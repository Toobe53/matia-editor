// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! pass 2 —— block stacking（开发文档 §23）：盒子 → 页。
//!
//! 这里只做**纵向决策**：分页、孤行寡行（TD-01a）、基线贴网格、`Block::top`。
//! **不碰字体、不碰断行**——这是 §23 拆分的全部意义：表格/浮动体将来只在
//! 本 pass 加全局视野，不必回头动 pass 1。
//!
//! ## 为什么"换页重排"是恒等操作（= 零行为变化的根据）
//!
//! 旧实现把断行、行内定位与分页写在同一个循环里，换页时靠 `cursor_at` 快照把
//! `from_item`/`from_token` 退回去**重新摆一遍那一行**。而一行的行内布局
//! （每个字形的 x、行宽、badness）只取决于 `items`/`tokens`/断点，与页无关——
//! 所以"退回去重摆"与"直接复用已经摆好的那一行"结果必然相同。
//! 本 pass 因此把分页做成两阶段：
//!
//! 1. **阶段 A**（[`plan_placements`]）：只算"每行落到哪页、哪个片段、基线在哪"，
//!    纯整数游标运算，不动任何字形数据；孤寡行"断点前移"只是删掉计划尾部几行。
//! 2. **阶段 B**（[`materialize`]）：按计划把行**搬**进 `Page`，每行只搬一次（不 clone）。
//!
//! 两条不变量把"两阶段"钉回"单循环"的语义：
//! - pass 1 产出的第 `i` 行 == 旧实现的第 `i` 个断点（见 [`BuiltBlock::lines`]）；
//! - `glyph_count` 是"投放 − 撤回"记账的净值，等于最终落在页上的字形总数。
#![deny(missing_docs)]

use crate::error::{Code, MatiaError, Result};
use crate::geom::Length;
use crate::page::{self, Grid};

use super::build::{BreakToLine, BuiltBlock, KindMetrics, NoteSection, RefSite};
use super::table::{TABLE_MIN_SIDE, TABLE_RULE_THICKNESS};
use super::{
    first_baseline, Block, BlockId, BlockKind, BuiltItem, FigureBox, FigureContent, FigureImage,
    FixedBox, FixedPayload, Footprint, GlyphBox, Line, Page, PageCursor, PageImage, PageItem,
    PageMark, PageSetup, RetreatBudget, TableBox, TableSlice, FOOTNOTE_AREA_ID,
};
use skrifa::GlyphId;

// TD-01a：孤寡行阈值。模板规格未定，先写死 2/2——**不改 `PageSetup`**
//（那是契约文件，`test_contract_page_setup_fields` 钉着字段集）。
// 见 docs/tech-debt.md 的 TD-01 备注：规格落地后这两个数应来自模板。
/// 断点之后至少保留的行数（寡行）
const WIDOW_LINES: usize = 2;
/// 断点之前至少保留的行数（孤行）
const ORPHAN_LINES: usize = 2;

/// 注区分隔线的线宽：**0.5 pt = 500 毫点**（D-20 第 13 条只给了"版心宽 30%"与
/// "位于注区顶部、与正文之间留 0.5 行"；0.5pt 是本任务的既定口径，与三线表框线
/// [`TABLE_RULE_THICKNESS`] 同一量级，见 `tests/note_separator.rs`）。
const NOTE_RULE_THICKNESS: Length = Length::from_milli(500);

/// 注区分隔线的**页级几何**（T-060 / `docs/dev/content-format-rules.md` §1：D-20 第 13 条）。
///
/// 两项都只由 [`PageSetup`] 决定，是**文档级常量**：
/// - `width` = 版心宽 × 3 / 10（"版心宽 30%"，整数除法）；
/// - `half_line` = 正文字号 / 2（"与正文之间留 0.5 行"）。
///
/// # 为什么随 [`Placement`] 穿过计划（而不是在落页阶段再取一次 `PageSetup`）
///
/// 真正 push [`PageItem::RuleSegment`] 的是落页阶段 [`append_note_block`]，它只拿得到
/// `content_height` 与 [`NoteSection`]（注区几何是"版心底往上"的纵向账）。规划阶段
/// [`plan_placements_from`] 有 `setup`，于是把这两项算好随计划交给落页阶段——
/// **不改 [`materialize_shared`] 的签名**（它的调用方在 `edit/layout_cache.rs`，
/// 属编辑层 owner 区；跨域改签名会让两边的在途工作互相 rebase）。
///
/// 计划里的每一行都带同一份值（文档级常量），落页阶段从首条计划取；空计划 =
/// 没有页 = 没有注区 = 没有分隔线，取值不参与任何输出。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct NoteRuleGeometry {
    /// 线段宽 = 版心宽 × 3 / 10（D-20 第 13 条）
    pub(crate) width: Length,
    /// 线带顶到注区块顶的距离 = 0.5 × 正文字号（D-20 第 13 条）
    pub(crate) half_line: Length,
}

impl NoteRuleGeometry {
    /// 由页面设置推出页级几何（纯整数：`content_width × 3 / 10`、`body_size / 2`）。
    fn from_setup(setup: &PageSetup) -> Self {
        Self {
            // 30% 版心宽：先用 64 位中间量再收窄，避免极端版心宽在 ×3 时 i32 溢出。
            width: Length::from_milli(
                i32::try_from(i64::from(setup.content_width().milli()) * 3 / 10)
                    .unwrap_or(i32::MAX),
            ),
            half_line: Length::from_milli(setup.body_size.milli() / 2),
        }
    }
}

/// 盒子 → 页。返回 `(页, 字形总数)`。
///
/// **旧入口**：签名与返回类型不变，内部把每个行盒包成 [`BuiltItem::Lines`] 后
/// 转调 [`stack_items`]——两条路径的产物由构造保证逐字节相同（本文件
/// `test_stack_blocks_forwards_to_stack_items` 逐字段钉着）。
// 生产调用点已改走 `stack_items`；旧签名保留给既有调用方/测试（spec §6.2）。
#[allow(dead_code)]
pub(crate) fn stack_blocks(
    blocks: Vec<BuiltBlock>,
    setup: &PageSetup,
    grid: Grid,
) -> Result<(Vec<Page>, usize)> {
    let refs: Vec<Vec<RefSite>> = blocks.iter().map(|_| Vec::new()).collect();
    stack_items(
        blocks.into_iter().map(BuiltItem::Lines).collect(),
        refs,
        setup,
        grid,
        &NoteSection::default(),
    )
}

/// 盒子（和类型）→ 页。返回 `(页, 字形总数)`。
///
/// **主入口**（spec §6.2）：接受 `Vec<BuiltItem>`。行盒走 "`Lines` → `Block`" 的
/// 零行为路径；图盒（T-017）走 [`plan_figure`] 的**原子组**放置（图 + 题注同页、
/// 整组下移）；定高盒/表盒/浮动体的放置仍由 T-014/T-015 的后续接线
/// （它们会调用 [`Footprint`] 的 `height`/`units`/`split_at` 等，不再走本循环）。
///
/// 版心高度放不下一行时返回 [`Code::LayoutPageTooShort`]（MT-2002，TD-23）：
/// 这是**快速失败**，不是排版结果——继续走分页循环只会永远换页（见
/// [`plan_placements`] 的两道闸）。
pub(crate) fn stack_items(
    items: Vec<BuiltItem>,
    block_refs: Vec<Vec<RefSite>>,
    setup: &PageSetup,
    grid: Grid,
    notes: &NoteSection,
) -> Result<(Vec<Page>, usize)> {
    let (plan, _checkpoints) = plan_placements(&items, &block_refs, setup, grid, notes)?;
    // 不变量的闸门：计划里的行数必须等于 pass 1 产出的行数（一行不丢、一行不多）。
    debug_assert_eq!(
        plan.len(),
        items
            .iter()
            .map(|it| match it {
                // TD-17：带表题的表块，题注行也是计划里的行（题注在表上方）。
                BuiltItem::Lines(b) => {
                    b.break_to_line.total_lines()
                        + table_caption_of(b)
                            .map_or(0, |caption| caption.break_to_line.total_lines())
                }
                // 图盒的行 = 题注行（图本身不产行：图走 `PageItem` 通道）。
                BuiltItem::Figure(f) => f.caption.break_to_line.total_lines(),
                // 非行盒本轮没有放置计划（`plan_placements` 已提前报错，走不到这里）
                _ => 0,
            })
            .sum::<usize>(),
        "pass 2 必须为每一行恰好安排一个位置"
    );
    let materialized = materialize(items, block_refs, plan, grid, setup.content_height(), notes);
    Ok((materialized.pages, materialized.glyph_count))
}

/// 一行在页上的位置计划（阶段 A 产物）。
///
/// 字段 `pub(crate)`：`edit/layout_cache.rs` 需要拼接"旧计划后缀 + 新规划前缀"，
/// 并在 debug 断言里逐字段比较收敛（T-E7）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placement {
    /// 所属块的稳定 id
    pub(crate) id: BlockId,
    /// 所属块的类型（决定收进 `Block` 后渲染器怎么解释它）
    pub(crate) kind: BlockKind,
    /// 跨页片段号
    pub(crate) fragment: u16,
    /// 该行**行框顶**（页内绝对坐标）= 该行基线 − 该块字号的 hhea ascent。
    ///
    /// 每行各带自己的一份（不是"整片段同一个值"）：片段顶由片段的**首个留存行**
    /// 决定，孤寡行回退把片段前几行摘掉时，顶自然跟着走，不需要额外回滚逻辑。
    /// 语义与取值理由见 [`Block::top`]。
    pub(crate) top: Length,
    /// 该块字号的 hhea ascent（来自 pass 1 的 `KindMetrics`，本 pass 只是穿）
    pub(crate) ascent: Length,
    /// 该块字号的 hhea descent（正数；同上）
    pub(crate) descent: Length,
    /// 该块的行距（`line_pitch`；同上）
    pub(crate) pitch: Length,
    /// 该行基线（已贴网格）
    pub(crate) baseline: Length,
    /// 该行是新页的第一行
    pub(crate) page_break: bool,
    /// 本行之前要重印的表头行基线（`None` = 普通行/表首片，不重印）。
    ///
    /// T-015：跨页表的续页在页首先重印表头行（视觉行，不占"内容行"名额、不进 T1 的
    /// 覆盖集合）。pass 2 的落页阶段（`materialize*`）据此在片段首行之前插入表头行；
    /// 表头行高已在规划阶段占进 `PageCursor::used`，所以占高与放置同源。
    pub(crate) header_baseline: Option<Length>,
    /// 三线表框线标记（T-020 / D-20 第 15 条）：本行是否触发顶线/表头下线/底线。
    ///
    /// 规划阶段只标记"有哪几条线"并把线宽计进 `PageCursor::used`；线的绝对 `top`
    /// 由落页阶段（`materialize*`）从行几何反算（`PageItem::Rule` 与 `Block::top` 同口径）。
    /// 普通行（非表格）三个 bool 全 false → 不产任何 `PageItem`，无表格文档的
    /// `Page.items` 因此保持全空（I2 黄金判据的结构性前提）。
    pub(crate) rules: TableRuleFlags,
    /// 注区分隔线的页级几何（D-20 第 13 条）：文档级常量，规划阶段由 `PageSetup`
    /// 算出、落页阶段（[`append_note_block`]）据此 push [`PageItem::RuleSegment`]。
    ///
    /// 每行都带同一份值（见 [`NoteRuleGeometry`] 的文档：为什么走计划而不是改
    /// `materialize*` 的签名）；普通行不产任何东西 → 无注文档的 `Page.items` 仍全空。
    pub(crate) note_rule: NoteRuleGeometry,
}

/// 一个落进计划的行要触发的三线表框线（T-020 / D-20 第 15 条）。
///
/// 每个标记对应 `PageItem::Rule` 的一条线；线宽统一为 [`TABLE_RULE_THICKNESS`]。
/// 位置口径（落页阶段从行/片段几何反算，见 `materialize*`）：
/// - `top`：片段顶（`Block::top`）上方一条 = `片段顶 − thickness`；
/// - `header`：表头行基线下一条 = `基线 + descent`（首片表头作为内容行印时）；
/// - `bottom`：表格最后一行基线下一条 = `基线 + descent`。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TableRuleFlags {
    /// 本行是表格**片段首行** → 片段顶画顶线（跨页续片也画）
    pub(crate) top: bool,
    /// 本行是**首片**的表头内容行 → 本行下方画表头下线
    /// （续页重印的表头下线由 `Placement::header_baseline` 触发，不用本标记）
    pub(crate) header: bool,
    /// 本行是表格**最后一行** → 本行下方画底线（跨页中间片不画）
    pub(crate) bottom: bool,
}

/// 阶段 A：算出每一行的落点。**不动任何字形数据**。
///
/// # 终止性（TD-23 / E-6）：T-009 起是**结构保证**，不是补丁
///
/// 换页分支里的"孤寡行回退"允许把 `bi` 退回片段起点，于是存在这样的状态：回退之后
/// `bi`/`frag_lines`/`cursor_y`/`has_content` 与上一轮**逐位相同**，只有 `fragment` 变了。
/// 下一轮必然把同样的行再放一遍、再撞同样的溢出、再退到同样的位置——**零进展的无限换页**。
/// release 下 `fragment`（u16）静默回绕 → 进程挂死。
///
/// T-009 把"回退"从散落的四条赋值改成**事务**（[`PageMark`] 五项快照 → 整块恢复），
/// 并用 [`RetreatBudget`] 给每个块**一次**撤回额度，于是分页决策只有三条出口：
///
/// 1. 断点合法 → 正常换页（不撤回，额度重置）；
/// 2. 断点不合法且额度还在 → 打 `PageMark` → 断点前移 → **五项全还** → 换页重试；
/// 3. 额度用尽 → **硬切兜底**：本页已落进计划的行全部收下、换页继续放剩下的行（不撤回）。
///    若该块**根本没有任何合法断点且高于一整页**，硬切也切不出合法片段（3 行块 / 2 行容量
///    只能切 2+1 或 1+2，必留 1 行片段），此时按既有契约报 `MT-2002`，文案逐字沿用 TD-23。
///
/// 两道既有熔断保留为**第二道防线**（额度逻辑失效时的最后保险，不是主判据）：
/// 1. [`lines_per_page`]：容量为 0（版心连一行的行底都装不下）时进循环前就拒绝；
/// 2. 换页次数上限 `2·total + 2`：任何合法换页都让 `bi` 前进，超限即证明零进展。
///
/// 终止上界：每块撤回 ≤ `RETREAT_BUDGET_PER_BLOCK`（= 1）次；每次硬切后换页，新页至少落下
/// 一行（容量 ≥ 1 由闸 1 保证）→ 总循环步数 ≤ `O(总行数 + 换页次数)`，不可能退化到
/// 旧实现的最多 65536 轮。
pub(crate) fn plan_placements(
    items: &[BuiltItem],
    block_refs: &[Vec<RefSite>],
    setup: &PageSetup,
    grid: Grid,
    notes: &NoteSection,
) -> Result<(Vec<Placement>, Vec<PlanCheckpoint>)> {
    plan_placements_from(items, block_refs, setup, grid, notes, None, 0)
}

/// 块边界上的 pass 2 规划快照（T-E7 的检查点续跑，规格 §5.2/§5.4）。
///
/// 字段是"放**下一个块**之前 pass 2 的全部可变量"：
/// - `pc`：分页游标（`used` / `has_content` / `frag_lines` / `fragment`）；
/// - `at_page_start`：下一行是否要落成新页的首行；
/// - `plan_len`：已经产出的计划条数（= 全局行号；拼接旧计划后缀时用）。
///
/// **收敛判据**是 `pc` 与 `at_page_start` 逐字段相等（[`PlanCheckpoint::same_state`]）：
/// 由 [`plan_placements_from`] 的循环结构可证，同样的状态 + 同样的块 → 逐位相同的计划。
/// `plan_len` 不参与相等判定：脏块行数可能变化，导致计划下标整体平移，但"放法"相同。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlanCheckpoint {
    /// 放该块之前的游标
    pub(crate) pc: PageCursor,
    /// 放该块之前是否停在页首
    pub(crate) at_page_start: bool,
    /// 放该块之前的全局计划长度
    pub(crate) plan_len: usize,
}

impl PlanCheckpoint {
    /// 收敛判据：分页状态逐字段相等（见类型文档）。
    pub(crate) fn same_state(&self, other: &Self) -> bool {
        self.pc == other.pc && self.at_page_start == other.at_page_start
    }
}

/// [`plan_placements`] 的**续跑版**（T-E7 的核心）：从块 `first` 的检查点开始，只规划
/// `items[first..]`。
///
/// `start == None` 等价于"从文档开头跑"（`first` 必须为 0）；`start` 必须等于上一轮
/// 的 `checkpoints[first]`（调用方保证，`layout_cache.rs` 用旧检查点）。返回
///
/// - 段内计划（下标相对 `items[first..]`，但每条的值与全量跑相同）；
/// - 段内检查点（长度 `items.len() - first + 1`，`plan_len` 已加上 `start.plan_len` 的
///   基偏移，所以可以直接与全量检查点逐个比较）。
pub(crate) fn plan_placements_from(
    items: &[BuiltItem],
    block_refs: &[Vec<RefSite>],
    setup: &PageSetup,
    grid: Grid,
    notes: &NoteSection,
    start: Option<PlanCheckpoint>,
    first: usize,
) -> Result<(Vec<Placement>, Vec<PlanCheckpoint>)> {
    let content_height = setup.content_height();
    // 注区分隔线的页级几何（D-20 第 13 条）：文档级常量，随计划交给落页阶段。
    let note_rule = NoteRuleGeometry::from_setup(setup);
    // T-016：只有真带注文的文档才跑注区约束（无脚注文档这条判据恒假 → 零行为）。
    let track_notes = !notes.heights.is_empty();
    let mut plan: Vec<Placement> = Vec::new();
    // 分页状态全部收进一个结构（旧实现是 `cursor_y` / `page_has_block` / `frag_lines` /
    // `fragment` 四个散落变量）。逻辑逐行等价，产物逐字节不变（I2）。
    let (mut pc, mut at_page_start) = match start {
        Some(start) => (start.pc, start.at_page_start),
        None => (PageCursor::new(), false), // 初始页已打开，第一行不算"换页"
    };
    let base = start.map_or(0, |checkpoint| checkpoint.plan_len);
    let mut checkpoints: Vec<PlanCheckpoint> = Vec::with_capacity(items.len() + 2);

    // T-016 页级注文记账：本页引用到的注文序号（按引用出现顺序）。
    // 跨块保留（一页可以有多个块的引用），换页时清空。
    let mut page_notes: Vec<usize> = Vec::new();
    for (offset, item) in items.iter().skip(first).enumerate() {
        let item_index = first + offset;
        let refs: &[RefSite] = block_refs.get(item_index).map(Vec::as_slice).unwrap_or(&[]);
        // 块边界检查点：放**本块第一行之前**的全部状态（含基偏移后的全局计划长度）。
        checkpoints.push(PlanCheckpoint {
            pc,
            at_page_start,
            plan_len: base + plan.len(),
        });
        // 行盒走零行为路径；图盒（T-017）走**原子组**放置（图 + 题注同页、整组下移）；
        // 其余盒（定高/表盒/浮动体）的放置仍属 T-014/T-015 的后续接线。
        // **不静默跳过**：那会丢内容。显式报错。
        let b = match item {
            BuiltItem::Lines(b) => b,
            BuiltItem::Figure(fig) => {
                plan_figure(
                    fig,
                    &mut plan,
                    &mut pc,
                    &mut at_page_start,
                    grid,
                    content_height,
                    note_rule,
                )?;
                continue;
            }
            BuiltItem::Fixed(_) | BuiltItem::Table(_) | BuiltItem::Float(_) => {
                return Err(MatiaError::new(
                    Code::InternalInvariant,
                    "定高盒/表盒/浮动体的分页尚未接线（T-014/T-015）",
                ));
            }
        };
        // TD-17：表题（题注在表上方、9 pt、间距 0.5 行）与表首片**同页**。
        // 题注行先落计划，再用"表首片的输入游标"反算题注块位置，于是
        // "题注块顶 == 表首块顶 − 题注行盒高 − 0.5 行"是结构性的内容等式；
        // 页底放不下整组（题注 + 最小合法表片）时，两者一起下移，**不拆**。
        if let Some(caption) = table_caption_of(b) {
            plan_table_caption(
                b,
                caption,
                &mut plan,
                &mut pc,
                &mut at_page_start,
                grid,
                content_height,
                setup.body_size,
                note_rule,
            )?;
        }
        // 原实现把 `fragment`/`frag_lines` 声明在块循环内（每块从 0 起算）；
        // 这里显式建模同一条语义，页级状态（`used`/`has_content`）跨块保留。
        pc.begin_block();
        // T-009：撤回额度是**块级**状态（跨页累计，正常换页时由分页循环重置）。
        let mut retreat = RetreatBudget::new();
        let m = b.metrics;
        // T-015：表格块（`table: Some`）走表格的切点判据与续页表头重印。
        // `pending_header` = 下一个落进新页的行之前要重印的表头基线（`None` = 不重印）。
        let table = b.table.as_ref();
        let reprint_header = table.is_some_and(|t| t.header_rows > 0 && t.header_line.is_some());
        let mut pending_header: Option<Length> = None;
        // T-020 三线表（D-20 第 15 条）：一段表片有 顶线/表头下线/底线 三条线，线宽统一
        // 为 [`TABLE_RULE_THICKNESS`]，并且**计入分页**（顶线占片段首行之前、表头下线占表头行
        // 之后、底线占末行之后），保证线不覆盖表格行内容。
        //
        // - `is_table`：本块是不是表格块（普通段三条线全不画）；
        // - `header_rows`：表头行数（v1 = 0 或 1；首片的第一行是表头内容行）；
        // - `rule_top_reserved`：本片顶线厚度是否已经占过（续页重印表头时由
        //   `reserve_table_header` 一起占，避免重复占高）；
        // - `frag_has_reprint`：本片开头是否重印了表头（决定首行内容是不是表头内容行）。
        let is_table = table.is_some();
        let header_rows = table.map_or(0, |t| t.header_rows);
        let mut rule_top_reserved = false;
        let mut frag_has_reprint = false;
        // 段前距（D-11 的 `props.space_before`；0 = v3 行为）。
        // 页首不叠加：换页后 `cursor_y == 0`，此时段前距会被版心顶部吃掉——
        // 这是书籍排版的标准做法（章首/页首不留白），也是"段前距不许把内容顶出页"的实现。
        // 加完再夹到 `>= 0`：负段距会与下面的分页熔断（游标必须单调前进）冲突，
        // `layout::style_for` 已把负值夹成 0，这里是第二道保险。
        if pc.used > Length::ZERO {
            let bumped = pc.used + b.space_before;
            pc.used = if bumped.milli() > 0 {
                bumped
            } else {
                Length::ZERO
            };
        }
        // 行数取自 pass 1 的显式映射（**不是** `b.lines.len()`，更不是 `breaks.len()`）：
        // 映射的末项就是行数，由构造保证（`BreakToLine::note_line` / `note_empty`），
        // 孤寡行判据的 `total` 因此不可能落到断点空间里。
        let total = b.break_to_line.total_lines();
        // 切点合法性判据：普通段 = 孤寡行（2/2）；表 = `table_split_allowed(total, at, min_side)`
        // （T-015：表格的"孤行"是行数语义，`min_side` 保证两侧都 ≥ 2 行）。
        let split_allowed = |at: usize| match table {
            Some(t) => page::table_split_allowed(total, at, t.min_side),
            None => page::para_split_allowed(total, at, WIDOW_LINES, ORPHAN_LINES),
        };
        // ---- 闸 1：容量为 0 → MT-2002（一次循环都不进）----
        let capacity = lines_per_page(m, grid, content_height);
        if total > 0 && capacity == 0 {
            return Err(MatiaError::new(
                Code::LayoutPageTooShort,
                format!(
                    "版心高 {} 毫点 < 单行行底 {} 毫点（容量 0 行）",
                    content_height.milli(),
                    line_bottom(Length::ZERO, m, grid).milli()
                ),
            ));
        }
        let max_breaks = total.saturating_mul(2).saturating_add(2);
        let mut breaks = 0usize;
        let mut frag_start = 0usize;
        let mut bi = 0usize;
        // T-016：本页已落行快照（注区反向约束的撤回单位是"行"）。
        // 只在当前块内有效（块首清空）：一页的注文可以来自多个块，但撤回只撤
        // "当前块在本页的最后几行"——跨块回退会推倒已收口的块，属 T-009 之外的机制。
        let mut line_marks: Vec<(PageMark, bool)> = Vec::new();
        // 内层 `while` 之后还要再做一次"段后距 + 注区"检查；若需要撤回并换页，
        // 必须回到内层继续排剩下的行 —— 因此用外层循环表达"块收口可被推翻一次"。
        loop {
            while bi < total {
                // T-020 三线表：表片**顶线**先占高（本片首行落页之前）。
                // 占高必须发生在判溢出之前 —— 这样"线 + 行"一起参与分页，线不会压住行。
                // 续页重印表头时顶线已由 `reserve_table_header` 一起占（`rule_top_reserved`），
                // 这里不重复占。
                if is_table && bi == frag_start && !rule_top_reserved {
                    pc.used += TABLE_RULE_THICKNESS;
                    rule_top_reserved = true;
                }
                // **先判后放**：这一行放进来会超出版心时，先做分页决策。
                // 判据用 T2 的"行底"（基线 + descent），不用行框顶 + 名义行高。
                let baseline = grid.snap_up(first_baseline(pc.used, m.pitch, m.ascent, m.descent));
                // T-020 三线表：紧跟本行的框线也占高，必须一起参与分页判据，否则
                // "表头行 + 表头下线" / "末行 + 底线" 的组合可能在线处越出版心。
                // 末行之后是底线；首片表头内容行之后是表头下线。
                let rule_after_row = if is_table
                    && (bi + 1 == total || (bi == 0 && header_rows > 0 && !frag_has_reprint))
                {
                    TABLE_RULE_THICKNESS
                } else {
                    Length::ZERO
                };
                if pc.overflows(baseline + m.descent + rule_after_row, content_height) {
                    // ---- 闸 2（第二道防线）：换页次数上限 ----
                    breaks += 1;
                    if breaks > max_breaks {
                        return Err(MatiaError::new(
                            Code::LayoutPageTooShort,
                            format!(
                                "分页零进展：{total} 行，版心高 {} 毫点只能放 {capacity} 行，\
                                 孤寡行阈值 {ORPHAN_LINES}/{WIDOW_LINES} 找不到可用断点",
                                content_height.milli()
                            ),
                        ));
                    }
                    // ---- TD-01a 孤寡行：断点两侧都不许少于阈值 ----
                    // `bi` = 本块已排进页面的**行数**（跨页累计），`total` = 本块总**行数**。
                    // 判据吃的是行，不是断点号：`split_point` 把行号经 pass 1 的映射换算一次
                    // （行号 → 产出它的断点 → 该断点之前的行数，往返恒等）。1:1 时它 == `bi`
                    // （零行为变化是**结构性**的）；等号将来破了，它给的仍是真实行数——
                    // 判据不会判在错的行上，也不需要在 release 下降级成错误码。
                    let split = b.break_to_line.split_point(bi);
                    if split_allowed(split) {
                        // ---- 出口 1：合法断点，正常换页。不撤回、不消耗额度，
                        // 新页重新获得一次额度（§2.5 规则 1 的块级实现）。
                        pc.open_page();
                        retreat.reset();
                        at_page_start = true;
                        frag_start = bi;
                        // T-015：表格续页在页首先重印表头（占高在规划阶段一起记）。
                        pending_header = reserve_table_header(
                            &mut pc,
                            m,
                            grid,
                            content_height,
                            bi,
                            reprint_header,
                        );
                        // T-016：新页从零开始记注文/行快照。
                        page_notes.clear();
                        line_marks.clear();
                        continue;
                    }
                    // ---- 断点不合法：事务化撤回（额度内）或硬切兜底（额度用尽）----
                    // T-015：表格**不存在任何合法切点**（总行数 < 2*min_side）时，撤回也变不出
                    // 合法切点——直接按页容量硬切（任务书允许的例外：整表高于整页不 panic）。
                    // 普通段仍走下面的"撤回 → 硬切"两段式。
                    let table_cannot_split = table.is_some()
                        && !(1..total)
                            .any(|at| page::table_split_allowed(total, at, TABLE_MIN_SIDE));
                    if table_cannot_split {
                        pc.open_page();
                        at_page_start = true;
                        frag_start = bi;
                        pending_header = reserve_table_header(
                            &mut pc,
                            m,
                            grid,
                            content_height,
                            bi,
                            reprint_header,
                        );
                        // T-020：续页重印表头时顶线厚度由 `reserve_table_header` 一并占；
                        // 没重印则留给循环顶部的"片段首行"分支占。
                        rule_top_reserved = pending_header.is_some();
                        frag_has_reprint = pending_header.is_some();
                        page_notes.clear();
                        line_marks.clear();
                        continue;
                    }
                    // 快照必须在任何截断之前打：五项里的 `plan_len` 就是"截回哪里"。
                    let mark = PageMark::new(&pc, plan.len(), frag_start, bi);
                    // 不满足阈值就把断点**前移**：撤回的行重新排到下一页；撤到一行不剩时，
                    // 效果就是「整块推下页」——这正是孤行/寡行的标准处置。
                    // 断点**只能在本片段内前移**：片段之前的行早就落在前几页上了，
                    // 把它们一起回退会重复排版（实测：样张文本层少 107 字、保真 97.8%）。
                    let mut at = split;
                    while at > frag_start && !split_allowed(at) {
                        // 额度用尽就不再往下找：再退只会重复同一裁决（零进展）。
                        if retreat.exhausted() {
                            break;
                        }
                        at -= 1;
                    }
                    if at < bi && retreat.try_spend() {
                        // ---- 出口 2：事务化撤回。**五项全还**，再把本片段尾部退到 `at` ----
                        // 少还一项就是 TD-23 的"半回滚"：`plan` 截了、`frag_lines` 减了，
                        // 但游标没退 → 下一轮同样溢出、同样回退 → 零进展。
                        mark.restore(&mut plan, &mut pc, &mut frag_start, &mut bi);
                        // 撤回的行不丢数据，只从"计划"里摘掉；换页后按原顺序重放。
                        // `bi - at` 一定 ≤ 本页片段行数（`at >= frag_start` 是回退下界）。
                        let back = bi - at;
                        debug_assert!(
                            back <= pc.frag_lines,
                            "撤回行数不得超过本页片段行数（at 必须 ≥ frag_start）"
                        );
                        // `min` 在 release 下只是防御；`withdraw_lines` 内部另有 debug 断言。
                        let back = back.min(pc.frag_lines);
                        // 计划截断 + 片段记账必须**成对**（§2.5 里 plan 与 pc 是同一笔账）。
                        plan.truncate(mark.plan_len - back);
                        pc.withdraw_lines(back);
                        bi = at;
                        // 后继 (a)：换页（"留本页"的后继 (b) 属 T-016 注区，本轮不做）。
                        pc.open_page();
                        at_page_start = true;
                        frag_start = bi;
                        pending_header = reserve_table_header(
                            &mut pc,
                            m,
                            grid,
                            content_height,
                            bi,
                            reprint_header,
                        );
                        // T-020：续页重印表头时顶线厚度由 `reserve_table_header` 一并占；
                        // 没重印则留给循环顶部的"片段首行"分支占。
                        rule_top_reserved = pending_header.is_some();
                        frag_has_reprint = pending_header.is_some();
                        page_notes.clear();
                        line_marks.clear();
                        continue;
                    }
                    // ---- 出口 3：硬切兜底（额度用尽 / 已到片段起点退不动）----
                    // 先判"能不能硬切"：块没有任何合法断点、又高于一整页时，任何切片都必然
                    // 违反孤寡行（3 行块 / 2 行容量只能 2+1 或 1+2），按既有契约报 MT-2002。
                    // 文案逐字沿用 TD-23（`tests/page_overflow.rs` 钉着两个数字与阈值）。
                    // 表格不走这条：表格的硬切兜底是**允许的**（见任务书），已在上面处理。
                    if table.is_none() && !has_legal_split(total) && total > capacity {
                        return Err(MatiaError::new(
                            Code::LayoutPageTooShort,
                            format!(
                                "分页零进展：{total} 行，版心高 {} 毫点只能放 {capacity} 行，\
                                 孤寡行阈值 {ORPHAN_LINES}/{WIDOW_LINES} 找不到可用断点",
                                content_height.milli()
                            ),
                        ));
                    }
                    // 按"能放下的行数"硬切：本页已落进计划的行**全部收下**（不撤回），
                    // 换页后从 `bi` 继续。与正常换页的唯一差别是：断点不合法也照切。
                    // 新页是空的且容量 ≥ 1（闸 1）→ 下一轮至少落一行 → 必然前进。
                    pc.open_page();
                    at_page_start = true;
                    frag_start = bi;
                    pending_header =
                        reserve_table_header(&mut pc, m, grid, content_height, bi, reprint_header);
                    // T-020：硬切换页后同样按"是否重印表头"决定顶线是否已占高。
                    rule_top_reserved = pending_header.is_some();
                    frag_has_reprint = pending_header.is_some();
                    page_notes.clear();
                    line_marks.clear();
                    continue;
                }
                debug_assert!(
                    grid.is_on_grid(baseline),
                    "基线必须落在网格 origin+k·pitch 上"
                );

                // T-016：落行前打快照（注区反向约束撤回用）。
                line_marks.push((
                    PageMark::new(&pc, plan.len(), frag_start, bi),
                    !pc.has_content,
                ));
                plan.push(Placement {
                    id: b.id,
                    kind: b.kind,
                    fragment: pc.fragment,
                    // 行框顶 = 基线 − ascent：**页内绝对坐标**，与游标、页号、片段号无关。
                    // 这就是 `Block::top` 的唯一来源（旧实现存的是 `frag_top`=游标值）。
                    top: baseline - m.ascent,
                    // 编辑层要的三项纵向度量（T-E1）：pass 1 已算好，pass 2 只跟着行走。
                    ascent: m.ascent,
                    descent: m.descent,
                    pitch: m.pitch,
                    baseline,
                    page_break: at_page_start,
                    header_baseline: pending_header.take(),
                    // T-020 三线表：本行要触发哪几条线（位置由落页阶段反算）。
                    // 首片表头内容行（`bi == 0`）负责"表头下线"；续页重印的表头下线由
                    // `header_baseline` 在落页阶段触发，所以这里不再标。
                    rules: if is_table {
                        TableRuleFlags {
                            top: bi == frag_start,
                            header: bi == 0 && header_rows > 0,
                            bottom: bi + 1 == total,
                        }
                    } else {
                        TableRuleFlags::default()
                    },
                    // 注区分隔线几何（文档级常量；仅在有注页被落页阶段使用）。
                    note_rule,
                });
                at_page_start = false;
                // 落地 + 记账（一对动作）：占用到本行行底，片段行数 +1
                // 下一行的行顶 = 本行行底（行距的下半部在下次取首基线时补上）
                pc.place_line(baseline + m.descent);
                bi += 1;
                // T-020 三线表：表头下线 / 底线占高（线宽计进本页游标 → 参与分页、
                // 且不覆盖本行内容）。表头下线只给"首片作为内容印的表头行"占；
                // 续页重印的表头下线已在 `reserve_table_header` 里占过。
                if is_table && bi == 1 && header_rows > 0 && !frag_has_reprint {
                    pc.used += TABLE_RULE_THICKNESS;
                }
                if is_table && bi == total {
                    pc.used += TABLE_RULE_THICKNESS;
                }
                // T-016：本行引用到的注文进入本页注区。
                for site in refs.iter().filter(|site| site.line == bi - 1) {
                    page_notes.push(site.note);
                }
                // T-016 反向约束：正文 + 本页注区必须放得下（且注区高 ≤ 版心/3）。
                // 放不下就把本块在本页的最后几行退回下一页，直到放得下或退无可退。
                if track_notes
                    && !page_notes.is_empty()
                    && !note_page_fits(&page_notes, notes, pc.used, content_height)
                {
                    let retreated = retreat_for_notes(
                        &mut plan,
                        &mut pc,
                        &mut frag_start,
                        &mut bi,
                        &mut page_notes,
                        &mut line_marks,
                        refs,
                        &b.break_to_line,
                        notes,
                        content_height,
                        &split_allowed,
                    );
                    if retreated {
                        // 被撤回的行重新排到新页（新页从 `bi` 开始）。
                        pc.open_page();
                        retreat.reset();
                        at_page_start = true;
                        frag_start = bi;
                        pending_header = None;
                        // T-020：注区撤回换页后顶线未占（本分支不重印表头）。
                        rule_top_reserved = false;
                        frag_has_reprint = false;
                        page_notes.clear();
                        line_marks.clear();
                        continue;
                    }
                    // 退无可退（页上唯一一行，撤了就是空页 + 下页同样放不下）：
                    // 接受注区溢出，不让分页器零进展。
                }
            }
            // 块收口：段后距 = 一整行行距（v3 的硬编码行为）+ `props.space_after`（v4，默认 0）。
            // T-011 会把它换成 `grid.pitch * m.space_rows`（本轮**不做**，见 T-009 报告）。
            let mut reopen = false;
            if pc.has_fragment_lines() {
                pc.advance_block_tail(setup.line_height(m.size) + b.space_after);
                // T-016：段后距也算正文占高——加完再判一次注区；放不下就撤回最后几行。
                if track_notes
                    && !page_notes.is_empty()
                    && !note_page_fits(&page_notes, notes, pc.used, content_height)
                {
                    reopen = retreat_for_notes(
                        &mut plan,
                        &mut pc,
                        &mut frag_start,
                        &mut bi,
                        &mut page_notes,
                        &mut line_marks,
                        refs,
                        &b.break_to_line,
                        notes,
                        content_height,
                        &split_allowed,
                    );
                    if reopen {
                        pc.open_page();
                        retreat.reset();
                        at_page_start = true;
                        frag_start = bi;
                        pending_header = None;
                        page_notes.clear();
                        line_marks.clear();
                    }
                }
            }
            if !reopen {
                break;
            }
        }
    }
    // 文档末尾检查点（长度 = 块数 + 1，与规格 §5.2 的 `checkpoints` 同形）
    checkpoints.push(PlanCheckpoint {
        pc,
        at_page_start,
        plan_len: base + plan.len(),
    });
    Ok((plan, checkpoints))
}

/// 一行在给定游标下的**行底**（基线 + descent）：分页判据与容量计算唯一口径。
fn line_bottom(cursor_y: Length, m: KindMetrics, grid: Grid) -> Length {
    grid.snap_up(first_baseline(cursor_y, m.pitch, m.ascent, m.descent)) + m.descent
}

/// 图盒的**原子组**放置（T-017）：图 + 题注整组只做一次分页判据。
///
/// # 几何契约（`content-format-rules.md` §2 / D-20 第 14 条）
///
/// - 组顶 = 当前游标（`PageCursor::used`）；图顶 = 组顶；
/// - 题注块顶 = 图顶 + `FigureBox::caption_top_offset`（= 图高 + 0.5 行间距）；
/// - 题注首基线**不贴网格**：间距必须精确等于 0.5 × 正文字号，而图高是任意像素
///   缩放的整数结果；若首基线先 snap_up，题注块顶会漂移最多一个网格步长，
///   "题注顶 = 图底 + 0.5 行"就不再是精确等式（`tests/figure.rs` 钉着这一点）。
///   题注第 2 行起仍按常规 snap_up（题注行距本身整除网格步长，见 Grid 构造）。
/// - 组底 = 末条题注基线的 + `descent`。整组放不下 → 换页；空页也放不下 → `MT-2003`。
///
/// # 为什么是"原子"
///
/// 图题在图下方且必须同页（`docs/verify/page.verify.md`）：判据若拆成"图一次、题注
/// 一次"，题注就可能被分页器单独推到下一页。本函数把两段高度合成一个
/// `bottom` 再判一次，于是"整体下移"是结构性的，不是补丁。
fn plan_figure(
    fig: &FigureBox,
    plan: &mut Vec<Placement>,
    pc: &mut PageCursor,
    at_page_start: &mut bool,
    grid: Grid,
    content_height: Length,
    note_rule: NoteRuleGeometry,
) -> Result<()> {
    let caption = &fig.caption;
    let m = caption.metrics;
    // 防御：构造点保证题注至少 1 行（空白题注也走空行盒），max(1) 只是不让 0 行把图漏掉。
    let total = caption.break_to_line.total_lines().max(1);
    // `first_baseline` 把行距的一半留在字形上方；`Block::top = 首基线 − ascent`，
    // 所以要让题注块顶精确等于"图底 + 间距"，游标要先减掉这半份行距。
    let lead = (m.pitch - m.ascent - m.descent).milli().max(0);
    let half_lead = Length::from_milli(lead / 2);
    let mut caption_used = fig.caption_top_offset - half_lead;
    if caption_used < fig.image.height {
        // 防御：间距 < 半行距时不许图与题注重叠（正常字体下 9pt/1.3 的 lead = 0，
        // 这条分支不可达；它保证换字体时图仍不会被题注压住）。
        caption_used = fig.image.height;
    }
    // 从组顶试排：返回 (各行基线, 组底)。
    let simulate = |group_top: Length| -> (Vec<Length>, Length) {
        let mut baselines: Vec<Length> = Vec::with_capacity(total);
        let mut used = group_top + caption_used;
        for line in 0..total {
            let baseline = if line == 0 {
                // 首基线不贴网格：保证 0.5 行间距是精确整数等式（见函数文档）。
                first_baseline(used, m.pitch, m.ascent, m.descent)
            } else {
                grid.snap_up(first_baseline(used, m.pitch, m.ascent, m.descent))
            };
            baselines.push(baseline);
            used = baseline + m.descent;
        }
        (baselines, used)
    };
    pc.begin_block();
    let mut group_top = pc.used;
    let mut page_break = *at_page_start;
    let (mut baselines, mut bottom) = simulate(group_top);
    if bottom > content_height {
        if !pc.has_content {
            return Err(figure_overflow_error(fig, bottom, content_height));
        }
        // 整组下移到下一页（图 + 题注一个都不留在本页）。
        pc.open_page();
        group_top = Length::ZERO;
        page_break = true;
        let (moved, moved_bottom) = simulate(group_top);
        if moved_bottom > content_height {
            return Err(figure_overflow_error(fig, moved_bottom, content_height));
        }
        baselines = moved;
        bottom = moved_bottom;
    }
    for (index, baseline) in baselines.iter().enumerate() {
        plan.push(Placement {
            id: caption.id,
            kind: caption.kind,
            // 原子组不跨页 → 永远只有一个片段（fragment == 0）。
            fragment: 0,
            top: *baseline - m.ascent,
            ascent: m.ascent,
            descent: m.descent,
            pitch: m.pitch,
            baseline: *baseline,
            page_break: page_break && index == 0,
            header_baseline: None,
            rules: TableRuleFlags::default(),
            note_rule,
        });
    }
    pc.used = bottom;
    pc.has_content = true;
    pc.frag_lines = total;
    *at_page_start = false;
    Ok(())
}

/// 图 + 题注整组高于一整页时的错误（`MT-2003`）：宁可拒绝，也不静默排出页外。
fn figure_overflow_error(fig: &FigureBox, bottom: Length, content_height: Length) -> MatiaError {
    MatiaError::new(
        Code::LayoutBlockOverflow,
        format!(
            "MT-2003 图 + 题注超过一整页：图高 {} 毫点，组底 {} 毫点 > 版心 {} 毫点",
            fig.image.height.milli(),
            bottom.milli(),
            content_height.milli()
        ),
    )
}

/// 表题 + 表首片整组高于一整页时的错误（`MT-2003`）：宁可拒绝，也不静默排出页外。
///
/// 触发条件只有一个：题注本身太长（表首片的最小合法片段是 `min_side` 行，通常远小于
/// 一整页）。表整体高于一整页仍走 T-015 的"硬切兜底"（允许把表切到多页），**不报错**。
fn table_caption_overflow_error(
    table: &BuiltBlock,
    caption: &BuiltBlock,
    bottom: Length,
    content_height: Length,
) -> MatiaError {
    MatiaError::new(
        Code::LayoutBlockOverflow,
        format!(
            "MT-2003 表题 + 表首片超过一整页：题注 {} 行/表块 id {}，组底 {} 毫点 > 版心 {} 毫点",
            caption.break_to_line.total_lines(),
            table.id.0,
            bottom.milli(),
            content_height.milli()
        ),
    )
}

/// 表题组的放置（TD-17）：题注在表**上方**、9 pt、间距 `0.5 × 正文字号`，与表首片同页。
///
/// # 几何契约（算术在文件级文档里给出推导）
///
/// 记 `g` = 组顶游标（题注之前的 `pc.used`），`H = 题注行数 × 9pt 行距`（题注行盒高），
/// `gap = 0.5 × 正文字号`。表首片按既有表格逻辑从 `g + H + gap` 起排：
///
/// - 表首行基线 = `snap_up(first_baseline(g + H + gap + 线段厚))`（与不带表题时同一公式）；
/// - 表首块顶 = 表首行基线 − ascent；
/// - **题注块顶 = 表首块顶 − H − gap**（内容等式：`表首块顶 == 题注块顶 + H + gap`）。
///
/// 题注首行基线**不额外贴网格**（`题目块顶 + ascent`，不走 `first_baseline` 的半行距）：
/// 半行距会让"题注块顶 == 表首块顶 − H − gap"差半份行距，破坏上面那条精确等式。
/// 题注内部行距仍是 9pt 的 `pitch`，所以多行题注每行间隔不变。
///
/// # 为什么"同页 / 整组下移"是结构性的
///
/// 先模拟表首片（可切表取 `min_side` 行、不可切表取全表，与放置循环的切点判据同源）
/// 从 `g + H + gap` 起排的底部；超出版心且本页已有内容 → `open_page()` 后整组重算，
/// 于是"题注单独留在上一页"这个状态在函数里**不可达**。空页仍放不下 → `MT-2003`。
#[allow(clippy::too_many_arguments)] // 放置的全部输入（块/计划/游标/网格/几何）显式列出，与 plan_figure 同风格
fn plan_table_caption(
    table: &BuiltBlock,
    caption: &BuiltBlock,
    plan: &mut Vec<Placement>,
    pc: &mut PageCursor,
    at_page_start: &mut bool,
    grid: Grid,
    content_height: Length,
    body_size: Length,
    note_rule: NoteRuleGeometry,
) -> Result<()> {
    let Some(meta) = table.table.as_ref() else {
        return Ok(()); // 防御：只有带题注的表块才会进这里
    };
    let cap_m = caption.metrics;
    let cap_total = caption.break_to_line.total_lines().max(1);
    // 题注行盒高 = 行数 × 9pt 行距（整数乘法；行数来自 pass 1 的显式映射）。
    let cap_lines = i32::try_from(cap_total).unwrap_or(i32::MAX);
    let cap_height = Length::from_milli(cap_m.pitch.milli().saturating_mul(cap_lines));
    // 题注与表间距 = 0.5 × 正文字号（D-20 第 14 条；与图题同一条口径）。
    let gap = Length::from_milli(body_size.milli() / 2);
    let total = table.break_to_line.total_lines();
    let m = table.metrics;
    // 表首片至少要放下几行才算"合法同页片段"：
    // - 可切表：`table_split_allowed` 的最小片段 = `min_side` 行；
    // - 不可切表：整表（没有合法切点 → 与放置循环的"整表下移"同处置）。
    let can_split =
        total > 0 && (1..total).any(|at| page::table_split_allowed(total, at, meta.min_side));
    let keep_rows = if can_split {
        meta.min_side.min(total).max(1)
    } else {
        total.max(1)
    };
    // 模拟表首片从游标 `start`（= 行放置循环里叠加完段前距后的 `pc.used`）起排的底部。
    // 与放置循环的公式逐项同源：顶线占高 → 逐行贴网格 → 表头下线/底线占高。
    let simulate_bottom = |start: Length| -> Length {
        let mut used = start + TABLE_RULE_THICKNESS;
        for row in 0..keep_rows {
            let baseline = grid.snap_up(first_baseline(used, m.pitch, m.ascent, m.descent));
            let rule_after = if row + 1 == total || (row == 0 && meta.header_rows > 0) {
                TABLE_RULE_THICKNESS
            } else {
                Length::ZERO
            };
            used = baseline + m.descent + rule_after;
        }
        used
    };
    let space_before = table.space_before;
    // 表首片输入游标（行放置循环里 `pc.used` 叠加完段前距后的值）。
    let table_start = |top: Length| -> Length { top + cap_height + gap + space_before };
    // 从组顶 `top` 试排：返回（表首片输入游标, 表首块顶, 题注块顶, 表首片底部）。
    let simulate = |top: Length| -> (Length, Length, Length, Length) {
        let start = table_start(top);
        let bottom = simulate_bottom(start);
        let first_baseline_value = grid.snap_up(first_baseline(
            start + TABLE_RULE_THICKNESS,
            m.pitch,
            m.ascent,
            m.descent,
        ));
        let table_top = first_baseline_value - m.ascent;
        let caption_top = table_top - cap_height - gap;
        (start, table_top, caption_top, bottom)
    };
    let mut group_top = pc.used;
    let mut page_break = *at_page_start;
    let (mut start, _table_top, mut caption_top, mut bottom) = simulate(group_top);
    // "整组放得下"= 表首片不越版心 **且** 题注顶不低于组顶（否则题注会压住上一块）。
    let mut fits = bottom <= content_height && caption_top >= group_top;
    if !fits {
        if !pc.has_content {
            return Err(table_caption_overflow_error(
                table,
                caption,
                bottom.max(caption_top + cap_height + gap),
                content_height,
            ));
        }
        // 整组下移：题注与表首片都不留在本页（"不拆"的结构性保证）。
        pc.open_page();
        *at_page_start = true;
        page_break = true;
        group_top = Length::ZERO;
        let moved = simulate(group_top);
        start = moved.0;
        caption_top = moved.2;
        bottom = moved.3;
        fits = bottom <= content_height && caption_top >= group_top;
        if !fits {
            return Err(table_caption_overflow_error(
                table,
                caption,
                bottom.max(caption_top + cap_height + gap),
                content_height,
            ));
        }
    }
    // 题注行：首行基线 = 题注块顶 + ascent（不贴网格，见函数文档）；
    // 之后每行 + 9pt 行距。行盒的 `Block::top` 契约仍是"首行基线 − ascent"。
    for line in 0..cap_total {
        let offset = i32::try_from(line).unwrap_or(i32::MAX);
        let baseline = Length::from_milli(
            caption_top
                .milli()
                .saturating_add(cap_m.ascent.milli())
                .saturating_add(cap_m.pitch.milli().saturating_mul(offset)),
        );
        plan.push(Placement {
            id: caption.id,
            kind: caption.kind,
            // 题注是原子组的一部分：不跨页（放不下就是整组下移/报错）。
            fragment: 0,
            top: baseline - cap_m.ascent,
            ascent: cap_m.ascent,
            descent: cap_m.descent,
            pitch: cap_m.pitch,
            baseline,
            page_break: page_break && line == 0,
            header_baseline: None,
            rules: TableRuleFlags::default(),
            note_rule,
        });
    }
    // 游标推进：先记题注落页（`has_content` / 行底），再回退到"叠加段前距之前"的值，
    // 让行放置循环的既有段前距逻辑原样复现 `start`。
    let last_line = i32::try_from(cap_total.saturating_sub(1)).unwrap_or(i32::MAX);
    let caption_bottom = Length::from_milli(
        caption_top
            .milli()
            .saturating_add(cap_m.ascent.milli())
            .saturating_add(cap_m.descent.milli())
            .saturating_add(cap_m.pitch.milli().saturating_mul(last_line)),
    );
    pc.place_line(caption_bottom);
    pc.frag_lines = cap_total;
    let before_space = start.milli().saturating_sub(space_before.milli().max(0));
    pc.used = Length::from_milli(before_space.max(0));
    *at_page_start = false;
    Ok(())
}

/// 本页"正文 + 注区"是否放得下（T-016 的反向约束判据）。
///
/// 两条同时成立才算放得下：
/// 1. **注区高 ≤ 版心高 / 3**（T-060 / content-format-rules §1 的硬上限，整数除法）；
/// 2. 注区从版心底往上放：`正文占高 + 注区高 ≤ 版心高`（注区不压正文）。
fn note_page_fits(
    page_notes: &[usize],
    notes: &NoteSection,
    used: Length,
    content_height: Length,
) -> bool {
    let height = note_page_height(notes, page_notes);
    let cap = Length::from_milli(content_height.milli() / 3);
    height <= cap && used + height <= content_height
}

/// 一组注文的合计占高（页级注区高度预算，T-016）。
fn note_page_height(notes: &NoteSection, page_notes: &[usize]) -> Length {
    let mut height = Length::ZERO;
    for &index in page_notes {
        if let Some(&note_height) = notes.heights.get(index) {
            height += note_height;
        }
    }
    height
}

/// 注区反向约束：把**当前块在本页**的最后几行退回下一页，直到本页放得下注区。
///
/// 事务化程度与 T-009 相同：每次撤回都走 [`PageMark::restore`]（五项全还），
/// 因此 `plan` / `pc` / `frag_start` / `bi` 四份账不会半还。
///
/// # 终止性（不变式）
///
/// 每次循环要么弹掉一个快照（`bi` 严格减小），要么退出；快照只有本页已落的行，
/// 而"页上唯一一行"绝不撤回（撤了就是空页，下一页同样放不下 → 零进展），
/// 所以每次调用最多撤回 `本页行数 − 1` 行，且调用方随即换页让 `bi` 之前进。
/// 总循环步数仍是 `O(总行数 + 换页次数)`，不会退化成无限换页。
///
/// 返回 `true` = 已撤回并需要换页；`false` = 退无可退（调用方接受注区溢出）。
#[allow(clippy::too_many_arguments)] // 撤回事务的完整输入显式列出（与 PageMark::restore 同风格）
fn retreat_for_notes(
    plan: &mut Vec<Placement>,
    pc: &mut PageCursor,
    frag_start: &mut usize,
    bi: &mut usize,
    page_notes: &mut Vec<usize>,
    line_marks: &mut Vec<(PageMark, bool)>,
    refs: &[RefSite],
    break_to_line: &BreakToLine,
    notes: &NoteSection,
    content_height: Length,
    split_allowed: &dyn Fn(usize) -> bool,
) -> bool {
    let mut retreated = false;
    loop {
        let Some(&(mark, page_was_empty)) = line_marks.last() else {
            break;
        };
        // 撤了这一行页面就空了：下一页状态与这一页相同（同样放不下），
        // 撤了只会零进展 —— 接受溢出，把这一行留在页上。
        if page_was_empty && line_marks.len() == 1 {
            break;
        }
        let before = *bi;
        mark.restore(plan, pc, frag_start, bi);
        line_marks.pop();
        // 被撤回各行引用到的注文也随之离开本页（它们是本页注文记账的尾段）。
        let dropped = refs
            .iter()
            .filter(|site| site.line >= *bi && site.line < before)
            .count();
        if dropped > 0 {
            let keep = page_notes.len().saturating_sub(dropped);
            page_notes.truncate(keep);
        }
        retreated = true;
        if *bi == *frag_start {
            break; // 退到片段起点：本块在本页不再有行
        }
        if note_page_fits(page_notes, notes, pc.used, content_height)
            && split_allowed(break_to_line.split_point(*bi))
        {
            break;
        }
    }
    retreated
}

/// 跨页表续页的表头重印（T-015）：新页先占表头行高，返回表头行基线。
///
/// 两个前置条件（缺一返回 `None`，**宁可不重印也不产空页**）：
/// - `placed_rows > 0`：本表已有内容行落在前面的页上（首片/整表下移的首页不重印）；
/// - 表头 + 至少一行内容必须放得下：放不下还占表头位，会让下一页"只有表头没有内容"，
///   直接违反"不产空页"并可能退回零进展的换页循环。
///
/// 表头行的字形/基线由 `materialize*` 按这里返回的基线插入，占高与放置同源。
///
/// T-020 起还一并占两条三线表线宽：**片段顶线**（续页表片顶部也要画）与**表头下线**
/// （重印表头下方）。两条线都计入 `pc.used`，所以续页的"表头 + 线 + 至少一行内容"
/// 放不下时宁可不重印（返回 `None`），不会产"只有表头/只有线"的空片段。
fn reserve_table_header(
    pc: &mut PageCursor,
    m: KindMetrics,
    grid: Grid,
    content_height: Length,
    placed_rows: usize,
    reprint: bool,
) -> Option<Length> {
    if !reprint || placed_rows == 0 {
        return None;
    }
    // T-020 三线表：顶线在重印表头之上 → 先占顶线厚度。
    let top_used = pc.used + TABLE_RULE_THICKNESS;
    let header_baseline = grid.snap_up(first_baseline(top_used, m.pitch, m.ascent, m.descent));
    let header_bottom = header_baseline + m.descent;
    // T-020：表头下线在重印表头之下 → 再占一条线宽，然后要求还能放下一行内容。
    let after_header = header_bottom + TABLE_RULE_THICKNESS;
    if line_bottom(after_header, m, grid) > content_height {
        return None;
    }
    pc.used = after_header;
    pc.has_content = true;
    Some(header_baseline)
}

/// 空页（游标在版心顶）能容纳几行；`0` = 连一行都放不下（TD-23 闸 1）。
///
/// 与分页循环里**同一条判据**（[`line_bottom`]）同源，但**不带** `page_empty` 豁免：
/// 那个豁免只是为了让文档不出现空页，它把"版心装不下任何一行"这个事实盖住了。
///
/// 相邻两行的行底差是**常数**：基线永远落在网格上，而下一条基线 =
/// `snap_up(本行行底 + ascent + 半个 lead)`，其中偏移量与基线的网格对齐无关，
/// 于是差值恒为 `⌈(ascent + 半个 lead + descent) / 网格步长⌉ × 网格步长`。
/// 实测 A4 + 200pt：网格步长 3pt，但**每行实际吃掉 294pt**——按网格步长除会
/// 算出 136 行（真值 2 行），闸 1 就永远不触发。所以这里用一次差分求步长，
/// 不自己重复推导公式。
fn lines_per_page(m: KindMetrics, grid: Grid, content_height: Length) -> usize {
    let first_bottom = line_bottom(Length::ZERO, m, grid);
    if first_bottom > content_height {
        return 0;
    }
    let step = line_bottom(first_bottom, m, grid) - first_bottom;
    if step.milli() <= 0 {
        return 1; // 防御：退化字体度量（ascent/descent 同为 0 且行距不前进）
    }
    1 + ((content_height - first_bottom).milli() / step.milli()) as usize
}

/// `total` 行的块是否存在**任何**合法断点（两侧都满足孤寡行阈值）。
///
/// 只用于硬切兜底前的"能不能切"判定：没有任何合法断点的块（在阈值 2/2 下即
/// `total <= 3`）如果还高于一整页，任何切片都必然留下 1 行片段——那是排版事故而不是
/// 分页结果，此时按既有契约报 `MT-2002`（TD-23 的 3 行块 / 2 行容量就是这个形状）。
fn has_legal_split(total: usize) -> bool {
    // `para_split_allowed` 对 `at == 0` / `at >= total` 恒为假，这里从 1 扫到 total-1。
    (1..total).any(|at| page::para_split_allowed(total, at, WIDOW_LINES, ORPHAN_LINES))
}

/// 阶段 B：按计划把行搬进 `Page`，每行只搬一次（不 clone）。
///
/// `items` 里只有行盒与图盒（`plan_placements` 已拒绝其他变体），所以这里把行盒
/// （以及图盒的**题注行**）按计划搬进 `Page::blocks`，图本身写进 `Page::items`。
/// `Page::items` 由 T-020 起为**表格片段**产三线表框线（[`PageItem::Rule`]），
/// T-017 起为图产 [`PageItem::Image`]，本任务起为**有注页**产注区分隔线
/// （[`PageItem::RuleSegment`]，见 [`append_note_block`]）：普通行不产 item，
/// 无表格/无图/无注文档的 `items` 保持全空（I2 的结构性前提）。
///
/// # 脚注（T-016）
///
/// - 正文行里的引用 → 该行**之后**追加一条"上标行"（同一 `Block` 的第二条 `Line`，
///   基线抬升 0.35× 正文字号、字号 0.6×）。渲染器只读 `Line::baseline`，所以
///   三渲染器零改动就能画出上标；文本层也能检索到编号。
/// - 每页引用到的注文 → 页底追加一个 `Block`（`id == FOOTNOTE_AREA_ID`，
///   `fragment == 该页在输出里的页下标`），行内先编号（9pt）再注文（9pt 左对齐）。
/// - 页内编号 k 按引用在该页的出现顺序 1..k 连续（T-060 的"每页重编号"）。
#[allow(clippy::too_many_arguments)] // 落页的全部输入（盒子/引用/计划/网格/版心/注文）
fn materialize(
    items: Vec<BuiltItem>,
    block_refs: Vec<Vec<RefSite>>,
    plan: Vec<Placement>,
    grid: Grid,
    content_height: Length,
    notes: &NoteSection,
) -> MaterializedPages {
    // 注区分隔线的页级几何（D-20 第 13 条）：计划里每行都带同一份文档级常量，
    // 从这里取一次交给 [`append_note_block`]（见 [`NoteRuleGeometry`] 的文档）。
    // 空计划 = 没有页 = 没有注区 = 不产分隔线（`unwrap_or_default` 的值不参与输出）。
    let note_rule = plan
        .first()
        .map_or_else(NoteRuleGeometry::default, |p| p.note_rule);
    let mut pages: Vec<Page> = Vec::new();
    let mut current = Page {
        blocks: Vec::new(),
        grid,
        items: Vec::new(),
    };
    let mut glyph_count = 0usize;
    let mut frag: Option<Fragment> = None;
    // T-015：续页重印用的表头行（在搬走行盒之前摘出来；只有表格块有）。
    let headers = table_headers(&items);
    // T-073：块 id → 块文本（在搬走行盒之前摘出来；只有文本块有）。
    let texts = block_texts_owned(&items);
    // T-017：题注块 id → 图（在搬走行盒之前摘出来）。
    let figures = figure_entries(&items);
    // 每行（全局行序）带自己的引用落点：plan 与行严格同序，所以这两条流可以 zip。
    let mut flat_refs: Vec<Vec<RefSite>> = Vec::new();
    for (item, refs) in items.iter().zip(block_refs.iter()) {
        // 图盒的题注行没有脚注引用（题注节点不含 `FootnoteRef` 的排版语义），
        // 但**必须占住对应行数**：`flat_refs` 与行流要逐条对齐（下面 zip）。
        let line_count = match item {
            // TD-17：带表题的表块，题注行排在表行之前（与计划同序）。
            BuiltItem::Lines(b) => {
                b.lines.len() + table_caption_of(b).map_or(0, |caption| caption.lines.len())
            }
            BuiltItem::Figure(f) => f.caption.lines.len(),
            BuiltItem::Fixed(_) | BuiltItem::Table(_) | BuiltItem::Float(_) => 0,
        };
        for line_no in 0..line_count {
            flat_refs.push(
                refs.iter()
                    .copied()
                    .filter(|site| site.line == line_no)
                    .collect(),
            );
        }
    }
    let mut lines = items
        .into_iter()
        .flat_map(|item| match item {
            BuiltItem::Lines(mut b) => {
                // TD-17：题注行先于表行（题注在表上方）。题注盒从表元数据里搬出来，
                // 表行盒本体的行序不变。
                let mut out: Vec<Line> = Vec::new();
                if let Some(meta) = b.table.as_mut() {
                    if let Some(caption) = meta.caption.take() {
                        out.extend(caption.lines);
                    }
                }
                out.extend(b.lines);
                out
            }
            // T-017：图盒的行 = 题注行（图本身走 `PageItem::Image`，不产行）。
            BuiltItem::Figure(f) => f.caption.lines,
            BuiltItem::Fixed(_) | BuiltItem::Table(_) | BuiltItem::Float(_) => Vec::new(),
        })
        .zip(flat_refs);
    // T-016 页级记账：本页注文序号（按引用出现顺序）、本页引用计数（每页重编号）。
    let mut page_notes: Vec<usize> = Vec::new();
    let mut page_ref_count = 0i32;
    // T-E7 记账：每页的计划起点与字形数。
    let mut page_starts: Vec<usize> = Vec::new();
    let mut page_glyphs: Vec<usize> = Vec::new();
    let mut page_first_plan = 0usize;
    let mut page_glyph_count = 0usize;

    for (plan_index, p) in plan.into_iter().enumerate() {
        if p.page_break {
            close_fragment(&mut current, &mut frag);
            // 换页点必须真的"有内容可换"才落页：孤寡行撤回把整片段退回后，计划里可能出现
            // "前一个换页点之后一行都没落"的连续换页标记——此时 `current` 是空页。
            // 空页是 §2.3 验收 a 明确禁止的产物（唯一例外是强制分页），所以这里跳过它，
            // 而不是把一张白纸塞进 `LayoutResult`。T-009 的硬切兜底会放大这种连续换页
            // （撤回/硬切都发生在"本页一行未落"的时刻），故一并在此收口。
            if !current.blocks.is_empty() || !current.items.is_empty() {
                append_note_block(
                    &mut current,
                    notes,
                    &page_notes,
                    pages.len(),
                    content_height,
                    note_rule,
                    &mut page_glyph_count,
                );
                page_starts.push(page_first_plan);
                page_glyphs.push(page_glyph_count);
                page_glyph_count = 0;
                pages.push(current);
                current = Page {
                    blocks: Vec::new(),
                    grid,
                    items: Vec::new(),
                };
            }
            page_notes.clear();
            page_ref_count = 0;
            page_first_plan = plan_index;
        }
        let need_new = match &frag {
            Some(f) => f.id != p.id || f.fragment != p.fragment,
            None => true,
        };
        if need_new {
            close_fragment(&mut current, &mut frag);
            // T-020 三线表：每个表片顶部一条顶线（跨页续片也画）。
            // `top` 与 `Block::top` 同口径：片段顶上方 `thickness` 处（占高已在 plan 计入）。
            let frag_top = p.header_baseline.map_or(p.top, |hb| hb - p.ascent);
            if p.rules.top {
                push_table_rule(&mut current, frag_top - TABLE_RULE_THICKNESS);
            }
            frag = Some(Fragment {
                id: p.id,
                kind: p.kind,
                fragment: p.fragment,
                // `p` 是落进本片段的**第一行**（孤寡行回退已把被撤的行从计划里摘掉），
                // 所以它的 `top` 天然就是片段顶，不会残留"被撤回那行"的顶。
                // T-015：续页先重印表头，片段顶取**表头行**的行框顶（`Block::top` 契约
                // 仍是"首行基线 − ascent"——首行就是重印的表头行）。
                top: frag_top,
                // 片段内所有行的度量同属一个块（计划里每一行都从同一个 `KindMetrics` 来），
                // 取首行的三份即可；片段分页不改变块字号/行距。
                ascent: p.ascent,
                descent: p.descent,
                pitch: p.pitch,
                text: fragment_text_owned(&texts, p.id),
                lines: Vec::new(),
            });
            // T-017：图 → `PageItem::Image`。图与题注同页由放置阶段保证，所以只在
            // 首片段落一次；图顶 = 题注块顶（`Placement::top`）− 图顶到题注块顶的偏移。
            if p.fragment == 0 {
                if let Some((image, offset)) = figure_of(&figures, p.id) {
                    push_figure_image(&mut current, image, p.top - offset);
                }
            }
        }
        // T-015：续页表头行（视觉行；不进 T1 的覆盖集合、不占内容行名额）。
        if let Some(header_baseline) = p.header_baseline {
            if let Some(header) = header_line_of(&headers, p.id) {
                let mut hl = header.clone();
                for g in &mut hl.glyphs {
                    g.baseline = header_baseline;
                }
                hl.baseline = header_baseline;
                glyph_count += hl.glyphs.len();
                page_glyph_count += hl.glyphs.len();
                if let Some(f) = frag.as_mut() {
                    f.lines.push(hl);
                }
                // T-020 三线表：重印表头下方一条表头下线（占高已在 `reserve_table_header` 计）。
                push_table_rule(&mut current, header_baseline + p.descent);
            }
        }
        let Some((mut line, line_refs)) = lines.next() else {
            debug_assert!(false, "pass 1 的行数少于 pass 2 的计划：不能丢内容");
            break;
        };
        // 基线是页级决定：字形与行两处都要写（渲染器读 `Line::baseline`，文本层读字形）
        for g in &mut line.glyphs {
            g.baseline = p.baseline;
        }
        line.baseline = p.baseline;
        glyph_count += line.glyphs.len();
        page_glyph_count += line.glyphs.len();
        // T-016：本行引用 → 本页注文记账 + 行后追加一条上标行。
        let mut superscript: Option<Line> = None;
        if !line_refs.is_empty() {
            let mut sorted = line_refs.clone();
            sorted.sort_by_key(|site| site.x);
            let mut glyphs: Vec<GlyphBox> = Vec::new();
            for site in sorted {
                page_ref_count += 1;
                page_notes.push(site.note);
                let anchor = superscript_anchor(&line, site.x);
                append_number(
                    &mut glyphs,
                    page_ref_count,
                    notes.ref_style.size,
                    &notes.ref_style.digits,
                    site.x,
                    p.baseline - notes.ref_style.raise,
                    anchor,
                );
            }
            if !glyphs.is_empty() {
                let width = glyphs
                    .last()
                    .map(|g| g.x + g.advance)
                    .unwrap_or(Length::ZERO);
                superscript = Some(Line {
                    glyphs,
                    baseline: p.baseline - notes.ref_style.raise,
                    width,
                    badness: 0,
                });
            }
        }
        if let Some(f) = frag.as_mut() {
            f.lines.push(line);
            if let Some(sup) = superscript {
                glyph_count += sup.glyphs.len();
                page_glyph_count += sup.glyphs.len();
                f.lines.push(sup);
            }
            // T-020 三线表：首片表头内容行下方画表头下线；表格最后一行下方画底线。
            // 两者位置同口径（行基线 + 该块 descent），占高已在 plan 阶段计进 `used`。
            if p.rules.header || p.rules.bottom {
                push_table_rule(&mut current, p.baseline + p.descent);
            }
        }
    }
    close_fragment(&mut current, &mut frag);
    debug_assert!(
        lines.next().is_none(),
        "pass 1 的行数多于 pass 2 的计划：不能多排内容"
    );

    if !current.blocks.is_empty() || !current.items.is_empty() || pages.is_empty() {
        append_note_block(
            &mut current,
            notes,
            &page_notes,
            pages.len(),
            content_height,
            note_rule,
            &mut page_glyph_count,
        );
        page_starts.push(page_first_plan);
        page_glyphs.push(page_glyph_count);
        pages.push(current);
    }
    MaterializedPages {
        glyph_count,
        // 搬移版是全量落页：每一页都是本次新落的（R-43② 的增量收益口径见结构体字段）。
        rebuilt_pages: pages.len(),
        pages,
        page_starts,
        page_glyphs,
    }
}

/// 一页的页底注区块（T-016）：一条 `Block`，每行 = 一条注（可多行），行首是编号。
///
/// 注区放在版心底往上 `注区高` 处：`top = 版心高 − Σ注文高`。占高与规划阶段
/// （[`NoteSection::heights`]）同源，所以"规划说放得下"与"落页真的放得下"不会打架。
///
/// # 注区分隔线（D-20 第 13 条 / T-060 规格 `docs/dev/content-format-rules.md` §1）
///
/// 本页有注时，在注区块之前 push 一条 [`PageItem::RuleSegment`]：
/// - `left = 0`（版心左缘；规格只给"版心宽 30%"，未给水平对齐，取左对齐版心左缘）；
/// - `width = 版心宽 × 3 / 10`（`note_rule.width`，规划阶段算好的页级常量）；
/// - `top = 注区块顶 − 0.5 × 正文字号`（`note_rule.half_line`；即线带顶在注区顶上方
///   0.5 行，线带向下占 `thickness`）；
/// - `thickness = 0.5 pt`（[`NOTE_RULE_THICKNESS`]）。
///
/// **无注页不产**：本函数在 `page_notes.is_empty()` 时提前返回，所以无脚注文档与
/// 无注页的 `Page.items` 保持全空（I2：产物逐字节不变）。
///
/// # 块文本（R-33）
///
/// 注区块也带 [`Block::text`]（T-073 / ADR-0024 的通道，R-33 补齐生成块）：
///
/// ```text
/// 块文本 = 注 0 段 + 注 1 段 + …，注 k 段 = 页内编号 + 注文源文本
/// ```
///
/// - **页内编号**是排版期生成的阿拉伯数字（1..k，每页重编号），与行首编号字形逐字
///   对应；**注文源文本**来自 [`NoteLayout::text`]（`Footnote` 节点的文本，不是从
///   字形反推——空白/连字只有源文本能还原）；
/// - 注文之间的换行是 `Block.lines` 的行结构（PDF 文本层的 `\n` 由 `to_pdf_text`
///   给出），条与条之间**不加**额外分隔符；
/// - 编号字形与注文字形的簇区间都重编号成**块文本的绝对字节偏移**（编号每个数字
///   一字节、注文按其在段内的字节位置平移），于是块内每行的簇区间单调、
///   `render/pdf.rs::text_items` 能逐行映射出"编号 + 注文"。
fn append_note_block(
    page: &mut Page,
    notes: &NoteSection,
    page_notes: &[usize],
    page_index: usize,
    content_height: Length,
    note_rule: NoteRuleGeometry,
    page_glyph_count: &mut usize,
) {
    if page_notes.is_empty() || notes.notes.is_empty() {
        return;
    }
    let height = note_page_height(notes, page_notes);
    let top = content_height - height;
    let m = notes.metrics;
    // R-33：注区块的块文本（等式见本函数文档）。
    let mut text = String::new();
    let mut lines: Vec<Line> = Vec::new();
    let mut cursor = top;
    for (k, &note_index) in page_notes.iter().enumerate() {
        let number = i32::try_from(k + 1).unwrap_or(i32::MAX);
        let Some(layout) = notes.notes.get(note_index) else {
            continue;
        };
        // 本注段 = 页内编号 + 注文源文本；编号数字是 ASCII，每位一个字节。
        let number_text = number.to_string();
        let number_base = text.len();
        text.push_str(&number_text);
        let number_bytes = number_text.len();
        let note_base = text.len();
        text.push_str(&layout.text);
        let note_height = notes
            .heights
            .get(note_index)
            .copied()
            .unwrap_or(Length::ZERO);
        let lead = first_baseline(Length::ZERO, m.pitch, m.ascent, m.descent);
        if layout.lines.is_empty() {
            // 空注文：仍保留一行编号（不产空注区行）。
            let baseline = cursor + lead;
            let mut glyphs: Vec<GlyphBox> = Vec::new();
            append_number(
                &mut glyphs,
                number,
                m.size,
                &notes.note_digits,
                note_number_x(notes, number),
                baseline,
                (0, 1),
            );
            // R-33：编号字形簇区间 → 块文本里的编号字节（每个数字一字节）。
            assign_number_clusters(&mut glyphs, number_base, number_bytes);
            *page_glyph_count += glyphs.len();
            lines.push(Line {
                glyphs,
                baseline,
                width: notes.text_offset,
                badness: 0,
            });
            cursor += note_height.max(m.pitch);
            continue;
        }
        for (line_no, source) in layout.lines.iter().enumerate() {
            let baseline = cursor
                + lead
                + Length::from_milli(
                    i32::try_from(line_no)
                        .unwrap_or(i32::MAX)
                        .saturating_mul(m.pitch.milli()),
                );
            let mut glyphs: Vec<GlyphBox> = Vec::with_capacity(source.glyphs.len() + 2);
            if line_no == 0 {
                append_number(
                    &mut glyphs,
                    number,
                    m.size,
                    &notes.note_digits,
                    note_number_x(notes, number),
                    baseline,
                    (0, 1),
                );
                // R-33：编号字形簇区间 → 块文本里的编号字节。
                assign_number_clusters(&mut glyphs, number_base, number_bytes);
            }
            for g in &source.glyphs {
                let mut glyph = *g;
                glyph.x += notes.text_offset;
                glyph.baseline = baseline;
                // R-33：注文字形的簇区间是本注文本的局部字节空间 → 平移到块文本。
                glyph.cluster_start = shifted_cluster(glyph.cluster_start, note_base);
                glyph.cluster_end = shifted_cluster(glyph.cluster_end, note_base);
                glyphs.push(glyph);
            }
            *page_glyph_count += glyphs.len();
            lines.push(Line {
                glyphs,
                baseline,
                width: source.width + notes.text_offset,
                badness: 0,
            });
        }
        cursor += note_height;
    }
    if lines.is_empty() {
        return;
    }
    // 注区分隔线（D-20 第 13 条）：`Page.items` 的一条 `RuleSegment`，位置见本函数文档。
    // 先于注区块追加，`items` 与 `blocks` 各自有序 → 视觉上（与 y 坐标）线在注文上方。
    page.items.push(PageItem::RuleSegment {
        left: Length::ZERO,
        width: note_rule.width,
        top: top - note_rule.half_line,
        thickness: NOTE_RULE_THICKNESS,
    });
    page.blocks.push(Block {
        id: FOOTNOTE_AREA_ID,
        fragment: u16::try_from(page_index).unwrap_or(u16::MAX),
        kind: BlockKind::Paragraph,
        // R-33：生成块也带块文本（编号 + 注文，等式见本函数文档）。
        text,
        lines,
        top,
        ascent: m.ascent,
        descent: m.descent,
        pitch: m.pitch,
    });
}

/// `offset` 平移到块文本坐标（`u32` 饱和；单块 > 4 GiB 不在排版设计范围）。
fn shifted_cluster(cluster: u32, offset: usize) -> u32 {
    u32::try_from(offset.saturating_add(cluster as usize)).unwrap_or(u32::MAX)
}

/// 把 `glyphs` 开头 `bytes` 个编号字形的簇区间对到块文本 `[base, base+bytes)`：
/// 第 `k` 个数字占 `[base+k, base+k+1)`（编号是 ASCII 十进制，每位一字节）。
///
/// 只在**页底注区块**的编号上调用；正文里的上标引用行仍沿用 T-016 的"共享锚点簇"
/// 语义（它不是本任务的范围，且改它会破坏正文块的簇区间契约）。
fn assign_number_clusters(glyphs: &mut [GlyphBox], base: usize, bytes: usize) {
    for (index, glyph) in glyphs.iter_mut().take(bytes).enumerate() {
        glyph.cluster_start = shifted_cluster(u32::try_from(index).unwrap_or(u32::MAX), base);
        glyph.cluster_end = shifted_cluster(
            u32::try_from(index.saturating_add(1)).unwrap_or(u32::MAX),
            base,
        );
    }
}

/// 注文编号的左缘 x：右对齐到 `label_reserve` 的右缘（编号位数 < 预留位数时靠右）。
fn note_number_x(notes: &NoteSection, number: i32) -> Length {
    let mut width = Length::ZERO;
    for digit in decimal_digits(number) {
        if let Some(&(_, advance)) = notes.note_digits.get(digit) {
            width += advance;
        }
    }
    let x = notes.label_reserve - width;
    if x.milli() > 0 {
        x
    } else {
        Length::ZERO
    }
}

/// `number` 的十进制位（高位在前）。
fn decimal_digits(mut number: i32) -> Vec<usize> {
    if number <= 0 {
        return vec![0];
    }
    let mut digits = Vec::new();
    while number > 0 {
        digits.push((number % 10) as usize);
        number /= 10;
    }
    digits.reverse();
    digits
}

/// 把 `number` 的字形追加到 `glyphs`：从 `x` 起、基线 `baseline`、字号 `size`。
fn append_number(
    glyphs: &mut Vec<GlyphBox>,
    number: i32,
    size: Length,
    table: &[(GlyphId, Length); 10],
    x: Length,
    baseline: Length,
    anchor: (u32, u32),
) {
    let mut pen = x;
    for digit in decimal_digits(number) {
        let Some(&(gid, advance)) = table.get(digit) else {
            continue;
        };
        glyphs.push(GlyphBox {
            gid,
            ch: char::from(b'0' + digit as u8),
            x: pen,
            baseline,
            advance,
            size,
            cluster_start: anchor.0,
            cluster_end: anchor.1,
        });
        pen += advance;
    }
}

/// 上标行的簇锚点：取正文行里 x ≤ 槽位的第一字形簇（簇区间不变量要求非空）。
fn superscript_anchor(line: &Line, x: Length) -> (u32, u32) {
    match line.glyphs.iter().find(|g| g.x + g.advance > x) {
        Some(g) => (g.cluster_start, g.cluster_end),
        None => match line.glyphs.last() {
            Some(g) => (g.cluster_start, g.cluster_end),
            None => (0, 1),
        },
    }
}

/// 阶段 B 的**可复用产物**（T-E7）：页面 + 每页在计划里的起点 + 每页字形数。
///
/// `layout_cache.rs` 用后两项按页拼接：脏块所在页重画，收敛点之后的页整段复用
/// 旧 [`Page`]（不 clone 字形）。
pub(crate) struct MaterializedPages {
    /// 页
    pub(crate) pages: Vec<Page>,
    /// 字形总数（= 所有页字形数之和）
    pub(crate) glyph_count: usize,
    /// `pages[i]` 的第一条计划下标（= 全局行号）
    pub(crate) page_starts: Vec<usize>,
    /// `pages[i]` 的字形数
    pub(crate) page_glyphs: Vec<usize>,
    /// R-43②：本次**真正重新落页**的页数（增量落页的收益口径）。
    ///
    /// - 全量落页（[`materialize`] / [`materialize_shared`]）：`== pages.len()`；
    /// - 增量落页（[`materialize_incremental`]）：只算重画区间里的页，**复用**的
    ///   前缀/后缀旧页不计（它们是从上一轮结果整段搬过来的，没有重新搬行/搬图）。
    ///
    /// 缓存层把它作为 [`crate::edit::layout_cache::ReflowStats::rebuilt_pages`] 报出，
    /// 于是"改 1 字只重画 1 页、含图页复用"是**可观测的收据**而不是注释里的承诺。
    pub(crate) rebuilt_pages: usize,
}

/// 把 `items` 里的行**按引用**摊平（本轮只有行盒；非行盒与 `materialize` 同口径跳过）。
///
/// **TD-17 起表题也是行**：带表题的表块，题注行排在表行**之前**（题注在表上方），
/// 与 pass 2 的计划同序——计划里同样是"先题注行、后表行"。
fn flat_line_refs(items: &[BuiltItem]) -> Vec<&Line> {
    let mut out: Vec<&Line> = Vec::new();
    for item in items {
        match item {
            BuiltItem::Lines(b) => {
                if let Some(caption) = table_caption_of(b) {
                    out.extend(caption.lines.iter());
                }
                out.extend(b.lines.iter());
            }
            // T-017：图盒的行 = 题注行（图本身不产行）。
            BuiltItem::Figure(f) => out.extend(f.caption.lines.iter()),
            BuiltItem::Fixed(_) | BuiltItem::Table(_) | BuiltItem::Float(_) => {}
        }
    }
    out
}

/// 表块的题注行盒（TD-17；`None` = 无表题/普通文本块）。
fn table_caption_of(block: &BuiltBlock) -> Option<&BuiltBlock> {
    block
        .table
        .as_ref()
        .and_then(|meta| meta.caption.as_deref())
}

/// 图盒的落页查表（T-017）：`(题注块 id, 图, 图顶→题注块顶偏移)`。
///
/// 落页阶段只拿到 `Placement`（没有图数据），所以在搬移/克隆行之前先把图登记成表：
/// 题注首行的 `Placement::top` 减去偏移就是图的页内顶（坐标口径与 `Block::top` 相同）。
fn figure_entries(items: &[BuiltItem]) -> Vec<(BlockId, FigureImage, Length)> {
    items
        .iter()
        .filter_map(|item| match item {
            BuiltItem::Figure(f) => Some((f.caption.id, f.image.clone(), f.caption_top_offset)),
            _ => None,
        })
        .collect()
}

/// 按题注块 id 查图（找不到 → `None`：该块是普通文本/表格块）。
fn figure_of(
    figures: &[(BlockId, FigureImage, Length)],
    id: BlockId,
) -> Option<(&FigureImage, Length)> {
    figures
        .iter()
        .find(|(block, _, _)| *block == id)
        .map(|(_, image, offset)| (image, *offset))
}

/// 把一张图写进页的非行内容通道（`PageItem::Image`，与 `Block::top` 同坐标口径）。
fn push_figure_image(page: &mut Page, image: &FigureImage, top: Length) {
    match &image.content {
        FigureContent::Raster { px_w, px_h, pixels } => {
            page.items.push(PageItem::Image(PageImage {
                px_w: *px_w,
                px_h: *px_h,
                pixels: pixels.clone(),
                left: image.left,
                top,
                width: image.width,
                height: image.height,
            }))
        }
        FigureContent::Vector(vector) => {
            use crate::outline::{PathCmd, Point};
            let scale = |point: &Point| Point {
                x: Length::from_milli(
                    (i64::from(point.x.milli()) * i64::from(image.width.milli())
                        / i64::from(vector.width.milli())) as i32,
                ),
                y: Length::from_milli(
                    (i64::from(point.y.milli()) * i64::from(image.height.milli())
                        / i64::from(vector.height.milli())) as i32,
                ),
            };
            page.items.push(PageItem::Vector(super::PageVector {
                left: image.left,
                top: top + image.height,
                path: vector
                    .path
                    .iter()
                    .map(|cmd| match cmd {
                        PathCmd::MoveTo(p) => PathCmd::MoveTo(scale(p)),
                        PathCmd::LineTo(p) => PathCmd::LineTo(scale(p)),
                        PathCmd::QuadTo(a, b) => PathCmd::QuadTo(scale(a), scale(b)),
                        PathCmd::CurveTo(a, b, c) => PathCmd::CurveTo(scale(a), scale(b), scale(c)),
                        PathCmd::Close => PathCmd::Close,
                    })
                    .collect(),
                paint: super::VectorPaint::Fill,
                stroke_width: Length::ZERO,
            }));
        }
    }
}

/// 表格块的续页表头行（T-015）：`(块 id, 表头行)`，与 [`materialize`] 的两阶段落页共用。
///
/// 表头行本身**不在计划里**（它不占内容行名额），落页阶段按 `Placement::header_baseline`
/// 把这份行盒克隆进片段；因此它不会进入 `plan.len()` 与行数守恒的等式，也就不会
/// 破坏 I1/T1。v1 一张表至多一份表头行。
fn table_headers(items: &[BuiltItem]) -> Vec<(BlockId, Line)> {
    items
        .iter()
        .filter_map(|item| match item {
            BuiltItem::Lines(b) => b
                .table
                .as_ref()
                .and_then(|t| t.header_line.as_ref())
                .map(|line| (b.id, line.clone())),
            BuiltItem::Figure(_)
            | BuiltItem::Fixed(_)
            | BuiltItem::Table(_)
            | BuiltItem::Float(_) => None,
        })
        .collect()
}

/// 块 id → 块文本（T-073 / ADR-0024）：pass 1 的 `BuiltBlock::text` 原样带到
/// [`Block::text`] 上。R-33 起生成块（表格 / 目录 / 页码）也有块文本 → 同样登记；
/// 页底注区块的文本由 [`append_note_block`] 在落页时构造（它不在 pass 1 的盒子序列里）。
/// 只有文本为空串的盒子（定高盒）不登记，渲染侧对它们没有可映射内容。
///
/// 为什么在落页阶段现算而不是放进 [`Placement`]：`Placement` 是 `Copy`（缓存层的
/// 计划拼接吃它），塞 `String` 会让每行都复制一份块文本；这里只登记 `&str` 借用
/// （**不 clone**：增量落页每次调用都要扫全部块，复制文本会吃掉 16 ms 的增量预算），
/// 每个片段头查一次表、克隆一次到 `Block`。
fn block_texts(items: &[BuiltItem]) -> Vec<(BlockId, &str)> {
    let mut out = Vec::new();
    for item in items {
        match item {
            BuiltItem::Lines(b) => {
                // TD-17：表题也是文本块（PDF 文本层/书签可按块文本对齐），题注行盒
                // 在表行之前，它的块文本单独登记。
                if let Some(caption) = table_caption_of(b) {
                    if !caption.text.is_empty() {
                        out.push((caption.id, caption.text.as_str()));
                    }
                }
                if !b.text.is_empty() {
                    out.push((b.id, b.text.as_str()));
                }
            }
            // T-017：图的题注也是文本块（PDF 文本层/书签可按块文本对齐）。
            BuiltItem::Figure(f) => {
                if !f.caption.text.is_empty() {
                    out.push((f.caption.id, f.caption.text.as_str()));
                }
            }
            BuiltItem::Fixed(_) | BuiltItem::Table(_) | BuiltItem::Float(_) => {}
        }
    }
    out
}

/// 片段文本查表（借用版）：没有登记 → 空串。
fn fragment_text<'a>(texts: &[(BlockId, &'a str)], id: BlockId) -> &'a str {
    texts
        .iter()
        .find(|(block, _)| *block == id)
        .map(|(_, text)| *text)
        .unwrap_or("")
}

/// 片段文本查表（**搬移版**用）：`materialize` 会把 `items` 搬进行流，借用活不过去，
/// 所以在搬之前把文本复制成 owned 表。全量落页本来就要搬全部行，这点复制在噪声内。
fn block_texts_owned(items: &[BuiltItem]) -> Vec<(BlockId, String)> {
    block_texts(items)
        .into_iter()
        .map(|(id, text)| (id, text.to_string()))
        .collect()
}

/// [`block_texts_owned`] 的查表（没有登记 → 空串）。
fn fragment_text_owned(texts: &[(BlockId, String)], id: BlockId) -> String {
    texts
        .iter()
        .find(|(block, _)| *block == id)
        .map(|(_, text)| text.clone())
        .unwrap_or_default()
}

/// 按块 id 取表头行（找不到 → `None`，落页时宁可不重印也不丢内容）。
fn header_line_of(headers: &[(BlockId, Line)], id: BlockId) -> Option<&Line> {
    headers
        .iter()
        .find(|(header_id, _)| *header_id == id)
        .map(|(_, line)| line)
}

/// [`materialize_shared`] / [`materialize_incremental`] 的共同实现：按计划区间落页。
///
/// 与搬移版 [`materialize`] **逐字段同语义**，区别只有两点：
/// 1. 行从 `next_line` 逐条**克隆**（缓存持有 pass 1 产物，不能搬走）；
/// 2. 额外记录每页的计划起点与字形数（增量复用的记账）。
///
/// `range` 的起点必须是页边界（`range.start == 0` 或 `plan[range.start].page_break`），
/// 由调用方保证；这里用 debug 断言钉住。
fn materialize_copied(
    mut next_line: impl FnMut() -> Option<Line>,
    plan: &[Placement],
    range: core::ops::Range<usize>,
    grid: Grid,
    headers: &[(BlockId, Line)],
    texts: &[(BlockId, &str)],
    figures: &[(BlockId, FigureImage, Length)],
) -> MaterializedPages {
    debug_assert!(
        range.start == 0 || plan.get(range.start).map(|p| p.page_break) == Some(true),
        "增量落页必须从页边界开始（计划下标 {}）",
        range.start
    );
    let mut pages: Vec<Page> = Vec::new();
    let mut starts: Vec<usize> = Vec::new();
    let mut per_page_glyphs: Vec<usize> = Vec::new();
    let mut current = Page {
        blocks: Vec::new(),
        grid,
        items: Vec::new(),
    };
    let mut glyph_count = 0usize;
    let mut page_start = range.start;
    let mut page_empty = true;
    let mut frag: Option<Fragment> = None;
    for index in range.clone() {
        let Some(p) = plan.get(index) else {
            debug_assert!(false, "计划越界：{} >= {}", index, plan.len());
            break;
        };
        if p.page_break {
            close_fragment(&mut current, &mut frag);
            if !page_empty {
                starts.push(page_start);
                per_page_glyphs.push(glyph_count);
                glyph_count = 0;
                pages.push(current);
                current = Page {
                    blocks: Vec::new(),
                    grid,
                    items: Vec::new(),
                };
                page_empty = true;
            }
        }
        if page_empty {
            page_start = index;
            page_empty = false;
        }
        let need_new = match &frag {
            Some(f) => f.id != p.id || f.fragment != p.fragment,
            None => true,
        };
        if need_new {
            close_fragment(&mut current, &mut frag);
            // T-020 三线表：每个表片的顶线（与搬移版 `materialize` 同口径）。
            let frag_top = p.header_baseline.map_or(p.top, |hb| hb - p.ascent);
            if p.rules.top {
                push_table_rule(&mut current, frag_top - TABLE_RULE_THICKNESS);
            }
            frag = Some(Fragment {
                id: p.id,
                kind: p.kind,
                fragment: p.fragment,
                // T-015：续页先重印表头，片段顶取表头行的行框顶（与搬移版同口径）。
                top: frag_top,
                ascent: p.ascent,
                descent: p.descent,
                pitch: p.pitch,
                text: fragment_text(texts, p.id).to_string(),
                lines: Vec::new(),
            });
            // T-017：图 → `PageItem::Image`（与搬移版 `materialize` 同口径）。
            if p.fragment == 0 {
                if let Some((image, offset)) = figure_of(figures, p.id) {
                    push_figure_image(&mut current, image, p.top - offset);
                }
            }
        }
        // T-015：续页表头行（视觉行；不进计划、不进 T1 覆盖集合）。
        if let Some(header_baseline) = p.header_baseline {
            if let Some(header) = header_line_of(headers, p.id) {
                let mut hl = header.clone();
                for g in &mut hl.glyphs {
                    g.baseline = header_baseline;
                }
                hl.baseline = header_baseline;
                glyph_count += hl.glyphs.len();
                if let Some(f) = frag.as_mut() {
                    f.lines.push(hl);
                }
                // T-020 三线表：重印表头下方的表头下线。
                push_table_rule(&mut current, header_baseline + p.descent);
            }
        }
        let Some(mut line) = next_line() else {
            debug_assert!(false, "pass 1 的行数少于 pass 2 的计划：不能丢内容");
            break;
        };
        for g in &mut line.glyphs {
            g.baseline = p.baseline;
        }
        line.baseline = p.baseline;
        glyph_count += line.glyphs.len();
        if let Some(f) = frag.as_mut() {
            f.lines.push(line);
            // T-020 三线表：首片表头下线和表格底线（与搬移版同口径）。
            if p.rules.header || p.rules.bottom {
                push_table_rule(&mut current, p.baseline + p.descent);
            }
        }
    }
    close_fragment(&mut current, &mut frag);
    if !page_empty || pages.is_empty() {
        // `page_empty` 时也只在"整个结果为空"时落一张空页（与搬移版同条件）
        if page_empty {
            starts.push(page_start);
            per_page_glyphs.push(0);
        } else {
            starts.push(page_start);
            per_page_glyphs.push(glyph_count);
        }
        pages.push(current);
    }
    let glyph_count = per_page_glyphs.iter().copied().sum();
    // `materialize_copied` 产出的每一页都是**本次新落**的：全量入口的 range 覆盖整份计划，
    // 增量入口的 range 只覆盖重画区间（复用页由调用方拼接，不经过本函数）。
    let rebuilt_pages = pages.len();
    MaterializedPages {
        pages,
        glyph_count,
        page_starts: starts,
        page_glyphs: per_page_glyphs,
        rebuilt_pages,
    }
}

/// 全量落页的**只读版**：从缓存里的 pass 1 产物克隆行 → 页。
///
/// 产物与搬移版 [`materialize`] 逐字段相同（`incremental == full` 的测试同时钉住两条路径）。
pub(crate) fn materialize_shared(
    items: &[BuiltItem],
    block_refs: &[Vec<RefSite>],
    plan: &[Placement],
    grid: Grid,
    content_height: Length,
    notes: &NoteSection,
) -> MaterializedPages {
    let expected = flat_line_refs(items).len();
    debug_assert_eq!(
        expected,
        plan.len(),
        "pass 1 的行数必须等于 pass 2 的计划条数"
    );
    // T-016：带脚注的文档走**搬移版**（先 clone 一份盒子再落页）：注区块与上标行
    // 需要逐行构造，复用不了"只 clone 行"的快路径。无脚注文档仍然走原来的零克隆路径
    // （零行为变化的性能前提）。
    if !notes.notes.is_empty() || notes.ref_style.raise.milli() != 0 {
        return materialize(
            items.to_vec(),
            block_refs.to_vec(),
            plan.to_vec(),
            grid,
            content_height,
            notes,
        );
    }
    let mut lines = flat_line_refs(items).into_iter().cloned();
    let headers = table_headers(items);
    let texts = block_texts(items);
    // T-017：图在落页时要写回 `PageItem::Image`（只 clone 行的快路径同样需要图数据）。
    let figures = figure_entries(items);
    let out = materialize_copied(
        || lines.next(),
        plan,
        0..plan.len(),
        grid,
        &headers,
        &texts,
        &figures,
    );
    debug_assert!(
        lines.next().is_none(),
        "pass 1 的行数多于 pass 2 的计划：不能多排内容"
    );
    out
}

/// **增量落页**（T-E7 的核心）：只重画"脏块所在页 .. 收敛页"，其余页整段搬旧结果。
///
/// R-43② 起**含图文档也走这里**（旧实现对 [`BuiltItem::Figure`] 一律回退全量）：图组
/// （图 rect + 题注行）是计划里**连续且同页**的原子单位，而重画区间的两端都是页边界
/// （见 [`figure_groups_inside_range`] 的前置校验），所以"整页重画 → 图组整组重落、
/// 页复用 → 图组连同旧 `PageItem::Image` 一起复用"与全量落页逐字段相同。
///
/// # 参数
///
/// - `first_changed_plan`：新计划里**第一条可能与旧计划不同**的条目下标（= 第一个脏块的
///   计划起点）。它之前的计划条目已由调用方保证与旧计划逐字段相同。
/// - `suffix_new_start` / `suffix_old_start`：收敛点（新/旧计划下标）。`Some` 时
///   `new[suffix_new_start..] == old[suffix_old_start..]` 逐字段相同，页可复用；
///   `None` 表示一路重画到文末（没有收敛）。
///
/// # 返回
///
/// `None` = 参数自相矛盾（起点不在页边界、旧产物形状不对等）——调用方必须回退**全量**
/// 落页（`materialize_shared`），不得静默丢内容。这是"缓存失败回退全量"的唯一入口。
#[allow(clippy::too_many_arguments)] // 增量落页的全部输入（新旧产物/收敛点/脚注上下文）
pub(crate) fn materialize_incremental(
    items: &[BuiltItem],
    plan: &[Placement],
    grid: Grid,
    old: MaterializedPages,
    first_changed_plan: usize,
    suffix_new_start: Option<usize>,
    suffix_old_start: Option<usize>,
    block_refs: &[Vec<RefSite>],
    notes: &NoteSection,
) -> Option<MaterializedPages> {
    // T-016：含脚注的文档在缓存层一律升级全量（`layout_cache.rs` 的升级判据），
    // 增量落页不处理注区块/上标行；真走到这里就是缓存判据漏了，回退全量而不是静默丢注。
    let _ = block_refs;
    if !notes.notes.is_empty() {
        return None;
    }
    // R-43②：图在落页阶段要写回 `PageItem::Image`（与全量落页同一个查表，
    // 见 `materialize_copied` 的 `figures` 参数）——缓存层 R-41③ 起已接线资源表，
    // 图盒就在 `items` 里，不再回退全量。
    let MaterializedPages {
        pages: mut old_pages,
        page_starts: mut old_starts,
        page_glyphs: mut old_glyphs,
        glyph_count: _,
        rebuilt_pages: _,
    } = old;
    if old_pages.is_empty()
        || old_pages.len() != old_starts.len()
        || old_pages.len() != old_glyphs.len()
        || old_starts.first().copied() != Some(0)
        || first_changed_plan > plan.len()
    {
        return None;
    }
    let a = page_index_of(
        &old_starts,
        first_changed_plan.min(plan.len().saturating_sub(1)),
    );
    let rebuild_from = *old_starts.get(a)?;
    if rebuild_from > first_changed_plan {
        return None; // 理论不可达：a 是包含 first_changed_plan 的页
    }
    // 收敛点：找到旧页起点（必须是页边界）→ 映射到新计划下标，验证它也确实是页边界。
    let mut rebuild_to = plan.len();
    let mut reuse_page: Option<usize> = None;
    match (suffix_new_start, suffix_old_start) {
        (Some(new_start), Some(old_start)) if new_start < plan.len() => {
            // 页面边界在旧页起点集合里：从 `old_start` 起找第一个能对齐的旧页起点。
            let mut found = None;
            for (page_index, &old_page_start) in old_starts.iter().enumerate().skip(1) {
                if old_page_start < old_start {
                    continue;
                }
                let new_page_start = new_start.checked_add(old_page_start - old_start)?;
                if new_page_start > plan.len() {
                    break;
                }
                if new_page_start == plan.len() {
                    // 收敛点之后没有页（旧页起点 == 旧计划长度不可能，防御），重画到文末
                    break;
                }
                if plan.get(new_page_start).map(|p| p.page_break) == Some(true) {
                    found = Some((new_page_start, page_index));
                    break;
                }
            }
            if let Some((new_page_start, page_index)) = found {
                rebuild_to = new_page_start;
                reuse_page = Some(page_index);
            }
        }
        (Some(new_start), Some(_old_start)) if new_start >= plan.len() => {
            // 收敛在文末：重画到文末即可
            rebuild_to = plan.len();
        }
        _ => {}
    }
    if a > 0 && plan.get(rebuild_from).map(|p| p.page_break) != Some(true) {
        return None; // 起点不在页边界（与整页复用的前提冲突）→ 全量兜底
    }
    if rebuild_from >= rebuild_to {
        return None;
    }
    // R-43②：图组原子性前置校验——重画区间不得把任何图组切开。区间两端都是页边界，
    // 图组又永远整体落在同一页，所以正常情况恒成立；但"正常情况"不是正确性证明，
    // 逐组核对失败就回退全量（正确性优先，不做近似）。
    if !figure_groups_inside_range(items, plan, rebuild_from..rebuild_to) {
        return None;
    }
    // 行号 == 计划下标（一行一条计划），所以"从计划下标 k 开始"= 跳过前 k 行。
    let mut lines = flat_line_refs(items)
        .into_iter()
        .skip(rebuild_from)
        .cloned();
    let headers = table_headers(items);
    let texts = block_texts(items);
    // R-43②：图 → `PageItem::Image` 的落页查表（与 `materialize_shared` 同一个
    // `figure_entries`）；重画区间内每遇到图组首片段就写回图。
    let figures = figure_entries(items);
    let rebuilt = materialize_copied(
        || lines.next(),
        plan,
        rebuild_from..rebuild_to,
        grid,
        &headers,
        &texts,
        &figures,
    );
    if rebuilt.pages.is_empty() {
        return None;
    }
    // R-43②：重画区间内新落的页数（含图页；复用页由下面的拼接补上，不计入）。
    let rebuilt_pages = rebuilt.pages.len();
    // 拼接：旧前缀页 + 重画页 + 旧后缀页（页边界已对齐）。
    let suffix_pages = match reuse_page {
        Some(reuse) => old_pages.split_off(reuse),
        None => Vec::new(),
    };
    let suffix_starts = match reuse_page {
        Some(reuse) => old_starts.split_off(reuse),
        None => Vec::new(),
    };
    let suffix_glyphs = match reuse_page {
        Some(reuse) => old_glyphs.split_off(reuse),
        None => Vec::new(),
    };
    let _dropped = old_pages.split_off(a);
    let _dropped_starts = old_starts.split_off(a);
    let _dropped_glyphs = old_glyphs.split_off(a);
    let shift = match (reuse_page, suffix_starts.first()) {
        (Some(_), Some(&first_start)) => rebuild_to.checked_sub(first_start)?,
        _ => 0,
    };
    let mut pages = old_pages;
    let mut starts = old_starts;
    let mut glyphs = old_glyphs;
    pages.extend(rebuilt.pages);
    starts.extend(rebuilt.page_starts);
    glyphs.extend(rebuilt.page_glyphs);
    pages.extend(suffix_pages);
    starts.extend(
        suffix_starts
            .into_iter()
            .map(|start| start.saturating_add(shift)),
    );
    glyphs.extend(suffix_glyphs);
    if pages.len() != starts.len() || pages.len() != glyphs.len() {
        return None;
    }
    Some(MaterializedPages {
        glyph_count: glyphs.iter().copied().sum(),
        pages,
        page_starts: starts,
        page_glyphs: glyphs,
        rebuilt_pages,
    })
}

/// R-43②：图组**原子性**校验——重建区间 `[range.start, range.end)` 不能把任何一个
/// 图组（图 + 它的题注行）切开。
///
/// # 为什么需要它
///
/// 增量落页只重画"页边界 → 页边界"这一段计划，而图组由 [`plan_figure`] 保证：
/// 题注行在计划里**连续**、`fragment` 恒 0、整组放不下就整组下移——即整组落在同一页。
/// 于是重画区间若从页边界开始、到页边界结束，就只可能"整组在区间内"或"整组在区间外"。
/// 但这是**构造性论证**；本函数把它变成逐组核对的**前置条件**：发现切开（或同一图组的
/// 计划条目不相邻 = 计划自相矛盾）就返回 `false`，调用方回退全量落页。
///
/// 返回 `false` 的两种情形（都只在缓存记账自相矛盾时出现，正常路径不可达）：
/// 1. 某个图组的计划条目被区间边界切开（图的 rect 会落在重画区外 → 静默丢图/错位）；
/// 2. 同一题注块 id 的计划条目不连续（无法从区间归属证明组完整）。
fn figure_groups_inside_range(
    items: &[BuiltItem],
    plan: &[Placement],
    range: core::ops::Range<usize>,
) -> bool {
    let figure_ids: Vec<BlockId> = items
        .iter()
        .filter_map(|item| match item {
            BuiltItem::Figure(fig) => Some(fig.caption.id),
            _ => None,
        })
        .collect();
    if figure_ids.is_empty() {
        return true; // 无图文档：零开销、行为与 R-43② 之前相同
    }
    // 每个图组在计划里的 `[首条, 末条]` 下标（`None` = 该组不在计划里：自相矛盾）。
    let mut spans: Vec<Option<(usize, usize)>> = vec![None; figure_ids.len()];
    for (index, placement) in plan.iter().enumerate() {
        let Some(group) = figure_ids.iter().position(|id| *id == placement.id) else {
            continue;
        };
        match &mut spans[group] {
            None => spans[group] = Some((index, index)),
            Some((_, last)) => {
                if index != last.saturating_add(1) {
                    return false; // 同一图组的计划条目被别的块隔开：不能证明安全
                }
                *last = index;
            }
        }
    }
    for span in spans {
        let Some((first, last)) = span else {
            return false; // 有图盒却一条计划都没有：记账不自洽
        };
        let starts_inside = first >= range.start;
        let ends_inside = last < range.end;
        let fully_inside = starts_inside && ends_inside;
        let fully_outside = last < range.start || first >= range.end;
        if !fully_inside && !fully_outside {
            return false; // 被重建区间切开 → 回退全量
        }
    }
    true
}

/// R-43②：**图目录（`FigureList`）增量安全判据**——图题注块落在的**页**在旧/新计划里
/// 是否变了。
///
/// # 为什么图目录文档需要这条判据
///
/// 图目录每条的页码标签 = 该图题注块所在页（`layout.rs::flows_styled_once` 的两 pass
/// 不动点反查）。缓存增量只重排脏块、**不重建**图目录生成块，所以：
/// - 图题注块落页没变 → 页码标签没变 → 图目录块可以原样复用（增量安全）；
/// - 图题注块换页了 → 标签过期 → 必须升级全量（重跑两 pass 不动点）。
///
/// 这是"页局部可证"的精确判据：它替代了"含 `FigureList` 就一律全量"的粗粒度保守
/// 回退（那会让 b1 全书这类**带图目录**文档的每次击键都全量重排，`rebuilt_blocks`
/// 从 1 退化到 823——`tests/incremental_relayout.rs` 的预算判据钉着这个数字）。
///
/// # 返回
///
/// `true` = 有图题注块换页（或在新计划里找不到它的题注行 = 记账不自洽）→ 调用方
/// 升级全量。无图文档恒 `false`（零额外行为）。
pub(crate) fn figure_pages_changed(
    items: &[BuiltItem],
    old_plan: &[Placement],
    new_plan: &[Placement],
    old_page_starts: &[usize],
) -> bool {
    let caption_ids: Vec<BlockId> = items
        .iter()
        .filter_map(|item| match item {
            BuiltItem::Figure(fig) => Some(fig.caption.id),
            _ => None,
        })
        .collect();
    if caption_ids.is_empty() {
        return false; // 无图文档：与 R-43② 之前的行为逐字段相同
    }
    debug_assert!(
        !old_page_starts.is_empty(),
        "旧结果至少有页（缓存首次全量保证）"
    );
    for caption in caption_ids {
        let old_index = old_plan.iter().position(|p| p.id == caption);
        let new_index = new_plan.iter().position(|p| p.id == caption);
        let (Some(old_index), Some(new_index)) = (old_index, new_index) else {
            return true; // 题注行在某一侧计划里消失了：不能证明标签仍正确
        };
        // 旧页：页起点表里最后一个 ≤ 该计划下标的页。
        let old_page = old_page_starts
            .partition_point(|&start| start <= old_index)
            .saturating_sub(1);
        // 新页：计划里该条目之前出现过几个换页标记 = 页下标（页 0 没有换页标记）。
        let new_page = new_plan[..new_index]
            .iter()
            .filter(|placement| placement.page_break)
            .count();
        if old_page != new_page {
            return true;
        }
    }
    false
}

/// `starts`（严格递增、首项 0）里包含 `index` 的页下标。
fn page_index_of(starts: &[usize], index: usize) -> usize {
    starts
        .partition_point(|&start| start <= index)
        .saturating_sub(1)
}

/// 一个正在收集的跨页片段（阶段 B 中间结构）。
struct Fragment {
    /// 稳定 id
    id: BlockId,
    /// 类型
    kind: BlockKind,
    /// 片段号
    fragment: u16,
    /// 片段顶（= 片段首行的行框顶，页内绝对坐标；语义见 [`Block::top`]）
    top: Length,
    /// 该块字号的 hhea ascent（页面块的纵向度量来源，T-E1）
    ascent: Length,
    /// 该块字号的 hhea descent（正数；同上）
    descent: Length,
    /// 该块的行距（同上）
    pitch: Length,
    /// **块文本**（T-073 / ADR-0024）：从 pass 1 的 `BuiltBlock::text` 查表得来，
    /// 同一块的所有跨页片段各带完整块文本（PDF 书签标题/文本层对齐按块 id 用）。
    text: String,
    /// 已收进来的行
    lines: Vec<Line>,
}

/// 把正在收集的片段收进页（空片段不落到页上）。
fn close_fragment(page: &mut Page, frag: &mut Option<Fragment>) {
    if let Some(f) = frag.take() {
        if !f.lines.is_empty() {
            page.blocks.push(Block {
                id: f.id,
                fragment: f.fragment,
                kind: f.kind,
                text: f.text,
                lines: f.lines,
                top: f.top,
                ascent: f.ascent,
                descent: f.descent,
                pitch: f.pitch,
            });
        }
    }
}

/// 往页的**非行内容通道**追加一条三线表框线（T-020 / D-20 第 15 条）。
///
/// 线的横向范围由渲染器按版心宽决定（`PageItem::Rule` 只有 `top`/`thickness`），
/// 所以这里只给页内绝对 y 与统一线宽 [`TABLE_RULE_THICKNESS`]。线宽占高已在规划阶段
/// 计进 `PageCursor::used`（见 `Placement::rules`），这里只产 `PageItem`。
fn push_table_rule(page: &mut Page, top: Length) {
    page.items.push(PageItem::Rule {
        top,
        thickness: TABLE_RULE_THICKNESS,
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// `Footprint` 实现（engine-capability-spec §6.2）：pass 2 看每个盒的**唯一**窗口。
//
// 本轮主循环只走行盒的零行为路径，`split_at`/`split_allowed`/`head`/`tail`/
// `page_items` 还没有调用点——它们由 T-009（分页重写：撤回额度 + 硬切）与
// T-014/T-015（定高盒/表盒落地）接线。实现按 spec §6.2 的数值定义写好，
// 现在挂 `#[allow(dead_code)]` 是**显式分工**，不是漏接线。
// ─────────────────────────────────────────────────────────────────────────────

impl Footprint for BuiltBlock {
    fn height(&self) -> Length {
        // spec §6.2 表：`(n-1) * metrics.pitch + metrics.ascent + metrics.descent`
        let n = self.break_to_line.total_lines();
        if n == 0 {
            return Length::ZERO;
        }
        let lead = Length::from_milli(
            (n.saturating_sub(1) as i32).saturating_mul(self.metrics.pitch.milli()),
        );
        self.metrics.ascent + self.metrics.descent + lead
    }

    fn first_baseline_offset(&self) -> Option<Length> {
        let m = self.metrics;
        // 与 `first_baseline(0, …)` 同源（spec §6.2 表：`metrics.ascent + (pitch−a−d)/2`）
        Some(first_baseline(Length::ZERO, m.pitch, m.ascent, m.descent))
    }

    fn units(&self) -> usize {
        self.break_to_line.total_lines()
    }

    fn split_at(&self, avail: Length, grid: Grid) -> Option<usize> {
        // 与 `lines_per_page` 同一条行底判据：能放进 `avail` 的行数。
        let units = self.units();
        let m = self.metrics;
        let mut placed = 0usize;
        let mut cursor = Length::ZERO;
        while placed < units {
            let baseline = grid.snap_up(first_baseline(cursor, m.pitch, m.ascent, m.descent));
            if baseline + m.descent > avail {
                break;
            }
            cursor = baseline + m.descent;
            placed += 1;
        }
        Some(placed)
    }

    fn split_allowed(&self, at: usize) -> bool {
        page::para_split_allowed(self.units(), at, WIDOW_LINES, ORPHAN_LINES)
    }

    fn head(&self, k: usize) -> BuiltItem {
        // 行已经断好：切出的盒子只需重建"断点↔行号"的恒等映射（没有零高度断点）。
        // 段前/段后距暂时随两侧一起复制；split 的段距归属由 T-009 的分页重写定。
        let k = k.min(self.units());
        let mut head = self.clone();
        head.lines = self
            .lines
            .get(..k)
            .map(<[Line]>::to_vec)
            .unwrap_or_default();
        head.break_to_line = BreakToLine::identity(k);
        BuiltItem::Lines(head)
    }

    fn tail(&self, k: usize) -> Option<BuiltItem> {
        let units = self.units();
        if k >= units {
            return None;
        }
        let mut tail = self.clone();
        tail.lines = self
            .lines
            .get(k..)
            .map(<[Line]>::to_vec)
            .unwrap_or_default();
        tail.break_to_line = BreakToLine::identity(units - k);
        Some(BuiltItem::Lines(tail))
    }

    fn page_items(&self, _top: Length) -> Vec<PageItem> {
        // 行盒经 `Block` 落地（spec §6.2：行盒 → 无）
        Vec::new()
    }
}

impl Footprint for FixedBox {
    fn height(&self) -> Length {
        self.height
    }

    fn first_baseline_offset(&self) -> Option<Length> {
        None // 定高盒没有文本基线：pass 2 不贴网格
    }

    fn units(&self) -> usize {
        1 // 原子盒
    }

    fn split_at(&self, _avail: Length, _grid: Grid) -> Option<usize> {
        None // 原子盒：不可切
    }

    fn split_allowed(&self, _at: usize) -> bool {
        false
    }

    fn head(&self, k: usize) -> BuiltItem {
        debug_assert!(k >= self.units(), "原子盒 head 只能取整个盒子");
        BuiltItem::Fixed(self.clone())
    }

    fn tail(&self, k: usize) -> Option<BuiltItem> {
        if k >= self.units() {
            None
        } else {
            Some(BuiltItem::Fixed(self.clone()))
        }
    }

    fn page_items(&self, top: Length) -> Vec<PageItem> {
        match &self.payload {
            FixedPayload::Empty => Vec::new(),
            FixedPayload::Rule { thickness } => vec![PageItem::Rule {
                top,
                thickness: *thickness,
            }],
        }
    }
}

impl Footprint for TableBox {
    fn height(&self) -> Length {
        // spec §6.2 表：Σ rows[i].height + rules_total。`TableBox` 还没有框线厚度字段
        // （框线画法属 T-015），`rules_total` 取 0——这是本轮**已知**的最小形状缺口。
        self.rows
            .iter()
            .fold(Length::ZERO, |acc, row| acc + row.height)
    }

    fn first_baseline_offset(&self) -> Option<Length> {
        None // 表盒的基线由行盒内容决定（T-015），盒级没有文本基线
    }

    fn units(&self) -> usize {
        self.rows.len()
    }

    fn split_at(&self, avail: Length, _grid: Grid) -> Option<usize> {
        // 能完整放进 `avail` 的表行数（行高由行盒给出，不贴网格）。
        let mut used = Length::ZERO;
        let mut k = 0usize;
        for row in &self.rows {
            let next = used + row.height;
            if next > avail {
                break;
            }
            used = next;
            k += 1;
        }
        Some(k)
    }

    fn split_allowed(&self, at: usize) -> bool {
        page::table_split_allowed(self.units(), at, TABLE_MIN_SIDE)
    }

    fn head(&self, k: usize) -> BuiltItem {
        let k = k.min(self.units());
        let mut head = self.clone();
        head.rows = self
            .rows
            .get(..k)
            .map(<[super::TableRowBox]>::to_vec)
            .unwrap_or_default();
        // 首片只能带"确实落在片内"的表头行；续片的 `header_rows` 保留原值供重印。
        head.header_rows = head.header_rows.min(k as u16);
        BuiltItem::Table(head)
    }

    fn tail(&self, k: usize) -> Option<BuiltItem> {
        let units = self.units();
        if k >= units {
            return None;
        }
        let mut tail = self.clone();
        tail.rows = self
            .rows
            .get(k..)
            .map(<[super::TableRowBox]>::to_vec)
            .unwrap_or_default();
        Some(BuiltItem::Table(tail))
    }

    fn page_items(&self, top: Length) -> Vec<PageItem> {
        if self.rows.is_empty() {
            return Vec::new();
        }
        // 最小实现：一个表盒落成一片（跨页切片由 T-015 的 `stack_items` 接）
        vec![PageItem::TableSlice(TableSlice {
            id: self.id,
            fragment: 0,
            top,
            height: self.height(),
            rows: 0..self.rows.len(),
            repeat_header: false,
            first: true,
            last: true,
        })]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::build::build_blocks;
    use crate::layout::{paragraphs_from_text, TableRowBox};
    use skrifa::FontRef;

    fn font_bytes() -> Vec<u8> {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        std::fs::read(p).unwrap_or_default()
    }

    /// 样张 → pass 1 的和类型盒子（字体缺失时返回 `None`，CI 无字体时跳过）。
    fn built_sample() -> Option<(Vec<BuiltItem>, Grid)> {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return None;
        }
        let font = FontRef::new(&bytes).ok()?;
        let setup = PageSetup::a4_default();
        let paras = paragraphs_from_text(include_str!("../../../../docs/sample/lesson-3p.txt"));
        let built = build_blocks(&paras, &[], &font, &setup, 0);
        Some((built.items, built.grid))
    }

    /// **新旧入口逐字段相同**：`stack_blocks(Vec<BuiltBlock>)` 与
    /// `stack_items(Vec<BuiltItem>)` 必须返回完全一样的 `(pages, glyph_count)`，
    /// 且所有页的 `items` 为空（I2 的结构性前提）。
    #[test]
    fn test_stack_blocks_forwards_to_stack_items() {
        let Some((items, grid)) = built_sample() else {
            return;
        };
        let setup = PageSetup::a4_default();
        let blocks: Vec<BuiltBlock> = items
            .iter()
            .map(|it| match it {
                BuiltItem::Lines(b) => b.clone(),
                _ => unreachable!("旧入口只产行盒"),
            })
            .collect();
        let (pages_old, glyphs_old) = stack_blocks(blocks, &setup, grid).expect("旧入口分页");
        let refs: Vec<Vec<RefSite>> = items.iter().map(|_| Vec::new()).collect();
        let (pages_new, glyphs_new) =
            stack_items(items, refs, &setup, grid, &NoteSection::default()).expect("新入口分页");
        assert_eq!(
            pages_old, pages_new,
            "stack_blocks 必须精确转调 stack_items（页/块/行/字形逐字段相同）"
        );
        assert_eq!(glyphs_old, glyphs_new, "两条入口的字形记账必须相同");
        // 反空转 + 通道前提：页数/字形数钉死（`paragraphs_from_text` 语料：19 块），items 全空。
        assert_eq!((pages_new.len(), glyphs_new), (3, 4843));
        assert!(
            pages_new.iter().all(|p| p.items.is_empty()),
            "Page.items 必须为空（本轮零行为变化）"
        );
    }

    /// spec §6.2 的 `Footprint` 数值契约（定高盒/表盒/行盒三类实现的自检）。
    ///
    /// 这些方法的分页调用点属 T-009/T-015，本轮先钉住"占多高"的定义，
    /// 防止接线时才发现 `height()`/`units()` 与 spec 表不一致。
    #[test]
    fn test_footprint_channel_contract() {
        // 定高盒：height 直给、无基线、原子（不可切）
        let fixed = FixedBox {
            id: BlockId(1),
            kind: BlockKind::Paragraph,
            height: Length::from_milli(500),
            payload: FixedPayload::Rule {
                thickness: Length::from_milli(500),
            },
        };
        assert_eq!(fixed.height(), Length::from_milli(500));
        assert_eq!(fixed.first_baseline_offset(), None);
        assert_eq!(fixed.units(), 1);
        assert!(fixed
            .split_at(
                Length::from_milli(10_000),
                Grid::new(Length::from_milli(1), Length::ZERO)
            )
            .is_none());
        assert!(!fixed.split_allowed(0));
        assert!(fixed.tail(0).is_some());
        assert!(fixed.tail(1).is_none());
        // 落进页的形态：Rule 必须变成一条 PageItem::Rule（坐标 = 传入的页内 top）
        assert_eq!(
            fixed.page_items(Length::from_milli(300)),
            vec![PageItem::Rule {
                top: Length::from_milli(300),
                thickness: Length::from_milli(500),
            }]
        );

        // 表盒：units = 行数、height = Σ 行高、无基线；4 行表在 min_side=2 下只允许 at=2
        let table = TableBox {
            id: BlockId(2),
            rows: (0..4)
                .map(|_| TableRowBox {
                    cells: Vec::new(),
                    height: Length::from_milli(100),
                })
                .collect(),
            widths: vec![Length::from_milli(1000)],
            header_rows: 1,
        };
        assert_eq!(table.height(), Length::from_milli(400));
        assert_eq!(table.units(), 4);
        assert_eq!(table.first_baseline_offset(), None);
        assert!(table.split_allowed(2));
        assert!(!table.split_allowed(0));
        assert!(!table.split_allowed(4));
        // 落进页的形态：一整片覆盖全部行（跨页切片由 T-015 接管）
        match table.page_items(Length::from_milli(0)).as_slice() {
            [PageItem::TableSlice(slice)] => {
                assert_eq!(slice.rows, 0..4);
                assert_eq!(slice.height, Length::from_milli(400));
            }
            other => panic!("表盒应落成恰好一片 TableSlice，实际 {other:?}"),
        }
    }
}
