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

use super::build::{BreakToLine, BuiltBlock, KindMetrics};
use super::{
    first_baseline, Block, BlockId, BlockKind, BuiltItem, FixedBox, FixedPayload, Footprint, Line,
    Page, PageCursor, PageItem, PageSetup, TableBox, TableSlice,
};

// TD-01a：孤寡行阈值。模板规格未定，先写死 2/2——**不改 `PageSetup`**
//（那是契约文件，`test_contract_page_setup_fields` 钉着字段集）。
// 见 docs/tech-debt.md 的 TD-01 备注：规格落地后这两个数应来自模板。
/// 断点之后至少保留的行数（寡行）
const WIDOW_LINES: usize = 2;
/// 断点之前至少保留的行数（孤行）
const ORPHAN_LINES: usize = 2;
/// 表格切片两侧至少保留的行数（`page::table_split_allowed` 的 `min_side`）。
///
/// 与 TD-01 备注同口径：产品值未定，先写死 2。T-015 落表格时由模板规格接管。
// 调用点（`TableBox::split_allowed`）由 T-015 接线；本轮是通道实现。
#[allow(dead_code)]
const TABLE_MIN_SIDE: usize = 2;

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
    stack_items(
        blocks.into_iter().map(BuiltItem::Lines).collect(),
        setup,
        grid,
    )
}

/// 盒子（和类型）→ 页。返回 `(页, 字形总数)`。
///
/// **主入口**（spec §6.2）：接受 `Vec<BuiltItem>`，本轮只接线 "`Lines` → `Block`"
/// 的零行为路径；定高盒/表盒/浮动体的放置由 T-014/T-015/T-017 接线（它们会调用
/// [`Footprint`] 的 `height`/`units`/`split_at` 等，不再走本循环）。
///
/// 版心高度放不下一行时返回 [`Code::LayoutPageTooShort`]（MT-2002，TD-23）：
/// 这是**快速失败**，不是排版结果——继续走分页循环只会永远换页（见
/// [`plan_placements`] 的两道闸）。
pub(crate) fn stack_items(
    items: Vec<BuiltItem>,
    setup: &PageSetup,
    grid: Grid,
) -> Result<(Vec<Page>, usize)> {
    let plan = plan_placements(&items, setup, grid)?;
    // 不变量的闸门：计划里的行数必须等于 pass 1 产出的行数（一行不丢、一行不多）。
    debug_assert_eq!(
        plan.len(),
        items
            .iter()
            .map(|it| match it {
                BuiltItem::Lines(b) => b.break_to_line.total_lines(),
                // 非行盒本轮没有放置计划（`plan_placements` 已提前报错，走不到这里）
                _ => 0,
            })
            .sum::<usize>(),
        "pass 2 必须为每一行恰好安排一个位置"
    );
    Ok(materialize(items, plan, grid))
}

/// 一行在页上的位置计划（阶段 A 产物）。
struct Placement {
    /// 所属块的稳定 id
    id: BlockId,
    /// 所属块的类型（决定收进 `Block` 后渲染器怎么解释它）
    kind: BlockKind,
    /// 跨页片段号
    fragment: u16,
    /// 该行**行框顶**（页内绝对坐标）= 该行基线 − 该块字号的 hhea ascent。
    ///
    /// 每行各带自己的一份（不是"整片段同一个值"）：片段顶由片段的**首个留存行**
    /// 决定，孤寡行回退把片段前几行摘掉时，顶自然跟着走，不需要额外回滚逻辑。
    /// 语义与取值理由见 [`Block::top`]。
    top: Length,
    /// 该块字号的 hhea ascent（来自 pass 1 的 `KindMetrics`，本 pass 只是穿）
    ascent: Length,
    /// 该块字号的 hhea descent（正数；同上）
    descent: Length,
    /// 该块的行距（`line_pitch`；同上）
    pitch: Length,
    /// 该行基线（已贴网格）
    baseline: Length,
    /// 该行是新页的第一行
    page_break: bool,
}

/// 阶段 A：算出每一行的落点。**不动任何字形数据**。
///
/// # 为什么这个循环需要两道熔断（TD-23，2026-12-12 P0 死循环）
///
/// 换页分支里的"孤寡行回退"允许把 `bi` 一路退到片段起点，于是存在这样的状态：
/// 回退之后 `bi`/`frag_lines`/`cursor_y`/`page_has_block` 与上一轮**逐位相同**，
/// 只有 `fragment` 变了。下一轮必然把同样的行再放一遍、再撞同样的溢出、再退到同样的位置
/// ——**零进展的无限换页**。release 下 `fragment`（u16）静默回绕 → 进程挂死；
/// debug 下先 `attempt to add with overflow` panic（`fragment += 1`）。
///
/// 两道闸分别挡住两种"零进展"来源：
/// 1. **容量为 0**（[`lines_per_page`]）：版心高度连一行的行底都装不下。循环里
///    `page_empty` 的豁免会把这唯一一行硬放上去（那是为了不出空页），第二行必然溢出，
///    而回退只能退到 0 → 死循环。这里在**进循环前**就拒绝，一次都不进。
/// 2. **换页次数上限**：容量 ≥ 1 但仍退不到可接受断点时（典型：3 行段落、
///    版心只放得下 2 行、`para_split_allowed(3, at, 2, 2)` 对任意 `at` 都false），
///    同样零进展。合法的换页一定让 `bi` 前进（或紧接着放下一行），所以一个
///    `total` 行的块换页不会超过 `total + 1` 次；给到 `2·total + 2` 仍超限即证明卡死。
fn plan_placements(items: &[BuiltItem], setup: &PageSetup, grid: Grid) -> Result<Vec<Placement>> {
    let content_height = setup.content_height();
    let mut plan: Vec<Placement> = Vec::new();
    // 分页状态全部收进一个结构（旧实现是 `cursor_y` / `page_has_block` / `frag_lines` /
    // `fragment` 四个散落变量）。逻辑逐行等价，产物逐字节不变（I2）。
    let mut pc = PageCursor::new();
    let mut at_page_start = false; // 初始页已打开，第一行不算"换页"

    for item in items {
        // 本轮只接线行盒（零行为路径）；其他盒的放置属 T-014/T-015/T-017。
        // **不静默跳过**：那会丢内容。显式报错，接线时把这里换成 Footprint 驱动的主循环。
        let BuiltItem::Lines(b) = item else {
            return Err(MatiaError::new(
                Code::InternalInvariant,
                "定高盒/表盒/浮动体的分页尚未接线（T-014/T-015/T-017）",
            ));
        };
        // 原实现把 `fragment`/`frag_lines` 声明在块循环内（每块从 0 起算）；
        // 这里显式建模同一条语义，页级状态（`used`/`has_content`）跨块保留。
        pc.begin_block();
        let m = b.metrics;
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
        while bi < total {
            // **先判后放**：这一行放进来会超出版心时，先换页。
            // 判据用 T2 的"行底"（基线 + descent），不用行框顶 + 名义行高。
            let baseline = grid.snap_up(first_baseline(pc.used, m.pitch, m.ascent, m.descent));
            if baseline + m.descent > content_height && !pc.page_empty() {
                // ---- 闸 2：换页必须推进，否则证明零进展 → MT-2002 ----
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
                // 不满足阈值就把断点**前移**：撤回的行重新排到下一页；撤到一行不剩时，
                // 效果就是「整块推下页」——这正是孤行/寡行的标准处置。
                if !page::para_split_allowed(total, split, WIDOW_LINES, ORPHAN_LINES) {
                    // 断点**只能在本片段内前移**：片段之前的行早就落在前几页上了，
                    // 把它们一起回退会重复排版（实测：样张文本层少 107 字、保真 97.8%）。
                    let mut at = split;
                    while at > frag_start
                        && !page::para_split_allowed(total, at, WIDOW_LINES, ORPHAN_LINES)
                    {
                        at -= 1;
                    }
                    // 撤回的行不丢数据，只从"计划"里摘掉；换页后按原顺序重放。
                    // （旧实现是 `block.lines.pop()`：一行只被排一次，所以摘掉的行数
                    //   就等于 `bi - at`；`min` 只是防御。）
                    let back = (bi - at).min(pc.frag_lines);
                    plan.truncate(plan.len() - back);
                    pc.frag_lines -= back;
                    bi = at;
                }
                // 旧片段由阶段 B 收进旧页；新页是空的（游标回版心顶、片段号 +1）
                pc.open_page();
                at_page_start = true;
                frag_start = bi;
                // 回循环顶部：用新页的游标重新判本行
                continue;
            }
            debug_assert!(
                grid.is_on_grid(baseline),
                "基线必须落在网格 origin+k·pitch 上"
            );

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
            });
            at_page_start = false;
            // 落地 + 记账（一对动作）：占用到本行行底，片段行数 +1
            // 下一行的行顶 = 本行行底（行距的下半份在下次取首基线时补上）
            pc.place_line(baseline + m.descent);
            bi += 1;
        }
        if pc.frag_lines > 0 {
            // 片段在块末收进当前页（`place_line` 已把 `has_content` 置真）
            // 段后距 = 一整行行距（v3 的硬编码行为）+ `props.space_after`（v4，默认 0）
            pc.advance_block_tail(setup.line_height(m.size) + b.space_after);
        }
    }
    Ok(plan)
}

/// 一行在给定游标下的**行底**（基线 + descent）：分页判据与容量计算唯一口径。
fn line_bottom(cursor_y: Length, m: KindMetrics, grid: Grid) -> Length {
    grid.snap_up(first_baseline(cursor_y, m.pitch, m.ascent, m.descent)) + m.descent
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

/// 阶段 B：按计划把行搬进 `Page`，每行只搬一次（不 clone）。
///
/// 本轮 `items` 里只有行盒（`plan_placements` 已拒绝其他变体），所以这里把行盒的
/// 行序列按计划搬进 `Page::blocks`；`Page::items` 保持空（I2 的结构性前提）。
fn materialize(items: Vec<BuiltItem>, plan: Vec<Placement>, grid: Grid) -> (Vec<Page>, usize) {
    let mut pages: Vec<Page> = Vec::new();
    let mut current = Page {
        blocks: Vec::new(),
        grid,
        items: Vec::new(),
    };
    let mut glyph_count = 0usize;
    let mut frag: Option<Fragment> = None;
    // 计划与行严格同序（计划就是由行序列算出来的），所以直接顺序取行。
    // 非行盒在本轮没有放置计划（`plan_placements` 已提前报错），这里不会被消费。
    let mut lines = items.into_iter().flat_map(|item| match item {
        BuiltItem::Lines(b) => b.lines,
        BuiltItem::Fixed(_) | BuiltItem::Table(_) | BuiltItem::Float(_) => Vec::new(),
    });

    for p in plan {
        if p.page_break {
            close_fragment(&mut current, &mut frag);
            pages.push(current);
            current = Page {
                blocks: Vec::new(),
                grid,
                items: Vec::new(),
            };
        }
        let need_new = match &frag {
            Some(f) => f.id != p.id || f.fragment != p.fragment,
            None => true,
        };
        if need_new {
            close_fragment(&mut current, &mut frag);
            frag = Some(Fragment {
                id: p.id,
                kind: p.kind,
                fragment: p.fragment,
                // `p` 是落进本片段的**第一行**（孤寡行回退已把被撤的行从计划里摘掉），
                // 所以它的 `top` 天然就是片段顶，不会残留"被撤回那行"的顶。
                top: p.top,
                // 片段内所有行的度量同属一个块（计划里每一行都从同一个 `KindMetrics` 来），
                // 取首行的三份即可；片段分页不改变块字号/行距。
                ascent: p.ascent,
                descent: p.descent,
                pitch: p.pitch,
                lines: Vec::new(),
            });
        }
        let Some(mut line) = lines.next() else {
            debug_assert!(false, "pass 1 的行数少于 pass 2 的计划：不能丢内容");
            break;
        };
        // 基线是页级决定：字形与行两处都要写（渲染器读 `Line::baseline`，文本层读字形）
        for g in &mut line.glyphs {
            g.baseline = p.baseline;
        }
        line.baseline = p.baseline;
        glyph_count += line.glyphs.len();
        if let Some(f) = frag.as_mut() {
            f.lines.push(line);
        }
    }
    close_fragment(&mut current, &mut frag);
    debug_assert!(
        lines.next().is_none(),
        "pass 1 的行数多于 pass 2 的计划：不能多排内容"
    );

    if !current.blocks.is_empty() || !current.items.is_empty() || pages.is_empty() {
        pages.push(current);
    }
    (pages, glyph_count)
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
                lines: f.lines,
                top: f.top,
                ascent: f.ascent,
                descent: f.descent,
                pitch: f.pitch,
            });
        }
    }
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
        let (pages_new, glyphs_new) = stack_items(items, &setup, grid).expect("新入口分页");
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
            caption: None,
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
