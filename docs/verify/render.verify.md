# render 必须验证清单

- [ ] PDF 必须写文本层（可检索/可复制）（test_render_pdf_text_searchable）
- [ ] 有标题时必须生成书签（test_render_bookmarks_plan）
- [ ] 导出必须嵌入字体，否则拒绝（test_render_font_embed_required）
- [ ] 启用裁切框时必须有 3mm 出血（test_render_bleed_box）
- [ ] 注册表含三种内置导出器（test_registry_has_three_builtin_exporters）
- [ ] 能力缺口在导出前报错而非导出后（test_capability_gap_is_reported_before_export）
- [ ] 导出格式 ID 往返一致（test_exporter_id_roundtrip）
