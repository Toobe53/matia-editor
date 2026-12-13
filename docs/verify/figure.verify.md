# figure 必须验证清单（T-017 图排版 v1）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 入库提交 `c989d07`（经 `075334a` 进 main）；布局入口 `layout_with_resources`（默认 `layout()` 不接资源，
> 无 Figure 文档零行为变化）。资源/CLI/桌面接线仍未做（R-35）。

- [ ] Figure → `PageItem::Image` 放置：96dpi 定宽（px_w×25400/96，整数 floor）、等比缩放、超版心宽缩到版心、水平居中、rect 内容等式、像素与资源一致（test_figure_placed_with_image）
- [ ] 浮动面积上限：图高 == 70% 版心过；超 1 毫点 → 诊断 `MT-2003` 且拒放图、题注照排（不静默）；图+题注高于整页 → Err MT-2003（test_figure_float_area_limit）
- [ ] 缺资源：不 panic、诊断非空（MT-4001 点名资源名）、不产 Image、题注照排（test_figure_missing_resource_is_diagnostic）
- [ ] 无 Figure 文档零变化：带资源入口与默认入口逐字段相同、无 PageItem、Tree canonical 不变（test_no_figure_document_unchanged）

## 生产接线（V-1，`f1e38f3`）
- [ ] `.mta` 的 `resources/**` 经 `decode_resources` 后，`matia build` 的 PDF 恰好含 1 个 `/Subtype /Image`，宽高等于 PNG 像素（8×8）；页数/文本层/题注正确（test_build_with_figure_embeds_png_in_pdf）
- [ ] 坏 PNG 资源：build 仍成功、stderr 点名资源与 MT-4001、PDF 不含图像 XObject、不 panic（test_build_with_bad_png_reports_issue_and_still_exports）
- [ ] 缺资源：stderr 有诊断（缺资源名），不 panic（test_build_with_missing_resource_reports_diagnostic）
- [ ] 未被引用的 resources 条目不改变无图文档 PDF 字节（test_unreferenced_resource_does_not_change_pdf_bytes）

## 图目录（FigureList，`9d31f9a`）
- [ ] 图目录条目 == Figure/题注，逐条 `(label, caption, page_label)` 内容等式；块文本逐条相等；负控制：删一条题注 → 条目少一条（test_figure_list_matches_figures_and_pages）
- [ ] 图目录页码与 `PageItem::Image` 所在页一致；两 pass 收敛（1..=5 轮、converged）；无 Figure 文档不产块（test_figure_list_entries_match_figures_and_pages）

## 空题注 bug 修复（R-45①，`f404f6c`）
- [ ] 空 FigureCaption 不得让同一张图排两次：最小复现文档 `PageItem::Image` 恰好 1 条、题注几何正确、块 id 无重复（test_empty_figure_caption_does_not_duplicate_image）
- [ ] 兜底题注块 id 与正文块 id 不撞车：正文 id 连续 0..text_total-1、兜底 id==text_total、标签 `图 章-序`（test_empty_caption_fallback_label_is_unique）
- [ ] 负控制：非空题注文档图片数/rect/文本/题注 id 与改前逐字段相同（test_nonempty_caption_document_unchanged）
