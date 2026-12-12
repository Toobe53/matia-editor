// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **增量重排验收**（T-E7，`docs/dev/editing-layer-spec.md` §5.6 的四条机器判据）。
//!
//! 1. `test_incremental_only_dirty_block_relayouts`：改块 3 一个字 →
//!    `rebuilt_blocks == 1`，其它块的 `(block_id, line, glyph_index, x, baseline)`
//!    五元组逐字段相同，块 3 至少一个字形位置变化（防"什么都没变也算过"）；
//! 2. `test_incremental_equals_full_relayout`：**200 组随机编辑**（含跨块/跨页/清空块），
//!    每一步 `cache.relayout(..).res == layout::layout(..)` 整份 `LayoutResult` 逐字段相等；
//! 3. `test_incremental_escalates_on_block_disappear`：清空某段 → `escalated == true`
//!    且结果 == 全量；
//! 4. `test_incremental_relayout_under_budget`：固定样张（b1 全书）改 1 字，测耗时并打印；
//!    预算 `budget::INCREMENTAL_RELAYOUT`（16 ms）。**不许放宽阈值**：debug 下若不可达，
//!    按任务书改为"结构等式 + 打印实测值"，并在报告里给 release 实测。
//!
//! 跑：`cargo test -p matia-core --test incremental_relayout -- --nocapture`

use std::collections::BTreeMap;
use std::path::PathBuf;

use matia_core::doc::{Node, NodeProps, Tree, SUPPORTED_FORMAT};
use matia_core::edit::doc_map::DocMap;
use matia_core::edit::layout_cache::{DirtySet, LayoutCache};
use matia_core::layout::paragraphs_from_text;
use matia_core::layout::{self, BlockKind, LayoutResult, PageSetup};
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 字体缺失 → `None`（与仓内既有测试同约定：CI 未拉字体就跳过，不假绿）。
fn load_font() -> Option<Vec<u8>> {
    let bytes = std::fs::read(asset(FONT_REL)).ok()?;
    if bytes.is_empty() {
        return None;
    }
    Some(bytes)
}

/// 一串块文本 → 平坦节点树（每个块一个 Paragraph/Heading 节点，node 下标 == 块下标）。
fn tree_from_blocks(blocks: &[(BlockKind, String)]) -> Tree {
    Tree {
        nodes: blocks
            .iter()
            .enumerate()
            .map(|(index, (kind, text))| Node {
                id: format!("p-{index:04}"),
                kind: match kind {
                    BlockKind::Heading1 | BlockKind::Heading2 | BlockKind::Heading3 => {
                        "Heading".to_string()
                    }
                    _ => "Paragraph".to_string(),
                },
                parent: None,
                unknown: false,
                text: text.clone(),
                props: NodeProps::default(),
            })
            .collect(),
        format_version: SUPPORTED_FORMAT,
    }
}

/// 节点级编辑 → 脏集（与 `crates/matia-desktop/src/editor.rs` 的接线同一套规则：
/// `matia-core` 不能依赖 `matia-presenter` 的 `Patch`，所以传"节点下标 + 是否结构改动"）。
fn dirty_for(tree: &Tree, node_indices: &[usize], structural: bool) -> DirtySet {
    match DocMap::build(tree) {
        Ok(map) => DirtySet::from_changed_nodes(&map, node_indices, structural),
        Err(_) => {
            let mut dirty = DirtySet::new();
            dirty.escalate();
            dirty
        }
    }
}

/// `(block_id, line, glyph_index) → (x, baseline)` 的五元组投影。
///
/// 规格 §5.6-① 的判据：对每个块，逐字形比较这五项；块内序列相同 ⇔ 该块几何未变。
fn glyph_positions(res: &LayoutResult) -> BTreeMap<(u32, usize, usize), (i32, i32)> {
    let mut out = BTreeMap::new();
    for page in &res.pages {
        for block in &page.blocks {
            for (line_index, line) in block.lines.iter().enumerate() {
                for (glyph_index, glyph) in line.glyphs.iter().enumerate() {
                    out.insert(
                        (block.id.0, line_index, glyph_index),
                        (glyph.x.milli(), glyph.baseline.milli()),
                    );
                }
            }
        }
    }
    out
}

/// 位置投影按块过滤/分组。
fn positions_of_block(
    all: &BTreeMap<(u32, usize, usize), (i32, i32)>,
    block: u32,
) -> BTreeMap<(usize, usize), (i32, i32)> {
    all.iter()
        .filter(|((id, _, _), _)| *id == block)
        .map(|((_, line, glyph), position)| ((*line, *glyph), *position))
        .collect()
}

/// 固定的短段落夹具（块 3 只有一行，改字不改变行数 → 后续块纵向几何不变）。
fn short_blocks() -> Vec<(BlockKind, String)> {
    vec![
        (BlockKind::Paragraph, "第一段：短段落。".to_string()),
        (BlockKind::Paragraph, "第二段：短段落。".to_string()),
        (BlockKind::Paragraph, "第三段：短段落。".to_string()),
        (BlockKind::Paragraph, "第四段：短段落。".to_string()),
        (BlockKind::Paragraph, "第五段：短段落。".to_string()),
        (BlockKind::Paragraph, "第六段：短段落。".to_string()),
        (BlockKind::Paragraph, "第七段：短段落。".to_string()),
        (BlockKind::Paragraph, "第八段：短段落。".to_string()),
    ]
}

#[test]
fn test_incremental_only_dirty_block_relayouts() {
    let Some(font_bytes) = load_font() else {
        eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
        return;
    };
    let font = FontRef::new(&font_bytes).expect("字体解析");
    let setup = PageSetup::a4_default();
    let mut blocks = short_blocks();
    let tree = tree_from_blocks(&blocks);
    let full_before = layout::layout(&tree, &font, &setup);
    let mut cache = LayoutCache::new(&tree, &font, &setup).expect("首次全量排版");
    assert_eq!(
        cache.result(),
        &full_before,
        "首次全量排版必须与 layout::layout 逐字段相同"
    );

    // 改块 3 的一个字：首字换成宽度不同的拉丁字母（同字符数、行数不变）。
    let old = blocks[3].1.clone();
    assert!(
        old.starts_with('第'),
        "夹具前提：块 3 首字必须是 '第'（实得 {old:?}）"
    );
    blocks[3].1 = format!("A{}", &old['第'.len_utf8()..]);
    let tree = tree_from_blocks(&blocks);
    let dirty = dirty_for(&tree, &[3], false);
    assert_eq!(
        dirty.blocks().iter().copied().collect::<Vec<_>>(),
        vec![3],
        "改节点 3 必须只标脏块 3（§5.3：单节点块 → 该块）"
    );
    let reflow = cache.relayout(&tree, &dirty, &font).expect("增量重排");
    assert!(
        !reflow.escalated,
        "改一个字的纯文本编辑不应升级全量（escalated = true 说明增量路径被误判）"
    );
    assert_eq!(
        reflow.rebuilt_blocks, 1,
        "只重排脏块：rebuilt_blocks 必须 == 1（实得 {}）",
        reflow.rebuilt_blocks
    );

    let before = glyph_positions(&full_before);
    let after = glyph_positions(&reflow.res);
    // 判据 A：i != 3 的块逐字形五元组逐字段相同。
    for block in 0..blocks.len() as u32 {
        if block == 3 {
            continue;
        }
        assert_eq!(
            positions_of_block(&before, block),
            positions_of_block(&after, block),
            "块 {block} 不是脏块，字形位置必须逐字段相同（只有块 3 允许变化）"
        );
    }
    // 判据 B：块 3 至少一个字形位置变化（防"什么都没变也算过"）。
    assert_ne!(
        positions_of_block(&before, 3),
        positions_of_block(&after, 3),
        "块 3 是脏块，至少一个字形位置必须变化（否则增量等于没重排）"
    );
    // 判据 C：结果仍与全量逐字段相等（增量的正确性底座）。
    assert_eq!(
        reflow.res,
        layout::layout(&tree, &font, &setup),
        "增量结果必须与全量逐字段相等"
    );
}

/// 简易 xorshift64*：测试里确定性伪随机（不引第三方 rand）。
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

/// 在 `text` 的字符边界上取一个插入/删除位置。
fn boundary(text: &str, rng: &mut Rng) -> usize {
    let count = text.chars().count();
    if count == 0 {
        return 0;
    }
    let target = rng.below(count + 1);
    text.char_indices()
        .map(|(byte, _)| byte)
        .chain(std::iter::once(text.len()))
        .nth(target)
        .unwrap_or(text.len())
}

#[test]
fn test_incremental_equals_full_relayout() {
    let Some(font_bytes) = load_font() else {
        eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
        return;
    };
    let font = FontRef::new(&font_bytes).expect("字体解析");
    let setup = PageSetup::a4_default();
    // 真实语料：3 页样张（含标题 + 多段正文），跨页/跨块编辑都能触发。
    let sample = std::fs::read_to_string(asset("docs/sample/lesson-3p.txt")).expect("样张缺失");
    let blocks = paragraphs_from_text(&sample);
    // 内容契约（不是阈值）：3 页样张的段落序列 = 19 块（`docs/sample/lesson-3p.txt`
    // 的非空段落数；`scripts/sample.sh` 的"21 块"是页内块片段数，口径不同）。
    assert_eq!(
        blocks.len(),
        19,
        "3 页样张的段落序列块数是内容契约（19 块）"
    );
    let mut tree = tree_from_blocks(&blocks);
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut cache = LayoutCache::new(&tree, &font, &setup).expect("首次全量排版");
    assert_eq!(
        cache.result(),
        &layout::layout(&tree, &font, &setup),
        "首次全量排版必须与 layout::layout 逐字段相同"
    );

    let inserted: [&str; 6] = ["字", "A", "，", " ", "中", "x"];
    let mut incremental = 0usize;
    let mut escalated = 0usize;
    for round in 0..200usize {
        // 选一个还非空的节点（保证大多数编辑是"改文本"而不是"造空文档"）。
        let candidates: Vec<usize> = (0..tree.nodes.len())
            .filter(|&i| !tree.nodes[i].text.is_empty())
            .collect();
        let node = if candidates.is_empty() {
            rng.below(tree.nodes.len())
        } else {
            candidates[rng.below(candidates.len())]
        };
        let kind = rng.below(100);
        if kind < 60 {
            // 插入（可能把文本从空变非空、把段落撑到下一页）
            let text = tree.nodes[node].text.clone();
            let at = boundary(&text, &mut rng);
            let what = inserted[rng.below(inserted.len())];
            tree.nodes[node].text.insert_str(at, what);
        } else if kind < 90 {
            // 删除一个字符（可能把一行删短、跨页撤回）
            let text = tree.nodes[node].text.clone();
            let at = boundary(&text, &mut rng);
            if at < text.len() {
                let next = text[at..].chars().next().map_or(at, |c| at + c.len_utf8());
                tree.nodes[node].text.replace_range(at..next, "");
            }
        } else if kind < 96 {
            // 清空整个块（块消失 → 必须升级全量，§5.3）
            tree.nodes[node].text.clear();
            let non_empty = tree.nodes.iter().filter(|n| !n.text.is_empty()).count();
            if non_empty == 0 {
                // 至少留一个块：把本轮清空撤销回去，下一步换一种编辑。
                tree.nodes[node].text.push('备');
            }
        } else {
            // 替换一个字符（宽度变化 → 断行/分页变化）
            let text = tree.nodes[node].text.clone();
            let at = boundary(&text, &mut rng);
            if at < text.len() {
                let next = text[at..].chars().next().map_or(at, |c| at + c.len_utf8());
                let what = inserted[rng.below(inserted.len())];
                tree.nodes[node].text.replace_range(at..next, what);
            }
        }

        let dirty = dirty_for(&tree, &[node], false);
        let reflow = cache
            .relayout(&tree, &dirty, &font)
            .unwrap_or_else(|e| panic!("第 {round} 轮增量重排失败：{e}"));
        let full = layout::layout(&tree, &font, &setup);
        assert_eq!(
            reflow.res, full,
            "第 {round} 轮：增量结果必须与全量逐字段相等（节点 {node}）"
        );
        assert_eq!(
            cache.result(),
            &full,
            "第 {round} 轮：cache.result() 必须与全量逐字段相等"
        );
        if reflow.escalated {
            escalated += 1;
        } else {
            incremental += 1;
        }
    }
    // 内容契约（不是阈值）：确定的种子 + 确定的编辑序列 → 增量/升级的分布必须逐项相等。
    // 这个分布同时证明两条路径都被真实走过（184 次增量 + 16 次由"清空块"触发的升级）。
    assert_eq!(
        (incremental, escalated),
        (184, 16),
        "200 组确定性随机编辑的增量/升级分布是内容契约（改实现后若分布变化，重算并写清理由）"
    );
    eprintln!("200 组随机编辑：增量 {incremental} 次 / 升级全量 {escalated} 次");
}

#[test]
fn test_incremental_escalates_on_block_disappear() {
    let Some(font_bytes) = load_font() else {
        eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
        return;
    };
    let font = FontRef::new(&font_bytes).expect("字体解析");
    let setup = PageSetup::a4_default();
    let mut blocks = short_blocks();
    let tree = tree_from_blocks(&blocks);
    let mut cache = LayoutCache::new(&tree, &font, &setup).expect("首次全量排版");

    // 清空块 3：paragraphs_indexed 不再收它 → 块集合变化 → 必须升级全量。
    blocks[3].1.clear();
    let tree = tree_from_blocks(&blocks);
    let dirty = dirty_for(&tree, &[3], false);
    let reflow = cache.relayout(&tree, &dirty, &font).expect("升级重排");
    assert!(
        reflow.escalated,
        "清空块必须 escalated == true（块下标会整体前移，不能增量）"
    );
    assert_eq!(
        reflow.res,
        layout::layout(&tree, &font, &setup),
        "升级路径的结果必须与全量逐字段相等（不得静默丢内容）"
    );
    assert_eq!(
        cache.result(),
        &reflow.res,
        "cache.result() 必须反映升级后的结果"
    );
}

#[test]
fn test_incremental_relayout_under_budget() {
    let Some(font_bytes) = load_font() else {
        eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
        return;
    };
    let font = FontRef::new(&font_bytes).expect("字体解析");
    let setup = PageSetup::a4_default();
    // 固定样张：规格 §5.6-④ 要求"b1 全书的段落序列"（`bench/b1-stress-book/book.mta`）。
    // 语料缺失时退回仓库自带的 3 页样张（CI 拉字体/语料前不假绿）。
    let b1 = asset("bench/b1-stress-book/book.mta");
    let mut tree = match std::fs::read(&b1).ok().and_then(|bytes| {
        let archive = matia_core::container::MtaArchive::open(&bytes).ok()?;
        let canonical = archive.canonical()?;
        let text = std::str::from_utf8(canonical).ok()?;
        Tree::from_canonical(text).ok()
    }) {
        Some(tree) => tree,
        None => {
            let sample =
                std::fs::read_to_string(asset("docs/sample/lesson-3p.txt")).expect("样张缺失");
            eprintln!("注意：b1 语料缺失，性能判据退回 lesson-3p.txt");
            tree_from_blocks(&paragraphs_from_text(&sample))
        }
    };
    let t0 = std::time::Instant::now();
    let mut cache = LayoutCache::new(&tree, &font, &setup).expect("首次全量排版");
    let first_full_ms = t0.elapsed().as_millis() as u64;

    // 找一个跨页的正文块（页数与块数都足够大）改 1 个字。
    let target = tree
        .nodes
        .iter()
        .position(|node| node.text.chars().count() > 20)
        .expect("语料里必须有正文块");
    let original = tree.nodes[target].text.clone();
    let at = original
        .char_indices()
        .nth(1)
        .map_or(original.len(), |(byte, _)| byte);
    tree.nodes[target].text.insert(at, '字');
    let dirty = dirty_for(&tree, &[target], false);
    let t1 = std::time::Instant::now();
    let stats = cache
        .relayout_in_place(&tree, &dirty, &font)
        .expect("增量重排");
    let elapsed_ms = t1.elapsed().as_millis() as u64;
    let full = layout::layout(&tree, &font, &setup);
    assert_eq!(
        cache.result(),
        &full,
        "预算判据的前提没丢：增量结果必须与全量逐字段相等"
    );
    assert_eq!(stats.rebuilt_blocks, 1, "改 1 个字只允许重排 1 个块");
    assert!(
        !stats.escalated,
        "改 1 个字不得升级全量（escalated = true = 增量路径失效）"
    );
    let pages = full.pages.len();
    let max_blocks_per_page = full
        .pages
        .iter()
        .map(|page| page.blocks.len())
        .max()
        .unwrap_or(1);
    eprintln!(
        "T-E7 预算实测：全量首次 {first_full_ms} ms；改 1 字增量 {elapsed_ms} ms\
         （重建 {} 块，收敛于块 {}/{}，页数 {pages}，单页最多 {max_blocks_per_page} 块）",
        stats.rebuilt_blocks,
        stats.converged_at,
        cache
            .result()
            .pages
            .iter()
            .map(|p| p.blocks.len())
            .sum::<usize>(),
    );
    // 预算判据（§5.6-④）：16 ms，**不放宽**。
    let budget = matia_core::budget::INCREMENTAL_RELAYOUT.limit_ms;
    assert!(
        elapsed_ms <= budget,
        "改一个字增量重排 {elapsed_ms} ms 超预算 {budget} ms（超了算 bug，不许放宽阈值）"
    );
    // pass-2 重放的块数（§5.6-④ 的后半句）：脏块到收敛点之间重规划的块数。
    // 上界 = 每页块数 × 2（N5：超了算 bug）；这里打印实测值并断言（收敛点由
    // `converged_at` 给出，块下标 == 段落下标）。
    let first_dirty = dirty.blocks().first().copied().unwrap_or(0) as usize;
    let replayed = stats.converged_at.saturating_sub(first_dirty);
    eprintln!(
        "T-E7 pass-2 重规划：从脏块 {first_dirty} 到收敛块 {} = {replayed} 块，\
         上界参考 = 每页块数×2 = {}",
        stats.converged_at,
        max_blocks_per_page.saturating_mul(2)
    );
    assert!(
        replayed <= max_blocks_per_page.saturating_mul(2),
        "pass-2 重放 {replayed} 块超过上界（每页块数×2 = {}）——N5：超了算 bug",
        max_blocks_per_page.saturating_mul(2)
    );
}
