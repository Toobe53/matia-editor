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
use skrifa::{FontRef, GlyphId};

use super::{first_baseline, line_pitch, BlockId, BlockKind, GlyphBox, Line, PageSetup};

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
    /// 行（`glyphs[i].baseline` 与 `baseline` 均为 0，由 pass 2 填）
    ///
    /// 下标 == 旧实现的断点下标 `bi`：生产 tokenizer 的每个断点都产出至少一个字形
    /// （合法断点必须落在 `Box` 之前，末断点是段末强制惩罚点；
    /// `kp::emergency_breaks` 也显式跳过空区间），所以"行号 ↔ 断点号"是 1:1。
    /// pass 2 的孤寡行判据（`para_split_allowed(total, bi, ..)`）依赖这条关系。
    pub(crate) lines: Vec<Line>,
    /// 行度量
    pub(crate) metrics: KindMetrics,
}

/// pass 1 的一次完整产出：盒子序列 + 它们共用的基线网格。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BuiltBlocks {
    /// 盒子（按文档顺序）
    pub(crate) blocks: Vec<BuiltBlock>,
    /// 基线网格（T3）：全文档所有页共用一份；由字体度量导出，pass 2 不再算
    pub(crate) grid: Grid,
}

/// 文本 → 盒子序列。
///
/// `id_offset` 保证跨版式同一块同 id（`layout_slides` 逐块调用时用）。
/// 缺字/空白段落不产盒子（PRD §7.1：空章节不产生空行）。
pub(crate) fn build_blocks(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
    id_offset: u32,
) -> BuiltBlocks {
    // T2：字体行度量（hhea ascent/descent）→ 名义行距与实际行距
    let body = kind_metrics(font, setup, setup.body_size);
    let heading = kind_metrics(font, setup, setup.heading_size);
    // T3：网格 = 基点 + 步长；原点取正文首基线（含行距上半份）
    let origin = first_baseline(Length::ZERO, body.pitch, body.ascent, body.descent);
    let grid = Grid::new(grid_pitch(body.pitch, heading.pitch), origin);

    let mut out: Vec<BuiltBlock> = Vec::with_capacity(blocks.len());
    for (block_seq, (kind, text)) in blocks.iter().enumerate() {
        let kind = *kind;
        let metrics = match kind {
            BlockKind::Heading1 => heading,
            BlockKind::Paragraph => body,
        };
        let id = BlockId(id_offset + block_seq as u32);
        if let Some(b) = build_one(id, kind, text, font, setup, metrics) {
            out.push(b);
        }
    }
    BuiltBlocks { blocks: out, grid }
}

/// 一类块的行度量（字号 → hhea 度量 → 行距）。
fn kind_metrics(font: &FontRef<'_>, setup: &PageSetup, size: Length) -> KindMetrics {
    let (ascent, descent) = crate::outline::vertical_metrics(font, size);
    KindMetrics {
        size,
        ascent,
        descent,
        pitch: line_pitch(setup, size, ascent, descent),
    }
}

/// 一个块：tokenize → 断行 → 行内定位。返回 `None` 表示不产盒子。
fn build_one(
    id: BlockId,
    kind: BlockKind,
    text: &str,
    font: &FontRef<'_>,
    setup: &PageSetup,
    metrics: KindMetrics,
) -> Option<BuiltBlock> {
    let size = metrics.size;
    let em = size;

    // 1) 统一 tokenizer（T4）：字形 → Token，禁则/中西文间距在 token 层落地
    let mut measure = |c: char| -> Option<Length> {
        crate::outline::glyph_for(font, c).map(|g| crate::outline::advance(font, g, size))
    };
    let (items, mut tokens) =
        crate::line::tokenize_items(text, em, setup.content_width(), &mut measure);
    // 字形号由字体层回填（`line/` 不认识字体）
    for t in &mut tokens {
        if let Some(g) = crate::outline::glyph_for(font, t.ch) {
            t.gid = g.to_u32();
        }
    }
    if tokens.is_empty() {
        return None; // 全是缺字/空白：不产出空块（PRD §7.1）
    }

    // 2) 断行（真实度量）。收敛判据：非末行必须填到版心 0.5% 内，
    //    否则换更宽的宽容度重排（ADR-0012）。
    let mut breaks = kp::break_items_converged(&items, setup.content_width(), 3000);
    if breaks.is_empty() {
        // 无可行断点（单个字形比行宽还宽）：按项硬切，绝不丢内容（PRD §9.4）
        breaks = kp::emergency_breaks(&items, setup.content_width());
    }
    if breaks.is_empty() {
        return None;
    }

    // 3) 行内定位：非末行两端对齐（T1），宽度与字形 x 在同一遍里累加出来。
    //    基线**不在这里定**——它取决于该行落在哪一页，是 pass 2 的事。
    let mut lines: Vec<Line> = Vec::with_capacity(breaks.len());
    let mut from_item = 0usize;
    let mut from_token = 0usize;
    for (bi, b) in breaks.iter().enumerate() {
        // 断在胶上时胶被丢弃（TeX 行为），行首从胶后一项算起
        let line_from = kp::line_start(&items, from_item);
        from_item = b.item;
        // 末行有 \parfillskip：不伸不缩（T1：末行不拉伸）
        let ratio = if bi + 1 == breaks.len() {
            None
        } else {
            Some(b.ratio_permille)
        };
        let (line_width, line_glyphs, next_token) = place_line(
            &items,
            &tokens,
            line_from,
            b.item,
            from_token,
            setup.content_width(),
            ratio,
        );
        from_token = next_token;
        if line_glyphs.is_empty() {
            continue; // 两个断点之间没有字形：不产出空行
        }
        lines.push(Line {
            glyphs: line_glyphs,
            baseline: Length::ZERO, // 由 pass 2 统一赋值
            width: line_width,
            badness: b.badness,
        });
    }
    if lines.is_empty() {
        return None;
    }
    // 1:1 不变量的最后一道闸：空行会让行号与断点号错位，pass 2 的孤寡行判据即失真。
    // 生产路径上不可能触发（见 `lines` 字段的文档），触发即说明断行层改了约定。
    debug_assert_eq!(
        lines.len(),
        breaks.len(),
        "每个断点必须恰好产出一行（pass 2 用行号当断点号）"
    );

    Some(BuiltBlock {
        id,
        kind,
        lines,
        metrics,
    })
}

/// 网格步长：正文行距与标题行距的最大公约数。
///
/// 这样两种字号都**正好**占整数个网格行（A4：15750 与 27000 → 2250，
/// 正文 7 行、标题 12 行），行距不被量化误差吃掉，基线又严格对齐同一条网格。
fn grid_pitch(body_pitch: Length, heading_pitch: Length) -> Length {
    let (mut x, mut y) = (
        body_pitch.milli().unsigned_abs(),
        heading_pitch.milli().unsigned_abs(),
    );
    while y != 0 {
        let t = x % y;
        x = y;
        y = t;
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
    },
}

/// 把 `items[from..to]` 摆成一行字形（非末行两端对齐，把行精确撑到版心宽）。
///
/// 返回 `(实现宽度, 字形, 下一个 token 下标)`。宽度与 x 在同一遍里累加出来，
/// 所以"行宽"与"末字右边缘"不可能互相打架。
///
/// 对齐用**累计取整**而不是逐胶取整：第 k 个胶拿到的余量是
/// `⌊S_k·d/S⌋ − ⌊S_{k−1}·d/S⌋`（`S_k` = 前 k 个胶的可伸量累计，`d` = 本行缺口）。
/// 逐胶取整每个胶最多丢 1 毫点，40 个胶就是 40 毫点，末字右边缘永远差一截；
/// 累计取整把这个和**望远镜式**收掉：Σ 余量恰好 == d（末字右边缘 == 版心宽，精确相等）。
fn place_line(
    items: &[Item],
    tokens: &[Token],
    from_item: usize,
    to_item: usize,
    from_token: usize,
    measure_width: Length,
    ratio: Option<i32>,
) -> (Length, Vec<GlyphBox>, usize) {
    // 1) 单元流：Box → 字形（与 token 同序），Glue/Penalty → 间隙
    let mut units: Vec<Unit> = Vec::new();
    let mut ti = from_token;
    if let Some(slice) = items.get(from_item..to_item) {
        for it in slice {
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
                }),
                Item::Penalty { width, .. } => {
                    // 禁则惩罚点会带一段固定宽（中西文间距）；它不可伸不可缩
                    if width.milli() != 0 {
                        units.push(Unit::Gap {
                            width,
                            stretch: Length::ZERO,
                            shrink: Length::ZERO,
                        });
                    }
                }
            }
        }
    }
    // 2) 行尾间隙丢弃（TeX：断点处的胶不占位；行尾空白因此不留空位）
    while matches!(units.last(), Some(Unit::Gap { .. })) {
        units.pop();
    }
    if units.is_empty() {
        return (Length::ZERO, Vec::new(), ti);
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
    for u in &units {
        match *u {
            Unit::Glyph(t) => {
                if let Some(tok) = tokens.get(t) {
                    out.push(GlyphBox {
                        gid: GlyphId::new(tok.gid),
                        ch: tok.ch,
                        x,
                        baseline: Length::ZERO, // 由调用方统一赋值
                        advance: tok.adv,
                        size: tok.size,
                    });
                    x += tok.adv;
                }
            }
            Unit::Gap { width, stretch, .. } => {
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
    (x, out, ti)
}
