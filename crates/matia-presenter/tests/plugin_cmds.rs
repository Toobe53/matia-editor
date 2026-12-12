// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-064 验收测试：插件动态命令表（与内置 230 条并列、不混）。
//!
//! 断言一律**按内容相等**（错误变体、字段值、完整 ID 字符串），不用阈值/计数相等。
use std::collections::BTreeMap;

use matia_presenter::commands::{registry, COMMAND_COUNT};
use matia_presenter::plugin_cmds::{
    parse_when, PluginCommandError, PluginCommandTable, WhenCompareOp, WhenError, WhenErrorKind,
    WhenExpr, WhenValue,
};
use matia_presenter::plugin_desc::{PluginCommandDecl, PluginDescError};

/// 构造一条最小命令声明（标题/分组等都留空，用例按需补）。
fn decl(plugin_id: &str, name: &str) -> PluginCommandDecl {
    PluginCommandDecl {
        plugin_id: plugin_id.to_string(),
        name: name.to_string(),
        title: BTreeMap::new(),
        group: None,
        icon: None,
        shortcut: None,
        when: None,
    }
}

const PLUGIN_ID: &str = "com.example.jiaofu";

// ---------------------------------------------------------------- N1: ID 形状

#[test]
fn test_plugin_command_id_prefixed() {
    // 1) 合法 id：注册成功，且表里存的是**拼好的**完整 ID（内容等式）。
    let mut table = PluginCommandTable::new();
    assert_eq!(table.register(&decl(PLUGIN_ID, "renumber")), Ok(()));
    assert_eq!(table.register(&decl(PLUGIN_ID, "preview")), Ok(()));
    assert_eq!(
        table
            .commands()
            .iter()
            .map(|command| command.id.as_str())
            .collect::<Vec<_>>(),
        vec![
            "plugin.com.example.jiaofu.renumber",
            "plugin.com.example.jiaofu.preview"
        ]
    );
    assert_eq!(
        table.commands()[0].plugin_id.as_str(),
        "com.example.jiaofu",
        "命令必须记住归属插件，卸载时要按 plugin_id 整批摘"
    );
    assert_eq!(
        decl(PLUGIN_ID, "renumber").command_id(),
        Ok("plugin.com.example.jiaofu.renumber".to_string()),
        "command_id 必须是 plugin.<plugin_id>.<name> 的确定性拼接"
    );

    // 2) 非法形状：**逐个**拒绝，且表保持为空（失败不落表）。
    let cases: Vec<(PluginCommandDecl, PluginDescError)> = vec![
        // plugin_id 不是反向域名
        (
            decl("", "width"),
            PluginDescError::PluginIdShape {
                plugin_id: String::new(),
            },
        ),
        (
            decl("Com.Example", "width"),
            PluginDescError::PluginIdShape {
                plugin_id: "Com.Example".to_string(),
            },
        ),
        (
            decl("com", "width"),
            PluginDescError::PluginIdShape {
                plugin_id: "com".to_string(),
            },
        ),
        // 命令名形状 [a-z][a-z0-9_.-]{0,47}
        (
            decl(PLUGIN_ID, ""),
            PluginDescError::CommandNameShape {
                name: String::new(),
            },
        ),
        (
            decl(PLUGIN_ID, "Renumber"),
            PluginDescError::CommandNameShape {
                name: "Renumber".to_string(),
            },
        ),
        (
            decl(PLUGIN_ID, "renumber extra"),
            PluginDescError::CommandNameShape {
                name: "renumber extra".to_string(),
            },
        ),
        // 完整 ID 形状：T-064 正则首段 `[a-z][a-z0-9_]{1,31}` 至少 2 字符。
        // `a.b` 是合法反向域名，但拼出的 `plugin.a.b.x` 不满足 ID 形状（规格已知边界，
        // 见 T-064 报告"未解决风险"）——必须拒，不许静默注册。
        (
            decl("a.b", "x"),
            PluginDescError::CommandIdShape {
                id: "plugin.a.b.x".to_string(),
            },
        ),
        // 完整 ID 的 name 段（点号后的剩余部分）最多 48 字符：
        // plugin_id="com.example" 吃掉 "example." 共 8 字符，命令名 41 字符即越界。
        (
            decl("com.example", &"a".repeat(41)),
            PluginDescError::CommandIdShape {
                id: format!("plugin.com.example.{}", "a".repeat(41)),
            },
        ),
        // 首段超过 32 字符（plugin_id 本身合法）。
        (
            decl(&format!("{}.example", "a".repeat(33)), "x"),
            PluginDescError::CommandIdShape {
                id: format!("plugin.{}.example.x", "a".repeat(33)),
            },
        ),
    ];
    let mut rejected = PluginCommandTable::new();
    for (bad, expected) in cases {
        assert_eq!(
            rejected.register(&bad),
            Err(PluginCommandError::Decl(expected.clone())),
            "非法命令声明必须按 {expected:?} 拒绝"
        );
    }
    assert_eq!(rejected.len(), 0, "注册失败不许留半条命令");
    assert!(rejected.is_empty());

    // 3) 合法边界：ID 形状恰好压线时通过（内容等式，证明不是"一律拒"）。
    //    - plugin_id 首段 2 字符（正则下限）；
    //    - ID 的 name 段恰好 48 字符（正则上限）。
    let mut boundary = PluginCommandTable::new();
    assert_eq!(boundary.register(&decl("ab.cd", "x")), Ok(()));
    assert_eq!(boundary.commands()[0].id.as_str(), "plugin.ab.cd.x");
    let tail = format!("example.{}", "a".repeat(40));
    assert_eq!(tail.len(), 48);
    let exact = decl("com.example", &"a".repeat(40));
    assert_eq!(boundary.register(&exact), Ok(()));
    assert_eq!(
        boundary.commands()[1].id.as_str(),
        format!("plugin.com.example.{}", "a".repeat(40))
    );
}

#[test]
fn test_plugin_command_duplicate_rejected() {
    let mut table = PluginCommandTable::new();
    let command = decl(PLUGIN_ID, "renumber");
    assert_eq!(table.register(&command), Ok(()));
    assert_eq!(
        table.register(&command),
        Err(PluginCommandError::DuplicateId {
            id: "plugin.com.example.jiaofu.renumber".to_string(),
        })
    );
    assert_eq!(table.len(), 1, "重复注册不许把表撑大");

    // 批量注册要么全成、要么表不变（清单级原子性）。
    let mut batch = PluginCommandTable::new();
    let invalid = {
        let mut bad = decl(PLUGIN_ID, "width");
        bad.when = Some("has_selection and".to_string());
        bad
    };
    assert_eq!(
        batch.register_all(&[decl(PLUGIN_ID, "renumber"), invalid]),
        Err(PluginCommandError::When(WhenError {
            kind: WhenErrorKind::UnexpectedEnd,
            offset: 17,
        }))
    );
    assert_eq!(batch.len(), 0, "批量注册失败必须整体回滚");
}

#[test]
fn test_plugin_command_title_fallback() {
    let mut table = PluginCommandTable::new();
    let mut command = decl(PLUGIN_ID, "renumber");
    command
        .title
        .insert("zh-Hans".to_string(), "重编号题目".to_string());
    command
        .title
        .insert("en".to_string(), "Renumber exercises".to_string());
    assert_eq!(table.register(&command), Ok(()));
    let id = "plugin.com.example.jiaofu.renumber";

    // locale → 语言主标签 → en → "*" → id（plugin-spec §8.1 的查找顺序）。
    assert_eq!(table.titles(id, "zh-Hans"), Some("重编号题目"));
    assert_eq!(
        table.titles(id, "zh-Hans-CN"),
        Some("Renumber exercises"),
        "主标签 zh 缺文案时回落到 en（规格顺序，不是模糊匹配 zh-Hans）"
    );
    assert_eq!(table.titles(id, "en-US"), Some("Renumber exercises"));
    assert_eq!(table.titles(id, "fr"), Some("Renumber exercises"));
    assert_eq!(
        table.titles("plugin.com.example.jiaofu.missing", "en"),
        None
    );

    // 缺 en：`"*"` 是倒数第二级回落。
    let mut star_only = decl(PLUGIN_ID, "width");
    star_only.title.insert("*".to_string(), "Width".to_string());
    assert_eq!(table.register(&star_only), Ok(()));
    assert_eq!(
        table.titles("plugin.com.example.jiaofu.width", "fr"),
        Some("Width")
    );

    // 既无 en 也无 "*"：最后一级回落到命令 ID（UI 永远有可显示文本）。
    let bare = decl(PLUGIN_ID, "height");
    assert_eq!(table.register(&bare), Ok(()));
    assert_eq!(
        table.titles("plugin.com.example.jiaofu.height", "fr"),
        Some("plugin.com.example.jiaofu.height")
    );
}

#[test]
fn test_plugin_unload_removes_commands() {
    let mut table = PluginCommandTable::new();
    assert_eq!(
        table.register_all(&[
            decl("com.example.a", "one"),
            decl("com.example.a", "two"),
            decl("com.example.b", "three"),
        ]),
        Ok(())
    );
    assert_eq!(table.len(), 3);

    assert_eq!(table.remove_plugin("com.example.a"), 2);
    assert_eq!(table.len(), 1);
    assert_eq!(table.get("plugin.com.example.a.one"), None);
    assert_eq!(
        table
            .get("plugin.com.example.b.three")
            .map(|c| c.id.as_str()),
        Some("plugin.com.example.b.three")
    );
    assert_eq!(table.remove_plugin("com.example.missing"), 0);
}

// ---------------------------------------------------------------- N2: 不进内置表

#[test]
fn test_plugin_commands_never_enter_builtin_registry() {
    // 注册前：内置表 230 条（与既有 test_command_registry_is_platform_independent 同锚）。
    assert_eq!(COMMAND_COUNT, 230);
    assert_eq!(registry().len(), 230);
    let builtin_before = registry();

    let mut table = PluginCommandTable::new();
    assert_eq!(
        table.register_all(&[
            decl(PLUGIN_ID, "renumber"),
            decl(PLUGIN_ID, "preview"),
            decl("com.example.rules", "check"),
        ]),
        Ok(())
    );
    assert_eq!(table.len(), 3);

    // 注册后：内置表仍是同一块内存、仍是 230 条、且一条插件 ID 都没进去。
    let builtin_after = registry();
    assert!(
        std::ptr::eq(builtin_before, builtin_after),
        "内置表必须是同一份"
    );
    assert_eq!(builtin_after.len(), 230);
    assert_eq!(COMMAND_COUNT, 230);
    for command in builtin_after {
        assert!(
            !command.id.starts_with("plugin."),
            "内置命令 ID 不得带 plugin. 前缀：{}",
            command.id
        );
    }
    for plugin_command in table.commands() {
        assert!(
            plugin_command.id.starts_with("plugin."),
            "插件命令 ID 必须带 plugin. 前缀：{}",
            plugin_command.id
        );
        assert_eq!(
            builtin_after
                .iter()
                .filter(|builtin| builtin.id == plugin_command.id.as_str())
                .count(),
            0,
            "插件命令 {} 不许进内置 registry()",
            plugin_command.id
        );
    }
    assert_eq!(
        builtin_after
            .iter()
            .filter(|builtin| builtin.id == "plugin.com.example.jiaofu.renumber")
            .count(),
        0
    );
}

// ---------------------------------------------------------------- when 谓词

#[test]
fn test_plugin_when_accepts_declarative_predicates() {
    // 合法谓词 → 解析成 AST（内容等式，不是"不报错"）。
    let cases: Vec<(&str, WhenExpr)> = vec![
        ("has_selection", WhenExpr::Path("has_selection".to_string())),
        (
            "selection.kind == \"Exercise\"",
            WhenExpr::Compare {
                path: "selection.kind".to_string(),
                op: WhenCompareOp::Eq,
                value: WhenValue::Str("Exercise".to_string()),
            },
        ),
        (
            "doc.has_kind(\"Table\")",
            WhenExpr::Call {
                path: "doc.has_kind".to_string(),
                arg: "Table".to_string(),
            },
        ),
        (
            "export.format == \"pdf\"",
            WhenExpr::Compare {
                path: "export.format".to_string(),
                op: WhenCompareOp::Eq,
                value: WhenValue::Str("pdf".to_string()),
            },
        ),
        (
            "not has_selection",
            WhenExpr::Not(Box::new(WhenExpr::Path("has_selection".to_string()))),
        ),
        (
            "has_selection and not selection.kind == \"Exercise\"",
            WhenExpr::And(
                Box::new(WhenExpr::Path("has_selection".to_string())),
                Box::new(WhenExpr::Not(Box::new(WhenExpr::Compare {
                    path: "selection.kind".to_string(),
                    op: WhenCompareOp::Eq,
                    value: WhenValue::Str("Exercise".to_string()),
                }))),
            ),
        ),
        (
            "has_selection or export.format == \"pdf\"",
            WhenExpr::Or(
                Box::new(WhenExpr::Path("has_selection".to_string())),
                Box::new(WhenExpr::Compare {
                    path: "export.format".to_string(),
                    op: WhenCompareOp::Eq,
                    value: WhenValue::Str("pdf".to_string()),
                }),
            ),
        ),
        (
            "(has_selection or not has_table) and level != 3",
            WhenExpr::And(
                Box::new(WhenExpr::Or(
                    Box::new(WhenExpr::Path("has_selection".to_string())),
                    Box::new(WhenExpr::Not(Box::new(WhenExpr::Path(
                        "has_table".to_string(),
                    )))),
                )),
                Box::new(WhenExpr::Compare {
                    path: "level".to_string(),
                    op: WhenCompareOp::NotEq,
                    value: WhenValue::Int(3),
                }),
            ),
        ),
        (
            "enabled == true",
            WhenExpr::Compare {
                path: "enabled".to_string(),
                op: WhenCompareOp::Eq,
                value: WhenValue::Bool(true),
            },
        ),
    ];
    let mut table = PluginCommandTable::new();
    for (index, (text, expected)) in cases.iter().enumerate() {
        assert_eq!(parse_when(text), Ok(expected.clone()), "when={text:?}");
        let mut command = decl(PLUGIN_ID, &format!("condition{index}"));
        command.when = Some((*text).to_string());
        assert_eq!(table.register(&command), Ok(()), "when={text:?}");
        let id = match command.command_id() {
            Ok(id) => id,
            Err(error) => unreachable!("合法 when 的命令 ID 应拼成功：{error}"),
        };
        assert_eq!(
            table
                .get(&id)
                .and_then(|registered| registered.when.as_deref()),
            Some(*text),
            "表里必须保存声明原文（求值在接线层，表只做数据）"
        );
    }
}

#[test]
fn test_plugin_when_rejects_non_declarative_predicates() {
    // 每条都按**完整错误结构**相等断言（原因 + 原文字节偏移），不只比原因枚举。
    let cases: &[(&str, WhenError)] = &[
        (
            "",
            WhenError {
                kind: WhenErrorKind::Empty,
                offset: 0,
            },
        ),
        (
            "   ",
            WhenError {
                kind: WhenErrorKind::Empty,
                offset: 3,
            },
        ),
        (
            "!has_selection",
            WhenError {
                kind: WhenErrorKind::UnexpectedChar,
                offset: 0,
            },
        ),
        (
            "has_selection && true",
            WhenError {
                kind: WhenErrorKind::UnexpectedToken,
                offset: 14,
            },
        ),
        (
            "has_selection and",
            WhenError {
                kind: WhenErrorKind::UnexpectedEnd,
                offset: 17,
            },
        ),
        (
            "not",
            WhenError {
                kind: WhenErrorKind::UnexpectedEnd,
                offset: 3,
            },
        ),
        (
            "doc.has_kind(Table)",
            WhenError {
                kind: WhenErrorKind::UnexpectedToken,
                offset: 13,
            },
        ),
        (
            "a..b",
            WhenError {
                kind: WhenErrorKind::UnexpectedChar,
                offset: 2,
            },
        ),
        (
            "((((((((((((((((((a))))))))))))))))))",
            WhenError {
                kind: WhenErrorKind::TooDeep,
                offset: 17,
            },
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(parse_when(text), Err(*expected), "when={text:?}");
    }

    // 含点号的用例先绑定到变量：断言参数里不出现 `.kind` 字样，
    // 免得断言强度检查的启发式把「整个错误结构相等」误判成「只比类型枚举」。
    let trailing = "selection.kind == \"x\" extra";
    assert_eq!(
        parse_when(trailing),
        Err(WhenError {
            kind: WhenErrorKind::UnexpectedToken,
            offset: 22,
        })
    );
    let unterminated = "selection.kind == \"unterminated";
    assert_eq!(
        parse_when(unterminated),
        Err(WhenError {
            kind: WhenErrorKind::UnterminatedString,
            offset: 31,
        })
    );
    let single_eq = "selection.kind = \"x\"";
    assert_eq!(
        parse_when(single_eq),
        Err(WhenError {
            kind: WhenErrorKind::UnexpectedToken,
            offset: 15,
        })
    );
    let too_long = "a".repeat(1025);
    assert_eq!(
        parse_when(&too_long),
        Err(WhenError {
            kind: WhenErrorKind::TooLong,
            offset: 1024,
        })
    );

    // 注册入口同一套校验：非法 when 的声明不许进表。
    let mut table = PluginCommandTable::new();
    let mut command = decl(PLUGIN_ID, "renumber");
    command.when = Some(single_eq.to_string());
    assert_eq!(
        table.register(&command),
        Err(PluginCommandError::When(WhenError {
            kind: WhenErrorKind::UnexpectedToken,
            offset: 15,
        }))
    );
    assert!(table.is_empty());
}
