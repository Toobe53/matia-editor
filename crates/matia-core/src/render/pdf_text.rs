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
    /// Type3 字符码（我们直接用 gid 的低 8 位，见 `encode`）
    pub code: u8,
    /// 字符码对应的原始 gid（用于查宽度）
    pub gid: u16,
    /// 步进（1/1000pt，字号为 1pt 时即 1/1000 em）
    pub advance: Length,
    /// 对应的 Unicode 字符
    pub ch: char,
}

/// 文本层构建器。
#[derive(Debug, Default)]
pub struct TextLayer {
    /// 字符码 → 字形（同一 code 只能对应一个 gid）
    map: BTreeMap<u8, TextGlyph>,
    /// 码位分配游标（从 1 开始，0 保留）
    next_code: u16,
}

impl TextLayer {
    /// 新建空文本层。
    pub fn new() -> Self {
        Self {
            map: BTreeMap::new(),
            next_code: 1,
        }
    }

    /// 登记一个字形，返回它的字符码（同一 gid 复用同一码）。
    ///
    /// `advance` 必须是**以 em 为单位的千分值**（如全角字 1000、半角 500），
    /// 不是 pt——Type3 的 `/Widths` 与 `d0` 都用 1/1000 em。
    pub fn intern(&mut self, gid: u16, advance: Length, ch: char) -> u8 {
        // 复用：先找同 gid
        for g in self.map.values() {
            if g.gid == gid {
                return g.code;
            }
        }
        // Type3 的 /FirstChar../LastChar 范围是 0..=255，超过就回绕覆盖（极端字符集下会丢字，
        // 但单页实际用字远小于 255；超过时按 gid 低 8 位取，保证不 panic）
        let code = if self.next_code <= 255 {
            let c = self.next_code as u8;
            self.next_code += 1;
            c
        } else {
            (gid & 0xFF) as u8
        };
        self.map.insert(
            code,
            TextGlyph {
                code,
                gid,
                advance,
                ch,
            },
        );
        code
    }

    /// 已登记的字形（按字符码排序）。
    pub fn glyphs(&self) -> Vec<TextGlyph> {
        self.map.values().copied().collect()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// 生成 ToUnicode CMap 流。
    pub fn to_unicode_cmap(&self) -> String {
        let mut s = String::new();
        s.push_str(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
             /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
             /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
             1 begincodespacerange\n<00> <FF>\nendcodespacerange\n",
        );
        let glyphs = self.glyphs();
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
    pub fn widths_array(&self) -> (u8, u8, Vec<i32>) {
        let glyphs = self.glyphs();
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
    pub fn char_procs(&self) -> Vec<(u8, String)> {
        self.glyphs()
            .into_iter()
            .map(|g| (g.code, format!("{} 0 d0\n", g.advance.milli())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_text_layer_intern_reuses_codes() {
        let mut t = TextLayer::new();
        let a = t.intern(100, Length::from_milli(1000), '中');
        let b = t.intern(100, Length::from_milli(1000), '中');
        let c = t.intern(101, Length::from_milli(500), 'A');
        assert_eq!(a, b, "同 gid 必须复用同一字符码");
        assert_ne!(a, c);
        assert_eq!(t.glyphs().len(), 2);
    }

    #[test]
    fn test_text_layer_cmap_contains_every_glyph() {
        let mut t = TextLayer::new();
        t.intern(1, Length::from_milli(1000), '永');
        t.intern(2, Length::from_milli(500), 'A');
        let cmap = t.to_unicode_cmap();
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
    fn test_text_layer_widths_span_first_to_last() {
        let mut t = TextLayer::new();
        t.intern(10, Length::from_milli(1000), 'a');
        t.intern(11, Length::from_milli(500), 'b');
        let (first, last, widths) = t.widths_array();
        assert_eq!((first, last), (1, 2));
        assert_eq!(widths, vec![1000, 500]);
    }
}
