// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! G6 排版熔断门（ADR-0012 的 typography-probe 落地）。
//!
//! 为什么不用"第 6 个月排不出一页中文 PDF"当门：那条早就满足了 → 永不触发 → 等于没门。
//! 本门问的是「排得对不对」，四条判据都可测量、可复现：
//!
//! 1. **行宽误差**：每个块除最后一行外，行的**实现宽度**必须落在版心 0.5% 内
//!    （`Length::within_ratio(_, _, 5)`）。宽度不是问布局要的，而是从**字形位置**
//!    量出来的（`last.x + last.advance`），所以"自己报一个好数字"骗不过去。
//! 2. **禁则违规 == 0**：任何非段首行不得以行首禁则字符开头，
//!    任何非段末行不得以行尾禁则字符结尾。
//! 3. **块内行数 ≥ 物理最少行数**：`ceil(总步进 / 版心宽)`。行数多于物理下界说明
//!    断行在浪费版面（把一行拆成两行），是"排得出来但排得差"。
//! 4. **PDF 有文本层**：`/Font` 与 `/ToUnicode` 各至少一处；没有文本层的 PDF 不可检索，
//!    差分与内容断言都无从抽取。
//!
//! 依赖的公开面（都是已稳定的）：`layout::{layout_blocks, paragraphs_from_text, PageSetup}`、
//! `line::{is_head_forbidden, is_tail_forbidden}`、`geom::Length`、`render::pdf::layout_to_pdf`，
//! 以及 `GlyphBox.{ch, x, advance}`。
//!
//! **当前预期是红的**（第 4 条）：PDF 文本层（Type3 + ToUnicode）落地前 `/Font` 数为 0。
//! 因此本测试是 `#[ignore]`，由 `.github/workflows/ci.yml` 的 `g6` job 显式 `--ignored` 运行，
//!**不得**加 `|| true`。字体子集/文本层落地后，删掉 `#[ignore]` 并把它加回 `make gates`。
//!
//! 手动运行：`bash tools/gate-g6-typeset.sh`

use matia_core::geom::Length;
use matia_core::layout::{layout_blocks, paragraphs_from_text, LayoutResult, PageSetup};
use matia_core::line::{is_head_forbidden, is_tail_forbidden};
use skrifa::FontRef;

/// 行宽误差容差：0.5%（5‰）。
const WIDTH_TOL_PER_MILLE: i32 = 5;

/// 读样张字体。缺字体必须**红**：没有字体度量的排版门毫无意义。
fn font_bytes() -> Vec<u8> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    );
    std::fs::read(p).unwrap_or_else(|e| {
        panic!("G6 需要样张字体 {p}（scripts/bootstrap.sh 或 tools/fetch-fonts.sh 会拉）：{e}")
    })
}

/// 样张正文：中英混排、标点密集、含超长词与空行分段。
///
/// 内容固定（不随机）：熔断线要能跨机器对比，随机样张会让"红了"无法归因。
fn sample_text() -> String {
    let mut s = String::from("# 中文排版熔断样张\n\n");
    let bodies = [
        "排版引擎的第一条不变量是「版心必须被填满」，末行除外：末行由 parfillskip 接管，\
         强行撑满会把一句话的最后几个字拆到两行。",
        "Knuth-Plass 与贪心断行的差别在坏行率：贪心只看当前行，KP 会为了后面几行牺牲当前行的美观，\
         因此在窄栏里坏行明显更少。",
        "禁则处理是中文排版与西文排版的第一个分水岭：。，、；：？！不得出现在行首，\
         （《「『【不得出现在行尾。",
        "中西文混排需要 0.25em 的间隙，例如 Matia 排版引擎与 Rust 2021 edition 之间。",
        "超长词必须能被切开，否则它会顶穿版心：supercalifragilisticexpialidocious-anti-disestablishmentarianism。",
        "分页与断行是两件事：断行决定行，分页决定页；页内行高之和不得超过版心高度，\
         单行高于版心是唯一的物理例外。",
        "两端对齐的实现口径必须是定点整数，否则同一份文档在不同机器上会差出一个字形位置。",
        "样张还要覆盖「数字与单位」：A4 是 210mm × 297mm，25mm 边距，正文 10.5pt，行距 1.5 倍。",
    ];
    for (i, b) in bodies.iter().enumerate() {
        if i == 4 {
            s.push_str("# 超长词与分页\n\n");
        }
        s.push_str(b);
        s.push_str("\n\n");
    }
    // 重复若干轮，保证跨页（不只一页）
    let round = bodies.concat();
    for _ in 0..2 {
        s.push_str(&round);
        s.push_str("\n\n");
    }
    s
}

/// 一行从字形位置量出来的实现宽度。
///
/// 行尾若是胶/惩罚点，它们不产生字形，所以 `last.x + last.advance` 就是这一行
/// 走到断点为止的真实宽度（`first.x == 0`，行首从版心左边缘起排）。
fn measured_line_width(glyphs: &[matia_core::layout::GlyphBox]) -> Option<Length> {
    let first = glyphs.first()?;
    let last = glyphs.last()?;
    Some(last.x + last.advance - first.x)
}

/// 把一个块（可能跨页拆成多片）的所有行按 id 聚起来。
fn lines_by_block(res: &LayoutResult) -> Vec<(u32, Vec<&matia_core::layout::Line>)> {
    let mut out: Vec<(u32, Vec<&matia_core::layout::Line>)> = Vec::new();
    for page in &res.pages {
        for b in &page.blocks {
            match out.iter_mut().find(|(id, _)| *id == b.id.0) {
                Some((_, v)) => v.extend(b.lines.iter()),
                None => out.push((b.id.0, b.lines.iter().collect())),
            }
        }
    }
    out
}

#[test]
fn test_gate_g6_typeset_invariants() {
    // 2026-12-12：PDF 文本层（Type3 + ToUnicode）已落地，/Font 与 /ToUnicode 均非 0，
    // 本门由 `#[ignore]` 转正，进入 `make gates` 与 CI 的常规路径。
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let setup = PageSetup::a4_default();
    setup.validate().expect("A4 预设必须合法");
    let blocks = paragraphs_from_text(&sample_text());
    let res = layout_blocks(&blocks, &font, &setup);

    let cw = setup.content_width();
    let line_count: usize = res
        .pages
        .iter()
        .map(|p| p.blocks.iter().map(|b| b.lines.len()).sum::<usize>())
        .sum();
    let block_count: usize = res.pages.iter().map(|p| p.blocks.len()).sum();
    eprintln!(
        "G6 度量 页数={} 块数={} 行数={} 版心宽={}毫点",
        res.pages.len(),
        block_count,
        line_count,
        cw.milli()
    );

    let grouped = lines_by_block(&res);
    assert!(!grouped.is_empty(), "G6 样张必须至少排出一个块");
    assert!(line_count > 0, "G6 样张必须至少排出一行");

    // ---- 1) 行宽误差 + 2) 禁则 ----
    let mut worst_permille = 0i32;
    let mut worst_abs_milli = 0i64;
    let mut width_violations = 0usize;
    let mut kinsoku_violations = 0usize;
    let mut short_lines = 0usize;
    let mut measured = 0usize;
    let mut exempt_last = 0usize;
    for (id, lines) in &grouped {
        for (i, line) in lines.iter().enumerate() {
            let is_last = i + 1 == lines.len();
            let Some(w) = measured_line_width(&line.glyphs) else {
                continue;
            };
            // 末行受 parfillskip 豁免
            if is_last {
                exempt_last += 1;
            } else {
                measured += 1;
                let abs_err = (w.milli() - cw.milli()).abs() as i64;
                worst_abs_milli = worst_abs_milli.max(abs_err);
                if !w.within_ratio(cw, WIDTH_TOL_PER_MILLE) {
                    width_violations += 1;
                    let err = (abs_err * 1000 / cw.milli().max(1) as i64) as i32;
                    worst_permille = worst_permille.max(err);
                    if width_violations <= 5 {
                        eprintln!(
                            "G6 未通过 行宽 块id={id} 行={i} 实现宽={}毫点 版心={}毫点 误差={}‰",
                            w.milli(),
                            cw.milli(),
                            err
                        );
                    }
                }
            }
            // 禁则：行首（段首行豁免）、行尾（段末行豁免）
            if i > 0 {
                if let Some(g) = line.glyphs.first() {
                    if is_head_forbidden(g.ch) {
                        kinsoku_violations += 1;
                        if kinsoku_violations <= 5 {
                            eprintln!("G6 未通过 禁则 块id={id} 行={i} 行首禁则字符 {:?}", g.ch);
                        }
                    }
                }
            }
            if !is_last {
                if let Some(g) = line.glyphs.last() {
                    if is_tail_forbidden(g.ch) {
                        kinsoku_violations += 1;
                        if kinsoku_violations <= 5 {
                            eprintln!("G6 未通过 禁则 块id={id} 行={i} 行尾禁则字符 {:?}", g.ch);
                        }
                    }
                }
            }
            // 行宽明显不足版心的一半 = 这一行被白白浪费（只在非末行判）
            if !is_last && w.milli() * 2 < cw.milli() {
                short_lines += 1;
            }
        }
    }
    eprintln!(
        "G6 度量 行宽误差最大值={}‰ (阈值 {}‰) 最大绝对误差={}毫点 受检行数={} 超限行数={} 半空行数={} 末行豁免={}",
        worst_permille,
        WIDTH_TOL_PER_MILLE,
        worst_abs_milli,
        measured,
        width_violations,
        short_lines,
        exempt_last
    );
    eprintln!("G6 度量 禁则违规={}", kinsoku_violations);

    // ---- 3) 块内行数 ≥ 物理最少行数 ----
    let mut below_min = 0usize;
    for (id, lines) in &grouped {
        let total = lines.iter().fold(Length::ZERO, |acc, l| {
            l.glyphs.iter().fold(acc, |a, g| a + g.advance)
        });
        // 物理下界：总步进 / 版心宽，向上取整
        let min_lines = ((total.milli().max(0) as i64 + cw.milli() as i64 - 1)
            / cw.milli().max(1) as i64) as usize;
        if lines.len() < min_lines {
            below_min += 1;
            eprintln!(
                "G6 未通过 行数 块id={id} 实际={} 物理最少={} 总步进={}毫点",
                lines.len(),
                min_lines,
                total.milli()
            );
        }
    }
    eprintln!("G6 度量 行数下界 不足块数={}", below_min);

    // ---- 4) PDF 文本层 ----
    let pdf = matia_core::render::pdf::layout_to_pdf(&res, &font);
    let text = String::from_utf8_lossy(&pdf);
    let fonts = text.matches("/Font").count();
    let tounicode = text.matches("/ToUnicode").count();
    eprintln!(
        "G6 度量 PDF 字节数={} /Font={} /ToUnicode={}",
        pdf.len(),
        fonts,
        tounicode
    );

    // ---- 判定：先把度量全部打印出来，再断言（红了也要能看数）----
    let mut bad: Vec<String> = Vec::new();
    if width_violations > 0 {
        bad.push(format!(
            "行宽误差超 0.5% 的行 {width_violations} 条（最大 {worst_permille}‰）"
        ));
    }
    if kinsoku_violations > 0 {
        bad.push(format!("禁则违规 {kinsoku_violations} 处"));
    }
    if below_min > 0 {
        bad.push(format!("{below_min} 个块的行数低于物理下界"));
    }
    if fonts == 0 || tounicode == 0 {
        bad.push(format!(
            "PDF 缺文本层（/Font={fonts} /ToUnicode={tounicode}）：字体子集落地前预期为红"
        ));
    }
    if bad.is_empty() {
        eprintln!("G6 判定 PASS");
    } else {
        for b in &bad {
            eprintln!("G6 未通过 {b}");
        }
        eprintln!("G6 判定 FAIL");
        panic!("G6 未通过：{}", bad.join("；"));
    }
}
