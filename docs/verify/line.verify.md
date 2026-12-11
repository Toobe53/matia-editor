# line 必须验证清单

- [ ] 行首禁则字符集全覆盖(test_line_kinsoku_head_all_chars)
- [ ] 行尾禁则字符集全覆盖（test_line_kinsoku_tail_all_chars）
- [ ] 同一段落两次断行结果相同（test_line_deterministic）
- [ ] 行宽不超过可用宽度（test_line_width_tolerance）
- [ ] 连续标点总宽 ≤ 1em（test_punct_compress_consecutive）
- [ ] 中西文之间 0.25em 间距（test_cjk_latin_spacing）
