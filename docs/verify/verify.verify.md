# verify（合规规则）必须验证清单

- [ ] 章标题字号不符时报 error（test_verify_rule_heading_style）
- [ ] 参考文献顺序错误时报 error（test_verify_rule_ref_order）
- [ ] 错误码编号稳定且唯一（test_error_codes_are_stable_and_unique）
- [ ] 错误展示含编号与类别（test_error_display_contains_code）
- [ ] 错误分类分组正确（test_error_category_grouping）
- [ ] 性能预算阈值与 PRD §23.1 一致（test_budget_limits_match_prd）
- [ ] 预算边界判定（test_budget_verdict_boundary）
## 性能实测（开发文档 §29：预算必须有测点）
- [ ] `matia bench` 实测不超 page-layout 与 b1-100p-total 预算（run: matia bench --font <otf>）
