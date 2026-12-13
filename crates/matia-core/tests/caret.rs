// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-E5 验收：`caret_rect`（插入点 → 页内像素矩形）与光标闪烁。
//!
//! 规格：`docs/dev/editing-layer-spec.md` §1.3（L1→L3 整数换算）、§3.3（页是派生量）、
//! §4.1（`caret_rect` 逐步规则）、§4.2（530 ms 叠层）、§6.1 T-E5、§8（默认值表）。
//!
//! 判据（名字按 T-E5 任务卡）：
//!
//! | # | 判据 | 测试 |
//! |---|---|---|
//! | 1 | 同一簇 start/end 的矩形 x 不同、页/行相同；x/y 是**内容等式** | [`test_caret_rect_at_cluster_start_and_end`] |
//! | 2 | 块内字节递增 → 行内 x 单调不减；跨行时 y 递增；行数/首尾是内容等式 | [`test_caret_rect_byte_monotone`] |
//! | 3 | 跨页块的 caret 落在正确页（页号由排版结果现算，不是存的） | [`test_caret_rect_page_and_fragment`] |
//! | 4 | 闪烁 530 ms 周期（§8 默认值） | [`test_caret_blink_uses_530ms_cycle`] |
//! | 5 | 空文档 / 退化映射 → `None`，不 panic（H1） | [`test_caret_rect_empty_doc_and_bad_zoom_are_none`] |
//!
//! # 夹具口径
//!
//! 用**合成** `LayoutResult`（精确字节区间 + 精确整数坐标）而不是真排版：`caret_rect`
//! 的判据是"字节 → 簇盒/行带"，合成数据能把期望值写成**内容等式**（`margin + x`），
//! 不受字体/断行/禁则影响。真排版的一致性由 T-E2 的 `hit_test` 对拍与 §1.6 的换算
//! 对拍负责（`tests/hit_test.rs`），本文件不重复。
//!
//! `EXACT_ZOOM = 1_000_000`（1000 px/pt）让 L1 的 1 毫点 = L3 的 1 像素，
//! `layout_to_px` 在这一档上**无量化噪声**，于是期望矩形可以逐字段 `assert_eq!`。

use matia_core::doc::{Node, NodeProps, Tree, SUPPORTED_FORMAT};
use matia_core::edit::caret::{
    caret_blink_visible, caret_rect, move_caret, CaretMove, RectPx, CARET_BLINK_PERIOD_MS,
};
use matia_core::edit::doc_map::DocMap;
use matia_core::edit::{Caret, NodeId, Point2, Px, ViewMap};
use matia_core::geom::Length;
use matia_core::layout::{
    Block, BlockId, BlockKind, GlyphBox, LayoutResult, Line, Page, PageSetup,
};
use matia_core::page::Grid;
use skrifa::GlyphId;

// ---------------------------------------------------------------- 常量

/// 合成块的正文度量（量级与 A4 默认 10.5pt 的真实 hhea 度量一致；`ascent + descent
/// <= pitch`，行带不重叠）。
const BODY_ASCENT: i32 = 12_086;
const BODY_DESCENT: i32 = 3_034;
const BODY_PITCH: i32 = 15_750;
const BODY_SIZE: i32 = 10_500;
/// 精确映射：1000 px/pt → `layout_to_px` 无损（1 毫点 = 1 像素）。
const EXACT_ZOOM: i32 = 1_000_000;

// ---------------------------------------------------------------- 夹具

fn node(id: &str, kind: &str, parent: Option<usize>, text: &str) -> Node {
    Node {
        id: id.to_string(),
        kind: kind.to_string(),
        parent,
        unknown: false,
        text: text.to_string(),
        props: NodeProps::default(),
    }
}

/// 单节点块：`Paragraph` 自带文本，`DocMap` 的块 0 = 节点 `par-0001` 的完整文本。
fn single_block_tree(text: &str) -> Tree {
    Tree {
        nodes: vec![node("par-0001", "Paragraph", None, text)],
        format_version: SUPPORTED_FORMAT,
    }
}

/// 精确映射：`origin = (0,0)`、`zoom_milli = 1_000_000`（见文件头）。
fn exact_vm() -> ViewMap {
    ViewMap {
        zoom_milli: EXACT_ZOOM,
        origin: Point2 { x: Px(0), y: Px(0) },
    }
}

/// 一个合成字形（L1 坐标 + 块文本字节区间）。
fn synth_glyph(x: i32, advance: i32, baseline: i32, cluster: (u32, u32)) -> GlyphBox {
    GlyphBox {
        gid: GlyphId::new(1),
        ch: '字',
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

/// 一个片段（`Block`）；`top` 按 `Block` 契约取首行行框顶（基线 − ascent）。
fn synth_block(id: u32, fragment: u16, lines: Vec<Line>) -> Block {
    let top = lines
        .first()
        .map(|line| line.baseline.milli() - BODY_ASCENT)
        .unwrap_or(0);
    Block {
        id: BlockId(id),
        fragment,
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

fn synth_res(pages: Vec<Vec<Block>>) -> LayoutResult {
    let grid = Grid::new(
        Length::from_milli(BODY_PITCH),
        Length::from_milli(BODY_ASCENT),
    );
    LayoutResult {
        setup: PageSetup::a4_default(),
        pages: pages
            .into_iter()
            .map(|blocks| Page {
                blocks,
                grid,
                // P3 通道（T-008）：合成页只有行盒，非行内容恒空。
                items: Vec::new(),
            })
            .collect(),
        glyph_count: 0,
    }
}

fn caret(node_id: &str, byte_offset: usize) -> Caret {
    Caret {
        node_id: NodeId(node_id.to_string()),
        byte_offset,
    }
}

/// 一行中文（每字 3 字节、步进 10500）的合成行：`bytes` 是每字的簇起点。
fn cjk_line(byte_starts: &[u32], baseline: i32) -> Line {
    let glyphs = byte_starts
        .iter()
        .enumerate()
        .map(|(index, start)| {
            let x = i32::try_from(index).expect("夹具行长度") * BODY_SIZE;
            synth_glyph(x, BODY_SIZE, baseline, (*start, start + 3))
        })
        .collect();
    synth_line(glyphs, baseline)
}

// ---------------------------------------------------------------- 判据 1

#[test]
fn test_caret_rect_at_cluster_start_and_end() {
    // 块文本 "AB"（2 字节）在排版结果里是**一个跨两字节的簇**（多字节簇的合成形态；
    // §2.3-6 的合并盒）。插入点 0 = 簇 start，插入点 2 = 簇 end：两条矩形是同一个
    // 行带上的两条边，x 差恰好是簇宽（内容等式，不是阈值）。
    let tree = single_block_tree("AB");
    let map = DocMap::build(&tree).expect("夹具必须能构建 DocMap");
    let res = synth_res(vec![vec![synth_block(
        0,
        0,
        vec![synth_line(
            vec![synth_glyph(10_000, 10_500, 15_000, (0, 2))],
            15_000,
        )],
    )]]);
    let vm = exact_vm();
    let margin = res.setup.margin.milli();

    let start =
        caret_rect(&res, &map, &caret("par-0001", 0), 0, vm).expect("簇起点必须给出矩形（页 0）");
    let end =
        caret_rect(&res, &map, &caret("par-0001", 2), 0, vm).expect("簇终点必须给出矩形（页 0）");

    // 整条矩形的内容等式：x = margin + 簇盒左/右；y = margin + (基线 − ascent)；
    // h = ascent + descent；w = zoom_milli / 1000（§4.1 第 6 步）。
    assert_eq!(
        start,
        RectPx {
            x: Px(margin + 10_000),
            y: Px(margin + 15_000 - BODY_ASCENT),
            w: Px(1_000),
            h: Px(BODY_ASCENT + BODY_DESCENT),
        },
        "簇起点矩形必须是 clamp 前的精确内容等式"
    );
    assert_eq!(
        end,
        RectPx {
            x: Px(margin + 10_000 + 10_500),
            y: Px(margin + 15_000 - BODY_ASCENT),
            w: Px(1_000),
            h: Px(BODY_ASCENT + BODY_DESCENT),
        },
        "簇终点矩形必须是 clamp 前的精确内容等式"
    );

    // 任务卡的字面判据：同一簇 start/end 的 x 不同、页/行相同。
    assert_ne!(start.x, end.x, "同一簇的起点/终点 x 必须不同");
    assert_eq!(start.y, end.y, "同一簇的起点/终点必须同一行（y 相同）");
    assert_eq!(end.x.0 - start.x.0, 10_500, "两端 x 差必须等于簇宽");
    assert_eq!(start.w, end.w);
    assert_eq!(start.h, end.h);

    // 页是算出来的：同一个插入点在别的页不画（壳层只在当前页画光标）。
    assert_eq!(
        caret_rect(&res, &map, &caret("par-0001", 0), 1, vm),
        None,
        "页 1 没有该块，必须返回 None"
    );
}

// ---------------------------------------------------------------- 判据 2

#[test]
fn test_caret_rect_byte_monotone() {
    // 11 个汉字（33 字节）排成 3 行：4 + 4 + 3 字。行内 x = 字序号 × 字宽，
    // 跨行 y = 行序号 × pitch。块内字节递增 → 行内 x 单调不减、跨行 y 递增。
    let text = "中文排版测试一二三四五";
    assert_eq!(text.len(), 33, "夹具文本必须是 11 个 3 字节汉字");
    let tree = single_block_tree(text);
    let map = DocMap::build(&tree).expect("夹具必须能构建 DocMap");
    let res = synth_res(vec![vec![synth_block(
        0,
        0,
        vec![
            // 行 0：字节 0..12（4 字）
            cjk_line(&[0, 3, 6, 9], 15_000),
            // 行 1：字节 12..24（4 字）
            cjk_line(&[12, 15, 18, 21], 15_000 + BODY_PITCH),
            // 行 2：字节 24..33（3 字）
            cjk_line(&[24, 27, 30], 15_000 + 2 * BODY_PITCH),
        ],
    )]]);
    let vm = exact_vm();
    let margin = res.setup.margin.milli();

    // 每个字符边界（含块尾）都取一次矩形：11 个汉字 × 3 字节 + 1 = 12 个插入点。
    let mut rects: Vec<RectPx> = Vec::new();
    for byte in (0..=text.len()).step_by(3) {
        let rect = caret_rect(&res, &map, &caret("par-0001", byte), 0, vm)
            .unwrap_or_else(|| panic!("块内字节 {byte} 必须有矩形"));
        rects.push(rect);
    }
    assert_eq!(rects.len(), 12);

    // 单调性（§4.1 验收判据）：行内 x 单调不减；y 单调不减；换行处 y **严格**递增。
    let mut y_values: Vec<Px> = Vec::new();
    for pair in rects.windows(2) {
        let (prev, next) = (&pair[0], &pair[1]);
        assert!(
            next.y >= prev.y,
            "字节递增时 y 不许倒退：prev={prev:?} next={next:?}"
        );
        if next.y == prev.y {
            assert!(
                next.x >= prev.x,
                "同一行内字节递增时 x 必须单调不减：prev={prev:?} next={next:?}"
            );
        } else {
            assert!(
                next.y > prev.y,
                "跨行时 y 必须严格递增：prev={prev:?} next={next:?}"
            );
        }
        if y_values.last() != Some(&prev.y) {
            y_values.push(prev.y);
        }
    }
    if y_values.last() != Some(&rects.last().expect("非空").y) {
        y_values.push(rects.last().expect("非空").y);
    }
    // 内容等式：恰好 3 个不同的行带顶（= 3 个视觉行）。
    assert_eq!(
        y_values,
        vec![
            Px(margin + 15_000 - BODY_ASCENT),
            Px(margin + 15_000 + BODY_PITCH - BODY_ASCENT),
            Px(margin + 15_000 + 2 * BODY_PITCH - BODY_ASCENT),
        ],
        "每行的矩形 y 必须是「margin + (基线 − ascent)」的精确值"
    );

    // 内容等式：首字节 = 首行首簇左边界；软换行处 = 上一行末簇右边界；
    // 块尾 = 末行末簇右边界。
    assert_eq!(rects[0].x, Px(margin), "块首字节必须落在首行首簇左边界");
    assert_eq!(
        rects[4].x,
        Px(margin + 4 * BODY_SIZE),
        "软换行处（字节 12）必须留在上一行右端（4 字宽）"
    );
    assert_eq!(
        rects[5].x,
        Px(margin + BODY_SIZE),
        "换行后第一个插入点必须回到下一行第 2 个簇起点"
    );
    assert_eq!(
        rects[11].x,
        Px(margin + 3 * BODY_SIZE),
        "块尾必须落在末行末簇右边界（末行 3 字）"
    );
    // 每行高度都等于行带高（内容等式）。
    for rect in &rects {
        assert_eq!(rect.h, Px(BODY_ASCENT + BODY_DESCENT));
        assert_eq!(rect.w, Px(1_000));
    }
}

// ---------------------------------------------------------------- 判据 3

#[test]
fn test_caret_rect_page_and_fragment() {
    // 块 0 被分页拆成两个片段：页 0 = 片段 0（块字节 0..6），
    // 页 1 = 片段 1（块字节 6..15）。页号是 `caret_rect` 从 `LayoutResult` 现算的，
    // `Caret` 里没有页号（§3.3）。
    let text = "跨页片段测"; // 5 字 = 15 字节
    assert_eq!(text.len(), 15);
    let tree = single_block_tree(text);
    let map = DocMap::build(&tree).expect("夹具必须能构建 DocMap");
    let res = synth_res(vec![
        vec![synth_block(
            0,
            0,
            vec![synth_line(
                vec![
                    synth_glyph(10_000, 10_500, 15_000, (0, 3)),
                    synth_glyph(20_500, 10_500, 15_000, (3, 6)),
                ],
                15_000,
            )],
        )],
        vec![synth_block(
            0,
            1,
            vec![synth_line(
                vec![
                    synth_glyph(20_000, 10_500, 15_000, (6, 9)),
                    synth_glyph(30_500, 10_500, 15_000, (9, 12)),
                    synth_glyph(41_000, 10_500, 15_000, (12, 15)),
                ],
                15_000,
            )],
        )],
    ]);
    let vm = exact_vm();
    let margin = res.setup.margin.milli();

    // 片段 0 内的字节 → 页 0；页 1 上不画。
    let on_page0 =
        caret_rect(&res, &map, &caret("par-0001", 0), 0, vm).expect("片段 0 的字节必须落在页 0");
    assert_eq!(on_page0.x, Px(margin + 10_000));
    assert_eq!(
        caret_rect(&res, &map, &caret("par-0001", 0), 1, vm),
        None,
        "片段 0 的字节在页 1 上必须不画"
    );

    // 片段 1 内的字节（簇起点 9）→ 页 1；页 0 上不画。
    let on_page1 =
        caret_rect(&res, &map, &caret("par-0001", 9), 1, vm).expect("片段 1 的字节必须落在页 1");
    assert_eq!(
        on_page1.x,
        Px(margin + 30_500),
        "页 1 的簇起点 x 必须来自片段 1 的画布坐标"
    );
    assert_eq!(on_page1.y, Px(margin + 15_000 - BODY_ASCENT));
    assert_eq!(
        caret_rect(&res, &map, &caret("par-0001", 9), 0, vm),
        None,
        "片段 1 的字节在页 0 上必须不画"
    );

    // 跨页边界字节（= 前片段末字 = 后片段首字）：按 §4.1 第 2 步取第一个覆盖的片段
    // （区间闭）→ 前一片段末行；与第 3-b 步的软换行同一口径：光标留在上一行右端。
    let boundary =
        caret_rect(&res, &map, &caret("par-0001", 6), 0, vm).expect("跨页边界字节必须落在前一片段");
    assert_eq!(
        boundary.x,
        Px(margin + 20_500 + 10_500),
        "跨页边界字节必须落在片段 0 末簇右端"
    );
    assert_eq!(
        caret_rect(&res, &map, &caret("par-0001", 6), 1, vm),
        None,
        "跨页边界字节不在页 1 上重复画"
    );

    // 块尾（== 15）→ 末片段（页 1）末簇右端。
    let tail = caret_rect(&res, &map, &caret("par-0001", 15), 1, vm).expect("块尾必须落在末片段");
    assert_eq!(tail.x, Px(margin + 41_000 + 10_500));
    // 两个片段的 y 都是页内绝对坐标（每页从版心顶起算），可以相同。
    assert_eq!(tail.y, Px(margin + 15_000 - BODY_ASCENT));
}

// ---------------------------------------------------------------- 判据 4

#[test]
fn test_caret_blink_uses_530ms_cycle() {
    // §8：光标闪烁周期 530 ms（占位值）。第 0 相位是亮的（打开文档第一眼可见）。
    assert_eq!(CARET_BLINK_PERIOD_MS, 530);
    for elapsed in [0u64, 1, 300, 529] {
        assert!(caret_blink_visible(elapsed), "{elapsed} ms 应在亮相位");
    }
    for elapsed in [530u64, 531, 800, 1_059] {
        assert!(!caret_blink_visible(elapsed), "{elapsed} ms 应在暗相位");
    }
    assert!(caret_blink_visible(1_060), "第二个周期起点必须回到亮相位");
    assert!(!caret_blink_visible(1_590), "第三个周期中点必须是暗相位");
}

// ---------------------------------------------------------------- 判据 5（防御）

#[test]
fn test_caret_rect_empty_doc_and_bad_zoom_are_none() {
    // 空文档：`DocMap::build` 成功但没有任何块 → `block_byte` 失败 → None，不 panic。
    let empty = Tree {
        nodes: Vec::new(),
        format_version: SUPPORTED_FORMAT,
    };
    let map = DocMap::build(&empty).expect("空文档也必须能构建 DocMap");
    assert_eq!(
        caret_rect(
            &synth_res(Vec::new()),
            &map,
            &caret("par-0001", 0),
            0,
            exact_vm()
        ),
        None,
        "空文档没有可落光标的块"
    );

    // 退化映射（zoom <= 0）：返回 None（与 px_to_layout 同口径的防御，H1：不 panic）。
    let tree = single_block_tree("AB");
    let map = DocMap::build(&tree).expect("夹具必须能构建 DocMap");
    let res = synth_res(vec![vec![synth_block(
        0,
        0,
        vec![synth_line(
            vec![synth_glyph(10_000, 10_500, 15_000, (0, 2))],
            15_000,
        )],
    )]]);
    for zoom in [0i32, -1_000] {
        let vm = ViewMap {
            zoom_milli: zoom,
            origin: Point2 { x: Px(0), y: Px(0) },
        };
        assert_eq!(
            caret_rect(&res, &map, &caret("par-0001", 0), 0, vm),
            None,
            "zoom_milli = {zoom} 时换算无定义，必须返回 None"
        );
    }

    // 未知节点：节点级 caret 解析不出块 → None。
    assert_eq!(
        caret_rect(&res, &map, &caret("not-a-node", 0), 0, exact_vm()),
        None,
        "未知节点不能猜一个块"
    );
}

// ---------------------------------------------------------------- 判据 6（§3.7 视觉行移动）

#[test]
fn test_caret_arrow_down_keeps_column() {
    // §3.7 的判据：同一段内连按 5 次 ↓，`caret_rect.x` 保持不变、y 递增；
    // 每次落点的**字节偏移是内容等式**（下一视觉行同一列的字符）。
    //
    // 夹具是 6 行的同一个块：每行 4 个汉字（12 字节），字号/行距与 A4 正文同量级。
    let text = "汉字".repeat(12); // 24 字 = 72 字节 → 6 行 × 4 字
    assert_eq!(text.len(), 72, "夹具必须是 24 个 3 字节汉字");
    let tree = single_block_tree(&text);
    let map = DocMap::build(&tree).expect("夹具必须能构建 DocMap");
    let lines: Vec<Line> = (0..6)
        .map(|row| {
            let base = 12 * row;
            cjk_line(
                &[base, base + 3, base + 6, base + 9],
                15_000 + (row as i32) * BODY_PITCH,
            )
        })
        .collect();
    let res = synth_res(vec![vec![synth_block(0, 0, lines)]]);
    let vm = exact_vm();
    let margin = res.setup.margin.milli();

    // 起点 = 第 0 行第 2 个字的簇起点（字节 3），列 x = 1 个字宽。
    let mut current = caret("par-0001", 3);
    let first = caret_rect(&res, &map, &current, 0, vm).expect("起点必须有矩形");
    assert_eq!(
        first.x,
        Px(margin + BODY_SIZE),
        "第 2 个字的簇左边必须是 margin + 1 个字宽（内容等式）"
    );
    let mut ys = Vec::new();
    for step in 1..=5 {
        let next = move_caret(&map, &res, &current, CaretMove::LineDown, vm);
        // 内容等式：第 step 次 ↓ 落在第 step 行的同一列（字节 = 12*step + 3）。
        assert_eq!(
            next,
            caret("par-0001", 12 * step + 3),
            "第 {step} 次 ↓ 必须落到第 {step} 个视觉行的同一列"
        );
        let rect = caret_rect(&res, &map, &next, 0, vm).expect("落点必须有矩形");
        assert_eq!(
            rect.x, first.x,
            "第 {step} 次 ↓ 后 x 必须不变（连按 ↓ 保列是 §3.7 的判据）"
        );
        // 内容等式：y = margin + (baseline_row − ascent)。
        assert_eq!(
            rect.y,
            Px(margin + 15_000 + (step as i32) * BODY_PITCH - BODY_ASCENT),
            "第 {step} 次 ↓ 的行带顶必须是该行 baseline − ascent 的精确值"
        );
        ys.push(rect.y);
        current = next;
    }
    // y 严格递增（5 步 5 个新行）。
    for pair in ys.windows(2) {
        assert!(pair[1] > pair[0], "连按 ↓ 的 y 必须严格递增：{ys:?}");
    }

    // 末行再按 ↓：没有下一行、也没有下一页 → 留在末行（no-op，不 panic）。
    let last = move_caret(&map, &res, &current, CaretMove::LineDown, vm);
    assert_eq!(
        last, current,
        "文档末行再按 ↓ 必须停在原处（不能横向吸附到别的字节）"
    );
}
