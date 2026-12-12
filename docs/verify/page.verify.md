# page 必须验证清单

- [ ] **跨页块不留空片段 / 孤行 / 寡行**：首片段与末片段各不少于 2 行（test_fragments_have_no_widow_or_orphan）
- [ ] 寡行阈值 0/1/2 三档行为正确（test_widow_levels）
- [ ] 孤行阈值 0/1/2 三档行为正确（test_orphan_levels）
- [ ] 跨页表格断点前后各 ≥ 2 行（test_table_span_min_rows）
- [ ] 同一文档两次分页页数相同（test_paginate_deterministic）
- [ ] 单页浮动体面积不超过 70%（test_float_area_limit）
- [ ] 多栏平衡后各栏高度差 ≤ 1 行（test_multicolumn_balance）
## 基线网格（STD-T06）
- [ ] 网格 snap_up/baseline/lines_for 行为正确（test_grid_snap_up_and_lines_for）
- [ ] 页内所有基线落在 origin+k·pitch 上，标题占整数个网格行（test_layout_baselines_on_grid）
## 属性测试（proptest，每条 256 cases）
- [ ] 分页是块下标的排列（不丢块、不重排）（test_prop_paginate_is_a_partition）
- [ ] 分页结果里没有空页（test_prop_paginate_has_no_empty_page）
- [ ] 除单块高于整页这一物理例外外，页内块高之和不溢出（test_prop_paginate_never_overflows）
