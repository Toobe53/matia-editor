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

- [ ] **自动编号按章连续、格式固定**：每章范围内 `Figure` / `Table` / `MathBlock` 的序为 1..n，无跳号无重号；打印文本 == `图 {章标号}-{序}` / `表 {章标号}-{序}` / `（{章标号}-{序}）`，其中**章标号**取该章 `Heading(level=1)` 在全文的编号标签（正文章为 1、2、3…；附录为 A、B…，按 `Heading` 的 `props.numbering` 或附录节属性解析），逐字比对。b1 基准（含附录 A/B）逐条比对，0 处差异。负控制：删一章后重排，其后各章编号必须整体前移，若不变即判失败（test_numbering_is_contiguous_per_chapter）
- [ ] **0 悬空引用，且引用数不许为 0**：每个引用节点的目标 id（`props.target`，或 `ref-` 前缀指向的 id）必须存在于同一文档的节点 id 集合；悬空数 == 0。同时断言引用节点数 == 语料里实际引用数（b1 = 261，允许 0 处偏差）——**引用数为 0 的文档"0 悬空"是假绿**，必须判失败。畸形/越界 id（`ref-9999`、`ref-abc`）计入悬空（沿用 `citation_ids_from_node_ids` 的解析口径）（test_crossref_has_no_dangling_targets）
- [ ] **改序后引用与编号同步**：把第 k 章整体移到第 1 章之前重排，逐引用比对文本 == 其目标的新编号（0 处不匹配），悬空数仍为 0；同时断言"至少 N 条引用的文本发生了变化"（N == 被移动章内的引用数），一条都没变说明引用是硬编码字符串而非解析目标，必须判失败。负控制：只移动章而不重排的旧产物上，本条必须红（test_crossref_text_tracks_renumbering）
