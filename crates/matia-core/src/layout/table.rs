// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! pass 1 的表格盒构建（T-015 / B-07 / TD-01b）：`Table` 节点 → [`TableBox`]。
//!
//! ## v1 的范围（明确不做，见 T-015 任务书）
//!
//! - **单元格单行**：单元格文本不换行。超长文本按"列宽压到版心"处理，不 panic；
//! - **不支持** `colspan` / `rowspan`（`props` 通道尚未承载，跨页表也不允许 rowspan）、
//!   `TableCaption` / `TableNote`（题注绑定与独立字号是后续任务）；
//! - **不支持嵌套表**（单元格里再放表，M2 前禁止）。
//!
//! ## 列宽算法（`docs/dev/engine-capability-spec.md` §1.3 的 Table 行）
//!
//! 先按单元格单行文本的 advance 求每列 **max-内容宽**，再归一化到版心：
//!
//! 1. 总和 ≤ 版心宽 → 每列取 max-内容宽，余量给**最后一列**；
//! 2. 超出 → 按 `max-内容宽 / 总和` 比例压缩到版心宽，每列不低于
//!    [`MIN_COL_EM`] 个全角字宽（= 2 em）；
//! 3. 连最小列宽都放不下（极端窄页）→ 均匀分。
//!
//! **不变量**：`sum(widths) == setup.content_width()`（整数分配，余数给最后一列）。
//! 这条等式是 `TableBox::widths` 的文档承诺，也是 `tests/table_split.rs` 的 T2 判据之一。
//!
//! ## 行高
//!
//! `行高 = max(单元格行高, 表格最小行高)`。v1 所有单元格用正文字号/行距，
//! 所以行高恒等于正文行距（`KindMetrics::pitch`）——这也是 pass 2 能像普通行一样
//! 逐行贴网格的前提。
#![deny(missing_docs)]

use skrifa::{FontRef, GlyphId};

use crate::doc::Tree;
use crate::geom::Length;

use super::build::{BreakToLine, BuiltBlock, KindMetrics, TableMeta};
use super::{
    line_pitch_at, BlockId, BlockKind, GlyphBox, Line, PageSetup, TableBox, TableCellBox,
    TableRowBox,
};

/// 表格切片两侧至少保留的行数（`page::table_split_allowed` 的 `min_side`）。
///
/// 产品值未定（`engine-capability-spec.md` §7-⑤），先写死 2：与孤寡行阈值同口径，
/// 且保证**任何合法切点两侧都至少 2 行**——T3 的"孤行段不出现 1 行片段"由此成立。
/// 表格总行数 `< 2 * min_side` 时不存在合法切点，整表下移（见 `stack.rs` 的分页循环）。
pub(crate) const TABLE_MIN_SIDE: usize = 2;

/// 三线表框线的线宽 / 占高 = **1 pt**（`1000` 毫点）。
///
/// 来源：D-20 第 15 条只裁决了**样式**（默认三线表：顶线/表头下线/底线，无竖线无内部
/// 横线，见 `docs/dev/content-format-rules.md` §3），**未给线宽产品值**。实现按 1 pt
/// 落地（细线、正文 10.5 pt 下约 0.1 倍字号），产品若改线宽只改这一处。
///
/// 这个厚度同时也是 `PageItem::Rule` 的**占高**：`stack.rs` 的规划阶段把它加进
/// `PageCursor::used`，所以框线不会压住表格行内容、并且参与分页（见 `Placement::rules`）。
pub(crate) const TABLE_RULE_THICKNESS: Length = Length::from_milli(1_000);

/// 最小列宽（以全角字宽计）：2 个全角字。
pub(crate) const MIN_COL_EM: i32 = 2;

/// 表盒构建参数（从 `PageSetup` + 字体度量导出，纯整数）。
///
/// 单独成结构是为了**可测**：单元测试可以换 `content_width` / `min_row_height` /
/// `min_col_width` 覆盖列宽/行高的分支，而不必改 `PageSetup` 契约（只增不删）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TableOptions {
    /// 单元格字号
    pub(crate) size: Length,
    /// 行距千分比
    pub(crate) permille: i32,
    /// 可用宽（版心宽）
    pub(crate) content_width: Length,
    /// 表格最小行高（正文行距；`max(单元格行高, 本值)`）
    pub(crate) min_row_height: Length,
    /// 最小列宽（2 个全角字宽）
    pub(crate) min_col_width: Length,
}

impl TableOptions {
    /// 从 `PageSetup` + 字体度量导出参数（A4 默认：单元格字号 = 正文字号）。
    pub(crate) fn for_setup(setup: &PageSetup, font: &FontRef<'_>) -> Self {
        let size = setup.body_size;
        let permille = setup.line_height_permille;
        let (ascent, descent) = crate::outline::vertical_metrics(font, size);
        let pitch = line_pitch_at(size, permille, ascent, descent);
        Self {
            size,
            permille,
            content_width: setup.content_width(),
            min_row_height: pitch,
            min_col_width: size * MIN_COL_EM,
        }
    }
}

/// 单元格文本：优先节点自身的 `text`；为空时拼**直接子节点**的 `text`（不加分隔符）。
///
/// 与 `paragraphs_indexed` 的聚合规则有意的差别：那里用**空格**连接，这里**不加**
/// 分隔符——单元格是"一格一个字符串"，多插一个空格会改变文本层内容。
pub(crate) fn cell_text(tree: &Tree, cell_index: usize) -> String {
    let Some(node) = tree.nodes.get(cell_index) else {
        return String::new();
    };
    if !node.text.is_empty() {
        return node.text.clone();
    }
    let mut out = String::new();
    for child in &tree.nodes {
        if child.parent == Some(cell_index) && !child.text.is_empty() {
            out.push_str(&child.text);
        }
    }
    out
}

/// 单行文本的 advance（求和）：单元格文本不进断行器，只量总宽。
///
/// 缺字（`glyph_for` 返回 `None`）按 `0` 计宽、字形编号落 0（notdef 方框）——
/// 与文本路径"缺字不 panic"的处置一致，且不因一个缺字把整列宽度算错成字体默认值。
fn text_advance(font: &FontRef<'_>, size: Length, text: &str) -> Length {
    let mut w = Length::ZERO;
    for c in text.chars() {
        if let Some(g) = crate::outline::glyph_for(font, c) {
            w += crate::outline::advance(font, g, size);
        }
    }
    w
}

/// 列宽算法（纯函数，整数分配；`sum(result) == available`，余数给最后一列）。
///
/// 见模块文档的三步规则。`available` 为 0 时返回全 0（列宽和仍等于 available）。
pub(crate) fn column_widths(
    max_content: &[Length],
    available: Length,
    min_col: Length,
) -> Vec<Length> {
    let n = max_content.len();
    if n == 0 {
        return Vec::new();
    }
    let avail = i64::from(available.milli().max(0));
    let min = i64::from(min_col.milli().max(1));
    let total: i64 = max_content
        .iter()
        .map(|w| i64::from(w.milli().max(0)))
        .sum();
    let mut w: Vec<i64> = vec![0; n];
    if total == 0 {
        // 全空表：均匀分（至少保证列宽和 == available）。
        let base = avail / n as i64;
        for slot in w.iter_mut() {
            *slot = base;
        }
    } else if total <= avail {
        // 先取 max-内容宽；余量按列**均分**（再余一点给最后一列）。
        // 为什么不是把余量全堆给最后一列：那样前几列宽度 = 文本宽，单元格文本会
        // 紧贴下一列（视觉上是"连成一串"）。均分给每列留出等宽空隙，形如真表格。
        for (slot, max) in w.iter_mut().zip(max_content.iter()) {
            *slot = i64::from(max.milli().max(0));
        }
        let per = (avail - total) / n as i64;
        for slot in w.iter_mut() {
            *slot = (*slot).saturating_add(per);
        }
    } else {
        // 按比例压到版心，再夹到最小列宽。
        for (slot, max) in w.iter_mut().zip(max_content.iter()) {
            let m = i64::from(max.milli().max(0));
            *slot = m.saturating_mul(avail) / total;
        }
        for slot in w.iter_mut() {
            *slot = (*slot).max(min);
        }
        let sum: i64 = w.iter().sum();
        if sum > avail {
            // 连最小列宽都放不下：均匀分（不做负宽度，也不 panic）。
            let base = avail / n as i64;
            for slot in w.iter_mut() {
                *slot = base;
            }
        }
    }
    // 余数（正负都兜住）给最后一列，保证 `sum == available`。
    let sum: i64 = w.iter().sum();
    if let Some(last) = w.last_mut() {
        *last = (*last).saturating_add(avail - sum);
        if *last < 0 {
            *last = 0;
        }
    }
    w.into_iter()
        .map(|milli| Length::from_milli(milli as i32))
        .collect()
}

/// 一格的字形序列：x 为该格在版心内的绝对起点，簇区间落在**本格文本**的字节空间。
fn cell_glyphs(font: &FontRef<'_>, size: Length, x: Length, text: &str) -> Vec<GlyphBox> {
    let mut out = Vec::new();
    let mut pen = x;
    for (byte, c) in text.char_indices() {
        let (gid, adv) = match crate::outline::glyph_for(font, c) {
            Some(g) => (g, crate::outline::advance(font, g, size)),
            // 缺字：落 notdef 方框（gid 0）且按 0 计宽——不 panic
            None => (GlyphId::new(0), Length::ZERO),
        };
        out.push(GlyphBox {
            gid,
            ch: c,
            x: pen,
            baseline: Length::ZERO, // 由 pass 2 统一赋值
            advance: adv,
            size,
            // 簇区间是本格文本的 UTF-8 字节区间（表格不可编辑，v1 只保证自洽）
            cluster_start: byte as u32,
            cluster_end: (byte + c.len_utf8()) as u32,
        });
        pen += adv;
    }
    out
}

/// `Table` 节点 → [`TableBox`]（v1：单行单元格；无 caption/span/嵌套）。
///
/// 返回 `None` 的两种情形：节点不存在、没有任何 `TableRow` 子节点、或所有行都没有
/// `TableCell` 子节点（空表不应在版面上占位）。这两种是**数据形状**问题，不 panic。
pub(crate) fn build_table(
    tree: &Tree,
    table_index: usize,
    id: BlockId,
    font: &FontRef<'_>,
    opts: &TableOptions,
) -> Option<TableBox> {
    let rows_idx: Vec<usize> = tree
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.parent == Some(table_index) && n.kind == "TableRow")
        .map(|(i, _)| i)
        .collect();
    let cells_of = |row: usize| -> Vec<usize> {
        tree.nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.parent == Some(row) && n.kind == "TableCell")
            .map(|(i, _)| i)
            .collect()
    };
    let col_count = rows_idx
        .iter()
        .map(|r| cells_of(*r).len())
        .max()
        .unwrap_or(0);
    if rows_idx.is_empty() || col_count == 0 {
        return None;
    }

    // 1) 每列 max-内容宽
    let mut max_content: Vec<Length> = vec![Length::ZERO; col_count];
    for r in &rows_idx {
        for (c, cell) in cells_of(*r).into_iter().enumerate() {
            let text = cell_text(tree, cell);
            let w = text_advance(font, opts.size, &text);
            if w > max_content[c] {
                max_content[c] = w;
            }
        }
    }
    // 2) 归一化到版心（不变量：sum == content_width）
    let widths = column_widths(&max_content, opts.content_width, opts.min_col_width);

    // 3) 行高 = max(单元格行高, 表格最小行高)；v1 单元格行高 = 正文行距
    let cell_line_height = line_pitch_at(
        opts.size,
        opts.permille,
        crate::outline::vertical_metrics(font, opts.size).0,
        crate::outline::vertical_metrics(font, opts.size).1,
    );
    let row_height = if cell_line_height > opts.min_row_height {
        cell_line_height
    } else {
        opts.min_row_height
    };

    // 4) 逐行逐格定位（缺列补空单元格，保证每行列数 == 列数）
    let mut xs: Vec<Length> = Vec::with_capacity(col_count);
    let mut acc = Length::ZERO;
    for w in &widths {
        xs.push(acc);
        acc += *w;
    }
    let mut rows: Vec<TableRowBox> = Vec::with_capacity(rows_idx.len());
    for r in &rows_idx {
        let cells_idx = cells_of(*r);
        let mut cells: Vec<TableCellBox> = Vec::with_capacity(col_count);
        for c in 0..col_count {
            let (text, w) = match cells_idx.get(c) {
                Some(&cell) => {
                    let text = cell_text(tree, cell);
                    (text, widths[c])
                }
                None => (String::new(), widths[c]),
            };
            let glyphs = cell_glyphs(font, opts.size, xs[c], &text);
            cells.push(TableCellBox {
                x: xs[c],
                width: w,
                text,
                glyphs,
            });
        }
        rows.push(TableRowBox {
            cells,
            height: row_height,
        });
    }

    // 表头行数：第一行是表头，仅当表格 ≥2 行（1 行表没有"表头"可重印）
    let header_rows: u16 = if rows.len() >= 2 { 1 } else { 0 };
    Some(TableBox {
        id,
        rows,
        widths,
        header_rows,
    })
}

/// [`TableBox`] → pass 2 的行盒：**一行 = 一个表行**（T-015 的"行块"策略）。
///
/// 每行的字形 = 该行全部单元格的字形（x 已按列宽定位），所以：
/// - 行块在页内的 x/宽来自 `TableBox`，不需要渲染器知道表格存在；
/// - 单元格文本进入 `Block.lines[].glyphs` → **PDF/SVG/HTML 文本层自动包含单元格文本**
///   （TD-12 的准入测试 `test_table_cell_text_in_pdf_text_layer` 钉着）。
///
/// `metrics` 用正文字号的行度量：v1 每个表行恰好占一个正文行距，于是 pass 2 可以
/// 像普通行一样贴网格、按页容量切片。
///
/// # 块文本（R-33）
///
/// 表格块也带 [`BuiltBlock::text`]（T-073 / ADR-0024 的通道，R-33 补齐生成块）：
///
/// - **一行 = 行文本**：该行**非空**单元格文本按**视觉顺序**（列序 = 版心内 x 递增
///   序）用单个 ASCII 空格 `U+0020` 连接。为什么行内要有分隔符：列宽算法会把余量
///   均分给各列（[`column_widths`]），相邻单元格之间有一段**几何间隙**；没有分隔符
///   的 "甲乙" 与一个单元格文本 "甲乙" 在文本层里不可区分，复制表格时列语义会丢。
///   为什么**跳过空单元格**：空单元格没有字形，若仍插分隔符，行首会出现一段
///   "无字形可挂"的空白（`text_items` 的空白回填只挂在**前一个**字形上，行首空白
///   会丢），行尾会多一个源内容里没有的空格；跳过它既保住"文本层 == 块文本"的
///   等式，也不丢任何实际内容（缺列补空的格子本来就是空的）。
///   v1 单元格是单行文本，不存在"单元格内空格"与分隔符混淆的问题。
/// - **行与行之间不加分隔符**：每个表行是 `Block.lines` 里的一整行（`Line`），
///   PDF 文本层的行分隔 `\n` 由 `to_pdf_text` 按行给出。
/// - **簇区间重编号**：单元格字形的 `[cluster_start, cluster_end)` 原本是**本格
///   文本**的字节空间；这里整体平移到块文本里该格文本的起点，于是块内每行字形的
///   簇区间仍然单调、可被 `render/pdf.rs::text_items` 逐行映射（与普通文本块同一条
///   映射路径，空格/多码点全部保真）。
pub(crate) fn to_built_block(tb: &TableBox, metrics: KindMetrics) -> BuiltBlock {
    let width = tb.widths.iter().fold(Length::ZERO, |acc, w| acc + *w);
    let mut text = String::new();
    let mut lines: Vec<Line> = Vec::with_capacity(tb.rows.len());
    for row in &tb.rows {
        let mut glyphs: Vec<GlyphBox> = Vec::new();
        let mut first_non_empty = true;
        for cell in &row.cells {
            if cell.text.is_empty() {
                continue; // 空单元格：没有字形、也没有内容可进块文本
            }
            if !first_non_empty {
                // 列分隔符：一个 ASCII 空格（见本函数文档的"列间为什么是空格"）。
                text.push(' ');
            }
            first_non_empty = false;
            let cell_base = text.len();
            for glyph in &cell.glyphs {
                let mut shifted = *glyph;
                // 单元格字形的簇区间是格内文本的字节空间 → 平移到块文本的绝对偏移。
                // `u32` 是 `GlyphBox` 的簇坐标类型（单块 > 4 GiB 不在排版设计范围）。
                shifted.cluster_start =
                    u32::try_from(cell_base.saturating_add(glyph.cluster_start as usize))
                        .unwrap_or(u32::MAX);
                shifted.cluster_end =
                    u32::try_from(cell_base.saturating_add(glyph.cluster_end as usize))
                        .unwrap_or(u32::MAX);
                glyphs.push(shifted);
            }
            text.push_str(&cell.text);
        }
        lines.push(Line {
            glyphs,
            baseline: Length::ZERO, // 由 pass 2 统一赋值
            width,
            badness: 0,
        });
    }
    let n = lines.len();
    let header_rows = usize::from(tb.header_rows);
    let header_line = if header_rows > 0 {
        lines.first().cloned()
    } else {
        None
    };
    BuiltBlock {
        id: tb.id,
        kind: BlockKind::Paragraph,
        text,
        lines,
        break_to_line: BreakToLine::identity(n),
        metrics,
        space_before: Length::ZERO,
        space_after: Length::ZERO,
        table: Some(TableMeta {
            header_rows,
            header_line,
            min_side: TABLE_MIN_SIDE,
            // TD-17：表题由 `build.rs` 的表流分支在拿到题注块后再挂上；
            // 本函数只负责表行盒（无题注时与 T-015 逐字段相同）。
            caption: None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Node, NodeProps};

    fn font_bytes() -> Vec<u8> {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        std::fs::read(p).unwrap_or_default()
    }

    fn node(id: &str, kind: &str, parent: Option<usize>, text: &str) -> Node {
        Node {
            id: id.into(),
            kind: kind.into(),
            parent,
            unknown: false,
            text: text.into(),
            props: NodeProps::default(),
        }
    }

    /// 表：Document > Table > (TableRow > TableCell ×2) × rows
    fn tree_with_table(rows: &[(&str, &str)]) -> (Tree, usize) {
        let mut nodes = vec![node("doc-0001", "Document", None, "")];
        let table = nodes.len();
        nodes.push(node("tab-0002", "Table", Some(0), ""));
        for (i, (a, b)) in rows.iter().enumerate() {
            let row = nodes.len();
            nodes.push(node(
                &format!("tr-{:04}", i + 3),
                "TableRow",
                Some(table),
                "",
            ));
            let c1 = nodes.len();
            nodes.push(node(
                &format!("tc-{:04}", i * 2 + 4),
                "TableCell",
                Some(row),
                a,
            ));
            let c2 = nodes.len();
            nodes.push(node(
                &format!("tc-{:04}", i * 2 + 5),
                "TableCell",
                Some(row),
                b,
            ));
            let _ = (c1, c2);
        }
        (
            Tree {
                nodes,
                format_version: 4,
            },
            table,
        )
    }

    fn opts(content_width_milli: i32) -> TableOptions {
        TableOptions {
            size: Length::from_milli(10_500),
            permille: 1500,
            content_width: Length::from_milli(content_width_milli),
            // 正文行距 = 15750（A4 默认），单元测试里只用来验证 max()
            min_row_height: Length::from_milli(15_750),
            min_col_width: Length::from_milli(21_000),
        }
    }

    /// 列宽不变量：`sum(widths) == 版心宽`；每列 ≥ 最小列宽（除非压不下走均匀分）。
    #[test]
    fn test_table_widths_sum_to_content_width() {
        for available in [100_000, 500_000, 150_000] {
            let widths = column_widths(
                &[
                    Length::from_milli(30_000),
                    Length::from_milli(60_000),
                    Length::from_milli(10_000),
                ],
                Length::from_milli(available),
                Length::from_milli(21_000),
            );
            let sum: i32 = widths.iter().map(|w| w.milli()).sum();
            assert_eq!(
                sum, available,
                "列宽和必须等于可用宽（整数分配，余数给最后一列）：{widths:?}"
            );
            assert_eq!(widths.len(), 3);
        }
        // 边界：0 列 / 0 宽 / 单列
        assert!(column_widths(&[], Length::from_milli(100), Length::ZERO).is_empty());
        assert_eq!(
            column_widths(&[Length::ZERO], Length::ZERO, Length::ZERO),
            vec![Length::ZERO]
        );
    }

    /// 内容宽 ≤ 版心：每列先取 max-内容宽，余量按列均分（整数余数再给最后一列）。
    #[test]
    fn test_table_widths_keep_max_content_when_fits() {
        let widths = column_widths(
            &[Length::from_milli(30_000), Length::from_milli(20_000)],
            Length::from_milli(100_000),
            Length::from_milli(21_000),
        );
        // max 内容 30k/20k，余量 50k 均分 → 每列 +25k；30k+25k=55k，20k+25k=45k。
        assert_eq!(
            widths[0],
            Length::from_milli(55_000),
            "第一列 = max 内容 + 均分余量"
        );
        assert_eq!(
            widths[1],
            Length::from_milli(45_000),
            "第二列 = max 内容 + 均分余量（55k + 45k = 100k）"
        );
    }

    /// 内容宽 > 版心：按比例压缩，且每列不低于 2 个全角字宽。
    #[test]
    fn test_table_widths_compress_proportionally_with_min_column() {
        // 3 列 max 内容 40k/40k/20k，总和 100k > 版心 50k → 比例 20k/20k/10k，
        // 前两列夹到最小列宽 21k；第三列 10k 也夹到 21k → 和 63k > 50k → 均匀分。
        let widths = column_widths(
            &[
                Length::from_milli(40_000),
                Length::from_milli(40_000),
                Length::from_milli(20_000),
            ],
            Length::from_milli(50_000),
            Length::from_milli(21_000),
        );
        // 内容等式：最小列宽总和 > 版心 → 均匀分。50_000/3 = 16_666 余 2 给最后一列。
        assert_eq!(
            widths,
            vec![
                Length::from_milli(16_666),
                Length::from_milli(16_666),
                Length::from_milli(16_668)
            ],
            "压不下时均匀分（列宽和 == 版心，余数给最后一列）：{widths:?}"
        );
    }

    /// 行高 = max(单元格行高, 表格最小行高)。
    #[test]
    fn test_table_row_height_is_max_of_cell_and_min() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return; // 字体未就绪（CI 未拉字体）→ 跳过，与既有测试同约定
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let (tree, table) = tree_with_table(&[("甲", "乙"), ("丙", "丁")]);
        // 最小行高 100000（远大于正文行距 15750）→ 行高必须取 100000
        let mut o = opts(500_000);
        o.min_row_height = Length::from_milli(100_000);
        let tb = build_table(&tree, table, BlockId(0), &font, &o).expect("表盒");
        assert_eq!(tb.rows.len(), 2);
        assert!(
            tb.rows
                .iter()
                .all(|r| r.height == Length::from_milli(100_000)),
            "行高必须取 max(单元格行高, 表格最小行高)"
        );
        // 反向：最小行高为 0 时取单元格行高（正文行距 15750）
        let mut o2 = opts(500_000);
        o2.min_row_height = Length::ZERO;
        let tb2 = build_table(&tree, table, BlockId(0), &font, &o2).expect("表盒");
        assert!(
            tb2.rows
                .iter()
                .all(|r| r.height == Length::from_milli(15_750)),
            "最小行高 0 时行高 = 单元格行高（正文行距 15750）：{:?}",
            tb2.rows[0].height
        );
    }

    /// 盒结构不变量：列宽和 == 版心宽；每行列数 == 列数（缺列补空）；表头行数 ≤ 行数。
    #[test]
    fn test_table_box_structure_invariants() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        // 第二行缺一列（只有 1 个 TableCell）→ 必须补空到 2 列
        let mut nodes = vec![node("doc-0001", "Document", None, "")];
        nodes.push(node("tab-0002", "Table", Some(0), ""));
        nodes.push(node("tr-0003", "TableRow", Some(1), ""));
        nodes.push(node("tc-0004", "TableCell", Some(2), "甲"));
        nodes.push(node("tc-0005", "TableCell", Some(2), "乙"));
        nodes.push(node("tr-0006", "TableRow", Some(1), ""));
        nodes.push(node("tc-0007", "TableCell", Some(5), "丙"));
        let tree = Tree {
            nodes,
            format_version: 4,
        };
        let o = opts(500_000);
        let tb = build_table(&tree, 1, BlockId(3), &font, &o).expect("表盒");
        assert_eq!(tb.rows.len(), 2);
        let sum: i32 = tb.widths.iter().map(|w| w.milli()).sum();
        assert_eq!(sum, 500_000, "列宽和 == 版心宽");
        for (i, row) in tb.rows.iter().enumerate() {
            assert_eq!(row.cells.len(), tb.widths.len(), "第 {i} 行列数必须补齐");
        }
        assert_eq!(tb.rows[1].cells[1].text, "", "缺列补空单元格");
        assert_eq!(tb.header_rows, 1, "≥2 行时第一行是表头");
        // 行盒：一行一个 Line，字形进入行盒（文本层的前提）
        let metrics = KindMetrics {
            size: Length::from_milli(10_500),
            ascent: Length::from_milli(12_086),
            descent: Length::from_milli(3_003),
            pitch: Length::from_milli(15_750),
        };
        let block = to_built_block(&tb, metrics);
        assert_eq!(block.lines.len(), 2, "一行 = 一个表行");
        let row_text: String = block.lines[0].glyphs.iter().map(|g| g.ch).collect();
        assert_eq!(row_text, "甲乙", "单元格文本必须进入行盒字形");
        // R-33：块文本 = 每行非空单元格文本按视觉顺序用单空格连接，行间无分隔符；
        // 第二行缺列的空单元格**跳过**（不留行尾空格、也不丢内容）。
        assert_eq!(
            block.text, "甲 乙丙",
            "表格块文本：行内单空格连接非空单元格、行间无分隔符"
        );
        // 簇区间是块文本的合法字节区间（PDF 文本层按它切映射文本）。
        for line in &block.lines {
            for glyph in &line.glyphs {
                let (start, end) = (glyph.cluster_start as usize, glyph.cluster_end as usize);
                assert!(
                    start < end && end <= block.text.len(),
                    "簇区间必须落在块文本内：{start}..{end} / {}",
                    block.text.len()
                );
                assert!(
                    block.text.is_char_boundary(start) && block.text.is_char_boundary(end),
                    "簇区间必须是 UTF-8 字符边界"
                );
            }
        }
        let meta = block.table.as_ref().expect("表盒必须带跨页元数据");
        assert_eq!(meta.header_rows, 1);
        assert_eq!(
            meta.header_line.as_ref().map(|l| l.glyphs.len()),
            Some(2),
            "表头行（第一行）必须随元数据带一份，供续页重印"
        );
    }

    /// 空表/无 TableRow：返回 None（不 panic、不占位）。
    #[test]
    fn test_table_empty_returns_none() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let tree = Tree {
            nodes: vec![
                node("doc-0001", "Document", None, ""),
                node("tab-0002", "Table", Some(0), ""),
            ],
            format_version: 4,
        };
        assert!(build_table(&tree, 1, BlockId(0), &font, &opts(500_000)).is_none());
    }
}
