// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-E2 验收：`hit_test`（点击 → 字节偏移）与坐标换算对拍。
//!
//! 规格：`docs/dev/editing-layer-spec.md` §1.6 / §2 / §6.1 的 T-E2 任务卡。
//!
//! # 判据结构
//!
//! | # | 判据 | 测试 |
//! |---|---|---|
//! | 主力 | 样张前 10 页每个字形左右两点命中该字形所属簇的 `start`/`end`（S-02 的可机检形态） | [`test_hit_test_roundtrip_all_glyphs`] |
//! | a | 中西文间距（Penalty/Gap，没有字节）里的点吸附到相邻簇 | [`test_hit_test_cjk_latin_gap_snaps_to_cluster`] |
//! | b | 连字簇（一个字形覆盖多字节）：返回值只可能是簇的两端 | [`test_hit_test_ligature_snaps_to_cluster_bounds`] |
//! | c | 多字形簇先合并再判 | [`test_hit_test_multi_glyph_cluster_merges`] |
//! | d | 零宽附标继承邻居簇盒 | [`test_hit_test_zero_width_mark_inherits_box`] |
//! | e | 翻页后 `line_index` 跨片段累计、`byte_offset` 块内绝对 | [`test_hit_test_across_page_fragment_line_index`] |
//! | f | 行尾空白吸附到末簇 `cluster_end`（不用 `line.width` 反推） | [`test_hit_test_line_tail_snaps_to_end`] |
//! | g | 段间空白取最近行，平局取下一行 | [`test_hit_test_between_paragraphs_picks_nearest_line`] |
//! | h | 版心外四个方向 → `None` | [`test_hit_test_outside_content_box_is_none`] |
//! | i | 空文档 → `None`（不 panic） | [`test_hit_test_empty_doc_is_none`] |
//! | j | 首行上方（版心内上内边距）→ 首行 | [`test_hit_test_above_first_line_hits_first`] |
//! | k | 缩放不影响命中结果 | [`test_hit_test_zoom_invariant`] |
//! | l | `zoom <= 0` / 非法映射 → `None` | [`test_hit_test_rejects_bad_zoom`] |
//! | m | 超宽应急断行不按版心裁剪 | [`test_hit_test_overwide_line_still_hits`] |
//! | n | 行首禁则导致行短：仍用末簇右边界 | [`test_hit_test_kinsoku_short_line_uses_last_cluster`] |
//! | 换算 | `layout_to_px` 与 `page_point` 数学等价 | [`test_layout_to_px_matches_page_point`] |
//! | 换算 | `px_to_layout` 是 `page_point` 的逆、往返误差有界 | [`test_px_to_layout_inverts_page_point`] |
//!
//! # 测试口径：精确映射
//!
//! 规格 §2.6 的左右两点是 `g.x + 1` / `g.x + advance − 1`（**1 毫点**级）。这个精度
//! 只有在 L1→L3 无损的映射下才有意义：真实缩放 1.34 px/pt 时 1 px = 746 毫点，
//! 任何整数像素映射都会把 ±1 毫点吞掉（量化误差 ±373 毫点）。所以边界判据与主力判据
//! 统一用 [`exact_map`]（`zoom_milli = 1_000_000`，1:1 整数对应，**无量化噪声**），
//! 而**带舍入的真实映射**由 §1.6 的换算对拍单独钉住（误差上界是 `1e6/(2·zoom)+1` 毫点）。
//!
//! # 字体
//!
//! 中文/混排用 `assets/fonts/SourceHanSerifSC-Regular.otf`；字体缺失时按仓库惯例
//! `return`（CI 未拉字体就跳过，不假绿）。

use std::collections::BTreeMap;
use std::path::PathBuf;

use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::edit::doc_map::DocMap;
use matia_core::edit::hit::{hit_test, hit_test_doc, hit_test_mapped, Hit};
use matia_core::edit::{layout_to_px, px_to_layout, NodeId, Point2, Px, ViewMap};
use matia_core::geom::Length;
use matia_core::layout::{
    layout, layout_blocks, page_point, paragraphs_from_text, Block, BlockId, BlockKind, GlyphBox,
    LayoutResult, Line, Page, PageSetup,
};
use matia_core::page::Grid;
use matia_core::raster::RasterImage;
use skrifa::{FontRef, GlyphId};

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";
const SAMPLE_REL: &str = "docs/sample/lesson-3p.txt";

/// 精确映射：`zoom_milli = 1_000_000`（1000 px/pt）→ L1 的 1 毫点 = L3 的 1 像素，
/// `layout_to_px`/`px_to_layout` 在这一档上**无损**（往返误差 0），
/// 于是 §2.6 的 `±1 毫点` 取样点可以精确落位。
const EXACT_ZOOM: i32 = 1_000_000;

// ---------------------------------------------------------------- 夹具

/// 合成块的正文度量（量级与 A4 默认 10.5pt 的真实 hhea 度量一致；命中只比整数坐标，
/// 具体数值不重要，但必须 `ascent + descent <= pitch`，否则行带会重叠）。
const BODY_ASCENT: i32 = 12_086;
const BODY_DESCENT: i32 = 3_034;
const BODY_PITCH: i32 = 15_750;
const BODY_SIZE: i32 = 10_500;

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

fn load_sample() -> String {
    std::fs::read_to_string(asset(SAMPLE_REL)).expect("样张缺失：先跑 scripts/bootstrap.sh")
}

/// 真实 3 页样张（`docs/sample/lesson-3p.txt`，21 块、id=7/13 各跨一页）。
fn sample_result(font: &FontRef<'_>) -> LayoutResult {
    let blocks = paragraphs_from_text(&load_sample());
    layout_blocks(&blocks, font, &PageSetup::a4_default())
}

/// 单块真排版（一行或数行，取决于文本长度）。
fn single_block(font: &FontRef<'_>, text: &str) -> LayoutResult {
    layout_blocks(
        &[(BlockKind::Paragraph, text.to_string())],
        font,
        &PageSetup::a4_default(),
    )
}

fn exact_map() -> ViewMap {
    ViewMap {
        zoom_milli: EXACT_ZOOM,
        origin: Point2 { x: Px(0), y: Px(0) },
    }
}

/// 命中一个 **L1** 点（1/1000 pt）：先经 `layout_to_px` 变 L3，再走生产入口。
///
/// 用精确映射，所以 L1 点与像素点一一对应、没有取整噪声（见文件头"测试口径"）。
fn hit_l1(res: &LayoutResult, page: usize, x: i32, y: i32) -> Option<Hit> {
    let vm = exact_map();
    let p = Point2 {
        x: Length::from_milli(x),
        y: Length::from_milli(y),
    };
    hit_test_mapped(res, page, layout_to_px(res, p, vm), vm)
}

/// 某个块第 `line` 行的可点击 y（基线 − 2pt，落在行带内）。
fn band_y(block: &Block, line: usize) -> i32 {
    block.lines[line].baseline.milli() - 2_000
}

/// 合成字形（L1 坐标，`cluster` 是块文本字节区间）。
fn synth_glyph(x: i32, advance: i32, baseline: i32, cluster: (u32, u32)) -> GlyphBox {
    GlyphBox {
        gid: GlyphId::new(1),
        ch: 'x',
        x: Length::from_milli(x),
        baseline: Length::from_milli(baseline),
        advance: Length::from_milli(advance),
        size: Length::from_milli(BODY_SIZE),
        cluster_start: cluster.0,
        cluster_end: cluster.1,
    }
}

fn synth_line(glyphs: Vec<GlyphBox>, baseline: i32) -> Line {
    Line {
        glyphs,
        baseline: Length::from_milli(baseline),
        width: Length::ZERO,
        badness: 0,
    }
}

fn synth_block(id: u32, lines: Vec<Line>) -> Block {
    let top = lines
        .first()
        .map(|line| line.baseline.milli() - BODY_ASCENT)
        .unwrap_or(0);
    Block {
        id: BlockId(id),
        fragment: 0,
        kind: BlockKind::Paragraph,
        // T-073 / ADR-0024：块文本通道（几何测试不消费，空串即旧行为）
        text: String::new(),
        lines,
        top: Length::from_milli(top),
        ascent: Length::from_milli(BODY_ASCENT),
        descent: Length::from_milli(BODY_DESCENT),
        pitch: Length::from_milli(BODY_PITCH),
    }
}

fn synth_res(blocks: Vec<Block>) -> LayoutResult {
    LayoutResult {
        setup: PageSetup::a4_default(),
        pages: vec![Page {
            blocks,
            grid: Grid::new(
                Length::from_milli(BODY_PITCH),
                Length::from_milli(BODY_ASCENT),
            ),
            // P3 通道（T-008）：合成页只有行盒，非行内容恒空。
            items: Vec::new(),
        }],
        glyph_count: 0,
    }
}

/// 测试侧的"块内首行号"独立复算（规格 §2.3-9 的定义，不调实现里的私有助手）。
fn expected_line_origin(res: &LayoutResult, page: usize, block: &Block) -> u32 {
    let mut origin = 0u32;
    for earlier in res.pages.iter().take(page) {
        for b in &earlier.blocks {
            if b.id == block.id && b.fragment < block.fragment {
                origin += b.lines.len() as u32;
            }
        }
    }
    origin
}

/// 每个"簇"在样张里由几个字形构成（键 = (页, 块 id, 簇区间)）。
fn cluster_glyph_counts(res: &LayoutResult) -> BTreeMap<(usize, u32, u32, u32), usize> {
    let mut counts = BTreeMap::new();
    for (page_index, page) in res.pages.iter().enumerate() {
        for block in &page.blocks {
            for line in &block.lines {
                for g in &line.glyphs {
                    *counts
                        .entry((page_index, block.id.0, g.cluster_start, g.cluster_end))
                        .or_insert(0) += 1;
                }
            }
        }
    }
    counts
}

// ---------------------------------------------------------------- 主力判据（§2.6）

#[test]
fn test_hit_test_roundtrip_all_glyphs() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = sample_result(&font);
    assert_eq!(
        res.pages.len(),
        3,
        "样张应排成 3 页（语料变了就重新核对本测试）"
    );

    // 前提（内容断言）：本语料每个簇恰好 1 个字形。左右两点的判据（left→start、
    // right→end）是在这个前提下**精确成立**的；多字形簇的左右点会落在合并盒的
    // 半区上，判据要按"点所在半区"重算（本语料没有，故直接钉死前提）。
    let counts = cluster_glyph_counts(&res);
    let multi: Vec<_> = counts.iter().filter(|(_, n)| **n != 1).collect();
    assert!(
        multi.is_empty(),
        "样张里出现了多字形簇 {multi:?}：§2.6 的左右两点判据需按合并盒重算，先复审语料"
    );

    let content_w = res.setup.content_width().milli();
    let mut checked = 0usize;
    let mut narrow_skips = 0usize;
    // 禁则/挤压会让个别行**宽于版心**（实测 4 个行末 `。`，超出 1.3–7pt）：
    // 这些字形的"右点"按 §2.6 构造会落到版心外，而 §2.3-3 规定版心外的输入返回
    // `None`——两条判据在那里不可同时满足。处置：可点击的字形严格断言 end；
    // 悬挂字形把右点**钳到版心右边界**（§2.3-3 的闭区间端点），断言仍命中同一个簇
    // （字节只可能是簇的两端）。这是本文件唯一偏离 §2.6 字面判据的地方，见交付报告。
    let page_limit = res.pages.len().min(10);
    for page_index in 0..page_limit {
        let page = &res.pages[page_index];
        for block in &page.blocks {
            let origin = expected_line_origin(&res, page_index, block);
            for (line_index, line) in block.lines.iter().enumerate() {
                for g in &line.glyphs {
                    // 前提：单字形簇必须真的占出正宽度，±1 毫点的左右点才落在盒内
                    assert!(
                        g.cluster_start < g.cluster_end,
                        "簇区间必须非空：p{page_index} b{} g{:?}",
                        block.id.0,
                        (g.cluster_start, g.cluster_end)
                    );
                    // 前提：步进 ≤2 毫点的字形没有可区分的左右半，±1 毫点取样失去意义。
                    // 样张里一个都没有（循环后的 `narrow_skips == 0` 是内容断言），
                    // 这里只做防御性跳过。
                    if g.advance.milli() <= 2 {
                        narrow_skips += 1;
                        continue;
                    }

                    // 规格 §2.6：p_left = (g.x + 1, baseline − size/4)，
                    //             p_right = (g.x + advance − 1, baseline − size/4)
                    let y = g.baseline.milli() - g.size.milli() / 4;
                    assert!(
                        g.x.milli() < content_w,
                        "左点必须在版心内：p{page_index} b{} x={} cw={}",
                        block.id.0,
                        g.x.milli(),
                        content_w
                    );
                    let left = hit_l1(&res, page_index, g.x.milli() + 1, y);
                    let right_click_x = g.x.milli() + g.advance.milli() - 1;
                    let right_in_box = right_click_x <= content_w;
                    if !right_in_box {
                        // 悬挂字形：行必须真的超宽，且它必须是行末（内容前提）
                        assert!(
                            line.width.milli() > content_w,
                            "悬挂字形的行必须真的超宽：p{page_index} b{} width={} cw={}",
                            block.id.0,
                            line.width.milli(),
                            content_w
                        );
                        assert_eq!(
                            line.glyphs.last().map(|last| last.cluster_end),
                            Some(g.cluster_end),
                            "悬挂的只能是行末字形：p{page_index} b{} byte={}",
                            block.id.0,
                            g.cluster_end
                        );
                    }
                    let right_click_x = right_click_x.min(content_w);
                    let right = hit_l1(&res, page_index, right_click_x, y);
                    let left = left.unwrap_or_else(|| {
                        panic!(
                            "左点没命中：p{page_index} b{} line{line_index} \
                             byte={}..{} x={}",
                            block.id.0,
                            g.cluster_start,
                            g.cluster_end,
                            g.x.milli()
                        )
                    });
                    let right = right.unwrap_or_else(|| {
                        panic!(
                            "右点没命中：p{page_index} b{} line{line_index} \
                             byte={}..{} x={} adv={} click={}",
                            block.id.0,
                            g.cluster_start,
                            g.cluster_end,
                            g.x.milli(),
                            g.advance.milli(),
                            right_click_x
                        )
                    });

                    assert_eq!(
                        (left.block, left.fragment),
                        (block.id, block.fragment),
                        "左点命中了别的块：p{page_index} line{line_index} byte={}",
                        g.cluster_start
                    );
                    assert_eq!(
                        left.byte_offset, g.cluster_start,
                        "左点必须命中簇 start：p{page_index} b{} line{line_index} \
                         cluster={}..{} got={} before={}",
                        block.id.0, g.cluster_start, g.cluster_end, left.byte_offset, left.before
                    );
                    assert_eq!(
                        (right.block, right.fragment),
                        (block.id, block.fragment),
                        "右点命中了别的块：p{page_index} line{line_index} byte={}",
                        g.cluster_end
                    );
                    if right_in_box {
                        assert_eq!(
                            right.byte_offset,
                            g.cluster_end,
                            "右点必须命中簇 end：p{page_index} b{} line{line_index} \
                             cluster={}..{} got={} before={}",
                            block.id.0,
                            g.cluster_start,
                            g.cluster_end,
                            right.byte_offset,
                            right.before
                        );
                    } else {
                        // 钳到版心右边界后仍必须是**同一簇**的两端之一（不许落中间字节）
                        assert!(
                            right.byte_offset == g.cluster_start
                                || right.byte_offset == g.cluster_end,
                            "悬挂字形钳到版心边界后必须命中本簇边界：p{page_index} b{} \
                             cluster={}..{} got={}",
                            block.id.0,
                            g.cluster_start,
                            g.cluster_end,
                            right.byte_offset
                        );
                    }
                    assert_eq!(
                        left.line_index,
                        origin + line_index as u32,
                        "左点行号必须等于片段累计行号：p{page_index} b{} frag={}",
                        block.id.0,
                        block.fragment
                    );
                    assert_eq!(
                        right.line_index, left.line_index,
                        "同一字形的左右两点必须落在同一行"
                    );
                    checked += 1;
                }
            }
        }
    }
    // 反空转（内容等式而非阈值）：前 10 页每个字形都必须反查一次左右两点
    let expected_glyphs: usize = res
        .pages
        .iter()
        .take(page_limit)
        .map(|page| {
            page.blocks
                .iter()
                .map(|block| {
                    block
                        .lines
                        .iter()
                        .map(|line| line.glyphs.len())
                        .sum::<usize>()
                })
                .sum::<usize>()
        })
        .sum();
    assert_eq!(
        narrow_skips, 0,
        "样张语料不该有步进 ≤2 毫点的字形（±1 毫点左右点判据的前提）"
    );
    assert_eq!(
        checked, expected_glyphs,
        "前 {page_limit} 页每个字形都必须反查一次左右两点"
    );
}

// ---------------------------------------------------------------- §2.4 边界

#[test]
fn test_hit_test_cjk_latin_gap_snaps_to_cluster() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    // 中西文之间有一根 0.25em 的 Gap（`line/mod.rs::between_gap`），它**没有字节**。
    let res = single_block(&font, "中文A中文");
    assert_eq!(res.pages.len(), 1, "五个字必须排在一页内");
    let page = &res.pages[0];
    let block = &page.blocks[0];
    assert_eq!(block.lines.len(), 1, "五个字必须排在一行内");
    let line = &block.lines[0];
    assert_eq!(
        line.glyphs.len(),
        5,
        "中文A中文 → 5 个字形（空白不成 token）"
    );

    let wen = &line.glyphs[1];
    let latin = &line.glyphs[2];
    assert_eq!((wen.ch, latin.ch), ('文', 'A'), "字形顺序");
    let wen_right = wen.x.milli() + wen.advance.milli();
    let gap = latin.x.milli() - wen_right;
    assert!(
        gap > 0,
        "中西文间距必须真的存在（Gap 0.25em），实测 gap={gap}"
    );
    // 隙中点：`gap` 为奇数时 floor 到左半，距离仍是"左 ≤ 右"→ 平局取左
    let mid = wen_right + gap / 2;
    assert!(
        mid > wen_right && mid < latin.x.milli(),
        "取样点必须落在隙里"
    );

    let hit = hit_l1(&res, 0, mid, band_y(block, 0)).expect("隙里的点必须吸附到相邻簇");
    // §2.4-a：平局取左 → 前一个簇（文）的 cluster_end，before = false
    assert_eq!(
        hit.byte_offset, wen.cluster_end,
        "隙中平局必须吸到左簇的 cluster_end：文.byte={}..{} A.byte={}..{}",
        wen.cluster_start, wen.cluster_end, latin.cluster_start, latin.cluster_end
    );
    assert!(
        !hit.before,
        "平局取左时 before 必须为 false（插入点在文之后）"
    );
    assert_eq!(hit.block, block.id);
    // 同一答案的另一种取样：文自己的右半也给出同一个字节偏移（簇优先，不是"最近字形"）
    let inside = hit_l1(&res, 0, wen_right - 1, band_y(block, 0)).expect("文右半必须命中");
    assert_eq!(
        inside.byte_offset, wen.cluster_end,
        "文右半与隙中平局必须是同一个字节偏移"
    );
}

#[test]
fn test_hit_test_ligature_snaps_to_cluster_bounds() {
    // 合成一个"连字"字形：簇区间 0..3（"ffi" 的 3 个字节）由**一个**字形覆盖。
    // 连字内部没有合法插入点：任何 x 只允许返回簇的两端。
    let baseline = BODY_ASCENT; // 行带 = [0, ascent+descent]
    let line = synth_line(vec![synth_glyph(0, 30_000, baseline, (0, 3))], baseline);
    let block = synth_block(0, vec![line]);
    let res = synth_res(vec![block]);
    let y = band_y(&res.pages[0].blocks[0], 0);

    let samples = [1, 7_499, 7_500, 15_000, 22_500, 29_999];
    let mut seen = Vec::new();
    for x in samples {
        let hit = hit_l1(&res, 0, x, y).expect("连字盒内的点必须命中");
        assert_eq!(hit.block, BlockId(0));
        assert!(
            hit.byte_offset == 0 || hit.byte_offset == 3,
            "连字簇内不许落到中间字节：x={x} → byte={}",
            hit.byte_offset
        );
        seen.push(hit.byte_offset);
    }
    // 内容等式：左半 → start(0)，右半（含正中心）→ end(3)
    assert_eq!(seen, vec![0, 0, 0, 3, 3, 3], "连字簇的半区判定");
    assert!(
        hit_l1(&res, 0, 1, y).expect("左点").before,
        "左半 before=true"
    );
    assert!(
        !hit_l1(&res, 0, 29_999, y).expect("右点").before,
        "右半 before=false"
    );
}

#[test]
fn test_hit_test_multi_glyph_cluster_merges() {
    // 多字形簇（阿语 لا = 5 字形同簇的最小形态：这里 2 个字形同簇 0..3）。
    // 合并盒 = [0, 20000]，中心 10000：两个字形中心各点一次，结果都必须是**簇**
    // 的边界（不是字形序号），且按点所在半区给出 start / end。
    let baseline = BODY_ASCENT;
    let line = synth_line(
        vec![
            synth_glyph(0, 10_000, baseline, (0, 3)),
            synth_glyph(10_000, 10_000, baseline, (0, 3)),
            synth_glyph(20_000, 10_000, baseline, (3, 6)),
        ],
        baseline,
    );
    let res = synth_res(vec![synth_block(0, vec![line])]);
    let block = &res.pages[0].blocks[0];
    let y = band_y(block, 0);

    // 第一个字形中心（x=5000，合并盒左半）→ 簇 start
    let first = hit_l1(&res, 0, 5_000, y).expect("第一个字形中心");
    assert_eq!(first.byte_offset, 0);
    assert!(first.before);
    // 第二个字形中心（x=15000，合并盒右半）→ 簇 end
    let second = hit_l1(&res, 0, 15_000, y).expect("第二个字形中心");
    assert_eq!(second.byte_offset, 3);
    assert!(!second.before);
    // 合并盒正中心：右半（`2·dx == width` 不算左半）
    assert_eq!(
        hit_l1(&res, 0, 10_000, y).expect("合并盒中心").byte_offset,
        3
    );
    // 两个字形中心给出**同一个簇**（不是把同一簇算成两个可编辑位置）
    assert_eq!(first.block, second.block);
    assert_eq!(first.line_index, second.line_index);
    // 下一簇照常工作
    assert_eq!(hit_l1(&res, 0, 25_000, y).expect("下一簇").byte_offset, 6);
}

#[test]
fn test_hit_test_zero_width_mark_inherits_box() {
    // 零宽附标：`advance == 0` 的簇没有自己的盒，继承邻居的盒（§2.3-6）。
    let baseline = BODY_ASCENT;

    // 情形 1：零宽簇是**本行第一个** → 继承**后**一个簇的盒 [0, 10000]。
    // 若不继承，它的盒是 [0,0]，x=1000 会落到基字簇（byte=3）。
    let line = synth_line(
        vec![
            synth_glyph(0, 0, baseline, (0, 3)),
            synth_glyph(0, 10_000, baseline, (3, 6)),
        ],
        baseline,
    );
    let res = synth_res(vec![synth_block(0, vec![line])]);
    let block = &res.pages[0].blocks[0];
    let y = band_y(block, 0);
    let left = hit_l1(&res, 0, 1_000, y).expect("继承盒内的点必须命中");
    assert_eq!(
        left.byte_offset, 0,
        "行首零宽簇必须继承后簇的盒：x=1000 → start=0（不继承会得到基字的 3）"
    );
    assert!(left.before);
    let right = hit_l1(&res, 0, 9_000, y).expect("继承盒右半必须命中");
    assert_eq!(
        right.byte_offset, 3,
        "行首零宽簇继承盒的右半 → 它的 end（= 基字 start）"
    );

    // 情形 2：零宽簇不是本行第一个 → 继承**前**一个簇的盒，扫描顺序不受影响。
    let line = synth_line(
        vec![
            synth_glyph(0, 10_000, baseline, (0, 3)),
            synth_glyph(10_000, 0, baseline, (3, 6)),
            synth_glyph(10_000, 10_000, baseline, (6, 9)),
        ],
        baseline,
    );
    let res = synth_res(vec![synth_block(0, vec![line])]);
    let block = &res.pages[0].blocks[0];
    let y = band_y(block, 0);
    assert_eq!(
        hit_l1(&res, 0, 9_000, y).expect("基字右半").byte_offset,
        3,
        "基字右半 → byte=3（= 零宽附标 start）"
    );
    assert_eq!(
        hit_l1(&res, 0, 19_000, y).expect("第三簇").byte_offset,
        9,
        "零宽附标之后的簇照常命中"
    );
}

#[test]
fn test_hit_test_across_page_fragment_line_index() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = sample_result(&font);
    // 找一个跨页片段：同一块在第 2+ 页以 fragment > 0 出现
    let mut found: Option<(usize, &Block)> = None;
    for (page_index, page) in res.pages.iter().enumerate() {
        if let Some(block) = page.blocks.iter().find(|b| b.fragment > 0) {
            found = Some((page_index, block));
            break;
        }
    }
    let (page_index, block) = found.expect("样张必须有跨页片段（id=7/13 各跨一页）");
    let origin = expected_line_origin(&res, page_index, block);
    assert!(origin > 0, "跨页片段前面必须还有行，否则判据空转");

    let line = &block.lines[0];
    let g = &line.glyphs[0];
    let y = g.baseline.milli() - g.size.milli() / 4;
    let hit = hit_l1(&res, page_index, g.x.milli() + 1, y).expect("跨页片段首行必须命中");
    assert_eq!(hit.block, block.id);
    assert_eq!(hit.fragment, block.fragment);
    assert_eq!(
        hit.line_index, origin,
        "第 {page_index} 页首行的 line_index 必须跨片段累计为 {origin}（不是 0）"
    );
    assert!(hit.line_index > 0, "换页后的片段不能从行 0 重新计数");
    assert_eq!(
        hit.byte_offset, g.cluster_start,
        "byte_offset 永远是**块内绝对**字节（与页无关）"
    );
    assert!(
        hit.byte_offset > 0,
        "跨页续接的首个簇不可能在块首（否则就不是续接）"
    );
}

#[test]
fn test_hit_test_line_tail_snaps_to_end() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = single_block(&font, "末行很短。");
    let page = &res.pages[0];
    let block = &page.blocks[0];
    assert_eq!(block.lines.len(), 1, "短文本必须只有一行");
    let line = &block.lines[0];
    let content_w = res.setup.content_width().milli();
    assert!(
        line.width.milli() < content_w,
        "前提：末行是自然宽短行（{} < {}），不能拿 line.width 反推",
        line.width.milli(),
        content_w
    );
    let last = line.glyphs.last().expect("非空行");
    // 版心右边缘（版心内、最后一个字形右侧很远）
    let x = content_w - 1;
    assert!(
        x > last.x.milli() + last.advance.milli(),
        "取样点必须在末簇右侧（行尾空白区）"
    );
    let hit = hit_l1(&res, 0, x, band_y(block, 0)).expect("版心内的行尾必须命中");
    assert_eq!(hit.block, block.id);
    assert_eq!(hit.line_index, 0);
    assert_eq!(
        hit.byte_offset, last.cluster_end,
        "行末吸附必须给末簇 cluster_end（不是 line.width 反推的位置）"
    );
    assert!(!hit.before, "行末吸附 before 必须为 false");
}

#[test]
fn test_hit_test_between_paragraphs_picks_nearest_line() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = layout_blocks(
        &[
            (BlockKind::Paragraph, "第一段。".to_string()),
            (BlockKind::Paragraph, "第二段。".to_string()),
        ],
        &font,
        &PageSetup::a4_default(),
    );
    let page = &res.pages[0];
    assert_eq!(page.blocks.len(), 2, "两段应同页");
    let (b0, b1) = (&page.blocks[0], &page.blocks[1]);
    let b0_bottom = b0.lines.last().expect("非空段").baseline.milli() + b0.descent.milli();
    let b1_top = b1.lines[0].baseline.milli() - b1.ascent.milli();
    let gap = b1_top - b0_bottom;
    assert!(
        gap > 1_000,
        "段后距必须真的存在（实测 gap={gap} 毫点），否则段间判据空转"
    );

    // 离上一段更近 → 命中上一段末行
    let x_tail = b0
        .lines
        .last()
        .expect("非空段")
        .glyphs
        .last()
        .expect("非空行")
        .x
        .milli()
        + b0.lines
            .last()
            .expect("非空段")
            .glyphs
            .last()
            .expect("非空行")
            .advance
            .milli()
        + 1_000;
    let near_prev = hit_l1(&res, 0, x_tail, b0_bottom + gap / 4).expect("段间空白必须命中最近行");
    assert_eq!(near_prev.block, b0.id);
    assert_eq!(near_prev.line_index, b0.lines.len() as u32 - 1);
    assert_eq!(
        near_prev.byte_offset,
        b0.lines
            .last()
            .expect("非空段")
            .glyphs
            .last()
            .expect("非空行")
            .cluster_end,
        "最近上一段末行时，行末吸附给末簇 end"
    );

    // 离下一段更近 → 命中下一段首行（段前）
    let near_next = hit_l1(&res, 0, 0, b1_top - gap / 4).expect("段前空白必须命中下一段首行");
    assert_eq!(near_next.block, b1.id);
    assert_eq!(near_next.line_index, 0);
    assert_eq!(near_next.byte_offset, 0);

    // 平局 → 取**后面**那条（往下点 → 下一行）。真实 gap 奇偶不定，用合成夹具钉平局：
    // 块 0 行带 [0, 15120]，块 1 行带 [17914, 33034] → gap = 2794（偶），中点 16517
    // 到两条行带的距离都是 1397。
    let mut l0 = synth_line(
        vec![synth_glyph(0, 10_000, BODY_ASCENT, (0, 3))],
        BODY_ASCENT,
    );
    l0.width = Length::ZERO;
    let mut l1 = synth_line(vec![synth_glyph(0, 10_000, 30_000, (0, 3))], 30_000);
    l1.width = Length::ZERO;
    let res2 = synth_res(vec![synth_block(0, vec![l0]), synth_block(1, vec![l1])]);
    let tie_y = 16_517;
    let tie = hit_l1(&res2, 0, 0, tie_y).expect("平局点必须命中后面那条行");
    assert_eq!(
        tie.block,
        BlockId(1),
        "平局必须取后面那条（往下点 → 下一行）"
    );
    assert_eq!(tie.line_index, 0);
}

#[test]
fn test_hit_test_outside_content_box_is_none() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = single_block(&font, "版心外不是文本命中。");
    let page = &res.pages[0];
    let block = &page.blocks[0];
    let content_w = res.setup.content_width().milli();
    let content_h = res.setup.content_height().milli();
    let y = band_y(block, 0);
    let x = 1_000;

    // 四个方向各一次：负 x / 超右 / 负 y / 超下
    assert_eq!(
        hit_l1(&res, 0, -1, y),
        None,
        "版心左侧（负坐标）不是文本命中"
    );
    assert_eq!(
        hit_l1(&res, 0, content_w + 1, y),
        None,
        "版心右侧不是文本命中"
    );
    assert_eq!(
        hit_l1(&res, 0, x, -1),
        None,
        "版心上方（负坐标）不是文本命中"
    );
    assert_eq!(
        hit_l1(&res, 0, x, content_h + 1),
        None,
        "版心下方不是文本命中"
    );
    // 页号越界同样 None（不 panic）
    assert_eq!(
        hit_l1(&res, res.pages.len(), x, y),
        None,
        "页号越界不是命中"
    );
}

#[test]
fn test_hit_test_empty_doc_is_none() {
    // 空文档：白纸不是错误（raster.rs 同口径），命中答案是 None
    let empty = LayoutResult {
        setup: PageSetup::a4_default(),
        pages: Vec::new(),
        glyph_count: 0,
    };
    assert_eq!(
        hit_test(
            &empty,
            0,
            Point2 {
                x: Px(100),
                y: Px(100)
            },
            1_340
        ),
        None,
        "空文档（无页）必须返回 None"
    );
    // 有页但没有任何行（防御路径）：同样是 None，不 panic
    let no_lines = synth_res(Vec::new());
    assert_eq!(
        hit_l1(&no_lines, 0, 1_000, 1_000),
        None,
        "版心内没有行时必须返回 None"
    );
}

#[test]
fn test_hit_test_above_first_line_hits_first() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = sample_result(&font);
    let page = &res.pages[0];
    let block = &page.blocks[0];
    let line = &block.lines[0];
    let band_top = line.baseline.milli() - block.ascent.milli();
    assert!(
        band_top > 0,
        "A4 默认首行之上有版心内空间（band_top={band_top}），判据才非空转"
    );
    // 版心左上角：x 命中首簇 start，y 在首行带上方但仍在版心内 → 首行
    let hit = hit_l1(&res, 0, 0, 0).expect("版心左上角必须算点中首行");
    assert_eq!(hit.block, block.id, "版心上内边距点中首块");
    assert_eq!(hit.line_index, 0, "首行带之上的点归首行");
    assert_eq!(
        hit.byte_offset, line.glyphs[0].cluster_start,
        "x=0 命中首簇 start"
    );
    assert_eq!(hit.byte_offset, 0, "首行首簇 = 块文本 0 字节");
    // 首行带顶 −1 也归首行（不是 None）
    let hit2 = hit_l1(&res, 0, 0, band_top - 1).expect("首行带上一毫点也必须归首行");
    assert_eq!(hit2.block, block.id);
    assert_eq!(hit2.line_index, 0);
}

#[test]
fn test_hit_test_zoom_invariant() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = sample_result(&font);
    let block = &res.pages[0].blocks[1]; // 正文首块（不是标题：标题字号更大，量化更粗）
    let g = &block.lines[0].glyphs[0];
    // 取样点：簇内靠左 1/4 处（距左右边界都远于最粗缩放 500 的量化误差 1000 毫点）
    let p = Point2 {
        x: g.x + Length::from_milli(g.advance.milli() / 4),
        y: g.baseline - Length::from_milli(g.size.milli() / 4),
    };

    let mut expected: Option<Hit> = None;
    let mut pixels = Vec::new();
    for zoom in [500, 750, 1_000, 1_340, 2_000, 3_000] {
        let vm = ViewMap {
            zoom_milli: zoom,
            origin: Point2 { x: Px(0), y: Px(0) },
        };
        let px = layout_to_px(&res, p, vm);
        pixels.push(px);
        let hit = hit_test_mapped(&res, 0, px, vm)
            .unwrap_or_else(|| panic!("zoom_milli={zoom} 下同一 L1 点必须命中"));
        match &expected {
            Some(first) => assert_eq!(
                &hit, first,
                "zoom_milli={zoom} 的命中与首次不同：缩放只影响 L3→L1，不许影响结果"
            ),
            None => expected = Some(hit),
        }
    }
    // 反空转：不同缩放下像素点必须真的不同（否则判据没测到缩放）
    assert!(
        pixels.windows(2).any(|w| w[0] != w[1]),
        "六档缩放的 L3 点完全相同——判据空转"
    );
    let hit = expected.expect("至少一档缩放");
    assert_eq!(
        hit.byte_offset, g.cluster_start,
        "1/4 取样点在簇的左半 → 必须命中簇 start"
    );
    assert_eq!(hit.block, block.id);
    assert!(hit.before);
}

#[test]
fn test_hit_test_rejects_bad_zoom() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = single_block(&font, "非法缩放不能 panic，只能返回 None。");
    let px = Point2 {
        x: Px(100),
        y: Px(100),
    };
    assert_eq!(hit_test(&res, 0, px, 0), None, "zoom_milli = 0 → None");
    assert_eq!(hit_test(&res, 0, px, -1_000), None, "负缩放 → None");
    assert_eq!(
        hit_test_mapped(
            &res,
            0,
            px,
            ViewMap {
                zoom_milli: 0,
                origin: Point2 { x: Px(0), y: Px(0) }
            }
        ),
        None,
        "ViewMap 里 zoom_milli = 0 同样 None（防御，不 panic）"
    );
    // 非有限 scale 的 RasterImage → from_raster 饱和成 0 → 反向换算 None（不 panic）
    let bad = RasterImage {
        width: 10,
        height: 10,
        gray: Vec::new(),
        scale: 0.0,
        origin_x: 0.0,
        origin_y: 0.0,
    };
    assert_eq!(
        hit_test_mapped(&res, 0, px, ViewMap::from_raster(&bad)),
        None,
        "退化 scale 的映射必须返回 None"
    );
}

#[test]
fn test_hit_test_overwide_line_still_hits() {
    // 应急断行（`line/mod.rs::emergency_breaks`）会产出**宽于版心**的行。
    // 命中算法与普通行一致：不许按 content_width 裁剪簇盒。
    let baseline = BODY_ASCENT;
    let line = synth_line(
        vec![
            synth_glyph(0, 200_000, baseline, (0, 3)),
            synth_glyph(200_000, 200_000, baseline, (3, 6)),
            synth_glyph(400_000, 200_000, baseline, (6, 9)),
        ],
        baseline,
    );
    let res = synth_res(vec![synth_block(0, vec![line])]);
    let content_w = res.setup.content_width().milli();
    assert!(
        600_000 > content_w,
        "前提：行真的超出版心（600000 > {content_w}）"
    );
    // 版心右边界（仍在版心内）落在第二个簇盒 [400000, 600000] 的左半
    let hit = hit_l1(&res, 0, content_w, band_y(&res.pages[0].blocks[0], 0))
        .expect("超宽行在版心右边界必须命中（不许按版心裁剪）");
    assert_eq!(hit.block, BlockId(0));
    assert_eq!(
        hit.byte_offset, 6,
        "content_width 落在第二簇盒的左半 → 簇 start=6（裁剪会把结果变成 9 或 None）"
    );
    assert!(hit.before);
}

#[test]
fn test_hit_test_kinsoku_short_line_uses_last_cluster() {
    // 行首禁则会把行压短；命中横向必须用**末簇的右边界**，不许用 line.width 反推。
    // 这里把 line.width 谎报成版心宽：如果实现拿它当行尾，x = content_w−1 会被
    // 错误地吸附到"整行宽"处，或落到 None/中间簇。
    let baseline = BODY_ASCENT;
    let content_w = synth_res(Vec::new()).setup.content_width();
    let mut line = synth_line(
        vec![
            synth_glyph(0, 10_000, baseline, (0, 3)),
            synth_glyph(10_000, 10_000, baseline, (3, 6)),
        ],
        baseline,
    );
    line.width = content_w; // 谎报：真实字形只到 x=20000
    let res = synth_res(vec![synth_block(0, vec![line])]);
    let block = &res.pages[0].blocks[0];
    let hit =
        hit_l1(&res, 0, content_w.milli() - 1, band_y(block, 0)).expect("版心内的行尾必须命中");
    assert_eq!(hit.block, block.id);
    assert_eq!(
        hit.byte_offset, 6,
        "必须用末簇 cluster_end=6（拿 line.width 反推会给出错误答案）"
    );
    assert!(!hit.before);
}

// ---------------------------------------------------------------- §1.6 换算对拍

#[test]
fn test_view_map_from_raster_rounds_scale_and_origin() {
    let img = RasterImage {
        width: 100,
        height: 100,
        gray: Vec::new(),
        scale: 1.34,
        origin_x: 0.6,
        origin_y: -0.4,
    };
    let vm = ViewMap::from_raster(&img);
    assert_eq!(vm.zoom_milli, 1_340, "round(1.34 × 1000)");
    assert_eq!(vm.zoom_permille(), 1_340, "permille 反查 = 同一整数");
    assert_eq!(
        vm.origin,
        Point2 { x: Px(1), y: Px(0) },
        "origin = round(0.6)=1 / round(-0.4)=0"
    );
    // A4 1024 px 宽的典型光栅：scale = 1024 / 595.276 ≈ 1.72 → 1720
    let img = RasterImage {
        width: 1024,
        height: 1448,
        gray: Vec::new(),
        scale: 1024.0 / 595.275_590_551_181_1,
        origin_x: 0.0,
        origin_y: 0.0,
    };
    assert_eq!(ViewMap::from_raster(&img).zoom_milli, 1_720);
}

#[test]
fn test_layout_to_px_matches_page_point() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = sample_result(&font);
    let page_limit = res.pages.len().min(10);
    let margin = res.setup.margin.milli();

    // 两档映射：
    //  · 1.34 px/pt：真实画布缩放，只有 ±0.5 px 的四舍五入（整数 px 口径）；
    //  · 1000 px/pt：无损档（1 毫点 = 1 px），可以满足规格 §1.6 的 ≤0.01pt 容差。
    for (scale, lossless) in [(1.34, false), (1000.0, true)] {
        let img = RasterImage {
            width: 1024,
            height: 1448,
            gray: Vec::new(),
            scale,
            origin_x: 0.0,
            origin_y: 0.0,
        };
        let vm = ViewMap::from_raster(&img);
        let zoom = vm.zoom_milli as i64;
        let mut samples = 0usize;
        for page_index in 0..page_limit {
            // 每页取至多 100 个点（按字形序列等距抽样）
            let glyphs: Vec<&GlyphBox> = res.pages[page_index]
                .blocks
                .iter()
                .flat_map(|b| b.lines.iter())
                .flat_map(|l| l.glyphs.iter())
                .collect();
            let step = (glyphs.len() / 100).max(1);
            for g in glyphs.iter().step_by(step) {
                let p = Point2 {
                    x: g.x,
                    y: g.baseline,
                };
                let got = layout_to_px(&res, p, vm);
                // (1) 整数口径：`px × 1_000_000` 与 `(margin + x) × zoom_milli` 的差
                //     必须 ≤ 半格（500_000）——这就是"四舍五入到最近像素"的定义。
                let target_x = i64::from(margin + p.x.milli()) * zoom;
                let target_y = i64::from(margin + p.y.milli()) * zoom;
                let got_x = i64::from(got.x.0) * 1_000_000;
                let got_y = i64::from(got.y.0) * 1_000_000;
                assert!(
                    (got_x - target_x).abs() <= 500_000,
                    "layout_to_px.x 不是最近像素：p{page_index} x={} got={} target={}",
                    p.x.milli(),
                    got.x.0,
                    target_x as f64 / 1e6
                );
                assert!(
                    (got_y - target_y).abs() <= 500_000,
                    "layout_to_px.y 不是最近像素：p{page_index} y={} got={}",
                    p.y.milli(),
                    got.y.0
                );
                // (2) 与 `page_point` 的数学等价：L2(pt) = margin + L1，L3 = origin + L2 × zoom。
                let (pt_x, pt_y) = page_point(&res, p.x, p.y);
                let zoom_px_per_pt = vm.zoom_milli as f64 / 1000.0;
                let expected_x = f64::from(vm.origin.x.0) + pt_x * zoom_px_per_pt;
                let expected_y = f64::from(vm.origin.y.0) + pt_y * zoom_px_per_pt;
                assert!(
                    (f64::from(got.x.0) - expected_x).abs() <= 0.5 + 1e-9,
                    "layout_to_px.x 与 page_point 不等价：{} vs {}（差必须 ≤0.5px）",
                    got.x.0,
                    expected_x
                );
                assert!(
                    (f64::from(got.y.0) - expected_y).abs() <= 0.5 + 1e-9,
                    "layout_to_px.y 与 page_point 不等价：{} vs {}",
                    got.y.0,
                    expected_y
                );
                if lossless {
                    // 无损档：换算回 pt 后与 page_point 的差必须 ≤0.01pt（规格 §1.6 的同口径）
                    let got_pt_x = f64::from(got.x.0) / zoom_px_per_pt;
                    let got_pt_y = f64::from(got.y.0) / zoom_px_per_pt;
                    assert!(
                        (got_pt_x - pt_x).abs() <= 0.01,
                        "无损档 pt 误差超 0.01：{got_pt_x} vs {pt_x}"
                    );
                    assert!(
                        (got_pt_y - pt_y).abs() <= 0.01,
                        "无损档 pt 误差超 0.01：{got_pt_y} vs {pt_y}"
                    );
                }
                samples += 1;
            }
        }
        assert!(
            samples >= page_limit * 10,
            "scale={scale} 只抽到 {samples} 个点——判据空转"
        );
    }
}

#[test]
fn test_px_to_layout_inverts_page_point() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = sample_result(&font);
    let page_limit = res.pages.len().min(10);

    // (1) 无损档（1000 px/pt）：L1 → L3 → L1 必须**逐毫点相等**（规格 §1.6 的 ≤1 毫点，
    //     这里做到 0）；且反查回来的 pt 是 page_point 的逆（≤0.01pt）。
    let lossless = RasterImage {
        width: 1024,
        height: 1448,
        gray: Vec::new(),
        scale: 1000.0,
        origin_x: 0.0,
        origin_y: 0.0,
    };
    let vm = ViewMap::from_raster(&lossless);
    assert_eq!(vm.zoom_milli, EXACT_ZOOM);
    let mut checked = 0usize;
    for page_index in 0..page_limit {
        let glyphs: Vec<&GlyphBox> = res.pages[page_index]
            .blocks
            .iter()
            .flat_map(|b| b.lines.iter())
            .flat_map(|l| l.glyphs.iter())
            .collect();
        let step = (glyphs.len() / 100).max(1);
        for g in glyphs.iter().step_by(step) {
            let p = Point2 {
                x: g.x,
                y: g.baseline,
            };
            let px = layout_to_px(&res, p, vm);
            let back = px_to_layout(&res, px, vm).expect("无损档反向换算必须成功");
            assert_eq!(
                back,
                p,
                "无损档 L1→L3→L1 必须逐毫点相等：p{page_index} x={} y={}",
                p.x.milli(),
                p.y.milli()
            );
            checked += 1;
        }
    }
    assert!(checked >= page_limit * 10, "抽样点太少：{checked}");

    // (2) 真实档（1.34 px/pt）：往返误差上界 = 半像素 = ceil(1e6 / (2·zoom)) 毫点。
    //     这是整数像素量化的**理论下界**，规格 §1.6 的"≤1 毫点"只在无损档成立
    //     （1 px = 746 毫点，任何整数像素映射都装不下 1 毫点）。
    let real = RasterImage {
        width: 1024,
        height: 1448,
        gray: Vec::new(),
        scale: 1.34,
        origin_x: 0.0,
        origin_y: 0.0,
    };
    let vm = ViewMap::from_raster(&real);
    // 严格上界：先正向四舍五入（半像素 = 373.13 毫点），再反向四舍五入（0.5 毫点）
    // → ≤373.63 毫点；取 374。
    let bound = 1_000_000 / (2 * vm.zoom_milli) + 1;
    assert_eq!(bound, 374, "1.34 px/pt 的往返上界 = floor(373.13)+1");
    for page_index in 0..page_limit {
        let glyphs: Vec<&GlyphBox> = res.pages[page_index]
            .blocks
            .iter()
            .flat_map(|b| b.lines.iter())
            .flat_map(|l| l.glyphs.iter())
            .collect();
        let step = (glyphs.len() / 100).max(1);
        for g in glyphs.iter().step_by(step) {
            let p = Point2 {
                x: g.x,
                y: g.baseline,
            };
            let px = layout_to_px(&res, p, vm);
            let back = px_to_layout(&res, px, vm).expect("真实档反向换算必须成功");
            assert!(
                (back.x - p.x).milli().abs() <= bound,
                "真实档 x 往返误差超上界 {bound} 毫点：x={} back={}",
                p.x.milli(),
                back.x.milli()
            );
            assert!(
                (back.y - p.y).milli().abs() <= bound,
                "真实档 y 往返误差超上界 {bound} 毫点：y={} back={}",
                p.y.milli(),
                back.y.milli()
            );
        }
    }

    // (3) 反向：px → L1 → px 必须回到原像素（±1 px；无损档精确相等）
    for pixel in [
        Px(0),
        Px(1),
        Px(37),
        Px(500),
        Px(1_024),
        Px(100_000),
        Px(-5_000),
    ] {
        let p = Point2 { x: pixel, y: Px(0) };
        let back = px_to_layout(&res, p, vm).expect("真实档反向换算必须成功");
        let roundtrip = layout_to_px(&res, back, vm);
        assert!(
            (roundtrip.x.0 - pixel.0).abs() <= 1,
            "px→L1→px 往返差超过 1px：{} → {} → {}",
            pixel.0,
            back.x.milli(),
            roundtrip.x.0
        );
        // 无损档：必须**精确**回到原像素
        let back_exact = px_to_layout(&res, p, vm_exact()).expect("无损档反向换算必须成功");
        let roundtrip_exact = layout_to_px(&res, back_exact, vm_exact());
        assert_eq!(roundtrip_exact, p, "无损档 px→L1→px 必须精确往返（ppm 级）");
    }
}

/// 无损档映射（= `exact_map` 的另一种构造路径，供往返测试共用）。
fn vm_exact() -> ViewMap {
    ViewMap::from_raster(&RasterImage {
        width: 1024,
        height: 1448,
        gray: Vec::new(),
        scale: 1000.0,
        origin_x: 0.0,
        origin_y: 0.0,
    })
}

#[test]
fn test_px_to_layout_roundtrip_bounded_at_each_zoom() {
    // §1.6 "缩放单调"：同一 L1 点在 zoom ∈ {500,…,3000} 下，L1→L3→L1 的误差上界
    // 随缩放变细（`ceil(1e6/(2·zoom))` 单调不增），且实测误差都不超过该上界。
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = single_block(&font, "缩放单调测试：误差上界随 zoom 变细。");
    let g = &res.pages[0].blocks[0].lines[0].glyphs[0];
    let p = Point2 {
        x: g.x,
        y: g.baseline,
    };
    let mut previous_bound = i32::MAX;
    for zoom in [500, 750, 1_000, 1_340, 2_000, 3_000] {
        let vm = ViewMap {
            zoom_milli: zoom,
            origin: Point2 { x: Px(0), y: Px(0) },
        };
        let px = layout_to_px(&res, p, vm);
        let back = px_to_layout(&res, px, vm).expect("合法 zoom 必须能反查");
        let bound = 1_000_000 / (2 * zoom) + 1;
        assert!(
            bound <= previous_bound,
            "误差上界必须随 zoom 单调不增：{zoom}"
        );
        previous_bound = bound;
        assert!(
            (back.x - p.x).milli().abs() <= bound,
            "zoom={zoom} 的 x 误差 {} 超过上界 {bound}",
            (back.x - p.x).milli().abs()
        );
        assert!(
            (back.y - p.y).milli().abs() <= bound,
            "zoom={zoom} 的 y 误差 {} 超过上界 {bound}",
            (back.y - p.y).milli().abs()
        );
    }
}

// ---------------------------------------------------------------- 入口一致性 / 合成层

#[test]
fn test_hit_test_matches_mapped_at_zero_origin() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = single_block(&font, "hit_test 是 hit_test_mapped 的零原点简写。");
    let g = &res.pages[0].blocks[0].lines[0].glyphs[0];
    let zoom = 1_340;
    let vm = ViewMap {
        zoom_milli: zoom,
        origin: Point2 { x: Px(0), y: Px(0) },
    };
    let p = Point2 {
        x: g.x + Length::from_milli(1),
        y: g.baseline - Length::from_milli(1_000),
    };
    let px = layout_to_px(&res, p, vm);
    assert_eq!(
        hit_test(&res, 0, px, zoom),
        hit_test_mapped(&res, 0, px, vm),
        "origin=(0,0) 时两个入口必须逐字段相同"
    );
}

#[test]
fn test_hit_test_doc_maps_block_byte_to_node() {
    let Some(bytes) = load_font() else {
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let tree = Tree {
        format_version: 4,
        nodes: vec![Node {
            id: "par-0001".to_string(),
            kind: "Paragraph".to_string(),
            parent: None,
            unknown: false,
            text: "点击定位节点字节".to_string(),
            props: NodeProps::default(),
        }],
    };
    let res = layout(&tree, &font, &PageSetup::a4_default());
    let map = DocMap::build(&tree).expect("DocMap 构建");
    let g = &res.pages[0].blocks[0].lines[0].glyphs[0];
    let vm = exact_map();
    let p = Point2 {
        x: g.x + Length::from_milli(1),
        y: g.baseline - Length::from_milli(g.size.milli() / 4),
    };
    let px = layout_to_px(&res, p, vm);
    let result = hit_test_doc(&map, &res, 0, px, EXACT_ZOOM).expect("合成命中必须成功");
    assert_eq!(result.node_id, NodeId("par-0001".to_string()));
    assert_eq!(
        result.byte_offset, g.cluster_start as usize,
        "单节点块：块内字节 == 节点内字节"
    );
    assert_eq!(result.line_index, 0);
    assert!(result.before);
}
