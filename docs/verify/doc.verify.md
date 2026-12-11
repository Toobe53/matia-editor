# doc 必须验证清单

- [ ] 规范化文本往返一致（test_doc_roundtrip）
- [ ] 同一文档两次序列化字节相同（test_doc_key_order_stable）
- [ ] 未知节点类型保留且标记不可编辑（test_doc_unknown_node_preserved）
- [ ] 仅支持读取 n-2 及以上版本（test_doc_migration_supported_range）
