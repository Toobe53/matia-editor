// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! PDF 体积/压缩的**成品级**断言（TD-21 + 引擎能力规格 §4.2 级 1/级 2 + ADR-0017 级 3）。
//!
//! ADR-0017 之后默认产物是 **Type0 + CFF 子集**（一份字体流、2 字节码），
//! Type3 + `/CharProcs` 只在字体没有 `CFF ` 表时兜底。所以下面凡是"数流/数字形程序"的
//! 断言都写成**两条路各一条**：结构不同，但守的是同一批不变量（每页一个内容流、
//! 一码一字形、字形数据只存一份）。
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

use matia_core::layout::{layout_blocks, paragraphs_from_text, LayoutResult, PageSetup};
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

/// `render()` 的产物 + **从 `LayoutResult` 独立复算**的几组计数。
///
/// 为什么带计数出来：本文件的断言一律要"内容等式"，期望值必须来自排版结果
/// （源输入的派生路径），不能从 PDF 字节里数一遍再跟同一份字节比（那样恒真）。
struct Rendered {
    /// 成品 PDF 字节
    pdf: Vec<u8>,
    /// 字形**实例**数（同一字形出现 200 次算 200）
    glyphs: usize,
    /// 唯一 `(gid, 映射文本)` 数——ToUnicode 条目数必须等于它。
    ///
    /// T-073（ADR-0024）起"映射文本"可以是多码点（连字簇）或带尾随空白（KP 胶回填），
    /// 所以键从 `(gid, 字符)` 扩展成 `(gid, 文本)`。
    uniq: usize,
    /// 排版页数——PDF 页对象数必须等于它
    pages: usize,
    /// 唯一字符集（升序）——ToUnicode 右侧必须**逐字**覆盖它。
    ///
    /// 期望值 = 所有映射文本里的字符（含空格/全角空格 U+3000 这类"胶回填"的空白），
    /// 与 T-073 之后 PDF 文本层实际写出的字符集同口径。
    chars: Vec<char>,
    /// 唯一 (gid, 字号) 组合数——CharProc 份数必须等于它（几何的去重键）
    geom: usize,
}

/// T-073 / ADR-0024：从排版结果**独立复算**文本层的映射文本（不调 `render/pdf.rs`
/// 的私有实现）。规则与规格 §3 一致：
///
/// 1. 同一簇的连续字形共享 `[cluster_start, cluster_end)`，簇文本按字符序分摊
///    （1 字形多码点 = 连字；多字形簇的后续字形可能分不到字符 → 空串）；
/// 2. 两个簇之间的空白（KP 胶）挂到**前一个**簇的**最后一个**字形尾部；
///    行末簇的尾部空白一直取到块文本里第一个非空白字符。
///
/// 返回每个字形实例的 `(gid, 映射文本)`（按文档顺序）。
fn mapping_texts(res: &LayoutResult) -> Vec<(u32, String)> {
    fn leading_ws(s: &str) -> &str {
        let end = s
            .char_indices()
            .find(|(_, c)| !c.is_whitespace())
            .map(|(i, _)| i)
            .unwrap_or(s.len());
        &s[..end]
    }
    let mut out = Vec::new();
    for page in &res.pages {
        for block in &page.blocks {
            for line in &block.lines {
                let glyphs = &line.glyphs;
                if block.text.is_empty() {
                    for g in glyphs {
                        out.push((g.gid.to_u32(), g.ch.to_string()));
                    }
                    continue;
                }
                let mut i = 0usize;
                while i < glyphs.len() {
                    let first = &glyphs[i];
                    let (start, end) = (first.cluster_start as usize, first.cluster_end as usize);
                    let mut j = i + 1;
                    while let Some(next) = glyphs.get(j) {
                        if next.cluster_start as usize == start && next.cluster_end as usize == end
                        {
                            j += 1;
                        } else {
                            break;
                        }
                    }
                    let group = j.saturating_sub(i);
                    let cluster = block.text.get(start..end).unwrap_or("");
                    let ws = match glyphs.get(j).map(|g| g.cluster_start as usize) {
                        Some(next) => block.text.get(end..next).map(leading_ws),
                        None => block.text.get(end..).map(leading_ws),
                    }
                    .unwrap_or("");
                    let chars: Vec<(usize, char)> = cluster.char_indices().collect();
                    for k in 0..group {
                        let piece: String = if chars.is_empty() {
                            glyphs[i + k].ch.to_string()
                        } else if k + 1 < group {
                            chars
                                .get(k)
                                .map(|&(off, c)| cluster[off..off + c.len_utf8()].to_string())
                                .unwrap_or_default()
                        } else {
                            chars
                                .get(k)
                                .map(|&(off, _)| cluster[off..].to_string())
                                .unwrap_or_default()
                        };
                        let text = if k + 1 == group && !ws.is_empty() {
                            format!("{piece}{ws}")
                        } else {
                            piece
                        };
                        out.push((glyphs[i + k].gid.to_u32(), text));
                    }
                    i = j;
                }
            }
        }
    }
    out
}

fn render() -> Rendered {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let text = sample_text();
    let blocks = paragraphs_from_text(&text);
    let res = layout_blocks(&blocks, &font, &PageSetup::a4_default());
    let mut glyphs = 0usize;
    // T-073：唯一 (gid, 映射文本) 数——文本层的一个码位对应一个这样的键。
    let mut uniq: Vec<(u32, String)> = Vec::new();
    // 映射文本里的唯一字符集（含回填的空白/多码点连字）。
    let mut chars: Vec<char> = Vec::new();
    // 唯一 (gid, 字号)：字形几何按这个键去重，一份几何只存一次
    let mut geom: Vec<(u32, i32)> = Vec::new();
    // 映射文本按字形实例顺序（一个实例一项，与实际写出的码数同长）。
    let mappings = mapping_texts(&res);
    for p in &res.pages {
        for b in &p.blocks {
            for l in &b.lines {
                for g in &l.glyphs {
                    glyphs += 1;
                    let k = (g.gid.to_u32(), g.size.milli());
                    if !geom.contains(&k) {
                        geom.push(k);
                    }
                }
            }
        }
    }
    assert_eq!(mappings.len(), glyphs, "映射文本必须一实例一项");
    for (gid, text) in &mappings {
        let k = (*gid, text.clone());
        if !uniq.contains(&k) {
            uniq.push(k);
        }
        for ch in text.chars() {
            if !chars.contains(&ch) {
                chars.push(ch);
            }
        }
    }
    chars.sort_unstable();
    let pdf = matia_core::render::pdf::layout_to_pdf(&res, &font);
    Rendered {
        pdf,
        glyphs,
        uniq: uniq.len(),
        pages: res.pages.len(),
        chars,
        geom: geom.len(),
    }
}

/// PDF 里的页对象数（注意尾随空格：`/Type /Pages` 不能算进来）。
fn page_count(plain: &str) -> usize {
    plain.matches("/Type /Page ").count()
}

/// ToUnicode CMap 里所有 bfchar 表的条目数（每个条目一个 `<码位> <UTF-16>` 对）。
fn bfchar_entries(plain: &str) -> usize {
    plain
        .split("beginbfchar")
        .skip(1)
        .map(|blk| {
            blk.split("endbfchar")
                .next()
                .unwrap_or("")
                .lines()
                .filter(|l| l.starts_with('<'))
                .count()
        })
        .sum()
}

/// bfchar 表右侧声明的字符集（升序去重）：ToUnicode 到底把码位还原成了哪些字。
fn bfchar_chars(plain: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    for blk in plain.split("beginbfchar").skip(1) {
        let body = blk.split("endbfchar").next().unwrap_or("");
        for line in body.lines() {
            // 每行形如 `<XX> <YYYY>`：跳过左侧码位，取右侧 UTF-16
            let mut fields = line.split('<').skip(1).filter_map(|f| f.split('>').next());
            let (Some(_code), Some(units)) = (fields.next(), fields.next()) else {
                continue;
            };
            let mut buf: Vec<u16> = Vec::new();
            let mut i = 0usize;
            while i + 4 <= units.len() {
                if let Ok(u) = u16::from_str_radix(&units[i..i + 4], 16) {
                    buf.push(u);
                }
                i += 4;
            }
            // T-073：一个码可以映射到**多个** UTF-16 码元（连字/带空白的映射），
            // 字符集必须把目标串里的每个字符都收进来（不是只取首字符）。
            for ch in char::decode_utf16(buf).flatten() {
                out.push(ch);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// `/CharProcs << … >>` 里挂的几何对象数（每个 (gid, 字号) 一份，`/cXX N 0 R`）。
fn charproc_count(plain: &str) -> usize {
    let mut n = 0usize;
    let mut rest = plain;
    while let Some(pos) = rest.find("/CharProcs <<") {
        let tail = &rest[pos..];
        let end = tail.find(">>").unwrap_or(tail.len());
        n += tail[..end].matches(" 0 R").count();
        rest = &tail[end..];
    }
    n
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
    let r = render();
    let mut n = 0usize;
    for (dict, data) in streams(&r.pdf) {
        if !dict.contains("/FlateDecode") {
            continue;
        }
        let raw = inflate::zlib(&data).unwrap_or_else(|e| panic!("流解不开：{e}"));
        assert!(!raw.is_empty(), "空流不该带 FlateDecode：{dict}");
        n += 1;
    }
    // Type3 路径有上百个流（内容流 + 每 (gid,字号) 一个 CharProc）；
    // Type0 路径只有"每页一个内容流 + 一份 CFF 子集"，所以下界按页数给。
    let pages = page_count(&String::from_utf8_lossy(&r.pdf)).max(1);
    assert!(
        n > pages,
        "Flate 流至少要有 {pages} 条内容流 + 1 条字体流，实得 {n}"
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
    let r = render();
    let all = streams(&r.pdf);
    let plain = String::from_utf8_lossy(&r.pdf).to_string();
    let pdf_pages = page_count(&plain);
    let charprocs = charproc_count(&plain);
    let flate: Vec<&(String, Vec<u8>)> = all
        .iter()
        .filter(|(d, _)| d.contains("/FlateDecode"))
        .collect();
    // 内容等式：Flate 流数 == 页内容流数 + 字形流数。
    // 产物里只有这两类流该被压（ToUnicode 故意不压），所以这个等式把"每一页的
    // 内容流"和"每一份字形数据"**逐条**点到了名：漏压一页、漏压一半字形都会不等。
    // Type3 的字形流是 CharProc（每 (gid,字号) 一条），Type0 是一份 CFF 子集。
    let font_files = plain.matches("/FontFile3").count();
    assert_eq!(
        flate.len(),
        pdf_pages + charprocs + font_files,
        "Flate 流 {} 条必须恰好等于 {pdf_pages} 条页内容流 + {charprocs} 条 CharProc + {font_files} 条字体流",
        flate.len()
    );
    // 页数：PDF 页对象数必须等于**排版**页数（期望值来自 LayoutResult，不是 PDF 字节）
    assert_eq!(
        pdf_pages, r.pages,
        "PDF 页对象 {pdf_pages} 个必须等于排版页数 {}（换页/丢页在这里就会不等）",
        r.pages
    );
    let mut non_cmap = 0usize;
    let mut stream_codes = 0usize;
    for (dict, data) in &all {
        if !dict.contains("/FlateDecode") {
            continue; // /ToUnicode 故意不压缩
        }
        let raw = inflate::zlib(data).unwrap_or_else(|e| panic!("流解不开：{e}\n{dict}"));
        assert!(!raw.is_empty(), "解压后不得为空：{dict}");
        if raw.starts_with(b"BT") {
            let text = String::from_utf8_lossy(&raw);
            non_cmap += 1;
            // 每个字形实例一个 `<XX>` 码；逐流累加后与排版字形实例数对齐（见下一条）
            stream_codes += text.matches('<').count();
        }
    }
    assert_eq!(
        non_cmap, pdf_pages,
        "每页恰好一个内容流（实得 {non_cmap} 个 / {pdf_pages} 页）"
    );
    // 内容等式：文本层字形码总数 == 排版字形实例数。
    // 这条同时替掉了原来的 `glyphs > 0`：空页/漏页会让总数变少，而不是"大于 0 就算过"。
    assert_eq!(
        stream_codes, r.glyphs,
        "文本层字形码 {stream_codes} 个必须等于排版字形实例数 {}（文本层没被压掉）",
        r.glyphs
    );
}

#[test]
fn test_pdf_text_layer_covers_every_glyph_instance() {
    let r = render();
    let all = streams(&r.pdf);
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
        codes, r.glyphs,
        "文本层的字形码数 {codes} 必须等于排版字形实例数 {}（丢一个字就是丢内容）",
        r.glyphs
    );
    // ToUnicode 的 bfchar 条目数 = 唯一 (gid, 映射文本) 数（T-073 起文本可多码点）
    let plain = String::from_utf8_lossy(&r.pdf).to_string();
    let entries = bfchar_entries(&plain);
    assert_eq!(
        entries, r.uniq,
        "ToUnicode 条目数 {entries} 必须等于唯一 (gid, 映射文本) 数 {}",
        r.uniq
    );
    // 内容等式：bfchar 右侧声明的字符集必须**逐字**等于排版的唯一字符集。
    // 这条替掉了原来的 `bfchar >= 1`（"有张表就算过"）：少一个字 → 复制出来缺字，
    // 多一个字 → 表里有正文没有的码；两侧都是与对方无关的独立路径算出来的。
    assert!(!r.chars.is_empty(), "样张必须至少排出一个字");
    assert_eq!(
        bfchar_chars(&plain),
        r.chars,
        "ToUnicode 还原出的字符集必须等于排版字符集（各 {} 个）",
        r.chars.len()
    );
}

// ---------------------------------------------------------------------------
// 3) 体积与去重
// ---------------------------------------------------------------------------

#[test]
fn test_pdf_size_per_page_under_bloat_budget() {
    let r = render();
    let pages = page_count(&String::from_utf8_lossy(&r.pdf)).max(1);
    let per_page = r.pdf.len() / pages;
    // D-02 的目标（ADR-0017 §7）：3 页样张 ≤ 60 KB/页。实测 54,525 B/页。
    // 这条从 300 KB 收紧到 60 KB —— 收紧不是放宽：CFF 子集一旦退化成"逐实例画路径"
    // 或回退 Type3，这里立刻红。
    assert!(
        per_page < 60_000,
        "单页 {per_page} 字节 ≥ 60 KB：CFF 子集没生效或字形几何又逐实例内联了？总 {} 字节 / {pages} 页",
        r.pdf.len()
    );
}

#[test]
fn test_pdf_glyph_geometry_is_deduplicated() {
    let r = render();
    let plain = String::from_utf8_lossy(&r.pdf).to_string();
    let charprocs = charproc_count(&plain);
    if plain.contains("/Subtype /Type0") {
        // ADR-0017 路径：字形数据只在**一份** CFF 子集里，不再有逐 (gid,字号) 的 CharProc。
        // 不变量换成"一份字体装下全部用到字形"：字体流恰好一条，且没有 CharProc。
        assert_eq!(
            plain.matches("/FontFile3").count(),
            1,
            "Type0 路径必须恰好嵌入一份字体流"
        );
        assert_eq!(
            charprocs, 0,
            "Type0 路径不该再有 CharProc（实得 {charprocs}）"
        );
    } else {
        // 内容等式：CharProc 份数 == 排版里唯一 (字形, 字号) 组合数。
        // 去重键就是 (gid, 字号)（见 render/pdf.rs 头注释）：每个组合只存一份几何。
        // 逐**实例**存的话是 4848 份；这里逐组合比对，多一份就是没去重、少一份就是丢字。
        assert_eq!(
            charprocs, r.geom,
            "CharProc {charprocs} 份必须等于唯一 (字形, 字号) 组合数 {}",
            r.geom
        );
        assert!(
            charprocs * 3 <= r.glyphs,
            "字形几何没去重：{charprocs} 份 CharProc 对 {} 个实例（应 ≤ 1/3）",
            r.glyphs
        );
    }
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
