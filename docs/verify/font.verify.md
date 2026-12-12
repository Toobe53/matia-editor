# font 必须验证清单

- [ ] run 切分覆盖全文且脚本正确（test_run_split_mixed）
- [ ] shaping 对同一输入结果确定（test_shape_deterministic）
- [ ] 缺字必须报错而非静默替换（test_font_missing_is_error）
- [ ] 字体子集覆盖全部已用字符（test_font_subset_covers_used_glyphs）
- [ ] 行度量取自 hhea 并量化到 1/1000pt（test_outline_vertical_metrics_follow_hhea）
