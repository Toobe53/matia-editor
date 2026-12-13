// SPDX-License-Identifier: LicenseRef-Proprietary
//! **V-5 保存闭环（CLI 侧）**的端到端测试：`matia save <in.mta> [-o <out.mta>]`。
//!
//! # 判据（内容等式 + 稳定错误码，不是"跑过就算"）
//!
//! 1. [`test_cli_save_roundtrip_out_of_place`]：真二进制 `matia save -o` 往返——
//!    输出文件里 `content.canonical` / `manifest.json` / `resources/**` **逐字节相等**，
//!    且能用 core 的 `MtaArchive::open` + `Tree::from_canonical_bytes` 重新打开；
//! 2. [`test_cli_save_in_place_is_atomic_and_keeps_extras`]：省略 `-o` 原地保存——
//!    文件被整体替换（可读、canonical 相等、附属条目仍在），目录里**没有** `.tmp-` 残留；
//! 3. [`test_cli_save_creates_missing_output_dir`]：`-o` 指向不存在的子目录 → 自动建目录；
//! 4. [`test_cli_save_bad_input_exits_nonzero_with_mt_code`]：坏输入（垃圾字节 / 缺必需
//!    条目 / 路径不存在）→ **非零退出码 + MT-xxxx**，且不创建输出文件。
//!
//! 夹具用测试侧独立实现的 STORE zip 写入器（不调用 core 的编码器）：被 CLI 读进去的
//! 输入必须是"另一个实现写的容器"，保存结果再由 core 读取路径验证。

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use matia_core::container::{read_entries, MtaArchive, CANONICAL_ENTRY, MANIFEST_ENTRY};
use matia_core::doc::Tree;

// ════════════════════════════════════════════════════════════════════════════
// 夹具
// ════════════════════════════════════════════════════════════════════════════

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "matia-cli-save-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("建测试临时目录");
    dir
}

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

/// 独立 STORE zip 写入器（与 core 的编码器无关：输入容器必须来自"另一个实现"）。
fn store_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let name = name.as_bytes();
        let local_off = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // STORE
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // STORE
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&local_off.to_le_bytes());
        central.extend_from_slice(name);
    }
    let cd_off = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

const MANIFEST: &[u8] =
    b"{\"format_version\": 3, \"title\": \"cli-save\", \"features_required\": []}\n";
const CANONICAL: &[u8] = b"format_version\t3\ndoc-0001\tDocument\t-\t0\t\npar-0002\tParagraph\t0\t0\t\xe4\xbf\x9d\xe5\xad\x98\n";
const CONTENT_JSON: &[u8] = br#"{"type":"doc","children":[]}"#;
const RESOURCE: &[u8] = b"\x89PNG\r\n\x1a\nnot-a-real-png-but-passthrough";

fn fixture_bytes() -> Vec<u8> {
    store_zip(&[
        (MANIFEST_ENTRY, MANIFEST),
        (CANONICAL_ENTRY, CANONICAL),
        ("content.json", CONTENT_JSON),
        ("resources/figs/a.png", RESOURCE),
    ])
}

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_matia-cli"))
        .args(args)
        .output()
        .expect("matia-cli 必须能启动")
}

fn stderr_of(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn stdout_of(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn cleanup(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

// ════════════════════════════════════════════════════════════════════════════
// ① `-o` 往返
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn test_cli_save_roundtrip_out_of_place() {
    let dir = temp_dir("out-of-place");
    let input = dir.join("in.mta");
    let output = dir.join("out.mta");
    std::fs::write(&input, fixture_bytes()).expect("写输入容器");

    let out = cli(&[
        "save",
        input.to_str().expect("路径 UTF-8"),
        "-o",
        output.to_str().expect("路径 UTF-8"),
    ]);
    assert!(
        out.status.success(),
        "matia save 必须成功：stderr={}",
        stderr_of(&out)
    );
    // 报告格式：`已保存 <路径>（N 条 / M 字节）`。
    let text = stdout_of(&out);
    assert!(text.contains("已保存"), "stdout 必须报告已保存：{text}");
    assert!(
        text.contains("4 条"),
        "条目数必须是 4（manifest + canonical + content.json + resources）：{text}"
    );
    assert!(text.contains("字节"), "stdout 必须报告字节数：{text}");

    // 输出必须是**另一个能读的容器**：core 解码器是判据。
    let saved = std::fs::read(&output).expect("输出文件必须存在");
    let archive = MtaArchive::open(&saved).expect("保存结果必须能被 MtaArchive 打开");
    assert_eq!(
        archive.canonical(),
        Some(CANONICAL),
        "content.canonical 必须与输入逐字节相等"
    );
    assert_eq!(
        archive.manifest(),
        Some(MANIFEST),
        "manifest.json 必须与输入逐字节相等"
    );
    let tree = Tree::from_canonical_bytes(archive.canonical().expect("canonical"))
        .expect("保存结果必须能重新解析成语义树");
    assert_eq!(
        tree.to_canonical().as_bytes(),
        CANONICAL,
        "重新打开后的 canonical 必须与输入相等"
    );
    // 附属条目逐字节透传。
    let entries = read_entries(&saved).expect("保存结果必须能整批读出");
    let find = |name: &str| {
        entries
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| d.as_slice())
    };
    assert_eq!(find("content.json"), Some(CONTENT_JSON));
    assert_eq!(find("resources/figs/a.png"), Some(RESOURCE));
    assert_eq!(
        entries.len(),
        4,
        "条目数必须与输入相同（不丢 content.json/资源）"
    );
    cleanup(&dir);
}

// ════════════════════════════════════════════════════════════════════════════
// ② 原地保存（省略 -o）
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn test_cli_save_in_place_is_atomic_and_keeps_extras() {
    let dir = temp_dir("in-place");
    let path = dir.join("book.mta");
    let original = fixture_bytes();
    std::fs::write(&path, &original).expect("写输入容器");

    let out = cli(&["save", path.to_str().expect("路径 UTF-8")]);
    assert!(
        out.status.success(),
        "原地保存必须成功：stderr={}",
        stderr_of(&out)
    );
    let saved = std::fs::read(&path).expect("原地保存后文件必须还在");
    let archive = MtaArchive::open(&saved).expect("原地保存结果必须可读");
    assert_eq!(archive.canonical(), Some(CANONICAL));
    let entries = read_entries(&saved).expect("原地保存结果必须能整批读出");
    assert_eq!(entries.len(), 4);
    assert!(
        entries.iter().any(|(n, _)| n == "resources/figs/a.png"),
        "原地保存不得丢资源条目：{:?}",
        entries.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>()
    );
    // 原子替换：目录里只有目标文件，没有 `.tmp-` 残留。
    let names: Vec<String> = std::fs::read_dir(&dir)
        .expect("列目录")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        names,
        vec!["book.mta".to_string()],
        "原地保存后不得留临时文件：{names:?}"
    );
    // 内容变了但格式仍是合法容器：再保存一次仍然成功（幂等性）。
    let again = cli(&["save", path.to_str().expect("路径 UTF-8")]);
    assert!(
        again.status.success(),
        "二次原地保存必须成功：{}",
        stderr_of(&again)
    );
    cleanup(&dir);
}

// ════════════════════════════════════════════════════════════════════════════
// ③ `-o` 指向不存在的子目录 → 自动建目录
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn test_cli_save_creates_missing_output_dir() {
    let dir = temp_dir("mkdir");
    let input = dir.join("in.mta");
    std::fs::write(&input, fixture_bytes()).expect("写输入容器");
    let output = dir.join("nested").join("deeper").join("out.mta");

    let out = cli(&[
        "save",
        input.to_str().expect("路径 UTF-8"),
        "-o",
        output.to_str().expect("路径 UTF-8"),
    ]);
    assert!(
        out.status.success(),
        "输出目录不存在时必须自动创建：stderr={}",
        stderr_of(&out)
    );
    let saved = std::fs::read(&output).expect("输出文件必须存在");
    assert!(
        MtaArchive::open(&saved).is_ok(),
        "自动建目录后写出的文件必须可读"
    );
    cleanup(&dir);
}

// ════════════════════════════════════════════════════════════════════════════
// ④ 坏输入：非零退出 + MT 错误码 + 不产出输出文件
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn test_cli_save_bad_input_exits_nonzero_with_mt_code() {
    let dir = temp_dir("bad-input");

    // ④-1 不是 zip 的垃圾字节 → MT-1001。
    let garbage = dir.join("garbage.mta");
    std::fs::write(&garbage, b"this is definitely not a zip container").expect("写垃圾");
    let garbage_out = dir.join("garbage-out.mta");
    let out = cli(&[
        "save",
        garbage.to_str().expect("路径 UTF-8"),
        "-o",
        garbage_out.to_str().expect("路径 UTF-8"),
    ]);
    assert!(!out.status.success(), "坏输入必须非零退出");
    assert!(
        stderr_of(&out).contains("MT-1001"),
        "坏容器必须报 MT-1001：{}",
        stderr_of(&out)
    );
    assert!(!garbage_out.exists(), "失败时不得创建输出文件");

    // ④-2 容器结构合法但缺 content.canonical → MT-1004。
    let missing = dir.join("missing-canonical.mta");
    std::fs::write(&missing, store_zip(&[(MANIFEST_ENTRY, MANIFEST)])).expect("写缺条目容器");
    let missing_out = dir.join("missing-out.mta");
    let out = cli(&[
        "save",
        missing.to_str().expect("路径 UTF-8"),
        "-o",
        missing_out.to_str().expect("路径 UTF-8"),
    ]);
    assert!(!out.status.success(), "缺必需条目必须非零退出");
    assert!(
        stderr_of(&out).contains("MT-1004"),
        "缺必需条目必须报 MT-1004：{}",
        stderr_of(&out)
    );
    assert!(!missing_out.exists(), "失败时不得创建输出文件");

    // ④-3 输入路径不存在 → MT-1002（与既有 CLI 读失败口径一致）。
    let out = cli(&[
        "save",
        dir.join("no-such.mta").to_str().expect("路径 UTF-8"),
    ]);
    assert!(!out.status.success(), "输入不存在必须非零退出");
    assert!(
        stderr_of(&out).contains("MT-1002"),
        "读不到输入必须报 MT-1002：{}",
        stderr_of(&out)
    );
    cleanup(&dir);
}
