// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! TD-15：孤寡行规则的**可达性夹具**（闭合 TD-01a 的验证缺口）。
//!
//! ## 为什么要这个文件（前一次的负控制为什么失败）
//!
//! `widow_orphan.rs` 断言的是全称命题「任何被切开的块都不许只剩 1 行」，在 24/40 段
//! 语料上它一直绿。但**证明不了规则被触发过**：lead 用 4 段 × 16 行做负控制
//! （`WIDOW_LINES/ORPHAN_LINES` 改 0 重编译），PDF 字节完全相同——断点恰好都落在
//! `at ≥ 2` 且 `total-at ≥ 2`，规则**一次都没参与决策**。于是「绿」有两种解释：
//! ① 规则未触发；② 规则失效。从外部无法区分。
//!
//! ## 怎么把断点钉死在第 1 行之后
//!
//! 一页放得下几行，由「版心高」决定；**版心高是 `PageSetup` 的整数参数**，于是可以
//! 反解出「恰好只放得下 1 行」的那个高度：
//!
//! ```text
//! 版心底部 ──────────────────────────  ← content_height = B0 + 500
//!   目标段第 1 行  baseline = b0      ← 放得下（b0 + descent ≤ content_height）
//!   ─────────────────────────────
//!   目标段第 2 行  baseline = b1      ← 放不下（b1 + descent > content_height）→ 断点 at = 1
//! ```
//!
//! 判据与 `layout/stack.rs` 完全同式，但**独立算**（公开 API：`first_baseline` /
//! `line_pitch` / `Grid::snap_up` / `vertical_metrics`）：
//! `baseline = grid.snap_up(first_baseline(cursor_y))`，溢出条件 `baseline + descent > content_height`。
//! 断点行号记为 `at`；`at = 1` 即寡行（orphan）触发点。
//!
//! 填充段与目标段都**实测**（行数、末行基线从真实排版里取），只把版心高当自由参数：
//! 于是「版心高」是唯一旋钮，三组夹具共用同一份文本、同一套度量，只有 `content_height` 不同。
//!
//! ## 三条断言，缺一不可
//!
//! 1. **几何可达**：`predict_at(content_height) == 1`——独立算出断点在第 1 行之后。
//!    没有这条，「整块下推」既可能是寡行规则干的，也可能只是「版心底部一行都放不下」
//!    （`at == 0`）——两者的页面长相**完全一样**，这正是原来负控制失效的同一个坑。
//! 2. **规则裁决**：`!para_split_allowed(total, 1, 2, 2)`，且 `para_split_allowed(total, 2, 2, 2)`
//!    为真（规则不是"一律 false"）。
//! 3. **实测生效**：目标段在上一页**一行都没有**，全 `total` 行落在下一页。
//!
//! ## 两条对照（同一文本、同一代码路径，只差 `content_height`）
//!
//! - `at == 2`：必须真的被切成 2 + (total-2) —— 证明这条分支**会**在段落中间下刀，
//!   所以 `at == 1` 被整体下推不是"分页从来不切块"。
//! - `at == total-1`：断点必须被**回移一行**成 (total-2) + 2 —— 孤行（widow）侧同理。
//!
//! 真正的「阈值改 0 则分页不同」做不到在测试里做（const 是编译期的），那是
//! `tools/fixtures/widow-negative.sh` 的活：它在源码快照里 `sed` 改 const → 重编译 →
//! 跑同样的三条夹具 + 一个 A4 端到端 `matia typeset` → 断言两次输出不同 → 还原。
//!
//! 看几何与实测：`cargo test -p matia-core --test widow_orphan_trigger -- --nocapture`

use std::path::PathBuf;

use matia_core::geom::Length;
use matia_core::layout::{
    first_baseline, layout_blocks, line_pitch, BlockKind, LayoutResult, PageSetup,
};
use matia_core::outline::vertical_metrics;
use matia_core::page::{para_split_allowed, Grid};
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";

/// 与 `layout/stack.rs` 的 `WIDOW_LINES` / `ORPHAN_LINES` **同值**。
///
/// 测试里写死 2 而不是引用实现：断言不该比实现松。`tools/fixtures/widow-negative.sh`
/// 把实现里的值改成 0 时，本文件的期望不变——差异正是那个脚本要抓的东西。
const WIDOW_LINES: usize = 2;
/// 见 [`WIDOW_LINES`]。
const ORPHAN_LINES: usize = 2;

/// 填充段：约 8 行（实际行数实测，不写死）。
const FILLER_TEXT: &str = "孤寡行可达性夹具的填充段落。它的作用只有一个：把版心上半部分占住，\
让目标段落落到页面底部，于是断点的位置就完全由版心高度决定。填充段的行数不重要，重要的是\
它的最后一行基线可以被测量出来——有了这个基线，再给一个版心高度，就能算出目标段落的第一行\
落在哪里、第二行还放不放得下。为了让它足够长，这段文字反复地描述同一件事：断点必须在第\
一行之后被拒绝，段落必须整体下推，而不是在页底留下一句孤零零的字。这也是中文书版排版的\
基本要求，名叫寡行控制。下面继续填充，直到这一段本身占满大约三十行。分页测试需要足够长\
的填充内容，否则版心底部还没到，目标段落就已经全部排完了，断点也就无从谈起。填充段落还\
要保证每一行的字形都是常见汉字，避免字体缺字导致行宽突变。这一段写得足够长了。";

/// 目标段：5 行（实测给出 `total`，不写死）。
const TARGET_TEXT: &str = "孤寡行夹具的目标段落。分页点两侧都必须保住至少两行，\
否则页底会剩一句孤零零的字，页顶也会只剩一句。这段文字要足够长，长到把断点逼出来，\
让它在版心底部只放得下一行的时候被迫换页。排版引擎在这里必须选择把整段推到下一页，\
而不是留下单独的一行。这一段还要再长一些，确保四行以上，这样寡行的阈值才真的有\
判别力：断在第 1 行之后与断在第 2 行之后的结果必须不一样。";

/// 版心几何：行距、网格、段后距。全部取自公开 API，与 `layout/stack.rs` 同源不同路。
#[derive(Debug, Clone, Copy)]
struct Geo {
    ascent: Length,
    descent: Length,
    pitch: Length,
    grid: Grid,
    /// 段后距（`setup.line_height(body_size)`）
    trailing: Length,
}

impl Geo {
    fn new(font: &FontRef<'_>, setup: &PageSetup, grid: Grid) -> Self {
        let (ascent, descent) = vertical_metrics(font, setup.body_size);
        Self {
            ascent,
            descent,
            pitch: line_pitch(setup, setup.body_size, ascent, descent),
            grid,
            trailing: setup.line_height(setup.body_size),
        }
    }

    /// 段内下一行落在哪条基线上（不判是否溢出）。
    fn next_baseline(&self, cursor: Length) -> Length {
        self.grid.snap_up(first_baseline(
            cursor,
            self.pitch,
            self.ascent,
            self.descent,
        ))
    }

    /// 目标段第 `j` 行（0 起）的基线：从填充段末行基线之后算起。
    fn target_baseline(&self, filler_last: Length, j: usize) -> Length {
        let mut cursor = filler_last + self.descent + self.trailing; // 段后距
        let mut b = self.next_baseline(cursor);
        for _ in 0..j {
            cursor = b + self.descent; // 段内推进用 descent，不是行距
            b = self.next_baseline(cursor);
        }
        b
    }

    /// 反解：让断点恰好落在第 `at` 行之后的版心高。
    ///
    /// `at = n` 的意思是「第 0..n-1 行放得下、第 n 行放不下」，即
    /// `content_height ∈ [b(n-1)+descent, b(n)+descent)`。取区间内侧 500 毫点（0.5pt）。
    fn content_height_for_at(&self, filler_last: Length, at: usize) -> Length {
        assert!(
            at >= 1,
            "at=0 不是孤寡行触发点（一行都放不下，规则未参与决策）"
        );
        self.target_baseline(filler_last, at - 1) + self.descent + Length::from_milli(500)
    }

    /// 预测：给定填充段末行基线与版心高，断点落在第几行之后（`0` = 第 1 行就放不下）。
    fn predict_at(&self, filler_last: Length, content_h: Length, total: usize) -> usize {
        let mut cursor = filler_last + self.descent + self.trailing;
        let mut placed = 0usize;
        for _ in 0..total {
            let b = self.next_baseline(cursor);
            if b + self.descent > content_h {
                break;
            }
            placed += 1;
            cursor = b + self.descent;
        }
        placed
    }
}

/// 夹具文档：1 个填充段（id 0）+ 1 个目标段（id 1）。
fn doc() -> Vec<(BlockKind, String)> {
    vec![
        (BlockKind::Paragraph, FILLER_TEXT.to_string()),
        (BlockKind::Paragraph, TARGET_TEXT.to_string()),
    ]
}

/// 某个块 id 的片段分布：`(页号, 行数)` 按页序。
fn frags_of(res: &LayoutResult, id: u32) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (pi, p) in res.pages.iter().enumerate() {
        for b in &p.blocks {
            if b.id.0 == id {
                out.push((pi, b.lines.len()));
            }
        }
    }
    out
}

/// 只改版心高：`width` / `margin` / `body_size` 全用 A4 默认值，
/// 于是断行结果与 A4 探针完全一致，唯一变量就是版心高。
fn setup_with_content_height(h: Length) -> PageSetup {
    let mut s = PageSetup::a4_default();
    s.height = h + s.margin + s.margin;
    s
}

/// 选定好的夹具：几何 + 实测的填充段末行基线 + 目标段行数 + 三种断点对应的版心高。
struct Plan {
    geo: Geo,
    filler_last: Length,
    total: usize,
    h_orphan: Length,
    h_allow: Length,
    h_widow: Length,
}

impl Plan {
    fn build(font: &FontRef<'_>) -> Self {
        let a4 = PageSetup::a4_default();
        // 探针：A4 上排一遍，实测网格、填充段行数与末行基线、目标段总行数。
        let probe = layout_blocks(&doc(), font, &a4);
        let grid = probe.pages[0].grid;
        let filler = &probe.pages[0].blocks[0];
        let filler_last = filler.lines.last().expect("填充段应至少有一行").baseline;
        let total: usize = frags_of(&probe, 1).iter().map(|(_, n)| n).sum();
        let geo = Geo::new(font, &a4, grid);

        eprintln!(
            "WIDOWFIX 度量 首基线={} pitch={} ascent={} descent={} 网格步长={} 段后距={} \
             填充段行数={} 末行基线={} 目标段行数={total}",
            grid.origin.milli(),
            geo.pitch.milli(),
            geo.ascent.milli(),
            geo.descent.milli(),
            grid.pitch.milli(),
            geo.trailing.milli(),
            filler.lines.len(),
            filler_last.milli()
        );
        // 探针里填充段必须完整落在第一页（否则"末行基线"不是版心内的真实值）
        assert!(
            frags_of(&probe, 0).len() == 1,
            "填充段在 A4 上就被切开（{} 个片段），夹具无效",
            frags_of(&probe, 0).len()
        );
        // 目标段必须够长：`at=1` 与 `at=total-1` 要分得开
        assert!(
            total >= 4,
            "目标段只有 {total} 行：少于 4 行时 at=1 与 at=total-1 无法区分，夹具无效"
        );

        let h_orphan = geo.content_height_for_at(filler_last, 1);
        let h_allow = geo.content_height_for_at(filler_last, 2);
        let h_widow = geo.content_height_for_at(filler_last, total - 1);
        eprintln!(
            "WIDOWFIX 版心高 h_orphan={} h_allow={} h_widow={}",
            h_orphan.milli(),
            h_allow.milli(),
            h_widow.milli()
        );
        Self {
            geo,
            filler_last,
            total,
            h_orphan,
            h_allow,
            h_widow,
        }
    }

    /// 用指定版心高排版，返回几何预测的 `at` 与实测片段。
    fn run(&self, font: &FontRef<'_>, h: Length) -> (usize, Vec<(usize, usize)>) {
        let setup = setup_with_content_height(h);
        assert!(
            setup.validate().is_ok(),
            "夹具的 PageSetup 非法（版心高 {}）：{:?}",
            h.milli(),
            setup.validate()
        );
        let at = self.geo.predict_at(self.filler_last, h, self.total);
        let res = layout_blocks(&doc(), font, &setup);
        (at, frags_of(&res, 1))
    }
}

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn with_font<T>(f: impl FnOnce(&FontRef<'_>) -> T) -> T {
    let bytes = std::fs::read(asset(FONT_REL)).expect("字体缺失：先跑 scripts/bootstrap.sh");
    let font = FontRef::new(&bytes).expect("字体解析失败");
    f(&font)
}

/// **主夹具**：断点落在第 1 行之后（寡行），整段必须被推到下一页。
#[test]
fn test_orphan_rule_pushes_whole_paragraph() {
    with_font(|font| {
        let plan = Plan::build(font);
        let total = plan.total;
        let (at, frags) = plan.run(font, plan.h_orphan);
        eprintln!("WIDOWFIX case=orphan at={at} total={total} observed={frags:?}");

        // ① 几何可达：断点确实在第 1 行之后（不是 at=0，也不是 at≥2）
        assert_eq!(
            at,
            1,
            "夹具几何失效：版心高 {} 时目标段第 1 行应放得下、第 2 行应放不下（at=1）",
            plan.h_orphan.milli()
        );
        // ② 规则裁决：寡行 → 不允许断；且 at=2 处必须允许断（规则不是一刀切）
        assert!(
            !para_split_allowed(total, 1, WIDOW_LINES, ORPHAN_LINES),
            "para_split_allowed({total}, 1, {WIDOW_LINES}, {ORPHAN_LINES}) 必须为 false（寡行）"
        );
        assert!(
            para_split_allowed(total, 2, WIDOW_LINES, ORPHAN_LINES),
            "para_split_allowed({total}, 2, {WIDOW_LINES}, {ORPHAN_LINES}) 必须为 true，\
             否则规则退化成一刀切"
        );

        // ③ 实测生效：上一页一行都不许留
        assert_eq!(
            frags,
            vec![(1, total)],
            "寡行规则未生效：at=1（版心高 {}）时目标段应整块落到下一页，实测片段 {frags:?}\n  \
             若是 [(0, 1), (1, {})] → 断点在 at=1 被放行 = 规则失效；\n  \
             若是 [(0, 0), …] → 空片段落到了页面上；\n  \
             若是 [(0, total)] → 夹具没有跨页，版心高算错了。",
            plan.h_orphan.milli(),
            total - 1
        );
    });
}

/// **对照 A**：`at == 2`（允许断），必须真的切成 2 + (total-2)。
///
/// 证明分页确实会在段落中间下刀，所以上面那条「整块下推」不是"从来就不切块"。
#[test]
fn test_split_at_two_lines_is_allowed_control() {
    with_font(|font| {
        let plan = Plan::build(font);
        let total = plan.total;
        let (at, frags) = plan.run(font, plan.h_allow);
        eprintln!("WIDOWFIX case=allow at={at} total={total} observed={frags:?}");
        assert_eq!(
            at,
            2,
            "对照夹具几何失效：版心高 {} 时应断在 at=2",
            plan.h_allow.milli()
        );
        assert!(para_split_allowed(total, 2, WIDOW_LINES, ORPHAN_LINES));
        assert_eq!(
            frags,
            vec![(0, 2), (1, total - 2)],
            "对照失效：at=2 是允许断的，实测片段 {frags:?}（期望 2 + {}）",
            total - 2
        );
    });
}

/// **对照 B**：`at == total-1`（孤行），断点必须被**回移一行**成 (total-2) + 2。
#[test]
fn test_widow_rule_pulls_break_back() {
    with_font(|font| {
        let plan = Plan::build(font);
        let total = plan.total;
        let (at, frags) = plan.run(font, plan.h_widow);
        eprintln!("WIDOWFIX case=widow at={at} total={total} observed={frags:?}");
        assert_eq!(
            at,
            total - 1,
            "孤行夹具几何失效：版心高 {} 时应断在 at={}",
            plan.h_widow.milli(),
            total - 1
        );
        assert!(
            !para_split_allowed(total, total - 1, WIDOW_LINES, ORPHAN_LINES),
            "para_split_allowed({total}, {}, {WIDOW_LINES}, {ORPHAN_LINES}) 必须为 false（末片段只剩 1 行）",
            total - 1
        );
        assert!(para_split_allowed(
            total,
            total - 2,
            WIDOW_LINES,
            ORPHAN_LINES
        ));
        assert_eq!(
            frags,
            vec![(0, total - 2), (1, 2)],
            "孤行规则未生效：at={} 时断点应回移到 at={}（实测片段 {frags:?}）",
            total - 1,
            total - 2
        );
    });
}

/// 供 `tools/fixtures/widow-negative.sh` 用的 **A4 端到端**夹具参数。
///
/// `matia typeset` 不接受自定义版心高（CLI 只暴露 `--size`），所以端到端那一步需要一份
/// **A4 默认页面**上就能在 `at=1` 断页的语料：一个填充段（字数由本测试搜出来）+ 目标段。
/// 判据仍是几何（与孤寡行 const 无关），所以这个搜索在两种 const 配置下给出同一个数字。
///
/// 不进常规测试：`cargo test --test widow_orphan_trigger -- --ignored --nocapture`。
#[test]
#[ignore = "供 tools/fixtures/widow-negative.sh 取 A4 端到端夹具参数"]
fn emit_a4_fixture_chars() {
    with_font(|font| {
        let a4 = PageSetup::a4_default();
        let probe = layout_blocks(&doc(), font, &a4);
        let grid = probe.pages[0].grid;
        let geo = Geo::new(font, &a4, grid);
        let total: usize = frags_of(&probe, 1).iter().map(|(_, n)| n).sum();
        let h = a4.content_height();

        // 一个填充段 + 目标段：在 A4 默认版心上找「断点恰在 at=1」的填充段字数。
        let mut hits = Vec::new();
        for chars in 200..=2600 {
            let filler: String = FILLER_REPEAT.chars().cycle().take(chars).collect();
            let blocks = vec![
                (BlockKind::Paragraph, filler),
                (BlockKind::Paragraph, TARGET_TEXT.to_string()),
            ];
            let res = layout_blocks(&blocks, font, &a4);
            if frags_of(&res, 0).len() != 1 {
                continue; // 填充段自己被切开：不能用
            }
            let last = res.pages[0].blocks[0]
                .lines
                .last()
                .map(|l| l.baseline)
                .unwrap_or(Length::ZERO);
            if geo.predict_at(last, h, total) == 1 {
                hits.push(chars);
            }
        }
        assert!(
            !hits.is_empty(),
            "A4 上找不到能触发 at=1 的填充段字数（{total} 行的目标段）"
        );
        let pick = hits[hits.len() / 2]; // 取平台中位，离两侧边界都远
                                         // 供脚本原样写进 .txt：脚本不该知道 `FILLER_REPEAT` 长什么样
        let filler: String = FILLER_REPEAT.chars().cycle().take(pick).collect();
        eprintln!("WIDOWFIX a4_filler={filler}");
        eprintln!("WIDOWFIX a4_filler_chars={pick}");
        eprintln!(
            "WIDOWFIX a4_filler_hits={} 首个={} 末个={}",
            hits.len(),
            hits[0],
            hits[hits.len() - 1]
        );
        eprintln!("WIDOWFIX a4_target={TARGET_TEXT}");
    });
}

/// 供 [`emit_a4_fixture_chars`] 循环取字用的字库（只求"字数可控"，不求语义）。
const FILLER_REPEAT: &str =
    "孤寡行端到端夹具的填充段落用来把目标段落推到页面底部这一句会重复出现很多次";
