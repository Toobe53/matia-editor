// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 插件发现（T-V2 第一阶段）：从插件目录发现 [`PluginBundle`]，供桌面壳渲染
//! 插件**菜单**、**主题**与**命令**。
//!
//! 契约：`docs/dev/plugin-ui-extension.md` §1.4（插件包 `[ui]` 段）/§2（严格校验）/
//! §3.3（主题随安装授权、用户显式选择）/§4.4（主题合并顺序）；
//! 加载与校验的**唯一实现**在 [`matia_plugin::loader::PluginBundle::load`]（manifest +
//! UI 描述符），本模块只做"目录 → 包列表"的发现胶水。
//!
//! # 目录优先级（任务书）
//!
//! `显式参数` > 环境变量 [`PLUGIN_DIR_ENV`] > 默认 `$HOME/.local/share/matia/plugins`。
//! 优先级是**纯函数** [`resolve_plugin_dir`]，环境变量读取与 HOME 读取发生在
//! [`Plugins::discover`] 的边界；这样优先级可被无头测试直接覆盖（不改进程级 env）。
//!
//! # 失败口径
//!
//! - 插件目录**不存在/不可读** → 空集合，**不报错**（用户没装插件是正常状态）。
//! - 每个直接子目录各调一次 [`PluginBundle::load`]：成功进 [`Plugins::bundles`]，
//!   失败进 [`Plugins::errors`]（带**目录名**与 `MT-7xxx` 码），**不 panic、不中断**
//!   其它插件（`plugin-ui-extension.md` §2.1 规则 2 的失败隔离精神）。
//! - 状态栏文案（`插件加载失败：<目录名>（<码>）`）由 `crate::app` 从 errors 生成；
//!   本模块不写 UI 文案。
//!
//! # H4 / 零运行时
//!
//! 本模块只产出 own 的纯数据（manifest 字符串、命令表、主题 token），不含
//! `Tree`/`Node`/回调；**不启动任何插件运行时**（真实 Python/wasm 后端是 S-20 的后续任务）。
//! 所以命令面板对插件命令只能说"运行时未接入"，不能假装执行成功。
//!
//! # T-V2 第二/三阶段（菜单/工具栏渲染 + 启用禁用热更新）
//!
//! 本模块新增 [`menu_title`] / [`toolbar_title`]：把 `menus[].title`、`toolbar[].title`
//! 的 i18n 形状（locale → 语言主标签 → `en` → `"*"` → id，与
//! `PluginCommand::title_for` 同一回落纪律）解析成本地化标签——菜单与工具栏**共用**
//! 同一个私有解析器（[`localized_title`]），不允许各自解释一套回落规则（§4.2 尾注）。
//! 菜单/工具栏的**顺序/过滤/点击语义**在 `crate::app`（它才知道当前语言、启用状态与
//! 命令表、以及 `slot` 锚点落到哪个宿主菜单）。

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use matia_i18n::Lang;
use matia_plugin::PluginBundle;
use matia_presenter::ui_desc::{MenuItem, ThemeContribution, ToolbarButton};

/// 覆盖插件目录的环境变量名（任务书；优先级仅次于显式参数）。
pub(crate) const PLUGIN_DIR_ENV: &str = "MATIA_PLUGIN_DIR";

/// 默认插件目录（相对 `$HOME`）：`~/.local/share/matia/plugins`。
pub(crate) const DEFAULT_PLUGIN_DIR: &str = ".local/share/matia/plugins";

/// 一次失败的插件包加载：目录名（未必能拿到 manifest id）+ 错误码。
///
/// `dir_name` 是状态栏文案里的 `<id>`：manifest 解析失败时插件 id 不可知，
/// 目录名是唯一稳定可展示的标识（也是用户排查时的定位线索）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PluginLoadError {
    /// 插件包所在子目录名（失败时拿不到 manifest id，用目录名做标识）
    pub(crate) dir_name: String,
    /// `MT-7xxx` 码（`PluginErrorCode::to_string()`，例如 `MT-7001`）
    pub(crate) code: String,
}

/// 发现结果：成功加载的插件包 + 失败的插件目录（都不 panic）。
#[derive(Debug, Clone, Default)]
pub(crate) struct Plugins {
    bundles: Vec<PluginBundle>,
    errors: Vec<PluginLoadError>,
}

impl Plugins {
    /// 从插件目录发现插件包（目录优先级见模块文档；目录不存在 → 空集合）。
    ///
    /// `explicit` 是任务书里的"显式参数"（测试/未来 CLI `--plugin-dir` 用）；
    /// 生产入口传 `None`，走环境变量 / 默认用户目录。
    pub(crate) fn discover(explicit: Option<&Path>) -> Self {
        let Some(dir) = resolve_plugin_dir(
            explicit,
            std::env::var_os(PLUGIN_DIR_ENV),
            std::env::var_os("HOME"),
        ) else {
            return Self::default();
        };
        let mut plugins = Self::default();
        // 目录不存在/不可读 = 没装插件：空集合，不是错误（不 panic）。
        let Ok(entries) = fs::read_dir(&dir) else {
            return plugins;
        };
        let mut roots: Vec<(String, PathBuf)> = Vec::new();
        for entry in entries {
            let Ok(entry) = entry else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().to_string();
            match entry.file_type() {
                // 只加载直接子目录；符号链接不跟（`file_type` 不 follow），
                // 避免"插件根目录是个链接指到任意位置"这种加载期逃逸。
                Ok(kind) if kind.is_dir() => roots.push((name, entry.path())),
                Ok(_) => {}
                Err(_) => plugins.errors.push(PluginLoadError {
                    dir_name: name,
                    code: "MT-7001".to_string(),
                }),
            }
        }
        // 确定性（STD-T02）：目录名字典序，不依赖文件系统迭代顺序。
        roots.sort_by(|left, right| left.0.cmp(&right.0));
        for (name, root) in roots {
            match PluginBundle::load(&root) {
                Ok(bundle) => plugins.bundles.push(bundle),
                Err(error) => plugins.errors.push(PluginLoadError {
                    dir_name: name,
                    code: error.code.to_string(),
                }),
            }
        }
        plugins
    }

    /// 成功加载的插件包（命令表 / 主题 / manifest 全是 own 纯数据；H4）。
    pub(crate) fn bundles(&self) -> &[PluginBundle] {
        &self.bundles
    }

    /// 加载失败的插件目录（状态栏提示的数据源）。
    pub(crate) fn errors(&self) -> &[PluginLoadError] {
        &self.errors
    }

    /// 全部插件主题（插件 id、插件展示名、主题描述符），按加载顺序（目录名序）。
    ///
    /// 返回借用而不是拷贝：主题 token 表在渲染/合并时才需要，避免每帧 clone。
    pub(crate) fn plugin_themes(&self) -> Vec<(&str, &str, &ThemeContribution)> {
        let mut out = Vec::new();
        for bundle in &self.bundles {
            for theme in &bundle.ui.themes {
                out.push((
                    bundle.manifest.id.as_str(),
                    bundle.manifest.name.as_str(),
                    theme,
                ));
            }
        }
        out
    }
}

/// 主题显示名：`locale → en → "*" → id`（与命令标题同一回落纪律，§2.1 规则 3）。
///
/// 永远不落空（最后回落到主题 id），保证菜单里总有一行可点。
pub(crate) fn theme_title(theme: &ThemeContribution, lang: Lang) -> &str {
    let locale = locale(lang);
    if let Some(title) = theme.name.get(locale) {
        return title;
    }
    if let Some(title) = theme.name.get("en") {
        return title;
    }
    if let Some(title) = theme.name.get("*") {
        return title;
    }
    &theme.id
}

/// 菜单项显示名：`locale → 语言主标签 → en → "*" → id`（§2.1 规则 3 的回落纪律）。
///
/// 与 [`theme_title`] 的区别：菜单 `title` 的键是 `zh-Hans`/`en`/`ja`/… 这类完整 locale，
/// 所以多一步"语言主标签"回落（`zh-Hans` 找不到时试 `zh`）。合法描述符保证至少含
/// `en` 或 `"*"` 之一（§1.1），最后回落到 id 只是"绝不让菜单项没有文字"的兜底。
pub(crate) fn menu_title(item: &MenuItem, lang: Lang) -> &str {
    localized_title(&item.title, &item.id, lang)
}

/// 工具栏按钮显示名：回落纪律与 [`menu_title`] **完全相同**（同一个私有解析器）。
///
/// `title` 同时是悬停 tooltip 的标题行（§1.2）。宿主当前**没有内置 icon 表**
/// （§2.4 白名单的最终名单待桌面壳 UI 线定稿），所以工具栏按钮的可见文案就是这行
/// 本地化标题（任务书："icon 无图标表则只显示 label"）。
pub(crate) fn toolbar_title(button: &ToolbarButton, lang: Lang) -> &str {
    localized_title(&button.title, &button.id, lang)
}

/// i18n 标题解析的**唯一实现**：`locale → 语言主标签 → en → "*" → id`（§2.1 规则 3）。
///
/// 菜单与工具栏共用它：两种贡献的 `title` 是同一形状（locale → 文案），不允许各自
/// 解释一套回落顺序（§4.2 尾注"两端不许各自补默认值"的精神在宿主内部同样适用）。
/// 永远不落空（最后回落到条目 id），保证总有一行可显示/可悬停的文字。
fn localized_title<'a>(
    title: &'a BTreeMap<String, String>,
    fallback_id: &'a str,
    lang: Lang,
) -> &'a str {
    let locale = locale(lang);
    if let Some(title) = title.get(locale) {
        return title;
    }
    let primary = locale.split(['-', '_']).next().unwrap_or(locale);
    if primary != locale {
        if let Some(title) = title.get(primary) {
            return title;
        }
    }
    if let Some(title) = title.get("en") {
        return title;
    }
    if let Some(title) = title.get("*") {
        return title;
    }
    fallback_id
}

/// `matia_i18n::Lang` → 插件描述符里的 locale 标签（§1.1 的 `zh-Hans`/`en`/…）。
fn locale(lang: Lang) -> &'static str {
    match lang {
        Lang::ZhHans => "zh-Hans",
        Lang::En => "en",
        Lang::Ja => "ja",
        Lang::Ko => "ko",
        Lang::Ar => "ar",
    }
}

/// 目录优先级（纯函数）：显式参数 > 非空环境变量 > `$HOME/.local/share/matia/plugins`。
///
/// 拿不到 HOME（空/未设置）且没有显式参数与环境变量 → `None`：
/// 调用方进入"没有插件目录"模式（空集合，不报错）。
fn resolve_plugin_dir(
    explicit: Option<&Path>,
    env_value: Option<OsString>,
    home: Option<OsString>,
) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return Some(path.to_path_buf());
    }
    if let Some(raw) = env_value {
        if !raw.is_empty() {
            return Some(PathBuf::from(raw));
        }
    }
    let home = home?;
    if home.is_empty() {
        return None;
    }
    Some(PathBuf::from(home).join(DEFAULT_PLUGIN_DIR))
}

// ─────────────────────────────────────────────────────────────────────────────
// 测试夹具（app.rs 的验收测试共用；只有 cfg(test) 编译，不参与公开面）
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
pub(crate) mod test_fixtures {
    //! 临时插件目录夹具：每个测试一个唯一目录（`std::env::temp_dir()` 下），
    //! `Drop` 清理，避免并行测试互相踩。

    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    /// 一个临时"插件根目录"（里面每个子目录 = 一个插件包）。
    pub(crate) struct PluginFixture {
        base: PathBuf,
    }

    impl PluginFixture {
        /// 建唯一临时根目录。
        pub(crate) fn new(label: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let unique = NEXT.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let base = std::env::temp_dir().join(format!(
                "matia-tv2r-{label}-{}-{unique}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&base).expect("创建临时插件根目录");
            Self { base }
        }

        /// 插件根目录（传给 `Plugins::discover(Some(...))`）。
        pub(crate) fn root(&self) -> &Path {
            &self.base
        }

        /// 写一个根目录下文件（自动建父目录）。
        pub(crate) fn write(&self, relative: &str, content: &str) {
            let path = self.base.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("创建夹具父目录");
            }
            fs::write(&path, content).expect("写夹具文件");
        }

        /// 加一个**只有主题**的合法插件包；返回主题 id。
        pub(crate) fn add_theme_plugin(
            &self,
            dir: &str,
            plugin_id: &str,
            plugin_name: &str,
            base: &str,
            tokens_json: &str,
        ) -> String {
            let theme_id = format!("plugin.{plugin_id}.theme.slate");
            self.write(
                &format!("{dir}/plugin.toml"),
                &format!(
                    "{}\n[ui]\nthemes = \"ui/themes.json\"\n",
                    manifest_head(plugin_id, plugin_name)
                ),
            );
            self.write(
                &format!("{dir}/ui/themes.json"),
                &format!(
                    r#"{{ "schema": "matia.theme/1", "themes": [ {{ "id": "{theme_id}", "name": {{ "zh-Hans": "{plugin_name}·青灰", "en": "Slate" }}, "base": "{base}", "tokens": {tokens_json} }} ] }}"#
                ),
            );
            theme_id
        }

        /// 加一个**只有命令**的合法插件包（无 `[ui]` 段）；返回命令 id。
        pub(crate) fn add_command_plugin(
            &self,
            dir: &str,
            plugin_id: &str,
            plugin_name: &str,
            command_name: &str,
            title_json: &str,
        ) -> String {
            let command_id = format!("plugin.{plugin_id}.{command_name}");
            self.write(
                &format!("{dir}/plugin.toml"),
                &format!(
                    "{}\n[[commands]]\nname = \"{command_name}\"\ntitle = {title_json}\ngroup = \"exercise\"\n",
                    manifest_head(plugin_id, plugin_name)
                ),
            );
            command_id
        }

        /// 加一个**同时含菜单 + 命令**的合法插件包（`ui.menu` 已授权）；返回命令 id 列表
        /// （顺序 = 菜单描述符顺序）。
        ///
        /// `entries` 的每一项 = `(menu 名后缀, command 名, [(locale, 文案)])`；
        /// menu id 自动拼成 `plugin.<plugin_id>.menu.<后缀>`，command id 拼成
        /// `plugin.<plugin_id>.<command 名>`。`order` 故意**降序**（300/200/100…），
        /// 用来证明渲染顺序是**描述符顺序**而不是 `order` 排序（任务书的顺序口径）。
        pub(crate) fn add_menu_plugin(
            &self,
            dir: &str,
            plugin_id: &str,
            plugin_name: &str,
            entries: &[MenuFixtureEntry<'_>],
        ) -> Vec<String> {
            let (manifest_commands, menus, command_ids) = menu_fixture_parts(plugin_id, entries);
            self.write(
                &format!("{dir}/plugin.toml"),
                &format!(
                    "{}\n{manifest_commands}\n[ui]\nmenus = \"ui/menus.json\"\n",
                    manifest_head_with_permissions(
                        plugin_id,
                        plugin_name,
                        &["doc.read", "ui.menu"]
                    )
                ),
            );
            self.write(
                &format!("{dir}/ui/menus.json"),
                &format!(r#"{{ "schema": "matia.ui/1", "menus": [{menus}] }}"#),
            );
            command_ids
        }

        /// 加一个**同时含菜单 + 命令 + 主题**的合法插件包（热更新测试用：
        /// 禁用插件时菜单消失、正在用的插件主题回退）。
        ///
        /// 返回 `(命令 id 列表, 主题 id)`。
        pub(crate) fn add_menu_and_theme_plugin(
            &self,
            dir: &str,
            plugin_id: &str,
            plugin_name: &str,
            entries: &[MenuFixtureEntry<'_>],
            base: &str,
            tokens_json: &str,
        ) -> (Vec<String>, String) {
            let (manifest_commands, menus, command_ids) = menu_fixture_parts(plugin_id, entries);
            let theme_id = format!("plugin.{plugin_id}.theme.slate");
            self.write(
                &format!("{dir}/plugin.toml"),
                &format!(
                    "{}\n{manifest_commands}\n[ui]\nmenus = \"ui/menus.json\"\nthemes = \"ui/themes.json\"\n",
                    manifest_head_with_permissions(plugin_id, plugin_name, &["doc.read", "ui.menu"])
                ),
            );
            self.write(
                &format!("{dir}/ui/menus.json"),
                &format!(r#"{{ "schema": "matia.ui/1", "menus": [{menus}] }}"#),
            );
            self.write(
                &format!("{dir}/ui/themes.json"),
                &format!(
                    r#"{{ "schema": "matia.theme/1", "themes": [ {{ "id": "{theme_id}", "name": {{ "zh-Hans": "{plugin_name}·青灰", "en": "Slate" }}, "base": "{base}", "tokens": {tokens_json} }} ] }}"#
                ),
            );
            (command_ids, theme_id)
        }

        /// 加一个**菜单 slot/order 显式可控**的合法插件包（`ui.menu` 已授权）。
        ///
        /// 与 [`Self::add_menu_plugin`] 的区别：本夹具把 `slot`/`order` 原样写进描述符，
        /// 用来钉 §4.1 的锚点分派与 §4.2 的 order 升序/稳定排序（`add_menu_plugin` 的
        /// slot 固定 `tools`、order 固定降序，只服务第二阶段的"描述符顺序"断言）。
        /// 返回命令 id 列表（顺序 = 描述符顺序）。
        pub(crate) fn add_slot_menu_plugin(
            &self,
            dir: &str,
            plugin_id: &str,
            plugin_name: &str,
            entries: &[MenuSlotFixtureEntry<'_>],
        ) -> Vec<String> {
            let mut commands = String::new();
            let mut menus: Vec<String> = Vec::with_capacity(entries.len());
            let mut command_ids = Vec::with_capacity(entries.len());
            for (menu_name, command_name, titles, slot, order) in entries {
                let command_id = format!("plugin.{plugin_id}.{command_name}");
                let menu_id = format!("plugin.{plugin_id}.menu.{menu_name}");
                commands.push_str(&format!(
                    "[[commands]]\nname = \"{command_name}\"\ntitle = {}\ngroup = \"exercise\"\n",
                    inline_table(titles, " = ")
                ));
                menus.push(format!(
                    "{{ \"id\": \"{menu_id}\", \"title\": {}, \"command\": \"{command_id}\", \
                     \"slot\": \"{slot}\", \"order\": {order} }}",
                    inline_table(titles, ": ")
                ));
                command_ids.push(command_id);
            }
            self.write(
                &format!("{dir}/plugin.toml"),
                &format!(
                    "{}\n{commands}\n[ui]\nmenus = \"ui/menus.json\"\n",
                    manifest_head_with_permissions(
                        plugin_id,
                        plugin_name,
                        &["doc.read", "ui.menu"]
                    )
                ),
            );
            self.write(
                &format!("{dir}/ui/menus.json"),
                &format!(
                    r#"{{ "schema": "matia.ui/1", "menus": [{}] }}"#,
                    menus.join(", ")
                ),
            );
            command_ids
        }

        /// 加一个**只含工具栏按钮 + 命令**的合法插件包（`ui.menu` 已授权，无 `menus`）。
        ///
        /// 返回命令 id 列表（顺序 = 描述符顺序）。`order` 故意可由调用方给**降序**，
        /// 用来证明工具栏顺序 = 描述符顺序（任务书口径），不按 `order` 重排。
        pub(crate) fn add_toolbar_plugin(
            &self,
            dir: &str,
            plugin_id: &str,
            plugin_name: &str,
            entries: &[ToolbarFixtureEntry<'_>],
        ) -> Vec<String> {
            let mut commands = String::new();
            let mut toolbar: Vec<String> = Vec::with_capacity(entries.len());
            let mut command_ids = Vec::with_capacity(entries.len());
            for (button_name, titles, icon, order) in entries {
                let command_id = format!("plugin.{plugin_id}.{button_name}");
                let button_id = format!("plugin.{plugin_id}.toolbar.{button_name}");
                commands.push_str(&format!(
                    "[[commands]]\nname = \"{button_name}\"\ntitle = {}\ngroup = \"exercise\"\n",
                    inline_table(titles, " = ")
                ));
                toolbar.push(format!(
                    "{{ \"id\": \"{button_id}\", \"title\": {}, \"command\": \"{command_id}\", \
                     \"icon\": \"{icon}\", \"order\": {order} }}",
                    inline_table(titles, ": ")
                ));
                command_ids.push(command_id);
            }
            self.write(
                &format!("{dir}/plugin.toml"),
                &format!(
                    "{}\n{commands}\n[ui]\ntoolbar = \"ui/toolbar.json\"\n",
                    manifest_head_with_permissions(
                        plugin_id,
                        plugin_name,
                        &["doc.read", "ui.menu"]
                    )
                ),
            );
            self.write(
                &format!("{dir}/ui/toolbar.json"),
                &format!(
                    r#"{{ "schema": "matia.ui/1", "toolbar": [{}] }}"#,
                    toolbar.join(", ")
                ),
            );
            command_ids
        }

        /// 加一个**非法 UI 描述符**的插件包（manifest 合法、themes JSON 坏）：加载必须失败。
        pub(crate) fn add_invalid_ui_plugin(&self, dir: &str, plugin_id: &str, plugin_name: &str) {
            self.write(
                &format!("{dir}/plugin.toml"),
                &format!(
                    "{}\n[ui]\nthemes = \"ui/themes.json\"\n",
                    manifest_head(plugin_id, plugin_name)
                ),
            );
            self.write(
                &format!("{dir}/ui/themes.json"),
                "{ 这不是 JSON，schema 也没有",
            );
        }
    }

    impl Drop for PluginFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    /// 最小合法清单（`[plugin]` 段；`runtime = "python"`；不含 `[ui]`）。
    fn manifest_head(plugin_id: &str, plugin_name: &str) -> String {
        manifest_head_with_permissions(plugin_id, plugin_name, &["doc.read"])
    }

    /// 最小合法清单 + 指定权限集（菜单夹具要 `ui.menu`）。
    fn manifest_head_with_permissions(
        plugin_id: &str,
        plugin_name: &str,
        permissions: &[&str],
    ) -> String {
        let permissions = permissions
            .iter()
            .map(|permission| format!("\"{permission}\""))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            r#"[plugin]
id = "{plugin_id}"
name = "{plugin_name}"
version = "1.0.0"
plugin_spec_version = 1
api_version = "1.0"
runtime = "python"
entry = "main.py"
permissions = [{permissions}]
"#
        )
    }

    /// 菜单夹具的一条：`(menu 名后缀, command 名, [(locale, 文案)])`。
    pub(crate) type MenuFixtureEntry<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);

    /// 显式 slot/order 的菜单夹具一条：
    /// `(menu 名后缀, command 名, [(locale, 文案)], slot, order)`。
    pub(crate) type MenuSlotFixtureEntry<'a> =
        (&'a str, &'a str, &'a [(&'a str, &'a str)], &'a str, i32);

    /// 工具栏夹具的一条：`(按钮名后缀, [(locale, 文案)], icon 名, order)`。
    pub(crate) type ToolbarFixtureEntry<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str, i32);

    /// 菜单夹具的生成器：返回 `([[commands]] 声明文本, menus JSON 元素文本, 命令 id 列表)`。
    fn menu_fixture_parts(
        plugin_id: &str,
        entries: &[MenuFixtureEntry<'_>],
    ) -> (String, String, Vec<String>) {
        let mut commands = String::new();
        let mut menus: Vec<String> = Vec::new();
        let mut command_ids = Vec::with_capacity(entries.len());
        for (index, (menu_name, command_name, titles)) in entries.iter().enumerate() {
            let command_id = format!("plugin.{plugin_id}.{command_name}");
            let menu_id = format!("plugin.{plugin_id}.menu.{menu_name}");
            commands.push_str(&format!(
                "[[commands]]\nname = \"{command_name}\"\ntitle = {}\ngroup = \"exercise\"\n",
                inline_table(titles, " = ")
            ));
            menus.push(format!(
                "{{ \"id\": \"{menu_id}\", \"title\": {}, \"command\": \"{command_id}\", \
                 \"slot\": \"tools\", \"order\": {} }}",
                inline_table(titles, ": "),
                // 降序：证明渲染顺序是描述符顺序，不是 order 升序（任务书顺序口径）。
                300 - 100 * index as i32
            ));
            command_ids.push(command_id);
        }
        (commands, menus.join(", "), command_ids)
    }

    /// 把 `[(locale, 文案)]` 拼成内联表：TOML 用 `" = "`、JSON 用 `": "` 作分隔符。
    fn inline_table(titles: &[(&str, &str)], separator: &str) -> String {
        let pairs = titles
            .iter()
            .map(|(locale, text)| format!("\"{locale}\"{separator}\"{text}\""))
            .collect::<Vec<_>>()
            .join(", ");
        format!("{{ {pairs} }}")
    }
}

#[cfg(test)]
mod tests {
    use super::test_fixtures::PluginFixture;
    use super::*;

    #[test]
    fn test_plugin_discover_dir_priority() {
        let explicit = Path::new("/explicit/plugins");
        let home = OsString::from("/home/tester");
        // ① 显式参数最高：即使 env/HOME 都有，也用显式。
        assert_eq!(
            resolve_plugin_dir(
                Some(explicit),
                Some(OsString::from("/env/plugins")),
                Some(home.clone())
            ),
            Some(PathBuf::from("/explicit/plugins")),
            "显式参数必须优先于环境变量与默认目录"
        );
        // ② 没有显式参数 → 环境变量。
        assert_eq!(
            resolve_plugin_dir(
                None,
                Some(OsString::from("/env/plugins")),
                Some(home.clone())
            ),
            Some(PathBuf::from("/env/plugins")),
            "环境变量必须优先于默认目录"
        );
        // ③ 空环境变量不算（回落到默认 HOME 目录）。
        assert_eq!(
            resolve_plugin_dir(None, Some(OsString::new()), Some(home.clone())),
            Some(PathBuf::from("/home/tester").join(DEFAULT_PLUGIN_DIR)),
            "空环境变量必须回落到默认用户目录"
        );
        // ④ 什么都没有 → None（调用方进入空集合模式，不报错）。
        assert_eq!(resolve_plugin_dir(None, None, None), None);
        assert_eq!(resolve_plugin_dir(None, None, Some(OsString::new())), None);
    }

    #[test]
    fn test_plugin_discover_missing_dir_is_empty_not_error() {
        let fixture = PluginFixture::new("missing-dir");
        let missing = fixture.root().join("no-such-subdir");
        let plugins = Plugins::discover(Some(&missing));
        assert!(
            plugins.bundles().is_empty(),
            "插件目录不存在必须是空集合（不是错误）"
        );
        assert!(
            plugins.errors().is_empty(),
            "插件目录不存在不得产生加载错误：{:?}",
            plugins.errors()
        );

        // 根目录里放一个普通文件（不是插件目录）：跳过，不报错、不崩。
        fixture.write("not-a-plugin.txt", "x");
        let plugins = Plugins::discover(Some(fixture.root()));
        assert!(plugins.bundles().is_empty());
        assert!(plugins.errors().is_empty(), "普通文件不是插件包，应跳过");
    }

    /// 启动发现的开销实测（20 个插件包）：断言内容（全部加载、主题数）并打印耗时，
    /// 供交付报告的性能一项引用；不做时间阈值断言（CI 机器噪声会让阈值门变假红）。
    #[test]
    fn test_plugin_discover_many_plugins_loads_all() {
        let fixture = PluginFixture::new("many");
        for index in 0..20 {
            let dir = format!("plugin-{index:02}");
            let plugin_id = format!("com.example.p{index:02}");
            fixture.add_theme_plugin(
                &dir,
                &plugin_id,
                &format!("插件{index:02}"),
                "light",
                r##"{ "ui.accent": "#0969DA", "ui.bg.panel": "#ECECE8" }"##,
            );
        }
        let started = std::time::Instant::now();
        let plugins = Plugins::discover(Some(fixture.root()));
        let elapsed = started.elapsed();

        assert_eq!(plugins.bundles().len(), 20, "20 个合法插件必须全部加载");
        assert!(plugins.errors().is_empty(), "合法夹具不得产生加载错误");
        assert_eq!(
            plugins.plugin_themes().len(),
            20,
            "每个插件 1 套主题，共 20 套"
        );
        println!(
            "插件发现：20 个包 / 20 套主题耗时 {elapsed:?}\
             （含 manifest + 主题 JSON 的严格校验）"
        );
    }
}
