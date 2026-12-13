// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! pass 1 —— block building（开发文档 §23）：文本 → 已断好行的盒子。
//!
//! 本 pass 是**唯一**接触字体的地方：度量、shaping、tokenize、KP 断行、行内定位
//! 全在这里做完。产物[`BuiltBlock`]只含"盒子级"信息（行 + 行内 x + 每类块的行度量），
//! **不含任何纵向定位**：`Line::baseline` 与 `Block::top` 留 0，由 pass 2
//! （[`super::stack::stack_blocks`]）决定。
//!
//! 这样表格/浮动体只需在 pass 2 加全局视野，不必碰断行（§23 的拆分理由）。
#![deny(missing_docs)]

use crate::geom::Length;
use crate::line::kp::{self, Item};
use crate::line::Token;
use crate::page::Grid;
use crate::shape::{ShapeFont, Shaper};
use skrifa::{FontRef, GlyphId};

use super::table;
use super::{
    first_baseline, line_pitch_at, style_from_kind, BlockId, BlockKind, BlockStyle, BuiltItem,
    FigureBox, FigureImage, FixedBox, FixedPayload, FloatBox, GlyphBox, Line, PageSetup, TableBox,
};

/// 一类块（标题/正文）的行度量。
///
/// pass 2 定位基线只靠这四项，**不再碰字体**——这是 §23 拆分后 pass 2
/// 能对表格/浮动体一视同仁的前提。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KindMetrics {
    /// 字号
    pub(crate) size: Length,
    /// hhea ascent（向上为正）
    pub(crate) ascent: Length,
    /// hhea descent（向下为正）
    pub(crate) descent: Length,
    /// 行距 = max(名义行距, ascent + descent)（STD-T16）
    pub(crate) pitch: Length,
}

// ─────────────────────────────────────────────────────────────────────────────
// 脚注（T-016）：pass 1 先把"注文怎么排"和"引用落在正文哪一行的哪个 x"算好，
// pass 2 只做纵向分页与页底落位（**不碰字体**，与 §23 的分工一致）。
// ─────────────────────────────────────────────────────────────────────────────

/// 一条脚注引用在正文块内的落点（T-016）。
///
/// pass 1 在正文行里为引用预留一个**定宽槽**（`Item::Penalty`，不可断），
/// 排完行后记下"第几行、行内 x"；pass 2 落页时在此处生成上标小字。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RefSite {
    /// 该引用所在的正文行（**块内行号**，0 起）
    pub(crate) line: usize,
    /// 引用槽在行内的 x（版心内坐标，1/1000pt）
    pub(crate) x: Length,
    /// 注文序号（= [`NoteSection::notes`] 下标；按文档顺序 1:1）
    pub(crate) note: usize,
}

/// 一条注文的排版结果（T-016）：注文是一个**左对齐**段落，可多行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NoteLayout {
    /// 行（字形 x 从 0 起；编号与版心左缘偏移在落页时补）
    pub(crate) lines: Vec<Line>,
    /// **注文源文本**（R-33）：`NoteSection` 收的是 `Footnote` 节点文本，这里原样
    /// 保存一份，供落页阶段构造页底注区块的 [`BuiltBlock::text`]（编号 + 注文）。
    ///
    /// 为什么不从 `lines` 反推：空白（KP 胶）不产字形、连字一个字形覆盖多个码点，
    /// 反推必丢（与 ADR-0024 §1.1 的 S-19 病根同源）。这里只多一份 `String`
    /// （注文总量级 = 每页几条 × 几十字），换文本层 100% 保真。
    pub(crate) text: String,
}

/// 上标引用的几何参数（T-060 裁决：字号 0.6× 正文字号、基线抬升 0.35× 正文字号）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RefStyle {
    /// 上标字号 = 正文字号 × 0.6
    pub(crate) size: Length,
    /// 基线抬升 = 正文字号 × 0.35（向上为正；落页时从正文行基线减掉）
    pub(crate) raise: Length,
    /// 正文行里为引用预留的槽宽 = 数字位宽 × 步进
    pub(crate) reserve: Length,
    /// 上标数字字形表（`0..=9`）：`(gid, 步进)`
    pub(crate) digits: [(GlyphId, Length); 10],
}

impl RefStyle {
    /// 空参数（没有脚注的文档：所有字段为 0）。
    fn empty() -> Self {
        Self {
            size: Length::ZERO,
            raise: Length::ZERO,
            reserve: Length::ZERO,
            digits: [(GlyphId::new(0), Length::ZERO); 10],
        }
    }
}

/// 一整篇文档的脚注排版数据（T-016）。
///
/// 由 pass 1 产出、pass 2 只读：pass 2 需要"每条注占多高"来做反向约束，
/// 需要"9pt 数字字形"来把每页编号写进注文行；两样都在这里。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NoteSection {
    /// 注文（按文档顺序；下标 = 注文序号）
    pub(crate) notes: Vec<NoteLayout>,
    /// 每条注的占高（= 行数 × 注文行距；**不含**注文之间的额外间距，v1 注文之间就是行距）
    pub(crate) heights: Vec<Length>,
    /// 注文的行度量（9pt / 1.3×）
    pub(crate) metrics: KindMetrics,
    /// 编号位数预留宽（= 总注数位数 × 9pt 数字步进）
    pub(crate) label_reserve: Length,
    /// 编号右缘到注文起点之间的空隙（半个数字宽）
    pub(crate) label_gap: Length,
    /// 注文起点相对版心左缘的偏移（= `label_reserve + label_gap`）
    pub(crate) text_offset: Length,
    /// 9pt 数字字形表（注文编号用）
    pub(crate) note_digits: [(GlyphId, Length); 10],
    /// 上标引用参数
    pub(crate) ref_style: RefStyle,
}

impl Default for NoteSection {
    fn default() -> Self {
        let zero = KindMetrics {
            size: Length::ZERO,
            ascent: Length::ZERO,
            descent: Length::ZERO,
            pitch: Length::ZERO,
        };
        let digits = [(GlyphId::new(0), Length::ZERO); 10];
        Self {
            notes: Vec::new(),
            heights: Vec::new(),
            metrics: zero,
            label_reserve: Length::ZERO,
            label_gap: Length::ZERO,
            text_offset: Length::ZERO,
            note_digits: digits,
            ref_style: RefStyle::empty(),
        }
    }
}

/// pass 1 输入流里的一条行内脚注引用（T-016）。
///
/// `byte` 是块文本（`paragraphs_indexed` 第 3 项）里的字节位置：引用槽插在
/// "该字节之前的第一个字形"的位置上（与 TOC 的"排完贴标签"同一思路，
/// 槽宽由 [`RefStyle::reserve`] 预留，所以断行/两端对齐都把它当固定宽处理）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TextFootnote {
    /// 块文本里的字节位置（0..=text.len()）
    pub(crate) byte: usize,
    /// 注文序号（按 `FootnoteRef` 的文档顺序）
    pub(crate) note: usize,
}

/// pass 1 的产物：一个"盒子"（§23 的 Box）。
///
/// 行内布局（每个字形的 x、行实现宽度、badness）已定且**与页无关**，
/// 所以 pass 2 换页重排同一行是恒等操作——这是"零行为变化"的根据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BuiltBlock {
    /// 稳定 id（= 块在文档中的序号，跨版式一致）
    pub(crate) id: BlockId,
    /// 类型
    pub(crate) kind: BlockKind,
    /// **块文本**（T-073 / S-19 / ADR-0024）：pass 1 实际用来 tokenize 的字符串，
    /// 原样穿到 [`super::Block::text`]，供 PDF 书签标题与文本层对齐使用。
    ///
    /// 不变量：非空时，块内每个字形的 `[cluster_start, cluster_end)` 都是这个字符串
    /// 的合法 UTF-8 字节区间（`tests/edit_metadata.rs` 等钉着）。
    ///
    /// 生成块（R-33 起）也带块文本，等式写在各构造点：表格块（`layout/table.rs::
    /// to_built_block`）、目录块（本模块 [`build_toc_block`]）、页底注区块
    /// （`layout/stack.rs::append_note_block`）。页码块本来就是普通 `Flow::Text`，
    /// 块文本 = 页码标签。定高盒没有字形，仍为空串。
    pub(crate) text: String,
    /// 行（`glyphs[i].baseline` 与 `baseline` 均为 0，由 pass 2 填）
    ///
    /// **行号与断点号不是同一个东西**：换算只走 [`BuiltBlock::break_to_line`]。
    /// 生产 tokenizer 今天恰好让每个断点都产出至少一个字形（合法断点必须落在
    /// `Box` 之前，末断点是段末强制惩罚点，`kp::emergency_breaks` 显式跳过空区间），
    /// 于是映射是恒等；但这条等号是**映射的一个性质**，不是可以假设的前提。
    pub(crate) lines: Vec<Line>,
    /// 断点号 ↔ 行号的显式映射（pass 2 做分页/孤寡行判据的唯一换算入口）
    pub(crate) break_to_line: BreakToLine,
    /// 行度量
    pub(crate) metrics: KindMetrics,
    /// 段前距（来自 `NodeProps::space_before`；0 = v3 行为）
    ///
    /// 放在块上而不是 [`KindMetrics`] 里：段距是**块级**的纵向决策，pass 2 的
    /// `line_bottom`/`lines_per_page` 只吃行度量，不该被它污染。
    pub(crate) space_before: Length,
    /// 段后距（来自 `NodeProps::space_after`；0 = v3 行为，段后距恒等于一整行行距）
    pub(crate) space_after: Length,
    /// 跨页表元数据（T-015；`None` = 普通文本块，零行为变化）。
    ///
    /// 表行也是"行"：v1 把一张表转成"一行 = 一个表行"的行盒（[`table::to_built_block`]），
    /// 于是 pass 2 能用同一套逐行放置逻辑处理表格，只在两处给它加表格语义：
    /// 1. 分页切点用 `page::table_split_allowed(total, at, min_side)`（不是孤寡行判据）；
    /// 2. 续页在页首先重印表头行（[`TableMeta::header_line`]）。
    pub(crate) table: Option<TableMeta>,
}

/// 表盒的跨页元数据（T-015 / spec §6.3）：把"表格"这一层语义带给 pass 2。
///
/// v1 的表头只有 0 或 1 行（≥2 行的表第一行是表头）；续页重印的是**同一份行盒**
/// （字形位置已定），去重/框线由 `TableSlice` 的将来通道负责——v1 不构造 `PageItem`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableMeta {
    /// 表头行数（v1：0 或 1）
    pub(crate) header_rows: usize,
    /// 续页重印用的表头行（`header_rows == 0` 时为 `None`）
    pub(crate) header_line: Option<Line>,
    /// 切点两侧至少保留的行数（`table_split_allowed` 的 `min_side`）
    pub(crate) min_side: usize,
    /// 表题行盒（TD-17；`None` = 无表题，行为与 T-015 逐字段相同）。
    ///
    /// 表题在表**上方**、9 pt、间距 0.5 × 正文字号；pass 2 从"表首片首行基线"
    /// 反算题注块的位置，从而把"题注 + 表首片同页"做成一次分页判据。
    pub(crate) caption: Option<Box<BuiltBlock>>,
}

/// 断点号 ↔ 行号的显式映射：从 pass 1 交给 pass 2 的**契约**。
///
/// ## 它取代了什么隐式假设
///
/// M4 拆 pass 时，孤寡行判据 `page::para_split_allowed(total, at, ..)` 的两个输入
/// 都来自"段落里有几行、断点之前有几行"。旧实现（单循环）里这两个数是**断点数**；
/// 拆成两 pass 后它们变成**行数**。两者只在"行号 == 断点号"时相等，而这条等号当时
/// 只靠三条外部事实维系（合法断点必落在 `Box` 之前、末断点是段末强制惩罚点、
/// `emergency_breaks` 跳过空区间），并用一个 `debug_assert_eq!` 钉着。
///
/// 这条等号靠不住：一旦出现零高度盒子或允许空行（公式空行、表格空行、将来任何
/// 非文本节点），`lines.len() != breaks.len()`，**而且编译器不会报错**——旧代码只会
/// 在 debug 版 panic，或在 release 版把判据判到错的行位置上。
///
/// ## 现在它是数据，不是假设
///
/// `prefix[k]` = 前 `k` 个断点产出的行数（`k` 取 0..=断点数）。于是：
///
/// - `prefix[0] == 0` 且 `prefix[断点数] == lines.len()`：**由构造保证**（增量记账，
///   见 [`BreakToLine::note_line`] / [`BreakToLine::note_empty`]），没有可失败的路径；
/// - `prefix` 严格递增 ⟺ 每个断点恰好产出一行。今天的生产路径满足它，
///   由 `tests/break_index_invariant.rs` 从**公开 API 独立复算**（不经本模块）；
/// - 若某个断点产不出行，相邻两项相等：映射如实记下"该断点之前有几行"，
///   pass 2 查表拿到的是真实行数，判据仍然判在正确的行位置上——不必 panic，
///   也不必在 release 版降级成错误码。
///
/// 两个方向互为逆：`lines_before_break(break_of_line(i)) == i`（由构造保证，
/// 单元测试逐行钉住）。
///
/// ## 它**不**假定 token 序 == 逻辑序（T-23 的确认结果）
///
/// 这张表只记"第 `k` 个断点之前有几行"，与文本顺序、字形顺序、书写方向都无关：
/// 簇级禁则（T-23）与 RTL 的视觉序（T-41）都不影响它，所以它不需要方向字段。
///
/// **假定顺序的是另外两处**，且两处的假定不同：
/// - `line::items_from_atoms` 按流序判禁则的**相邻关系**——LTR 下流序 == 逻辑序，
///   判据正确；RTL 的流序是逻辑逆序，方向要反判（T-41）。
/// - [`place_line`] 按流序**从左往右**落点——这正是整形输出序该被消费的方式
///   （HarfBuzz 的 RTL 输出本身就是视觉序），所以单 run 的几何是对的。
///
/// 也就是说：断点语义今天定义为"**流序**上的断点"，单 run 内几何正确；
/// 跨 run 的段落级重排（UAX #9）是 T-41，那之前混合方向段落的 run 顺序仍是逻辑序，
/// 不是视觉序——这一条写在 `docs/dev/harfbuzz-spike-result.md` §2 与本行，别在别处再猜。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BreakToLine {
    /// `prefix[k]` = 前 `k` 个断点产出的行数；长度 = 断点数 + 1（初始 `[0]`）
    prefix: Vec<usize>,
    /// 已记账的行数（恒等于 `prefix` 的末项；单独存一份省得每次取末项）
    lines: usize,
}

impl BreakToLine {
    /// 空映射：零个断点、零行（`prefix == [0]`）。
    fn new() -> Self {
        Self {
            prefix: vec![0],
            lines: 0,
        }
    }

    /// 记一个**产出了行**的断点（`lines` 里刚 push 了一行）。
    fn note_line(&mut self) {
        self.lines += 1;
        self.prefix.push(self.lines);
    }

    /// 记一个**没产出行**的断点（零高度盒子/空行）。
    ///
    /// 行数原地不动，映射照样记一项：这项的存在本身就是"断点号不是行号"的证据，
    /// 而它之前的行数由 `prefix` 如实给出。
    fn note_empty(&mut self) {
        self.prefix.push(self.lines);
    }

    /// 这张表记下的**总行数**（pass 2 的 `total`；**不是**断点数）。
    /// 仅供测试：暴露 prefix 用于内容等式断言。
    #[cfg(test)]
    pub(crate) fn debug_prefix(&self) -> &[usize] {
        &self.prefix
    }

    pub(crate) fn total_lines(&self) -> usize {
        self.lines
    }

    /// 行号恒等映射（`prefix == [0, 1, …, n]`）。
    ///
    /// 给 `Footprint::head`/`tail` 切出**已经定好行数**的盒子时用：这些行早就断好了，
    /// 不存在"零高度断点"，所以新盒子的断点↔行号映射是恒等（每个断点恰好产出一行）。
    // 调用点（`head`/`tail`）由 T-009 的分页重写接线；本轮是通道实现。
    #[allow(dead_code)]
    pub(crate) fn identity(n: usize) -> Self {
        Self {
            prefix: (0..=n).collect(),
            lines: n,
        }
    }

    /// 断点 `at` 之前的行数（`at` 越界时夹到总行数）。
    fn lines_before_break(&self, at: usize) -> usize {
        match self.prefix.get(at) {
            Some(&n) => n,
            None => self.lines,
        }
    }

    /// 产出第 `line` 行的断点号（[`Self::lines_before_break`] 的逆）。
    ///
    /// 取**最后**一个 `prefix[k] <= line`：零高度断点会让相邻两项相等，
    /// 取第一次出现的位置会指到"没产出行"的那一项上。
    fn break_of_line(&self, line: usize) -> usize {
        self.prefix
            .partition_point(|&n| n <= line)
            .saturating_sub(1)
    }

    /// pass 2 的分割点：把"本块已排进页面的行数"换成孤寡行判据吃的**行数**。
    ///
    /// 行号 → 产出它的断点 → 该断点之前的行数，往返恒等（所以 1:1 时返回值 == 入参，
    /// **零行为变化是结构性的**）。等号将来破了，它给的仍然是真实行数而不是断点号，
    /// 判据不会判在错的行上。
    pub(crate) fn split_point(&self, placed: usize) -> usize {
        self.lines_before_break(self.break_of_line(placed))
    }
}

/// pass 1 的一次完整产出：盒子序列（和类型）+ 它们共用的基线网格。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BuiltBlocks {
    /// 盒子（按文档顺序）。今天的每一项都是 [`BuiltItem::Lines`]（零行为）；
    /// 定高盒/表盒/浮动体由 T-014/T-015/T-017 接线后才会出现。
    pub(crate) items: Vec<BuiltItem>,
    /// 基线网格（T3）：全文档所有页共用一份；由字体度量导出，pass 2 不再算
    pub(crate) grid: Grid,
    /// 每个盒子里的脚注引用落点（T-016；与 `items` 等长）。
    ///
    /// 放在 `BuiltBlocks` 而不是 `BuiltBlock` 字段上：`BuiltBlock` 的字面量构造点
    /// 还有 `table.rs`（本任务的 owner 区之外），加字段会跨 owner 破坏编译。
    pub(crate) block_refs: Vec<Vec<RefSite>>,
    /// 全文档脚注排版数据（T-016；无脚注文档为空 → pass 2 零行为）
    pub(crate) notes: NoteSection,
}

/// pass 1 的输入流（`engine-capability-spec.md` §6.1）。
///
/// 今天的构造点：`Flow::Text`（`build_blocks` 把每个 `(BlockKind, String)` 映射成一条
/// 文本流）、`Flow::Table`（T-015）、`Flow::Toc`（T-019）、`Flow::Figure`（T-017，资源表
/// 就绪时才构造）。`Flow::Fixed` / `Flow::Float` 仍是通道（构造点属 T-014 的后续）。
/// `#[allow(dead_code)]` 是 spec §6.1 的**显式分工**（通道先落地、行为后接线），
/// 不是漏接线——`build_flows` 的 match 已按契约写好每个分支。
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Flow {
    /// 文本流 → 行盒（今天唯一的形态）
    Text {
        /// 稳定 id（由 `build_blocks` 按 `id_offset + 序号` 分配）
        id: BlockId,
        /// 类型
        kind: BlockKind,
        /// 文本
        text: String,
        /// 行内脚注引用（T-016；无脚注文档为空 → 逐字节零行为）
        footnotes: Vec<TextFootnote>,
    },
    /// 定高盒：**不产行**，只占 `height`（Rule / PageBreak / 图 / 公式占位）
    Fixed {
        /// 稳定 id
        id: BlockId,
        /// 类型
        kind: BlockKind,
        /// 占高
        height: Length,
        /// 视觉载荷
        payload: FixedPayload,
    },
    /// 表流（T-015）：表行盒 + 可选的表题（TD-17）。
    Table(TableFlow),
    /// 浮动体（不进正文流，由 pass 2 放到页边）
    Float(FloatBox),
    /// 图流（T-017）：`Figure` 节点 → 图（`PageItem::Image`）+ 题注行盒。
    ///
    /// 图与题注作为**一个**流交给 pass 1：题注的断行/字形在 pass 1 一次做定
    /// （与 `Flow::Text` 同一套 `build_one_with_width`），pass 2 只做纵向放置，
    /// 于是"图 + 题注同页、整组下移"可以在 pass 2 用一次判据完成。
    Figure(FigureFlow),
    /// 图目录生成块（TD-17）：一个 `FigureList` 节点 → 一个多行行盒。
    ///
    /// 与 [`Flow::Toc`] 同款行块策略：每条目一行、字形直接进 `Block.lines`，
    /// 三个渲染器**零改动**。条目内容 = `图 章-序` + 题注文本 + 页码标签，
    /// 页码标签同样由 `layout.rs` 的两 pass 不动点算好后填进
    /// [`FigureListEntry::label`]；本模块只负责"一行怎么摆"（标题 + 右对齐标签）。
    FigureList(FigureListFlow),
    /// 目录生成块（T-019）：一个 `TOC` 节点 → 一个多行行盒。
    ///
    /// 行块策略（与 T-015 的表格同一思路）：每条目一行、字形直接进 `Block.lines`，
    /// 三个渲染器**零改动**。页码标签由 `layout.rs` 的两 pass 不动点算好后填进
    /// [`TocEntry::label`]；本模块只负责"一行怎么摆"（缩进 + 右对齐标签）。
    Toc(TocFlow),
}

impl Flow {
    /// 本流对应的块类型（用于"`styles` 缺项时按类型补默认样式"的防御分支）。
    ///
    /// 表盒/浮动体没有行盒样式：它们的度量由各自的内容盒带（`TableBox::rows`），
    /// 这里返回正文类型只是为了给"网格 pitches 的基准集"一个确定值。
    fn kind(&self) -> BlockKind {
        match self {
            Flow::Text { kind, .. } | Flow::Fixed { kind, .. } => *kind,
            Flow::Table(_)
            | Flow::Float(_)
            | Flow::Toc(_)
            | Flow::Figure(_)
            | Flow::FigureList(_) => BlockKind::Paragraph,
        }
    }
}

/// 图流（T-017）：一张已定几何的图 + 题注的**源文本**（题注行盒在 pass 1 里建）。
///
/// `caption_text` 已经是**落版文本**（编号入口下 = `图 1-1　标题`，由 `layout.rs`
/// 的 `caption_block_text` 给出）；本模块只负责把它断成行/定位字形，
/// 与普通文本块同一实现（题注 9 pt 的样式由 `Flow::Figure` 对应的 `BlockStyle` 带）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FigureFlow {
    /// 图盒的稳定 id（生成块 id 空间）
    pub(crate) id: BlockId,
    /// 图的几何 + 像素（96 dpi 定宽、版心封顶、水平居中）
    pub(crate) image: FigureImage,
    /// 题注块的 id（**文本 id 空间**：占 `paragraphs_indexed` 的块序号）
    pub(crate) caption_id: BlockId,
    /// 题注落版文本（含编号标签）
    pub(crate) caption_text: String,
    /// 图与题注的间距（0.5 × 正文字号）
    pub(crate) gap: Length,
}

/// 表流（T-015 + TD-17）：表行盒 + 可选的表题。
///
/// 表题在表**上方**（`content-format-rules.md` §2 / D-20 第 14 条），9 pt、间距
/// 0.5 × 正文字号；它与表首片**同页**（放不下整组下移）。题注块 `id` 沿用题注
/// 节点的**文本 id**（`BlockId` 契约：题注块也算文本块），表块 `id` 仍在生成块
/// id 空间（`TableBox::id`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableFlow {
    /// 表盒（行块策略的源：一行 = 一个表行）
    pub(crate) table: TableBox,
    /// 表题（`None` = 无表题，行为与 T-015 逐字段相同）
    pub(crate) caption: Option<TableCaptionFlow>,
}

/// 表题流（TD-17）：题注块的 id / 落版文本 / 生效样式（9 pt 档）。
///
/// `text` 已经是**落版文本**（编号入口下 = `表 1-1　原文`，由 `layout.rs` 的
/// `caption_block_text` 给出）；本模块只负责把它断成行/定位字形，与普通文本块
/// 同一实现（`build_one_with_width`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableCaptionFlow {
    /// 题注块 id（**文本 id 空间**）
    pub(crate) id: BlockId,
    /// 题注落版文本（含编号标签）
    pub(crate) text: String,
    /// 生效样式（9 pt / 1.3×，来自 `layout.rs::caption_style`）
    pub(crate) style: super::BlockStyle,
}

/// 目录生成块的一条目（T-019）。
///
/// 三个字段都是**排版的输入**而不是排版结果：标题来自 `node_block` 的块文本
/// （与正文标题同源），层级来自 `BlockKind::heading_level`，页码标签来自
/// `layout.rs` 的不动点迭代（通篇阿拉伯页码：页下标 + 1）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TocEntry {
    /// 标题层级（1–3）：缩进 = `(level − 1) × TOC_INDENT_PER_LEVEL_EM` em
    pub(crate) level: u8,
    /// 标题文本
    pub(crate) title: String,
    /// 页码标签（由两 pass 不动点算出；只做阿拉伯数字）
    pub(crate) label: String,
}

/// 目录生成块（T-019）：一个 `TOC` 节点 → 一个多行行盒。
///
/// **为什么是行盒而不是新块类型**：行块策略让 `Block.lines` 装下全部条目，
/// PDF/HTML/SVG 三个渲染器一行都不用改（与 T-015 表格同一先例）。
/// 块 `id` 落在**生成块 id 空间**（文本/表格块之后，见 `layout.rs::flows_styled`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TocFlow {
    /// 稳定 id
    pub(crate) id: BlockId,
    /// 条目（文档顺序 == `Heading` 节点的文档顺序）
    pub(crate) entries: Vec<TocEntry>,
}

/// 图目录生成块（TD-17）：一个 `FigureList` 节点 → 一个多行行盒。
///
/// 与 [`TocFlow`] 同款行块策略：每条目一行，字形直接进 `Block.lines`，
/// 三个渲染器零改动；块 `id` 落在**生成块 id 空间**（文本/表格块之后）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FigureListFlow {
    /// 稳定 id
    pub(crate) id: BlockId,
    /// 条目（文档顺序 == 关联到 `Figure` 的 `FigureCaption` 节点顺序）
    pub(crate) entries: Vec<FigureListEntry>,
}

/// 图目录的一条目（TD-17）。
///
/// `title` 是 `图 <章>-<序>` +（有题注原文时）全角空格 U+3000 + 题注原文；
/// `label` 是 target figure 所在页的页码标签（两 pass 不动点算出）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FigureListEntry {
    /// 条目标题（图标签 + 题注原文）
    pub(crate) title: String,
    /// 页码标签（由两 pass 不动点算出；只做阿拉伯数字）
    pub(crate) label: String,
}

/// 文本 → 盒子序列（**旧入口**，签名与返回类型不变）。
///
/// `id_offset` 保证跨版式同一块同 id（`layout_slides` 逐块调用时用）。
/// 缺字/空白段落不产盒子（PRD §7.1：空章节不产生空行）。
///
/// # 整形器（T-22）
///
/// 整形器**一次排版构造一次**，随后所有块共用：它自己持有字体字节（整形引擎的
/// `Font` 内部是 `Arc`），而这里的入参只有借来的 [`FontRef`]，所以必须拷一次
/// （思源宋体 10.4 MB / 次排版）。这是 T-22 的诚实记账：要消掉它得把 `Arc<Vec<u8>>`
/// 从 `layout_blocks` 一路传下来，而那是 `layout.rs` 的公开签名（别人的 owner 区），
/// 留给 T-24 的缓存改造一起做。
///
/// 构造失败（字体解析不了）时退化成 `None` → `build_one` 走 cmap 路径，
/// 版面自洽但**没有 kern/liga/连字**。不 panic（H1）。
pub(crate) fn build_blocks(
    blocks: &[(BlockKind, String)],
    styles: &[BlockStyle],
    font: &FontRef<'_>,
    setup: &PageSetup,
    id_offset: u32,
) -> BuiltBlocks {
    // 旧入口的输入就是今天的**全部**流：每一项都是一条 `Flow::Text`，id 在这里分配
    //（`id_offset` 是 `layout_slides` 逐块调用时保持全局 id 连续的偏移）。
    // 之后一切走 `build_flows`：新通路与旧入口的产物由构造保证逐字段相同
    //（`tests/two_pass_identity.rs` 与 `build.rs` 的单元测试钉着）。
    // 旧入口没有语义树，自然没有脚注（T-016 的引用/注文只来自节点）。
    let flows: Vec<Flow> = blocks
        .iter()
        .enumerate()
        .map(|(i, (kind, text))| Flow::Text {
            id: BlockId(id_offset + i as u32),
            kind: *kind,
            text: text.clone(),
            footnotes: Vec::new(),
        })
        .collect();
    build_flows(&flows, styles, font, setup, &[])
}

/// pass 1 的**新入口**：流 → 盒子序列 + 基线网格（spec §6.1 的 `build_flows`）。
///
/// `build_blocks` 保留旧签名并转调本函数：它的每一项输入都是一条 `Flow::Text`，
/// 产物因此与改前逐字段相同（I2 黄金判据）。
///
/// `styles` 与 `flows` **同序**；缺项按类型默认样式补齐（防御性，不是正常路径——
/// 两个调用点都由同一个序列生成）。
pub(crate) fn build_flows(
    flows: &[Flow],
    styles: &[BlockStyle],
    font: &FontRef<'_>,
    setup: &PageSetup,
    note_texts: &[String],
) -> BuiltBlocks {
    // 旧入口：整形器一次构造（拷一份字体字节），不带 shaping 缓存。
    let shape_font = ShapeFont::new(
        font.data().as_bytes().to_vec(),
        font.ttc_index().unwrap_or(0),
    )
    .ok();
    let shaper: Option<&dyn Shaper> = shape_font.as_ref().map(|s| s as &dyn Shaper);
    build_flows_inner(flows, styles, font, setup, note_texts, shaper, None)
}

/// pass 1 的**会话级缓存入口**（T-E7/T-24）：整形器与 shaping 缓存由调用方持有。
///
/// 与 [`build_flows`] 的唯一差别是"整形器从哪来、tokenize 结果是否查缓存"：
/// 产物逐字段相同（缓存未命中就是原路线；命中回放同一份 tokenize 产物），
/// 所以 `tests/incremental_relayout.rs` 的 `incremental == full` 判据能覆盖它。
pub(crate) fn build_flows_shaped(
    flows: &[Flow],
    styles: &[BlockStyle],
    font: &FontRef<'_>,
    setup: &PageSetup,
    note_texts: &[String],
    shaper: Option<&dyn Shaper>,
    shape_cache: &mut crate::shape::cache::ShapeCache,
) -> BuiltBlocks {
    build_flows_inner(
        flows,
        styles,
        font,
        setup,
        note_texts,
        shaper,
        Some(shape_cache),
    )
}

/// [`build_flows`] / [`build_flows_shaped`] 的共同实现。
///
/// `shaper` 为 `None` 时走逐字符 cmap 回退（与改前一致）；`shape_cache` 为 `None`
/// 时不查缓存（旧入口的行为逐字节不变）。
fn build_flows_inner(
    flows: &[Flow],
    styles: &[BlockStyle],
    font: &FontRef<'_>,
    setup: &PageSetup,
    note_texts: &[String],
    shaper: Option<&dyn Shaper>,
    mut shape_cache: Option<&mut crate::shape::cache::ShapeCache>,
) -> BuiltBlocks {
    // T2：字体行度量（hhea ascent/descent）→ 名义行距与实际行距。
    // 正文/标题两份无条件先算：网格的**基准集**永远是这两条（v3 就是这么算的），
    // 块级覆盖只**追加**新的行距进去 —— 所以 props 全默认时网格逐位不变。
    let mut memo: Vec<(Length, i32, KindMetrics)> = Vec::new();
    let body = metrics_memo(&mut memo, font, setup.body_size, setup.line_height_permille);
    let heading = metrics_memo(
        &mut memo,
        font,
        setup.heading_size,
        setup.line_height_permille,
    );
    let mut pitches = vec![body.pitch, heading.pitch];

    // 逐流解析样式（props 通道）。`styles` 比 `flows` 短时按类型默认补齐（防御性）。
    let mut resolved: Vec<(KindMetrics, BlockStyle)> = Vec::with_capacity(flows.len());
    for (i, flow) in flows.iter().enumerate() {
        let st = match styles.get(i) {
            Some(s) => *s,
            None => style_from_kind(flow.kind(), setup),
        };
        let m = metrics_memo(&mut memo, font, st.size, st.line_height_permille);
        pitches.push(m.pitch);
        // TD-17：表题的 9 pt 行距也进网格基准集 —— 题注在合进表流之前是独立文本块，
        // 行距本来就参与 `pitches`；合流后必须保持同一口径，否则含表题文档的基线网格
        // 会比改前变粗（题注/表行的落点整体漂移）。
        if let Flow::Table(t) = flow {
            if let Some(caption) = &t.caption {
                let cap_metrics = metrics_memo(
                    &mut memo,
                    font,
                    caption.style.size,
                    caption.style.line_height_permille,
                );
                pitches.push(cap_metrics.pitch);
            }
        }
        resolved.push((m, st));
    }
    // T3：网格 = 基点 + 步长；原点取正文首基线（含行距上半份）。
    // 步长 = 所有**用到**的行距的最大公约数（v3 时就是 gcd(正文, 标题)，同一函数同一顺序）。
    let origin = first_baseline(Length::ZERO, body.pitch, body.ascent, body.descent);
    let grid = Grid::new(grid_pitch(&pitches), origin);

    // T-016：脚注数据（注文布局 + 上标数字字形 + 引用槽宽）。
    // **注文行距不进 `pitches`**：注区是页底的独立区域，不参与正文基线网格；
    // 否则含脚注文档的正文基线会被 9pt 行距的 gcd 拉细（同一段正文排法变了）。
    let ref_total: usize = flows
        .iter()
        .map(|flow| match flow {
            Flow::Text { footnotes, .. } => footnotes.len(),
            _ => 0,
        })
        .sum();
    let notes = build_note_section(
        note_texts,
        ref_total,
        font,
        setup,
        &mut memo,
        shaper,
        shape_cache.as_deref_mut(),
    );

    let mut out: Vec<BuiltItem> = Vec::with_capacity(flows.len());
    // 与 `out` 等长：每个盒子的脚注引用落点（无引用 = 空 Vec）。
    let mut out_refs: Vec<Vec<RefSite>> = Vec::with_capacity(flows.len());
    for (seq, flow) in flows.iter().enumerate() {
        match flow {
            Flow::Text {
                id,
                kind,
                text,
                footnotes,
            } => {
                let Some(&(metrics, st)) = resolved.get(seq) else {
                    continue; // 防御：resolved 与 flows 由同一循环生成，等长
                };
                let built = build_one_with_width(
                    *id,
                    *kind,
                    text,
                    font,
                    setup,
                    metrics,
                    shaper,
                    shape_cache.as_deref_mut(),
                    setup.content_width(),
                    true,
                    footnotes,
                    notes.ref_style.reserve,
                );
                if let Some((mut b, refs)) = built {
                    b.space_before = st.space_before;
                    b.space_after = st.space_after;
                    out.push(BuiltItem::Lines(b));
                    out_refs.push(refs);
                }
            }
            // Fixed/Float 今天走不到（没有构造点）；接线由 T-014/T-017 做。
            // 先写成**直通**：盒子已经是 pass 1 的形态，本 pass 不再加工。
            Flow::Fixed {
                id,
                kind,
                height,
                payload,
            } => {
                out.push(BuiltItem::Fixed(FixedBox {
                    id: *id,
                    kind: *kind,
                    height: *height,
                    payload: payload.clone(),
                }));
                out_refs.push(Vec::new());
            }
            // T-015：表盒 → **行盒**（一行 = 一个表行）。行块策略让 pass 2 复用
            // 逐行放置/贴网格/分页回滚，只在切点判据与续页表头上加表格语义。
            // 行高由 `table.rs` 按正文行距算好，与这里的 `metrics.pitch` 同源。
            Flow::Table(t) => {
                let Some(&(metrics, _)) = resolved.get(seq) else {
                    continue; // 防御：resolved 与 flows 由同一循环生成，等长
                };
                let mut block = table::to_built_block(&t.table, metrics);
                // TD-17：表题在表上方、9 pt；与普通文本块**同一套断行/整形**
                // （`build_one_with_width`），所以三渲染器对题注零改动。
                // 题注文本排不出（全缺字/空白）时给一个**空行盒**：题注在表上方
                // 没有"图必须有落点"那种硬约束，但也不静默把题注内容丢掉。
                if let Some(caption) = &t.caption {
                    let cap_metrics = metrics_memo(
                        &mut memo,
                        font,
                        caption.style.size,
                        caption.style.line_height_permille,
                    );
                    let built = build_one_with_width(
                        caption.id,
                        BlockKind::Paragraph,
                        &caption.text,
                        font,
                        setup,
                        cap_metrics,
                        shaper,
                        shape_cache.as_deref_mut(),
                        setup.content_width(),
                        true,
                        &[],
                        Length::ZERO,
                    );
                    let caption_block = match built {
                        Some((mut b, _refs)) => {
                            b.space_before = caption.style.space_before;
                            b.space_after = caption.style.space_after;
                            b
                        }
                        None => empty_caption_block(caption.id, cap_metrics),
                    };
                    if let Some(meta) = block.table.as_mut() {
                        meta.caption = Some(Box::new(caption_block));
                    }
                }
                out.push(BuiltItem::Lines(block));
                out_refs.push(Vec::new());
            }
            // T-019：目录生成块 → 行盒（一条目一行）。与表格同款行块策略：
            // 产物是普通行，pass 2/渲染器不需要知道"这是目录"。
            Flow::Toc(t) => {
                let Some(&(metrics, st)) = resolved.get(seq) else {
                    continue; // 防御：resolved 与 flows 由同一循环生成，等长
                };
                if let Some(mut b) =
                    build_toc_block(t, font, setup, metrics, shaper, shape_cache.as_deref_mut())
                {
                    b.space_before = st.space_before;
                    b.space_after = st.space_after;
                    out.push(BuiltItem::Lines(b));
                    out_refs.push(Vec::new());
                }
            }
            // TD-17：图目录生成块 → 行盒（一条目一行）。与 TOC 同款行块策略：
            // 产物是普通行，pass 2/渲染器不需要知道"这是图目录"。
            Flow::FigureList(list) => {
                let Some(&(metrics, st)) = resolved.get(seq) else {
                    continue; // 防御：resolved 与 flows 由同一循环生成，等长
                };
                if let Some(mut b) = build_figure_list_block(
                    list,
                    font,
                    setup,
                    metrics,
                    shaper,
                    shape_cache.as_deref_mut(),
                ) {
                    b.space_before = st.space_before;
                    b.space_after = st.space_after;
                    out.push(BuiltItem::Lines(b));
                    out_refs.push(Vec::new());
                }
            }
            Flow::Float(f) => {
                out.push(BuiltItem::Float(f.clone()));
                out_refs.push(Vec::new());
            }
            // T-017：图流 → 图盒（图 + 题注行盒）。
            //
            // 题注行盒与普通文本块**同一套断行/整形**（`build_one_with_width`），
            // 所以三渲染器对题注零改动；唯一差别是题注文本/样式来自图流而不是
            // `Flow::Text`。题注文本排不出（全缺字/空白）时给一个**空行盒**：
            // 图必须有落点，不能因为题注渲染失败就把图静默丢掉。
            Flow::Figure(fig) => {
                let Some(&(metrics, st)) = resolved.get(seq) else {
                    continue; // 防御：resolved 与 flows 由同一循环生成，等长
                };
                let built = build_one_with_width(
                    fig.caption_id,
                    BlockKind::Paragraph,
                    &fig.caption_text,
                    font,
                    setup,
                    metrics,
                    shaper,
                    shape_cache.as_deref_mut(),
                    setup.content_width(),
                    true,
                    &[],
                    Length::ZERO,
                );
                let caption = match built {
                    Some((mut b, _refs)) => {
                        b.space_before = st.space_before;
                        b.space_after = st.space_after;
                        b
                    }
                    None => empty_caption_block(fig.caption_id, metrics),
                };
                out.push(BuiltItem::Figure(FigureBox {
                    id: fig.id,
                    image: fig.image.clone(),
                    caption,
                    gap: fig.gap,
                    caption_top_offset: fig.image.height + fig.gap,
                }));
                out_refs.push(Vec::new());
            }
        }
    }
    debug_assert_eq!(out.len(), out_refs.len(), "每个盒子必须有一条引用落点记录");
    BuiltBlocks {
        items: out,
        grid,
        block_refs: out_refs,
        notes,
    }
}

/// **单块重建入口**（T-E7 的 `LayoutCache` 用）：只重跑一个块的 pass 1。
///
/// 与 [`build_flows`] 的 Text 分支逐字段相同（同一 `build_one` + 同一段距回填），
/// 区别只是"只对一个块"——增量重排的 `rebuilt_blocks == 1` 就落在这里。
///
/// 返回 `None` = 该块文本没有可排字形（缺字/空白，PRD §7.1 不产空块）。此时块集合
/// 变了，调用方必须**升级为全量**（`layout_cache.rs` 的规则），不能静默丢块。
#[allow(clippy::too_many_arguments)] // 与 build_one 同参：单块重建的全部输入显式列出，不藏进结构体
pub(crate) fn build_one_block(
    id: BlockId,
    kind: BlockKind,
    text: &str,
    font: &FontRef<'_>,
    setup: &PageSetup,
    metrics: KindMetrics,
    shaper: Option<&dyn Shaper>,
    shape_cache: Option<&mut crate::shape::cache::ShapeCache>,
) -> Option<BuiltBlock> {
    build_one(id, kind, text, font, setup, metrics, shaper, shape_cache)
}

/// 一类块的行度量（字号 → hhea 度量 → 行距）。
fn kind_metrics(font: &FontRef<'_>, size: Length, permille: i32) -> KindMetrics {
    let (ascent, descent) = crate::outline::vertical_metrics(font, size);
    KindMetrics {
        size,
        ascent,
        descent,
        pitch: line_pitch_at(size, permille, ascent, descent),
    }
}

/// [`kind_metrics`] 的记忆版：键是 `(字号, 行距千分比)`。
///
/// 为什么值得记：`build_blocks` 逐块取度量，而一份文档通常只有两三种字号；
/// 不记就是每个节点都重解析一次 `hhea` 并做一次 26.6 换算。记忆表是 `Vec` 不是
/// `HashMap`：键只有几项，线性查找比哈希快，且迭代序天然稳定（STD-T02 确定性）。
fn metrics_memo(
    memo: &mut Vec<(Length, i32, KindMetrics)>,
    font: &FontRef<'_>,
    size: Length,
    permille: i32,
) -> KindMetrics {
    if let Some(&(_, _, m)) = memo.iter().find(|(s, p, _)| *s == size && *p == permille) {
        return m;
    }
    let m = kind_metrics(font, size, permille);
    memo.push((size, permille, m));
    m
}

/// 一个块：tokenize → 断行 → 行内定位。返回 `None` 表示不产盒子。
#[allow(clippy::too_many_arguments)] // pass 1 单块的全部输入（id/类型/文本/字体/setup/度量/整形器/缓存）
fn build_one(
    id: BlockId,
    kind: BlockKind,
    text: &str,
    font: &FontRef<'_>,
    setup: &PageSetup,
    metrics: KindMetrics,
    shaper: Option<&dyn Shaper>,
    shape_cache: Option<&mut crate::shape::cache::ShapeCache>,
) -> Option<BuiltBlock> {
    build_one_with_width(
        id,
        kind,
        text,
        font,
        setup,
        metrics,
        shaper,
        shape_cache,
        setup.content_width(),
        true,
        &[],
        Length::ZERO,
    )
    .map(|(block, _refs)| block)
}

/// [`build_one`] 的显式断行带宽版本（T-019 的目录块用）。
///
/// 目录条目按标题级别缩进、右侧还要给页码标签留位，所以标题的断行带宽
/// **小于**版心宽（`content_width − indent − label_reserve`）。除此之外本函数
/// 与 [`build_one`] 逐行相同：tokenize → KP 断行 → 行内定位。
///
/// # 脚注（T-016）
///
/// `footnotes` 非空时在项流里插入**定宽不可断槽**（`Item::Penalty`，宽 = `ref_reserve`），
/// 排完行后把"第几行、行内 x"记进 [`RefSite`]。槽宽是常数（总引用数的位数 × 上标数字步进），
/// 与每页实际编号位数无关 —— 这样"每页重编号"两 pass 之间断行/分页不会震荡。
///
/// `justify == false` 时所有行都不两端对齐（注文左对齐，T-060 §1）。
#[allow(clippy::too_many_arguments)] // 与 build_one 同参 + 断行带宽/对齐/脚注（三组互不相关）
fn build_one_with_width(
    id: BlockId,
    kind: BlockKind,
    text: &str,
    font: &FontRef<'_>,
    setup: &PageSetup,
    metrics: KindMetrics,
    shaper: Option<&dyn Shaper>,
    shape_cache: Option<&mut crate::shape::cache::ShapeCache>,
    measure_width: Length,
    justify: bool,
    footnotes: &[TextFootnote],
    ref_reserve: Length,
) -> Option<(BuiltBlock, Vec<RefSite>)> {
    let size = metrics.size;
    let em = size;

    // 1) 统一 tokenizer（T4 + T22）：字形 → Token，禁则/中西文间距在 token 层落地。
    //    有整形器走 HarfBuzz（kern/liga/连字/附标定位，D-04），没有则逐字符 cmap 回退。
    let mut measure = |c: char| -> Option<Length> {
        crate::outline::glyph_for(font, c).map(|g| crate::outline::advance(font, g, size))
    };
    let (items, mut tokens) = match (shaper, shape_cache) {
        // T-24 命中点：单位 = 块文本；断行在下面照跑（`content_width` 不在缓存键里）。
        (Some(s), Some(cache)) => cache.tokenize(
            text,
            em,
            measure_width,
            s,
            &setup.shape_features,
            &mut measure,
        ),
        (Some(s), None) => crate::line::tokenize_items_shaped(
            text,
            em,
            measure_width,
            s,
            &setup.shape_features,
            &mut measure,
        ),
        (None, _) => crate::line::tokenize_items(text, em, measure_width, &mut measure),
    };
    // 字形号由字体层回填 —— **只补空位**（`gid == 0` 是 cmap 回退路径的标记）。
    // 整形路径产出的 gid 已经是连字/复合字形后的真值，按 `ch` 反查 cmap 会把它
    // 覆盖成"簇首字符的单字形"，连字当场退化成普通字形（这正是 spec §3.4.1 第 1 项
    // 说的"子集收集必须用整形后的 gid"）。
    for t in &mut tokens {
        if t.gid == 0 {
            if let Some(g) = crate::outline::glyph_for(font, t.ch) {
                t.gid = g.to_u32();
            }
        }
    }
    if tokens.is_empty() {
        return None; // 全是缺字/空白：不产出空块（PRD §7.1）
    }
    // T-016：把脚注引用槽插进项流（定宽、不可断）。`slots` 记 (项下标, 引用序号)。
    let (items, slots) = insert_ref_slots(&items, &tokens, footnotes, ref_reserve);

    // 2) 断行（真实度量）。收敛判据：非末行必须填到版心 0.5% 内，
    //    否则换更宽的宽容度重排（ADR-0012）。
    let mut breaks = kp::break_items_converged(&items, measure_width, 3000);
    if breaks.is_empty() {
        // 无可行断点（单个字形比行宽还宽）：按项硬切，绝不丢内容（PRD §9.4）。
        //
        // ⚠️ 兜底路径**必须再修一遍劈簇断点**（T-23 的 KI1）：`emergency_breaks` 只看
        // 累计宽度，在任意项边界切，包括一个簇的内部（阿语 `لا` 簇 5 个字形、任何
        // 基字+附标）。正常 KP 路径由 `line::items_from_atoms` 放进项流的
        // `INF_PENALTY` 兜住，兜底路径不看惩罚值。修法是**删掉**那个断点（两行并一行，
        // 宁可超宽），不是挪一格——挪一格会劈开相邻的另一个簇或绕过行首/行尾禁则。
        breaks = crate::line::drop_breaks_splitting_clusters(
            &items,
            &tokens,
            kp::emergency_breaks(&items, measure_width),
        );
    }
    if breaks.is_empty() {
        return None;
    }
    // 结构判据（KI1）：任何断点都不许落在同一簇的两个字形之间。
    // 放在**产出断点的这一侧**而不是测试里——两条路径（KP / 兜底）都在这里汇合，
    // 以后再加第三条断行路径也不会绕过它。debug 版抓笔误，release 版不付代价。
    debug_assert!(
        crate::line::first_intra_cluster_break(&items, &tokens, &breaks).is_none(),
        "断点劈开了同一个簇（KI1）：连字/附标会被拆到两行——块 {id:?}"
    );

    // 3) 行内定位：非末行两端对齐（T1），宽度与字形 x 在同一遍里累加出来。
    //    基线**不在这里定**——它取决于该行落在哪一页，是 pass 2 的事。
    let mut lines: Vec<Line> = Vec::with_capacity(breaks.len());
    // 断点→行号的记账与本循环同源：每个断点要么产出一行（`note_line`），
    // 要么产不出（`note_empty`）。映射因此不可能与 `lines` 脱节。
    let mut break_to_line = BreakToLine::new();
    let mut from_item = 0usize;
    let mut from_token = 0usize;
    // T-016：引用落点（行号 + 行内 x）。按引用序号（== 文档顺序）排序后返回。
    let mut refs: Vec<Option<RefSite>> = vec![None; footnotes.len()];
    for (bi, b) in breaks.iter().enumerate() {
        // 断在胶上时胶被丢弃（TeX 行为），行首从胶后一项算起
        let line_from = kp::line_start(&items, from_item);
        from_item = b.item;
        // 末行有 \parfillskip：不伸不缩（T1：末行不拉伸）；注文左对齐（`justify == false`）
        let ratio = if !justify || bi + 1 == breaks.len() {
            None
        } else {
            Some(b.ratio_permille)
        };
        let (line_width, line_glyphs, next_token, slot_xs) = place_line(
            &items,
            &tokens,
            line_from,
            b.item,
            from_token,
            measure_width,
            ratio,
            &slots,
        );
        from_token = next_token;
        // 引用落点：本行里的槽 → (行号, 行内 x)
        let line_no = lines.len();
        for (ordinal, x) in slot_xs {
            if let Some(site) = refs.get_mut(ordinal) {
                let note = footnotes.get(ordinal).map(|f| f.note).unwrap_or(ordinal);
                *site = Some(RefSite {
                    line: line_no,
                    x,
                    note,
                });
            }
        }
        if line_glyphs.is_empty() {
            // 两个断点之间没有字形：不产出空行。
            // 旧实现在这里只是 `continue`——"行号 == 断点号"就此被打破而**没人记账**，
            // 后面那个 `debug_assert_eq!` 才事后崩掉。现在记账：映射里多记一项
            // "原地不动"，pass 2 查表拿到的是真实行数，判据不受影响。
            break_to_line.note_empty();
            continue;
        }
        lines.push(Line {
            glyphs: line_glyphs,
            baseline: Length::ZERO, // 由 pass 2 统一赋值
            width: line_width,
            badness: b.badness,
        });
        break_to_line.note_line();
    }
    if lines.is_empty() {
        return None;
    }
    // 映射自证：记账的行数必须与真正 push 进去的行数一致。
    // 由构造保证（`note_line` 是唯一 push 点，紧随 `lines.push`），这里是抓
    // "构造代码自己被改坏"的笔误——**不再**要求 `lines.len() == breaks.len()`：
    // 那条等号是映射的一个性质（今天的生产路径成立，见 tests/break_index_invariant.rs），
    // 不是 pass 2 的前提。
    debug_assert_eq!(
        break_to_line.total_lines(),
        lines.len(),
        "断点↔行号映射与行数不一致：pass 2 的 total 取自这张表"
    );

    // 引用落点按序号收敛（`Option` 只是防御：槽一定在某一行上，否则是记账 bug）。
    let ref_sites: Vec<RefSite> = refs
        .into_iter()
        .map(|site| {
            site.unwrap_or(RefSite {
                line: 0,
                x: Length::ZERO,
                note: 0,
            })
        })
        .collect();
    Some((
        BuiltBlock {
            id,
            kind,
            // T-073：块文本原样带走（书签标题/文本层对齐的唯一来源）。
            text: text.to_string(),
            lines,
            break_to_line,
            metrics,
            // 段距由调用方按样式填入（`build_one` 只关心文本几何）
            space_before: Length::ZERO,
            space_after: Length::ZERO,
            // 文本块：不是表格（零行为变化的结构性字段）
            table: None,
        },
        ref_sites,
    ))
}

/// 题注排不出时的**空行盒**（T-017 防御路径）：一个不产字形、但占一行题注行距的行。
///
/// 为什么需要：图的落点由题注首行定位（`Placement::top − caption_top_offset = 图顶`），
/// 所以图必须至少有一个可落的行。题注文本全缺字/全空白时 `build_one_with_width`
/// 返回 `None`；此时给一个空行盒，图照常放置，题注文本层为空——
/// **不因为题注渲染失败就把图静默丢掉**（H1：不 panic，也不静默）。
fn empty_caption_block(id: BlockId, metrics: KindMetrics) -> BuiltBlock {
    BuiltBlock {
        id,
        kind: BlockKind::Paragraph,
        text: String::new(),
        lines: vec![Line {
            glyphs: Vec::new(),
            baseline: Length::ZERO,
            width: Length::ZERO,
            badness: 0,
        }],
        break_to_line: BreakToLine::identity(1),
        metrics,
        space_before: Length::ZERO,
        space_after: Length::ZERO,
        table: None,
    }
}

/// 页码标签预留宽度（位数上限，T-019）。
///
/// **必须是常数**：如果按实际标签宽度预留，页码从 `9` 变 `10` 会让标题断行带宽
/// 变化 → 目录行数/分页变化 → 页码又变，不动点可能振荡。固定 5 位让"断行只看标题"，
/// 于是标签数值只影响字形 x、不影响任何行数——这是两 pass 迭代稳定性的结构保证。
const TOC_LABEL_RESERVE_DIGITS: i32 = 5;

/// 一个数字的步进（标签宽度按"每位数同宽"估：思源宋体的数字是等宽的）。
///
/// 缺字（理论不可能：数字是字体必备字符）时退回半个 em，宁可标签窄一点，
/// 也不让目录整块消失（不 panic，H1）。
fn digit_advance(font: &FontRef<'_>, em: Length) -> Length {
    match crate::outline::glyph_for(font, '0') {
        Some(gid) => crate::outline::advance(font, gid, em),
        None => Length::from_em_per_mille(em, 500),
    }
}

/// 目录生成块 → 行盒（T-019）：每条目一行，标题按层级缩进、页码标签右对齐。
///
/// # 三渲染器零改动
///
/// 产物只有 `Vec<Line>`（字形 + x + baseline=0），与普通行盒同构；pass 2 对
/// `BuiltItem::Lines` 一视同仁地分页/贴网格，所以 PDF/HTML/SVG 不需要知道"这是目录"。
///
/// # 断行带宽
///
/// 标题的断行带宽 = `content_width − 缩进 − 页码预留`（见 [`TOC_LABEL_RESERVE_DIGITS`]
/// 为什么预留是常数）。标题超长时按行盒规则换行（多行条目），页码标签仍贴在该条目
/// **最后一行**的右缘。
///
/// # 块文本（R-33）
///
/// 目录块也带 [`BuiltBlock::text`]（T-073 / ADR-0024 的通道，R-33 补齐生成块）：
///
/// ```text
/// 块文本 = 条目 0 文本 + 条目 1 文本 + …，条目文本 = 标题 + 页码标签
/// ```
///
/// - **标题**就是 `TocEntry::title`（与标题块文本同源：编号入口下含 `编号 + 全角空格`，
///   例：`1　第一章`），**不是**从字形反推的串——全角空格是 KP 胶、不产字形，只有
///   块文本通道能把它带进 PDF 文本层；
/// - **页码标签**贴在该条目最后一行的右缘（[`append_page_label`]），文本序上紧跟标题；
/// - **条与条之间不加分隔符**：目录块的 `Block.lines` 已经是"一条目至少一行"的视觉
///   行序，PDF 文本层的行分隔 `\n` 由 `to_pdf_text` 按行给出；
/// - 标题字形的簇区间从**本条目标题在块文本里的字节起点**起编号（[`Self`] 的
///   `cluster_start/cluster_end` 是块内绝对字节偏移，与普通文本块同一坐标系），
///   `render/pdf.rs::text_items` 因此能逐行映射、空白按源顺序回填。
///
/// 返回 `None`：一条行都产不出（条目全空/全缺字）——不产空块（PRD §7.1）。
fn build_toc_block(
    flow: &TocFlow,
    font: &FontRef<'_>,
    setup: &PageSetup,
    metrics: KindMetrics,
    shaper: Option<&dyn Shaper>,
    mut shape_cache: Option<&mut crate::shape::cache::ShapeCache>,
) -> Option<BuiltBlock> {
    let content_width = setup.content_width();
    let em = metrics.size;
    let indent_unit =
        Length::from_em_per_mille(em, super::TOC_INDENT_PER_LEVEL_EM.saturating_mul(1000));
    let label_reserve = Length::from_milli(
        digit_advance(font, em)
            .milli()
            .saturating_mul(TOC_LABEL_RESERVE_DIGITS),
    );
    // R-33：目录块的块文本（见本函数文档的等式）。
    let mut text = String::new();
    let mut lines: Vec<Line> = Vec::new();
    for entry in &flow.entries {
        let indent = Length::from_milli(
            indent_unit
                .milli()
                .saturating_mul(i32::from(entry.level.saturating_sub(1))),
        );
        // 标题带宽：版心 − 缩进 − 页码预留。版心极窄时退回版心宽（防御，不 panic）。
        let avail = content_width - indent - label_reserve;
        let avail = if avail.milli() > 0 {
            avail
        } else {
            content_width
        };
        let Some((sub, _refs)) = build_one_with_width(
            flow.id,
            BlockKind::Paragraph,
            &entry.title,
            font,
            setup,
            metrics,
            shaper,
            shape_cache.as_deref_mut(),
            avail,
            true,
            &[],
            Length::ZERO,
        ) else {
            continue; // 该条目标题排不出字形：跳过，不产空行
        };
        // 本条目的块文本起点：先记标题在块文本里的字节偏移，再把标题字形簇区间
        // 平移进去（`sub.lines` 的簇是标题串的局部字节空间）。
        let entry_base = text.len();
        let entry_base32 = u32::try_from(entry_base).unwrap_or(u32::MAX);
        text.push_str(&entry.title);
        let mut last_of_entry: Option<usize> = None;
        for mut line in sub.lines {
            // 缩进是**块内每行**的几何偏移，不改 block 契约：行内字形整体右移。
            for g in &mut line.glyphs {
                g.x += indent;
                g.cluster_start = g.cluster_start.saturating_add(entry_base32);
                g.cluster_end = g.cluster_end.saturating_add(entry_base32);
            }
            line.width += indent;
            lines.push(line);
            last_of_entry = Some(lines.len() - 1);
        }
        if let Some(idx) = last_of_entry {
            // 标签文本紧跟在标题之后（`entry_base + 标题字节数`），字形簇区间也按
            // 这个起点编号——对齐关系与标题同一条通道。
            let label_base = entry_base.saturating_add(entry.title.len());
            let label_text = append_page_label(
                &mut lines[idx],
                &entry.label,
                font,
                em,
                content_width,
                label_base,
            );
            text.push_str(&label_text);
        }
    }
    if lines.is_empty() {
        return None;
    }
    let total = lines.len();
    Some(BuiltBlock {
        id: flow.id,
        kind: BlockKind::Paragraph,
        // R-33：生成块也带块文本（等式见本函数文档）。
        text,
        lines,
        // 目录块的"断点"是我们自己产出的行：每个断点恰好产出一行（恒等映射）。
        // pass 2 的孤寡行判据吃的是行数，与断点语义无关。
        break_to_line: BreakToLine::identity(total),
        metrics,
        space_before: Length::ZERO,
        space_after: Length::ZERO,
        table: None,
    })
}

/// 图目录生成块（TD-17）：一个 `FigureList` 节点 → 一个多行行盒（一条目一行）。
///
/// # 行内容
///
/// 每行 = 条目标题（`图 章-序` + 全角空格 + 题注原文）+ 页码标签。标题按
/// `content_width − 页码预留` 断行（不缩进：图目录没有层级）；页码标签由
/// [`append_page_label`] **右对齐**贴到该条目最后一行的版心右缘。行块策略与
/// [`build_toc_block`] 完全同款，三渲染器零改动。
///
/// # 块文本（R-33 通道）
///
/// ```text
/// 块文本 = 条目 0 文本 + 条目 1 文本 + …，条目文本 = 标题 + 页码标签
/// ```
///
/// 标题是 `FigureListEntry::title`（与正文题注同源：编号入口下含 `图 章-序 + 全角空格`），
/// 不是从字形反推的串——全角空格是 KP 胶、不产字形，只有块文本通道能把它带进 PDF
/// 文本层。字形的簇区间从条目在块文本里的字节起点起编号（与目录块同一坐标系）。
///
/// 返回 `None`：一条行都产不出（条目全空/全缺字）——不产空块（PRD §7.1）。
fn build_figure_list_block(
    flow: &FigureListFlow,
    font: &FontRef<'_>,
    setup: &PageSetup,
    metrics: KindMetrics,
    shaper: Option<&dyn Shaper>,
    mut shape_cache: Option<&mut crate::shape::cache::ShapeCache>,
) -> Option<BuiltBlock> {
    let content_width = setup.content_width();
    let em = metrics.size;
    let label_reserve = Length::from_milli(
        digit_advance(font, em)
            .milli()
            .saturating_mul(TOC_LABEL_RESERVE_DIGITS),
    );
    // 标题带宽 = 版心 − 页码预留。版心极窄时退回版心宽（防御，不 panic）。
    let avail = content_width - label_reserve;
    let avail = if avail.milli() > 0 {
        avail
    } else {
        content_width
    };
    let mut text = String::new();
    let mut lines: Vec<Line> = Vec::new();
    for entry in &flow.entries {
        let Some((sub, _refs)) = build_one_with_width(
            flow.id,
            BlockKind::Paragraph,
            &entry.title,
            font,
            setup,
            metrics,
            shaper,
            shape_cache.as_deref_mut(),
            avail,
            true,
            &[],
            Length::ZERO,
        ) else {
            continue; // 该条目标题排不出字形：跳过，不产空行
        };
        let entry_base = text.len();
        let entry_base32 = u32::try_from(entry_base).unwrap_or(u32::MAX);
        text.push_str(&entry.title);
        let mut last_of_entry: Option<usize> = None;
        for mut line in sub.lines {
            // 标题字形簇区间是标题串的局部字节空间 → 平移到块文本的绝对偏移。
            for g in &mut line.glyphs {
                g.cluster_start = g.cluster_start.saturating_add(entry_base32);
                g.cluster_end = g.cluster_end.saturating_add(entry_base32);
            }
            lines.push(line);
            last_of_entry = Some(lines.len() - 1);
        }
        if let Some(idx) = last_of_entry {
            // 标签文本紧跟标题之后（`entry_base + 标题字节数`），簇区间同一通道编号。
            let label_base = entry_base.saturating_add(entry.title.len());
            let label_text = append_page_label(
                &mut lines[idx],
                &entry.label,
                font,
                em,
                content_width,
                label_base,
            );
            text.push_str(&label_text);
        }
    }
    if lines.is_empty() {
        return None;
    }
    let total = lines.len();
    Some(BuiltBlock {
        id: flow.id,
        kind: BlockKind::Paragraph,
        text,
        lines,
        break_to_line: BreakToLine::identity(total),
        metrics,
        space_before: Length::ZERO,
        space_after: Length::ZERO,
        table: None,
    })
}

/// 把页码标签右对齐到版心右缘，追加到 `line` 末尾（T-019）。
///
/// 标签**不进标题的断行文本**（否则标签位数会改变断点/行数，破坏不动点稳定性）；
/// 它是"排完之后贴上去的字形"。
///
/// # 簇区间（R-33）
///
/// `label_base` 是标签文本在**目录块块文本**里的字节起点（紧跟本条目标题）。每个
/// 标签字形拿自己的单字符字节区间 `[label_base + off, label_base + off + len)`，
/// 于是 `[cluster_start, cluster_end)` 仍是块文本的合法 UTF-8 区间、且与标题末字形
/// 的簇区间保持单调（PDF 文本层能逐行映射出 `标题 + 标签`）。
///
/// 返回**实际追加进块文本的标签串**：缺字（理论不可能，数字是字体必备字符）会被
/// 跳过，返回值只含真的产出了字形的字符——块文本与字形映射因此永远对得上。
fn append_page_label(
    line: &mut Line,
    label: &str,
    font: &FontRef<'_>,
    em: Length,
    content_width: Length,
    label_base: usize,
) -> String {
    // (gid, char, 步进, 簇起点, 簇终点)：簇区间是块文本的绝对字节偏移。
    let mut glyphs: Vec<(skrifa::GlyphId, char, Length, u32, u32)> = Vec::new();
    let mut used = String::new();
    let mut width = Length::ZERO;
    for c in label.chars() {
        let Some(gid) = crate::outline::glyph_for(font, c) else {
            continue; // 缺字：跳过该位（行内少一位总比整块丢内容好）
        };
        let adv = crate::outline::advance(font, gid, em);
        let start = u32::try_from(label_base.saturating_add(used.len())).unwrap_or(u32::MAX);
        used.push(c);
        let end = u32::try_from(label_base.saturating_add(used.len())).unwrap_or(u32::MAX);
        glyphs.push((gid, c, adv, start, end));
        width += adv;
    }
    if glyphs.is_empty() {
        return used;
    }
    let mut x = content_width - width;
    if x.milli() < 0 {
        x = Length::ZERO;
    }
    for (gid, ch, adv, cluster_start, cluster_end) in glyphs {
        line.glyphs.push(GlyphBox {
            gid,
            ch,
            x,
            baseline: Length::ZERO, // 由 pass 2 统一赋值
            advance: adv,
            size: em,
            cluster_start,
            cluster_end,
        });
        x += adv;
    }
    // 右对齐后行实现宽度 = 版心右缘（末行自然宽口径；渲染器不读 width）。
    if line.width < content_width {
        line.width = content_width;
    }
    used
}

// ─────────────────────────────────────────────────────────────────────────────
// 脚注（T-016）的 pass 1 实现
// ─────────────────────────────────────────────────────────────────────────────

/// `0..=9` 的字形表：`(gid, 步进)`。缺字位退化成 `gid = 0` + 半 em（不 panic，H1）。
fn digit_table(font: &FontRef<'_>, size: Length) -> [(GlyphId, Length); 10] {
    let mut out = [(GlyphId::new(0), Length::ZERO); 10];
    for (digit, entry) in out.iter_mut().enumerate() {
        let ch = char::from(b'0' + digit as u8);
        let gid = crate::outline::glyph_for(font, ch);
        let advance = gid
            .map(|g| crate::outline::advance(font, g, size))
            .unwrap_or_else(|| Length::from_em_per_mille(size, 500));
        *entry = (gid.unwrap_or(GlyphId::new(0)), advance);
    }
    out
}

/// 十进制位数（`0` 算 1 位）。
fn decimal_digits(mut n: usize) -> i32 {
    let mut digits = 1;
    while n >= 10 {
        n /= 10;
        digits += 1;
    }
    digits
}

/// 把脚注引用槽插进项流（T-016）。
///
/// 槽 = `Item::Penalty { width: reserve, cost: INF_PENALTY }`：宽度计入行宽/两端对齐，
/// 但**不可断**（代价 INF 让 KP 拒绝在此断行）。`slots` 返回 `(新项下标, 引用序号)`，
/// 供 [`place_line`] 回填"第几行、行内 x"。
///
/// 插入位置 = "该字节之前的第一个 `Box`"之前；字节落在段末之后时插在段末的
/// 强制断点项之前（仍属于末行）。
fn insert_ref_slots(
    items: &[Item],
    tokens: &[Token],
    footnotes: &[TextFootnote],
    reserve: Length,
) -> (Vec<Item>, Vec<(usize, usize)>) {
    if footnotes.is_empty() || reserve.milli() <= 0 {
        return (items.to_vec(), Vec::new());
    }
    // 引用按字节位置稳定排序（同一位置保持文档顺序）
    let mut ordered: Vec<(usize, usize)> = footnotes
        .iter()
        .enumerate()
        .map(|(ordinal, f)| (f.byte, ordinal))
        .collect();
    ordered.sort_by_key(|&(byte, ordinal)| (byte, ordinal));
    // 每个引用插到哪个原项之前
    let mut insert_before: Vec<(usize, usize)> = Vec::with_capacity(ordered.len());
    let mut next = 0usize;
    let mut token_index = 0usize;
    for (item_index, item) in items.iter().enumerate() {
        if matches!(item, Item::Box { .. }) {
            let start = tokens
                .get(token_index)
                .map(|t| t.cluster_start)
                .unwrap_or(usize::MAX);
            token_index += 1;
            while next < ordered.len() && ordered[next].0 <= start {
                insert_before.push((item_index, ordered[next].1));
                next += 1;
            }
        }
    }
    // 段末之后的引用：插在"段末零宽胶 + 强制断点"两项之前
    let end = items.len().saturating_sub(2);
    while next < ordered.len() {
        insert_before.push((end, ordered[next].1));
        next += 1;
    }
    let mut out: Vec<Item> = Vec::with_capacity(items.len() + insert_before.len());
    let mut slots: Vec<(usize, usize)> = Vec::with_capacity(insert_before.len());
    let mut cursor = 0usize;
    for (item_index, item) in items.iter().enumerate() {
        while cursor < insert_before.len() && insert_before[cursor].0 == item_index {
            slots.push((out.len(), insert_before[cursor].1));
            out.push(Item::Penalty {
                width: reserve,
                cost: kp::INF_PENALTY,
                flagged: false,
            });
            cursor += 1;
        }
        out.push(*item);
    }
    while cursor < insert_before.len() {
        slots.push((out.len(), insert_before[cursor].1));
        out.push(Item::Penalty {
            width: reserve,
            cost: kp::INF_PENALTY,
            flagged: false,
        });
        cursor += 1;
    }
    (out, slots)
}

/// pass 1 的脚注数据构建（T-016）：注文布局 + 上标数字表 + 槽宽。
///
/// 参数全部来自 [T-060](docs/dev/content-format-rules.md) §1（D-20 裁决）：
/// 注文 9pt / 行距 1.3× / 左对齐；上标 0.6× 正文字号、抬升 0.35× 正文字号。
fn build_note_section(
    note_texts: &[String],
    ref_total: usize,
    font: &FontRef<'_>,
    setup: &PageSetup,
    memo: &mut Vec<(Length, i32, KindMetrics)>,
    shaper: Option<&dyn Shaper>,
    mut shape_cache: Option<&mut crate::shape::cache::ShapeCache>,
) -> NoteSection {
    if note_texts.is_empty() && ref_total == 0 {
        return NoteSection::default();
    }
    // 注文字号 9pt、行距 1.3×（D-20 第 13 条）。
    let note_size = Length::from_milli(9_000);
    let metrics = metrics_memo(memo, font, note_size, 1300);
    let note_digits = digit_table(font, note_size);
    let digit_adv = note_digits[0].1;
    // 编号位数按**总注数**预留：每页编号 1..k 的位数 ≤ 总注数位数（每页重编号不超过总量）。
    let label_reserve = Length::from_milli(
        digit_adv
            .milli()
            .saturating_mul(decimal_digits(note_texts.len())),
    );
    let label_gap = Length::from_milli(digit_adv.milli() / 2);
    let text_offset = label_reserve + label_gap;
    let content_width = setup.content_width();
    let available = {
        let w = content_width - text_offset;
        if w.milli() > 0 {
            w
        } else {
            content_width
        }
    };
    // 上标引用参数（D-20 第 13 条 + content-format-rules §1 的上标行）。
    let ref_size = Length::from_em_per_mille(setup.body_size, 600);
    let ref_digits = digit_table(font, ref_size);
    let ref_reserve = Length::from_milli(
        ref_digits[0]
            .1
            .milli()
            .saturating_mul(decimal_digits(ref_total.max(1))),
    );
    let ref_style = RefStyle {
        size: ref_size,
        raise: Length::from_em_per_mille(setup.body_size, 350),
        reserve: ref_reserve,
        digits: ref_digits,
    };
    let mut notes = Vec::with_capacity(note_texts.len());
    let mut heights = Vec::with_capacity(note_texts.len());
    for text in note_texts {
        let layout = build_one_with_width(
            BlockId(0),
            BlockKind::Paragraph,
            text,
            font,
            setup,
            metrics,
            shaper,
            shape_cache.as_deref_mut(),
            available,
            false, // 注文左对齐（不两端对齐）
            &[],
            Length::ZERO,
        )
        .map(|(block, _refs)| NoteLayout {
            lines: block.lines,
            text: text.clone(),
        })
        .unwrap_or(NoteLayout {
            lines: Vec::new(),
            text: text.clone(),
        });
        let height = Length::from_milli(
            i32::try_from(layout.lines.len())
                .unwrap_or(i32::MAX)
                .saturating_mul(metrics.pitch.milli()),
        );
        notes.push(layout);
        heights.push(height);
    }
    NoteSection {
        notes,
        heights,
        metrics,
        label_reserve,
        label_gap,
        text_offset,
        note_digits,
        ref_style,
    }
}

/// 网格步长：文档里**所有用到**的行距的最大公约数。
///
/// 这样每种字号都**正好**占整数个网格行（A4 无覆盖时：15750 与 27000 → 2250，
/// 正文 7 行、标题 12 行），行距不被量化误差吃掉，基线又严格对齐同一条网格。
///
/// v3 时调用点传的就是 `[正文行距, 标题行距]` 两项 —— 与旧的两参数版本逐位相同。
/// v4 起块级 `line_height` 会把新的行距追加进来（gcd 只会变小 → 网格更细，
/// 仍能整除每一条行距，基线仍全部落在网格上）。
fn grid_pitch(pitches: &[Length]) -> Length {
    let mut x: u32 = 0;
    for p in pitches {
        let mut y = p.milli().unsigned_abs();
        while y != 0 {
            let t = x % y;
            x = y;
            y = t;
        }
    }
    Length::from_milli(if x == 0 { 1 } else { x as i32 })
}

/// 行内一个可定位单元：字形（按 token 取步进）或间隙（胶/惩罚点的固定宽）。
enum Unit {
    /// 一个 token 下标
    Glyph(usize),
    /// 一段间隙：自然宽 + 可伸 + 可缩
    Gap {
        /// 自然宽
        width: Length,
        /// 可伸量
        stretch: Length,
        /// 可缩量
        shrink: Length,
        /// 这是脚注引用槽（T-016）时：引用序号；用于回填落点 x
        slot: Option<usize>,
    },
}

/// 把 `items[from..to]` 摆成一行字形（非末行两端对齐，把行精确撑到版心宽）。
///
/// 返回 `(实现宽度, 字形, 下一个 token 下标)`。宽度与 x 在同一遍里累加出来，
/// 所以"行宽"与"末字右边缘"不可能互相打架。
///
/// # advance 与位置分离（ADR-0018 第 2 项，T-22）
///
/// 每个字形的落点是 `笔位 + x_offset`，而**笔位只由 `adv` 推进**：
///
/// ```text
/// x_i    = pen + x_offset_i      ← 只挪落点
/// pen   += adv_i                 ← 行宽/两端对齐只认这一项
/// ```
///
/// 三条推论（`tests/shape_wire.rs` 与本文 `tests` 模块钉着）：
///
/// 1. **行宽不含 `x_offset`**。把 offset 算进行宽等于改了字距度量，会让
///    "末字右边缘 == 版心宽"这条精确等式（累计取整的望远镜和）失效；
/// 2. **`x_offset` 不参与两端对齐的余量摊派**：余量只按胶的可伸量摊，offset
///    是字形的固有位移；
/// 3. **`y_offset` 走基线方向**：`GlyphBox::baseline` 存的是"相对本行基线的位移"
///    （y 向下为正，所以向上贴的 mark 是**负**的 `y_offset`）。页级基线由 pass 2
///    决定，它今天把这个字段统一覆写成行基线（`layout/stack.rs`：渲染器读
///    `Line::baseline`，不读字形基线）——**所以附标的纵向位移目前到不了渲染层**，
///    这是 T-22 明确记下的缺口（要修得给 `GlyphBox` 加字段并改 `render/`，
///    两个都不在本任务的 owner 区，留给 T-23/T-41）。
///
/// 对齐用**累计取整**而不是逐胶取整：第 k 个胶拿到的余量是
/// `⌊S_k·d/S⌋ − ⌊S_{k−1}·d/S⌋`（`S_k` = 前 k 个胶的可伸量累计，`d` = 本行缺口）。
/// 逐胶取整每个胶最多丢 1 毫点，40 个胶就是 40 毫点，末字右边缘永远差一截；
/// 累计取整把这个和**望远镜式**收掉：Σ 余量恰好 == d（末字右边缘 == 版心宽，精确相等）。
#[allow(clippy::too_many_arguments)] // 行内定位的全部输入（项流/记法/区间/带宽/伸缩比/引用槽）
fn place_line(
    items: &[Item],
    tokens: &[Token],
    from_item: usize,
    to_item: usize,
    from_token: usize,
    measure_width: Length,
    ratio: Option<i32>,
    slots: &[(usize, usize)],
) -> (Length, Vec<GlyphBox>, usize, Vec<(usize, Length)>) {
    // 1) 单元流：Box → 字形（与 token 同序），Glue/Penalty → 间隙
    let mut units: Vec<Unit> = Vec::new();
    let mut ti = from_token;
    if let Some(slice) = items.get(from_item..to_item) {
        for (offset, it) in slice.iter().enumerate() {
            // 本项在**全 items** 里的下标（引用槽的表按全下标记）
            let item_index = from_item + offset;
            match *it {
                Item::Box { .. } => {
                    units.push(Unit::Glyph(ti));
                    ti += 1;
                }
                Item::Glue {
                    width,
                    stretch,
                    shrink,
                } => units.push(Unit::Gap {
                    width,
                    stretch,
                    shrink,
                    slot: None,
                }),
                Item::Penalty { width, .. } => {
                    // 禁则惩罚点会带一段固定宽（中西文间距）；它不可伸不可缩
                    // T-016：脚注引用槽也是 Penalty（INF 不可断），但它的宽度要占位，
                    // 且要记住"这一项是哪个引用序号"以便回填落点 x。
                    let slot = slots
                        .binary_search_by_key(&item_index, |&(index, _)| index)
                        .ok()
                        .map(|position| slots[position].1);
                    if width.milli() != 0 || slot.is_some() {
                        units.push(Unit::Gap {
                            width,
                            stretch: Length::ZERO,
                            shrink: Length::ZERO,
                            slot,
                        });
                    }
                }
            }
        }
    }
    // 2) 行尾间隙丢弃（TeX：断点处的胶不占位；行尾空白因此不留空位）
    //    T-016：脚注引用槽**不能**被当行尾胶丢掉（段末引用必须仍然落版）。
    while matches!(units.last(), Some(Unit::Gap { slot: None, .. })) {
        units.pop();
    }
    if units.is_empty() {
        return (Length::ZERO, Vec::new(), ti, Vec::new());
    }

    // 3) 自然宽 / 可伸 / 可缩
    let mut natural = Length::ZERO;
    let mut stretch_total = Length::ZERO;
    let mut shrink_total = Length::ZERO;
    for u in &units {
        match *u {
            Unit::Glyph(t) => {
                if let Some(tok) = tokens.get(t) {
                    natural += tok.adv;
                }
            }
            Unit::Gap {
                width,
                stretch,
                shrink,
                ..
            } => {
                natural += width;
                stretch_total += stretch;
                shrink_total += shrink;
            }
        }
    }

    // 4) 本行要摊掉的量（T1）：末行 parfillskip（None）不伸不缩；
    //    单字行没有胶 → stretch_total == 0 → 也不拉伸
    let mut extra = Length::ZERO;
    match ratio {
        Some(r) if r > 0 && stretch_total.milli() > 0 => {
            let mut d = measure_width - natural;
            if d.milli() < 0 {
                d = Length::ZERO;
            }
            if d > stretch_total {
                d = stretch_total;
            }
            extra = d;
        }
        Some(r) if r < 0 && shrink_total.milli() > 0 => {
            let mut d = natural - measure_width;
            if d.milli() < 0 {
                d = Length::ZERO;
            }
            if d > shrink_total {
                d = shrink_total;
            }
            extra = Length::ZERO - d;
        }
        _ => {}
    }

    // 5) 定位：累计取整把余量精确摊到每个胶上
    let s_total = stretch_total.milli() as i64;
    let total = extra.milli() as i64;
    let mut acc_weight = 0i64;
    let mut acc_extra = 0i64;
    let mut x = Length::ZERO;
    let mut out: Vec<GlyphBox> = Vec::with_capacity(units.len());
    // T-016：引用槽的落点 = 槽宽**之前**的笔位
    let mut slot_xs: Vec<(usize, Length)> = Vec::new();
    for u in &units {
        match *u {
            Unit::Glyph(t) => {
                if let Some(tok) = tokens.get(t) {
                    out.push(GlyphBox {
                        gid: GlyphId::new(tok.gid),
                        ch: tok.ch,
                        // 落点 = 笔位 + x_offset（offset 不进笔位，见函数文档三条推论）
                        x: x + tok.x_offset,
                        // 基线方向：y 向下为正，HarfBuzz 的 y_offset 向上为正 → 取负。
                        // 存的是"相对本行基线的位移"，页级基线由 pass 2 决定（见文档）。
                        baseline: Length::ZERO - tok.y_offset,
                        advance: tok.adv,
                        size: tok.size,
                        // T-E1：簇区间从 Token 原样带到 GlyphBox（编辑层 hit_test 的唯一依据）。
                        // `Token` 用 usize 是 `str` 切片的自然单位；这里按规格收窄成 u32。
                        // 收窄是**设计内**的：块文本 > 4 GiB 时排版早就撞上其它预算，
                        // 且 `LayoutResult` 的每字形元数据要跨端逐字节稳定，不用 usize。
                        cluster_start: tok.cluster_start as u32,
                        cluster_end: tok.cluster_end as u32,
                    });
                    // 只有 advance 推进笔位：行宽因此与 offset 无关
                    x += tok.adv;
                }
            }
            Unit::Gap {
                width,
                stretch,
                slot,
                ..
            } => {
                if let Some(ordinal) = slot {
                    slot_xs.push((ordinal, x));
                }
                let mut w = width.milli() as i64;
                if total != 0 && s_total > 0 && stretch.milli() > 0 {
                    acc_weight += stretch.milli() as i64;
                    let upto = acc_weight.saturating_mul(total) / s_total;
                    w += upto - acc_extra;
                    acc_extra = upto;
                }
                x += Length::from_milli(w as i32);
            }
        }
    }
    (x, out, ti, slot_xs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 仓库自带的样张语料（不新增夹具：跑的就是生产输入）。
    fn corpora() -> [(&'static str, &'static str); 2] {
        [
            (
                "lesson-3p",
                include_str!("../../../../docs/sample/lesson-3p.txt"),
            ),
            ("lesson", include_str!("../../../../docs/sample/lesson.txt")),
        ]
    }

    fn font_bytes() -> Vec<u8> {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        std::fs::read(p).unwrap_or_default()
    }

    /// **零高度行造不出来，就在映射这一层造**：手工记一个"产不出行的断点"。
    ///
    /// 这正是将来会破掉旧 `debug_assert_eq!(lines.len(), breaks.len())` 的输入
    /// （公式空行、表格空行、任何零高度盒子）。断言两件事：
    /// 1. 映射如实记下"该断点之前有几行"（而不是把人骗回"断点号 == 行号"）；
    /// 2. 孤寡行判据在**行空间**下给出的裁决是正确的，而在断点空间下会放行一个寡行。
    #[test]
    fn test_break_to_line_zero_height_break() {
        let mut map = BreakToLine::new();
        map.note_line(); // 断点 0 → 行 0
        map.note_line(); // 断点 1 → 行 1
        map.note_empty(); // 断点 2 → 零高度：一行都排不下
        map.note_line(); // 断点 3 → 行 2
        assert_eq!(map.prefix, vec![0, 1, 2, 2, 3], "记账形状");
        assert_eq!(map.total_lines(), 3, "总行数 == 真实行数，不是断点数 4");

        assert_eq!(map.lines_before_break(0), 0);
        assert_eq!(map.lines_before_break(1), 1);
        assert_eq!(map.lines_before_break(2), 2);
        assert_eq!(map.lines_before_break(3), 2, "断点 2 之前只有 2 行");
        assert_eq!(map.lines_before_break(4), 3, "越界夹到总行数");

        // 单调**不减**：零高度断点让相邻两项相等，这是它的合法输入
        //（严格递增只对"每个断点恰好一行"成立，见下一个测试）。
        assert!(map.prefix.windows(2).all(|w| w[0] <= w[1]), "必须单调不减");
        assert_eq!(
            map.break_of_line(2),
            3,
            "第 2 行来自断点 3（断点 2 没产出行）"
        );
        for line in 0..map.total_lines() {
            assert_eq!(
                map.split_point(line),
                line,
                "行 {line}：断点→行号往返必须恒等"
            );
        }

        // 负控制：拿断点数当行数，判据会**放行**一个寡行（3 行的段落只剩 1 行）。
        assert!(
            crate::page::para_split_allowed(4, 2, 2, 2),
            "断点空间下 para_split_allowed(4, 2) 为真——这就是错判的来源"
        );
        assert!(
            !crate::page::para_split_allowed(map.total_lines(), map.split_point(2), 2, 2),
            "行空间下 3 行段落在第 2 行后切开只剩 1 行，必须拒绝"
        );
    }

    #[test]
    fn test_break_to_line_empty_and_clamp() {
        let map = BreakToLine::new();
        assert_eq!(map.prefix, vec![0], "空映射 == 一个断点都没有");
        assert_eq!(map.total_lines(), 0);
        assert_eq!(map.lines_before_break(0), 0);
        assert_eq!(map.lines_before_break(9), 0, "越界夹到总行数");
        assert_eq!(map.break_of_line(0), 0);
    }

    /// **内部转调是精确的**（I2 的 crate 内证据）：`build_blocks`（旧入口）与等价的
    /// `build_flows([Flow::Text…])` 必须逐字段相同（`items` + `grid`）。
    ///
    /// 集成测试 `tests/two_pass_identity.rs` 证的是"公开 API 的产物等于改前固定期望"；
    /// 这条证的是"新入口不是另写的一条实现"——两者一起才排除"转调时丢字段/改顺序"。
    #[test]
    fn test_build_blocks_forwards_to_build_flows() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return; // 字体未就绪时跳过
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let setup = PageSetup::a4_default();
        let paras = crate::layout::paragraphs_from_text(include_str!(
            "../../../../docs/sample/lesson-3p.txt"
        ));
        let via_old = build_blocks(&paras, &[], &font, &setup, 0);
        let flows: Vec<Flow> = paras
            .iter()
            .enumerate()
            .map(|(i, (kind, text))| Flow::Text {
                id: BlockId(i as u32),
                kind: *kind,
                text: text.clone(),
                footnotes: Vec::new(),
            })
            .collect();
        let via_new = build_flows(&flows, &[], &font, &setup, &[]);
        assert_eq!(
            via_old, via_new,
            "build_blocks 必须精确转调 build_flows（items + grid 逐字段相同）"
        );
        // 反空转：语料必须真的产出 19 个盒子（与既有单元测试的 19 块/108 行同源），
        // 且旧入口每一项都是行盒。
        assert_eq!(via_new.items.len(), 19);
        assert!(
            via_new
                .items
                .iter()
                .all(|it| matches!(it, BuiltItem::Lines(_))),
            "旧入口的每一项都必须是行盒（其他变体的构造点属 T-014/T-015/T-017）"
        );
    }

    /// 生产语料上的**实测**：今天每个断点恰好产出一行（映射严格递增 + 恒等）。
    ///
    /// 这条断言就是那份"隐式假设"的正文：旧代码用一个 `debug_assert_eq!` 钉它，
    /// 现在钉在这里——**在测试里钉等价关系，在运行期用映射吸收不等价**。
    #[test]
    fn test_break_to_line_identity_on_production_corpora() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return; // 字体未就绪时跳过（bootstrap.sh 会拉）
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let setup = PageSetup::a4_default();
        let mut blocks_checked = 0usize;
        let mut lines_checked = 0usize;
        for (name, text) in corpora() {
            let paras = crate::layout::paragraphs_from_text(text);
            let built = build_blocks(&paras, &[], &font, &setup, 0);
            // 旧入口的每一项都必须是行盒（`BuiltItem::Lines`），且就是改前的 `BuiltBlock`：
            // 非行盒变体的构造点属 T-014/T-015/T-017，本任务不产。
            let blocks: Vec<&BuiltBlock> = built
                .items
                .iter()
                .filter_map(|it| match it {
                    BuiltItem::Lines(b) => Some(b),
                    _ => None,
                })
                .collect();
            assert!(!blocks.is_empty(), "{name}：至少产出一个盒子");
            assert_eq!(
                blocks.len(),
                built.items.len(),
                "{name}：旧入口的每一项都必须是行盒（零行为）"
            );
            for b in blocks {
                let n = b.lines.len();
                let p = &b.break_to_line.prefix;
                assert_eq!(
                    p.len(),
                    n + 1,
                    "{name} 块 {:?}：断点数必须等于行数（今天生产路径的实测）",
                    b.id
                );
                assert_eq!(p.first().copied(), Some(0), "首项必须为 0");
                assert_eq!(p.last().copied(), Some(n), "末项必须 == lines.len()");
                assert!(
                    p.windows(2).all(|w| w[1] == w[0] + 1),
                    "{name} 块 {:?}：必须严格递增（每个断点恰好一行）",
                    b.id
                );
                // 内容是逐项的：映射必须恰好等于 [0,1,2,…,行数]（每断点恰好一行时的唯一正确形态）
                let expected: Vec<usize> = (0..=n).collect();
                assert_eq!(
                    b.break_to_line.debug_prefix(),
                    expected.as_slice(),
                    "映射必须逐项等于 0..=行数（块 {id}）",
                    id = b.id.0
                );
                for line in 0..n {
                    assert_eq!(
                        b.break_to_line.split_point(line),
                        line,
                        "{name} 块 {:?} 第 {line} 行：往返必须恒等",
                        b.id
                    );
                }
                blocks_checked += 1;
                lines_checked += n;
            }
        }
        // 防空转：语料的**具体规模**被钉死（内容断言，不是阈值）
        //
        // 2026-12-13 重 bless（T-044/T-047）：lesson-3p 109 → 108 行。
        // 有意的排版行为变更——连续标点（`）。`/`），` 等 17 处）挤压后行宽变窄，
        // KP 的断点前移，整份样张少一行；块数不变（25），内容不变。
        // 这不是回归：映射不变量（断点数==行数、逐行恒等）在上面逐块断言。
        assert_eq!(
            (blocks_checked, lines_checked),
            (25usize, 118usize),
            "语料规模变了：应重新核对（lesson-3p 19 块/108 行 + lesson 6 块/10 行）"
        );
    }

    /// `place_line` 的 **advance / 位置分离**（ADR-0018 第 2 项，T-22）。
    ///
    /// 三条推论逐条钉住（任务书 Step 3 + spec §3.3.2 判据 2/3）：
    /// 1. 落点 = 笔位 + `x_offset`，笔位只由 `adv` 推进；
    /// 2. **行宽只由 `adv` 决定**——把 offset 算进行宽会让"末字右边缘 == 版心宽"失效；
    /// 3. `y_offset` 走基线方向，且**向上为正**（y 向下为正的坐标系里取负）。
    ///
    /// 用**合成 token** 而不是真字体：这条测试要证明的是几何恒等式，
    /// 让字体度量进来只会让断言更难读（真字体的用例在 `tests/shape_wire.rs`）。
    #[test]
    fn test_place_line_mark_offsets_do_not_touch_line_width() {
        // 基字：advance 1000；mark：advance 0、向左上贴（x_off = −300, y_off = +500）
        let tokens = vec![
            Token {
                ch: '基',
                gid: 1,
                adv: Length::from_milli(1_000),
                size: Length::from_milli(10_500),
                ..Token::default()
            },
            Token {
                ch: '\u{0301}',
                gid: 2,
                adv: Length::ZERO,
                size: Length::from_milli(10_500),
                x_offset: Length::from_milli(-300),
                y_offset: Length::from_milli(500),
                ..Token::default()
            },
        ];
        let items = vec![
            Item::Box {
                width: Length::from_milli(1_000),
            },
            Item::Box {
                width: Length::ZERO,
            },
        ];
        let (width, glyphs, next, slot_xs) = place_line(
            &items,
            &tokens,
            0,
            items.len(),
            0,
            Length::from_milli(1_000),
            None,
            &[],
        );
        assert!(slot_xs.is_empty(), "没有引用槽时不许产出落点");

        assert_eq!(next, 2, "两个 Box 必须消费两个 token");
        assert_eq!(glyphs.len(), 2, "一个字形成一个字形盒");
        // 1) 落点 = 笔位 + x_offset
        assert_eq!(glyphs[0].x, Length::ZERO, "基字落在笔位上");
        assert_eq!(
            glyphs[1].x,
            Length::from_milli(700),
            "mark 的落点必须是 1000 + (−300) = 700"
        );
        // 2) 行宽**不含** offset：Σ adv = 1000
        assert_eq!(
            width,
            Length::from_milli(1_000),
            "行宽必须只由 advance 决定（offset 进了行宽，末字右边缘就不再等于版心宽）"
        );
        // 3) baseline 方向：y 向下为正，向上的 y_offset 取负
        assert_eq!(glyphs[0].baseline, Length::ZERO, "无附标的字形没有基线位移");
        assert_eq!(
            glyphs[1].baseline,
            Length::from_milli(-500),
            "mark 必须画在基线**上方** 500 milli（= y_offset 取负）"
        );

        // 负控制：把 offset 清零，行宽与基字位置都不许变（否则说明 offset 混进了笔位）
        let mut flat = tokens.clone();
        if let Some(t) = flat.get_mut(1) {
            t.x_offset = Length::ZERO;
            t.y_offset = Length::ZERO;
        }
        let (width2, glyphs2, _, _) = place_line(
            &items,
            &flat,
            0,
            items.len(),
            0,
            Length::from_milli(1_000),
            None,
            &[],
        );
        assert_eq!(width2, width, "offset 清零不许改变行宽");
        assert_eq!(
            glyphs2[1].x,
            Length::from_milli(1_000),
            "清零后 mark 回到笔位"
        );
        assert_eq!(glyphs2[1].baseline, Length::ZERO, "清零后无基线位移");

        // 两端对齐：余量只摊给胶，mark 的落点仍 = 新笔位 + 原 offset，
        // 且末字右边缘**精确**等于版心宽（累计取整的望远镜和）。
        let stretch_items = vec![
            Item::Box {
                width: Length::from_milli(1_000),
            },
            Item::Glue {
                width: Length::ZERO,
                stretch: Length::from_milli(1_000),
                shrink: Length::ZERO,
            },
            Item::Box {
                width: Length::ZERO,
            },
        ];
        let (width3, glyphs3, _, _) = place_line(
            &stretch_items,
            &tokens,
            0,
            stretch_items.len(),
            0,
            Length::from_milli(2_000),
            Some(1_000),
            &[],
        );
        assert_eq!(
            width3,
            Length::from_milli(2_000),
            "两端对齐后行宽必须**精确**等于版心宽"
        );
        assert_eq!(
            glyphs3[1].x,
            Length::from_milli(1_700),
            "mark 落点 = 拉伸后的笔位 2000 + (−300)"
        );
        assert_eq!(
            glyphs3[1].baseline,
            Length::from_milli(-500),
            "两端对齐不许影响基线位移"
        );
    }
}
