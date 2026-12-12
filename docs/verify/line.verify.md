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
## 统一 tokenizer（STD-T07）
- [ ] 每个 token 恰好一个 Box、空白不入 token、禁则惩罚点落位（test_line_tokenize_items_boxes_match_tokens_and_kinsoku）
## 两端对齐（STD-T04）
- [ ] 非末行末字右边缘精确等于版心宽（test_layout_justify_fills_measure）
- [ ] 行首/行尾禁则字符不出现在行首/行尾（test_layout_kinsoku_no_leading_punct）
## 行高与基线网格（STD-T05/T06）
- [ ] 行距不小于字形墨迹高（test_layout_line_height_not_less_than_ink）
- [ ] 首基线含行距上半份（test_layout_first_baseline_includes_leading）
## 属性测试（proptest，每条 256 cases）
- [ ] 断行覆盖全文、不重叠、不产空行（test_prop_line_covers_text_exactly）
- [ ] 行首永不出现禁则字符（除段首行）（test_prop_line_head_forbidden_never_starts_line）
- [ ] 行尾永不出现禁则字符（除段末行）（test_prop_line_tail_forbidden_never_ends_line）
- [ ] 非末行行宽误差 ≤ 0.5%（within_ratio，5‰）（test_prop_line_width_within_half_percent）
- [ ] 行宽契约的唯一例外是没有可伸量的行（test_prop_line_width_exception_is_exactly_unstretchable）
- [ ] 同一段落两次断行逐字段相同（test_prop_line_break_is_deterministic）
## 空白与禁则（TD「空白之后的行首禁则不拦」）
- [ ] 空白不得把行首禁则字符顶到行首（字面复现句 8–20em + A4 确定性扫描）（test_kinsoku_whitespace_never_starts_line）
- [ ] 不含空白的文本断行逐行签名与修复前相同（对照，防修复过度）（test_control_whitespace_free_layout_unchanged）
- [ ] 边界：纯空白 / 段首空白 / 段尾空白 / 行尾禁则+空白（test_kinsoku_whitespace_edge_cases）

## 标点挤压与空格宽度（T-044 / T-047，`fb27162`）
- [ ] 真实断行里连续闭合标点串总宽 ≤ 1 em（14em 窄版心，公开 API 复算；字形序列不变）（test_line_punct_compress_in_paragraph）
- [ ] U+3000 全角空格贡献恰好 1 em（内容等式：行宽差 == em；字形不变）（test_line_fullwidth_space_is_one_em）
- [ ] U+0020 半角空格贡献 1/4 em（test_line_halfwidth_space_is_quarter_em）
- [ ] U+2009 thin space 贡献 1/5 em（test_line_thin_space_is_one_fifth_em）
- [ ] TAB 与半角空格同宽、同断行、同落点（E-7 同宽度等价）（test_line_tab_matches_halfwidth_space）
- [ ] NBSP 保留宽度但永不作为断点（test_line_nbsp_is_kept_but_never_breaks）
