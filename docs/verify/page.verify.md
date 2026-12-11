# page 必须验证清单

- [ ] 寡行阈值 0/1/2 三档行为正确（test_widow_levels）
- [ ] 孤行阈值 0/1/2 三档行为正确（test_orphan_levels）
- [ ] 跨页表格断点前后各 ≥ 2 行（test_table_span_min_rows）
- [ ] 同一文档两次分页页数相同（test_paginate_deterministic）
- [ ] 单页浮动体面积不超过 70%（test_float_area_limit）
- [ ] 多栏平衡后各栏高度差 ≤ 1 行（test_multicolumn_balance）
