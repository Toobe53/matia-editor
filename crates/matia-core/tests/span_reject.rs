// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **表格合并单元格（colspan/rowspan）拒绝验收**（D-21 第三批裁决）。
//!
//! 裁决原文：合并单元格「**拒绝并报错**（特性名细分或 `MT-2001` 级明确错误），
//! **不许静默丢列**；渲染框线/span 实现留后续」。
//!
//! 三条判据：
//!
//! | # | 判据 | 测试 |
//! |---|---|---|
//! | 1 | `features_required = ["table.span"]` → `doc::check_features` 返回 `MT-1005`（不是静默接受） | [`test_features_required_table_span_is_rejected`] |
//! | 2 | content.canonical 的 props 列出现 `colspan`/`rowspan`（v4 只定义 fs/lh/in/hl/sb/sa 6 个键）→ `Tree::from_canonical` 返回 `MT-1002`，detail 点名字段（不静默丢列） | [`test_canonical_with_colspan_prop_is_rejected`] |
//! | 3 | 负控制：不含 span 的普通表格文档照常加载，单元格文本逐字相等（拒绝不能误伤正常表格） | [`test_table_without_span_still_loads`] |
//!
//! 为什么放在 `tests/` 而不是改生产代码：本任务只加测试（D-21 的"拒绝"行为已由
//! `doc::check_features` 与 `doc::props_from_column` 实现），生产侧若将来把
//! `table.span` 加进 `SUPPORTED_FEATURES` 或放宽 props 未知键，这里会先红。

use matia_core::doc::{check_features, Tree};
use matia_core::error::Code;

/// 一张最小表格的 canonical 文本（D-01 形状：`Table > TableRow > TableCell*`）。
///
/// `first_cell_props` 插到**第一个 TableCell** 的第 6 列（v4 props）；`None` 表示整列省略
/// （= 与 v3 文档逐字节相同）。第二个 TableCell 始终带一个**合法** props（`fs`），
/// 用来证明"未知键被拒"不是"整个 props 列都被拒"——合法属性通道不受影响。
fn table_canonical(first_cell_props: Option<&str>) -> String {
    let first_props = first_cell_props
        .map(|p| format!("\t{p}"))
        .unwrap_or_default();
    format!(
        "format_version\t4\n\
         doc-0001\tDocument\t-\t0\t\n\
         tab-0002\tTable\t0\t0\t\n\
         tr-0003\tTableRow\t1\t0\t\n\
         tc-0004\tTableCell\t2\t0\t甲{first_props}\n\
         tc-0005\tTableCell\t2\t0\t乙\tfs=10500\n"
    )
}

/// 解析 canonical 后取全部 TableCell 的文本（按节点顺序）。
fn table_cell_texts(tree: &Tree) -> Vec<String> {
    tree.nodes
        .iter()
        .filter(|node| node.kind == "TableCell")
        .map(|node| node.text.clone())
        .collect()
}

/// ① `features_required` 里的 `table.span` 必须被拒绝（`MT-1005`），detail 点名特性。
///
/// 同时覆盖两种写法：只有 `table.span`，以及 `table` 与 `table.span` 混排
/// （`table` 本身是支持的，混排时仍必须拒绝——不能因为第一项支持就跳过第二项）。
#[test]
fn test_features_required_table_span_is_rejected() {
    for required in [
        vec!["table.span".to_string()],
        vec!["table".to_string(), "table.span".to_string()],
    ] {
        let err = check_features(&required).expect_err(&format!(
            "D-21：features_required={required:?} 必须拒绝打开，不得静默降级"
        ));
        // 错误码内容等式：枚举、数字、显示串三重钉死（编号发布后不得复用/改语义）。
        assert_eq!(
            err.code,
            Code::DocFeatureUnsupported,
            "table.span 必须报特性不支持（MT-1005）"
        );
        assert_eq!(err.code.number(), 1005, "MT-1005 的编号不得漂移");
        assert_eq!(
            err.code.to_string(),
            "MT-1005",
            "错误码显示串必须是 MT-1005"
        );
        // detail 必须点名不支持的**那一项**（前端/用户据此定位 manifest 字段）。
        assert!(
            err.detail.contains("table.span"),
            "detail 必须点名 table.span（实际：{:?}）",
            err.detail
        );
    }
    // 负控制：`table` 本身是支持的，不得被上一条误伤。
    assert!(
        check_features(&["table".to_string()]).is_ok(),
        "table 是受支持特性（SUPPORTED_FEATURES），不得被拒绝"
    );
}

/// ② canonical 的 props 列带 `colspan`/`rowspan` → 解析必须报错，不静默丢列。
///
/// v4 props 只定义 6 个键（`fs/lh/in/hl/sb/sa`），`colspan`/`rowspan` 是**未知键**：
/// `Tree::from_canonical` 的严格解析必须报 `MT-1002` 并点名字段，而不是把这一列忽略
/// 后继续加载（那正是 D-21 禁止的"静默丢列"）。
#[test]
fn test_canonical_with_colspan_prop_is_rejected() {
    // 单独未知键 / 两个 span 键 / 合法键与未知键混排：三种都要拒。
    for span_prop in ["colspan=2", "rowspan=2", "fs=10500;colspan=2"] {
        let canonical = table_canonical(Some(span_prop));
        let err = Tree::from_canonical(&canonical).expect_err(&format!(
            "D-21：canonical 里的 span 属性 {span_prop:?} 必须被拒绝，不得静默丢列"
        ));
        assert_eq!(
            err.code,
            Code::DocMalformed,
            "未知 props 键属于文档格式错误（MT-1002），实际：{:?}",
            err.code
        );
        assert_eq!(err.code.number(), 1002, "MT-1002 的编号不得漂移");
        assert_eq!(
            err.code.to_string(),
            "MT-1002",
            "错误码显示串必须是 MT-1002"
        );
        // detail 必须点名出问题的字段（task/前端据字段名定位，不能只报"格式错"）。
        let field = if span_prop.contains("colspan") {
            "colspan"
        } else {
            "rowspan"
        };
        assert!(
            err.detail.contains(field),
            "detail 必须点名非法字段 {field:?}（实际：{:?}）",
            err.detail
        );
    }
}

/// ③ 负控制：不含 span 的普通表格照常加载，单元格文本逐字相等。
///
/// 这是"拒绝"测试的对照组：证明上面的拒绝不是把所有 TableCell 都拒了。同时钉住
/// 合法 props 列（`fs=10500`）仍被解析并保持往返字节一致（不静默丢列的反面）。
#[test]
fn test_table_without_span_still_loads() {
    let canonical = table_canonical(None);
    let tree = Tree::from_canonical(&canonical).expect("不含 span 的普通表格必须能加载");
    assert_eq!(
        tree.format_version, 4,
        "v4 canonical 的版本号必须保留（D-11）"
    );
    assert_eq!(
        table_cell_texts(&tree),
        vec!["甲".to_string(), "乙".to_string()],
        "单元格文本必须逐字相等（拒绝 span 不得误伤单元格文本）"
    );
    // 合法的第 6 列（fs=10500）必须真的落到 props 上，且往返逐字节相同。
    assert_eq!(
        tree.nodes[4].props.font_size,
        Some(matia_core::geom::Length::from_milli(10_500)),
        "合法 props（fs）必须解析进 NodeProps，不得静默丢弃"
    );
    assert_eq!(
        tree.to_canonical(),
        canonical,
        "普通表格 canonical 往返必须逐字节相同（键序/列数稳定）"
    );
}
