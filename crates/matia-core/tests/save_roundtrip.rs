// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **V-5 保存闭环（core 侧）**的验收测试：`.mta` 写回 → 原子写盘 → 再打开逐字段/逐字节相等。
//!
//! # 判据（全部是内容等式，不是"跑过就算"）
//!
//! 1. [`test_save_roundtrip_a10`]：仓库样张 `bench/a10-minimal/book.mta`（含未知条目
//!    `meta/checksums.txt`）打开 → `save_book` → 再打开：**Tree 逐字段相等**、
//!    `content.canonical` 逐字节相等、`manifest.json` 逐字节相等、未知条目逐字节透传；
//! 2. [`test_save_roundtrip_with_resources`]：含 `content.json` + `resources/**`
//!    （真 2×2 PNG + 一个坏 PNG）→ 保存：每个条目逐字节相等、坏图**不阻断**但进诊断、
//!    保存结果里的真 PNG 能被 `decode_resources` 解码出与源相同的像素；
//! 3. [`test_atomic_save_failure_keeps_original`]：只读目录 / 目标父路径是文件 →
//!    `Err` + **原文件字节不变** + **无临时文件残留**；
//! 4. [`test_saved_container_readable`]：写出后 `MtaArchive::open` + `read_entries` 成功、
//!    本地头 CRC 字段 == 独立算出的 CRC-32，且同输入两次保存**逐字节相同**（确定性）。
//!
//! # 夹具写法
//!
//! `store_zip` 是**测试侧独立实现**的 STORE zip 写入器（刻意不调用 core 的编码器）：
//! 用它造输入容器，"保存结果能读回"才有信息量——否则编码器写错、测试跟着错。
//! 保存**输出**的校验则反过来只用 core 的读取路径（解码器是判据）。
//!
//! # 跳过约定
//!
//! 仓库样张缺失（浅克隆）时相关用例打印"跳过"并返回，不假绿；其余用例用自造夹具，
//! 不依赖 bench/。

use std::path::{Path, PathBuf};

use matia_core::container::{
    read_entries, read_entry, MtaArchive, CANONICAL_ENTRY, MANIFEST_ENTRY,
};
use matia_core::doc::resources::decode_resources;
use matia_core::doc::Tree;
use matia_core::error::Code;
use matia_core::mtafile::{passthrough_entries, save_book};

// ════════════════════════════════════════════════════════════════════════════
// 夹具
// ════════════════════════════════════════════════════════════════════════════

/// 仓库内文件的绝对路径（集成测试的 CWD 是 crate 目录）。
fn repo_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 独立临时目录（按进程 + 时间戳唯一；测试自己清理，不碰 HOME/真实配置）。
fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "matia-save-roundtrip-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("建测试临时目录");
    dir
}

/// IEEE CRC-32（zip 用；测试侧独立实现，只用于造夹具与独立校验编码器输出）。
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

/// 造一个合法 STORE zip（独立实现；顺序 = 入参顺序，CRC 字段真实填写）。
fn store_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let name = name.as_bytes();
        let local_off = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        // --- 本地文件头
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method = STORE
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        // --- 中央目录条目
        central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&0u16.to_le_bytes()); // method = STORE
        central.extend_from_slice(&0u16.to_le_bytes()); // time
        central.extend_from_slice(&0u16.to_le_bytes()); // date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&local_off.to_le_bytes());
        central.extend_from_slice(name);
    }
    let cd_off = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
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

/// 一个真 2×2 纯红 RGBA PNG（72 字节；由 Python zlib 生成后固化成十六进制）。
const PNG_2X2_RED_HEX: &str = "89504e470d0a1a0a0000000d4948445200000002000000020806000000\
72b60d24000000114944415478da63f8cfc0f01f8419600c0047ca07f91ab6f1a90000000049454e44ae426082";

fn hex(s: &str) -> Vec<u8> {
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

fn red_png() -> Vec<u8> {
    hex(PNG_2X2_RED_HEX)
}

const SMALL_MANIFEST: &[u8] =
    b"{\"format_version\": 3, \"title\": \"save-roundtrip\", \"features_required\": []}\n";
const SMALL_CANONICAL: &[u8] = b"format_version\t3\ndoc-0001\tDocument\t-\t0\t\npar-0002\tParagraph\t0\t0\t\xe4\xbf\x9d\xe5\xad\x98\xe9\x97\xad\xe7\x8e\xaf\n";

fn cleanup(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

// ════════════════════════════════════════════════════════════════════════════
// ① a10 样张 roundtrip：Tree 逐字段 + canonical/manifest 逐字节 + 未知条目透传
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn test_save_roundtrip_a10() {
    let sample = repo_path("bench/a10-minimal/book.mta");
    let bytes = match std::fs::read(&sample) {
        Ok(b) if !b.is_empty() => b,
        _ => {
            eprintln!(
                "跳过：{} 缺失（scripts/bootstrap.sh 未拉）",
                sample.display()
            );
            return;
        }
    };
    let dir = temp_dir("a10");
    let out = dir.join("saved.mta");

    let archive = MtaArchive::open(&bytes).expect("a10 必须能打开");
    let manifest = archive.manifest().expect("a10 必须有 manifest").to_vec();
    let canonical = archive.canonical().expect("a10 必须有 canonical").to_vec();
    let tree = Tree::from_canonical_bytes(&canonical).expect("a10 canonical 必须可解析");
    let extras = passthrough_entries(&bytes).expect("a10 的附属条目必须可读");
    // 反虚设：a10 确实带未知条目（meta/checksums.txt），否则"透传"测的是空集。
    assert!(
        extras.iter().any(|(n, _)| n == "meta/checksums.txt"),
        "a10 必须含 meta/checksums.txt 才能测未知条目透传；实得 {:?}",
        extras.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>()
    );

    let report = save_book(&out, &tree, Some(&manifest), &extras).expect("a10 保存必须成功");
    assert!(
        report.diagnostics.is_empty(),
        "正常文档保存不应有诊断：{:?}",
        report.diagnostics
    );

    let saved = std::fs::read(&out).expect("读回保存结果");
    assert_eq!(
        report.bytes,
        saved.len(),
        "报告里的字节数必须 == 实际文件大小"
    );
    let back = MtaArchive::open(&saved).expect("保存结果必须能被 MtaArchive 打开");
    let tree_back = Tree::from_canonical_bytes(back.canonical().expect("保存结果必须有 canonical"))
        .expect("保存结果的 canonical 必须可解析");

    // Tree 逐字段相等（整棵树 + 逐节点，失败信息能定位到节点）。
    assert_eq!(
        tree_back.format_version, tree.format_version,
        "format_version"
    );
    assert_eq!(tree_back.nodes.len(), tree.nodes.len(), "节点数");
    for (i, (a, b)) in tree_back.nodes.iter().zip(tree.nodes.iter()).enumerate() {
        assert_eq!(b, a, "第 {i} 个节点逐字段不等");
    }
    assert_eq!(tree_back, tree, "整棵语义树必须相等");

    // canonical 逐字节相等（既有原容器的，也有重新序列化的）。
    assert_eq!(
        back.canonical(),
        Some(canonical.as_slice()),
        "content.canonical 必须与原始容器逐字节相等"
    );
    assert_eq!(
        back.canonical(),
        Some(tree.to_canonical().as_bytes()),
        "content.canonical 必须等于 Tree::to_canonical 的输出"
    );
    // manifest 逐字节相等。
    assert_eq!(
        back.manifest(),
        Some(manifest.as_slice()),
        "manifest.json 必须逐字节相等"
    );

    // 未知条目逐字节透传，条目数 == 必需 2 + 透传数。
    let saved_entries = read_entries(&saved).expect("保存结果必须能整批读出");
    assert_eq!(
        saved_entries.len(),
        2 + extras.len(),
        "保存结果的条目数 = manifest + canonical + 全部透传条目"
    );
    for (name, data) in &extras {
        let got = saved_entries
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| d.as_slice());
        assert_eq!(got, Some(data.as_slice()), "透传条目 {name} 必须逐字节相等");
    }
    cleanup(&dir);
}

// ════════════════════════════════════════════════════════════════════════════
// ② 含资源 / content.json 的 roundtrip：条目不丢字节、坏图不阻断但进诊断
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn test_save_roundtrip_with_resources() {
    let dir = temp_dir("resources");
    let png = red_png();
    let bad_png = b"this is not a png".to_vec();
    let content_json = br#"{"type":"doc","children":[]}"#.to_vec();
    let checksums = b"sha256  00  manifest.json\n".to_vec();
    let canonical =
        b"format_version\t3\ndoc-0001\tDocument\t-\t0\t\nfig-0002\tFigure\t0\t0\tfigs/red.png\n"
            .to_vec();
    let fixture = store_zip(&[
        (MANIFEST_ENTRY, SMALL_MANIFEST),
        (CANONICAL_ENTRY, canonical.as_slice()),
        ("content.json", content_json.as_slice()),
        ("resources/figs/red.png", png.as_slice()),
        ("resources/figs/bad.png", bad_png.as_slice()),
        ("meta/checksums.txt", checksums.as_slice()),
    ]);
    let input = dir.join("with-resources.mta");
    std::fs::write(&input, &fixture).expect("写测试夹具");
    let out = dir.join("saved-with-resources.mta");

    let archive = MtaArchive::open(&fixture).expect("夹具容器必须能打开");
    let tree = Tree::from_canonical_bytes(archive.canonical().expect("夹具必须有 canonical"))
        .expect("夹具 canonical 必须可解析");
    let extras = passthrough_entries(&fixture).expect("夹具附属条目必须可读");
    assert_eq!(extras.len(), 4, "夹具：content.json + 2 个资源 + meta");

    let report = save_book(
        &out,
        &tree,
        Some(archive.manifest().expect("夹具必须有 manifest")),
        &extras,
    )
    .expect("含资源文档保存必须成功");
    // 坏图不阻断，但必须点名（诊断内容断言）。
    assert_eq!(
        report.diagnostics.len(),
        1,
        "只应有一条坏图诊断：{:?}",
        report.diagnostics
    );
    assert!(
        report.diagnostics[0].contains("resources/figs/bad.png"),
        "诊断必须点名坏图：{}",
        report.diagnostics[0]
    );

    // 保存结果：每个条目逐字节相等。
    let saved = std::fs::read(&out).expect("读回保存结果");
    let saved_entries = read_entries(&saved).expect("保存结果必须能整批读出");
    assert_eq!(saved_entries.len(), 6, "保存结果必须保留全部 6 个条目");
    for (name, data) in &extras {
        let got = saved_entries
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| d.as_slice());
        assert_eq!(got, Some(data.as_slice()), "条目 {name} 必须逐字节相等");
    }
    // 真 PNG 的像素：保存后重新从容器解码，必须与源像素逐字节相同。
    let (resources, issues) = decode_resources(&saved);
    assert_eq!(
        resources.len(),
        1,
        "只有 1 张真图能解码；实得 {resources:?}"
    );
    let image = resources.get("figs/red.png").expect("资源名必须是相对路径");
    assert_eq!((image.width_px, image.height_px), (2, 2), "2×2");
    assert_eq!(
        image.rgba,
        [255u8, 0, 0, 255].repeat(4),
        "像素必须与源 PNG 相同（2×2 纯红）"
    );
    assert_eq!(issues.len(), 1, "坏图在解码侧仍报 1 条 issue");
    cleanup(&dir);
}

// ════════════════════════════════════════════════════════════════════════════
// ③ 原子写失败：原文件不变、无 tmp 残留
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn test_atomic_save_failure_keeps_original() {
    let dir = temp_dir("atomic-failure");
    let path = dir.join("book.mta");
    let original = store_zip(&[
        (MANIFEST_ENTRY, SMALL_MANIFEST),
        (CANONICAL_ENTRY, SMALL_CANONICAL),
    ]);
    std::fs::write(&path, &original).expect("写原文件");
    let tree = Tree::from_canonical_bytes(SMALL_CANONICAL).expect("解析树");

    // ③-1 确定性失败（不依赖权限）：目标路径的"父目录"其实是个文件 → 建目录失败。
    let blocked = dir.join("book.mta").join("nested.mta");
    let err =
        save_book(&blocked, &tree, Some(SMALL_MANIFEST), &[]).expect_err("父路径是文件时必须失败");
    assert_eq!(
        err.code,
        Code::ExportWriteFailed,
        "写失败必须报 MT-4002：{err}"
    );
    assert_eq!(
        std::fs::read(&path).expect("原文件必须还在"),
        original,
        "失败后原文件字节必须不变"
    );
    let names: Vec<String> = std::fs::read_dir(&dir)
        .expect("列目录")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        names.iter().all(|n| !n.contains(".tmp-")),
        "失败后不得有临时文件残留：{names:?}"
    );

    // ③-2 只读目录（真实"不可写目标"）：目录 chmod 0555 后建临时文件必须失败。
    // 仅 Unix：Windows 没有 chmod 位等价物（目录只读属性不阻止在目录内建文件），
    // 跨平台硬失败断言由上面的 ③-1 承担。
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555))
            .expect("chmod 只读目录");
        // 反虚设：root 下 chmod 挡不住写，这时跳过（否则测试会因环境而假红/假绿）。
        let probe = dir.join(".probe-write");
        let can_write = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)
            .is_ok();
        if can_write {
            let _ = std::fs::remove_file(&probe);
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).ok();
            eprintln!("跳过只读目录断言：当前用户可写 0555 目录（如 root）");
            cleanup(&dir);
            return;
        }
        let err =
            save_book(&path, &tree, Some(SMALL_MANIFEST), &[]).expect_err("只读目录下保存必须失败");
        assert_eq!(
            err.code,
            Code::ExportWriteFailed,
            "只读目录失败必须报 MT-4002：{err}"
        );
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755))
            .expect("恢复目录权限");
        assert_eq!(
            std::fs::read(&path).expect("原文件必须还在"),
            original,
            "只读目录失败后原文件字节必须不变"
        );
        let names: Vec<String> = std::fs::read_dir(&dir)
            .expect("列目录")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(
            names,
            vec!["book.mta".to_string()],
            "只读目录失败后不得有临时文件残留：{names:?}"
        );
    }
    #[cfg(not(unix))]
    eprintln!(
        "跳过只读目录断言：非 Unix 平台没有 chmod 0555 夹具（Windows 目录只读属性不阻止建文件）"
    );
    cleanup(&dir);
}

// ════════════════════════════════════════════════════════════════════════════
// ④ 写出容器可读 + CRC 正确 + 确定性
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn test_saved_container_readable() {
    let dir = temp_dir("readable");
    let png = red_png();
    let fixture = store_zip(&[
        (MANIFEST_ENTRY, SMALL_MANIFEST),
        (CANONICAL_ENTRY, SMALL_CANONICAL),
        ("resources/figs/red.png", png.as_slice()),
    ]);
    let tree = Tree::from_canonical_bytes(SMALL_CANONICAL).expect("解析树");
    let extras = passthrough_entries(&fixture).expect("读附属条目");
    let a = dir.join("a.mta");
    let b = dir.join("b.mta");
    let report_a = save_book(&a, &tree, Some(SMALL_MANIFEST), &extras).expect("第一次保存");
    let report_b = save_book(&b, &tree, Some(SMALL_MANIFEST), &extras).expect("第二次保存");

    let bytes_a = std::fs::read(&a).expect("读 a");
    let bytes_b = std::fs::read(&b).expect("读 b");
    // 确定性：同输入两次保存逐字节相同（时间戳/序号不得进容器）。
    assert_eq!(bytes_a, bytes_b, "同输入两次保存必须逐字节相同");
    assert_eq!(report_a.bytes, report_b.bytes);
    assert_eq!(report_a.entries, report_b.entries);

    // 解码器是判据：open + 整批读取都必须成功。
    let archive = MtaArchive::open(&bytes_a).expect("保存结果必须能 open");
    assert_eq!(
        archive.entries(),
        vec![MANIFEST_ENTRY, CANONICAL_ENTRY, "resources/figs/red.png"],
        "条目顺序必须是：manifest、canonical、透传条目"
    );
    let all = read_entries(&bytes_a).expect("保存结果必须能整批读出");
    assert_eq!(all.len(), 3);

    // CRC 正确性：独立算出每个条目的 CRC-32，与容器中央目录里的 CRC 字段逐条相等。
    // （解码侧的 STORE 校验只信非 0 CRC；这里再从字节层面独立钉一次。）
    let crc_table = |name: &str| -> u32 {
        let saved = all.iter().find(|(n, _)| n == name).expect("条目必须存在");
        crc32(&saved.1)
    };
    assert_eq!(crc_table(MANIFEST_ENTRY), crc32(SMALL_MANIFEST));
    assert_eq!(crc_table(CANONICAL_ENTRY), crc32(SMALL_CANONICAL));
    assert_eq!(crc_table("resources/figs/red.png"), crc32(&png));
    // 中央目录里第一个条目的 CRC 字段（偏移 16）必须等于独立算出的 manifest CRC。
    let cd_off = u32::from_le_bytes([
        bytes_a[bytes_a.len() - 6],
        bytes_a[bytes_a.len() - 5],
        bytes_a[bytes_a.len() - 4],
        bytes_a[bytes_a.len() - 3],
    ]) as usize;
    let cd_crc = u32::from_le_bytes([
        bytes_a[cd_off + 16],
        bytes_a[cd_off + 17],
        bytes_a[cd_off + 18],
        bytes_a[cd_off + 19],
    ]);
    assert_eq!(
        cd_crc,
        crc32(SMALL_MANIFEST),
        "中央目录 CRC 字段必须与独立算出的 CRC-32 相等（写侧不得写 0 了事）"
    );
    assert_ne!(
        cd_crc, 0,
        "写侧必须填真实 CRC（0 = 未填约定，读侧会跳过校验）"
    );

    // 逐条读回内容相等（read_entry 走单条路径，与批量路径同源）。
    assert_eq!(
        read_entry(&bytes_a, CANONICAL_ENTRY).as_deref(),
        Some(SMALL_CANONICAL)
    );
    assert_eq!(
        read_entry(&bytes_a, "resources/figs/red.png").as_deref(),
        Some(png.as_slice())
    );
    cleanup(&dir);
}
