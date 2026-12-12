# line 必须验证清单

- [ ] 行首禁则字符集全覆盖(test_line_kinsoku_head_all_chars)
- [ ] 行尾禁则字符集全覆盖（test_line_kinsoku_tail_all_chars）
- [ ] 同一段落两次断行结果相同（test_line_deterministic）
- [ ] 行宽不超过可用宽度（test_line_width_tolerance）
- [ ] 连续标点总宽 ≤ 1em（test_punct_compress_consecutive）
- [ ] 中西文之间 0.25em 间距（test_cjk_latin_spacing）
## Knuth-Plass 断行（ADR-0012）
- [ ] 禁用断点处不得断行（test_kp_forbidden_break_is_respected）
- [ ] 正常两行文应能排到文末（test_kp_simple_two_lines）
- [ ] 单盒超宽时返回空、交由应急处理（test_kp_overfull_returns_empty）
- [ ] 行首永不出现禁则字符（多档行宽）（test_line_kinsoku_not_at_line_start）
- [ ] 最优断行的最大 badness 明显低于贪心（test_line_knuth_plass_beats_greedy）
- [ ] 超长词必须产出结果且覆盖全文（test_line_emergency_break_overlong_word）
- [ ] 页面坐标 = 边距 + 排版坐标（契约）（test_page_point_follows_contract）
- [ ] 演示版 16:9 预设尺寸正确（test_slide_preset_sizes）
- [ ] 演示版一块一屏（test_slide_one_block_per_page）
- [ ] 两版块序列一致（test_dual_layout_block_sequence_identical）
