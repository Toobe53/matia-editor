// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! R-02 的**机器证明**：`layout_tree(&tree)` 与 `layout_blocks(paragraphs(&tree))` 是同一套规则。
//!
//! # 这条测试在钉什么
//!
//! 桌面壳为了把「第 3 个标题」对到「第 5 块」，照抄了 `layout::paragraphs` 的四条过滤规则
//! （`engine.rs::node_block_index`）。抄一份的后果不是编译错，而是**引擎侧规则一改，
//! 壳的大纲静默跳错页**——不会有任何测试红。
//!
//! R-02 把规则公开成门面方法后，"同一套规则"必须能被机器验证，而不是靠注释承诺。
//! 本文件给三条等式：
//!
//! 1. `engine.layout_tree(tree, font, setup)` == `layout::layout_blocks(&engine.paragraphs(tree), font, setup)`
//!    —— 逐字段相等（`LayoutResult` derive 了 `PartialEq`），含 `setup`/`pages`/`glyph_count`；
//! 2. `engine.layout_tree(...)` == `layout::layout(tree, font, setup)`
//!    —— 门面路径与旧的自由函数路径同源；
//! 3. `paragraphs_indexed` 的位置下标 == 结果里 `BlockId.0` 的取值
//!    —— 壳的「节点下标 → 块下标 → 页码」三段映射与排版侧完全一致。
//!
//! 另配两条**负控制**，证明上面的等式不是"两边都空"的假绿。

use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::facade::LayoutEngine;
use matia_core::layout::{self, BlockKind, PageSetup};
use skrifa::FontRef;

struct Engine;
impl LayoutEngine for Engine {}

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

/// 一棵把四条过滤规则全都踩到的树：
/// - `Heading` / `Paragraph` / `Exercise` / `Text` → 入排版；
/// - `Document` / `Section` / `Table` / `Figure` → 丢弃（不在四类之内）；
/// - 空 `Heading` 但有非空子节点 → 聚合子节点文本后入排版；
/// - 空 `Paragraph` 且没有子节点 → **不入排版**。
fn tricky_tree() -> Tree {
    let long = "排版引擎的连续版式把块按顺序填进页面，块高于版心时拆成多个片段。".repeat(30);
    let mut nodes = vec![
        node("doc-0001", "Document", None, ""),              // 0 丢弃
        node("sec-0002", "Section", Some(0), ""),            // 1 丢弃
        node("h-0003", "Heading", Some(1), "第一章 连续性"), // 2 标题
        node("par-0004", "Paragraph", Some(1), &long),       // 3 正文
        node("tbl-0005", "Table", Some(1), "表格内容"),      // 4 丢弃（四类之外）
        node("h-0006", "Heading", Some(1), ""),              // 5 空标题 → 聚合子节点
        node("t-0007", "Text", Some(5), "1.1 极限"),         // 6 也是子节点（自身入排版）
        node("ex-0008", "Exercise", Some(1), "习题一。"),    // 7 正文
        node("par-0009", "Paragraph", Some(1), ""),          // 8 空段落且无子 → 丢弃
        node("fig-0010", "Figure", Some(1), ""),             // 9 丢弃
        node("t-0011", "Text", Some(1), "尾声。"),           // 10 正文
    ];
    nodes[5].text = String::new(); // h-0006 靠聚合子节点（t-0007）拿到文本
    Tree {
        nodes,
        format_version: 3,
    }
}

/// 字体缺失（浅克隆没跑 bootstrap）时跳过：这些等式与字体无关，但排版需要真字体度量。
fn font_bytes() -> Option<Vec<u8>> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    );
    let bytes = std::fs::read(p).ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

#[test]
fn test_layout_tree_equals_layout_blocks_of_paragraphs() {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };
    let engine = Engine;
    let tree = tricky_tree();

    // 两种版式都要相等：连续版式（A4）与演示版式（16:9）
    for setup in [PageSetup::a4_default(), PageSetup::slide_16x9()] {
        let via_tree = engine
            .layout_tree(&tree, &font, &setup)
            .expect("合法 PageSetup 不得报错");
        let via_blocks = layout::layout_blocks(&engine.paragraphs(&tree), &font, &setup);
        assert_eq!(
            via_tree, via_blocks,
            "layout_tree 必须与 layout_blocks(paragraphs) 逐字段相同（{setup:?}）"
        );
        // 门面路径与旧的自由函数路径同源
        assert_eq!(
            via_tree,
            layout::layout(&tree, &font, &setup),
            "layout_tree 必须与 layout::layout 同源"
        );
        // 负控制：结果不是空的（否则"两边都空"也会相等）
        assert!(
            !via_tree.pages.is_empty() && via_tree.glyph_count > 0,
            "排版结果不得为空，否则上面的等式没有信息量"
        );

        // 负控制 2：等式对"少一块"必须敏感。把 Exercise 那一块拿掉（模拟壳里抄漏一条规则），
        // 结果必须立刻不等 —— 否则这条等式就是恒真的假绿。
        let mut wrong = engine.paragraphs(&tree);
        let before = wrong.len();
        wrong.retain(|(kind, text)| !(*kind == BlockKind::Paragraph && text.starts_with("习题")));
        assert_eq!(wrong.len(), before - 1, "负控制必须真的删掉一块");
        assert_ne!(
            layout::layout_blocks(&wrong, &font, &setup),
            via_tree,
            "少一块的结果必须与 layout_tree 不同（等式敏感，不是恒真）"
        );
    }
}

#[test]
fn test_paragraphs_indexed_positions_are_block_ids() {
    let Some(bytes) = font_bytes() else {
        return;
    };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };
    let engine = Engine;
    let tree = tricky_tree();
    let setup = PageSetup::a4_default();

    let indexed = engine.paragraphs_indexed(&tree);
    let plain = engine.paragraphs(&tree);
    assert_eq!(
        indexed.len(),
        plain.len(),
        "两个投影的块数必须一致（同一套过滤）"
    );
    for (k, (i, kind, text)) in indexed.iter().enumerate() {
        assert_eq!(
            (*kind, text.clone()),
            plain[k],
            "第 {k} 块的 (类型, 文本) 在两个投影里必须相同"
        );
        // 节点本身必须是四类之一（否则它不该出现在块序列里）
        assert!(
            matches!(
                tree.nodes[*i].kind.as_str(),
                "Heading" | "Paragraph" | "Exercise" | "Text"
            ),
            "第 {k} 块来自节点 {i}，它的 kind 不在四类之内"
        );
        assert!(
            !text.is_empty(),
            "第 {k} 块文本不得为空（空节点按规则不入排版）"
        );
    }

    // 规则 2：h-0006（节点 5）自身文本为空 → 聚合子节点 t-0007 的文本
    let heading_node = indexed
        .iter()
        .find(|(_, kind, _)| *kind == BlockKind::Heading1)
        .map(|(i, _, _)| *i)
        .expect("至少有一个标题块");
    assert_eq!(heading_node, 2, "第一个标题块来自节点 2（h-0003）");
    let aggregated = indexed
        .iter()
        .find(|(i, _, _)| *i == 5)
        .expect("空标题节点 h-0006 必须靠聚合子节点留在块序列里");
    assert_eq!(
        aggregated.2, "1.1 极限",
        "聚合规则：空节点的直接子节点 text 必须被用上"
    );
    // 规则 3：空段落 par-0009（节点 8）不入排版
    assert!(
        !indexed.iter().any(|(i, _, _)| *i == 8),
        "空且无子节点的段落不得入排版"
    );
    // 规则 1：Table（节点 4）/ Figure（节点 9）/ Section（节点 1）不入排版
    for dropped in [0usize, 1, 4, 9] {
        assert!(
            !indexed.iter().any(|(i, _, _)| *i == dropped),
            "节点 {dropped}（{}）不在四类之内，不得入排版",
            tree.nodes[dropped].kind
        );
    }
    // 负控制：过滤必须真的丢掉东西（11 个节点 → 6 个块）
    assert_eq!(indexed.len(), 6, "这棵树应当只留下 6 个块");
    assert!(
        indexed.len() < tree.nodes.len(),
        "过滤必须真的丢掉节点，否则这条测试测不到东西"
    );

    // 壳要的三段映射：块下标（= indexed 的位置）必须真的出现在 LayoutResult 里
    let res = engine
        .layout_tree(&tree, &font, &setup)
        .expect("合法 PageSetup 不得报错");
    let mut seen: Vec<u32> = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter().map(|b| b.id.0))
        .collect();
    seen.sort_unstable();
    seen.dedup();
    let want: Vec<u32> = (0..indexed.len() as u32).collect();
    assert_eq!(
        seen,
        want,
        "排版结果里的 BlockId 必须正好等于 paragraphs_indexed 的位置下标（0..{}）",
        indexed.len()
    );
}

#[test]
fn test_heading_to_page_mapping_is_stable() {
    // 桌面壳 R2 大纲：「标题 → 页码」。这条测试证明壳**不需要**再抄过滤规则，
    // 只要用 paragraphs_indexed + BlockId 就能把标题映射到页。
    let Some(bytes) = font_bytes() else {
        return;
    };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };
    let engine = Engine;

    // 造一份多页文档：每 20 段插一个标题
    let body = "连续的版式会把块按顺序填进页面，块高于版心时拆成多个片段。".repeat(12);
    let mut nodes = vec![node("doc-0001", "Document", None, "")];
    let mut headings: Vec<(usize, String)> = Vec::new();
    for i in 0..120 {
        if i % 20 == 0 {
            let idx = nodes.len();
            let text = format!("第 {} 章", i / 20 + 1);
            nodes.push(node(&format!("h-{:04}", idx), "Heading", Some(0), &text));
            headings.push((idx, text));
        }
        let idx = nodes.len();
        nodes.push(node(
            &format!("par-{:04}", idx),
            "Paragraph",
            Some(0),
            &body,
        ));
    }
    let tree = Tree {
        nodes,
        format_version: 3,
    };
    let setup = PageSetup::a4_default();

    let res = engine
        .layout_tree(&tree, &font, &setup)
        .expect("合法 PageSetup 不得报错");

    let indexed = engine.paragraphs_indexed(&tree);
    let mut pages: Vec<usize> = Vec::new();
    for (node_idx, text) in &headings {
        let block_idx = indexed
            .iter()
            .position(|(i, _, _)| i == node_idx)
            .unwrap_or_else(|| panic!("标题节点 {node_idx} 必须在块序列里"));
        let page = res
            .pages
            .iter()
            .position(|p| p.blocks.iter().any(|b| b.id.0 == block_idx as u32))
            .unwrap_or_else(|| panic!("块 {block_idx} 必须出现在某一页"));
        let _ = text;
        pages.push(page);
    }
    assert_eq!(pages.len(), headings.len(), "每个标题都要映射到一页");
    assert!(
        pages.windows(2).all(|w| w[0] <= w[1]),
        "标题 → 页码必须单调不减（文档顺序），实得 {pages:?}"
    );
    // 内容断言（不是"页数 > 1"这种阈值）：首尾两个标题必须落在**不同**页，
    // 否则"跳页"这件事根本没被检验
    assert_ne!(
        pages.first().copied(),
        pages.last().copied(),
        "第一个标题与最后一个标题必须不在同一页，实得 {pages:?}"
    );
}

#[test]
fn test_invalid_setup_is_reported_before_layout() {
    // 能力诚实：layout_tree 与 layout_flow 一样，非法 PageSetup 必须报错而不是出空白页
    let Some(bytes) = font_bytes() else {
        return;
    };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };
    let mut setup = PageSetup::a4_default();
    setup.margin = setup.width; // margin*2 >= width
    let err = Engine
        .layout_tree(&tricky_tree(), &font, &setup)
        .expect_err("margin*2 >= width 必须在排版前被拦住");
    assert_eq!(
        err.code.number(),
        2002,
        "非法版心必须报 MT-2002，实得 {err}"
    );
}
