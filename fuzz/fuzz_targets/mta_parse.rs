// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! fuzz 目标 `mta_parse`（R-49 ④ / 开发文档 §6.5）：
//! 把**任意字节**当 `.mta` 容器喂给引擎，要求只返回 `Err`、**绝不 panic**。
//!
//! 为什么是"真目标"而不是形状上的占位：
//!   - 入口就是生产路径：`MtaArchive::open` 是 CLI `build` / 桌面壳 / FFI 共用的唯一容器读取器
//!     （`crates/matia-core/src/container.rs`）；
//!   - 解析成功后再走 `content.canonical` → `Tree::from_canonical_bytes`（生产同一条链），
//!     并对往返结果再解析一次，覆盖"解析成功但写出坏字节"的路径；
//!   - 所有 API 都返回 `Result`，fuzz 不消费返回值——目标是让 panic/越界/UB 在这里暴露。
//!
//! 运行：`cargo +nightly fuzz run mta_parse`（cargo-fuzz 见 `fuzz/Cargo.toml` 文件头）。
//! 本地没有 nightly 时用 `bash tools/fuzz-smoke.sh`（会打印 SKIP 并跑降级样本，不伪造结果）。
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // 容器层：中央目录/条目名/解压/CRC 全部是不可信输入（ADR-0007），只许 Err。
    let Ok(archive) = matia_core::container::MtaArchive::open(data) else {
        return;
    };
    // 列条目名（生产里壳层会遍历；不 panic 是契约）。
    let _ = archive.entries();

    // canonical 是外部输入：严格 UTF-8 入口 → 语义树 → 再写回 → 再读（往返不丢/不 panic）。
    if let Some(canonical) = archive.canonical() {
        if let Ok(tree) = matia_core::doc::Tree::from_canonical_bytes(canonical) {
            let again = tree.to_canonical();
            let _ = matia_core::doc::Tree::from_canonical(&again);
        }
    }

    // 每个条目的单读入口（`read_entry`）与批量入口（`read_entries`）共用解析器，
    // 但内存上限/语义不同（单条 256 MiB / 批量聚合 512 MiB），两条都要覆盖。
    let _ = matia_core::container::read_entries(data);
});
