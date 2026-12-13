// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 页眉页脚 attach 逻辑：分页完成后给每页 `Page.items` 追加 `PageItem::Furniture`。
//!
//! 纯移动自 `layout/mod.rs`（R-53① 第二步），零行为变化；对外的入口
//! `layout_with_furniture` 与 `FurnitureOpts` 门面由 `mod.rs` 保持原路径。
#![deny(missing_docs)]

use std::collections::{HashMap, HashSet};

use skrifa::FontRef;

use crate::geom::Length;

use super::build;
use super::{
    line_pitch_at, Block, BlockId, BlockKind, LayoutResult, PageItem, PageSetup,
    FURNITURE_FOOTER_ID, FURNITURE_HEADER_ID, FURNITURE_SIZE_MILLI,
};

/// 页眉页脚参数（TD-16 / T-077 的入口 [`layout_with_furniture`] 与 R-39 的
/// 统一入口 [`layout_with_options`] 用）。
///
/// # 为什么不进 `PageSetup`
///
/// `PageSetup` 是**契约类型**（字段只增不改，`tests/contracts.rs` 钉着字段集），而
/// 页眉页脚是"这份文档的导出选项"而不是页面几何参数；塞进去还会让默认 [`layout`]
/// 多一个必须填的字段，违背"默认入口零行为变化"。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FurnitureOpts<'a> {
    /// 书名（容器 manifest 的 `title`）：**偶数页页眉**。
    ///
    /// `None` 或全空白 → 偶数页**不印页眉**（规格 §1；负控制见
    /// `tests/headers_footers.rs` 的"无标题文档"用例）。
    pub doc_title: Option<&'a str>,
    /// 是否生成页眉页脚。`false` 时 [`layout_with_furniture`] 的结果与 [`layout`]
    /// **逐字段相同**（"默认入口零行为变化"的入口级保证）。
    pub enabled: bool,
}
/// [`attach_furniture`] 的实体（R-41③ 的编辑层增量缓存入口）：目录页判据由调用方给
/// **TOC 生成块的 `BlockId` 集合**，而不是整份建流。
///
/// 为什么拆出这个入口：缓存为了判目录页去持有 `flows` 不划算（`flows` 含全文文本，
/// 等于第二份文档）；TOC 块的 id 在缓存里从建流的 `Flow::Toc` 取一次存成小表即可。
/// 行为与 [`attach_furniture`] 逐字段相同（同一段实现，前者只是算 `toc_ids` 的包装）。
pub(crate) fn attach_furniture_with_toc_ids(
    res: &mut LayoutResult,
    toc_ids: &HashSet<BlockId>,
    font: &FontRef<'_>,
    setup: &PageSetup,
    opts: &FurnitureOpts<'_>,
) {
    let margin_offset = furniture_margin_offset(setup.margin);
    let metrics = furniture_metrics(font, setup);
    // 页眉文本在**同一章内逐页重复**（奇数页）：按 (文本, 对齐) 缓存行盒模板，每个不同
    // 文本只做一次 tokenize/断行/字形定位——页数越多收益越大。页脚数字每页不同，缓存
    // 自然不命中（一个数字的定位成本可以忽略）。
    let mut cache: FurnitureCache = HashMap::new();
    // 页眉基线在版心顶**之上**（负 y），页脚基线在版心底**之下**（> content_height）。
    let header_baseline = Length::from_milli(margin_offset.milli().saturating_neg());
    let footer_baseline = setup.content_height() + margin_offset;
    // 当前章名：按**页序**扫 `BlockKind::Heading1` 的块文本。页是重排后的派生量，
    // 章名同理（规格 §1 的第 3 行）；跨页片段各带完整块文本，所以扫片段即可。
    let mut chapter = String::new();
    for (index, page) in res.pages.iter_mut().enumerate() {
        // 先更新本章名（含该页：标题落在页中就属于该页），再给该页出页眉。
        for block in &page.blocks {
            if block.kind == BlockKind::Heading1 {
                chapter = strip_auto_number_prefix(&block.text).to_string();
            }
        }
        let is_toc_page = page.blocks.iter().any(|block| toc_ids.contains(&block.id));
        let fragment = u16::try_from(index).unwrap_or(u16::MAX);
        let odd_page = index.is_multiple_of(2); // 1-based 的奇数页 = 0-based 的偶数下标
        let mut furniture: Vec<PageItem> = Vec::with_capacity(2);
        // 页眉：奇数页 = 章名（没有一级标题的页不印）；偶数页 = 书名（无标题不印）。
        let header_text = if odd_page {
            if chapter.is_empty() {
                None
            } else {
                Some(chapter.as_str())
            }
        } else {
            opts.doc_title.filter(|title| !title.trim().is_empty())
        };
        if let Some(text) = header_text {
            if let Some(block) = place_furniture(
                &mut cache,
                FURNITURE_HEADER_ID,
                fragment,
                text,
                header_baseline,
                FurnitureAlign::Center,
                -1, // 极端多行时额外行向上排（远离版心）
                font,
                setup,
                metrics,
            ) {
                furniture.push(PageItem::Furniture(block));
            }
        }
        // 页脚：目录页不印页码（规格 §1）。
        if !is_toc_page {
            let number = (index + 1).to_string();
            let align = if odd_page {
                FurnitureAlign::Right
            } else {
                FurnitureAlign::Left
            };
            if let Some(block) = place_furniture(
                &mut cache,
                FURNITURE_FOOTER_ID,
                fragment,
                &number,
                footer_baseline,
                align,
                1, // 极端多行时额外行向下排（远离版心）
                font,
                setup,
                metrics,
            ) {
                furniture.push(PageItem::Furniture(block));
            }
        }
        page.items.extend(furniture);
    }
}

/// 页眉页脚的水平对齐（相对版心）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum FurnitureAlign {
    /// 左对齐版心左缘（偶数页页脚）
    Left,
    /// 水平居中（页眉）
    Center,
    /// 右对齐版心右缘（奇数页页脚）
    Right,
}

/// 页眉/页脚基线相对版心边缘的偏移 = `round(页边距 × 0.6)`（D-20 第 16 条）。
///
/// 定点整数运算：`margin.milli() × 6 / 10`，半格四舍五入（远离 0）。越界夹到
/// `i32` 范围（`PageSetup::validate` 正常输入远小于此；夹取是防溢出，不是业务规则）。
fn furniture_margin_offset(margin: Length) -> Length {
    let m = i64::from(margin.milli());
    let scaled = if m >= 0 {
        (m * 6 + 5) / 10
    } else {
        (m * 6 - 5) / 10
    };
    let clamped = scaled.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    Length::from_milli(clamped as i32)
}

/// 去掉标题开头的**自动编号前缀**：`数字[.数字]*` + 全角空格 U+3000。
///
/// 规格 `docs/dev/header-footer-spec.md` §1：T-072 起标题块文本 = `编号 + 全角空格 + 标题`
/// （`1　第一章`），页眉只要章名本身（`第一章`）。规则逐条：
///
/// - 只认 ASCII 数字与 `.`：必须**完整匹配**"数字段 + 零或多个 `.数字` 段 + U+3000"
///   才剥；不匹配就原样返回——用户标题本身以数字开头（如 `2026 年展望`，其块文本是
///   `1　2026 年展望`）时剥掉的是自动编号，用户的数字保留；
/// - 不做正则/浮点：纯字节扫描（`end` 只跨过 ASCII，落点必是 UTF-8 字符边界）。
fn strip_auto_number_prefix(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut end = 0usize;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end == 0 {
        return text;
    }
    loop {
        if bytes.get(end) != Some(&b'.') {
            break;
        }
        let mut digits = end + 1;
        while digits < bytes.len() && bytes[digits].is_ascii_digit() {
            digits += 1;
        }
        if digits == end + 1 {
            // 点后没有数字：不是编号段（如 `1.5 倍` 这种用户标题），停止扫描。
            break;
        }
        end = digits;
    }
    let fullwidth_space = '\u{3000}';
    match text.get(end..) {
        Some(rest) if rest.starts_with(fullwidth_space) => {
            text.get(end + fullwidth_space.len_utf8()..).unwrap_or(rest)
        }
        _ => text,
    }
}

/// 页眉页脚行盒模板的缓存：键 = (文本, 对齐)。
///
/// 值 `None` = 该文本没有可排字形（空白/全缺字），缓存下来避免逐页重复尝试。
type FurnitureCache = HashMap<(String, FurnitureAlign), Option<Block>>;

/// 页眉页脚 9pt 的行度量（字号 → hhea 度量 → 行距；整个布局只算一次）。
fn furniture_metrics(font: &FontRef<'_>, setup: &PageSetup) -> build::KindMetrics {
    let size = Length::from_milli(FURNITURE_SIZE_MILLI);
    let (ascent, descent) = crate::outline::vertical_metrics(font, size);
    let pitch = line_pitch_at(size, setup.line_height_permille, ascent, descent);
    build::KindMetrics {
        size,
        ascent,
        descent,
        pitch,
    }
}

/// 取（或建）一个页眉/页脚行盒模板，按页放到位（TD-16）。
///
/// 模板只与 (文本, 对齐) 有关：行内字形 x 已按 `align` 对齐到版心，基线为 0 +
/// 多行方向偏移。逐页只需要 clone + 纵向平移（`baseline`）/ 改 `fragment`/`top`。
///
/// 返回 `None` = 该文字没有可排字形（空白/全缺字）→ 不印（不产空块，与 PRD §7.1 同则）。
/// `extra_line_dir` 只在"文字比版心还宽"的极端输入下生效（多行）：页眉 `-1` 向上排、
/// 页脚 `1` 向下排，都朝版心**外侧**，不侵入正文。
#[allow(clippy::too_many_arguments)] // 一行家具块的全部输入（缓存/id/片段/文本/位置/对齐/多行方向/字体/版式/度量）
fn place_furniture(
    cache: &mut FurnitureCache,
    id: BlockId,
    fragment: u16,
    text: &str,
    baseline: Length,
    align: FurnitureAlign,
    extra_line_dir: i32,
    font: &FontRef<'_>,
    setup: &PageSetup,
    metrics: build::KindMetrics,
) -> Option<Block> {
    let template = cache
        .entry((text.to_string(), align))
        .or_insert_with(|| furniture_template(text, font, setup, align, extra_line_dir, metrics))
        .clone()?;
    let mut block = template;
    block.id = id;
    block.fragment = fragment;
    let line_pitch = metrics.pitch.milli();
    for (index, line) in block.lines.iter_mut().enumerate() {
        let step = line_pitch
            .saturating_mul(i32::try_from(index).unwrap_or(i32::MAX))
            .saturating_mul(extra_line_dir);
        line.baseline = Length::from_milli(baseline.milli().saturating_add(step));
    }
    block.top = baseline - metrics.ascent;
    Some(block)
}

/// 建一个页眉/页脚行盒模板（对齐已落到字形 x 上，基线从 0 起）。
///
/// 复用正文 pass 1 的 [`build::build_one_block`]（tokenize → 断行 → 行内定位），所以
/// 页眉页脚与正文用**同一套字形/步进口径**（四端同源；H3 的坐标同理走 `page_point`）。
/// 9 pt、行距沿用 `PageSetup::line_height_permille`。
fn furniture_template(
    text: &str,
    font: &FontRef<'_>,
    setup: &PageSetup,
    align: FurnitureAlign,
    extra_line_dir: i32,
    metrics: build::KindMetrics,
) -> Option<Block> {
    // 整形器传 `None`：页眉页脚是**单行短文本**且不进正文文本层，cmap 路径的字形
    // 与正文同源（同一 `outline::glyph_for`/`advance` 口径），不值得为它构造一次整形器。
    let built = build::build_one_block(
        FURNITURE_HEADER_ID,
        BlockKind::Paragraph,
        text,
        font,
        setup,
        metrics,
        None,
        None,
    )?;
    let content_width = setup.content_width();
    let mut lines = built.lines;
    let line_pitch = metrics.pitch.milli();
    for (index, line) in lines.iter_mut().enumerate() {
        let step = line_pitch
            .saturating_mul(i32::try_from(index).unwrap_or(i32::MAX))
            .saturating_mul(extra_line_dir);
        line.baseline = Length::from_milli(step);
        let dx = match align {
            FurnitureAlign::Left => 0,
            FurnitureAlign::Center => content_width.milli().saturating_sub(line.width.milli()) / 2,
            FurnitureAlign::Right => content_width.milli().saturating_sub(line.width.milli()),
        };
        if dx != 0 {
            for glyph in &mut line.glyphs {
                glyph.x += Length::from_milli(dx);
            }
        }
    }
    Some(Block {
        id: FURNITURE_HEADER_ID,
        fragment: 0,
        kind: BlockKind::Paragraph,
        text: text.to_string(),
        lines,
        top: Length::ZERO,
        ascent: metrics.ascent,
        descent: metrics.descent,
        pitch: metrics.pitch,
    })
}
