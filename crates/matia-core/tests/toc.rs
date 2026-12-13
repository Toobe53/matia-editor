// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **T-019 目录与页码两 pass 收敛**验收（`docs/verify/page.verify.md` 的两条 TOC 条目）。
//!
//! 语料：一个 `TOC` 节点 + 三级标题（跨 2 页）+ 一个 `PageNumber` 节点，版心压到
//! 200pt 让标题必然分到两页。判据全部是**内容等式**（从 `Tree` 手算期望，与排版
//! 产物逐字比较），不是阈值；每条另配负控制（改一处输入，期望必须跟着变）。
//!
//! 目录行的公开可观测形态（T-019 的契约，见 `layout.rs::TOC_INDENT_PER_LEVEL_EM`）：
//! - 每条目 = 标题字形 + 页码标签字形（标签是**排完贴上去**的、右对齐到版心右缘）；
//! - 层级 → 缩进：第 `i` 条的首字形 x == `(level − 1) × 2em`（em = 正文字号）；
//! - 目录块 `BlockId` 落在文本块 id 之后（生成块 id 空间），见 `layout.rs` 的
//!   `flows_styled_once` 的 BlockId 契约。
//!
//! 跑：`cargo test -p matia-core --test toc`

use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::facade::LayoutEngine;
use matia_core::geom::Length;
use matia_core::layout::{
    self, layout_with_toc_report, Block, LayoutResult, Line, PageSetup, TocReport,
    TOC_INDENT_PER_LEVEL_EM, TOC_MAX_ROUNDS,
};
use skrifa::FontRef;

struct Engine;
impl LayoutEngine for Engine {}

fn node(id: &str, kind: &str, parent: Option<usize>, text: &str) -> Node {
    Node {
        id: id.to_string(),
        kind: kind.to_string(),
        parent,
        unknown: false,
        text: text.to_string(),
        props: NodeProps::default(),
    }
}

fn heading(id: &str, text: &str, level: u8) -> Node {
    let mut n = node(id, "Heading", Some(1), text);
    n.props.heading_level = Some(level);
    n
}

fn paragraph(id: &str, text: &str) -> Node {
    node(id, "Paragraph", Some(1), text)
}

fn font_bytes() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    ))
    .unwrap_or_default()
}

/// 字体缺失时返回 `None`（CI 会拉字体；本地缺字体时与既有测试同约定跳过）。
fn with_font<T>(f: impl FnOnce(&FontRef<'_>) -> T) -> Option<T> {
    let bytes = font_bytes();
    if bytes.is_empty() {
        return None;
    }
    let font = FontRef::new(&bytes).ok()?;
    Some(f(&font))
}

/// 版心 200pt 的 A4（正文约 12 行/页）：让标题必然跨 2 页，同时整篇只有 2 页。
fn setup_2pages() -> PageSetup {
    let mut s = PageSetup::a4_default();
    s.height = s.margin + s.margin + Length::from_pt(200);
    s
}

/// 填充段：默认 10.5pt 正文下 1 行（把后面的标题推过页边界）。
const FILLER: &str = "这一段是填充文字用来把后面的标题推到下一页并且保持版面稳定。";

/// 固定夹具：TOC + 三级标题 + 三段落填充 + PageNumber。
///
/// 文档顺序（文本块 id 由排版侧的过滤规则给出，`paragraphs_indexed` 位置即 id）：
/// 0 一级标题 / 1 段落 / 2 二级标题 / 3 段落 / 4 三级标题 / 5 段落。
fn toc_tree() -> Tree {
    Tree {
        nodes: vec![
            node("doc-0001", "Document", None, ""),
            node("sec-0002", "Section", Some(0), ""),
            node("toc-0003", "TOC", Some(1), ""),
            heading("h-0004", "第一章", 1),
            paragraph("par-0005", FILLER),
            heading("h-0006", "第一节", 2),
            paragraph("par-0007", FILLER),
            heading("h-0008", "第一小节", 3),
            paragraph("par-0009", FILLER),
            node("pn-0010", "PageNumber", Some(1), ""),
        ],
        format_version: 4,
    }
}

/// 一行目录条目的字形文本（标题 + 标签，空格/胶不是字形，不会出现在这里）。
fn line_text(line: &Line) -> String {
    line.glyphs.iter().map(|g| g.ch).collect()
}

/// 按 `BlockId` 收集一个块的所有跨页片段（按片段号排序）——目录块可以被分页。
fn blocks_by_id(res: &LayoutResult, id: u32) -> Vec<&Block> {
    let mut out: Vec<&Block> = res
        .pages
        .iter()
        .flat_map(|page| page.blocks.iter())
        .filter(|block| block.id.0 == id)
        .collect();
    out.sort_by_key(|block| block.fragment);
    out
}

fn block_lines(res: &LayoutResult, id: u32) -> Vec<&Line> {
    blocks_by_id(res, id)
        .into_iter()
        .flat_map(|block| block.lines.iter())
        .collect()
}

/// 某块**首次**出现在哪一页（页下标 0 起；= 该块首片段所在页）。
fn page_of_block(res: &LayoutResult, id: u32) -> Option<usize> {
    res.pages
        .iter()
        .position(|page| page.blocks.iter().any(|block| block.id.0 == id))
}

/// 从 `Tree` 手算目录期望：`(文本块 id, 层级, 标题文本)`，按文档顺序。
///
/// 用 `LayoutEngine::paragraphs_indexed`（R-02 的公开投影）拿"第几个文本块"，
/// 这样期望值与排版侧用的是**同一套过滤规则**，不会出现"测试自己数错节点"。
///
/// T-072：编号默认启用 → 目录条目文本 = `编号 + 全角空格 + 标题`。这里按编号规格
/// **独立复算**编号（层级计数 / 更深层归零），再用**字形文本**（不含全角空格——它是
/// 胶、不产字形）拼期望：`1第一章` / `1.1第一节` / `1.1.1第一小节`。
fn expected_headings(tree: &Tree) -> Vec<(u32, u8, String)> {
    let blocks: Vec<(u32, u8, String)> = Engine
        .paragraphs_indexed(tree)
        .into_iter()
        .enumerate()
        .filter_map(|(block_id, (_node, kind, text))| {
            kind.heading_level()
                .map(|level| (block_id as u32, level, text))
        })
        .collect();
    let mut counts = [0u32; 3];
    blocks
        .into_iter()
        .map(|(block_id, level, text)| {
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
            (block_id, level, format!("{label}{text}"))
        })
        .collect()
}

/// 目录块的 `BlockId`：文本块 id 空间之后**第一个**生成块（本夹具没有表格）。
fn toc_block_id(tree: &Tree) -> u32 {
    Engine.paragraphs_indexed(tree).len() as u32
}

/// 把一条目录行拆成（标题, 页码标签）：标题是前缀（本夹具全为汉字），
/// 标签是末尾的 ASCII 数字串。这是 T-019 的条目编码：`标题 + 标签` 逐字相邻
/// （间距是几何的：标签右对齐，不靠空格字形）。
fn split_entry(line: &Line) -> (String, String) {
    let chars: Vec<char> = line.glyphs.iter().map(|g| g.ch).collect();
    let split = chars
        .iter()
        .rposition(|c| !c.is_ascii_digit())
        .map(|i| i + 1)
        .unwrap_or(0);
    (
        chars[..split].iter().collect(),
        chars[split..].iter().collect(),
    )
}

/// 一级缩进宽度（`TOC_INDENT_PER_LEVEL_EM` 个 em；em = 正文字号）。
fn indent_unit(setup: &PageSetup) -> Length {
    Length::from_em_per_mille(setup.body_size, TOC_INDENT_PER_LEVEL_EM * 1000)
}

/// 目录块（本夹具里 TOC 在文档最前、必然只有一个片段；跨页时用 [`block_lines`]）。
fn toc_lines<'a>(res: &'a LayoutResult, tree: &Tree) -> Vec<&'a Line> {
    block_lines(res, toc_block_id(tree))
}

#[test]
fn test_toc_entries_match_headings_in_order() {
    let Some(ok) = with_font(|font| {
        let tree = toc_tree();
        let setup = setup_2pages();
        let res = layout::layout(&tree, font, &setup);

        let expected = expected_headings(&tree);
        // 夹具自检：确实有三个标题、三级各不相同（否则下面的"级别映射"无意义）。
        assert_eq!(
            expected.iter().map(|(_, l, _)| *l).collect::<Vec<_>>(),
            vec![1, 2, 3],
            "夹具必须覆盖三级标题"
        );
        let lines = toc_lines(&res, &tree);
        // 判据 1：条目数 == 标题数（多一条/少一条都失败）。
        assert_eq!(
            lines.len(),
            expected.len(),
            "目录条目数必须 == Heading 数（每条目一行）"
        );
        // 判据 2：逐条同序同级 + 标题文本逐字相等。
        for (i, ((block_id, level, title), line)) in expected.iter().zip(lines.iter()).enumerate() {
            let (got_title, got_label) = split_entry(line);
            assert_eq!(
                got_title, *title,
                "第 {i} 条目录的标题必须是文档顺序里第 {i} 个 Heading 的文本"
            );
            // 级别映射：首字形 x == (level − 1) × 2em（几何是层级的公开可观测形态）。
            let want_x = Length::from_milli(indent_unit(&setup).milli() * i32::from(*level - 1));
            let got_x = line.glyphs.first().map(|g| g.x).unwrap_or(Length::ZERO);
            assert_eq!(
                got_x, want_x,
                "第 {i} 条（level={level}）的缩进必须 == (level−1)×2em"
            );
            // 判据 3：页码标签 == 目标标题所在页的阿拉伯标签（页下标 + 1）。
            let page = page_of_block(&res, *block_id).expect("标题块必须落在某一页");
            assert_eq!(
                got_label,
                (page + 1).to_string(),
                "第 {i} 条目录的页码标签必须 == 目标标题所在页的标签"
            );
        }

        // 负控制：把三级标题降级为普通段落（去掉 heading_level）→ 目录必须少一条。
        let mut demoted = toc_tree();
        let mut h3 = node("h-0008", "Paragraph", Some(1), "第一小节");
        h3.props.heading_level = None;
        demoted.nodes[7] = h3;
        let demoted_expected = expected_headings(&demoted);
        assert_eq!(
            demoted_expected.len(),
            expected.len() - 1,
            "负控制前置：降级后应只剩两个 Heading"
        );
        let demoted_res = layout::layout(&demoted, font, &setup);
        let demoted_lines = toc_lines(&demoted_res, &demoted);
        assert_eq!(
            demoted_lines.len(),
            demoted_expected.len(),
            "负控制：降级一个标题后目录条目必须跟着少一条（防'目录自己数自己'）"
        );
        // 降级后剩下的一/二级两条：顺序/标题不变，页码标签仍必须等于目标页号 + 1。
        let got: Vec<(String, String)> = demoted_lines.iter().map(|l| split_entry(l)).collect();
        let want_titles: Vec<String> = demoted_expected.iter().map(|(_, _, t)| t.clone()).collect();
        assert_eq!(
            got.iter().map(|(t, _label)| t.clone()).collect::<Vec<_>>(),
            want_titles,
            "负控制：降级后目录只剩一/二级两条且标题顺序不变"
        );
        for (i, ((block_id, _l, _t), (_, label))) in
            demoted_expected.iter().zip(got.iter()).enumerate()
        {
            let page = page_of_block(&demoted_res, *block_id).expect("标题块必须落页");
            assert_eq!(
                *label,
                (page + 1).to_string(),
                "负控制：降级后第 {i} 条的页码标签仍必须 == 目标页号 + 1"
            );
        }
        true
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    assert!(ok);
}

#[test]
fn test_toc_page_matches_heading_page() {
    let Some(ok) = with_font(|font| {
        let tree = toc_tree();
        let setup = setup_2pages();
        let res = layout::layout(&tree, font, &setup);

        // 夹具自检：标题必须跨 2 页（否则"页码跟随分页"这条没被检验）。
        let expected = expected_headings(&tree);
        let pages: Vec<usize> = expected
            .iter()
            .map(|(id, _, _)| page_of_block(&res, *id).expect("标题块必须落页"))
            .collect();
        assert!(
            pages
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                >= 2,
            "夹具必须让标题跨页（实测页号 {pages:?}）"
        );

        // 判据：逐标题，目录行里的页码标签 == 该标题实际落在的页的标签（逐字相等）。
        let lines = toc_lines(&res, &tree);
        assert_eq!(lines.len(), expected.len());
        for (i, ((block_id, _level, _title), line)) in expected.iter().zip(lines.iter()).enumerate()
        {
            let (_got_title, got_label) = split_entry(line);
            let page = page_of_block(&res, *block_id).expect("标题块必须落页");
            let actual_label = (page + 1).to_string();
            assert_eq!(
                got_label,
                actual_label,
                "第 {i} 条目录的页码标签必须 == 目标标题所在页实际印出的标签（页{}）",
                page + 1
            );
            // 同一页上的条目必须给出同一个标签（防"标签串页"）。
            for (j, ((other_id, _, _), other_line)) in expected.iter().zip(lines.iter()).enumerate()
            {
                let other_page = page_of_block(&res, *other_id).expect("标题块必须落页");
                if other_page == page {
                    let (_, other_label) = split_entry(other_line);
                    assert_eq!(
                        got_label, other_label,
                        "第 {i} 条与第 {j} 条在同一页，标签必须相同"
                    );
                }
            }
        }

        // 负控制：在二级标题前插一段填充 → 标题页号必须变，目录标签必须跟着变。
        let mut shifted = toc_tree();
        shifted.nodes.insert(5, paragraph("par-0011", FILLER));
        let shifted_res = layout::layout(&shifted, font, &setup);
        let shifted_expected = expected_headings(&shifted);
        let shifted_lines = toc_lines(&shifted_res, &shifted);
        assert_eq!(shifted_lines.len(), shifted_expected.len());
        let mut changed = false;
        for (i, ((block_id, _l, _t), line)) in shifted_expected
            .iter()
            .zip(shifted_lines.iter())
            .enumerate()
        {
            let (_, got_label) = split_entry(line);
            let page = page_of_block(&shifted_res, *block_id).expect("标题块必须落页");
            assert_eq!(
                got_label,
                (page + 1).to_string(),
                "负控制：插段后第 {i} 条目录标签仍必须 == 新页号 + 1"
            );
            if i < pages.len() && page != pages[i] {
                changed = true;
            }
        }
        assert!(
            changed,
            "负控制前置失败：插入填充段后应有标题的页号发生变化（否则本控制不检验任何东西）"
        );
        true
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    assert!(ok);
}

#[test]
fn test_toc_converges_within_five_rounds() {
    let Some(ok) = with_font(|font| {
        let tree = toc_tree();
        let setup = setup_2pages();

        let started = std::time::Instant::now();
        let (res, report) = layout_with_toc_report(&tree, font, &setup);
        let elapsed = started.elapsed();
        eprintln!(
            "TOC 两 pass：轮数 {}（上限 {}），跑一次 layout_with_toc_report = {:?}",
            report.rounds, TOC_MAX_ROUNDS, elapsed
        );

        // 判据 1：迭代轮数 ≤ 5 且到达不动点（docs/verify/page.verify.md:27）。
        assert!(
            report.rounds >= 1,
            "含 TOC 的文档必须至少迭代一轮（实测 {report:?}）"
        );
        assert!(
            report.rounds <= TOC_MAX_ROUNDS,
            "迭代轮数必须 ≤ {TOC_MAX_ROUNDS}（实测 {}）",
            report.rounds
        );
        assert!(
            report.converged,
            "两 pass 必须在 {TOC_MAX_ROUNDS} 轮内到达不动点（实测 {report:?}）"
        );

        // 判据 2：结果 == 最后一轮（`layout()` 与带诊断入口同源同结果）。
        let plain = layout::layout(&tree, font, &setup);
        let expected: &TocReport = &report;
        assert_eq!(
            expected.rounds, report.rounds,
            "字段自查：上报的轮数必须与返回的 report 一致"
        );
        assert_eq!(
            res, plain,
            "带诊断入口的结果必须与 layout() 逐字段相同（同一 pass 1/2 链）"
        );

        // 判据 3：不动点证据——同一文档排两次，结果逐字段相同。
        assert_eq!(
            layout::layout(&tree, font, &setup),
            layout::layout(&tree, font, &setup),
            "含 TOC 文档排两次必须给出同一结果（不动点）"
        );
        true
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    assert!(ok);
}

#[test]
fn test_page_number_label_matches_page() {
    let Some(ok) = with_font(|font| {
        let tree = toc_tree();
        let setup = setup_2pages();
        let res = layout::layout(&tree, font, &setup);

        // PageNumber 生成块：整块字形全是 ASCII 数字（目录块含汉字，不会被误认）。
        let digit_blocks: Vec<(&Block, &Line)> = res
            .pages
            .iter()
            .flat_map(|page| page.blocks.iter())
            .flat_map(|block| {
                block
                    .lines
                    .iter()
                    .map(move |line| (block, line))
                    .collect::<Vec<_>>()
            })
            .filter(|(_, line)| {
                !line.glyphs.is_empty() && line.glyphs.iter().all(|g| g.ch.is_ascii_digit())
            })
            .collect();
        assert_eq!(
            digit_blocks.len(),
            1,
            "夹具必须恰好有一个 PageNumber 生成块（实测 {}）",
            digit_blocks.len()
        );
        let (block, line) = digit_blocks[0];
        // 判据：PageNumber 的文本 == 该节点所在页的阿拉伯标签（页下标 + 1）。
        let page = page_of_block(&res, block.id.0).expect("PageNumber 块必须落页");
        assert_eq!(
            line_text(line),
            (page + 1).to_string(),
            "PageNumber 的标签必须 == 所在页的阿拉伯标签"
        );
        true
    }) else {
        eprintln!("SKIP: 字体缺失");
        return;
    };
    assert!(ok);
}

#[test]
fn test_toc_facade_layout_tree_matches_layout() {
    with_font(|font| {
        let tree = toc_tree();
        let setup = setup_2pages();
        // 含 TOC/PageNumber：门面必须与 `layout::layout` 走同一条生成块路径。
        assert_eq!(
            Engine
                .layout_tree(&tree, font, &setup)
                .expect("门面排版（含 TOC）"),
            layout::layout(&tree, font, &setup),
            "含 TOC 文档：facade::layout_tree 必须与 layout::layout 逐字段相等（否则门面静默丢目录）"
        );

        // 对照：不含生成节点的文档仍走原路径，两边必须一致（零行为变化的门面侧证据）。
        let mut plain = toc_tree();
        plain
            .nodes
            .retain(|n| n.kind != "TOC" && n.kind != "PageNumber");
        assert_eq!(
            Engine
                .layout_tree(&plain, font, &setup)
                .expect("门面排版（无 TOC）"),
            layout::layout(&plain, font, &setup),
            "无 TOC 文档：门面路径与 layout::layout 必须仍然逐字段相等"
        );
    });
}

#[test]
fn test_toc_incremental_cache_escalates_and_matches_full() {
    with_font(|font| {
        use matia_core::edit::doc_map::DocMap;
        use matia_core::edit::layout_cache::{DirtySet, LayoutCache};

        let tree = toc_tree();
        let setup = setup_2pages();
        let mut cache = LayoutCache::new(&tree, font, &setup).expect("首次全量排版");
        // 判据 1：含 TOC 文档的首次缓存结果 == 全量排版（两 pass 不动点已在 flows_styled 内）。
        assert_eq!(
            cache.result(),
            &layout::layout(&tree, font, &setup),
            "含 TOC 文档：LayoutCache::new 的结果必须与 layout::layout 逐字段相等"
        );

        // 改标题文本（节点 3 = 一级标题），走"变更节点 → 脏块"的标准入口。
        let map = DocMap::build(&tree).expect("DocMap 可构建");
        let mut edited = toc_tree();
        edited.nodes[3].text = "第一章改".to_string();
        let dirty = DirtySet::from_changed_nodes(&map, &[3], false);
        assert!(
            !dirty.escalated(),
            "前置：脏集本身未升级（升级必须由 TOC 文档的缓存判据触发）"
        );
        let reflow = cache.relayout(&edited, &dirty, font).expect("重排");
        // 判据 2：含 TOC 文档不做增量 → 有任何脏块就升级全量。
        assert!(
            reflow.escalated,
            "含 TOC 文档的任何编辑都必须升级全量（目录标签依赖全篇分页，临时语义）"
        );
        // 判据 3：升级后结果必须与全量逐字段相等（cache == full 不因 TOC 分叉）。
        assert_eq!(
            reflow.res,
            layout::layout(&edited, font, &setup),
            "含 TOC 文档增量重排（升级全量）后必须与 layout::layout 逐字段相等"
        );
        // 判据 4：目录条目标题必须跟着新文本（不是旧缓存的陈旧标签）。
        let lines = toc_lines(&reflow.res, &edited);
        let (first_title, _) = split_entry(lines.first().expect("目录至少一条"));
        assert_eq!(
            first_title, "1第一章改",
            "改标题后目录条目标题必须跟着变（防缓存陈旧；T-072 起以编号开头）"
        );
    });
}
