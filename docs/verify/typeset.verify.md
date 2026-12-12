# typeset 必须验证清单（G6 排版熔断线）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**，删条需 ADR。
> 本清单对应 `tools/gate-g6-typeset.sh`（`.github/workflows/ci.yml` 的 `g6` job）。
> 第四条判据（PDF 文本层）在字体子集落地前预期为红，因此该测试是 `#[ignore]`，
> 由 g6 job 显式 `--ignored` 运行；**不得**加 `|| true`。

- [ ] G6 四条判据同时成立：行宽误差 ≤ 0.5%、禁则违规 = 0、行数 ≥ 物理下界、PDF 有 /Font 与 /ToUnicode（test_gate_g6_typeset_invariants）
- [ ] **`Block.top` = 该片段首个留存行的行框顶（页内绝对坐标）**，换页后不归零：
  - [ ] 样张上 top == 首行 baseline − ascent，且 top ≥ 0（test_top_is_row_box_top_of_first_line_on_sample）
  - [ ] 孤寡行回退后，片段顶跟着首个留存行走（test_top_invariants_hold_under_widow_rollback）
  - [ ] 演示版同样成立（test_top_is_page_absolute_in_slide_layout_too）
- [ ] **断点↔行号是显式映射**（不再依赖"行号==断点号"的隐式等号）：
  - [ ] 每个断点恰好产出一行，映射严格递增、首项 0、末项==行数（test_break_to_line_identity_on_production_corpora）
  - [ ] 零高度断点不推进行号（test_break_to_line_zero_height_break）

## 编辑层前置元数据（T-E1 / D-07 方案 A 的 §2.1、§2.2 判据；2026-12-13 落地）
- [ ] **`GlyphBox` 携带块文本的簇字节区间**：每个字形的 `[cluster_start, cluster_end)` 是块文本的合法 UTF-8 边界且非空；块文本在该区间的首字符逐字等于 `GlyphBox.ch`；同一行内簇起点单调不减；块内每个非空白字节都被某个簇覆盖（test_glyphbox_carries_cluster_range）
- [ ] **`Block` 携带该块字号的纵向度量**：`ascent`/`descent` 逐 milli 等于测试独立从字体算出的 hhea 度量；`pitch == max(行距千分比 × 字号, ascent + descent)`；`top == 首行基线 − ascent`；同页块带不重叠；同片段相邻行基线差是页网格步长的正整数倍（test_block_carries_vertical_metrics）

## 块 ↔ 节点 ↔ 字节映射（T-E3 / D-07 方案 A 的 §3.4 判据；2026-12-13 落地）
- [ ] DocMap 重建的块文本与 `paragraphs_indexed` 第 3 项**逐字节**相同；不等即 MT-5001（test_doc_map_rebuild_matches_paragraphs_indexed）
- [ ] 聚合块的分隔符字节不可落光标：`caret_at` 必须吸附到前一段末尾（test_doc_map_caret_never_lands_on_separator）
- [ ] 排版结果里出现的每个 `BlockId` 都能被 DocMap 解析出归属节点与文本（test_doc_map_block_ids_cover_layout）
- [ ] 聚合块中在子节点区间内取 caret → `node_ranges` 只给出该子节点的区间（写回不串节点）（test_doc_map_child_edit_lands_in_child）

## 两 pass 盒通道（T-008，`918a1a2`）
- [ ] **I2 黄金判据**：`Page.items` 为空时 `LayoutResult` 与改前逐字段相同（规范串摘要等式，不是抽样）（test_sample_layout_identical_to_pre_change）
- [ ] 分页结果里没有空页（test_no_blank_pages）
- [ ] 页内块占高 ≤ 版心（唯一例外：单块高于整页）（test_page_occupancy_fits_measure）
- [ ] `build_blocks` 内部转调 `build_flows`：items + grid 逐字段相同（test_build_blocks_forwards_to_build_flows）
- [ ] `stack_blocks` 内部转调 `stack_items`：页逐字段相同、字形数相等、items 全空（test_stack_blocks_forwards_to_stack_items）
