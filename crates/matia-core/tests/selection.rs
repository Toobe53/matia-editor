// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-E4 验收：选区（`Selection` + 复制/删除）与双击分词（`word`）。
//!
//! 规格：`docs/dev/editing-layer-spec.md` §3.1（类型）、§3.2（跨块）、§3.3（跨页）、
//! §3.5（交互语义）、§3.6（双击分词）、§3.8（D-07 判据 3）、§6.1 的 T-E4 任务卡。
//!
//! # 判据结构（任务卡点名的 6 条 + 2 条补充）
//!
//! | # | 判据 | 测试 |
//! |---|---|---|
//! | 1 | 全选 → 与 `Node.text` 按块序拼接逐字符相同（D-07 判据 3） | [`test_selection_text_equals_source`] |
//! | 2 | 跨页选择的文本 == 源文本片段；选区里**没有页号** | [`test_selection_spans_two_pages`] |
//! | 3 | 双击单元：汉字/假名=1 字，英数/标点/空白=同类连续段，混排跨类必断 | [`test_double_click_word_unit`] |
//! | 4 | 三击选中整个块（聚合块 = 首个子节点起点 → 末个子节点末尾） | [`test_triple_click_selects_whole_block`] |
//! | 5 | Shift+点击只动 focus、不动 anchor，可产生反向选区 | [`test_shift_click_extends_reverse`] |
//! | 6 | 选 + 删 = 原文本去掉该区间；单块删 + 重插 = 原树（逐字符相等） | [`test_delete_selection_inverse`] |
//! | 补 | 反向选区文本仍按文档序 | [`test_reverse_selection_text_order`] |
//! | 补 | 聚合块的合成 `' '` 不属于任何 `Node.text`，复制时跳过 | [`test_selection_text_skips_aggregation_separator`] |
//! | 补 | 折叠/不可映射 caret 的行为（空串、`None`，不 panic） | [`test_collapsed_selection_is_empty`] |
//!
//! # 测试口径
//!
//! - 期望文本一律是**字面量源文本**（或从 `Node.text` 直接切出的源片段），不是把被测
//!   函数再调一遍——这样"把字换掉"的负控制能让断言红；
//! - 夹具按 `doc` 模块的公开形态直接构造 `Tree { nodes, format_version }`，不依赖
//!   字体；只有跨页测试要走真排版，字体缺失时按仓库惯例 `return`（不假绿）。

use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::edit::caret::RectPx;
use matia_core::edit::doc_map::DocMap;
use matia_core::edit::selection::{
    delete_selection, selection_range, selection_rects, selection_text, Selection,
};
use matia_core::edit::word::{word_class, word_span_at, WordClass};
use matia_core::edit::{Caret, CaretKey, NodeId, Point2, Px, ViewMap};
use matia_core::geom::Length;
use matia_core::layout::{
    layout, Block, BlockId, BlockKind, GlyphBox, LayoutResult, Line, Page, PageSetup,
};
use matia_core::page::Grid;
use skrifa::{FontRef, GlyphId};

// ---------------------------------------------------------------- 夹具

/// 构造一个节点（`pub` 字段直接填；`props` 用默认值）。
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

fn make_tree(nodes: Vec<Node>) -> Tree {
    Tree {
        nodes,
        format_version: 4,
    }
}

/// 混合夹具：单节点块 × 2 + 聚合块（空父节点 + 3 个 `Span` 子节点）+ 单节点块 × 1。
///
/// ```text
/// 块 0: par-0001 "第一段ABC"                  （12 字节）
/// 块 1: par-0002 "第二段，中文。"              （21 字节）
/// 块 2: par-0003 ""（聚合）→ "第一句 第二句 第三句"（块文本 29 字节，2 个合成空格）
///          ├─ sp-0004 "第一句" (0..9)
///          ├─ sp-0005 "第二句" (10..19)
///          └─ sp-0006 "第三句" (20..29)
/// 块 3: par-0007 "第四段xyz"                   （12 字节）
/// ```
///
/// **源文本**（= 各块 `Node.text` 按块序直接相接，聚合块的合成空格不属于任何节点）：
/// `"第一段ABC第二段，中文。第一句第二句第三句第四段xyz"`。
fn mixed_tree() -> Tree {
    make_tree(vec![
        node("par-0001", "Paragraph", None, "第一段ABC"),
        node("par-0002", "Heading", None, "第二段，中文。"),
        node("par-0003", "Paragraph", None, ""),
        node("sp-0004", "Span", Some(2), "第一句"),
        node("sp-0005", "Span", Some(2), "第二句"),
        node("sp-0006", "Span", Some(2), "第三句"),
        node("par-0007", "Paragraph", None, "第四段xyz"),
    ])
}

/// 混合夹具的源文本字面量（独立于实现的期望值，见 [`mixed_tree`] 的推导）。
const MIXED_SOURCE: &str = "第一段ABC第二段，中文。第一句第二句第三句第四段xyz";

fn caret_of(tree: &Tree, id: &str, byte: usize) -> Caret {
    let node = tree
        .nodes
        .iter()
        .find(|node| node.id == id)
        .expect("夹具节点必须存在");
    assert!(
        node.text.is_char_boundary(byte),
        "夹具 caret {id}@{byte} 必须落在字符边界"
    );
    Caret {
        node_id: NodeId(id.to_string()),
        byte_offset: byte,
    }
}

/// 按块序把 `Node.text` 拼起来（跳过聚合分隔符——它不属于任何节点）。
///
/// 这是 `selection_text` 的**独立期望来源**：只读 `DocMap::block/span` 的公开字段与
/// `tree.nodes`，不调被测函数。
fn source_text(map: &DocMap, tree: &Tree) -> String {
    let mut out = String::new();
    for block in 0..map.len() {
        let entry = map
            .block(BlockId(block as u32))
            .expect("块下标必须能解析出 BlockEntry");
        for span in &entry.spans {
            out.push_str(&tree.nodes[span.node_index].text);
        }
    }
    out
}

/// 文档序键 → 源文本全局字节偏移（聚合块的合成空格不计入）。
fn source_offset(map: &DocMap, tree: &Tree, key: CaretKey) -> usize {
    let mut offset = 0usize;
    for block in 0..key.block {
        let entry = map
            .block(BlockId(block))
            .expect("块下标必须能解析出 BlockEntry");
        for span in &entry.spans {
            offset += tree.nodes[span.node_index].text.len();
        }
    }
    let entry = map
        .block(BlockId(key.block))
        .expect("块下标必须能解析出 BlockEntry");
    for span in &entry.spans {
        if key.byte_offset <= span.block_range.start {
            break;
        }
        let take = key.byte_offset.min(span.block_range.end) - span.block_range.start;
        offset += take as usize;
    }
    offset
}

/// 每个块内**字符边界**上的 `(CaretKey, Caret)`，按文档序。
fn block_boundary_carets(map: &DocMap) -> Vec<(CaretKey, Caret)> {
    let mut out = Vec::new();
    for block in 0..map.len() {
        let id = BlockId(block as u32);
        let entry = map.block(id).expect("块下标必须能解析出 BlockEntry");
        for byte in 0..=u32::try_from(entry.text.len()).expect("夹具块文本远小于 u32") {
            if !entry.text.is_char_boundary(byte as usize) {
                continue;
            }
            let caret = map
                .caret_at(id, byte)
                .expect("块内字符边界必须能给出 caret");
            out.push((
                CaretKey {
                    block: id.0,
                    byte_offset: byte,
                },
                caret,
            ));
        }
    }
    out
}

fn node_text_mut<'a>(tree: &'a mut Tree, id: &str) -> &'a mut String {
    let index = tree
        .nodes
        .iter()
        .position(|node| node.id == id)
        .expect("节点必须存在");
    &mut tree.nodes[index].text
}

fn load_font() -> Option<Vec<u8>> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    );
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

/// 某块内字节所在的页号（按片段的 `[首簇 start, 末簇 end]` 区间判定）。
fn page_of_byte(res: &LayoutResult, block: BlockId, byte: u32) -> Option<usize> {
    for (page_index, page) in res.pages.iter().enumerate() {
        for fragment in &page.blocks {
            if fragment.id != block {
                continue;
            }
            let first = fragment.lines.first()?.glyphs.first()?.cluster_start;
            let last = fragment.lines.last()?.glyphs.last()?.cluster_end;
            if first <= byte && byte <= last {
                return Some(page_index);
            }
        }
    }
    None
}

/// 片段里最后一个字形的簇起点（字符边界）；空片段返回 `None`。
fn last_cluster_start(block: &Block) -> Option<u32> {
    block
        .lines
        .last()?
        .glyphs
        .last()
        .map(|glyph| glyph.cluster_start)
}

/// 片段里第一个字形的簇起点（字符边界）；空片段返回 `None`。
fn first_cluster_start(block: &Block) -> Option<u32> {
    block
        .lines
        .first()?
        .glyphs
        .first()
        .map(|glyph| glyph.cluster_start)
}

// ---------------------------------------------------------------- 1. 复制 = 源文本

#[test]
fn test_selection_text_equals_source() {
    let tree = mixed_tree();
    let map = DocMap::build(&tree).expect("夹具是合法 Tree");
    assert_eq!(
        map.len(),
        4,
        "夹具前提：2 个单节点块 + 1 个聚合块 + 1 个单节点块"
    );

    // 全选 = 第一个块的块首 → 最后一个块的块尾（规格 §3.5 的 Ctrl/Cmd+A 行）。
    let first = map.caret_at(BlockId(0), 0).expect("块 0 的块首");
    let last_len = u32::try_from(map.block(BlockId(3)).expect("块 3 必须存在").text.len())
        .expect("夹具块文本远小于 u32");
    let last = map.caret_at(BlockId(3), last_len).expect("块 3 的块尾");
    let all = Selection {
        anchor: first,
        focus: last,
    };
    assert!(
        !all.is_collapsed(),
        "负控制：全选不是折叠选区（否则下面的文本断言是空对空）"
    );
    assert!(!all.reversed(&map), "anchor 在块 0、focus 在块 3 → 正向");
    assert_eq!(
        selection_range(&map, &all),
        Some((
            CaretKey {
                block: 0,
                byte_offset: 0
            },
            CaretKey {
                block: 3,
                byte_offset: last_len
            }
        )),
        "全选归一化区间必须是块 0 块首 → 块 3 块尾"
    );

    // 逐字符比较（规格 §3.8："与拼接的 Node.text 逐字符相同"）。期望串是字面量，
    // 不是把被测函数再调一遍（换字负控制能让这条断言红）。
    let got = selection_text(&map, &tree, &all);
    let got_chars: Vec<char> = got.chars().collect();
    let want_chars: Vec<char> = MIXED_SOURCE.chars().collect();
    assert_eq!(
        got_chars, want_chars,
        "全选文本必须与 Node.text 按块序拼接逐字符相同（聚合块的合成空格不属于任何节点）"
    );
    assert_eq!(got, MIXED_SOURCE, "全选文本 == 夹具源文本字面量");
    assert!(
        !got.is_empty(),
        "负控制：全选结果不能是空串（否则逐字符比较没有信息量）"
    );

    // 逐块全选 = 该块的源文本（单节点块 = node.text；聚合块 = 子节点 text 直接相接）。
    let cases: [(u32, &str); 4] = [
        (0, "第一段ABC"),
        (1, "第二段，中文。"),
        (2, "第一句第二句第三句"),
        (3, "第四段xyz"),
    ];
    for (block, want) in cases {
        let entry = map.block(BlockId(block)).expect("块必须存在");
        let len = u32::try_from(entry.text.len()).expect("夹具块文本远小于 u32");
        let start = map.caret_at(BlockId(block), 0).expect("块首");
        let end = map.caret_at(BlockId(block), len).expect("块尾");
        let sel = Selection {
            anchor: start,
            focus: end,
        };
        assert_eq!(
            selection_text(&map, &tree, &sel),
            want,
            "块 {block} 的全选文本必须等于源文本"
        );
    }

    // 负控制：只选块 0 的前两个汉字 → 只能得到 "第一"，不能带出任何别的块字符。
    let partial = Selection {
        anchor: map.caret_at(BlockId(0), 0).expect("块首"),
        focus: map.caret_at(BlockId(0), 6).expect("前两个汉字末尾"),
    };
    assert_eq!(
        selection_text(&map, &tree, &partial),
        "第一",
        "部分选区必须只返回源文本对应片段"
    );
}

// ---------------------------------------------------------------- 补充：聚合分隔符

#[test]
fn test_selection_text_skips_aggregation_separator() {
    let tree = mixed_tree();
    let map = DocMap::build(&tree).expect("夹具是合法 Tree");
    let entry = map.block(BlockId(2)).expect("聚合块必须存在");
    assert_eq!(
        entry.text, "第一句 第二句 第三句",
        "夹具前提：块文本含两个合成空格（不属于任何 Node.text）"
    );

    // 块字节 6..13 = 首子节点最后一个汉字 + 分隔符 + 次子节点第一个汉字。
    // 源文本里这三者只贡献 "句" + "第"（分隔符不是任何节点的字节，§3.4）。
    let sel = Selection {
        anchor: map.caret_at(BlockId(2), 6).expect("块内字节 6"),
        focus: map.caret_at(BlockId(2), 13).expect("块内字节 13"),
    };
    assert_eq!(
        selection_text(&map, &tree, &sel),
        "句第",
        "聚合块的合成空格不属于 Node.text，复制时必须跳过（不是换成空格、不是换行）"
    );

    // 从块首到块尾：三个子节点 text 直接相接（无空格），与 source_text 的独立重建一致。
    let block_len = u32::try_from(entry.text.len()).expect("夹具块文本远小于 u32");
    let whole = Selection {
        anchor: map.caret_at(BlockId(2), 0).expect("块首"),
        focus: map.caret_at(BlockId(2), block_len).expect("块尾"),
    };
    let got = selection_text(&map, &tree, &whole);
    assert_eq!(got, "第一句第二句第三句", "聚合块全选 = 子节点 text 拼接");
    let src = source_text(&map, &tree);
    let from = source_offset(
        &map,
        &tree,
        CaretKey {
            block: 2,
            byte_offset: 0,
        },
    );
    let to = source_offset(
        &map,
        &tree,
        CaretKey {
            block: 2,
            byte_offset: block_len,
        },
    );
    assert_eq!(
        got.as_str(),
        &src[from..to],
        "聚合块全选文本 == 独立重建的源文本中该块的片段"
    );
}

// ---------------------------------------------------------------- 2. 反向选区文本

#[test]
fn test_reverse_selection_text_order() {
    let tree = mixed_tree();
    let map = DocMap::build(&tree).expect("夹具是合法 Tree");

    // 正向：块 0 的 "段" 起 → 块 3 的 "第" 之后。
    let start = map.caret_at(BlockId(0), 6).expect("块 0 字节 6");
    let end = map.caret_at(BlockId(3), 3).expect("块 3 字节 3");
    let forward = Selection {
        anchor: start.clone(),
        focus: end.clone(),
    };
    let reverse = Selection {
        anchor: end,
        focus: start,
    };
    assert!(!forward.is_collapsed(), "正向选区非折叠");
    assert!(!forward.reversed(&map), "anchor 在前 → 正向");
    assert!(
        reverse.reversed(&map),
        "focus 在 anchor 之前 → 反向（规格 §3.5 反向选区行）"
    );
    assert_eq!(
        selection_range(&map, &forward),
        selection_range(&map, &reverse),
        "selection_range 必须归一化，两个方向给同一 (min, max)"
    );

    // 期望 = 块 0 的 "段ABC" + 块 1 整块 + 聚合块源文本 + 块 3 的 "第"。
    let expected = "段ABC第二段，中文。第一句第二句第三句第";
    assert_eq!(
        selection_text(&map, &tree, &forward),
        expected,
        "正向选区文本 == 源文本片段"
    );
    assert_eq!(
        selection_text(&map, &tree, &reverse),
        expected,
        "反向选区的文本仍按文档序（不是倒序）"
    );
}

// ---------------------------------------------------------------- 3. 双击分词 ×6

#[test]
fn test_double_click_word_unit() {
    // ---- ① 汉字：一个字一个单元（不是整段）
    let han = "中文排版引擎";
    assert_eq!(word_class('中'), WordClass::Han, "汉字分类");
    for (at, _) in han.char_indices() {
        assert_eq!(
            word_span_at(han, at),
            Some(at..at + 3),
            "汉字在字节 {at} 处的双击单元必须是该字本身（3 字节）"
        );
    }
    assert_eq!(
        word_span_at(han, 1),
        Some(0..3),
        "簇内任意字节先吸附到字符起点（规格 §3.6 最后一句）"
    );
    assert_eq!(
        word_span_at(han, han.len()),
        Some(15..18),
        "行末/块末吸附到最后一个字符"
    );
    assert_eq!(word_span_at(han, han.len() + 1), None, "越界字节 → None");

    // ---- ② 假名：同样一个字一个单元（平假名/片假名）
    let kana = "ひらがなカタカナ";
    assert_eq!(word_class('ひ'), WordClass::Kana, "平假名分类");
    assert_eq!(word_class('カ'), WordClass::Kana, "片假名分类");
    assert_eq!(word_class('ー'), WordClass::Kana, "长音符属于假名");
    assert_eq!(word_span_at(kana, 0), Some(0..3), "第一个假名");
    assert_eq!(
        word_span_at(kana, 12),
        Some(12..15),
        "第一个片假名单独成单元"
    );
    assert_eq!(
        word_span_at(kana, 4),
        Some(3..6),
        "假名内部字节吸附到字符起点"
    );

    // ---- ③ 英数：同类连续段；段内允许 ' 与 -（don't / e-mail 不被切开）
    let latin = r"don't e-mail 42abc";
    assert_eq!(word_class('a'), WordClass::LatinDigit, "拉丁字母分类");
    assert_eq!(word_class('7'), WordClass::LatinDigit, "数字分类");
    assert_eq!(
        word_class('é'),
        WordClass::LatinDigit,
        "带重音的拉丁字母同段"
    );
    assert_eq!(
        word_span_at(latin, 0),
        Some(0..5),
        "don't 是一个单元（' 在字母之间，规格 §3.6）"
    );
    assert_eq!(
        word_span_at(latin, 3),
        Some(0..5),
        "单元内部的 ' 属于同一单元"
    );
    assert_eq!(
        word_span_at(latin, 6),
        Some(6..12),
        "e-mail 是一个单元（- 在字母之间）"
    );
    assert_eq!(
        word_span_at(latin, 7),
        Some(6..12),
        "单元内部的 - 属于同一单元"
    );
    assert_eq!(word_span_at(latin, 13), Some(13..18), "42abc 是一个连续段");
    assert_eq!(word_span_at("café", 0), Some(0..5), "café 不被重音字母切开");

    // ---- ④ 标点：同类连续段；前导连接符不并入拉丁段
    let punct = "，。！？";
    assert_eq!(word_class('，'), WordClass::Punct, "中文标点分类");
    assert_eq!(word_class('!'), WordClass::Punct, "ASCII 标点分类");
    assert_eq!(
        word_span_at(punct, 0),
        Some(0..12),
        "连续标点是同一类连续段（4 个全角标点 = 12 字节）"
    );
    assert_eq!(
        word_span_at(punct, 4),
        Some(0..12),
        "第二个标点内部字节属于同一连续段"
    );
    assert_eq!(
        word_span_at("!!!?..", 0),
        Some(0..6),
        "ASCII 连续标点同样是同类连续段"
    );
    assert_eq!(
        word_span_at("-x", 0),
        Some(0..1),
        "前导 - 两侧不都是字母数字 → 不并入拉丁段，单独成段"
    );
    assert_eq!(
        word_span_at("-x", 1),
        Some(1..2),
        "前导 - 之后的 x 单独成段"
    );
    assert_eq!(
        word_span_at("a - b", 2),
        Some(2..3),
        "两侧带空格的 - 是独立标点段，不把 a / b 粘起来"
    );

    // ---- ⑤ 空白：同类连续段；全角空格也是空白
    let spaced = "a  \t b";
    assert_eq!(word_class(' '), WordClass::Space, "空格分类");
    assert_eq!(word_class('\t'), WordClass::Space, "制表符分类");
    assert_eq!(word_class('\u{3000}'), WordClass::Space, "全角空格分类");
    assert_eq!(
        word_span_at(spaced, 1),
        Some(1..5),
        "两个空格 + 制表符 + 一个空格是同一空白连续段"
    );
    assert_eq!(word_span_at(spaced, 3), Some(1..5), "段内任意字节同类");
    assert_eq!(word_span_at(spaced, 0), Some(0..1), "字母 a 是单独单元");
    assert_eq!(word_span_at(spaced, 5), Some(5..6), "字母 b 是单独单元");
    assert_eq!(
        word_span_at("中　文", 3),
        Some(3..6),
        "全角空格单独成段，不与相邻汉字合并"
    );

    // ---- ⑥ 混排：跨类别必断
    // 字节：中0..3 文3..6 English6..13 混13..16 排16..19 ，19..22 测22..25 试25..28 4 28 2 29
    let mixed = "中文English混排，测试42";
    assert_eq!(word_span_at(mixed, 0), Some(0..3), "混排里的汉字单独成单元");
    assert_eq!(
        word_span_at(mixed, 6),
        Some(6..13),
        "混排里的英文连续段（7 字节）"
    );
    assert_eq!(
        word_span_at(mixed, 12),
        Some(6..13),
        "英文段内部字节 → 整个英文段"
    );
    assert_eq!(word_span_at(mixed, 13), Some(13..16), "汉字与英文之间必断");
    assert_eq!(word_span_at(mixed, 19), Some(19..22), "中文标点单独成段");
    assert_eq!(word_span_at(mixed, 22), Some(22..25), "标点与汉字之间必断");
    assert_eq!(word_span_at(mixed, 28), Some(28..30), "尾部数字连续段");
    assert_eq!(word_span_at(mixed, 1), Some(0..3), "混排里簇内字节吸附");
    assert_eq!(word_span_at("", 0), None, "空串 → None（不 panic）");
}

// ---------------------------------------------------------------- 4. 三击选段

#[test]
fn test_triple_click_selects_whole_block() {
    let tree = mixed_tree();
    let map = DocMap::build(&tree).expect("夹具是合法 Tree");

    // 三击的语义在壳层：它产出 anchor = 块首、focus = 块尾的 Selection（§3.5）。
    // 聚合块 → anchor = 首个子节点起点、focus = 末个子节点末尾（仍是一对 caret）。
    // 每项：块号 / anchor 节点 / anchor 偏移 / focus 节点 / focus 偏移 / 期望源文本。
    let cases: [(u32, &str, usize, &str, usize, &str); 4] = [
        (0, "par-0001", 0, "par-0001", 12, "第一段ABC"),
        (1, "par-0002", 0, "par-0002", 21, "第二段，中文。"),
        (2, "sp-0004", 0, "sp-0006", 9, "第一句第二句第三句"),
        (3, "par-0007", 0, "par-0007", 12, "第四段xyz"),
    ];
    for (block, anchor_id, anchor_byte, focus_id, focus_byte, want) in cases {
        let id = BlockId(block);
        let entry = map.block(id).expect("块必须存在");
        let block_len = u32::try_from(entry.text.len()).expect("夹具块文本远小于 u32");
        let sel = Selection {
            anchor: caret_of(&tree, anchor_id, anchor_byte),
            focus: caret_of(&tree, focus_id, focus_byte),
        };
        assert!(!sel.is_collapsed(), "块 {block} 的三击选区必须非折叠");
        // 与 DocMap 的块首/块尾换算同一（三击的块尾不是"节点里最后一个字节"而是块尾）。
        assert_eq!(
            map.caret_at(id, 0),
            Some(sel.anchor.clone()),
            "块 {block} 的三击 anchor 必须是块首"
        );
        assert_eq!(
            map.caret_at(id, block_len),
            Some(sel.focus.clone()),
            "块 {block} 的三击 focus 必须是块尾"
        );
        assert_eq!(
            selection_range(&map, &sel),
            Some((
                CaretKey {
                    block,
                    byte_offset: 0
                },
                CaretKey {
                    block,
                    byte_offset: block_len
                }
            )),
            "块 {block} 的三击归一化区间必须是 [块首, 块尾]"
        );
        assert_eq!(
            selection_text(&map, &tree, &sel),
            want,
            "块 {block} 的三击文本必须等于整块源文本"
        );
    }

    // 聚合块专项：anchor 落在首个子节点、focus 落在末个子节点（规格 §3.5 三击行）。
    let aggregated = Selection {
        anchor: map.caret_at(BlockId(2), 0).expect("聚合块块首"),
        focus: map
            .caret_at(
                BlockId(2),
                u32::try_from(map.block(BlockId(2)).expect("聚合块").text.len())
                    .expect("夹具块文本远小于 u32"),
            )
            .expect("聚合块块尾"),
    };
    assert_eq!(
        aggregated.anchor,
        caret_of(&tree, "sp-0004", 0),
        "聚合块三击的 anchor 必须是首个子节点起点"
    );
    assert_eq!(
        aggregated.focus,
        caret_of(&tree, "sp-0006", 9),
        "聚合块三击的 focus 必须是末个子节点末尾"
    );
}

// ---------------------------------------------------------------- 5. Shift+点击

#[test]
fn test_shift_click_extends_reverse() {
    let tree = mixed_tree();
    let map = DocMap::build(&tree).expect("夹具是合法 Tree");

    // 起手：块 1 的 "第二段" 之后（字节 9 = "，" 前的插入点）。
    let anchor = map.caret_at(BlockId(1), 9).expect("块 1 字节 9");

    // Shift+点击到一个更靠前的位置：块 0 的 "第一" 之后（字节 6）→ 反向选区。
    let focus = map.caret_at(BlockId(0), 6).expect("块 0 字节 6");
    let sel = Selection {
        anchor: anchor.clone(),
        focus: focus.clone(),
    };
    assert_eq!(sel.anchor, anchor, "Shift+点击不得移动 anchor（规格 §3.5）");
    assert_eq!(sel.focus, focus, "Shift+点击只改 focus");
    assert!(!sel.is_collapsed(), "反向选区不是折叠选区");
    assert!(sel.reversed(&map), "focus 在 anchor 之前 → 反向选区");
    assert_eq!(
        selection_range(&map, &sel),
        Some((
            CaretKey {
                block: 0,
                byte_offset: 6
            },
            CaretKey {
                block: 1,
                byte_offset: 9
            }
        )),
        "反向选区归一化为 (min, max)"
    );
    assert_eq!(
        selection_text(&map, &tree, &sel),
        "段ABC第二段",
        "反向选区的文本仍按文档序（块 0 的 '段ABC' + 块 1 的 '第二段'）"
    );

    // 再 Shift+点击到更后面：方向转正、anchor 仍不动。
    let later = map.caret_at(BlockId(2), 3).expect("聚合块字节 3");
    let sel2 = Selection {
        anchor: anchor.clone(),
        focus: later,
    };
    assert_eq!(sel2.anchor, anchor, "第二次 Shift+点击也不得移动 anchor");
    assert!(!sel2.reversed(&map), "focus 在 anchor 之后 → 正向");
    assert_eq!(
        selection_text(&map, &tree, &sel2),
        "，中文。第",
        "正向扩展的文本：块 1 的 '，中文。' + 聚合块源文本的 '第'"
    );
}

// ---------------------------------------------------------------- 6. 删除逆操作

#[test]
fn test_delete_selection_inverse() {
    let tree = mixed_tree();
    let map = DocMap::build(&tree).expect("夹具是合法 Tree");

    // ---- A. 单块内：删 + 在返回的 caret 处重插 = 原树（整树 assert_eq!，逐字符相等）
    let text = tree.nodes[0].text.clone();
    let mut boundaries: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    boundaries.push(text.len());
    let mut checked = 0usize;
    for &lo in &boundaries {
        for &hi in &boundaries {
            if lo >= hi {
                continue;
            }
            let sel = Selection {
                anchor: caret_of(&tree, "par-0001", lo),
                focus: caret_of(&tree, "par-0001", hi),
            };
            let selected = selection_text(&map, &tree, &sel);
            assert_eq!(
                selected.as_str(),
                &text[lo..hi],
                "选区 [{lo}..{hi}) 的复制文本必须是源文本片段"
            );
            let Some((mut after, caret_after)) = delete_selection(&tree, &map, &sel) else {
                panic!("非空选区 [{lo}..{hi}) 删除必须成功");
            };
            assert_eq!(
                caret_after,
                caret_of(&tree, "par-0001", lo),
                "删除点必须是归一化区间起点"
            );
            node_text_mut(&mut after, "par-0001").insert_str(caret_after.byte_offset, &selected);
            assert_eq!(
                after, tree,
                "删掉 [{lo}..{hi}) 再在删除点重插，必须逐字节回到原树"
            );
            checked += 1;
        }
    }
    assert!(checked > 0, "负控制：至少跑过一组非空区间");

    // ---- B. 跨块：选 + 删 = 原文本去掉该区间（规格 §3.8）；删 + 重插 = 原文本 ----
    let doc_text = source_text(&map, &tree);
    assert_eq!(
        doc_text, MIXED_SOURCE,
        "独立重建的源文本必须等于夹具字面量（正控）"
    );
    let carets = block_boundary_carets(&map);
    assert!(carets.len() > 10, "负控制：夹具的字符边界数不能太少");
    let mut pairs = 0usize;
    for (index, (lo_key, lo_caret)) in carets.iter().enumerate() {
        for (hi_key, hi_caret) in carets.iter().skip(index + 1) {
            let sel = Selection {
                anchor: lo_caret.clone(),
                focus: hi_caret.clone(),
            };
            assert_eq!(
                selection_range(&map, &sel),
                Some((*lo_key, *hi_key)),
                "两端的归一化区间必须与文档序一致"
            );
            let selected = selection_text(&map, &tree, &sel);
            let start = source_offset(&map, &tree, *lo_key);
            let end = source_offset(&map, &tree, *hi_key);
            assert_eq!(
                selected.as_str(),
                &doc_text[start..end],
                "复制文本必须是源文本 [{start}..{end}) 的片段"
            );
            let Some((mut after, caret_after)) = delete_selection(&tree, &map, &sel) else {
                panic!("跨块非空选区删除必须成功");
            };
            // 删 = 原文本去掉该区间（中间块留下空段落，节点结构不变）。
            let after_map = DocMap::build(&after).expect("删除后的树仍是合法 Tree");
            let after_doc = source_text(&after_map, &after);
            let expected_doc = format!("{}{}", &doc_text[..start], &doc_text[end..]);
            assert_eq!(
                after_doc, expected_doc,
                "删 + 不重插 == 原文本去掉 [{start}..{end}) 这一段"
            );
            // 重插 = 逆操作（在删除点插回复制文本），文档文本逐字符回到原文。
            node_text_mut(&mut after, &caret_after.node_id.0)
                .insert_str(caret_after.byte_offset, &selected);
            let restored_map = DocMap::build(&after).expect("重插后的树仍是合法 Tree");
            let restored_doc = source_text(&restored_map, &after);
            assert_eq!(
                restored_doc, doc_text,
                "删 + 在返回的 caret 处重插，必须逐字符回到原文本"
            );
            pairs += 1;
        }
    }
    assert!(pairs > 100, "负控制：跨块区间组合数不能只有几组");

    // 折叠选区不能删除（规格 §6.1 T-E6 的调用点只在非折叠时进来）。
    let collapsed = Selection::collapsed(caret_of(&tree, "par-0001", 3));
    assert_eq!(delete_selection(&tree, &map, &collapsed), None);
}

// ---------------------------------------------------------------- 补充：折叠/无效 caret

#[test]
fn test_collapsed_selection_is_empty() {
    let tree = mixed_tree();
    let map = DocMap::build(&tree).expect("夹具是合法 Tree");

    let at = caret_of(&tree, "par-0001", 3);
    let collapsed = Selection::collapsed(at.clone());
    assert!(collapsed.is_collapsed(), "collapsed() 构造的选区必须折叠");
    assert_eq!(collapsed.anchor, collapsed.focus, "折叠 = anchor == focus");
    assert!(!collapsed.reversed(&map), "折叠选区没有方向");
    assert_eq!(
        selection_range(&map, &collapsed),
        Some((
            CaretKey {
                block: 0,
                byte_offset: 3
            },
            CaretKey {
                block: 0,
                byte_offset: 3
            }
        )),
        "折叠选区归一化成零长度区间（不是 None）"
    );
    assert_eq!(
        selection_text(&map, &tree, &collapsed),
        "",
        "折叠选区的复制文本为空"
    );
    assert_eq!(
        delete_selection(&tree, &map, &collapsed),
        None,
        "折叠选区没有可删内容"
    );

    // 不可映射的 caret（未知节点）：全部退化为空/None，不 panic。
    let unknown = Selection {
        anchor: Caret {
            node_id: NodeId("nope-9999".to_string()),
            byte_offset: 0,
        },
        focus: at,
    };
    assert_eq!(
        selection_range(&map, &unknown),
        None,
        "未知节点 → 不可归一化"
    );
    assert_eq!(
        selection_text(&map, &tree, &unknown),
        "",
        "不可映射选区 → 空串（不猜内容）"
    );
    assert_eq!(
        delete_selection(&tree, &map, &unknown),
        None,
        "不可映射选区 → 删除失败（不改树）"
    );

    // 越界偏移（节点里不存在这个字节）：同样退化为空/None。
    let overrun = Caret {
        node_id: NodeId("par-0001".to_string()),
        byte_offset: 9999,
    };
    let invalid = Selection {
        anchor: caret_of(&tree, "par-0001", 0),
        focus: overrun,
    };
    assert_eq!(
        selection_range(&map, &invalid),
        None,
        "越界偏移的 caret 不可映射"
    );
    assert_eq!(selection_text(&map, &tree, &invalid), "");
    assert_eq!(delete_selection(&tree, &map, &invalid), None);
}

// ---------------------------------------------------------------- 2. 跨页

#[test]
fn test_selection_spans_two_pages() {
    let Some(bytes) = load_font() else {
        return;
    };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };

    // 一个足够长的正文块：A4 默认版式下必须被拆到两页以上（夹具前提由下面的断言自证）。
    let long = "排版引擎的连续版式把块按顺序填进页面，块高于版心时拆成多个片段。".repeat(90);
    let tree = make_tree(vec![node("par-0001", "Paragraph", None, &long)]);
    let map = DocMap::build(&tree).expect("夹具是合法 Tree");
    let setup = PageSetup::a4_default();
    let res = layout(&tree, &font, &setup);

    // 同一个块在排版结果里出现的所有 (页号, 片段)。
    let mut fragments: Vec<(usize, &Block)> = Vec::new();
    for (page_index, page) in res.pages.iter().enumerate() {
        for block in &page.blocks {
            if block.id == BlockId(0) {
                fragments.push((page_index, block));
            }
        }
    }
    assert!(
        fragments.len() >= 2,
        "夹具前提：正文块必须跨页（负控制：否则下面的跨页断言没有信息量）"
    );
    let (page_a, block_a) = fragments[0];
    let (page_b, block_b) = fragments[1];
    assert_ne!(page_a, page_b, "负控制：前两个片段必须落在不同页");

    // 起点 = 第 0 页片段最后一个簇的起点；终点 = 第 1 页片段首行第 3 个簇的终点。
    let start = last_cluster_start(block_a).expect("非空片段必有字形");
    let end = block_b
        .lines
        .first()
        .and_then(|line| line.glyphs.get(2).or_else(|| line.glyphs.last()))
        .map(|glyph| glyph.cluster_end)
        .expect("非空片段必有字形");
    let boundary = first_cluster_start(block_b).expect("非空片段必有字形");
    assert!(
        start < boundary && boundary <= end,
        "夹具前提：选区必须真的跨过页边界（start={start}, boundary={boundary}, end={end}）"
    );
    assert_eq!(
        page_of_byte(&res, BlockId(0), start),
        Some(page_a),
        "起点落在第 0 页"
    );
    assert_eq!(
        page_of_byte(&res, BlockId(0), end),
        Some(page_b),
        "终点落在第 1 页"
    );

    // 选区里**没有页号**：只有两个节点级 caret（规格 §3.3）。
    let sel = Selection {
        anchor: map.caret_at(BlockId(0), start).expect("起点字节可落 caret"),
        focus: map.caret_at(BlockId(0), end).expect("终点字节可落 caret"),
    };
    assert_eq!(
        (sel.anchor.node_id.clone(), sel.focus.node_id.clone()),
        (
            NodeId("par-0001".to_string()),
            NodeId("par-0001".to_string())
        ),
        "跨页选区只有节点级 caret，没有页号/行号"
    );
    assert_eq!(
        selection_range(&map, &sel),
        Some((
            CaretKey {
                block: 0,
                byte_offset: start
            },
            CaretKey {
                block: 0,
                byte_offset: end
            }
        )),
        "跨页选区的归一化区间是块内字节区间"
    );

    // 跨页选择的文本 == 源文本片段（不是排版结果拼字）。
    let expected = long
        .get(start as usize..end as usize)
        .expect("簇边界必须是字符边界");
    assert_eq!(
        selection_text(&map, &tree, &sel),
        expected,
        "跨页选择的文本必须等于源文本片段"
    );

    // 跨页删除：剩下的是源文本去掉该区间（页号不参与删除）。
    let (after, caret_after) = delete_selection(&tree, &map, &sel).expect("跨页删除必须成功");
    let expected_after = format!("{}{}", &long[..start as usize], &long[end as usize..]);
    assert_eq!(
        after.nodes[0].text, expected_after,
        "跨页删除后节点文本 == 源文本去掉跨页区间"
    );
    assert_eq!(
        caret_after,
        Caret {
            node_id: NodeId("par-0001".to_string()),
            byte_offset: start as usize
        },
        "跨页删除点 = 选区起点"
    );
}

// ---------------------------------------------------------------- 3. 选区高亮矩形（§3.3）

/// 合成正文度量：与 A4 默认 10.5 pt 的真实 hhea 度量同量级（`ascent + descent <= pitch`）。
const RECT_ASCENT: i32 = 12_086;
const RECT_DESCENT: i32 = 3_034;
const RECT_PITCH: i32 = 15_750;
/// 精确映射：1 毫点 = 1 像素，`layout_to_px` 无量化噪声（矩形可以逐字段 assert_eq!）。
const RECT_EXACT_ZOOM: i32 = 1_000_000;

fn rect_exact_vm() -> ViewMap {
    ViewMap {
        zoom_milli: RECT_EXACT_ZOOM,
        origin: Point2 { x: Px(0), y: Px(0) },
    }
}

fn rect_glyph(x: i32, baseline: i32, cluster: (u32, u32)) -> GlyphBox {
    GlyphBox {
        gid: GlyphId::new(1),
        ch: '字',
        x: Length::from_milli(x),
        baseline: Length::from_milli(baseline),
        advance: Length::from_milli(RECT_ASCENT + RECT_DESCENT),
        size: Length::from_milli(10_500),
        cluster_start: cluster.0,
        cluster_end: cluster.1,
    }
}

fn rect_line(glyphs: Vec<GlyphBox>, baseline: i32) -> Line {
    Line {
        glyphs,
        baseline: Length::from_milli(baseline),
        width: Length::ZERO,
        badness: 0,
    }
}

fn rect_block(id: u32, fragment: u16, lines: Vec<Line>) -> Block {
    let top = lines
        .first()
        .map(|line| line.baseline.milli() - RECT_ASCENT)
        .unwrap_or(0);
    Block {
        id: BlockId(id),
        fragment,
        kind: BlockKind::Paragraph,
        // T-073 / ADR-0024：块文本通道（几何测试不消费，空串即旧行为）
        text: String::new(),
        lines,
        top: Length::from_milli(top),
        ascent: Length::from_milli(RECT_ASCENT),
        descent: Length::from_milli(RECT_DESCENT),
        pitch: Length::from_milli(RECT_PITCH),
    }
}

fn rect_res(pages: Vec<Vec<Block>>) -> LayoutResult {
    let grid = Grid::new(
        Length::from_milli(RECT_PITCH),
        Length::from_milli(RECT_ASCENT),
    );
    LayoutResult {
        setup: PageSetup::a4_default(),
        pages: pages
            .into_iter()
            .map(|blocks| Page {
                blocks,
                grid,
                items: Vec::new(),
            })
            .collect(),
        glyph_count: 0,
    }
}

#[test]
fn test_selection_rects_cover_exactly() {
    // 2 个视觉行 × 4 个汉字（每字 3 字节、步进 = 行带高，簇盒首尾相接）：
    // 选中第 0 行第 2 个字 → 第 1 行第 2 个字起，逐行求交应得 2 个矩形，
    // **面积和 == 选中各簇盒面积和**（簇盒首尾相接，所以没有 overlap/gap）。
    let text = "汉字汉字汉字汉字"; // 8 字 = 24 字节
    assert_eq!(text.len(), 24, "夹具必须是 8 个 3 字节汉字");
    let tree = make_tree(vec![node("par-0001", "Paragraph", None, text)]);
    let map = DocMap::build(&tree).expect("夹具必须能构建 DocMap");
    let adv = RECT_ASCENT + RECT_DESCENT; // 簇宽 = 行带高（面积等式最干净的口径）
    let lines = vec![
        rect_line(
            (0..4)
                .map(|i| rect_glyph(i * adv, 15_000, (3 * i as u32, 3 * i as u32 + 3)))
                .collect(),
            15_000,
        ),
        rect_line(
            (0..4)
                .map(|i| {
                    rect_glyph(
                        i * adv,
                        15_000 + RECT_PITCH,
                        (12 + 3 * i as u32, 12 + 3 * i as u32 + 3),
                    )
                })
                .collect(),
            15_000 + RECT_PITCH,
        ),
    ];
    let res = rect_res(vec![vec![rect_block(0, 0, lines)]]);
    let vm = rect_exact_vm();
    let margin = res.setup.margin.milli();

    // 选区：字节 3（第 0 行第 2 字起点）→ 字节 15（第 1 行第 2 字起点）。
    let sel = Selection {
        anchor: map.caret_at(BlockId(0), 3).expect("块内字节 3"),
        focus: map.caret_at(BlockId(0), 15).expect("块内字节 15"),
    };
    let rects = selection_rects(&res, &map, &sel, vm);
    assert_eq!(rects.len(), 2, "两行各一个矩形（逐行求交）");

    // 逐矩形断言页/几何来源（内容等式：x/y/w/h 全部由簇盒 + 行带精确算出）。
    let expected = vec![
        (
            0usize,
            RectPx {
                x: Px(margin + adv),                  // 第 0 行第 2 字左边界
                y: Px(margin + 15_000 - RECT_ASCENT), // 行带顶
                w: Px(3 * adv),                       // 第 2..4 字（3 个簇）
                h: Px(RECT_ASCENT + RECT_DESCENT),    // 行带高
            },
        ),
        (
            0usize,
            RectPx {
                x: Px(margin), // 第 1 行第 1 字左边界
                y: Px(margin + 15_000 + RECT_PITCH - RECT_ASCENT),
                w: Px(adv), // 只选中第 1 个字
                h: Px(RECT_ASCENT + RECT_DESCENT),
            },
        ),
    ];
    assert_eq!(rects, expected, "矩形必须是簇盒 + 行带的精确内容等式");

    // 面积等式：两个矩形面积和 == 选中各簇盒面积和（簇盒 = 步进 × 行带高）。
    let area_of = |r: &RectPx| i64::from(r.w.0) * i64::from(r.h.0);
    let rect_area: i64 = rects.iter().map(|(_, r)| area_of(r)).sum();
    let mut cluster_area: i64 = 0;
    for (page_index, page) in res.pages.iter().enumerate() {
        for block in &page.blocks {
            for line in &block.lines {
                for glyph in &line.glyphs {
                    let from = 3u32;
                    let to = 15u32;
                    if from <= glyph.cluster_start && glyph.cluster_end <= to {
                        let box_area = i64::from(glyph.advance.milli())
                            * i64::from(RECT_ASCENT + RECT_DESCENT);
                        cluster_area += box_area;
                        assert_eq!(page_index, 0, "合成夹具只有一页：选中簇必须全部在页 0");
                    }
                }
            }
        }
    }
    assert_eq!(
        rect_area, cluster_area,
        "高亮矩形面积和必须等于选中各簇盒面积和（容许 overlap = 0）"
    );
    // 负控制：面积等式不是空对空（4 个汉字被选中）。
    assert_eq!(cluster_area, 4 * i64::from(adv) * i64::from(adv));

    // 折叠选区 / 退化映射：空结果（不是错误、不是 panic）。
    assert!(selection_rects(&res, &map, &Selection::collapsed(sel.anchor.clone()), vm).is_empty());
    let bad_vm = ViewMap {
        zoom_milli: 0,
        origin: Point2 { x: Px(0), y: Px(0) },
    };
    assert!(selection_rects(&res, &map, &sel, bad_vm).is_empty());
}

#[test]
fn test_selection_rects_spans_two_pages() {
    // "长文档跨页选择 → page 集合 == {0,1}"：用真排版的长正文块（会被拆成多个片段），
    // 选区从第 0 页片段末行最后一个簇 → 第 1 页片段首行第 3 个簇。
    let Some(bytes) = load_font() else {
        return;
    };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };
    let long = "排版引擎的连续版式把块按顺序填进页面，块高于版心时拆成多个片段。".repeat(90);
    let tree = make_tree(vec![node("par-0001", "Paragraph", None, &long)]);
    let map = DocMap::build(&tree).expect("夹具是合法 Tree");
    let res = layout(&tree, &font, &PageSetup::a4_default());
    let vm = rect_exact_vm();
    let margin = res.setup.margin.milli();

    let mut fragments: Vec<(usize, &Block)> = Vec::new();
    for (page_index, page) in res.pages.iter().enumerate() {
        for block in &page.blocks {
            if block.id == BlockId(0) {
                fragments.push((page_index, block));
            }
        }
    }
    assert!(
        fragments.len() >= 2,
        "夹具前提：正文块必须跨页（否则下面的跨页断言没有信息量）"
    );
    let (page_a, block_a) = fragments[0];
    let (page_b, block_b) = fragments[1];
    assert_ne!(page_a, page_b, "负控制：前两个片段必须落在不同页");
    assert_eq!((page_a, page_b), (0, 1), "夹具前提：跨页 = 页 0 → 页 1");

    let last_line = block_a.lines.last().expect("非空片段必有行");
    let start_glyph = last_line.glyphs.last().expect("非空行必有字形");
    let start = start_glyph.cluster_start;
    let first_line = block_b.lines.first().expect("非空片段必有行");
    let end_glyph = first_line
        .glyphs
        .get(2)
        .or_else(|| first_line.glyphs.last())
        .expect("非空行必有字形");
    let end = end_glyph.cluster_end;
    let boundary = first_line
        .glyphs
        .first()
        .expect("非空行必有字形")
        .cluster_start;
    assert!(
        start < boundary && boundary <= end,
        "夹具前提：选区必须真的跨过页边界（start={start}, boundary={boundary}, end={end}）"
    );

    let sel = Selection {
        anchor: map.caret_at(BlockId(0), start).expect("起点字节可落 caret"),
        focus: map.caret_at(BlockId(0), end).expect("终点字节可落 caret"),
    };
    let rects = selection_rects(&res, &map, &sel, vm);
    assert!(!rects.is_empty(), "跨页选区必须至少画出一个矩形");

    // 页集合 == {0, 1}（规格 §3.3 第 2 条：跨页 = 结果里出现 ≥2 个 page 值）。
    let mut pages: Vec<usize> = rects.iter().map(|(page, _)| *page).collect();
    pages.sort_unstable();
    pages.dedup();
    assert_eq!(
        pages,
        vec![0, 1],
        "跨页选区的 page 值集合必须恰好是 {{0,1}}"
    );
    assert_eq!(
        rects.len(),
        2,
        "跨页边界两侧各一行被部分选中 → 恰好 2 个矩形"
    );

    // 逐矩形断言页/几何来源（内容等式，从当页片段的字形直接重算）。
    let expected_a = RectPx {
        x: Px(margin + start_glyph.x.milli()),
        y: Px(margin + last_line.baseline.milli() - block_a.ascent.milli()),
        w: Px(start_glyph.advance.milli()),
        h: Px(block_a.ascent.milli() + block_a.descent.milli()),
    };
    assert_eq!(
        rects[0],
        (page_a, expected_a),
        "页 0 矩形必须是末行末簇的精确盒"
    );
    let third_right = end_glyph.x.milli() + end_glyph.advance.milli();
    let expected_b = RectPx {
        x: Px(margin + first_line.glyphs[0].x.milli()),
        y: Px(margin + first_line.baseline.milli() - block_b.ascent.milli()),
        w: Px(third_right - first_line.glyphs[0].x.milli()),
        h: Px(block_b.ascent.milli() + block_b.descent.milli()),
    };
    assert_eq!(
        rects[1],
        (page_b, expected_b),
        "页 1 矩形必须是首行前 3 个簇的精确盒"
    );

    // 与 `caret_rect` 同源：两端的矩形 x 必须等于各自 caret 的矩形（页/行带口径一致）。
    let caret_start = map.caret_at(BlockId(0), start).expect("起点 caret");
    let rect_start = matia_core::edit::caret::caret_rect(&res, &map, &caret_start, page_a, vm)
        .expect("起点在当前页有矩形");
    assert_eq!(
        rect_start.x, expected_a.x,
        "选区左边界必须与光标矩形同一 x 口径"
    );
    assert_eq!(
        rect_start.y, expected_a.y,
        "选区行带顶必须与光标矩形同一 y 口径"
    );
}
