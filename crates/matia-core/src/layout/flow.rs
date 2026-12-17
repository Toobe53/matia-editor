// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! pass 管线内部类型：分页游标 / 回滚快照 / 撤回额度、pass 1 的和类型盒子与 `Footprint` 扩展点。
//!
//! 这些类型是 `layout/build.rs` 与 `layout/stack.rs` 之间的共享词汇；本文件只放定义，
//! 不含任何排版决策。纯移动自 `layout/mod.rs`（R-53① 第二步），零行为变化。
#![deny(missing_docs)]

use std::sync::Arc;

use crate::doc::resources::VectorResource;
use crate::geom::Length;
use crate::page::Grid;

use super::{BlockId, BlockKind, GlyphBox, PageItem};

/// 一页的占用状态（P3，`engine-capability-spec.md` §2.3）：pass 2 的**唯一分页依据**。
///
/// T-008 做的是**零行为**的记账替换：把 `layout/stack.rs` 原有的三处内联观察
/// （`cursor_y` / `page_has_block` / `frag_lines`）收进本结构，逐行等价、产物逐字节不变。
/// E-6 的修正（换页把 `frag_lines` 归零、`overflows` 只用 `has_content` 判据）属于
/// T-009，本轮**有意不做**——那会改变行为，破坏 I2。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageCursor {
    /// 已占用高度：从版心顶到最后一个占位物底边（含段后距），= 旧 `cursor_y`
    pub(crate) used: Length,
    /// 页上是否已有内容（旧 `page_has_block` 的等价观察）。
    ///
    /// 本轮由"行落进页"置真（[`PageCursor::place_line`]），与原实现"块末置真"在
    /// `frag_lines == 0` 的所有可达状态上等价（见 `layout/stack.rs` 的 `page_empty`）。
    pub(crate) has_content: bool,
    /// 本片段已收进本页的行数（旧 `frag_lines`）。
    ///
    /// **换页时不归零**：旧实现的 `frag_lines` 也没有归零（E-6 的一部分），本轮是
    /// 零行为改造，归零属 T-009 的结构修复。
    pub(crate) frag_lines: usize,
    /// 本块跨页片段号（与 `Block::fragment` 同源；旧 `fragment`）
    pub(crate) fragment: u16,
}

impl PageCursor {
    /// 初始游标：版心顶、空页、片段号 0、零行。
    pub(crate) fn new() -> Self {
        Self {
            used: Length::ZERO,
            has_content: false,
            frag_lines: 0,
            fragment: 0,
        }
    }

    /// 换页：游标回到版心顶、页变空、片段号 +1。
    ///
    /// T-009 起**同时**清 `frag_lines`（E-6 的结构修复，§2.3 规则 3）：
    /// 换页后"本片段已收进本页的行数"必须归零，否则 `frag_lines > 0` 的残值会让
    /// 空页看起来"有内容"——那正是 TD-23 里 `page_empty` 双条件的第二半。
    ///
    /// 行为等价性：`frag_lines` 的唯一用途是（a）孤寡行回退时 `min(bi-at, frag_lines)`
    /// 的防御与（b）块末"本页是否还有本块的行"。换页归零后（a）的 `min` 仍不约束
    /// （`at >= frag_start` 保证 `bi-at <= 本页片段行数`），（b）在块收口时本块必有
    /// 落页行——所以对合法文档逐行等价，由 `tests/two_pass_identity.rs` 与样张 sha 兜底。
    ///
    /// 注意：这里**不**处理 `RetreatBudget`。§2.5 字面写的是"`open_page()` 清空额度"，
    /// 但撤回本身就会调用本方法换页，字面照做等于"每次撤回后重新获得额度"，
    /// E-6 的 3 行块/2 行容量会无限退到闸 2，额度形同虚设。实际语义见
    /// [`RetreatBudget`] 的文档：额度在**块**级累计，由 `plan_placements` 在
    /// "正常换页（非撤回引起）"时显式 `reset()`（批准过的偏离，见 T-009 报告）。
    pub(crate) fn open_page(&mut self) {
        self.used = Length::ZERO;
        self.has_content = false;
        self.frag_lines = 0;
        self.fragment += 1;
    }

    /// 开始一个新块：片段号与本片段行数归零（页面的 `used` / `has_content` 保留）。
    ///
    /// 与改前逐行等价的关键：原实现把 `fragment` / `frag_lines` 声明在**块循环内**，
    /// 每块从 0 起算；这里显式建模同一条语义。
    pub(crate) fn begin_block(&mut self) {
        self.fragment = 0;
        self.frag_lines = 0;
    }

    /// 记一行落进本页：占用到该行**行底**（基线 + descent）、页非空、片段行数 +1。
    pub(crate) fn place_line(&mut self, bottom: Length) {
        self.used = bottom;
        self.has_content = true;
        self.frag_lines += 1;
    }

    /// 记"本块收口"：段后距把游标推后（**不改** `has_content`/`frag_lines`）。
    pub(crate) fn advance_block_tail(&mut self, h: Length) {
        self.used += h;
    }

    /// 一个单位（行/表片/图/分隔线）放进本页后是否越出版心——**唯一分页判据**（§2.3）。
    ///
    /// `has_content == false` 时恒为假：空页必须能放下第一个单位（版心连一行都放不下
    /// 的输入由 `stack.rs` 的闸 1 在进循环前拒绝），这取代了旧 `page_empty` 的换页豁免。
    pub(crate) fn overflows(&self, item_bottom: Length, content_height: Length) -> bool {
        item_bottom > content_height && self.has_content
    }

    /// 本页是否已有**本块**的片段行（块收口时决定要不要加段后距）。
    pub(crate) fn has_fragment_lines(&self) -> bool {
        self.frag_lines > 0
    }

    /// 撤回 `n` 行：计划截断与片段记账必须**成对**做（§2.5 的"五项全还"里
    /// `plan.truncate` 与 `frag_lines` 是同一笔账的两半）。
    pub(crate) fn withdraw_lines(&mut self, n: usize) {
        debug_assert!(n <= self.frag_lines, "撤回的行数不能超过本页片段行数");
        self.frag_lines -= n;
    }
}

/// 一页（准确说是"当前片段"）的可回滚状态快照（`engine-capability-spec.md` §2.5，T-009）。
///
/// 快照必须包含**全部五项**，少还一项就是 TD-23 那种"半回滚"：
/// `plan` 截了、`frag_lines` 减了，但游标没退 → 下一轮把同样的行再放一遍 → 零进展。
///
/// 与 §2.5 签名的对应关系：T-008 把旧实现散落的 `cursor_y` 收进了 [`PageCursor::used`]，
/// 所以 `cursor_y` 与 `pc` 是**同一份状态的两个视图**；本结构仍显式保留
/// `cursor_y` 字段（§2.5 的快照字段集 + 后继 (b)"留本页"需要直接读它），
/// 恢复时由 `pc` 一并还回去，并在 `restore` 里断言两者同源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageMark {
    /// `cursor_y`：已占用高度（= 快照时刻的 `pc.used`）
    cursor_y: Length,
    /// 分页游标（`used` / `has_content` / `frag_lines` / `fragment`）
    pc: PageCursor,
    /// 本片段起点（块内行号）
    frag_start: usize,
    /// `plan.len()`：回滚时 truncate 回这个长度（不截的话被撤回的行会在下页重复落页）
    ///
    /// `pub(crate)`：`layout/stack.rs` 的硬切兜底要直接读它（拆分前同属 `layout` 模块，
    /// 私有字段对子模块可见；R-53① 拆出 `flow.rs` 后需要显式放宽到 crate 内）。
    pub(crate) plan_len: usize,
    /// 本块已排行数（块内行号）
    bi: usize,
}

impl PageMark {
    /// 在"行放不下、准备做分页决策"这一刻打快照。
    pub(crate) fn new(pc: &PageCursor, plan_len: usize, frag_start: usize, bi: usize) -> Self {
        Self {
            cursor_y: pc.used,
            pc: *pc,
            plan_len,
            frag_start,
            bi,
        }
    }

    /// **五项全还**：`plan.truncate(plan_len)`、`cursor_y`（经 `pc.used`）、`pc`、
    /// `frag_start`、`bi`。调用方在这之后才能施加"退到 `at`"这一步（见
    /// `layout/stack.rs::plan_placements`）。
    ///
    /// `P` 是计划项类型（pass 2 的 `Placement` 是 `stack.rs` 私有类型；本结构只关心
    /// `plan.len()`，不需要知道元素类型——这也让 `PageMark` 不必反向依赖 stack 的私有类型）。
    pub(crate) fn restore<P>(
        self,
        plan: &mut Vec<P>,
        pc: &mut PageCursor,
        frag_start: &mut usize,
        bi: &mut usize,
    ) {
        plan.truncate(self.plan_len);
        debug_assert_eq!(
            self.cursor_y, self.pc.used,
            "PageMark 的 cursor_y 必须与 pc.used 同源（T-008 已把两者收成一份状态）"
        );
        *pc = self.pc;
        *frag_start = self.frag_start;
        *bi = self.bi;
    }
}

/// 每块允许的**撤回**次数上限（跨页累计）——T-009 的结构终止保证，§2.5 的"撤回额度"。
///
/// 取值依据（写死常量的理由，模板规格未定前不开放配置）：
/// - **上界 1**：§2.5 原文"每个 (块, 页) 只允许撤回一次"的块级收紧版。E-6 的
///   3 行块 / 2 行容量正是"撤回不产生进展"的最小反例：撤回一次后新页状态与上一页
///   逐位相同（相同 `split_allowed` 裁决 + 相同容量），所以**第二次**撤回必然重复
///   第一次，数学上不可能带来进展。额度 1 已足够覆盖所有正常的一让步（孤行下推 /
///   寡行回拉各一次，且它们不会在同一块的同一片连续发生）。
/// - 取 1 而不是 0：正常文档确实需要"整块下推一页"（`widow_orphan_trigger` 的寡行
///   夹具、A4 样张的页边界），0 会把正常分页变成硬切。
/// - 取 1 而不是更大：再大的额度只会把病态输入多拖几页才硬切，不改变可终止性，
///   却扩大了"正常路径"与"硬切路径"的行为差。
///
/// 语义（**与 §2.5 字面的一处偏离，已批准**）：额度在**块**级跨页累计；
/// `open_page()` 不清空它（清空 = E-6 无限退，见 [`PageCursor::open_page`] 的文档），
/// 由 `plan_placements` 在**正常换页**（非撤回引起）时显式 [`RetreatBudget::reset`]。
pub(crate) const RETREAT_BUDGET_PER_BLOCK: usize = 1;

/// 撤回额度（§2.5）：本次排版里**当前块**还可以撤回几次。
///
/// 结构性终止判据：`plan_placements` 的每次循环要么让 `bi` 前进（落一行）、要么
/// 消耗一次额度撤回、要么正常换页（随后必然能落行）。额度为常量且撤回不增加可行状态，
/// 所以每个块的回退次数 ≤ [`RETREAT_BUDGET_PER_BLOCK`]，总循环步数 ≤
/// `O(总行数 + 换页次数)`，不可能退化成旧实现的 65536 轮。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct RetreatBudget {
    /// 已用次数（块级跨页累计）
    used: usize,
}

impl RetreatBudget {
    /// 新块：额度满格。
    pub(crate) fn new() -> Self {
        Self { used: 0 }
    }

    /// 正常换页（非撤回引起）：重新获得一次额度（§2.5 规则 1 的块级实现）。
    pub(crate) fn reset(&mut self) {
        self.used = 0;
    }

    /// 额度是否用尽。
    pub(crate) fn exhausted(&self) -> bool {
        self.used >= RETREAT_BUDGET_PER_BLOCK
    }

    /// 花一次额度；用尽时返回 `false`（调用方据此改走硬切兜底，**不再回退**）。
    pub(crate) fn try_spend(&mut self) -> bool {
        if self.exhausted() {
            false
        } else {
            self.used += 1;
            true
        }
    }
}

/// pass 1 的盒子：行盒 / 定高盒 / 表盒 / 浮动体（spec §6.1 的和类型）。
///
/// **构造路径**：文本/表格/目录流量都是行盒（[`BuiltItem::Lines`]），与改前逐字段相同
/// （`layout/build.rs::build_flows` 的 Text/Table/Toc 分支）；T-017 起 `Flow::Figure`
/// 构造 [`BuiltItem::Figure`]（图 + 题注的原子组）。`Fixed`/`Table`/`Float` 变体的
/// 构造点仍属 T-014 / T-015 的后续接线。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BuiltItem {
    /// 行盒（今天唯一的形态）
    Lines(crate::layout::build::BuiltBlock),
    /// 定高盒：**不产行**，只占 `height`
    Fixed(FixedBox),
    /// 表盒
    ///
    /// T-015 采用**行块策略**（一张表 = 一个多行行盒，一行 = 一个表行，见
    /// `layout/table.rs::to_built_block`），因此 pass 1 不构造本变体：`Flow::Table`
    /// 在 `build_flows_inner` 里直接转成 `BuiltItem::Lines`。变体本身保留为
    /// `PageItem::TableSlice` 通道的将来入口（合并单元格几何仍不构造；三线表框线
    /// 已改走 `PageItem::Rule`，见 T-020）。
    #[allow(dead_code)]
    Table(TableBox),
    /// 浮动体（**不进正文流**，由 pass 2 放到页边）
    Float(FloatBox),
    /// 图盒（T-017）：一张图 + 它的题注。**原子单位**——图与题注同页、不拆开。
    ///
    /// 图不产行（走 `PageItem::Image`），题注是行盒（走 `Page::blocks`，三渲染器
    /// 零改动就能画题注/进文本层）；两者作为**一个盒子**交给 pass 2，是为了让
    /// "整组放不下 → 一起下移到下一页"变成放置循环里的一次判据，而不是两次。
    Figure(FigureBox),
}

/// 定高盒（spec §6.1）：**不产行**，只占 `height`（Rule / PageBreak / 图 / 公式占位）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FixedBox {
    /// 稳定 id
    pub(crate) id: BlockId,
    /// 类型（渲染器据此决定画法）
    pub(crate) kind: BlockKind,
    /// 占高（**不含**盒外段距）
    pub(crate) height: Length,
    /// 视觉载荷
    pub(crate) payload: FixedPayload,
}

/// 定高盒的载荷（spec §6.1 的子集）。
///
/// `Image` / `Math` 变体依赖 `ResourceId` / `MathOp` 两个尚未存在的类型，分别归
/// T-017 / T-018 的定义范围；本轮先给"分隔线/空盒"两种，**通道形状不变**
/// （加变体是纯增量，旧变体一个不改）。
///
/// `#[allow(dead_code)]`：载荷由 T-014/T-017/T-018 的构造点产生，本轮只有通道
/// （`build_flows` 直通、`Footprint` 下落成 `PageItem`），是 spec §6.1 的显式分工。
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FixedPayload {
    /// Rule / PageBreak：无视觉载荷（`PageBreak` 的 `force_break` 由 T-014 加字段）
    Empty,
    /// 水平线：`thickness` 同时是占高（线本身按它画细线）
    Rule {
        /// 线宽
        thickness: Length,
    },
}

/// 浮动体（spec §6.1 的 `Flow::Float` 载荷）：不进正文流，由 pass 2 放到页边。
///
/// `page::float_area_ok` 已有面积判据；接线属 T-017。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FloatBox {
    /// 稳定 id
    pub(crate) id: BlockId,
    /// 尺寸 `(宽, 高)`
    pub(crate) size: (Length, Length),
    /// 视觉载荷
    pub(crate) payload: FixedPayload,
    /// 锚定块（浮动体跟随的正文块）
    pub(crate) anchor: BlockId,
}

/// 一张图在排版里的几何 + 像素（T-017）：像素尺寸、已解码 RGBA、页内绘制矩形。
///
/// 与公开的 [`PageImage`] 是**同构**的（后者是落页后的形态）；这里少一个 `top`
/// （顶由 pass 2 的放置决定），多一份"版心内水平居中"的 `left`（pass 1 按
/// `content_width` 算好，pass 2 只穿）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FigureImage {
    /// 已解码的图像或矢量几何。
    pub(crate) content: FigureContent,
    /// 页内绘制矩形左缘（版心坐标；水平居中）
    pub(crate) left: Length,
    /// 页内绘制宽（96dpi 定宽、超版心等比缩后的值）
    pub(crate) width: Length,
    /// 页内绘制高（与宽同比例的整数结果）
    pub(crate) height: Length,
}

/// 图盒共用的内容载荷，分页仅依赖尺寸。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FigureContent {
    /// PNG 像素。
    Raster {
        px_w: u32,
        px_h: u32,
        pixels: Arc<[u8]>,
    },
    /// 定点矢量。
    Vector(VectorResource),
}

/// 图盒（T-017）：图（不产行）+ 题注（行盒）+ 两者的固定间距。
///
/// 放置契约（`docs/dev/content-format-rules.md` §2 / D-20 第 14 条）：
/// - 图顶 = 组顶；题注块顶 = 图顶 + `image.height + gap`（题注在图**下方**）；
/// - `gap = 0.5 × 正文字号`（0.5 行间距）；
/// - 图 + 题注整组是一个**不可拆**单位：放不下就整体下移到下一页。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FigureBox {
    /// 图盒的稳定 id（用于诊断/调试；`PageItem::Image` 本身不带 id）
    pub(crate) id: BlockId,
    /// 图的几何 + 像素
    pub(crate) image: FigureImage,
    /// 题注行盒（9pt / 1.3×；`BlockId` 沿用题注节点的文本 id 空间）
    pub(crate) caption: crate::layout::build::BuiltBlock,
    /// 图与题注的间距（0.5 × 正文字号）
    pub(crate) gap: Length,
    /// 图顶 → 题注块顶的偏移（= `image.height + gap`）。
    ///
    /// pass 2 用它从"题注首行的 `Placement::top`"反算图顶（落页阶段的
    /// `PageItem::Image` 坐标）；单独存一份是为了让落页阶段不必重做加法口径。
    pub(crate) caption_top_offset: Length,
}

/// 表格的一行（spec §6.1）：行高 = max(该行单元格高)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableRowBox {
    /// 本行单元格（列数 == [`TableBox::widths`] 的长度；缺列补空单元格）
    pub(crate) cells: Vec<TableCellBox>,
    /// 行高 = max(单元格行高, 表格最小行高)
    pub(crate) height: Length,
}

/// 表格的一个单元格（T-015 v1）：**单行文本 + 已定位字形**。
///
/// v1 的明确范围：单元格不换行、不支持 `colspan`/`rowspan`（跨页表也不允许 rowspan，
/// 见 `engine-capability-spec.md` §1.3 的 TableCell 行），因此结构里没有 span 字段——
/// 那是后续任务的行为变更，不是遗漏。单元格内多段（行内样式）与嵌套表 M2 前不做。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableCellBox {
    /// 单元格左边缘（版心内绝对 x，1/1000pt）
    pub(crate) x: Length,
    /// 列宽（含右侧留白；`Σ width == setup.content_width()` 由列宽算法保证）
    pub(crate) width: Length,
    /// 单元格文本（单行；空单元格为空串）
    pub(crate) text: String,
    /// 已定位字形（x 已含单元格的 `x` 偏移；baseline 由 pass 2 统一覆写）
    pub(crate) glyphs: Vec<GlyphBox>,
}

/// 表盒（spec §6.1 / T-015）：行盒的二维数组 + 列宽 + 表头行数。
///
/// **v1 形状**：`caption`/`TableCaption`/`TableNote` 明确不做（范围外，见 T-015 任务书）。
/// 列宽算法在 [`table::column_widths`]，跨页切片在 [`stack`] 的分页循环里（行块策略）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableBox {
    /// 稳定 id
    pub(crate) id: BlockId,
    /// 表行
    pub(crate) rows: Vec<TableRowBox>,
    /// 每列宽（已按版心归一；`sum(widths) == setup.content_width()` 由 T-015 保证）
    pub(crate) widths: Vec<Length>,
    /// 表头行数（跨页重印用；v1 只有 0 或 1：≥2 行时第一行是表头）
    pub(crate) header_rows: u16,
}

/// pass 2 需要的**全部**盒信息（spec §6.2）：加任何新盒类型都必须实现它。
///
/// **这是唯一扩展点**：pass 2 只透过本 trait 看世界——"不产行"= `lines()` 不存在 +
/// [`Footprint::first_baseline_offset`] 返回 `None`，高度照常从 [`Footprint::height`] 拿。
///
/// 本轮 `stack_items` 只对行盒走到"逐行放置"的老路径（零行为），`split_at`/`head`/`tail`
/// 留给 T-009 的分页重写接线；实现真实但暂未被调用，见各 impl 的文档。
// 通道扩展点：impl 已按 spec §6.2 的数值定义写好，调用点是 T-009 的分页重写。
#[allow(dead_code)]
pub(crate) trait Footprint {
    /// 盒的总高：含盒内行距/边框/内边距，**不含**盒外间距（段后距另算）
    fn height(&self) -> Length;

    /// 盒顶 → 首基线。`None` = 该盒没有文本基线（定高盒/图/线），pass 2 **不贴网格**
    fn first_baseline_offset(&self) -> Option<Length>;

    /// 行数（行盒）/ 表行数（表盒）/ 1（定高盒）。孤寡行判据的 `total`
    fn units(&self) -> usize;

    /// 本页只剩 `avail` 时能切出几个单位。`None` = 原子盒（定高盒、图、公式）
    fn split_at(&self, avail: Length, grid: Grid) -> Option<usize>;

    /// 切分合法性闸门：行盒 → `para_split_allowed(units, at, 2, 2)`；
    /// 表盒 → `table_split_allowed(units, at, min_side)`；定高盒 → `false`
    fn split_allowed(&self, at: usize) -> bool;

    /// 切出**前** `k` 个单位的盒（不消耗原盒）。`k == units()` 时返回自身等价物
    fn head(&self, k: usize) -> BuiltItem;

    /// 切掉前 `k` 个单位后的**剩余**盒。`k == units()` 时返回 `None`
    fn tail(&self, k: usize) -> Option<BuiltItem>;

    /// 落进 `Page` 的形态（行盒 → 空，因为它经 `Block` 落地；表/定高 → `PageItem`）
    fn page_items(&self, top: Length) -> Vec<PageItem>;
}
