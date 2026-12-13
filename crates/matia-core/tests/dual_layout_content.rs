// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 双版式一致性（docs/dev/dual-layout.md）：**比内容哈希，不比块类型枚举**。
//!
//! 反例（原 `test_dual_layout_block_sequence_identical` 的漏洞）：
//! 它只把 `b.kind` 收进 Vec 比一遍 —— 两版都排同一批 3 个块，
//! 把正文换成「啊」×同长度、或让演示版丢掉全部文字，`kind` 序列都不变 → 永远绿。
//!
//! 本文件的判据是三方等式：**演示版哈希 == 书版哈希 == 源文本哈希**。
//! 只比两版互相相等还不够（两版可以一起错），必须钉在源文本上。

use std::collections::BTreeMap;

use matia_core::layout::{
    layout_blocks, layout_slides, paragraphs_from_text, BlockKind, LayoutResult, PageSetup,
};
use skrifa::FontRef;

const FONT_REL: &str = "../../assets/fonts/SourceHanSerifSC-Regular.otf";
const SAMPLE_REL: &str = "../../docs/sample/lesson.txt";

fn asset(rel: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)
}

/// FNV-1a 64：确定性、无依赖、对顺序敏感（换序/换字/截断都会变）。
///
/// 输入是**源字符**（`GlyphBox::ch`），不是 `gid`。T-22（D-04）把整形接进生产路径后，
/// `gid` 不再等于 cmap 查表结果：`locl` 会换数字的本地化形、`liga` 会让多个字符
/// 共用一个字形。哈希的对象换成"每个字形还原出的源字符"后，判据反而更强也更稳：
/// 它不依赖字体版本，却照样抓换字/换序/截断。
fn fnv1a64(chars: &[char]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for c in chars {
        for b in (*c as u32).to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// 结果 → `block_id → 字形序列哈希`（要求 id 唯一，重复即 panic，不静默合并）
fn hashes(res: &LayoutResult) -> BTreeMap<u32, u64> {
    let mut m = BTreeMap::new();
    for page in &res.pages {
        for b in &page.blocks {
            let chars: Vec<char> = b
                .lines
                .iter()
                .flat_map(|l| l.glyphs.iter().map(|g| g.ch))
                .collect();
            let h = fnv1a64(&chars);
            if let Some(prev) = m.insert(b.id.0, h) {
                panic!(
                    "块 id {} 重复出现（哈希 {:016x} 与 {:016x}）——说明跨版式寻址会错块",
                    b.id.0, prev, h
                );
            }
        }
    }
    m
}

/// 源文本 → `block_id → 字形序列哈希`（独立算一遍，不经过 layout）。
///
/// **T-072（D-21）编号默认启用**：排版入口会给标题块加 `编号 + 全角空格`，所以第三条
/// 期望边也必须按同一规格独立复算编号（层级计数 / 更深层归零）。全角空格是空白、
/// 不产字形，被下面的 `is_whitespace` 过滤掉；编号数字则必须计入哈希。
fn source_hashes(font: &FontRef<'_>, blocks: &[(BlockKind, String)]) -> BTreeMap<u32, u64> {
    let mut m = BTreeMap::new();
    let mut counts = [0u32; 3];
    for (i, (kind, text)) in blocks.iter().enumerate() {
        let layout_text: String = match kind.heading_level() {
            None => text.clone(),
            Some(level) => {
                let slot = usize::from(level - 1);
                if let Some(counter) = counts.get_mut(slot) {
                    *counter = counter.saturating_add(1);
                }
                for deeper in counts.iter_mut().skip(slot.saturating_add(1)) {
                    *deeper = 0;
                }
                let end = slot.saturating_add(1).min(counts.len());
                let label = counts[..end]
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(".");
                format!("{label}\u{3000}{text}")
            }
        };
        let chars: Vec<char> = layout_text
            .chars()
            .filter(|c| !c.is_whitespace())
            .filter(|c| matia_core::outline::glyph_for(font, *c).is_some())
            .collect();
        if !chars.is_empty() {
            m.insert(i as u32, fnv1a64(&chars));
        }
    }
    m
}

fn setup_both() -> (Vec<u8>, String) {
    (
        std::fs::read(asset(FONT_REL)).expect("字体缺失：先跑 scripts/bootstrap.sh"),
        std::fs::read_to_string(asset(SAMPLE_REL)).expect("样张缺失"),
    )
}

/// 断言 1：`block_id` 在两版里都唯一，且集合 == 源文本块号集合。
///
/// 抓：`layout_slides` 逐块调用 `layout_blocks` 时 `block_seq` 每次从 0 开始
/// → 演示版所有块 id 都是 0 → 动效/书签/跳转会全部指到第一块。
#[test]
fn test_dual_layout_block_ids_are_unique_and_stable() {
    let (font_bytes, text) = setup_both();
    let font = FontRef::new(&font_bytes).expect("字体解析失败");
    let blocks = paragraphs_from_text(&text);

    let deck = layout_slides(&blocks, &font, &PageSetup::slide_16x9());
    let handout = layout_blocks(&blocks, &font, &PageSetup::a4_default());

    let want: Vec<u32> = source_hashes(&font, &blocks).keys().copied().collect();
    let mut deck_ids: Vec<u32> = deck
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter().map(|b| b.id.0))
        .collect();
    let mut hand_ids: Vec<u32> = handout
        .pages
        .iter()
        .flat_map(|p| p.blocks.iter().map(|b| b.id.0))
        .collect();
    deck_ids.sort_unstable();
    hand_ids.sort_unstable();
    assert_eq!(
        deck_ids, want,
        "演示版块 id 序列（排序后）必须等于源块号集合"
    );
    assert_eq!(hand_ids, want, "书版块 id 序列（排序后）必须等于源块号集合");
}

/// 断言 2：三方内容哈希相等（演示版 == 书版 == 源文本）。
///
/// 抓：换字/截断/丢块/重复块/两版共谋（同时错）—— 因为第三边钉在源文本上。
#[test]
fn test_dual_layout_content_hash_equals_source() {
    let (font_bytes, text) = setup_both();
    let font = FontRef::new(&font_bytes).expect("字体解析失败");
    let blocks = paragraphs_from_text(&text);

    let deck = layout_slides(&blocks, &font, &PageSetup::slide_16x9());
    let handout = layout_blocks(&blocks, &font, &PageSetup::a4_default());
    let want = source_hashes(&font, &blocks);

    assert_eq!(hashes(&handout), want, "书版每块内容哈希必须等于源文本");
    assert_eq!(hashes(&deck), want, "演示版每块内容哈希必须等于源文本");
}

/// 断言 3：哈希判据本身不是空转（防"两边都算成同一个空哈希"）。
#[test]
fn test_dual_layout_hash_is_not_vacuous() {
    let (font_bytes, text) = setup_both();
    let font = FontRef::new(&font_bytes).expect("字体解析失败");
    let blocks = paragraphs_from_text(&text);

    let deck = layout_slides(&blocks, &font, &PageSetup::slide_16x9());
    let d = hashes(&deck);
    assert!(!d.is_empty(), "演示版一块都没排出来");
    assert_eq!(
        fnv1a64(&[]),
        0xcbf2_9ce4_8422_2325,
        "空序列哈希必须是 FNV 偏移基（判据不能恒等）"
    );
    assert!(
        d.values().all(|h| *h != fnv1a64(&[])),
        "存在空块（哈希 == 空序列），说明有些块只剩 id 没有字"
    );
    // 不同块的内容必须真的不同（否则哈希把所有块都算成一样，断言无法分辨）
    let uniq: std::collections::BTreeSet<u64> = d.values().copied().collect();
    assert!(
        uniq.len() >= d.len().saturating_sub(1),
        "不同块哈希重复过多（{} 块只有 {} 个不同哈希）",
        d.len(),
        uniq.len()
    );
}
