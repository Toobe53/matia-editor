# geom 必须验证清单

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**，删条需 ADR。

- [ ] 磅与毫米互转精度正确（test_geom_pt_mm_conversion）
- [ ] em 千分比换算正确（test_geom_em_per_mille）
- [ ] mm→pt 用精确比 720000/254（test_geom_pt_mm_conversion）
## 属性测试（proptest，每条 256 cases）
- [ ] from_pt 饱和：i32 极值不回绕（test_prop_length_from_pt_saturates）
- [ ] within_ratio 与定义 `|a-b|*1000 <= max(|b|,1)*tol‰` 一致（test_prop_length_within_ratio_matches_definition）
- [ ] 加/减/乘饱和：不回绕、不 panic（test_prop_length_add_sub_saturate）
- [ ] PageSetup::validate() ⟺ 版心为正（宽高都为正）（test_prop_page_setup_validate_iff_content_positive）
- [ ] 行距千分比越界时必须报错（即使版心为正）（test_prop_page_setup_rejects_bad_line_height）
