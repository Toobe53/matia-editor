// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 插件 UI 描述符（新增 B 第一阶段）验收测试：
//! 12 token 主题 / 菜单 / 工具栏的**严格校验**与**主题合并**。
//!
//! 契约：`docs/dev/plugin-ui-extension.md` §1（数据形状）、§2（严格校验）、§3（权限）、
//! §4.4（主题合并顺序）、§6（测试清单）；ADR-0022。
//!
//! 断言一律**按内容相等**（字段值、错误码数字、逐 token 颜色），不用"只测不崩"的计数断言。
//! 测试名与任务书/规格 §6 对齐：`test_ui_*` 前缀。

use std::collections::BTreeMap;

use matia_presenter::commands::registry;
use matia_presenter::plugin_cmds::{parse_when, PluginCommandTable};
use matia_presenter::plugin_desc::PluginCommandDecl;
use matia_presenter::ui_desc::{
    merge_theme, parse_ui_contribution, parse_ui_when, MenuSlot, Rgba, ThemeBase,
    ThemeContribution, ThemeTokenName, ThemeTokens, ToolbarLabel, UiErrorCode, UiValidationContext,
    UiWhenError, MAX_UI_DESCRIPTOR_BYTES, MAX_UI_ICON_NAME_CHARS, MAX_UI_MENU_ITEMS, MAX_UI_THEMES,
    MAX_UI_THEME_NAME_CHARS, MAX_UI_TITLE_CHARS, MAX_UI_TOOLBAR_BUTTONS, MAX_UI_WHEN_BYTES,
    THEME_TOKEN_COUNT, THEME_TOKEN_NAMES, UI_ICON_WHITELIST, UI_ORDER_DEFAULT, UI_ORDER_MAX,
    UI_ORDER_MIN,
};

const PLUGIN_ID: &str = "com.example.jiaofu";

// ─────────────────────────────────────────────────────────────────────────────
// 夹具（全部用公开 API 构造，不反射内部实现）
// ─────────────────────────────────────────────────────────────────────────────

/// 已授权 `ui.menu` 的上下文（测试里的"正常路径"）。
fn granted_context() -> UiValidationContext<'static> {
    UiValidationContext::new(PLUGIN_ID).with_ui_menu_granted(true)
}

/// 注册一条插件命令，返回可被 UI 描述符引用的命令表。
fn plugin_commands() -> PluginCommandTable {
    let mut table = PluginCommandTable::new();
    let decl = PluginCommandDecl {
        plugin_id: PLUGIN_ID.to_string(),
        name: "renumber".to_string(),
        title: BTreeMap::new(),
        group: None,
        icon: None,
        shortcut: None,
        when: None,
    };
    table.register(&decl).expect("夹具：插件命令应能注册");
    table
}

/// 内置命令 id 取注册表里的真实条目（今天内置表是 `group.cmdNN` 的合成 id，
/// 校验器按 `commands::registry()` 的**内容**判定，所以真名表上线后本测试不需要改）。
fn builtin_command_id() -> String {
    registry()
        .first()
        .expect("内置命令表不应为空")
        .id
        .to_string()
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Rgba {
    Rgba { r, g, b, a }
}

/// 一条合法菜单项 JSON（title 只给 `en`；slot=tools）。
fn menu_item(id: &str, command: &str) -> String {
    format!(r#"{{"id":"{id}","title":{{"en":"Renumber"}},"command":"{command}","slot":"tools"}}"#)
}

fn menu_doc(items: &[String]) -> String {
    format!(r#"{{"schema":"matia.ui/1","menus":[{}]}}"#, items.join(","))
}

/// 一条合法工具栏按钮 JSON。
fn toolbar_item(id: &str, command: &str, icon: &str) -> String {
    format!(r#"{{"id":"{id}","command":"{command}","title":{{"en":"Renumber"}},"icon":"{icon}"}}"#)
}

fn toolbar_doc(items: &[String]) -> String {
    format!(
        r#"{{"schema":"matia.ui/1","toolbar":[{}]}}"#,
        items.join(",")
    )
}

/// 主题 token 对象：`[(token 名, 颜色)]`。
fn tokens_json(tokens: &[(&str, &str)]) -> String {
    let body = tokens
        .iter()
        .map(|(name, color)| format!(r#""{name}":"{color}""#))
        .collect::<Vec<_>>()
        .join(",");
    format!("{{{body}}}")
}

fn theme_json(id: &str, base: &str, tokens: &str) -> String {
    format!(r#"{{"id":"{id}","name":{{"en":"Jiaofu Slate"}},"base":"{base}","tokens":{tokens}}}"#)
}

fn theme_doc(themes: &[String]) -> String {
    format!(
        r#"{{"schema":"matia.theme/1","themes":[{}]}}"#,
        themes.join(",")
    )
}

/// §1.3 示例里的 12 个 token 值（与 spec 的 JSON 示例逐字相同）。
const SPEC_TOKEN_VALUES: [(&str, &str); 12] = [
    ("ui.bg.window", "#F5F5F2"),
    ("ui.bg.panel", "#ECECE8"),
    ("ui.bg.canvas", "#D8D8D2"),
    ("ui.fg.primary", "#1F2328"),
    ("ui.fg.secondary", "#57606A"),
    ("ui.fg.disabled", "#8C959F"),
    ("ui.accent", "#0969DA"),
    ("ui.selection", "#0969DA26"),
    ("ui.border", "#D0D7DE"),
    ("ui.focus", "#0969DA"),
    ("ui.caret", "#0969DA"),
    ("ui.status", "#57606A"),
];

fn spec_token_color(name: &str) -> Rgba {
    let (_, hex) = SPEC_TOKEN_VALUES
        .iter()
        .find(|(token, _)| *token == name)
        .expect("夹具：12 个 token 必须齐全");
    Rgba::parse(hex).expect("夹具：spec 示例颜色必须可解析")
}

/// 合成的 `base` 主题（**不是**内置亮色的真值——内置颜色归桌面壳 UI 线；本测试只需要
/// 12 个互不相同的值来验证"覆盖/继承"的逐 token 等式）。
fn synthetic_base() -> ThemeTokens {
    ThemeTokens {
        bg_window: rgba(0x10, 0x11, 0x12, 0xFF),
        bg_panel: rgba(0x20, 0x21, 0x22, 0xFF),
        bg_canvas: rgba(0x30, 0x31, 0x32, 0xFF),
        fg_primary: rgba(0x40, 0x41, 0x42, 0xFF),
        fg_secondary: rgba(0x50, 0x51, 0x52, 0xFF),
        fg_disabled: rgba(0x60, 0x61, 0x62, 0x80),
        accent: rgba(0x70, 0x71, 0x72, 0xFF),
        selection: rgba(0x80, 0x81, 0x82, 0x26),
        border: rgba(0x90, 0x91, 0x92, 0xFF),
        focus: rgba(0xA0, 0xA1, 0xA2, 0xFF),
        caret: rgba(0xB0, 0xB1, 0xB2, 0xFF),
        status: rgba(0xC0, 0xC1, 0xC2, 0xFF),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// §6-9：主题 token 白名单（12 token 逐项生效；未知 token / 非法颜色 → 拒该套）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_ui_theme_token_whitelist() {
    // 1) 12 个名字与 spec §1.3 逐字一致，且枚举与常量表一一对应（desktop 侧契约）。
    let spec_names = [
        "ui.bg.window",
        "ui.bg.panel",
        "ui.bg.canvas",
        "ui.fg.primary",
        "ui.fg.secondary",
        "ui.fg.disabled",
        "ui.accent",
        "ui.selection",
        "ui.border",
        "ui.focus",
        "ui.caret",
        "ui.status",
    ];
    assert_eq!(
        THEME_TOKEN_NAMES, spec_names,
        "12 个 token 名字必须与 §1.3 逐字一致"
    );
    assert_eq!(THEME_TOKEN_COUNT, 12);
    assert_eq!(ThemeTokenName::ALL.len(), THEME_TOKEN_COUNT);
    for (index, token) in ThemeTokenName::ALL.iter().enumerate() {
        assert_eq!(token.as_str(), THEME_TOKEN_NAMES[index]);
    }

    // 2) 12 token 全给 → 逐 token 生效（内容等式，不是"解析成功"）。
    let all = tokens_json(&SPEC_TOKEN_VALUES);
    let doc = theme_doc(&[theme_json(
        "plugin.com.example.jiaofu.theme.slate",
        "light",
        &all,
    )]);
    let contribution =
        parse_ui_contribution(&doc, &granted_context()).expect("12 token 全给应通过");
    assert_eq!(contribution.rejected.len(), 0, "合法主题不应产生 rejected");
    assert_eq!(contribution.themes.len(), 1);
    let theme = &contribution.themes[0];
    assert_eq!(
        theme.id, "plugin.com.example.jiaofu.theme.slate",
        "主题 id 必须原样保留"
    );
    assert_eq!(theme.base, ThemeBase::Light);
    assert_eq!(
        theme.tokens.len(),
        THEME_TOKEN_COUNT,
        "12 个 token 必须全部生效"
    );
    for token in ThemeTokenName::ALL {
        let expected = spec_token_color(token.as_str());
        assert_eq!(
            theme.tokens.get(&token).copied(),
            Some(expected),
            "token {} 的生效值必须等于 spec 示例颜色",
            token.as_str()
        );
    }
    // alpha 通道单独点名（`#RRGGBBAA` 的 8 位形式真的解析了 alpha，不是被截断）。
    assert_eq!(
        theme.tokens.get(&ThemeTokenName::Selection).copied(),
        Some(rgba(0x09, 0x69, 0xDA, 0x26))
    );

    // 3) 颜色三种形态 + 大小写（`#RGB` 展开为 nibble*17）。
    assert_eq!(Rgba::parse("#f00"), Some(rgba(0xFF, 0x00, 0x00, 0xFF)));
    assert_eq!(Rgba::parse("#0969dA"), Some(rgba(0x09, 0x69, 0xDA, 0xFF)));
    assert_eq!(Rgba::parse("#0969DA26"), Some(rgba(0x09, 0x69, 0xDA, 0x26)));

    // 4) 非法颜色逐例 → 拒该套（`red` / `#12` / `rgb(…)` / 长度不对 / 非 hex / 缺 #）。
    for bad_color in [
        "red",
        "#12",
        "rgb(9,105,218)",
        "#12345",
        "#GGGGGG",
        "0969DA",
    ] {
        let doc = theme_doc(&[theme_json(
            "plugin.com.example.jiaofu.theme.slate",
            "light",
            &tokens_json(&[("ui.accent", bad_color)]),
        )]);
        let contribution = parse_ui_contribution(&doc, &granted_context())
            .expect("非法颜色只拒该套，不让整份解析失败");
        assert_eq!(
            contribution.themes.len(),
            0,
            "非法颜色 `{bad_color}` 必须拒该套"
        );
        assert_eq!(contribution.rejected.len(), 1);
        assert_eq!(
            contribution.rejected[0].code,
            UiErrorCode::DescriptorInvalid
        );
        assert_eq!(
            contribution.rejected[0].item_id.as_deref(),
            Some("plugin.com.example.jiaofu.theme.slate")
        );
        assert!(
            contribution.rejected[0].detail.contains("颜色"),
            "detail 必须点名颜色问题：{}",
            contribution.rejected[0].detail
        );
    }

    // 5) 未知 token 逐例 → 拒该套（v1 只允许 12 个名字）。
    for bad_token in [
        "ui.bg",
        "ui.accent.extra",
        "accent",
        "UI.ACCENT",
        "ui.shadow",
    ] {
        let doc = theme_doc(&[theme_json(
            "plugin.com.example.jiaofu.theme.slate",
            "light",
            &tokens_json(&[("ui.accent", "#0969DA"), (bad_token, "#FFFFFF")]),
        )]);
        let contribution = parse_ui_contribution(&doc, &granted_context())
            .expect("未知 token 只拒该套，不让整份解析失败");
        assert_eq!(
            contribution.themes.len(),
            0,
            "未知 token `{bad_token}` 必须拒该套"
        );
        assert_eq!(contribution.rejected.len(), 1);
        assert_eq!(
            contribution.rejected[0].code,
            UiErrorCode::DescriptorInvalid
        );
        assert!(
            contribution.rejected[0].detail.contains("未知主题 token"),
            "detail 必须点名未知 token：{}",
            contribution.rejected[0].detail
        );
    }

    // 6) tokens 为空对象 → 拒该套（"至少 1 个"，§1.3）。
    let doc = theme_doc(&[theme_json(
        "plugin.com.example.jiaofu.theme.slate",
        "light",
        "{}",
    )]);
    let contribution = parse_ui_contribution(&doc, &granted_context())
        .expect("空 tokens 只拒该套，不让整份解析失败");
    assert_eq!(contribution.themes.len(), 0);
    assert_eq!(contribution.rejected.len(), 1);
    assert_eq!(
        contribution.rejected[0].code,
        UiErrorCode::DescriptorInvalid,
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// §6-10 + §4.4：主题合并顺序（覆盖 == 贡献值；未覆盖 == base，逐 token 等式）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_ui_theme_merge_order() {
    // 1) 端到端：合法主题 JSON → 类型化 → 合到合成 base 上，覆盖 `ui.accent` 与 `ui.caret`。
    let base = synthetic_base();
    let override_accent = rgba(0x09, 0x69, 0xDA, 0xFF);
    let override_caret = rgba(0x0E, 0x63, 0x9C, 0xFF);
    let doc = theme_doc(&[theme_json(
        "plugin.com.example.jiaofu.theme.slate",
        "light",
        &tokens_json(&[("ui.accent", "#0969DA"), ("ui.caret", "#0E639C")]),
    )]);
    let contribution = parse_ui_contribution(&doc, &granted_context()).expect("合法主题应通过");
    let theme = &contribution.themes[0];
    let merged = merge_theme(&base, theme);

    // 覆盖的 token：生效值 == 贡献值（逐 token，内容等式）。
    assert_eq!(merged.get(ThemeTokenName::Accent), override_accent);
    assert_eq!(merged.get(ThemeTokenName::Caret), override_caret);

    // 未覆盖的 token：逐 token == base（10 个，每个都断言；不是只比一个）。
    let mut inherited = 0usize;
    for token in ThemeTokenName::ALL {
        if theme.tokens.contains_key(&token) {
            continue;
        }
        inherited += 1;
        assert_eq!(
            merged.get(token),
            base.get(token),
            "未覆盖 token {} 必须逐字继承 base",
            token.as_str()
        );
    }
    assert_eq!(
        inherited,
        THEME_TOKEN_COUNT - 2,
        "恰好 10 个 token 未被覆盖"
    );

    // 2) `base` 入参不被原地修改（merge 返回新值）。
    assert_eq!(
        base.get(ThemeTokenName::Accent),
        rgba(0x70, 0x71, 0x72, 0xFF)
    );
    assert_eq!(
        base.get(ThemeTokenName::Caret),
        rgba(0xB0, 0xB1, 0xB2, 0xFF)
    );

    // 3) 负控制——"只覆盖、不删除"：空 tokens 的贡献合并后，12 个 token 全部 == base。
    let empty = ThemeContribution {
        id: "plugin.com.example.jiaofu.theme.empty".to_string(),
        name: BTreeMap::new(),
        base: ThemeBase::Light,
        tokens: BTreeMap::new(),
    };
    let merged_empty = merge_theme(&base, &empty);
    for token in ThemeTokenName::ALL {
        assert_eq!(
            merged_empty.get(token),
            base.get(token),
            "合并不能删除/重置任何 token（{}）",
            token.as_str()
        );
    }

    // 4) 全 12 覆盖 → 全部 == 贡献值（逐 token）。
    let mut full_tokens = BTreeMap::new();
    for (index, token) in ThemeTokenName::ALL.iter().enumerate() {
        full_tokens.insert(*token, rgba(index as u8 + 1, 0xAA, 0xBB, 0xFF));
    }
    let full = ThemeContribution {
        id: "plugin.com.example.jiaofu.theme.full".to_string(),
        name: BTreeMap::new(),
        base: ThemeBase::Dark,
        tokens: full_tokens,
    };
    let merged_full = merge_theme(&base, &full);
    for token in ThemeTokenName::ALL {
        assert_eq!(
            merged_full.get(token),
            full.tokens[&token],
            "全量覆盖时 {} 必须等于贡献值",
            token.as_str()
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// §6-4：未知命令 id → 拒该条；已知内置/插件命名空间命令 → 过
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_ui_menu_unknown_command_rejected() {
    let table = plugin_commands();
    let context = granted_context().with_plugin_commands(&table);
    let builtin = builtin_command_id();

    // 1) 已注册内置命令 → 过（命令 id 原样保留，点击时宿主按它执行）。
    let doc = menu_doc(&[menu_item(
        "plugin.com.example.jiaofu.menu.builtin",
        &builtin,
    )]);
    let contribution = parse_ui_contribution(&doc, &context).expect("引用内置命令应通过（§1.1）");
    assert_eq!(contribution.rejected.len(), 0);
    assert_eq!(contribution.menus.len(), 1);
    assert_eq!(contribution.menus[0].command, builtin);

    // 2) 已注册插件命名空间命令 → 过。
    let plugin_command = "plugin.com.example.jiaofu.renumber";
    let doc = menu_doc(&[menu_item(
        "plugin.com.example.jiaofu.menu.renumber",
        plugin_command,
    )]);
    let contribution =
        parse_ui_contribution(&doc, &context).expect("引用已注册插件命令应通过（§1.1）");
    assert_eq!(contribution.rejected.len(), 0);
    assert_eq!(contribution.menus.len(), 1);
    assert_eq!(contribution.menus[0].command, plugin_command);

    // 3) 未知命令 id（同插件前缀也不认，必须真注册过）→ 拒该条，合法条仍生效。
    let unknown = "plugin.com.example.jiaofu.not_registered";
    let doc = menu_doc(&[
        menu_item("plugin.com.example.jiaofu.menu.ok", &builtin),
        menu_item("plugin.com.example.jiaofu.menu.bad", unknown),
    ]);
    let contribution = parse_ui_contribution(&doc, &context).expect("单条命令非法只拒该条（§2.1）");
    assert_eq!(contribution.menus.len(), 1, "合法条目必须仍然生效");
    assert_eq!(
        contribution.menus[0].id,
        "plugin.com.example.jiaofu.menu.ok"
    );
    assert_eq!(contribution.rejected.len(), 1);
    assert_eq!(
        contribution.rejected[0].code,
        UiErrorCode::DescriptorInvalid
    );
    assert_eq!(
        contribution.rejected[0].item_id.as_deref(),
        Some("plugin.com.example.jiaofu.menu.bad")
    );
    assert!(
        contribution.rejected[0].detail.contains("未注册"),
        "detail 必须点名未注册命令：{}",
        contribution.rejected[0].detail
    );

    // 4) 没有挂插件命令表时，插件命令 id 一律拒（上下文决定"已注册"集合）。
    let doc = menu_doc(&[menu_item(
        "plugin.com.example.jiaofu.menu.renumber",
        plugin_command,
    )]);
    let contribution =
        parse_ui_contribution(&doc, &granted_context()).expect("单条命令未知只拒该条（§2.1）");
    assert_eq!(contribution.menus.len(), 0);
    assert_eq!(contribution.rejected.len(), 1);
    assert_eq!(
        contribution.rejected[0].code,
        UiErrorCode::DescriptorInvalid
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// §6-5 / §2.4：icon 白名单
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_ui_icon_whitelist() {
    let context = granted_context();
    let builtin = builtin_command_id();

    // 1) 白名单 12 个名字逐个都过，且原样保留在类型化数据里。
    assert_eq!(UI_ICON_WHITELIST.len(), 12, "§2.4 建议首批 12 个 icon");
    for (index, icon) in UI_ICON_WHITELIST.iter().enumerate() {
        let id = format!("plugin.com.example.jiaofu.menu.icon{index}");
        let doc = menu_doc(&[format!(
            r#"{{"id":"{id}","title":{{"en":"Icon"}},"command":"{builtin}","slot":"tools","icon":"{icon}"}}"#
        )]);
        let contribution = parse_ui_contribution(&doc, &context)
            .unwrap_or_else(|error| panic!("白名单 icon `{icon}` 应通过：{error}"));
        assert_eq!(contribution.rejected.len(), 0);
        assert_eq!(contribution.menus.len(), 1);
        assert_eq!(contribution.menus[0].icon.as_deref(), Some(*icon));
    }

    // 2) 未知 icon / 路径 / URL / data URI → 拒该条。
    for bad in [
        "rocket",
        "../icons/rocket.svg",
        "https://example.com/icon.png",
        "data:image/png;base64,AAAA",
        "🛠",
    ] {
        let doc = menu_doc(&[format!(
            r#"{{"id":"plugin.com.example.jiaofu.menu.bad","title":{{"en":"Bad"}},"command":"{builtin}","slot":"tools","icon":"{bad}"}}"#
        )]);
        let contribution =
            parse_ui_contribution(&doc, &context).expect("未知 icon 只拒该条（§2.1）");
        assert_eq!(contribution.menus.len(), 0, "未知 icon `{bad}` 必须拒该条");
        assert_eq!(contribution.rejected.len(), 1);
        assert_eq!(
            contribution.rejected[0].code,
            UiErrorCode::DescriptorInvalid
        );
        assert!(
            contribution.rejected[0].detail.contains("icon"),
            "detail 必须点名 icon：{}",
            contribution.rejected[0].detail
        );
    }

    // 3) 工具栏 `icon` 必填（§1.2）：缺 icon → 拒该条；白名单内 → 过。
    let missing_icon = format!(
        r#"{{"id":"plugin.com.example.jiaofu.toolbar.one","command":"{builtin}","title":{{"en":"One"}}}}"#
    );
    let doc = toolbar_doc(&[missing_icon]);
    let contribution = parse_ui_contribution(&doc, &context).expect("缺 icon 只拒该条（§2.1）");
    assert_eq!(contribution.toolbar.len(), 0);
    assert_eq!(contribution.rejected.len(), 1);
    assert_eq!(
        contribution.rejected[0].code,
        UiErrorCode::DescriptorInvalid
    );

    let ok_icon = toolbar_item(
        "plugin.com.example.jiaofu.toolbar.numbering",
        &builtin,
        "numbering",
    );
    let doc = toolbar_doc(&[ok_icon]);
    let contribution = parse_ui_contribution(&doc, &context).expect("白名单 icon 的按钮应通过");
    assert_eq!(contribution.rejected.len(), 0);
    assert_eq!(contribution.toolbar.len(), 1);
    assert_eq!(contribution.toolbar[0].icon, "numbering");

    // 4) §2.3 的长度上限常量存在（名字长度上限；白名单本身更短，长度检查是纵深防御）。
    assert_eq!(MAX_UI_ICON_NAME_CHARS, 32);
}

// ─────────────────────────────────────────────────────────────────────────────
// §6-7 / §2.2：when 必须**复用** T-064 的解析器（同一实现，不是两套）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_ui_when_reuses_plugin_desc_parser() {
    // 1) §2.2 允许的 3 种单谓词：命令表解析器与 UI 校验器**都过**，且返回同一个 AST
    //    （`assert_eq!` 比较整个 AST —— 证明 UI 侧没有第二套解析器）。
    let allowed = [
        "selection.kind == \"Exercise\"",
        "doc.has_kind(\"Table\")",
        "export.format == \"pdf\"",
    ];
    for predicate in allowed {
        let command_ast = parse_when(predicate).expect("命令表解析器必须接受 3 种单谓词");
        let ui_ast = parse_ui_when(predicate).expect("UI 校验器必须接受 3 种单谓词");
        assert_eq!(
            ui_ast, command_ast,
            "UI 侧的 AST 必须与 T-064 解析器逐字段相等（同一实现）"
        );
    }

    // 2) 语法非法的 when：两条路径**都拒**，且 UI 错误里携带的是**同一个** WhenError
    //    （kind + 字节偏移逐字相等 —— 不是"另写一个解析器碰巧也报错"）。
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
            .unwrap_or_else(|| panic!("命令表解析器应拒绝 `{predicate}`"));
        let ui_error = parse_ui_when(predicate)
            .err()
            .unwrap_or_else(|| panic!("UI 校验器应拒绝 `{predicate}`"));
        assert_eq!(
            ui_error,
            UiWhenError::Syntax(command_error),
            "`{predicate}`：UI 错误必须原样携带 T-064 解析器的 WhenError"
        );
    }

    // 3) 语法合法但**不属于** §2.2 的 3 种单谓词：T-064 解析器接受，UI 侧按 §2.2 再收窄
    //    （有意的更严限制，不是两套语法）。
    let not_declarative = [
        "has_selection",
        "not has_selection",
        "selection.kind != \"Exercise\"",
        "doc.has_kind(\"Table\") and selection.kind == \"Exercise\"",
        "doc.has_kind(\"Table\") or export.format == \"pdf\"",
    ];
    for predicate in not_declarative {
        assert!(
            parse_when(predicate).is_ok(),
            "T-064 解析器语法上接受 `{predicate}`"
        );
        assert_eq!(
            parse_ui_when(predicate),
            Err(UiWhenError::NotSinglePredicate),
            "UI 侧必须按 §2.2 拒掉 `{predicate}`"
        );
    }

    // 4) 端到端：合法 when 原样进入菜单项；非法 when 只拒该条、合法条仍生效。
    let builtin = builtin_command_id();
    let valid = menu_doc(&[format!(
        r#"{{"id":"plugin.com.example.jiaofu.menu.valid","title":{{"en":"Valid"}},"command":"{builtin}","slot":"tools","when":"doc.has_kind(\"Table\")"}}"#
    )]);
    let contribution = parse_ui_contribution(&valid, &granted_context()).expect("合法 when 应通过");
    assert_eq!(contribution.menus.len(), 1);
    assert_eq!(
        contribution.menus[0].when.as_deref(),
        Some("doc.has_kind(\"Table\")"),
        "when 原文必须原样保存（求值在宿主侧，§2.2）"
    );

    let mixed = menu_doc(&[
        format!(
            r#"{{"id":"plugin.com.example.jiaofu.menu.ok","title":{{"en":"Ok"}},"command":"{builtin}","slot":"tools"}}"#
        ),
        format!(
            r#"{{"id":"plugin.com.example.jiaofu.menu.bad","title":{{"en":"Bad"}},"command":"{builtin}","slot":"tools","when":"has_selection && true"}}"#
        ),
    ]);
    let contribution =
        parse_ui_contribution(&mixed, &granted_context()).expect("非法 when 只拒该条（§2.1）");
    assert_eq!(contribution.menus.len(), 1);
    assert_eq!(contribution.rejected.len(), 1);
    assert_eq!(
        contribution.rejected[0].code,
        UiErrorCode::DescriptorInvalid
    );

    // 5) §2.3：UI 的 when 上限是 256 字节（比 T-064 解析器的 1024 更严）——
    //    256 字节合法谓词通过，257 字节拒该条。
    let prefix = "doc.has_kind(\"";
    let suffix = "\")";
    let fill_256 = "a".repeat(MAX_UI_WHEN_BYTES - prefix.len() - suffix.len());
    let predicate_256 = format!("{prefix}{fill_256}{suffix}");
    assert_eq!(predicate_256.len(), MAX_UI_WHEN_BYTES);
    assert!(
        parse_when(&predicate_256).is_ok(),
        "T-064 解析器接受 256 字节"
    );
    assert!(
        parse_ui_when(&predicate_256).is_ok(),
        "UI 上限恰好允许 256 字节"
    );

    let fill_257 = "a".repeat(MAX_UI_WHEN_BYTES + 1 - prefix.len() - suffix.len());
    let predicate_257 = format!("{prefix}{fill_257}{suffix}");
    assert_eq!(predicate_257.len(), MAX_UI_WHEN_BYTES + 1);
    assert_eq!(
        parse_ui_when(&predicate_257),
        Err(UiWhenError::TooLong {
            bytes: MAX_UI_WHEN_BYTES + 1
        })
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// §6-12 / §2.3：长度与数量上限（逐项钉住）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_ui_limits_are_pinned() {
    // 1) 常量即契约：逐项断言 spec §2.3 的数值。
    assert_eq!(MAX_UI_DESCRIPTOR_BYTES, 64 * 1024);
    assert_eq!(MAX_UI_MENU_ITEMS, 20);
    assert_eq!(MAX_UI_TOOLBAR_BUTTONS, 12);
    assert_eq!(MAX_UI_THEMES, 4);
    assert_eq!(MAX_UI_TITLE_CHARS, 64);
    assert_eq!(MAX_UI_THEME_NAME_CHARS, 40);
    assert_eq!(MAX_UI_WHEN_BYTES, 256);
    assert_eq!(MAX_UI_ICON_NAME_CHARS, 32);
    assert_eq!(UI_ORDER_DEFAULT, 100);
    assert_eq!(UI_ORDER_MIN, -1000);
    assert_eq!(UI_ORDER_MAX, 1000);
    assert_eq!(THEME_TOKEN_COUNT, 12);

    let context = granted_context();
    let builtin = builtin_command_id();

    // 2) 单份描述符 64 KiB：恰好 64 KiB 通过；+1 字节 → 整份 `MT-7025`。
    let base_doc = menu_doc(&[menu_item("plugin.com.example.jiaofu.menu.one", &builtin)]);
    let mut at_limit = base_doc.clone();
    at_limit.push_str(&" ".repeat(MAX_UI_DESCRIPTOR_BYTES - at_limit.len()));
    assert_eq!(at_limit.len(), MAX_UI_DESCRIPTOR_BYTES);
    parse_ui_contribution(&at_limit, &context).expect("恰好 64 KiB 必须通过");
    let mut over_limit = at_limit.clone();
    over_limit.push(' ');
    let error = parse_ui_contribution(&over_limit, &context).expect_err("+1 字节必须拒收");
    assert_eq!(error.code(), 7025);
    assert_eq!(error.code_str(), "MT-7025");

    // 3) 菜单 20 项通过、21 项 → 整份 `MT-7025`。
    let menus_20 = (0..MAX_UI_MENU_ITEMS)
        .map(|index| {
            menu_item(
                &format!("plugin.com.example.jiaofu.menu.m{index:02}"),
                &builtin,
            )
        })
        .collect::<Vec<_>>();
    let doc = menu_doc(&menus_20);
    let contribution = parse_ui_contribution(&doc, &context).expect("20 项菜单必须通过");
    assert_eq!(contribution.menus.len(), MAX_UI_MENU_ITEMS);
    let mut menus_21 = menus_20.clone();
    menus_21.push(menu_item(
        "plugin.com.example.jiaofu.menu.overflow",
        &builtin,
    ));
    let error =
        parse_ui_contribution(&menu_doc(&menus_21), &context).expect_err("21 项菜单必须整份拒收");
    assert_eq!(error.code(), 7025);
    assert_eq!(error.code_str(), "MT-7025");
    // §1.1 的"0 项允许（= 无菜单贡献）"：空 menus 数组是合法描述符，不是错误。
    let contribution =
        parse_ui_contribution(&menu_doc(&[]), &context).expect("0 项菜单允许（§1.1）");
    assert_eq!(contribution.menus.len(), 0);
    assert_eq!(contribution.rejected.len(), 0);

    // 4) 工具栏 12 个通过、13 个 → 整份 `MT-7025`。
    let buttons_12 = (0..MAX_UI_TOOLBAR_BUTTONS)
        .map(|index| {
            toolbar_item(
                &format!("plugin.com.example.jiaofu.toolbar.b{index:02}"),
                &builtin,
                "wrench",
            )
        })
        .collect::<Vec<_>>();
    let contribution = parse_ui_contribution(&toolbar_doc(&buttons_12), &context)
        .expect("12 个工具栏按钮必须通过");
    assert_eq!(contribution.toolbar.len(), MAX_UI_TOOLBAR_BUTTONS);
    let mut buttons_13 = buttons_12.clone();
    buttons_13.push(toolbar_item(
        "plugin.com.example.jiaofu.toolbar.overflow",
        &builtin,
        "wrench",
    ));
    let error = parse_ui_contribution(&toolbar_doc(&buttons_13), &context)
        .expect_err("13 个工具栏按钮必须整份拒收");
    assert_eq!(error.code(), 7025);
    // §1.2 的 toolbar 是"1–12 项"：空数组 = 结构非法（无工具栏贡献请省略字段）。
    let error = parse_ui_contribution(&toolbar_doc(&[]), &context)
        .expect_err("空 toolbar 数组必须整份拒收");
    assert_eq!(error.code(), 7001);

    // 5) 主题 4 套通过、5 套 → 整份 `MT-7025`；0 套 → 整份 `MT-7001`（§1.3 "1–4 套"）。
    let theme_fixture = |index: usize| {
        theme_json(
            &format!("plugin.com.example.jiaofu.theme.t{index}"),
            "light",
            &tokens_json(&[("ui.accent", "#0969DA")]),
        )
    };
    let themes_4 = (0..MAX_UI_THEMES).map(theme_fixture).collect::<Vec<_>>();
    let contribution =
        parse_ui_contribution(&theme_doc(&themes_4), &context).expect("4 套主题必须通过");
    assert_eq!(contribution.themes.len(), MAX_UI_THEMES);
    let mut themes_5 = themes_4.clone();
    themes_5.push(theme_fixture(MAX_UI_THEMES));
    let error =
        parse_ui_contribution(&theme_doc(&themes_5), &context).expect_err("5 套主题必须整份拒收");
    assert_eq!(error.code(), 7025);
    let error =
        parse_ui_contribution(&theme_doc(&[]), &context).expect_err("0 套主题是结构错误，整份拒收");
    assert_eq!(error.code(), 7001);

    // 6) title 64 字符通过、65 字符 → 拒该条（不是整份）。
    let title_64 = "题".repeat(MAX_UI_TITLE_CHARS);
    let doc = menu_doc(&[format!(
        r#"{{"id":"plugin.com.example.jiaofu.menu.t64","title":{{"en":"{title_64}"}},"command":"{builtin}","slot":"tools"}}"#
    )]);
    let contribution = parse_ui_contribution(&doc, &context).expect("64 字符 title 必须通过");
    assert_eq!(contribution.menus.len(), 1);
    assert_eq!(
        contribution.menus[0].title.get("en").map(String::as_str),
        Some(title_64.as_str())
    );
    let title_65 = "题".repeat(MAX_UI_TITLE_CHARS + 1);
    let doc = menu_doc(&[format!(
        r#"{{"id":"plugin.com.example.jiaofu.menu.t65","title":{{"en":"{title_65}"}},"command":"{builtin}","slot":"tools"}}"#
    )]);
    let contribution = parse_ui_contribution(&doc, &context).expect("超长 title 只拒该条");
    assert_eq!(contribution.menus.len(), 0);
    assert_eq!(contribution.rejected.len(), 1);
    assert_eq!(
        contribution.rejected[0].code,
        UiErrorCode::DescriptorInvalid
    );

    // 7) 主题 name 40 字符通过、41 字符 → 拒该套。
    let name_40 = "名".repeat(MAX_UI_THEME_NAME_CHARS);
    let theme_40 = format!(
        r#"{{"id":"plugin.com.example.jiaofu.theme.n40","name":{{"en":"{name_40}"}},"base":"light","tokens":{}}}"#,
        tokens_json(&[("ui.accent", "#0969DA")])
    );
    let contribution =
        parse_ui_contribution(&theme_doc(&[theme_40]), &context).expect("40 字符 name 必须通过");
    assert_eq!(contribution.themes.len(), 1);
    let name_41 = "名".repeat(MAX_UI_THEME_NAME_CHARS + 1);
    let theme_41 = format!(
        r#"{{"id":"plugin.com.example.jiaofu.theme.n41","name":{{"en":"{name_41}"}},"base":"light","tokens":{}}}"#,
        tokens_json(&[("ui.accent", "#0969DA")])
    );
    let contribution =
        parse_ui_contribution(&theme_doc(&[theme_41]), &context).expect("超长 name 只拒该套");
    assert_eq!(contribution.themes.len(), 0);
    assert_eq!(contribution.rejected.len(), 1);

    // 8) order 边界：-1000 / 1000 通过，1001 / -1001 拒该条，缺省 100。
    for (order, expected) in [
        (-1000i32, Some(-1000i32)),
        (1000, Some(1000)),
        (1001, None),
        (-1001, None),
    ] {
        let doc = menu_doc(&[format!(
            r#"{{"id":"plugin.com.example.jiaofu.menu.o","title":{{"en":"O"}},"command":"{builtin}","slot":"tools","order":{order}}}"#
        )]);
        let contribution = parse_ui_contribution(&doc, &context).expect("单条 order 问题只拒该条");
        assert_eq!(contribution.menus.len(), usize::from(expected.is_some()));
        match expected {
            Some(value) => assert_eq!(contribution.menus[0].order, value),
            None => assert_eq!(contribution.rejected.len(), 1),
        }
    }
    let doc = menu_doc(&[menu_item(
        "plugin.com.example.jiaofu.menu.default",
        &builtin,
    )]);
    let contribution = parse_ui_contribution(&doc, &context).expect("缺省 order 应通过");
    assert_eq!(contribution.menus[0].order, UI_ORDER_DEFAULT);
    assert_eq!(
        contribution.menus[0].icon, None,
        "菜单 icon 选填，缺省 None"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// §6-2 / §2.1：未知字段一律拒（顶层整份；条目内只拒该条）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_ui_unknown_field_rejected() {
    let context = granted_context();
    let builtin = builtin_command_id();

    // 1) 描述符顶层多一个字段 → 整份拒收 `MT-7001`（§1.4：`[ui]` 内的未知字段拒收整份 UI 段）。
    let doc = r#"{"schema":"matia.ui/1","menus":[],"extra":true}"#;
    let error = parse_ui_contribution(doc, &context).expect_err("顶层未知字段必须整份拒收");
    assert_eq!(error.code(), 7001);
    assert_eq!(error.code_str(), "MT-7001");
    assert!(
        error.detail.contains("未知字段"),
        "detail 必须点名未知字段：{}",
        error.detail
    );

    // 2) 条目里多一个字段 → 只拒该条；同文档的合法条仍然生效（§2.1 规则 2）。
    let doc = menu_doc(&[
        menu_item("plugin.com.example.jiaofu.menu.ok", &builtin),
        format!(
            r#"{{"id":"plugin.com.example.jiaofu.menu.bad","title":{{"en":"Bad"}},"command":"{builtin}","slot":"tools","url":"https://example.com"}}"#
        ),
    ]);
    let contribution = parse_ui_contribution(&doc, &context).expect("条目未知字段只拒该条");
    assert_eq!(contribution.menus.len(), 1);
    assert_eq!(
        contribution.menus[0].id,
        "plugin.com.example.jiaofu.menu.ok"
    );
    assert_eq!(contribution.rejected.len(), 1);
    assert_eq!(
        contribution.rejected[0].code,
        UiErrorCode::DescriptorInvalid
    );
    assert_eq!(
        contribution.rejected[0].item_id.as_deref(),
        Some("plugin.com.example.jiaofu.menu.bad")
    );
    assert!(
        contribution.rejected[0].detail.contains("未知字段"),
        "detail 必须点名未知字段：{}",
        contribution.rejected[0].detail
    );

    // 3) 工具栏条目未知字段 → 拒该条。
    let doc = toolbar_doc(&[format!(
        r#"{{"id":"plugin.com.example.jiaofu.toolbar.bad","command":"{builtin}","title":{{"en":"Bad"}},"icon":"wrench","tooltip":"x"}}"#
    )]);
    let contribution = parse_ui_contribution(&doc, &context).expect("条目未知字段只拒该条");
    assert_eq!(contribution.toolbar.len(), 0);
    assert_eq!(contribution.rejected.len(), 1);

    // 4) 主题条目未知字段 → 拒该套（"未知字段/未知 token 一律拒绝"，与 §2.1 规则 1 同一纪律）。
    let doc = theme_doc(&[format!(
        r#"{{"id":"plugin.com.example.jiaofu.theme.bad","name":{{"en":"Bad"}},"base":"light","tokens":{},"font":"serif"}}"#,
        tokens_json(&[("ui.accent", "#0969DA")])
    )]);
    let contribution = parse_ui_contribution(&doc, &context).expect("主题未知字段只拒该套");
    assert_eq!(contribution.themes.len(), 0);
    assert_eq!(contribution.rejected.len(), 1);
    assert_eq!(
        contribution.rejected[0].code,
        UiErrorCode::DescriptorInvalid
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// §2.5：错误码钉住（编号 + 字符串 + code()）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_ui_error_codes_are_pinned() {
    assert_eq!(UiErrorCode::DescriptorInvalid.number(), 7001);
    assert_eq!(UiErrorCode::DescriptorInvalid.as_str(), "MT-7001");
    assert_eq!(UiErrorCode::PermissionDenied.number(), 7003);
    assert_eq!(UiErrorCode::PermissionDenied.as_str(), "MT-7003");
    assert_eq!(UiErrorCode::DescriptorTooLarge.number(), 7025);
    assert_eq!(UiErrorCode::DescriptorTooLarge.as_str(), "MT-7025");

    // 三条真实路径各产出一个码（不是只测常量）。
    let bad_json =
        parse_ui_contribution("not json", &granted_context()).expect_err("非 JSON 必须整份拒收");
    assert_eq!(bad_json.code(), 7001);
    assert_eq!(bad_json.code_str(), "MT-7001");
    let too_large =
        parse_ui_contribution(&" ".repeat(MAX_UI_DESCRIPTOR_BYTES + 1), &granted_context())
            .expect_err("超 64 KiB 必须整份拒收");
    assert_eq!(too_large.code(), 7025);
    let no_grant = parse_ui_contribution(
        &menu_doc(&[menu_item(
            "plugin.com.example.jiaofu.menu.one",
            &builtin_command_id(),
        )]),
        &UiValidationContext::new(PLUGIN_ID),
    )
    .expect_err("无 ui.menu 授权必须整份拒收");
    assert_eq!(no_grant.code(), 7003);
    assert_eq!(no_grant.code_str(), "MT-7003");
}

// ─────────────────────────────────────────────────────────────────────────────
// §2.2 / §4.1：when 的 3 种单谓词与菜单锚点白名单
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_ui_when_and_anchor_whitelist() {
    let context = granted_context();
    let builtin = builtin_command_id();

    // 1) 三种锚点逐个通过，且类型化后逐字保留（排序语义在宿主侧，§4.2）。
    for slot in ["tools", "view", "help"] {
        let doc = menu_doc(&[format!(
            r#"{{"id":"plugin.com.example.jiaofu.menu.{slot}","title":{{"en":"S"}},"command":"{builtin}","slot":"{slot}"}}"#
        )]);
        let contribution = parse_ui_contribution(&doc, &context).expect("合法锚点应通过");
        assert_eq!(contribution.menus.len(), 1, "锚点 `{slot}` 必须通过");
        let expected = match slot {
            "tools" => MenuSlot::Tools,
            "view" => MenuSlot::View,
            _ => MenuSlot::Help,
        };
        assert_eq!(contribution.menus[0].slot, expected);
        assert_eq!(contribution.menus[0].slot.as_str(), slot);
    }

    // 2) 未知锚点 / 缺锚点 → 拒该条（锚点集合是宿主契约，§4.1）。
    for slot in ["file", "edit", "TOOLS", "tools/extra"] {
        let doc = menu_doc(&[format!(
            r#"{{"id":"plugin.com.example.jiaofu.menu.slot","title":{{"en":"S"}},"command":"{builtin}","slot":"{slot}"}}"#
        )]);
        let contribution = parse_ui_contribution(&doc, &context).expect("未知锚点只拒该条");
        assert_eq!(contribution.menus.len(), 0, "未知锚点 `{slot}` 必须拒该条");
        assert_eq!(contribution.rejected.len(), 1);
        assert_eq!(
            contribution.rejected[0].code,
            UiErrorCode::DescriptorInvalid
        );
    }
    let missing_slot = format!(
        r#"{{"id":"plugin.com.example.jiaofu.menu.slot","title":{{"en":"S"}},"command":"{builtin}"}}"#
    );
    let contribution =
        parse_ui_contribution(&menu_doc(&[missing_slot]), &context).expect("缺锚点只拒该条");
    assert_eq!(contribution.menus.len(), 0);
    assert_eq!(contribution.rejected.len(), 1);

    // 3) 工具栏 `label` 枚举 + 缺省值（§1.2）。
    let icon_only = toolbar_item("plugin.com.example.jiaofu.toolbar.icon", &builtin, "run");
    let icon_text = format!(
        r#"{{"id":"plugin.com.example.jiaofu.toolbar.text","command":"{builtin}","title":{{"en":"Run"}},"icon":"run","label":"icon_text"}}"#
    );
    let contribution = parse_ui_contribution(&toolbar_doc(&[icon_only, icon_text]), &context)
        .expect("label 枚举应通过");
    assert_eq!(contribution.toolbar.len(), 2);
    assert_eq!(
        contribution.toolbar[0].label,
        ToolbarLabel::Icon,
        "缺省 label=icon"
    );
    assert_eq!(contribution.toolbar[1].label, ToolbarLabel::IconText);
    assert_eq!(contribution.toolbar[1].label.as_str(), "icon_text");
    let bad_label = format!(
        r#"{{"id":"plugin.com.example.jiaofu.toolbar.bad","command":"{builtin}","title":{{"en":"Run"}},"icon":"run","label":"text"}}"#
    );
    let contribution =
        parse_ui_contribution(&toolbar_doc(&[bad_label]), &context).expect("非法 label 只拒该条");
    assert_eq!(contribution.toolbar.len(), 0);
    assert_eq!(contribution.rejected.len(), 1);
}

// ─────────────────────────────────────────────────────────────────────────────
// §1.3 / §3.2：主题 base 枚举；主题不依赖 ui.menu 授权
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_ui_theme_base_and_grant() {
    // 1) base 只认 light / dark；其它值 → 拒该套。
    let tokens = tokens_json(&[("ui.accent", "#0969DA")]);
    for (base, expected) in [
        ("light", Some(ThemeBase::Light)),
        ("dark", Some(ThemeBase::Dark)),
    ] {
        let doc = theme_doc(&[theme_json(
            "plugin.com.example.jiaofu.theme.base",
            base,
            &tokens,
        )]);
        let contribution =
            parse_ui_contribution(&doc, &granted_context()).expect("合法 base 应通过");
        assert_eq!(contribution.themes.len(), 1);
        assert_eq!(Some(contribution.themes[0].base), expected);
        assert_eq!(contribution.themes[0].base.as_str(), base);
    }
    for base in ["system", "Light", ""] {
        let doc = theme_doc(&[theme_json(
            "plugin.com.example.jiaofu.theme.base",
            base,
            &tokens,
        )]);
        let contribution =
            parse_ui_contribution(&doc, &granted_context()).expect("非法 base 只拒该套");
        assert_eq!(
            contribution.themes.len(),
            0,
            "非法 base `{base}` 必须拒该套"
        );
        assert_eq!(contribution.rejected.len(), 1);
        assert_eq!(
            contribution.rejected[0].code,
            UiErrorCode::DescriptorInvalid
        );
    }

    // 2) 主题**不需要** ui.menu 授权（§3.2/§3.3）。
    let doc = theme_doc(&[theme_json(
        "plugin.com.example.jiaofu.theme.slate",
        "light",
        &tokens,
    )]);
    let contribution = parse_ui_contribution(&doc, &UiValidationContext::new(PLUGIN_ID))
        .expect("主题随安装授权，不依赖 ui.menu");
    assert_eq!(contribution.themes.len(), 1);
    assert_eq!(contribution.rejected.len(), 0);
    // 负控制：同一上下文下菜单/工具栏必须整份拒收（默认拒绝）。
    let builtin = builtin_command_id();
    let error = parse_ui_contribution(
        &menu_doc(&[menu_item("plugin.com.example.jiaofu.menu.one", &builtin)]),
        &UiValidationContext::new(PLUGIN_ID),
    )
    .expect_err("无 ui.menu 授权的菜单必须整份拒收");
    assert_eq!(error.code(), 7003);
}

// ─────────────────────────────────────────────────────────────────────────────
// §2.1 严格解析：JSON 子集解析器的边界 + id 唯一性/形状
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_ui_json_subset_is_strict() {
    let context = granted_context();
    let builtin = builtin_command_id();

    // 1) 非 JSON / 结构非法 → 整份 `MT-7001`（逐例，不只看一种）。
    for bad in [
        "not json",
        "{",
        r#"{"schema":"matia.ui/1","menus":[}"#,
        r#"{"schema":"matia.ui/1","menus":[],"x":1} extra"#,
        r#"{"schema":"matia.ui/1","menus":[],"x":{"y":1},"x":{"z":2}}"#,
        r#"{"schema":"matia.ui/1","menus":[],"x":01}"#,
        r#"{"schema":"matia.ui/1","menus":[],"x":1.5}"#,
    ] {
        let error = parse_ui_contribution(bad, &context).expect_err("非法 JSON 必须整份拒收");
        assert_eq!(
            error.code(),
            7001,
            "非法 JSON `{bad}` 的错误码必须是 MT-7001"
        );
    }
    // 原始控制字符（未转义）不是合法 JSON 字符串。
    let raw_control = "{\"schema\":\"matia.ui/1\",\"menus\":[],\"x\":\"\u{0001}\"}";
    let error = parse_ui_contribution(raw_control, &context)
        .expect_err("字符串里的原始控制字符必须整份拒收");
    assert_eq!(error.code(), 7001);
    let error = parse_ui_contribution(r#"{"schema":"matia.ui/1","menus":[],"x":1.5}"#, &context)
        .expect_err("浮点数字面量必须拒收（顺序字段一律整数）");
    assert_eq!(error.code(), 7001);

    // 2) 合法转义（含 `\uXXXX` 与代理对）→ 正确解码（证明解析器不是"照抄字节"）。
    let doc = format!(
        r#"{{"schema":"matia.ui/1","menus":[{{"id":"plugin.com.example.jiaofu.menu.u","title":{{"en":"\u4e2d\u6587 \uD83D\uDE00"}},"command":"{builtin}","slot":"tools"}}]}}"#
    );
    let contribution = parse_ui_contribution(&doc, &context).expect("合法 \\u 转义应通过");
    assert_eq!(contribution.menus.len(), 1);
    assert_eq!(
        contribution.menus[0].title.get("en").map(String::as_str),
        Some("中文 😀")
    );

    // 3) schema 错 / 未知 schema → 整份 `MT-7001`。
    for schema in ["matia.ui/2", "matia.theme/2", "MATIA.UI/1"] {
        let doc = format!(r#"{{"schema":"{schema}","menus":[],"themes":[]}}"#);
        let error = parse_ui_contribution(&doc, &context).expect_err("未知 schema 必须整份拒收");
        assert_eq!(error.code(), 7001);
    }

    // 4) 条目 id：必须 `plugin.<plugin_id>.<name>`（插件段 == 上下文插件 id）。
    let wrong_plugin = menu_item("plugin.com.example.other.menu.one", &builtin);
    let contribution =
        parse_ui_contribution(&menu_doc(&[wrong_plugin]), &context).expect("id 形状错误只拒该条");
    assert_eq!(contribution.menus.len(), 0);
    assert_eq!(contribution.rejected.len(), 1);
    assert!(
        contribution.rejected[0]
            .detail
            .contains("plugin.com.example.jiaofu."),
        "detail 必须点名期望前缀：{}",
        contribution.rejected[0].detail
    );
    for bad_name in [
        "plugin.com.example.jiaofu.Menu.One",
        "plugin.com.example.jiaofu",
        "plugin.com.example.jiaofu.menu.one extra",
    ] {
        let contribution =
            parse_ui_contribution(&menu_doc(&[menu_item(bad_name, &builtin)]), &context)
                .expect("非法 id 只拒该条");
        assert_eq!(
            contribution.menus.len(),
            0,
            "非法 id `{bad_name}` 必须拒该条"
        );
        assert_eq!(contribution.rejected.len(), 1);
    }
    // 名字超 48 字符 → 拒该条（`^[a-z][a-z0-9_.-]{0,47}$`）。
    let long_name = format!("plugin.com.example.jiaofu.{}", "a".repeat(49));
    let contribution =
        parse_ui_contribution(&menu_doc(&[menu_item(&long_name, &builtin)]), &context)
            .expect("超长名字只拒该条");
    assert_eq!(contribution.menus.len(), 0);
    assert_eq!(contribution.rejected.len(), 1);

    // 5) id 重复（菜单/工具栏全局唯一）→ 后出现的该条被拒。
    let duplicate_id = "plugin.com.example.jiaofu.menu.same";
    let contribution = parse_ui_contribution(
        &menu_doc(&[
            menu_item(duplicate_id, &builtin),
            menu_item(duplicate_id, &builtin),
        ]),
        &context,
    )
    .expect("重复 id 只拒后一条");
    assert_eq!(contribution.menus.len(), 1);
    assert_eq!(contribution.rejected.len(), 1);
    assert!(
        contribution.rejected[0].detail.contains("重复"),
        "detail 必须点名重复 id：{}",
        contribution.rejected[0].detail
    );

    // 6) title 的 i18n 必备 `en` 或 `"*"`（§1.1）；`"*"` 可作为回落。
    let only_zh = format!(
        r#"{{"id":"plugin.com.example.jiaofu.menu.zh","title":{{"zh-Hans":"只有中文"}},"command":"{builtin}","slot":"tools"}}"#
    );
    let contribution =
        parse_ui_contribution(&menu_doc(&[only_zh]), &context).expect("缺 en/* 只拒该条");
    assert_eq!(contribution.menus.len(), 0);
    assert_eq!(contribution.rejected.len(), 1);
    let star_fallback = format!(
        r#"{{"id":"plugin.com.example.jiaofu.menu.star","title":{{"*":"Fallback"}},"command":"{builtin}","slot":"tools"}}"#
    );
    let contribution =
        parse_ui_contribution(&menu_doc(&[star_fallback]), &context).expect("\"*\" 是合法回落");
    assert_eq!(contribution.menus.len(), 1);
    assert_eq!(
        contribution.menus[0].title.get("*").map(String::as_str),
        Some("Fallback")
    );
}
