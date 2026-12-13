// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **T-073 / S-19 验收**：块文本通道 → PDF 书签标题与文本层 100% 保真
//! （D-21 已批准；通道设计见 `docs/adr/0024-layoutresult-block-text.md`）。
//!
//! T-073 的两条判据（名字是任务书钉死的）：
//!
//! | # | 断言 | 测试 |
//! |---|---|---|
//! | 1 | `/Outlines` 的 `/Title` 解码后 == 源标题（含空格/连字多码点） | [`test_pdf_outlines_title_from_block_text`] |
//! | 2 | 文本层序列（去行分隔）== 源文本序列，逐字节相等（空格不丢、连字逐字符） | [`test_text_layer_sequence_roundtrip_100pct`] |
//!
//! **R-33 续作**：生成块（表格行 / 目录行 / 页码 / 脚注区）也补上 `Block.text`，
//! 文本层对含表/目录/脚注文档同样逐字节保真（T-073 时这些块走字形反推，
//! 见 ADR-0024 §3.1-1 的登记缺口）：
//!
//! | # | 断言 | 测试 |
//! |---|---|---|
//! | 3 | 四类生成块的 `Block.text` == 源内容等式，且簇区间可映射 | [`test_generated_block_text_channels`] |
//! | 4 | 含表格+目录文档：文本层序列 == 期望（表格列间空格不丢） | [`test_text_layer_100pct_with_tables_and_toc`] |
//! | 5 | 含脚注文档：注区块文本层序列 == `编号+注文`（空格不丢） | [`test_text_layer_footnote_area_100pct`] |
//! | 6 | 负控制：无生成块样张三格式 sha 与改前逐字节相同 | [`test_no_generated_block_document_unchanged`] |
//!
//! # 为什么这是"通道级"判据
//!
//! S-19 的病根是 `LayoutResult` 只有字形、没有块文本：空白（KP 胶）不产字形，
//! 连字一个字形覆盖多个码点——从字形 `ch` 反推标题必然丢空格、只拿连字首码点。
//! T-073 把**块文本**放进 `Block::text`（ADR-0024），两条判据都从"源文本 vs 产物"
//! 直接比较，不经过任何实现的中间投影：
//! - 书签：源标题文本（编号入口下 = `编号 + 全角空格 + 标题`）→ PDF `/Title` 的
//!   UTF-16BE 解码串，逐字符相等；
//! - 文本层：源块文本序列 → [`matia_core::render::pdf::to_pdf_text`] 重建的字符序列，
//!   去掉行分隔后**逐字节相等**（空格、连字多码点都算在内）。
//!
//! # 负控制（旧路径会红，写在这里而不是断言旧实现）
//!
//! 旧实现的书签标题 = 逐簇取首字形的 `ch`：本文件的标题 `office flow 空格` 在旧路径
//! 下会变成 `1中文officeflow空格`（英文空格是胶、不产字形；`fi`/`fl` 连字只取首码点）。
//! 断言 1 因此**不可能**在旧实现上通过——它要求 `/Title` 与源标题逐字相等，旧路径
//! 连空格都没有。文本层同理：旧路径的 `to_pdf_text` 等价物会丢全部英文空格。

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::layout::{
    layout, layout_blocks, paragraphs_from_text, Block, BlockKind, LayoutResult, Line, PageSetup,
    FOOTNOTE_AREA_ID,
};
use matia_core::render::pdf::{layout_to_pdf, to_pdf_text};
use matia_core::render::registry::{Capabilities, ExportOpts, ExporterId, Registry};
use skrifa::FontRef;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// 夹具
// ---------------------------------------------------------------------------

fn font_bytes() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    ))
    .expect("样张字体缺失：先跑 scripts/bootstrap.sh")
}

fn with_font<T>(f: impl FnOnce(&FontRef<'_>) -> T) -> Option<T> {
    let bytes = font_bytes();
    if bytes.is_empty() {
        return None;
    }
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

/// 标题：中文 + 英文空格 + 连字（`office` 的 ffi、`flow` 的 fl）+ 再一个空格。
/// 旧字形反推会丢掉全部空格并把连字缩成首码点（负控制的靶子）。
const OUTLINE_TITLE: &str = "中文 office flow 标题";

/// UTF-16BE 十六进制（与 `pdf_text_string` 的非 ASCII 分支同一编码）。
fn utf16be_hex(s: &str) -> String {
    s.encode_utf16().map(|u| format!("{u:04X}")).collect()
}

// ---------------------------------------------------------------------------
// 判据 1：书签标题按块文本
// ---------------------------------------------------------------------------

#[test]
fn test_pdf_outlines_title_from_block_text() {
    let Some(ok) = with_font(|font| {
        let mut heading = node("h-0002", "Heading", Some(0), OUTLINE_TITLE);
        heading.props.heading_level = Some(1);
        let tree = Tree {
            nodes: vec![
                node("doc-0001", "Document", None, ""),
                heading,
                node(
                    "p-0003",
                    "Paragraph",
                    Some(0),
                    "正文一段，用来让标题后面有内容。",
                ),
            ],
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        };
        let setup = PageSetup::a4_default();
        let res = layout(&tree, font, &setup);

        // 前置：标题块必须真的排出来（不是空文档上的空断言）。
        let heading_block = res
            .pages
            .iter()
            .flat_map(|p| p.blocks.iter())
            .find(|b| b.kind.heading_level() == Some(1))
            .expect("标题块必须落页");
        // T-072：编号默认启用 → 块文本 = `编号 + 全角空格 U+3000 + 原标题`。
        let want_title = format!("1\u{3000}{OUTLINE_TITLE}");
        assert_eq!(
            heading_block.text, want_title,
            "块文本必须逐字等于 `编号+全角空格+标题`（这是书签标题的唯一来源）"
        );

        // 前置：字体确实有连字（liga）——否则"连字多码点"这条没被检验。
        // `office` → `ffi`、`flow` → `fl` 各一处多码点簇（内容等式，不是"有几处"）。
        let ligature_texts: Vec<String> = heading_block
            .lines
            .iter()
            .flat_map(|line| line.glyphs.iter())
            .map(|glyph| {
                &heading_block.text[glyph.cluster_start as usize..glyph.cluster_end as usize]
            })
            .filter(|text| text.chars().count() > 1)
            .map(str::to_string)
            .collect();
        assert_eq!(
            ligature_texts,
            vec!["ffi".to_string(), "fl".to_string()],
            "标题里的多码点簇必须恰是 office 的 `ffi` 与 flow 的 `fl`（顺序也钉住）——\
             字体连字没了的话本判据退回单码点，检验不到 S-19"
        );

        // 判据：PDF 里的 `/Title` 解码后逐字等于源标题（编号 + 全角空格 + 标题）。
        let pdf = layout_to_pdf(&res, font);
        let heap = String::from_utf8_lossy(&pdf);
        let want = format!("/Title <FEFF{}>", utf16be_hex(&want_title));
        assert!(
            heap.contains(&want),
            "`/Title` 必须逐字等于源标题（UTF-16BE+BOM）\n  期望片段：{want}\n  \
             标题={want_title:?}"
        );

        // 负控制（只写注释，不断言旧实现）：旧"字形反推"标题 = 逐簇首字形 `ch`，
        // 即 `1中文officeflow标题`（空格是 KP 胶、不产字形；连字只剩首码点）。
        // 那个串与 `want_title` 不等，所以本断言在旧实现上必然红。
        let old_glyph_title: String = {
            let mut out = String::new();
            let mut last: Option<u32> = None;
            for line in &heading_block.lines {
                for glyph in &line.glyphs {
                    if last == Some(glyph.cluster_start) {
                        continue;
                    }
                    last = Some(glyph.cluster_start);
                    out.push(glyph.ch);
                }
            }
            out
        };
        assert_ne!(
            old_glyph_title, want_title,
            "负控制自检：旧字形反推路径产出的标题必须与源标题不同（否则本判据无信息量）"
        );
        true
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    assert!(ok);
}

// ---------------------------------------------------------------------------
// 判据 2：文本层序列 100%（含空格、连字多码点）
// ---------------------------------------------------------------------------

/// 多段中英混排 + 连字：`office`（ffi/ffi+fi 连字）、`flow`（fl）、`difficult`。
const PARAGRAPHS: [&str; 3] = [
    "第一段：中文与 English 混排，office 里的连字与 flow 里的连字都要逐字保留。",
    "The quick brown fox jumps over the lazy dog. 空格一个都不能少，标点要完整。",
    "最后一段：difficult 的 ffi 与 ffl、AV 字距，再加上中文——全角破折号也不能丢。",
];

#[test]
fn test_text_layer_sequence_roundtrip_100pct() {
    let Some(ok) = with_font(|font| {
        // 用**块入口**（CLI typeset 同源）：文本即最终文本，没有标题编号干扰；
        // 文本层的源序列就是这些块文本按文档顺序拼接。
        //
        // 语料重复 4 轮：必须**跨页**才能检验"跨页片段仍带完整块文本"、"行末空白
        // 挂在行末字形上"这两条最容易被写错的路径。
        let mut parsed: Vec<String> = Vec::new();
        for _ in 0..9 {
            parsed.extend(PARAGRAPHS.iter().map(|text| (*text).to_string()));
        }
        let blocks: Vec<(BlockKind, String)> = parsed
            .iter()
            .map(|text| (BlockKind::Paragraph, text.clone()))
            .collect();
        let setup = PageSetup::a4_default();
        let res: LayoutResult = layout_blocks(&blocks, font, &setup);
        // 精确页数（有意的固定值：语料固定、版式固定；跨页才检验片段/行末空白路径）。
        assert_eq!(
            res.pages.len(),
            2,
            "固定语料 + A4 默认版式必须恰好 2 页（跨页）"
        );

        // 源文本序列 = 块文本拼接（块之间没有分隔字符；行分隔不属源文本）。
        let want: String = parsed.concat();
        // 从排版结果重建的文本层序列（与 PDF 内容流共用 `text_items`）：
        // 每行后有一个 `\n`（PDF 文本层的行结构），比较序列时去掉。
        let got = to_pdf_text(&res).replace('\n', "");

        // 判据：逐字节相等（不是"比例"、不是"包含"）。空格/连字多码点全在里面。
        assert_eq!(
            got,
            want,
            "文本层序列（{} 字节）必须逐字节等于源文本序列（{} 字节）",
            got.chars().count(),
            want.chars().count()
        );

        // 反空转 1：源文本里确实有英文空格，且重建序列里一个不少（等式已含，这里给
        // 失败时的诊断 + 防"语料被改成无空格"）。
        let want_spaces = want.chars().filter(|c| *c == ' ').count();
        // 精确空格数（语料固定）：判据必须真的在检验"空间/胶回填"，不是空转。
        assert_eq!(want_spaces, 171, "固定语料的英文空格总数（源文本的确定值）");
        assert_eq!(
            got.chars().filter(|c| *c == ' ').count(),
            want_spaces,
            "文本层必须一个英文空格都不丢"
        );

        // 反空转 2：连字确实发生了（`office`/`flow`/`difficult` 的多码点簇），
        // 且文本层把这些簇**逐字符**还原（`fi`/`ffi`/`fl` 都出现在序列里）。
        let mut ligature_clusters = 0usize;
        for page in &res.pages {
            for block in &page.blocks {
                if block.text.is_empty() {
                    continue;
                }
                for line in &block.lines {
                    for glyph in &line.glyphs {
                        let span = block.text
                            [glyph.cluster_start as usize..glyph.cluster_end as usize]
                            .chars()
                            .count();
                        if span > 1 {
                            ligature_clusters += 1;
                        }
                    }
                }
            }
        }
        // 精确多码点簇数（4 段语料重复 9 轮 → 54；固定值，防"连字没发生"的空转）。
        assert_eq!(ligature_clusters, 54, "固定语料的多码点簇（连字）总数");
        for needle in ["office", "flow", "difficult"] {
            assert!(
                got.contains(needle),
                "文本层必须逐字符还原连字词 {needle:?}（实得序列见失败日志）"
            );
        }

        // 反空转 3：块文本通道本身要说真话——每块 `Block.text` 与源块文本逐字节相同
        // （`BlockId.0 == 块下标`；跨页片段也带同一份完整文本）。
        for page in &res.pages {
            for block in &page.blocks {
                assert_eq!(
                    block.text, parsed[block.id.0 as usize],
                    "块 {} 的 `Block.text` 必须逐字节等于源块文本",
                    block.id.0
                );
            }
        }

        // 行数 ≥ 1（空文档上上面的等式会退化成 "==" 两个空串）。
        let lines: usize = res
            .pages
            .iter()
            .flat_map(|p| p.blocks.iter())
            .map(|b| b.lines.len())
            .sum();
        // 精确行数（固定语料 + A4 默认版式）：行数塌了下面的序列等式也会红，这里给出可读锚点。
        assert_eq!(lines, 27, "固定语料必须排出 27 行");
        true
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    assert!(ok);
}

// ---------------------------------------------------------------------------
// 通道：`Block::text` 在无编号文档上与源文本逐字节相同（S-19 的最小契约）
// ---------------------------------------------------------------------------

#[test]
fn test_block_text_channel_is_source_text() {
    let Some(ok) = with_font(|font| {
        let blocks: Vec<(BlockKind, String)> = PARAGRAPHS
            .iter()
            .map(|text| (BlockKind::Paragraph, (*text).to_string()))
            .collect();
        let res = layout_blocks(&blocks, font, &PageSetup::a4_default());
        let mut seen = 0usize;
        for page in &res.pages {
            for block in &page.blocks {
                assert!(
                    !block.text.is_empty(),
                    "文本块必须有块文本（T-073 / ADR-0024 的通道不变量）"
                );
                assert_eq!(
                    block.text, blocks[block.id.0 as usize].1,
                    "块文本必须与源块文本逐字节相同（BlockId == 块下标）"
                );
                // 跨页片段各带完整块文本（簇偏移是块内绝对偏移，不做片段切片）。
                assert_eq!(
                    block.text.len(),
                    blocks[block.id.0 as usize].1.len(),
                    "跨页片段也必须带完整块文本"
                );
                seen += 1;
            }
        }
        assert!(seen >= blocks.len(), "每个块至少落一个片段");
        true
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    assert!(ok);
}

// ---------------------------------------------------------------------------
// R-33：生成块（表格行 / 目录行 / 页码 / 脚注区）的块文本通道与文本层 100%
// ---------------------------------------------------------------------------
//
// T-073 只给**普通文本块**建了 `Block.text` 通道；生成块当时留空串、PDF 文本层走
// 字形反推（ADR-0024 §3.1-1 的登记缺口）。R-33 把四类生成块的块文本补齐，判据：
//
// | # | 断言 | 测试 |
// |---|---|---|
// | 1 | 四类生成块的 `Block.text` == 源内容等式（表格行/目录行/页码/注文） | `test_generated_block_text_channels` |
// | 2 | 含表格+TOC 文档的文本层序列 == 期望（逐字节；表格列间空格不丢） | `test_text_layer_100pct_with_tables_and_toc` |
// | 3 | 含脚注文档的注区块在文本层里逐字节还原（编号+注文，空格不丢） | `test_text_layer_footnote_area_100pct` |
// | 4 | 负控制：无生成块样张三格式 sha 与改前逐字节相同 | `test_no_generated_block_document_unchanged` |
//
// # 块文本口径（构造点的唯一事实源在实现里，这里写测试用的内容等式）
//
// - 表格块：`块文本 = 行0 + 行1 + …`，每行 = 该行单元格文本按**视觉顺序**（列序）
//   用**单个 ASCII 空格**连接；行间不加分隔符（行结构由 `Line`/`\n` 表达）。
// - 目录块：`块文本 = 条目0 + 条目1 + …`，每条目 = 标题（与标题块文本同源，编号
//   入口下含 `编号 + 全角空格 U+3000`）+ 页码标签；条目间不加分隔符。
// - 页码块：块文本 = 页码标签（它本来就是普通 `Flow::Text`）。
// - 页底注区块：`块文本 = 注0 + 注1 + …`，每条注 = 页内编号 + 注文源文本；注间
//   不加分隔符。
// - 所有簇区间都是块文本的 UTF-8 字节区间（构造时按段平移），与普通块走同一条
//   `render/pdf.rs::text_items` 映射（空白按源顺序回填）。

/// 仓库根下的相对路径（样张/字体）。
fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 按 `BlockId` 取块（测试夹具里每个块恰好落页一次；找不到 = 夹具坏了）。
fn block_with_id(res: &LayoutResult, id: u32) -> &Block {
    res.pages
        .iter()
        .flat_map(|page| page.blocks.iter())
        .find(|block| block.id.0 == id)
        .unwrap_or_else(|| panic!("块 id {id} 必须落页"))
}

/// 块文本通道的结构不变量（R-33 的"每字形可映射"前提）：
/// - 块文本非空；
/// - 每个字形的 `[cluster_start, cluster_end)` 是块文本的合法 UTF-8 区间且非空；
/// - 行内簇起点单调不减（`render/pdf.rs::text_items` 的块文本路径前提；
///   RTL 视觉序会走旧的字形反推兜底——T-41 未做，本判据只对 LTR 夹具成立）。
fn assert_cluster_channel(block: &Block) {
    assert!(
        !block.text.is_empty(),
        "生成块必须有块文本（R-33）：id={:?}",
        block.id
    );
    for line in &block.lines {
        for glyph in &line.glyphs {
            let (start, end) = (glyph.cluster_start as usize, glyph.cluster_end as usize);
            assert!(
                start < end,
                "簇区间必须非空：id={:?} {start}..{end}",
                block.id
            );
            assert!(
                end <= block.text.len(),
                "簇区间越界：id={:?} {start}..{end} > {}",
                block.id,
                block.text.len()
            );
            assert!(
                block.text.is_char_boundary(start) && block.text.is_char_boundary(end),
                "簇区间必须落在 UTF-8 字符边界：id={:?} {start}..{end}",
                block.id
            );
        }
        assert!(
            line.glyphs
                .windows(2)
                .all(|pair| pair[0].cluster_start <= pair[1].cluster_start),
            "行内簇起点必须单调不减（块文本映射的前提）：id={:?}",
            block.id
        );
    }
}

/// 行内字形的 `ch` 文本（空格/胶不产字形，不在其中）。
fn line_glyph_text(line: &Line) -> String {
    line.glyphs.iter().map(|glyph| glyph.ch).collect()
}

/// 夹具 1（四类生成块同现）：TOC + 标题 + 段落 + 2×2 表格 + 带引用段落 + 注文 +
/// PageNumber，A4 默认版式恰好 1 页。
///
/// 文本块 3 个（标题 / 段落 / 带引用段落）→ 生成块 id 从 3 起按文档顺序：
/// TOC = 3、表格 = 4、PageNumber = 5；页底注区块用保留 id [`FOOTNOTE_AREA_ID`]。
fn generated_tree() -> Tree {
    let mut nodes = vec![
        node("doc-0001", "Document", None, ""),
        node("sec-0002", "Section", Some(0), ""),
        node("toc-0003", "TOC", Some(1), ""),
    ];
    let mut heading = node("h-0004", "Heading", Some(1), "第一章");
    heading.props.heading_level = Some(1);
    nodes.push(heading);
    nodes.push(node("p-0005", "Paragraph", Some(1), "正文一。"));
    let table = nodes.len();
    nodes.push(node("tab-0006", "Table", Some(1), ""));
    for (row_index, (first, second)) in [("甲", "乙"), ("丙", "丁")].iter().enumerate() {
        let row = nodes.len();
        nodes.push(node(
            &format!("tr-{:04}", 7 + row_index * 3),
            "TableRow",
            Some(table),
            "",
        ));
        nodes.push(node(
            &format!("tc-{:04}", 8 + row_index * 3),
            "TableCell",
            Some(row),
            first,
        ));
        nodes.push(node(
            &format!("tc-{:04}", 9 + row_index * 3),
            "TableCell",
            Some(row),
            second,
        ));
    }
    let ref_paragraph = nodes.len();
    nodes.push(node("p-0007", "Paragraph", Some(1), ""));
    nodes.push(node("span-0008", "Span", Some(ref_paragraph), "引用"));
    nodes.push(node("ref-0009", "FootnoteRef", Some(ref_paragraph), ""));
    nodes.push(node("fn-0010", "Footnote", Some(1), "注文一"));
    nodes.push(node("pn-0011", "PageNumber", Some(1), ""));
    Tree {
        nodes,
        format_version: 4,
    }
}

/// 夹具 2（表格 + TOC + 页码，无脚注）：文本层序列期望的全部素材。
fn toc_table_tree() -> Tree {
    let mut nodes = vec![
        node("doc-0001", "Document", None, ""),
        node("sec-0002", "Section", Some(0), ""),
        node("toc-0003", "TOC", Some(1), ""),
    ];
    let mut heading = node("h-0004", "Heading", Some(1), "第一章");
    heading.props.heading_level = Some(1);
    nodes.push(heading);
    nodes.push(node("p-0005", "Paragraph", Some(1), "第一节正文。"));
    let table = nodes.len();
    nodes.push(node("tab-0006", "Table", Some(1), ""));
    for (row_index, (first, second)) in [("甲", "乙"), ("丙", "丁")].iter().enumerate() {
        let row = nodes.len();
        nodes.push(node(
            &format!("tr-{:04}", 7 + row_index * 3),
            "TableRow",
            Some(table),
            "",
        ));
        nodes.push(node(
            &format!("tc-{:04}", 8 + row_index * 3),
            "TableCell",
            Some(row),
            first,
        ));
        nodes.push(node(
            &format!("tc-{:04}", 9 + row_index * 3),
            "TableCell",
            Some(row),
            second,
        ));
    }
    nodes.push(node("p-0007", "Paragraph", Some(1), "第二节正文。"));
    nodes.push(node("pn-0011", "PageNumber", Some(1), ""));
    Tree {
        nodes,
        format_version: 4,
    }
}

/// 夹具 3（脚注）：一段带 2 个引用的正文 + 2 条注文。
///
/// 注文里**故意带英文空格**（`这是 第一条`）：注区块的文本层必须一个空格都不丢
/// ——这正是生成块走 `Block.text` 通道、而不是字形反推的意义。
const FOOTNOTE_BODY: &str = "引用甲 与乙 都在这一行。";
const NOTE_ONE: &str = "注文甲：这是 第一条脚注。";
const NOTE_TWO: &str = "注文乙：这是 第二条脚注。";

fn footnote_tree() -> Tree {
    let mut nodes = vec![
        node("doc-0001", "Document", None, ""),
        node("sec-0002", "Section", Some(0), ""),
    ];
    let paragraph = nodes.len();
    nodes.push(node("p-0003", "Paragraph", Some(1), ""));
    nodes.push(node("span-0004", "Span", Some(paragraph), "引用甲"));
    nodes.push(node("ref-0005", "FootnoteRef", Some(paragraph), ""));
    nodes.push(node("span-0006", "Span", Some(paragraph), "与乙"));
    nodes.push(node("ref-0007", "FootnoteRef", Some(paragraph), ""));
    nodes.push(node("span-0008", "Span", Some(paragraph), "都在这一行。"));
    nodes.push(node("fn-0009", "Footnote", Some(1), NOTE_ONE));
    nodes.push(node("fn-0010", "Footnote", Some(1), NOTE_TWO));
    Tree {
        nodes,
        format_version: 4,
    }
}

// ---------------------------------------------------------------------------
// 判据 1：四类生成块的 `Block.text` 与源内容等式
// ---------------------------------------------------------------------------

#[test]
fn test_generated_block_text_channels() {
    let Some(ok) = with_font(|font| {
        let tree = generated_tree();
        let res = layout(&tree, font, &PageSetup::a4_default());
        assert_eq!(res.pages.len(), 1, "固定夹具必须恰好 1 页");

        // ---- 目录块（id=3）：编号+全角空格+标题+页码标签 ----
        // 标题块文本 = `1` + U+3000 + `第一章`（T-072 编号默认启用，全角空格是 KP 胶
        // 不产字形，但它必须出现在文本层里）；页码 = 1（全篇 1 页）。
        let heading_text = "1\u{3000}第一章";
        let toc = block_with_id(&res, 3);
        assert_eq!(
            toc.text,
            format!("{heading_text}1"),
            "目录块文本 = 条目标题 + 页码标签（条目间不加分隔符）"
        );
        assert_cluster_channel(toc);
        // 目录行字形（不含全角空格/胶）：编号 + 标题 + 标签，逐字相等。
        let toc_lines: Vec<String> = toc.lines.iter().map(line_glyph_text).collect();
        assert_eq!(toc_lines, vec!["1第一章1".to_string()], "目录行字形文本");

        // ---- 表格块（id=4）：一行 = 单元格文本按视觉顺序用单空格连接 ----
        let table = block_with_id(&res, 4);
        assert_eq!(
            table.text, "甲 乙丙 丁",
            "表格块文本 = 行0（`甲 乙`）+ 行1（`丙 丁`），行间不加分隔符"
        );
        assert_cluster_channel(table);
        assert_eq!(table.lines.len(), 2, "2 行表 = 2 条 Line");
        let table_rows: Vec<String> = table.lines.iter().map(line_glyph_text).collect();
        assert_eq!(
            table_rows,
            vec!["甲乙".to_string(), "丙丁".to_string()],
            "表行字形（空格是块文本里的分隔符，不是字形）"
        );

        // ---- 页码块（id=5）：块文本就是页码标签 ----
        let page_number = block_with_id(&res, 5);
        assert_eq!(page_number.text, "1", "页码块文本 = 所在页标签");
        assert_cluster_channel(page_number);

        // ---- 页底注区块：页内编号 + 注文源文本 ----
        let note = block_with_id(&res, FOOTNOTE_AREA_ID.0);
        assert_eq!(note.text, "1注文一", "注区块文本 = 页内编号 + 注文");
        assert_cluster_channel(note);
        assert_eq!(note.lines.len(), 1, "1 条注 = 1 行（本夹具注文短、不换行）");
        assert_eq!(line_glyph_text(&note.lines[0]), "1注文一", "注区行字形文本");

        // ---- 反空转：三个正文块的块文本仍是源文本（通道没串块） ----
        assert_eq!(block_with_id(&res, 0).text, heading_text, "标题块文本");
        assert_eq!(block_with_id(&res, 1).text, "正文一。", "段落块文本");
        assert_eq!(block_with_id(&res, 2).text, "引用", "带引用段落块文本");
        true
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    assert!(ok);
}

// ---------------------------------------------------------------------------
// 判据 2：表格 + TOC 文档的文本层序列 100%（逐字节，空格不丢）
// ---------------------------------------------------------------------------

#[test]
fn test_text_layer_100pct_with_tables_and_toc() {
    let Some(ok) = with_font(|font| {
        let tree = toc_table_tree();
        let res = layout(&tree, font, &PageSetup::a4_default());
        assert_eq!(res.pages.len(), 1, "固定夹具必须恰好 1 页");

        // 源侧期望（与实现无关的推导）：
        // - 标题块文本 = `编号 + 全角空格 + 标题`（T-072）；
        // - 目录条目 = 标题块文本 + 页码标签（1 页 → "1"）；
        // - 表格块 = 两行单元格用单空格连接、行间不加分隔符；
        // - 页码块 = "1"。
        let heading = "1\u{3000}第一章";
        let toc_text = format!("{heading}1");
        let table_text = "甲 乙丙 丁";
        let want = format!("{toc_text}{heading}第一节正文。{table_text}第二节正文。1");

        // 文本层序列 = 每个字形实例的映射文本按文档顺序拼接，每行后一个 `\n`。
        // 去掉行分隔后必须**逐字节**等于期望（不是"包含"、不是"比例"）。
        let got = to_pdf_text(&res).replace('\n', "");
        assert_eq!(
            got,
            want,
            "含表格+目录文档的文本层序列必须逐字节等于源内容序列（{} vs {} 字符）",
            got.chars().count(),
            want.chars().count()
        );

        // 反空转 1：表格的列间空格确实在序列里，且恰好 2 个（每行 1 个）。
        assert_eq!(
            got.matches(' ').count(),
            2,
            "表格列间空格必须一个不少（固定夹具：2 个 ASCII 空格）"
        );
        assert!(got.contains("甲 乙"), "第一行表格文本必须保留列间空格");
        assert!(
            got.contains("丙 丁"),
            "第二行表格文本必须保留列间空格（行首到行尾都逐字）"
        );

        // 反空转 2：目录的编号与标题之间的全角空格也在文本层里（它是 KP 胶，
        // 只有块文本通道能把它带回来）。
        assert!(
            got.contains("1\u{3000}第一章1"),
            "目录行的 `编号+全角空格+标题+标签` 必须逐字出现在文本层"
        );

        // 反空转 3：生成块的块文本通道本身成立（否则文本层等式无信息量）。
        let table = block_with_id(&res, 3 + 1);
        let toc = block_with_id(&res, 3);
        assert_eq!(toc.text, toc_text, "目录块块文本");
        assert_eq!(table.text, table_text, "表格块块文本");
        true
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    assert!(ok);
}

// ---------------------------------------------------------------------------
// 判据 3：脚注区文本层 100%（注文逐字节、空格不丢）
// ---------------------------------------------------------------------------

#[test]
fn test_text_layer_footnote_area_100pct() {
    let Some(ok) = with_font(|font| {
        let tree = footnote_tree();
        let res = layout(&tree, font, &PageSetup::a4_default());
        assert_eq!(res.pages.len(), 1, "固定夹具必须恰好 1 页");

        // ---- 注区块的块文本：页内编号 + 注文源文本（注间不加分隔符） ----
        let note = block_with_id(&res, FOOTNOTE_AREA_ID.0);
        let want_note_text = format!("1{NOTE_ONE}2{NOTE_TWO}");
        assert_eq!(
            note.text, want_note_text,
            "注区块文本 = 页内编号 + 注文源文本（每条注一段，注间不加分隔符）"
        );
        assert_cluster_channel(note);

        // ---- 只取注区块（模拟"注区这段文本的文本层"）：序列必须逐字节相等 ----
        let mut note_only = res.clone();
        for page in &mut note_only.pages {
            page.blocks.retain(|block| block.id == FOOTNOTE_AREA_ID);
        }
        let note_seq = to_pdf_text(&note_only).replace('\n', "");
        assert_eq!(
            note_seq, want_note_text,
            "注区块的文本层序列必须逐字节等于 `编号+注文`（空格不丢）"
        );
        // 反空转：注文里的英文空格确实在注区块序列里（固定夹具 2 个）。
        assert_eq!(
            note_seq.matches(' ').count(),
            2,
            "注文里的英文空格必须一个不少（固定夹具：每条注 1 个）"
        );

        // ---- 全文档文本层序列 ----
        // 正文块文本 = 两个 `Span` 子节点文本用空格聚合（块文本规则）；
        // 正文块里 T-016 的上标引用行是**同一正文块**的一部分：它的字形共享
        // 正文锚点簇（第一个字形 = 引用位置之后的字），所以 `text_items` 会按
        // 旧的字形路径回填锚点字符（这里是 `与`、`都`）。这条路径不属于生成块
        // （它没有独立块文本，`render/pdf.rs` 本任务禁改），期望里显式写出这两个
        // 锚点字符，防止把它误判成注文丢失。
        let want = format!("{FOOTNOTE_BODY}与都{want_note_text}");
        let got = to_pdf_text(&res).replace('\n', "");
        assert_eq!(
            got, want,
            "含脚注文档的文本层序列：正文 + 上标锚点 + 注区（注文逐字节）"
        );
        assert!(
            got.ends_with(&want_note_text),
            "注区文本必须完整出现在文档文本层末尾"
        );
        true
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    assert!(ok);
}

// ---------------------------------------------------------------------------
// 判据 4（负控制）：无表格/无目录/无脚注样张，三格式 sha 与改前逐字节相同
// ---------------------------------------------------------------------------
//
// 生成块文本是"加字段 + 填充"，**不参与排版几何**：没有生成块的文档连 `Block` 都
// 不该多出一条，产物必须逐字节不变。金标 = 现有样张基线（T-072 有意重 bless 后的
// 值，见 `docs/dev/visual-baseline.md`；image_pipeline 的同名判据也钉着）。

#[test]
fn test_no_generated_block_document_unchanged() {
    const GOLDEN_PDF: &str = "175883f948830aa6ddc07c42fc06361e5890d3e51bbd13f349b4c7470af8f39e";
    const GOLDEN_SVG: &str = "2157bec76f44e4788ad69374c5d347f30c6c830c26a03620e609957b931b3258";
    const GOLDEN_HTML: &str = "9965415ad7b9c2cfee43dde325368ddc726bfd262c196eefb362b7bc1a9c5510";

    let Some(font_bytes) = std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf")).ok()
    else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    let Ok(font) = FontRef::new(&font_bytes) else {
        eprintln!("SKIP: 字体解析失败");
        return;
    };
    let text = std::fs::read_to_string(asset("docs/sample/lesson-3p.txt"))
        .expect("样张缺失：docs/sample/lesson-3p.txt");
    let blocks = paragraphs_from_text(&text);
    let res = layout_blocks(&blocks, &font, &PageSetup::a4_default());
    assert_eq!(res.pages.len(), 3, "样张必须仍是 3 页");
    // 负控制的前提：样张里**没有任何生成块**（块 id 都在文本块 id 空间内）。
    let generated: Vec<u32> = res
        .pages
        .iter()
        .flat_map(|page| page.blocks.iter())
        .map(|block| block.id.0)
        .filter(|id| *id >= blocks.len() as u32)
        .collect();
    assert!(
        generated.is_empty(),
        "样张（无表/无目录/无脚注）不得出现生成块 id：{generated:?}"
    );
    assert!(
        res.pages.iter().all(|page| page.items.is_empty()),
        "样张必须没有 PageItem（R-33 不加任何排版构造点）"
    );

    let registry = Registry::with_builtin();
    let opts = ExportOpts::new("lesson-3p".to_string());
    let need = Capabilities::NONE;
    let pdf = registry
        .export(ExporterId::Pdf, &res, &font, &opts, &need)
        .expect("样张 PDF 导出必须成功");
    let svg = registry
        .export(ExporterId::Svg, &res, &font, &opts, &need)
        .expect("样张 SVG 导出必须成功");
    let html = registry
        .export(ExporterId::Html, &res, &font, &opts, &need)
        .expect("样张 HTML 导出必须成功");
    assert_eq!(sha256(&pdf), GOLDEN_PDF, "无生成块样张 PDF 必须逐字节不变");
    assert_eq!(sha256(&svg), GOLDEN_SVG, "无生成块样张 SVG 必须逐字节不变");
    assert_eq!(
        sha256(&html),
        GOLDEN_HTML,
        "无生成块样张 HTML 必须逐字节不变"
    );
    assert_eq!(pdf.len(), 169_150, "PDF 字节数必须与基线一致");
    assert_eq!(svg.len(), 4_257_712, "SVG 字节数必须与基线一致");
    assert_eq!(html.len(), 4_259_248, "HTML 字节数必须与基线一致");
}

// ---------------------------------------------------------------- SHA-256

/// SHA-256（FIPS 180-4）；正确性由上面的三个金标常量（与 `shasum -a 256` 一致）保证。
fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let b = &chunk[i * 4..i * 4 + 4];
            *slot = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|value| format!("{value:08x}")).collect()
}
