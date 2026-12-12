// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `.mta` 容器层（`matia_core::container`）的验收测试 —— 引擎请求 **R-01**。
//!
//! 覆盖四件事（对应 `docs/dev/engine-requests.md` R-01 的"要什么签名"与"卡在哪"）：
//!
//! 1. **STORE + DEFLATE 都能读**：`docs/mta-spec.md` §1 说"推荐 DEFLATE"，
//!    而 CLI 今天报"只支持 STORE"（TD 缺陷）。DEFLATE 夹具由 Python `zipfile`
//!    生成（真压缩器，不是我自己的编码器），本文件只做 base64 → 字节；
//! 2. **错误码精确**：结构坏 = `MT-1001`，缺必需条目 = `MT-1004`；
//! 3. **500 条随机字节序列不 panic**：畸形输入一律 `Err`/`None`（开发规范 §3）；
//! 4. **每一个截断前缀不 panic**：从 0 字节到整包，逐字节切一遍。
//!
//! 反虚设守卫（每条 fuzz 测试都带）：同一套探针在**合法容器**上必须返回 `Ok`
//! —— 否则"全都不 panic"可能只是因为探针根本不工作。

use matia_core::container::{read_entry, MtaArchive, CANONICAL_ENTRY, MANIFEST_ENTRY};
use matia_core::doc::Tree;
use matia_core::error::Code;

// ---------------------------------------------------------------- 夹具

/// base64（标准字母表）→ 字节。测试专用，不引依赖。
fn b64(s: &str) -> Vec<u8> {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut idx = [0xFFu8; 256];
    let mut i = 0;
    while i < 64 {
        idx[TBL[i] as usize] = i as u8;
        i += 1;
    }
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut nbits = 0u32;
    for &b in s.as_bytes() {
        let v = idx[b as usize];
        if v == 0xFF {
            continue; // 换行、'='、空白一律跳过
        }
        acc = (acc << 6) | u32::from(v);
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
        }
    }
    out
}

/// 造一个 STORE zip（任意条目数）。CRC 字段写 0（容器层不校验 CRC，见模块文档）。
fn store_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let name = name.as_bytes();
        let local_off = out.len() as u32;
        // --- 本地文件头
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes()); // version
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method = STORE
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&0u32.to_le_bytes()); // crc
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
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
        central.extend_from_slice(&0u32.to_le_bytes()); // crc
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
    let cd_off = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // cd disk
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out
}

/// 数一下 zip 里全部条目（本地文件头数 = 探针用，避免"探针扫错了对象"）。
fn count_local_headers(zip: &[u8]) -> usize {
    zip.windows(4)
        .filter(|w| *w == [0x50, 0x4b, 0x03, 0x04])
        .count()
}

/// 把 zip 里第一条记录（本地头 + 中央目录条目）的压缩方法字段改掉。
///
/// 用来造"不支持的压缩方法"：结构合法、但 method 是 bzip2（12）。
fn with_method(mut zip: Vec<u8>, method: u16) -> Vec<u8> {
    let eocd = zip.len() - 22;
    let cd_off = u32::from_le_bytes([
        zip[eocd + 16],
        zip[eocd + 17],
        zip[eocd + 18],
        zip[eocd + 19],
    ]) as usize;
    zip[10..12].copy_from_slice(&method.to_le_bytes()); // 本地头 off+10
    zip[cd_off + 10..cd_off + 12].copy_from_slice(&method.to_le_bytes()); // 中央目录 off+10
    zip
}

// --- DEFLATE 夹具：Python `zipfile`（ZIP_DEFLATED）真实产物，base64 内联。
//
// 生成命令（可复现；改夹具必须重跑它，别手改字节）：
// ```text
// python3 - <<'PY'
// import io, zipfile, base64
// canon = zipfile.ZipFile('bench/a10-minimal/book.mta').read('content.canonical').decode()[:300]
// M = '{"format_version": 3, "title": "DEFLATE 样张", "features_required": []}\n'
// def build(entries, deflate):
//     b = io.BytesIO()
//     with zipfile.ZipFile(b, 'w') as z:
//         for name, data in entries:
//             zi = zipfile.ZipInfo(name, date_time=(2026, 12, 12, 0, 0, 0))
//             zi.compress_type = zipfile.ZIP_DEFLATED if name in deflate else zipfile.ZIP_STORED
//             z.writestr(zi, data)
//     print(base64.b64encode(b.getvalue()).decode())
// build([('manifest.json', M), ('content.canonical', canon)], {'manifest.json', 'content.canonical'})
// PY
// ```
const MTA_DEFLATE_B64: &str = concat!(
    "UEsDBBQAAAAIAAAAjF1XRIN+SQAAAEoAAAANAAAAbWFuaWZlc3QuanNvbqtWSssvyk0siS9LLSrO",
    "zM9TslIw1lFQKsksyUkFspVcXN18HENcFZ4t2P50zwIloFRaamJJaVFqcXxRamFpZlFqClBZdGwt",
    "FwBQSwMEFAAAAAgAAACMXUKodCwCAgAArgIAABEAAABjb250ZW50LmNhbm9uaWNhbGWRTXLaQBCF",
    "1+IuriJxjpBFlrlBSmUT2wuDizhZT8AGgcGSKxB+zY9tfoxBUmwFC0lYh2F6ZrTiCumJKlkk25nX",
    "r7/3+mMme6yefviSyn46yqSV3cR+Zm8nmUy+Ut5m9j4fp9Knyo6SVBKH8vG18i6l7h+lD/AlqfD5",
    "nLqEPww2hEBxzeo2b5+JsMf9BSOTxImalTO7yns1qx5k1ZPD31OsO8cRYU6F6eE4dWe8e0GDgJsE",
    "qnWoOsKx+H3I6g5+gVZgPQMWY3SOGmZ009wGbVh/E8UZ6M2oqLPGIGoZ7HIkwivWNyRPbsUay21Q",
    "iZGABKxpgTGmq/5/4hkfmmC20RxlG5Jj2hX156xcFmGLT6obUgHdov6I+j470+PBDamiHgMKZ8on",
    "NnW9v5Hl0tWS16as9xUXyTashZgSNAQzD4UW0yQhlKzYNiIGux6yWxLNKtJz8AwLAzH+VPfmn+rg",
    "XON+i3ccMSlJWrSNM3ZeIK/zmg/dKfdc6pYlyTjHel0+r4H9nfqXcOeAZoP9wh6HrFviYx8CIsIi",
    "6qPrG9RHuVu60jC4ROo8ci8EawVeTZYTb7F/YJNxWHxEABRjh8Jy2FMdV7PGCFwXI8NNnroXYvkE",
    "d31sA83puoANcF+nblX8fBbhGq+Jp4zxYpiYhN8v+UOfVYrUJ8izDfrSGY/ldfCyvwBQSwECFAMU",
    "AAAACAAAAIxdV0SDfkkAAABKAAAADQAAAAAAAAAAAAAAgAEAAAAAbWFuaWZlc3QuanNvblBLAQIU",
    "AxQAAAAIAAAAjF1CqHQsAgIAAK4CAAARAAAAAAAAAAAAAACAAXQAAABjb250ZW50LmNhbm9uaWNh",
    "bFBLBQYAAAAAAgACAHoAAAClAgAAAAA=",
);

/// 混合容器：`manifest.json` 是 STORE，`content.canonical` 是 DEFLATE。
const MTA_MIXED_B64: &str = concat!(
    "UEsDBBQAAAAAAAAAjF1XRIN+SgAAAEoAAAANAAAAbWFuaWZlc3QuanNvbnsiZm9ybWF0X3ZlcnNp",
    "b24iOiAzLCAidGl0bGUiOiAiREVGTEFURSDmoLflvKAiLCAiZmVhdHVyZXNfcmVxdWlyZWQiOiBb",
    "XX0KUEsDBBQAAAAIAAAAjF1CqHQsAgIAAK4CAAARAAAAY29udGVudC5jYW5vbmljYWxlkU1y2kAQ",
    "hdfiLq4icY6QRZa5QUplE9sLg4s4WU/ABoHBkisQfs2PbX6MQVJsBQtJWIdhema04grpiSpZJNuZ",
    "16+/9/pjJnusnn74ksp+Osqkld3EfmZvJ5lMvlLeZvY+H6fSp8qOklQSh/LxtfIupe4fpQ/wJanw",
    "+Zy6hD8MNoRAcc3qNm+fibDH/QUjk8SJmpUzu8p7NaseZNWTw99TrDvHEWFOhenhOHVnvHtBg4Cb",
    "BKp1qDrCsfh9yOoOfoFWYD0DFmN0jhpmdNPcBm1YfxPFGejNqKizxiBqGexyJMIr1jckT27FGstt",
    "UImRgASsaYExpqv+f+IZH5pgttEcZRuSY9oV9eesXBZhi0+qG1IB3aL+iPo+O9PjwQ2poh4DCmfK",
    "JzZ1vb+R5dLVktemrPcVF8k2rIWYEjQEMw+FFtMkIZSs2DYiBrseslsSzSrSc/AMCwMx/lT35p/q",
    "4Fzjfot3HDEpSVq0jTN2XiCv85oP3Sn3XOqWJck4x3pdPq+B/Z36l3DngGaD/cIeh6xb4mMfAiLC",
    "Iuqj6xvUR7lbutIwuETqPHIvBGsFXk2WE2+xf2CTcVh8RAAUY4fCcthTHVezxghcFyPDTZ66F2L5",
    "BHd9bAPN6bqADXBfp25V/HwW4RqviaeM8WKYmITfL/lDn1WK1CfIsw360hmP5XXwsr8AUEsBAhQD",
    "FAAAAAAAAACMXVdEg35KAAAASgAAAA0AAAAAAAAAAAAAAIABAAAAAG1hbmlmZXN0Lmpzb25QSwEC",
    "FAMUAAAACAAAAIxdQqh0LAICAACuAgAAEQAAAAAAAAAAAAAAgAF1AAAAY29udGVudC5jYW5vbmlj",
    "YWxQSwUGAAAAAAIAAgB6AAAApgIAAAAA",
);

/// 极小 DEFLATE 条目（`{}\n`）→ 固定 Huffman 路径。
const MTA_TINY_B64: &str = concat!(
    "UEsDBBQAAAAIAAAAjF0GsKHdBQAAAAMAAAANAAAAbWFuaWZlc3QuanNvbquu5QIAUEsBAhQDFAAA",
    "AAgAAACMXQawod0FAAAAAwAAAA0AAAAAAAAAAAAAAIABAAAAAG1hbmlmZXN0Lmpzb25QSwUGAAAA",
    "AAEAAQA7AAAAMAAAAAAA",
);

/// 高重复内容（`"排版引擎" × 1024`，12 288 B）→ 长匹配 / 长距离的 DEFLATE 路径。
const MTA_REPEAT_B64: &str = concat!(
    "UEsDBBQAAAAIAAAAjF0dmERgOAAAAAAwAAARAAAAY29udGVudC5jYW5vbmljYWztxrEVABAQBbD1",
    "aa7g2cY6vjWsoUiqpMbt7eyVWXF3d3d3d3d3d3d3d3d3d3d3d3d3d3d39y//AFBLAQIUAxQAAAAI",
    "AAAAjF0dmERgOAAAAAAwAAARAAAAAAAAAAAAAACAAQAAAABjb250ZW50LmNhbm9uaWNhbFBLBQYA",
    "AAAAAQABAD8AAABnAAAAAAA=",
);

/// DEFLATE/混装夹具里 manifest 的**原始字节**（压缩前）。放在顶层是为了让测试里的
/// 断言能写成"逐字节相等"而不在函数体里放未配对的 `{`（断言强度门按键配对切函数体）。
const DEFLATE_MANIFEST: &str =
    "{\"format_version\": 3, \"title\": \"DEFLATE 样张\", \"features_required\": []}\n";
const MANIFEST: &str =
    "{\"format_version\": 3, \"title\": \"容器测试\", \"features_required\": []}\n";
const CANONICAL: &str =
    "format_version\t3\ndoc-0001\tDocument\t-\t0\t\nh-0002\tHeading\t0\t0\t第一章\n";

/// 仓库里的真实样本（浅克隆可能没有 → 相关断言跳过）。
fn repo_sample(rel: &str) -> Option<Vec<u8>> {
    let p = format!("{}/../../{rel}", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(p).ok()?;
    if bytes.is_empty() {
        None
    } else {
        Some(bytes)
    }
}

// ---------------------------------------------------------------- STORE

#[test]
fn test_store_container_reads_required_entries() {
    let zip = store_zip(&[
        (MANIFEST_ENTRY, MANIFEST.as_bytes()),
        (CANONICAL_ENTRY, CANONICAL.as_bytes()),
    ]);
    assert_eq!(count_local_headers(&zip), 2, "夹具本身得是 2 条目 zip");

    let ar = MtaArchive::open(&zip).expect("合法 STORE 容器必须能打开");
    assert_eq!(ar.manifest(), Some(MANIFEST.as_bytes()));
    assert_eq!(ar.canonical(), Some(CANONICAL.as_bytes()));
    assert_eq!(ar.content_json(), None, "没有 content.json 时必须是 None");
    assert_eq!(
        ar.entries(),
        vec![MANIFEST_ENTRY, CANONICAL_ENTRY],
        "entries() 必须是中央目录顺序"
    );
    // 自由函数与归档走同一个解析器：结果逐字节相同
    assert_eq!(
        read_entry(&zip, CANONICAL_ENTRY).as_deref(),
        ar.canonical(),
        "read_entry 与 MtaArchive 必须给出同一份字节"
    );
    assert_eq!(read_entry(&zip, "nope.json"), None);
}

#[test]
fn test_store_container_with_optional_content_json() {
    let zip = store_zip(&[
        (MANIFEST_ENTRY, MANIFEST.as_bytes()),
        (CANONICAL_ENTRY, CANONICAL.as_bytes()),
        ("content.json", b"{\"root\":{}}"),
        ("meta/checksums.txt", b"sha256  x"),
    ]);
    let ar = MtaArchive::open(&zip).expect("带 4 个条目的容器必须能打开");
    assert_eq!(ar.content_json(), Some(&b"{\"root\":{}}"[..]));
    assert_eq!(
        ar.entries(),
        vec![
            MANIFEST_ENTRY,
            CANONICAL_ENTRY,
            "content.json",
            "meta/checksums.txt"
        ]
    );
    assert_eq!(
        read_entry(&zip, "meta/checksums.txt").as_deref(),
        Some(&b"sha256  x"[..])
    );
}

// ---------------------------------------------------------------- DEFLATE

#[test]
fn test_deflate_container_matches_repo_canonical_prefix() {
    let zip = b64(MTA_DEFLATE_B64);
    let ar = MtaArchive::open(&zip).expect("DEFLATE 容器必须能打开（R-01 的核心需求）");
    assert_eq!(
        ar.manifest(),
        Some(DEFLATE_MANIFEST.as_bytes()),
        "DEFLATE 解出的 manifest 必须与压缩前逐字节相同"
    );
    let canonical = ar.canonical().expect("open 已保证 canonical 存在");
    assert_eq!(canonical.len(), 686, "canonical 的字节数必须与压缩前一致");
    assert!(
        canonical.starts_with(b"format_version\t3\n"),
        "首行必须是版本头"
    );
    // 交叉验证：夹具里的 canonical 就是仓库真实样本的前 300 个**字符**。
    // 一个字节都不能差 → 我的 INFLATE 与 Python zlib 的行为一致。
    if let Some(real) = repo_sample("bench/a10-minimal/book.mta") {
        let real_ar = MtaArchive::open(&real).expect("真实样本必须能打开");
        let full = String::from_utf8_lossy(real_ar.canonical().expect("真实样本有 canonical"));
        let want: String = full.chars().take(300).collect();
        assert_eq!(
            canonical,
            want.as_bytes(),
            "DEFLATE 解出的 canonical 必须与真实样本前缀逐字节相同"
        );
    }
}

#[test]
fn test_mixed_store_and_deflate_in_one_container() {
    let zip = b64(MTA_MIXED_B64);
    let ar = MtaArchive::open(&zip).expect("STORE + DEFLATE 混装必须能打开");
    // manifest 是 STORE（含中文标题），canonical 是 DEFLATE
    let manifest = String::from_utf8_lossy(ar.manifest().expect("manifest"));
    assert!(
        manifest.contains("DEFLATE 样张"),
        "STORE 条目必须原样读出（含 UTF-8）：{manifest}"
    );
    assert_eq!(ar.canonical().expect("canonical").len(), 686);
}

#[test]
fn test_tiny_and_repetitive_deflate_entries() {
    // 固定 Huffman：{"\\n 只有一个字面量，压缩后 5 字节
    // 这条夹具只有 manifest.json（没有 canonical），所以走 read_entry：
    // 它验证的是"固定 Huffman 解压路径"，不是"必需条目齐不齐"。
    let tiny = b64(MTA_TINY_B64);
    assert_eq!(
        read_entry(&tiny, MANIFEST_ENTRY).as_deref(),
        Some(&b"{}\n"[..]),
        "固定 Huffman 路径必须解出 {{}} 换行"
    );
    assert_eq!(
        MtaArchive::open(&tiny).map(|_| ()).map_err(|e| e.code),
        Err(Code::DocContainerBroken),
        "只有 manifest 的容器在 open 时应当是 MT-1004"
    );

    // 长匹配 / 长距离：4096 个字符 → 12 288 字节。
    // 这条夹具也只有 content.canonical（没有 manifest.json），同样走 read_entry。
    let rep = b64(MTA_REPEAT_B64);
    let want = "排版引擎".repeat(1024);
    let got = read_entry(&rep, CANONICAL_ENTRY).expect("高重复 DEFLATE 条目必须能解出来");
    assert_eq!(
        got,
        want.as_bytes(),
        "LZ77 回引必须逐字节还原（长匹配路径）"
    );
}

#[test]
fn test_deflate_size_mismatch_is_rejected() {
    // 把中央目录里 canonical 的"原始尺寸"改大 1 字节：解压结果对不上 → 拒绝。
    // 这是"宁可报错，也不返回半份 content"的那条不变量在容器层的落点。
    let mut zip = b64(MTA_DEFLATE_B64);
    let eocd = zip.len() - 22;
    let cd_off = u32::from_le_bytes([
        zip[eocd + 16],
        zip[eocd + 17],
        zip[eocd + 18],
        zip[eocd + 19],
    ]) as usize;
    // 第 2 个中央目录条目在第一个条目之后（名字 13 + 46 字节 + 名字 17 + 46 字节）
    let second = cd_off + 46 + "manifest.json".len();
    assert_eq!(
        &zip[second..second + 4],
        &[0x50, 0x4b, 0x01, 0x02],
        "第二个条目定位对不上"
    );
    let uncomp = u32::from_le_bytes([
        zip[second + 24],
        zip[second + 25],
        zip[second + 26],
        zip[second + 27],
    ]);
    assert_eq!(uncomp, 686, "夹具的原始尺寸应当是 686");
    zip[second + 24..second + 28].copy_from_slice(&687u32.to_le_bytes());

    let err = MtaArchive::open(&zip).expect_err("尺寸谎报必须报错");
    assert_eq!(err.code, Code::DocUnreadable, "解压失败属于 MT-1001");
    assert_eq!(err.code.number(), 1001);
}

// ---------------------------------------------------------------- 错误码

#[test]
fn test_missing_required_entry_is_mt_1004() {
    // 只有 canonical → 缺 manifest.json
    let only_canonical = store_zip(&[(CANONICAL_ENTRY, CANONICAL.as_bytes())]);
    let err = MtaArchive::open(&only_canonical).expect_err("缺 manifest.json 必须报错");
    assert_eq!(err.code, Code::DocContainerBroken);
    assert_eq!(err.code.number(), 1004, "缺必需条目是 MT-1004");
    assert!(
        err.detail.contains("manifest.json"),
        "错误详情必须点名缺的条目：{}",
        err.detail
    );

    // 只有 manifest → 缺 content.canonical（桌面壳今天把这条报成 MT-1001）
    let only_manifest = store_zip(&[(MANIFEST_ENTRY, MANIFEST.as_bytes())]);
    let err = MtaArchive::open(&only_manifest).expect_err("缺 content.canonical 必须报错");
    assert_eq!(err.code, Code::DocContainerBroken);
    assert_eq!(err.code.number(), 1004);
    assert!(
        err.detail.contains("content.canonical"),
        "错误详情必须点名 content.canonical：{}",
        err.detail
    );

    // 缺 canonical 的容器里，read_entry 仍然能读到 manifest（两个 API 分工不同）
    assert_eq!(
        read_entry(&only_manifest, MANIFEST_ENTRY).as_deref(),
        Some(MANIFEST.as_bytes())
    );
}

#[test]
fn test_broken_container_is_mt_1001() {
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("空输入", Vec::new()),
        ("太短", b"PK".to_vec()),
        ("不是 zip", b"not a zip file at all, just text".to_vec()),
        (
            "没有 EOCD",
            b"PK\x03\x04padpadpadpadpadpadpadpadpadpadpadpad".to_vec(),
        ),
    ];
    for (label, bytes) in cases {
        let err = MtaArchive::open(&bytes).expect_err(&format!("{label} 必须报错"));
        assert_eq!(err.code, Code::DocUnreadable, "{label} 应当是 MT-1001");
        assert_eq!(err.code.number(), 1001, "{label}");
        assert_eq!(
            read_entry(&bytes, MANIFEST_ENTRY),
            None,
            "{label}：read_entry 必须给 None 而不是 panic"
        );
    }

    // 不支持的压缩方法（bzip2 = 12）：结构合法但解不了 → MT-1001，且点出方法号
    let zip = with_method(
        store_zip(&[
            (MANIFEST_ENTRY, MANIFEST.as_bytes()),
            (CANONICAL_ENTRY, CANONICAL.as_bytes()),
        ]),
        12,
    );
    let err = MtaArchive::open(&zip).expect_err("method=12 必须报错");
    assert_eq!(err.code, Code::DocUnreadable);
    assert!(
        err.detail.contains("12"),
        "错误详情必须点出不支持的压缩方法号：{}",
        err.detail
    );
    assert_eq!(read_entry(&zip, MANIFEST_ENTRY), None);
}

#[test]
fn test_zip64_sentinel_is_rejected_explicitly() {
    // 把 EOCD 的条目数改成 0xFFFF（ZIP64 哨兵）→ 必须明确说 ZIP64 不支持
    let mut zip = store_zip(&[
        (MANIFEST_ENTRY, MANIFEST.as_bytes()),
        (CANONICAL_ENTRY, CANONICAL.as_bytes()),
    ]);
    let eocd = zip.len() - 22;
    zip[eocd + 10..eocd + 12].copy_from_slice(&[0xFF, 0xFF]);
    let err = MtaArchive::open(&zip).expect_err("ZIP64 哨兵必须报错");
    assert_eq!(err.code, Code::DocUnreadable);
    assert!(
        err.detail.contains("ZIP64"),
        "错误详情必须说清是 ZIP64：{}",
        err.detail
    );
}

// ---------------------------------------------------------------- 不 panic

#[test]
fn test_random_bytes_never_panic() {
    // 反虚设：合法容器必须先能过（否则下面的"全都 Err"没有信息量）
    let valid = store_zip(&[
        (MANIFEST_ENTRY, MANIFEST.as_bytes()),
        (CANONICAL_ENTRY, CANONICAL.as_bytes()),
    ]);
    assert!(MtaArchive::open(&valid).is_ok(), "探针在合法输入上必须成功");

    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    let mut accepted = 0usize;
    for i in 0..500 {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let len = (seed % 512) as usize;
        let mut buf: Vec<u8> = Vec::with_capacity(len);
        let mut s = seed;
        for _ in 0..len {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            buf.push((s >> 33) as u8);
        }
        // 一半随机串强行带上 zip 头，专门打"签名对、其余全错"的分支
        if i % 2 == 0 && buf.len() >= 4 {
            buf[0..4].copy_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        }
        if MtaArchive::open(&buf).is_ok() {
            accepted += 1;
        }
        let _ = read_entry(&buf, MANIFEST_ENTRY);
        let _ = read_entry(&buf, "content.canonical");
    }
    assert_eq!(
        accepted, 0,
        "随机字节不该被当成合法容器（假接受 = 解析器太宽松）"
    );
}

#[test]
fn test_truncation_prefixes_never_panic() {
    let valid = store_zip(&[
        (MANIFEST_ENTRY, MANIFEST.as_bytes()),
        (CANONICAL_ENTRY, CANONICAL.as_bytes()),
    ]);
    let mut containers = vec![("store", valid.clone()), ("deflate", b64(MTA_DEFLATE_B64))];

    for (label, zip) in &containers {
        let mut errs = 0usize;
        for cut in 0..=zip.len() {
            let prefix = zip.get(..cut).expect("切片下界不可能越界");
            match MtaArchive::open(prefix) {
                Err(e) => {
                    errs += 1;
                    assert!(
                        matches!(e.code, Code::DocUnreadable | Code::DocContainerBroken),
                        "{label} 截断到 {cut} 字节时报了意外错误码：{e}"
                    );
                }
                Ok(_) => assert_eq!(cut, zip.len(), "{label} 截断到 {cut} 字节不该还能成功打开"),
            }
            let _ = read_entry(prefix, MANIFEST_ENTRY);
            let _ = read_entry(prefix, CANONICAL_ENTRY);
        }
        assert_eq!(
            errs,
            zip.len(),
            "{label}：除整包之外每个前缀都必须报错（{errs} != {}）",
            zip.len()
        );
        // 反虚设：整包必须成功
        assert!(
            MtaArchive::open(zip).is_ok(),
            "{label} 整包必须能打开（否则上面「全都 Err」不算证据）"
        );
    }
    containers.clear();
}

#[test]
fn test_bitflip_in_deflate_payload_never_panic() {
    let zip = b64(MTA_DEFLATE_B64);
    let intact = MtaArchive::open(&zip)
        .expect("原始夹具必须能打开（下面翻转才有对照）")
        .canonical()
        .expect("canonical")
        .to_vec();

    let mut same = 0usize; // 翻转落在没被读的头部字段（版本/时间戳）：内容照旧
    let mut diff = 0usize; // 翻转落在压缩数据里：解出来是**别的字节**却被接受
    let mut rejected = 0usize;
    for i in 0..zip.len() {
        for bit in 0..8 {
            let mut copy = zip.clone();
            copy[i] ^= 1 << bit;
            match MtaArchive::open(&copy) {
                Ok(ar) => {
                    if ar.canonical() == Some(intact.as_slice()) {
                        same += 1;
                    } else {
                        diff += 1;
                    }
                }
                Err(_) => rejected += 1,
            }
            let _ = read_entry(&copy, CANONICAL_ENTRY);
        }
    }
    assert_eq!(
        same + diff + rejected,
        zip.len() * 8,
        "每个字节的每一位都要真的被翻转"
    );
    // 三条断言合起来说明的是**真实行为**，不是一个好看的比率：
    assert!(
        rejected > 0,
        "翻坏的容器必须有一部分被拒绝（否则说明翻转根本没打到解压路径）"
    );
    assert!(
        same > 0,
        "应当有一部分翻转落在没被读取的头部字段（版本/时间戳/外部属性）上"
    );
    assert!(
        diff > 0,
        "也应当有一部分翻转落在 DEFLATE 数据里：解压不校验 CRC，字节变了照样开门 —— \
         这正是 `meta/checksums.txt` 存在的理由（容器层只保证结构，不保证内容）"
    );
}
// ---------------------------------------------------------------- 真样本

#[test]
fn test_repo_samples_open_and_parse() {
    // a10-minimal：STORE 容器，canonical 5 152 字节 / 20 个节点
    let Some(a10) = repo_sample("bench/a10-minimal/book.mta") else {
        return; // 浅克隆没有语料：跳过
    };
    let ar = MtaArchive::open(&a10).expect("a10 样本必须能打开");
    let canonical = std::str::from_utf8(ar.canonical().expect("a10 有 canonical"))
        .expect("canonical 必须是 UTF-8");
    assert_eq!(canonical.len(), 5152, "a10 canonical 的字符数");
    let tree = Tree::from_canonical(canonical).expect("canonical 必须能解析成语义树");
    assert_eq!(tree.nodes.len(), 19, "a10 的节点数（20 条非空行 − 版本头）");
    assert_eq!(tree.format_version, 3);
    assert!(
        ar.entries().contains(&"meta/checksums.txt"),
        "a10 应当带 checksums 条目：{:?}",
        ar.entries()
    );
    assert_eq!(ar.content_json(), None, "a10 没有 content.json");

    // b1-stress-book：4 个条目（含 content.json），canonical 301 153 字节 / 2 364 节点
    if let Some(b1) = repo_sample("bench/b1-stress-book/book.mta") {
        let ar = MtaArchive::open(&b1).expect("b1 样本必须能打开");
        let canonical = ar.canonical().expect("b1 有 canonical");
        assert_eq!(canonical.len(), 301_153, "b1 canonical 的字节数");
        assert!(ar.content_json().is_some(), "b1 带 content.json");
        assert_eq!(
            ar.entries(),
            vec![
                MANIFEST_ENTRY,
                CANONICAL_ENTRY,
                "content.json",
                "meta/checksums.txt"
            ]
        );
        let tree = Tree::from_canonical(&String::from_utf8_lossy(canonical))
            .expect("b1 canonical 必须能解析");
        assert_eq!(
            tree.nodes.len(),
            2363,
            "b1 的节点数（2364 条非空行 − 版本头）"
        );
    }
}
