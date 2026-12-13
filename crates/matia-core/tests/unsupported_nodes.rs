// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **V-6 / R-48 不支持节点诊断的核心回归测试**（CLI/桌面展示留 R-48 下一批）。
//!
//! # 为什么必须有这条诊断
//!
//! 布局只排"它认识的节点"（文本块四类 / 表格 / 图 / 题注 / 目录 / 脚注 / 结构容器）；
//! 其余 kind 以前在主循环 `_ => {}` 里**静默消失**——外部审查实测 B1 压力书绕过
//! 特性门后 150 条目录、54 个索引、36 个公式**无任何提示**就没了。V-6 要求：
//! 每丢弃一类节点必须产生一条**命名诊断**（节点类型 + 数量），禁止静默丢弃。
//!
//! # 判据（全部是内容等式）
//!
//! 1. [`test_unsupported_node_kinds_are_reported`]：含 `Formula`/`Index`/规范外
//!    `FutureNode` 的文档 → 诊断里逐 kind 内容等式 `(kind, count)`，每 kind 一条；
//!    错误码 `MT-2005`。
//! 2. [`test_unsupported_node_diagnostic_counts_merge`]：同类多节点 + 交错顺序 →
//!    按**首次出现的文档顺序**给出每 kind 一条、计数合并（不是每节点一条）。
//! 3. [`test_supported_document_has_no_unsupported_diagnostic`]（负控制）：全部节点
//!    都是受支持/结构容器/行内的文档 → `unsupported_node_kinds` 为空、诊断里没有
//!    `UnsupportedNode`（正常文档零噪音）。
//!
//! 字体缺失（LFS 未拉取）时按仓内既有约定跳过依赖字体的用例，不伪造排版结果。

use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::layout::{self, unsupported_node_kinds, LayoutDiagnostic, LayoutResult, PageSetup};
use skrifa::FontRef;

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

/// 文档构造器：`Document(0) > Section(1) > 块级节点`。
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

    fn block(&mut self, id: &str, kind: &str, text: &str) -> usize {
        self.add(id, kind, 1, text)
    }

    fn heading(&mut self, id: &str, text: &str, level: u8) -> usize {
        let index = self.block(id, "Heading", text);
        if let Some(node) = self.nodes.get_mut(index) {
            node.props.heading_level = Some(level);
        }
        index
    }

    fn tree(&self) -> Tree {
        Tree {
            nodes: self.nodes.clone(),
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        }
    }
}

/// 诊断里所有 `UnsupportedNode`，按出现顺序还原成 `(kind, count)`（内容等式用）。
fn unsupported_diagnostics(diagnostics: &[LayoutDiagnostic]) -> Vec<(String, usize)> {
    diagnostics
        .iter()
        .filter_map(|diagnostic| match diagnostic {
            LayoutDiagnostic::UnsupportedNode { kind, count } => Some((kind.clone(), *count)),
            LayoutDiagnostic::DanglingCrossRef { .. }
            | LayoutDiagnostic::DuplicateCrossRefTarget { .. }
            | LayoutDiagnostic::FigureMissingResource { .. }
            | LayoutDiagnostic::FigureTooLarge { .. } => None,
        })
        .collect()
}

/// 排版并取诊断（字体缺失时返回 `None` 让用例跳过）。
fn layout_diagnostics(tree: &Tree) -> Option<(LayoutResult, Vec<LayoutDiagnostic>)> {
    let setup = PageSetup::a4_default();
    with_font(|font| layout::layout_with_diagnostics(tree, font, &setup))
}

// ───────────────────────────────────────────────────────────── 判据 1

/// 未知 kind（`Formula`/`Index`/规范外 kind）→ 诊断里逐 kind 内容等式，且命名。
#[test]
fn test_unsupported_node_kinds_are_reported() {
    let mut doc = Doc::new();
    doc.heading("h-0003", "第一章", 1); // 受支持：不得出现在诊断里
    doc.block("f-0004", "Formula", "x + y = z");
    doc.block("p-0005", "Paragraph", "公式之间的正文。"); // 受支持
    doc.block("f-0006", "Formula", "a = b");
    doc.block("i-0007", "Index", "行列式");
    doc.block("u-0008", "FutureNode", "规范外的未知节点");
    let tree = doc.tree();

    // 纯计算入口与建流诊断必须同源（R-48 下一批桌面壳不重排时要直接用它）。
    let expected: Vec<(String, usize)> = vec![
        ("Formula".to_string(), 2),
        ("Index".to_string(), 1),
        ("FutureNode".to_string(), 1),
    ];
    assert_eq!(
        unsupported_node_kinds(&tree),
        expected,
        "不支持的 kind 必须按文档顺序首次出现给出 (kind, count)"
    );

    let Some((res, diagnostics)) = layout_diagnostics(&tree) else {
        return; // 字体缺失：跳过（仓内既有约定）
    };
    assert!(!res.pages.is_empty(), "受支持的标题/正文必须照常排出来");

    // —— 逐 kind 内容等式：kind + count 都是内容，不是阈值。
    assert_eq!(
        unsupported_diagnostics(&diagnostics),
        expected,
        "诊断必须逐 kind 命中（实得 {diagnostics:?}）"
    );
    // —— 每 kind 一条（3 个 Formula 节点若每节点一条就会是 4+ 条），合并由 count 表达。
    assert_eq!(
        diagnostics.len(),
        3,
        "每个不支持的 kind 恰好一条诊断（同类合并计数）：{diagnostics:?}"
    );
    // —— 错误码风格与既有 LayoutDiagnostic::code() 一致（MT-2xxx，V-6 分配 MT-2005）。
    for diagnostic in &diagnostics {
        assert_eq!(
            diagnostic.code(),
            "MT-2005",
            "不支持节点诊断的稳定错误码必须是 MT-2005"
        );
    }
    // —— 诊断不得混入其它类别（本夹具没有引用/图，其余诊断应为空）。
    assert!(
        diagnostics
            .iter()
            .all(|d| matches!(d, LayoutDiagnostic::UnsupportedNode { .. })),
        "本夹具只该有 UnsupportedNode 诊断：{diagnostics:?}"
    );
}

// ───────────────────────────────────────────────────────────── 判据 2

/// 同类多节点合并计数；diagnostic 顺序 = 首次出现的文档顺序，不是 kind 字典序。
#[test]
fn test_unsupported_node_diagnostic_counts_merge() {
    let mut doc = Doc::new();
    // 交错：Index 先出现，Formula 后出现 → 诊断顺序必须是 Index, Formula。
    doc.block("i-0003", "Index", "索引甲");
    doc.block("f-0004", "Formula", "f1");
    doc.block("f-0005", "Formula", "f2");
    doc.block("p-0006", "Paragraph", "正文段落（受支持，不计数）。");
    doc.block("i-0007", "Index", "索引乙");
    doc.block("f-0008", "Formula", "f3");
    doc.block("f-0009", "Formula", "f4");
    doc.block("i-0010", "Index", "索引丙");
    doc.block("f-0011", "Formula", "f5");
    let tree = doc.tree();

    let expected: Vec<(String, usize)> = vec![("Index".to_string(), 3), ("Formula".to_string(), 5)];
    assert_eq!(
        unsupported_node_kinds(&tree),
        expected,
        "同类节点必须合并计数、按首次出现排序"
    );

    let Some((_res, diagnostics)) = layout_diagnostics(&tree) else {
        return; // 字体缺失：跳过
    };
    let got = unsupported_diagnostics(&diagnostics);
    assert_eq!(
        got, expected,
        "诊断必须逐 kind 内容等式（实得 {diagnostics:?}）"
    );
    // 节点总数守恒：合并只改"条数"，不丢节点数（3 + 5 = 8 个不支持节点）。
    assert_eq!(
        diagnostics.len(),
        2,
        "8 个不支持节点只许 2 条诊断（每 kind 一条）"
    );
    assert_eq!(
        diagnostics
            .iter()
            .map(|diagnostic| match diagnostic {
                LayoutDiagnostic::UnsupportedNode { count, .. } => *count,
                _ => 0,
            })
            .sum::<usize>(),
        8,
        "合并计数之和必须等于被丢弃的节点数（8）"
    );
}

// ───────────────────────────────────────────────────────────── 判据 3（负控制）

/// 负控制：全部受支持/结构容器/行内节点 → 不产 `UnsupportedNode` 诊断（零噪音）。
#[test]
fn test_supported_document_has_no_unsupported_diagnostic() {
    let mut doc = Doc::new();
    let heading = doc.heading("h-0003", "第一章", 1);
    assert_eq!(heading, 2);
    // 段落自身 text 为空，子节点按序聚合：Span 行内文本 + CrossRef + FootnoteRef。
    let paragraph = doc.block("p-0004", "Paragraph", "");
    doc.add("sp-0005", "Span", paragraph, "见");
    doc.add("cr-0006", "CrossRef", paragraph, "h-0003");
    doc.add("fr-0007", "FootnoteRef", paragraph, "");
    doc.block("fn-0008", "Footnote", "注文内容。");
    doc.block("ex-0009", "Exercise", "习题正文。");
    doc.block("tx-0010", "Text", "行内文本节点。");
    // 表格子树：Table > TableRow > TableCell ×2 + TableCaption。
    let table = doc.block("tb-0011", "Table", "");
    let row = doc.add("tr-0012", "TableRow", table, "");
    doc.add("tc-0013", "TableCell", row, "甲");
    doc.add("tc-0014", "TableCell", row, "乙");
    doc.block("tcap-0015", "TableCaption", "表说明");
    // 图 + 题注。
    doc.block("fig-0016", "Figure", "figs/square.png");
    doc.block("fcap-0017", "FigureCaption", "图说明");
    // 生成块：目录 / 图目录 / 页码。
    doc.block("toc-0018", "TOC", "");
    doc.block("flist-0019", "FigureList", "");
    doc.block("pn-0020", "PageNumber", "");
    let tree = doc.tree();

    // —— 白名单判据：受支持文档必须一个不支持节点都没有（否则正常文档会一身诊断噪音）。
    assert_eq!(
        unsupported_node_kinds(&tree),
        Vec::<(String, usize)>::new(),
        "全受支持节点不得被判为不支持"
    );

    let Some((_res, diagnostics)) = layout_diagnostics(&tree) else {
        return; // 字体缺失：跳过
    };
    assert!(
        unsupported_diagnostics(&diagnostics).is_empty(),
        "受支持文档不得产 UnsupportedNode 诊断（实得 {diagnostics:?}）"
    );
    // 负控制加强：本夹具连其它诊断都不该有（引用目标存在、无图资源入口不产缺图诊断）。
    assert!(
        diagnostics.is_empty(),
        "受支持文档应当零诊断（实得 {diagnostics:?}）"
    );
}
