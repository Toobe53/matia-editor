// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `.mta` 文档**写回**（保存闭环，V-5 / R-47）：语义树 + manifest + 附属条目 → 容器 → 原子落盘。
//!
//! # 为什么在 core 而不是各壳层各写一份
//!
//! `.mta` 的容器格式只有 [`crate::container`] 一个实现（R-01 的唯一入口原则）。保存是
//! 同一条链路的反向：**写出必须能被本仓的读取路径读回**。如果 CLI 与桌面壳各写一份
//! "打开→拼条目→落盘"，格式演进就会出现第三、第四份实现——这正是
//! [`crate::container`] 模块文档要消灭的形态。所以高层保存（含原子写盘）放在 core 的
//! 本模块，CLI/桌面只负责取数据与展示结果。
//!
//! # 条目构成（与 `docs/mta-spec.md` §1 一致）
//!
//! | 条目 | 来源 | 必需 |
//! |---|---|---|
//! | `manifest.json` | 调用方给，或从目标文件原容器透传 | ✅（缺 → `MT-1004`，**不静默生成假 manifest**） |
//! | `content.canonical` | `Tree::to_canonical()`（引擎写侧的唯一序列化） | ✅ |
//! | 其余条目（`content.json` / `resources/**` / `meta/**` / 未知条目） | 调用方透传的原始字节，**逐字节不变** | ❌ |
//!
//! 其它条目**原样透传**是有意的：`.mta` 里今天已有 `meta/checksums.txt` 这类引擎不解读、
//! 但外部工具要用的附属条目（`bench/a10-minimal` 实测）。保存不得把它们悄悄丢掉——
//! 那会让"改一个字"变成"删一批元数据"。
//!
//! # 原子写盘（外部审查 P0 要求）
//!
//! 1. 在**同一目录**建临时文件（`.<文件名>.tmp-<pid>-<序号>`，`create_new` 防碰撞）；
//! 2. 写入全部字节 → `sync_all`（文件 fsync）；
//! 3. `rename(tmp, 目标)`——同一文件系统内的 rename 是原子的，**旧文件要么完整、
//!    要么被新文件整体替换**，不存在半截文件；
//! 4. `fsync` 父目录（持久化 rename 本身）。
//!
//! 任一步失败：删临时文件、返回 `Err`，**目标文件保持原样**。写失败（无权限/磁盘满）
//! 统一报 `MT-4002`（`ExportWriteFailed` = 写出失败：磁盘满/无权限），不 panic。
//!
//! # 为什么 core 这里做 IO（与 `lib.rs` 的"只做计算"口径的偏差）
//!
//! 原子写盘需要"临时文件与目标文件同目录 + fsync 目录"这类文件系统语义，**不是纯计算**。
//! 把它放 core 是为了一处实现（CLI/桌面/FFI 共享），代价是 core 首次出现生产 IO。
//! 这是本任务的显式规格（V-5 / R-47）；替代方案（`save_book_bytes` 纯函数 + 各壳层
//! 自己原子写）会让"只读目录不破坏原文件"这条外部审查要求被实现三遍。记录在此，
//! 供后续 ADR 裁决。
//!
//! # 例
//!
//! ```
//! # fn main() -> Result<(), matia_core::error::MatiaError> {
//! let tree = matia_core::doc::Tree::from_canonical("format_version\t3\n")?;
//! let manifest = br#"{"format_version": 3}"#;
//! let dir = std::env::temp_dir().join(format!("matia-mtafile-doc-{}", std::process::id()));
//! let path = dir.join("book.mta");
//! let report = matia_core::mtafile::save_book(&path, &tree, Some(manifest), &[])?;
//! assert!(report.bytes > 0 && report.entries == 2);
//! let back = std::fs::read(&path).unwrap_or_default();
//! let ar = matia_core::container::MtaArchive::open(&back)?;
//! assert_eq!(ar.canonical(), Some(b"format_version\t3\n".as_slice()));
//! std::fs::remove_dir_all(&dir).ok();
//! # Ok(())
//! # }
//! ```
#![deny(missing_docs)]

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::container::{self, CANONICAL_ENTRY, MANIFEST_ENTRY};
use crate::doc::Tree;
use crate::error::{Code, MatiaError, Result};

/// 保存结果（CLI/桌面壳向用户报告"保存了什么"的唯一数据来源）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveReport {
    /// 最终写出的文件路径（临时文件已被 rename 掉，不再是 tmp 名字）。
    pub path: PathBuf,
    /// 容器文件的总字节数。
    pub bytes: usize,
    /// 容器里的条目数（含 `manifest.json` 与 `content.canonical`）。
    pub entries: usize,
    /// 非致命诊断（例：`resources/**` 里不是有效 PNG 的条目被原样保留）。空 = 无。
    pub diagnostics: Vec<String>,
}

/// 读出一份容器的**全部非必需条目**（`manifest.json`/`content.canonical` 之外），顺序 =
/// 中央目录声明顺序。
///
/// CLI `save` 与桌面壳保存都走这一条：`.mta` 里 `content.json` / `resources/**` /
/// `meta/**` / 未来扩展条目一律**原字节透传**，不重新编码、不丢未知条目。
///
/// 容器整体解不开（`read_entries` 是 all-or-nothing 语义）→ `MT-1001`：
/// 开着坏容器强行保存 = 拿半份内容覆盖原文件，宁可拒绝。
pub fn passthrough_entries(container_bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let all = container::read_entries(container_bytes).ok_or_else(|| {
        MatiaError::new(
            Code::DocUnreadable,
            "容器条目解码失败（读不出 content.json/resources/** 等附属条目）",
        )
    })?;
    Ok(all
        .into_iter()
        .filter(|(name, _)| name != MANIFEST_ENTRY && name != CANONICAL_ENTRY)
        .collect())
}

/// 把语义树保存成 `.mta` 容器（原子写盘）。
///
/// # 参数
///
/// - `path`：目标文件。父目录不存在时创建（保存到新目录）；写入是**原子替换**，
///   失败不破坏已存在的原文件；
/// - `tree`：当前语义树（唯一序列化入口 [`Tree::to_canonical`]）；
/// - `manifest_json`：`manifest.json` 的原始字节。`Some` = 调用方透传（打开时的原
///   manifest，保持格式/字段）；`None` = 从 `path` 现有容器的原文件里读（**原地保存**），
///   目标不存在或读不出 → `MT-1004`（拒绝静默生成假 manifest）；
/// - `extra_entries`：非必需条目的**完整条目名 + 原始字节**（如 `"content.json"`、
///   `"resources/figs/flow.png"`、`"meta/checksums.txt"`），由调用方从原容器读出
///   （[`passthrough_entries`]）。**空**时：若目标文件已存在，自动保留其原容器的全部
///   非必需条目（原地保存的默认安全行为）；目标不存在则只有两个必需条目。
///
/// # 语义细节
///
/// - `extra_entries` 里的 `manifest.json` / `content.canonical` 被**忽略**（以本次参数
///   为准），不允许调用方用透传覆盖新内容；
/// - 重复的 `extra_entries` 条目名 → `MT-1004`（与读取侧"拒绝重复条目"同口径）；
/// - `resources/**` 里不是 PNG 签名的 `.png` 条目：**不阻断保存**，原样保留，并在
///   [`SaveReport::diagnostics`] 里点名（坏图不应让整本书存不下来）；
/// - 写出前用本仓解码器自检一次（`MtaArchive::open` + canonical/manifest 逐字节相等）：
///   编码器与解码器一旦漂移，**宁可报错也不写坏文件**。
///
/// # 错误码
///
/// | 情形 | 码 |
/// |---|---|
/// | 缺 `manifest.json`（未给且目标容器读不出） | `MT-1004` |
/// | 条目名重复/超界、编码器自检失败 | `MT-1004` |
/// | 建目录/写临时文件/fsync/rename 失败（无权限、磁盘满） | `MT-4002` |
pub fn save_book(
    path: &Path,
    tree: &Tree,
    manifest_json: Option<&[u8]>,
    extra_entries: &[(String, Vec<u8>)],
) -> Result<SaveReport> {
    let canonical = tree.to_canonical().into_bytes();

    // 1. manifest：调用方透传优先；否则从目标现有容器里读（原地保存）。都没有 → MT-1004。
    let original = match manifest_json {
        Some(_) => None,
        None => Some(std::fs::read(path).map_err(|e| {
            MatiaError::new(
                Code::DocContainerBroken,
                format!(
                    "缺少 manifest.json 可透传，且读不到原容器 {path:?}：{e}（拒绝静默生成假 manifest）"
                ),
            )
        })?),
    };
    let manifest: Vec<u8> = match (manifest_json, original.as_deref()) {
        (Some(given), _) => {
            if given.is_empty() {
                return Err(MatiaError::new(
                    Code::DocContainerBroken,
                    "调用方给的 manifest.json 为空（拒绝写出空 manifest）",
                ));
            }
            given.to_vec()
        }
        (None, Some(bytes)) => {
            let archive = container::MtaArchive::open(bytes)?;
            archive.manifest().map(<[u8]>::to_vec).ok_or_else(|| {
                MatiaError::new(
                    Code::DocContainerBroken,
                    format!("原容器 {path:?} 缺少 manifest.json，无法透传"),
                )
            })?
        }
        (None, None) => {
            return Err(MatiaError::new(
                Code::DocContainerBroken,
                "缺少必需条目 manifest.json",
            ))
        }
    };

    // 2. 透传条目：显式列表优先；为空且目标已存在 → 自动保留原容器的非必需条目。
    let extras_source: Option<Vec<u8>> = match &original {
        Some(bytes) => Some(bytes.clone()),
        None => std::fs::read(path).ok(),
    };
    let extras: Vec<(String, Vec<u8>)> = if extra_entries.is_empty() {
        extras_source
            .as_deref()
            .and_then(|bytes| passthrough_entries(bytes).ok())
            .unwrap_or_default()
    } else {
        extra_entries.to_vec()
    };

    // 3. 组装条目（顺序确定：两个必需条目在前，其余按调用方顺序）。
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut entries: Vec<(&str, &[u8])> = Vec::with_capacity(2 + extras.len());
    entries.push((MANIFEST_ENTRY, manifest.as_slice()));
    entries.push((CANONICAL_ENTRY, canonical.as_slice()));
    let mut diagnostics: Vec<String> = Vec::new();
    for (name, data) in &extras {
        // 必需条目以本次参数为准（透传进来的旧内容没有意义）。
        if name == MANIFEST_ENTRY || name == CANONICAL_ENTRY {
            continue;
        }
        if name.is_empty() {
            return Err(MatiaError::new(
                Code::DocContainerBroken,
                "透传条目名不得为空",
            ));
        }
        if !seen.insert(name.as_str()) {
            return Err(MatiaError::new(
                Code::DocContainerBroken,
                format!("透传条目名重复：{name}"),
            ));
        }
        if name.starts_with("resources/") && name.ends_with(".png") && !is_png(data) {
            diagnostics.push(format!("{name}：不是有效 PNG（已原样保留，不阻断保存）"));
        }
        entries.push((name.as_str(), data.as_slice()));
    }

    // 4. 编码 + 自检（写坏文件比报错严重）。
    let container_bytes = container::encode(&entries)?;
    let check = container::MtaArchive::open(&container_bytes)?;
    if check.canonical() != Some(canonical.as_slice()) {
        return Err(MatiaError::new(
            Code::DocContainerBroken,
            "保存自检失败：编码后的 content.canonical 读回不一致",
        ));
    }
    if check.manifest() != Some(manifest.as_slice()) {
        return Err(MatiaError::new(
            Code::DocContainerBroken,
            "保存自检失败：编码后的 manifest.json 读回不一致",
        ));
    }

    // 5. 原子写盘。
    let dir_diagnostics = atomic_write(path, &container_bytes)?;
    diagnostics.extend(dir_diagnostics);

    Ok(SaveReport {
        path: path.to_path_buf(),
        bytes: container_bytes.len(),
        entries: entries.len(),
        diagnostics,
    })
}

/// PNG 签名（8 字节，`docs/mta-spec.md` 资源条目的最小有效性判据）。
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

fn is_png(data: &[u8]) -> bool {
    data.starts_with(&PNG_SIGNATURE)
}

/// 进程内临时文件序号：同进程内并发保存也不会撞名（`create_new` 再兜一层）。
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// 写失败统一 `MT-4002`（编码表：写出失败 = 磁盘满/无权限）。
fn write_failed(detail: impl Into<String>) -> MatiaError {
    MatiaError::new(Code::ExportWriteFailed, detail)
}

/// 原子写盘：同目录临时文件 → 写入 → fsync → rename → fsync 父目录。
///
/// 返回**非致命**诊断（目前只有"rename 成功但父目录 fsync 失败"——文件已是新内容，
/// 不该反过来报保存失败；但持久化未确认必须让调用方知道）。失败时临时文件已清理。
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<Vec<String>> {
    let file_name = path
        .file_name()
        .ok_or_else(|| write_failed(format!("目标路径没有文件名：{path:?}")))?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    std::fs::create_dir_all(parent)
        .map_err(|e| write_failed(format!("建目录失败 {parent:?}：{e}")))?;

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(
        ".{}.tmp-{}-{seq}",
        file_name.to_string_lossy(),
        std::process::id()
    ));
    // create_new：临时文件必须是我们新建的（撞名/被抢占都直接失败，不覆盖别人的文件）。
    let open = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp);
    let mut file = match open {
        Ok(file) => file,
        Err(e) => {
            return Err(write_failed(format!(
                "建临时文件失败 {tmp:?}：{e}（原文件保持不变）"
            )))
        }
    };
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    // 显式 drop：rename 前必须关闭文件句柄（Windows 语义；Unix 上也避免泄漏 fd）。
    drop(file);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(write_failed(format!(
            "写临时文件失败 {tmp:?}：{e}（原文件保持不变）"
        )));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(write_failed(format!(
            "原子替换失败 {path:?}：{e}（原文件保持不变）"
        )));
    }
    // 父目录 fsync：把 rename 本身持久化。打不开目录/fsync 失败只记诊断（不能反悔已完成的替换）。
    let mut diagnostics = Vec::new();
    match std::fs::File::open(parent) {
        Ok(dir) => {
            if let Err(e) = dir.sync_all() {
                diagnostics.push(format!(
                    "目录 fsync 失败 {parent:?}：{e}（文件已写出，持久化未确认）"
                ));
            }
        }
        Err(e) => {
            diagnostics.push(format!(
                "目录以只读方式打开失败 {parent:?}：{e}（文件已写出，持久化未确认）"
            ));
        }
    }
    Ok(diagnostics)
}
