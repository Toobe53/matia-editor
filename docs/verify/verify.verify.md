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

## M1 验收（待实现，测试未写）
> **本节条目的测试尚未实现，G5 会报缺失；实现那项功能时同时补测试并删掉本注释。**
> 判据口径（M1-5 自动编号 + 交叉引用）：
> - **编号文本**从排版产物拼串（`lines[].glyphs[].ch`）或 PDF 文本层取，逐条比对；**不**读计数器变量本身（计数器自证等于没验）。
> - **基准文档**：`bench/b1-stress-book/book.mta`（261 处引用、0 悬空，见 CHECKLIST）；数量类断言以它为准，不写"约"。
> - **数据依赖（当前缺）**：引用目标 id 存在 `props.target`，`doc::Node` 尚无 `props`；实现时补访问器。`ref-` 语义沿用 `citation_ids_from_node_ids`（id 约定 `前缀-4位序号`，不新造文本语法）。
> - 三条判据的负控制都**必须是"改对的文档变红"**，不是"造一个空文档"——空文档三条都恒真。

- [ ] **自动编号按章连续、格式固定（TD-18 新口径，`docs/dev/numbering-crossref-spec.md`）**：Heading 编号 1 / 1.2 / 1.2.3；图/表按章编号 `图 {章}-{序}` / `表 {章}-{序}`（章 = 最近 Heading level1 的编号，章前对象章号 0）；编号是**派生量**、重排自动重算、不回写 Tree（`to_canonical()` 前后逐字节相同）；打印文本与题注文本内容等式（test_numbering_is_contiguous_per_chapter）
- [ ] **0 悬空引用（TD-18 新寻址：`CrossRef` 的 `node.text` = 目标节点 id，不加 props 通道）**：夹具内所有 `CrossRef` 都能解析为标签文本（Heading→编号、Figure/Table→`图/表 章-序`）；诊断列表为空；负控制：注入不存在目标 → 诊断非空且原文保留（不 panic、不静默改内容）（test_crossref_has_no_dangling_targets）
- [ ] **改序后引用与编号同步（TD-18）**：交换两章节点顺序后重排，标题编号与引用标签同步变化（新标签内容等式）；至少一条引用文本发生变化（防硬编码）；负控制：只移动章不重排的旧产物必须红（test_crossref_text_tracks_renumbering）
