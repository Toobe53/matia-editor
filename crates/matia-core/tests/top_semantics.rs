// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `Block::top` 的语义契约：**片段在页内的绝对顶边**。
//!
//! ## 这条测试补的是哪个洞
//!
//! 旧实现的 `top` 存的是「排版游标当时的值」而不是「块在页内的位置」：
//! 首片段 = 块开始时的 `cursor_y`，**换页后的片段一律 `Length::ZERO`**。
//! 渲染器只按 `Line::baseline` 落笔、从不读 `top`，所以这个错误语义一直
//! **没有任何断言覆盖**——`make sample` 全绿也证不了它（见 `docs/tech-debt.md`
//! 与提交 `f369d0e` 的 W-C 第 1 条）。
//!
//! 它必须先修：浮动体放置、表格垂直居中、跨页表格续接都要一个**可信的绝对 y**，
//! 拿 `top` 拿到 0 的后果是表格跑到页顶、浮动体堆在第一行上。
//!
//! ## 现在的定义（唯一来源：`layout::stack::plan_placements`）
//!
//! ```text
//! top = lines[0].baseline − ascent(该块字号)      // ascent 来自 outline::vertical_metrics
//! ```
//!
//! 它是**页内绝对坐标**（原点 = 版心左上、y 向下，与 `Line::baseline` 同系）：
//! 每页从版心顶重新起算，因此同一块的 `fragment = 1,2,…` 各带自己的 `top`，
//! 换页后不再归零，可与同页任意 y、版心底、浮动体高直接比较。
//!
//! ## 三条断言（本文件的全部价值）
//!
//! 1. **同页顺序**：按 `blocks` 顺序，块的 `top` ≥ 上一个块**末片段的底**
//!    （`末行基线 + descent`）——块与块在页内不许互相压。
//! 2. **换页后的片段 `top` ≠ 0**：这正是旧实现的 bug；A4 下它必须是
//!    `首基线 − ascent` 的正值（正文 = 330 毫点），拿 0 就说明语义退回游标值。
//! 3. **`top` ≤ 首行基线**：行框顶在基线**上方**，且等于 `基线 − ascent`。
//!
//! 三条都写成**全称命题**（遍历所有页所有块），不是抽样：任何一块违规就红。

use std::path::PathBuf;

use matia_core::geom::Length;
use matia_core::layout::{
    layout_blocks, layout_slides, paragraphs_from_text, BlockKind, LayoutResult, PageSetup,
};
use matia_core::outline::vertical_metrics;
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 字体缺失时返回 `None`（CI 未拉字体 → 跳过，与 `layout.rs` 的测试同约定）。
fn load_font() -> Option<Vec<u8>> {
    let bytes = std::fs::read(asset(FONT_REL)).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(bytes)
}

/// 两类块的字号 → hhea 度量。测试自己从字体算，**不读**实现里的任何中间值：
/// 断言与实现同源就等于自证。
struct Metrics {
    body_ascent: Length,
    body_descent: Length,
    head_ascent: Length,
    head_descent: Length,
}

impl Metrics {
    fn of(font: &FontRef<'_>, setup: &PageSetup) -> Self {
        let (body_ascent, body_descent) = vertical_metrics(font, setup.body_size);
        let (head_ascent, head_descent) = vertical_metrics(font, setup.heading_size);
        Self {
            body_ascent,
            body_descent,
            head_ascent,
            head_descent,
        }
    }

    fn ascent(&self, kind: BlockKind) -> Length {
        // 三级标题共用标题度量（分级字号走块级 props.font_size）
        if kind.is_heading() {
            self.head_ascent
        } else {
            self.body_ascent
        }
    }

    fn descent(&self, kind: BlockKind) -> Length {
        if kind.is_heading() {
            self.head_descent
        } else {
            self.body_descent
        }
    }
}

/// 全称检查的计数（用来做「反空转」：断言跑过多少块）。
#[derive(Debug, Default, PartialEq, Eq)]
struct Stats {
    pages: usize,
    blocks: usize,
    /// `fragment ≥ 1` 的片段数（换页后的片段）
    continuation_fragments: usize,
    /// 同页内做过「上一块末底 ≤ 本块 top」比较的次数
    order_pairs: usize,
}

/// **断言 1 + 3**（全称）：逐页逐块校验 `top` 是「首行基线 − ascent」，且页内不重叠。
fn check_tops(res: &LayoutResult, m: &Metrics, ctx: &str) -> Stats {
    let mut st = Stats::default();
    for (pi, page) in res.pages.iter().enumerate() {
        // 上一块的末片段底 = 末行基线 + 该块字号的 descent（与分页判据同一口径：
        // stack.rs 用 `baseline + m.descent > content_height` 判换页）。
        let mut prev_bottom: Option<Length> = None;
        for (bi, b) in page.blocks.iter().enumerate() {
            st.blocks += 1;
            let ascent = m.ascent(b.kind);
            let last = b
                .lines
                .last()
                .unwrap_or_else(|| panic!("{ctx}: p{pi} b{bi} 是空块"));
            let first = &b.lines[0];

            // --- 断言 3：行框顶 = 基线 − ascent，且落在基线上方 ---
            assert_eq!(
                b.top,
                first.baseline - ascent,
                "{ctx}: p{pi} b{bi}(id={}) frag={} 的 top={} ≠ 首行基线 {} − ascent {} \
                 —— top 不是「首行行框顶」（片段的 top 必须由它的首个留存行决定）",
                b.id.0,
                b.fragment,
                b.top.milli(),
                first.baseline.milli(),
                ascent.milli()
            );
            assert!(
                b.top <= first.baseline,
                "{ctx}: p{pi} b{bi}(id={}) top={} > 首行基线 {} —— 行框顶必须落在基线上方",
                b.id.0,
                b.top.milli(),
                first.baseline.milli()
            );
            assert!(
                b.top >= Length::ZERO,
                "{ctx}: p{pi} b{bi}(id={}) top={} < 0 —— 页内绝对坐标不得为负",
                b.id.0,
                b.top.milli()
            );

            // --- 断言 1：同页顺序，块不许压到上一块 ---
            if let Some(prev) = prev_bottom {
                assert!(
                    b.top >= prev,
                    "{ctx}: p{pi} 第 {bi} 块(id={}) top={} < 上一块末片段底 {} —— 同页块重叠",
                    b.id.0,
                    b.top.milli(),
                    prev.milli()
                );
                st.order_pairs += 1;
            }
            prev_bottom = Some(last.baseline + m.descent(b.kind));

            if b.fragment >= 1 {
                st.continuation_fragments += 1;
            }
        }
        st.pages += 1;
    }
    st
}

/// **断言 2**（全称）：换页后的片段 `top` 不得为 0——这正是旧实现的 bug。
///
/// 额外要求 `min_count`：语料里必须**真的**存在换页后的片段，否则这条断言空转。
fn assert_continuation_tops_nonzero(res: &LayoutResult, min_count: usize, ctx: &str) {
    let mut seen = 0usize;
    let mut zeros: Vec<(usize, u32)> = Vec::new();
    for (pi, page) in res.pages.iter().enumerate() {
        for b in &page.blocks {
            if b.fragment == 0 {
                continue;
            }
            seen += 1;
            if b.top == Length::ZERO {
                zeros.push((pi, b.id.0));
            }
        }
    }
    assert!(
        seen >= min_count,
        "{ctx}: 只找到 {seen} 个换页后的片段（要求 ≥ {min_count}）—— 语料没跨页，断言空转"
    );
    assert!(
        zeros.is_empty(),
        "{ctx}: 这些换页后的片段 top=0（旧 bug 的形态）：{zeros:?}"
    );
}

/// A4 样张（1 标题 + 20 段，3 页，块 7 与 13 各跨一次页）。
fn sample_result(font: &FontRef<'_>, setup: &PageSetup) -> LayoutResult {
    let text = std::fs::read_to_string(asset("docs/sample/lesson-3p.txt")).expect("样张缺失");
    let blocks = paragraphs_from_text(&text);
    layout_blocks(&blocks, font, setup)
}

/// 压力语料：24 段不等长（与 `tests/widow_orphan.rs` 同形），页边界必然切到段中间，
/// 触发 TD-01a 孤寡行「断点前移 + 撤回计划尾部行」——撤回后片段顶必须跟着走。
fn stress_result(font: &FontRef<'_>, setup: &PageSetup) -> LayoutResult {
    let blocks: Vec<(BlockKind, String)> = (0..24)
        .map(|i| {
            let want = if i % 2 == 0 {
                60 + (i * 37) % 140
            } else {
                400 + (i * 137) % 500
            };
            let mut s = String::from("顶层语义测试：页边界处必须保住段落的完整行数。");
            while s.chars().count() < want {
                s.push_str(
                    "排版引擎在分页点上要同时照顾两侧——上一页不能只剩一行，下一页也不能只剩一行。",
                );
            }
            (BlockKind::Paragraph, s)
        })
        .collect();
    layout_blocks(&blocks, font, setup)
}

/// 三条断言一次跑完（供各场景复用）；返回计数供反空转断言。
fn check_all(res: &LayoutResult, font: &FontRef<'_>, setup: &PageSetup, ctx: &str) -> Stats {
    let m = Metrics::of(font, setup);
    check_tops(res, &m, ctx)
}

#[test]
fn test_top_is_row_box_top_of_first_line_on_sample() {
    let Some(bytes) = load_font() else {
        eprintln!("SKIP: 缺字体 {}", FONT_REL);
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let setup = PageSetup::a4_default();
    let res = sample_result(&font, &setup);

    let st = check_all(&res, &font, &setup, "A4 样张");
    // 反空转：样张必须还是 3 页 21 块、每页都有多块（否则断言 1 的比较没跑几次）
    assert_eq!(st.pages, 3, "样张页数");
    assert_eq!(st.blocks, 21, "样张块数");
    assert!(
        st.order_pairs >= 18,
        "同页内「上一块末底 ≤ 本块 top」只比较了 {} 次（应 ≥ 18）",
        st.order_pairs
    );

    // --- 断言 2：换页后的片段不得为 0 ---
    // 样张里 id=7、id=13 各跨一次页（页面 1、2 的首块）→ 恰好 2 个换页片段。
    assert_continuation_tops_nonzero(&res, 2, "A4 样张");
    assert_eq!(
        st.continuation_fragments, 2,
        "样张里换页后的片段应恰好 2 个"
    );

    // --- 具体值：把语义的**方向**钉死，防止有人把 top 改成「基线本身」或「0」---
    // 正文 ascent=12086、首基线=12416（网格原点）→ top = 330；
    // 标题 ascent=20718、首基线=21416 → top = 698。
    let p0 = &res.pages[0];
    assert_eq!(
        p0.blocks[0].top,
        Length::from_milli(698),
        "标题行框顶 = 21416 − 20718"
    );
    assert_eq!(
        p0.blocks[1].top,
        Length::from_milli(54_330),
        "首段行框顶 = 66416 − 12086"
    );
    let cont = &res.pages[1].blocks[0];
    assert_eq!(
        (cont.id.0, cont.fragment),
        (7, 1),
        "页 1 首块应是 id=7 的第 2 片段"
    );
    assert_eq!(
        cont.top,
        Length::from_milli(330),
        "换页后片段顶 = 首基线 12416 − ascent 12086（旧实现这里是 0）"
    );
    let cont2 = &res.pages[2].blocks[0];
    assert_eq!(
        (cont2.id.0, cont2.fragment),
        (13, 1),
        "页 2 首块应是 id=13 的第 2 片段"
    );
    assert_eq!(cont2.top, Length::from_milli(330), "第二个换页片段顶");
}

#[test]
fn test_top_invariants_hold_under_widow_rollback() {
    let Some(bytes) = load_font() else {
        eprintln!("SKIP: 缺字体 {}", FONT_REL);
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let setup = PageSetup::a4_default();
    let res = stress_result(&font, &setup);

    let st = check_all(&res, &font, &setup, "孤寡行压力语料");
    assert!(st.pages >= 3, "压力语料应排出 ≥3 页（实际 {}）", st.pages);
    assert!(
        st.blocks > st.pages,
        "压力语料每页应多块（块 {} / 页 {}）",
        st.blocks,
        st.pages
    );
    assert!(
        st.continuation_fragments >= 1,
        "压力语料必须有跨页片段，否则断言 2 空转"
    );
    assert!(
        st.order_pairs >= 1,
        "压力语料必须有同页多块，否则断言 1 空转"
    );
    assert_continuation_tops_nonzero(&res, 1, "孤寡行压力语料");
}

#[test]
fn test_top_is_page_absolute_in_slide_layout_too() {
    // 双版式（docs/dev/dual-layout.md）：演示版 `lead = 0`（行距 = 墨迹高），
    // 所以每页首块的 `top` 恰好 = 0 是**合法**的（行框顶与版心顶重合）。
    // 这里只钉「top = 基线 − ascent」这条定义在各种版式下都成立；
    // 「换页后 top ≠ 0」那条断言只在书版（origin > ascent）有意义。
    let Some(bytes) = load_font() else {
        eprintln!("SKIP: 缺字体 {}", FONT_REL);
        return;
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let setup = PageSetup::slide_16x9();
    let blocks = paragraphs_from_text("# 标题\n\n第一段内容。\n\n第二段内容。");
    let res = layout_slides(&blocks, &font, &setup);
    let st = check_all(&res, &font, &setup, "演示版");
    assert_eq!(st.pages, blocks.len(), "演示版一块一屏");
    assert_eq!(st.blocks, blocks.len(), "演示版每页恰好一块");
    // 演示版正文：行距 = ascent + descent（lead = 0）且基线正好落在网格原点 →
    // 首基线 = ascent = 27624 → top = 0。**这是定义的结果、不是游标残留**：
    // 行框顶与版心顶重合，0 就是正确的绝对坐标。（书版里 330 也是同一条公式，
    // 差别只在书版网格原点 12416 > ascent 12086。）
    assert_eq!(
        res.pages[1].blocks[0].top,
        Length::ZERO,
        "演示版正文 lead=0：行框顶与版心顶重合"
    );
    // 演示版标题：ascent+descent 正好等于 1.4 倍行距（57480），lead 也是 0，
    // 但首基线被网格（origin=27624, pitch=11496）从 46040 抬到 50616 →
    // top = 50616 − 46040 = 4576。**网格抬升也算进 top**（它确实是行框顶）。
    assert_eq!(
        res.pages[0].blocks[0].top,
        Length::from_milli(4_576),
        "演示版标题：基线被网格抬升 4576"
    );
}
