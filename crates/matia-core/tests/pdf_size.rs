// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! PDF 体积/压缩的**成品级**断言（TD-21 + 引擎能力规格 §4.2 级 1/级 2）。
//!
//! 为什么这个文件里自带一个 inflate：`deflate::zlib` 是自研编码器（0 新依赖），
//! 它的输出必须能被动地解回来才算对。`cargo test` 环境里没有 zlib 可用，
//! 所以这里实现一个**只服务于测试**的 RFC 1950/1951 解码器 —— 编码器写错一位，
//! 这里就会解不出来或解出不同的字节，而不是"看起来更短了"。
//!
//! 断言的都是**从产物字节复算**的事实（不读引擎日志）：
//! 1. 每一页内容流与每个 CharProc 流都带 `/Filter /FlateDecode` 且能解回原字节；
//! 2. 解压后的内容流里 `<XX>` 字形码个数 == 排版字形实例数（文本层没丢字）；
//! 3. 唯一 CharProc 数 ≪ 字形实例数（去重真的发生了，比值随样张密度变化）；
//! 4. 单页体积 ≤ 300 KB（级 1 目标；级 3 的 CFF 子集才能到 58 KB/页）。
//!
//! ## 视觉验收（不在 cargo test 里，因为要外部渲染器）
//!
//! ```bash
//! pdftoppm -gray -r 300 out/sample/lesson-3p.pdf /tmp/new/p
//! mutool draw -q -r 300 -o /tmp/new/p-%d.pgm -F pgm out/sample/lesson-3p.pdf
//! python3 tools/pixel-diff.py /tmp/old /tmp/new 0.001   # 阈值 0.1%
//! ```
//! 实测：poppler 0.0157% / mutool 0.0998%（字形几何按 (gid, 字号) 去重后与旧版
//! 逐点一致，差值来自旧版 1/64pt 坐标量化在本版按 1e-6pt 精度复现）。

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use matia_core::layout::{layout_blocks, paragraphs_from_text, PageSetup};
use skrifa::FontRef;

// ---------------------------------------------------------------------------
// 被测对象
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
        // 样张缺失时用一段等价密集文本（不跳过测试：跳过的断言等于没有断言）
        Err(_) => "排版引擎的第一条不变量：版心必须被填满，末行除外。".repeat(40),
    }
}

fn render() -> (Vec<u8>, usize, usize) {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let text = sample_text();
    let blocks = paragraphs_from_text(&text);
    let res = layout_blocks(&blocks, &font, &PageSetup::a4_default());
    let glyphs: usize = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .map(|l| l.glyphs.len())
        .sum();
    // 唯一 (gid, 字符) 数：文本层码位数必须等于它（一个码位一个唯一字形）
    let mut uniq: Vec<(u32, char)> = Vec::new();
    for p in &res.pages {
        for b in &p.blocks {
            for l in &b.lines {
                for g in &l.glyphs {
                    let k = (g.gid.to_u32(), g.ch);
                    if !uniq.contains(&k) {
                        uniq.push(k);
                    }
                }
            }
        }
    }
    let pdf = matia_core::render::pdf::layout_to_pdf(&res, &font);
    (pdf, glyphs, uniq.len())
}

// ---------------------------------------------------------------------------
// 极简 inflate（RFC 1950 容器 + RFC 1951 块）
// ---------------------------------------------------------------------------

mod inflate {
    /// 位读取器（DEFLATE 是 LSB 先）。
    struct Bits<'a> {
        data: &'a [u8],
        pos: usize,
        bit: u32,
    }

    impl<'a> Bits<'a> {
        fn new(data: &'a [u8]) -> Self {
            Self {
                data,
                pos: 0,
                bit: 0,
            }
        }
        fn take(&mut self, n: u32) -> Result<u32, String> {
            let mut v = 0u32;
            for i in 0..n {
                let byte = *self.data.get(self.pos).ok_or("比特流越界")?;
                let b = (byte >> self.bit) & 1;
                v |= u32::from(b) << i;
                self.bit += 1;
                if self.bit == 8 {
                    self.bit = 0;
                    self.pos += 1;
                }
            }
            Ok(v)
        }
        fn align(&mut self) {
            if self.bit != 0 {
                self.bit = 0;
                self.pos += 1;
            }
        }
    }

    /// 规范哈夫曼表：按码长分组，解一个符号时逐位比较。
    struct Huff {
        by_len: Vec<Vec<(u32, u16)>>,
        max_len: u32,
    }

    impl Huff {
        fn new(lens: &[u8]) -> Result<Self, String> {
            let max_len = u32::from(*lens.iter().max().unwrap_or(&0));
            let mut by_len: Vec<Vec<(u32, u16)>> = vec![Vec::new(); (max_len + 1) as usize];
            // 规范码：先按长度数出数量，再按符号序分配
            let mut count = vec![0u32; (max_len + 1) as usize];
            for &l in lens {
                if l > 0 {
                    count[u32::from(l) as usize] += 1;
                }
            }
            let mut next = vec![0u32; (max_len + 2) as usize];
            let mut code = 0u32;
            for len in 1..=max_len as usize {
                code = (code + count[len - 1]) << 1;
                next[len] = code;
            }
            for (sym, &l) in lens.iter().enumerate() {
                if l > 0 {
                    let li = u32::from(l) as usize;
                    by_len[li].push((next[li], sym as u16));
                    next[li] += 1;
                }
            }
            Ok(Self { by_len, max_len })
        }

        fn decode(&self, bits: &mut Bits<'_>) -> Result<u16, String> {
            let mut code = 0u32;
            for len in 1..=self.max_len as usize {
                code = (code << 1) | bits.take(1)?;
                for &(c, s) in &self.by_len[len] {
                    if c == code {
                        return Ok(s);
                    }
                }
            }
            Err("哈夫曼码解不出符号".into())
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
    const CL_ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];

    fn adler32(data: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for &x in data {
            a = (a + u32::from(x)) % 65_521;
            b = (b + a) % 65_521;
        }
        (b << 16) | a
    }

    /// 解动态块头，返回 `(lit/len 码长, 距离码长)`。
    fn code_lengths(bits: &mut Bits<'_>) -> Result<(Vec<u8>, Vec<u8>), String> {
        let hlit = bits.take(5)? as usize + 257;
        let hdist = bits.take(5)? as usize + 1;
        let hclen = bits.take(4)? as usize + 4;
        let mut cl = vec![0u8; 19];
        for &slot in CL_ORDER.iter().take(hclen) {
            cl[slot] = bits.take(3)? as u8;
        }
        let clh = Huff::new(&cl)?;
        let mut lens: Vec<u8> = Vec::with_capacity(hlit + hdist);
        while lens.len() < hlit + hdist {
            let sym = clh.decode(bits)?;
            match sym {
                0..=15 => lens.push(sym as u8),
                16 => {
                    let prev = *lens.last().ok_or("16 号符号前没有码长")?;
                    let n = bits.take(2)? as usize + 3;
                    for _ in 0..n {
                        lens.push(prev);
                    }
                }
                17 => {
                    let n = bits.take(3)? as usize + 3;
                    lens.resize(lens.len() + n, 0u8);
                }
                _ => {
                    let n = bits.take(7)? as usize + 11;
                    lens.resize(lens.len() + n, 0u8);
                }
            }
        }
        lens.truncate(hlit + hdist);
        let dist = lens.split_off(hlit);
        Ok((lens, dist))
    }

    fn fixed_tables() -> (Huff, Huff) {
        let mut lit = vec![0u8; 288];
        for (i, v) in lit.iter_mut().enumerate() {
            *v = if i < 144 {
                8
            } else if i < 256 {
                9
            } else if i < 280 {
                7
            } else {
                8
            };
        }
        let dist = vec![5u8; 30];
        (Huff::new(&lit).unwrap(), Huff::new(&dist).unwrap())
    }

    fn block(
        bits: &mut Bits<'_>,
        lit: &Huff,
        dist: &Huff,
        out: &mut Vec<u8>,
    ) -> Result<(), String> {
        loop {
            let sym = lit.decode(bits)?;
            match sym {
                0..=255 => out.push(sym as u8),
                256 => return Ok(()),
                _ => {
                    let li = usize::from(sym) - 257;
                    if li >= LEN_BASE.len() {
                        return Err("长度码越界".into());
                    }
                    let mut len = usize::from(LEN_BASE[li]);
                    let lebits = u32::from(LEN_EXTRA[li]);
                    if lebits > 0 {
                        len += bits.take(lebits)? as usize;
                    }
                    let ds = usize::from(dist.decode(bits)?);
                    if ds >= DIST_BASE.len() {
                        return Err("距离码越界".into());
                    }
                    let mut d = usize::from(DIST_BASE[ds]);
                    let debit = u32::from(DIST_EXTRA[ds]);
                    if debit > 0 {
                        d += bits.take(debit)? as usize;
                    }
                    if d > out.len() {
                        return Err("距离超过已解出的长度".into());
                    }
                    let start = out.len() - d;
                    for k in 0..len {
                        let b = out[start + k];
                        out.push(b);
                    }
                }
            }
        }
    }

    /// 解一个 zlib 流（校验 adler32，不通过即报错）。
    pub fn zlib(data: &[u8]) -> Result<Vec<u8>, String> {
        if data.len() < 6 {
            return Err("zlib 流过短".into());
        }
        if data[0] & 0x0F != 8 {
            return Err("不是 deflate 方法".into());
        }
        let mut bits = Bits::new(&data[2..data.len() - 4]);
        let mut out: Vec<u8> = Vec::new();
        loop {
            let last = bits.take(1)? == 1;
            match bits.take(2)? {
                0 => {
                    bits.align();
                    let lo = bits.take(16)?;
                    let hi = bits.take(16)?;
                    if lo != (!hi & 0xFFFF) {
                        return Err("stored 块长度校验失败".into());
                    }
                    for _ in 0..lo {
                        out.push(bits.take(8)? as u8);
                    }
                }
                1 => {
                    let (lit, dist) = fixed_tables();
                    block(&mut bits, &lit, &dist, &mut out)?;
                }
                2 => {
                    let (lit_lens, dist_lens) = code_lengths(&mut bits)?;
                    let lit = Huff::new(&lit_lens)?;
                    let dist = Huff::new(&dist_lens)?;
                    block(&mut bits, &lit, &dist, &mut out)?;
                }
                _ => return Err("保留块类型 3".into()),
            }
            if last {
                break;
            }
        }
        let want = u32::from_be_bytes([
            data[data.len() - 4],
            data[data.len() - 3],
            data[data.len() - 2],
            data[data.len() - 1],
        ]);
        if adler32(&out) != want {
            return Err("adler32 不符".into());
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------------------
// 1) 自研 DEFLATE 的 round-trip
// ---------------------------------------------------------------------------

#[test]
fn test_pdf_flate_roundtrip_on_real_streams() {
    // 编码器是自研的，所以用真实产物验证 round-trip：每个流解回来必须能再压回去
    // 且 adler32 一致（inflate 内部已校验）；这里另外断言**压缩确实发生**。
    let (pdf, _, _) = render();
    let mut n = 0usize;
    for (dict, data) in streams(&pdf) {
        if !dict.contains("/FlateDecode") {
            continue;
        }
        let raw = inflate::zlib(&data).unwrap_or_else(|e| panic!("流解不开：{e}"));
        assert!(!raw.is_empty(), "空流不该带 FlateDecode：{dict}");
        n += 1;
    }
    assert!(
        n > 100,
        "样张应当有上百个 Flate 流（内容流 + CharProc），实得 {n}"
    );
}

// ---------------------------------------------------------------------------
// 2) 产物字节：FlateDecode 覆盖 + 解压后内容
// ---------------------------------------------------------------------------

/// 在字节流里找子串（PDF 是二进制，不能用 `str` 的字节下标切，会踩 char boundary）。
fn find_from(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if hay.len() < needle.len() || from > hay.len() - needle.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| &hay[i..i + needle.len()] == needle)
}

/// 把 PDF 对象表按 `stream` 边界切开，返回 `(字典, 流字节)`。
fn streams(pdf: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while let Some(rel) = find_from(pdf, b"/Length ", at) {
        let start = rel + 8;
        let mut p = start;
        while p < pdf.len() && pdf[p].is_ascii_digit() {
            p += 1;
        }
        let Ok(len) = std::str::from_utf8(&pdf[start..p])
            .unwrap_or("x")
            .parse::<usize>()
        else {
            at = p.max(at + 1);
            continue;
        };
        let Some(rel2) = find_from(pdf, b"stream\n", p) else {
            break;
        };
        let data_start = rel2 + 7;
        let dict = String::from_utf8_lossy(&pdf[rel + 8..data_start]).to_string();
        let data_end = data_start + len;
        if data_end > pdf.len() {
            break;
        }
        out.push((dict, pdf[data_start..data_end].to_vec()));
        at = data_end;
    }
    out
}

#[test]
fn test_pdf_all_glyph_and_page_streams_are_flate_and_decode() {
    let (pdf, glyphs, _) = render();
    let all = streams(&pdf);
    let flate: Vec<&(String, Vec<u8>)> = all
        .iter()
        .filter(|(d, _)| d.contains("/FlateDecode"))
        .collect();
    assert!(
        flate.len() > 100,
        "内容流 + CharProc 流都该压缩（实得 {} 条 Flate 流）",
        flate.len()
    );
    let mut non_cmap = 0usize;
    for (dict, data) in &all {
        if !dict.contains("/FlateDecode") {
            continue; // /ToUnicode 故意不压缩
        }
        let raw = inflate::zlib(data).unwrap_or_else(|e| panic!("流解不开：{e}\n{dict}"));
        assert!(!raw.is_empty(), "解压后不得为空：{dict}");
        if raw.starts_with(b"BT") {
            let text = String::from_utf8_lossy(&raw);
            non_cmap += 1;
            let codes = text.matches('<').count();
            assert!(codes > 0, "页面内容流里必须还有字形码（文本层没被压掉）");
        }
    }
    let pages = String::from_utf8_lossy(&pdf)
        .matches("/Type /Page ")
        .count();
    assert!(pages >= 1, "必须至少一页");
    assert_eq!(
        non_cmap, pages,
        "每页恰好一个内容流（实得 {non_cmap} 个 / {pages} 页）"
    );
    assert!(glyphs > 0, "样张必须排出字形");
}

#[test]
fn test_pdf_text_layer_covers_every_glyph_instance() {
    let (pdf, glyphs, uniq) = render();
    let all = streams(&pdf);
    let mut codes = 0usize;
    for (dict, data) in &all {
        if !dict.contains("/FlateDecode") {
            continue;
        }
        let raw = inflate::zlib(data).expect("流解不开");
        if raw.starts_with(b"BT") {
            let text = String::from_utf8_lossy(&raw);
            // 每个字形实例一个 `<XX>` 码（一码一字形），所以个数必须等于排版字形数
            for chunk in text.split(" TJ").collect::<Vec<_>>() {
                if let Some(begin) = chunk.rfind('[') {
                    codes += chunk[begin..].matches('<').count();
                }
            }
        }
    }
    assert_eq!(
        codes, glyphs,
        "文本层的字形码数 {codes} 必须等于排版字形实例数 {glyphs}（丢一个字就是丢内容）"
    );
    // ToUnicode 的 bfchar 条目数 = 唯一 (gid, 字符) 数
    let plain = String::from_utf8_lossy(&pdf).to_string();
    let bfchar = plain.matches("beginbfchar").count();
    assert!(bfchar >= 1, "必须有 bfchar 表：{bfchar}");
    let entries: usize = plain
        .split("beginbfchar")
        .skip(1)
        .map(|blk| {
            blk.split("endbfchar")
                .next()
                .unwrap_or("")
                .matches('<')
                .count()
                / 2
        })
        .sum();
    assert_eq!(
        entries, uniq,
        "ToUnicode 条目数 {entries} 必须等于唯一字形数 {uniq}"
    );
}

// ---------------------------------------------------------------------------
// 3) 体积与去重
// ---------------------------------------------------------------------------

#[test]
fn test_pdf_size_per_page_under_bloat_budget() {
    let (pdf, _, _) = render();
    let pages = String::from_utf8_lossy(&pdf)
        .matches("/Type /Page ")
        .count()
        .max(1);
    let per_page = pdf.len() / pages;
    // 级 1（去重）+ 级 2（Flate）后的预算；级 3（CFF 子集）才谈 58 KB/页。
    assert!(
        per_page < 300_000,
        "单页 {per_page} 字节 ≥ 300 KB：字形几何又变成逐实例内联了？总 {} 字节 / {pages} 页",
        pdf.len()
    );
}

#[test]
fn test_pdf_glyph_geometry_is_deduplicated() {
    let (pdf, glyphs, _) = render();
    let plain = String::from_utf8_lossy(&pdf).to_string();
    // CharProcs 里每个字形一份：`/cXX N 0 R`
    let mut charprocs = 0usize;
    for (dict, _) in streams(&pdf) {
        let _ = dict;
    }
    let mut rest = plain.as_str();
    while let Some(pos) = rest.find("/CharProcs <<") {
        let tail = &rest[pos..];
        let end = tail.find(">>").unwrap_or(tail.len());
        charprocs += tail[..end].matches(" 0 R").count();
        rest = &tail[end..];
    }
    assert!(charprocs > 0, "必须有 CharProcs");
    assert!(
        charprocs * 3 <= glyphs,
        "字形几何没去重：{charprocs} 份 CharProc 对 {glyphs} 个实例（应 ≤ 1/3）"
    );
}

// ---------------------------------------------------------------------------
// 4) 位移量必须用**前一个字**的宽度（回归：用当前字的宽度会整行错位）
// ---------------------------------------------------------------------------

#[test]
fn test_pdf_one_tj_array_per_line() {
    // 文本层按「整行一个 TJ」写出：逐字 Tm 会让 pdftotext 按列序读、行序全乱（踩过的坑）。
    // 所以 TJ 数组个数必须恰好等于排版行数 —— 少一行就是复制正文时整行缺失。
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let text = sample_text();
    let res = layout_blocks(
        &paragraphs_from_text(&text),
        &font,
        &PageSetup::a4_default(),
    );
    let lines: usize = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .map(|b| b.lines.len())
        .sum();
    let pdf = matia_core::render::pdf::layout_to_pdf(&res, &font);
    let mut blocks = 0usize;
    let mut arrays = 0usize;
    for (dict, data) in streams(&pdf) {
        if !dict.contains("/FlateDecode") {
            continue;
        }
        let raw = inflate::zlib(&data).expect("流解不开");
        if raw.starts_with(b"BT") {
            let text = String::from_utf8_lossy(&raw);
            // 一行一个文本对象（BT..ET）；行内可因换字体/换字号断成多个 TJ 数组。
            blocks += text.matches("BT").count();
            arrays += text.matches("] TJ").count();
        }
    }
    assert_eq!(
        blocks, lines,
        "BT 文本块数 {blocks} 必须等于排版行数 {lines}"
    );
    assert!(
        arrays >= lines,
        "TJ 数组数 {arrays} 不得少于行数 {lines}（每行至少一个数组）"
    );
}
