// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **自动编号 + 交叉引用验收**（T-071 / TD-18 收口）。
//!
//! 规格：`docs/dev/numbering-crossref-spec.md`。三条台账判据（名字被
//! `tools/known-missing.txt` 与 `docs/verify/verify.verify.md` 钉着）：
//!
//! 1. [`test_numbering_is_contiguous_per_chapter`]：标题编号 `1` / `1.1` / `2` / `2.1`；
//!    图/表按章编号（`图 1-1` / `图 1-2` / `表 1-1` / `表 2-1`）；章前对象章号 `0`；
//!    题注 9 pt；编号**不回写 `Tree`**（`to_canonical()` 前后逐字节相同）。
//! 2. [`test_crossref_has_no_dangling_targets`]：所有引用解析成功、标签内容等式、
//!    诊断为空；负控制注入悬空目标 → 诊断非空且**原文保留**；重复 id → 记诊断。
//! 3. [`test_crossref_text_tracks_renumbering`]：两章顺序对调（只改节点顺序、不改
//!    text/id）→ 标题编号与引用标签同步变化（重排前/后各做内容等式）。
//!
//! 另加两条防回归判据：
//! - [`test_numbering_does_not_affect_documents_without_numbers`]：无编号对象文档在
//!   编号入口与旧入口下**逐字段相同**（旧入口 `layout()` 零行为变化）；
//! - [`test_numbered_toc_entries_match_heading_numbers`]：有 TOC 时，条目文本 =
//!   `编号 + 全角空格 + 标题`（与标题块一致）。
//!
//! # 为什么用编号入口而不是 `layout()`
//!
//! 编号是**派生量**且只在 T-071 的新入口生效：[`matia_core::layout::layout_numbered`] /
//! [`matia_core::layout::layout_with_diagnostics`]。`layout()` 保持零行为变化——这不是
//! 遗漏，是 R2 判据 5（`tests/props_channel.rs`：`layout(tree) == layout_blocks(...)`）
//! 与样张三形态 sha 的硬约束；详见 T-071 报告"偏离规格"一节。

use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::facade::LayoutEngine;
use matia_core::geom::Length;
use matia_core::layout::{
    self, numbered_paragraphs, numbering, Block, BlockKind, LayoutDiagnostic, LayoutResult, Line,
    PageItem, PageSetup,
};
use skrifa::FontRef;

/// 门面投影（`LayoutEngine::paragraphs`）用于"无编号对象文档 == 旧投影"的对照。
struct Engine;
impl LayoutEngine for Engine {}

// ───────────────────────────────────────────────────────────── 基础设施

fn font_bytes() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    ))
    .unwrap_or_default()
}

/// 字体缺失时返回 `None`（与既有集成测试同约定：CI 有字体，本地缺字体则跳过）。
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

/// 段落的行内成分：普通文本 / 交叉引用（`CrossRef` 的 `text` = 目标 id）。
enum Inline<'a> {
    Text(&'a str),
    Ref(&'a str),
}

/// 文档构造器：`Document(0) > Section(1) > ...`，块级节点都挂在 Section 下。
struct Doc {
    nodes: Vec<Node>,
}

impl Doc {
    fn new() -> Self {
        Self {
            nodes: vec![
                node("doc-0001", "Document", None, ""),
                node("sec-0002", "Section", Some(0), ""),
            ],
        }
    }

    fn add(&mut self, id: &str, kind: &str, parent: usize, text: &str) -> usize {
        let index = self.nodes.len();
        self.nodes.push(node(id, kind, Some(parent), text));
        index
    }

    /// 块级节点（Section 的直接子节点）。
    fn block(&mut self, id: &str, kind: &str, text: &str) -> usize {
        self.add(id, kind, 1, text)
    }

    /// 标题节点：`Heading` + `props.heading_level`（D-11 的选择器；1/2/3 → 三级标题块）。
    fn heading(&mut self, id: &str, text: &str, level: u8) -> usize {
        let index = self.block(id, "Heading", text);
        if let Some(node) = self.nodes.get_mut(index) {
            node.props.heading_level = Some(level);
        }
        index
    }

    /// 段落的行内子节点（`Paragraph` 自身 text 为空，文本/引用按 `parts` 顺序聚合）。
    fn paragraph(&mut self, id: &str, parts: &[Inline<'_>]) -> usize {
        let index = self.block(id, "Paragraph", "");
        for (k, part) in parts.iter().enumerate() {
            let child_id = format!("{id}-part-{k}");
            match part {
                Inline::Text(text) => {
                    self.add(&child_id, "Span", index, text);
                }
                Inline::Ref(target) => {
                    self.add(&child_id, "CrossRef", index, target);
                }
            }
        }
        index
    }

    /// 一张最小表（1 行 2 单元格；T-015 v1 的形状：Table > TableRow > TableCell）。
    fn table(&mut self, id: &str, cells: [&str; 2]) -> usize {
        let table = self.block(id, "Table", "");
        let row = self.add(&format!("{id}-row"), "TableRow", table, "");
        for (k, text) in cells.iter().enumerate() {
            self.add(&format!("{id}-cell-{k}"), "TableCell", row, text);
        }
        table
    }

    fn tree(self) -> Tree {
        Tree {
            nodes: self.nodes,
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        }
    }
}

// ───────────────────────────────────────────────────────────── 布局产物读取

/// 一行的可见字形文本（空格/全角空格是**胶**，不产字形，所以这里不会出现它们）。
fn line_text(line: &Line) -> String {
    line.glyphs.iter().map(|glyph| glyph.ch).collect()
}

/// 某块的跨片段行（按片段号排序）。
fn block_lines(res: &LayoutResult, id: u32) -> Vec<&Line> {
    let mut blocks: Vec<&Block> = res
        .pages
        .iter()
        .flat_map(|page| page.blocks.iter())
        .filter(|block| block.id.0 == id)
        .collect();
    blocks.sort_by_key(|block| block.fragment);
    blocks
        .into_iter()
        .flat_map(|block| block.lines.iter())
        .collect()
}

/// 某块的字形文本（多行直接拼接；本测试夹具的块都短到不会换行/跨页）。
fn block_text(res: &LayoutResult, id: u32) -> String {
    block_lines(res, id)
        .into_iter()
        .map(line_text)
        .collect::<Vec<_>>()
        .join("")
}

/// 文本块 id：编号入口的文本块 id == `numbered_paragraphs` 的位置下标。
fn text_block_id(paragraphs: &[(usize, BlockKind, String)], node_index: usize) -> u32 {
    paragraphs
        .iter()
        .position(|(index, _, _)| *index == node_index)
        .expect("该节点必须产出文本块") as u32
}

/// 某节点的编号标签（`numbering.labels[node]` 的 `Option<&str>` 投影）。
fn label(num: &matia_core::layout::Numbering, node_index: usize) -> Option<&str> {
    num.labels
        .get(node_index)
        .and_then(|label| label.as_deref())
}

/// 某 `CrossRef` 节点的解析标签。
fn reference(num: &matia_core::layout::Numbering, node_index: usize) -> Option<&str> {
    num.references
        .get(node_index)
        .and_then(|label| label.as_deref())
}

/// `CrossRef` 子节点的节点下标：父节点是 `parent`、`kind == "CrossRef"` 按文档顺序。
fn crossref_indices(tree: &Tree, parent: usize) -> Vec<usize> {
    tree.nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.parent == Some(parent) && node.kind == "CrossRef")
        .map(|(index, _)| index)
        .collect()
}

// ───────────────────────────────────────────────────────────── 判据 1

/// 两章夹具（每章：一级标题 + 二级标题 + 图 + 表；第一章两张图）+ 章前图。
///
/// 文档顺序（编号按它算）：
/// `图(章前) 图题 | H1 第一章 H2 第一节 图1 图题1 图2 图题2 表题1 表1 引用段 |
///  H1 第二章 H2 第一节 表题2 表2`
struct Fixture {
    tree: Tree,
    h1a: usize,
    h2a: usize,
    fig_pre: usize,
    cap_pre: usize,
    fig1: usize,
    cap1: usize,
    fig2: usize,
    cap2: usize,
    tbl1: usize,
    tcap1: usize,
    h1b: usize,
    h2b: usize,
    tbl2: usize,
    tcap2: usize,
    ref_para: usize,
}

fn fixture() -> Fixture {
    let mut doc = Doc::new();
    let fig_pre = doc.block("fig-0003", "Figure", "");
    let cap_pre = doc.block("figcap-0004", "FigureCaption", "章前图说明");
    let h1a = doc.heading("h-0005", "第一章", 1);
    let h2a = doc.heading("h-0006", "第一节", 2);
    let fig1 = doc.block("fig-0007", "Figure", "");
    let cap1 = doc.block("figcap-0008", "FigureCaption", "第一图说明");
    let fig2 = doc.block("fig-0009", "Figure", "");
    let cap2 = doc.block("figcap-0010", "FigureCaption", "第二图说明");
    let tcap1 = doc.block("tcap-0011", "TableCaption", "第一表说明");
    let tbl1 = doc.table("tab-0012", ["甲", "乙"]);
    let ref_para = doc.paragraph(
        "par-0013",
        &[
            Inline::Text("见"),
            Inline::Ref("fig-0009"),
            Inline::Text("（图）"),
            Inline::Ref("tab-0012"),
            Inline::Text("。"),
        ],
    );
    let h1b = doc.heading("h-0014", "第二章", 1);
    let h2b = doc.heading("h-0015", "第一节", 2);
    let tcap2 = doc.block("tcap-0016", "TableCaption", "第二表说明");
    let tbl2 = doc.table("tab-0017", ["丙", "丁"]);
    Fixture {
        tree: doc.tree(),
        h1a,
        h2a,
        fig_pre,
        cap_pre,
        fig1,
        cap1,
        fig2,
        cap2,
        tbl1,
        tcap1,
        h1b,
        h2b,
        tbl2,
        tcap2,
        ref_para,
    }
}

#[test]
fn test_numbering_is_contiguous_per_chapter() {
    let f = fixture();
    let setup = PageSetup::a4_default();
    // 编号是派生量：调用前后 canonical 字节必须完全一致。
    let before = f.tree.to_canonical();

    let num = numbering(&f.tree);
    // 1) 标题编号逐级连续：1 / 1.1 / 2 / 2.1（内容等式，不是"有几个编号"）。
    assert_eq!(label(&num, f.h1a), Some("1"), "第一章编号");
    assert_eq!(label(&num, f.h2a), Some("1.1"), "第一章第一节编号");
    assert_eq!(label(&num, f.h1b), Some("2"), "第二章编号");
    assert_eq!(label(&num, f.h2b), Some("2.1"), "第二章第一节编号");
    let heading_labels: Vec<Option<&str>> = [f.h1a, f.h2a, f.h1b, f.h2b]
        .iter()
        .map(|index| label(&num, *index))
        .collect();
    assert_eq!(
        heading_labels,
        vec![Some("1"), Some("1.1"), Some("2"), Some("2.1")],
        "标题编号必须按文档顺序逐级连续（无跳号、无重号）"
    );

    // 2) 图/表按章编号：本章序号从 1；章号取最近一级标题的编号。
    assert_eq!(label(&num, f.fig1), Some("图 1-1"), "第一章第一张图");
    assert_eq!(label(&num, f.fig2), Some("图 1-2"), "第一章第二张图");
    assert_eq!(label(&num, f.tbl1), Some("表 1-1"), "第一章表");
    assert_eq!(label(&num, f.tbl2), Some("表 2-1"), "第二章表");
    // 3) 章前对象章号 = 0。
    assert_eq!(label(&num, f.fig_pre), Some("图 0-1"), "章前图章号必须是 0");

    // 4) 题注跟随宿主标签（图题在图下方；表题在表上方，编号域与表一致）。
    assert_eq!(label(&num, f.cap_pre), Some("图 0-1"), "章前图题");
    assert_eq!(label(&num, f.cap1), Some("图 1-1"), "第一图题");
    assert_eq!(label(&num, f.cap2), Some("图 1-2"), "第二图题");
    assert_eq!(label(&num, f.tcap1), Some("表 1-1"), "第一表题");
    assert_eq!(label(&num, f.tcap2), Some("表 2-1"), "第二表题");

    // 5) 引用解析（同一条判据也钉住"目标是图/表 → 标签"）。
    let refs = crossref_indices(&f.tree, f.ref_para);
    assert_eq!(refs.len(), 2, "引用段必须有两个 CrossRef 子节点");
    assert_eq!(reference(&num, refs[0]), Some("图 1-2"), "图引用标签");
    assert_eq!(reference(&num, refs[1]), Some("表 1-1"), "表引用标签");
    assert!(num.diagnostics.is_empty(), "夹具里没有悬空引用");

    // 6) 公开可观测面：编号版块文本（= 落版文本）内容等式。
    let paragraphs = numbered_paragraphs(&f.tree);
    let by_node = |node_index: usize| -> &str {
        let id = text_block_id(&paragraphs, node_index);
        &paragraphs[id as usize].2
    };
    assert_eq!(
        by_node(f.h1a),
        "1\u{3000}第一章",
        "标题块文本 = 编号 + 全角空格 + 标题"
    );
    assert_eq!(by_node(f.h2a), "1.1\u{3000}第一节");
    assert_eq!(by_node(f.h1b), "2\u{3000}第二章");
    assert_eq!(by_node(f.h2b), "2.1\u{3000}第一节");
    assert_eq!(by_node(f.cap_pre), "图 0-1\u{3000}章前图说明", "图题前缀");
    assert_eq!(by_node(f.cap1), "图 1-1\u{3000}第一图说明");
    assert_eq!(by_node(f.tcap1), "表 1-1\u{3000}第一表说明", "表题前缀");
    assert_eq!(
        by_node(f.ref_para),
        "见 图 1-2 （图） 表 1-1 。",
        "CrossRef 解析成行内标签（与相邻 Span 按空格聚合，规则同旧 node_block）"
    );

    // 7) 落版：编号与标题同字号、同行首；题注 9 pt；不新增块、不新增 PageItem。
    let Some(res) = with_font(|font| layout::layout_numbered(&f.tree, font, &setup)) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    for (node_index, title) in [
        (f.h1a, "1第一章"),
        (f.h2a, "1.1第一节"),
        (f.h1b, "2第二章"),
        (f.h2b, "2.1第一节"),
    ] {
        let id = text_block_id(&paragraphs, node_index);
        assert_eq!(
            block_text(&res, id),
            title,
            "标题行首必须是编号（全角空格是胶，不是字形）"
        );
        let lines = block_lines(&res, id);
        assert_eq!(lines.len(), 1, "短标题必须单行（编号不单独占行）");
        assert!(
            lines[0]
                .glyphs
                .iter()
                .all(|glyph| glyph.size == setup.heading_size),
            "编号与标题同字号（18pt 档）"
        );
    }
    for (node_index, title) in [
        (f.cap_pre, "图0-1章前图说明"),
        (f.cap1, "图1-1第一图说明"),
        (f.cap2, "图1-2第二图说明"),
        (f.tcap1, "表1-1第一表说明"),
        (f.tcap2, "表2-1第二表说明"),
    ] {
        let id = text_block_id(&paragraphs, node_index);
        assert_eq!(block_text(&res, id), title, "题注行文本");
        assert!(
            block_lines(&res, id)
                .iter()
                .flat_map(|line| line.glyphs.iter())
                .all(|glyph| glyph.size == Length::from_milli(9_000)),
            "题注字号必须是 9 pt（9000 milli）"
        );
    }
    // 编号不新增块：标题块（按页面顺序）的字形文本序列 == 四个标题的内容等式
    // （每个标题恰好一块、编号同行首；不是"数一数有几块"）。
    let mut heading_texts: Vec<String> = Vec::new();
    for page in &res.pages {
        for block in &page.blocks {
            if !block.kind.is_heading() || block.fragment != 0 {
                continue;
            }
            heading_texts.push(
                block
                    .lines
                    .iter()
                    .map(line_text)
                    .collect::<Vec<_>>()
                    .join(""),
            );
        }
    }
    assert_eq!(
        heading_texts,
        vec!["1第一章", "1.1第一节", "2第二章", "2.1第一节"],
        "编号不新增块：标题块序列 == 标题文本的内容等式（编号同行首）"
    );
    // T-020（D-20 第 15 条）：编号/引用是行内文本，不得新增 PageItem；但表格默认三线表，
    // 夹具里的两张 1 行表各画 顶线 + 底线（共 4 条 Rule）。判据从"items 必须为空"
    // 升级为"items 只允许三线表 Rule，且条数 == 2 × 1 行表数"（有据更新，不是放宽）。
    let mut rule_count = 0usize;
    for page in &res.pages {
        for item in &page.items {
            match item {
                PageItem::Rule { thickness, .. } => {
                    assert_eq!(
                        *thickness,
                        Length::from_milli(1_000),
                        "三线表线宽必须是 1 pt（D-20 第 15 条的默认样式常量）"
                    );
                    rule_count += 1;
                }
                other => panic!("编号/引用不得新增 Rule 之外的 PageItem：{other:?}"),
            }
        }
    }
    assert_eq!(
        rule_count, 4,
        "夹具里两张 1 行表（`Doc::table`）各产 顶线 + 底线 = 4 条 Rule（1 行表也画三线）"
    );

    // 8) 派生量不回写 Tree：调用前后 canonical 逐字节相同。
    assert_eq!(
        f.tree.to_canonical(),
        before,
        "layout_numbered / numbering 不得改写 Tree（编号是派生量）"
    );
}

// ───────────────────────────────────────────────────────────── 判据 2

/// 引用夹具：两级标题 + 图 + 表 + 三条引用（标题/图/表各一）。
struct RefFixture {
    tree: Tree,
    h1: usize,
    h2: usize,
    fig: usize,
    table: usize,
    para: usize,
}

fn ref_fixture() -> RefFixture {
    let mut doc = Doc::new();
    let h1 = doc.heading("h-0003", "第一章", 1);
    let h2 = doc.heading("h-0004", "第一节", 2);
    let fig = doc.block("fig-0005", "Figure", "");
    let table = doc.table("tab-0006", ["甲", "乙"]);
    let para = doc.paragraph(
        "par-0007",
        &[
            Inline::Text("见"),
            Inline::Ref("h-0004"),
            Inline::Text("、"),
            Inline::Ref("fig-0005"),
            Inline::Text("与"),
            Inline::Ref("tab-0006"),
            Inline::Text("。"),
        ],
    );
    RefFixture {
        tree: doc.tree(),
        h1,
        h2,
        fig,
        table,
        para,
    }
}

#[test]
fn test_crossref_has_no_dangling_targets() {
    let f = ref_fixture();
    let setup = PageSetup::a4_default();
    let before = f.tree.to_canonical();
    let num = numbering(&f.tree);

    // 1) 引用数不许为 0（"0 悬空"在引用数为 0 时是假绿）。
    let refs = crossref_indices(&f.tree, f.para);
    assert_eq!(refs.len(), 3, "夹具必须真的有三条 CrossRef");
    assert!(
        num.diagnostics.is_empty(),
        "夹具里所有引用目标都存在 → 诊断必须为空，实测 {num:?}"
    );
    // 2) 标签内容等式：标题 → 编号、图/表 → 图/表标签。
    assert_eq!(reference(&num, refs[0]), Some("1.1"), "标题引用 = 编号");
    assert_eq!(reference(&num, refs[1]), Some("图 1-1"), "图引用 = 图标签");
    assert_eq!(reference(&num, refs[2]), Some("表 1-1"), "表引用 = 表标签");
    assert_eq!(label(&num, f.h1), Some("1"));
    assert_eq!(label(&num, f.h2), Some("1.1"));
    assert_eq!(label(&num, f.fig), Some("图 1-1"));
    assert_eq!(label(&num, f.table), Some("表 1-1"));

    // 3) 落版文本：引用是行内文本（与正文同一行、同字号），不是可点击链接。
    let paragraphs = numbered_paragraphs(&f.tree);
    let para_id = text_block_id(&paragraphs, f.para);
    assert_eq!(
        paragraphs[para_id as usize].2, "见 1.1 、 图 1-1 与 表 1-1 。",
        "引用标签必须按文档顺序落进块文本"
    );
    let Some(res) = with_font(|font| layout::layout_with_diagnostics(&f.tree, font, &setup)) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    let (layout_res, diagnostics) = res;
    assert!(
        diagnostics.is_empty(),
        "layout_with_diagnostics 诊断必须为空"
    );
    assert_eq!(
        block_text(&layout_res, para_id),
        "见1.1、图1-1与表1-1。",
        "落版后引用与正文同字号、同一行（空格是胶，不产字形）"
    );
    let body_size = setup.body_size;
    assert!(
        block_lines(&layout_res, para_id)
            .iter()
            .flat_map(|line| line.glyphs.iter())
            .all(|glyph| glyph.size == body_size),
        "引用是行内文本：字号必须 == 正文字号（不是上标/不是新块）"
    );

    // 4) 负控制：注入一个不存在的目标 → 诊断非空 + 原文保留（不 panic、不静默改内容）。
    let mut broken = f.tree.clone();
    let bad_xref = broken.nodes.len();
    broken
        .nodes
        .push(node("xref-bad", "CrossRef", Some(f.para), "fig-9999"));
    let broken_num = numbering(&broken);
    assert_eq!(
        broken_num.diagnostics,
        vec![LayoutDiagnostic::DanglingCrossRef {
            node: bad_xref,
            target: "fig-9999".to_string(),
        }],
        "悬空目标必须记一条精确诊断"
    );
    assert_eq!(
        reference(&broken_num, bad_xref),
        None,
        "悬空引用没有解析标签"
    );
    let broken_paragraphs = numbered_paragraphs(&broken);
    let broken_text = &broken_paragraphs[text_block_id(&broken_paragraphs, f.para) as usize].2;
    assert_eq!(
        broken_text, "见 1.1 、 图 1-1 与 表 1-1 。 fig-9999",
        "悬空引用必须**保留原文**（目标 id 原样进版面）"
    );
    // 入口侧复查：诊断从 layout_with_diagnostics 出来且与纯计算同源。
    if let Some((_, diagnostics)) =
        with_font(|font| layout::layout_with_diagnostics(&broken, font, &setup))
    {
        assert_eq!(
            diagnostics, broken_num.diagnostics,
            "layout_with_diagnostics 的诊断必须与 numbering() 同源"
        );
    }
    assert_eq!(
        broken.to_canonical().lines().count(),
        f.tree.to_canonical().lines().count() + 1,
        "只注入了一个 CrossRef 节点"
    );
    assert_eq!(f.tree.to_canonical(), before, "诊断不得改写 Tree");

    // 5) 重复目标 id：取文档顺序第一个 + 记诊断（仍解析成功，不 panic）。
    let mut duplicated = f.tree.clone();
    let duplicate = duplicated.nodes.len();
    duplicated
        .nodes
        .push(node("h-0004", "Heading", Some(1), "重复的标题"));
    let dup_num = numbering(&duplicated);
    assert_eq!(
        dup_num.diagnostics,
        vec![LayoutDiagnostic::DuplicateCrossRefTarget {
            node: refs[0],
            target: "h-0004".to_string(),
        }],
        "目标 id 重复必须取文档顺序第一个并记一条诊断"
    );
    assert_eq!(
        reference(&dup_num, refs[0]),
        Some("1.1"),
        "重复目标仍解析到文档顺序第一个（编号不变）"
    );
    assert!(
        duplicate > refs[2],
        "重复节点必须追加在引用之后（前向引用不成立）"
    );
}

// ───────────────────────────────────────────────────────────── 判据 3

/// 两章夹具：`swapped == false` → 甲乙两章；`true` → 只把两章的节点顺序对调
/// （节点 text/id/父指针全部不变，只改文档顺序）。
struct TwoChapters {
    tree: Tree,
    hx: usize,
    figx: usize,
    capx: usize,
    px: usize,
    hy: usize,
    figy: usize,
    capy: usize,
    py: usize,
}

fn two_chapter_tree(swapped: bool) -> TwoChapters {
    let mut doc = Doc::new();
    let mut indices = Vec::new();
    for tag in if swapped { ["y", "x"] } else { ["x", "y"] } {
        let title = if tag == "x" { "甲章" } else { "乙章" };
        let h = doc.heading(&format!("h-{tag}"), title, 1);
        let fig = doc.block(&format!("fig-{tag}"), "Figure", "");
        let cap = doc.block(
            &format!("cap-{tag}"),
            "FigureCaption",
            if tag == "x" {
                "甲图说明"
            } else {
                "乙图说明"
            },
        );
        let p = doc.paragraph(
            &format!("p-{tag}"),
            &[
                Inline::Text("如图"),
                Inline::Ref(&format!("fig-{tag}")),
                Inline::Text("所示。"),
            ],
        );
        indices.push((h, fig, cap, p));
    }
    let (first, second) = (indices[0], indices[1]);
    let (hx, figx, capx, px) = if swapped {
        (second.0, second.1, second.2, second.3)
    } else {
        (first.0, first.1, first.2, first.3)
    };
    let (hy, figy, capy, py) = if swapped {
        (first.0, first.1, first.2, first.3)
    } else {
        (second.0, second.1, second.2, second.3)
    };
    TwoChapters {
        tree: doc.tree(),
        hx,
        figx,
        capx,
        px,
        hy,
        figy,
        capy,
        py,
    }
}

/// 一段引用块的行内文本里，`CrossRef` 子节点（按顺序）的解析标签。
fn paragraph_refs(
    num: &matia_core::layout::Numbering,
    tree: &Tree,
    para: usize,
) -> Vec<Option<String>> {
    crossref_indices(tree, para)
        .into_iter()
        .map(|index| num.references.get(index).and_then(|label| label.clone()))
        .collect()
}

#[test]
fn test_crossref_text_tracks_renumbering() {
    let setup = PageSetup::a4_default();
    let straight = two_chapter_tree(false);
    let swapped = two_chapter_tree(true);
    let straight_before = straight.tree.to_canonical();
    let swapped_before = swapped.tree.to_canonical();

    // 1) 原顺序：甲 = 第 1 章，乙 = 第 2 章。
    let straight_num = numbering(&straight.tree);
    assert_eq!(label(&straight_num, straight.hx), Some("1"));
    assert_eq!(label(&straight_num, straight.hy), Some("2"));
    assert_eq!(label(&straight_num, straight.figx), Some("图 1-1"));
    assert_eq!(label(&straight_num, straight.figy), Some("图 2-1"));
    assert_eq!(label(&straight_num, straight.capx), Some("图 1-1"));
    assert_eq!(label(&straight_num, straight.capy), Some("图 2-1"));
    assert_eq!(
        paragraph_refs(&straight_num, &straight.tree, straight.px),
        vec![Some("图 1-1".to_string())],
        "甲章引用甲图 = 图 1-1"
    );
    assert_eq!(
        paragraph_refs(&straight_num, &straight.tree, straight.py),
        vec![Some("图 2-1".to_string())],
        "乙章引用乙图 = 图 2-1"
    );

    // 2) 对调两章（只改节点顺序，不动 text/id）→ 编号与引用同步重算。
    let swapped_num = numbering(&swapped.tree);
    assert_eq!(
        label(&swapped_num, swapped.hy),
        Some("1"),
        "乙章升为第 1 章"
    );
    assert_eq!(
        label(&swapped_num, swapped.hx),
        Some("2"),
        "甲章降为第 2 章"
    );
    assert_eq!(label(&swapped_num, swapped.figy), Some("图 1-1"));
    assert_eq!(label(&swapped_num, swapped.figx), Some("图 2-1"));
    assert_eq!(label(&swapped_num, swapped.capy), Some("图 1-1"));
    assert_eq!(label(&swapped_num, swapped.capx), Some("图 2-1"));
    assert_eq!(
        paragraph_refs(&swapped_num, &swapped.tree, swapped.py),
        vec![Some("图 1-1".to_string())],
        "重排后乙章引用 = 图 1-1（新标签内容等式）"
    );
    assert_eq!(
        paragraph_refs(&swapped_num, &swapped.tree, swapped.px),
        vec![Some("图 2-1".to_string())],
        "重排后甲章引用 = 图 2-1（新标签内容等式）"
    );
    assert!(
        straight_num.diagnostics.is_empty() && swapped_num.diagnostics.is_empty(),
        "两次排版都不得有悬空引用"
    );

    // 3) 负控制：至少一条引用文本必须真的变了（硬编码字符串过不了这条）。
    let before_refs = paragraph_refs(&straight_num, &straight.tree, straight.px);
    let after_refs = paragraph_refs(&swapped_num, &swapped.tree, swapped.px);
    assert_ne!(
        before_refs, after_refs,
        "只移动章不重算引用 → 文本不应变化；本判据要求重排后引用跟着变"
    );
    assert_eq!(
        before_refs,
        vec![Some("图 1-1".to_string())],
        "重排前甲章引用"
    );
    assert_eq!(
        after_refs,
        vec![Some("图 2-1".to_string())],
        "重排后甲章引用"
    );

    // 4) 落版文本同步：两棵树的引用段字形文本分别是重排前/后的标签。
    let straight_para = numbered_paragraphs(&straight.tree);
    let swapped_para = numbered_paragraphs(&swapped.tree);
    assert_eq!(
        straight_para[text_block_id(&straight_para, straight.px) as usize].2,
        "如图 图 1-1 所示。",
        "重排前引用段文本"
    );
    assert_eq!(
        swapped_para[text_block_id(&swapped_para, swapped.px) as usize].2,
        "如图 图 2-1 所示。",
        "重排后引用段文本（同步变化）"
    );

    // 5) 编号是派生量：两棵树在编号/落版前后 canonical 字节不变。
    let _ = with_font(|font| {
        layout::layout_numbered(&straight.tree, font, &setup);
        layout::layout_numbered(&swapped.tree, font, &setup);
    });
    assert_eq!(straight.tree.to_canonical(), straight_before);
    assert_eq!(swapped.tree.to_canonical(), swapped_before);
}

// ───────────────────────────────────────────────────────────── 防回归

/// 无编号对象文档：编号入口与旧入口必须逐字段相同（旧入口零行为变化）。
#[test]
fn test_numbering_does_not_affect_documents_without_numbers() {
    let mut doc = Doc::new();
    doc.block("p-0003", "Paragraph", "第一段正文，没有编号对象。");
    doc.block("p-0004", "Paragraph", "第二段正文，同样没有编号对象。");
    doc.block("p-0005", "Exercise", "题目三");
    let tree = doc.tree();
    let setup = PageSetup::a4_default();
    assert!(
        numbering(&tree).labels.iter().all(|label| label.is_none()),
        "夹具里没有任何编号对象"
    );
    let Some((numbered, legacy, diagnostics, raw, displayed)) = with_font(|font| {
        (
            layout::layout_numbered(&tree, font, &setup),
            layout::layout(&tree, font, &setup),
            layout::layout_with_diagnostics(&tree, font, &setup).1,
            Engine.paragraphs(&tree),
            numbered_paragraphs(&tree),
        )
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    assert_eq!(
        numbered, legacy,
        "无编号对象文档：编号入口必须与旧入口逐字段相同（页/行/字形全同）"
    );
    assert_eq!(numbered.pages.len(), legacy.pages.len(), "页数相同");
    assert_eq!(numbered.glyph_count, legacy.glyph_count, "字形数相同");
    assert!(diagnostics.is_empty(), "无 CrossRef 文档诊断为空");
    let displayed: Vec<(BlockKind, String)> = displayed
        .into_iter()
        .map(|(_, kind, text)| (kind, text))
        .collect();
    assert_eq!(
        displayed, raw,
        "无编号对象文档：编号版块文本 == 旧投影（不得凭空加前缀）"
    );
}

/// 有 TOC 时：目录条目文本 = `编号 + 全角空格 + 标题`，与标题块一致。
#[test]
fn test_numbered_toc_entries_match_heading_numbers() {
    let mut doc = Doc::new();
    doc.block("toc-0003", "TOC", "");
    let h1 = doc.heading("h-0004", "第一章", 1);
    doc.block("par-0005", "Paragraph", "第一章正文。");
    let h2 = doc.heading("h-0006", "第一节", 2);
    doc.block("par-0007", "Paragraph", "第一节正文。");
    let tree = doc.tree();
    let setup = PageSetup::a4_default();
    let paragraphs = numbered_paragraphs(&tree);
    let toc_id = paragraphs.len() as u32;
    let Some(res) = with_font(|font| layout::layout_numbered(&tree, font, &setup)) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    let lines = block_lines(&res, toc_id);
    assert_eq!(lines.len(), 2, "TOC 有两条目（两个标题）");
    let entries: Vec<String> = lines.into_iter().map(line_text).collect();
    assert!(
        entries[0].starts_with("1第一章"),
        "第 1 条目录 = 编号 + 标题：{}",
        entries[0]
    );
    assert!(
        entries[1].starts_with("1.1第一节"),
        "第 2 条目录 = 编号 + 标题：{}",
        entries[1]
    );
    // 标题块与目录条目同源：标题块字形文本 = 条目文本去掉末尾页码标签（数字串）。
    let h1_text = block_text(&res, text_block_id(&paragraphs, h1));
    assert!(
        entries[0].starts_with(h1_text.as_str()),
        "目录条目必须以标题块的编号文本开头（{} vs {}）",
        entries[0],
        h1_text
    );
    let h2_text = block_text(&res, text_block_id(&paragraphs, h2));
    assert!(
        entries[1].starts_with(h2_text.as_str()),
        "二级标题同理（{} vs {}）",
        entries[1],
        h2_text
    );
}
