// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `.mta` 容器层：zip 读取（**STORE + DEFLATE**），任何输入都不得 panic。
//!
//! # 这个模块存在的理由（引擎请求 R-01）
//!
//! `.mta` 是 zip：`manifest.json` + `content.canonical`（[`mta-spec` §1](../docs/mta-spec.md)）。
//! 在 R-01 之前，**同一格式有两份解析器**：`crates/matia-cli/src/zipread.rs`（闭源 crate 的
//! 私有模块）与 `crates/matia-desktop/src/mtafile.rs`（桌面壳抄了 120 行）。
//! 两份解析器意味着任何格式演进都得改两处，且第二处是"壳"，这正是开发文档 §32「唯一入口」
//! 要避免的形态。本模块是**唯一**的容器读取实现：CLI、桌面壳、FFI、第三方读写器都走它。
//!
//! # 支持范围（有意的限制，都写在这里，不写"以后支持"）
//!
//! | 项 | 支持 | 说明 |
//! |---|---|---|
//! | `method = 0`（STORE） | ✅ | 现存 `.mta` 全是这种（`bench/**/*.mta` 实测） |
//! | `method = 8`（DEFLATE） | ✅ | `docs/mta-spec.md` §1 "推荐 DEFLATE"，此前 CLI 报"只支持 STORE"（TD 缺陷） |
//! | 其他 method（bzip2/12、lzma/14、AES…） | ❌ `MT-1001` | 不知道就不猜 |
//! | ZIP64 | ❌ `MT-1001` | 需要 >4 GiB 或 >65535 条目才用得上，`.mta` 用不到 |
//! | 加密容器（`encrypted: true`，AES-256-GCM） | ❌ `MT-1001` | 密钥派生在口令层，不在容器层 |
//! | STORE 条目的 CRC-32 | ✅ 校验（CRC 字段非 0 时） | CRC 字段写 0 是历史写入器的"未填"约定，按未填跳过（旧夹具兼容）；非 0 值与实际数据不符 → `MT-1001` |
//! | DEFLATE 条目的 CRC-32 | ❌ 不校验 | 与 `zipread.rs` 行为一致（`container_api.rs` 的 bitflip 判据锁定"解压不校验 CRC"）；完整性通道仍是 `meta/checksums.txt` |
//! | data descriptor（flag bit 3） | ✅ 隐式支持 | 只信**中央目录**里的尺寸，不信本地头 |
//! | 重复条目名 | ❌ `MT-1001` | zip 允许同名条目，多个解析器各取一份就是"同一容器两种内容"；`.mta` 里没有合法用途，直接拒绝 |
//!
//! # 错误码（只有两个，别再加）
//!
//! | 情形 | 码 | `Code` 名字 |
//! |---|---|---|
//! | 不是 zip / EOCD 找不到 / 中央目录坏 / 条目越界 / 不支持的压缩方法 / 解压失败 | `MT-1001` | [`Code::DocUnreadable`] |
//! | 容器结构没问题但缺**必需条目**（`manifest.json`、`content.canonical`） | `MT-1004` | [`Code::DocContainerBroken`] |
//!
//! **迁移注意**：桌面壳今天把"缺条目"也报成 `MT-1001`（`mtafile.rs` 的
//! `format!("MT-1001 容器里没有 {name}")`）。切到本模块后"缺 `content.canonical`"
//! 变成 **`MT-1004`**。要保住旧文案就在壳的消息层把 `MT-1004` 映射回 `MT-1001`，
//! 别在这里改码值（编号一旦发布不得改语义，§28）。
//!
//! # 不 panic（开发规范 §3）
//!
//! 全部偏移运算走 `checked_add` / `slice::get`，手写 INFLATE 的每一次读位都返回
//! `Option`。证据在 `crates/matia-core/tests/container_api.rs`：500 条随机字节序列、
//! 每一个截断前缀、以及逐字节比特翻转都只允许 `Err`/`None`；对抗性用例（坏 CRC、
//! 垃圾目录、重复条目、zip-bomb 解压比上限）在
//! `crates/matia-core/tests/robustness_adversarial.rs`。
//!
//! # 内存上限（不可信容器）
//!
//! 容器来自外部文件，解压是天然的放大面（DEFLATE 理论解压比约 1000:1，声明 256 MiB
//! 的条目压缩后可能只有几百 KB）。两道闸门：
//!
//! - **单条目** `MAX_ENTRY_BYTES` = 256 MiB：`read_entry` / `MtaArchive::open` 逐条
//!   解码前检查；
//! - **批量聚合** [`MAX_TOTAL_DECODED_BYTES`] = 512 MiB：[`read_entries`] 在逐条解码
//!   之前用声明尺寸累计预检、每条解码后再按实际字节复核。没有这道闸门，N 条**各自
//!   合法**的条目叠加就能把内存放大到无界（R-38 残留）。
//!
//! # 例
//!
//! ```
//! # fn main() -> Result<(), matia_core::error::MatiaError> {
//! let bytes = std::fs::read("../../bench/a10-minimal/book.mta").unwrap_or_default();
//! if bytes.is_empty() {
//!     return Ok(()); // 语料缺失（浅克隆）时跳过
//! }
//! let ar = matia_core::container::MtaArchive::open(&bytes)?;
//! assert!(ar.manifest().is_some_and(|m| m.starts_with(b"{")));
//! assert!(ar.canonical().is_some());
//! assert!(ar.entries().contains(&"manifest.json"));
//! # Ok(())
//! # }
//! ```
#![deny(missing_docs)]

use std::collections::HashSet;

use sha2::{Digest, Sha256};

use crate::error::{Code, MatiaError, Result};

/// `manifest.json` 条目名（必需）。
pub const MANIFEST_ENTRY: &str = "manifest.json";
/// `content.canonical` 条目名（必需，引擎读的就是它）。
pub const CANONICAL_ENTRY: &str = "content.canonical";
/// `content.json` 条目名（可选，人读形态；引擎不用它排版）。
pub const CONTENT_JSON_ENTRY: &str = "content.json";
/// 可选的 SHA-256 完整性清单。
pub const CHECKSUMS_ENTRY: &str = "meta/checksums.txt";

/// 单条目解压上限（zip bomb 防线）。
///
/// 超过这个值不是"读不动"，而是"这份文档不像 `.mta`"：canonical 文本是纯文本，
/// 256 MiB 的 canonical 已是千万级节点。宁可报错，也不要为一条恶意尺寸声明分配内存。
const MAX_ENTRY_BYTES: usize = 256 * 1024 * 1024;

/// **批量**解码后总字节上限（[`read_entries`] 的聚合内存上限，R-38 残留）。
///
/// [`read_entries`] 会解码全部条目，单条 256 MiB 的闸门挡不住"很多条各自合法、
/// 合起来把内存放大"的不可信容器：N 条 256 MiB 叠加就是 N×256 MiB。加一道聚合
/// 闸门后，不可信容器能造成的解码放大从"无界"收敛为"单条 ≤ 256 MiB、整批
/// ≤ 512 MiB"两个上界。
///
/// 取 512 MiB（= 2 × 单条上限）的理由：
/// - 必须 **≥ 单条上限**，否则会出现"逐条 `read_entry` 能读、整批 `read_entries`
///   读不了"的怪语义（单条合法的条目不该在批量路径被误伤）；
/// - 真实 `.mta` 的全部条目远小于此（canonical 上限 64 MiB + 资源原始字节上限
///   32 MiB 量级；`bench/a10-minimal` 整份 < 1 MiB），512 MiB 不会误伤合法文档；
/// - 同时把不可信容器的解码内存钉在可控量级（见 `docs/mta-spec.md` 的不可信输入口径）。
///
/// **只约束 [`read_entries`]**：`read_entry` 保持单条目语义（单条 256 MiB，见
/// `MAX_ENTRY_BYTES`）不变，不受本上限影响。
pub const MAX_TOTAL_DECODED_BYTES: usize = 512 * 1024 * 1024;

const SIG_LOCAL: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];
const SIG_CENTRAL: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const SIG_EOCD: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];

/// CRC-32（IEEE 802.3，zip 用的那个）查表。
///
/// 用 `const` 表而不是运行时建表：STORE 条目的校验是**逐字节**的（canonical 可达
/// 几百 KB），运行期建表会把"打开文档"变成每个进程再算一遍的常数开销。
const CRC32_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// 算一段字节的 CRC-32（`!` 收尾，与 zip 的 CRC 字段同口径）。
fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = CRC32_TABLE[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

// ---------------------------------------------------------------- 小工具（不 panic）

fn u16_at(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(off..off.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(off..off.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn broken(detail: impl Into<String>) -> MatiaError {
    MatiaError::new(Code::DocUnreadable, detail)
}

fn missing(name: &str) -> MatiaError {
    MatiaError::new(Code::DocContainerBroken, format!("缺少必需条目 {name}"))
}

/// 从尾部向前找 EOCD（`PK\x05\x06`），最多回退 64 KiB 注释（zip 规范上限）。
fn find_eocd(bytes: &[u8]) -> Result<usize> {
    if bytes.len() < 22 {
        return Err(broken("容器过短（< 22 字节，不可能是 zip）"));
    }
    let last = bytes.len() - 22;
    let floor = last.saturating_sub(0xFFFF);
    let mut i = last;
    loop {
        if bytes.get(i..i.saturating_add(4)) == Some(SIG_EOCD.as_slice()) {
            return Ok(i);
        }
        if i == floor {
            return Err(broken("找不到 zip 结尾标记（EOCD）"));
        }
        i -= 1;
    }
}

// ---------------------------------------------------------------- 中央目录

/// 一个中央目录条目（只留读取要用的字段）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DirEntry {
    /// 条目名在 `bytes` 里的起点
    name_off: usize,
    /// 条目名长度
    name_len: usize,
    /// 原始数据的 CRC-32（**中央目录**是权威来源；本地头在 data descriptor 模式下可能是 0）
    crc: u32,
    /// 压缩方法（0 = STORE，8 = DEFLATE）
    method: u16,
    /// 压缩后字节数（**只信中央目录**：本地头在 data descriptor 模式下可能是 0）
    comp_size: usize,
    /// 解压后字节数
    uncomp_size: usize,
    /// 本地文件头偏移
    local_off: usize,
}

impl DirEntry {
    fn name<'a>(&self, bytes: &'a [u8]) -> Option<&'a str> {
        let raw = bytes.get(self.name_off..self.name_off.checked_add(self.name_len)?)?;
        std::str::from_utf8(raw).ok()
    }
}

/// 扫描中央目录，返回全部条目（顺序 = 容器内的声明顺序）。
fn directory(bytes: &[u8]) -> Result<Vec<DirEntry>> {
    let eocd = find_eocd(bytes)?;
    let count = u16_at(
        bytes,
        eocd.checked_add(10).ok_or_else(|| broken("EOCD 越界"))?,
    )
    .ok_or_else(|| broken("EOCD 条目数损坏"))? as usize;
    let cd_size = u32_at(
        bytes,
        eocd.checked_add(12).ok_or_else(|| broken("EOCD 越界"))?,
    )
    .ok_or_else(|| broken("EOCD 中央目录尺寸损坏"))? as usize;
    let cd_off = u32_at(
        bytes,
        eocd.checked_add(16).ok_or_else(|| broken("EOCD 越界"))?,
    )
    .ok_or_else(|| broken("EOCD 中央目录偏移损坏"))? as usize;

    // ZIP64 的三个哨兵值：不支持就明确说出来，不要"尽力解析"
    if count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_off == 0xFFFF_FFFF {
        return Err(broken("容器使用 ZIP64（本版本不支持）"));
    }
    if count == 0 {
        return Err(broken("容器里没有任何条目"));
    }

    let mut off = cd_off;
    let mut out = Vec::with_capacity(count);
    let mut seen_names: HashSet<&[u8]> = HashSet::with_capacity(count);
    for _ in 0..count {
        if bytes.get(off..off.saturating_add(4)) != Some(SIG_CENTRAL.as_slice()) {
            return Err(broken("中央目录损坏（条目签名不对）"));
        }
        let method = u16_at(bytes, off + 10).ok_or_else(|| broken("条目方法损坏"))?;
        let crc = u32_at(bytes, off + 16).ok_or_else(|| broken("条目 CRC 损坏"))?;
        let comp_size = u32_at(bytes, off + 20).ok_or_else(|| broken("条目压缩尺寸损坏"))? as usize;
        let uncomp_size =
            u32_at(bytes, off + 24).ok_or_else(|| broken("条目原始尺寸损坏"))? as usize;
        let fn_len = u16_at(bytes, off + 28).ok_or_else(|| broken("条目名长度损坏"))? as usize;
        let ex_len = u16_at(bytes, off + 30).ok_or_else(|| broken("条目扩展长度损坏"))? as usize;
        let cm_len = u16_at(bytes, off + 32).ok_or_else(|| broken("条目注释长度损坏"))? as usize;
        let local_off =
            u32_at(bytes, off + 42).ok_or_else(|| broken("条目本地头偏移损坏"))? as usize;

        let name_off = off
            .checked_add(46)
            .ok_or_else(|| broken("条目名偏移溢出"))?;
        let name_end = name_off
            .checked_add(fn_len)
            .ok_or_else(|| broken("条目名越界"))?;
        let raw_name = bytes
            .get(name_off..name_end)
            .ok_or_else(|| broken("条目名越界"))?;
        // 重复条目名：zip 规范不禁止，但同一路径两份字节会让不同解析器给出不同内容
        // （经典的"同一容器两种文档"）。`.mta` 里没有合法用途，整份拒绝，不猜哪份算数。
        if !seen_names.insert(raw_name) {
            return Err(broken(format!(
                "容器含重复条目（{fn_len} 字节的条目名出现两次）"
            )));
        }

        out.push(DirEntry {
            name_off,
            name_len: fn_len,
            crc,
            method,
            comp_size,
            uncomp_size,
            local_off,
        });

        off = off
            .checked_add(46)
            .and_then(|v| v.checked_add(fn_len))
            .and_then(|v| v.checked_add(ex_len))
            .and_then(|v| v.checked_add(cm_len))
            .ok_or_else(|| broken("中央目录越界"))?;
    }
    Ok(out)
}

/// 取条目的**压缩后**原始字节（跳过本地文件头的名字/扩展字段）。
fn raw_data<'a>(bytes: &'a [u8], e: &DirEntry) -> Result<&'a [u8]> {
    if bytes.get(e.local_off..e.local_off.saturating_add(4)) != Some(SIG_LOCAL.as_slice()) {
        return Err(broken("本地文件头损坏"));
    }
    let lfn = u16_at(bytes, e.local_off + 26).ok_or_else(|| broken("本地头损坏"))? as usize;
    let lex = u16_at(bytes, e.local_off + 28).ok_or_else(|| broken("本地头损坏"))? as usize;
    let start = e
        .local_off
        .checked_add(30)
        .and_then(|v| v.checked_add(lfn))
        .and_then(|v| v.checked_add(lex))
        .ok_or_else(|| broken("数据区偏移溢出"))?;
    let end = start
        .checked_add(e.comp_size)
        .ok_or_else(|| broken("数据区尺寸溢出"))?;
    bytes.get(start..end).ok_or_else(|| broken("数据区越界"))
}

/// 条目 → 解压后的字节。
fn decode(bytes: &[u8], e: &DirEntry) -> Result<Vec<u8>> {
    if e.uncomp_size > MAX_ENTRY_BYTES {
        return Err(broken(format!(
            "条目解压后 {} 字节，超过上限 {MAX_ENTRY_BYTES}",
            e.uncomp_size
        )));
    }
    let raw = raw_data(bytes, e)?;
    match e.method {
        0 => {
            // STORE：两个尺寸必须相等，否则容器自相矛盾
            if e.comp_size != e.uncomp_size || raw.len() != e.uncomp_size {
                return Err(broken("STORE 条目的压缩/原始尺寸不一致"));
            }
            // CRC 字段为 0 视为"写入器未填"（旧夹具/骨架写入器就是这么写的），不校验；
            // 非 0 就必须与数据一致——这是 STORE 条目唯一的数据损坏信号。
            // DEFLATE 条目**不做** CRC 校验：既有行为（与 zipread 一致）由
            // `tests/container_api.rs::test_bitflip_in_deflate_payload_never_panic` 锁定。
            if e.crc != 0 && crc32(raw) != e.crc {
                return Err(broken("STORE 条目 CRC 校验失败（数据被截断或篡改）"));
            }
            Ok(raw.to_vec())
        }
        8 => inflate::raw(raw, e.uncomp_size)
            .ok_or_else(|| broken("DEFLATE 解压失败（数据截断或码表非法）")),
        other => Err(broken(format!(
            "条目压缩方法 {other} 不受支持（只支持 STORE=0 与 DEFLATE=8）"
        ))),
    }
}

// ---------------------------------------------------------------- 公开 API

/// 解析中央目录并逐条解码，`keep` 决定保留哪些条目（**目录只解析一次**）。
///
/// 与 [`read_entry`] 共用目录解析和条目解码。返回 `None` 的条件与 [`read_entry`] 逐条解码
/// 失败时一致：目录坏 / 条目数据坏 / 解压失败。**条目名不是 UTF-8 的条目跳过**
/// （与 [`MtaArchive::open`] 的 `entries()` 同口径：`.mta` 的条目名全是 ASCII，
/// 陌生条目不该让整份容器读不了）。
///
/// `max_total` 是**保留条目**解压后字节之和的上限（`None` = 不设聚合上限，逐条目
/// 语义的 [`read_entry`] 走这条）。设了上限时检查两遍：解压**前**按中央目录声明的
/// `uncomp_size` 累计预检（超限即返回，**一个字节都不解压**），每条解码后再按
/// **实际**字节数复核（防声明尺寸谎报；当前 `decode` 已要求实际产出 == 声明值，
/// 这道复核是上限语义不依赖 `decode` 实现细节的独立兜底）。
fn decoded_entries(
    bytes: &[u8],
    keep: impl Fn(&str) -> bool,
    max_total: Option<usize>,
) -> Option<Vec<(String, Vec<u8>)>> {
    let entries = directory(bytes).ok()?;
    // 解压前预检：用声明尺寸累计。必须在任何 decode 之前——否则第一条就已经把
    // 大块内存分配掉了，"上限"就只剩事后检查。
    if let Some(max_total) = max_total {
        let mut declared: usize = 0;
        for e in &entries {
            let Some(name) = e.name(bytes) else {
                continue;
            };
            if !keep(name) {
                continue;
            }
            declared = declared.checked_add(e.uncomp_size)?; // 溢出 = 必然超限
            if declared > max_total {
                return None;
            }
        }
    }
    let mut out = Vec::with_capacity(entries.len());
    let mut decoded: usize = 0;
    for e in &entries {
        let Some(name) = e.name(bytes) else {
            continue;
        };
        if !keep(name) {
            continue;
        }
        let data = decode(bytes, e).ok()?;
        if let Some(max_total) = max_total {
            // 解码后复核（实际字节数；见函数注释）。
            decoded = decoded.checked_add(data.len())?;
            if decoded > max_total {
                return None;
            }
        }
        out.push((name.to_string(), data));
    }
    Some(out)
}

/// 读一个条目（任意名字）：找到并成功解压才 `Some`，其余情况一律 `None`。
///
/// 语义是「**只读、无状态、失败即 `None`**」：GUI 侧拿它取 `resources/**`、`styles.json`
/// 之类的附属条目，不需要区分"容器坏"还是"条目不存在"。要精确错误码用
/// [`MtaArchive::open`]（它只关心必需条目，且会报 `MT-1001`/`MT-1004`）。
///
/// 与 [`MtaArchive::open`] **共用同一个解析器**（同一个 `directory` + `decode`），
/// 不存在"两个实现读同一份容器"的第二份语义。
///
/// 要读**多个**条目时不要循环调本函数：每次调用都会重解析一遍中央目录，
/// N 个条目就是 N 次目录扫描（O(N²)）。用 [`read_entries`]（目录只解析一次）。
///
/// ```
/// let bytes = std::fs::read("../../bench/a10-minimal/book.mta").unwrap_or_default();
/// if let Some(manifest) = matia_core::container::read_entry(&bytes, "manifest.json") {
///     assert!(manifest.starts_with(b"{"));
/// }
/// assert!(matia_core::container::read_entry(&bytes, "no-such-entry").is_none());
/// ```
pub fn read_entry(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    read_optional_entry(bytes, name).ok().flatten()
}

/// 读取可选条目。目录完整且条目缺席时返回 `Ok(None)`，目录或目标条目损坏时返回诊断。
/// 与 [`read_entries`] 共用目录解析和单条目解码上限，不读取其他条目的数据。
pub fn read_optional_entry(bytes: &[u8], name: &str) -> Result<Option<Vec<u8>>> {
    directory(bytes)?
        .iter()
        .find(|entry| entry.name(bytes) == Some(name))
        .map(|entry| decode(bytes, entry))
        .transpose()
}

/// Read one entry with an uncompressed size limit checked before decoding.
pub(crate) fn read_entry_bounded(bytes: &[u8], name: &str, max_bytes: usize) -> Option<Vec<u8>> {
    decoded_entries(bytes, |n| n == name, Some(max_bytes))?
        .pop()
        .map(|(_, data)| data)
}

/// 一次性读取**全部**条目：中央目录只解析一次，逐条解码（R-38）。
///
/// # 为什么需要它
///
/// [`read_entry`] 每次调用都重解析一遍中央目录；要读 N 个条目（例如
/// `resources/**`、`meta/*`）就是 N 次目录扫描，总代价 O(N²)。本函数把目录解析
/// 收敛成一次，之后只是逐条 `decode`。
///
/// # 语义（与 [`read_entry`] 一致的部分）
///
/// - **只读、无状态**：不缓存、不加锁，两次调用结果相同；
/// - 目录解析失败 → `None`；
/// - 条目名不是 UTF-8 → 跳过（见 `MtaArchive::open` 的 `entries()` 口径）；
/// - 顺序 = 中央目录声明顺序（与 [`MtaArchive::entries`] 相同）。
///
/// # 语义（批量特有的部分）
///
/// **失败即 `None`，不返回部分结果**：任一条目解码失败（数据截断/CRC 不符/
/// 解压失败/超过单条目 256 MiB 上限）整批返回 `None`。要"坏条目跳过、好条目照读"
/// 就逐条调 [`read_entry`]（它给的是逐条目语义）。
///
/// # 聚合内存上限（不可信大容器）
///
/// 全部条目解压后字节之和 > [`MAX_TOTAL_DECODED_BYTES`]（512 MiB）同样整批返回
/// `None`。检查分两处：解压**前**用中央目录声明的解压后尺寸累计预检（先于任何
/// 分配，恶意容器不会"解出第一条才发现超限"）；每条解码后再按实际字节数复核
/// （防声明尺寸谎报）。与单条 256 MiB 上限组合后，不可信容器能造成的解码放大
/// 有上界：单条 ≤ 256 MiB、整批 ≤ 512 MiB。**本函数会解码全部条目**——上限只
/// 保证放大有界，不代表解码成本低，对不可信大容器仍应谨慎使用。
///
/// # 例
///
/// ```
/// let bytes = std::fs::read("../../bench/a10-minimal/book.mta").unwrap_or_default();
/// if !bytes.is_empty() {
///     if let Some(entries) = matia_core::container::read_entries(&bytes) {
///         assert!(entries.iter().any(|(name, _)| name == "manifest.json"));
///     }
/// }
/// ```
pub fn read_entries(bytes: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    decoded_entries(bytes, |_| true, Some(MAX_TOTAL_DECODED_BYTES))
}

/// 打开一个 `.mta` 容器（只做容器层，不碰语义树、不做特性门）。
///
/// # 打开时就把必需条目解出来
///
/// `open` 是"这份容器能不能当 `.mta` 用"的唯一判据，所以它在返回前就验证并解压：
/// - `manifest.json` —— 缺 → `MT-1004`；
/// - `content.canonical` —— 缺 → `MT-1004`；
/// - `content.json` —— 可选，有就顺手解出来。
///
/// 为什么不在访问器里懒解压：懒解压要么返回 `Result`（调用方每次都得处理），
/// 要么内部藏 `RefCell`/`OnceCell`（门面规则的"不许内部可变性"）。`.mta` 的必需条目
/// 合计就是几百 KB 级，打开时解一次是**最省心的解**。
///
/// # 例
///
/// ```
/// # fn main() -> Result<(), matia_core::error::MatiaError> {
/// let bytes = std::fs::read("../../bench/a10-minimal/book.mta").unwrap_or_default();
/// if !bytes.is_empty() {
///     let ar = matia_core::container::MtaArchive::open(&bytes)?;
///     assert!(ar.canonical().is_some());
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MtaArchive {
    /// 全部条目名（中央目录顺序）
    names: Vec<String>,
    /// `manifest.json`（`open` 已保证存在）
    manifest: Vec<u8>,
    /// `content.canonical`（`open` 已保证存在）
    canonical: Vec<u8>,
    /// `content.json`（可选）
    content_json: Option<Vec<u8>>,
}

impl MtaArchive {
    /// 打开容器：解析中央目录，解出必需条目；任何结构问题都返回 `MT-1001`，
    /// 结构没问题但缺必需条目返回 `MT-1004`。
    pub fn open(bytes: &[u8]) -> Result<Self> {
        let entries = directory(bytes)?;

        let mut names = Vec::with_capacity(entries.len());
        for e in &entries {
            // 名字不是 UTF-8 的条目：跳过（`.mta` 的条目名全是 ASCII；
            // 我们不因为一个陌生条目就拒绝整份文档）
            if let Some(n) = e.name(bytes) {
                names.push(n.to_string());
            }
        }

        let find = |name: &str| -> Option<&DirEntry> {
            entries.iter().find(|e| e.name(bytes) == Some(name))
        };

        let manifest = find(MANIFEST_ENTRY).ok_or_else(|| missing(MANIFEST_ENTRY))?;
        let manifest = decode(bytes, manifest)?;
        let canonical = find(CANONICAL_ENTRY).ok_or_else(|| missing(CANONICAL_ENTRY))?;
        let canonical = decode(bytes, canonical)?;
        let content_json = match find(CONTENT_JSON_ENTRY) {
            Some(e) => Some(decode(bytes, e)?),
            None => None,
        };

        Ok(Self {
            names,
            manifest,
            canonical,
            content_json,
        })
    }

    /// `manifest.json` 的原始字节。
    ///
    /// `open` 成功即保证 `Some`；返回 `Option` 只是让调用方**不必 `unwrap`**
    /// （core 与壳层都禁 `unwrap`，`if let Some(m) = ar.manifest()` 比先取再强解更干净）。
    pub fn manifest(&self) -> Option<&[u8]> {
        Some(&self.manifest)
    }

    /// `content.canonical` 的原始字节（引擎排版读的就是它）。同样恒为 `Some`。
    pub fn canonical(&self) -> Option<&[u8]> {
        Some(&self.canonical)
    }

    /// `content.json` 的原始字节（可选条目；人读形态，引擎不用它排版）。
    pub fn content_json(&self) -> Option<&[u8]> {
        self.content_json.as_deref()
    }

    /// 全部条目名（中央目录顺序）。
    ///
    /// 只列名字：要读任意条目用 [`read_entry`]（同一个解析器、同一份语义）。
    pub fn entries(&self) -> Vec<&str> {
        self.names.iter().map(String::as_str).collect()
    }
}

// ---------------------------------------------------------------- 编码（写回）

/// 使用最终条目内容重写已有 SHA-256 清单，再编码容器。
///
/// 清单不对自身取哈希。保留样本使用的可选字节数列，也支持规范的双列格式。
pub fn encode_with_refreshed_checksums(entries: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    let Some(index) = entries
        .iter()
        .position(|(name, _)| *name == CHECKSUMS_ENTRY)
    else {
        return encode(entries);
    };
    let previous = entries[index].1;
    let include_size = std::str::from_utf8(previous).is_ok_and(|text| {
        text.lines().any(|line| {
            let Some((hash, rest)) = line.split_once("  ") else {
                return false;
            };
            let unpadded = rest.trim_start_matches(' ');
            hash.len() == 64
                && unpadded.split_once("  ").is_some_and(|(size, name)| {
                    rest.len() - unpadded.len() + size.len() >= 8
                        && size.parse::<usize>().is_ok()
                        && !name.is_empty()
                })
        })
    });
    let mut checksums = String::new();
    for (name, data) in entries.iter().copied() {
        if name == CHECKSUMS_ENTRY {
            continue;
        }
        if name.contains(['\n', '\r']) {
            return Err(unencodable(format!("校验清单的条目名含换行：{name:?}")));
        }
        let hash = Sha256::digest(data);
        if include_size {
            checksums.push_str(&format!("{hash:x}  {:8}  {name}\n", data.len()));
        } else {
            checksums.push_str(&format!("{hash:x}  {name}\n"));
        }
    }
    let mut updated = entries.to_vec();
    updated[index].1 = checksums.as_bytes();
    encode(&updated)
}

/// 条目数上限（EOCD 的条目计数字段是 u16；ZIP64 不支持，理由同读取侧）。
const MAX_ENCODED_ENTRIES: usize = u16::MAX as usize;

/// 固定 DOS 时间戳：1980-01-01 00:00（zip 纪元；非零，对第三方 zip 读取器也是合法值）。
///
/// 写固定值而不是当前时间是有意的：**同一批条目必须编码出同字节**（确定性输出，
/// 与 `Tree::to_canonical` 的确定性要求同口径）。容器字节里出现"保存时刻"会让
/// "同内容不同字节"变成两套真相。
const DOS_DATE_1980_01_01: u16 = 0x0021;

/// 一个不能编码成合法 zip 的输入（条目数/名字/尺寸超界、重名、空容器）。
fn unencodable(detail: impl Into<String>) -> MatiaError {
    MatiaError::new(Code::DocContainerBroken, detail)
}

/// 把一批条目编码成 `.mta` 容器（zip 风格：**STORE** 存储 + 真实 CRC-32）。
///
/// 这是 [`MtaArchive::open`] / [`read_entries`] 的**唯一写侧入口**：写出的字节必须能被
/// 本模块的读取路径读回，不存在"写一套、读另一套"的第二份容器格式。
///
/// # 为什么是 STORE（而不是 DEFLATE）
///
/// 读取侧支持 STORE + DEFLATE，但写侧只写 STORE：
/// - core 不为保存引入**压缩**依赖：读取侧的 INFLATE 是自研只读实现，用 `flate2`
///   写压缩会改变整个工作区的依赖图与许可证面（见模块文档的依赖纪律）；
/// - `.mta` 现存语料全是 STORE（`bench/**/*.mta` 实测），写出 STORE 与既有文件同构；
/// - STORE 的容器字节 = 条目字节直出，**确定性**与"逐字节相等"的判据都最简单。
///
/// # 确定性
///
/// 同一批条目（同顺序、同名字、同字节）编码两次必须逐字节相同：时间戳写死为
/// [`DOS_DATE_1980_01_01`]、无 extra 字段、无注释、无 ZIP64。这是保存 roundtrip
/// 测试"canonical 逐字节相等"能成立的前提（容器头不得因保存时刻而漂移）。
///
/// # 拒绝的输入（`MT-1004`，不 panic、不产出半截容器）
///
/// - 空条目列表（`.mta` 至少要有 `manifest.json` 与 `content.canonical`）；
/// - 条目名重复（读取侧同样拒绝重复条目：同一容器不能有两种内容）；
/// - 条目名为空、条目数 > 65535、单条名字/数据或总长度超出 zip 的 32 位字段。
///
/// # 例
///
/// ```
/// let container = matia_core::container::encode(&[
///     ("manifest.json", b"{\"format_version\": 3}".as_slice()),
///     ("content.canonical", b"format_version\t3\n".as_slice()),
/// ])?;
/// let archive = matia_core::container::MtaArchive::open(&container)?;
/// assert_eq!(archive.entries(), vec!["manifest.json", "content.canonical"]);
/// # Ok::<(), matia_core::error::MatiaError>(())
/// ```
pub fn encode(entries: &[(&str, &[u8])]) -> Result<Vec<u8>> {
    if entries.is_empty() {
        return Err(unencodable(
            "拒绝编码空容器（.mta 至少需要 manifest.json 与 content.canonical）",
        ));
    }
    if entries.len() > MAX_ENCODED_ENTRIES {
        return Err(unencodable(format!(
            "条目数 {} 超过 zip 上限 {MAX_ENCODED_ENTRIES}（不支持 ZIP64）",
            entries.len()
        )));
    }

    // 先整体校验，再开始写：任何一条不合法都不产出半截容器字节。
    let mut seen: HashSet<&str> = HashSet::with_capacity(entries.len());
    // 本地头（30）+ 中央目录头（46）+ EOCD（22）的固定开销，按条目数预检总尺寸。
    let mut total: usize = 22;
    for (name, data) in entries {
        if name.is_empty() {
            return Err(unencodable("条目名不得为空"));
        }
        if name.len() > usize::from(u16::MAX) {
            return Err(unencodable(format!(
                "条目名过长（{} 字节 > 65535）",
                name.len()
            )));
        }
        if data.len() > u32::MAX as usize {
            return Err(unencodable(format!(
                "条目 {name} 数据 {} 字节超过 zip 的 32 位尺寸",
                data.len()
            )));
        }
        if !seen.insert(name) {
            return Err(unencodable(format!("条目名重复：{name}")));
        }
        total = total
            .checked_add(76)
            .and_then(|v| v.checked_add(name.len()))
            .and_then(|v| v.checked_add(data.len()))
            .ok_or_else(|| unencodable("容器总长度溢出 usize"))?;
    }
    if total > u32::MAX as usize {
        return Err(unencodable(format!(
            "容器总长度 {total} 字节超过 zip 的 32 位偏移上限（不支持 ZIP64）"
        )));
    }

    let mut out: Vec<u8> = Vec::with_capacity(total);
    let mut central: Vec<u8> = Vec::with_capacity(entries.len() * 46);
    for (name, data) in entries {
        let local_off = u32::try_from(out.len())
            .map_err(|_| unencodable("本地头偏移超过 32 位（不支持 ZIP64）"))?;
        let size = u32::try_from(data.len())
            .map_err(|_| unencodable("条目尺寸超过 32 位（不支持 ZIP64）"))?;
        let name_len = u16::try_from(name.len()).map_err(|_| unencodable("条目名过长"))?;
        let crc = crc32(data);
        // bit 11 = 条目名是 UTF-8（非 ASCII 名字必须置位，第三方 zip 读取器才知道怎么解）；
        // 读取侧不看 flags（条目名一律按 UTF-8 解），这里只为格式正确。
        let flags: u16 = if name.is_ascii() { 0 } else { 0x0800 };

        // --- 本地文件头 + 数据（STORE：压缩后 == 原始）
        out.extend_from_slice(&SIG_LOCAL);
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // method = STORE
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&DOS_DATE_1980_01_01.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes()); // comp size
        out.extend_from_slice(&size.to_le_bytes()); // uncomp size
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        // --- 中央目录条目
        central.extend_from_slice(&SIG_CENTRAL);
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&flags.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // method = STORE
        central.extend_from_slice(&0u16.to_le_bytes()); // time
        central.extend_from_slice(&DOS_DATE_1980_01_01.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&local_off.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }

    let cd_off = u32::try_from(out.len())
        .map_err(|_| unencodable("中央目录偏移超过 32 位（不支持 ZIP64）"))?;
    let cd_size = u32::try_from(central.len())
        .map_err(|_| unencodable("中央目录尺寸超过 32 位（不支持 ZIP64）"))?;
    out.extend_from_slice(&central);
    out.extend_from_slice(&SIG_EOCD);
    out.extend_from_slice(&0u16.to_le_bytes()); // 当前磁盘号
    out.extend_from_slice(&0u16.to_le_bytes()); // 中央目录起始磁盘号
    let count = u16::try_from(entries.len()).map_err(|_| unencodable("条目数超过 16 位"))?;
    out.extend_from_slice(&count.to_le_bytes()); // 本磁盘条目数
    out.extend_from_slice(&count.to_le_bytes()); // 总条目数
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // 注释长度
    Ok(out)
}

// ---------------------------------------------------------------- DEFLATE（RFC 1951）

/// 手写 INFLATE：不引依赖（core 的依赖表只有 `skrifa`/`read-fonts`），
/// 全部越界都返回 `None`。
///
/// 为什么不用 `flate2`：给 core 加一个解压依赖会改变整个工作区的依赖图与许可证面，
/// 而容器层只需要**读**（不需要写、不需要 gzip/zlib 包装、不需要流式）。
/// 本项目对这类"格式原语"的既有做法是自己写（CFF 子集器、KP 断行都是自研）。
mod inflate {
    /// LSB-first 位流读器。
    struct Bits<'a> {
        data: &'a [u8],
        pos: usize,
        buf: u32,
        cnt: u32,
    }

    impl<'a> Bits<'a> {
        fn new(data: &'a [u8]) -> Self {
            Self {
                data,
                pos: 0,
                buf: 0,
                cnt: 0,
            }
        }

        /// 补到 ≥ 25 位（一次最多需要 15 位码 + 13 位额外位之前先补到 25 就够用）。
        fn fill(&mut self) {
            while self.cnt <= 24 {
                match self.data.get(self.pos) {
                    Some(&b) => {
                        self.buf |= u32::from(b) << self.cnt;
                        self.cnt += 8;
                        self.pos += 1;
                    }
                    None => break,
                }
            }
        }

        fn bits(&mut self, n: u32) -> Option<u32> {
            if n == 0 {
                return Some(0);
            }
            if self.cnt < n {
                self.fill();
                if self.cnt < n {
                    return None;
                }
            }
            let mask = (1u32 << n) - 1;
            let v = self.buf & mask;
            self.buf >>= n;
            self.cnt -= n;
            Some(v)
        }

        /// 丢掉当前字节里剩余的位（stored 块要按字节对齐）。
        fn align(&mut self) {
            let drop = self.cnt % 8;
            self.buf >>= drop;
            self.cnt -= drop;
        }
    }

    /// 规范 Huffman 表（puff 的 `count`/`symbol` 表示）。
    struct Huff {
        count: [u16; 16],
        symbol: Vec<u16>,
    }

    impl Huff {
        /// 由码长表构造。过订阅（`left < 0`）返回 `None`；
        /// **不完整**的码表是合法的（固定距离码就是 30 个 5 位码），照样返回 `Some`——
        /// 不完整的码表在解码时遇到未分配位型会自然返回 `None`。
        fn new(lengths: &[u8]) -> Option<Self> {
            let mut count = [0u16; 16];
            for &l in lengths {
                let l = usize::from(l);
                if l > 15 {
                    return None;
                }
                count[l] += 1;
            }
            let mut left: i32 = 1;
            // 从长度 1 开始逐层扣减（count[0] 是"没被使用的符号"，不参与平衡计算）
            for &c in count.iter().skip(1) {
                left <<= 1;
                left -= i32::from(c);
                if left < 0 {
                    return None; // 过订阅
                }
            }
            let mut offs = [0u16; 16];
            for len in 1..15 {
                offs[len + 1] = offs[len] + count[len];
            }
            let mut symbol = vec![0u16; lengths.len()];
            for (sym, &l) in lengths.iter().enumerate() {
                if l != 0 {
                    let at = usize::from(offs[usize::from(l)]);
                    *symbol.get_mut(at)? = u16::try_from(sym).ok()?;
                    offs[usize::from(l)] += 1;
                }
            }
            Some(Self { count, symbol })
        }

        fn decode(&self, br: &mut Bits<'_>) -> Option<u16> {
            let mut code: i32 = 0;
            let mut first: i32 = 0;
            let mut index: i32 = 0;
            for len in 1..16usize {
                code |= br.bits(1)? as i32;
                let count = i32::from(self.count[len]);
                if code - first < count {
                    let at = index + (code - first);
                    if at < 0 {
                        return None;
                    }
                    return self.symbol.get(at as usize).copied();
                }
                index += count;
                first += count;
                first <<= 1;
                code <<= 1;
            }
            None // 位型不是合法码
        }
    }

    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    /// 动态块里码长码的传输顺序（RFC 1951 §3.2.7）。
    const CLEN_ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];

    /// 固定 Huffman 的 lit/len 码长表（288 个）。
    fn fixed_lit_lengths() -> [u8; 288] {
        let mut l = [0u8; 288];
        for (i, v) in l.iter_mut().enumerate() {
            *v = match i {
                0..=143 => 8,
                144..=255 => 9,
                256..=279 => 7,
                _ => 8,
            };
        }
        l
    }

    /// 解压一个原始 deflate 流（无 zlib/gzip 头）。
    ///
    /// `limit` = 中央目录声明的原始尺寸：既是分配上限，也是"解压结果必须正好这么大"的校验。
    /// 返回 `None` 表示数据非法/截断/超限——**不返回部分结果**。
    pub(super) fn raw(input: &[u8], limit: usize) -> Option<Vec<u8>> {
        let mut br = Bits::new(input);
        let mut out: Vec<u8> = Vec::new();

        loop {
            let last = br.bits(1)?;
            let btype = br.bits(2)?;
            match btype {
                0 => {
                    // stored：按字节对齐后照抄
                    br.align();
                    let len = br.bits(16)? as usize;
                    let nlen = br.bits(16)? as usize;
                    if len != (!nlen & 0xFFFF) {
                        return None;
                    }
                    if out.len().checked_add(len)? > limit {
                        return None;
                    }
                    for _ in 0..len {
                        out.push(br.bits(8)? as u8);
                    }
                }
                1 => {
                    // 固定 Huffman：lit/len 288 个码 + 距离 30 个 5 位码
                    let dist_len = [5u8; 30];
                    let mut lit = Huff::new(&fixed_lit_lengths())?;
                    let mut dist = Huff::new(&dist_len)?;
                    codes(&mut br, &mut lit, &mut dist, &mut out, limit)?;
                }
                2 => {
                    let hlit = br.bits(5)? as usize + 257;
                    let hdist = br.bits(5)? as usize + 1;
                    let hclen = br.bits(4)? as usize + 4;
                    if hlit > 286 || hdist > 30 {
                        return None;
                    }
                    let mut clens = [0u8; 19];
                    for i in 0..hclen {
                        clens[CLEN_ORDER[i]] = br.bits(3)? as u8;
                    }
                    let clh = Huff::new(&clens)?;
                    let mut lengths = vec![0u8; hlit + hdist];
                    let mut i = 0usize;
                    while i < lengths.len() {
                        let sym = clh.decode(&mut br)?;
                        match sym {
                            0..=15 => {
                                *lengths.get_mut(i)? = sym as u8;
                                i += 1;
                            }
                            16 => {
                                let prev =
                                    i.checked_sub(1).and_then(|p| lengths.get(p).copied())?;
                                let n = br.bits(2)? as usize + 3;
                                for _ in 0..n {
                                    *lengths.get_mut(i)? = prev;
                                    i += 1;
                                }
                            }
                            17 => {
                                let n = br.bits(3)? as usize + 3;
                                for _ in 0..n {
                                    *lengths.get_mut(i)? = 0;
                                    i += 1;
                                }
                            }
                            18 => {
                                let n = br.bits(7)? as usize + 11;
                                for _ in 0..n {
                                    *lengths.get_mut(i)? = 0;
                                    i += 1;
                                }
                            }
                            _ => return None,
                        }
                    }
                    let (lit_lens, dist_lens) = lengths.split_at(hlit);
                    let mut lit = Huff::new(lit_lens)?;
                    let mut dist = Huff::new(dist_lens)?;
                    codes(&mut br, &mut lit, &mut dist, &mut out, limit)?;
                }
                _ => return None, // btype = 3 非法
            }
            if last == 1 {
                break;
            }
        }
        // 尺寸必须与中央目录一致：短了是截断，长了是谎报
        if out.len() != limit {
            return None;
        }
        Some(out)
    }

    /// 解一段 lit/len 码直到 end-of-block（256）。
    fn codes(
        br: &mut Bits<'_>,
        lit: &mut Huff,
        dist: &mut Huff,
        out: &mut Vec<u8>,
        limit: usize,
    ) -> Option<()> {
        loop {
            let sym = lit.decode(br)?;
            match sym {
                0..=255 => {
                    if out.len() >= limit {
                        return None;
                    }
                    out.push(sym as u8);
                }
                256 => return Some(()),
                257..=285 => {
                    let idx = sym as usize - 257;
                    let len = usize::from(*LEN_BASE.get(idx)?)
                        + br.bits(u32::from(*LEN_EXTRA.get(idx)?))? as usize;
                    let dsym = dist.decode(br)? as usize;
                    if dsym >= 30 {
                        return None; // 30/31 是保留码
                    }
                    let d = usize::from(*DIST_BASE.get(dsym)?)
                        + br.bits(u32::from(*DIST_EXTRA.get(dsym)?))? as usize;
                    if d == 0 || d > out.len() {
                        return None; // 距离越界（引用还没产出的字节）
                    }
                    if out.len().checked_add(len)? > limit {
                        return None;
                    }
                    for _ in 0..len {
                        let b = *out.get(out.len() - d)?;
                        out.push(b);
                    }
                }
                _ => return None, // 286/287 保留
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// 把十六进制串解成字节（测试夹具用，非测试代码不碰）。
        fn hx(s: &str) -> Vec<u8> {
            let s: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
            let mut out = Vec::with_capacity(s.len() / 2);
            let mut i = 0;
            while i + 1 < s.len() {
                let hi = (s[i] as char).to_digit(16).unwrap_or(0) as u8;
                let lo = (s[i + 1] as char).to_digit(16).unwrap_or(0) as u8;
                out.push((hi << 4) | lo);
                i += 2;
            }
            out
        }

        #[test]
        fn test_inflate_stored_block() {
            // BFINAL=1, BTYPE=00, LEN=32, NLEN=0xDFFF，随后 0x00..0x1F
            let stream =
                hx("012000dfff000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f");
            let got = raw(&stream, 32).expect("stored 块必须能解出来");
            assert_eq!(got, (0u8..32).collect::<Vec<u8>>());
            assert!(
                raw(&stream, 31).is_none(),
                "limit 与真实尺寸不符必须失败（不许返回部分结果）"
            );
            assert!(raw(&stream, 33).is_none(), "limit 偏大同样失败（尺寸谎报）");
        }

        #[test]
        fn test_inflate_fixed_and_dynamic() {
            // 固定 Huffman：`zlib.compressobj(9, DEFLATED, -15)` 压缩 b"hello hello hello"
            let fixed = hx("cb48cdc9c957c8409000");
            assert_eq!(
                raw(&fixed, 17).as_deref(),
                Some("hello hello hello".as_bytes())
            );
            // 动态 Huffman：压缩 "排版引擎测试" × 8（CJK，走动态码表）
            let dynamic = hx("7bd637e97967c7d33d539f4dee7bb6b5fbc5faa9cf06540400");
            let want = "排版引擎测试".repeat(8);
            assert_eq!(raw(&dynamic, want.len()).as_deref(), Some(want.as_bytes()));
            // 空流 = 只有 end-of-block
            assert_eq!(raw(&hx("0300"), 0).as_deref(), Some(&[][..]));
        }

        #[test]
        fn test_inflate_never_panics_on_garbage() {
            // 每一个截断前缀、每一条随机串都只允许 None
            let fixed = hx("cb48cdc9c957c8409000");
            for cut in 0..fixed.len() {
                let _ = raw(fixed.get(..cut).unwrap_or(&[]), 17);
            }
            let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
            for _ in 0..2000 {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let len = (seed % 64) as usize;
                let buf: Vec<u8> = (0..len).map(|i| ((seed >> (i % 8)) & 0xFF) as u8).collect();
                let _ = raw(&buf, 1024);
            }
        }

        #[test]
        fn test_huffman_rejects_oversubscribed_and_bounds() {
            // 4 个长度 1 的码 = 过订阅（left = 2 - 4 < 0）
            assert!(Huff::new(&[1, 1, 1, 1]).is_none());
            // 长度 > 15 非法
            assert!(Huff::new(&[16]).is_none());
            // 单码表（长度 1、一个符号）合法但**不完整**：只有位型 `0` 是合法码，
            // 位型 `1` 没有分配 → 必须返回 None，而不是 panic 或越界读 symbol[]
            let h = Huff::new(&[1]).expect("单码表是合法的");
            assert_eq!(h.decode(&mut Bits::new(&[0x00])), Some(0));
            assert_eq!(h.decode(&mut Bits::new(&[0xFF])), None);
            assert_eq!(h.decode(&mut Bits::new(&[])), None, "空输入不许 panic");
        }
    }
}

/// 编码器（写侧）的单元判据：确定性、解码互操作、坏输入拒绝。
///
/// 集成层的完整保存 roundtrip 在 `tests/save_roundtrip.rs`；这里只钉编码器本身，
/// 避免"保存层测试绿了，但编码器单独不可用"的假绿。
#[cfg(test)]
mod encode_tests {
    use super::*;

    fn sample_entries() -> Vec<(&'static str, Vec<u8>)> {
        vec![
            (
                MANIFEST_ENTRY,
                b"{\"format_version\": 3, \"title\": \"x\"}".to_vec(),
            ),
            (
                CANONICAL_ENTRY,
                b"format_version\t3\ndoc-0001\tDocument\t-\t0\t\n".to_vec(),
            ),
            ("resources/figs/one.txt", b"resource-bytes".to_vec()),
            ("meta/checksums.txt", b"sha256 00\n".to_vec()),
        ]
    }

    fn refs<'a>(entries: &'a [(&'static str, Vec<u8>)]) -> Vec<(&'static str, &'a [u8])> {
        entries.iter().map(|(n, d)| (*n, d.as_slice())).collect()
    }

    #[test]
    fn test_encode_roundtrips_through_decoder() {
        let entries = sample_entries();
        let container = encode(&refs(&entries)).expect("合法条目必须能编码");
        // 解码互操作：目录顺序、逐条内容、必需条目都要与编码输入一致。
        let archive = MtaArchive::open(&container).expect("编码结果必须能 open");
        assert_eq!(
            archive.entries(),
            vec![
                MANIFEST_ENTRY,
                CANONICAL_ENTRY,
                "resources/figs/one.txt",
                "meta/checksums.txt"
            ],
            "条目顺序必须等于编码输入顺序"
        );
        assert_eq!(
            archive.canonical(),
            Some(b"format_version\t3\ndoc-0001\tDocument\t-\t0\t\n".as_slice())
        );
        assert_eq!(archive.manifest(), Some(entries[0].1.as_slice()));
        let all = read_entries(&container).expect("编码结果必须能整批读出");
        assert_eq!(all.len(), entries.len());
        for (got, (name, want)) in all.iter().zip(entries.iter()) {
            assert_eq!(got.0.as_str(), *name);
            assert_eq!(&got.1, want, "条目 {name} 内容必须逐字节相等");
        }
    }

    #[test]
    fn test_encode_is_deterministic() {
        let entries = sample_entries();
        let a = encode(&refs(&entries)).expect("第一次编码");
        let b = encode(&refs(&entries)).expect("第二次编码");
        assert_eq!(
            a, b,
            "同 entries 两次编码必须逐字节相同（时间戳/字段不得漂移）"
        );
    }

    #[test]
    fn test_encode_rejects_bad_inputs() {
        // 空容器
        assert!(encode(&[]).is_err(), "空条目列表必须拒绝");
        // 重名
        let dup = encode(&[("a", b"1".as_slice()), ("a", b"2".as_slice())]);
        assert!(dup.is_err(), "重复条目名必须拒绝");
        assert_eq!(
            dup.expect_err("重复条目必须 Err").code,
            Code::DocContainerBroken
        );
        // 空名字
        assert!(
            encode(&[("", b"x".as_slice())]).is_err(),
            "空条目名必须拒绝"
        );
    }

    #[test]
    fn test_encode_writes_real_crc32() {
        let entries = sample_entries();
        let container = encode(&refs(&entries)).expect("编码");
        // 读出本地头里的 CRC 字段并与独立算出的一致（解码侧只信非 0 CRC，
        // 所以"能读回"本身就隐含了 CRC 正确；这里再把数值钉死一次）。
        let first_name_len = u16::from_le_bytes([container[26], container[27]]) as usize;
        let crc_at = 14;
        let crc = u32::from_le_bytes([
            container[crc_at],
            container[crc_at + 1],
            container[crc_at + 2],
            container[crc_at + 3],
        ]);
        assert_eq!(crc, crc32(&entries[0].1));
        assert_ne!(crc, 0, "写侧必须填 CRC（0 = 未填约定，读侧会跳过校验）");
        let data_at = 30 + first_name_len;
        let size = entries[0].1.len();
        // 篡改一个数据字节 → 非 0 CRC 校验必须抓住（读不回来），证明 CRC 真在守数据。
        let mut corrupted = container.clone();
        corrupted[data_at + size / 2] ^= 0xFF;
        assert!(
            MtaArchive::open(&corrupted).is_err(),
            "数据被篡改后必须被 CRC 校验拒绝"
        );
    }
}
