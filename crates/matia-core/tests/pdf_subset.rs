// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! CFF 子集器的验收（ADR-0017 / T-003）。
//!
//! 断言的顺序就是风险顺序（ADR-0017 §6）：
//!
//! 1. **逐点**：每个保留 gid 在新字体里的轮廓，必须与在原字体里的轮廓**逐点相同**
//!    （`PathCmd` 全序比较，坐标是 1/1000pt 定点，没有浮点容差）；
//! 2. **编号**：`cid_of(原 gid)` 必须等于原字体 `charset` 里那个 gid 的 CID
//!    —— 这是"`/ToUnicode` 与 `/W` 不用改"的全部依据；
//! 3. **可解析**：子集字体能被 `skrifa` 当字体重新解析（PDF 阅读器走的同一条路）；
//! 4. **体积**：密排后的字表必须显著小于"保留 gid + `endchar` 填充"的做法；
//! 5. **回退**：非 CFF 字体（无 `CFF ` 表）返回 `NoCffTable` 而不是 panic。
//!
//! 为什么这些断言必须逐点、不能抽样：子集器写错一位的典型后果不是"报错"，
//! 而是"字变了但还能读"（ADR-0017 §6 表第 3 行）。抽样 5 个 gid 会漏掉它。

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::BTreeSet;

use matia_core::geom::Length;
use matia_core::outline::{glyph_path, PathCmd};
use matia_core::render::cff::{subset_cff, CffError, CffSubset};
use read_fonts::{FontData, FontRead};
use skrifa::MetadataProvider as _;
use skrifa::{FontRef, GlyphId};

// ---------------------------------------------------------------------------
// 夹具
// ---------------------------------------------------------------------------

fn font_bytes() -> Vec<u8> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    );
    std::fs::read(p).expect("样张字体缺失：先跑 scripts/bootstrap.sh")
}

fn sample_text() -> String {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/sample/lesson-3p.txt"
    );
    match std::fs::read_to_string(p) {
        Ok(s) => s,
        Err(_) => "排版引擎的第一条不变量：版心必须被填满，末行除外。".repeat(40),
    }
}

/// 样张真正用到的 gid 集合（走引擎自己的 `charmap`，不从文件里另抄一份映射）。
fn used_gids(font: &FontRef<'_>) -> BTreeSet<u16> {
    let cmap = font.charmap();
    let mut out = BTreeSet::new();
    for c in sample_text().chars() {
        if let Some(gid) = cmap.map(c) {
            out.insert(gid.to_u32() as u16);
        }
    }
    out
}

/// 从一个 sfnt 里按 tag 取表字节。
fn sfnt_table<'a>(sfnt: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let n = u16::from_be_bytes([*sfnt.get(4)?, *sfnt.get(5)?]);
    for i in 0..usize::from(n) {
        let rec = sfnt.get(12 + 16 * i..12 + 16 * (i + 1))?;
        if &rec[0..4] != tag {
            continue;
        }
        let off = u32::from_be_bytes([rec[8], rec[9], rec[10], rec[11]]) as usize;
        let len = u32::from_be_bytes([rec[12], rec[13], rec[14], rec[15]]) as usize;
        return sfnt.get(off..off + len);
    }
    None
}

/// 把一个裸 `CFF ` 表包成最小 sfnt，让 `skrifa` 能当字体打开（PDF 阅读器走的是同一份表）。
///
/// 为什么必须带 `head`/`hhea`/`hmtx`：`skrifa` 的 CFF 轮廓路径要求
/// `head.units_per_em`（设计网格）与 `GlyphHMetrics`（`hhea`+`hmtx`），缺任何一个
/// 都直接 `None`（`outline_glyphs().get()` 返回 `None`，看起来像"字形丢了"）。
/// 这三张表**不参与轮廓比较**，只是把字体引擎搭起来；`maxp.numGlyphs` 换成子集字数。
fn wrap_as_sfnt(orig: &[u8], cff: &[u8], num_glyphs: u16) -> Vec<u8> {
    let head = sfnt_table(orig, b"head").expect("原字体 head");
    let hhea = sfnt_table(orig, b"hhea").expect("原字体 hhea");
    let hmtx = sfnt_table(orig, b"hmtx").expect("原字体 hmtx");
    let mut maxp = Vec::new();
    maxp.extend_from_slice(&0x0000_5000u32.to_be_bytes()); // version 0.5
    maxp.extend_from_slice(&num_glyphs.to_be_bytes());
    let tables: [(&[u8; 4], &[u8]); 5] = [
        (b"CFF ", cff),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"maxp", &maxp),
    ];

    let n = tables.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&0x4F54_544Fu32.to_be_bytes()); // sfnt version 'OTTO'
    out.extend_from_slice(&n.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes()); // searchRange
    out.extend_from_slice(&0u16.to_be_bytes()); // entrySelector
    out.extend_from_slice(&0u16.to_be_bytes()); // rangeShift

    let mut offset = 12 + 16 * usize::from(n);
    let mut directory = Vec::new();
    let mut body = Vec::new();
    for (tag, data) in tables {
        directory.extend_from_slice(tag);
        directory.extend_from_slice(&0u32.to_be_bytes()); // checksum（skrifa 不校验）
        directory.extend_from_slice(&(offset as u32).to_be_bytes());
        directory.extend_from_slice(&(data.len() as u32).to_be_bytes());
        body.extend_from_slice(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        offset += data.len();
        offset = (offset + 3) & !3;
    }
    out.extend_from_slice(&directory);
    out.extend_from_slice(&body);
    out
}

fn outlines_of(font: &FontRef<'_>, gid: u16, size: Length) -> Vec<PathCmd> {
    glyph_path(font, GlyphId::new(u32::from(gid)), size)
}

// ---------------------------------------------------------------------------
// 1) 逐点等价（核心断言）
// ---------------------------------------------------------------------------

/// 每个保留 gid 在新字体里的轮廓必须与原字体**逐点相同**。
///
/// 两个字号都验：`glyph_path` 在采样字号下把坐标量化到 1/1000pt，
/// 10.5pt 与 18pt 的量化结果不同，只验一个字号会漏掉"某档坐标偏移"的错。
#[test]
fn test_subset_outlines_match_original_point_by_point() {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let used = used_gids(&font);
    assert!(
        used.len() > 400,
        "样张字形数太少，断言会变弱：{}",
        used.len()
    );

    let sub: CffSubset = subset_cff(&bytes, &used).expect("子集化");
    let sfnt = wrap_as_sfnt(&bytes, sub.data(), sub.glyph_count() as u16);
    let sub_font = FontRef::new(&sfnt).expect("子集字体必须能被 skrifa 重新解析");

    let mut checked = 0usize;
    let mut empty = 0usize;
    for size in [Length::from_milli(10_500), Length::from_milli(18_000)] {
        for &gid in &used {
            let new_gid = (0..sub.glyph_count())
                .find(|&i| sub.orig_gid_of(i) == Some(gid))
                .unwrap_or_else(|| panic!("gid {gid} 不在子集里"));
            let a = outlines_of(&font, gid, size);
            let b = outlines_of(&sub_font, new_gid as u16, size);
            assert_eq!(
                a.len(),
                b.len(),
                "gid {gid}（新 {new_gid}）@ {size:?} 的指令条数不同：原 {} 条 / 子集 {} 条",
                a.len(),
                b.len()
            );
            for (k, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                assert_eq!(
                    x, y,
                    "gid {gid}（新 {new_gid}）@ {size:?} 第 {k} 条指令不同：{x:?} vs {y:?}"
                );
            }
            if a.is_empty() {
                empty += 1;
            }
            checked += 1;
        }
    }
    assert!(checked >= 800, "覆盖不足：只比了 {checked} 个 (gid, 字号)");
    // 空字形在样张里应当极少（全是汉字，没有空格）：留一个上界防"整批变空"。
    assert!(
        empty * 20 < checked,
        "空轮廓过多（{empty}/{checked}）：子集可能把字形弄丢了"
    );
}

// ---------------------------------------------------------------------------
// 2) 编号冻结：CID 必须是原字体的 CID
// ---------------------------------------------------------------------------

/// `cid_of(原 gid)` == 原字体 `charset` 里该 gid 的 CID，且 gid 0 的 CID 是 0。
///
/// 这一条成立的直接后果：`/ToUnicode`（左侧是码 = CID）、`/W`（下标是 CID）都不用重写。
#[test]
fn test_prefix_cids_are_frozen() {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let used = used_gids(&font);
    let sub = subset_cff(&bytes, &used).expect("子集化");

    // 原字体的 charset（CID-keyed 的 `Charset` 里存的就是 CID）
    let cff_bytes = matia_core::render::cff::cff_table(&bytes).expect("CFF 表");
    let cff = read_fonts::ps::cff::v1::Cff::read(FontData::new(cff_bytes)).expect("CFF 可读");
    let top = cff.top_dicts().get(0).expect("Top DICT");
    let mut charset_off = None;
    let mut n_glyphs = None;
    for e in read_fonts::ps::cff::dict::entries(top, None).flatten() {
        match e {
            read_fonts::ps::cff::dict::Entry::Charset(o) => charset_off = Some(o),
            read_fonts::ps::cff::dict::Entry::CharstringsOffset(o) => {
                let ix = read_fonts::ps::cff::index::Index::new(
                    cff_bytes.get(o..).expect("表内"),
                    false,
                )
                .expect("CharStrings INDEX");
                n_glyphs = Some(ix.count());
            }
            _ => {}
        }
    }
    let charset = read_fonts::ps::cff::charset::Charset::new(
        FontData::new(cff_bytes),
        charset_off.expect("charset 偏移"),
        n_glyphs.expect("字形数"),
    )
    .expect("charset");

    assert_eq!(sub.cid_of(0), Some(0), ".notdef 的 CID 必须是 0");
    for &gid in &used {
        let want = charset
            .string_id(GlyphId::new(u32::from(gid)))
            .expect("charset 查 gid")
            .to_u16();
        assert_eq!(
            sub.cid_of(gid),
            Some(want),
            "gid {gid} 的 CID 变了：原 {want} / 子集 {:?}",
            sub.cid_of(gid)
        );
    }
    // 子集里没有的 gid 必须查不到（不能"猜到"一个 CID 出来）
    let unused = (0..=65535u16).find(|g| !used.contains(g) && *g != 0);
    assert!(sub.cid_of(unused.expect("总有不用的 gid")).is_none());
}

// ---------------------------------------------------------------------------
// 3) 结构与体积
// ---------------------------------------------------------------------------

/// 子集 CFF 的结构事实：字形数、CharStrings INDEX 项数、charset 条数三者一致。
#[test]
fn test_subset_structure_is_self_consistent() {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let used = used_gids(&font);
    let sub = subset_cff(&bytes, &used).expect("子集化");

    let cff = read_fonts::ps::cff::v1::Cff::read(read_fonts::FontData::new(sub.data()))
        .expect("子集 CFF 可读");
    let top = cff.top_dicts().get(0).expect("Top DICT");
    let mut charstrings_off = None;
    let mut has_ros = false;
    let mut has_fdarray = false;
    for e in read_fonts::ps::cff::dict::entries(top, None).flatten() {
        match e {
            read_fonts::ps::cff::dict::Entry::CharstringsOffset(o) => charstrings_off = Some(o),
            read_fonts::ps::cff::dict::Entry::Ros { .. } => has_ros = true,
            read_fonts::ps::cff::dict::Entry::FdArrayOffset(_) => has_fdarray = true,
            _ => {}
        }
    }
    assert!(
        has_ros,
        "子集必须仍是 CID-keyed（PDF 的 CIDFontType0 要求）"
    );
    assert!(has_fdarray, "子集必须保留 FDArray");
    let ix = read_fonts::ps::cff::index::Index::new(
        sub.data()
            .get(charstrings_off.expect("CharStrings")..)
            .expect("表内"),
        false,
    )
    .expect("CharStrings INDEX");
    assert_eq!(
        ix.count() as usize,
        sub.glyph_count(),
        "CharStrings 项数必须等于字形数"
    );
    assert_eq!(
        sub.glyph_count(),
        used.len() + 1,
        "字形数必须是 |用到的 gid| + .notdef（密排，不留空洞）"
    );
    // 每个 charstring 都必须以 endchar 收尾（`0e`）
    for i in 0..ix.count() as usize {
        let cs = ix.get(i).expect("charstring");
        assert_eq!(
            cs.last(),
            Some(&0x0e),
            "第 {i} 个 charstring 没有以 endchar 收尾"
        );
    }
}

/// 体积：密排 GID 的子集必须**明显**小于"保留 gid 编号 + endchar 填充"的做法。
///
/// 保留 gid 需要 `nGlyphs = max_gid+1`（样张 max_gid ≈ 63059），
/// 单是 INDEX 偏移数组就是 `(max_gid+2) × 3` 字节。这条断言是 ADR-0017 §3.2
/// 那个"实测否决"的**可执行版本**：如果哪天有人改回保留 gid，这里会红。
#[test]
fn test_subset_is_smaller_than_gid_retaining_variant() {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let used = used_gids(&font);
    let sub = subset_cff(&bytes, &used).expect("子集化");
    let max_gid = *used.iter().max().expect("有字形");
    let dense = sub.data().len();
    // 保留编号的**下界**（只算 INDEX 头部 + 偏移数组 + 每 gid 一字节 endchar；
    // 真实实现还要 charset/FDSelect 按 max_gid+1 填，只会更大）。
    let sparse_lower_bound = usize::from(max_gid) + 3 * (usize::from(max_gid) + 2);
    assert!(
        dense < sparse_lower_bound,
        "密排 {dense} B 不小于保留 gid 的下界 {sparse_lower_bound} B（max_gid = {max_gid}）"
    );
    // 原字体 CFF 表 24 MB：子集必须降到 1% 以内
    assert!(
        dense < 400_000,
        "子集 {dense} B 仍然过大（样张 575 个 CJK 字形应在 ~150 KB 量级）"
    );
    println!(
        "CFF 子集：{} 字形 / {} B（原字体 CFF 表 23,555,753 B；保留 gid 下界 {} B）",
        sub.glyph_count(),
        dense,
        sparse_lower_bound
    );
}

/// 空输入/极小输入也必须给出**可用**的字体（不能产出读不进去的表）。
#[test]
fn test_subset_handles_tiny_gid_sets() {
    let bytes = font_bytes();
    for used in [
        BTreeSet::new(),
        BTreeSet::from([0u16]),
        BTreeSet::from([5u16, 0]),
        BTreeSet::from([100u16, 3000, 63059]),
    ] {
        let sub = subset_cff(&bytes, &used).expect("子集化");
        let n = used.len() + usize::from(!used.contains(&0));
        assert_eq!(sub.glyph_count(), n.max(1), "字形数不对：{used:?}");
        let sfnt = wrap_as_sfnt(&bytes, sub.data(), sub.glyph_count() as u16);
        FontRef::new(&sfnt).expect("子集字体必须可解析");
    }
}

// ---------------------------------------------------------------------------
// 4) 回退路径
// ---------------------------------------------------------------------------

/// 没有 `CFF ` 表（TrueType/glyf）时返回 `NoCffTable` —— 调用方据此回退 Type3。
#[test]
fn test_non_cff_font_reports_no_cff_table() {
    // 最小 sfnt：只有 head 表（没有 CFF）
    let mut head = vec![0u8; 54];
    head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    let mut sfnt = Vec::new();
    sfnt.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    sfnt.extend_from_slice(&1u16.to_be_bytes());
    sfnt.extend_from_slice(&[0u8; 6]);
    sfnt.extend_from_slice(b"head");
    sfnt.extend_from_slice(&0u32.to_be_bytes());
    sfnt.extend_from_slice(&28u32.to_be_bytes());
    sfnt.extend_from_slice(&(head.len() as u32).to_be_bytes());
    sfnt.extend_from_slice(&head);
    assert_eq!(
        subset_cff(&sfnt, &BTreeSet::new()).err(),
        Some(CffError::NoCffTable)
    );
    // 完全不是字体：必须是错误，不能 panic
    assert!(subset_cff(b"not a font at all", &BTreeSet::new()).is_err());
}
