# compute 必须验证清单（T-068 `matia.compute`：Tier B 数据加工的宿主侧替代物）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 本文件对应 `docs/dev/work-split.md` 的 T-068 行；上位依据 ADR-0021 §2.3 / §6.1-1、
> `docs/dev/plugin-spec.md` §3.15.1（Tier B 禁止把整篇文档搬进 Python）与 §3.15.5。

## 聚合与选择（T-068，`32ec241`）
- [ ] `sum_by` 的 sum/count 与独立从 `NodeProps` 迭代手算逐值相等（6 个字段各一组）（test_compute_sum_by_matches_reference）
- [ ] `group_by` 的分组键集合与每组统计逐值等于独立复算；BTreeMap 顺序确定（test_compute_group_by_matches_reference）
- [ ] `sort_by` 稳定且确定：同值按 id 字典序 tie-break；升/降序手算序列逐项相等（test_compute_sort_is_stable_and_deterministic）
- [ ] `dedup_texts` 按文本分组计数，结果与独立复算相等（空文本跳过）（test_compute_dedup_matches_reference）
- [ ] 数组运算（sum/min/max/mean_floor/prefix_sums）与 i128 独立复算相等；溢出饱和不 panic（test_compute_array_ops_match_reference）
- [ ] 矩阵 `mat_mul`/`transpose` 与手算相等；维度不符/ragged → `None` 不 panic（test_compute_matrix_ops_match_reference）

## 边界（T-068）
- [ ] compute 全 API 只读：调用前后 `Tree` 逐字段相等、`to_canonical()` 逐字节相同（test_compute_selector_read_only）
- [ ] **插件只拿结果**：`copied_nodes == 0`；输出规模与节点数无关（sum 为 O(1)、dedup/分组为 O(组数)）；公开面不返回节点/文档引用（test_compute_never_copies_document_into_plugin）
