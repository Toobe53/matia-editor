# cli 必须验证清单

> 覆盖 zip 解析器（.mta 容器读取）。任何畸形输入都不得 panic。

- [ ] 能读出 STORE 条目（test_zip_reads_store_entry）
- [ ] 条目不存在时返回错误而非 panic（test_zip_missing_entry_is_error）
- [ ] 任意截断长度都不得 panic（test_zip_truncated_does_not_panic）
- [ ] 随机字节不得 panic（test_zip_random_bytes_do_not_panic）
- [ ] 同一输入两次导出 PDF 必须字节相同（test_pdf_output_is_deterministic）
- [ ] PDF 字节必须全为 ASCII（test_pdf_is_ascii_only）
- [ ] 括号与反斜杠必须转义（test_pdf_escapes_parens_and_backslash）

## 端到端交付（成品级）
- [ ] 三份输出共享同一份 layout，字形数相同（test_e2e_three_outputs_share_one_layout）
- [ ] PDF 合法、全 ASCII 且内容流带 FlateDecode（test_e2e_pdf_is_valid_and_streams_are_flate）
- [ ] HTML 自包含且含时间轴（test_e2e_html_is_self_contained）
- [ ] 两次生成字节相同（确定性）（test_e2e_deterministic_across_runs）
