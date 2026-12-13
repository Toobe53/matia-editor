// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `.mta` 容器读取（**只读**，STORE zip）。
//!
//! # 为什么桌面壳里有一份 zip 读取
//!
//! `.mta` 是 `manifest.json` + `content.canonical` 的 STORE zip（`mta-spec` §2）。
//! 今天唯一能读它的代码在 `crates/matia-cli/src/zipread.rs`（闭源 crate 的私有模块），
//! 引擎侧**没有**公开的容器层。桌面壳是第二个读者，于是有两条路：
//!
//! 1. 抄 120 行到这里（本文件，v0 选择）；
//! 2. 请引擎把容器层公开成 `matia_core::container`（已写进 `docs/dev/engine-requests.md` R-01）。
//!
//! 选 1 是因为**壳不该等引擎**，且这份代码只读、无状态、不参与排版语义。
//! 一旦 R-01 落地，本文件整体删除、改调引擎 —— 两处语义必须保持逐字节相同：
//! 只支持 method=0（STORE）、不支持 ZIP64、中央目录逐条目扫描。
//!
//! # 纪律
//!
//! 任何输入都不得 panic（开发规范 §3）：畸形容器一律返回 `Err(String)`，
//! 字符串里的 MT 编号与 CLI 相同（MT-1001 容器坏 / MT-1002 读不到 / MT-1005 特性不支持）。

use matia_core::doc::{self, Tree};

/// manifest 缺 `title` 时的占位书名（状态栏/导出文件名用它）。
///
/// 页眉页脚（V-2）必须能区分"真的没有书名"与"有个占位名"：规格要求无标题的文档
/// 偶数页**不印**页眉，所以占位名不能当书名用（见 `ShellEngine::doc_title`）。
pub(crate) const UNTITLED: &str = "Matia 文档（未命名）";

/// 打开的文档：容器元信息 + 语义树。
pub(crate) struct MtaDoc {
    /// 打开时使用的路径（状态栏与导出默认名用）
    pub(crate) path: String,
    /// `manifest.json` 的 title（缺失时给占位名）
    pub(crate) title: String,
    /// 语义树
    pub(crate) tree: Tree,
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
    let manifest = read_entry(&bytes, "manifest.json")?;
    let manifest = String::from_utf8_lossy(&manifest).into_owned();
    let title = json_string(&manifest, "title").unwrap_or_else(|| UNTITLED.to_string());

    // 特性门：`features_required` 里任一特性本引擎做不到 → MT-1005，拒绝打开
    let required = json_string_array(&manifest, "features_required");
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

    let canonical = read_entry(&bytes, "content.canonical")?;
    // R-38：严格字节入口——非法 UTF-8 → MT-1002，不做 `from_utf8_lossy` 的有损替换
    // （坏字节静默变 U+FFFD = 打开一份被改写过的文档，错误路径还看不见）。
    let tree = Tree::from_canonical_bytes(&canonical).map_err(|e| e.to_string())?;
    Ok(MtaDoc {
        path: path.to_string(),
        title,
        tree,
    })
}

// ------------------------------------------------------------------ zip（STORE）

fn u16_at(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(off..off + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

/// 从尾部向前找 EOCD（`PK\x05\x06`），最多回退 64 KiB 注释。
fn find_eocd(bytes: &[u8]) -> Result<usize, String> {
    if bytes.len() < 22 {
        return Err("MT-1001 容器过短".to_string());
    }
    let last = bytes.len() - 22;
    let start = last.saturating_sub(0xFFFF);
    let mut i = last;
    loop {
        if bytes.get(i..i + 4) == Some(b"PK\x05\x06") {
            return Ok(i);
        }
        if i == start {
            return Err("MT-1001 找不到 zip 结尾标记".to_string());
        }
        i -= 1;
    }
}

/// 读一个 STORE 条目（不支持压缩条目，返回 MT-1001）。
pub(crate) fn read_entry(bytes: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let eocd = find_eocd(bytes)?;
    let count = u16_at(bytes, eocd + 10).ok_or("MT-1001 中央目录条目数损坏")? as usize;
    let mut off = u32_at(bytes, eocd + 16).ok_or("MT-1001 中央目录偏移损坏")? as usize;

    for _ in 0..count {
        if bytes.get(off..off + 4) != Some(b"PK\x01\x02") {
            return Err("MT-1001 中央目录损坏".to_string());
        }
        let method = u16_at(bytes, off + 10).ok_or("MT-1001 条目损坏")?;
        let comp_size = u32_at(bytes, off + 20).ok_or("MT-1001 条目损坏")? as usize;
        let fn_len = u16_at(bytes, off + 28).ok_or("MT-1001 条目损坏")? as usize;
        let ex_len = u16_at(bytes, off + 30).ok_or("MT-1001 条目损坏")? as usize;
        let cm_len = u16_at(bytes, off + 32).ok_or("MT-1001 条目损坏")? as usize;
        let local_off = u32_at(bytes, off + 42).ok_or("MT-1001 条目损坏")? as usize;

        let raw_name = bytes
            .get(off + 46..off + 46 + fn_len)
            .ok_or("MT-1001 文件名越界")?;
        let fname = std::str::from_utf8(raw_name).map_err(|_| "MT-1001 文件名非 UTF-8")?;

        if fname == name {
            if method != 0 {
                return Err(format!("MT-1001 条目 {name} 为压缩存储（只支持 STORE）"));
            }
            if bytes.get(local_off..local_off + 4) != Some(b"PK\x03\x04") {
                return Err("MT-1001 本地文件头损坏".to_string());
            }
            let lfn = u16_at(bytes, local_off + 26).ok_or("MT-1001 本地头损坏")? as usize;
            let lex = u16_at(bytes, local_off + 28).ok_or("MT-1001 本地头损坏")? as usize;
            let start = local_off
                .checked_add(30)
                .and_then(|v| v.checked_add(lfn))
                .and_then(|v| v.checked_add(lex))
                .ok_or("MT-1001 数据区偏移溢出")?;
            let end = start.checked_add(comp_size).ok_or("MT-1001 数据区溢出")?;
            return bytes
                .get(start..end)
                .map(|s| s.to_vec())
                .ok_or_else(|| "MT-1001 数据区越界".to_string());
        }

        off = off
            .checked_add(46 + fn_len + ex_len + cm_len)
            .ok_or("MT-1001 中央目录越界")?;
    }
    Err(format!("MT-1001 容器里没有 {name}"))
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

    /// 构造一个最小 STORE zip（单条目），与 CLI 的测试夹具同构。
    fn build_store_zip(name: &str, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let n = name.len() as u16;
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        let cd_off = out.len();
        out.extend_from_slice(b"PK\x01\x02");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        let cd_size = out.len() - cd_off;

        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&(cd_size as u32).to_le_bytes());
        out.extend_from_slice(&(cd_off as u32).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn test_mtafile_reads_store_entry_exactly() {
        let z = build_store_zip("manifest.json", b"{\"title\":\"A \\\"quoted\\\" title\"}");
        let got = read_entry(&z, "manifest.json").expect("STORE 条目必须能读出来");
        assert_eq!(got, b"{\"title\":\"A \\\"quoted\\\" title\"}".to_vec());
    }

    #[test]
    fn test_mtafile_missing_entry_names_the_entry() {
        let z = build_store_zip("a.txt", b"x");
        let err = read_entry(&z, "content.canonical").expect_err("缺条目必须报错");
        assert!(
            err.contains("content.canonical"),
            "错误信息必须点名缺的条目，实得：{err}"
        );
    }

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

    #[test]
    fn test_mtafile_truncated_and_garbage_never_panic() {
        let z = build_store_zip("manifest.json", b"{}");
        // 每一个截断前缀都只允许 Err，不允许 panic
        for cut in 0..z.len() {
            let cut_bytes = z.get(..cut).unwrap_or(&[]);
            let _ = read_entry(cut_bytes, "manifest.json"); // 只要求不 panic
        }
        // 随机字节
        let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
        for _ in 0..500 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let len = (seed % 128) as usize;
            let buf: Vec<u8> = (0..len).map(|i| ((seed >> (i % 8)) & 0xFF) as u8).collect();
            let _ = read_entry(&buf, "manifest.json");
        }
    }
}
