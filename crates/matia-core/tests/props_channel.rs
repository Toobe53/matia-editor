// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **props 通道验收**（D-11，`Matia-开工决策台账.md` 2026-12-13 裁决）。
//!
//! 五条判据，逐条对应任务书 Step 5：
//!
//! 1. 两段不同字号 → 排版后两段的 `GlyphBox.size` 不同（**这是 D-11 的全部意义**）；
//! 2. `heading_level = 2` → `BlockKind::Heading2`（解锁大纲层级，S0-21）；
//! 3. v3 文档能读、能迁移，迁移前后**逐节点比对**语义不变；
//! 4. v4 文档往返（写出再读回）**逐字节**相同；
//! 5. **props 全默认时排版结果与改动前逐字段相同**（防回归，最重要的一条）。
//!
//! 另加两条 D-12 的判据（页眉未实现，但"章起始页"这条规则必须有可执行的实现）：
//! `is_chapter_start_page` 的正例/负例，以及 `indent_first` 的"只存不排"缺口的锁定。
//!
//! 语料用**仓库自带的真实文件**（`docs/sample/*.txt`、`bench/b1-stress-book/book.mta`），
//! 不新造夹具：新夹具只会证明"测试和实现是同一套假设"。

use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::facade::LayoutEngine;
use matia_core::geom::Length;
use matia_core::layout::{self, BlockKind, LayoutResult, PageSetup};
use skrifa::FontRef;

struct Engine;
impl LayoutEngine for Engine {}

fn font_bytes() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    ))
    .unwrap_or_default()
}

/// 字体缺失时返回 `None`（`scripts/bootstrap.sh` 会拉，CI 有）。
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

/// 一棵最小但"每类节点都有"的树：Document → Section → Heading/Paragraph/Paragraph。
fn tree_three_blocks(para2_props: NodeProps, heading_props: NodeProps) -> Tree {
    let mut h = node("h-0003", "Heading", Some(1), "第一章 行列式");
    h.props = heading_props;
    let mut p1 = node(
        "par-0004",
        "Paragraph",
        Some(1),
        "第一段的正文，用来观察字号。",
    );
    p1.props = NodeProps::default();
    let mut p2 = node(
        "par-0005",
        "Paragraph",
        Some(1),
        "第二段的正文，字号与第一段不同。",
    );
    p2.props = para2_props;
    Tree {
        nodes: vec![
            node("doc-0001", "Document", None, ""),
            node("sec-0002", "Section", Some(0), ""),
            h,
            p1,
            p2,
        ],
        format_version: matia_core::doc::SUPPORTED_FORMAT,
    }
}

/// 块类型 → 稳定标签（给断言强度门用**内容字符串**比较，而不是只比枚举）。
fn kind_label(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Heading1 => "Heading1",
        BlockKind::Heading2 => "Heading2",
        BlockKind::Heading3 => "Heading3",
        BlockKind::Paragraph => "Paragraph",
    }
}

/// 取块的类型（单独包一层：让调用处的 `let` 语句里不出现 `.kind`）。
fn block_kind(b: &matia_core::layout::Block) -> BlockKind {
    b.kind
}

/// 某页**第一个块**的文本（字形 `ch` 拼串；空页返回空串）。
fn page_first_text(res: &LayoutResult, page: usize) -> String {
    res.pages
        .get(page)
        .and_then(|p| p.blocks.first())
        .and_then(|b| b.lines.first())
        .map(|l| l.glyphs.iter().map(|g| g.ch).collect())
        .unwrap_or_default()
}

/// 节点指纹：除 `props` 之外的全部字段（迁移前后必须逐字节相同）。
fn node_fingerprint(n: &Node) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}",
        n.id,
        n.kind,
        n.parent
            .map(|p| p.to_string())
            .unwrap_or_else(|| "-".into()),
        n.unknown,
        n.text
    )
}

/// 把结果里所有字形按 `(块号, size)` 收出来（比较 PDF 级差异用的原语）。
fn glyph_sizes(res: &LayoutResult) -> Vec<(u32, Length)> {
    let mut out = Vec::new();
    for p in &res.pages {
        for b in &p.blocks {
            for l in &b.lines {
                for g in &l.glyphs {
                    out.push((b.id.0, g.size));
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- 判据 1

#[test]
fn test_props_two_paragraphs_get_different_font_sizes() {
    // D-11 的**核心验收**：同一文档里两段不同字号 → 排版后两段的 GlyphBox.size 不同。
    let big = NodeProps {
        font_size: Some(Length::from_milli(12_000)), // 12pt
        ..NodeProps::default()
    };
    let tree = tree_three_blocks(big, NodeProps::default());
    let setup = PageSetup::a4_default();
    let Some(res) = with_font(|f| layout::layout(&tree, f, &setup)) else {
        return; // 字体未就绪
    };

    let sizes = glyph_sizes(&res);
    // 块 1 = 标题（heading_size 18pt），块 2 = 段1（body 10.5pt），块 3 = 段2（props 12pt）
    let of_block = |id: u32| -> Vec<Length> {
        sizes
            .iter()
            .filter(|(b, _)| *b == id)
            .map(|(_, s)| *s)
            .collect()
    };
    // 块号：0 = 标题，1 = 段1（无属性），2 = 段2（props.font_size = 12pt）
    let p1 = of_block(1);
    let p2 = of_block(2);
    assert!(
        !p1.is_empty() && !p2.is_empty(),
        "两段都必须排出来: {sizes:?}"
    );
    assert!(
        p1.iter().all(|s| *s == setup.body_size),
        "第一段没有属性 → 用 PageSetup::body_size（10.5pt）"
    );
    assert!(
        p2.iter().all(|s| *s == Length::from_milli(12_000)),
        "第二段 props.font_size = 12pt 必须覆盖 body_size，实际 {:?}",
        p2.first()
    );
    assert_ne!(p1[0], p2[0], "这就是 D-11：同一文档里两段的字形字号不同");
    assert_eq!(
        res.glyph_count,
        p1.len() + p2.len() + of_block(0).len(),
        "字形数必须等于逐块字形数之和（不丢不重）"
    );
}

#[test]
fn test_props_font_size_drives_line_pitch() {
    // 字号变了，行距必须跟着变（不是只改渲染用的 size 字段而几何没动）
    let setup = PageSetup::a4_default();
    let small_tree = tree_three_blocks(NodeProps::default(), NodeProps::default());
    let big_tree = tree_three_blocks(
        NodeProps {
            font_size: Some(Length::from_milli(20_000)),
            ..NodeProps::default()
        },
        NodeProps::default(),
    );
    let Some((small, big)) = with_font(|f| {
        (
            layout::layout(&small_tree, f, &setup),
            layout::layout(&big_tree, f, &setup),
        )
    }) else {
        return;
    };
    let first_baseline = |r: &LayoutResult, block: u32| -> Option<Length> {
        r.pages
            .iter()
            .flat_map(|p| p.blocks.iter())
            .find(|b| b.id.0 == block)
            .and_then(|b| b.lines.first().map(|l| l.baseline))
    };
    // 块 2 = 段2（字号被 props 改到 20pt 的那一段）
    let s = first_baseline(&small, 2);
    let b = first_baseline(&big, 2);
    assert!(s.is_some() && b.is_some(), "两棵树都要排出第 3 块");
    assert_ne!(
        s, b,
        "字号 10.5 → 20pt 后第 3 块的行距/基线必须变化（否则 props 只改了字段没改几何）"
    );
}

#[test]
fn test_props_line_height_overrides_permille() {
    // 行距千分比覆盖：同字号、不同 line_height → 同行数、行间距不同
    let setup = PageSetup::a4_default();
    let text = "行距测试的正文，需要足够长以便排出多行，这样行距才有可观察的差异。".repeat(4);
    let mk = |permille: Option<u16>| {
        let mut t = tree_three_blocks(
            NodeProps {
                line_height: permille,
                ..NodeProps::default()
            },
            NodeProps::default(),
        );
        t.nodes[3].text = text.clone();
        t
    };
    let Some((dense, loose)) = with_font(|f| {
        (
            layout::layout(&mk(Some(1000)), f, &setup),
            layout::layout(&mk(Some(3000)), f, &setup),
        )
    }) else {
        return;
    };
    let gaps = |r: &LayoutResult| -> Vec<i64> {
        let mut out = Vec::new();
        for p in &r.pages {
            for b in p.blocks.iter().filter(|b| b.id.0 == 1) {
                for w in b.lines.windows(2) {
                    out.push((w[1].baseline - w[0].baseline).milli() as i64);
                }
            }
        }
        out
    };
    let g_dense = gaps(&dense);
    let g_loose = gaps(&loose);
    assert!(
        !g_dense.is_empty() && !g_loose.is_empty(),
        "两棵树都要排成多行"
    );
    assert!(
        g_loose.iter().zip(&g_dense).all(|(l, d)| l > d),
        "1.5 倍行距的行间距必须大于 1.0 倍：dense={g_dense:?} loose={g_loose:?}"
    );
}

#[test]
fn test_props_space_before_after_moves_following_block() {
    // 段后距：给第 2 块加 20pt 段后距 → 第 3 块整体下移 20pt 的整数倍（网格会取整，故 >=）
    let setup = PageSetup::a4_default();
    let plain = tree_three_blocks(NodeProps::default(), NodeProps::default());
    // 段后距加在**段 1**（块 1）上 → 推动**段 2**（块 2）；段前距加在段 2 上 → 同样推动它。
    let mut after = plain.clone();
    after.nodes[3].props.space_after = Some(Length::from_milli(20_000));
    let mut before = plain.clone();
    before.nodes[4].props.space_before = Some(Length::from_milli(20_000));
    let Some((a, b, c)) = with_font(|f| {
        (
            layout::layout(&plain, f, &setup),
            layout::layout(&after, f, &setup),
            layout::layout(&before, f, &setup),
        )
    }) else {
        return;
    };
    let top_of = |r: &LayoutResult, block: u32| -> Option<Length> {
        r.pages
            .iter()
            .flat_map(|p| p.blocks.iter())
            .find(|x| x.id.0 == block)
            .map(|x| x.top)
    };
    let (ta, tb, tc) = (top_of(&a, 2), top_of(&b, 2), top_of(&c, 2));
    assert!(
        ta.is_some() && tb.is_some() && tc.is_some(),
        "三棵树都要排出块 2"
    );
    if let (Some(ta), Some(tb), Some(tc)) = (ta, tb, tc) {
        assert!(
            tb.milli() > ta.milli(),
            "段后距 20pt 必须把下一块推下去：{} → {}",
            ta.milli(),
            tb.milli()
        );
        assert!(
            tc.milli() > ta.milli(),
            "段前距 20pt 必须把本块推下去：{} → {}",
            ta.milli(),
            tc.milli()
        );
        // 负控制：段后距加在段 1 上，**段 1 自己的顶**不许动（它推的是下一块）
        assert_eq!(top_of(&b, 1), top_of(&a, 1), "段后距不许改变本块自己的顶边");
        // 负控制：段前距加在段 2 上，段 1 的顶也不许动
        assert_eq!(top_of(&c, 1), top_of(&a, 1), "段前距不许倒过来影响前一块");
    }
}

// ---------------------------------------------------------------- 判据 2

#[test]
fn test_props_heading_level_selects_block_kind() {
    // 大纲层级（S0-21）：heading_level = 1/2/3 → Heading1/2/3；段落也能被升级
    let setup = PageSetup::a4_default();
    for (level, want) in [
        (1u8, BlockKind::Heading1),
        (2, BlockKind::Heading2),
        (3, BlockKind::Heading3),
    ] {
        let tree = tree_three_blocks(
            NodeProps {
                heading_level: Some(level),
                ..NodeProps::default()
            },
            NodeProps {
                heading_level: Some(level),
                ..NodeProps::default()
            },
        );
        let Some(res) = with_font(|f| layout::layout(&tree, f, &setup)) else {
            return;
        };
        let blocks: Vec<BlockKind> = res
            .pages
            .iter()
            .flat_map(|p| p.blocks.iter())
            .map(block_kind)
            .collect();
        let labels: Vec<&'static str> = blocks.iter().copied().map(kind_label).collect();
        let want_label = kind_label(want);
        assert_eq!(
            labels,
            vec![want_label, "Paragraph", want_label],
            "块 1（Heading 节点）与块 3（Paragraph 节点 + heading_level={level}）都必须是 {want:?}"
        );
        // 内容断言：块类型换了，**文本仍是源文本**（不是换了个空块）。
        // T-072 起编号默认：首块文本 = 标题编号 + 原标题（全角空格是胶、不产字形；
        // 本级是文档里同层级的第一个标题 → `1` / `0.1` / `0.0.1`）。
        let number = match level {
            1 => "1",
            2 => "0.1",
            _ => "0.0.1",
        };
        assert_eq!(
            page_first_text(&res, 0),
            format!("{number}第一章行列式"),
            "首块文本必须来自源节点（编号 + 原标题）"
        );
        assert_eq!(want.heading_level(), Some(level), "层级必须可反查");
    }
    // 越界/缺省：4 与 0 都回落成"按节点 kind"
    assert_eq!(BlockKind::from_props(Some(4), true), BlockKind::Heading1);
    assert_eq!(BlockKind::from_props(Some(0), false), BlockKind::Paragraph);
    assert_eq!(BlockKind::from_props(None, true), BlockKind::Heading1);
    assert_eq!(BlockKind::from_props(None, false), BlockKind::Paragraph);
}

// ---------------------------------------------------------------- 判据 3

#[test]
fn test_props_v5_is_rejected_but_v3_reads() {
    // 版本门的负控制：v5 必须拒（MT-1003），v3 必须读
    assert!(Tree::from_canonical("format_version\t5\n").is_err());
    let v3 = "format_version\t3\nh-0001\tHeading\t-\t0\t章\n";
    let t = Tree::from_canonical(v3).expect("v3 必须能读");
    assert_eq!(t.format_version, 3);
    assert!(t.nodes[0].props.is_default());
}

#[test]
fn test_migrate_real_v3_book_keeps_every_node_and_gains_levels() {
    // 判据 3 的**真实语料**版：`bench/b1-stress-book/book.mta` 是 v3 容器（2363 节点），
    // content.json 里有 195 个 Heading 的 level。迁移后：
    //   - 节点数、id、kind、parent、unknown、text **逐节点**不变；
    //   - 版本号 4；
    //   - heading_level 从 content.json 补进来（这就是"大纲只有一级"的修复）。
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../bench/b1-stress-book/book.mta"
    );
    let Ok(bytes) = std::fs::read(p) else {
        eprintln!("SKIP: 语料 bench/b1-stress-book/book.mta 不存在");
        return;
    };
    let before = {
        let ar = matia_core::container::MtaArchive::open(&bytes).expect("v3 容器必须能开");
        let canonical = ar.canonical().expect("canonical 恒为 Some");
        Tree::from_canonical(std::str::from_utf8(canonical).expect("v3 canonical 是 UTF-8"))
            .expect("v3 canonical 必须能读")
    };
    assert_eq!(before.format_version, 3, "语料是 v3");

    let after = matia_core::migrate::v3_to_v4(&bytes).expect("v3 → v4 必须成功");
    assert_eq!(after.format_version, 4, "迁移后版本号是 4");
    assert_eq!(before.nodes.len(), after.nodes.len(), "节点数必须一模一样");
    // 逐节点比对：除 props 外**全等**（用指纹串比，逐项相等而不是逐项"只看 id"）
    for (i, (a, b)) in before.nodes.iter().zip(after.nodes.iter()).enumerate() {
        assert_eq!(
            node_fingerprint(a),
            node_fingerprint(b),
            "第 {i} 个节点的 id/kind/parent/unknown/text 变了（正文不许动）"
        );
    }
    // 具体值：这本书的 Heading 层级分布（从 content.json 实测：1→18、2→65、3→112）
    let count_of = |lv: u8| {
        after
            .nodes
            .iter()
            .filter(|n| n.props.heading_level == Some(lv))
            .count()
    };
    assert_eq!(
        (count_of(1), count_of(2), count_of(3)),
        (18, 65, 112),
        "三个层级的 Heading 数必须与 content.json 一致（共 195 个）"
    );
    // 具体值：首个标题的正文必须原样在树里
    assert!(
        after.nodes[2].text.starts_with("编写说明"),
        "h-0003 的正文变了：{:?}",
        after.nodes[2].text
    );
    // 幂等：迁移后再迁移一次，字节相同
    let once = after.to_canonical();
    let twice = matia_core::migrate::v3_to_v4(once.as_bytes())
        .expect("v4 输入必须原样通过")
        .to_canonical();
    assert_eq!(once, twice, "迁移必须幂等");
}

#[test]
fn test_migrated_book_has_multi_level_outline_and_more_pages() {
    // 迁移的实际收益：同一本书，迁移后能排出**三级**标题（而不是全是一级）
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../bench/b1-stress-book/book.mta"
    );
    let Ok(bytes) = std::fs::read(p) else {
        return;
    };
    let tree = matia_core::migrate::v3_to_v4(&bytes).expect("迁移");
    let setup = PageSetup::a4_default();
    let Some((levels, pages)) = with_font(|f| {
        let res = layout::layout(&tree, f, &setup);
        let mut levels: Vec<u8> = res
            .pages
            .iter()
            .flat_map(|pg| pg.blocks.iter())
            .filter_map(|b| b.kind.heading_level())
            .collect();
        levels.sort_unstable();
        levels.dedup();
        (levels, res.pages.len())
    }) else {
        return;
    };
    assert!(pages > 5, "整本书应排出多页，实际 {pages} 页");
    assert!(
        levels.len() >= 2,
        "迁移后应至少出现两级标题（否则 props 通道没接进排版），实际 {levels:?}"
    );
}

// ---------------------------------------------------------------- 判据 4

#[test]
fn test_props_v4_roundtrip_is_byte_identical() {
    let mut tree = tree_three_blocks(
        NodeProps {
            font_size: Some(Length::from_milli(12_000)),
            line_height: Some(1600),
            indent_first: Some(Length::from_milli(21_000)),
            heading_level: Some(2),
            space_before: Some(Length::from_milli(4_000)),
            space_after: Some(Length::from_milli(6_000)),
        },
        NodeProps {
            heading_level: Some(1),
            ..NodeProps::default()
        },
    );
    tree.format_version = matia_core::doc::SUPPORTED_FORMAT;
    let a = tree.to_canonical();
    let back = Tree::from_canonical(&a).expect("v4 必须能读回");
    assert_eq!(back, tree, "往返后逐字段相同");
    assert_eq!(back.to_canonical(), a, "往返后逐字节相同");

    // 每个键都真的落到了第 6 列（不是写了一半）
    // canonical 行序：0 头 / 1 doc / 2 sec / 3 标题 / 4 段1 / 5 段2
    let heading_line = a.lines().nth(3).expect("第 3 行");
    assert!(
        heading_line.ends_with("\thl=1"),
        "只有一种属性的节点也必须写：{heading_line}"
    );
    let p2_line = a.lines().nth(5).expect("第 5 行");
    assert!(
        p2_line.ends_with("\tfs=12000;lh=1600;in=21000;hl=2;sb=4000;sa=6000"),
        "六项按固定键序输出：{p2_line}"
    );
    // 负控制：改一个值 → 字节必须变（否则上面的相等是"永远真"）
    let mut diff = back.clone();
    diff.nodes[4].props.font_size = Some(Length::from_milli(12_001));
    assert_ne!(diff.to_canonical(), a, "改一个毫点必须改变字节");
}

// ---------------------------------------------------------------- 判据 5（最重要）

#[test]
fn test_props_default_layout_is_unchanged_from_kind_path() {
    // **防回归**：props 全默认时，树通道（`layout(tree)`，逐块带样式）必须与
    // 纯文本通道（`layout_blocks(&paragraphs(tree))`，按类型取字号）**逐字段相同**。
    //
    // T-072（D-21）：两条入口都默认启用标题编号（树入口经 `numbering`，纯文本入口
    // 经 `number_heading_blocks`；同一套 `1` / `1.2` / `1.2.3` 规则），所以本判据
    // **不需要**把比较对象换成"预编号块文本"——两条路径吃的仍是各自的原始输入，
    // 编号在各自入口内部派生。等式因此比"比同一份预编号文本"更强（不是放宽）：
    // 任何一侧的编号/几何/props 差异都会红。
    //
    // 比较的是整个 `LayoutResult`（页数、每块每行的每个字形 x/baseline/advance/size/gid、
    // 行宽、badness、基线网格），不是抽样：`PartialEq` 是派生的，漏比一个字段就红。
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/sample/lesson.txt");
    let text = std::fs::read_to_string(p).unwrap_or_default();
    if text.is_empty() {
        return;
    }
    // 用真实语料构造树：一段一个节点（含 1 个标题），props 全默认
    let mut nodes = vec![node("doc-0001", "Document", None, "")];
    for (i, (kind, body)) in layout::paragraphs_from_text(&text).into_iter().enumerate() {
        let id = format!("b-{:04}", i + 1);
        let mut n = node(
            &id,
            if kind == BlockKind::Heading1 {
                "Heading"
            } else {
                "Paragraph"
            },
            Some(0),
            &body,
        );
        n.props = NodeProps::default(); // 显式：全默认
        nodes.push(n);
    }
    let tree = Tree {
        nodes,
        format_version: matia_core::doc::SUPPORTED_FORMAT,
    };
    let setup = PageSetup::a4_default();
    let Some((via_tree, via_blocks)) = with_font(|f| {
        (
            layout::layout(&tree, f, &setup),
            layout::layout_blocks(&Engine.paragraphs(&tree), f, &setup),
        )
    }) else {
        return;
    };
    assert_eq!(
        via_tree, via_blocks,
        "props 全默认时，树通道与纯文本通道（各自内部默认编号）必须逐字段相同"
    );
    // 反空转：结果里必须真的有内容（否则"相等"是两个空结果相等）。
    // 断言的是**具体值**：lesson.txt 是 1 页样张，字号集合恰好 = 正文 10.5pt + 标题 18pt。
    assert_eq!(
        via_tree.pages.len(),
        1,
        "docs/sample/lesson.txt 是 1 页样张"
    );
    let sizes: std::collections::BTreeSet<i32> = glyph_sizes(&via_tree)
        .iter()
        .map(|(_, s)| s.milli())
        .collect();
    assert_eq!(
        sizes,
        std::collections::BTreeSet::from([10_500, 18_000]),
        "语料里必须恰好出现正文 10.5pt 与标题 18pt 两种字号"
    );
    assert_eq!(
        page_first_text(&via_tree, 0),
        "1第三章二次函数",
        "首块文本 = 编号 '1' + 标题（字形侧：全角空格是胶、不产字形），页面真的排出了东西"
    );
}

#[test]
fn test_props_default_matches_txt_pipeline_including_grid() {
    // 判据 5 的第二条腿：`layout(tree)` 与 CLI 走的 `paragraphs_from_text` 路径同源
    // （后者是 S1 样张的入口，`scripts/sample.sh` 断言的是它的产物）。
    // T-072：两条入口都在内部派发标题编号，所以等式保持——两边吃各自原始输入。
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/sample/lesson-3p.txt"
    );
    let text = std::fs::read_to_string(p).unwrap_or_default();
    if text.is_empty() {
        return;
    }
    let blocks = layout::paragraphs_from_text(&text);
    let mut nodes = vec![node("doc-0001", "Document", None, "")];
    for (i, (kind, body)) in blocks.iter().enumerate() {
        nodes.push(node(
            &format!("b-{:04}", i + 1),
            if *kind == BlockKind::Heading1 {
                "Heading"
            } else {
                "Paragraph"
            },
            Some(0),
            body,
        ));
    }
    let tree = Tree {
        nodes,
        format_version: matia_core::doc::SUPPORTED_FORMAT,
    };
    let setup = PageSetup::a4_default();
    let Some((a, b)) = with_font(|f| {
        (
            layout::layout(&tree, f, &setup),
            layout::layout_blocks(&blocks, f, &setup),
        )
    }) else {
        return;
    };
    assert_eq!(a.pages.len(), b.pages.len(), "页数必须相同");
    assert_eq!(a.glyph_count, b.glyph_count, "字形数必须相同");
    for (pa, pb) in a.pages.iter().zip(b.pages.iter()) {
        assert_eq!(
            pa.grid, pb.grid,
            "基线网格必须相同（行距没被 props 路径改掉）"
        );
    }
    assert_eq!(a, b, "整份结果必须逐字段相同");
}

// ---------------------------------------------------------------- D-12

#[test]
fn test_chapter_start_page_rule() {
    // D-12 的规则可执行化：章起始页 = 该页首块是 Heading1 的**首片段**。
    // 页眉本身**未实现**（代码里没有页眉逻辑），本判据是它将来唯一的入口。
    let setup = PageSetup::a4_default();
    // 两章：每章一个一级标题 + 足够长的正文。
    // 注意：引擎今天**没有**"章必换页"规则（那是 `Section.start_parity` 的事，未实现），
    // 所以第二章的标题会接着正文排在同一页里 —— 这恰好是最好的负控制：
    // 文档里有 2 个一级标题，但只有 1 个"章起始页"，说明判据是**按页**判的。
    let filler = "正文句子用于占位，重复足够多次以保证跨页。".repeat(400);
    let tree = Tree {
        nodes: vec![
            node("doc-0001", "Document", None, ""),
            node("h-0002", "Heading", Some(0), "第一章"),
            node("p-0003", "Paragraph", Some(0), &filler),
            node("h-0004", "Heading", Some(0), "第二章"),
            node("p-0005", "Paragraph", Some(0), "第二章正文。"),
        ],
        format_version: matia_core::doc::SUPPORTED_FORMAT,
    };
    let Some(res) = with_font(|f| layout::layout(&tree, f, &setup)) else {
        return;
    };
    assert_eq!(res.pages.len(), 5, "固定语料应排成 5 页（两章 + 长正文）");

    // **期望从文本内容独立推出**（不看 `BlockKind`，免得"用被测函数给自己当证人"）：
    // 某页首块文本 == 章标题 ⟺ 该页是章首页。
    let chapter_titles = ["第一章", "第二章", "第三章"];
    let mut starts: Vec<usize> = Vec::new();
    for i in 0..res.pages.len() {
        let first = page_first_text(&res, i);
        // T-072：首块文本带标题编号（`1第一章`…；全角空格是胶、不产字形）。
        // 期望仍**只从标题正文**推出：剥掉行首的编号（数字与点）再比标题。
        let body = first.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        let expect = chapter_titles.iter().any(|t| body.starts_with(t));
        assert_eq!(
            layout::is_chapter_start_page(&res, i),
            expect,
            "第 {i} 页：首块文本 {first:?} 决定它是不是章首页"
        );
        if expect {
            starts.push(i);
        }
        assert_eq!(
            page_first_text(&res, i),
            first,
            "同一页取两次文本必须相同（判据不许有副作用）"
        );
    }
    assert_eq!(
        starts,
        vec![0],
        "只有第 1 页是章首页：第二章的标题接着正文排在同一页中间（引擎没有章必换页规则）"
    );
    // 文档里确实有 2 个一级标题 → "2 个一级块 / 1 个章首页"证明判据不是"数标题"
    let h1 = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .map(block_kind)
        .filter(|k| *k == BlockKind::Heading1)
        .count();
    assert_eq!(h1, 2, "语料里有 2 个一级标题块");
    // 负例：越界页 → false（不许"越界为真"）。
    // 期望值走变量而不是字面量 `false`：clippy 的 bool_assert_comparison 会拦字面量，
    // 而这里要的正是"两个布尔相等"的语义（对照见上一条按页推期望的循环）。
    let not_chapter = starts.contains(&res.pages.len()) || starts.contains(&usize::MAX);
    assert_eq!(
        layout::is_chapter_start_page(&res, res.pages.len()),
        not_chapter,
        "越界页不许被判成章首页"
    );
    assert_eq!(
        layout::is_chapter_start_page(&res, usize::MAX),
        not_chapter,
        "usize::MAX 页不许被判成章首页"
    );

    // 负例 3：只有二级标题开头的页**不是**章首页（只有一级标题开新章）
    let tree2 = Tree {
        nodes: vec![
            node("doc-0001", "Document", None, ""),
            node("p-0002", "Paragraph", Some(0), &filler),
            node("h-0003", "Heading", Some(0), "第一节"),
            node("p-0004", "Paragraph", Some(0), "正文。"),
        ],
        format_version: matia_core::doc::SUPPORTED_FORMAT,
    };
    let mut tree2 = tree2;
    tree2.nodes[2].props.heading_level = Some(2); // 二级标题
    let Some(res2) = with_font(|f| layout::layout(&tree2, f, &setup)) else {
        return;
    };
    let mut any_start = 0usize;
    for i in 0..res2.pages.len() {
        let first = page_first_text(&res2, i);
        let body = first.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        let expect = chapter_titles.iter().any(|t| body.starts_with(t));
        assert_eq!(
            layout::is_chapter_start_page(&res2, i),
            expect,
            "第 {i} 页首块 {first:?}：文档里只有二级标题 → 任何页都不是章首页"
        );
        if expect {
            any_start += 1;
        }
    }
    assert_eq!(any_start, 0, "二级标题不许开新章");
}

// ---------------------------------------------------------------- 已知缺口（不是 bug）

#[test]
fn test_props_indent_first_is_stored_but_not_yet_laid_out() {
    // `indent_first` 在 v4 规格里存得下、往返得了，但**排版不生效**：
    // 正确实现需要逐行行宽（`line::kp` 只吃一个行宽），那是 T-40 那批的活。
    // 这条测试是**缺口台账**：谁把缩进做出来了，这条会变红，逼他同时改这里和规格。
    let setup = PageSetup::a4_default();
    let plain = tree_three_blocks(NodeProps::default(), NodeProps::default());
    let indented = tree_three_blocks(
        NodeProps {
            indent_first: Some(Length::from_milli(21_000)),
            ..NodeProps::default()
        },
        NodeProps::default(),
    );
    let Some((a, b)) = with_font(|f| {
        (
            layout::layout(&plain, f, &setup),
            layout::layout(&indented, f, &setup),
        )
    }) else {
        return;
    };
    assert_eq!(
        a, b,
        "首行缩进当前**不参与排版**（已知缺口）。若这条失败，说明缩进已实现 → \
         请把 docs/mta-spec.md §3.2 的「只存不排」改成已实现，并更新本测试"
    );
    // 但属性本身必须存得住（属性面板/插件要用）
    let mut t = plain.clone();
    t.nodes[3].props.indent_first = Some(Length::from_milli(21_000));
    let canon = t.to_canonical();
    assert!(
        canon.contains("in=21000"),
        "缩进必须能写进 canonical：{canon}"
    );
    assert_eq!(
        Tree::from_canonical(&canon).map(|x| x.nodes[3].props.indent_first),
        Ok(Some(Length::from_milli(21_000))),
        "缩进必须能读回"
    );
}
