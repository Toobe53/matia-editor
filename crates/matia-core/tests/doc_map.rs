// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-E3 验收：`DocMap`（块 ↔ 节点 ↔ 字节映射，规格 `docs/dev/editing-layer-spec.md` §3.4）。
//!
//! 四条判据（规格 §6.1 的 T-E3 任务卡）：
//!
//! 1. [`test_doc_map_rebuild_matches_paragraphs_indexed`]：重建的块文本与
//!    `paragraphs_indexed` 的第 3 项**逐字节**相同（聚合块夹具 + 病态夹具 + b1 真实语料）；
//! 2. [`test_doc_map_caret_never_lands_on_separator`]：分隔符字节上的 `caret_at` 必须
//!    吸附到前一段末尾；逐字节扫整块，每个字节的 caret 都落在合法的节点边界上；
//! 3. [`test_doc_map_block_ids_cover_layout`]：排版结果里出现的每个 `BlockId` 都能
//!    解析出归属节点与块文本（且 `id.0 < map.len()`）；
//! 4. [`test_doc_map_child_edit_lands_in_child`]：聚合块里在子节点 A 的区间取 caret，
//!    写回只改子节点 A，父节点与子节点 B/C 的 `text` 一字不变。
//!
//! 夹具按 `doc` 模块的公开形态直接构造 `Tree { nodes, format_version }`，
//! 不依赖字体；只有第 3 条要走真排版，缺字体资产时跳过（与既有测试同一惯例）。

use std::collections::BTreeSet;

use matia_core::container::MtaArchive;
use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::edit::doc_map::{DocMap, TextSpan};
use matia_core::edit::{Caret, CaretKey, NodeId};
use matia_core::facade::LayoutEngine;
use matia_core::layout::{self, BlockId, PageSetup};
use skrifa::FontRef;

struct Engine;
impl LayoutEngine for Engine {}

// ---------------------------------------------------------------- 夹具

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

/// 聚合块夹具：父节点 `text` 为空，三个子节点（`Span` 不在四类排版节点内，
/// 所以它们不会各自再产出一个块）。块文本 = `"第一句 第二句 第三句"`（29 字节），
/// 两个分隔符在字节 9、19。另带一个单节点块 `"第四段"` 用来验证块序。
///
/// ```text
/// 块 0 文本: 第一句 第二句 第三句      ← 父节点(0) 的 text 是空串，块文本来自子节点
/// 节点:      par-0001(空)
///              ├─ sp-0002 "第一句"   (块字节 0..9)
///              ├─ sp-0003 "第二句"   (块字节 10..19)
///              └─ sp-0004 "第三句"   (块字节 20..29)
/// 块 1 文本: 第四段                     ← par-0005 自己的 text
/// ```
fn aggregated_tree() -> Tree {
    Tree {
        format_version: 4,
        nodes: vec![
            node("par-0001", "Paragraph", None, ""),
            node("sp-0002", "Span", Some(0), "第一句"),
            node("sp-0003", "Span", Some(0), "第二句"),
            node("sp-0004", "Span", Some(0), "第三句"),
            node("par-0005", "Paragraph", None, "第四段"),
        ],
    }
}

/// 病态夹具：把过滤规则四条全踩到，且**聚合来源子节点自己也是排版节点**
/// （空 `Heading` 聚合 `Text` 子节点 → 同一段文本出现两个块）。真实语料里少见，
/// 但规则允许，DocMap 不能在这里错位。
fn tricky_tree() -> Tree {
    let long = "排版引擎的连续版式把块按顺序填进页面，块高于版心时拆成多个片段。".repeat(30);
    let nodes = vec![
        node("doc-0001", "Document", None, ""),   // 0 丢弃（非四类）
        node("sec-0002", "Section", Some(0), ""), // 1 丢弃（非四类）
        node("h-0003", "Heading", Some(1), "第一章 连续性"), // 2 标题块
        node("par-0004", "Paragraph", Some(1), &long), // 3 长正文块
        node("tbl-0005", "Table", Some(1), "表格内容"), // 4 丢弃（非四类）
        node("h-0006", "Heading", Some(1), ""),   // 5 空标题 → 聚合子节点
        node("t-0007", "Text", Some(5), "1.1 极限"), // 6 既被聚合、自己也入排版
        node("ex-0008", "Exercise", Some(1), "习题一。"), // 7 正文块
        node("par-0009", "Paragraph", Some(1), ""), // 8 空且无子 → 丢弃
        node("fig-0010", "Figure", Some(1), ""),  // 9 丢弃（非四类）
        node("t-0011", "Text", Some(1), "尾声。"), // 10 正文块
    ];
    Tree {
        nodes,
        format_version: 4,
    }
}

/// 仓库自带的 b1 真实语料（浅克隆没有样本时返回 `None`，相关断言跳过）。
fn b1_tree() -> Option<Tree> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../bench/b1-stress-book/book.mta"
    );
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let archive = MtaArchive::open(&bytes).ok()?;
    let canonical = archive.canonical()?;
    let text = std::str::from_utf8(canonical).ok()?;
    Tree::from_canonical(text).ok()
}

/// 仓库自带的字体（浅克隆缺资产时跳过需要排版的断言，与既有测试同一惯例）。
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

// ---------------------------------------------------------------- 共用断言

/// 对一棵树做"块文本 / 归属节点 / spans / 分隔符"的四重内容等式，
/// 返回构建好的 `DocMap` 供测试继续用。
///
/// 独立于实现的重建：这里直接按 `spans` 拼字符串，与 `paragraphs_indexed` 的第 3 项
/// 比较（`DocMap::build` 内部的自证是另一条独立路径）。
fn check_map_matches_items(tree: &Tree) -> DocMap {
    let items = Engine.paragraphs_indexed(tree);
    let map = DocMap::build(tree).expect("合法 Tree 的 DocMap::build 不得失败");
    assert_eq!(
        map.len(),
        items.len(),
        "块数必须等于 paragraphs_indexed 结果长度（块下标 = 位置下标）"
    );
    for (index, (owner, _kind, layout_text)) in items.iter().enumerate() {
        let id = BlockId(u32::try_from(index).expect("夹具块数远小于 u32"));
        let entry = map.block(id).expect("每个块下标都必须能解析出 BlockEntry");
        assert_eq!(
            entry.owner, *owner,
            "块 {index} 的归属节点必须与 paragraphs_indexed 第 1 项相同"
        );
        assert_eq!(
            entry.text.as_bytes(),
            layout_text.as_bytes(),
            "块 {index} 的文本必须与 paragraphs_indexed 第 3 项逐字节相同"
        );
        // 从 spans 反推块文本（内容等式，不是数量）
        let mut rebuilt = String::new();
        for (segment, span) in entry.spans.iter().enumerate() {
            if segment > 0 {
                rebuilt.push(' ');
            }
            let from = span.node_range.start as usize;
            let to = span.node_range.end as usize;
            rebuilt.push_str(&tree.nodes[span.node_index].text[from..to]);
        }
        assert_eq!(
            rebuilt, *layout_text,
            "块 {index} 的 spans 必须拼回与 paragraphs_indexed 相同的文本"
        );
        // 分隔符：数量、位置（紧跟前一段末尾）、字节内容、与下一段的衔接
        assert_eq!(
            entry.separators.len(),
            entry.spans.len().saturating_sub(1),
            "块 {index} 的分隔符数必须是 分段数 − 1"
        );
        for (separator_index, separator) in entry.separators.iter().enumerate() {
            let previous = &entry.spans[separator_index];
            assert_eq!(
                *separator, previous.block_range.end,
                "块 {index} 的第 {separator_index} 个分隔符必须紧跟前一段末尾"
            );
            assert_eq!(
                entry.text.as_bytes()[*separator as usize],
                b' ',
                "块 {index} 的分隔符字节必须是空格"
            );
            let next = entry
                .spans
                .get(separator_index + 1)
                .expect("分隔符后面必须有下一段");
            assert_eq!(
                next.block_range.start,
                *separator + 1,
                "块 {index} 的第 {separator_index} 个分隔符之后必须紧接下一段"
            );
        }
    }
    // 越界 id 必须解析失败（防御性，不能返回错块）
    assert_eq!(map.block(BlockId(items.len() as u32)), None);
    map
}

// ---------------------------------------------------------------- 1. 重建自证

#[test]
fn test_doc_map_rebuild_matches_paragraphs_indexed() {
    // 夹具 1：聚合块 —— 显式断言每一段与每个分隔符的内容，不只是"数量相等"
    let aggregated = aggregated_tree();
    let map = check_map_matches_items(&aggregated);
    let entry = map.block(BlockId(0)).expect("聚合块必须存在");
    assert_eq!(entry.text, "第一句 第二句 第三句");
    assert_eq!(entry.owner, 0);
    assert_eq!(
        entry.spans,
        vec![
            TextSpan {
                node_index: 1,
                block_range: 0..9,
                node_range: 0..9
            },
            TextSpan {
                node_index: 2,
                block_range: 10..19,
                node_range: 0..9
            },
            TextSpan {
                node_index: 3,
                block_range: 20..29,
                node_range: 0..9
            },
        ]
    );
    assert_eq!(entry.separators, vec![9, 19]);
    assert_eq!(
        map.block(BlockId(1)).expect("单节点块").text,
        "第四段",
        "第二个块必须是 par-0005 自己的 text"
    );

    // 夹具 2：病态树（同一段文本出现两个块）；四重等式逐块走一遍
    check_map_matches_items(&tricky_tree());

    // 夹具 3：b1 真实语料（2363 节点、30 万字节 canonical），浅克隆没有样本时跳过
    let Some(b1) = b1_tree() else {
        return;
    };
    let map = check_map_matches_items(&b1);
    assert_eq!(
        map.len(),
        803,
        "b1 语料的块数（语料是不可变样张：节点数 2363、canonical 301153 字节，\
         已由 container_api 钉住；本值 = 四类排版节点中 text 非空的数量，负控制：上面的等式不是空对空）"
    );

    // 负控制：改一个字节后重建，块文本必须随之变化 —— 证明逐字节等式是敏感的，
    // 不是"两边都从同一个函数拿"的恒真比较。
    let items = Engine.paragraphs_indexed(&b1);
    let target = items
        .iter()
        .find(|(owner, _, _)| !b1.nodes[*owner].text.is_empty())
        .expect("b1 必有正文块")
        .0;
    let block_index = items
        .iter()
        .position(|(owner, _, _)| *owner == target)
        .expect("被改节点对应一个块");
    let mut mutated = b1.clone();
    mutated.nodes[target].text.push('x');
    let mutated_map = DocMap::build(&mutated).expect("改文字后的树仍是合法 Tree");
    assert_ne!(
        mutated_map
            .block(BlockId(block_index as u32))
            .expect("块存在")
            .text
            .as_bytes(),
        items[block_index].2.as_bytes(),
        "块文本改了一个字节后，重建结果必须与旧块文本不同（等式不能恒真）"
    );
}

// ---------------------------------------------------------------- 2. 分隔符不可落

#[test]
fn test_doc_map_caret_never_lands_on_separator() {
    let tree = aggregated_tree();
    let map = DocMap::build(&tree).expect("合法 Tree 的 DocMap::build 不得失败");
    let id = BlockId(0);
    let entry = map.block(id).expect("聚合块必须存在");
    assert_eq!(entry.text, "第一句 第二句 第三句");
    assert_eq!(entry.separators, vec![9, 19], "夹具前提：两个分隔符");

    let child_a = NodeId("sp-0002".into());
    let child_b = NodeId("sp-0003".into());
    let child_c = NodeId("sp-0004".into());

    // 逐字节扫整块（0..=29，含两个分隔符与块尾）：每个字节的内容等式。
    // 期望表就是"没有 caret 落在分隔符上"的直接形式：
    //   字节 9（分隔符）→ 子节点 A 末尾；字节 10 → 子节点 B 开头；
    //   字节 19（分隔符）→ 子节点 B 末尾；字节 20 → 子节点 C 开头。
    // 任何"把分隔符当插入点"的实现都会在这里给出 (B, 0) / (C, 0)，与表不符。
    let mut carets = BTreeSet::new();
    for byte in 0..=u32::try_from(entry.text.len()).expect("夹具块文本很短") {
        let caret = map
            .caret_at(id, byte)
            .expect("块内每个字节都必须有 caret（分隔符吸附到前一段末尾）");
        let expected = match byte {
            0..=9 => Caret {
                node_id: child_a.clone(),
                byte_offset: byte as usize,
            },
            10..=18 => Caret {
                node_id: child_b.clone(),
                byte_offset: (byte - 10) as usize,
            },
            19 => Caret {
                node_id: child_b.clone(),
                byte_offset: 9,
            },
            20..=28 => Caret {
                node_id: child_c.clone(),
                byte_offset: (byte - 20) as usize,
            },
            29 => Caret {
                node_id: child_c.clone(),
                byte_offset: 9,
            },
            other => panic!("夹具块文本的字节只可能是 0..=29，多出 {other}"),
        };
        assert_eq!(
            caret, expected,
            "块字节 {byte} 的 caret 必须是内容等式规定的节点级位置"
        );
        // 块内字节本身是字符边界时（分隔符/段边界都是），caret 也必须落在节点的字符边界上
        if entry.text.is_char_boundary(byte as usize) {
            let node_index = tree
                .nodes
                .iter()
                .position(|n| n.id == caret.node_id.0)
                .expect("caret 必须指向真实节点");
            assert!(
                tree.nodes[node_index]
                    .text
                    .is_char_boundary(caret.byte_offset),
                "块字节 {byte} 是字符边界，caret 也必须落在节点文本的字符边界上"
            );
        }
        // 反查必须回到同一个块内字节（两个方向是互逆的）
        assert_eq!(
            map.block_byte(&caret),
            Some((id, byte)),
            "块字节 {byte} 的 caret 反查必须回到同一个字节"
        );
        carets.insert(caret);
    }
    assert_eq!(
        carets.len(),
        30,
        "0..=29 的 30 个块内字节必须映射出 30 个互异的 caret（块尾不算独立字节）"
    );

    // 分隔符专项：吸附到前一段末尾，且**不是**后一段开头
    for &separator in &entry.separators {
        let caret = map
            .caret_at(id, separator)
            .expect("分隔符字节必须给出吸附后的 caret");
        let previous = entry
            .spans
            .iter()
            .find(|span| span.block_range.end == separator)
            .expect("分隔符位置必属于前一段末尾");
        let next = entry
            .spans
            .iter()
            .find(|span| span.block_range.start == separator + 1)
            .expect("分隔符之后必有下一段");
        assert_eq!(
            caret.node_id,
            NodeId(tree.nodes[previous.node_index].id.clone()),
            "分隔符 {separator} 必须吸附到前一段的节点"
        );
        assert_eq!(
            caret.byte_offset, previous.node_range.end as usize,
            "分隔符 {separator} 必须吸附到前一段末尾字节"
        );
        assert_ne!(
            caret.node_id,
            NodeId(tree.nodes[next.node_index].id.clone()),
            "分隔符 {separator} 不得吸附到后一段开头（那会把空格算成下一段文本）"
        );
    }

    // 块尾 = 最后一段末尾；越界与未知块 → None（防御，不 panic）
    assert_eq!(
        map.caret_at(id, 29),
        Some(Caret {
            node_id: child_c,
            byte_offset: 9
        })
    );
    assert_eq!(map.caret_at(id, 30), None);
    assert_eq!(map.caret_at(BlockId(99), 0), None);
}

// ---------------------------------------------------------------- 3. 覆盖排版 id

#[test]
fn test_doc_map_block_ids_cover_layout() {
    let Some(bytes) = load_font() else {
        return;
    };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };

    let tree = tricky_tree();
    let map = DocMap::build(&tree).expect("合法 Tree 的 DocMap::build 不得失败");
    let items = Engine.paragraphs_indexed(&tree);
    let res = layout::layout(&tree, &font, &PageSetup::a4_default());
    assert!(
        !res.pages.is_empty(),
        "负控制：排版结果必须有页面，否则下面的覆盖断言没有信息量"
    );

    let mut seen = BTreeSet::new();
    let mut fragment_count = 0usize;
    for page in &res.pages {
        for block in &page.blocks {
            let index = block.id.0 as usize;
            assert!(
                index < map.len(),
                "排版结果里的 BlockId({index}) 必须小于 map.len()={}",
                map.len()
            );
            let entry = map
                .block(block.id)
                .expect("排版结果里的每个 BlockId 都必须能解析出 BlockEntry");
            assert_eq!(
                entry.owner, items[index].0,
                "块 {} 的 owner 必须与 paragraphs_indexed 第 1 项相同",
                block.id.0
            );
            assert_eq!(
                entry.text.as_bytes(),
                items[index].2.as_bytes(),
                "块 {} 的文本必须与 paragraphs_indexed 第 3 项逐字节相同",
                block.id.0
            );
            seen.insert(block.id);
            fragment_count += 1;
        }
    }
    assert_ne!(fragment_count, 0, "负控制：必须真的检查到排版块");
    assert_eq!(
        seen.len(),
        map.len(),
        "每个块都必须出现在排版结果里（否则 block() 的覆盖是假的）"
    );
}

// ---------------------------------------------------------------- 4. 子节点写回

#[test]
fn test_doc_map_child_edit_lands_in_child() {
    let tree = aggregated_tree();
    let map = DocMap::build(&tree).expect("合法 Tree 的 DocMap::build 不得失败");
    let id = BlockId(0);
    assert_eq!(
        map.block(id).expect("聚合块").text,
        "第一句 第二句 第三句",
        "块文本来自三个子节点，不是父节点（父节点 text 为空）"
    );
    assert_eq!(tree.nodes[0].text, "", "夹具前提：父节点 text 为空");

    // node_ranges：整块 → 三个子节点的完整区间（内容等式）
    assert_eq!(
        map.node_ranges(id, 0..29),
        vec![(1, 0..9), (2, 0..9), (3, 0..9)],
        "整块区间必须按块序映射到三个子节点"
    );
    // 跨分隔符的区间：分隔符字节 9 不属于任何节点，只剩子节点 B 的第 0 字节
    assert_eq!(
        map.node_ranges(id, 9..11),
        vec![(2, 0..1)],
        "跨分隔符的区间必须跳过分隔符字节"
    );

    // 在子节点 A 的区间内取 caret：块字节 3 == "第" 之后（A 的第 3 字节）
    let caret = map.caret_at(id, 3).expect("块字节 3 必须能给出 caret");
    assert_eq!(
        caret,
        Caret {
            node_id: NodeId("sp-0002".into()),
            byte_offset: 3
        },
        "块字节 3 必须落在子节点 A 内部"
    );
    assert_eq!(
        map.key(&caret),
        Some(CaretKey {
            block: 0,
            byte_offset: 3
        }),
        "caret 的文档序键必须是 (块 0, 块内字节 3)"
    );
    assert_eq!(
        map.node_ranges(id, 3..4),
        vec![(1, 3..4)],
        "待写回的字节区间必须只对应子节点 A 的 [3, 4)"
    );

    // 写回：只改子节点 A（按 node_ranges 给出的节点级区间落点）
    let mut edited = tree.clone();
    let node_index = edited
        .nodes
        .iter()
        .position(|n| n.id == caret.node_id.0)
        .expect("caret 必须指向真实节点");
    edited.nodes[node_index]
        .text
        .insert(caret.byte_offset, '字');
    assert_eq!(
        edited.nodes[1].text, "第字一句",
        "子节点 A 必须在 caret 偏移处插入一个字"
    );
    assert_eq!(edited.nodes[0].text, "", "父节点 text 必须一字不变");
    assert_eq!(edited.nodes[2].text, "第二句", "子节点 B text 必须一字不变");
    assert_eq!(edited.nodes[3].text, "第三句", "子节点 C text 必须一字不变");

    // 写回后重新构建 DocMap：块文本只多这一个字，位置仍在 A 的区间内。
    let edited_map = DocMap::build(&edited).expect("改动后的树仍是合法 Tree");
    let edited_entry = edited_map.block(id).expect("聚合块仍存在");
    assert_eq!(
        edited_entry.text, "第字一句 第二句 第三句",
        "写回后块文本必须只插入一个字，子节点 B/C 的文本原样保留"
    );
    assert_eq!(
        edited_map.block(BlockId(1)).expect("单节点块").text,
        "第四段",
        "另一个块不受影响"
    );
}
