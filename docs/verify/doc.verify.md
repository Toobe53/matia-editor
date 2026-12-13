# doc 必须验证清单

- [ ] 规范化文本往返一致（test_doc_roundtrip）
- [ ] 同一文档两次序列化字节相同（test_doc_key_order_stable）
- [ ] 未知节点类型保留且标记不可编辑（test_doc_unknown_node_preserved）
- [ ] 仅支持读取 n-2 及以上版本（test_doc_migration_supported_range）
- [ ] 文档要求的特性本引擎做不到时必须拒绝打开（MT-1005），不得静默降级（test_doc_features_unsupported_is_refused）
- [ ] 未声明 `features_required` 的文档一律放行（test_doc_features_empty_requirement_always_ok）
- [ ] 畸形输入不得 panic，且成功解析后必须可往返（test_robust_canonical_random_input_never_panics）
- [ ] 超长字段不得崩溃（test_robust_canonical_length_bounds）
- [ ] 版本门边界正确（test_robust_version_gate）
- [ ] 字段非法时必须报错而非静默丢数据（test_doc_rejects_malformed_fields）
- [ ] v2 四列文档必须可读且 text 迁移为空串（test_doc_v2_four_columns_migrates_with_empty_text）
- [ ] text 含制表符/换行/反斜杠时往返一致（test_doc_v3_text_roundtrip_with_special_chars）

## 契约测试（开发文档 §24，改契约前必须先绿）
- [ ] 版面参数契约（test_contract_page_setup_fields）
- [ ] 格式版本范围契约（test_contract_format_version_range）
- [ ] 断行语义契约（test_contract_break_semantics）
- [ ] 坐标转换契约（test_contract_page_point）

## 特性门登记（R-56①，`62716f2`）
- [ ] `SUPPORTED_FEATURES` 与 8 项期望逐项相等（table/figure/footnote/toc/figure-list/crossref/page-number/header-footer）、唯一、全声明放行（test_supported_features_match_engine_capabilities）
- [ ] 未登记特性仍逐项拒绝：math/exercise/multicolumn/image/Table/table.span/future-feature → `DocFeatureUnsupported` + MT-1005 + detail 点名；空声明通过（test_features_gate_rejects_unknown_feature）
