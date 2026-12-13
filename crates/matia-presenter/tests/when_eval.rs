// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 插件 `when` 谓词**求值**（R-28③）验收测试：
//! 菜单/工具栏按当前上下文过滤可见项（`plugin-ui-extension.md` §2.2 + §4.3）。
//!
//! 契约（`docs/dev/plugin-ui-extension.md`）：
//!
//! - §2.2：v1 `when` 只允许 3 种**声明式单谓词**——`selection.kind == "…"` /
//!   `doc.has_kind("…")` / `export.format == "…"`；解析器唯一实现在 T-064
//!   （[`matia_presenter::plugin_cmds::parse_when`]），本批只补**纯函数求值器**，
//!   没有第二套语法/求值实现；未知谓词与 `and`/`or`/`not`/裸路径在 UI 层被拒（保持）。
//! - §4.3：`when` 求值为 `false` 的贡献由宿主隐藏/禁用（本文件只测"求值结果"这一半；
//!   桌面壳的过滤/灰显见 `crates/matia-desktop/src/app.rs` 的测试）。
//!
//! 断言一律**按内容相等**（谓词 → 布尔序列、错误枚举逐变体相等），不用"只测不崩"的
//! 计数断言。测试名与任务书对齐：`test_plugin_when_*`。

use matia_presenter::plugin_cmds::{eval_when, parse_when, when_visible, WhenContext, WhenExpr};
use matia_presenter::ui_desc::{parse_ui_when, UiWhenError};

/// 一条"菜单项"的可见性夹具：`(条目 label, when 原文)`；`None` = 描述符没有 `when` 字段。
type MenuFixtureEntry<'a> = (&'a str, Option<&'a str>);

/// 按上下文求值一份菜单夹具，返回**可见条目的 label 序列**（内容等式用）。
///
/// 走的是宿主侧真实入口 [`when_visible`]（`None` → 恒可见；`Some` → 解析 + 求值），
/// 不是测试自己再写一遍求值。
fn visible_labels<'a>(menu: &[MenuFixtureEntry<'a>], ctx: &WhenContext<'_>) -> Vec<&'a str> {
    menu.iter()
        .filter(|(_, when)| when_visible(*when, ctx))
        .map(|(label, _)| *label)
        .collect()
}

/// §2.2 的 3 种单谓词在 **true / false 上下文**下的求值结果（内容等式）。
///
/// "同一条 when 在 true 上下文为 true、在同一谓词的 false 上下文为 false"是本任务
/// 的核心判据；三种谓词各一例，且额外覆盖"谓词换了 Kind 值就是另一条 when"。
#[test]
fn test_plugin_when_filters_menu_items() {
    // 夹具菜单：无 when（恒可见）+ 3 种单谓词各取正/反例。
    let menu: [MenuFixtureEntry<'_>; 7] = [
        ("always", None),
        ("sel-exercise", Some("selection.kind == \"Exercise\"")),
        ("sel-heading", Some("selection.kind == \"Heading\"")),
        ("doc-table", Some("doc.has_kind(\"Table\")")),
        ("doc-paragraph", Some("doc.has_kind(\"Paragraph\")")),
        ("pdf", Some("export.format == \"pdf\"")),
        ("html", Some("export.format == \"html\"")),
    ];

    // 上下文 A：光标在 Exercise、文档含 Table/Paragraph、当前导出目标 = pdf。
    let kinds_a: &[&str] = &["Document", "Exercise", "Table", "Paragraph"];
    let ctx_a = WhenContext {
        selection_kind: Some("Exercise"),
        doc_kinds: kinds_a,
        export_format: Some("pdf"),
    };
    assert_eq!(
        visible_labels(&menu, &ctx_a),
        vec![
            "always",
            "sel-exercise",
            "doc-table",
            "doc-paragraph",
            "pdf"
        ],
        "上下文 A 下：无 when 恒可见；3 种谓词各自只放行匹配的那一条"
    );

    // 上下文 B：光标在 Heading、文档里没有 Table、当前导出目标 = html。
    // 同一条 when 的求值结果必须整体翻面（内容等式，不是只测条数）。
    let kinds_b: &[&str] = &["Document", "Paragraph"];
    let ctx_b = WhenContext {
        selection_kind: Some("Heading"),
        doc_kinds: kinds_b,
        export_format: Some("html"),
    };
    assert_eq!(
        visible_labels(&menu, &ctx_b),
        vec!["always", "sel-heading", "doc-paragraph", "html"],
        "上下文 B 下：同一份 when 的可见集必须整体变化（隐藏的正是 A 里可见的那些谓词）"
    );

    // 直接对 AST 求值（宿主将来接命令表时走这条入口）：三种谓词 × 两个上下文逐条相等。
    for (text, expected) in [
        ("selection.kind == \"Exercise\"", [true, false]),
        ("doc.has_kind(\"Table\")", [true, false]),
        ("export.format == \"pdf\"", [true, false]),
    ] {
        let expr: WhenExpr = parse_when(text).expect("3 种单谓词必须能被 T-064 解析器解析");
        assert_eq!(
            [eval_when(&expr, &ctx_a), eval_when(&expr, &ctx_b)],
            expected,
            "`{text}` 在上下文 A/B 的求值结果必须等于 [true, false]"
        );
    }

    // 谓词值的边界：Kind 值逐字符比较（大小写/空格不归一化），字符串为空不等于 None。
    let expr_heading = parse_when("selection.kind == \"Heading\"").expect("解析");
    let ctx_empty_kind = WhenContext {
        selection_kind: Some(""),
        doc_kinds: &[],
        export_format: Some(""),
    };
    assert!(
        !eval_when(&expr_heading, &ctx_empty_kind),
        "空 Kind 不得等于 Heading（求值不做前缀/子串匹配）"
    );
    assert!(
        [
            eval_when(&expr_heading, &WhenContext::default()),
            eval_when(
                &parse_when("doc.has_kind(\"Table\")").expect("解析"),
                &WhenContext::default()
            ),
            eval_when(
                &parse_when("export.format == \"pdf\"").expect("解析"),
                &WhenContext::default()
            ),
        ]
        .iter()
        .all(|visible| !*visible),
        "上下文全缺（Default：无选区/空 kind 集/无导出目标）时 3 种谓词都必须为 false"
    );
}

/// 未知谓词 / `and`/`or`/`not` / 裸路径 / `!=` 在 **UI 校验期**被拒（§2.2 保持）。
///
/// 判据分两层，防止"UI 侧另有一套语法"：
/// 1. T-064 的 `parse_when` **语法上接受**这些形态（宽文法，命令表在用）；
/// 2. `parse_ui_when` 在**同一份 AST** 上按 §2.2 收窄，逐例返回
///    [`UiWhenError::NotSinglePredicate`]；纯语法错误则返回携带同一个 `WhenError`
///    的 [`UiWhenError::Syntax`]。
/// 3. 万一未知形态绕过校验进入求值器：按 §2.2「求值失败按 false」返回 `false`，不 panic。
#[test]
fn test_plugin_when_unknown_predicate_is_rejected() {
    // ① 语法合法、但不是 §2.2 的 3 种单谓词：UI 层必须逐例拒绝（错误变体内容相等）。
    let not_single_predicate = [
        // 未知谓词路径（宿主没有这个真值来源）
        "document.has_kind(\"Table\")",
        "selection.type == \"Exercise\"",
        "export.target == \"pdf\"",
        // 其余合法但 v1 不允许的形态
        "has_selection",
        "not has_selection",
        "selection.kind != \"Exercise\"",
        "doc.has_kind(\"Table\") and selection.kind == \"Exercise\"",
        "doc.has_kind(\"Table\") or export.format == \"pdf\"",
    ];
    for predicate in not_single_predicate {
        assert!(
            parse_when(predicate).is_ok(),
            "T-064 解析器（宽文法）语法上接受 `{predicate}`"
        );
        assert_eq!(
            parse_ui_when(predicate),
            Err(UiWhenError::NotSinglePredicate),
            "UI 校验期必须按 §2.2 拒掉 `{predicate}`（未知谓词/组合形态）"
        );
    }

    // ② 纯语法错误：两条路径都拒，且 UI 错误原样携带 T-064 的 WhenError（同一个实现）。
    let invalid_syntax = [
        "",
        "doc.has_kind(\"Table\"",
        "doc.has_kind(Table)",
        "selection.kind = \"Exercise\"",
        "selection.kind ==",
        "has_selection && true",
    ];
    for predicate in invalid_syntax {
        let command_error = parse_when(predicate)
            .err()
            .unwrap_or_else(|| panic!("`{predicate}` 语法非法，解析器必须拒"));
        assert_eq!(
            parse_ui_when(predicate),
            Err(UiWhenError::Syntax(command_error)),
            "`{predicate}`：UI 错误必须是 T-064 的同一个 WhenError（kind + 偏移全等）"
        );
    }

    // ③ 纵深防御：未知形态即使进了求值器也不得 panic、不得当"恒可见"。
    let ctx = WhenContext {
        selection_kind: Some("Exercise"),
        doc_kinds: &["Document", "Exercise", "Table"],
        export_format: Some("pdf"),
    };
    for predicate in [
        "has_selection",
        "document.has_kind(\"Table\")",
        "selection.kind != \"Exercise\"",
    ] {
        let expr = parse_when(predicate).expect("宽文法语法上接受");
        assert!(
            !eval_when(&expr, &ctx),
            "未知形态 `{predicate}` 没有宿主真值来源，求值必须是 false（§2.2）"
        );
    }

    // ④ 未知谓词不得被"当成已知谓词的前缀"放行：`doc.has_kind` 的变体逐条 false。
    for predicate in [
        "doc.has_kinds(\"Table\")",
        "doc.has_kindx(\"Table\")",
        "selection.kinds == \"Exercise\"",
        "export.formats == \"pdf\"",
    ] {
        let expr = parse_when(predicate).expect("宽文法语法上接受未知路径");
        assert!(
            !eval_when(&expr, &ctx),
            "未知谓词 `{predicate}` 的求值结果必须为 false"
        );
    }
}

/// `when` 为空 = **永远可见**（§2.2：没有条件就是恒可见），且空串按"没有条件"兜底。
///
/// 判据是同一条无 `when` 条目在**任何**上下文下都在可见集里（内容等式），
/// 对照：有 `when` 且不匹配的同一条目必须消失。
#[test]
fn test_plugin_when_empty_always_true() {
    let menu: [MenuFixtureEntry<'_>; 3] = [
        ("always-none", None),
        ("always-empty", Some("")),
        ("always-blank", Some("   ")),
    ];
    let contexts: [WhenContext<'_>; 3] = [
        // 全缺上下文
        WhenContext::default(),
        // 全给但全不匹配
        WhenContext {
            selection_kind: Some("Paragraph"),
            doc_kinds: &["Document", "Paragraph"],
            export_format: Some("html"),
        },
        // 全给且全匹配
        WhenContext {
            selection_kind: Some("Exercise"),
            doc_kinds: &["Document", "Exercise", "Table"],
            export_format: Some("pdf"),
        },
    ];
    for ctx in contexts {
        assert_eq!(
            visible_labels(&menu, &ctx),
            vec!["always-none", "always-empty", "always-blank"],
            "没有 when / when 为空串 / 全空白 → 恒可见（与上下文无关）"
        );
        // 对照：同上下文下一条**有 when** 的条目必须按上下文变化（证明上面的全可见
        // 不是"求值器永远返回 true"）。
        let conditional: [MenuFixtureEntry<'_>; 1] =
            [("sel-exercise", Some("selection.kind == \"Exercise\""))];
        let want = if ctx.selection_kind == Some("Exercise") {
            vec!["sel-exercise"]
        } else {
            Vec::new()
        };
        assert_eq!(
            visible_labels(&conditional, &ctx),
            want,
            "对照：有 when 的条目在相同上下文下必须按上下文决定可见性"
        );
    }

    // None 与空串在 `when_visible` 里返回同一个 true（内容相等，不是"恰好都为真"）。
    let ctx = WhenContext::default();
    assert_eq!(
        [
            when_visible(None, &ctx),
            when_visible(Some(""), &ctx),
            when_visible(Some("  \t "), &ctx),
        ],
        [true, true, true],
        "None / 空串 / 全空白必须都返回 true（§2.2 无条件 = 恒可见）"
    );
    // 解析失败（坏数据）按 false 兜底，不 panic（UI 校验期本应已拒，这是纵深防御）。
    assert!(
        !when_visible(Some("doc.has_kind(\"Table\""), &ctx),
        "解析失败的 when 必须按求值失败处理（false），不得 panic 或当恒可见"
    );
}

/// 命令表级 `when` 求值（R-28 收口）：`PluginCommandTable::visible_commands` 按上下文
/// 过滤命令、`PluginCommand::when_satisfied` 逐条求值；判据一律是**命令 id 内容等式**。
///
/// 语义按 plugin-ui-extension §4.3 的括号写法：**命令级 `when=false` → 隐藏**
/// （不出现在 `visible_commands` 里，因此命令面板/快捷键都不可达）。
/// 负控制：**无 `when` 的命令在任何上下文下恒在**（不是"恰好都为真"）。
#[test]
fn test_plugin_command_table_when_evaluation() {
    use matia_presenter::plugin_cmds::PluginCommandTable;
    use matia_presenter::plugin_desc::PluginCommandDecl;
    use std::collections::BTreeMap;

    /// 一条 `[[commands]]` 夹具（`when` = 原文；`None` = 无条件）。
    fn decl(name: &str, title: &str, when: Option<&str>) -> PluginCommandDecl {
        PluginCommandDecl {
            plugin_id: "com.example.when_cmd".to_string(),
            name: name.to_string(),
            title: BTreeMap::from([("zh-Hans".to_string(), title.to_string())]),
            group: None,
            icon: None,
            shortcut: None,
            when: when.map(str::to_string),
        }
    }

    let mut table = PluginCommandTable::new();
    for declaration in [
        decl("always", "始终可见", None),
        decl(
            "heading_only",
            "标题专用",
            Some("selection.kind == \"Heading\""),
        ),
        decl("table_only", "表格专用", Some("doc.has_kind(\"Table\")")),
        decl("pdf_only", "导出 PDF", Some("export.format == \"pdf\"")),
    ] {
        table
            .register(&declaration)
            .expect("夹具命令必须能注册（ID 形状与 when 语法均合法）");
    }
    let id = |name: &str| format!("plugin.com.example.when_cmd.{name}");
    let visible_ids = |ctx: &WhenContext<'_>| -> Vec<String> {
        table
            .visible_commands(ctx)
            .iter()
            .map(|command| command.id.clone())
            .collect()
    };
    let command = |name: &str| -> &matia_presenter::plugin_cmds::PluginCommand {
        table.get(&id(name)).expect("夹具命令已注册")
    };

    // 上下文 A：光标在 Heading、文档无 Table、导出目标 = pdf。
    let kinds_a: &[&str] = &["Document", "Heading", "Paragraph"];
    let ctx_a = WhenContext {
        selection_kind: Some("Heading"),
        doc_kinds: kinds_a,
        export_format: Some("pdf"),
    };
    assert_eq!(
        visible_ids(&ctx_a),
        vec![id("always"), id("heading_only"), id("pdf_only")],
        "上下文 A：无 when 恒在；selection=Heading 放行、doc.has_kind(Table) 隐藏、export=pdf 放行"
    );

    // 上下文 B：光标在 Paragraph、文档含 Table、导出目标 = html（三条谓词整体翻面）。
    let kinds_b: &[&str] = &["Document", "Paragraph", "Table"];
    let ctx_b = WhenContext {
        selection_kind: Some("Paragraph"),
        doc_kinds: kinds_b,
        export_format: Some("html"),
    };
    assert_eq!(
        visible_ids(&ctx_b),
        vec![id("always"), id("table_only")],
        "上下文 B：同一命令表的可见集必须整体变化（heading/pdf 隐藏、table 出现）"
    );

    // 逐条求值入口内容等式：三种单谓词 × 两个上下文，无 when 恒 true。
    for (name, expected) in [
        ("always", [true, true]),
        ("heading_only", [true, false]),
        ("table_only", [false, true]),
        ("pdf_only", [true, false]),
    ] {
        assert_eq!(
            [
                command(name).when_satisfied(&ctx_a),
                command(name).when_satisfied(&ctx_b)
            ],
            expected,
            "命令 `{name}` 的 when 在上下文 A/B 下必须等于 {expected:?}"
        );
    }

    // 负控制：无 `when` 的命令在**任何**上下文（含全缺上下文）都恒在。
    for ctx in [WhenContext::default(), ctx_a, ctx_b] {
        assert!(
            command("always").when_satisfied(&ctx),
            "无 when 的插件命令在任何上下文下都必须恒可见（§2.2）"
        );
    }
    // 全缺上下文（Default）：三种谓词都取不到真值来源 → 恒假；无 when 仍恒真。
    assert_eq!(
        visible_ids(&WhenContext::default()),
        vec![id("always")],
        "全缺上下文下只剩无 when 的命令（三种谓词按 §2.2 求值为 false）"
    );

    // 空表：任何上下文都没有可执行命令（不 panic、不回落成内置命令）。
    let empty = PluginCommandTable::new();
    assert!(
        empty.visible_commands(&ctx_a).is_empty(),
        "空命令表不得凭空产生命令"
    );
}
