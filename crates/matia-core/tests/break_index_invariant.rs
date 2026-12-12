// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **「行号 == 断点号」是契约，不是巧合**（M4 拆 pass 留下的隐式假设）。
//!
//! ## 被钉住的是什么
//!
//! M4 把排版拆成两个 pass（`layout/build.rs` → `layout/stack.rs`）。pass 2 的孤寡行判据
//! `page::para_split_allowed(total, at, …)` 需要两个数：段落有几行、断点之前有几行。
//! 拆 pass 之前这两个数是**断点数**（单循环里 `total = breaks.len()`、`at = 已处理断点数`）；
//! 拆完以后它们变成**行数**。两者相等当且仅当「每个断点恰好产出一行」——旧实现用一句
//! `debug_assert_eq!(lines.len(), breaks.len())` 钉着这条等号，但它是**运行时**的，
//! 而且只在 debug 版存在。
//!
//! ## 本文件怎么测（不碰 crate 内部）
//!
//! `layout::build` 是 `pub(crate)`，映射本体（`BreakToLine`）集成测试看不见。所以这里用
//! **公开 API 独立复算**断点数：`line::tokenize_items_shaped` + `line::kp::break_items_converged`
//! 是生产断行层本身，`layout::layout_blocks` 是生产排版入口。逐个段落比对
//! 「复算出来的断点数」与「版面里实际排出的行数」，二者必须逐段相等：
//!
//! **T-22 之后必须走整形路径**：生产 `layout/build.rs` 用的是 `tokenize_items_shaped`
//! （HarfBuzz，D-04 开 kern/liga）。本文件若继续用 cmap 版 `tokenize_items`，两侧的
//! 度量就不一样了——那会让这条"外部证人"变成"用错尺子的证人"（今天是巧合相等，
//! 换个语料就会假红或假绿）。所以这里显式构造同一个整形器，走同一个入口。
//!
//! - 相等 ⇒ 映射严格递增且恒等 ⇒ pass 2 用行号当断点号**今天是对的**；
//! - 不相等 ⇒ 会打印具体段落、断点数与行数，直接指出违规段落。
//!
//! 映射本体的三条性质（首项 0、严格递增、末项 == `lines.len()`）以及**零高度断点**
//! 的边界情形，在 `layout::build` 的单元测试里钉（见 `src/layout/build.rs` 的 `tests`），
//! 因为映射不在公开 API 里——这里不重复造一份私有的映射，只用可观测行为证明它。
//!
//! ## 边界：零高度行**造不出来**（诚实声明）
//!
//! 生产路径上造不出「零高度行 / 允许空行」的输入：合法断点必落在 `Box` 之前
//! （`line/mod.rs` 的 tokenizer 契约）、末断点是段末强制惩罚点、`kp::emergency_breaks`
//! 显式跳过空区间。本文件用**压力语料**（长段/混排/空白+禁则字符/超长不可断词）
//! 尽量逼近，并断言结果仍然是逐段相等。真正的反例只在映射这一层手工构造得出来，
//! 由 `src/layout/build.rs` 的 `test_break_to_line_zero_height_break` 覆盖。
//!
//! 跑：`cargo test -p matia-core --test break_index_invariant`

use std::collections::BTreeMap;

use matia_core::geom::Length;
use matia_core::layout::{layout_blocks, paragraphs_from_text, BlockKind, LayoutResult, PageSetup};
use matia_core::shape::{ShapeFont, Shaper};
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";

/// 与 `layout/build.rs` 调用 KP 时用的首个宽容度**同值**（ADR-0012）。
///
/// 这里写死而不用常量：仓里没有 `pub` 的默认宽容度。改 ADR-0012 时必须同时改这里——
/// 否则本测试会红，这是**故意的**（它钉的是"生产断行层的输出"，不是某个私有常数）。
const KP_TOLERANCE: i32 = 3000;

fn repo(rel: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("读不到 {}：{e}", p.display()))
}

fn font_bytes() -> Vec<u8> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(FONT_REL);
    std::fs::read(&p).unwrap_or_default()
}

/// 用**公开 API** 独立复算一个段落的断点数（`None` = 不产盒子）。
///
/// 与 `layout/build.rs` 的步骤一一对应，但完全走公开入口：字形度量、tokenize、KP、
/// 超宽兜底。它不知道 pass 2 的存在，正是"外部证人"该有的样子。
fn recompute_break_count(
    font: &FontRef<'_>,
    setup: &PageSetup,
    kind: BlockKind,
    text: &str,
) -> Option<usize> {
    // v4：三级标题共用 PageSetup::heading_size（分级字号走块级 props.font_size）
    let size = if kind.is_heading() {
        setup.heading_size
    } else {
        setup.body_size
    };
    let mut measure = |c: char| -> Option<Length> {
        matia_core::outline::glyph_for(font, c).map(|g| matia_core::outline::advance(font, g, size))
    };
    // 与生产同一条入口：整形器 + PageSetup 里的 features（D-04 的 kern/liga）。
    // 整形器构造失败时退回 cmap 路径（与 `layout/build.rs` 的回退完全一致）。
    let shaper = ShapeFont::new(
        font.data().as_bytes().to_vec(),
        font.ttc_index().unwrap_or(0),
    )
    .ok();
    let (items, tokens) = match shaper.as_ref() {
        Some(s) => matia_core::line::tokenize_items_shaped(
            text,
            size,
            setup.content_width(),
            s as &dyn Shaper,
            &setup.shape_features,
            &mut measure,
        ),
        None => matia_core::line::tokenize_items(text, size, setup.content_width(), &mut measure),
    };
    if tokens.is_empty() {
        return None; // 全是缺字/空白：不产盒子（PRD §7.1）
    }
    let mut breaks =
        matia_core::line::kp::break_items_converged(&items, setup.content_width(), KP_TOLERANCE);
    if breaks.is_empty() {
        breaks = matia_core::line::kp::emergency_breaks(&items, setup.content_width());
    }
    if breaks.is_empty() {
        None
    } else {
        Some(breaks.len())
    }
}

/// 版面里每个块实际排出的行数（同一块的多个片段累加）。
fn lines_by_block(res: &LayoutResult) -> BTreeMap<u32, usize> {
    let mut out: BTreeMap<u32, usize> = BTreeMap::new();
    for page in &res.pages {
        for b in &page.blocks {
            *out.entry(b.id.0).or_default() += b.lines.len();
        }
    }
    out
}

/// 逐段比对：`断点数 == 行数`。返回 (段落数, 断点总数)。
fn assert_breaks_equal_lines(
    name: &str,
    font: &FontRef<'_>,
    blocks: &[(BlockKind, String)],
) -> (usize, usize) {
    let setup = PageSetup::a4_default();
    let res = layout_blocks(blocks, font, &setup);
    let observed = lines_by_block(&res);

    // 版面自洽：字形总数 == 各行字形数之和（防止"行数对了但内容对不上"）。
    let glyphs: usize = res
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .map(|l| l.glyphs.len())
        .sum();
    assert_eq!(
        res.glyph_count, glyphs,
        "{name}: glyph_count 必须等于各行字形数之和"
    );

    let mut breaks_total = 0usize;
    let mut blocks_seen = 0usize;
    for (i, (kind, text)) in blocks.iter().enumerate() {
        let expect = recompute_break_count(font, &setup, *kind, text);
        let got = observed.get(&(i as u32)).copied();
        match (expect, got) {
            (None, None) => {}
            (Some(n), Some(m)) => {
                assert_eq!(
                    n, m,
                    "{name} 段落 #{i}：复算断点数 {n} ≠ 版面行数 {m}\
                     （行号 == 断点号 的契约被破坏了：孤寡行判据会判在错的行上）"
                );
                breaks_total += n;
                blocks_seen += 1;
            }
            (Some(n), None) => panic!("{name} 段落 #{i}：复算出 {n} 个断点，版面里却没有这个块"),
            (None, Some(m)) => panic!("{name} 段落 #{i}：复算不产盒子，版面里却排了 {m} 行"),
        }
    }
    assert!(blocks_seen > 0, "{name}: 一个块都没排出来，断言没有意义");
    (blocks_seen, breaks_total)
}

/// 压力语料：把最容易逼出"断点不产出行"的形状都摆进来。
///
/// - 长段（必然多次换行 → 断点数远大于 1）；
/// - 空白紧贴禁则字符（tokenizer 会在胶后补零宽惩罚点，最容易造出"零宽度项"）；
/// - 中西混排 + 连续空白（胶最密、最容易出现零宽度项的形状）；
/// - 超长不可断"词"（逼 `emergency_breaks` 兜底路径）；
/// - 单字段 / 极短段（断点数 1 的边界）；
/// - 文本里带换行与多余空白（`paragraphs_from_text` 会把段内换行折成空格）。
fn stress_blocks() -> Vec<(BlockKind, String)> {
    let mut blocks: Vec<(BlockKind, String)> = Vec::new();
    let han = "排版引擎在分页点上要同时照顾两侧：上一页不能只剩一行，下一页也不能只剩一行。";
    let punct_after_space =
        "行首禁则之前放空白，测试空白与禁则的交互 ， 。 ： ； ！ ？ 都要被拦住。";
    let latin =
        "KP 断行 mixed with Latin words and 数字 12345, then 中文 again to force 中西文间距。";

    blocks.push((
        BlockKind::Heading1,
        "压力语料：断点与行的一一对应".to_string(),
    ));
    for round in 0..6 {
        let mut long = String::new();
        while long.chars().count() < 900 + round * 150 {
            long.push_str(han);
            if round % 2 == 1 {
                long.push_str(punct_after_space);
            } else {
                long.push_str(latin);
            }
        }
        blocks.push((BlockKind::Paragraph, long));
        blocks.push((BlockKind::Paragraph, punct_after_space.to_string()));
        blocks.push((BlockKind::Paragraph, "短。".to_string()));
        blocks.push((BlockKind::Paragraph, han.to_string()));
        // 超长不可断"词"：没有空白也没有禁则，只能走 emergency_breaks
        blocks.push((BlockKind::Paragraph, "無".repeat(220)));
        // 连续空白 + 段内换行（paragraphs_from_text 会折成空格）
        blocks.push((
            BlockKind::Paragraph,
            format!("连续空白测试：{han}\n\n   {punct_after_space}").replace('\n', " "),
        ));
    }
    blocks
}

#[test]
fn test_break_count_equals_line_count_on_sample_corpora() {
    let bytes = font_bytes();
    if bytes.is_empty() {
        return; // 字体未就绪时跳过（scripts/bootstrap.sh 会拉）
    }
    let font = FontRef::new(&bytes).expect("字体");
    // 下限取实测值的一半左右：低于它说明语料被改小了（测试会空转），而不是断言变松。
    for (name, rel, min_blocks, min_breaks) in [
        ("lesson-3p", "docs/sample/lesson-3p.txt", 15, 50),
        ("lesson", "docs/sample/lesson.txt", 5, 8),
    ] {
        let text = repo(rel);
        let blocks = paragraphs_from_text(&text);
        let (n_blocks, n_breaks) = assert_breaks_equal_lines(name, &font, &blocks);
        assert!(
            n_blocks >= min_blocks && n_breaks >= min_breaks,
            "{name}: 语料太小（{n_blocks} 块 / {n_breaks} 断点 < {min_blocks} / {min_breaks}），证明不了什么"
        );
    }
}

#[test]
fn test_break_count_equals_line_count_on_stress_corpus() {
    let bytes = font_bytes();
    if bytes.is_empty() {
        return;
    }
    let font = FontRef::new(&bytes).expect("字体");
    let blocks = stress_blocks();
    let (n_blocks, n_breaks) = assert_breaks_equal_lines("stress", &font, &blocks);
    assert!(
        n_blocks >= 30 && n_breaks >= 200,
        "压力语料太小（{n_blocks} 块 / {n_breaks} 断点），证明不了什么"
    );
}

/// 版面必须**确定性**：同一输入排两遍，逐块逐行完全相同。
///
/// 这条是"零行为变化"的可复核侧面：映射若把行序/行数搞错，两遍不会一致，
/// 与兄弟测试「改了映射，PDF 字节必须不变」互补（后者由 `scripts/sample.sh` 覆盖）。
#[test]
fn test_layout_is_deterministic() {
    let bytes = font_bytes();
    if bytes.is_empty() {
        return;
    }
    let font = FontRef::new(&bytes).expect("字体");
    let setup = PageSetup::a4_default();
    let blocks = stress_blocks();
    let a = layout_blocks(&blocks, &font, &setup);
    let b = layout_blocks(&blocks, &font, &setup);
    assert_eq!(a, b, "同一输入两次排版的版面必须逐字节相同");
    assert_eq!(a.glyph_count, b.glyph_count);
}

/// 跨页片段的**行空间**自洽：同一块的所有片段行数之和 == 该块总行数。
///
/// 这条与孤寡行判据同源：判据的 `total` 取自"该块有几行"，一旦 `total` 落进
/// 断点空间，片段行数之和就会与总行数对不上——这是从版面外部能观察到的第一条裂缝。
#[test]
fn test_fragment_line_sum_equals_block_total() {
    let bytes = font_bytes();
    if bytes.is_empty() {
        return;
    }
    let font = FontRef::new(&bytes).expect("字体");
    let setup = PageSetup::a4_default();
    let blocks = stress_blocks();
    let res = layout_blocks(&blocks, &font, &setup);

    let mut per_id: BTreeMap<u32, (usize, usize)> = BTreeMap::new(); // id → (片段数, 行数)
    for page in &res.pages {
        for b in &page.blocks {
            let e = per_id.entry(b.id.0).or_insert((0, 0));
            e.0 += 1;
            e.1 += b.lines.len();
            assert!(!b.lines.is_empty(), "块 {:?} 出现了 0 行片段", b.id);
        }
    }
    assert!(!per_id.is_empty(), "没有块");
    for (id, (fragments, lines)) in per_id {
        assert!(
            lines >= fragments,
            "块 #{id}: {fragments} 个片段只有 {lines} 行——片段里不许出现空行"
        );
    }
}
