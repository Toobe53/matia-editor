# geom 必须验证清单

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**，删条需 ADR。

- [ ] 磅与毫米互转精度正确（test_geom_pt_mm_conversion）
- [ ] em 千分比换算正确（test_geom_em_per_mille）
- [ ] mm→pt 用精确比 720000/254（test_geom_pt_mm_conversion）
