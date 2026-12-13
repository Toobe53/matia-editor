# page 必须验证清单

- [ ] **跨页块不留空片段 / 孤行 / 寡行**：首片段与末片段各不少于 2 行（test_fragments_have_no_widow_or_orphan）
- [ ] 寡行阈值 0/1/2 三档行为正确（test_widow_levels）
- [ ] 孤行阈值 0/1/2 三档行为正确（test_orphan_levels）
- [ ] 跨页表格断点前后各 ≥ 2 行（test_table_span_min_rows）
- [ ] 同一文档两次分页页数相同（test_paginate_deterministic）
- [ ] 单页浮动体面积不超过 70%（test_float_area_limit）
- [ ] 多栏平衡后各栏高度差 ≤ 1 行（test_multicolumn_balance）
## 基线网格（STD-T06）
- [ ] 网格 snap_up/baseline/lines_for 行为正确（test_grid_snap_up_and_lines_for）
- [ ] 页内所有基线落在 origin+k·pitch 上，标题占整数个网格行（test_layout_baselines_on_grid）
## 属性测试（proptest，每条 256 cases）
- [ ] 分页是块下标的排列（不丢块、不重排）（test_prop_paginate_is_a_partition）
- [ ] 分页结果里没有空页（test_prop_paginate_has_no_empty_page）
- [ ] 除单块高于整页这一物理例外外，页内块高之和不溢出（test_prop_paginate_never_overflows）

## 分页回滚事务化（T-009，`99500e7`）
- [ ] **病态输入结构化终止**：3 行块 / 2 行容量在 thread+5s 看门狗内返回；既有 P0 契约保持 `MT-2002` 逐字文案；回滚次数有界（规格原句「pages.len()==2 且无 1 行片段」数学不可兼得，已备案为偏离）（test_three_line_block_over_two_page_capacity_terminates）
- [ ] 撤回「五项全还」：按页序拼回的字形序列 == 源文本、总行数 == pass 1 行数（test_retreat_rollback_preserves_content）
- [ ] 撤回额度耗尽走硬切：返回 Ok（不整篇失败）、内容守恒（字形逐字等于源文本）、所有片段行数 <2（硬切可机检签名）、<1s（test_retreat_budget_exhaustion_hard_cuts）

## M1 验收（待实现，测试未写）
> **本节条目的测试尚未实现，G5 会报缺失；实现那项功能时同时补测试并删掉本注释。**
> 判据口径（M1-1 目录页码/奇偶页眉 + M1-4 图与题注）：
> - **页码口径**：`TocEntry.page` 与断言里的页号都是**物理页序，1 起**（`LayoutResult.pages` 下标 + 1），含 `start_parity=odd` 插进来的空白页；空白页不印页码但**占页号**。全节 0 处「1 起 / 0 起」混用。
> - **文本来源**：凡涉及"文字是什么"，一律从排版产物取——语义树文本 → `Block` 的 `lines[].glyphs[].ch` 拼串，或 PDF 文本层逆 `ToUnicode`；**不得**只断言计划结构体里数组的长度（`render/registry.rs` 已有先例：旧书签断言只数数组，与真实产物无关）。
> - **数据依赖（当前缺）**：`doc::Node` 只有 `id/kind/parent/unknown/text`，没有 `props`，因此 `Heading.props.level`、`Caption.props.target` 读不到；实现时需补 props 访问器（PRD §5.2 已定义 `Heading(n)`/`TOC`/`Figure`/`FigureCaption`/`FigureList`，**不新增节点类型**，不违反 M2 前冻结）。
> - **负控制**：每条都要有一条"必须不成立"的对照（见各条括注），否则"永远真"的断言会被当成通过。

- [ ] **目录条目 == Heading 节点，且逐条同序同级**：`TOC` 解析出的 `TocEntry` 数 == 语义树 `Heading` 节点数；第 i 条的 `target` == 文档顺序里第 i 个 `Heading` 的 id，`level` == 该 `Heading` 的 `props.level`（1–3）。多一条 / 少一条 / 换序 / 层级错位都算失败；负控制：把某个 `Heading` 降级的文档，目录必须随之少一条二级项（test_toc_entries_match_headings_in_order）
- [ ] **目录页码 == 目标标题所在页，且目录自身占页后仍收敛**：重排到目录条目不再变化（最多 5 轮；第 5 轮仍变化即判失败，防"目录撑页→页码全错"的不动点缺失）；收敛后每条条目的**页码标签**必须 == 目标页页脚上实际印出的页码标签（同一个标签，逐字相等），且该标签所属页 == 该 `Heading` 首个 `Block` 在 `LayoutResult.pages` 里的下标 + 1。判据按**标签**而非整数写，因此前置罗马数字分段（T1 模板）与阿拉伯分段都适用；仅在通篇阿拉伯数字时额外断言标签数值 == 页下标 + 1。负控制：故意把某条条目的页码标签加 1，断言必须红（test_toc_page_matches_heading_page）

## 目录/页码实现判据（T-019，`41fef1e`）
- [ ] 两 pass 不动点：迭代轮数 1..=5（`TOC_MAX_ROUNDS=5`）、`converged`、同一文档排两次结果逐字段相同（test_toc_converges_within_five_rounds）
- [ ] `PageNumber` 行文本 == 所在页实际标签（通篇阿拉伯时 == 页下标+1）（test_page_number_label_matches_page）
- [ ] `facade::layout_tree` 对含 TOC/PageNumber 文档与 `layout::layout` 逐字段相等（非 TOC 文档行为不变）（test_toc_facade_layout_tree_matches_layout）
- [ ] 含 TOC 文档增量缓存：`cache.result() == layout()`、编辑后 `escalated == true`、目录标题随新文本更新（不许缓存陈旧）（test_toc_incremental_cache_escalates_and_matches_full）
- [ ] **奇偶页眉各自取源、互不串页**：从 PDF 文本层按页抽出的页眉行满足——奇数页 == 该页所属章（最近的 `Heading(level=1)` 解析文本），偶数页 == 书名（`manifest.title`，缺省取首个 `Heading(level=1)`）；且偶数页页眉里 0 处出现章名、奇数页页眉 0 处等于书名。书名与章名相同时该子比较标注跳过（不假装通过）。**章首页例外（D-12，2026-12-13 裁决）：章起始页不印页眉**（书籍惯例）；该条测试需相应更新。负控制：节属性清空时页眉必须为空的文档，断言不得出现任何页眉文本（test_header_odd_even_follows_section）
- [ ] **「章起始页」判据（D-12 落地口径）**：某页是章起始页 ⟺ 该页**第一个块**是 `BlockKind::Heading1`（= `Heading` 且 `props.heading_level = 1`）的**首片段**（`fragment == 0`），实现为 `layout::is_chapter_start_page`（规格见 `docs/mta-spec.md` §3.3）。渲染器**不得**另写一遍"这页开头是不是标题"。判据是**按页**判的、不是按文档数标题：5 页两章的语料里只有 1 个章首页（第二章标题接着正文排在同一页中间）。负例：越界页返回 false；只有二级标题的文档任何页都不是章首页。**页眉本身仍未实现**（`layout/`、`render/` 无页眉逻辑，`grep -rn header` 只命中 zlib/CFF 头字段），所以奇偶页眉那条仍挂 `tools/known-missing.txt`（TD-16）（test_chapter_start_page_rule）
- [ ] **图与题注同页且相邻**：每个 `Figure` 在文档顺序里的下一个可排版兄弟必须是其 `FigureCaption`（中间夹任何块即失败）；两者在 `LayoutResult` 里页号相同——通用式 `page(首片段) == page(末片段)` 对 figure/caption 各自成立，且 `page(figure 末片段) == page(caption 首片段)`（跨页拆分时这一条最严）。子图（`FigureGroup` 的 a/b/c）同规则下移一级：每个子图的子题注与其子图同页且相邻，逐对判定（b1 有 28 个 `FigureSub`）。负控制：把题注节点换成普通 `Paragraph` 的文档，本断言必须红（test_figure_caption_same_page_and_adjacent）
- [ ] **图与题注不得在页底分家**：对所有页断言 0 处「figure 末片段在 p 页、caption 首片段在 p+1 页」；构造用例 ① 图高 + 题注高 > 页底剩余高 → figure 与 caption 的首页都必须是下一页（整体下移）；② 剩余高够 → 两者仍同页。两向都断言，只测 ① 会漏"永不下移"的实现（test_figure_not_separated_at_page_bottom）
- [ ] **图目录与正文题注同源**：`FigureList` 条目数 == `Figure` 节点数 == 正文 `FigureCaption` 节点数；第 i 条的题注文本 == 第 i 个 `FigureCaption` 的解析文本、页码 == 该 figure 所在页。负控制：删掉一个 `FigureCaption` 的文档，条目数必须跟着少 1（防"图目录自己数自己"）（test_figure_list_matches_figures_and_pages）
- [ ] **孤寡行规则真参与分页决策**（几何反解 + 实测，非"恰好没触发"）：
  - [ ] 寡行侧：断点在第 1 行后时整块下推，上一页留 0 行（test_orphan_rule_pushes_whole_paragraph）
  - [ ] 对照组：断点在第 2 行后时正常切成 2+3（test_split_at_two_lines_is_allowed_control）
  - [ ] 孤行侧：断点在第 4 行后时回移一行成 3+2（test_widow_rule_pulls_break_back）

## 编号入口零行为（T-071，`cafa3f7`）
- [ ] 无编号对象文档：编号入口结果 == 旧入口逐字段相同（页/行/字形全同；负控制：无编号对象文档不得因入口切换产生任何差异）（test_numbering_does_not_affect_documents_without_numbers）
- [ ] TOC 与标题同源：编号入口下目录条目文本以标题编号开头（`编号+全角空格+标题`），与标题块文本一致（test_numbered_toc_entries_match_heading_numbers）
