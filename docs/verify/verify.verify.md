# verify（合规规则）必须验证清单

- [ ] 章标题字号不符时报 error（test_verify_rule_heading_style）
- [ ] 参考文献顺序错误时报 error（test_verify_rule_ref_order）

> **判据依赖参数（TD-13）**：`rule_heading_style` 的两个输入（实际/期望字号）在语义树里不存在（字号属排版层 `PageSetup.heading_size`），需由 `matia verify --check rules --heading-size N --template-heading-size M` 提供；缺任一个即「跳过并说明」，**不假装通过**。模板规格未定，故该条目前只验函数语义，不验端到端判定。

- [ ] 引用编号按首次出现去重保序，倒序序列报 error（test_verify_citation_ids_keep_first_occurrence_order）
- [ ] 引用顺序递增通过，且无 `ref-` 节点时不误报（test_verify_citation_ids_ascending_passes）
- [ ] 错误码编号稳定且唯一（test_error_codes_are_stable_and_unique）
- [ ] 错误展示含编号与类别（test_error_display_contains_code）
- [ ] 错误分类分组正确（test_error_category_keys）
- [ ] 性能预算阈值与 PRD §23.1 一致（test_budget_limits_match_prd）
- [ ] 预算边界判定（test_budget_verdict_boundary）
## 性能实测（开发文档 §29：预算必须有测点）
- [ ] `matia bench` 实测不超 page-layout 与 b1-100p-total 预算（run: matia bench --font <otf>）
## 撤销栈（TD-09）
- [ ] 单步 patch 与文档规模无关且 < 1MB（test_undo_memory_is_bounded_per_patch）
- [ ] 撤销/重做逐节点精确还原（test_undo_patch_roundtrip_is_exact）
- [ ] 栈占用不超 64MiB 预算且不清空（test_undo_stack_budget_evicts_oldest）
- [ ] 连续击键合并为一步（test_undo_merges_consecutive_keystrokes）
- [ ] 超窗口/跨节点不合并（test_undo_does_not_merge_across_window_or_nodes）
- [ ] i18n 覆盖 230 命令标题 + 13 错误码 × 5 语言（test_i18n_covers_all_command_title_keys）
