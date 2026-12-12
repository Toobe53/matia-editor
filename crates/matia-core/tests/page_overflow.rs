// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! TD-23 回归：**版心高度装不下一行时必须快速失败**（MT-2002），不许死循环。
//!
//! ## 这条测试补的是哪个洞
//!
//! `--size 200` 曾经把进程挂死（release 10 秒不返回、只能 `kill -9`）。
//! 死因不是"行高 > 版心高"，而是分页循环里的**零进展**：
//! `para_split_allowed(total=3, at, 2, 2)` 对任意 `at` 都 false（要求 `at≥2` 且
//! `total−at≥2`，总行数 3 时无解）→ 孤寡行回滚一路退到 `at=0` → `bi` 归零、
//! `frag_lines` 归零 → `page_empty` 又变 true → 同一行再放一次 → **状态逐位相同**。
//! 每轮只有 `fragment`（u16）在涨：debug 跑 65536 轮后 `attempt to add with overflow`
//! panic，release 静默回绕 → 真死循环。详见 `docs/tech-debt.md` TD-23。
//!
//! ## 四条断言（本文件的全部价值）
//!
//! 1. **容量 0 → MT-2002 且 < 1 秒**：版心比一行的行底还矮，循环一次都不许进。
//!    错误文案逐字比对（含两个毫点数字），不是"有错误就行"。
//! 2. **临界值两侧都钉死**：版心 = 一行的行底 → 正常排 1 页（唯一一行仍在版心内）；
//!    再矮 1 毫点 → MT-2002。判据差一点就退化成"永远报错"或"永远挂死"。
//! 3. **P0 原始输入**（A4 + 200pt + 3 行）→ MT-2002，且文案里的"3 行 / 只能放 2 行"
//!    必须与实测一致；**负控制**：同 200pt 的 12 行段落必须正常分页——
//!    修法若退化成"大字号一律报错"，这条会红。
//! 4. **普通文档不受影响**：A4 默认 + 一行文本 → 1 页 6 字形，新旧入口逐字段相同。
//!
//! 耗时断言用 `std::time::Instant`（< 1s）——它是防"改完还是慢"的那一道：
//! 只断言"有错误"会被"报错前先空转 30 秒"骗过。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use matia_core::error::Code;
use matia_core::facade::LayoutEngine;
use matia_core::geom::Length;
use matia_core::layout::{
    first_baseline, layout_blocks, line_pitch, BlockKind, LayoutResult, PageSetup,
};
use matia_core::outline::vertical_metrics;
use matia_core::page::Grid;
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";
/// 快速失败的预算：远大于实测值（debug 约 0.5ms），只用来抓"改完还是慢"。
const BUDGET: Duration = Duration::from_secs(1);
/// 与 `stack.rs` 的 `ORPHAN_LINES` / `WIDOW_LINES` 对齐（规格落进模板之前的定值）。
const ORPHAN: usize = 2;
const WIDOW: usize = 2;

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 字体缺失时返回 `None`（CI 未拉字体 → 跳过，与仓内其它测试同约定）。
fn load_font() -> Option<Vec<u8>> {
    let bytes = std::fs::read(asset(FONT_REL)).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(bytes)
}

/// TD-23 的对外入口：门面 `LayoutEngine::layout_flow`（公开面已有，返回 `Result`）。
struct Flow;

impl LayoutEngine for Flow {}

fn blocks_of(text: &str) -> Vec<(BlockKind, String)> {
    vec![(BlockKind::Paragraph, text.to_string())]
}

/// 网格步长 = 正文行距与标题行距的最大公约数（与 `layout/build.rs::grid_pitch` 同式）。
fn gcd_len(a: Length, b: Length) -> Length {
    let (mut x, mut y) = (a.milli().unsigned_abs(), b.milli().unsigned_abs());
    while y != 0 {
        let t = x % y;
        x = y;
        y = t;
    }
    Length::from_milli(if x == 0 { 1 } else { x as i32 })
}

/// 复刻 pass 1 的基线网格（`build_blocks` 里那两行），测试才有资格算临界值。
fn grid_of(setup: &PageSetup, font: &FontRef<'_>) -> Grid {
    let (a, d) = vertical_metrics(font, setup.body_size);
    let (ha, hd) = vertical_metrics(font, setup.heading_size);
    let body_pitch = line_pitch(setup, setup.body_size, a, d);
    let head_pitch = line_pitch(setup, setup.heading_size, ha, hd);
    Grid::new(
        gcd_len(body_pitch, head_pitch),
        first_baseline(Length::ZERO, body_pitch, a, d),
    )
}

/// 正文首行的**行底**（基线 + descent）＝ `stack.rs::line_bottom` 的同一口径，
/// 也就是分页判据 `baseline + descent > content_height` 里的左边。
fn first_line_bottom(setup: &PageSetup, font: &FontRef<'_>) -> Length {
    let (a, d) = vertical_metrics(font, setup.body_size);
    let pitch = line_pitch(setup, setup.body_size, a, d);
    grid_of(setup, font).snap_up(first_baseline(Length::ZERO, pitch, a, d)) + d
}

/// 相邻两行的行底差（实测 A4 + 200pt 是 294pt，**不是**网格步长 3pt）。
fn line_step(setup: &PageSetup, font: &FontRef<'_>) -> Length {
    let (a, d) = vertical_metrics(font, setup.body_size);
    let pitch = line_pitch(setup, setup.body_size, a, d);
    let grid = grid_of(setup, font);
    let first = grid.snap_up(first_baseline(Length::ZERO, pitch, a, d)) + d;
    (grid.snap_up(first_baseline(first, pitch, a, d)) + d) - first
}

/// 版心能放几行（与 `stack.rs::lines_per_page` 同一口径，独立算出来用于断言）。
fn capacity(setup: &PageSetup, font: &FontRef<'_>) -> usize {
    let bottom = first_line_bottom(setup, font);
    if bottom > setup.content_height() {
        return 0;
    }
    let step = line_step(setup, font);
    1 + ((setup.content_height() - bottom).milli() / step.milli()) as usize
}

/// A4 宽度与边距不变，只把版心高度钉成 `content`（页高 = 版心 + 上下边距）。
fn setup_with_content(content: Length) -> PageSetup {
    let mut setup = PageSetup::a4_default();
    setup.height = setup.margin + setup.margin + content;
    setup
}

/// pass 1 的行数：用一张足够大的页面排一遍，数出来（与被测的分页逻辑无关）。
fn total_lines(setup: &PageSetup, font: &FontRef<'_>, text: &str) -> usize {
    let mut big = *setup;
    big.height = setup.margin + setup.margin + Length::from_pt(4000);
    let res = Flow
        .layout_flow(&blocks_of(text), font, &big)
        .expect("前提：超大页面必须排得下");
    res.pages
        .iter()
        .flat_map(|p| &p.blocks)
        .map(|b| b.lines.len())
        .sum()
}

/// 断言"快速失败 + 错误码精确 MT-2002 + 文案逐字符合 `expected_detail`"，并返回耗时。
fn expect_mt2002(
    setup: &PageSetup,
    font: &FontRef<'_>,
    text: &str,
    ctx: &str,
    expected_detail: &str,
) -> Duration {
    let started = Instant::now();
    let got = Flow.layout_flow(&blocks_of(text), font, setup);
    let elapsed = started.elapsed();
    let err = match got {
        Ok(res) => panic!(
            "{ctx}：应当返回 MT-2002，实际排出 {} 页 / {} 字形",
            res.pages.len(),
            res.glyph_count
        ),
        Err(e) => e,
    };
    assert_eq!(
        err.code,
        Code::LayoutPageTooShort,
        "{ctx}：错误码必须是 MT-2002（LayoutPageTooShort），实际 {}",
        err.code
    );
    assert_eq!(err.code.number(), 2002, "{ctx}：编号必须精确是 2002");
    assert_eq!(
        err.detail, expected_detail,
        "{ctx}：错误文案必须与实测数字逐字一致"
    );
    assert!(
        elapsed < BUDGET,
        "{ctx}：耗时 {elapsed:?} ≥ {BUDGET:?}——修完必须**快速**失败，不是慢慢失败"
    );
    elapsed
}

/// 1) 版心比一行的行底还矮 → 容量 0 → MT-2002，且 < 1 秒。
#[test]
fn test_content_shorter_than_one_line_fails_fast() {
    let Some(bytes) = load_font() else { return };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };

    let a4 = PageSetup::a4_default();
    let bottom = first_line_bottom(&a4, &font);
    // 版心 = 行底 − 1 毫点：连一行都放不下
    let content = bottom - Length::from_milli(1);
    let setup = setup_with_content(content);
    assert_eq!(
        setup.validate(),
        Ok(()),
        "前提：这个 setup 除高度外必须合法（否则测的是 validate 而不是 TD-23）"
    );
    assert_eq!(capacity(&setup, &font), 0, "前提：这一档的容量必须是 0 行");

    // 文案里的两个数字都来自**源输入**（字体度量 + 版心高），不是被测函数的自述。
    let expected = format!(
        "版心高 {} 毫点 < 单行行底 {} 毫点（容量 0 行）",
        content.milli(),
        bottom.milli()
    );
    let elapsed = expect_mt2002(
        &setup,
        &font,
        "短文本测试。",
        "版心 = 行底 − 1 毫点",
        &expected,
    );
    println!("[TD-23] 容量 0 → MT-2002，耗时 {elapsed:?}");
}

/// 2) 临界：版心**刚好**等于一行的行底 → 排得出 1 页；再矮 1 毫点 → MT-2002。
#[test]
fn test_exactly_one_line_fits_and_one_milli_shorter_fails() {
    let Some(bytes) = load_font() else { return };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };

    let a4 = PageSetup::a4_default();
    let bottom = first_line_bottom(&a4, &font);
    let setup = setup_with_content(bottom);
    assert_eq!(capacity(&setup, &font), 1, "前提：临界点恰好放得下 1 行");

    let started = Instant::now();
    let res: LayoutResult = match Flow.layout_flow(&blocks_of("短文本测试。"), &font, &setup)
    {
        Ok(res) => res,
        Err(e) => panic!("版心 == 行底是**放得下**一行的临界点，却返回了 {e}"),
    };
    let elapsed = started.elapsed();
    assert_eq!(res.pages.len(), 1, "临界点：必须正好排出 1 页");
    assert_eq!(
        res.glyph_count, 6,
        "临界点：6 个字符必须全部落到页上（一个字都不许丢）"
    );
    let line = &res.pages[0].blocks[0].lines[0];
    assert_eq!(
        line.baseline + vertical_metrics(&font, setup.body_size).1,
        setup.content_height(),
        "临界点：唯一一行的行底必须**正好**贴住版心底"
    );
    assert!(elapsed < BUDGET, "临界点也必须快：{elapsed:?}");
    println!("[TD-23] 临界（版心 == 行底）→ 1 页，耗时 {elapsed:?}");

    // 同一条判据的另一侧：矮 1 毫点就必须拒绝（否则"临界"没有意义）
    let shorter = setup_with_content(bottom - Length::from_milli(1));
    let expected = format!(
        "版心高 {} 毫点 < 单行行底 {} 毫点（容量 0 行）",
        (bottom - Length::from_milli(1)).milli(),
        bottom.milli()
    );
    expect_mt2002(
        &shorter,
        &font,
        "短文本测试。",
        "版心 = 行底 − 1 毫点（临界下侧）",
        &expected,
    );
}

/// 3) P0 原始输入：A4 + 200pt + 3 行段落（孤寡行无解）→ MT-2002 且 < 1 秒。
///
/// 这一档是**闸 2**（零进展熔断）负责的：容量是 2 行 ≥ 1，闸 1 不触发。
#[test]
fn test_size_200_short_paragraph_fails_fast() {
    let Some(bytes) = load_font() else { return };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };

    let mut setup = PageSetup::a4_default();
    setup.body_size = Length::from_milli(200_000); // 200pt
    assert_eq!(setup.validate(), Ok(()), "前提：200pt 的 A4 版式本身合法");

    // 两个前提都用**独立于分页逻辑**的方式测出来：
    let n = total_lines(&setup, &font, "短文本测试。");
    assert_eq!(n, 3, "前提：6 个字在 200pt 下断成 3 行");
    let cap = capacity(&setup, &font);
    assert_eq!(
        cap, 2,
        "前提：版心只放得下 2 行 → 闸 1 不触发，必须由闸 2 兜住"
    );

    let expected = format!(
        "分页零进展：{n} 行，版心高 {} 毫点只能放 {cap} 行，孤寡行阈值 {ORPHAN}/{WIDOW} 找不到可用断点",
        setup.content_height().milli()
    );
    let elapsed = expect_mt2002(
        &setup,
        &font,
        "短文本测试。",
        "A4 + 200pt + 3 行段落",
        &expected,
    );
    println!("[TD-23] 200pt 短段落 → MT-2002，耗时 {elapsed:?}");

    // 负控制：同一 200pt，长到能放下孤寡行断点（12 行）就必须正常分页——
    // 修法若退化成"大字号一律报错"，这条会红。
    let long = "短文本测试。".repeat(4);
    let long_lines = total_lines(&setup, &font, &long);
    assert_eq!(long_lines, 12, "负控制：24 个字在 200pt 下断成 12 行");
    let ok = Flow
        .layout_flow(&blocks_of(&long), &font, &setup)
        .unwrap_or_else(|e| panic!("12 行的 200pt 段落应当正常分页，却返回 {e}"));
    assert_eq!(
        ok.pages.len(),
        long_lines / cap,
        "负控制：每页 {cap} 行 → 页数必须是总行数 / {cap}"
    );
    assert_eq!(ok.glyph_count, 24, "负控制：24 个字符必须全部落到页上");
    for page in &ok.pages {
        for b in &page.blocks {
            assert!(
                b.lines.len() >= WIDOW.max(ORPHAN),
                "孤寡行：任何片段的留存行数都不得少于阈值（实际 {} 行）",
                b.lines.len()
            );
            for line in &b.lines {
                assert!(
                    line.baseline + vertical_metrics(&font, setup.body_size).1
                        <= setup.content_height(),
                    "任何一行的行底都不得越出版心"
                );
            }
        }
    }
}

/// 4) 普通文档不受影响：A4 默认 + 一行文本 → 1 页 6 字形（旧 API 逐字段相同）。
#[test]
fn test_normal_document_unaffected() {
    let Some(bytes) = load_font() else { return };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };

    let setup = PageSetup::a4_default();
    let blocks = blocks_of("短文本测试。");

    let ok = Flow
        .layout_flow(&blocks, &font, &setup)
        .unwrap_or_else(|e| panic!("普通文档不该失败：{e}"));
    assert_eq!(ok.pages.len(), 1, "A4 默认：一行文本应排成 1 页");
    assert_eq!(ok.glyph_count, 6, "6 个字符全部落到页上");

    // 旧签名（infallible）保持可用：成功时与门面逐字段相同（失败时退空结果，TD-23 文档里写清）。
    let plain = layout_blocks(&blocks, &font, &setup);
    assert_eq!(plain.pages, ok.pages, "新旧入口的页面内容必须完全一致");
    assert_eq!(
        plain.glyph_count, ok.glyph_count,
        "新旧入口的字形数必须一致"
    );
}
