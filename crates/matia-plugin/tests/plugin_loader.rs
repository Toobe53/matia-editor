// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 插件加载验收测试：manifest `[ui]` 段 + `PluginBundle::load` 的 UI 描述符校验。
//!
//! 规格：`docs/dev/plugin-ui-extension.md` §1.4（`[ui]` 路径规则）/§2（严格校验）、
//! `docs/dev/plugin-spec.md` §9.2（manifest 校验）；决策 ADR-0022。
//!
//! 所有 fixture 都在 `std::env::temp_dir()` 下建临时插件包目录，测试结束（Drop）清理；
//! 断言一律**按内容相等**（命令 id、菜单 id/命令、主题 token 生效值、错误码数字与文案）。
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use matia_plugin::{
    PluginBundle, PluginError, PluginErrorCode, PluginManifest, UiContribution, MAX_UI_FILE_BYTES,
    MAX_UI_PATH_CHARS,
};
use matia_presenter::ui_desc::{merge_theme, MenuSlot, Rgba, ThemeTokenName, ThemeTokens};

// ─────────────────────────────────────────────────────────────────────────────
// 临时插件包目录（Drop 清理；每个测试唯一，避免并行冲突）
// ─────────────────────────────────────────────────────────────────────────────

/// `base/plugin/` 是包根；包根外的 `base/outside.json` 用来做"路径穿越诱饵"。
struct TempPackage {
    base: PathBuf,
    root: PathBuf,
}

impl TempPackage {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let base = std::env::temp_dir().join(format!(
            "matia-plugin-loader-{label}-{}-{unique}-{nanos}",
            std::process::id()
        ));
        let root = base.join("plugin");
        fs::create_dir_all(&root).expect("创建临时插件包根");
        Self { base, root }
    }

    fn root(&self) -> &Path {
        &self.root
    }

    /// 包根外的诱饵文件路径（穿越/符号链接测试用）。
    fn outside(&self) -> PathBuf {
        self.base.join("outside.json")
    }

    /// 写一个包内文件（自动建父目录），路径相对包根。
    fn write(&self, relative: &str, content: &str) {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("创建 fixture 父目录");
        }
        fs::write(&path, content).expect("写 fixture 文件");
    }
}

impl Drop for TempPackage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 夹具
// ─────────────────────────────────────────────────────────────────────────────

/// 合法清单的权限集合（含 `ui.menu`，菜单/工具栏因此允许）。
const FULL_PERMISSIONS: &str = r#"["doc.read", "doc.write", "ui.menu"]"#;

/// 最小合法 Python 清单（1 条 `[[commands]]`；不含 `[ui]`）。
fn base_manifest_with(permissions: &str, extra: &str) -> String {
    format!(
        r#"[plugin]
id = "com.example.jiaofu"
name = "教辅排版助手"
version = "1.0.0"
plugin_spec_version = 1
api_version = "1.0"
runtime = "python"
entry = "main.py"
permissions = {permissions}

[[commands]]
name = "renumber"
title = {{ "zh-Hans" = "重编号题目", "en" = "Renumber" }}
group = "exercise"
{extra}"#
    )
}

/// 含 `[ui]` 段的清单：`ui_lines` 是 `[ui]` 表体（例如 `menus = "ui/menus.json"\n`）。
fn manifest_with_ui(ui_lines: &str) -> String {
    format!(
        "{}\n[ui]\n{ui_lines}",
        base_manifest_with(FULL_PERMISSIONS, "")
    )
}

/// 合法主题描述符（`matia.theme/1`，覆盖 `ui.accent`/`ui.bg.window` 两个 token）。
const THEMES_JSON: &str = r##"{
  "schema": "matia.theme/1",
  "themes": [
    {
      "id": "plugin.com.example.jiaofu.theme.slate",
      "name": { "zh-Hans": "教辅·青灰", "en": "Jiaofu Slate" },
      "base": "light",
      "tokens": { "ui.accent": "#0969DA", "ui.bg.window": "#F5F5F2" }
    }
  ]
}"##;

/// 合法菜单描述符（`matia.ui/1`，1 项，引用清单里的插件命令）。
const MENUS_JSON: &str = r##"{
  "schema": "matia.ui/1",
  "menus": [
    {
      "id": "plugin.com.example.jiaofu.menu.renumber",
      "title": { "zh-Hans": "重编号题目", "en": "Renumber exercises" },
      "command": "plugin.com.example.jiaofu.renumber",
      "slot": "tools",
      "order": 30,
      "icon": "wrench",
      "when": "doc.has_kind(\"Exercise\")"
    }
  ]
}"##;

/// 12 token 全 0 的基线（`ui.accent` 等生效值 = 基线 + 插件覆盖）。
fn empty_theme_tokens() -> ThemeTokens {
    let zero = Rgba::default();
    ThemeTokens {
        bg_window: zero,
        bg_panel: zero,
        bg_canvas: zero,
        fg_primary: zero,
        fg_secondary: zero,
        fg_disabled: zero,
        accent: zero,
        selection: zero,
        border: zero,
        focus: zero,
        caret: zero,
        status: zero,
    }
}

/// 断言加载错误是 `MT-7001` 且 detail 带文件路径与原因片段。
fn expect_manifest_error(error: PluginError, path_fragment: &str, reason_fragment: &str) {
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    assert_eq!(error.code.number(), 7001);
    assert!(
        error.detail.contains(path_fragment),
        "detail 必须带文件路径 `{path_fragment}`：{}",
        error.detail
    );
    assert!(
        error.detail.contains(reason_fragment),
        "detail 必须带原因 `{reason_fragment}`：{}",
        error.detail
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. 合法插件：UI 贡献被完整校验并聚合（内容等式）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_loader_validates_ui_contributions() {
    let package = TempPackage::new("valid");
    package.write(
        "plugin.toml",
        &manifest_with_ui("menus = \"ui/menus.json\"\nthemes = \"ui/themes.json\"\n"),
    );
    package.write("ui/menus.json", MENUS_JSON);
    package.write("ui/themes.json", THEMES_JSON);

    let bundle = PluginBundle::load(package.root()).expect("合法插件包必须加载成功");

    // manifest `[ui]` 段逐字解析。
    let section = bundle.manifest.ui.as_ref().expect("[ui] 段应存在");
    assert_eq!(section.menus.as_deref(), Some("ui/menus.json"));
    assert_eq!(section.toolbar, None);
    assert_eq!(section.themes.as_deref(), Some("ui/themes.json"));

    // 命令：1 条，ID 逐字相等（命名空间 `plugin.<plugin_id>.<name>`）。
    assert_eq!(bundle.commands.len(), 1);
    assert_eq!(
        bundle.commands.commands()[0].id,
        "plugin.com.example.jiaofu.renumber"
    );

    // 菜单：1 项，id / command / 锚点逐字相等（内容等式，不是计数）。
    assert_eq!(bundle.ui.menus.len(), 1);
    assert_eq!(
        bundle.ui.menus[0].id,
        "plugin.com.example.jiaofu.menu.renumber"
    );
    assert_eq!(
        bundle.ui.menus[0].command,
        "plugin.com.example.jiaofu.renumber"
    );
    assert_eq!(bundle.ui.menus[0].slot, MenuSlot::Tools);

    // 主题：`ui.accent` 的**生效值**（基线 + 插件覆盖）内容相等。
    assert_eq!(bundle.ui.themes.len(), 1);
    let theme = &bundle.ui.themes[0];
    assert_eq!(theme.id, "plugin.com.example.jiaofu.theme.slate");
    let merged = merge_theme(&empty_theme_tokens(), theme);
    assert_eq!(
        merged.accent,
        Rgba {
            r: 0x09,
            g: 0x69,
            b: 0xDA,
            a: 0xFF,
        }
    );
    // 未覆盖的 token 继承基线（"只覆盖、不删除"，§4.4）。
    assert_eq!(merged.caret, empty_theme_tokens().caret);
    // 原始贡献里的 token 也是契约值（与生效值两处对齐，防止只测了一半）。
    assert_eq!(
        theme.tokens.get(&ThemeTokenName::Accent),
        Some(&Rgba {
            r: 0x09,
            g: 0x69,
            b: 0xDA,
            a: 0xFF,
        })
    );
    // 合法描述符不应留下任何单条拒绝。
    assert_eq!(bundle.ui.rejected, Vec::new());
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. 非法主题 JSON：整份拒收（MT-7001，detail 带路径 + 原因）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_loader_rejects_invalid_theme_json() {
    let package = TempPackage::new("invalid-theme");
    package.write(
        "plugin.toml",
        &manifest_with_ui("themes = \"ui/themes.json\"\n"),
    );

    // 2a. 未知 token。
    package.write(
        "ui/themes.json",
        r##"{
  "schema": "matia.theme/1",
  "themes": [
    {
      "id": "plugin.com.example.jiaofu.theme.slate",
      "name": { "en": "Slate" },
      "base": "light",
      "tokens": { "ui.accent": "#0969DA", "ui.unknown.token": "#FFFFFF" }
    }
  ]
}"##,
    );
    let error = PluginBundle::load(package.root()).expect_err("未知 token 的主题必须拒收");
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    expect_manifest_error(error, "ui/themes.json", "未知主题 token");

    // 2b. 非法颜色。
    package.write(
        "ui/themes.json",
        r##"{
  "schema": "matia.theme/1",
  "themes": [
    {
      "id": "plugin.com.example.jiaofu.theme.slate",
      "name": { "en": "Slate" },
      "base": "light",
      "tokens": { "ui.accent": "#GGGGGG" }
    }
  ]
}"##,
    );
    let error = PluginBundle::load(package.root()).expect_err("非法颜色的主题必须拒收");
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    expect_manifest_error(error, "ui/themes.json", "颜色");
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. 路径穿越：`..` 必须拒，且不得读到包根外的诱饵文件
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_loader_rejects_path_traversal() {
    let package = TempPackage::new("traversal");
    // 诱饵：包根外一份**合法**主题描述符。若 loader 真读了它，加载会成功 → 本测试会红。
    fs::write(package.outside(), THEMES_JSON).expect("写包外诱饵文件");
    package.write(
        "plugin.toml",
        &manifest_with_ui("themes = \"../outside.json\"\n"),
    );

    let error = PluginBundle::load(package.root()).expect_err("`..` 路径必须被拒绝");
    // 错误必须来自**路径形状校验**，而不是"读到了包外文件后发现内容不对"。
    expect_manifest_error(error, "../outside.json", "必须是插件包内相对路径");
    // 诱饵文件原样还在（没被删除/改写）；内容仍合法说明"没被消费"。
    assert_eq!(
        fs::read_to_string(package.outside()).expect("读回包外诱饵文件"),
        THEMES_JSON
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. manifest `[ui]` 段解析：三字段逐字相等；缺省为 None
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_manifest_parses_ui_section() {
    let manifest = PluginManifest::parse(&manifest_with_ui(
        "menus = \"ui/menus.json\"\ntoolbar = \"ui/toolbar.json\"\nthemes = \"ui/themes.json\"\n",
    ))
    .expect("含 [ui] 的清单应通过校验");
    let section = manifest.ui.as_ref().expect("[ui] 段应被解析");
    assert_eq!(section.menus.as_deref(), Some("ui/menus.json"));
    assert_eq!(section.toolbar.as_deref(), Some("ui/toolbar.json"));
    assert_eq!(section.themes.as_deref(), Some("ui/themes.json"));

    // 缺 `[ui]` → None（向后兼容）。
    let legacy = PluginManifest::parse(&base_manifest_with(FULL_PERMISSIONS, ""))
        .expect("无 [ui] 的旧清单仍应通过");
    assert_eq!(legacy.ui, None);

    // 只有部分字段 → 其余字段为 None（三个键各自可选）。
    let partial = PluginManifest::parse(&manifest_with_ui("themes = \"ui/themes.json\"\n"))
        .expect("仅声明 themes 的 [ui] 应通过");
    let section = partial.ui.as_ref().expect("[ui] 段应被解析");
    assert_eq!(section.menus, None);
    assert_eq!(section.toolbar, None);
    assert_eq!(section.themes.as_deref(), Some("ui/themes.json"));
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. 无 `[ui]` 的旧插件：加载成功、UI 贡献为空、commands 不受影响
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_loader_absent_ui_is_backwards_compatible() {
    let package = TempPackage::new("no-ui");
    package.write("plugin.toml", &base_manifest_with(FULL_PERMISSIONS, ""));

    let bundle = PluginBundle::load(package.root()).expect("无 [ui] 的旧插件必须照常加载");
    assert_eq!(bundle.manifest.ui, None);
    assert_eq!(bundle.ui, UiContribution::default());
    assert_eq!(bundle.commands.len(), 1);
    assert_eq!(
        bundle.commands.commands()[0].id,
        "plugin.com.example.jiaofu.renumber"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 6. UI 描述符体积上限：> 64 KiB 必须整份拒收
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_loader_rejects_oversized_ui_file() {
    let package = TempPackage::new("oversized");
    package.write(
        "plugin.toml",
        &manifest_with_ui("themes = \"ui/themes.json\"\n"),
    );
    // 合法 JSON + 尾部空白，把文件撑到上限 + 1 字节（空白不影响 JSON 语义，
    // 但加载器必须**在解析前**按字节数拒绝）。
    let oversized = format!("{THEMES_JSON}{}", " ".repeat(MAX_UI_FILE_BYTES));
    assert!(oversized.len() > MAX_UI_FILE_BYTES);
    package.write("ui/themes.json", &oversized);

    let error = PluginBundle::load(package.root()).expect_err("超过 64 KiB 的描述符必须拒收");
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    assert_eq!(error.code.number(), 7001);
    assert!(
        error.detail.contains("ui/themes.json"),
        "detail 必须带文件路径：{}",
        error.detail
    );
    assert!(
        error.detail.contains("MT-7025 ui_descriptor_too_large"),
        "detail 必须带 spec 的超限码 MT-7025：{}",
        error.detail
    );
    assert!(
        error
            .detail
            .contains(&format!("{MAX_UI_FILE_BYTES} 字节上限")),
        "detail 必须带字节上限：{}",
        error.detail
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 7. 符号链接逃逸：包内符号链接指向包外 → 拒（且不读包外文件）
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(unix)]
#[test]
fn test_plugin_loader_rejects_symlink_escape() {
    use std::os::unix::fs::symlink;

    let package = TempPackage::new("symlink");
    fs::write(package.outside(), THEMES_JSON).expect("写包外诱饵文件");
    package.write(
        "plugin.toml",
        &manifest_with_ui("themes = \"ui/themes.json\"\n"),
    );
    fs::create_dir_all(package.root().join("ui")).expect("建 ui 目录");
    // 路径形状完全合法（包内相对路径），但解析后的真实路径在包根外。
    symlink(package.outside(), package.root().join("ui/themes.json")).expect("建符号链接");

    let error = PluginBundle::load(package.root()).expect_err("符号链接逃逸必须被拒绝");
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    assert_eq!(error.code.number(), 7001);
    assert!(
        error.detail.contains("ui/themes.json"),
        "detail 必须带文件路径：{}",
        error.detail
    );
    assert!(
        error.detail.contains("逃逸出插件包根"),
        "detail 必须点名符号链接逃逸：{}",
        error.detail
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 8. 显式错误：文件不存在 / 无 ui.menu 权限 / 未知 [ui] 字段 / 非法路径形状
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_loader_rejects_missing_ui_file() {
    let package = TempPackage::new("missing");
    package.write(
        "plugin.toml",
        &manifest_with_ui("themes = \"ui/none.json\"\n"),
    );

    let error = PluginBundle::load(package.root()).expect_err("缺失的 [ui] 文件必须报错");
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    expect_manifest_error(error, "ui/none.json", "不存在");
}

#[test]
fn test_plugin_loader_rejects_ui_menu_without_permission() {
    let package = TempPackage::new("no-permission");
    package.write(
        "plugin.toml",
        &format!(
            "{}\n[ui]\nmenus = \"ui/menus.json\"\n",
            base_manifest_with(r#"["doc.read"]"#, "")
        ),
    );
    package.write("ui/menus.json", MENUS_JSON);

    let error = PluginBundle::load(package.root()).expect_err("无 ui.menu 权限的菜单必须拒收");
    assert_eq!(error.code, PluginErrorCode::PermissionDenied);
    assert_eq!(error.code.number(), 7003);
    assert!(
        error.detail.contains("ui/menus.json"),
        "detail 必须带文件路径：{}",
        error.detail
    );
    assert!(
        error.detail.contains("ui.menu"),
        "detail 必须点名权限：{}",
        error.detail
    );
}

#[test]
fn test_plugin_manifest_rejects_unknown_ui_field() {
    let error = PluginManifest::parse(&manifest_with_ui("panels = \"ui/panels.json\"\n"))
        .expect_err("[ui] 未知字段必须拒收整份 UI 段");
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    assert_eq!(error.code.number(), 7001);
    assert!(
        error.detail.contains("[ui] 未知字段 `panels`"),
        "detail 必须点名未知字段：{}",
        error.detail
    );
}

#[test]
fn test_plugin_manifest_rejects_unsafe_ui_paths() {
    let long_path = "a".repeat(MAX_UI_PATH_CHARS + 1);
    let cases: [(&str, &str); 4] = [
        ("/tmp/outside.json", "绝对路径"),
        // TOML 里 `\\` 解码成一个反斜杠 → 路径含 `\`（Windows 风格）必须拒。
        (r"ui\\menus.json", "反斜杠"),
        ("../outside.json", "`..`"),
        (&long_path, "256"),
    ];
    for (path, label) in cases {
        let text = manifest_with_ui(&format!("themes = \"{path}\"\n"));
        let error =
            PluginManifest::parse(&text).expect_err(&format!("路径用例 {label} 必须被拒绝"));
        assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
        assert_eq!(error.code.number(), 7001);
        assert!(
            error.detail.contains("必须是插件包内相对路径"),
            "用例 {label} 的 detail 必须点名相对路径规则：{}",
            error.detail
        );
    }
}
