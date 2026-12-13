// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **T-015 跨页表（I4）**：表格切片 / 表头重印 / 不变量 T1..T4 / TD-12 文本层准入。
//!
//! ## 这些断言看的是什么
//!
//! 表格的列宽、行高、切片是 `pub(crate)` 结构（`layout/table.rs`、`layout/stack.rs`），
//! 集成测试看不见。所以这里全部从**公开产物**反算，判据不读实现日志：
//!
//! - 页序与块片段号（`Page.blocks[].id/fragment/top/lines`）；
//! - 行内字形的 x / advance / 基线（`Line.glyphs`）；
//! - PDF 的 ToUnicode 文本层（`layout_to_pdf` 的字节里解析 bfchar）。
//!
//! ## 四条不变量（`docs/dev/engine-capability-spec.md` §6.3）
//!
//! | # | 判据 | 测试 |
//! |---|---|---|
//! | T1 | 行覆盖完整：同一 `id` 的所有片段按页序首尾相接、并集 == `0..rows.len()`，行文本 == 源内容 | [`test_table_rows_cover_all_content`] |
//! | T2 | 片不越界：片顶 ≥ 0、末行行底 ≤ 版心高、字形 x 与右缘 ≤ 版心宽、列起点跨行一致 | [`test_table_slice_never_overflows_content_box`] |
//! | T3 | 合法切点：非末片的切点满足 `table_split_allowed(n, at, min_side)`，且不出现 1 行片段 | [`test_table_split_points_are_legal`] |
//! | T4 | 表头每页最多一次、不重复计入内容；`Page.items` 只允许三线表 `Rule`（T-020）且每条线每页最多一次 | [`test_table_rules_not_duplicated`] |
//!
//! 另两条：续页重印表头（[`test_table_header_repeats_across_pages`]）与 TD-12 准入
//! （[`test_table_cell_text_in_pdf_text_layer`]，单元格文本逐字出现在 PDF 文本层）。
//!
//! T-020（D-20 第 15 条，三线表框线）新增三条：框线内容等式
//! （[`test_table_three_line_rules_emitted`]）、框线不压行
//! （[`test_table_rules_do_not_overlap_rows`]）、无表文档零 `PageItem`
//! （[`test_no_table_document_has_no_rules`]）。
//!
//! 跑：`cargo test -p matia-core --test table_split`

use std::path::PathBuf;

use matia_core::doc::{check_features, Node, NodeProps, Tree};
use matia_core::edit::layout_cache::{DirtySet, LayoutCache};
use matia_core::geom::Length;
use matia_core::layout::{
    layout, layout_blocks, paragraphs_from_text, Block, BlockId, LayoutResult, Line, PageItem,
    PageSetup,
};
use matia_core::page::table_split_allowed;
use matia_core::render::pdf::layout_to_pdf;
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";

/// `page::table_split_allowed` 的 `min_side`（`layout/table.rs::TABLE_MIN_SIDE`）。
///
/// 集成测试看不见 `pub(crate)` 常量，所以这里重复一次规格值（模板规格未定前写死 2，
/// `engine-capability-spec.md` §7-⑤）；T3 的判据就是"每个切点满足这个函数"。
const MIN_SIDE: usize = 2;

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 字体缺失时返回 `None`（CI 未拉字体 → 与既有测试同约定跳过）。
fn load_font() -> Option<Vec<u8>> {
    let bytes = std::fs::read(asset(FONT_REL)).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(bytes)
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

/// 被测文档：`Document > [Paragraph, Table > (TableRow > TableCell×2)×n]`。
///
/// 表格的块 id = 1（段落是第 0 个排版块）——`layout()` 的 id 就是流的序号。
struct Doc {
    res: LayoutResult,
    setup: PageSetup,
    id: BlockId,
    /// 第一行的拼接文本（表头行；续页重印的就是它）
    header: String,
    /// 每行拼接文本（按文档顺序）
    rows: Vec<String>,
    /// 每行两个单元格的文本（用于按列切分字形）
    cells: Vec<(String, String)>,
}

impl Doc {
    fn content_height(&self) -> Length {
        self.setup.content_height()
    }
    fn content_width(&self) -> Length {
        self.setup.content_width()
    }
}

fn line_text(line: &Line) -> String {
    line.glyphs.iter().map(|g| g.ch).collect()
}

fn table_doc(prefix: &str, cells: &[(&str, &str)]) -> Option<Doc> {
    let bytes = load_font()?;
    let font = FontRef::new(&bytes).expect("字体解析");
    let mut nodes = vec![
        node("doc-0001", "Document", None, ""),
        node("p-0002", "Paragraph", Some(0), prefix),
    ];
    let table = nodes.len();
    nodes.push(node("tab-0003", "Table", Some(0), ""));
    let mut seq = 4usize;
    for (row_index, (a, b)) in cells.iter().enumerate() {
        let row = nodes.len();
        nodes.push(node(&format!("tr-{seq:04}"), "TableRow", Some(table), ""));
        seq += 1;
        let _ = row_index;
        for text in [a, b] {
            let parent = row;
            nodes.push(node(
                &format!("tc-{seq:04}"),
                "TableCell",
                Some(parent),
                text,
            ));
            seq += 1;
        }
    }
    let tree = Tree {
        nodes,
        format_version: 4,
    };
    let setup = PageSetup::a4_default();
    let res = layout(&tree, &font, &setup);
    let rows: Vec<String> = cells.iter().map(|(a, b)| format!("{a}{b}")).collect();
    let header = rows.first().cloned().unwrap_or_default();
    Some(Doc {
        res,
        setup,
        id: BlockId(1),
        header,
        rows,
        cells: cells
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect(),
    })
}

/// 按页序摊平表格块：`(页下标, 块)`。
fn table_blocks(doc: &Doc) -> Vec<(usize, &Block)> {
    let mut out = Vec::new();
    for (pi, page) in doc.res.pages.iter().enumerate() {
        for block in page.blocks.iter().filter(|b| b.id == doc.id) {
            out.push((pi, block));
        }
    }
    out
}

/// 某行对应的源单元格文本：按拼接文本查（表格行文本唯一，表头重印行 == 第 0 行）。
fn cells_of<'a>(doc: &'a Doc, line: &str) -> &'a (String, String) {
    let index = doc
        .rows
        .iter()
        .position(|r| r == line)
        .unwrap_or_else(|| panic!("行文本 {line:?} 不在源内容里"));
    &doc.cells[index]
}

/// 把一行字形按源单元格文本长度切成列区间 `[(start, end)]`（字形下标）。
fn column_spans(line: &Line, cells: &(String, String)) -> Vec<(usize, usize)> {
    let counts = [cells.0.chars().count(), cells.1.chars().count()];
    assert_eq!(
        counts[0] + counts[1],
        line.glyphs.len(),
        "一行字形数必须等于两个单元格的字符数（单元格文本全量进入行盒）"
    );
    vec![(0, counts[0]), (counts[0], counts[0] + counts[1])]
}

// ---------------------------------------------------------------------------
// T1：行覆盖完整
// ---------------------------------------------------------------------------

#[test]
fn test_table_rows_cover_all_content() {
    let Some(doc) = table_doc(
        "前言正文。",
        &[
            ("姓名", "编号"),
            ("甲一", "1"),
            ("乙二", "2"),
            ("丙三", "3"),
            ("丁四", "4"),
            ("戊五", "5"),
        ],
    ) else {
        return;
    };
    let mut expect = 0usize;
    let mut collected: Vec<String> = Vec::new();
    for (pi, block) in table_blocks(&doc) {
        for (li, line) in block.lines.iter().enumerate() {
            let text = line_text(line);
            // 续页首行是重印的表头（视觉行）：第 0 个内容行已经出现过后才跳过。
            if li == 0 && expect > 0 && text == doc.header {
                continue;
            }
            assert!(
                expect < doc.rows.len(),
                "页 {pi} 出现了源内容之外的行：{text:?}"
            );
            assert_eq!(
                text, doc.rows[expect],
                "第 {expect} 个内容行必须按源顺序出现（页 {pi}，T1 行覆盖完整）"
            );
            collected.push(text);
            expect += 1;
        }
    }
    assert_eq!(expect, doc.rows.len(), "所有行都必须出现（T1）");
    assert_eq!(
        collected.concat(),
        doc.rows.concat(),
        "行文本拼接必须逐字节等于源内容拼接（T1 的内容等式）"
    );
}

// ---------------------------------------------------------------------------
// T2：片不越界（x / 宽 / 基线逐项）
// ---------------------------------------------------------------------------

#[test]
fn test_table_slice_never_overflows_content_box() {
    let Some(doc) = table_doc(
        "前言正文。",
        &[
            ("姓名", "编号"),
            ("甲一", "1"),
            ("乙二", "2"),
            ("丙三", "3"),
            ("丁四", "4"),
        ],
    ) else {
        return;
    };
    let content_w = doc.content_width();
    let content_h = doc.content_height();
    // 每一列的起点（跨行必须一致：这就是"列"的定义）
    let mut column_x: Vec<Option<Length>> = vec![None; 2];
    // 越界项**逐条收集**再与空列表比较（page_fill 的写法：不写阈值断言，
    // 任何一项违规都会打印出页号/基线/右缘，且判据是内容级而非"大概小于"）。
    let mut violations: Vec<String> = Vec::new();
    for (pi, block) in table_blocks(&doc) {
        // 契约等式（`Block::top` 文档）：片段顶 = 首行基线 − 该块 ascent。
        if let Some(first) = block.lines.first() {
            assert_eq!(
                block.top,
                first.baseline - block.ascent,
                "页 {pi} 的 Block::top 契约不成立（片段顶必须 = 首行基线 − ascent）"
            );
        }
        if block.top.milli() < 0 {
            violations.push(format!("页 {pi}：片段顶 {} < 0", block.top.milli()));
        }
        for line in &block.lines {
            if line.baseline.milli() < 0 {
                violations.push(format!("页 {pi}：基线 {} < 0", line.baseline.milli()));
            }
            let bottom = line.baseline + block.descent;
            if bottom.milli() > content_h.milli() {
                violations.push(format!(
                    "页 {pi}：行底 {} > 版心高 {}",
                    bottom.milli(),
                    content_h.milli()
                ));
            }
            let text = line_text(line);
            let cells = cells_of(&doc, &text);
            for (column, (start, end)) in column_spans(line, cells).into_iter().enumerate() {
                let first = &line.glyphs[start];
                match column_x[column] {
                    None => column_x[column] = Some(first.x),
                    Some(x) => assert_eq!(
                        first.x, x,
                        "页 {pi} 第 {column} 列起点必须跨行一致（T2 列对齐）"
                    ),
                }
                // 逐字形：x 与右缘都在版心内
                for g in &line.glyphs[start..end] {
                    let right = g.x + g.advance;
                    if g.x.milli() < 0 {
                        violations.push(format!("页 {pi}：字形 x {} < 0", g.x.milli()));
                    }
                    if g.advance.milli() <= 0 {
                        violations.push(format!("页 {pi}：字形步进 {} <= 0", g.advance.milli()));
                    }
                    if right.milli() > content_w.milli() {
                        violations.push(format!(
                            "页 {pi}：字形右缘 {} > 版心宽 {}",
                            right.milli(),
                            content_w.milli()
                        ));
                    }
                }
                // 相邻列不重叠：本列文本右缘 ≤ 下一列起点
                if column + 1 < 2 {
                    let last = &line.glyphs[end - 1];
                    let next = &line.glyphs[end];
                    if (last.x + last.advance).milli() > next.x.milli() {
                        violations.push(format!("页 {pi}：第 {column} 列文本右缘越过下一列起点"));
                    }
                }
            }
        }
    }
    assert_eq!(
        violations,
        Vec::<String>::new(),
        "表格片段越出版心（T2：片顶/基线/字形右缘/列重叠）"
    );
    // 反空转：两列都必须真的出现过（否则上面的列断言是空循环）
    assert!(
        column_x.iter().all(|x| x.is_some()),
        "两列都必须至少出现一次（T2 反空转）"
    );
}

// ---------------------------------------------------------------------------
// T3：合法切点
// ---------------------------------------------------------------------------

#[test]
fn test_table_split_points_are_legal() {
    // 60 行 × 15.75pt 行距 ≈ 945pt > A4 版心高 700pt → 必然跨页
    let cells: Vec<(String, String)> = (0..60)
        .map(|i| (format!("甲{i:02}"), format!("乙{i:02}")))
        .collect();
    let cells: Vec<(&str, &str)> = cells
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let Some(doc) = table_doc("前言正文。", &cells) else {
        return;
    };
    // 每页（表格出现过的页）的内容行数
    let mut per_page: Vec<(usize, usize)> = Vec::new();
    let mut expect = 0usize;
    for (pi, block) in table_blocks(&doc) {
        let mut n = 0usize;
        for (li, line) in block.lines.iter().enumerate() {
            let text = line_text(line);
            if li == 0 && expect > 0 && text == doc.header {
                continue;
            }
            expect += 1;
            n += 1;
        }
        per_page.push((pi, n));
    }
    assert_eq!(expect, doc.rows.len(), "内容行总数必须等于源行数（T1）");
    assert!(
        per_page.len() >= 2,
        "60 行表必须跨页（实得 {} 个表格页）",
        per_page.len()
    );
    let total = doc.rows.len();
    let mut at = 0usize;
    for (k, (pi, rows_on_page)) in per_page.iter().enumerate() {
        assert!(
            *rows_on_page >= MIN_SIDE,
            "页 {pi} 的表格片段只有 {rows_on_page} 行（T3：不得出现 1 行孤片段）"
        );
        at += rows_on_page;
        if k + 1 < per_page.len() {
            assert!(
                table_split_allowed(total, at, MIN_SIDE),
                "页 {pi} 之后的切点 at={at} 不满足 table_split_allowed({total}, {at}, {MIN_SIDE})（T3）"
            );
            assert!(
                total - at >= MIN_SIDE,
                "切点 at={at} 之后只剩 {} 行（T3 孤行段）",
                total - at
            );
        }
    }
    assert_eq!(at, total, "切点累加必须覆盖全部 {total} 行（T1/T3）");
}

// ---------------------------------------------------------------------------
// T4：表头/框线不重复
// ---------------------------------------------------------------------------

#[test]
fn test_table_rules_not_duplicated() {
    let cells: Vec<(String, String)> = (0..60)
        .map(|i| (format!("甲{i:02}"), format!("乙{i:02}")))
        .collect();
    let cells: Vec<(&str, &str)> = cells
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let Some(doc) = table_doc("前言正文。", &cells) else {
        return;
    };
    let blocks = table_blocks(&doc);
    let table_pages: Vec<usize> = {
        let mut v: Vec<usize> = blocks.iter().map(|(pi, _)| *pi).collect();
        v.dedup();
        v
    };
    assert!(table_pages.len() >= 2, "夹具必须跨页");
    // 每页表头行（文本 == 第 0 行拼接文本）最多一次
    let mut header_total = 0usize;
    for page in &doc.res.pages {
        let n = page
            .blocks
            .iter()
            .filter(|b| b.id == doc.id)
            .flat_map(|b| b.lines.iter())
            .filter(|l| line_text(l) == doc.header)
            .count();
        assert!(n <= 1, "表头行在一页里出现了 {n} 次（T4：最多一次）");
        header_total += n;
    }
    // 首片把表头当内容行印 1 次，之后每个续片重印 1 次 → 恰好等于"有表的页数"
    assert_eq!(
        header_total,
        table_pages.len(),
        "表头总出现次数必须 == 有表的页数（每页恰好一次，T4）"
    );
    // 框线（T-020 三线表 / D-20 第 15 条）：v1 的"不画框"已升级为"每片画顶线 + 表头下线，
    // 结束片加画底线"。T4 的"不重复"判据随之升级（不是放宽）：
    //   ① `Page.items` 只允许 `PageItem::Rule`——行块策略仍不构造 `TableSlice`
    //      （渲染器不消费），其它变体会被静默丢内容；
    //   ② 每页表片恰好一条顶线、一条表头下线；底线只出现在结束片且只有一条；
    //   ③ 每条线的位置 == 表格行几何反算出的内容等式（防"多画一条/画错位置"）。
    let one_pt = Length::from_milli(1_000);
    let last_table_page = blocks.last().map(|(pi, _)| *pi).expect("夹具必须跨页");
    for (pi, page) in doc.res.pages.iter().enumerate() {
        let Some((_, block)) = blocks.iter().find(|(block_page, _)| *block_page == pi) else {
            assert!(
                page.items.is_empty(),
                "页 {pi} 没有表格，不得新增 PageItem（否则 Line/Rule 会逐页漂移）"
            );
            continue;
        };
        let first = block.lines.first().expect("表格片段必须至少一行");
        let last = block.lines.last().expect("表格片段必须至少一行");
        // 内容等式：顶线在片段顶上方一条线宽（`Block::top` = 首行行框顶）；表头下线在
        // 表头行基线下；底线在末行基线下。首片表头是内容行，续片是重印行，两者文本相同。
        let mut expected: Vec<(Length, Length)> = vec![(block.top - one_pt, one_pt)];
        if line_text(first) == doc.header {
            expected.push((first.baseline + block.descent, one_pt));
        }
        if pi == last_table_page {
            expected.push((last.baseline + block.descent, one_pt));
        }
        let got: Vec<(Length, Length)> = page
            .items
            .iter()
            .map(|item| match item {
                PageItem::Rule { top, thickness } => (*top, *thickness),
                other => {
                    panic!("表格页不允许 Rule 之外的 PageItem（渲染器会静默丢内容）：{other:?}")
                }
            })
            .collect();
        assert_eq!(
            got, expected,
            "页 {pi} 的三线表框线必须逐条不重复（顶线/表头下线/底线各至多一条）"
        );
    }
}

// ---------------------------------------------------------------------------
// 续页重印表头
// ---------------------------------------------------------------------------

#[test]
fn test_table_header_repeats_across_pages() {
    let cells: Vec<(String, String)> = (0..60)
        .map(|i| (format!("甲{i:02}"), format!("乙{i:02}")))
        .collect();
    let cells: Vec<(&str, &str)> = cells
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let Some(doc) = table_doc("前言正文。", &cells) else {
        return;
    };
    let blocks = table_blocks(&doc);
    assert!(
        blocks.len() >= 2,
        "夹具必须跨页（实得 {} 片）",
        blocks.len()
    );
    let (first_page, first_block) = blocks[0];
    let (second_page, second_block) = blocks[1];
    assert!(
        second_page > first_page,
        "第二片必须在后一页（{} vs {}）",
        second_page,
        first_page
    );
    let first_line = second_block
        .lines
        .first()
        .map(line_text)
        .unwrap_or_default();
    assert_eq!(
        first_line,
        doc.header,
        "第 {} 页的首个表格行必须是重印的表头（内容等式）",
        second_page + 1
    );
    // 首片的第一行是表头**作为内容**印的（不是重印）：同一份文本，语义不同
    let first_page_first = first_block.lines.first().map(line_text).unwrap_or_default();
    assert_eq!(first_page_first, doc.header, "首页首个表格行 = 表头内容行");
    // 表头行不重复计入内容行数：60 个内容行 + 1 个重印表头 = 第二片行数 + 首片行数
    let lines_first = first_block.lines.len();
    let lines_second = second_block.lines.len();
    assert!(
        lines_second <= lines_first,
        "续片行数（{}，含重印表头）不应多于首片（{}）",
        lines_second,
        lines_first
    );
    // 第二片除重印表头外的每一行都在源内容里、且不重复（顺序由 T1 覆盖，这里查集合）
    for line in second_block.lines.iter().skip(1) {
        let text = line_text(line);
        assert!(doc.rows.contains(&text), "续片出现源内容之外的行：{text:?}");
    }
}

// ---------------------------------------------------------------------------
// TD-12 准入：单元格文本进入 PDF 文本层
// ---------------------------------------------------------------------------

/// ToUnicode CMap 里 bfchar 右侧声明的字符集（升序去重）：PDF 文本层能还原出哪些字。
///
/// 与 `tests/pdf_size.rs` 的同名判据同源：ToUnicode 流不压缩，所以直接从 PDF 字节
/// 解析即可；单元格文本若没进 `Block.lines[].glyphs`，这些字就不会被登记。
fn bfchar_chars(plain: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for blk in plain.split("beginbfchar").skip(1) {
        let body = blk.split("endbfchar").next().unwrap_or("");
        for line in body.lines() {
            let mut fields = line.split('<').skip(1).filter_map(|f| f.split('>').next());
            let (Some(_code), Some(units)) = (fields.next(), fields.next()) else {
                continue;
            };
            let mut buf: Vec<u16> = Vec::new();
            let mut i = 0usize;
            while i + 4 <= units.len() {
                if let Ok(u) = u16::from_str_radix(&units[i..i + 4], 16) {
                    buf.push(u);
                }
                i += 4;
            }
            if let Some(Ok(ch)) = char::decode_utf16(buf).next() {
                out.push(ch);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

#[test]
fn test_table_cell_text_in_pdf_text_layer() {
    let Some(doc) = table_doc("前言正文。", &[("甲", "乙"), ("丙", "丁"), ("戊", "己")])
    else {
        return;
    };
    let bytes = load_font().expect("字体");
    let font = FontRef::new(&bytes).expect("字体解析");
    let pdf = layout_to_pdf(&doc.res, &font);
    let plain = String::from_utf8_lossy(&pdf).to_string();
    let text_layer = bfchar_chars(&plain);
    assert!(!text_layer.is_empty(), "PDF 必须带 ToUnicode 文本层");
    // TD-12 的准入判据：**单元格文本逐字**出现在 PDF 文本层里。
    for (row, (a, b)) in doc.cells.iter().enumerate() {
        for (column, cell) in [a, b].iter().enumerate() {
            for ch in cell.chars() {
                assert!(
                    text_layer.contains(&ch),
                    "第 {row} 行第 {column} 列的单元格字符 {ch:?} 不在 PDF 文本层（TD-12 准入失败）"
                );
            }
        }
    }
    // 反空转：排版字形数 == 页面里字形实例数（渲染器若吞掉行盒，这里会不等）
    let glyphs: usize = doc
        .res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .map(|l| l.glyphs.len())
        .sum();
    assert_eq!(glyphs, doc.res.glyph_count, "字形记账必须与页面一致");
    assert!(
        glyphs >= doc.rows.concat().chars().count(),
        "字形数必须覆盖单元格文本"
    );
    // 负控制：`table` 进支持集后，`check_features` 仍逐项拒绝其它不支持特性（MT-1005）。
    // R-56①：实例随支持集更新——`crossref` 已登记，改用仍不支持的 `math`；断言强度不变。
    assert!(check_features(&["table".to_string()]).is_ok());
    let err = check_features(&["math".to_string()]).expect_err("math 仍不支持");
    assert!(err.to_string().contains("MT-1005"), "负控制必须报 MT-1005");
}

// ---------------------------------------------------------------------------
// 增量重排 × 表格：cache.result() == layout()（T-015 触碰 T-E7 缓存路径的验收）
// ---------------------------------------------------------------------------

/// 含表格的混排文档：段 → 表 → 段 → 表 → 段。
///
/// 返回 `(树, 第三段节点下标)`。文本块 3 个（`paragraphs_indexed` 下标 0/1/2），
/// 按 T-015 的 BlockId 契约，两张表的 `BlockId` 必须是 `3`、`4`（文本 id 空间之后）。
fn mixed_tree() -> (Tree, usize) {
    fn push_paragraph(nodes: &mut Vec<Node>, text: &str, seq: &mut usize) -> usize {
        let index = nodes.len();
        nodes.push(node(&format!("p-{:04}", *seq), "Paragraph", Some(0), text));
        *seq += 1;
        index
    }
    fn push_table(nodes: &mut Vec<Node>, cells: &[(&str, &str)], seq: &mut usize) -> usize {
        let table = nodes.len();
        nodes.push(node(&format!("tab-{:04}", *seq), "Table", Some(0), ""));
        *seq += 1;
        for (a, b) in cells {
            let row = nodes.len();
            nodes.push(node(
                &format!("tr-{:04}", *seq),
                "TableRow",
                Some(table),
                "",
            ));
            *seq += 1;
            for text in [a, b] {
                nodes.push(node(
                    &format!("tc-{:04}", *seq),
                    "TableCell",
                    Some(row),
                    text,
                ));
                *seq += 1;
            }
        }
        table
    }
    let mut nodes = vec![node("doc-0001", "Document", None, "")];
    let mut seq = 2usize;
    push_paragraph(&mut nodes, "第一段正文内容。", &mut seq);
    push_table(&mut nodes, &[("甲", "乙"), ("丙", "丁")], &mut seq);
    push_paragraph(&mut nodes, "第二段正文内容。", &mut seq);
    push_table(&mut nodes, &[("戊", "己"), ("庚", "辛")], &mut seq);
    let p3 = push_paragraph(&mut nodes, "第三段正文内容。", &mut seq);
    (
        {
            Tree {
                nodes,
                format_version: 4,
            }
        },
        p3,
    )
}

fn block_text(block: &Block) -> String {
    block
        .lines
        .iter()
        .flat_map(|line| line.glyphs.iter().map(|g| g.ch))
        .collect()
}

/// **增量 = 全量，含表格**（T-015 × T-E7 的联合判据）。
///
/// - 首次全量：`cache.result() == layout()`（表格必须出现在 cache 的页里）；
/// - 改一个**文本块**后增量重排：仍逐字段相等，`rebuilt_blocks == 1` 且不升级全量
///   （表格是静态盒：不参与单块重排、不因它升级）；
/// - `BlockId` 契约：文本块 id == `paragraphs_indexed` 下标（表格插入后不漂移），
///   表格 id 从文本块数起（3、4）。
#[test]
fn test_incremental_equals_full_with_tables() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let setup = PageSetup::a4_default();
    let (mut tree, p3) = mixed_tree();
    let mut cache = LayoutCache::new(&tree, &font, &setup).expect("首次全量排版");
    let full = layout(&tree, &font, &setup);
    assert_eq!(
        cache.result(),
        &full,
        "首次全量：cache.result() 必须与 layout::layout() 对含表格文档逐字段相等"
    );

    // BlockId 契约：文本块 id == 段落下标；表格 id = 文本块数 + k
    let texts = ["第一段正文内容。", "第二段正文内容。", "第三段正文内容。"];
    let mut text_ids: Vec<u32> = Vec::new();
    let mut all_ids: Vec<u32> = Vec::new();
    for page in &full.pages {
        for block in &page.blocks {
            all_ids.push(block.id.0);
            let text = block_text(block);
            for (i, expected) in texts.iter().enumerate() {
                if text.contains(expected) {
                    text_ids.push(block.id.0);
                    assert_eq!(
                        block.id.0, i as u32,
                        "文本块的 BlockId 必须等于 paragraphs_indexed 下标（{expected}）"
                    );
                }
            }
        }
    }
    assert_eq!(text_ids, vec![0, 1, 2], "三个文本块必须都出现且 id 不漂移");
    all_ids.sort_unstable();
    all_ids.dedup();
    assert_eq!(
        all_ids,
        vec![0, 1, 2, 3, 4],
        "两张表必须占 BlockId 3/4（文本 id 空间之后），实际 {all_ids:?}"
    );

    // 改最后一个文本块（段落下标 2），增量重排
    tree.nodes[p3].text.push('续');
    let mut dirty = DirtySet::new();
    assert!(dirty.mark_block(BlockId(2)), "第三段必须可标脏");
    let stats = cache
        .relayout_in_place(&tree, &dirty, &font)
        .expect("增量重排");
    let full_after = layout(&tree, &font, &setup);
    assert_eq!(
        cache.result(),
        &full_after,
        "增量重排（含表格文档）必须与全量逐字段相等"
    );
    assert_eq!(stats.rebuilt_blocks, 1, "改 1 个文本块只重排 1 块");
    assert!(!stats.escalated, "表格存在不得导致升级全量（表格是静态盒）");
}

// ---------------------------------------------------------------------------
// T-020 三线表框线（D-20 第 15 条）：layout 侧产 `PageItem::Rule`
// ---------------------------------------------------------------------------

/// 一页的 `PageItem` 摊平成 `(top, thickness)`；非 `Rule` 变体一律 panic
/// （行块策略下 `TableSlice`/`Text` 仍不构造，出现即渲染器静默丢内容）。
fn page_rules(page: &matia_core::layout::Page) -> Vec<(Length, Length)> {
    page.items
        .iter()
        .map(|item| match item {
            PageItem::Rule { top, thickness } => (*top, *thickness),
            other => panic!("表格页不允许 Rule 之外的 PageItem（渲染器会静默丢内容）：{other:?}"),
        })
        .collect()
}

fn sixty_row_cells() -> Vec<(String, String)> {
    (0..60)
        .map(|i| (format!("甲{i:02}"), format!("乙{i:02}")))
        .collect()
}

/// **T-020 内容等式**：跨 2+ 页的表格逐页断言三线表框线（D-20 第 15 条）。
///
/// 每页表片：顶部一条**顶线**；表头行下方一条**表头下线**（续片重印表头后也画）；
/// 表格**结束片**底部一条**底线**（中间片不画）。位置全部从公开产物反算：
/// - 顶线 `top` = `Block::top` − `thickness`（`Block::top` = 片段首行行框顶）；
/// - 表头下线 `top` = 表头行 `baseline` + 片段 `descent`（行底线）；
/// - 底线 `top` = 末行 `baseline` + 片段 `descent`。
///
/// 同时断言 `thickness == 1000`（常量 1 pt）与 `Page.items` 只含 `Rule`。
#[test]
fn test_table_three_line_rules_emitted() {
    let cells = sixty_row_cells();
    let cells: Vec<(&str, &str)> = cells
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let Some(doc) = table_doc("前言正文。", &cells) else {
        return;
    };
    let blocks = table_blocks(&doc);
    assert!(
        blocks.len() >= 2,
        "夹具必须跨页才能验证续片框线（实得 {} 片）",
        blocks.len()
    );
    let one_pt = Length::from_milli(1_000);
    let mut top_rule_pages: Vec<usize> = Vec::new();
    let mut header_rule_pages: Vec<usize> = Vec::new();
    let mut bottom_rule_pages: Vec<usize> = Vec::new();
    let last_fragment = blocks.len() - 1;
    for (k, (pi, block)) in blocks.iter().enumerate() {
        let first = block.lines.first().expect("表格片段必须至少一行");
        let last = block.lines.last().expect("表格片段必须至少一行");
        let mut expected: Vec<(Length, Length)> = vec![(block.top - one_pt, one_pt)];
        top_rule_pages.push(*pi);
        // 首片的表头是内容行、续片的表头是重印行——两者文本都等于第 0 行拼接文本。
        if line_text(first) == doc.header {
            expected.push((first.baseline + block.descent, one_pt));
            header_rule_pages.push(*pi);
        }
        if k == last_fragment {
            expected.push((last.baseline + block.descent, one_pt));
            bottom_rule_pages.push(*pi);
        }
        assert_eq!(
            page_rules(&doc.res.pages[*pi]),
            expected,
            "页 {pi} 的三线表框线必须恰好是 顶线(+表头下线)(+底线)，且位置 == 行几何内容等式"
        );
        // 反空转：顶线必须真的在表格首行行框顶之上（不是画在行里）。
        let first_row_top = first.baseline - block.ascent;
        assert!(
            doc.res.pages[*pi].items[0]
                == PageItem::Rule {
                    top: block.top - one_pt,
                    thickness: one_pt,
                },
            "页 {pi} 的第一条线必须是片段顶线（top = Block::top − 1pt）"
        );
        assert!(
            block.top - one_pt < first_row_top,
            "页 {pi} 的顶线（{}）必须位于首行行框顶（{}）之上",
            (block.top - one_pt).milli(),
            first_row_top.milli()
        );
    }
    // 条数内容等式：每页表片一条顶线（跨页续片也画）；每片表头下方一条表头下线；
    // 底线只在结束片画一条（中间片不画）。
    assert_eq!(
        top_rule_pages.len(),
        blocks.len(),
        "每页表片顶部必须恰好一条顶线（续片也画，T-020）"
    );
    assert_eq!(
        header_rule_pages.len(),
        blocks.len(),
        "每页出现表头/重印表头 → 表头下线一条（T-020）"
    );
    assert_eq!(
        bottom_rule_pages,
        vec![*blocks.last().map(|(pi, _)| pi).expect("非空")],
        "底线只在表格结束片画一条，中间片不画（T-020）"
    );
}

/// **T-020 不压行**：每条 `Rule` 的 `[top, top + thickness)` 与任何行（表格行/正文行）
/// 的行框 `[baseline − ascent, baseline + descent]` 都无**内部**交集——
/// 允许与行边界相接（顶线底 == 首行顶、表头下线顶 == 表头行底、底线顶 == 末行底），
/// 这正是"占高计入分页、不覆盖行内容"的几何判据。
#[test]
fn test_table_rules_do_not_overlap_rows() {
    let cells = sixty_row_cells();
    let cells: Vec<(&str, &str)> = cells
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let Some(doc) = table_doc("前言正文。", &cells) else {
        return;
    };
    let content_h = doc.content_height();
    let one_pt = Length::from_milli(1_000);
    let mut violations: Vec<String> = Vec::new();
    let mut rules_checked = 0usize;
    let mut rows_checked = 0usize;
    for (pi, page) in doc.res.pages.iter().enumerate() {
        let rules = page_rules(page);
        for (top, thickness) in &rules {
            assert_eq!(
                *thickness, one_pt,
                "线宽必须是常量 1000 毫点（1 pt，D-20 第 15 条三线表）"
            );
            if top.milli() < 0 {
                violations.push(format!("页 {pi}：Rule.top {} < 0", top.milli()));
            }
            let bottom = *top + *thickness;
            if bottom.milli() > content_h.milli() {
                violations.push(format!(
                    "页 {pi}：Rule 底 {} > 版心高 {}",
                    bottom.milli(),
                    content_h.milli()
                ));
            }
            rules_checked += 1;
        }
        for block in &page.blocks {
            for line in &block.lines {
                let row_top = line.baseline - block.ascent;
                let row_bottom = line.baseline + block.descent;
                rows_checked += 1;
                for (top, thickness) in &rules {
                    let bottom = *top + *thickness;
                    if *top < row_bottom && bottom > row_top {
                        violations.push(format!(
                            "页 {pi}：Rule [{}, {}) 压住行 [{}, {})",
                            top.milli(),
                            bottom.milli(),
                            row_top.milli(),
                            row_bottom.milli()
                        ));
                    }
                }
            }
        }
    }
    assert_eq!(
        violations,
        Vec::<String>::new(),
        "三线表框线不得覆盖表格行/正文行内容（只可与行边界相接）"
    );
    // 反空转：夹具必须真的产线、并且检查到很多行（否则上面的循环是空的）。
    assert!(
        rules_checked >= 3,
        "跨页表至少要检查到 3 条框线（实得 {rules_checked}）"
    );
    assert!(
        rows_checked >= 10,
        "至少要检查到 10 行（实得 {rows_checked}）"
    );
}

/// **T-020 零行为**：无表格文档的 `Page.items` 必须保持全空（I2 黄金判据），
/// 且页数/字形数与改前基线逐字段相等——有表格才走 `PageItem::Rule` 通道。
///
/// 两个语料：合成的 `lesson-3p.txt`（页数/字形数用 T-008 的改前基线钉值）；
/// 真实 v3 容器 `bench/a10-minimal/book.mta`（`Table` 节点数为 0）。
#[test]
fn test_no_table_document_has_no_rules() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let setup = PageSetup::a4_default();

    // 1) 合成无表文档：`layout_blocks` 的产物必须与改前逐字段一致（T-008 基线常数）。
    let text = std::fs::read_to_string(asset("docs/sample/lesson-3p.txt")).expect("样张缺失");
    let blocks = paragraphs_from_text(&text);
    let res = layout_blocks(&blocks, &font, &setup);
    assert!(
        res.pages.iter().all(|page| page.items.is_empty()),
        "无表格文档不得产任何 PageItem（P3 通道必须保持空，I2）"
    );
    assert_eq!(res.pages.len(), 3, "改前基线：lesson-3p = 3 页");
    // T-072 有意基线变更：标题编号默认启用 → +1 个编号字形（`1`，全角空格是胶）。
    assert_eq!(
        res.glyph_count, 4_844,
        "T-072 新基线：lesson-3p 字形总数（4843 + 1 个标题编号字形）"
    );
    assert_eq!(
        res.pages[0].blocks[0].top,
        Length::from_milli(698),
        "改前基线：首页首块 top（逐字段零变化）"
    );

    // 2) 真实 v3 容器（`a10-minimal`）：无 Table 节点 → 同样零 PageItem。
    let a10 = std::fs::read(asset("bench/a10-minimal/book.mta")).expect("a10 语料缺失");
    let archive = matia_core::container::MtaArchive::open(&a10).expect("a10 容器");
    let canonical = archive.canonical().expect("a10 canonical");
    let text = std::str::from_utf8(canonical).expect("a10 canonical 必须是 UTF-8");
    let tree = Tree::from_canonical(text).expect("a10 canonical 可解析");
    let res = layout(&tree, &font, &setup);
    assert!(
        res.pages.iter().all(|page| page.items.is_empty()),
        "无 Table 节点的 a10 文档不得产任何 PageItem（Rule 只属于表格片）"
    );
    // 改前基线（本任务只对含 Table 的页新增 Rule，无表文档必须逐字段不变）：
    // 页数/字形数是同一份 a10 语料在 HEAD 上的产物，改后必须逐字段相等。
    assert_eq!(res.pages.len(), 2, "改前基线：a10-minimal = 2 页");
    // T-072 有意基线变更：编号默认启用 → a10 的 5 个标题各多一个编号字形
    // （1568 + 5 = 1573；全角空格是胶、不产字形）。
    assert_eq!(
        res.glyph_count, 1_573,
        "T-072 新基线：a10-minimal 字形总数（1568 + 5 个标题编号字形）"
    );
}
