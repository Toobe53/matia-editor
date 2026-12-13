// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **R-38 残留：`container::read_entries` 聚合解码内存上限（512 MiB）**的验收测试。
//!
//! 背景：`read_entries` 一次解码全部条目，改前只有单条目 256 MiB 上限
//! （`container.rs::MAX_ENTRY_BYTES`），没有聚合上限——N 条**各自合法**的条目叠加
//! 就能把不可信容器的解码内存放大到无界。本次新增
//! `container::MAX_TOTAL_DECODED_BYTES = 512 MiB`：累计解压后字节超过上限即整批
//! `None`（保持 all-or-nothing，不半返回、不 OOM），并且先在解压**前**用中央目录
//! 声明的 `uncomp_size` 预检、解码后再按实际字节复核。
//!
//! 本文件的判据（全部是内容等式 / 可观察行为断言，不是"跑过就算"）：
//!
//! - [`test_read_entries_rejects_aggregate_over_limit`]：5 × 128 MiB = 640 MiB
//!   （每条 ≤ 单条上限、单读合法；总和 > 聚合上限）→ 整批 `None`，且测得的拒绝
//!   耗时处于"声明尺寸预检"量级（若真解码 640 MiB 在 debug 下是数秒~数十秒）；
//! - [`test_read_entries_at_aggregate_boundary`]：总量恰好 == 上限 → `Ok` 且逐条
//!   长度/内容（全 `A`）与构造值相等、顺序不变；+1 字节 → 整批 `None`；
//! - [`test_read_entry_single_limit_unchanged`]：单条 > 256 MiB → `None`（且在
//!   inflate 前拒绝），单条恰好 256 MiB → `Some` 且内容相等——**单条目语义不变**，
//!   聚合上限只约束 `read_entries`；
//! - [`test_read_entries_under_limit_roundtrip`]：小容器（STORE + DEFLATE 混合）
//!   整批读出的条目名顺序与逐条内容 == 独立期望表，且与 `read_entry` 逐字节相同。
//!
//! # 内存与时间（CI 不能 OOM）
//!
//! 边界用例必须真实解码 512 MiB（"恰好等于上限 → Ok"的语义要求），单条边界用例
//! 解码 256 MiB。三个大内存用例用互斥锁**串行**执行，峰值 ≈ 一个用例：512 MiB
//! 解码结果 + 最后一次 `Vec` 扩容的临时副本（128 MiB）= 约 576 MiB；容器的压缩
//! 流由固定 Huffman 的 `(len=258, dist=1)` 回引构造，仅约 0.87 MB/128 MiB（不把
//! 数据真塞进容器）。串行后总耗时约 20 秒（debug），换来峰值内存可控。
//!
//! # 负控制（人工验证，已实测并记录在交付报告里）
//!
//! 把 `MAX_TOTAL_DECODED_BYTES` 临时改成 `usize::MAX`（实测）：
//! - `test_read_entries_at_aggregate_boundary` 的常量等式断言立即红
//!   （`left: 18446744073709551615 / right: 536870912`）；
//! - `test_read_entries_rejects_aggregate_over_limit` 的夹具前提断言
//!   （5×128 MiB > 上限）红——上限一旦大于 640 MiB，这个容器就不再是"超限"夹具；
//! - 另外两条保持绿（`read_entry` 语义与聚合上限无关）。
//!
//! 恢复常量后四条全绿。

use std::sync::Mutex;
use std::time::{Duration, Instant};

use matia_core::container::{
    read_entries, read_entry, CANONICAL_ENTRY, MANIFEST_ENTRY, MAX_TOTAL_DECODED_BYTES,
};

/// `container::MAX_ENTRY_BYTES` 的登记值（私有常量，测试里独立写死：实现调大/调小
/// 会让本文件的边界判据红，而不是测试跟着实现漂移）。
const ENTRY_LIMIT: usize = 256 * 1024 * 1024;
/// 聚合上限的登记值（与 `MAX_TOTAL_DECODED_BYTES` 在边界用例里显式比对）。
const TOTAL_LIMIT: usize = 512 * 1024 * 1024;

/// 大内存用例串行化：三个用例分别要解码 128–512 MiB，并行跑峰值会叠加。
static HEAVY: Mutex<()> = Mutex::new(());

fn heavy_guard() -> std::sync::MutexGuard<'static, ()> {
    HEAVY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

const MANIFEST: &[u8] =
    b"{\"format_version\": 3, \"title\": \"read_entries_limits\", \"features_required\": []}\n";
const CANONICAL: &[u8] = b"format_version\t3\ndoc-0001\tDocument\t-\t0\t\n";

// ════════════════════════════════════════════════════════════════════════════
// zip 夹具（测试侧独立实现，刻意不调容器的私有实现）
// ════════════════════════════════════════════════════════════════════════════

/// IEEE CRC-32（zip 用）。
fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// 一个待写进 zip 的条目。
struct EntrySpec<'a> {
    name: &'a [u8],
    method: u16,
    /// 容器里的字节（STORE = 原文；DEFLATE = 压缩流）。
    payload: &'a [u8],
    crc: u32,
    comp_size: u32,
    uncomp_size: u32,
}

/// 造一个合法 STORE/DEFLATE zip（无注释、无 extra；顺序 = 入参顺序）。
fn build_zip(specs: &[EntrySpec<'_>]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for spec in specs {
        let local_off = out.len() as u32;
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes()); // version
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&spec.method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&spec.crc.to_le_bytes());
        out.extend_from_slice(&spec.comp_size.to_le_bytes());
        out.extend_from_slice(&spec.uncomp_size.to_le_bytes());
        out.extend_from_slice(&(spec.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(spec.name);
        out.extend_from_slice(spec.payload);
        // --- 中央目录条目（46 字节头 + 名字）
        central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&spec.method.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // time
        central.extend_from_slice(&0u16.to_le_bytes()); // date
        central.extend_from_slice(&spec.crc.to_le_bytes());
        central.extend_from_slice(&spec.comp_size.to_le_bytes());
        central.extend_from_slice(&spec.uncomp_size.to_le_bytes());
        central.extend_from_slice(&(spec.name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        central.extend_from_slice(&0u32.to_le_bytes()); // external attr
        central.extend_from_slice(&local_off.to_le_bytes());
        central.extend_from_slice(spec.name);
    }
    let cd_off = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = specs.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // cd disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out
}

/// 一个条目 + 它解码后**应当**等于的内容（独立期望表，不读容器现状）。
struct Fixture {
    name: &'static str,
    method: u16,
    /// 容器里的字节。
    payload: Vec<u8>,
    /// 中央目录声明的解压后字节数。
    uncomp_size: usize,
    crc: u32,
}

fn store_fixture(name: &'static str, data: &[u8]) -> Fixture {
    Fixture {
        name,
        method: 0,
        payload: data.to_vec(),
        uncomp_size: data.len(),
        crc: crc32(data),
    }
}

fn deflate_fixture(name: &'static str, data: &[u8]) -> Fixture {
    Fixture {
        name,
        method: 8,
        payload: deflate_fixed_literals(data),
        uncomp_size: data.len(),
        crc: 0, // DEFLATE 条目容器层不校验 CRC（既有行为）
    }
}

fn container_of(items: &[Fixture]) -> Vec<u8> {
    let specs: Vec<EntrySpec<'_>> = items
        .iter()
        .map(|it| EntrySpec {
            name: it.name.as_bytes(),
            method: it.method,
            payload: it.payload.as_slice(),
            crc: it.crc,
            comp_size: it.payload.len() as u32,
            uncomp_size: it.uncomp_size as u32,
        })
        .collect();
    build_zip(&specs)
}

// --- RFC 1951 固定 Huffman 写入器（测试专用：造"合法但解压比高"的 deflate 流） ---

struct BitWriter {
    bytes: Vec<u8>,
    cur: u32,
    n: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            cur: 0,
            n: 0,
        }
    }

    fn push_bit(&mut self, bit: u32) {
        self.cur |= (bit & 1) << self.n;
        self.n += 1;
        if self.n == 8 {
            self.bytes.push(self.cur as u8);
            self.cur = 0;
            self.n = 0;
        }
    }

    /// LSB-first 字段（块头 / 额外位）。
    fn push_lsb(&mut self, value: u32, n: u32) {
        for i in 0..n {
            self.push_bit((value >> i) & 1);
        }
    }

    /// Huffman 码本身是 MSB-first 写入的（RFC 1951 §3.1.1）。
    fn push_code(&mut self, code: u32, n: u32) {
        for i in (0..n).rev() {
            self.push_bit((code >> i) & 1);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.bytes.push(self.cur as u8);
        }
        self.bytes
    }
}

/// 固定 Huffman 的 lit/len 码（RFC 1951 §3.2.6）。
fn fixed_lit(bw: &mut BitWriter, sym: u32) {
    match sym {
        0..=143 => bw.push_code(0x30 + sym, 8),
        144..=255 => bw.push_code(0x190 + (sym - 144), 9),
        256..=279 => bw.push_code(sym - 256, 7),
        280..=287 => bw.push_code(0xC0 + (sym - 280), 8),
        _ => {}
    }
}

/// 长度 258 的码（`LEN_BASE` 第 28 项，无额外位）。
const LEN_CODE_258: u32 = 285;

/// 把任意长度 `3..=258` 编成 (码, 基准长度, 额外位数)；额外位的值 = len - 基准长度。
fn len_code(len: usize) -> (u32, usize, u32) {
    debug_assert!((3..=258).contains(&len), "长度码只覆盖 3..=258");
    const LEN_BASE: [usize; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u32; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    let idx = LEN_BASE.iter().rposition(|&base| base <= len).unwrap_or(0);
    (257 + idx as u32, LEN_BASE[idx], LEN_EXTRA[idx])
}

/// 纯字面量的固定 Huffman deflate 流（给 DEFLATE 条目造小夹具 / 谎报尺寸的载荷）。
fn deflate_fixed_literals(data: &[u8]) -> Vec<u8> {
    let mut bw = BitWriter::new();
    bw.push_lsb(1, 1); // BFINAL = 1
    bw.push_lsb(1, 2); // BTYPE = 01（固定 Huffman）
    for &b in data {
        fixed_lit(&mut bw, u32::from(b));
    }
    fixed_lit(&mut bw, 256); // end-of-block
    bw.finish()
}

/// 构造一个**合法**的高解压比 DEFLATE 流：解压后**恰好** `total` 字节，内容全 `A`。
///
/// 编码方式与 `robustness_adversarial.rs` 同款：1 个字面量 `A` 建立距离 1 的回引，
/// 之后用 `(len=258, dist=1)` 的匹配复制，余数改用对应长度码 / 字面量补齐。
/// 解压比约 1000:1，所以 128 MiB 的夹具压缩后仅约 0.87 MB（测试不把数据真塞进容器）。
fn put_match(bw: &mut BitWriter, len: usize) {
    let (code, base, extra) = len_code(len);
    fixed_lit(bw, code);
    bw.push_lsb((len - base) as u32, extra);
    bw.push_code(0, 5); // dist code 0 = 距离 1（out 已非空）
}

fn deflate_exact(total: usize) -> Vec<u8> {
    let mut bw = BitWriter::new();
    bw.push_lsb(1, 1); // BFINAL = 1
    bw.push_lsb(1, 2); // BTYPE = 01（固定 Huffman）
    let mut left = total;
    if left > 0 {
        fixed_lit(&mut bw, u32::from(b'A'));
        left -= 1;
    }
    while left >= 258 {
        fixed_lit(&mut bw, LEN_CODE_258);
        bw.push_code(0, 5); // dist code 0 = 距离 1（out 已非空）
        left -= 258;
    }
    while left >= 3 {
        put_match(&mut bw, left);
        left = 0;
    }
    for _ in 0..left {
        fixed_lit(&mut bw, u32::from(b'A'));
    }
    fixed_lit(&mut bw, 256); // end-of-block
    bw.finish()
}

/// 造一个含 N 条"解压后恰好各 `targets[i]` 字节、内容全 `A`"的合法 DEFLATE 容器。
fn bomb_container(targets: &[usize]) -> Vec<u8> {
    let streams: Vec<Vec<u8>> = targets.iter().map(|&n| deflate_exact(n)).collect();
    let names: Vec<String> = (0..targets.len())
        .map(|i| format!("bulk/entry-{i:02}.bin"))
        .collect();
    let mut specs: Vec<EntrySpec<'_>> = Vec::with_capacity(targets.len());
    for i in 0..targets.len() {
        specs.push(EntrySpec {
            name: names[i].as_bytes(),
            method: 8,
            payload: streams[i].as_slice(),
            crc: 0, // DEFLATE 条目不校验 CRC
            comp_size: streams[i].len() as u32,
            uncomp_size: targets[i] as u32,
        });
    }
    build_zip(&specs)
}

// ════════════════════════════════════════════════════════════════════════════
// 用例
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn test_read_entries_under_limit_roundtrip() {
    // 改前语义不能漂移：小容器（STORE + DEFLATE 混合）整批读出的**顺序**与**内容**
    // 必须等于独立期望表（逐条逐字节），且与 read_entry 一致。
    let png = b"\x89PNG fake payload".to_vec();
    let checksums = b"sha256 deadbeef".to_vec();
    let fixtures = vec![
        store_fixture(MANIFEST_ENTRY, MANIFEST),
        deflate_fixture(CANONICAL_ENTRY, CANONICAL),
        Fixture {
            name: "resources/figs/flow.png",
            method: 0,
            payload: png.clone(),
            uncomp_size: png.len(),
            crc: crc32(&png),
        },
        Fixture {
            name: "meta/checksums.txt",
            method: 0,
            payload: checksums.clone(),
            uncomp_size: checksums.len(),
            crc: crc32(&checksums),
        },
    ];
    let expected: Vec<(String, Vec<u8>)> = vec![
        (MANIFEST_ENTRY.to_string(), MANIFEST.to_vec()),
        (CANONICAL_ENTRY.to_string(), CANONICAL.to_vec()),
        ("resources/figs/flow.png".to_string(), png),
        ("meta/checksums.txt".to_string(), checksums),
    ];
    let declared_total: usize = fixtures.iter().map(|f| f.uncomp_size).sum();
    assert!(
        declared_total < MAX_TOTAL_DECODED_BYTES,
        "合法小容器的总字节必须远小于聚合上限（{declared_total} < {MAX_TOTAL_DECODED_BYTES}）"
    );
    let zip = container_of(&fixtures);

    let all = read_entries(&zip).expect("合法小容器必须整批读出");
    assert_eq!(
        all, expected,
        "条目名顺序与逐条内容必须与独立期望表完全相等"
    );
    for (name, data) in &expected {
        assert_eq!(
            read_entry(&zip, name).as_deref(),
            Some(data.as_slice()),
            "条目 {name}：read_entries 与 read_entry 必须逐字节相同"
        );
    }
}

#[test]
fn test_read_entries_rejects_aggregate_over_limit() {
    let _heavy = heavy_guard();
    // 5 × 128 MiB = 640 MiB：每条都在单条上限（256 MiB）之内、单读合法；
    // 总和超过聚合上限（512 MiB）。
    const EACH: usize = 128 * 1024 * 1024;
    // 用运行期值做前提断言：既避开 clippy::assertions_on_constants，也让负控制
    // （把上限常量改成 usize::MAX）仍然按运行期值重新判定，而不是编译期被折叠。
    let entry_limit = std::hint::black_box(ENTRY_LIMIT);
    let total_limit = std::hint::black_box(MAX_TOTAL_DECODED_BYTES);
    assert!(
        EACH <= entry_limit,
        "夹具前提：每条 128 MiB 必须在单条上限 {ENTRY_LIMIT} 之内"
    );
    assert!(
        5 * EACH > total_limit,
        "夹具前提：5×128 MiB = {} 必须超过聚合上限 {MAX_TOTAL_DECODED_BYTES}",
        5 * EACH
    );
    let zip = bomb_container(&[EACH; 5]);

    // 反虚设①：容器本身合法——单条 read_entry 必须能读出（单条语义不受聚合上限影响）。
    let first = read_entry(&zip, "bulk/entry-00.bin")
        .expect("单条 128 MiB ≤ 单条 256 MiB 上限，必须能读出来");
    assert_eq!(first.len(), EACH, "单条解码后的字节数必须等于构造值");
    assert!(
        first.iter().all(|&b| b == b'A'),
        "单条内容必须逐字节等于构造值（全 A）"
    );
    drop(first);

    // 反虚设②：独立复算"总和超限"（不依赖实现里的累计逻辑）。
    let declared_sum: usize = (0..5).map(|_| EACH).sum();
    assert!(declared_sum > MAX_TOTAL_DECODED_BYTES);

    // 整批：必须整批 None（all-or-nothing，不半返回），且必须在解压**前**拒绝。
    let start = Instant::now();
    let all = read_entries(&zip);
    let elapsed = start.elapsed();
    assert_eq!(
        all, None,
        "5×128 MiB = 640 MiB > 512 MiB 聚合上限：整批必须 None（不返回部分结果）"
    );
    println!(
        "聚合超限拒绝：容器 {} 字节、声明解压 640 MiB，read_entries 耗时 {elapsed:?}\
         （若真解码 640 MiB，debug 下是数秒以上量级）",
        zip.len()
    );
    // 预检在目录解析后立刻发生（微秒级）；真解码 640 MiB 在 debug 下是数秒~数十秒。
    // 3 秒的宽松界足以区分两者，同时不会因 CI 抖动而假红。
    assert!(
        elapsed < Duration::from_secs(3),
        "超限必须在解压前用声明尺寸拒绝：实测 {elapsed:?}（这个量级说明已经解码过了）"
    );
}

#[test]
fn test_read_entries_at_aggregate_boundary() {
    let _heavy = heavy_guard();
    // 边界判据由登记值定义：常量被调大/调小在第一步就红。
    assert_eq!(
        MAX_TOTAL_DECODED_BYTES, TOTAL_LIMIT,
        "聚合上限必须钉在 512 MiB（本文件的边界用例按这个值构造）"
    );
    const EACH: usize = 128 * 1024 * 1024;
    assert_eq!(
        4 * EACH,
        TOTAL_LIMIT,
        "夹具前提：4×128 MiB 必须恰好等于聚合上限"
    );

    // ① 总量恰好 == 上限 → Ok，且逐条长度/内容/顺序 == 构造值。
    let at_limit = bomb_container(&[EACH; 4]);
    let all = read_entries(&at_limit).expect("总量恰好 == 上限（不是超过）必须整批成功");
    assert_eq!(all.len(), 4, "4 个条目必须全部返回，不许少也不许多");
    let mut total = 0usize;
    for (i, (name, data)) in all.iter().enumerate() {
        assert_eq!(
            name,
            &format!("bulk/entry-{i:02}.bin"),
            "第 {i} 条的条目名顺序必须等于中央目录声明顺序"
        );
        assert_eq!(data.len(), EACH, "第 {i} 条内容长度必须等于构造值");
        assert!(
            data.iter().all(|&b| b == b'A'),
            "第 {i} 条内容必须逐字节等于构造值（全 A）"
        );
        total += data.len();
    }
    assert_eq!(total, TOTAL_LIMIT, "全部条目解压后字节和必须恰好 == 上限");
    drop(all);

    // ② 上限 + 1 字节（第 5 条只有 1 字节）→ 整批 None。
    //    容器本身合法：前 4 条与 ① 逐字节相同，第 5 条单读可解——拒绝只可能来自聚合上限。
    let over_by_one = bomb_container(&[EACH, EACH, EACH, EACH, 1]);
    assert_eq!(
        read_entry(&over_by_one, "bulk/entry-04.bin").as_deref(),
        Some(&b"A"[..]),
        "±1 字节用例的第 5 条必须本身合法（单读 == 构造内容）"
    );
    assert_eq!(
        read_entries(&over_by_one),
        None,
        "总字节 = 上限 + 1 必须整批 None（边界是 >，恰好等于仍然 Ok）"
    );
}

#[test]
fn test_read_entry_single_limit_unchanged() {
    let _heavy = heavy_guard();
    // 单条目语义（改前既有）必须原样保持：聚合上限只约束 read_entries。
    let total_limit = std::hint::black_box(MAX_TOTAL_DECODED_BYTES);
    assert!(
        total_limit >= ENTRY_LIMIT,
        "聚合上限必须 ≥ 单条上限，否则单条合法的条目会在批量路径被误伤"
    );

    // ① 单条 > 256 MiB → None，且在 inflate 之前拒绝（谎报尺寸的流只有 1 字节载荷，
    //    真去解压会分配 256 MiB+；用耗时 + 不 OOM 作可观察判据）。
    let over = Fixture {
        name: "canonical-big.bin",
        method: 8,
        payload: deflate_exact(1),    // 实际只产出 1 字节
        uncomp_size: ENTRY_LIMIT + 1, // 声明超过单条上限
        crc: 0,
    };
    let over_zip = container_of(&[over]);
    let start = Instant::now();
    assert_eq!(
        read_entry(&over_zip, "canonical-big.bin"),
        None,
        "声明解压后 > 256 MiB 的条目必须 None（既有单条上限，语义不变）"
    );
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(1),
        "单条超限必须在 inflate 之前拒绝：实测 {elapsed:?}"
    );
    assert_eq!(
        read_entries(&over_zip),
        None,
        "批量路径同样拒绝（单条超限 decoder 层即失败）"
    );

    // ② 单条恰好 256 MiB → Some，长度与内容都等于构造值（上限内不解压误伤）。
    let at_limit = bomb_container(&[ENTRY_LIMIT]);
    let data = read_entry(&at_limit, "bulk/entry-00.bin").expect("恰好 256 MiB 必须可读");
    assert_eq!(data.len(), ENTRY_LIMIT, "单条解码后的字节数必须等于构造值");
    assert!(
        data.iter().all(|&b| b == b'A'),
        "单条内容必须逐字节等于构造值（全 A）"
    );
    drop(data);

    // ③ 普通小条目照常可读（逐条目语义没有因聚合上限而收紧）。
    let tiny = container_of(&[store_fixture("tiny.bin", b"ok")]);
    assert_eq!(
        read_entry(&tiny, "tiny.bin").as_deref(),
        Some(&b"ok"[..]),
        "普通条目必须照常可读"
    );
}
