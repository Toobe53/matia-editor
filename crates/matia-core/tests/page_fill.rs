// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **I3 不变量**（`engine-capability-spec.md` §6.4）：分页结果不许出现空页，
//! 每页内容不许越出版心。
//!
//! ## 两条断言（本文件的全部价值）
//!
//! 1. **不存在空页**：任何文档排出来的每一页都至少有一块内容
//!    （`!blocks.is_empty() || !items.is_empty()`）——`Page.items` 是 P3 通道
//!    （表片/分隔线），所以"只有表、没有行盒"的页也不算空页。
//! 2. **页内占高 ≤ 版心**：逐页取所有块的最后一行行底（`末行基线 + descent`），
//!    必须 ≤ `content_height`。这是分页判据（`stack.rs::line_bottom`）的对外可观测形态。
//!
//! ## 唯一例外与本文档的口径
//!
//! spec §6.4 给 I3 留了一个例外：**单个盒高于整页 → `MT-2003`**（放下并报错，
//! 而不是推到一张永远放不下的新页上）。行盒路径今天**构造不出**这个例外：
//! 单行放不进版心时 `plan_placements` 的闸 1 直接返回 `MT-2002`（`LayoutPageTooShort`），
//! 而长段落会按行拆分到多页。所以本文件断言的是**无例外的强命题**；
//! 将来 T-014/T-017/T-018 接定高盒（图/公式/超页表行）时，必须把
//! "单盒高于版心 → 该页独占 + 记录 MT-2003"这条分支连同它的测试一起加进来。
//!
//! 断言形状：把违规项**逐条收集**再与空列表比较（不是 `assert!(... > ...)` 阈值），
//! 任何一页违规都会打印出具体语料/页号/块 id。
//!
//! 跑：`cargo test -p matia-core --test page_fill`

use std::path::PathBuf;

use matia_core::geom::Length;
use matia_core::layout::{
    layout_blocks, layout_slides, paragraphs_from_text, LayoutResult, PageSetup,
};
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

/// 语料：仓库自带的两份样张 + 一段**必须跨页**的长段落（合成）。
///
/// 覆盖三种形状：多页样张（21 块/3 页）、单页样张、单块跨页（行拆分的极端情形）。
fn corpora() -> Vec<(&'static str, String)> {
    let lesson_3p = std::fs::read_to_string(asset("docs/sample/lesson-3p.txt"))
        .expect("docs/sample/lesson-3p.txt 缺失");
    let lesson = std::fs::read_to_string(asset("docs/sample/lesson.txt"))
        .expect("docs/sample/lesson.txt 缺失");
    // 200 段正文：单块行数远超一页容量，必然触发片段 1/2/…（跨页行拆分）
    let mut long = String::from("# 长段落\n\n");
    for i in 0..200 {
        long.push_str(&format!(
            "第 {i} 段：中文排版的分页必须把长段落按行拆到连续多页，且不产生空页。"
        ));
    }
    vec![
        ("lesson-3p", lesson_3p),
        ("lesson", lesson),
        ("long-paragraph", long),
    ]
}

/// 一段语料在指定版式下的排版结果。
fn layout_one(font: &FontRef<'_>, setup: &PageSetup, text: &str) -> LayoutResult {
    let blocks = paragraphs_from_text(text);
    layout_blocks(&blocks, font, setup)
}

/// **I3-a**：任何文档不产生空页。
#[test]
fn test_no_blank_pages() {
    let Some(bytes) = load_font() else {
        return; // 字体未就绪时跳过
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let setups = [PageSetup::a4_default(), PageSetup::slide_16x9()];

    let mut violations: Vec<String> = Vec::new();
    let mut pages_checked = 0usize;
    for (name, text) in corpora() {
        for setup in setups {
            // 演示版是"一块一屏"（`layout_slides`），书版是连续分页（`layout_blocks`）：
            // 两条入口都要查（它们共用 pass 2 的分页循环）。
            let res = if setup == PageSetup::a4_default() {
                layout_one(&font, &setup, &text)
            } else {
                let blocks = paragraphs_from_text(&text);
                layout_slides(&blocks, &font, &setup)
            };
            for (pi, page) in res.pages.iter().enumerate() {
                pages_checked += 1;
                if page.blocks.is_empty() && page.items.is_empty() {
                    violations.push(format!("{name}/{setup:?} 第 {pi} 页为空页"));
                }
            }
        }
    }
    assert_eq!(
        violations,
        Vec::<String>::new(),
        "分页产生了空页（I3）：空页会让目录页码与页眉全部错位"
    );
    // 反空转：6 个组合（3 语料 × 2 版式）都真的排出页来，且总页数钉死。
    // 逐组合（书版/演示版）：lesson-3p 3/22、lesson 1/6、长段落 4/27（长段落单块跨 3 页）。
    assert_eq!((pages_checked, corpora().len() * setups.len()), (63, 6));
}

/// **I3-b**：每页占高 ≤ 版心（唯一例外"单盒高于整页 → MT-2003"今天在行盒路径不可达，
/// 见文件头文档）。
#[test]
fn test_page_occupancy_fits_measure() {
    let Some(bytes) = load_font() else {
        return; // 字体未就绪时跳过
    };
    let font = FontRef::new(&bytes).expect("字体解析");
    let setup = PageSetup::a4_default();
    let content_height = setup.content_height();

    let mut violations: Vec<String> = Vec::new();
    let mut pages_checked = 0usize;
    let mut blocks_checked = 0usize;
    for (name, text) in corpora() {
        let res = layout_one(&font, &setup, &text);
        for (pi, page) in res.pages.iter().enumerate() {
            pages_checked += 1;
            for block in &page.blocks {
                blocks_checked += 1;
                // 空块不存在（pass 1 不产空块），这里仍防御性跳过，避免用 0 行块伪造"合规"
                let Some(last) = block.lines.last() else {
                    violations.push(format!("{name} 第 {pi} 页块 {:?} 没有行", block.id));
                    continue;
                };
                let bottom = last.baseline + block.descent;
                if bottom > content_height {
                    violations.push(format!(
                        "{name} 第 {pi} 页块 {:?} 行底 {} > 版心高 {}",
                        block.id,
                        bottom.milli(),
                        content_height.milli()
                    ));
                }
            }
        }
    }
    assert_eq!(
        violations,
        Vec::<String>::new(),
        "有页内容越出版心（I3）；唯一允许的例外是单盒高于整页并记录 MT-2003"
    );
    // 反空转：语料规模钉死（lesson-3p 3 页/21 块、lesson 1 页/6 块、
    // 长段落 4 页/5 块——单段落跨 3 页产生 3 个片段块 + 标题块）。
    assert_eq!((pages_checked, blocks_checked), (8, 32));
    // 关键几何锚点：版心高 = A4 高 − 2×边距 = 297mm − 50mm = 247mm = 700158 毫点
    assert_eq!(content_height, Length::from_milli(700_158));
}
