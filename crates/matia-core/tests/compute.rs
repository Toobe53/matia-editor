// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-068 `matia.compute` 的内容等式测试：期望值**独立**从 `Tree.nodes` / `NodeProps` 复算。
//!
//! 整个文件包在 `mod compute` 里，是为了让工作拆分 T-068 的验收命令
//! `cargo test -p matia-core compute::` 真的跑到这些测试——集成测试的顶层函数名不带
//! 模块前缀，只有模块内的测试路径才是 `compute::test_...`。
//!
//! 测试覆盖（对应 `docs/dev/work-split.md` T-068 的验收列）：
//! `test_compute_sum_by_matches_reference` · `test_compute_group_by_matches_reference` ·
//! `test_compute_sort_is_stable_and_deterministic` · `test_compute_dedup_matches_reference` ·
//! `test_compute_array_ops_match_reference` · `test_compute_matrix_ops_match_reference` ·
//! `test_compute_selector_read_only` · `test_compute_never_copies_document_into_plugin`。

mod compute {
    use std::collections::BTreeMap;

    use matia_core::compute::{
        dedup_texts, group_by, mat_mul, max, mean_floor, min, prefix_sums, select, sort_by, sum,
        sum_by, transpose, Compute, GroupKey, GroupStat, NumberField, Selector, SortOrder,
        SumResult, TransferStats,
    };
    use matia_core::doc::{Node, NodeProps, Tree};
    use matia_core::geom::Length;

    /// 构造节点属性（`None` = 该字段未设置，与 `NodeProps` 语义一致）。
    fn props(
        font_size: Option<i32>,
        line_height: Option<u16>,
        indent_first: Option<i32>,
        heading_level: Option<u8>,
        space_before: Option<i32>,
        space_after: Option<i32>,
    ) -> NodeProps {
        NodeProps {
            font_size: font_size.map(Length::from_milli),
            line_height,
            indent_first: indent_first.map(Length::from_milli),
            heading_level,
            space_before: space_before.map(Length::from_milli),
            space_after: space_after.map(Length::from_milli),
        }
    }

    fn node(id: &str, kind: &str, parent: Option<usize>, text: &str, props: NodeProps) -> Node {
        Node {
            id: id.to_string(),
            kind: kind.to_string(),
            parent,
            unknown: false,
            text: text.to_string(),
            props,
        }
    }

    /// 固定样例文档：10 个节点、5 种 kind、8 条非空文本、六种数字字段各有缺值与并列值。
    ///
    /// 手算表（测试里全部硬编码，不从实现推导）：
    /// - FontSize: sum 105_000 / count 7
    /// - LineHeight: sum 9_400 / count 7
    /// - HeadingLevel: sum 5 / count 3
    /// - SpaceBefore: sum 28_000 / count 4
    /// - SpaceAfter: sum 16_000 / count 5
    /// - IndentFirst: sum 84_000 / count 5
    fn sample_tree() -> Tree {
        Tree {
            format_version: 4,
            nodes: vec![
                node("doc-0001", "Document", None, "", NodeProps::default()),
                node(
                    "h-0002",
                    "Heading",
                    Some(0),
                    "第一章",
                    props(
                        Some(24_000),
                        Some(1500),
                        None,
                        Some(1),
                        Some(12_000),
                        Some(6_000),
                    ),
                ),
                node(
                    "h-0003",
                    "Heading",
                    Some(0),
                    "第一节",
                    props(
                        Some(18_000),
                        Some(1400),
                        Some(0),
                        Some(2),
                        Some(6_000),
                        Some(3_000),
                    ),
                ),
                node(
                    "ex-0004",
                    "Exercise",
                    Some(0),
                    "题干一",
                    props(
                        Some(12_000),
                        Some(1300),
                        Some(21_000),
                        None,
                        None,
                        Some(2_000),
                    ),
                ),
                node(
                    "ex-0005",
                    "Exercise",
                    Some(0),
                    "题干二",
                    props(
                        Some(12_000),
                        Some(1300),
                        Some(21_000),
                        None,
                        Some(4_000),
                        Some(2_000),
                    ),
                ),
                node(
                    "par-0006",
                    "Paragraph",
                    Some(0),
                    "题干一",
                    props(Some(10_500), Some(1250), Some(21_000), None, None, None),
                ),
                node(
                    "par-0007",
                    "Paragraph",
                    Some(0),
                    "题干二",
                    NodeProps::default(),
                ),
                node(
                    "par-0008",
                    "Paragraph",
                    Some(0),
                    "题干一",
                    props(Some(10_500), Some(1250), Some(21_000), None, None, None),
                ),
                node("ct-0009", "Container", Some(0), "", NodeProps::default()),
                node(
                    "h-0010",
                    "Heading",
                    Some(0),
                    "第二章",
                    props(
                        Some(18_000),
                        Some(1400),
                        None,
                        Some(2),
                        Some(6_000),
                        Some(3_000),
                    ),
                ),
            ],
        }
    }

    /// 独立复算选择器：直接对 `Node` 的可选字段做判断，**不调用 compute 的任何函数**。
    fn reference_selected<'a>(tree: &'a Tree, sel: &Selector) -> Vec<&'a Node> {
        tree.nodes
            .iter()
            .filter(|node| {
                sel.kind.as_deref().is_none_or(|kind| node.kind == kind)
                    && sel
                        .id_prefix
                        .as_deref()
                        .is_none_or(|prefix| node.id.starts_with(prefix))
                    && sel
                        .heading_level
                        .is_none_or(|level| node.props.heading_level == Some(level))
            })
            .collect()
    }

    /// 独立复算字段取值（手写六个分支，与 `NodeProps` 字段一一对应）。
    fn reference_number(node: &Node, field: NumberField) -> Option<i64> {
        let p = &node.props;
        match field {
            NumberField::FontSize => p.font_size.map(|v| i64::from(v.milli())),
            NumberField::LineHeight => p.line_height.map(i64::from),
            NumberField::HeadingLevel => p.heading_level.map(i64::from),
            NumberField::SpaceBefore => p.space_before.map(|v| i64::from(v.milli())),
            NumberField::SpaceAfter => p.space_after.map(|v| i64::from(v.milli())),
            NumberField::IndentFirst => p.indent_first.map(|v| i64::from(v.milli())),
        }
    }

    fn stat(sum: i64, count: usize) -> GroupStat {
        SumResult { sum, count }
    }

    // ── 1. 选择器只读 + 语义 ───────────────────────────────────────────────

    #[test]
    fn test_compute_selector_read_only() {
        let tree = sample_tree();
        let canonical_before = tree.to_canonical();
        let snapshot = tree.clone();

        // 全部读侧 API 各跑一遍（含会话形态——RPC 层真正会用的形态）。
        let host = Compute::new(&tree);
        let all = Selector::default();
        let ids = host.select(&all);
        let _ = host.sum_by(&all, NumberField::FontSize);
        let _ = host.group_by(&all, GroupKey::Kind, NumberField::LineHeight);
        let _ = host.sort_by(&all, NumberField::SpaceAfter, SortOrder::Desc);
        let _ = host.dedup_texts(&all);
        let _ = select(
            &tree,
            &Selector {
                id_prefix: Some("ex-".to_string()),
                ..Selector::default()
            },
        );
        let _ = ids;

        // (a) 文档逐字段相同；(b) 序列化逐字节相同（含 props 第 6 列与版本号）。
        assert_eq!(tree, snapshot, "compute 是只读能力，不得改文档");
        assert_eq!(
            tree.to_canonical(),
            canonical_before,
            "调用前后 to_canonical() 必须逐字节相同"
        );

        // 选择器语义：三条件 AND，缺省=不限，顺序恒为文档顺序。
        assert_eq!(all, Selector::default(), "空选择器 = 全选");
        let all_ids = select(&tree, &all);
        assert_eq!(all_ids.len(), tree.nodes.len(), "空选择器必须命中全部节点");
        let exercises = select(
            &tree,
            &Selector {
                kind: Some("Exercise".to_string()),
                ..Selector::default()
            },
        );
        assert_eq!(exercises, vec!["ex-0004", "ex-0005"]);
        let headings = select(
            &tree,
            &Selector {
                id_prefix: Some("h-".to_string()),
                ..Selector::default()
            },
        );
        assert_eq!(headings, vec!["h-0002", "h-0003", "h-0010"]);
        let level2 = select(
            &tree,
            &Selector {
                heading_level: Some(2),
                ..Selector::default()
            },
        );
        assert_eq!(level2, vec!["h-0003", "h-0010"]);
        // AND：kind=Heading 且 id 前缀 h-001 只命中 h-0010。
        let and_sel = select(
            &tree,
            &Selector {
                kind: Some("Heading".to_string()),
                id_prefix: Some("h-001".to_string()),
                ..Selector::default()
            },
        );
        assert_eq!(and_sel, vec!["h-0010"], "选择器是 AND 不是 OR");
        let empty = select(
            &tree,
            &Selector {
                kind: Some("Exercise".to_string()),
                heading_level: Some(2),
                ..Selector::default()
            },
        );
        assert!(empty.is_empty(), "互斥条件必须命中空集: {empty:?}");
    }

    // ── 2. sum_by 内容等式 ────────────────────────────────────────────────

    #[test]
    fn test_compute_sum_by_matches_reference() {
        let tree = sample_tree();
        let all = Selector::default();

        // (a) 手算表（每个字段的 sum/count 都从 sample_tree 的注释逐项加出来）。
        let hand_computed: &[(NumberField, i64, usize)] = &[
            (NumberField::FontSize, 105_000, 7),
            (NumberField::LineHeight, 9_400, 7),
            (NumberField::HeadingLevel, 5, 3),
            (NumberField::SpaceBefore, 28_000, 4),
            (NumberField::SpaceAfter, 16_000, 5),
            (NumberField::IndentFirst, 84_000, 5),
        ];
        for &(field, expect_sum, expect_count) in hand_computed {
            let got = sum_by(&tree, &all, field);
            assert_eq!(
                (got.sum, got.count),
                (expect_sum, expect_count),
                "手算期望不符: {field:?}"
            );
            // (b) 独立复算：只遍历 Tree.nodes / NodeProps。
            let mut reference_sum = 0i64;
            let mut reference_count = 0usize;
            for node in reference_selected(&tree, &all) {
                if let Some(value) = reference_number(node, field) {
                    reference_sum += value;
                    reference_count += 1;
                }
            }
            assert_eq!(
                (got.sum, got.count),
                (reference_sum, reference_count),
                "独立复算不符: {field:?}"
            );
        }

        // (c) 选择器组合：kind / id_prefix / heading_level / AND。
        let exercise = Selector {
            kind: Some("Exercise".to_string()),
            ..Selector::default()
        };
        assert_eq!(
            sum_by(&tree, &exercise, NumberField::FontSize),
            stat(24_000, 2)
        );
        assert_eq!(
            sum_by(&tree, &exercise, NumberField::SpaceBefore),
            stat(4_000, 1),
            "缺字段的节点不计入 count"
        );
        assert_eq!(
            sum_by(&tree, &exercise, NumberField::HeadingLevel),
            stat(0, 0),
            "全部缺字段 → sum 0 / count 0"
        );
        let heading_prefix = Selector {
            id_prefix: Some("h-".to_string()),
            ..Selector::default()
        };
        assert_eq!(
            sum_by(&tree, &heading_prefix, NumberField::FontSize),
            stat(60_000, 3)
        );
        let level2 = Selector {
            heading_level: Some(2),
            ..Selector::default()
        };
        assert_eq!(
            sum_by(&tree, &level2, NumberField::FontSize),
            stat(36_000, 2)
        );
        assert_eq!(
            sum_by(&tree, &level2, NumberField::SpaceAfter),
            stat(6_000, 2)
        );
        let and_selector = Selector {
            kind: Some("Heading".to_string()),
            id_prefix: Some("h-001".to_string()),
            ..Selector::default()
        };
        assert_eq!(
            sum_by(&tree, &and_selector, NumberField::FontSize),
            stat(18_000, 1)
        );
        // (d) 结果规模 O(1)：两个字段（i64 + usize = 16 字节），与文档节点数无关。
        assert_eq!(
            std::mem::size_of::<SumResult>(),
            16,
            "sum_by 的结果必须是固定大小（两个整数）"
        );
    }

    // ── 3. group_by 内容等式 ──────────────────────────────────────────────

    #[test]
    fn test_compute_group_by_matches_reference() {
        let tree = sample_tree();
        let all = Selector::default();

        // (a) 按 kind 分组 × FontSize：手算表。
        let by_kind = group_by(&tree, &all, GroupKey::Kind, NumberField::FontSize);
        let expected_kind: BTreeMap<String, GroupStat> = [
            ("Container".to_string(), stat(0, 0)),
            ("Document".to_string(), stat(0, 0)),
            ("Exercise".to_string(), stat(24_000, 2)),
            ("Heading".to_string(), stat(60_000, 3)),
            ("Paragraph".to_string(), stat(21_000, 2)),
        ]
        .into_iter()
        .collect();
        assert_eq!(by_kind, expected_kind, "按 kind 分组的手算表不符");
        assert_eq!(
            by_kind.keys().cloned().collect::<Vec<_>>(),
            vec!["Container", "Document", "Exercise", "Heading", "Paragraph"],
            "BTreeMap 必须给出确定性的字典序"
        );

        // (b) 按 heading_level 分组 × LineHeight：没有 heading_level 的记 "0"。
        let by_level = group_by(&tree, &all, GroupKey::HeadingLevel, NumberField::LineHeight);
        let expected_level: BTreeMap<String, GroupStat> = [
            ("0".to_string(), stat(5_100, 4)),
            ("1".to_string(), stat(1_500, 1)),
            ("2".to_string(), stat(2_800, 2)),
        ]
        .into_iter()
        .collect();
        assert_eq!(
            by_level, expected_level,
            "按 heading_level 分组的手算表不符"
        );

        // (c) 独立复算：只遍历 Tree.nodes / NodeProps。
        let mut reference: BTreeMap<String, (i64, usize)> = BTreeMap::new();
        for node in reference_selected(&tree, &all) {
            let slot = reference.entry(node.kind.clone()).or_insert((0, 0));
            if let Some(value) = reference_number(node, NumberField::FontSize) {
                slot.0 += value;
                slot.1 += 1;
            }
        }
        let reference: BTreeMap<String, GroupStat> = reference
            .into_iter()
            .map(|(key, (sum, count))| (key, stat(sum, count)))
            .collect();
        assert_eq!(by_kind, reference, "group_by 独立复算不符");

        // (d) 选择器约束分组：只选 Exercise 时只有一组。
        let exercise = Selector {
            kind: Some("Exercise".to_string()),
            ..Selector::default()
        };
        let by_kind_exercise = group_by(&tree, &exercise, GroupKey::Kind, NumberField::SpaceAfter);
        assert_eq!(
            by_kind_exercise,
            [("Exercise".to_string(), stat(4_000, 2))]
                .into_iter()
                .collect::<BTreeMap<_, _>>()
        );
        // 结果条数 ≤ kind 种数，与节点数无关。
        assert!(
            by_kind.len() <= 5,
            "分组数受 kind 种数约束: {}",
            by_kind.len()
        );
    }

    // ── 4. sort_by 内容等式 + 确定性 ───────────────────────────────────────

    #[test]
    fn test_compute_sort_is_stable_and_deterministic() {
        let tree = sample_tree();
        let all = Selector::default();

        // (a) 升序手算：按 FontSize；同值按 id 字典序；缺值排最后。
        let asc = sort_by(&tree, &all, NumberField::FontSize, SortOrder::Asc);
        assert_eq!(
            asc,
            vec![
                "par-0006", "par-0008", // 10_500 并列 → id 升序
                "ex-0004", "ex-0005", // 12_000 并列
                "h-0003", "h-0010", // 18_000 并列
                "h-0002", // 24_000
                // 缺 FontSize 的排在最后，彼此按 id 字典序
                "ct-0009", "doc-0001", "par-0007",
            ]
        );
        // (b) 降序：数值反向，但缺值仍排最后、同值仍按 id 升序。
        let desc = sort_by(&tree, &all, NumberField::FontSize, SortOrder::Desc);
        assert_eq!(
            desc,
            vec![
                "h-0002", "h-0003", "h-0010", "ex-0004", "ex-0005", "par-0006", "par-0008",
                "ct-0009", "doc-0001", "par-0007",
            ]
        );
        // (c) 确定性：同一输入两次调用逐值相同。
        assert_eq!(
            sort_by(&tree, &all, NumberField::FontSize, SortOrder::Asc),
            asc
        );

        // (d) 缺值排最后对选择器同样成立：Exercise 里 ex-0005 有值、ex-0004 缺值。
        let exercise = Selector {
            kind: Some("Exercise".to_string()),
            ..Selector::default()
        };
        assert_eq!(
            sort_by(&tree, &exercise, NumberField::SpaceBefore, SortOrder::Asc),
            vec!["ex-0005", "ex-0004"]
        );

        // (e) 同值时按 id 而不是文档顺序：文档顺序是 b-0002 在前，结果必须是 a-0001 在前。
        let tie = Tree {
            format_version: 4,
            nodes: vec![
                node("b-0002", "Paragraph", None, "后", NodeProps::default()),
                node("a-0001", "Paragraph", None, "前", NodeProps::default()),
            ],
        };
        assert_eq!(
            sort_by(&tie, &all, NumberField::FontSize, SortOrder::Asc),
            vec!["a-0001", "b-0002"],
            "同值 tie-break 必须按 id 字典序（全序 → 确定性）"
        );

        // (f) 结果规模 = 命中数（只返回 id，不返回节点）。
        assert_eq!(asc.len(), reference_selected(&tree, &all).len());
    }

    // ── 5. dedup_texts 内容等式 ───────────────────────────────────────────

    #[test]
    fn test_compute_dedup_matches_reference() {
        let tree = sample_tree();
        let all = Selector::default();

        // (a) 手算：8 条非空文本 → 5 个不同文本；空文本（Document/Container）不参与。
        let deduped = dedup_texts(&tree, &all);
        let expected = vec![
            ("第一章".to_string(), 1),
            ("第一节".to_string(), 1),
            ("第二章".to_string(), 1),
            ("题干一".to_string(), 3),
            ("题干二".to_string(), 2),
        ];
        assert_eq!(deduped, expected, "去重手算表不符（含 A→空文本必须被跳过）");

        // (b) 独立复算：只遍历 Tree.nodes / Node.text。
        let mut reference: BTreeMap<String, usize> = BTreeMap::new();
        for node in reference_selected(&tree, &all) {
            if node.text.is_empty() {
                continue;
            }
            *reference.entry(node.text.clone()).or_insert(0) += 1;
        }
        let reference: Vec<(String, usize)> = reference.into_iter().collect();
        assert_eq!(deduped, reference, "去重独立复算不符");

        // (c) 选择器约束输出条数：Exercise 只有 2 条不同文本。
        let exercise = Selector {
            kind: Some("Exercise".to_string()),
            ..Selector::default()
        };
        assert_eq!(
            dedup_texts(&tree, &exercise),
            vec![("题干一".to_string(), 1), ("题干二".to_string(), 1)]
        );
        let paragraphs = Selector {
            id_prefix: Some("par-".to_string()),
            ..Selector::default()
        };
        assert_eq!(
            dedup_texts(&tree, &paragraphs),
            vec![("题干一".to_string(), 2), ("题干二".to_string(), 1)]
        );
        assert!(
            deduped.len() <= 5,
            "去重结果条数受不同文本数约束: {}",
            deduped.len()
        );
    }

    // ── 6. 数组运算内容等式 ───────────────────────────────────────────────

    #[test]
    fn test_compute_array_ops_match_reference() {
        // (a) 手算表：正负混合、含 0、含空数组、含单元素。
        let values = [3i64, -1, 4, 0, -5];
        assert_eq!(sum(&values), 1);
        assert_eq!(min(&values), Some(-5));
        assert_eq!(max(&values), Some(4));
        assert_eq!(mean_floor(&values), Some(0), "1/5 地板除 = 0");
        assert_eq!(prefix_sums(&values), vec![3, 2, 6, 6, 1]);

        let negatives = [-3i64, -2];
        assert_eq!(sum(&negatives), -5);
        // floor(-5 / 2) = -3；截断除法会得 -2 —— 这里钉住"地板"而不是"截断"。
        assert_eq!(mean_floor(&negatives), Some(-3));
        assert_eq!(mean_floor(&[-7]), Some(-7));

        let empty: [i64; 0] = [];
        assert_eq!(sum(&empty), 0);
        assert_eq!(min(&empty), None);
        assert_eq!(max(&empty), None);
        assert_eq!(mean_floor(&empty), None);
        assert_eq!(prefix_sums(&empty), Vec::<i64>::new());

        // (b) 独立复算：i128 参考，对若干输入逐值比对。
        let cases: &[&[i64]] = &[&values, &negatives, &[0], &[i64::MAX, 1], &[-1, -1, -1]];
        for case in cases {
            let mut reference_sum: i128 = 0;
            let mut reference_prefix: Vec<i64> = Vec::new();
            for &value in case.iter() {
                reference_sum += i128::from(value);
                reference_prefix
                    .push(reference_sum.clamp(i64::MIN as i128, i64::MAX as i128) as i64);
            }
            let expect_sum = reference_sum.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
            assert_eq!(sum(case), expect_sum, "sum 独立复算不符: {case:?}");
            assert_eq!(
                prefix_sums(case),
                reference_prefix,
                "prefix_sums 独立复算不符: {case:?}"
            );
            if !case.is_empty() {
                let expect_mean = (reference_sum / (case.len() as i128)) as i64;
                // 参考用的仍是截断除法，因此只对非负和输入比较均值。
                if reference_sum >= 0 {
                    assert_eq!(mean_floor(case), Some(expect_mean), "mean_floor: {case:?}");
                }
            }
        }

        // (c) 溢出语义：饱和到 i64 边界，不 panic、不 wrap。
        assert_eq!(sum(&[i64::MAX, i64::MAX]), i64::MAX);
        assert_eq!(sum(&[i64::MIN, i64::MIN]), i64::MIN);
        assert_eq!(
            prefix_sums(&[i64::MAX, 1]),
            vec![i64::MAX, i64::MAX],
            "前缀和每个元素饱和"
        );
        assert_eq!(mean_floor(&[i64::MAX, i64::MAX]), Some(i64::MAX));
    }

    // ── 7. 矩阵运算内容等式 ───────────────────────────────────────────────

    #[test]
    fn test_compute_matrix_ops_match_reference() {
        // 2×3 乘 3×2：手算 [[58,64],[139,154]]。
        let a = vec![vec![1i64, 2, 3], vec![4, 5, 6]];
        let b = vec![vec![7i64, 8], vec![9, 10], vec![11, 12]];
        assert_eq!(
            mat_mul(&a, &b),
            Some(vec![vec![58, 64], vec![139, 154]]),
            "2×3 · 3×2 手算结果"
        );
        // 3×2 乘 2×3 → 3×3。
        assert_eq!(
            mat_mul(&b, &a),
            Some(vec![vec![39, 54, 69], vec![49, 68, 87], vec![59, 82, 105],])
        );
        // 转置：2×3 → 3×2。
        assert_eq!(
            transpose(&a),
            Some(vec![vec![1, 4], vec![2, 5], vec![3, 6]])
        );
        assert_eq!(transpose(&b), Some(vec![vec![7, 9, 11], vec![8, 10, 12]]));
        // 单位矩阵。
        let identity = vec![vec![1i64, 0], vec![0, 1]];
        assert_eq!(mat_mul(&identity, &a), Some(a.clone()));
        assert_eq!(transpose(&identity), Some(identity.clone()));

        // 维度不符 → None（不 panic）。
        assert_eq!(mat_mul(&a, &a), None, "2×3 · 2×3 必须拒绝");
        assert_eq!(mat_mul(&[vec![1i64, 2]], &[vec![1i64, 2]]), None);
        assert_eq!(mat_mul(&a, &[]), None, "2×3 · 0×0 必须拒绝");
        // 非矩形输入 → None（不猜、不广播）。
        assert_eq!(
            mat_mul(&[vec![1i64, 2], vec![3]], &[vec![1i64], vec![2]]),
            None
        );
        assert_eq!(transpose(&[vec![1i64, 2], vec![3]]), None);

        // 空矩阵边界（与 transpose/mat_mul 的文档口径一致）。
        assert_eq!(mat_mul(&[], &[]), Some(Vec::new()));
        assert_eq!(mat_mul(&[vec![]], &[]), Some(vec![Vec::<i64>::new()]));
        assert_eq!(mat_mul(&[], &[vec![]]), None);
        assert_eq!(transpose(&[]), Some(Vec::new()));
        assert_eq!(transpose(&[vec![], vec![]]), Some(Vec::new()));

        // 溢出饱和：i64::MAX × 2 饱和到 i64::MAX，i64::MIN × -1 饱和到 i64::MAX。
        assert_eq!(
            mat_mul(&[vec![i64::MAX]], &[vec![2]]),
            Some(vec![vec![i64::MAX]])
        );
        assert_eq!(
            mat_mul(&[vec![i64::MIN]], &[vec![-1]]),
            Some(vec![vec![i64::MAX]])
        );

        // 独立复算：i128 参考实现（只对合法形状比较）。
        let reference = |x: &[Vec<i64>], y: &[Vec<i64>]| -> Vec<Vec<i64>> {
            let m = x.len();
            let k = x[0].len();
            let n = y[0].len();
            (0..m)
                .map(|i| {
                    (0..n)
                        .map(|j| {
                            let acc: i128 = (0..k)
                                .map(|t| i128::from(x[i][t]) * i128::from(y[t][j]))
                                .sum();
                            acc.clamp(i64::MIN as i128, i64::MAX as i128) as i64
                        })
                        .collect()
                })
                .collect()
        };
        assert_eq!(
            mat_mul(&a, &b),
            Some(reference(&a, &b)),
            "mat_mul 独立复算不符"
        );
        assert_eq!(mat_mul(&b, &a), Some(reference(&b, &a)));
    }

    // ── 8. 契约：插件只拿结果，不拿文档 ─────────────────────────────────────

    /// `matia.compute` 的六类输出加起来**没有** `Node`/`NodeView` 快照、没有整篇文档 JSON。
    /// 宿主计数器在每类 API 跑完后都必须是 0；且输出规模不随文档节点数增长。
    #[test]
    fn test_compute_never_copies_document_into_plugin() {
        let small = sample_tree();
        let all = Selector::default();
        let host = Compute::new(&small);
        let small_ids = host.select(&all);
        let small_sum = host.sum_by(&all, NumberField::FontSize);
        let small_groups = host.group_by(&all, GroupKey::Kind, NumberField::FontSize);
        let small_sorted = host.sort_by(&all, NumberField::FontSize, SortOrder::Asc);
        let small_dedup = host.dedup_texts(&all);

        // (a) 计数器本身可用（先证明它不是"永远 0 的假计数器"）。
        let mut movable = TransferStats::default();
        movable.add(7);
        assert_eq!(movable.copied_nodes, 7, "宿主计数器必须能记账");

        // (b) compute 全部 API 跑完后，跨进 Python 的节点数 = 0。
        assert_eq!(
            host.transfer_stats(),
            TransferStats::default(),
            "compute 会话不得累计任何节点搬运"
        );
        assert_eq!(
            host.transfer_stats().copied_nodes,
            0,
            "跨进 Python 的节点数必须 = 0"
        );
        assert_eq!(
            small_sorted.len(),
            small_ids.len(),
            "排序输出只有 id（O(命中数)）"
        );
        assert_eq!(
            (small_sum.sum, small_sum.count),
            (105_000, 7),
            "会话形态的 sum_by 与自由函数同一实现"
        );
        assert!(small_groups.len() <= 5, "分组数受 kind 种数约束");
        assert!(small_dedup.len() <= 5, "去重结果受不同文本数约束");

        // (c) 大树：聚合/去重/窄选择器的输出规模与节点数 n 无关。
        let big = big_tree(2_000);
        let big_host = Compute::new(&big);
        let big_selector = Selector {
            id_prefix: Some("n-".to_string()),
            ..Selector::default()
        };
        let big_sum = big_host.sum_by(&big_selector, NumberField::FontSize);
        let big_groups = big_host.group_by(&big_selector, GroupKey::Kind, NumberField::FontSize);
        let big_dedup = big_host.dedup_texts(&big_selector);
        let narrow = Selector {
            id_prefix: Some("doc-".to_string()),
            ..Selector::default()
        };
        let narrow_ids = big_host.select(&narrow);
        assert_eq!(
            big_host.transfer_stats().copied_nodes,
            0,
            "大树同样不得搬运节点"
        );
        assert_eq!(
            big_sum.count, 2_000,
            "sum_by 只回两个整数，count 是正确合计"
        );
        assert_eq!(
            std::mem::size_of_val(&big_sum),
            std::mem::size_of::<SumResult>(),
            "结果大小与文档规模无关"
        );
        assert_eq!(big_groups.len(), 4, "2000 节点只有 4 种 kind 分组");
        assert_eq!(big_dedup.len(), 5, "2000 节点只有 5 条不同文本");
        assert_eq!(narrow_ids.len(), 1, "窄选择器的输出与 n 无关（O(1)）");

        // (d) 源码静态扫描（与 plugin_api 的 H4 静态断言同一思路）：
        //     公开签名不返回节点类型/引用，源码里没有浮点、没有文档模型写入口。
        let sources: &[(&str, &str)] = &[
            ("mod.rs", include_str!("../src/compute/mod.rs")),
            ("select.rs", include_str!("../src/compute/select.rs")),
            ("aggregate.rs", include_str!("../src/compute/aggregate.rs")),
            ("sort.rs", include_str!("../src/compute/sort.rs")),
            ("dedup.rs", include_str!("../src/compute/dedup.rs")),
            ("array.rs", include_str!("../src/compute/array.rs")),
            ("matrix.rs", include_str!("../src/compute/matrix.rs")),
        ];
        let mut scanned_pub_fns = 0usize;
        for (name, source) in sources {
            assert!(!source.is_empty(), "{name}: include_str! 不得为空");
            assert!(
                !source.contains("matia_plugin"),
                "{name}: compute 不得依赖插件运行时"
            );
            assert!(
                !source.contains("pub tree") && !source.contains("pub stats"),
                "{name}: 会话字段必须私有"
            );
            for line in source.lines() {
                // 去掉行注释后再断言，避免文档里的反例（如"不出现 f32/f64"）误伤。
                let code = line.split("//").next().unwrap_or("").trim();
                if code.is_empty() {
                    continue;
                }
                assert!(
                    !code.contains("f32") && !code.contains("f64"),
                    "{name}: compute 禁浮点（ADR-0002 精神）: {line}"
                );
                assert!(
                    !code.contains("NodeView")
                        && !code.contains("Vec<Node")
                        && !code.contains("-> Node")
                        && !code.contains("-> Tree")
                        && !code.contains("-> &"),
                    "{name}: 公开面只返回结果，不得返回节点/文档引用: {line}"
                );
                assert!(
                    !code.contains(".unwrap()")
                        && !code.contains(".expect(")
                        && !code.contains("panic!")
                        && !code.contains("println!"),
                    "{name}: compute 是核心非测试代码（H1）: {line}"
                );
                if code.contains("&Tree") {
                    assert!(
                        code.contains("tree: &Tree") || code.contains("tree: &'a Tree"),
                        "{name}: &Tree 只能作为宿主侧入参: {line}"
                    );
                }
                if code.starts_with("pub fn ") {
                    scanned_pub_fns += 1;
                }
            }
        }
        assert!(
            scanned_pub_fns >= 8,
            "静态扫描必须命中足够多的公开函数（否则模式失效、测试变瞎）: {scanned_pub_fns}"
        );
    }

    /// 大树：`n` 个编号节点（kind/文本循环），根是 `doc-0001`。
    fn big_tree(n: usize) -> Tree {
        let kinds = ["Exercise", "Paragraph", "Heading", "Text"];
        let texts = ["甲", "乙", "丙", "丁", "戊"];
        let mut nodes = Vec::with_capacity(n + 1);
        nodes.push(node("doc-0001", "Document", None, "", NodeProps::default()));
        for i in 0..n {
            let id = format!("n-{:04}", i + 2);
            let props = NodeProps {
                font_size: Some(Length::from_milli(10_000 + (i as i32 % 7) * 500)),
                line_height: Some(1200 + (i as u16 % 5) * 100),
                ..NodeProps::default()
            };
            nodes.push(node(
                &id,
                kinds[i % kinds.len()],
                Some(0),
                texts[i % texts.len()],
                props,
            ));
        }
        Tree {
            format_version: 4,
            nodes,
        }
    }
}
