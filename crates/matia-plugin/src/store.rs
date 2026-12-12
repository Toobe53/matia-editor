// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 插件安装仓库（[`PluginStore`]）：校验 → 安全拷贝 → 原子安装 → 索引 → 升级/移除。
//!
//! 规格：`docs/dev/plugin-spec.md` §7（包目录与体积）/§9.1（目录布局）/§9.2（manifest
//! 校验）、`docs/dev/plugin-ui-extension.md` §1.4（`[ui]` 相对路径）；决策 ADR-0019。
//!
//! # 布局（本模块自己定的一部分，规格未逐字规定）
//!
//! ```text
//! <root>/
//! ├── index.json              # 索引（当前版本指针；手写 JSON，零依赖）
//! ├── <plugin_id>/
//! │   ├── 1.0.0/              # 每个已安装版本一个目录（旧版本保留）
//! │   └── 1.1.0/              # 索引里记的当前版本
//! └── .tmp-*/ .index-*/ .removing-*   # 安装/写索引/移除的临时目录（正常结束后不存在）
//! ```
//!
//! **索引格式**（`<root>/index.json`，UTF-8，键顺序固定）：
//!
//! ```json
//! {
//!   "plugins": [
//!     {
//!       "id": "com.example.jiaofu",
//!       "name": "教辅排版助手",
//!       "version": "1.1.0",
//!       "dir": "com.example.jiaofu/1.1.0",
//!       "installed_at_unix": 1765584000
//!     }
//!   ]
//! }
//! ```
//!
//! **一个 id 在索引里只有一条**：它指向该 id 的**当前版本**。同 id 多版本可以并存于
//! 磁盘（升级时旧版本目录保留），但只有索引里的那一条是"当前版本"；[`PluginStore::list`]
//! 因此按 id 返回一行（当前版本），顺序按 id 字典序（稳定）。
//!
//! # 安装器判定顺序（**不许"装完再崩"**，`plugin-spec.md` §7.5 末段）
//!
//! 1. **[`PluginBundle::load`] 先跑完所有校验**（manifest + `[ui]`），失败**原样返回**，
//!    一个字节都不落盘；
//! 2. **安全扫描**（仍不落盘）：拒绝符号链接（含指向包外）、拒绝非普通文件、
//!    拒绝非法文件名/路径逃逸，单文件 ≤ [`MAX_PLUGIN_FILE_BYTES`]、总量
//!    ≤ [`MAX_PLUGIN_TOTAL_BYTES`]、文件数 ≤ [`MAX_PLUGIN_FILES`]；
//! 3. **落盘**：先建 `<root>`，拷贝进 `<root>/.tmp-<pid>-<计数器>-<纳秒>/`，
//!    再 `fs::rename` 到 `<root>/<id>/<version>/`——rename 是原子的，用户永远看不到
//!    "拷了一半"的插件目录；
//! 4. **更新索引**：`index.json` 先写 `.index-*.json` 再 rename 覆盖；索引写失败时
//!    已 rename 的版本目录会被回滚删除（安装 = 全有或全无）。
//!
//! # 隐藏项策略（本模块的显式策略，规格未规定）
//!
//! 源目录里**以 `.` 开头的文件/目录一律忽略**（不拷贝、不检查、不报错）：`.git/`、
//! `.DS_Store`、编辑器临时目录都是包外元数据，不属于插件载荷。忽略发生在**递归之前**，
//! 所以 `.git/` 里的符号链接也不会被读。
//!
//! # 升级/移除策略
//!
//! - **同 id + 同 version 已存在**（目标目录已在，或索引里当前版本就是它）→ `Err`，
//!   拒绝重复安装；
//! - **同 id + 不同 version** → 安装到新版本目录，成功后把索引的当前版本指针指向新版本，
//!   **旧版本目录保留**（回滚/对比用；[`PluginStore::remove`] 会连同旧版本一起删）；
//! - **移除**：把 `<root>/<id>/`（所有版本）先原子 rename 成 `.removing-*` 墓碑，再更新
//!   索引，最后删墓碑。索引写失败时墓碑 rename 回原目录（移除也是全有或全无）。
//!
//! # H4 / 零依赖
//!
//! 本模块的产物只有磁盘文件与 own 的纯数据（`String`/`PathBuf`），不碰 `Tree`/`Node`，
//! 不给任何东西发可写句柄。实现只用 `std`（`fs`/`path`/`collections`/`time`），
//! 不引 `serde`/`walkdir`/`tempfile`——索引 JSON 是本模块的手写子集（见
//! [`parse_json_document`]），临时目录用 `<root>` 下的隐藏目录 + 进程 id/计数器/纳秒唯一名。
//!
//! # 错误码
//!
//! 本 crate 的 [`PluginErrorCode`] 里**没有**安装器专属编号（`error.rs` 不在本任务写域），
//! 所以安装/索引/移除的失败统一用 `MT-7001`（`ManifestInvalid`）承载，detail 里写清
//! **路径 + 原因 + 是校验阶段还是落盘阶段**。见任务报告的"偏离规格"。
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{PluginError, PluginErrorCode};
use crate::loader::PluginBundle;
use crate::manifest::{PluginId, SemVer};

/// 单个插件文件的字节上限：**8 MiB**。
///
/// `plugin-spec.md` 没有给安装期单文件上限；本实现取与插件 API 的 8 MiB 数据上限
/// 同量级的保守值（插件的 `plugin.toml`/`.py`/资源都远小于它），防止病态文件把
/// 磁盘/拷贝时间拖爆。
pub const MAX_PLUGIN_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// 单个插件包全部文件的总字节上限：**32 MiB**。
pub const MAX_PLUGIN_TOTAL_BYTES: u64 = 32 * 1024 * 1024;

/// 单个插件包的文件数上限：**256 个**（目录不计数；隐藏项不计入）。
pub const MAX_PLUGIN_FILES: usize = 256;

/// `index.json` 的读取上限：**1 MiB**（正常索引 ≤ 每个插件 ~200 B；防病态文件）。
pub const MAX_INDEX_BYTES: u64 = 1024 * 1024;

/// 索引文件名（住在 `<root>/index.json`）。
pub const INDEX_FILE_NAME: &str = "index.json";

/// 安装临时目录前缀（`<root>/.tmp-<pid>-<计数器>-<纳秒>`）。
const TMP_PREFIX: &str = ".tmp-";

/// 索引临时文件前缀（`<root>/.index-<pid>-<计数器>-<纳秒>.json`）。
const INDEX_TMP_PREFIX: &str = ".index-";

/// 移除墓碑前缀（`<root>/.removing-<id>-<pid>-<计数器>-<纳秒>`）。
const REMOVING_PREFIX: &str = ".removing-";

/// 索引 JSON 的最大嵌套层数（防御手改索引里的深嵌套）。
const MAX_JSON_DEPTH: usize = 32;

/// 一个已安装的插件（`list()` 的一行，也是 `install()` 的返回值）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledPlugin {
    /// 插件 id（反向域名，`PluginId` 的规范字符串）
    pub id: String,
    /// 展示名（来自当前版本的 `plugin.toml`）
    pub name: String,
    /// 当前版本（SemVer 三段）
    pub version: String,
    /// 版本目录的绝对路径：`<root>/<id>/<version>`
    pub dir: PathBuf,
}

/// 插件安装仓库：`root` 下放 `<id>/<version>/` 版本目录与 `index.json` 索引。
///
/// 构造是纯的（[`PluginStore::new`] 不碰磁盘）；`root` 目录在第一次 [`PluginStore::install`]
/// 时才创建，`list` 在 root 不存在时返回空列表。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginStore {
    root: PathBuf,
}

impl PluginStore {
    /// 造一个仓库句柄（不创建目录、不读索引）。
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// 安装一个插件包目录（`source_dir` 内含 `plugin.toml`）。
    ///
    /// 判定顺序见模块文档：**校验 → 安全扫描 → 临时目录拷贝 → 原子 rename → 索引**。
    /// 校验/扫描失败时 `<root>` 下一个字节都不会留下；落盘阶段失败时会清理临时目录，
    /// 索引写失败时会把已 rename 的版本目录回滚删除。
    ///
    /// 错误：包非法（同 [`PluginBundle::load`] 的错误码/文案）、源目录含符号链接/非普通
    /// 文件/非法文件名、体积或文件数超限、同 id+同 version 重复安装、磁盘 I/O 失败。
    pub fn install(&self, source_dir: &Path) -> Result<InstalledPlugin, PluginError> {
        // ① 校验（不落盘）：失败原样返回，绝不"装完再崩"。
        let bundle = PluginBundle::load(source_dir)?;
        // ② 安全扫描（仍不落盘）：符号链接/路径形状/体积/文件数。
        let source_root = canonical_source(source_dir)?;
        let files = collect_source_files(&source_root)?;

        let id = bundle.manifest.id.as_str().to_string();
        let name = bundle.manifest.name.clone();
        let version = bundle.manifest.version.to_string();
        let id_dir = self.root.join(&id);
        let dest = id_dir.join(&version);

        // 重复安装前先读索引：索引读不出来（损坏/不可读）就失败，不在坏索引上继续写。
        let mut entries = self.read_index()?;
        let already_installed = entries
            .get(&id)
            .map(|entry| entry.version == version)
            .unwrap_or(false);
        if already_installed || dest.exists() {
            return Err(plugin_error(format!(
                "插件 `{id}` 版本 `{version}` 已安装（目录 `{}` 已存在；拒绝重复安装，\
                 请先 `plugin remove {id}` 或换版本号）",
                dest.display()
            )));
        }

        // ③ 落盘：root → 隐藏临时目录 → 原子 rename。
        fs::create_dir_all(&self.root)
            .map_err(|error| io_error("创建插件仓库根", &self.root, &error))?;
        let staging = self.root.join(format!("{TMP_PREFIX}{}", unique_suffix()));
        fs::create_dir(&staging).map_err(|error| io_error("创建安装临时目录", &staging, &error))?;
        if let Err(error) = copy_files(&source_root, &files, &staging) {
            remove_dir_all_quietly(&staging);
            return Err(error);
        }
        fs::create_dir_all(&id_dir).map_err(|error| io_error("创建插件目录", &id_dir, &error))?;
        if let Err(error) = fs::rename(&staging, &dest) {
            remove_dir_all_quietly(&staging);
            return Err(io_error("原子安装（rename 到版本目录）", &dest, &error));
        }

        // ④ 索引：一个 id 一条 = 当前版本。
        entries.insert(
            id.clone(),
            IndexEntry {
                id: id.clone(),
                name: name.clone(),
                version: version.clone(),
                dir: format!("{id}/{version}"),
                installed_at_unix: now_unix_seconds(),
            },
        );
        if let Err(error) = self.write_index(&entries) {
            // 索引失败 = 安装失败：把已 rename 的版本目录删掉，保持"全有或全无"。
            remove_dir_all_quietly(&dest);
            return Err(error);
        }
        Ok(InstalledPlugin {
            id,
            name,
            version,
            dir: dest,
        })
    }

    /// 列出所有已安装插件（**每个 id 一行** = 索引里的当前版本），按 id 字典序。
    ///
    /// root 或索引不存在 → 空列表（不是错误：还没装过任何插件）。
    pub fn list(&self) -> Result<Vec<InstalledPlugin>, PluginError> {
        let entries = self.read_index()?;
        Ok(entries
            .into_values()
            .map(|entry| InstalledPlugin {
                id: entry.id,
                name: entry.name,
                version: entry.version,
                dir: self.root.join(&entry.dir),
            })
            .collect())
    }

    /// 移除一个插件的**所有版本**目录与索引项；未知 id → `Err`。
    ///
    /// 顺序：`<root>/<id>/` 原子 rename 成墓碑 → 更新索引 → 删墓碑。索引写失败会把
    /// 墓碑 rename 回原目录；删墓碑失败只留下隐藏的 `.removing-*` 目录（不影响
    /// `list`/重装，见报告"未解决风险"）。
    pub fn remove(&self, id: &str) -> Result<(), PluginError> {
        // id 会变成路径分量：先按 manifest 的同一套规则校验，非法形状不能碰磁盘。
        let parsed = PluginId::parse(id).map_err(|_| self.unknown_id_error(id))?;
        let id = parsed.as_str().to_string();
        let mut entries = self.read_index()?;
        if !entries.contains_key(&id) {
            return Err(self.unknown_id_error(&id));
        }
        let id_dir = self.root.join(&id);
        let tombstone = self
            .root
            .join(format!("{REMOVING_PREFIX}{id}-{}", unique_suffix()));
        let mut moved = false;
        if id_dir.exists() {
            fs::rename(&id_dir, &tombstone)
                .map_err(|error| io_error("移除插件（rename 到移除墓碑）", &id_dir, &error))?;
            moved = true;
        }
        entries.remove(&id);
        if let Err(error) = self.write_index(&entries) {
            if moved {
                let _ = fs::rename(&tombstone, &id_dir);
            }
            return Err(error);
        }
        if moved {
            remove_dir_all_quietly(&tombstone);
        }
        Ok(())
    }

    /// 读索引；root 或索引文件不存在 → 空表。
    fn read_index(&self) -> Result<BTreeMap<String, IndexEntry>, PluginError> {
        let path = self.root.join(INDEX_FILE_NAME);
        match fs::read(&path) {
            Ok(bytes) => {
                if bytes.len() as u64 > MAX_INDEX_BYTES {
                    return Err(plugin_error(format!(
                        "插件索引 `{}` 大小 {} 字节 > {MAX_INDEX_BYTES} 字节上限（索引损坏？）",
                        path.display(),
                        bytes.len()
                    )));
                }
                let text = std::str::from_utf8(&bytes).map_err(|_| {
                    plugin_error(format!(
                        "插件索引 `{}` 不是合法 UTF-8（手工改坏？）",
                        path.display()
                    ))
                })?;
                parse_index(text, &path)
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(error) => Err(io_error("读取插件索引", &path, &error)),
        }
    }

    /// 原子写索引（先 `.index-*.json` 再 rename 覆盖）。
    fn write_index(&self, entries: &BTreeMap<String, IndexEntry>) -> Result<(), PluginError> {
        let path = self.root.join(INDEX_FILE_NAME);
        let tmp = self
            .root
            .join(format!("{INDEX_TMP_PREFIX}{}.json", unique_suffix()));
        fs::write(&tmp, render_index(entries).as_bytes())
            .map_err(|error| io_error("写索引临时文件", &tmp, &error))?;
        match fs::rename(&tmp, &path) {
            Ok(()) => Ok(()),
            Err(error) => {
                // Windows 上 rename 不能覆盖已存在文件：先删目标再重试一次。
                // （Unix 的 rename 原子覆盖；这里只是让契约跨平台一致。）
                if path.exists() && fs::remove_file(&path).is_ok() {
                    return fs::rename(&tmp, &path)
                        .map_err(|retry| io_error("写插件索引", &path, &retry));
                }
                let _ = fs::remove_file(&tmp);
                Err(io_error("写插件索引", &path, &error))
            }
        }
    }

    /// "未知 id"错误（`remove` 专用；带 root，便于用户知道查的是哪个仓库）。
    fn unknown_id_error(&self, id: &str) -> PluginError {
        plugin_error(format!(
            "插件 `{id}` 未安装（仓库根 `{}` 的索引里没有它；先 `matia plugin install <目录>`）",
            self.root.display()
        ))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 安全扫描与拷贝
// ─────────────────────────────────────────────────────────────────────────────

/// 待拷贝的一个普通文件：包内相对路径 + 期望字节数（扫描期 `metadata.len()`）。
#[derive(Debug, Clone)]
struct SourceFile {
    /// 相对包根的路径（由 `read_dir` 的分量拼出来，**不含 `..`/绝对路径**）
    relative: PathBuf,
    /// 文件字节数（>`fs::copy` 的实际拷贝量会再对一次）
    bytes: u64,
}

/// 把源目录解析成真实路径（源目录本身可以是符号链接，用户显式指定的根）。
fn canonical_source(source_dir: &Path) -> Result<PathBuf, PluginError> {
    fs::canonicalize(source_dir).map_err(|error| io_error("解析插件源目录", source_dir, &error))
}

/// 递归扫描包内**普通文件**，同时做全部安全/体积检查（不读文件内容、不落盘）。
///
/// 拒绝：符号链接、非普通文件（FIFO/socket/设备）、非 UTF-8/控制字符/非法形状的文件名、
/// 单文件超限、总量超限、文件数超限。隐藏项（`.` 开头）在递归**之前**跳过。
fn collect_source_files(root: &Path) -> Result<Vec<SourceFile>, PluginError> {
    let mut files: Vec<SourceFile> = Vec::new();
    let mut total_bytes: u64 = 0;
    // 迭代式深度优先（不用递归，避免病态深目录打爆调用栈）；元素是包内相对目录。
    let mut pending: Vec<PathBuf> = vec![PathBuf::new()];
    while let Some(relative_dir) = pending.pop() {
        let abs_dir = root.join(&relative_dir);
        let read_dir =
            fs::read_dir(&abs_dir).map_err(|error| io_error("读插件源目录", &abs_dir, &error))?;
        let mut entries = Vec::new();
        for entry in read_dir {
            entries.push(entry.map_err(|error| io_error("读插件源目录项", &abs_dir, &error))?);
        }
        // 排序让错误报告与文件清单确定（STD-T02；也便于测试内容相等）。
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                return Err(plugin_error(format!(
                    "插件源目录 `{}` 里有非 UTF-8 文件名（{}）；插件包路径必须是 UTF-8",
                    abs_dir.display(),
                    file_name.to_string_lossy()
                )));
            };
            if !is_safe_file_name(name) {
                return Err(plugin_error(format!(
                    "插件源目录 `{}` 里有非法文件名 `{name}`（不许空名 / `.` / `..` / \
                     路径分隔符 / 控制字符）",
                    abs_dir.display()
                )));
            }
            // 隐藏项策略：`.git/`、`.DS_Store` 等是包外元数据，直接忽略（递归前跳过）。
            if name.starts_with('.') {
                continue;
            }
            let relative = relative_dir.join(name);
            let file_type = entry
                .file_type()
                .map_err(|error| io_error("读插件源文件类型", &root.join(&relative), &error))?;
            if file_type.is_symlink() {
                return Err(symlink_error(&root.join(&relative), "源目录里出现符号链接"));
            }
            if file_type.is_dir() {
                pending.push(relative);
                continue;
            }
            if !file_type.is_file() {
                return Err(plugin_error(format!(
                    "插件源文件 `{}` 不是普通文件（FIFO/socket/设备文件不允许进插件包）",
                    root.join(&relative).display()
                )));
            }
            let metadata = entry
                .metadata()
                .map_err(|error| io_error("读插件源文件元数据", &root.join(&relative), &error))?;
            let bytes = metadata.len();
            if bytes > MAX_PLUGIN_FILE_BYTES {
                return Err(plugin_error(format!(
                    "插件源文件 `{}` 大小 {bytes} 字节 > {MAX_PLUGIN_FILE_BYTES} 字节单文件上限",
                    root.join(&relative).display()
                )));
            }
            total_bytes = total_bytes.checked_add(bytes).ok_or_else(|| {
                plugin_error(format!(
                    "插件包总字节数溢出（源目录 `{}`）；包体异常",
                    root.display()
                ))
            })?;
            if total_bytes > MAX_PLUGIN_TOTAL_BYTES {
                return Err(plugin_error(format!(
                    "插件包总大小 > {MAX_PLUGIN_TOTAL_BYTES} 字节上限（已累计 {total_bytes} 字节；\
                     源目录 `{}`）",
                    root.display()
                )));
            }
            if files.len() >= MAX_PLUGIN_FILES {
                return Err(plugin_error(format!(
                    "插件包文件数 > {MAX_PLUGIN_FILES} 个上限（源目录 `{}`）",
                    root.display()
                )));
            }
            files.push(SourceFile { relative, bytes });
        }
    }
    files.sort_by(|left, right| left.relative.cmp(&right.relative));
    Ok(files)
}

/// 把扫描到的普通文件按相对路径原样拷进 `staging`（父目录自动创建）。
///
/// 拷贝前**再查一次** `symlink_metadata`：扫描与拷贝之间源文件可能被换掉（TOCTOU），
/// 换成符号链接/非普通文件/超限一律失败。目标路径必须是 `staging` 的后代（防御性检查，
/// 相对路径来自 `read_dir` 分量，理论上不可能逃逸）。
fn copy_files(root: &Path, files: &[SourceFile], staging: &Path) -> Result<(), PluginError> {
    for file in files {
        let source = root.join(&file.relative);
        let target = staging.join(&file.relative);
        if !target.starts_with(staging) {
            return Err(plugin_error(format!(
                "插件内路径 `{}` 逃逸出安装临时目录 `{}`（拒绝）",
                file.relative.display(),
                staging.display()
            )));
        }
        let metadata = fs::symlink_metadata(&source)
            .map_err(|error| io_error("读插件源文件元数据", &source, &error))?;
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            return Err(symlink_error(
                &source,
                "拷贝阶段发现符号链接（源在扫描后被替换？）",
            ));
        }
        if !file_type.is_file() {
            return Err(plugin_error(format!(
                "插件源文件 `{}` 在拷贝阶段不是普通文件（拒绝）",
                source.display()
            )));
        }
        if metadata.len() > MAX_PLUGIN_FILE_BYTES {
            return Err(plugin_error(format!(
                "插件源文件 `{}` 在拷贝阶段大小 {} 字节 > {MAX_PLUGIN_FILE_BYTES} 字节上限",
                source.display(),
                metadata.len()
            )));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| io_error("创建安装临时子目录", parent, &error))?;
        }
        let copied = fs::copy(&source, &target)
            .map_err(|error| io_error("拷贝插件文件", &source, &error))?;
        // 纵深防御：metadata 与 read 之间文件可能变大（TOCTOU），按实际拷贝到的字节数再查。
        if copied != metadata.len() {
            return Err(plugin_error(format!(
                "插件源文件 `{}` 在拷贝期间发生变化（期望 {} 字节，实拷 {copied} 字节；拒绝）",
                source.display(),
                metadata.len()
            )));
        }
        if copied > MAX_PLUGIN_FILE_BYTES || copied != file.bytes {
            return Err(plugin_error(format!(
                "插件源文件 `{}` 拷贝字节数 {copied} 与扫描结果 {} 不一致（源在安装期间被改；拒绝）",
                source.display(),
                file.bytes
            )));
        }
    }
    Ok(())
}

/// 包内单个文件名的形状：非空、不是 `.`/`..`、不含路径分隔符、不含控制字符。
///
/// （`read_dir` 给的名字理论上不含 `/`；这里仍拒绝 `\\`/`/`，让"包内相对路径"在
/// Windows 上也不会变成绝对路径/盘符路径。）
fn is_safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains(':')
        && !name.chars().any(char::is_control)
}

// ─────────────────────────────────────────────────────────────────────────────
// 索引（读写 + 最小 JSON 子集）
// ─────────────────────────────────────────────────────────────────────────────

/// 索引里的一条：一个 id 的**当前版本**。
#[derive(Debug, Clone, PartialEq, Eq)]
struct IndexEntry {
    id: String,
    name: String,
    version: String,
    /// 相对 `<root>` 的版本目录（`<id>/<version>`；写死形状，读回时校验）
    dir: String,
    installed_at_unix: u64,
}

/// 解析索引文本（索引损坏 → `MT-7001`，detail 带索引路径与字节偏移）。
fn parse_index(text: &str, path: &Path) -> Result<BTreeMap<String, IndexEntry>, PluginError> {
    let value = parse_json_document(text, path)?;
    let JsonValue::Object(mut object) = value else {
        return Err(index_corrupt(path, "根值不是对象"));
    };
    let Some(JsonValue::Array(items)) = object.remove("plugins") else {
        return Err(index_corrupt(path, "缺 `plugins` 数组"));
    };
    let mut entries = BTreeMap::new();
    for item in items {
        let JsonValue::Object(entry) = item else {
            return Err(index_corrupt(path, "`plugins[]` 的元素不是对象"));
        };
        let id = take_string(&entry, "id", path)?;
        let name = take_string(&entry, "name", path)?;
        let version = take_string(&entry, "version", path)?;
        let dir = take_string(&entry, "dir", path)?;
        let installed_at_unix = take_int(&entry, "installed_at_unix", path)?;
        // 索引项的形状再校验一次：手工改坏的索引不许把路径变成逃逸（`id` 会进路径）。
        let parsed_id = PluginId::parse(&id)
            .map_err(|error| index_corrupt(path, &format!("索引项 id 非法：{}", error.detail)))?;
        let parsed_version = SemVer::parse(&version).map_err(|error| {
            index_corrupt(path, &format!("索引项 version 非法：{}", error.detail))
        })?;
        let expected_dir = format!("{}/{}", parsed_id.as_str(), parsed_version);
        if dir != expected_dir {
            return Err(index_corrupt(
                path,
                &format!("索引项 dir `{dir}` 与 id/version 推出的 `{expected_dir}` 不一致"),
            ));
        }
        if installed_at_unix < 0 {
            return Err(index_corrupt(path, "`installed_at_unix` 不能为负"));
        }
        let entry = IndexEntry {
            id,
            name,
            version,
            dir,
            installed_at_unix: u64::try_from(installed_at_unix)
                .map_err(|_| index_corrupt(path, "`installed_at_unix` 越界"))?,
        };
        if entries.insert(entry.id.clone(), entry).is_some() {
            return Err(index_corrupt(path, "同一个 plugin id 在索引里出现了两次"));
        }
    }
    Ok(entries)
}

/// 从索引项对象里取一个字符串字段（缺字段/类型不对 → 索引损坏）。
fn take_string(
    entry: &BTreeMap<String, JsonValue>,
    key: &str,
    path: &Path,
) -> Result<String, PluginError> {
    match entry.get(key) {
        Some(JsonValue::Str(text)) => Ok(text.clone()),
        Some(_) => Err(index_corrupt(path, &format!("`{key}` 不是字符串"))),
        None => Err(index_corrupt(path, &format!("缺 `{key}` 字段"))),
    }
}

/// 从索引项对象里取一个整数字段。
fn take_int(
    entry: &BTreeMap<String, JsonValue>,
    key: &str,
    path: &Path,
) -> Result<i64, PluginError> {
    match entry.get(key) {
        Some(JsonValue::Int(value)) => Ok(*value),
        Some(_) => Err(index_corrupt(path, &format!("`{key}` 不是整数"))),
        None => Err(index_corrupt(path, &format!("缺 `{key}` 字段"))),
    }
}

/// 渲染索引文本：`plugins` 按 id 升序，字段顺序固定，2 空格缩进 + 结尾换行。
fn render_index(entries: &BTreeMap<String, IndexEntry>) -> String {
    let mut out = String::from("{\n  \"plugins\": [");
    if entries.is_empty() {
        out.push_str("]\n}\n");
        return out;
    }
    // BTreeMap 迭代本身按 id 升序（确定性）。
    for (index, entry) in entries.values().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("\n    {\n      \"id\": ");
        push_json_string(&mut out, &entry.id);
        out.push_str(",\n      \"name\": ");
        push_json_string(&mut out, &entry.name);
        out.push_str(",\n      \"version\": ");
        push_json_string(&mut out, &entry.version);
        out.push_str(",\n      \"dir\": ");
        push_json_string(&mut out, &entry.dir);
        out.push_str(",\n      \"installed_at_unix\": ");
        out.push_str(&entry.installed_at_unix.to_string());
        out.push_str("\n    }");
    }
    out.push_str("\n  ]\n}\n");
    out
}

/// 追加一个 JSON 字符串字面量（`"` 包裹 + 转义）。
fn push_json_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            ch if (ch as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

/// 最小 JSON 子集的值。
///
/// 只覆盖索引需要的四种：对象 / 数组 / 字符串 / 整数（无 bool/null/浮点）。
/// 未知**字段**忽略（向前兼容），未知**值类型**拒收——索引是本模块自己写的格式，
/// 严格一点比"猜"安全。
#[derive(Debug, Clone, PartialEq, Eq)]
enum JsonValue {
    /// 整数（浮点字面量直接拒）
    Int(i64),
    /// 字符串（已解转义）
    Str(String),
    /// 数组
    Array(Vec<JsonValue>),
    /// 对象（键按原文顺序；重复键在解析层就是错误）
    Object(BTreeMap<String, JsonValue>),
}

/// 解析一份 UTF-8 索引 JSON（失败 → 索引损坏 `MT-7001`，detail 带字节偏移）。
fn parse_json_document(text: &str, path: &Path) -> Result<JsonValue, PluginError> {
    let mut parser = JsonParser {
        text,
        bytes: text.as_bytes(),
        pos: 0,
        path,
    };
    parser.skip_whitespace();
    let value = parser.parse_value(0)?;
    parser.skip_whitespace();
    if parser.pos != parser.bytes.len() {
        return Err(parser.error("根值之后还有多余内容"));
    }
    Ok(value)
}

/// 手写 JSON 子集解析器（只读、无 `unwrap`；索引格式的唯一实现）。
struct JsonParser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
    path: &'a Path,
}

impl JsonParser<'_> {
    /// 造一个带字节偏移的"索引损坏"错误。
    fn error(&self, detail: impl Into<String>) -> PluginError {
        index_corrupt(
            self.path,
            &format!("JSON 解析失败（字节 {}）：{}", self.pos, detail.into()),
        )
    }

    /// 跳过空白（JSON 的 ` ` `\t` `\n` `\r`）。
    fn skip_whitespace(&mut self) {
        while let Some(byte) = self.bytes.get(self.pos).copied() {
            match byte {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => return,
            }
        }
    }

    /// 解析一个值（`depth` 防深嵌套）。
    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, PluginError> {
        if depth > MAX_JSON_DEPTH {
            return Err(self.error(format!("嵌套超过 {MAX_JSON_DEPTH} 层")));
        }
        match self.bytes.get(self.pos).copied() {
            None => Err(self.error("意外结束")),
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'"') => self.parse_string().map(JsonValue::Str),
            Some(byte) if byte == b'-' || byte.is_ascii_digit() => self.parse_int(),
            Some(_) => Err(self.error("非法的值起始字符（索引子集只认对象/数组/字符串/整数）")),
        }
    }

    /// 解析对象。
    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, PluginError> {
        self.pos += 1; // '{'
        let mut entries = BTreeMap::new();
        self.skip_whitespace();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(entries));
        }
        loop {
            self.skip_whitespace();
            if self.bytes.get(self.pos) != Some(&b'"') {
                return Err(self.error("对象键必须是字符串"));
            }
            let key = self.parse_string()?;
            self.skip_whitespace();
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err(self.error("对象键之后缺冒号"));
            }
            self.pos += 1;
            self.skip_whitespace();
            let value = self.parse_value(depth)?;
            if entries.insert(key.clone(), value).is_some() {
                return Err(self.error(format!("对象键 `{key}` 重复")));
            }
            self.skip_whitespace();
            match self.bytes.get(self.pos).copied() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(entries));
                }
                Some(_) => return Err(self.error("对象里期望 `,` 或 `}`")),
                None => return Err(self.error("对象未闭合")),
            }
        }
    }

    /// 解析数组。
    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, PluginError> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            self.skip_whitespace();
            items.push(self.parse_value(depth)?);
            self.skip_whitespace();
            match self.bytes.get(self.pos).copied() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                }
                Some(_) => return Err(self.error("数组里期望 `,` 或 `]`")),
                None => return Err(self.error("数组未闭合")),
            }
        }
    }

    /// 解析字符串（处理 `"` `\` 与 0x20 以下原始控制字符的拒绝）。
    fn parse_string(&mut self) -> Result<String, PluginError> {
        self.pos += 1; // '"'
        let mut out = String::new();
        loop {
            match self.bytes.get(self.pos).copied() {
                None => return Err(self.error("字符串未闭合")),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    self.parse_escape(&mut out)?;
                }
                Some(byte) if byte < 0x20 => {
                    return Err(self.error("字符串里不允许原始控制字符（0x00–0x1F）"))
                }
                Some(_) => {
                    let rest = self
                        .text
                        .get(self.pos..)
                        .ok_or_else(|| self.error("非法 UTF-8"))?;
                    let ch = rest
                        .chars()
                        .next()
                        .ok_or_else(|| self.error("字符串里的非法字符"))?;
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    /// 解析一个反斜杠转义（调用前 `\` 已消费）。
    fn parse_escape(&mut self, out: &mut String) -> Result<(), PluginError> {
        match self.bytes.get(self.pos).copied() {
            None => Err(self.error("转义未完成")),
            Some(b'"') => {
                out.push('"');
                self.pos += 1;
                Ok(())
            }
            Some(b'\\') => {
                out.push('\\');
                self.pos += 1;
                Ok(())
            }
            Some(b'/') => {
                out.push('/');
                self.pos += 1;
                Ok(())
            }
            Some(b'b') => {
                out.push('\u{0008}');
                self.pos += 1;
                Ok(())
            }
            Some(b'f') => {
                out.push('\u{000C}');
                self.pos += 1;
                Ok(())
            }
            Some(b'n') => {
                out.push('\n');
                self.pos += 1;
                Ok(())
            }
            Some(b'r') => {
                out.push('\r');
                self.pos += 1;
                Ok(())
            }
            Some(b't') => {
                out.push('\t');
                self.pos += 1;
                Ok(())
            }
            Some(b'u') => {
                self.pos += 1;
                self.parse_unicode_escape(out)
            }
            Some(_) => Err(self.error("不支持的转义字符")),
        }
    }

    /// 解析 `\uXXXX`（`pos` 指向 `u` 之后的第一个 hex；只接受 BMP 标量，
    /// 索引里不会出现代理对——名字/路径都是 UTF-8 原文写出）。
    fn parse_unicode_escape(&mut self, out: &mut String) -> Result<(), PluginError> {
        let code = self.parse_hex4()?;
        let ch = char::from_u32(u32::from(code))
            .ok_or_else(|| self.error("`\\u` 转义不是合法 Unicode 标量（拒绝代理对）"))?;
        out.push(ch);
        Ok(())
    }

    /// 读 4 个 hex 字符（`pos` 指向第一个）。
    fn parse_hex4(&mut self) -> Result<u16, PluginError> {
        let mut value: u16 = 0;
        for _ in 0..4 {
            let byte = self
                .bytes
                .get(self.pos)
                .copied()
                .ok_or_else(|| self.error("`\\u` 转义不完整"))?;
            let digit = hex_value(byte).ok_or_else(|| self.error("`\\u` 转义里有非 hex 字符"))?;
            value = value * 16 + u16::from(digit);
            self.pos += 1;
        }
        Ok(value)
    }

    /// 解析整数（拒绝浮点/指数；`i64` 溢出报错）。
    fn parse_int(&mut self) -> Result<JsonValue, PluginError> {
        let start = self.pos;
        let negative = self.bytes.get(self.pos) == Some(&b'-');
        if negative {
            self.pos += 1;
        }
        let digits_start = self.pos;
        let mut value: i64 = 0;
        while let Some(byte) = self.bytes.get(self.pos).copied() {
            if !byte.is_ascii_digit() {
                break;
            }
            let digit = i64::from(byte - b'0');
            value = value
                .checked_mul(10)
                .and_then(|value| value.checked_add(digit))
                .ok_or_else(|| self.error("整数溢出 i64"))?;
            self.pos += 1;
        }
        if self.pos == digits_start {
            return Err(self.error("整数缺数字"));
        }
        if let Some(byte) = self.bytes.get(self.pos).copied() {
            if byte == b'.' || byte == b'e' || byte == b'E' {
                return Err(self.error("索引子集不接受浮点/指数"));
            }
        }
        let value = if negative { -value } else { value };
        if self.pos == start {
            return Err(self.error("整数为空"));
        }
        Ok(JsonValue::Int(value))
    }
}

/// 一个 hex 字符 → 数值。
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 错误与工具
// ─────────────────────────────────────────────────────────────────────────────

/// 安装/索引/移除类错误统一用 `MT-7001` 承载（`error.rs` 不在本任务写域，见模块文档）。
fn plugin_error(detail: impl Into<String>) -> PluginError {
    PluginError::new(PluginErrorCode::ManifestInvalid, detail.into())
}

/// 索引损坏（`MT-7001`，detail 带索引路径）。
fn index_corrupt(path: &Path, detail: &str) -> PluginError {
    plugin_error(format!(
        "插件索引 `{}` 损坏：{detail}（可删掉该文件后重装，或用 `plugin list` 复核）",
        path.display()
    ))
}

/// 符号链接错误（detail 带链接路径 + 策略说明）。
fn symlink_error(path: &Path, what: &str) -> PluginError {
    plugin_error(format!(
        "{what}：`{}` 是符号链接（插件包只收普通文件；`plugin-spec.md` §7.5「不许装完再崩」\
         要求安装期拒绝，符号链接可能指向包外或安装后失效）",
        path.display()
    ))
}

/// I/O 失败 → `MT-7001`（detail 带动作/路径与原始错误）。
fn io_error(action: &str, path: &Path, error: &std::io::Error) -> PluginError {
    plugin_error(format!("{action} `{}` 失败：{error}", path.display()))
}

/// 当前 Unix 秒（系统时钟早于 epoch 时返回 0，不 panic）。
fn now_unix_seconds() -> u64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_secs(),
        Err(_) => 0,
    }
}

/// 进程内唯一的临时名后缀（进程 id + 进程内计数器 + 纳秒；零第三方依赖的唯一性来源）。
fn unique_suffix() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let counter = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{}-{counter}-{nanos}", std::process::id())
}

/// 尽力删除一棵临时目录树（失败只留隐藏垃圾，不把清理错误升级成主错误）。
fn remove_dir_all_quietly(path: &Path) {
    if path.exists() {
        let _ = fs::remove_dir_all(path);
    }
}
