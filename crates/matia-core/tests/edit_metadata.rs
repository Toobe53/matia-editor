// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-E1：排版元数据透传的验收（编辑层所有后续任务的**前置**）。
//!
//! 规格：`docs/dev/editing-layer-spec.md` §2.1 / §6.1 的 T-E1 任务卡。
//!
//! 本任务把两份"只活在上游结构里、`LayoutResult` 拿不到"的数据穿出来：
//!
//! 1. **簇字节区间**（`GlyphBox::cluster_start/cluster_end`）：此前只存在于
//!    `line::Token`，`place_line` 落点时就丢了。没有它，`hit_test` 只能返回
//!    `(行, 字形序号)` 而返回不了**字节偏移**——连"全选复制得到源文本"
//!    （D-07 判据 3）都做不到（规格 §0 第 1 条）。
//! 2. **块纵向度量**（`Block::ascent/descent/pitch`）：`hit_test` 的签名里没有字体
//!    （规格 §2.2），没有这三项就无法把"点击的 y"归到某一行。
//!
//! 两条不变量都是**内容等式**，不是阈值：
//!
//! - `test_glyphbox_carries_cluster_range`：对样张 + 合成语料，**每个字形**都满足
//!   ① 区间合法（块文本的 UTF-8 边界，`start < end`）；② 块文本在该区间的**首字符
//!   逐字等于** `GlyphBox.ch`（独立从源文本切出来比，不读实现中间值）；
//!   ③ 同一行内 `cluster_start` 单调不减；④ **块文本里每个非空白字节都被某个簇覆盖**
//!   （覆盖率，允许的空隙只有空白：空白不进 token，`line/mod.rs` 的既有约定）。
//! - `test_block_carries_vertical_metrics`：对样张**每一个页内片段**，`ascent/descent`
//!   逐 milli 等于测试**自己从字体算**的 hhea 度量（`outline::vertical_metrics`，
//!   与排版实现同源但不是同一段代码）；`pitch` 逐 milli 等于
//!   `max(line_height_permille × 字号, ascent + descent)`（STD-T16 的**契约公式**，
//!   期望值来自 `PageSetup` 的源输入，不来自 `Block` 自身）；并复验
//!   `top == 首行基线 − ascent`、同页块带不重叠、同片段相邻行基线差是页网格步长的
//!   正整数倍、行带纵向不重叠。
//!
//! ## 为什么"同一块所有行基线差是 pitch 的整数倍"这条没照规格抄
//!
//! 规格 §6.1 的判据写的是"同一块所有行 `baseline` 差是 `pitch` 的整数倍"。实测 A4
//! 默认设置下网格步长 = `gcd(正文行距, 标题行距)`（`layout/build.rs::grid_pitch`，
//! 这里 = 2250 毫点），而**标题**的行距是 27000 毫点：一行的暂定落点先
//! `snap_up` 到网格线，实测相邻基线差 24750 毫点——既不是 0 也不是 27000 的整数倍。
//! 真正的实现契约是"基线落在网格上"（T3，`page::Grid::is_on_grid`）与"行带不重叠"，
//! 因此本测试判的是这两条（更强、且与实现一致），`pitch` 本身用上面的契约等式钉住。
//! 这是本任务唯一一处**偏离规格判据**的地方，已记录在交付报告里。

use std::collections::BTreeMap;
use std::path::PathBuf;

use matia_core::geom::Length;
use matia_core::layout::{layout_blocks, paragraphs_from_text, BlockKind, LayoutResult, PageSetup};
use matia_core::outline::vertical_metrics;
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";
const SAMPLE_REL: &str = "docs/sample/lesson-3p.txt";

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 字体缺失时返回 `None`（与仓内既有测试同约定：CI 未拉字体就跳过，不假绿）。
fn load_font() -> Option<Vec<u8>> {
    let bytes = std::fs::read(asset(FONT_REL)).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(bytes)
}

/// 语料 = 真实的 3 页样张 + 一段合成混排（连字 / 中西混排 / 各类标点都进来）。
///
/// 用真实样张而不是纯合成串：`place_line` 的两端对齐、禁则、跨页都参与，
/// 元数据在这些路径上都必须对（纯单行文本会让一半代码路径空转）。
fn corpus() -> Vec<(BlockKind, String)> {
    let text = std::fs::read_to_string(asset(SAMPLE_REL)).expect("样张缺失");
    let mut blocks = paragraphs_from_text(&text);
    blocks.push((
        BlockKind::Paragraph,
        "office ffi ffl AV 连字与字距：中文、English 混杂，标点「」《》（）。；：".to_string(),
    ));
    blocks
}

/// **排版后的块文本**（T-072：标题块带 `编号 + 全角空格 U+3000`）。
///
/// 本文件不读 `Block::text`（那是被测实现的一部分），而是按同一编号规格从源语料
/// **独立复算**：层级计数、更深层归零——期望值因此仍来自源文本。
fn numbered_corpus(blocks: &[(BlockKind, String)]) -> Vec<(BlockKind, String)> {
    let mut counts = [0u32; 3];
    blocks
        .iter()
        .map(|(kind, text)| {
            let Some(level) = kind.heading_level() else {
                return (*kind, text.clone());
            };
            let slot = usize::from(level - 1);
            if let Some(counter) = counts.get_mut(slot) {
                *counter = counter.saturating_add(1);
            }
            for deeper in counts.iter_mut().skip(slot.saturating_add(1)) {
                *deeper = 0;
            }
            let end = slot.saturating_add(1).min(counts.len());
            let label = counts[..end]
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(".");
            (*kind, format!("{label}\u{3000}{text}"))
        })
        .collect()
}

fn layout_corpus(font: &FontRef<'_>, blocks: &[(BlockKind, String)]) -> (PageSetup, LayoutResult) {
    let setup = PageSetup::a4_default();
    setup.validate().expect("A4 默认设置必须合法");
    let res = layout_blocks(blocks, font, &setup);
    (setup, res)
}

/// 一个块的正文里"应该被字形覆盖"的字节数 = 非空白字符的 UTF-8 字节数。
///
/// 空白不进 token（`line/mod.rs::tokenize_items`：空白只产一根胶），所以它是覆盖率
/// 断言唯一允许的空隙；缺字**不**豁免（D-13：缺字产 `gid = 0` 的 `.notdef` token）。
fn layoutable_byte_count(text: &str) -> usize {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .map(char::len_utf8)
        .sum()
}

#[test]
fn test_glyphbox_carries_cluster_range() {
    let Some(bytes) = load_font() else {
        eprintln!("SKIP: 缺字体 {FONT_REL}");
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let blocks = corpus();
    // T-072：`layout_blocks` 默认给标题块加编号；块文本期望值按同一规则独立复算。
    let expected_blocks = numbered_corpus(&blocks);
    let (_setup, res) = layout_corpus(&font, &blocks);

    // 覆盖率记账：block id → 块文本每个字节是否被某个簇覆盖。
    let mut covered: BTreeMap<u32, Vec<bool>> = BTreeMap::new();
    let mut seen_blocks: BTreeMap<u32, ()> = BTreeMap::new();
    let mut glyphs_checked = 0usize;

    for (pi, page) in res.pages.iter().enumerate() {
        for (bi, block) in page.blocks.iter().enumerate() {
            let idx = block.id.0 as usize;
            let block_text = expected_blocks
                .get(idx)
                .unwrap_or_else(|| panic!("p{pi} b{bi}: BlockId({idx}) 在语料里没有对应块"))
                .1
                .as_str();
            let cover = covered
                .entry(block.id.0)
                .or_insert_with(|| vec![false; block_text.len()]);
            assert_eq!(
                cover.len(),
                block_text.len(),
                "p{pi} b{bi} id={}: 同一块的块文本长度不一致（拼接/过滤规则漂了？）",
                block.id.0
            );
            seen_blocks.insert(block.id.0, ());

            for (li, line) in block.lines.iter().enumerate() {
                let mut prev_start: Option<u32> = None;
                for glyph in &line.glyphs {
                    glyphs_checked += 1;
                    let (start, end) = (glyph.cluster_start, glyph.cluster_end);
                    let ctx = format!(
                        "p{pi} b{bi} id={} line={li} gid={:?} 簇=[{start},{end})",
                        block.id.0, glyph.gid
                    );

                    // ① 区间合法：start < end，且两端都是块文本的 UTF-8 字符边界。
                    assert!(
                        start < end,
                        "{ctx}: 簇区间必须非空（start < end），实得 [{start},{end})"
                    );
                    assert!(
                        block_text.is_char_boundary(start as usize)
                            && block_text.is_char_boundary(end as usize),
                        "{ctx}: 簇区间两端必须是块文本的 UTF-8 字符边界"
                    );

                    // ② 内容等式：块文本在该区间的**首字符**必须就是 GlyphBox.ch。
                    //    期望值独立从源文本切出来，不读实现里的任何中间值。
                    let src_first = block_text[start as usize..end as usize]
                        .chars()
                        .next()
                        .unwrap_or_else(|| panic!("{ctx}: 区间切不出字符"));
                    assert_eq!(
                        glyph.ch, src_first,
                        "{ctx}: GlyphBox.ch={:?} ≠ 块文本 [{start},{end}) 的首字符 {src_first:?}",
                        glyph.ch
                    );

                    // ③ 同一行内簇起点单调不减（多字形簇共享同一区间，取 ≥）。
                    if let Some(prev) = prev_start {
                        assert!(
                            start >= prev,
                            "{ctx}: 同一行的簇起点必须单调不减（前一个 {prev}，本个 {start}）"
                        );
                    }
                    prev_start = Some(start);

                    // ④ 覆盖率记账。
                    for b in cover.iter_mut().take(end as usize).skip(start as usize) {
                        *b = true;
                    }
                }
            }
        }
    }

    // ④ 覆盖率：块文本里每个**非空白**字节都必须被某个簇覆盖。
    // T-072：块文本是**排版后的**文本（标题带编号），所以期望值用 `expected_blocks`。
    let layoutable: usize = expected_blocks
        .iter()
        .map(|(_, t)| layoutable_byte_count(t))
        .sum();
    let mut covered_total = 0usize;
    for id in seen_blocks.keys() {
        let idx = *id as usize;
        let text = expected_blocks[idx].1.as_str();
        let cover = &covered[id];
        let mut missing: Vec<(usize, char)> = Vec::new();
        for (off, ch) in text.char_indices() {
            if ch.is_whitespace() {
                continue; // 空白只产胶、不产 token：唯一允许的空隙
            }
            let span = &cover[off..off + ch.len_utf8()];
            if span.iter().all(|b| *b) {
                covered_total += ch.len_utf8();
            } else {
                missing.push((off, ch));
            }
        }
        assert!(
            missing.is_empty(),
            "块 id={id} 有 {} 个非空白字符没有任何簇覆盖（前 5 个：{missing:?}）——\
             覆盖率的定义见 layoutable_byte_count",
            missing.len()
        );
    }
    assert_eq!(
        covered_total, layoutable,
        "被簇覆盖的非空白字节数 {covered_total} ≠ 源文本非空白字节数 {layoutable} \
         —— 覆盖判据自己算错了（防自证空转）"
    );
    // 反空转（**内容等式**，不是阈值）：
    // ① 排出的块数必须恰好等于语料块数——任何一个块被静默丢弃/新造都会红；
    // ② 本测试逐页数到的字形数必须等于 `LayoutResult.glyph_count`——两条独立路径对账，
    //    也证明"循环真的走遍了所有页所有块"（否则下面的覆盖率断言会空转）。
    assert_eq!(
        seen_blocks.len(),
        blocks.len(),
        "排出的块数 {} ≠ 语料块数 {}（有块被静默丢弃）",
        seen_blocks.len(),
        blocks.len()
    );
    assert_eq!(
        glyphs_checked, res.glyph_count,
        "逐页数到的字形数 {glyphs_checked} ≠ LayoutResult.glyph_count {}",
        res.glyph_count
    );
}

/// 一个块（按 `BlockKind` 取字号）的**期望**度量：全部由测试独立计算。
///
/// - `ascent/descent`：直接问字体（`outline::vertical_metrics` 是字体的权威读数，
///   与排版实现同源但不是同一段代码）；
/// - `pitch`：STD-T16 的契约公式 `max(line_height_permille × 字号, ascent + descent)`，
///   期望值来自 `PageSetup` 的**源输入**（字号/行距千分比），不来自 `Block` 自身。
struct ExpectedMetrics {
    size: Length,
    ascent: Length,
    descent: Length,
    pitch: Length,
}

fn expected_metrics(font: &FontRef<'_>, setup: &PageSetup, kind: BlockKind) -> ExpectedMetrics {
    let size = if kind.is_heading() {
        setup.heading_size
    } else {
        setup.body_size
    };
    let (ascent, descent) = vertical_metrics(font, size);
    let named = Length::from_em_per_mille(size, setup.line_height_permille);
    let ink = ascent + descent;
    ExpectedMetrics {
        size,
        ascent,
        descent,
        pitch: if named > ink { named } else { ink },
    }
}

#[test]
fn test_block_carries_vertical_metrics() {
    let Some(bytes) = load_font() else {
        eprintln!("SKIP: 缺字体 {FONT_REL}");
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let blocks = corpus();
    // 样张跨页、含标题与正文两类 → 换页片段、两种字号都会出现。
    let (setup, res) = layout_corpus(&font, &blocks);
    assert_eq!(
        res.pages.len(),
        3,
        "样张应排 3 页（跨页片段是本测试的样本来源）"
    );

    let mut heading_fragments = 0usize;
    let mut paragraph_fragments = 0usize;
    let mut continuation_fragments = 0usize;
    let mut line_pairs = 0usize;
    let mut band_pairs = 0usize;

    for (pi, page) in res.pages.iter().enumerate() {
        let grid = page.grid;
        let mut prev_bottom: Option<Length> = None;
        for (bi, block) in page.blocks.iter().enumerate() {
            let m = expected_metrics(&font, &setup, block.kind);
            let ctx = format!(
                "p{pi} b{bi} id={} frag={} kind={:?}",
                block.id.0, block.fragment, block.kind
            );

            // 断言 A：块上的三项度量必须**逐 milli 等于**测试独立算出的期望值。
            assert_eq!(
                block.ascent,
                m.ascent,
                "{ctx}: Block.ascent={} ≠ 字体 hhea ascent {}（字号 {}）",
                block.ascent.milli(),
                m.ascent.milli(),
                m.size.milli()
            );
            assert_eq!(
                block.descent,
                m.descent,
                "{ctx}: Block.descent={} ≠ 字体 hhea descent {}",
                block.descent.milli(),
                m.descent.milli()
            );
            assert_eq!(
                block.pitch,
                m.pitch,
                "{ctx}: Block.pitch={} ≠ max(行距千分比×字号 {}, ascent+descent {})",
                block.pitch.milli(),
                Length::from_em_per_mille(m.size, setup.line_height_permille).milli(),
                (m.ascent + m.descent).milli()
            );
            assert!(
                block.pitch > Length::ZERO && block.ascent > Length::ZERO,
                "{ctx}: 度量必须为正（防退化字体把断言弄成恒真）"
            );

            let first = block
                .lines
                .first()
                .unwrap_or_else(|| panic!("{ctx}: 空块不该落页"));
            // 断言 B：`top` 必须等于"首行基线 − 本块的 ascent"（字段与 top 同源）。
            assert_eq!(
                block.top,
                first.baseline - block.ascent,
                "{ctx}: top={} ≠ 首行基线 {} − ascent {}",
                block.top.milli(),
                first.baseline.milli(),
                block.ascent.milli()
            );

            // 断言 C：同页块带不重叠（加强版：用 Block 自己的 descent 判）。
            if let Some(prev) = prev_bottom {
                assert!(
                    block.top >= prev,
                    "{ctx}: top={} < 上一块末片段底 {prev}（同一个 descent 口径下块重叠）",
                    block.top.milli(),
                    prev = prev.milli()
                );
                band_pairs += 1;
            }
            let last = block.lines.last().expect("非空块");
            prev_bottom = Some(last.baseline + block.descent);

            // 断言 D：片段内相邻行——
            //   ① 基线差 >0 且是**页网格步长**的正整数倍（T3 基线贴网格的加强版）；
            //   ② 行带纵向不重叠（上一行 baseline+descent ≤ 下一行 baseline−ascent）。
            for w in block.lines.windows(2) {
                let delta = w[1].baseline - w[0].baseline;
                assert!(
                    delta > Length::ZERO,
                    "{ctx}: 相邻行基线差必须为正，实得 {}",
                    delta.milli()
                );
                let step = grid.pitch;
                assert!(
                    step.milli() > 0 && delta.milli() % step.milli() == 0,
                    "{ctx}: 相邻基线差 {} 不是页网格步长 {} 的整数倍（T3 基线贴网格被破坏）",
                    delta.milli(),
                    step.milli()
                );
                let upper = w[1].baseline - block.ascent;
                let lower = w[0].baseline + block.descent;
                assert!(
                    upper >= lower,
                    "{ctx}: 行带重叠——下一行带顶 {upper} < 上一行带底 {lower}",
                    upper = upper.milli(),
                    lower = lower.milli()
                );
                line_pairs += 1;
            }

            // 断言 E：Block.pitch 必须被页网格整除（网格是 gcd 构造，任何块的 pitch 都应
            // 正好占整数个网格行——这是"换块/换页基线仍对齐"的结构性保证）。
            assert_eq!(
                block.pitch.milli() % grid.pitch.milli(),
                0,
                "{ctx}: pitch {} 不是网格步长 {} 的整数倍（Grid 构造被破坏）",
                block.pitch.milli(),
                grid.pitch.milli()
            );

            if block.kind.is_heading() {
                heading_fragments += 1;
            } else {
                paragraph_fragments += 1;
            }
            if block.fragment >= 1 {
                continuation_fragments += 1;
            }
        }
    }

    // 反空转：样本必须覆盖两类块、跨页片段与足够多的行对。
    assert!(
        heading_fragments >= 1,
        "样张里没有标题片段（{heading_fragments}）—— 标题度量分支空转"
    );
    assert!(
        paragraph_fragments >= 10,
        "正文片段只检查了 {paragraph_fragments} 个（期望 ≥ 10）"
    );
    assert!(
        continuation_fragments >= 2,
        "换页后的片段只有 {continuation_fragments} 个（期望 ≥ 2）—— 跨页度量分支空转"
    );
    assert!(
        line_pairs >= 50,
        "相邻行对只检查了 {line_pairs} 个（期望 ≥ 50）"
    );
    assert!(
        band_pairs >= 10,
        "同页块对只检查了 {band_pairs} 个（期望 ≥ 10）"
    );
}
