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
- [ ] 负坐标 <1pt 时符号不丢（test_outline_pt_keeps_sign_below_one_pt）
- [ ] 二次曲线转三次控制点正确（test_outline_quad_to_cubic_is_correct）
- [ ] 无断点时段落不消失（test_emergency_breaks_never_empty）
- [ ] 排版字形序列等于源文本（test_e2e_glyphs_match_source_text）
- [ ] 基线步长等于行高（test_e2e_baselines_step_by_line_height）
- [ ] 三形态坐标与 page_point 契约一致（test_e2e_three_outputs_same_glyph_coordinates）
- [ ] 长文分页不丢块、页内不溢出（test_e2e_pagination_fills_and_splits_long_document）
- [ ] 两版块 id 集合等于源块号（test_dual_layout_block_ids_are_unique_and_stable）
- [ ] 两版内容哈希等于源文本（test_dual_layout_content_hash_equals_source）
- [ ] 内容哈希非空（test_dual_layout_hash_is_not_vacuous）

## M1 验收（待实现，测试未写）
> **本节条目的测试尚未实现，G5 会报缺失；实现那项功能时同时补测试并删掉本注释。**
> 判据口径（M1-6 印刷级 · 书签可点）：
> - **只断言真实 PDF 字节**，不断言"书签计划"结构体（`render/registry.rs` 已有教训：旧书签断言只数结构体数组，与产物无关，实际 `/Outlines` 一条都没写）。解析方式：在自己写的测试里按 PDF 语法扫 `/Outlines`、`/First`、`/Next`、`/Parent`、`/Dest`、`/Title`；或调用 poppler（`pdftotext -bbox` / `pdfinfo`）并断言其输出。
> - **标题文本**：PDF 字符串写 UTF-16BE + BOM `FE FF`（CJK 必须），解码后逐字比对，不比 `contains`。
> - **页对象比对**：条目 `/Dest`（或 `/A << /S /GoTo /D ... >>`）解到页对象引用号，必须等于该 `Heading` 所在页的 `/Type /Page` 对象引用号；只断言"有 /Dest"不算可点。
> - 旧条目 `test_render_bookmarks_plan` **保留不动**（清单只增不删），它现在验的是"标题能进 ToUnicode 被搜到"，与本节判据不重叠；本节三条落地后，PR 描述里说明两者分工即可。

- [ ] **PDF 必须有 `/Outlines`，且条目数 == 标题数**：导出字节里存在 `/Outlines` 字典；**以遍历出的条目数为准**（沿 `/First`/`/Next` 数完全部项），必须 == 语义树 `Heading` 节点总数（b1 逐条可数）且 > 0。`/Count` 只做一致性检查：按 PDF 32000-1 Table 152，**根 `/Count` = 全部可见条目总数**（打开时为正；折叠时可为负；**不是"顶层条目数"**——2026-12-13 T-005 落地时按规范修正），断言 `abs(根 /Count) == 遍历出的条目总数`；每个有后代的条目 `/Count == 其后代数`。**不**要求根 `/Count` 为正（否则合法的折叠实现会被误判）。负控制：把文档的 `Heading` 全换成 `Paragraph` 后导出，必须没有条目、`/Outlines` 缺失或 `/Count 0`（不得留空壳字典算通过）（test_pdf_outlines_count_matches_headings）
- [ ] **书签层级深度 == 标题层级**：从 `/Outlines /First` 沿 `/Next`（同级）与 `/First`（下级）遍历整棵书签树，`/Parent` 链深度最大值 == 文档 `Heading` 的最大 `level`；每个 level=n 条目的父链长度 == n-1；父子归属 == 文档顺序里最近的上一级标题（章→节→小节）。负控制：把某章标题降为节（level 2）后，该章的书签必须挂到上一章下、深度不变（test_pdf_outlines_nesting_matches_heading_levels）
- [ ] **书签可点且标题正确**：每个条目都有 `/Dest` 或 `/A` 的 GoTo 动作，解析到的页对象引用号 == 该 `Heading` 所在页的 `/Type /Page` 对象；`/Title` 含非 ASCII 时必须是 UTF-16BE 且以 BOM `FE FF` 开头（纯 ASCII 允许字面串），解码后 == 该 `Heading` 的解析文本（逐条相等，0 处差异，不比 `contains`）。负控制：页数 ≥ 2 的文档里，若某条目 `/Dest` 恒指第 1 页（"能点但点错"），本条必须红（test_pdf_outlines_dest_and_title_match_heading）
- [ ] **每页必须有 `/TrimBox`（成品裁切框）且值与页面尺寸一致**：每条 `/Type /Page` 对象含 `/TrimBox [0 0 w h]`，w/h 逐值等于 `PageSetup` 的页面尺寸（pt 三位小数）；负控制：换 180×240mm 后框值必须跟着变（test_pdf_page_has_trimbox）

## 导出门禁与出血（R-11/R-07，`6ca25d8`）
- [ ] **`PageItem` 非空必须拒绝导出（MT-4001）**：构造带 `PageItem` 的 `LayoutResult` → PDF/SVG/HTML 全部 `Err`（code `ExportUnsupported`、文案含 MT-4001/PageItem/页面元素未实现）；清空 items → `Ok`（负控制：拒的是 items 而非别的原因）（test_render_rejects_unrenderable_page_items）
- [ ] 出血框开关：`ExportOpts.bleed = Some(3mm)` 时 PDF 两条页对象路径都写精确 `/BleedBox [-8.504 -8.504 603.780 850.394]`（逐字符、每页一次），`/TrimBox`/`/MediaBox` 值不变；`None` 时产物**不含** `/BleedBox`（默认逐字节不变）（test_render_bleed_box）

## PageItem::Rule 渲染通道（R-11 v1，`47751b3`）
- [ ] Rule 三格式真渲染：PDF 内容流算子手算精确逐字符（含 y 翻转与线宽）、SVG `<line>` 与 HTML rule div 几何内容等式；两页对象路径（Type0/Type3）同批覆盖；多页时只有含 Rule 的页写规则流（test_render_rule_items_are_drawn）
- [ ] Rule 不产生字形/不改文本层：带 Rule 与不带 Rule 的 PDF 正文流逐字节相同、glyph_count 相等；负控制：0 条 Rule 规则流为 0、2 条恰 2（test_rule_items_do_not_change_text_layer）
- [ ] 越界 Rule 确定性不 panic：top 为负/超页高 → 两次导出逐字节相同、PDF 照画（策略=照画不裁剪）（test_rule_outside_content_box_does_not_panic）

## 文本层 100% / 书签标题按块文本（T-073，`80e14a9`）
- [ ] 块文本通道：`Block.text` 逐字节等于源文本（跨页片段各带完整块文本；生成块为空串）（test_block_text_channel_is_source_text）
- [ ] PDF `/Outlines` 标题按块文本：中文+空格+连字标题解码后逐字相等（UTF-16BE），负控制证明旧字形反推会丢空格/连字多码点（test_pdf_outlines_title_from_block_text）
- [ ] 文本层序列 100% 保真：中英混排+连字多码点抽取序列逐字节等于源文本（空格一个不少）（test_text_layer_sequence_roundtrip_100pct）

## 生成块文本层 100%（R-33，`8efbf26`）
- [ ] 生成块 `Block.text` 口径：目录块 = 条目标题+页码标签、表格块 = 行内单元格空格连接（行间无分隔符、空单元格跳过）、页码块 = 页标签、注区块 = 编号+注文（test_generated_block_text_channels）
- [ ] 含表格+目录文档的文本层序列逐字节等于期望（含全角空格与列间空格、表头重印），`got == want`（test_text_layer_100pct_with_tables_and_toc）
- [ ] 含脚注文档注区块文本层序列 == 编号+注文（英文空格不丢），全文序列内容等式（test_text_layer_footnote_area_100pct）
- [ ] 负控制：无生成块文档三形态 sha 与改前逐字节相同（test_no_generated_block_document_unchanged）

## 组合场景四端（Image+Furniture 同页，`14409d5`，R-41④）
- [ ] PDF：`/Subtype /Image` 条数 == Image 项数、9pt 页眉算子条数 == Furniture 字形数、XObject 宽高 == 像素尺寸（test_combo_pdf_has_image_and_furniture）
- [ ] SVG：`<image` 条数 == Image 项数、`class="furniture"` 分组 == Furniture 项数且同文件共存（test_combo_svg_has_image_and_furniture）
- [ ] HTML：`<img` 条数 == Image 项数、furniture 分组 == Furniture 项数且同文件共存（test_combo_html_has_image_and_furniture）
- [ ] Raster：页眉带/页脚带/图目标矩形均有墨；图矩形与 `page_point` 手算差 ≤1px、矩形内像素全有墨；负控制仅 resources→页眉带纯白、仅 furniture→无图像标记（test_combo_raster_has_image_and_header_ink）

## 表题/图目录导出（`619a304`，R-41 后续）
- [ ] 表题四端：PDF 文本层整行逐字==题注（行号=该块前布局行数）、SVG/HTML 字形路径数==可见字形数且 transform==page_point、raster 题注行带落墨且无题注版纯白、差分墨==全带墨（test_table_caption_exported_in_four_outputs）
- [ ] 图目录三格式：PDF 文本层第 i 行==第 i 条（顺序+内容等式）、SVG/HTML 逐行字形路径内容等式、负控制（去 FigureList 路径数差分==条目录字形数；无 Figure 不产块）（test_figure_list_exported_in_three_formats）
- [ ] 图目录 raster：行带落墨、无目录版纯白、差分墨==全带墨、连续墨行段数==条目数且各落自己行带（test_figure_list_raster_has_rows_ink）
