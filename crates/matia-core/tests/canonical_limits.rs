// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **R-38：canonical 版本门一致性 + 资源上限 + 容器批量读取**的验收测试。
//!
//! 三组判据（全部是内容等式/稳定错误码，不是"跑过就算"）：
//!
//! 1. **版本门一致**：`Tree::from_canonical` 接受版本 ⇔ [`is_readable`] 为真。
//!    既有缺口是 `format_version 0`（`is_readable(0) == false` 却读得进）；
//!    修复后 0 与"过新"一样报 `MT-1003`（`Code::DocVersionUnsupported`，仓库既有的
//!    版本错误码：`contracts.rs` / `facade.rs` / FFI 都按 1003 断言）。
//! 2. **资源上限**：总字节 64 MiB / 行数 500 000 / 节点数 200 000 / 单字段 1 MiB。
//!    每道都是"恰好等于上限过、+1 拒"，错误码 `MT-1002`（`Code::DocMalformed`），
//!    detail 点名上限值；同时 `bench/b1-stress-book` 这个合法大文档必须仍然可读且
//!    roundtrip 内容相等（上界不得误伤合法语料）。
//! 3. **容器一次性目录解析**：`container::read_entries` 与 `read_entry` 逐条内容相等、
//!    `None` 语义一致；批量入口只解析一次中央目录（不能从集成测试里直接数内部调用
//!    次数，所以用"N 次 `read_entry` 的耗时 vs 1 次 `read_entries` 的耗时"作可观察
//!    替身，并用逐字节内容等式保证两者语义没有漂移）。
//!
//! 上限常量在本文件里**独立写死**（`MAX_*_LIMIT`）再与 `matia_core::doc::MAX_*` 比对：
//! 这样"实现把上限调大/调小"会直接红，而不是测试跟着实现一起漂移。

use std::path::PathBuf;
use std::time::Instant;

use matia_core::container::{
    read_entries, read_entry, MtaArchive, CANONICAL_ENTRY, MANIFEST_ENTRY,
};
use matia_core::doc::{
    is_readable, Node, NodeProps, Tree, MAX_CANONICAL_BYTES, MAX_FIELD_BYTES, MAX_LINES, MAX_NODES,
    MIN_SUPPORTED_FORMAT, SUPPORTED_FORMAT,
};
use matia_core::error::Code;

/// 节点数上限（R-38 规格值，独立写死）。
const NODE_LIMIT: usize = 200_000;
/// 行数上限（R-38 规格值，独立写死）。
const LINE_LIMIT: usize = 500_000;
/// 单字段字节上限（R-38 规格值，独立写死）：1 MiB。
const FIELD_LIMIT: usize = 1024 * 1024;
/// canonical 总字节上限（R-38 规格值，独立写死）：64 MiB。
const TOTAL_LIMIT: usize = 64 * 1024 * 1024;

const MANIFEST: &[u8] =
    b"{\"format_version\": 3, \"title\": \"canonical-limits\", \"features_required\": []}\n";
const CANONICAL: &[u8] = b"format_version\t3\ndoc-0001\tDocument\t-\t0\t\nh-0002\tHeading\t0\t0\t\xe7\xac\xac\xe4\xb8\x80\xe7\xab\xa0\n";

/// 仓库里的真实样本（浅克隆可能没有 → 相关断言跳过，不假绿）。
fn repo_sample(rel: &str) -> Option<Vec<u8>> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    let bytes = std::fs::read(p).ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

// ════════════════════════════════════════════════════════════════════════════
// 第一部分：版本门
// ════════════════════════════════════════════════════════════════════════════

/// 一份版本号可指定、其余字段合法的树（v1/v2 的 4 列行与 v3+ 的 5 列行都能从它写出）。
fn tree_with_version(ver: u16) -> Tree {
    Tree {
        format_version: ver,
        nodes: vec![
            Node {
                id: "doc-0001".into(),
                kind: "Document".into(),
                parent: None,
                unknown: false,
                text: String::new(),
                props: NodeProps::default(),
            },
            Node {
                id: "par-0002".into(),
                kind: "Paragraph".into(),
                parent: Some(0),
                unknown: false,
                text: "排版引擎 v1 往返".into(),
                props: NodeProps::default(),
            },
        ],
    }
}

#[test]
fn test_format_version_zero_is_rejected() {
    // 既有缺口：`format_version 0` 不是合法版本（is_readable(0) == false），
    // 但修复前的 from_canonical 只检查"过高"，所以 0 会被接受。
    assert_eq!(MIN_SUPPORTED_FORMAT, 1);
    assert!(!is_readable(0), "v0 不存在（版本号从 1 起）");

    let err = Tree::from_canonical("format_version\t0\n").expect_err("v0 必须拒绝");
    assert_eq!(err.code, Code::DocVersionUnsupported, "版本门错误码");
    assert_eq!(err.code.number(), 1003, "版本门必须报稳定编号 MT-1003");
    assert!(
        err.detail.contains("过低"),
        "detail 必须说明版本过低：{}",
        err.detail
    );
    assert!(
        err.detail.contains('0'),
        "detail 必须点名坏版本号：{}",
        err.detail
    );

    // 核心不变量：版本门与 is_readable 是**同一个判据**（0 拒 / 1..=4 过 / 5+ 拒）。
    for ver in 0..=(SUPPORTED_FORMAT + 2) {
        let canonical = format!("format_version\t{ver}\n");
        assert_eq!(
            Tree::from_canonical(&canonical).is_ok(),
            is_readable(ver),
            "from_canonical 的版本门必须与 is_readable 一致：v{ver}"
        );
    }

    // 反虚设：v1（4 列行）必须真的能读——否则上面的"一致"可能是"全拒"。
    let v1 =
        Tree::from_canonical("format_version\t1\na-0001\tText\t-\t0\n").expect("v1 文档必须可读");
    assert_eq!(v1.format_version, 1);
    assert_eq!(v1.nodes.len(), 1);
    assert_eq!(v1.nodes[0].id, "a-0001");
}

#[test]
fn test_format_version_too_new_is_rejected() {
    let too_new = SUPPORTED_FORMAT + 1;
    assert!(!is_readable(too_new), "未来版本必须拒绝");
    let err = Tree::from_canonical(&format!("format_version\t{too_new}\n"))
        .expect_err("过新版本必须拒绝");
    assert_eq!(err.code, Code::DocVersionUnsupported);
    assert_eq!(err.code.number(), 1003);
    assert!(
        err.detail.contains("过高"),
        "detail 必须说明版本过高：{}",
        err.detail
    );
    assert!(
        err.detail.contains(&too_new.to_string()),
        "detail 必须点名坏版本号：{}",
        err.detail
    );

    // 反虚设：当前最高支持版本必须能读（门不是"一律拒绝"）。
    let top = Tree::from_canonical(&format!("format_version\t{SUPPORTED_FORMAT}\n"))
        .expect("最高支持版本必须可读");
    assert_eq!(top.format_version, SUPPORTED_FORMAT);
    assert!(top.nodes.is_empty());
}

#[test]
fn test_supported_versions_roundtrip() {
    // 闭区间内每个版本：写出 → 读回 → 逐字段相等 → 再写出逐字节相同。
    for ver in MIN_SUPPORTED_FORMAT..=SUPPORTED_FORMAT {
        assert!(is_readable(ver), "v{ver} 在支持区间内");
        let tree = tree_with_version(ver);
        let canonical = tree.to_canonical();
        let back = Tree::from_canonical(&canonical).expect("支持区间内的版本必须可读");
        assert_eq!(back, tree, "v{ver} 读回的树必须逐字段相同");
        assert_eq!(back.format_version, ver, "v{ver} 版本号必须保留");
        assert_eq!(back.nodes[1].text, "排版引擎 v1 往返", "正文内容必须相等");
        assert_eq!(back.to_canonical(), canonical, "v{ver} 往返必须逐字节相同");
    }
}

// ════════════════════════════════════════════════════════════════════════════
// 第二部分：canonical 资源上限
// ════════════════════════════════════════════════════════════════════════════

/// 造一份恰好 `n` 个节点的 canonical（每行文本都是 `x`，id 唯一）。
fn canonical_with_nodes(n: usize) -> String {
    let mut out = String::with_capacity(17 + n.saturating_mul(16));
    out.push_str("format_version\t4\n");
    for i in 0..n {
        out.push_str(&format!("n{i}\tText\t-\t0\tx\n"));
    }
    out
}

/// 造一份恰好 `total_lines` 行的 canonical（版本头之外全是空行，不产生节点）。
fn canonical_with_blank_lines(total_lines: usize) -> String {
    let mut out = String::from("format_version\t4\n");
    for _ in 1..total_lines {
        out.push('\n');
    }
    out
}

/// 造一份恰好 `total_bytes` 字节的合法 canonical。
///
/// 节点行 = `a-NNNN\tText\t-\t0\t` + 文本 + `\n`，固定开销 17 字节（id 恒 6 字符）；
/// 文本长度受单字段上限约束，所以靠多条节点行凑总字节。
fn canonical_of_exact_len(total_bytes: usize) -> String {
    const HEADER: &str = "format_version\t4\n";
    const LINE_OVERHEAD: usize = 17;
    assert!(
        total_bytes >= HEADER.len() + LINE_OVERHEAD,
        "总字节太小，凑不出一行"
    );
    let mut out = String::with_capacity(total_bytes);
    out.push_str(HEADER);
    let mut left = total_bytes - HEADER.len();
    let mut seq = 0usize;
    while left > 0 {
        debug_assert!(seq < 10_000, "id 定长 6 字符，夹具行数必须 < 10000");
        let text_len = left.saturating_sub(LINE_OVERHEAD).min(MAX_FIELD_BYTES);
        out.push_str(&format!("a-{seq:04}\tText\t-\t0\t"));
        out.push_str(&"a".repeat(text_len));
        out.push('\n');
        left -= LINE_OVERHEAD + text_len;
        seq += 1;
    }
    debug_assert_eq!(out.len(), total_bytes);
    out
}

fn assert_limit_error(err: &matia_core::error::MatiaError, actual: &str, limit: &str) {
    assert_eq!(err.code, Code::DocMalformed, "上限必须是 MT-1002");
    assert_eq!(err.code.number(), 1002);
    assert!(
        err.detail.contains(actual),
        "detail 必须点名实际值 {actual}：{}",
        err.detail
    );
    assert!(
        err.detail.contains(limit),
        "detail 必须点名上限 {limit}：{}",
        err.detail
    );
}

#[test]
fn test_node_limit_boundary() {
    // 规格值与实现常量必须一致（防止测试跟着实现漂移）。
    assert_eq!(NODE_LIMIT, 200_000);
    assert_eq!(MAX_NODES, NODE_LIMIT);

    let ok = canonical_with_nodes(NODE_LIMIT);
    let tree = Tree::from_canonical(&ok).expect("恰好 200000 节点必须可读");
    assert_eq!(tree.nodes.len(), NODE_LIMIT);
    assert_eq!(tree.nodes[0].id, "n0", "首节点内容");
    assert_eq!(tree.nodes[1].id, "n1", "第二节点内容");
    assert_eq!(
        tree.nodes[NODE_LIMIT - 1].id,
        format!("n{}", NODE_LIMIT - 1),
        "末节点 id"
    );
    assert_eq!(tree.nodes[NODE_LIMIT - 1].text, "x", "末节点文本");

    let over = canonical_with_nodes(NODE_LIMIT + 1);
    let err = Tree::from_canonical(&over).expect_err("200001 节点必须拒绝");
    assert_limit_error(&err, "200001", "200000");
}

#[test]
fn test_line_limit_boundary() {
    assert_eq!(LINE_LIMIT, 500_000);
    assert_eq!(MAX_LINES, LINE_LIMIT);

    // 恰好 500000 行（1 行版本头 + 499999 空行）：空行不产生节点，但计入行数。
    let ok = canonical_with_blank_lines(LINE_LIMIT);
    assert_eq!(ok.lines().count(), LINE_LIMIT, "夹具本身就是 500000 行");
    let tree = Tree::from_canonical(&ok).expect("恰好 500000 行必须可读");
    assert_eq!(tree.format_version, 4);
    assert!(tree.nodes.is_empty(), "空行不产生节点");

    let over = canonical_with_blank_lines(LINE_LIMIT + 1);
    assert_eq!(over.lines().count(), LINE_LIMIT + 1);
    let err = Tree::from_canonical(&over).expect_err("500001 行必须拒绝");
    assert_limit_error(&err, "500001", "500000");
}

#[test]
fn test_field_limit_boundary() {
    assert_eq!(FIELD_LIMIT, 1024 * 1024);
    assert_eq!(MAX_FIELD_BYTES, FIELD_LIMIT);

    // 文本字段：正好 1 MiB 过，且 roundtrip 逐字节相同。
    let at_limit = format!(
        "format_version\t4\na-0001\tText\t-\t0\t{}\n",
        "a".repeat(FIELD_LIMIT)
    );
    let tree = Tree::from_canonical(&at_limit).expect("1 MiB 字段必须可读");
    assert_eq!(
        tree.nodes[0].text,
        "a".repeat(FIELD_LIMIT),
        "文本必须逐字节还原"
    );
    assert_eq!(
        tree.to_canonical(),
        at_limit,
        "1 MiB 字段往返必须逐字节相同"
    );

    let over_text = format!(
        "format_version\t4\na-0001\tText\t-\t0\t{}\n",
        "a".repeat(FIELD_LIMIT + 1)
    );
    let err = Tree::from_canonical(&over_text).expect_err("1 MiB + 1 字段必须拒绝");
    assert_limit_error(&err, "1048577", "1048576");

    // 任一字段都受同一道上限约束（不只 text）：id 与 props 列各验一次。
    let huge_id = format!("{}\tText\t-\t0\tx\n", "a".repeat(FIELD_LIMIT + 1));
    let over_id = format!("format_version\t4\n{huge_id}");
    let err = Tree::from_canonical(&over_id).expect_err("超限 id 必须拒绝");
    assert_limit_error(&err, "第 1 列", "1048576");

    let huge_props = format!(
        "format_version\t4\na-0001\tText\t-\t0\t\t{}\n",
        "x".repeat(FIELD_LIMIT + 1)
    );
    let err = Tree::from_canonical(&huge_props).expect_err("超限 props 列必须拒绝");
    assert_limit_error(&err, "第 6 列", "1048576");
}

#[test]
fn test_total_bytes_limit() {
    assert_eq!(TOTAL_LIMIT, 64 * 1024 * 1024);
    assert_eq!(MAX_CANONICAL_BYTES, TOTAL_LIMIT);

    // 恰好 64 MiB 的合法 canonical：必须可读（边界不是"小于"）。
    let at_limit = canonical_of_exact_len(TOTAL_LIMIT);
    assert_eq!(at_limit.len(), TOTAL_LIMIT, "夹具必须恰好 64 MiB");
    let tree = Tree::from_canonical(&at_limit).expect("恰好 64 MiB 的合法文档必须可读");
    assert_eq!(tree.format_version, 4);
    assert_eq!(tree.nodes.len(), 64, "64 MiB / 单字段上限决定的行数");
    assert_eq!(tree.nodes[0].id, "a-0000");
    assert_eq!(tree.nodes[0].text.len(), FIELD_LIMIT, "首行用满 1 MiB 字段");
    assert_eq!(tree.nodes[1].text.len(), FIELD_LIMIT, "第二行同样用满");
    assert_eq!(
        tree.nodes.last().map(|n| n.text.len()),
        Some(1_047_471),
        "末行文本长度（凑满总字节的余数）"
    );
    drop(tree);
    drop(at_limit);

    // 64 MiB + 1：解析前就必须拒绝（detail 点名实际值与上限）。
    let over = canonical_of_exact_len(TOTAL_LIMIT + 1);
    assert_eq!(over.len(), TOTAL_LIMIT + 1);
    let err = Tree::from_canonical(&over).expect_err("64 MiB + 1 必须拒绝");
    assert_limit_error(&err, "67108865", "67108864");

    // 字节入口走同一道总字节上限（UTF-8 校验之前）。
    let err = Tree::from_canonical_bytes(over.as_bytes()).expect_err("字节入口同样必须拒绝");
    assert_limit_error(&err, "67108865", "67108864");
}

// ════════════════════════════════════════════════════════════════════════════
// 第三部分：合法大文档仍然可读（上界不得误伤语料）
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn test_legal_large_document_still_reads() {
    let Some(b1) = repo_sample("bench/b1-stress-book/book.mta") else {
        // 浅克隆没有语料：跳过（不假绿——其余语料无关断言仍然执行）。
        return;
    };
    let archive = MtaArchive::open(&b1).expect("b1 压力书容器必须能打开");
    let canonical = archive.canonical().expect("b1 必须带 content.canonical");
    assert_eq!(canonical.len(), 301_153, "b1 canonical 的字节数");
    assert!(
        canonical.len() < TOTAL_LIMIT,
        "合法语料必须远小于 64 MiB 上限"
    );

    let tree = Tree::from_canonical_bytes(canonical).expect("b1 的 canonical 必须仍然可读");
    assert_eq!(tree.format_version, 3, "b1 是 v3 文档");
    assert_eq!(tree.nodes.len(), 2_363, "b1 的节点数");
    assert_eq!(tree.nodes[0].id, "doc-0001", "首节点 id");
    assert!(
        tree.nodes.len() < NODE_LIMIT,
        "合法语料的节点数必须小于上限"
    );

    // roundtrip 内容相等（不是只比长度）：大但合法的文档不能被上限误伤。
    let roundtrip = Tree::from_canonical(&tree.to_canonical()).expect("b1 roundtrip 必须可读");
    assert_eq!(roundtrip, tree, "b1 往返必须逐字段相等");
    assert_eq!(
        roundtrip.nodes[0].id, "doc-0001",
        "往返后首节点 id 必须保持不变"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// 第四部分：容器批量读取（read_entries）——STORE zip 夹具
// ════════════════════════════════════════════════════════════════════════════

/// IEEE CRC-32（zip 用，测试侧独立实现，刻意不调引擎里的私有实现）。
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

/// 造一个合法 STORE zip（条目顺序 = 入参顺序；CRC 按真实数据计算）。
fn store_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut local = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let local_off = local.len() as u32;
        let name = name.as_bytes();
        let crc = crc32(data);
        // --- 本地文件头
        local.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        local.extend_from_slice(&20u16.to_le_bytes()); // version needed
        local.extend_from_slice(&0u16.to_le_bytes()); // flags
        local.extend_from_slice(&0u16.to_le_bytes()); // method = STORE
        local.extend_from_slice(&0u16.to_le_bytes()); // time
        local.extend_from_slice(&0u16.to_le_bytes()); // date
        local.extend_from_slice(&crc.to_le_bytes());
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(name.len() as u16).to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes()); // extralen
        local.extend_from_slice(name);
        local.extend_from_slice(data);
        // --- 中央目录条目
        central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&0u16.to_le_bytes()); // method = STORE
        central.extend_from_slice(&0u16.to_le_bytes()); // time
        central.extend_from_slice(&0u16.to_le_bytes()); // date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        central.extend_from_slice(&0u32.to_le_bytes()); // external attr
        central.extend_from_slice(&local_off.to_le_bytes());
        central.extend_from_slice(name);
    }
    let cd_off = local.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    let mut out = local;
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

#[test]
fn test_read_entries_matches_read_entry() {
    // ① 合成容器：逐条内容相等 + 顺序 = 中央目录顺序。
    let zip = store_zip(&[
        (MANIFEST_ENTRY, MANIFEST),
        (CANONICAL_ENTRY, CANONICAL),
        ("resources/figs/flow.png", b"\x89PNG fake payload"),
        ("meta/checksums.txt", b"sha256 deadbeef"),
    ]);
    let all = read_entries(&zip).expect("合法容器必须整批读出");
    assert_eq!(all.len(), 4, "夹具是 4 条目容器");
    assert_eq!(
        all.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        vec![
            MANIFEST_ENTRY,
            CANONICAL_ENTRY,
            "resources/figs/flow.png",
            "meta/checksums.txt"
        ],
        "顺序必须等于中央目录声明顺序"
    );
    for (name, data) in &all {
        assert_eq!(
            read_entry(&zip, name).as_deref(),
            Some(data.as_slice()),
            "条目 {name}：read_entries 的内容必须与 read_entry 逐字节相同"
        );
    }
    assert_eq!(
        all.iter()
            .find(|(n, _)| n == CANONICAL_ENTRY)
            .map(|(_, d)| d.as_slice()),
        Some(CANONICAL),
        "canonical 条目内容必须原样"
    );
    assert_eq!(
        all.iter()
            .find(|(n, _)| n == MANIFEST_ENTRY)
            .map(|(_, d)| d.as_slice()),
        Some(MANIFEST),
        "manifest 条目内容必须原样"
    );

    // 目录顺序与 MtaArchive::entries() 同一口径。
    let archive = MtaArchive::open(&zip).expect("合法容器必须能打开");
    assert_eq!(
        all.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        archive.entries()
    );

    // 缺条目：read_entry 给 None；read_entries 里没有这一项（不是"给空字节"）。
    assert_eq!(read_entry(&zip, "no-such-entry"), None);
    assert!(!all.iter().any(|(n, _)| n == "no-such-entry"));

    // ② 坏容器：目录都解析不出来 → 两个 API 同为 None（同一失败语义）。
    let truncated = &zip[..zip.len() / 2];
    assert_eq!(read_entry(truncated, MANIFEST_ENTRY), None);
    assert_eq!(read_entries(truncated), None);

    // ③ 单条目数据坏（STORE 条目 CRC 非 0 且不改口径 → 校验失败）：
    //    read_entry 的逐条目语义保持（好条目仍可读），read_entries 整批 None
    //    （"失败即 None，不返回部分结果"——批量入口的失败语义）。
    let mut bad = zip.clone();
    let manifest_payload_off = 30 + MANIFEST_ENTRY.len();
    bad[manifest_payload_off + MANIFEST.len() - 1] ^= 0xFF;
    assert_eq!(
        read_entry(&bad, MANIFEST_ENTRY),
        None,
        "坏 CRC 条目必须是 None"
    );
    assert_eq!(
        read_entry(&bad, CANONICAL_ENTRY).as_deref(),
        Some(CANONICAL),
        "逐条目语义：同一容器里没坏的条目仍可读"
    );
    assert_eq!(read_entries(&bad), None, "批量入口失败即 None");

    // ④ 真实语料：a10-minimal 的每个条目逐字节相等。
    if let Some(a10) = repo_sample("bench/a10-minimal/book.mta") {
        let all = read_entries(&a10).expect("a10 必须整批读出");
        let archive = MtaArchive::open(&a10).expect("a10 必须能打开");
        assert_eq!(
            all.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            archive.entries(),
            "a10 条目顺序必须与 entries() 一致"
        );
        for (name, data) in &all {
            assert_eq!(
                read_entry(&a10, name).as_deref(),
                Some(data.as_slice()),
                "a10 条目 {name} 的批量内容必须与逐条读取相同"
            );
        }
        assert_eq!(
            all.iter()
                .find(|(n, _)| n == CANONICAL_ENTRY)
                .map(|(_, d)| d.as_slice()),
            archive.canonical(),
            "a10 的 canonical 内容必须与 MtaArchive 相同"
        );
    }
}

#[test]
fn test_read_entries_parses_directory_once() {
    // 集成测试看不到 `container::directory` 的调用次数（它是私有函数），所以这里用
    // "N 次 read_entry（每次重解析一遍目录）的耗时" 与 "1 次 read_entries 的耗时"
    // 作可观察替身；同时用逐字节内容等式锁住"两条路径语义相同"。
    // 期望量级：1024 条目 × 每次 O(N) 目录扫描 → 逐条是批量的几十~几百倍。
    const N: usize = 1024;
    let names: Vec<String> = (0..N).map(|i| format!("meta/entry-{i:04}.txt")).collect();
    let payloads: Vec<Vec<u8>> = (0..N)
        .map(|i| format!("payload-{i}").into_bytes())
        .collect();
    let refs: Vec<(&str, &[u8])> = names
        .iter()
        .zip(payloads.iter())
        .map(|(n, p)| (n.as_str(), p.as_slice()))
        .collect();
    let zip = store_zip(&refs);

    // 反虚设：夹具必须真的能被整批读出（否则下面的计时没有信息量）。
    let probe = read_entries(&zip).expect("夹具容器必须可读");
    assert_eq!(probe.len(), N, "夹具必须是 {N} 条目容器");

    let batch_start = Instant::now();
    let batch = read_entries(&zip).expect("批量读取必须成功");
    let batch_time = batch_start.elapsed();

    let single_start = Instant::now();
    let mut singles: Vec<(String, Vec<u8>)> = Vec::with_capacity(batch.len());
    for (name, _) in &batch {
        let data = read_entry(&zip, name).expect("逐条读取必须成功");
        singles.push((name.clone(), data));
    }
    let single_time = single_start.elapsed();

    // 内容等式：批量结果与逐条结果逐字节相同（语义没有因优化而漂移）。
    assert_eq!(batch, singles, "批量读取与逐条读取必须逐字节相同");

    let nanos = batch_time.as_nanos().max(1);
    let ratio = single_time.as_nanos() / nanos;
    println!(
        "read_entries({N} 条目) = {batch_time:?}；{N} 次 read_entry = {single_time:?}；倍数 ×{ratio}"
    );
    // 一次性目录解析必须严格快于 N 次重解析（不是阈值断言，是两个实测值的比较）。
    assert!(
        batch_time < single_time,
        "一次性目录解析必须快于 N 次重解析：batch={batch_time:?} singles={single_time:?}"
    );
}
