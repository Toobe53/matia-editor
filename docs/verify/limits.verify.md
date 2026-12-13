# limits 必须验证清单（R-38 版本门/资源上限/批量读取，`ad5260a`）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 上限常量：节点 200_000 / 行 500_000 / 单字段 1 MiB / canonical 总字节 64 MiB；超限 MT-1002 且 detail 点名实际上限。

- [ ] 版本门一致：`from_canonical` 只接受 `MIN..=SUPPORTED`（v0 拒、过新拒、合法版本逐字节 roundtrip）；v0 错误 MT-1003 与 `is_readable` 一致（test_format_version_zero_is_rejected / test_format_version_too_new_is_rejected / test_supported_versions_roundtrip）
- [ ] 节点数上限边界：200000 过（首/次/末内容等式）/ 200001 拒且 detail 点名（test_node_limit_boundary）
- [ ] 行数上限边界：500000 过 / 500001 拒（test_line_limit_boundary）
- [ ] 单字段上限边界：text/id/props 列各 1 MiB 过 / +1 拒（test_field_limit_boundary）
- [ ] 总字节上限边界：64 MiB 过 / +1 拒（含严格字节入口在 UTF-8 前拒）（test_total_bytes_limit）
- [ ] 合法大文档仍可读：b1 压力书（301153 B / 2363 节点）roundtrip 逐字段相等（test_legal_large_document_still_reads）
- [ ] `read_entries` 与逐条 `read_entry` 内容相等、顺序一致、失败语义明确（截断→None；坏 CRC 条目整批 None，逐条目语义保留）（test_read_entries_matches_read_entry）
- [ ] `read_entries` 只解析一次目录：结果逐字节相同且比 N 次 read_entry 快（test_read_entries_parses_directory_once）

## read_entries 聚合上限（`7f44beb`，R-38 残留）
- [ ] 聚合超限：5×128MiB=640MiB（每条单读合法）→ 整批 None、单条 read_entry 仍 Some、解压前拒绝（耗时上界）（test_read_entries_rejects_aggregate_over_limit）
- [ ] 聚合边界：恰好 512MiB → Ok 且逐条内容相等；+1B → None（test_read_entries_at_aggregate_boundary）
- [ ] 单条语义不变：>256MiB → None（inflate 前）；==256MiB → Some（test_read_entry_single_limit_unchanged）
- [ ] 上限内小容器：逐条内容相等、顺序不变、与 read_entry 一致（test_read_entries_under_limit_roundtrip）
