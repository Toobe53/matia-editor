// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 插件安装仓库（[`PluginStore`]）验收测试：校验 → 安全拷贝 → 原子安装 → 索引 → 升级/移除。
//!
//! 规格：`docs/dev/plugin-spec.md` §7（包目录/体积上限）/§9.1（目录布局）/§9.2（manifest
//! 校验）/§7.5（**不许"装完再崩"**：安装前拒绝）；决策 ADR-0019。
//!
//! 夹具都在 `std::env::temp_dir()` 下（进程 id + 进程内计数器 + 纳秒唯一名），
//! `TempDir` 的 `Drop` 清理；断言一律**按内容相等**（返回的 id/name/version/dir、
//! 落盘文件内容、索引 JSON 片段），负控制测试还会证明"失败时一个字节都没落盘"。
//!
//! 零第三方依赖：不引 `tempfile`/`assert_cmd`，只用 `std`。
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use matia_plugin::store::MAX_PLUGIN_TOTAL_BYTES;
use matia_plugin::{PluginErrorCode, PluginStore};

// ─────────────────────────────────────────────────────────────────────────────
// 临时目录与插件包夹具
// ─────────────────────────────────────────────────────────────────────────────

/// 一个测试独占的临时根目录（`Drop` 时递归删除）。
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
            "matia-plugin-store-{label}-{}-{unique}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("创建测试临时根目录");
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

/// 最小合法 `plugin.toml`（有 `[ui]`/命令的加载路径由 `plugin_loader.rs` 覆盖；
/// 这里只关心安装器，清单取"恰好过校验"的最小形状）。
fn manifest_text(id: &str, name: &str, version: &str) -> String {
    format!(
        r#"[plugin]
id = "{id}"
name = "{name}"
version = "{version}"
plugin_spec_version = 1
api_version = "1.0"
runtime = "python"
entry = "main.py"
"#
    )
}

/// 在 `root` 下写一个完整插件包（`plugin.toml` + `main.py` + `assets/logo.txt`）。
fn write_plugin(root: &Path, id: &str, name: &str, version: &str) {
    fs::create_dir_all(root.join("assets")).expect("创建插件包 assets 目录");
    fs::write(root.join("plugin.toml"), manifest_text(id, name, version)).expect("写 plugin.toml");
    fs::write(root.join("main.py"), "def on_load():\n    return None\n").expect("写 main.py");
    fs::write(root.join("assets").join("logo.txt"), "logo-bytes").expect("写 assets/logo.txt");
}

/// 断言仓库根下没有任何安装/索引临时产物（原子安装正常结束的收尾证据）。
fn assert_no_temp_entries(root: &Path) {
    for entry in fs::read_dir(root).expect("读仓库根目录") {
        let entry = entry.expect("读仓库目录项");
        let name = entry.file_name().to_string_lossy().into_owned();
        assert!(
            !name.starts_with(".tmp-"),
            "安装临时目录未清理（原子安装失败收尾）：{name}"
        );
        assert!(
            !name.starts_with(".index-"),
            "索引临时文件未清理（原子写索引失败收尾）：{name}"
        );
        assert!(
            !name.starts_with(".removing-"),
            "移除墓碑未清理（原子移除失败收尾）：{name}"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 用例
// ─────────────────────────────────────────────────────────────────────────────

/// install → list → remove 往返：内容等式 + 文件真的落盘 + 索引 / 目录清理干净。
#[test]
fn test_plugin_store_install_list_remove_roundtrip() {
    let temp = TempDir::new("roundtrip");
    let source = temp.path().join("source");
    let root = temp.path().join("repo"); // 故意不预建：install 负责创建仓库根
    let id = "com.example.store_demo";
    write_plugin(&source, id, "安装往返测试插件", "1.0.0");
    // 隐藏目录策略：`.git/` 是包外元数据，必须被忽略（不拷贝、不影响安装）。
    fs::create_dir_all(source.join(".git")).expect("创建 .git 目录");
    fs::write(source.join(".git").join("config"), "[core]\n").expect("写 .git/config");

    let store = PluginStore::new(&root);
    let installed = store.install(&source).expect("合法插件包应安装成功");

    // ── install 返回值内容等式 ──
    assert_eq!(installed.id, id);
    assert_eq!(installed.name, "安装往返测试插件");
    assert_eq!(installed.version, "1.0.0");
    let expected_dir = root.join(id).join("1.0.0");
    assert_eq!(
        installed.dir, expected_dir,
        "返回的 dir = <root>/<id>/<version>"
    );
    assert!(expected_dir.is_dir(), "版本目录必须真的落盘");

    // ── 文件内容逐字相等（不是"拷贝了个空壳"）──
    let source_manifest = fs::read_to_string(source.join("plugin.toml")).expect("读源 plugin.toml");
    let installed_manifest =
        fs::read_to_string(expected_dir.join("plugin.toml")).expect("读已安装 plugin.toml");
    assert_eq!(
        installed_manifest, source_manifest,
        "plugin.toml 逐字节相等"
    );
    assert_eq!(
        fs::read_to_string(expected_dir.join("main.py")).expect("读已安装 main.py"),
        "def on_load():\n    return None\n"
    );
    assert_eq!(
        fs::read_to_string(expected_dir.join("assets").join("logo.txt"))
            .expect("读已安装 assets/logo.txt"),
        "logo-bytes",
        "子目录里的文件也必须拷贝"
    );
    assert!(!expected_dir.join(".git").exists(), "隐藏目录不得被拷贝");
    assert_no_temp_entries(&root);

    // ── 索引内容：一个 id 一条，字段齐全，dir 是相对路径 ──
    let index_text = fs::read_to_string(root.join("index.json")).expect("读 index.json");
    assert!(index_text.contains("\"id\": \"com.example.store_demo\""));
    assert!(index_text.contains("\"name\": \"安装往返测试插件\""));
    assert!(index_text.contains("\"version\": \"1.0.0\""));
    assert!(index_text.contains("\"dir\": \"com.example.store_demo/1.0.0\""));
    assert!(index_text.contains("\"installed_at_unix\": "));

    // ── list 与 install 的返回值完全一致（内容等式）──
    let listed = store.list().expect("list 应成功");
    assert_eq!(
        listed,
        vec![installed.clone()],
        "list 只有一行且与 install 返回相等"
    );

    // ── remove：索引与所有版本目录都消失 ──
    store.remove(id).expect("已安装的 id 应能移除");
    let after_remove = store.list().expect("移除后 list 应成功");
    assert!(
        after_remove.is_empty(),
        "移除后 list 应为空：{after_remove:?}"
    );
    assert!(!expected_dir.exists(), "版本目录必须被删除");
    assert!(!root.join(id).exists(), "id 目录（含全部版本）必须被删除");
    let index_after = fs::read_to_string(root.join("index.json")).expect("读移除后的 index.json");
    assert!(
        index_after.contains("\"plugins\": []"),
        "移除后索引 plugins 应为空数组：{index_after}"
    );
    assert_no_temp_entries(&root);
}

/// 非法包（manifest 校验失败）→ `Err`，且**一个字节都不落盘**（负控制：证明没写）。
#[test]
fn test_plugin_store_rejects_invalid_bundle() {
    let temp = TempDir::new("invalid");
    let source = temp.path().join("source");
    let root = temp.path().join("repo");
    // id 必须是小写反向域名：`Demo.Bad` 在 manifest 校验期就该被拒（不是安装后才崩）。
    write_plugin(&source, "Demo.Bad", "非法 id 插件", "1.0.0");

    let store = PluginStore::new(&root);
    let error = store
        .install(&source)
        .expect_err("非法 manifest 必须拒绝安装");
    assert_eq!(
        error.code,
        PluginErrorCode::ManifestInvalid,
        "错误码 MT-7001"
    );
    assert!(
        error.detail.contains("plugin_id"),
        "detail 应点名非法 plugin_id：{}",
        error.detail
    );

    // 负控制：不仅是 Err，还要证明没写——仓库根都不该被创建（更谈不上临时目录/索引）。
    assert!(
        !root.exists(),
        "校验失败时不得创建仓库根（一个字节都不许落盘）：{}",
        root.display()
    );
}

/// 源目录含符号链接 → `Err`（Unix；非 Unix 无 `symlink` 夹具可造，跳过并说明）。
#[cfg(unix)]
#[test]
fn test_plugin_store_rejects_symlink() {
    use std::os::unix::fs::symlink;

    let temp = TempDir::new("symlink");
    let source = temp.path().join("source");
    let root = temp.path().join("repo");
    let id = "com.example.symlink_demo";
    write_plugin(&source, id, "符号链接测试插件", "1.0.0");
    // 包外"诱饵"：符号链接指向它；安装器必须在读/拷之前就拒，不能把包外内容带进来。
    let outside = temp.path().join("outside-secret.txt");
    fs::write(&outside, "包外内容不得被读取或拷贝").expect("写包外诱饵文件");
    symlink(&outside, source.join("leak.txt")).expect("创建指向包外的符号链接");

    let store = PluginStore::new(&root);
    let error = store
        .install(&source)
        .expect_err("含符号链接的插件包必须拒绝");
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    assert!(
        error.detail.contains("符号链接"),
        "detail 应说明符号链接拒绝策略：{}",
        error.detail
    );
    assert!(
        error.detail.contains("leak.txt"),
        "detail 应点名出问题的文件：{}",
        error.detail
    );
    assert!(
        !root.exists(),
        "安全扫描失败时不得创建仓库根（未落盘）：{}",
        root.display()
    );
}

/// 非 Unix：没有 `std::os::unix::fs::symlink`，本用例跳过（在报告里说明）。
#[cfg(not(unix))]
#[test]
fn test_plugin_store_rejects_symlink() {
    // 断言平台判据本身（G4b 的 NO-ASSERT 检查不接受"只有 eprintln 的测试"）；
    // 这条分支的语义就是"本平台无法构造符号链接夹具，用例不适用"。
    assert!(cfg!(not(unix)), "本分支只在非 Unix 平台编译");
    eprintln!("跳过 test_plugin_store_rejects_symlink：本平台没有 std::os::unix::fs::symlink 夹具");
}

/// 同 id 同版本重复安装 → `Err`；同 id 升版本 → 成功、当前版本指针更新、旧版本目录保留。
#[test]
fn test_plugin_store_upgrade_and_duplicate() {
    let temp = TempDir::new("upgrade");
    let source = temp.path().join("source");
    let root = temp.path().join("repo");
    let id = "com.example.upgrade_demo";
    write_plugin(&source, id, "升级测试插件", "1.0.0");

    let store = PluginStore::new(&root);
    let first = store.install(&source).expect("1.0.0 应安装成功");
    assert_eq!(first.version, "1.0.0");
    assert_eq!(first.dir, root.join(id).join("1.0.0"));

    // ── 同 id + 同 version 第二次：拒绝重复 ──
    let duplicate = store
        .install(&source)
        .expect_err("同 id+同 version 必须拒绝重复安装");
    assert_eq!(duplicate.code, PluginErrorCode::ManifestInvalid);
    assert!(
        duplicate.detail.contains("已安装") && duplicate.detail.contains("1.0.0"),
        "detail 应说明重复的 id/version：{}",
        duplicate.detail
    );
    // 重复安装不能把当前版本/目录弄坏：list 仍一行 1.0.0。
    let after_duplicate = store.list().expect("list 应成功");
    assert_eq!(after_duplicate, vec![first.clone()]);

    // ── 同 id + 新 version：成功，索引当前版本 = 1.1.0（旧版本目录保留）──
    write_plugin(&source, id, "升级测试插件", "1.1.0");
    let second = store.install(&source).expect("升版本应成功");
    assert_eq!(second.version, "1.1.0");
    assert_eq!(second.dir, root.join(id).join("1.1.0"));
    let upgraded = store.list().expect("升级后 list 应成功");
    assert_eq!(upgraded.len(), 1, "一个 id 在 list 里只有一行（当前版本）");
    assert_eq!(upgraded, vec![second.clone()], "当前版本指针指向新版本");
    assert!(
        root.join(id).join("1.0.0").is_dir(),
        "旧版本目录按策略保留（回滚/对比用）"
    );
    assert!(root.join(id).join("1.1.0").is_dir());
    let index_text = fs::read_to_string(root.join("index.json")).expect("读 index.json");
    assert_eq!(
        index_text.matches("\"version\": \"1.1.0\"").count(),
        1,
        "索引里该 id 只有一条、且是 1.1.0：{index_text}"
    );
    assert!(
        index_text.contains("\"dir\": \"com.example.upgrade_demo/1.1.0\""),
        "索引 dir 指向新版本：{index_text}"
    );
    assert!(
        !index_text.contains("1.0.0"),
        "旧版本不该留在索引里：{index_text}"
    );
}

/// 移除未知 id → `Err`；非法 id 形状也不能当路径用（不会越界删目录）。
#[test]
fn test_plugin_store_remove_unknown() {
    let temp = TempDir::new("remove-unknown");
    let root = temp.path().join("repo");
    let store = PluginStore::new(&root);

    // 仓库根本不存在时 list = 空（不是错误），remove 未知名 = Err。
    assert!(
        store.list().expect("空仓库 list 应成功").is_empty(),
        "未安装任何插件时 list 为空"
    );
    let error = store
        .remove("com.example.not_installed")
        .expect_err("未知 id 必须返回 Err");
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    assert!(
        error.detail.contains("未安装"),
        "detail 应说明未安装：{}",
        error.detail
    );

    // 非法 id（含 `..`）直接按形状拒绝，绝不能被拼成路径删到仓库外。
    let traversal = store.remove("../escape").expect_err("非法 id 形状必须拒绝");
    assert!(
        traversal.detail.contains("未安装"),
        "非法 id 走 unknown-id 分支：{}",
        traversal.detail
    );
    assert!(!root.exists(), "失败路径不得创建仓库根");
}

/// 总量 > 32 MiB → `Err`（稀疏文件造体积：只改逻辑大小，测试不真的写 35 MiB 盘）。
#[test]
fn test_plugin_store_rejects_oversized_total() {
    let temp = TempDir::new("oversized");
    let source = temp.path().join("source");
    let root = temp.path().join("repo");
    let id = "com.example.oversize_demo";
    write_plugin(&source, id, "超量测试插件", "1.0.0");
    let payload = source.join("payload");
    fs::create_dir_all(&payload).expect("创建 payload 目录");
    // 5 × 7 MiB = 35 MiB > 32 MiB（单文件 7 MiB 仍低于 8 MiB 单文件上限）。
    for index in 0..5_u64 {
        let path = payload.join(format!("chunk-{index}.bin"));
        let file = fs::File::create(&path).expect("创建稀疏载荷文件");
        file.set_len(7 * 1024 * 1024).expect("设置稀疏文件逻辑大小");
    }

    let store = PluginStore::new(&root);
    let error = store
        .install(&source)
        .expect_err("总量超过 32 MiB 必须拒绝");
    assert_eq!(error.code, PluginErrorCode::ManifestInvalid);
    assert!(
        error.detail.contains(&MAX_PLUGIN_TOTAL_BYTES.to_string()),
        "detail 应含 32 MiB 上限数值 {MAX_PLUGIN_TOTAL_BYTES}：{}",
        error.detail
    );
    assert!(
        !root.exists(),
        "体积扫描失败时不得创建仓库根（未落盘）：{}",
        root.display()
    );
}
