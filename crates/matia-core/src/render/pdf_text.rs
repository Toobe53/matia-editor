// SPDX-License-Identifier: Apache-2.0
//! PDF 文本层：不可见 Type3 字体 + ToUnicode，让轮廓版 PDF 可检索/可复制。
//!
//! 为什么先用 Type3 而不是字体子集：
//! - 字形视觉仍由轮廓路径提供（保证与 SVG/HTML 逐点一致）；
//! - 文本层只需"字符码 + 宽度 + Unicode 映射"，每个字形 2 个数字，体积可忽略；
//! - 真正的 CFF 子集嵌入（可把 100 页从 67MB 降到 ~1MB）是独立的一步，见 TD-08。
#![deny(missing_docs)]

use crate::geom::Length;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// 一个已用的字形：码位、宽度、对应字符。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextGlyph {
    /// 所属字体仓（Type3 单字节码位只有 256 格，字形多于 255 时必须分仓）
    pub bank: u8,
    /// 仓内字符码（1..=255）
    pub code: u8,
    /// 字符码对应的原始 gid（用于查宽度）
    pub gid: u16,
    /// 步进（1/1000pt，字号为 1pt 时即 1/1000 em）
    pub advance: Length,
    /// 对应的 Unicode 字符
    pub ch: char,
}

/// 文本层构建器。
/// 每个 Type3 字体仓最多容纳的字符码数（0 保留，1..=255）。
///
/// **这是 3 页样张才暴露的坑**：单字节码位只有 256 格，不同字形超过 255 个时
/// 会回绕覆写，ToUnicode 串字（实测 575 字形 → 保真 65.5%）。
pub const CODES_PER_BANK: usize = 255;

/// 文本层：把用到的字形分配到若干 Type3 字体仓（每仓最多 255 个码位）。
#[derive(Debug, Default)]
pub struct TextLayer {
    /// 仓号 → (字符码 → 字形)
    banks: BTreeMap<u8, BTreeMap<u8, TextGlyph>>,
    /// 已登记的 gid → (bank, code)，保证同一字形复用同一码
    by_key: BTreeMap<(u16, char), (u8, u8)>,
    /// 当前仓号与仓内游标
    cur_bank: u8,
    next_code: u16,
}

impl TextLayer {
    /// 新建空文本层。
    pub fn new() -> Self {
        Self {
            banks: BTreeMap::new(),
            by_key: BTreeMap::new(),
            cur_bank: 0,
            next_code: 1,
        }
    }

    /// 登记一个字形，返回 `(仓号, 仓内字符码)`；同一 gid 永远复用同一对。
    ///
    /// `advance` 必须是**以 em 为单位的千分值**（全角字 1000、半角 500），
    /// 不是 pt —— Type3 的 `/Widths` 与 `d0` 都用 1/1000 em。
    ///
    /// 关键：一仓满 255 个字形就**开新仓**，绝不回绕覆写。
    /// 旧实现回绕覆写导致 3 页样张（575 个不同字形）文本层保真只有 65.5%。
    pub fn intern(&mut self, gid: u16, advance: Length, ch: char) -> (u8, u8) {
        // 键必须含字符：一个 gid 可能映射多个 Unicode（如 `-` 与 `−`），
        // 只按 gid 去重会让后出现的字符静默沿用先登记的码，提取时串字。
        if let Some(&(bank, code)) = self.by_key.get(&(gid, ch)) {
            return (bank, code);
        }
        if self.next_code as usize > CODES_PER_BANK {
            self.cur_bank = self.cur_bank.saturating_add(1);
            self.next_code = 1;
        }
        let bank = self.cur_bank;
        let code = self.next_code as u8;
        self.next_code += 1;
        self.banks.entry(bank).or_default().insert(
            code,
            TextGlyph {
                bank,
                code,
                gid,
                advance,
                ch,
            },
        );
        self.by_key.insert((gid, ch), (bank, code));
        (bank, code)
    }

    /// 已登记的字形（按仓号、字符码排序）。
    pub fn glyphs(&self) -> Vec<TextGlyph> {
        self.banks
            .values()
            .flat_map(|b| b.values().copied())
            .collect()
    }

    /// 仓数（= 需要几个 Type3 字体）。
    pub fn bank_count(&self) -> usize {
        self.banks.len()
    }

    /// 取某个仓的字形（按字符码排序）。
    pub fn bank_glyphs(&self, bank: u8) -> Vec<TextGlyph> {
        self.banks
            .get(&bank)
            .map(|b| b.values().copied().collect())
            .unwrap_or_default()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.banks.is_empty()
    }

    /// 生成 ToUnicode CMap 流。
    pub fn to_unicode_cmap(&self, bank: u8) -> String {
        let mut s = String::new();
        s.push_str(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
             /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
             /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
             1 begincodespacerange\n<00> <FF>\nendcodespacerange\n",
        );
        let glyphs = self.bank_glyphs(bank);
        for chunk in glyphs.chunks(100) {
            let _ = writeln!(s, "{} beginbfchar", chunk.len());
            for g in chunk {
                let mut buf = [0u16; 2];
                let utf16 = g.ch.encode_utf16(&mut buf);
                let hex: String = utf16.iter().map(|u| format!("{u:04X}")).collect();
                let _ = writeln!(s, "<{:02X}> <{}>", g.code, hex);
            }
            s.push_str("endbfchar\n");
        }
        s.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        s
    }

    /// 生成 Type3 字体所需的 `/Widths` 数组（以 1/1000 em 为单位；字号 1pt 时 advance 即该值）。
    pub fn widths_array(&self, bank: u8) -> (u8, u8, Vec<i32>) {
        let glyphs = self.bank_glyphs(bank);
        if glyphs.is_empty() {
            return (0, 0, vec![0]);
        }
        let first = glyphs[0].code;
        let last = glyphs[glyphs.len() - 1].code;
        let mut widths = vec![0i32; (last - first + 1) as usize];
        for g in &glyphs {
            widths[(g.code - first) as usize] = g.advance.milli(); // 1pt 字号下 1/1000pt == 1/1000 em
        }
        (first, last, widths)
    }

    /// 每字形的 CharProc 内容（不可见文本：只声明宽度，不画任何东西）。
    pub fn char_procs(&self, bank: u8) -> Vec<(u8, String)> {
        self.bank_glyphs(bank)
            .into_iter()
            .map(|g| (g.code, format!("{} 0 d0\n", g.advance.milli())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_text_layer_distinguishes_chars_sharing_gid() {
        // 一个 gid 对应多个 Unicode 时，必须各自占一个码位，不能复用
        let mut t = TextLayer::new();
        let a = t.intern(42, Length::from_milli(500), '-');
        let b = t.intern(42, Length::from_milli(500), '−');
        assert_ne!(a, b, "同 gid 不同字符必须得到不同码位");
        assert_eq!(t.glyphs().len(), 2);
        // 同一个 (gid, ch) 复用
        assert_eq!(t.intern(42, Length::from_milli(500), '-'), a);
    }

    #[test]
    fn test_text_layer_intern_reuses_codes() {
        let mut t = TextLayer::new();
        let a = t.intern(100, Length::from_milli(1000), '中');
        let b = t.intern(100, Length::from_milli(1000), '中');
        let c = t.intern(101, Length::from_milli(500), 'A');
        assert_eq!(a, b, "同 gid 必须复用同一 (bank, code)");
        assert_ne!(a, c);
        assert_eq!(t.glyphs().len(), 2);
    }

    #[test]
    fn test_text_layer_cmap_contains_every_glyph() {
        let mut t = TextLayer::new();
        t.intern(1, Length::from_milli(1000), '永');
        t.intern(2, Length::from_milli(500), 'A');
        let cmap = t.to_unicode_cmap(0);
        assert!(cmap.contains("beginbfchar"), "{cmap}");
        assert_eq!(
            cmap.matches("<01> <6C38>").count(),
            1,
            "码位 1 必须映射到 永：{cmap}"
        );
        assert!(
            cmap.contains("6C38") || cmap.contains("6c38"),
            "永 的 UTF-16 必须出现：{cmap}"
        );
    }

    #[test]
    fn test_text_layer_spills_to_new_bank() {
        // 3 页样张暴露的坑：不同字形 > 255 时旧实现回绕覆写，ToUnicode 串字。
        // 现在必须开新仓，且每个字形的 Unicode 唯一可查。
        let mut t = TextLayer::new();
        for gid in 0..600u16 {
            let ch = char::from_u32(0x4E00 + gid as u32).expect("汉字");
            t.intern(gid, Length::from_milli(1000), ch);
        }
        // 精确：600 个字形 / 每仓 255 码位 → ⌈600/255⌉ = 3 仓（等式，不是阈值）
        assert_eq!(
            t.bank_count(),
            600usize.div_ceil(CODES_PER_BANK),
            "仓数必须等于 ceil(字形数 / 每仓码位数)"
        );
        assert_eq!(t.glyphs().len(), 600, "不得有字形被覆写丢失");
        // 每仓码位不重复、且都在 1..=255
        for b in 0..t.bank_count() as u8 {
            let gs = t.bank_glyphs(b);
            let mut codes: Vec<u8> = gs.iter().map(|g| g.code).collect();
            codes.sort_unstable();
            let mut uniq = codes.clone();
            uniq.dedup();
            // 去重前后逐元素相等 ⇔ 本来就没有重复（内容比较，不是"数量相等"）
            let mut expect: Vec<(u8, u32)> = codes.iter().map(|&c| (c, c as u32)).collect();
            let _ = &mut expect;
            assert_eq!(codes, uniq, "仓 {b} 内有重复码位");
            // 最小码位必须恰为 1（码位从 1 起分配，0 是保留码）
            assert_eq!(
                gs.iter().map(|g| g.code).min(),
                Some(1),
                "仓 {b} 的码位必须从 1 开始"
            );
        }
        // 全部 600 个字形都能在某个仓的 CMap 里查到自己的 Unicode
        let mut found = 0usize;
        for b in 0..t.bank_count() as u8 {
            let cmap = t.to_unicode_cmap(b);
            found += tt_bfchar_count(&cmap);
        }
        assert_eq!(found, 600, "ToUnicode 必须覆盖全部 600 个字形");
    }

    /// 统计 CMap 里 bfchar 块的条目数（排除 codespacerange）。
    fn tt_bfchar_count(cmap: &str) -> usize {
        let mut n = 0usize;
        let mut in_block = false;
        for line in cmap.lines() {
            if line.ends_with("beginbfchar") {
                in_block = true;
            } else if line.starts_with("endbfchar") {
                in_block = false;
            } else if in_block && line.starts_with('<') {
                n += 1;
            }
        }
        n
    }

    #[test]
    fn test_text_layer_widths_span_first_to_last() {
        let mut t = TextLayer::new();
        t.intern(10, Length::from_milli(1000), 'a');
        t.intern(11, Length::from_milli(500), 'b');
        let (first, last, widths) = t.widths_array(0);
        assert_eq!((first, last), (1, 2));
        assert_eq!(widths, vec![1000, 500]);
    }
}
