# diagnostics 必须验证清单（V-6 不支持节点诊断 core 侧，`f404f6c`）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 诊断形态：`LayoutDiagnostic::UnsupportedNode { kind, count }`，错误码 MT-2005；同类合并、按首次出现排序。

- [ ] 未知/不支持节点逐 kind 内容等式上报（Formula×2/Index×1/FutureNode×1 → 3 条非每节点一条）（test_unsupported_node_kinds_are_reported）
- [ ] 计数合并：同类多节点合并、sum(count)==节点总数、条数==kind 数（test_unsupported_node_diagnostic_counts_merge）
- [ ] 负控制：全部支持节点文档 → 无该诊断（test_supported_document_has_no_unsupported_diagnostic）
