// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! CFF（v1）子集器：**冻结 CID 编号、密排 GID、展开 local/global subr**（ADR-0017）。
//!
//! ## 为什么不是"把未用 gid 的 charstring 换成 endchar"
//!
//! 引擎能力规格 §4.2 级 3(c) 原设想的做法（保留 gid、未用 gid 填 1 字节 `endchar`）实测**不达标**：
//! `CharStrings INDEX` 的偏移数组是 `(nGlyphs+1) × offSize` 字节，而样张用到的最大 gid 是
//! **63059**（Source Han Serif SC 共 65535 个 gid，中文码位散落全表）→ 单是偏移数组就
//! `63061 × 3 = 189,183 B`。`fontTools --retain-gids` 对同一批 gid 的实测：
//! CFF 412,317 B / flate 278,957 B，比密排的 162,286 / 140,072 贵一倍，
//! 3 页 PDF 会落到 ~105 KB/页（目标 60）。
//!
//! ## 冻结的是 CID，不是 GID
//!
//! CFF 的 `charset` 就是 `GID → CID` 的映射表。所以：
//!
//! - **CID 不动** ⇒ PDF 的 2 字节码、`/W` 下标、`/ToUnicode` 左侧全都保持原样，
//!   575 个 `(gid, 字符)` 映射一个都不用重排（S1 的 99.96% 保真度靠的就是这张表）；
//! - **GID 密排** ⇒ `CharStrings INDEX` 只有 576 项，偏移数组 ~1.7 KB。
//!
//! ## 为什么必须展开 subr
//!
//! 原字体 18 个 FD 的 local subr 合计 **54,004 条 / 1,052,554 B**。整份搬运等于没子集化；
//! 只搬用到的 3 个 FD 也有 ~200 KB。展开后连 `GlobalSubrs` 一起清空，而实测**反而更小**：
//! 同一批 gid 展开后 flate 123,640 B，留 subr 则是 140,072 B——CJK 字形之间的重复由
//! DEFLATE 自己吃掉，比 subr 的 2 字节调用更划算。
//!
//! ## 不追求通用
//!
//! 只处理"CID-keyed、CFF1、Type2 charstring、无 seac、subr 索引是字面量"这一族
//! （`assets/fonts/` 的两份字体都在其中）。其余情况一律返回错误 →
//! 调用方**回退 Type3**（体积回到 142 KB/页，但产物不会坏）。
#![deny(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Range;

use read_fonts::ps::cff::charset::Charset;

use read_fonts::ps::cff::fd_select::FdSelect;
use read_fonts::ps::cff::index::Index;
use read_fonts::ps::cff::v1::Cff;
use read_fonts::types::{GlyphId, Tag};
use read_fonts::{FontData, FontRead, TableProvider};

/// Top DICT / Font DICT / Private DICT 里用到的操作符编号。
///
/// 单字节操作符就是它自己的编号；双字节操作符 `12 x` 记成 `0x0C00 | x`
/// （注意 `x` 是**十进制**的操作符号，比如 `ROS` 是 `12 30`，不是 `12 0x30`）。
mod op {
    /// `FontBBox`
    pub const FONT_BBOX: u16 = 5;
    /// `charset`
    pub const CHARSET: u16 = 15;
    /// `Encoding`（CID-keyed 字体里不该出现真实表）
    pub const ENCODING: u16 = 16;
    /// `CharStrings`
    pub const CHARSTRINGS: u16 = 17;
    /// `Private`（`[size, offset]`）
    pub const PRIVATE: u16 = 18;
    /// `Subrs`（Private DICT 里，偏移相对 Private DICT 起点）
    pub const SUBRS: u16 = 19;
    /// `CharstringType`（`12 6`）
    pub const CHARSTRING_TYPE: u16 = 0x0C06;
    /// `ROS`（`12 30`）：有它就是 CID-keyed
    pub const ROS: u16 = 0x0C1E;
    /// `FDArray`（`12 36`）
    pub const FD_ARRAY: u16 = 0x0C24;
    /// `FDSelect`（`12 37`）
    pub const FD_SELECT: u16 = 0x0C25;
}

/// 合法的空 INDEX（`count = 0` 占 2 字节；空切片不是合法 INDEX）。
const EMPTY_INDEX: [u8; 2] = [0, 0];

/// 子集器错误。**每一个都意味着"回退 Type3"，不是"导出失败"**。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CffError {
    /// 字体里没有 `CFF ` 表（TrueType/glyf 字体）——正常回退路径。
    NoCffTable,
    /// CFF 结构读不出来（截断/越界/偏移指向表外/数据不自洽）。
    Malformed,
    /// 不是 CID-keyed（没有 `ROS`）：非 CID 的 CFF 用 `charset` 存**字形名**，
    /// "冻结 CID"这件事在那里没有意义。
    NotCidKeyed,
    /// 用了当前实现不覆盖的特性（CFF2 / Type1 charstring / seac / 动态 subr 索引 / 未知算子）。
    Unsupported,
}

impl fmt::Display for CffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoCffTable => "字体没有 CFF 表",
            Self::Malformed => "CFF 结构损坏",
            Self::NotCidKeyed => "CFF 不是 CID-keyed（无 ROS）",
            Self::Unsupported => "CFF 用了不支持的特性",
        })
    }
}

impl std::error::Error for CffError {}

/// 子集结果：裸 `CFF ` 表（可直接进 `/FontFile3 /Subtype /CIDFontType0C`）+ CID 映射。
#[derive(Debug, Clone)]
pub struct CffSubset {
    /// 重建后的裸 `CFF ` 表。
    data: Vec<u8>,
    /// 新 gid → 原字体 gid（下标即新 gid；`orig_gid[0] == 0`），严格升序。
    orig_gid: Vec<u16>,
    /// 新 gid → CID（= PDF 里那 2 个字节）。`cid[0] == 0`（.notdef）。
    cid: Vec<u16>,
    /// 顶层 `FontBBox`（原字体坐标，1/1000 em）：`[x_min, y_min, x_max, y_max]`。
    bbox: [i32; 4],
    /// PostScript 名（CFF Name INDEX）。PDF 的 `/BaseFont` / `/FontName` 用它。
    name: String,
}

impl CffSubset {
    /// 裸 `CFF ` 表字节。
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// 子集里的字形数（含 gid 0 的 `.notdef`）。
    pub fn glyph_count(&self) -> usize {
        self.orig_gid.len()
    }

    /// 原字体 gid → CID。**PDF 的 2 字节码就是 CID**，所以这是渲染侧的码。
    ///
    /// 返回 `None` 表示该 gid 不在子集里（排版时没用到）。
    pub fn cid_of(&self, orig_gid: u16) -> Option<u16> {
        // 主形（`subset_cff` 建的表）里 `orig_gid` 升序；带别名 CID 时尾部还会追加
        // 同一 gid 的副本，所以这里取**第一个**匹配（= 主 CID）。
        self.orig_gid
            .iter()
            .position(|&g| g == orig_gid)
            .and_then(|i| self.cid.get(i).copied())
    }

    /// 新 gid → 原字体 gid。
    pub fn orig_gid_of(&self, new_gid: usize) -> Option<u16> {
        self.orig_gid.get(new_gid).copied()
    }

    /// 原字体坐标下的 `FontBBox`（`/FontDescriptor /FontBBox` 用）。
    pub fn font_bbox(&self) -> [i32; 4] {
        self.bbox
    }

    /// PostScript 名（子集保留原名，PDF 侧再决定加不加子集前缀）。
    pub fn postscript_name(&self) -> &str {
        &self.name
    }
}

/// 字体在 CFF Name INDEX 里的 PostScript 名（读不出来就是 `None`）。
pub fn postscript_name(otf: &[u8]) -> Option<String> {
    let bytes = cff_table(otf).ok()?;
    let cff = Cff::read(FontData::new(bytes)).ok()?;
    cff.names()
        .get(0)
        .and_then(|b| core::str::from_utf8(b).ok())
        .map(str::to_string)
}

/// 从 OTF/OTTO 字节里取 `CFF ` 表的原始字节（没有该表时给出 [`CffError::NoCffTable`]）。
pub fn cff_table(otf: &[u8]) -> Result<&[u8], CffError> {
    let font = read_fonts::FontRef::new(otf).map_err(|_| CffError::Malformed)?;
    let data = font
        .data_for_tag(Tag::new(b"CFF "))
        .ok_or(CffError::NoCffTable)?;
    Ok(data.as_bytes())
}

/// 把字体子集化成"只含 `used_gids`"的 CFF，**CID 编号不变、GID 密排**。
///
/// `used_gids` 是原字体 gid 集合（来自 `TextLayer` 的 `(gid, 字符)` 登记）。
/// `gid 0`（`.notdef`）无论是否用到都会被保留——渲染器要求它存在。
///
/// 返回的 CID 就是 PDF 文本层要写的 2 字节码：`CIDToGIDMap` 不参与
/// （`CIDFontType0` 的 CID→GID 由 `charset` 承载），`/ToUnicode` 的左侧也照旧是它。
pub fn subset_cff(otf: &[u8], used_gids: &BTreeSet<u16>) -> Result<CffSubset, CffError> {
    // 便捷入口：CID 取原字体 charset 里的值（Source Han 是恒等映射），gid 升序。
    let cids = cid_table(otf, used_gids)?;
    let mut glyphs: Vec<(u16, u16)> = used_gids
        .iter()
        .filter(|g| cids.contains_key(g))
        .map(|&g| (g, cids.get(&g).copied().unwrap_or(g)))
        .collect();
    glyphs.sort_unstable();
    subset_cff_plan(otf, &glyphs, None)
}

/// 原字体 gid → `charset` 里的 CID（不做子集，只读映射）。
///
/// 单独暴露它是为了让调用方（`render/pdf.rs`）**先**知道每个 gid 的 CID，
/// 再去解决"一个 gid 被两个字符引用"的别名问题——那件事只有 PDF 侧知道。
pub fn cid_table(otf: &[u8], gids: &BTreeSet<u16>) -> Result<BTreeMap<u16, u16>, CffError> {
    let bytes = cff_table(otf)?;
    let cff = Cff::read(FontData::new(bytes)).map_err(|_| CffError::Malformed)?;
    let top_dict = cff.top_dicts().get(0).ok_or(CffError::Malformed)?;
    let top = dict_entries(top_dict)?;
    let charstrings_off = usize_of(
        top_dict,
        top.iter()
            .find(|e| e.op == op::CHARSTRINGS)
            .ok_or(CffError::Malformed)?,
    )?;
    let charset_off = match top.iter().find(|e| e.op == op::CHARSET) {
        Some(e) => usize_of(top_dict, e)?,
        None => 0,
    };
    let charstrings = Index::new(
        bytes.get(charstrings_off..).ok_or(CffError::Malformed)?,
        false,
    )
    .map_err(|_| CffError::Malformed)?;
    let n_glyphs = charstrings.count();
    let charset =
        Charset::new(FontData::new(bytes), charset_off, n_glyphs).ok_or(CffError::Malformed)?;
    let mut out = BTreeMap::new();
    for &gid in gids {
        if u32::from(gid) >= n_glyphs {
            continue;
        }
        let cid = if gid == 0 {
            0
        } else {
            charset
                .string_id(GlyphId::new(u32::from(gid)))
                .map(|sid| sid.to_u16())
                .ok_or(CffError::Malformed)?
        };
        out.insert(gid, cid);
    }
    Ok(out)
}

/// 核心：按"字形计划"子集化。`glyphs` 是 `(原 gid, 该副本在 PDF 里的 CID)` 的**有序**列表。
///
/// 同一个原 gid 可以出现多次（别名 CID）：那是"一个字形被两个不同字符引用"的情况
/// （如 `-` 与 `−` 落到同一 glyph）——CID 是 PDF 的码，一个码只能映射一个 Unicode，
/// 所以必须给第二个字符一个独立的 CID 与一份独立的 charstring 副本。
///
/// `rename` 用来改写在 Name INDEX 里保留的 PostScript 名（PDF 侧写
/// `ABCDEF+原名` 这种"已子集化"前缀，`pdffonts` 的 `sub` 列就看这个 `+`）。
pub fn subset_cff_plan(
    otf: &[u8],
    glyphs: &[(u16, u16)],
    rename: Option<&str>,
) -> Result<CffSubset, CffError> {
    let bytes = cff_table(otf)?;
    let cff = Cff::read(FontData::new(bytes)).map_err(|_| CffError::Malformed)?;
    if cff.top_dicts().count() != 1 || cff.names().count() != 1 {
        // 一个 CFF 表装多份字体（字体集）——PDF 的 `/FontFile3` 只认单份。
        return Err(CffError::Unsupported);
    }
    let hdr_size = usize::from(cff.header().hdr_size()).max(4);
    if hdr_size > bytes.len() {
        return Err(CffError::Malformed);
    }

    // ---- 1) 原表各段的边界（`Cff::read` 的分段方式；逐段取原始字节以便原样搬运）----
    let names_len = cff.names().size_in_bytes().ok_or(CffError::Malformed)?;
    let top_len = cff.top_dicts().size_in_bytes().ok_or(CffError::Malformed)?;
    let strings_len = cff.strings().size_in_bytes().ok_or(CffError::Malformed)?;
    let mut pos = hdr_size;
    let header = bytes.get(..hdr_size).ok_or(CffError::Malformed)?;
    let names = bytes.get(pos..pos + names_len).ok_or(CffError::Malformed)?;
    let name = match rename {
        Some(n) => n.to_string(),
        None => cff
            .names()
            .get(0)
            .and_then(|b| core::str::from_utf8(b).ok())
            .unwrap_or("MatiaSubset")
            .to_string(),
    };
    // Name INDEX 也要跟着改名：阅读器（实测 poppler）判断"是否已子集化"看的是**字体文件内部**
    // 的 PostScript 名，不是 PDF 的 `/BaseFont`。只改 `/BaseFont` 的话 `pdffonts` 仍是 `sub=no`。
    let names_out: Vec<u8> = match rename {
        Some(n) => write_index(&[n.as_bytes()]),
        None => names.to_vec(),
    };

    pos += names_len;
    pos += top_len;
    let strings = bytes
        .get(pos..pos + strings_len)
        .ok_or(CffError::Malformed)?;
    let top_dict = cff.top_dicts().get(0).ok_or(CffError::Malformed)?;

    // ---- 2) Top DICT：定位各表 ----
    let top = dict_entries(top_dict)?;
    let find = |o: u16| top.iter().find(|e| e.op == o).cloned();
    let ros = find(op::ROS).ok_or(CffError::NotCidKeyed)?;
    // 我们的 PDF 写的是 `/CIDSystemInfo << /Registry (Adobe) /Ordering (Identity)
    // /Supplement 0 >>`（ADR-0017 §5）。字体自带的 ROS 必须与之一致，否则宁可回退。
    {
        let v = decode_number(top_dict, &ros.operands)?;
        let (Some(&reg), Some(&ord), Some(&supp)) = (v.first(), v.get(1), v.get(2)) else {
            return Err(CffError::Malformed);
        };
        let resolve = |n: f64| -> Option<Vec<u8>> {
            let sid = u16::try_from(n.round() as i64).ok()?;
            cff.string(read_fonts::ps::Sid::new(sid))
                .map(<[u8]>::to_vec)
        };
        if resolve(reg).as_deref() != Some(b"Adobe")
            || resolve(ord).as_deref() != Some(b"Identity")
            || supp.round() != 0.0
        {
            return Err(CffError::Unsupported);
        }
    }
    // `CharstringType` 默认 2（Type2）；1 = Type1 charstring，我们不解析。
    if let Some(e) = find(op::CHARSTRING_TYPE) {
        if decode_number(top_dict, &e.operands)?
            .first()
            .copied()
            .unwrap_or(2.0)
            != 2.0
        {
            return Err(CffError::Unsupported);
        }
    }
    // CID-keyed 字体不该带 Encoding；带真实表说明结构超出我们的假设。
    if let Some(e) = find(op::ENCODING) {
        if decode_number(top_dict, &e.operands)?
            .first()
            .copied()
            .unwrap_or(0.0)
            > 1.0
        {
            return Err(CffError::Unsupported);
        }
    }
    let charstrings_off = usize_of(top_dict, &find(op::CHARSTRINGS).ok_or(CffError::Malformed)?)?;
    let charset_off = match find(op::CHARSET) {
        Some(e) => usize_of(top_dict, &e)?,
        None => 0,
    };
    let fd_array_off = usize_of(top_dict, &find(op::FD_ARRAY).ok_or(CffError::Malformed)?)?;
    let fd_select_off = usize_of(top_dict, &find(op::FD_SELECT).ok_or(CffError::Malformed)?)?;
    // 顶层 `Private` 在 CID-keyed 字体里不承载任何字形（每个字形都有 FD）。
    // 它带着旧的 `Subrs` 偏移，搬过去就是悬挂指针 → 直接从 Top DICT 里删掉。
    let top_has_private = find(op::PRIVATE).is_some();
    let bbox = match find(op::FONT_BBOX) {
        Some(e) => {
            let v = decode_number(top_dict, &e.operands)?;
            if v.len() < 4 {
                [0, 0, 1000, 1000]
            } else {
                [
                    v[0].round() as i32,
                    v[1].round() as i32,
                    v[2].round() as i32,
                    v[3].round() as i32,
                ]
            }
        }
        None => [0, 0, 1000, 1000],
    };

    // ---- 3) CharStrings INDEX（原字体全文）----
    let charstrings = Index::new(
        bytes.get(charstrings_off..).ok_or(CffError::Malformed)?,
        false,
    )
    .map_err(|_| CffError::Malformed)?;
    let n_glyphs = charstrings.count();
    if n_glyphs == 0 || n_glyphs > u32::from(u16::MAX) {
        return Err(CffError::Malformed);
    }

    // ---- 4) charset：原字体 gid → CID（这张表就是"冻结编号"的载体）----
    let charset =
        Charset::new(FontData::new(bytes), charset_off, n_glyphs).ok_or(CffError::Malformed)?;
    let cid_of_orig = |gid: u16| -> Result<u16, CffError> {
        if gid == 0 {
            // gid 0（`.notdef`）的 CID 在 charset 里**不存**，按规范隐含为 0。
            return Ok(0);
        }
        charset
            .string_id(GlyphId::new(u32::from(gid)))
            .map(|sid| sid.to_u16())
            .ok_or(CffError::Malformed)
    };

    // ---- 5) FDSelect：原字体 gid → FD ----
    let fd_select = FdSelect::read(FontData::new(
        bytes.get(fd_select_off..).ok_or(CffError::Malformed)?,
    ))
    .map_err(|_| CffError::Malformed)?;
    let fd_of = |gid: u16| -> Result<u16, CffError> {
        fd_select
            .font_index(GlyphId::new(u32::from(gid)))
            .ok_or(CffError::Malformed)
    };

    // ---- 6) FDArray + 各 FD 的 Private DICT 与 local subrs ----
    let fd_array = Index::new(bytes.get(fd_array_off..).ok_or(CffError::Malformed)?, false)
        .map_err(|_| CffError::Malformed)?;
    let n_fds = fd_array.count() as usize;
    let mut fd_dicts: Vec<Vec<u8>> = Vec::with_capacity(n_fds);
    let mut priv_src: Vec<Vec<u8>> = Vec::with_capacity(n_fds);
    let mut local_subrs: Vec<Index<'_>> = Vec::with_capacity(n_fds);
    for i in 0..n_fds {
        let dict = fd_array.get(i).ok_or(CffError::Malformed)?;
        fd_dicts.push(dict.to_vec());
        let mut src = Vec::new();
        let mut subrs = Index::new(&EMPTY_INDEX, false).map_err(|_| CffError::Malformed)?;
        let dentries = dict_entries(dict)?;
        if let Some(e) = dentries.iter().find(|e| e.op == op::PRIVATE) {
            let v = decode_number(dict, &e.operands)?;
            let (Some(&size), Some(&off)) = (v.first(), v.get(1)) else {
                return Err(CffError::Malformed);
            };
            let off = usize_of_num(off)?;
            let size = usize_of_num(size)?;
            src = bytes
                .get(off..off + size)
                .ok_or(CffError::Malformed)?
                .to_vec();
            // `Subrs` 的偏移**相对 Private DICT 起点**，所以必须在原始字节上读。
            let src_entries = dict_entries(&src)?;
            if let Some(se) = src_entries.iter().find(|e| e.op == op::SUBRS) {
                let rel = usize_of(&src, se)?;
                let abs = off.checked_add(rel).ok_or(CffError::Malformed)?;
                subrs = Index::new(bytes.get(abs..).ok_or(CffError::Malformed)?, false)
                    .map_err(|_| CffError::Malformed)?;
            }
        }
        priv_src.push(src);
        local_subrs.push(subrs);
    }
    // `Cff::global_subrs()` 返回的是「生成代码里那版 INDEX1」，这里换成通用 INDEX 以便
    // 与 local subrs 用同一个接口（两者都只读）。
    let gsubr_bytes = bytes.get(pos + strings_len..).ok_or(CffError::Malformed)?;
    let global_subrs = Index::new(gsubr_bytes, false).map_err(|_| CffError::Malformed)?;

    // ---- 7) 新 gid 表：调用方给的顺序（要求 gid 0 打头）+ 只保留表内的 gid ----
    let mut wanted: Vec<(u16, u16)> = Vec::with_capacity(glyphs.len() + 1);
    for &(gid, cid) in glyphs {
        // R-05（2026-12-13）：不许跳过 gid == 0。缺字（.notdef）在不同字符上会有**不同的
        // CID 别名**（cid_of 给每个不同的缺字分配独立 CID，同 gid 不同字符），
        // 跳过 gid 0 会让"第 2 个及以后的缺字"在子集里没有字形 → PDF 里空白。
        // gid 0 本身（cid 0）由下面的"必须打头"分支补进来，不会重复。
        if u32::from(gid) >= n_glyphs {
            continue;
        }
        wanted.push((gid, cid));
    }
    wanted.sort_unstable();
    wanted.dedup();
    // `.notdef` 必须在 gid 0：它的 CID 按规范隐含为 0，且渲染器总会去取它。
    if wanted.first().map(|&(g, _)| g) != Some(0) {
        wanted.insert(0, (0, 0));
    }
    if wanted.len() > usize::from(u16::MAX) {
        return Err(CffError::Unsupported);
    }
    let _ = cid_of_orig;

    // ---- 8) 逐个字形展开 subr（这一步决定几何是否逐点不变）----
    let mut new_charstrings: Vec<Vec<u8>> = Vec::with_capacity(wanted.len());
    let mut cids: Vec<u16> = Vec::with_capacity(wanted.len());
    let mut fds: Vec<u16> = Vec::with_capacity(wanted.len());
    // 同一 gid 的别名副本只展开一次（别名不改变几何）
    let mut cache: BTreeMap<u16, Vec<u8>> = BTreeMap::new();
    for &(gid, cid) in &wanted {
        let code = charstrings
            .get(usize::from(gid))
            .ok_or(CffError::Malformed)?;
        let fd = fd_of(gid)?;
        let expanded = match cache.get(&gid) {
            Some(v) => v.clone(),
            None => {
                let subrs = local_subrs
                    .get(usize::from(fd))
                    .ok_or(CffError::Malformed)?;
                let v = desubroutinize(code, subrs, &global_subrs)?;
                cache.insert(gid, v.clone());
                v
            }
        };
        new_charstrings.push(expanded);
        cids.push(cid);
        fds.push(fd);
    }

    // ---- 9) 重建四张表 ----
    // charset 用 format 0（`1 + 2(n-1)`）：新 gid 密排、CID 稀疏，format 0 比 format 2 省。
    let mut charset_out: Vec<u8> = Vec::with_capacity(1 + 2 * cids.len());
    charset_out.push(0);
    for &cid in cids.iter().skip(1) {
        charset_out.extend_from_slice(&cid.to_be_bytes());
    }
    // FDSelect 用 format 0（每个 gid 占 1 字节）。
    let mut fdselect_out: Vec<u8> = Vec::with_capacity(1 + fds.len());
    fdselect_out.push(0);
    for &fd in &fds {
        let fd8 = u8::try_from(fd).map_err(|_| CffError::Unsupported)?;
        fdselect_out.push(fd8);
    }
    // Private DICT：去掉 `Subrs`（subr 已展开，留着就是悬挂偏移）。
    let drop_subrs: BTreeSet<u16> = [op::SUBRS].into_iter().collect();
    let privs: Vec<Vec<u8>> = priv_src
        .iter()
        .map(|d| rebuild_dict(d, &BTreeMap::new(), &drop_subrs, &[]))
        .collect::<Result<_, _>>()?;

    let cs_items: Vec<&[u8]> = new_charstrings.iter().map(Vec::as_slice).collect();
    let charstrings_out = write_index(&cs_items);

    // ---- 10) 布局求解 ----
    //
    // Top DICT / FDArray 的**长度**取决于它们自己写的偏移，偏移又取决于长度 —— 一轮算不准。
    // 两者都随偏移变宽单调不减，所以迭代收敛（实测 2 轮）；上限 8 轮纯属防御。
    let mut td_len = top_len;
    let mut fda_len = 0usize;
    let mut solved: Option<(Vec<u8>, Vec<u8>, usize)> = None;
    for _ in 0..8 {
        let strings_pos = header.len() + names_out.len() + td_len;
        // +2 = 空的 Global Subrs INDEX（`00 00`）
        let charset_pos = strings_pos + strings.len() + 2;
        let fdselect_pos = charset_pos + charset_out.len();
        let charstrings_pos = fdselect_pos + fdselect_out.len();
        let fdarray_pos = charstrings_pos + charstrings_out.len();
        let mut at = fdarray_pos + fda_len;
        let mut priv_at: Vec<(i32, i32)> = Vec::with_capacity(privs.len());
        for p in &privs {
            priv_at.push((
                i32::try_from(p.len()).map_err(|_| CffError::Malformed)?,
                i32::try_from(at).map_err(|_| CffError::Malformed)?,
            ));
            at += p.len();
        }

        let mut repl: BTreeMap<u16, Vec<i32>> = BTreeMap::new();
        repl.insert(
            op::CHARSET,
            vec![i32::try_from(charset_pos).map_err(|_| CffError::Malformed)?],
        );
        repl.insert(
            op::CHARSTRINGS,
            vec![i32::try_from(charstrings_pos).map_err(|_| CffError::Malformed)?],
        );
        repl.insert(
            op::FD_ARRAY,
            vec![i32::try_from(fdarray_pos).map_err(|_| CffError::Malformed)?],
        );
        repl.insert(
            op::FD_SELECT,
            vec![i32::try_from(fdselect_pos).map_err(|_| CffError::Malformed)?],
        );
        let mut drop: BTreeSet<u16> = BTreeSet::new();
        if top_has_private {
            drop.insert(op::PRIVATE);
        }
        let new_dict = rebuild_dict(top_dict, &repl, &drop, &[])?;
        // 写进去的是 **Top DICT INDEX**（`count=1` + offSize + offsets + dict），不是裸 DICT。
        let new_td = write_index(&[&new_dict]);
        let new_fda = write_fd_array(&fd_dicts, &priv_at)?;
        let stable = new_td.len() == td_len && new_fda.len() == fda_len;
        td_len = new_td.len();
        fda_len = new_fda.len();
        solved = Some((new_td, new_fda, charstrings_pos));
        if stable {
            break;
        }
    }
    let (top_index_out, fdarray_out, charstrings_pos) = solved.ok_or(CffError::Malformed)?;

    // ---- 11) 拼装 ----
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len().min(1 << 20));
    out.extend_from_slice(header);
    out.extend_from_slice(&names_out);
    out.extend_from_slice(&top_index_out);
    out.extend_from_slice(strings);
    out.extend_from_slice(&EMPTY_INDEX);
    out.extend_from_slice(&charset_out);
    out.extend_from_slice(&fdselect_out);
    out.extend_from_slice(&charstrings_out);
    out.extend_from_slice(&fdarray_out);
    for p in &privs {
        out.extend_from_slice(p);
    }

    // ---- 12) 自检：重建的表必须能被 read-fonts 读回，且字形数与预期一致 ----
    // 这一步把"偏移算错"从"阅读器拒收"提前到这里就红。
    Cff::read(FontData::new(&out)).map_err(|_| CffError::Malformed)?;
    let check = Index::new(
        out.get(charstrings_pos..).ok_or(CffError::Malformed)?,
        false,
    )
    .map_err(|_| CffError::Malformed)?;
    if check.count() as usize != wanted.len() {
        return Err(CffError::Malformed);
    }

    Ok(CffSubset {
        data: out,
        orig_gid: wanted.iter().map(|&(g, _)| g).collect(),
        cid: cids,
        bbox,
        name,
    })
}

// ---------------------------------------------------------------------------
// DICT：一条 = 操作符 + 其操作数在 DICT 里的**原始字节区间**
// ---------------------------------------------------------------------------

/// DICT 里的一条：`op` 是操作符编号（`12 x` 记成 `0x0C00 | x`），
/// `operands` 是它前面那串操作数的原始字节区间。
///
/// 为什么要记**原始字节区间**而不是解析后的数值：`FontMatrix`（`[0.001 …]`）这类实数
/// 在 16.16 Fixed 里不可精确表示，重新编码会把它变成 `0.00100708…`——字体整体缩放会偏
/// 0.07%。所以只有**我们真的要改**的那几个偏移才重新编码，其余一个字节都不动。
#[derive(Debug, Clone)]
struct DictEntry {
    op: u16,
    operands: Range<usize>,
}

/// 把 DICT 走一遍，切成 (操作符, 操作数字节区间) 序列。
fn dict_entries(dict: &[u8]) -> Result<Vec<DictEntry>, CffError> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut run_start = 0usize;
    while i < dict.len() {
        let b0 = dict[i];
        let operand_len = match b0 {
            28 => Some(3usize),
            32..=246 => Some(1),
            247..=254 => Some(2),
            29 => Some(5),
            30 => {
                // BCD 实数：0xF 终止
                let mut j = i + 1;
                loop {
                    let b = *dict.get(j).ok_or(CffError::Malformed)?;
                    j += 1;
                    if b & 0x0F == 0x0F || b >> 4 == 0x0F {
                        break;
                    }
                }
                Some(j - i)
            }
            _ => None,
        };
        match operand_len {
            Some(n) => {
                if i + n > dict.len() {
                    return Err(CffError::Malformed);
                }
                i += n;
            }
            None => {
                // 操作符：0..=21 单字节（12 是转义），其余（22..=27、31、255）不是合法操作符。
                let (op, op_len) = if b0 == 12 {
                    let b1 = *dict.get(i + 1).ok_or(CffError::Malformed)?;
                    (0x0C00 | u16::from(b1), 2usize)
                } else if b0 <= 21 {
                    (u16::from(b0), 1usize)
                } else {
                    return Err(CffError::Malformed);
                };
                out.push(DictEntry {
                    op,
                    operands: run_start..i,
                });
                i += op_len;
                run_start = i;
            }
        }
    }
    Ok(out)
}

/// 把一段操作数字节按 DICT 数字语法解成 `f64`（整数用整数规则，BCD 实数按十进制解）。
fn decode_number(dict: &[u8], r: &Range<usize>) -> Result<Vec<f64>, CffError> {
    let mut vals = Vec::new();
    let mut i = r.start;
    while i < r.end {
        let b0 = *dict.get(i).ok_or(CffError::Malformed)?;
        let (v, n) = match b0 {
            28 => {
                let hi = *dict.get(i + 1).ok_or(CffError::Malformed)?;
                let lo = *dict.get(i + 2).ok_or(CffError::Malformed)?;
                (f64::from(i16::from_be_bytes([hi, lo])), 3usize)
            }
            29 => {
                let mut b = [0u8; 4];
                for (k, slot) in b.iter_mut().enumerate() {
                    *slot = *dict.get(i + 1 + k).ok_or(CffError::Malformed)?;
                }
                (f64::from(i32::from_be_bytes(b)), 5)
            }
            32..=246 => (f64::from(b0) - 139.0, 1),
            247..=250 => {
                let b1 = f64::from(*dict.get(i + 1).ok_or(CffError::Malformed)?);
                ((f64::from(b0) - 247.0) * 256.0 + b1 + 108.0, 2)
            }
            251..=254 => {
                let b1 = f64::from(*dict.get(i + 1).ok_or(CffError::Malformed)?);
                (-(f64::from(b0) - 251.0) * 256.0 - b1 - 108.0, 2)
            }
            30 => {
                // BCD：0–9 数字、0xA = '.', 0xB = 'E', 0xC = 'E-', 0xD = 保留, 0xE = '-', 0xF = 结束
                let mut s = String::new();
                let mut j = i + 1;
                let mut done = false;
                while j < r.end && !done {
                    let b = *dict.get(j).ok_or(CffError::Malformed)?;
                    for nib in [b >> 4, b & 0x0F] {
                        match nib {
                            0..=9 => s.push(char::from(b'0' + nib)),
                            0xA => s.push('.'),
                            0xB => s.push('E'),
                            0xC => s.push_str("E-"),
                            0xE => s.push('-'),
                            0xF => {
                                done = true;
                                break;
                            }
                            _ => {}
                        }
                    }
                    j += 1;
                }
                let v = s.parse::<f64>().map_err(|_| CffError::Malformed)?;
                (v, j - i)
            }
            _ => return Err(CffError::Malformed),
        };
        vals.push(v);
        i += n;
    }
    Ok(vals)
}

/// 取第一条操作数并转成 `i32`（偏移量）。
fn usize_of(dict: &[u8], e: &DictEntry) -> Result<usize, CffError> {
    let v = decode_number(dict, &e.operands)?;
    let first = *v.first().ok_or(CffError::Malformed)?;
    usize_of_num(first)
}

/// `f64` → 非负 `usize`（偏移量/长度）。
fn usize_of_num(v: f64) -> Result<usize, CffError> {
    if !v.is_finite() || !(0.0..=4_294_967_295.0).contains(&v) {
        return Err(CffError::Malformed);
    }
    Ok(v as usize)
}

/// 重新编码一个 DICT：命中 `repl` 的操作符换成新数值，命中 `drop` 的操作符整条删除，
/// 其余操作符的操作数**原始字节原样搬运**。
///
/// `extra_order` 里列出"原 DICT 没有、但必须写进去"的操作符（当前用不到，留作扩展）。
fn rebuild_dict(
    dict: &[u8],
    repl: &BTreeMap<u16, Vec<i32>>,
    drop: &BTreeSet<u16>,
    extra_order: &[u16],
) -> Result<Vec<u8>, CffError> {
    let mut out = Vec::with_capacity(dict.len() + 8);
    let mut written: BTreeSet<u16> = BTreeSet::new();
    for e in dict_entries(dict)? {
        if drop.contains(&e.op) {
            continue;
        }
        if let Some(vals) = repl.get(&e.op) {
            for v in vals {
                write_int(&mut out, *v);
            }
            written.insert(e.op);
        } else {
            out.extend_from_slice(dict.get(e.operands.clone()).ok_or(CffError::Malformed)?);
        }
        write_op(&mut out, e.op);
    }
    for o in extra_order {
        if written.contains(o) || drop.contains(o) {
            continue;
        }
        if let Some(vals) = repl.get(o) {
            for v in vals {
                write_int(&mut out, *v);
            }
            write_op(&mut out, *o);
        }
    }
    Ok(out)
}

/// DICT 操作符的字节形态。
fn write_op(out: &mut Vec<u8>, op: u16) {
    if op & 0x0C00 != 0 {
        out.push(12);
        out.push((op & 0xFF) as u8);
    } else {
        out.push(op as u8);
    }
}

/// DICT 整数的最小编码（CFF 附录 Table 3）。
fn write_int(out: &mut Vec<u8>, v: i32) {
    if (-107..=107).contains(&v) {
        out.push((v + 139) as u8);
    } else if (108..=1131).contains(&v) {
        let u = v - 108;
        out.push((u / 256 + 247) as u8);
        out.push((u % 256) as u8);
    } else if (-1131..=-108).contains(&v) {
        let u = -v - 108;
        out.push((u / 256 + 251) as u8);
        out.push((u % 256) as u8);
    } else if i16::try_from(v).is_ok() {
        out.push(28);
        out.extend_from_slice(&(v as i16).to_be_bytes());
    } else {
        out.push(29);
        out.extend_from_slice(&v.to_be_bytes());
    }
}

/// 写一个 CFF1 INDEX（`count` 卡 u16、`offSize` 取最小够用的值）。
fn write_index(items: &[&[u8]]) -> Vec<u8> {
    if items.is_empty() {
        return EMPTY_INDEX.to_vec();
    }
    let mut total = 1usize;
    for it in items {
        total += it.len();
    }
    let off_size: u8 = if total < 0x100 {
        1
    } else if total < 0x1_0000 {
        2
    } else if total < 0x100_0000 {
        3
    } else {
        4
    };
    let mut out = Vec::with_capacity(total + (items.len() + 2) * usize::from(off_size) + 3);
    out.extend_from_slice(&(items.len() as u16).to_be_bytes());
    out.push(off_size);
    let mut off = 1u32;
    put_offset(&mut out, off, off_size);
    for it in items {
        off += it.len() as u32;
        put_offset(&mut out, off, off_size);
    }
    for it in items {
        out.extend_from_slice(it);
    }
    out
}

/// 大端写一个 `off_size` 字节的偏移。
fn put_offset(out: &mut Vec<u8>, v: u32, off_size: u8) {
    let b = v.to_be_bytes();
    let start = 4 - usize::from(off_size);
    out.extend_from_slice(&b[start..]);
}

/// 重建 FDArray：每个 Font DICT 只改 `Private` 的 `[size, offset]`。
fn write_fd_array(dicts: &[Vec<u8>], priv_at: &[(i32, i32)]) -> Result<Vec<u8>, CffError> {
    let mut items: Vec<Vec<u8>> = Vec::with_capacity(dicts.len());
    for (i, d) in dicts.iter().enumerate() {
        let has_priv = dict_entries(d)?.iter().any(|e| e.op == op::PRIVATE);
        let rebuilt = if has_priv {
            let (size, off) = priv_at.get(i).copied().ok_or(CffError::Malformed)?;
            let mut repl: BTreeMap<u16, Vec<i32>> = BTreeMap::new();
            repl.insert(op::PRIVATE, vec![size, off]);
            rebuild_dict(d, &repl, &BTreeSet::new(), &[])?
        } else {
            d.clone()
        };
        items.push(rebuilt);
    }
    let refs: Vec<&[u8]> = items.iter().map(Vec::as_slice).collect();
    Ok(write_index(&refs))
}

// ---------------------------------------------------------------------------
// Type2 charstring：把 callsubr / callgsubr 原地展开成 subr 体
// ---------------------------------------------------------------------------

/// Type2 charstring 展开器。
///
/// **只做一件事**：把 `callsubr` / `callgsubr` 连同它那个 subr 索引操作数一起，
/// 换成被调用 subr 的字节。其余字节（含所有坐标、所有算子、hintmask 的掩码字节）
/// **一个字节都不改** —— 这样展开后的轮廓与原来逐点相同（`tests/pdf_subset.rs` 逐 gid 验）。
struct Type2<'s, 'a> {
    local: &'s Index<'a>,
    global: &'s Index<'a>,
    out: Vec<u8>,
    stack: Vec<i32>,
    /// transient 数组（`put`/`get` 用，32 项，Type2 规范）
    transient: [i32; 32],
    /// 已声明的 stem 数（`hintmask`/`cntrmask` 的掩码长度 = ⌈stems/8⌉）
    stems: u32,
    /// 首个"清栈操作符"是否已出现（宽度只能出现在它之前）
    width_done: bool,
    /// 最近一次**字面量**操作数在 `out` 里的起始位置（`None` = 栈顶是算出来的）
    last_push: Option<usize>,
}

impl Type2<'_, '_> {
    /// 走一段 charstring；subr 递归调用自己。
    fn run(&mut self, code: &[u8], depth: u32) -> Result<(), CffError> {
        if depth > 10 {
            // Type2 规范：嵌套 subr 调用上限 10 层。
            return Err(CffError::Unsupported);
        }
        let mut i = 0usize;
        while i < code.len() {
            let b0 = code[i];
            // ---- 操作数 ----
            let operand = match b0 {
                28 => Some(3usize),
                32..=246 => Some(1),
                247..=254 => Some(2),
                255 => Some(5),
                _ => None,
            };
            if let Some(n) = operand {
                let end = i.checked_add(n).ok_or(CffError::Malformed)?;
                let chunk = code.get(i..end).ok_or(CffError::Malformed)?;
                let v = match b0 {
                    28 => i32::from(i16::from_be_bytes([chunk[1], chunk[2]])),
                    32..=246 => i32::from(b0) - 139,
                    247..=250 => (i32::from(b0) - 247) * 256 + i32::from(chunk[1]) + 108,
                    251..=254 => -(i32::from(b0) - 251) * 256 - i32::from(chunk[1]) - 108,
                    _ => {
                        // 16.16 定点：只取整数部分参与栈运算（不影响字节输出）。
                        let raw = u32::from_be_bytes([chunk[1], chunk[2], chunk[3], chunk[4]]);
                        (raw as i32) >> 16
                    }
                };
                self.last_push = Some(self.out.len());
                self.out.extend_from_slice(chunk);
                if self.stack.len() < 513 {
                    self.stack.push(v);
                } else {
                    return Err(CffError::Unsupported);
                }
                i = end;
                continue;
            }
            // ---- 操作符 ----
            let (op, op_len) = if b0 == 12 {
                let b1 = *code.get(i + 1).ok_or(CffError::Malformed)?;
                (0x0C00u16 | u16::from(b1), 2usize)
            } else {
                (u16::from(b0), 1usize)
            };
            let op_start = i;
            i += op_len;
            // 操作符字节原样写出。注意 `op_start` 是**本帧 code 里的下标**，而 `out` 是所有
            // 帧共享的输出缓冲区 —— 两者是不同的地址空间，所以"这个操作符在 out 里的位置"
            // 必须**另取**（`op_out`）。把 `op_start` 当 out 位置用过一次，后果是
            // `truncate` 把调用方已经写好的内容砍掉（实测：字形后半截消失）。
            let op_out = self.out.len();
            self.out
                .extend_from_slice(code.get(op_start..i).ok_or(CffError::Malformed)?);
            match op {
                10 | 29 => {
                    // callsubr / callgsubr：索引**必须是字面量**，否则展开后栈会多出值。
                    let Some(at) = self.last_push else {
                        return Err(CffError::Unsupported);
                    };
                    let idx = self.stack.pop().ok_or(CffError::Malformed)?;
                    let index = if op == 10 { self.local } else { self.global };
                    // 规范：bias 是**加到** charstring 里那个操作数上的
                    // （编译器写入 idx - bias，解释器算 idx + bias）。
                    let real = i64::from(idx) + i64::from(index.subr_bias());
                    if !(0..=i64::from(u32::MAX)).contains(&real) {
                        return Err(CffError::Malformed);
                    }
                    let sub = index.get(real as usize).ok_or(CffError::Malformed)?;
                    // 索引操作数不写出去（解释器执行 callsubr 时会把它弹掉）。
                    self.out.truncate(at);
                    self.last_push = None;
                    self.run(sub, depth + 1)?;
                }
                11 => {
                    // return：subr 结束。栈留给调用方（规范如此）。
                    // **`return` 本身不能写出去** —— 展开后 subr 体已经平铺在调用处，
                    // 留一个 `return` 会让解释器在这里提前收工（字形后半截消失）。
                    self.out.truncate(op_out);
                    self.last_push = None;
                    return Ok(());
                }
                14 => {
                    // endchar：带 4 个参数是 seac（两个标准编码字形拼合）。
                    // 子集里没有那些"标准编码字形"，无法安全展开 → 回退。
                    if self.stack.len() >= 4 {
                        return Err(CffError::Unsupported);
                    }
                    self.clear_stack(false);
                    self.last_push = None;
                    return Ok(());
                }
                1 | 3 | 18 | 23 => {
                    // hstem / vstem / hstemhm / vstemhm
                    let stems = self.arg_count_even() / 2;
                    self.stems = self.stems.saturating_add(stems);
                    self.clear_stack(true);
                    self.last_push = None;
                }
                19 | 20 => {
                    // hintmask / cntrmask：操作数是**隐式 vstem**，随后是掩码字节。
                    let stems = self.arg_count_even() / 2;
                    self.stems = self.stems.saturating_add(stems);
                    self.clear_stack(true);
                    self.last_push = None;
                    let mask_len = (self.stems as usize).div_ceil(8);
                    let end = i.checked_add(mask_len).ok_or(CffError::Malformed)?;
                    let mask = code.get(i..end).ok_or(CffError::Malformed)?;
                    self.out.extend_from_slice(mask);
                    i = end;
                }
                4 | 21 | 22 | 5 | 6 | 7 | 8 | 24 | 25 | 26 | 27 | 30 | 31 => {
                    // vmoveto / rmoveto / hmoveto / rlineto / hlineto / vlineto /
                    // rrcurveto / rcurveline / rlinecurve / vvcurveto / hhcurveto /
                    // vhcurveto / hvcurveto —— 都是"清栈"算子。
                    self.clear_stack(true);
                    self.last_push = None;
                }
                0x0C00 | 0x0C03 | 0x0C04 | 0x0C05 | 0x0C09 | 0x0C0A | 0x0C0B | 0x0C0C | 0x0C0E
                | 0x0C0F | 0x0C12 | 0x0C14 | 0x0C15 | 0x0C16 | 0x0C18 | 0x0C1B | 0x0C1C
                | 0x0C1D | 0x0C1E => {
                    // Top DICT 之外的算术算子（and/or/not/abs/add/sub/div/neg/eq/drop/
                    // put/get/ifelse/mul/sqrt/dup/exch/index/roll）。它们会改栈，
                    // 所以 `last_push` 必须清掉（栈顶不再是字面量）。
                    self.arith(op)?;
                    self.last_push = None;
                }
                0x0C22..=0x0C25 => {
                    // hflex / flex / hflex1 / flex1：清栈算子（12 34/35/36/37）
                    self.clear_stack(true);
                    self.last_push = None;
                }
                _ => return Err(CffError::Unsupported),
            }
        }
        Ok(())
    }

    /// 按"偶数个参数"记账（宽度会让它变成奇数），返回**扣掉宽度后**的操作数个数。
    fn arg_count_even(&mut self) -> u32 {
        let n = self.stack.len();
        let mut args = n;
        if !self.width_done {
            self.width_done = true;
            if n % 2 == 1 {
                args = n - 1;
            }
        }
        args as u32
    }

    /// 清栈；`mark_width` 为真表示这是首个清栈算子（宽度判定点）。
    fn clear_stack(&mut self, mark_width: bool) {
        if mark_width {
            self.width_done = true;
        }
        self.stack.clear();
    }

    /// 算术算子（Type2 附录 B）。只影响栈，不影响字节流。
    fn arith(&mut self, op: u16) -> Result<(), CffError> {
        let pop = |s: &mut Vec<i32>| s.pop().ok_or(CffError::Malformed);
        match op {
            0x0C00 => {} // dotsection（已废弃，无参数）
            0x0C03 => {
                let b = pop(&mut self.stack)?;
                let a = pop(&mut self.stack)?;
                self.stack.push(a & b);
            }
            0x0C04 => {
                let b = pop(&mut self.stack)?;
                let a = pop(&mut self.stack)?;
                self.stack.push(a | b);
            }
            0x0C05 => {
                let a = pop(&mut self.stack)?;
                self.stack.push(i32::from(a == 0));
            }
            0x0C09 => {
                let a = pop(&mut self.stack)?;
                self.stack.push(a.abs());
            }
            0x0C0A => {
                let b = pop(&mut self.stack)?;
                let a = pop(&mut self.stack)?;
                self.stack.push(a.saturating_add(b));
            }
            0x0C0B => {
                let b = pop(&mut self.stack)?;
                let a = pop(&mut self.stack)?;
                self.stack.push(a.saturating_sub(b));
            }
            0x0C0C => {
                let b = pop(&mut self.stack)?;
                let a = pop(&mut self.stack)?;
                if b == 0 {
                    return Err(CffError::Malformed);
                }
                self.stack.push(a / b);
            }
            0x0C0E => {
                let a = pop(&mut self.stack)?;
                self.stack.push(-a);
            }
            0x0C0F => {
                let b = pop(&mut self.stack)?;
                let a = pop(&mut self.stack)?;
                self.stack.push(i32::from(a == b));
            }
            0x0C12 => {
                pop(&mut self.stack)?;
            }
            0x0C14 => {
                let idx = pop(&mut self.stack)?;
                let v = pop(&mut self.stack)?;
                let slot = usize::try_from(idx).map_err(|_| CffError::Malformed)?;
                *self.transient.get_mut(slot).ok_or(CffError::Malformed)? = v;
            }
            0x0C15 => {
                let idx = pop(&mut self.stack)?;
                let slot = usize::try_from(idx).map_err(|_| CffError::Malformed)?;
                let v = *self.transient.get(slot).ok_or(CffError::Malformed)?;
                self.stack.push(v);
            }
            0x0C16 => {
                // ifelse: s1 s2 v1 v2 → s1<=s2 ? v1 : v2
                let v2 = pop(&mut self.stack)?;
                let v1 = pop(&mut self.stack)?;
                let s2 = pop(&mut self.stack)?;
                let s1 = pop(&mut self.stack)?;
                self.stack.push(if s1 <= s2 { v1 } else { v2 });
            }
            0x0C18 => {
                let b = pop(&mut self.stack)?;
                let a = pop(&mut self.stack)?;
                self.stack.push(a.saturating_mul(b));
            }
            0x0C1B => {
                let a = pop(&mut self.stack)?;
                if a < 0 {
                    return Err(CffError::Malformed);
                }
                self.stack.push(integer_sqrt(a));
            }
            0x0C1C => {
                let a = pop(&mut self.stack)?;
                self.stack.push(a);
                self.stack.push(a);
            }
            0x0C1D => {
                let b = pop(&mut self.stack)?;
                let a = pop(&mut self.stack)?;
                self.stack.push(b);
                self.stack.push(a);
            }
            0x0C1E => {
                // index: n index → 栈顶第 n 项（0 = 栈顶）的副本
                let n = pop(&mut self.stack)?;
                let n = usize::try_from(n).map_err(|_| CffError::Malformed)?;
                let at = self
                    .stack
                    .len()
                    .checked_sub(1 + n)
                    .ok_or(CffError::Malformed)?;
                let v = *self.stack.get(at).ok_or(CffError::Malformed)?;
                self.stack.push(v);
            }
            _ => return Err(CffError::Unsupported),
        }
        Ok(())
    }
}

/// 非负整数的平方根（牛顿法；只用于 `sqrt` 算子）。
fn integer_sqrt(v: i32) -> i32 {
    if v <= 0 {
        return 0;
    }
    let mut r = v;
    while r > v / r {
        r = (r + v / r) / 2;
    }
    r
}

/// 把一份 charstring 里的 subr 调用全部展开。
///
/// 输出的最后一个字节必须是 `endchar`（`14`）——否则说明这份 charstring 的结构超出
/// 我们的假设，宁可不子集也不写出半截字形。
fn desubroutinize(code: &[u8], local: &Index<'_>, global: &Index<'_>) -> Result<Vec<u8>, CffError> {
    if code.is_empty() {
        // 空 charstring 等价于空字形；补一个 endchar 让它合法。
        return Ok(vec![14]);
    }
    let mut t = Type2 {
        local,
        global,
        out: Vec::with_capacity(code.len()),
        stack: Vec::new(),
        transient: [0; 32],
        stems: 0,
        width_done: false,
        last_push: None,
    };
    t.run(code, 0)?;
    if t.out.last() != Some(&14) {
        return Err(CffError::Unsupported);
    }
    Ok(t.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_write_int_roundtrip_via_dictionary() {
        // 编码出来的整数必须能被同一个解析器读回（覆盖三档编码 + 边界）
        for v in [
            -1131, -500, -108, -107, -1, 0, 1, 107, 108, 500, 1131, 1132, 32767, -32768, 65535,
            -70000,
        ] {
            let mut d = Vec::new();
            write_int(&mut d, v);
            write_op(&mut d, op::FONT_BBOX);
            let entries = dict_entries(&d).expect("解析");
            assert_eq!(entries.len(), 1, "{v}");
            let back = decode_number(&d, &entries[0].operands).expect("解码");
            assert_eq!(back, vec![f64::from(v)], "{v} 的编码不可逆");
        }
    }

    #[test]
    fn test_rebuild_dict_keeps_untouched_operands_verbatim() {
        // FontMatrix 的实数（0.001）**不可**在 16.16 定点里精确表示；
        // 重建时必须原样搬运，只改我们点名的偏移。
        let mut d = Vec::new();
        write_int(&mut d, 111);
        write_op(&mut d, op::CHARSET);
        let matrix_start = d.len();
        // FontMatrix [0.001 0 0 0.001 0 0]：0.001 在 16.16 Fixed 里**不精确**，
        // 所以重建时这一段必须逐字节搬运。
        d.extend_from_slice(&[30, 0x0A, 0x00, 0x1F]); // BCD 实数 "0.001"
        for _ in 0..5 {
            write_int(&mut d, 0);
        }
        write_op(&mut d, 0x0C07); // FontMatrix (12 7)
        let matrix = d[matrix_start..].to_vec();
        let mut repl: BTreeMap<u16, Vec<i32>> = BTreeMap::new();
        repl.insert(op::CHARSET, vec![222]);
        let out = rebuild_dict(&d, &repl, &BTreeSet::new(), &[]).expect("重建");
        // charset 被换成 222，FontMatrix 那一段逐字节不变
        assert!(out.ends_with(&matrix), "未点名的操作数必须原样搬运");
        let entries = dict_entries(&out).expect("解析");
        assert_eq!(entries.len(), 2);
        assert_eq!(
            decode_number(&out, &entries[0].operands).expect("解码"),
            vec![222.0]
        );
    }

    #[test]
    fn test_write_index_offsets_and_items() {
        let a = b"abc".to_vec();
        let b = vec![0u8; 300];
        let items = [a.as_slice(), b.as_slice()];
        let idx = write_index(&items);
        let parsed = Index::new(&idx, false).expect("INDEX");
        assert_eq!(parsed.count(), 2);
        assert_eq!(parsed.get(0), Some(a.as_slice()));
        assert_eq!(parsed.get(1), Some(b.as_slice()));
        // 空 INDEX 是 2 字节，不是空切片
        assert_eq!(write_index(&[]), vec![0, 0]);
    }

    #[test]
    fn test_desubroutinize_inlines_local_subrs() {
        // local subr 0（bias 107 → 索引 -107）内容是 `4 5 rlineto`
        let local_items: [&[u8]; 1] = [&[139 + 4, 139 + 5, 5]];
        let local_idx = write_index(&local_items);
        let local = Index::new(&local_idx, false).expect("local");
        let empty = Index::new(&EMPTY_INDEX, false).expect("empty");
        // `-107 callsubr` + `endchar`
        let code = [28u8, 0xFF, 0x95, 10, 14];
        let out = desubroutinize(&code, &local, &empty).expect("展开");
        // subr 索引操作数被吃掉，subr 体被搬进来，endchar 保留
        assert_eq!(out, vec![139 + 4, 139 + 5, 5, 14]);
    }

    #[test]
    fn test_desubroutinize_rejects_dynamic_subr_index() {
        // `1 2 add callsubr`：栈顶是算出来的，展开后栈会多一个值 → 必须拒绝。
        let local_items: [&[u8]; 1] = [&[14]];
        let local_idx = write_index(&local_items);
        let local = Index::new(&local_idx, false).expect("local");
        let empty = Index::new(&EMPTY_INDEX, false).expect("empty");
        let code = [139 + 1, 139 + 2, 12, 10, 10, 14];
        assert_eq!(
            desubroutinize(&code, &local, &empty),
            Err(CffError::Unsupported)
        );
    }

    #[test]
    fn test_desubroutinize_copies_hintmask_bytes() {
        // 2 个 hstem（4 个操作数）→ stems=2 → hintmask 掩码 1 字节
        let empty = Index::new(&EMPTY_INDEX, false).expect("empty");
        let code = [
            139 + 1,
            139 + 2,
            139 + 3,
            139 + 4,
            1,           // hstem（2 个 stem）
            19,          // hintmask
            0b1010_0000, // 掩码（1 字节）
            14,
        ];
        let out = desubroutinize(&code, &empty, &empty).expect("展开");
        assert_eq!(out, code.to_vec(), "掩码字节必须原样复制");
    }
}
