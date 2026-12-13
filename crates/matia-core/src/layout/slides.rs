// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 演示版（deck）排版：一块一屏的双版式入口。
#![deny(missing_docs)]

use skrifa::FontRef;

use super::{
    empty_result, layout_blocks_styled_at, number_heading_blocks, style_from_kind, BlockKind,
    LayoutResult, PageSetup,
};

/// 演示版排版：**一块一屏**（`docs/dev/dual-layout.md` §3）。
///
/// 每个块独立排入一屏；块高于版心时按行拆分到连续多屏（唯一例外）。
pub fn layout_slides(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> LayoutResult {
    // T-072：编号在**整份块序列**上算一次，再逐块排——否则每个标题块单独编号会全变成
    // "1"，双版式契约（`docs/dev/dual-layout.md`：flow 与 deck 字形序列相同）当场破。
    let numbered = number_heading_blocks(blocks);
    let mut pages = Vec::with_capacity(blocks.len());
    let mut glyph_count = 0usize;
    let mut offset = 0u32;
    for b in &numbered {
        // 逐块单独排版：一个块 = 一个 Page（超高块会自然分成多页）
        // id_offset 保证跨版式同一块同 id（动效按 id 寻址）
        let styles = [style_from_kind(b.0, setup)];
        let one =
            match layout_blocks_styled_at(std::slice::from_ref(b), &styles, font, setup, offset) {
                Ok(one) => one,
                Err(_) => return empty_result(setup),
            };
        glyph_count += one.glyph_count;
        offset += one
            .pages
            .iter()
            .map(|p| p.blocks.len() as u32)
            .max()
            .unwrap_or(1);
        pages.extend(one.pages);
    }
    LayoutResult {
        setup: *setup,
        pages,
        glyph_count,
    }
}
