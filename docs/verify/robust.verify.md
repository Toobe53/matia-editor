# robust 必须验证清单（内核鲁棒性对抗性测试，`b41b2be`）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 口径：畸形输入必须**返回明确错误或 None、不 panic、不 OOM、确定性**；发现并修复了 4 个真 bug
> （STORE CRC 不校验、中央目录重复名、canonical 重复节点 id、缺严格字节入口）。

- [ ] 容器拒绝空输入/截断/坏 CRC/垃圾中央目录/重复条目（错误码 MT-1001 稳定，不 panic）（test_container_rejects_empty_input / test_container_rejects_truncated / test_container_rejects_bad_crc / test_container_rejects_garbage_directory / test_container_rejects_duplicate_entries）
- [ ] 解压比与声称尺寸有界：限内 Ok 且内容逐字相等、超限/谎报尺寸 → MT-1001（test_container_decompression_ratio_is_bounded）
- [ ] `read_entry` 失败语义：坏条目 → None、同容器好条目仍可读（test_read_entry_failures_are_none）
- [ ] canonical 严格拒绝：非法 UTF-8（`from_canonical_bytes` MT-1002）/重复 id/父环/未知 props/截断行（test_canonical_rejects_invalid_utf8 / _duplicate_ids / _parent_cycle / _unknown_props / _truncated_rows）
- [ ] canonical 极端输入不 panic：1 MiB 单行往返相等、i32 边界 props 往返（test_canonical_extreme_inputs_never_panic）
- [ ] 畸形 LayoutResult 导出三格式不 panic、两次结果逐字节相同（test_export_malformed_layout_does_not_panic）
- [ ] 畸形 LayoutResult 光栅化（整页+局部）不 panic、确定性、越界页码/0 画布明确错误（test_raster_malformed_layout_does_not_panic）
- [ ] 畸形 PNG 12 种全 MT-4001、合法 PNG 像素逐字节正确（test_decode_png_rejects_malformed_variants）
