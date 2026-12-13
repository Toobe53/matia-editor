// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `.mta` 文档读写（桌面壳侧）：容器 → 特性门 → 语义树；语义树 → 原子写回。
//!
//! # 读取：容器层是 core 的唯一实现
//!
//! R-01 之后 `.mta` 的容器语义只有 `matia_core::container` 一份实现（STORE + DEFLATE、
//! 目录/CRC/解压上限都是那一套）。本模块**不再自带第二份 zip 解析器**：打开走
//! `matia_core::container::{read_entry, MtaArchive}`，缺条目/坏容器的错误码
//! （`MT-1001`/`MT-1004`）也直接来自容器层。壳层只多做三件事：
//! ① manifest 的 `features_required` 特性门（`MT-1005`，规范要求在语义树解码**之前**）；
//! ② `title` 的展示回退（缺 title → [`UNTITLED`]）；
//! ③ 保留**保存所需的原始字节**（见 [`MtaDoc`] 的 `manifest` / `passthrough`）。
//!
//! # 写回（V-5 保存闭环）
//!
//! 保存的唯一实现在 core（`matia_core::mtafile::save_book`：原子写盘、manifest 透传、
//! `resources/**` 与未知条目逐字节透传）。壳层这里只负责：把 `MtaDoc` 的当前语义树 +
//! 打开时留下的原始字节交给它，成功后把 `doc.path` 更新到新路径（另存为之后继续 Ctrl+S
//! 应写新文件）。
//!
//! # 纪律
//!
//! 任何输入都不得 panic（开发规范 §3）：畸形容器一律返回 `Err(String)`，
//! 字符串里的 MT 编号与 CLI 相同（MT-1001 容器坏 / MT-1002 读不到 / MT-1004 缺条目 /
//! MT-1005 特性不支持 / MT-4002 写盘失败）。

use matia_core::doc::{self, Tree};

/// manifest 缺 `title` 时的占位书名（状态栏/导出文件名用它）。
///
/// 页眉页脚（V-2）必须能区分"真的没有书名"与"有个占位名"：规格要求无标题的文档
/// 偶数页**不印**页眉，所以占位名不能当书名用（见 `ShellEngine::doc_title`）。
pub(crate) const UNTITLED: &str = "Matia 文档（未命名）";

/// 打开的文档：容器元信息 + 语义树 + **保存所需的原始字节**。
pub(crate) struct MtaDoc {
    /// 打开时使用的路径（状态栏、导出默认名、Ctrl/Cmd+S 的默认目标都用它）
    pub(crate) path: String,
    /// `manifest.json` 的 title（缺失时给占位名）
    pub(crate) title: String,
    /// 语义树（编辑后由 `ShellEngine::set_tree` 更新为当前值）
    pub(crate) tree: Tree,
    /// 打开时 `manifest.json` 的**原始字节**（保存时透传）。
    ///
    /// 不重新生成 manifest：壳层不认识 manifest 的全部字段，重写会丢未知字段
    /// （`store.md` 的"保存不丢作者数据"口径）。
    pub(crate) manifest: Vec<u8>,
    /// 打开时**非必需条目**的原始字节（`content.json` / `resources/**` / `meta/**` /
    /// 未来扩展条目，见 `matia_core::mtafile::passthrough_entries`）。
    ///
    /// 保存时逐字节透传：编辑文字不得让容器里的图片/元数据悄悄消失。
    pub(crate) passthrough: Vec<(String, Vec<u8>)>,
}

/// 打开一个 `.mta`：容器 → 特性门 → 语义树。
///
/// 顺序是**规范要求**的（`product-boundary.md` §2.4 步骤 ②③④）：
/// 特性门在解码之前 —— 文档要求了本版做不到的特性时，直接拒绝，不产出半份内容。
pub(crate) fn open(path: &str) -> Result<MtaDoc, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("MT-1002 无法读取 {path}：{e}"))?;
    if bytes.len() < 4 || &bytes[0..4] != b"PK\x03\x04" {
        return Err("MT-1001 不是有效的 .mta（zip）容器".to_string());
    }
    // 特性门必须在语义树解码之前：先只解出 manifest → 检查 `features_required`；
    // 不支持的文档整份拒绝，不产出半份内容。
    let manifest = matia_core::container::read_entry(&bytes, matia_core::container::MANIFEST_ENTRY)
        .ok_or_else(|| "MT-1001 容器坏或缺少 manifest.json".to_string())?;
    let manifest_text = String::from_utf8_lossy(&manifest).into_owned();
    let title = json_string(&manifest_text, "title").unwrap_or_else(|| UNTITLED.to_string());

    // 特性门：`features_required` 里任一特性本引擎做不到 → MT-1005，拒绝打开
    let required = json_string_array(&manifest_text, "features_required");
    if let Err(e) = doc::check_features(&required) {
        let supported = doc::SUPPORTED_FEATURES;
        let tail = if supported.is_empty() {
            "本版本支持的特性：（暂无）——只有段落/标题能真正排出来".to_string()
        } else {
            format!("本版本支持的特性：{}", supported.join("、"))
        };
        return Err(format!(
            "{e}\n{tail}\n这是规范要求的行为：拒绝打开，而不是丢掉排不出来的内容。"
        ));
    }

    // 容器层：必需条目（缺 → MT-1004）在这里统一校验；canonical 解码仍是严格字节入口。
    let archive = matia_core::container::MtaArchive::open(&bytes).map_err(|e| e.to_string())?;
    let canonical = archive
        .canonical()
        .ok_or_else(|| "MT-1004 容器缺少 content.canonical".to_string())?;
    // R-38：严格字节入口——非法 UTF-8 → MT-1002，不做 `from_utf8_lossy` 的有损替换
    // （坏字节静默变 U+FFFD = 打开一份被改写过的文档，错误路径还看不见）。
    let tree = Tree::from_canonical_bytes(canonical).map_err(|e| e.to_string())?;
    // 保存要用的原始条目：打开时一次性读出（content.json / 资源 / 元数据），保存时透传。
    let passthrough =
        matia_core::mtafile::passthrough_entries(&bytes).map_err(|e| e.to_string())?;
    Ok(MtaDoc {
        path: path.to_string(),
        title,
        tree,
        manifest,
        passthrough,
    })
}

/// 保存当前文档到 `path`（**原子替换**；失败时原文件不变）。
///
/// 唯一实现是 [`matia_core::mtafile::save_book`]：本函数只把壳层持有的三样东西交过去
/// （当前语义树 / 打开时的 manifest 原始字节 / 非必需条目原始字节），成功后把
/// `doc.path` 指向新路径——另存为之后继续 Ctrl+S 写的是新文件。
///
/// 错误字符串自带 `MT-xxxx`（`MT-1004` 缺 manifest / `MT-4002` 写盘失败），
/// 壳层原样写状态栏，不吞码。
pub(crate) fn save(
    doc: &mut MtaDoc,
    path: &std::path::Path,
) -> Result<matia_core::mtafile::SaveReport, String> {
    let report = matia_core::mtafile::save_book(
        path,
        &doc.tree,
        Some(doc.manifest.as_slice()),
        &doc.passthrough,
    )
    .map_err(|e| e.to_string())?;
    doc.path = path.to_string_lossy().to_string();
    Ok(report)
}

// ------------------------------------------------------------------ manifest.json

/// 取 `"key": "value"` 的字符串值（最小 JSON 扫描，不引 JSON 库）。
///
/// 只处理 manifest 用到的最小子集：找键、跳过冒号、读带转义的字符串。
/// 找不到返回 `None`（调用方给默认值），**不**报错 —— manifest 缺字段不是容器损坏。
pub(crate) fn json_string(manifest: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let at = manifest.find(&needle)?;
    let rest = manifest.get(at + needle.len()..)?;
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    let mut chars = rest.chars();
    if chars.next()? != '"' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for c in chars {
        if escaped {
            match c {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                other => out.push(other),
            }
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    None
}

/// 取 `"key": ["a", "b"]` 的字符串数组（缺失或为空 → 空 vec）。
pub(crate) fn json_string_array(manifest: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{key}\"");
    let Some(at) = manifest.find(&needle) else {
        return Vec::new();
    };
    let Some(rest) = manifest.get(at + needle.len()..) else {
        return Vec::new();
    };
    let Some(rest) = rest.trim_start().strip_prefix(':') else {
        return Vec::new();
    };
    let rest = rest.trim_start();
    let Some(rest) = rest.strip_prefix('[') else {
        return Vec::new();
    };
    let Some(end) = rest.find(']') else {
        return Vec::new();
    };
    let body = rest.get(..end).unwrap_or("");
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    let mut escaped = false;
    for c in body.chars() {
        if in_str {
            if escaped {
                cur.push(c);
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_str = false;
                let s = std::mem::take(&mut cur);
                if !s.trim().is_empty() {
                    out.push(s);
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_str = true;
            cur.clear();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mtafile_json_string_and_array_roundtrip() {
        let m = "{\n\"title\": \"样张 A\",\n\"features_required\": [\"table\", \"math\"],\n\"format_version\": 3\n}";
        assert_eq!(json_string(m, "title").as_deref(), Some("样张 A"));
        assert_eq!(json_string(m, "missing_key"), None, "缺键返回 None，不报错");
        assert_eq!(
            json_string_array(m, "features_required"),
            vec!["table".to_string(), "math".to_string()]
        );
        assert!(
            json_string_array(m, "not_there").is_empty(),
            "缺键的数组必须是空 vec（= 无特性要求）"
        );
        // 空数组是合法写法：[] 表示"不要任何特性"
        assert!(json_string_array("{\"features_required\": []}", "features_required").is_empty());
    }
}
