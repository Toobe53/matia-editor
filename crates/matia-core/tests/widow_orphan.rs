// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! TD-01a：**块跨页时不得留下孤行 / 寡行**。
//!
//! 孤行（widow）= 段落末片段只剩 1 行独占一页；
//! 寡行（orphan）= 段落首片段只有 1 行留在上一页。
//! 两者都是排版事故：读者会在页底或页顶看到一句孤零零的字。
//!
//! 本测试**不挑参数**：40 段不等长正文铺满多页，页边界必然切到某一段中间。
//! 于是它断言的是全称命题——「任何被切开的块，首片段与末片段都不少于 2 行」。
//! 阈值 2 是本仓当前写死的值（模板规格未定，见 `docs/tech-debt.md` TD-01 备注），
//! 测试里也写 2：断言不该比实现松。
//!
//! 为什么要这条测试：`page::para_split_allowed` 写好了、有单测，但 `layout` 的
//! 分页循环从没调用过它——算法存在、门显示绿、页面上照样出孤行。

use std::collections::BTreeMap;
use std::path::PathBuf;

use matia_core::layout::{layout_blocks, BlockKind, PageSetup};
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";
/// 与 `layout.rs` 的 `WIDOW_LINES` / `ORPHAN_LINES` 同值（必须同步；比实现更松就等于没测）。
const MIN_FRAGMENT_LINES: usize = 2;

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 40 段不等长正文：长度按 `60 + (i*37) % 140` 字取，保证段与段的行数参差，
/// 页边界落在段中间的概率很高（固定输入 → 固定结果，不依赖随机）。
fn fixture_blocks() -> Vec<(BlockKind, String)> {
    // 段长 400–900 字（6–16 行）：既保证一定有段落被页边界切开，
    // 也保证「切开的段落」两端都够长——否则测的只是"整块推下页"这一条。
    // 奇偶交替：短段（60–200 字）容易只剩 1 行留在页边界 → 孤行/寡行；
    // 长段（400–900 字）必然跨页 → 顺带把「空片段」也逼出来。
    (0..24)
        .map(|i| {
            let want = if i % 2 == 0 {
                60 + (i * 37) % 140
            } else {
                400 + (i * 137) % 500
            };
            let mut s = String::from("孤寡行控制测试：页边界处必须保住段落的完整行数。");
            while s.chars().count() < want {
                s.push_str(
                    "排版引擎在分页点上要同时照顾两侧——上一页不能只剩一行，下一页也不能只剩一行。",
                );
            }
            (BlockKind::Paragraph, s)
        })
        .collect()
}

#[test]
fn test_fragments_have_no_widow_or_orphan() {
    let bytes = std::fs::read(asset(FONT_REL)).expect("字体缺失：先跑 scripts/bootstrap.sh");
    let font = FontRef::new(&bytes).expect("字体解析失败");
    let setup = PageSetup::a4_default();

    let res = layout_blocks(&fixture_blocks(), &font, &setup);
    assert!(
        res.pages.len() > 1,
        "夹具必须铺满多页才有页边界可言，实际 {} 页",
        res.pages.len()
    );

    // 按块聚合：(页号, 本片段行数)。同一块被切开时按页序排列。
    let mut frags: BTreeMap<u32, Vec<(usize, usize)>> = BTreeMap::new();
    for (pi, page) in res.pages.iter().enumerate() {
        for b in &page.blocks {
            frags.entry(b.id.0).or_default().push((pi, b.lines.len()));
        }
    }

    let mut problems: Vec<String> = Vec::new();
    let mut split_blocks = 0usize;
    for (id, v) in &frags {
        if v.len() < 2 {
            continue; // 没被切开，与孤寡行无关
        }
        split_blocks += 1;
        let (first_page, first_lines) = v[0];
        let (last_page, last_lines) = v[v.len() - 1];
        // 「0 行」与「1 行」是两种不同的缺陷，报错要分清：
        // 0 行 = 空片段落到了页面上（块连一行都没排进去却被切了一刀）；
        // 1 行 = 孤行/寡行（页底或页顶一句孤零零的字）。
        if first_lines < MIN_FRAGMENT_LINES {
            let kind = if first_lines == 0 {
                "空片段"
            } else {
                "寡行"
            };
            problems.push(format!(
                "块 {id} 的首片段只有 {first_lines} 行（{kind}）@ 第 {first_page} 页"
            ));
        }
        if last_lines < MIN_FRAGMENT_LINES {
            let kind = if last_lines == 0 {
                "空片段"
            } else {
                "孤行"
            };
            problems.push(format!(
                "块 {id} 的末片段只有 {last_lines} 行（{kind}）@ 第 {last_page} 页"
            ));
        }
    }

    assert!(
        split_blocks > 0,
        "夹具没有产生任何跨页块（{} 页），这条测试测不到东西",
        res.pages.len()
    );
    assert!(
        problems.is_empty(),
        "出现孤行/寡行（跨页块 {split_blocks} 个，页数 {}）：\n  {}",
        res.pages.len(),
        problems.join("\n  ")
    );
}
