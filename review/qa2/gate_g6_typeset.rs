// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **G6 熔断线（可失败版）**：ADR-0012 的 typography-probe 不变量门。
//!
//! 原熔断线是「第 6 个月仍排不出一页完整中文 PDF → 熔断」——
//! 引擎已经能排出 PDF，于是这条线**永远不会触发**，等于没有门。
//! 本文件把"能不能排"换成"排得对不对"，每条都可量化、可失败：
//!
//! 1. 能排：≥1 页、每页 ≥1 块、每块 ≥1 行、字形全部落地（无空块）；
//! 2. 行宽误差 ≤ 0.5%（千分之五）—— 只看块内非末行（末行按 parfillskip 豁免）；
//! 3. 禁则违规 == 0（行首不是 FORBIDDEN_HEAD、行尾不是 FORBIDDEN_TAIL）；
//! 4. PDF 有文本层（`/ToUnicode`）—— 否则 G6 差分无从测量、也无法检索。
//!
//! 行宽误差怎么来的（这就是"行宽误差"这个数的定义）：
//!   `err_permille = |版心宽 - 行自然宽| * 1000 / 版心宽`，
//!   行自然宽 = 该行最后一个字形的 `x + advance`（= 该行真实推进量，见 layout.rs）。
//!   两端对齐做对时，除末行外每行都应填满版心 → 误差 ≈ 0；
//!   现在实现是"左对齐不撑满"，所以这个数就是当前拉伸缺口的度量。

use std::collections::BTreeMap;

use matia_core::geom::Length;
use matia_core::layout::{layout_blocks, paragraphs_from_text, BlockKind, PageSetup};
use matia_core::line::{is_head_forbidden, is_tail_forbidden};
use skrifa::{FontRef, MetadataProvider};

const FONT_REL: &str = "../../assets/fonts/SourceHanSerifSC-Regular.otf";
const SAMPLE_REL: &str = "../../docs/sample/lesson.txt";
const TOL_PER_MILLE: i32 = 5; // 0.5%

fn asset(rel: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)
}

fn reverse_cmap(font: &FontRef<'_>) -> BTreeMap<u32, char> {
    let mut m = BTreeMap::new();
    for (cp, gid) in font.charmap().mappings() {
        if let Some(c) = char::from_u32(cp) {
            m.entry(gid.to_u32()).or_insert(c);
        }
    }
    m
}

/// 一次测量的全部数值（打印出来就是 G6 的"测量值"）。
#[derive(Debug, Default)]
struct Report {
    pages: usize,
    blocks: usize,
    lines: usize,
    empty_blocks: usize,
    /// (误差千分比, 块 id, 行号, 行宽, 版心宽)
    width_violations: Vec<(i32, u32, usize, i32, i32)>,
    max_err_permille: i32,
    head_violations: Vec<(u32, usize, char)>,
    tail_violations: Vec<(u32, usize, char)>,
    /// (块 id, 实得行数, 按版心宽物理最少应有的行数)
    break_short: Vec<(u32, usize, usize)>,
}

fn measure(
    font: &FontRef<'_>,
    blocks: &[(BlockKind, String)],
    setup: &PageSetup,
) -> (Report, matia_core::layout::LayoutResult) {
    let rev = reverse_cmap(font);
    let res = layout_blocks(blocks, font, setup);
    let avail = setup.content_width();
    let mut r = Report {
        pages: res.pages.len(),
        ..Default::default()
    };
    for page in &res.pages {
        for b in &page.blocks {
            r.blocks += 1;
            if b.lines.is_empty() {
                r.empty_blocks += 1;
            }
            let n = b.lines.len();
            // 断行忠实性：自然总宽 / 版心宽 = 物理最少行数；行数不能比这更少
            let total_w: i64 = b
                .lines
                .iter()
                .flat_map(|l| l.glyphs.iter())
                .map(|g| g.advance.milli() as i64)
                .sum();
            let min_lines = ((total_w + avail.milli() as i64 - 1) / avail.milli().max(1) as i64) as usize;
            if n < min_lines.max(1) {
                r.break_short.push((b.id.0, n, min_lines));
            }
            for (i, l) in b.lines.iter().enumerate() {
                r.lines += 1;
                // 行宽：非末行必须填满版心（末行 parfillskip 豁免）
                if i + 1 < n {
                    let last = l.glyphs.last();
                    let w = last.map(|g| g.x + g.advance).unwrap_or(Length::ZERO).milli();
                    let err = ((avail.milli() - w).abs() as i64 * 1000 / avail.milli().max(1) as i64)
                        as i32;
                    r.max_err_permille = r.max_err_permille.max(err);
                    if !Length::from_milli(w).within_ratio(avail, TOL_PER_MILLE) {
                        r.width_violations.push((err, b.id.0, i, w, avail.milli()));
                    }
                }
                // 禁则：行首不能是禁头字符，行尾不能是禁尾字符
                if let Some(g) = l.glyphs.first() {
                    if let Some(c) = rev.get(&g.gid.to_u32()) {
                        if is_head_forbidden(*c) {
                            r.head_violations.push((b.id.0, i, *c));
                        }
                    }
                }
                if let Some(g) = l.glyphs.last() {
                    if let Some(c) = rev.get(&g.gid.to_u32()) {
                        if is_tail_forbidden(*c) {
                            r.tail_violations.push((b.id.0, i, *c));
                        }
                    }
                }
            }
        }
    }
    (r, res)
}

/// PDF 是否写了文本层（可检索/可复制）。骨架 PDF 只有轮廓，没有 `/ToUnicode`。
fn pdf_has_text_layer(pdf: &[u8]) -> bool {
    let s = String::from_utf8_lossy(pdf);
    s.contains("/ToUnicode") && s.contains("/Font")
}

#[test]
fn test_g6_typeset_invariants() {
    let font_bytes = std::fs::read(asset(FONT_REL)).expect("字体缺失：先跑 scripts/bootstrap.sh");
    let font = FontRef::new(&font_bytes).expect("字体解析失败");
    let text = std::fs::read_to_string(asset(SAMPLE_REL)).expect("样张缺失");
    let blocks = paragraphs_from_text(&text);
    let setup = PageSetup::a4_default();

    let (r, res) = measure(&font, &blocks, &setup);
    let pdf = matia_core::render::pdf::layout_to_pdf(&res, &font);

    println!("G6 测量值：");
    println!("  页数 = {}", r.pages);
    println!("  块数 = {}（空块 {}）", r.blocks, r.empty_blocks);
    println!("  行数 = {}", r.lines);
    println!(
        "  行宽误差最大值 = {:.2}%（阈值 {:.2}%），违规 {} 行",
        r.max_err_permille as f64 / 10.0,
        TOL_PER_MILLE as f64 / 10.0,
        r.width_violations.len()
    );
    println!(
        "  禁则违规 = {}（行首 {} + 行尾 {}）",
        r.head_violations.len() + r.tail_violations.len(),
        r.head_violations.len(),
        r.tail_violations.len()
    );
    println!("  PDF 文本层 = {}", pdf_has_text_layer(&pdf));
    println!("  断行忠实性违规 = {}（行数少于物理最少行数）", r.break_short.len());
    for (id, got, want) in r.break_short.iter().take(5) {
        println!("    断行: 块 {id} 只有 {got} 行，版心宽下物理最少需 {want} 行");
    }
    for (err, id, i, w, a) in r.width_violations.iter().take(5) {
        println!("    行宽: 块 {id} 第 {i} 行 宽 {w} 版心 {a} 误差 {err}‰");
    }
    for (id, i, c) in r.head_violations.iter().take(5) {
        println!("    禁头: 块 {id} 第 {i} 行行首是 {c:?}");
    }
    for (id, i, c) in r.tail_violations.iter().take(5) {
        println!("    禁尾: 块 {id} 第 {i} 行行尾是 {c:?}");
    }

    let mut fails: Vec<String> = Vec::new();
    // 1) 能排
    if r.pages == 0 {
        fails.push("一页都没排出来".into());
    }
    if r.blocks == 0 || r.lines == 0 {
        fails.push("排出来是空的（0 块或 0 行）".into());
    }
    if r.empty_blocks > 0 {
        fails.push(format!("{} 个空块（只有 id 没有字）", r.empty_blocks));
    }
    // 2) 行宽误差
    if !r.width_violations.is_empty() {
        let (err, id, i, w, a) = r.width_violations[0];
        fails.push(format!(
            "行宽误差超 {:.1}%：{} 行越界，最差 块 {id} 第 {i} 行 {w}/{a} 毫点（{:.2}%）",
            TOL_PER_MILLE as f64 / 10.0,
            r.width_violations.len(),
            err as f64 / 10.0
        ));
    }
    // 3) 断行忠实性
    if !r.break_short.is_empty() {
        let (id, got, want) = r.break_short[0];
        fails.push(format!(
            "{} 个块的行数少于物理最少行数（块 {id} 实得 {got} 行，需 ≥{want} 行）→ 断行用的是错误的版心宽",
            r.break_short.len()
        ));
    }
    // 4) 禁则
    if !r.head_violations.is_empty() || !r.tail_violations.is_empty() {
        fails.push(format!(
            "禁则违规 {} 处（行首 {:?}）",
            r.head_violations.len() + r.tail_violations.len(),
            r.head_violations.first()
        ));
    }
    // 5) 文本层
    if !pdf_has_text_layer(&pdf) {
        fails.push("PDF 没有文本层（无 /ToUnicode）→ 不可检索、G6 差分无法测量".into());
    }

    assert!(fails.is_empty(), "G6 未通过：\n  - {}", fails.join("\n  - "));
}
