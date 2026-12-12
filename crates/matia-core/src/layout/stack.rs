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

use super::build::{BuiltBlock, KindMetrics};
use super::{first_baseline, Block, BlockId, BlockKind, Line, Page, PageSetup};

// TD-01a：孤寡行阈值。模板规格未定，先写死 2/2——**不改 `PageSetup`**
//（那是契约文件，`test_contract_page_setup_fields` 钉着字段集）。
// 见 docs/tech-debt.md 的 TD-01 备注：规格落地后这两个数应来自模板。
/// 断点之后至少保留的行数（寡行）
const WIDOW_LINES: usize = 2;
/// 断点之前至少保留的行数（孤行）
const ORPHAN_LINES: usize = 2;

/// 盒子 → 页。返回 `(页, 字形总数)`。
///
/// 版心高度放不下一行时返回 [`Code::LayoutPageTooShort`]（MT-2002，TD-23）：
/// 这是**快速失败**，不是排版结果——继续走分页循环只会永远换页（见
/// [`plan_placements`] 的两道闸）。
pub(crate) fn stack_blocks(
    blocks: Vec<BuiltBlock>,
    setup: &PageSetup,
    grid: Grid,
) -> Result<(Vec<Page>, usize)> {
    let plan = plan_placements(&blocks, setup, grid)?;
    // 不变量的闸门：计划里的行数必须等于 pass 1 产出的行数（一行不丢、一行不多）。
    debug_assert_eq!(
        plan.len(),
        blocks.iter().map(|b| b.lines.len()).sum::<usize>(),
        "pass 2 必须为每一行恰好安排一个位置"
    );
    Ok(materialize(blocks, plan, grid))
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
fn plan_placements(blocks: &[BuiltBlock], setup: &PageSetup, grid: Grid) -> Result<Vec<Placement>> {
    let content_height = setup.content_height();
    let mut plan: Vec<Placement> = Vec::new();
    let mut cursor_y = Length::ZERO; // 距版心顶部
    let mut page_has_block = false; // 对应旧实现的 `current.blocks.is_empty()`
    let mut at_page_start = false; // 初始页已打开，第一行不算"换页"

    for b in blocks {
        let m = b.metrics;
        // 段前距（D-11 的 `props.space_before`；0 = v3 行为）。
        // 页首不叠加：换页后 `cursor_y == 0`，此时段前距会被版心顶部吃掉——
        // 这是书籍排版的标准做法（章首/页首不留白），也是"段前距不许把内容顶出页"的实现。
        // 加完再夹到 `>= 0`：负段距会与下面的分页熔断（游标必须单调前进）冲突，
        // `layout::style_for` 已把负值夹成 0，这里是第二道保险。
        if cursor_y > Length::ZERO {
            let bumped = cursor_y + b.space_before;
            cursor_y = if bumped.milli() > 0 {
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
        let mut fragment = 0u16;
        let mut frag_start = 0usize;
        let mut frag_lines = 0usize;
        let mut bi = 0usize;
        while bi < total {
            // **先判后放**：这一行放进来会超出版心时，先换页。
            // 判据用 T2 的"行底"（基线 + descent），不用行框顶 + 名义行高。
            let baseline = grid.snap_up(first_baseline(cursor_y, m.pitch, m.ascent, m.descent));
            let page_empty = !page_has_block && frag_lines == 0;
            if baseline + m.descent > content_height && !page_empty {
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
                    let back = (bi - at).min(frag_lines);
                    plan.truncate(plan.len() - back);
                    frag_lines -= back;
                    bi = at;
                }
                // 旧片段由阶段 B 收进旧页；新页是空的
                page_has_block = false;
                at_page_start = true;
                fragment += 1;
                frag_start = bi;
                cursor_y = Length::ZERO;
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
                fragment,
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
            frag_lines += 1;
            // 下一行的行顶 = 本行行底（行距的下半份在下次取首基线时补上）
            cursor_y = baseline + m.descent;
            bi += 1;
        }
        if frag_lines > 0 {
            page_has_block = true; // 片段在块末收进当前页
                                   // 段后距 = 一整行行距（v3 的硬编码行为）+ `props.space_after`（v4，默认 0）
            cursor_y += setup.line_height(m.size) + b.space_after;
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
fn materialize(blocks: Vec<BuiltBlock>, plan: Vec<Placement>, grid: Grid) -> (Vec<Page>, usize) {
    let mut pages: Vec<Page> = Vec::new();
    let mut current = Page {
        blocks: Vec::new(),
        grid,
    };
    let mut glyph_count = 0usize;
    let mut frag: Option<Fragment> = None;
    // 计划与行严格同序（计划就是由行序列算出来的），所以直接顺序取行。
    let mut lines = blocks.into_iter().flat_map(|b| b.lines);

    for p in plan {
        if p.page_break {
            close_fragment(&mut current, &mut frag);
            pages.push(current);
            current = Page {
                blocks: Vec::new(),
                grid,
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

    if !current.blocks.is_empty() || pages.is_empty() {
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
