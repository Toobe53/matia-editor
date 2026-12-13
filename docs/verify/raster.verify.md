# raster 必须验证清单（GUI 光栅器消费 PageItem::Rule，R-29①）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 入库提交 `af56632`（经 `66ef2ea` 进 main）；对应 R-29①。几何口径与 PDF/SVG/HTML 的 Rule 渲染同源
> （`page_point` + 线宽/2 居中）。

- [ ] Rule 在整页光栅化里可见且位置精确：已知 Rule 的墨行范围、左右缘、行外无墨、移除后像素回基线（test_raster_rule_is_drawn）
- [ ] raster 的 Rule 几何与导出手算同口径（墨行数 = round(thickness×scale)，中心 = page_point(top)+thickness/2，误差 ≤0.5px）（test_raster_rule_matches_export_geometry）
- [ ] 局部矩形光栅化与整页结果逐字节相同（含文字+多条 Rule，4 种矩形；多出的墨恰为 Rule 墨量）（test_raster_partial_equals_full_with_rules）
- [ ] items 为空的样张像素零变化：ink 各档/灰度总和/FNV-1a64 指纹逐页等于基线（T-072 后重采一次，判据未放宽）（test_raster_without_items_unchanged）

## GUI 光栅器画图（R-34①，`6e3386a`）
- [ ] `PageItem::Image` 在整页光栅化里画出来：已知 2×2 图 → 目标像素灰度内容等式、rect 外为白、移除后回基线（test_raster_image_is_drawn）
- [ ] 图像像素矩形与 `page_point(rect)` 手算一致（两种画布，误差 ≤1px）（test_raster_image_matches_page_rect）
- [ ] Image+Rule+文字混排：局部矩形光栅化 == 整页同区域逐字节；图像改动全部落在手算矩形内（0 越界）（test_raster_image_partial_equals_full）
- [ ] 无 Image 页零变化：加退化 Image（零宽/坏像素长度/页外）后与无图基线逐字节相同（test_raster_without_images_unchanged）
