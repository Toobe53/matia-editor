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
