# render 必须验证清单

- [ ] PDF 必须写文本层（可检索/可复制）（test_render_pdf_text_searchable）
- [ ] 有标题时必须生成书签（test_render_bookmarks_plan）
- [ ] 导出必须嵌入字体，否则拒绝（test_render_font_embed_required）
- [ ] 启用裁切框时必须有 3mm 出血（test_render_bleed_box）
- [ ] 注册表含三种内置导出器（test_registry_has_three_builtin_exporters）
- [ ] 能力缺口在导出前报错而非导出后（test_capability_gap_is_reported_before_export）
- [ ] 导出格式 ID 往返一致（test_exporter_id_roundtrip）
- [ ] 轮廓坐标是 1/1000pt 定点、SVG 保留三位小数（test_outline_coordinates_are_fixed_point）
- [ ] 浮点入定点通道可逆且不因 NaN/Inf 崩溃（test_outline_quantization_roundtrip）
- [ ] "回"字轮廓含内圈子路径（填充不糊）（test_outline_glyph_counter_not_filled）
- [ ] 两版块 id 与字形序列完全一致（test_e2e_dual_layout_identical_glyph_sequence）
- [ ] PDF 页数等于排版页数（test_e2e_pdf_page_count_matches_layout）
