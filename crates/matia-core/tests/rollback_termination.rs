// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-009 回滚终止性（TD-23 / E-6）：**判据是"不挂死"，不是"排版好看"**。
//!
//! ## 这条测试补的是哪个洞
//!
//! `engine-capability-spec.md` §2.5 的验收 3 写着"3 行块 / 2 行容量必须终止"。
//! 当前输入（A4 + 200pt + 「短文本测试。」= 3 行，版心只放得下 2 行）在 TD-23 修法里
//! 由**闸 2**（换页次数上限 `2·total+2`）兜住，报 `MT-2002 "分页零进展"`。
//! T-009 把兜底升级成**结构保证**：回滚走 [`PageMark`] 事务（五项全还）+ 每块一次
//! 撤回额度，额度用尽改硬切兜底——不再靠"跑满 65536 轮等到熔断"。
//!
//! ## 为什么断言"不挂死"必须用线程 + 超时
//!
//! 挂死时 `layout_flow` 永不返回，测试线程会永远卡在调用里（libtest 自身的超时机制
//! 不覆盖"测试没返回"）。所以这里把排版调用放进 `std::thread`，主线程
//! `recv_timeout(5s)`：超时 = 判失败（并让进程退出时把后台线程一起带走）。
//!
//! ## 规格验收句的已知矛盾（T-009 报告"偏离规格"第 1 条）
//!
//! work-split 原文要求这条测试断言 `pages.len()==2` 且"无 1 行片段"。两者数学上不可兼得：
//! 3 行内容按每页 2 行切，只能是 2+1 或 1+2，必有一个 1 行片段；唯一能让 3 行块"整块"
//! 落页的办法是允许块溢出版心（整块 3 行独占一页），而那会把同一输入的既有契约
//! `tests/page_overflow.rs::test_size_200_short_paragraph_fails_fast`
//! （`Err MT-2002` 与逐字文案）改红——该断言按任务硬规则不许动。故本条只断言
//! **终止性 + 既有错误契约**，
//! 段落形状断言不写；硬切路径由 `page_overflow.rs::test_retreat_budget_exhaustion_hard_cuts`
//! 用"可成功排版"的病态输入覆盖（那里证明硬切真的生效且内容守恒）。
//!
//! 跑：`cargo test -p matia-core --test rollback_termination -- --nocapture`

use std::sync::mpsc;
use std::time::{Duration, Instant};

use matia_core::error::Code;
use matia_core::facade::LayoutEngine;
use matia_core::geom::Length;
use matia_core::layout::{first_baseline, line_pitch, BlockKind, LayoutResult, PageSetup};
use matia_core::outline::vertical_metrics;
use matia_core::page::Grid;
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";

/// 线程往返的硬上限：**判据是"不挂死"**，远大于实测（debug 约 1 ms）。
const ROUND_TRIP_BUDGET: Duration = Duration::from_secs(5);
/// 结构终止的时限：旧实现是"跑到 65536 轮"级别的挂死，这里要求同量级于"最多几次回滚"。
const FAST_BUDGET: Duration = Duration::from_secs(1);
/// 与 `layout/stack.rs` 的 `ORPHAN_LINES` / `WIDOW_LINES` 对齐（规格落进模板前的定值）。
const ORPHAN: usize = 2;
const WIDOW: usize = 2;

fn asset(rel: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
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

/// 复刻 pass 1 的基线网格，测试才有资格**独立**算临界值（不读被测实现）。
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

/// 正文首行的**行底**（基线 + descent）＝ `stack.rs::line_bottom` 的同一口径。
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

/// 在**独立线程**里跑一次排版，主线程最多等 [`ROUND_TRIP_BUDGET`]。
///
/// 返回 `(排版结果, 排版耗时)`。超时直接 panic：**判据是"不挂死"**。
fn layout_with_watchdog(
    text: String,
    setup: PageSetup,
    font_bytes: Vec<u8>,
) -> (
    Result<LayoutResult, matia_core::error::MatiaError>,
    Duration,
) {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let started = Instant::now();
        // 主线程刚用同一份字节解析成功过，这里失败属于环境损坏，直接 panic（测试代码）。
        let font = FontRef::new(&font_bytes).expect("字体解析失败");
        let out = Flow.layout_flow(&blocks_of(&text), &font, &setup);
        let _ = tx.send((out, started.elapsed()));
    });
    match rx.recv_timeout(ROUND_TRIP_BUDGET) {
        Ok(v) => v,
        Err(_) => panic!(
            "TD-23 回归：排版调用 {ROUND_TRIP_BUDGET:?} 未返回（疑似死循环/挂死）。\
             后台线程仍在跑——这正是 T-009 要用结构保证消灭的失败模式。"
        ),
    }
}

/// **T-009 验收**：3 行块 / 2 行容量必须**终止**，并保持既有错误契约（MT-2002）。
///
/// 几何前提全部**独立**算出（不读被测实现）：
/// - 200pt 下「短文本测试。」断成 3 行；
/// - A4 版心只能放 2 行（容量=2，闸 1 不触发，走的是分页决策/硬切那条路）；
/// - `para_split_allowed(3, at, 2, 2)` 对任意 `at` 都假（表格下方显式断言）。
///
/// 断言：
/// 1. 返回（`recv_timeout(5s)` 不超时）；
/// 2. `Err(MT-2002)`，且文案与 TD-23 的既有契约**逐字一致**（`page_overflow` 钉着）；
/// 3. 耗时 < 1s（结构终止：最多"撤回额度 + 1 次硬切"步，不是 65536 轮熔断）。
#[test]
fn test_three_line_block_over_two_page_capacity_terminates() {
    let Some(bytes) = load_font() else { return };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };

    let mut setup = PageSetup::a4_default();
    setup.body_size = Length::from_milli(200_000); // 200pt
    assert_eq!(setup.validate(), Ok(()), "前提：200pt 的 A4 版式本身合法");

    let text = "短文本测试。";
    let n = total_lines(&setup, &font, text);
    assert_eq!(n, 3, "前提：6 个字在 200pt 下断成 3 行");
    let cap = capacity(&setup, &font);
    assert_eq!(cap, 2, "前提：版心只放得下 2 行");
    // 这个输入是"孤寡行无解"形状：3 行块在阈值 2/2 下**没有**任何合法断点。
    for at in 0..=n {
        assert!(
            !matia_core::page::para_split_allowed(n, at, WIDOW, ORPHAN),
            "前提：para_split_allowed({n}, {at}, {WIDOW}, {ORPHAN}) 必须为假（孤寡行无解）"
        );
    }

    let (out, elapsed) = layout_with_watchdog(text.to_string(), setup, bytes);
    println!("[T-009] 3 行块 / 2 行容量：返回耗时 {elapsed:?}");

    let err = match out {
        Ok(res) => panic!(
            "3 行块 / 2 行容量应当按既有契约报 MT-2002，实际排出 {} 页 / {} 字形",
            res.pages.len(),
            res.glyph_count
        ),
        Err(e) => e,
    };
    assert_eq!(
        err.code,
        Code::LayoutPageTooShort,
        "错误码必须是 MT-2002（LayoutPageTooShort），实际 {}",
        err.code
    );
    assert_eq!(err.code.number(), 2002, "编号必须精确是 2002");
    let expected = format!(
        "分页零进展：{n} 行，版心高 {} 毫点只能放 {cap} 行，孤寡行阈值 {ORPHAN}/{WIDOW} 找不到可用断点",
        setup.content_height().milli()
    );
    assert_eq!(
        err.detail, expected,
        "错误文案必须与 TD-23 既有契约逐字一致（page_overflow 钉着同一句）"
    );
    assert!(
        elapsed < FAST_BUDGET,
        "结构终止要求 < 1s（实测 {elapsed:?}）：额度+硬切最多几步，不许退化成 65536 轮"
    );
}

/// **事务回滚的内容守恒**：会触发孤寡行撤回答器的正常文档，回滚后**一行都不许丢/重**。
///
/// 撤回是唯一会动 `plan` 的分支（`plan.truncate`）；快照少还一项就会丢行或重复落行。
/// 这里把 200pt / 容量 2 的 5 行段落排一遍（它会在孤行侧触发一次撤回：断点 4 → 回移 3），
/// 断言产物的**字形序列**与源文本逐字相同——这是"五项全还"最直接的可机检证据。
#[test]
fn test_retreat_rollback_preserves_content() {
    let Some(bytes) = load_font() else { return };
    let Ok(font) = FontRef::new(&bytes) else {
        return;
    };

    let mut setup = PageSetup::a4_default();
    setup.body_size = Length::from_milli(200_000);
    // 10 个字 → 200pt 下每行 2 字 → 5 行（可合法切：para_split_allowed(5,2)=true）。
    // 用无标点的文本：全角标点会被禁则挪到下一行，行数不再只由"字宽 / 版心宽"决定。
    let text = "排".repeat(10);
    let n = total_lines(&setup, &font, &text);
    assert_eq!(n, 5, "前提：10 个 200pt 的字断成 5 行");
    assert!(
        matia_core::page::para_split_allowed(n, 2, WIDOW, ORPHAN),
        "前提：5 行块在阈值 2/2 下可合法切成 2 + 3"
    );

    let res = Flow
        .layout_flow(&blocks_of(&text), &font, &setup)
        .unwrap_or_else(|e| panic!("5 行块应当能排下（会触发一次撤回），却返回 {e}"));

    // 内容守恒：按页序把字形拼回去，必须与源文本逐字相同（不丢、不重、不乱序）。
    let mut got = String::new();
    for page in &res.pages {
        for block in &page.blocks {
            for line in &block.lines {
                for g in &line.glyphs {
                    got.push(g.ch);
                }
            }
        }
    }
    assert_eq!(got, text, "撤回回滚后字形序列必须与源文本逐字相同");
    assert_eq!(
        res.glyph_count,
        text.chars().count(),
        "字形记账必须等于源字符数（一行都不许丢）"
    );
    let lines: usize = res
        .pages
        .iter()
        .flat_map(|p| &p.blocks)
        .map(|b| b.lines.len())
        .sum();
    assert_eq!(lines, n, "总行数必须等于 pass 1 的行数（一行都不许丢）");
}
