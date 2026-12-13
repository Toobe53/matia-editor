// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **TD-16 / T-077 页眉页脚 v1** 验收（规格 `docs/dev/header-footer-spec.md`）。
//!
//! 判据全部是**内容等式**（从 `Tree` / `PageSetup` 手算期望，与排版产物逐字段比较），
//! 不是阈值/近似：
//!
//! 1. [`test_header_odd_even_text`]：3 页跨章文档逐页断言——奇数页页眉 == 当前章名
//!    （去自动编号前缀）、偶数页 == 书名；
//! 2. [`test_footer_page_number_outer`]：页脚页码**外侧**——奇数页右缘 == 版心右缘、
//!    偶数页左缘 == 版心左缘，文本 == 页码数字、字号 9000；
//! 3. [`test_toc_page_has_header_without_footer_number`]：目录页有页眉、**没有**页脚页码；
//! 4. [`test_furniture_not_in_content_blocks`]：Furniture 只在 `Page.items`，`Page.blocks`
//!    与无 furniture 入口逐字段相同；
//! 5. [`test_furniture_does_not_change_pagination`]：开/关页眉页脚 → 页数、每页 blocks、
//!    Rule 几何、`glyph_count` 逐字段相同（只有 Furniture 新增）。
//!
//! 负控制：[`test_no_title_even_page_has_no_header`]（`doc_title = None` → 偶数页无页眉、
//! 不 panic）。四端渲染：[`test_furniture_rendered_in_four_outputs`]（PDF/SVG/HTML/GUI
//! 光栅器）；局部光栅化一致性：[`test_furniture_partial_raster_equals_full`]。
//!
//! 字体缺失时（LFS 未拉取）按仓内既有约定跳过依赖字体的用例，而不是伪造排版结果。
//!
//! 跑：`cargo test -p matia-core --test headers_footers`

use std::path::PathBuf;

use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::geom::Length;
use matia_core::layout::{
    layout as layout_plain_entry, layout_with_furniture, Block, BlockKind, FurnitureOpts,
    LayoutResult, Page, PageItem, PageSetup, FURNITURE_FOOTER_ID, FURNITURE_HEADER_ID,
    FURNITURE_SIZE_MILLI,
};
use matia_core::raster::{RasterRect, Renderer};
use matia_core::render::registry::{Capabilities, ExportOpts, ExporterId, Registry};
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";
const DOC_TITLE: &str = "页眉页脚验收书名";

// ---------------------------------------------------------------- 夹具

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 字体缺失时返回 `None`（CI 会拉字体；本地缺字体时与既有测试同约定跳过）。
fn font_bytes() -> Option<Vec<u8>> {
    let bytes = std::fs::read(asset(FONT_REL)).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(bytes)
}

fn with_font<T>(f: impl FnOnce(&FontRef<'_>) -> T) -> Option<T> {
    let bytes = font_bytes()?;
    let font = FontRef::new(&bytes).ok()?;
    Some(f(&font))
}

fn node(id: &str, kind: &str, parent: Option<usize>, text: &str) -> Node {
    Node {
        id: id.to_string(),
        kind: kind.to_string(),
        parent,
        unknown: false,
        text: text.to_string(),
        props: NodeProps::default(),
    }
}

fn heading1(id: &str, text: &str) -> Node {
    let mut n = node(id, "Heading", Some(1), text);
    n.props.heading_level = Some(1);
    n
}

fn paragraph(id: &str, text: &str) -> Node {
    node(id, "Paragraph", Some(1), text)
}

/// 版心 200pt 的 A4：正文字号 10.5pt / 行距 1.5 → 每页约 6 个单行段落。
/// 标题块占 pitch + 整行段后距（27 + 27 pt），所以下面的夹具恰好 3 页。
fn setup_3pages() -> PageSetup {
    let mut s = PageSetup::a4_default();
    s.height = s.margin + s.margin + Length::from_pt(200);
    s
}

/// 单行填充段（40 字以内 → 版心宽 453.5pt 下必为 1 行，每段占 32.25pt 左右）。
fn filler(index: usize) -> Node {
    paragraph(
        &format!("par-{index:04}"),
        &format!("第{index:02}段填充文字用于控制分页并且保持版面稳定可复现"),
    )
}

/// 3 页跨章夹具：`第一章`（4 段）→ 页 2 上的 `第二章`；页 1/3 是奇数页、页 2 是偶数页。
fn three_page_tree() -> Tree {
    let mut nodes = vec![
        node("doc-0001", "Document", None, ""),
        node("sec-0002", "Section", Some(0), ""),
        heading1("h-0003", "第一章"),
    ];
    for i in 1..=4 {
        nodes.push(filler(i));
    }
    nodes.push(heading1("h-0004", "第二章"));
    for i in 5..=10 {
        nodes.push(filler(i));
    }
    Tree {
        nodes,
        format_version: 4,
    }
}

/// 目录夹具：`第一章` + 若干填充段 + `TOC` + 尾部填充段（TOC 落在第 2 页/偶数页）。
fn toc_tree() -> Tree {
    let mut nodes = vec![
        node("doc-0001", "Document", None, ""),
        node("sec-0002", "Section", Some(0), ""),
        heading1("h-0003", "第一章"),
    ];
    for i in 1..=6 {
        nodes.push(filler(i));
    }
    nodes.push(node("toc-0007", "TOC", Some(1), ""));
    for i in 7..=10 {
        nodes.push(filler(i));
    }
    Tree {
        nodes,
        format_version: 4,
    }
}

/// 含表格夹具（产 `PageItem::Rule` 三线表框线）：`Document > [第一章, Paragraph, Table]`。
fn table_tree() -> Tree {
    let mut nodes = vec![
        node("doc-0001", "Document", None, ""),
        node("sec-0002", "Section", Some(0), ""),
        heading1("h-0003", "第一章"),
        paragraph("p-0004", "表格前的说明文字。"),
    ];
    let table = nodes.len();
    nodes.push(node("tab-0005", "Table", Some(0), ""));
    let mut seq = 6usize;
    for (a, b) in [("甲", "乙"), ("丙", "丁"), ("戊", "己")] {
        let row = nodes.len();
        nodes.push(node(&format!("tr-{seq:04}"), "TableRow", Some(table), ""));
        seq += 1;
        for text in [a, b] {
            nodes.push(node(&format!("tc-{seq:04}"), "TableCell", Some(row), text));
            seq += 1;
        }
    }
    Tree {
        nodes,
        format_version: 4,
    }
}

fn layout_plain(tree: &Tree, font: &FontRef<'_>, setup: &PageSetup) -> LayoutResult {
    layout_plain_entry(tree, font, setup)
}

fn layout_furniture(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
    title: Option<&str>,
) -> LayoutResult {
    layout_with_furniture(
        tree,
        font,
        setup,
        &FurnitureOpts {
            doc_title: title,
            enabled: true,
        },
    )
    .0
}

/// 页眉块（保留 id [`FURNITURE_HEADER_ID`]）；没有页眉返回 `None`。
fn header_of(page: &Page) -> Option<&Block> {
    page.items.iter().find_map(|item| match item {
        PageItem::Furniture(block) if block.id == FURNITURE_HEADER_ID => Some(block),
        _ => None,
    })
}

/// 页脚块（保留 id [`FURNITURE_FOOTER_ID`]）；目录页没有页脚 → `None`。
fn footer_of(page: &Page) -> Option<&Block> {
    page.items.iter().find_map(|item| match item {
        PageItem::Furniture(block) if block.id == FURNITURE_FOOTER_ID => Some(block),
        _ => None,
    })
}

fn line_text(block: &Block) -> String {
    block
        .lines
        .iter()
        .flat_map(|line| line.glyphs.iter())
        .map(|g| g.ch)
        .collect()
}

/// 页眉页脚基线相对版心边缘的偏移 = `round(页边距 × 0.6)`（D-20 第 16 条）。
/// 测试侧**独立重算**（不用实现里的私有函数），是内容等式的一部分。
fn expected_margin_offset(setup: &PageSetup) -> Length {
    let m = i64::from(setup.margin.milli());
    Length::from_milli(((m * 6 + 5) / 10) as i32)
}

/// 目录页 = 含 TOC 生成块的页。TOC 块的文本 = 条目标题 + 页码标签（R-33 的块文本契约）：
/// 本章只有 `第一章` 一个标题，所以目录块文本 = `1　第一章1`（编号+全角空格+标题+页码）；
/// 标题块本身 kind 是 `Heading1`，因此"Paragraph 且以标题编号前缀开头"唯一命中目录块。
fn toc_page_index(res: &LayoutResult) -> Option<usize> {
    res.pages.iter().position(|page| {
        page.blocks.iter().any(|block| {
            block.kind == BlockKind::Paragraph && block.text.starts_with("1\u{3000}第一章")
        })
    })
}

// ---------------------------------------------------------------- 1) 奇偶页眉

#[test]
fn test_header_odd_even_text() {
    let Some(got) = with_font(|font| {
        let setup = setup_3pages();
        let tree = three_page_tree();
        let res = layout_furniture(&tree, font, &setup, Some(DOC_TITLE));
        assert_eq!(res.pages.len(), 3, "夹具必须恰好 3 页（跨章）");
        (setup, res)
    }) else {
        return;
    };
    let (setup, res) = got;
    let offset = expected_margin_offset(&setup);
    let content_width = setup.content_width();

    // 逐页的内容等式：页 1（奇）= 第一章、页 2（偶）= 书名、页 3（奇）= 第二章。
    let expected = ["第一章", DOC_TITLE, "第二章"];
    for (index, page) in res.pages.iter().enumerate() {
        let header = header_of(page).expect("每页都应有页眉（奇数页有章名、偶数页有书名）");
        assert_eq!(
            header.text,
            expected[index],
            "第 {} 页页眉块文本必须 == 期望章名/书名（自动编号前缀已剥）",
            index + 1
        );
        assert_eq!(line_text(header), expected[index], "页眉字形文本同源");
        assert_eq!(header.fragment, index as u16, "fragment = 页下标");
        assert_eq!(header.lines.len(), 1, "页眉是一行");
        let line = &header.lines[0];

        // 位置：基线距版心顶 = −(页边距 × 0.6)；字号 9pt。
        let expected_baseline = Length::from_milli(-offset.milli());
        assert_eq!(
            line.baseline, expected_baseline,
            "页眉基线在版心顶之上（负 y）"
        );
        assert_eq!(header.top, zero_minus_abs(offset, header.ascent));
        for glyph in &line.glyphs {
            assert_eq!(
                glyph.size,
                Length::from_milli(FURNITURE_SIZE_MILLI),
                "页眉字号 == 9pt"
            );
        }
        // 水平居中：左缘留白 == 右缘留白（用字形几何独立重算）。
        let first = line.glyphs.first().expect("页眉非空");
        let last = line.glyphs.last().expect("页眉非空");
        assert_eq!(
            first.x,
            content_width - (last.x + last.advance),
            "页眉必须水平居中（左右留白相等）"
        );
        assert_ne!(first.x, Length::ZERO, "页眉不是左对齐");
    }
}

/// `-(offset) - ascent`：页眉块顶（行框顶）的期望值。
fn zero_minus_abs(offset: Length, ascent: Length) -> Length {
    Length::from_milli(offset.milli().saturating_neg() - ascent.milli())
}

// ---------------------------------------------------------------- 2) 页脚外侧

#[test]
fn test_footer_page_number_outer() {
    let Some(got) = with_font(|font| {
        let setup = setup_3pages();
        let tree = three_page_tree();
        let res = layout_furniture(&tree, font, &setup, Some(DOC_TITLE));
        assert_eq!(res.pages.len(), 3, "夹具必须恰好 3 页");
        (setup, res)
    }) else {
        return;
    };
    let (setup, res) = got;
    let content_width = setup.content_width();
    let offset = expected_margin_offset(&setup);
    let expected_baseline = setup.content_height() + offset;

    for (index, page) in res.pages.iter().enumerate() {
        let footer = footer_of(page).expect("本夹具无目录页，每页都应有页脚页码");
        let number = (index + 1).to_string();
        assert_eq!(
            footer.text, number,
            "页脚块文本 == 页码数字（不含“第 x 页”）"
        );
        assert_eq!(line_text(footer), number, "页脚字形文本同源");
        assert_eq!(footer.fragment, index as u16, "fragment = 页下标");
        assert_eq!(footer.lines.len(), 1, "页脚是一行");
        let line = &footer.lines[0];
        assert_eq!(
            line.baseline, expected_baseline,
            "页脚基线距版心底 = +(页边距 × 0.6)"
        );
        for glyph in &line.glyphs {
            assert_eq!(
                glyph.size,
                Length::from_milli(FURNITURE_SIZE_MILLI),
                "页脚字号 == 9pt"
            );
        }
        let first = line.glyphs.first().expect("页脚非空");
        let last = line.glyphs.last().expect("页脚非空");
        if index.is_multiple_of(2) {
            // 奇数页（1-based）：右对齐版心右缘——最右字形的右缘 == 版心右缘。
            assert_eq!(
                last.x + last.advance,
                content_width,
                "奇数页页码右缘必须贴版心右缘"
            );
            assert_ne!(first.x, Length::ZERO, "奇数页页码在版心右侧（外侧）");
        } else {
            // 偶数页（1-based）：左对齐版心左缘。
            assert_eq!(first.x, Length::ZERO, "偶数页页码左缘必须贴版心左缘");
        }
    }
}

// ---------------------------------------------------------------- 3) 目录页

#[test]
fn test_toc_page_has_header_without_footer_number() {
    let Some(got) = with_font(|font| {
        let setup = setup_3pages();
        let tree = toc_tree();
        let res = layout_furniture(&tree, font, &setup, Some(DOC_TITLE));
        (tree, setup, res)
    }) else {
        return;
    };
    let (_tree, _setup, res) = got;
    let toc_page = toc_page_index(&res).expect("夹具必须含一页目录（TOC 生成块）");

    let page = &res.pages[toc_page];
    let header = header_of(page).expect("目录页**要印页眉**");
    // 第 2 页（0-based 1）是偶数页 → 页眉 = 书名；奇数页 → 章名。两种都按页序断言。
    let expected = if toc_page.is_multiple_of(2) {
        "第一章"
    } else {
        DOC_TITLE
    };
    assert_eq!(header.text, expected, "目录页页眉按奇偶页规则照印");
    assert!(
        footer_of(page).is_none(),
        "目录页**不印页脚页码**（规格 §1）"
    );

    // 其它页仍然有页脚页码（负控制：不是"所有页都没页脚"）。
    let mut other_with_footer = 0usize;
    for (index, page) in res.pages.iter().enumerate() {
        if index == toc_page {
            continue;
        }
        assert!(footer_of(page).is_some(), "非目录页 {index} 必须有页脚页码");
        other_with_footer += 1;
    }
    assert_ne!(other_with_footer, 0, "夹具必须有非目录页");
}

// ---------------------------------------------------------------- 4) 通道隔离

#[test]
fn test_furniture_not_in_content_blocks() {
    let Some(got) = with_font(|font| {
        let setup = setup_3pages();
        let tree = three_page_tree();
        let plain = layout_plain(&tree, font, &setup);
        let enabled = layout_furniture(&tree, font, &setup, Some(DOC_TITLE));
        let disabled = layout_with_furniture(
            &tree,
            font,
            &setup,
            &FurnitureOpts {
                doc_title: Some(DOC_TITLE),
                enabled: false,
            },
        )
        .0;
        (plain, enabled, disabled)
    }) else {
        return;
    };
    let (plain, enabled, disabled) = got;

    // `enabled = false` 与默认 `layout()` 逐字段相同（入口级零行为变化）。
    assert_eq!(
        disabled.pages, plain.pages,
        "enabled=false 必须与 layout() 逐字段相同"
    );
    assert_eq!(disabled.glyph_count, plain.glyph_count);

    assert_eq!(enabled.pages.len(), plain.pages.len());
    let mut furniture_total = 0usize;
    for (index, (page, plain_page)) in enabled.pages.iter().zip(&plain.pages).enumerate() {
        // Page.blocks 逐字段相同：Furniture **不进**正文块序列。
        assert_eq!(
            page.blocks, plain_page.blocks,
            "第 {index} 页 blocks 必须不变"
        );
        assert_eq!(page.grid, plain_page.grid, "第 {index} 页基线网格必须不变");
        // 块 id 里不出现保留的 furniture id。
        for block in &page.blocks {
            assert_ne!(block.id, FURNITURE_HEADER_ID);
            assert_ne!(block.id, FURNITURE_FOOTER_ID);
        }
        // 非 Furniture 的 items 与无 furniture 入口逐项相同。
        let plain_items: Vec<&PageItem> = plain_page
            .items
            .iter()
            .filter(|item| !matches!(item, PageItem::Furniture(_)))
            .collect();
        let other_items: Vec<&PageItem> = page
            .items
            .iter()
            .filter(|item| !matches!(item, PageItem::Furniture(_)))
            .collect();
        assert_eq!(
            other_items, plain_items,
            "第 {index} 页非 Furniture items 必须不变"
        );
        // 每个 Furniture 都只出现在 items 里，且都是 Block（行/字形/块文本自洽）。
        for item in &page.items {
            if let PageItem::Furniture(block) = item {
                furniture_total += 1;
                assert!(!block.lines.is_empty(), "Furniture 必须是可画的文字块");
                assert!(
                    block.text.is_empty() || !block.lines.is_empty(),
                    "Furniture 块文本与行同源"
                );
            }
        }
    }
    assert_eq!(
        furniture_total,
        enabled.pages.len() * 2,
        "3 页文档每页恰好 2 个 Furniture（页眉 + 页脚）"
    );

    // 负控制：默认 `layout()` **不产** Furniture（I2 零行为变化的入口保证）。
    let default_total: usize = plain
        .pages
        .iter()
        .flat_map(|page| page.items.iter())
        .filter(|item| matches!(item, PageItem::Furniture(_)))
        .count();
    assert_eq!(default_total, 0, "默认 layout() 不许产 Furniture");
}

// ---------------------------------------------------------------- 5) 分页不变

#[test]
fn test_furniture_does_not_change_pagination() {
    let Some(got) = with_font(|font| {
        let setup = setup_3pages();
        let tree = table_tree();
        let plain = layout_plain(&tree, font, &setup);
        let enabled = layout_furniture(&tree, font, &setup, Some(DOC_TITLE));
        (plain, enabled)
    }) else {
        return;
    };
    let (plain, enabled) = got;
    // 夹具前提：表格产三线表 Rule（否则"Rule 几何不变"这条判据没东西可验）。
    let plain_rules = plain
        .pages
        .iter()
        .map(|page| {
            page.items
                .iter()
                .filter(|item| matches!(item, PageItem::Rule { .. }))
                .count()
        })
        .sum::<usize>();
    assert_ne!(plain_rules, 0, "表格夹具必须产 PageItem::Rule");

    assert_eq!(
        enabled.pages.len(),
        plain.pages.len(),
        "页眉页脚**不占版心高**，页数必须不变"
    );
    assert_eq!(enabled.glyph_count, plain.glyph_count, "正文字形数必须不变");
    assert_eq!(enabled.setup, plain.setup);

    for (index, (page, plain_page)) in enabled.pages.iter().zip(&plain.pages).enumerate() {
        assert_eq!(
            page.blocks, plain_page.blocks,
            "第 {index} 页正文逐字段相同"
        );
        // Rule/Image 的几何逐字段相同（Furniture 之外的 items 完全一致）。
        let plain_items: Vec<&PageItem> = plain_page
            .items
            .iter()
            .filter(|item| !matches!(item, PageItem::Furniture(_)))
            .collect();
        let other_items: Vec<&PageItem> = page
            .items
            .iter()
            .filter(|item| !matches!(item, PageItem::Furniture(_)))
            .collect();
        assert_eq!(
            other_items, plain_items,
            "第 {index} 页 Rule/Image 几何必须逐字段不变"
        );
        // 每页只多出 Furniture（页眉 + 页脚；目录页只有页眉）。
        let extra = page.items.len() - plain_items.len();
        assert!(
            extra == 1 || extra == 2,
            "第 {index} 页只应为 Furniture 新增 1~2 项，实际 {extra}"
        );
    }
}

// ---------------------------------------------------------------- 负控制

#[test]
fn test_no_title_even_page_has_no_header() {
    let Some(got) = with_font(|font| {
        let setup = setup_3pages();
        let tree = three_page_tree();
        let res = layout_furniture(&tree, font, &setup, None);
        assert_eq!(res.pages.len(), 3);
        res
    }) else {
        return;
    };
    let res = got;
    // 页 2 是偶数页：doc_title = None → **不印**页眉；奇数页照旧有章名页眉。
    assert!(
        header_of(&res.pages[1]).is_none(),
        "doc_title=None 时偶数页不许印页眉"
    );
    assert_eq!(
        header_of(&res.pages[0]).expect("奇数页页眉仍在").text,
        "第一章"
    );
    assert_eq!(
        header_of(&res.pages[2]).expect("奇数页页眉仍在").text,
        "第二章"
    );
    // 负控制的另一半：不 panic（本测试能走到这里即证明）且页脚不受影响。
    assert_eq!(
        footer_of(&res.pages[1])
            .expect("页脚页码与 doc_title 无关")
            .text,
        "2"
    );
}

// ---------------------------------------------------------------- 四端渲染

#[test]
fn test_furniture_rendered_in_four_outputs() {
    let Some(got) = with_font(|font| {
        let setup = setup_3pages();
        let tree = three_page_tree();
        let enabled = layout_furniture(&tree, font, &setup, Some(DOC_TITLE));
        let disabled = layout_plain(&tree, font, &setup);
        let registry = Registry::with_builtin();
        let opts = ExportOpts::new(DOC_TITLE.to_string());
        let need = Capabilities::NONE;
        let pdf = registry
            .export(ExporterId::Pdf, &enabled, font, &opts, &need)
            .expect("带页眉页脚的 PDF 导出必须成功");
        let svg = registry
            .export(ExporterId::Svg, &enabled, font, &opts, &need)
            .expect("带页眉页脚的 SVG 导出必须成功");
        let html = registry
            .export(ExporterId::Html, &enabled, font, &opts, &need)
            .expect("带页眉页脚的 HTML 导出必须成功");
        let pdf_plain = registry
            .export(ExporterId::Pdf, &disabled, font, &opts, &need)
            .expect("无页眉页脚的 PDF 导出必须成功");
        (enabled, disabled, pdf, svg, html, pdf_plain)
    }) else {
        return;
    };
    let (enabled, disabled, pdf, svg, html, pdf_plain) = got;

    // ---- PDF：页内容流里有 9pt 字形轮廓（`cm` 的缩放 = 9/1000 = 0.009000）----
    let pdf_text = String::from_utf8_lossy(&pdf);
    assert!(
        pdf_text.contains("0.009000 0 0 0.009000"),
        "PDF 页内容流必须画 9pt 的页眉页脚字形轮廓"
    );
    assert_ne!(pdf, pdf_plain, "开/关页眉页脚的 PDF 字节必须不同");

    // ---- SVG / HTML：页眉页脚是独立的 `<g class=\"furniture\">` 字形路径 ----
    let svg_text = String::from_utf8_lossy(&svg);
    assert!(
        svg_text.contains("class=\"furniture\""),
        "SVG 必须有 furniture 分组"
    );
    assert!(
        svg_text.matches("class=\"furniture\"").count() >= enabled.pages.len(),
        "SVG 每页都要有 furniture 分组（页眉/页脚分别在各自分组里）"
    );
    let html_text = String::from_utf8_lossy(&html);
    assert!(
        html_text.contains("class=\"furniture\""),
        "HTML 必须有 furniture 分组"
    );

    // ---- GUI 光栅器：页眉带/页脚带在有 Furniture 时有墨、无 Furniture 时纯白 ----
    let bytes = font_bytes().expect("字体已在 with_font 中确认存在");
    let renderer = Renderer::new(&bytes).expect("字体可解析");
    let w = 600u32;
    let h = 848u32;
    let ink = renderer.rasterize(&enabled, 0, w, h).expect("光栅化");
    let plain = renderer.rasterize(&disabled, 0, w, h).expect("光栅化");
    assert_eq!(ink.width, w);
    assert_eq!(plain.width, w);
    let offset = expected_margin_offset(&enabled.setup);
    // 页眉基线（版心坐标）→ 画布像素 y；它上方的区域在无页眉页脚时必定纯白。
    let header_baseline = Length::from_milli(-offset.milli());
    let (_, header_y) = ink.page_to_px(&enabled, Length::ZERO, header_baseline);
    let header_y = header_y.ceil() as usize + 1;
    assert!(header_y + 1 < h as usize);
    let band = |img: &matia_core::raster::RasterImage, rows: core::ops::Range<usize>| {
        rows.map(|row| &img.gray[row * w as usize..(row + 1) * w as usize])
            .flat_map(|r| r.iter())
            .filter(|v| **v > 0)
            .count()
    };
    assert!(band(&plain, 0..header_y) == 0, "无页眉页脚时页眉带必须纯白");
    assert!(
        band(&ink, 0..header_y) > 0,
        "GUI 光栅器必须画出页眉字形（页边距区，负 y 不裁剪）"
    );
    // 页脚带：版心底之下到画布底。
    let (_, content_bottom_y) =
        ink.page_to_px(&enabled, Length::ZERO, enabled.setup.content_height());
    let footer_top = content_bottom_y.ceil() as usize + 1;
    assert!(footer_top < h as usize);
    assert!(
        band(&plain, footer_top..h as usize) == 0,
        "无页眉页脚时页脚带必须纯白"
    );
    assert!(
        band(&ink, footer_top..h as usize) > 0,
        "GUI 光栅器必须画出页脚页码字形"
    );
}

// ---------------------------------------------------------------- 局部光栅化一致

#[test]
fn test_furniture_partial_raster_equals_full() {
    let Some(got) = with_font(|font| {
        let setup = setup_3pages();
        let tree = three_page_tree();
        let res = layout_furniture(&tree, font, &setup, Some(DOC_TITLE));
        (res, setup)
    }) else {
        return;
    };
    let (res, setup) = got;
    let bytes = font_bytes().expect("字体已在 with_font 中确认存在");
    let renderer = Renderer::new(&bytes).expect("字体可解析");
    let w = 600u32;
    let h = 848u32;
    let full = renderer.rasterize(&res, 0, w, h).expect("整页光栅化");
    // 页眉带（含页眉字形）局部重绘：结果必须与整页同区域**逐字节相同**。
    let offset = expected_margin_offset(&setup);
    let header_baseline = Length::from_milli(-offset.milli());
    let (_, header_y) = full.page_to_px(&res, Length::ZERO, header_baseline);
    let band_h = (header_y.ceil() as u32).saturating_add(4).min(h);
    let rect = RasterRect {
        x: 0,
        y: 0,
        width: w,
        height: band_h,
    };
    let partial = renderer
        .rasterize_rect(&res, 0, w, h, rect)
        .expect("局部光栅化");
    assert_eq!(partial.width, w);
    assert_eq!(partial.height, band_h);
    let region = &full.gray[0..(w * band_h) as usize];
    assert_eq!(
        partial.gray, region,
        "页眉带的局部光栅化必须与整页同区域逐字节相同"
    );
    assert!(partial.gray.iter().any(|v| *v > 0), "页眉带必须有墨");
}
