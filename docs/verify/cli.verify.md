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

## 多格式导出（R-56②，`2be9e10`）
- [ ] 默认单格式 PDF：逐字节 == 独立复算、stdout 既有统计行（test_default_format_is_single_pdf / test_single_format_svg）
- [ ] 三格式一次导出：`<stem>.{pdf,svg,html}` 三文件各 == 独立复算；PDF `/Subtype /Image`==1、SVG `<image`==1、HTML `class="image"`==1（test_multi_format_exports_three_files）
- [ ] `--headers` + 多格式：三份均 == 独立复算，PDF 9pt 页眉算子数 == furniture 字形数、SVG/HTML furniture 组数 ≥ 页数（test_multi_format_with_headers_furniture_in_all_three）
- [ ] 错误/部分失败：未知格式 → exit 2 + MT-4001 且不写产物；部分格式失败 → 其余仍导、成功/失败清单、exit 1（test_unknown_format_is_rejected / test_partial_format_failure_reports_and_exits_nonzero / test_repeated_format_flags_accumulate）
