# raster 必须验证清单（GUI 光栅器消费 PageItem::Rule，R-29①）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 入库提交 `af56632`（经 `66ef2ea` 进 main）；对应 R-29①。几何口径与 PDF/SVG/HTML 的 Rule 渲染同源
> （`page_point` + 线宽/2 居中）。

- [ ] Rule 在整页光栅化里可见且位置精确：已知 Rule 的墨行范围、左右缘、行外无墨、移除后像素回基线（test_raster_rule_is_drawn）
- [ ] raster 的 Rule 几何与导出手算同口径（墨行数 = round(thickness×scale)，中心 = page_point(top)+thickness/2，误差 ≤0.5px）（test_raster_rule_matches_export_geometry）
- [ ] 局部矩形光栅化与整页结果逐字节相同（含文字+多条 Rule，4 种矩形；多出的墨恰为 Rule 墨量）（test_raster_partial_equals_full_with_rules）
- [ ] items 为空的样张像素零变化：ink 各档/灰度总和/FNV-1a64 指纹逐页等于基线（T-072 后重采一次，判据未放宽）（test_raster_without_items_unchanged）
