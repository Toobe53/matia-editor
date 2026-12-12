// SPDX-License-Identifier: Apache-2.0
//! 布局：语义树 → 页面（行 + 字形位置）。
//!
//! 这是"一份文件多种输出"的同源点：PDF/HTML/SVG 都只消费 `LayoutResult`。
//! 本模块禁止 f32/f64 参与长度计算（ADR-0002），仅在接字体度量时用 f32 并立刻量化。
#![deny(missing_docs)]

use crate::doc::Tree;
use crate::geom::Length;
use crate::line::kp::{self, Item};
use skrifa::{FontRef, GlyphId};

/// 页面设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct PageSetup {
    /// 页宽
    pub width: Length,
    /// 页高
    pub height: Length,
    /// 页边距（四边相同，骨架简化）
    pub margin: Length,
    /// 正文字号
    pub body_size: Length,
    /// 标题字号
    pub heading_size: Length,
    /// 行距千分比（1500 = 1.5 倍）
    pub line_height_permille: i32,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self::a4_default()
    }
}

impl PageSetup {
    /// 校验：参数非法时返回 MT-2002/5001，而不是产出空白页。
    pub fn validate(&self) -> crate::error::Result<()> {
        use crate::error::{Code, MatiaError};
        if self.margin.milli().saturating_mul(2) >= self.width.milli() {
            return Err(MatiaError::new(
                Code::LayoutPageTooShort,
                "margin*2 >= width",
            ));
        }
        if self.margin.milli().saturating_mul(2) >= self.height.milli() {
            return Err(MatiaError::new(
                Code::LayoutPageTooShort,
                "margin*2 >= height",
            ));
        }
        if !(100..=10_000).contains(&self.line_height_permille) {
            return Err(MatiaError::new(
                Code::InternalInvariant,
                "line_height_permille 必须在 100..=10000",
            ));
        }
        if self.body_size.milli() <= 0 {
            return Err(MatiaError::new(
                Code::InternalInvariant,
                "body_size 必须 > 0",
            ));
        }
        Ok(())
    }

    /// A4 竖版，25mm 边距，正文 10.5pt，标题 18pt，行距 1.5。
    pub fn a4_default() -> Self {
        Self {
            width: Length::from_mm(210),
            height: Length::from_mm(297),
            margin: Length::from_mm(25),
            body_size: Length::from_milli(10_500),
            heading_size: Length::from_milli(18_000),
            line_height_permille: 1500,
        }
    }
    /// 演示版 16:9 预设（docs/dev/dual-layout.md）
    pub fn slide_16x9() -> Self {
        Self {
            // 13.333×7.5 in = 960×540 pt（精确值，不用 mm 近似）
            width: Length::from_milli(960_000),
            height: Length::from_milli(540_000),
            margin: Length::from_mm(40),
            body_size: Length::from_milli(24_000),
            heading_size: Length::from_milli(40_000),
            line_height_permille: 1400,
        }
    }

    /// 版心宽度
    pub fn content_width(&self) -> Length {
        let w = self.width - self.margin - self.margin;
        if w.milli() < 0 {
            Length::ZERO // 正常路径已被 validate() 拦住
        } else {
            w
        }
    }
    /// 版心高度
    pub fn content_height(&self) -> Length {
        let h = self.height - self.margin - self.margin;
        if h.milli() < 0 {
            Length::ZERO
        } else {
            h
        }
    }
    /// 某一字号的正文行高
    pub fn line_height(&self, size: Length) -> Length {
        Length::from_em_per_mille(size, self.line_height_permille)
    }
}

/// 块类型（决定字号与段后距）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    /// 一级标题
    Heading1,
    /// 正文段落
    Paragraph,
}

/// 一个已定位的字形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphBox {
    /// 字形 ID
    pub gid: GlyphId,
    /// 相对版心左边缘的 x
    pub x: Length,
    /// 基线 y（距版心顶部向下）
    pub baseline: Length,
    /// 步进
    pub advance: Length,
    /// 字号
    pub size: Length,
}

/// 一行：字形序列（已定位）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// 字形
    pub glyphs: Vec<GlyphBox>,
    /// 基线 y
    pub baseline: Length,
    /// 该行 badness（来自 KP）
    pub badness: i64,
}

/// 文档内**全局稳定**的块标识：书版与演示版同一块同 id（动效按此寻址）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockId(pub u32);

/// 一个块（标题或段落）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// 稳定 id（= 块在文档中的序号，跨版式一致）
    pub id: BlockId,
    /// 跨页片段号（0 起）；同一块被拆到多页时递增，`(id, fragment)` 唯一
    pub fragment: u16,
    /// 类型
    pub kind: BlockKind,
    /// 行
    pub lines: Vec<Line>,
    /// 块在页面内的顶部 y
    pub top: Length,
}

/// 演示版排版：**一块一屏**（`docs/dev/dual-layout.md` §3）。
///
/// 每个块独立排入一屏；块高于版心时按行拆分到连续多屏（唯一例外）。
pub fn layout_slides(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> LayoutResult {
    let mut pages = Vec::with_capacity(blocks.len());
    let mut glyph_count = 0usize;
    let mut offset = 0u32;
    for b in blocks {
        // 逐块单独排版：一个块 = 一个 Page（超高块会自然分成多页）
        // id_offset 保证跨版式同一块同 id（动效按 id 寻址）
        let one = layout_blocks_at(std::slice::from_ref(b), font, setup, offset);
        glyph_count += one.glyph_count;
        offset += one
            .pages
            .iter()
            .map(|p| p.blocks.len() as u32)
            .max()
            .unwrap_or(1);
        pages.extend(one.pages);
    }
    LayoutResult {
        setup: *setup,
        pages,
        glyph_count,
    }
}

/// **坐标契约（docs/dev/coordinate-contract.md）**
///
/// 把排版坐标（版心左上、y 向下）换算成页面坐标（纸张左上、y 向下、单位 pt）。
/// **渲染器只允许通过这里取坐标**，禁止自己写 `h - y`。
pub fn page_point(res: &LayoutResult, x: Length, baseline: Length) -> (f64, f64) {
    let m = res.setup.margin.to_pt_f64();
    (m + x.to_pt_f64(), m + baseline.to_pt_f64())
}

/// 一页。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// 块
    pub blocks: Vec<Block>,
}

/// 布局结果：所有输出的唯一素材（ADR-0011 第 1 层）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutResult {
    /// 页面设置
    pub setup: PageSetup,
    /// 页
    pub pages: Vec<Page>,
    /// 字形总数（用于快速冒烟比较）
    pub glyph_count: usize,
}

/// 纯文本 → 段落序列（`# ` 开头为标题，空行分段）。spike 用入口。
pub fn paragraphs_from_text(text: &str) -> Vec<(BlockKind, String)> {
    let mut out = Vec::new();
    for para in text.split("\n\n") {
        let t = para.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = t.strip_prefix("# ") {
            out.push((BlockKind::Heading1, rest.trim().to_string()));
        } else {
            out.push((BlockKind::Paragraph, t.replace('\n', " ")));
        }
    }
    out
}

/// 从语义树里抽出"段落文本"序列。
fn paragraphs(tree: &Tree) -> Vec<(BlockKind, String)> {
    let mut out = Vec::new();
    for (i, n) in tree.nodes.iter().enumerate() {
        let kind = match n.kind.as_str() {
            "Heading" => BlockKind::Heading1,
            "Paragraph" | "Exercise" | "Text" => BlockKind::Paragraph,
            _ => continue,
        };
        // 直接文本，或聚合子节点的 text（v3 起节点自带 text）
        let mut text = n.text.clone();
        if text.is_empty() {
            for c in &tree.nodes {
                if c.parent == Some(i) && !c.text.is_empty() {
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(&c.text);
                }
            }
        }
        if text.is_empty() {
            continue; // 空节点不入排版（PRD §7.1：空章节不产生空行）
        }
        out.push((kind, text));
    }
    out
}

/// 执行布局。
pub fn layout(tree: &Tree, font: &FontRef<'_>, setup: &PageSetup) -> LayoutResult {
    layout_blocks(&paragraphs(tree), font, setup)
}

/// 直接对"段落序列"布局（typeset 命令走这条）。
pub fn layout_blocks(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> LayoutResult {
    layout_blocks_at(blocks, font, setup, 0)
}

/// 带 id 偏移的排版（供 `layout_slides` 逐块调用时保持全局 id 连续）。
pub fn layout_blocks_at(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
    id_offset: u32,
) -> LayoutResult {
    if let Err(e) = setup.validate() {
        // 参数非法：返回空结果（调用方应先用 validate() 拦截）
        debug_assert!(false, "PageSetup 非法：{e}");
        return LayoutResult {
            setup: *setup,
            pages: Vec::new(),
            glyph_count: 0,
        };
    }

    let mut pages: Vec<Page> = Vec::new();
    let mut current = Page { blocks: Vec::new() };
    let mut cursor_y = Length::ZERO; // 距版心顶部
    let mut glyph_count = 0usize;

    for (block_seq, (kind, text)) in blocks.iter().enumerate() {
        let kind = *kind;
        let block_seq = id_offset + block_seq as u32;
        let text = text.clone();
        let size = match kind {
            BlockKind::Heading1 => setup.heading_size,
            BlockKind::Paragraph => setup.body_size,
        };
        let line_h = setup.line_height(size);
        let em = size;

        // 1) shaping（骨架：cmap + 度量；GSUB/GPOS 留给 M1）
        let mut glyphs: Vec<(GlyphId, Length, char)> = Vec::new();
        for c in text.chars() {
            if let Some(gid) = crate::outline::glyph_for(font, c) {
                let adv = crate::outline::advance(font, gid, size);
                glyphs.push((gid, adv, c));
            } else if c.is_whitespace() {
                // 空白字符在 cmap 里可能查不到；但它的宽度不能丢，否则英文词会粘在一起
                glyphs.push((
                    skrifa::GlyphId::new(0),
                    Length::from_em_per_mille(em, 250),
                    c,
                ));
            }
            // 其他缺字：M1 由字体回退链处理（PRD §9.4 要求显式报错，不静默替换）
        }
        if glyphs.is_empty() {
            continue;
        }

        // 2) 构造 KP 项：字形=Box；汉字之间加可伸胶；空白=胶
        //    prefix_glyphs[k] = items[0..k] 里的字形数（断点 → 字形的唯一映射）
        let mut items: Vec<Item> = Vec::with_capacity(glyphs.len() * 2);
        let mut prefix_glyphs: Vec<usize> = Vec::with_capacity(glyphs.len() * 2 + 2);
        let mut seen = 0usize;
        for (_gid, adv, c) in glyphs.iter() {
            if c.is_whitespace() {
                items.push(Item::Glue {
                    width: *adv,
                    stretch: Length::from_em_per_mille(em, 500),
                    shrink: Length::from_em_per_mille(em, 100),
                });
                seen += 1; // 空白也占一个"字形位"，只是不画
                prefix_glyphs.push(seen);
                continue;
            }
            items.push(Item::Box { width: *adv });
            seen += 1;
            prefix_glyphs.push(seen);
            if crate::line::is_han(*c) {
                items.push(Item::Glue {
                    width: Length::ZERO,
                    stretch: Length::from_em_per_mille(em, 500),
                    shrink: Length::ZERO,
                });
                prefix_glyphs.push(seen);
            }
        }
        items.push(Item::Glue {
            width: Length::ZERO,
            stretch: Length::ZERO,
            shrink: Length::ZERO,
        });
        prefix_glyphs.push(seen);
        items.push(Item::Penalty {
            width: Length::ZERO,
            cost: -kp::INF_PENALTY,
            flagged: false,
        });
        prefix_glyphs.push(seen);

        // 同一条字形在 glyphs 里的下标（跳过空白）
        let mut glyph_index: Vec<usize> = Vec::with_capacity(glyphs.len());
        for (i, _) in glyphs.iter().enumerate() {
            glyph_index.push(i);
        }

        // 3) 断行（真实度量）
        let breaks = kp::break_items_tolerant(&items, setup.content_width(), 3000);
        if breaks.is_empty() {
            continue;
        }

        // 4) 生成行与字形位置（骨架：左对齐不撑满）
        let mut from_glyph = 0usize;
        let mut block = Block {
            id: BlockId(block_seq),
            fragment: 0,
            kind,
            lines: Vec::new(),
            top: cursor_y,
        };
        for b in &breaks {
            let end_glyph = prefix_glyphs.get(b.item).copied().unwrap_or(seen).min(seen);
            if end_glyph <= from_glyph {
                continue;
            }

            // **先判后放**：这一行放进来会超出版心时，先换页。
            // 旧实现在行落地之后才判断，导致每页最后一行压到版心外（实测溢出可达 8.6pt）。
            // 只要放不下就换页；唯一例外是"空页 + 空块"（单行本身高于版心，
            // 否则会无限换页）。之前用 `!block.lines.is_empty()` 当守卫，
            // 导致上一块结束后段后距把 cursor 推过界、下一块首行仍被硬塞进去。
            let page_empty = current.blocks.is_empty() && block.lines.is_empty();
            if cursor_y + line_h > setup.content_height() && !page_empty {
                let next_fragment = block.fragment + 1;
                current.blocks.push(block);
                pages.push(current);
                current = Page { blocks: Vec::new() };
                cursor_y = Length::ZERO;
                block = Block {
                    id: BlockId(block_seq),
                    fragment: next_fragment,
                    kind,
                    lines: Vec::new(),
                    top: Length::ZERO,
                };
            }

            let mut x = Length::ZERO;
            let mut line_glyphs = Vec::new();
            for gi in &glyph_index[from_glyph..end_glyph.min(glyph_index.len())] {
                let (gid, adv, c) = glyphs[*gi];
                if c.is_whitespace() {
                    x += adv; // 空白不画，但要占位
                    continue;
                }
                line_glyphs.push(GlyphBox {
                    gid,
                    x,
                    baseline: Length::ZERO, // 稍后统一赋值
                    advance: adv,
                    size,
                });
                x += adv;
            }
            glyph_count += line_glyphs.len();
            let baseline = cursor_y + line_h;
            for g in &mut line_glyphs {
                g.baseline = baseline;
            }
            block.lines.push(Line {
                glyphs: line_glyphs,
                baseline,
                badness: b.badness,
            });
            cursor_y = baseline;
            from_glyph = end_glyph;
        }
        if !block.lines.is_empty() {
            current.blocks.push(block);
            cursor_y += line_h; // 段后距
        }
    }

    if !current.blocks.is_empty() || pages.is_empty() {
        pages.push(current);
    }

    LayoutResult {
        setup: *setup,
        pages,
        glyph_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_page_point_follows_contract() {
        // 契约：页面坐标 = 边距 + 排版坐标（左上原点、y 向下）
        let res = LayoutResult {
            setup: PageSetup::a4_default(),
            pages: vec![],
            glyph_count: 0,
        };
        let m = res.setup.margin;
        let (x, y) = page_point(&res, Length::ZERO, Length::ZERO);
        assert!((x - m.to_pt_f64()).abs() < 1e-6);
        assert!((y - m.to_pt_f64()).abs() < 1e-6);
        let (x2, y2) = page_point(&res, Length::from_pt(10), Length::from_pt(20));
        assert!((x2 - (m.to_pt_f64() + 10.0)).abs() < 1e-6);
        assert!((y2 - (m.to_pt_f64() + 20.0)).abs() < 1e-6);
    }

    #[test]
    fn test_slide_preset_sizes() {
        // docs/dev/dual-layout.md 表里的五个预设
        let p16x9 = PageSetup::slide_16x9();
        assert!(
            (p16x9.width.to_pt_f64() - 960.0).abs() < 1.0,
            "16:9 宽应≈960pt"
        );
        assert!(
            (p16x9.height.to_pt_f64() - 540.0).abs() < 1.0,
            "16:9 高应≈540pt"
        );
    }

    fn font_bytes() -> Vec<u8> {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        std::fs::read(p).unwrap_or_default()
    }

    #[test]
    fn test_slide_one_block_per_page() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return; // 字体未就绪时跳过（bootstrap.sh 会拉）
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let blocks = paragraphs_from_text("# 标题\n\n第一段内容。\n\n第二段内容。");
        let deck = layout_slides(&blocks, &font, &PageSetup::slide_16x9());
        assert_eq!(deck.pages.len(), blocks.len(), "演示版应一块一屏");
        for p in &deck.pages {
            assert_eq!(p.blocks.len(), 1, "每页恰好一个块");
        }
    }

    #[test]
    fn test_dual_layout_block_sequence_identical() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let blocks = paragraphs_from_text("# 标题\n\n第一段内容。\n\n第二段内容。");
        let deck = layout_slides(&blocks, &font, &PageSetup::slide_16x9());
        let handout = layout_blocks(&blocks, &font, &PageSetup::a4_default());
        // 强断言：块的 id 与字形 ID 序列必须完全一致（不能只比 kind）
        let seq = |r: &LayoutResult| -> Vec<(u32, Vec<u32>)> {
            r.pages
                .iter()
                .flat_map(|p| p.blocks.iter())
                .map(|b| {
                    (
                        b.id.0,
                        b.lines
                            .iter()
                            .flat_map(|l| l.glyphs.iter().map(|g| g.gid.to_u32()))
                            .collect(),
                    )
                })
                .collect()
        };
        assert_eq!(
            seq(&deck),
            seq(&handout),
            "两版块 id 与字形序列必须完全一致"
        );
    }
}
