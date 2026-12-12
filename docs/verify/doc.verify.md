# doc 必须验证清单

- [ ] 规范化文本往返一致（test_doc_roundtrip）
- [ ] 同一文档两次序列化字节相同（test_doc_key_order_stable）
- [ ] 未知节点类型保留且标记不可编辑（test_doc_unknown_node_preserved）
- [ ] 仅支持读取 n-2 及以上版本（test_doc_migration_supported_range）
- [ ] 畸形输入不得 panic，且成功解析后必须可往返（test_robust_canonical_random_input_never_panics）
- [ ] 超长字段不得崩溃（test_robust_canonical_length_bounds）
- [ ] 版本门边界正确（test_robust_version_gate）
- [ ] 字段非法时必须报错而非静默丢数据（test_doc_rejects_malformed_fields）
- [ ] v2 四列文档必须可读且 text 迁移为空串（test_doc_v2_four_columns_migrates_with_empty_text）
- [ ] text 含制表符/换行/反斜杠时往返一致（test_doc_v3_text_roundtrip_with_special_chars）
