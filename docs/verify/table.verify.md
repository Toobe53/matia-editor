# table 必须验证清单（T-015 表格布局 + 跨页表）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 本文件对应 `docs/dev/work-split.md` 的 T-015 行（S4 / P3-b / TD-01b / B-07）。
> 判据登记：T-015（`caeb30d` + `677dade`，经 `c0756bb` 进 main）；v1 是"行块"策略：
> 表格不构造 `PageItem`/`TableSlice`，每个表行是 `Block.lines` 里的一行，三渲染器零改动、
> PDF 文本层自动含单元格文本。

## 四条不变量（T1..T4）
- [ ] **T1 行覆盖完整**：所有内容行按源顺序出现，行文本拼接逐字节等于源内容拼接（test_table_rows_cover_all_content）
- [ ] **T2 片不越界**：每个片段片顶/基线/字形右缘都在版心内，列起点跨行一致，`Block::top == 首行基线 − ascent`（test_table_slice_never_overflows_content_box）
- [ ] **T3 合法切点**：跨页切点满足 `table_split_allowed(total, at, MIN_SIDE=2)`，不出现 1 行孤片段（test_table_split_points_are_legal）
- [ ] **T4 表头/框线不重复**：表头行每页最多一次，表头总次数 == 有表页数；v1 不构造 `PageItem`（test_table_rules_not_duplicated）

## 跨页与准入
- [ ] 续页首个表格行是重印的表头（内容等式）（test_table_header_repeats_across_pages）
- [ ] **TD-12 准入**：单元格文本出现在 PDF 文本层（逐字符断言），**先有此测试才允许** `SUPPORTED_FEATURES` 加 `table`（test_table_cell_text_in_pdf_text_layer）
- [ ] 含表格文档的增量缓存与全量排版逐字段相等（表格静态、不参与单块重排）（test_incremental_equals_full_with_tables）
- [ ] `table_split_allowed` 全枚举内容等式（total 0..8 × min_side 0..3 × at 0..9）（test_table_span_min_rows）

## 三线表框线（T-020 / R-17 第一部分，`0fab1d0`）
- [ ] 每页表片顶线（续片也画）+ 表头行下线（含重印表头）+ 仅结束片底线；`Rule.thickness == 1000`（1pt 常量）；`top` 与行几何内容等式（test_table_three_line_rules_emitted）
- [ ] 框线不覆盖表格行/正文行内容（只可与行边界相接），`Rule.top` 在版心内、线宽常量（test_table_rules_do_not_overlap_rows）
- [ ] 无表格文档 `page.items` 必须保持全空（P3/I2），样张 pages/glyphs 与改前逐字段相等（test_no_table_document_has_no_rules）

## 合并单元格拒绝（D-21 / T-076，`b1c0ad1`）
- [ ] `features_required=["table.span"]` 的文档被 `check_features` 拒绝（MT-1005，detail 含 table.span）（test_features_required_table_span_is_rejected）
- [ ] content.canonical 里 TableCell 带 `colspan`（v4 props 只允许 6 字段）→ `Tree::from_canonical` 拒绝且 detail 点名字段（不静默接受）（test_canonical_with_colspan_prop_is_rejected）
- [ ] 负控制：普通 Table 文档仍加载成功、单元格文本逐字相等（test_table_without_span_still_loads）

## 表题（TableCaption，`9d31f9a`）
- [ ] 表题在表上方：表首块顶 == 题注块顶 + 题注行盒高 + 0.5 行（内容等式）；9pt/行距 12933；标签 `表 章-序`（test_table_caption_above_table）
- [ ] 表+题注同页：页底放不下 → 整组下移（片段数 1，不拆表）（test_table_caption_same_page_as_table）
- [ ] 表题不重复：跨页表续页重印表头但不重印题注；孤立题注照排不编号（test_table_caption_not_duplicated）
