// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **T-073 / S-19 验收**：块文本通道 → PDF 书签标题与文本层 100% 保真
//! （D-21 已批准；通道设计见 `docs/adr/0024-layoutresult-block-text.md`）。
//!
//! 两条判据，名字是任务书钉死的：
//!
//! | # | 断言 | 测试 |
//! |---|---|---|
//! | 1 | `/Outlines` 的 `/Title` 解码后 == 源标题（含空格/连字多码点） | [`test_pdf_outlines_title_from_block_text`] |
//! | 2 | 文本层序列（去行分隔）== 源文本序列，逐字节相等（空格不丢、连字逐字符） | [`test_text_layer_sequence_roundtrip_100pct`] |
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
use matia_core::layout::{layout, layout_blocks, BlockKind, LayoutResult, PageSetup};
use matia_core::render::pdf::{layout_to_pdf, to_pdf_text};
use skrifa::FontRef;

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
