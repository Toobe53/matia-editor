// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **I2 黄金判据**（engine-capability-spec §6.4）：`Page.items` 为空时，
//! 两 pass（build → stack）的产物与改前**逐字段相同**。
//!
//! ## 这条测试补的是哪个洞
//!
//! T-008 把 pass 1 的产物从 `Vec<BuiltBlock>` 改成和类型 `Vec<BuiltItem>`
//! （`BuiltItem::Lines` 是今天唯一的形态），把 pass 2 的入口从 `stack_blocks`
//! 改成 `stack_items`，并给 `Page` 加了非行内容通道 `items: Vec<PageItem>`。
//! 这三步都是**通道改造**，行为必须零变化。判据不能只看"编译过、测试绿"：
//! 必须证明 **A4 默认设置下样张的 `LayoutResult` 与改前的固定期望逐字段相等**。
//!
//! ## 怎么证（不碰 crate 内部）
//!
//! `build_flows` / `stack_items` 是 `pub(crate)`，集成测试看不见。所以这里用公开
//! 入口 `layout_blocks` 把整条链跑一遍，然后：
//!
//! 1. **`PageSetup` 全字段相等**（`assert_eq!(res.setup, setup)`，契约类型逐字段）；
//! 2. **内容摘要**：把改前就存在的全部字段（页、块、行、字形、`glyph_count`）
//!    写成规范串再取 FNV-1a 64 摘要，与**改前实测值**逐位相等。任何几何变化
//!    （哪怕一个毫点、一个字形 gid、一个 `fragment`）都会让摘要不同；
//! 3. **关键几何字段钉值**：页数 / 字形数 / 网格步长与原点 / 三个页面的块数 /
//!    首页首块的 `top`——这些是人工可读的"内容等式"锚点，摘要对不上时先看它们；
//! 4. **通道前提**：所有页的 `items` 必须为空（`Page.items` 非空才允许影响产物，
//!    这正是 I2 的"空 vec ⇒ 逐字节相同"的结构性前提）。
//!
//! 摘要里的 `Page.items` **有意不参与**：它是本任务新增字段，改前的 `LayoutResult`
//! 里不存在；"逐字段相等"的口径是**改前字段集**（`items` 单独断言为空）。
//!
//! 行内字节级等价由 `bash scripts/sample.sh` 的三份产物 sha256 对比兜底
//! （PDF/SVG/HTML 逐字节相同），这条测试证明的是内存对象的等价。
//!
//! 跑：`cargo test -p matia-core --test two_pass_identity`

use std::fmt::Write as _;
use std::path::PathBuf;

use matia_core::geom::Length;
use matia_core::layout::{layout_blocks, paragraphs_from_text, LayoutResult, PageSetup};
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 字体缺失时返回 `None`（CI 未拉字体 → 跳过，与既有测试同约定）。
fn load_font() -> Option<Vec<u8>> {
    let bytes = std::fs::read(asset(FONT_REL)).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(bytes)
}

/// FNV-1a 64：确定性、无依赖、对字节序不敏感（只吃 UTF-8 字节）。
fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// 把 `LayoutResult` 的**改前字段集**写成规范串（不改字段顺序/不省字段）。
///
/// 只写整数千分比（`Length::milli()`）：`Length` 的 `Debug` 含类型名，换实现会假红；
/// 而 `milli()` 是 ADR-0002 的定点真值。
fn canonical_form(res: &LayoutResult) -> String {
    let mut s = String::new();
    // setup 全部字段（宽度/高度/边距/字号/行距千分比）
    let _ = write!(
        s,
        "setup={},{},{},{},{},{};",
        res.setup.width.milli(),
        res.setup.height.milli(),
        res.setup.margin.milli(),
        res.setup.body_size.milli(),
        res.setup.heading_size.milli(),
        res.setup.line_height_permille,
    );
    let _ = write!(s, "glyphs={};", res.glyph_count);
    for (pi, page) in res.pages.iter().enumerate() {
        let _ = write!(
            s,
            "page{pi}:grid={},{};",
            page.grid.pitch.milli(),
            page.grid.origin.milli()
        );
        for (bi, block) in page.blocks.iter().enumerate() {
            let _ = write!(
                s,
                "p{pi}b{bi}:id={},frag={},kind={:?},top={},asc={},desc={},pitch={};",
                block.id.0,
                block.fragment,
                block.kind,
                block.top.milli(),
                block.ascent.milli(),
                block.descent.milli(),
                block.pitch.milli(),
            );
            for (li, line) in block.lines.iter().enumerate() {
                let _ = write!(
                    s,
                    "p{pi}b{bi}l{li}:base={},w={},bad={};",
                    line.baseline.milli(),
                    line.width.milli(),
                    line.badness
                );
                for g in &line.glyphs {
                    let _ = write!(
                        s,
                        "{},{},{},{},{},{},{},{},{};",
                        g.gid.to_u32(),
                        u32::from(g.ch),
                        g.x.milli(),
                        g.baseline.milli(),
                        g.advance.milli(),
                        g.size.milli(),
                        g.cluster_start,
                        g.cluster_end,
                        u8::from(g.ch == '\u{fffd}'),
                    );
                }
            }
        }
    }
    s
}

/// 改前（HEAD `f5f20af`）实测的内容摘要，**不许改**——改了就是行为变化。
///
/// 采集方式：在同一份样张上跑改前的 `layout_blocks`，用本文件的
/// `canonical_form` + `fnv1a64` 算出。T-008 的交付要求是字节级零变化，
/// 所以这个常数是**基线**，不是"更新一下就行"的快照。
/// T-072 有意基线变更后的摘要（2026-12-13 重 bless）：标题编号默认启用 → 标题块
/// 多一个编号字形、该行字形 x 整体右移 1 个数字宽，页/块/行/字形几何因此全部变。
/// 摘要只含几何（`canonical_form` **不读** `Block::text`），所以它钉的仍是 I2 的
/// 「排版几何零意外变化」，不是文本层内容。
const PRE_CHANGE_DIGEST: u64 = 0x9aab_d424_fa78_facd;

/// **I2 黄金判据**：A4 默认设置下样张的 `LayoutResult` 与改前逐字段相等。
#[test]
fn test_sample_layout_identical_to_pre_change() {
    let Some(bytes) = load_font() else {
        return; // 字体未就绪时跳过（bootstrap.sh 会拉）
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let setup = PageSetup::a4_default();
    let text = std::fs::read_to_string(asset("docs/sample/lesson-3p.txt")).expect("样张缺失");
    let blocks = paragraphs_from_text(&text);
    let res = layout_blocks(&blocks, &font, &setup);

    // 1) 契约类型逐字段相等（PageSetup 是 Copy + Eq，比较的是全部字段）。
    assert_eq!(
        res.setup, setup,
        "PageSetup 必须逐字段等于入参（契约类型不变）"
    );

    // 2) 通道前提：本轮 `Page.items` 恒为空（非空才允许影响产物）。
    let with_items: Vec<usize> = res
        .pages
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.items.is_empty())
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        with_items,
        Vec::<usize>::new(),
        "Page.items 必须为空（零行为变化的前提）"
    );

    // 3) 关键几何字段钉值（人工可读的内容等式）。
    assert_eq!(res.pages.len(), 3, "A4 默认设置下样张 = 3 页");
    // T-072 有意基线变更：标题编号默认启用 → +1 个编号字形（4843 + 1）。
    assert_eq!(
        res.glyph_count, 4_844,
        "字形总数（4843 + T-072 的 1 个标题编号字形）"
    );
    assert_eq!(
        res.pages[0].grid.pitch,
        Length::from_milli(2_250),
        "网格步长"
    );
    assert_eq!(
        res.pages[0].grid.origin,
        Length::from_milli(12_416),
        "网格原点 = 正文首基线"
    );
    let per_page: Vec<usize> = res.pages.iter().map(|p| p.blocks.len()).collect();
    assert_eq!(per_page, vec![8, 7, 6], "三页的块数（21 块）");
    assert_eq!(
        res.pages[0].blocks[0].top,
        Length::from_milli(698),
        "首页首块 top"
    );

    // 4) 逐字段内容摘要：改前基线逐位相等。
    let digest = fnv1a64(canonical_form(&res).as_bytes());
    assert_eq!(
        digest,
        PRE_CHANGE_DIGEST,
        "LayoutResult 与改前固定期望不等（I2）：页/块/行/字形逐字段摘要变了。\n\
         改前摘要 = 0x{PRE_CHANGE_DIGEST:016x}，本次 = 0x{digest:016x}\n\
         规范串长度 = {} 字节；先看上面的页数/字形数/网格/块数/top 钉值定位差异。",
        canonical_form(&res).len()
    );
}
