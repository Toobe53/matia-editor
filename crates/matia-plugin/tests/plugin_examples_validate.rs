// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-067 示例插件验收：`plugins/` 下 3 个示例包必须能被 `PluginBundle::load` 加载，
//! 并通过 manifest / 命令命名空间 / `[ui]` 描述符的全部加载期校验。
//!
//! 规格：`docs/dev/plugin-spec.md` §9.2（manifest 校验）、§8.1（命令命名空间）、
//! `docs/dev/plugin-ui-extension.md` §1.4/§2（`[ui]` 段与严格校验）、
//! `docs/dev/work-split.md` 的 T-067 行。
//!
//! **不执行 Python**：本仓没有插件运行时（S-20 未接入）。示例里的确定性规则表
//! （编号 / GB/T 7714 / CSV 映射）在下面用 Rust 复刻成期望值做**内容等式**；
//! 真实 Python 只在真实运行时接线后才跑（ADR-0023 草案）。
//!
//! 三组断言：
//! 1. **包结构**：`plugins/` 恰好 3 个插件目录，每个含 `plugin.toml` +
//!    `ui/menus.json` + `python/main.py`；excelmap 另有 Tier B 规则文件；
//! 2. **加载校验**：`PluginBundle::load` 成功、`ui.rejected` 为空、命令 id 全在
//!    `plugin.<plugin_id>.` 命名空间、权限恰好最小集、三个插件 id 去重；
//! 3. **纯逻辑复刻 + 负控制**：Rust 复刻规则表做内容等式；再复制一个包到临时目录
//!    并改坏 manifest，`load` 必须 `Err`（证明校验真的在跑）。
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use matia_plugin::{
    Permission, PermissionSet, Platform, PluginBundle, PluginErrorCode, RuntimeKind, RuntimeTier,
};

// ─────────────────────────────────────────────────────────────────────────────
// 期望值（内容等式的契约；改示例包必须同步改这里）
// ─────────────────────────────────────────────────────────────────────────────

/// 一个示例包的验收期望。
struct ExpectedPlugin {
    /// 目录名（= 插件 id）
    dir: &'static str,
    /// manifest `[plugin] id`
    plugin_id: &'static str,
    /// `[[commands]]` 注册出的完整命令 id（顺序 = manifest 声明顺序）
    command_ids: &'static [&'static str],
    /// `ui/menus.json` 里通过的菜单条目 id（顺序 = 描述符顺序）
    menu_ids: &'static [&'static str],
    /// 最小权限集（逐项相等，多一个都不行）
    permissions: &'static [Permission],
    /// `[limits] timeout_ms`
    timeout_ms: u32,
    /// `[limits] memory_mb`
    memory_mb: u32,
}

/// 3 个示例包（T-067：题目编号 / GB/T 7714 / Excel 导入映射）。
const EXPECTED_PLUGINS: [ExpectedPlugin; 3] = [
    ExpectedPlugin {
        dir: "com.matia.example.numbering",
        plugin_id: "com.matia.example.numbering",
        command_ids: &[
            "plugin.com.matia.example.numbering.renumber",
            "plugin.com.matia.example.numbering.preview",
        ],
        menu_ids: &["plugin.com.matia.example.numbering.menu.renumber"],
        permissions: &[
            Permission::DocRead,
            Permission::DocWrite,
            Permission::UiMenu,
        ],
        timeout_ms: 5_000,
        memory_mb: 256,
    },
    ExpectedPlugin {
        dir: "com.matia.example.gbt7714",
        plugin_id: "com.matia.example.gbt7714",
        command_ids: &["plugin.com.matia.example.gbt7714.format_gbt7714"],
        menu_ids: &["plugin.com.matia.example.gbt7714.menu.format"],
        // 只读文档 + 菜单；示例命令只生成引用字符串，刻意不要 doc.write。
        permissions: &[Permission::DocRead, Permission::UiMenu],
        timeout_ms: 5_000,
        memory_mb: 256,
    },
    ExpectedPlugin {
        dir: "com.matia.example.excelmap",
        plugin_id: "com.matia.example.excelmap",
        command_ids: &[
            "plugin.com.matia.example.excelmap.map_columns",
            "plugin.com.matia.example.excelmap.preview_mapping",
        ],
        menu_ids: &[
            "plugin.com.matia.example.excelmap.menu.map_columns",
            "plugin.com.matia.example.excelmap.menu.preview_mapping",
        ],
        permissions: &[Permission::FsRead, Permission::DocWrite, Permission::UiMenu],
        timeout_ms: 5_000,
        memory_mb: 512,
    },
];

/// `crates/matia-plugin` 往上两级是仓库根，示例插件在根下的 `plugins/`。
fn plugins_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins")
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. 包结构：3 个目录、每个包的最小文件集合、入口/Tier B/文档的内容标记
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_examples_tree_has_three_packages() {
    let root = plugins_root();
    let mut dirs: Vec<String> = fs::read_dir(&root)
        .unwrap_or_else(|error| panic!("读 plugins 根目录 {} 失败：{error}", root.display()))
        .map(|entry| entry.expect("读 plugins 目录项").path())
        .filter(|path| path.is_dir())
        .map(|path| {
            path.file_name()
                .expect("插件目录必须有名字")
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    dirs.sort();
    let mut expected_dirs: Vec<String> = EXPECTED_PLUGINS
        .iter()
        .map(|expected| expected.dir.to_string())
        .collect();
    expected_dirs.sort();
    assert_eq!(
        dirs, expected_dirs,
        "plugins/ 下必须恰好是 3 个示例插件目录，且目录名 = plugin id（多/少/改名都要红）"
    );

    // 每个包的最小结构：清单 + UI 描述符 + 入口代码。
    for expected in &EXPECTED_PLUGINS {
        let package = root.join(expected.dir);
        for relative in ["plugin.toml", "ui/menus.json", "python/main.py"] {
            let path = package.join(relative);
            assert!(
                path.is_file(),
                "示例包 {} 缺文件 {relative}（{} 不存在）",
                expected.dir,
                path.display()
            );
        }
    }

    // 入口代码里必须真的有规则函数（测试不执行 Python，只钉"规则没有被删"）。
    let entry_markers: [(&str, &str); 3] = [
        ("com.matia.example.numbering", "def renumber("),
        ("com.matia.example.gbt7714", "def format_reference("),
        ("com.matia.example.excelmap", "def map_rows("),
    ];
    for (dir, marker) in entry_markers {
        let text = fs::read_to_string(root.join(dir).join("python/main.py")).expect("读入口代码");
        assert!(
            text.contains(marker),
            "{dir}/python/main.py 必须含规则函数 `{marker}`（内容断言，不是只查文件存在）"
        );
    }

    // Tier B 版：规则文件必须存在，且描述"数据留宿主"的 matia.compute 语义。
    let tier_b = fs::read_to_string(
        root.join("com.matia.example.excelmap")
            .join("python/tier_b_rules.py"),
    )
    .expect("读 Tier B 规则文件");
    for marker in [
        "matia.compute.sum_by",
        "matia.compute.group_by",
        "HARMONY_VARIANT",
        "TIER_B_NODE_LIMIT",
    ] {
        assert!(
            tier_b.contains(marker),
            "Tier B 规则文件必须描述 `{marker}`（只给规则、数据留宿主）"
        );
    }

    // 运行前提必须写进 README：S-20 Tier A 未接入（ADR-0023）/ 只能加载不能执行。
    let readme = fs::read_to_string(root.join("README.md")).expect("读 plugins/README.md");
    for marker in [
        "S-20",
        "ADR-0023",
        "Tier B",
        "matia.compute.sum_by",
        "不能执行",
    ] {
        assert!(
            readme.contains(marker),
            "plugins/README.md 必须写明 `{marker}`（运行前提/Tier B 口径）"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. 加载校验：PluginBundle::load 全部成功 + manifest/命令/UI 内容等式
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_examples_load_and_validate() {
    let root = plugins_root();
    let mut seen_plugin_ids: BTreeSet<String> = BTreeSet::new();

    for expected in &EXPECTED_PLUGINS {
        let package = root.join(expected.dir);
        let bundle = PluginBundle::load(&package)
            .unwrap_or_else(|error| panic!("示例插件 {} 必须加载成功：{error}", expected.dir));
        let manifest = &bundle.manifest;

        // 目录名 = manifest id；三个插件 id 去重（BTreeSet::insert 返回 false 即重复）。
        assert_eq!(
            manifest.id.as_str(),
            expected.plugin_id,
            "示例包目录名必须等于 manifest 插件 id"
        );
        assert!(
            seen_plugin_ids.insert(manifest.id.as_str().to_string()),
            "插件 id `{}` 重复（三个示例包的 id 必须去重）",
            expected.plugin_id
        );

        // 按实际 API 取字段：Tier A（ runtime = "python"）/ 入口 / 平台。
        assert_eq!(
            manifest.runtime,
            RuntimeKind::Python,
            "示例 {} 必须是 Tier A（python）",
            expected.dir
        );
        assert_eq!(
            manifest.runtime.tier(),
            RuntimeTier::TierA,
            "runtime = python 必须推导出 Tier A（档位不写进 manifest）"
        );
        assert_eq!(
            manifest.entry, "python/main.py",
            "入口必须指向包内 python/main.py"
        );
        assert_eq!(
            manifest.platforms,
            vec![Platform::MacOs, Platform::Windows, Platform::Linux],
            "Tier A 示例只声明桌面三平台（ohos 由静态 import 扫描决定，不手填）"
        );
        assert!(
            !manifest.platforms.contains(&Platform::Ohos),
            "示例 {} 没有鸿蒙可执行路径（Tier B 只在 excelmap 的 reduced 规则里）",
            expected.dir
        );
        assert!(
            manifest.wasm.is_none(),
            "Tier A 示例不得声明 [wasm] 段（那是 runtime = wasm 的必填项）"
        );
        assert!(
            manifest.requirements.is_empty(),
            "示例包不得带第三方依赖（excelmap 只用标准库 csv；openpyxl 是正式版的事）"
        );

        // 权限恰好等于最小集：两个方向都断（全有 + 无多余）。
        for permission in expected.permissions {
            assert!(
                manifest.permissions.contains(*permission),
                "示例 {} 缺权限 {}（权限缺失会让功能不可用）",
                expected.dir,
                permission.as_str()
            );
        }
        let minimal = PermissionSet::from_permissions(expected.permissions);
        assert!(
            manifest.permissions.is_subset_of(&minimal),
            "示例 {} 的权限超出最小集（多余权限 = 免费的能力面）",
            expected.dir
        );
        for forbidden in [Permission::Net, Permission::Exec, Permission::FsWrite] {
            assert!(
                !manifest.permissions.contains(forbidden),
                "示例 {} 不得申请 {}（最小权限原则）",
                expected.dir,
                forbidden.as_str()
            );
        }

        // UI 段：声明 menus，且加载期严格校验没有留下任何单条拒绝。
        let ui_section = manifest.ui.as_ref().expect("3 个示例包都声明 [ui]");
        assert_eq!(
            ui_section.menus.as_deref(),
            Some("ui/menus.json"),
            "示例 {} 的 [ui] menus 必须指向 ui/menus.json",
            expected.dir
        );
        assert!(
            ui_section.toolbar.is_none() && ui_section.themes.is_none(),
            "示例 {} 只声明 menus（不伪造 toolbar/themes 贡献）",
            expected.dir
        );
        assert_eq!(
            bundle.ui.rejected,
            Vec::new(),
            "合法示例描述符不得有单条拒绝，实际：{:?}",
            bundle.ui.rejected
        );
        assert!(
            bundle.ui.toolbar.is_empty() && bundle.ui.themes.is_empty(),
            "示例 {} 的 UI 贡献只应有 menus",
            expected.dir
        );
        let menu_ids: Vec<&str> = bundle
            .ui
            .menus
            .iter()
            .map(|menu| menu.id.as_str())
            .collect();
        assert_eq!(
            menu_ids,
            expected.menu_ids.to_vec(),
            "示例 {} 的菜单条目 id 必须逐字相等（顺序 = 描述符顺序）",
            expected.dir
        );

        // 命令：至少 1 条；完整 id 逐字相等 → 天然满足 `plugin.<plugin_id>.` 命名空间。
        assert!(!bundle.commands.is_empty(), "每个示例至少 1 条命令");
        let command_ids: Vec<&str> = bundle
            .commands
            .commands()
            .iter()
            .map(|command| command.id.as_str())
            .collect();
        assert_eq!(
            command_ids,
            expected.command_ids.to_vec(),
            "示例 {} 的命令 id 必须逐字相等（plugin.<plugin_id>.<name>）",
            expected.dir
        );
        let prefix = format!("plugin.{}.", expected.plugin_id);
        for command in bundle.commands.commands() {
            assert!(
                command.id.starts_with(&prefix),
                "命令 `{}` 不在命名空间 `{prefix}` 下（T-064：插件命令不得混入内置 230 条）",
                command.id
            );
            assert_eq!(
                command.plugin_id, expected.plugin_id,
                "命令 `{}` 的归属插件 id 必须等于 manifest 的插件 id",
                command.id
            );
        }

        // 菜单只能引用本包已注册的命令（加载器已跨文件查过，这里按内容再钉一次）。
        for menu in &bundle.ui.menus {
            assert!(
                menu.id.starts_with(&prefix),
                "菜单 id `{}` 不在命名空间 `{prefix}` 下",
                menu.id
            );
            assert!(
                bundle.commands.get(&menu.command).is_some(),
                "菜单 `{}` 引用的命令 `{}` 必须是本包已注册命令",
                menu.id,
                menu.command
            );
            assert!(
                expected.command_ids.contains(&menu.command.as_str()),
                "菜单 `{}` 引用了契约外的命令 `{}`",
                menu.id,
                menu.command
            );
        }

        // limits 按内容相等（manifest 默认值与示例声明值都必须可核）。
        assert_eq!(
            manifest.limits.timeout_ms, expected.timeout_ms,
            "示例 {} 的 limits.timeout_ms 与契约值不等",
            expected.dir
        );
        assert_eq!(
            manifest.limits.memory_mb, expected.memory_mb,
            "示例 {} 的 limits.memory_mb 与契约值不等",
            expected.dir
        );
        assert!(
            manifest.limits.timeout_ms > 0 && manifest.limits.timeout_ms <= 30_000,
            "timeout_ms 必须在 manifest 校验区间 1..=30000 内"
        );
    }

    // 三个插件 id 去重 + 集合内容相等（不是只比数量）。
    let expected_ids: BTreeSet<&str> = EXPECTED_PLUGINS
        .iter()
        .map(|expected| expected.plugin_id)
        .collect();
    let actual_ids: BTreeSet<&str> = seen_plugin_ids.iter().map(String::as_str).collect();
    assert_eq!(actual_ids.len(), 3, "必须扫描到并加载 3 个示例插件");
    assert_eq!(
        actual_ids, expected_ids,
        "加载到的插件 id 集合必须与契约集合逐项相等"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 3a. 纯逻辑复刻：题目编号（`numbering/python/main.py` 的同一张规则表）
// ─────────────────────────────────────────────────────────────────────────────

const CHAPTER: &str = "chapter";
const EXERCISE: &str = "exercise";

/// `numbering/python/main.py::renumber` 的 Rust 复刻（同一规则表；不执行 Python）。
///
/// 规则：chapter 章号自增并清零题号；exercise 在章内递增，标签为 `<章号>.<题号>`。
fn emulate_renumber(kinds: &[&str]) -> Vec<String> {
    let mut labels = Vec::new();
    let mut chapter_no = 0usize;
    let mut exercise_no = 0usize;
    for kind in kinds {
        match *kind {
            CHAPTER => {
                chapter_no += 1;
                exercise_no = 0;
                labels.push(chapter_no.to_string());
            }
            EXERCISE => {
                assert!(
                    chapter_no > 0,
                    "exercise 出现在任何 chapter 之前时 Python 侧抛 ValueError"
                );
                exercise_no += 1;
                labels.push(format!("{chapter_no}.{exercise_no}"));
            }
            other => panic!("未知节点种类 {other:?}（Python 侧同样抛 ValueError）"),
        }
    }
    labels
}

/// `numbering/python/main.py::renumber_numbers` 的 Rust 复刻（伪规则）。
fn emulate_renumber_numbers(old_numbers: &[i32]) -> Vec<String> {
    match old_numbers.split_first() {
        None => Vec::new(),
        Some((chapter, rest)) => {
            let mut labels = vec![chapter.to_string()];
            labels.extend((1..=rest.len()).map(|index| format!("{chapter}.{index}")));
            labels
        }
    }
}

#[test]
fn test_plugin_example_numbering_is_deterministic() {
    // 规则表契约值：章 + 章内题目。
    assert_eq!(
        emulate_renumber(&[CHAPTER, EXERCISE, EXERCISE, EXERCISE]),
        ["1", "1.1", "1.2", "1.3"].map(String::from).to_vec()
    );
    assert_eq!(
        emulate_renumber(&[CHAPTER, EXERCISE, CHAPTER, EXERCISE, EXERCISE]),
        ["1", "1.1", "2", "2.1", "2.2"].map(String::from).to_vec()
    );
    assert_eq!(emulate_renumber(&[]), Vec::<String>::new());

    // T-067 点名的伪规则：[1, 2, 3] -> ["1", "1.1", "1.2"]。
    assert_eq!(
        emulate_renumber_numbers(&[1, 2, 3]),
        ["1", "1.1", "1.2"].map(String::from).to_vec()
    );
    assert_eq!(emulate_renumber_numbers(&[]), Vec::<String>::new());

    // 确定性（STD-T02）：同一输入两次结果逐字相等，不依赖顺序/时间/随机。
    let first = emulate_renumber(&[CHAPTER, EXERCISE, CHAPTER, EXERCISE, EXERCISE]);
    let second = emulate_renumber(&[CHAPTER, EXERCISE, CHAPTER, EXERCISE, EXERCISE]);
    assert_eq!(first, second, "同一输入的编号结果必须完全一致");
}

// ─────────────────────────────────────────────────────────────────────────────
// 3b. 纯逻辑复刻：GB/T 7714-2015 格式化（`gbt7714/python/main.py`）
// ─────────────────────────────────────────────────────────────────────────────

/// 专著 [M]：主要责任者. 题名[M]. 出版地: 出版者, 出版年.
fn emulate_gbt7714_book(
    authors: &str,
    title: &str,
    place: &str,
    publisher: &str,
    year: i32,
) -> String {
    format!("{authors}. {title}[M]. {place}: {publisher}, {year}.")
}

/// 期刊 [J]：主要责任者. 题名[J]. 刊名, 年, 卷(期): 页码.
fn emulate_gbt7714_journal(
    authors: &str,
    title: &str,
    journal: &str,
    year: i32,
    volume: i32,
    issue: i32,
    pages: &str,
) -> String {
    format!("{authors}. {title}[J]. {journal}, {year}, {volume}({issue}): {pages}.")
}

#[test]
fn test_plugin_example_gbt7714_formatting_is_deterministic() {
    // 专著样例（逐字内容等式，含标点）。
    assert_eq!(
        emulate_gbt7714_book("张三", "排版引擎", "北京", "示例出版社", 2026),
        "张三. 排版引擎[M]. 北京: 示例出版社, 2026."
    );
    // 期刊样例：多作者用 ", " 连接。
    assert_eq!(
        emulate_gbt7714_journal(
            "李四, 王五",
            "中文排版断行",
            "印刷技术",
            2025,
            12,
            3,
            "45-52"
        ),
        "李四, 王五. 中文排版断行[J]. 印刷技术, 2025, 12(3): 45-52."
    );
    // 同一字段两次格式化逐字相等（确定性；纯字符串操作，无时间/环境依赖）。
    assert_eq!(
        emulate_gbt7714_book("张三", "排版引擎", "北京", "示例出版社", 2026),
        emulate_gbt7714_book("张三", "排版引擎", "北京", "示例出版社", 2026),
        "同一字段必须格式化成同一字符串"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 3c. 纯逻辑复刻：CSV 行映射（`excelmap/python/main.py` 的 parse_table + map_rows）
// ─────────────────────────────────────────────────────────────────────────────

/// `excelmap/python/main.py::map_rows` 的 Rust 复刻：按列映射取字段、
/// `trim()`、保持输入行序；分值转整数（Python 侧 `int(...)`，非法即抛错）。
fn emulate_map_rows(rows: &[(&str, &str, &str)]) -> Vec<(String, String, i32)> {
    rows.iter()
        .map(|(title, kind, score)| {
            (
                title.trim().to_string(),
                kind.trim().to_string(),
                score.trim().parse::<i32>().expect("分值必须是整数"),
            )
        })
        .collect()
}

#[test]
fn test_plugin_example_excel_mapping_is_deterministic() {
    let rows = [(" 第1题 ", "Exercise", "10"), ("第2题", "Exercise", " 20 ")];
    let mapped = emulate_map_rows(&rows);
    assert_eq!(
        mapped,
        vec![
            ("第1题".to_string(), "Exercise".to_string(), 10),
            ("第2题".to_string(), "Exercise".to_string(), 20),
        ],
        "列映射必须只取映射字段、trim 值、保持输入行序"
    );
    // Python 侧 summarize_scores 同一规则：合计 10 + 20 = 30。
    let total: i32 = mapped.iter().map(|(_, _, score)| *score).sum();
    assert_eq!(total, 30, "映射后分值的合计必须与行内容一致");
    // 确定性：同一输入再映射一次，结果逐字相等（不依赖哈希顺序/时间）。
    assert_eq!(
        mapped,
        emulate_map_rows(&rows),
        "同一表格文本必须映射出同一结果"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. 负控制：复制一个包到临时目录并改坏 manifest → load 必须 Err
// ─────────────────────────────────────────────────────────────────────────────

/// 临时目录（Drop 清理；每个测试唯一，避免并行冲突）。
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "matia-plugin-examples-{label}-{}-{unique}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("创建临时目录");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// 递归复制目录（只用 std；临时包要和真实包结构一致）。
fn copy_dir_all(source: &Path, target: &Path) {
    fs::create_dir_all(target).expect("创建临时包目录");
    for entry in fs::read_dir(source).expect("读源插件包目录") {
        let entry = entry.expect("读源插件包目录项");
        let path = entry.path();
        let destination = target.join(entry.file_name());
        if path.is_dir() {
            copy_dir_all(&path, &destination);
        } else {
            fs::copy(&path, &destination).expect("复制插件包文件");
        }
    }
}

#[test]
fn test_plugin_examples_negative_control_rejects_broken_manifest() {
    let source = plugins_root().join("com.matia.example.numbering");
    let temp = TempDir::new("broken-manifest");
    let package = temp.path().join("package");
    copy_dir_all(&source, &package);

    // 改坏 manifest：plugin_spec_version 是宿主只认 `1` 的格式版本，改成 2 必被拒。
    let manifest_path = package.join("plugin.toml");
    let original = fs::read_to_string(&manifest_path).expect("读复制的 manifest");
    let broken = original.replace("plugin_spec_version = 1", "plugin_spec_version = 2");
    assert_ne!(
        original, broken,
        "负控制必须真的改到 manifest（否则这条测试是假绿）"
    );
    fs::write(&manifest_path, broken).expect("写坏 manifest");

    let error = PluginBundle::load(&package)
        .expect_err("plugin_spec_version = 2 的 manifest 必须被 load 拒绝");
    assert_eq!(
        error.code,
        PluginErrorCode::ManifestInvalid,
        "清单格式版本不受支持必须报 MT-7001"
    );
    assert_eq!(error.code.number(), 7001, "错误编号必须是 7001");
    assert!(
        error.detail.contains("plugin_spec_version"),
        "detail 必须点名被改坏的字段：{}",
        error.detail
    );

    // 负控制的负控制：把同一份拷贝改回原样 → load 成功。
    // 证明上面的 Err 来自这处 manifest 改动，而不是"临时路径读不到"之类的原因。
    fs::write(&manifest_path, original).expect("还原 manifest");
    let bundle = PluginBundle::load(&package).expect("还原后的包必须能加载成功");
    assert_eq!(
        bundle.manifest.id.as_str(),
        "com.matia.example.numbering",
        "还原后加载到的插件 id 必须与源包一致"
    );
}
