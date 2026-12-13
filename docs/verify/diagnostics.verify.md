# diagnostics 必须验证清单（V-6 不支持节点诊断 core 侧，`f404f6c`）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 诊断形态：`LayoutDiagnostic::UnsupportedNode { kind, count }`，错误码 MT-2005；同类合并、按首次出现排序。

- [ ] 未知/不支持节点逐 kind 内容等式上报（Formula×2/Index×1/FutureNode×1 → 3 条非每节点一条）（test_unsupported_node_kinds_are_reported）
- [ ] 计数合并：同类多节点合并、sum(count)==节点总数、条数==kind 数（test_unsupported_node_diagnostic_counts_merge）
- [ ] 负控制：全部支持节点文档 → 无该诊断（test_supported_document_has_no_unsupported_diagnostic）

## 桌面诊断展示（R-48，`d400ec1`）
- [ ] 不支持节点：状态栏摘要含 MT-2005 + 类型 + 数量；note 含"已打开"+MT-2005+Formula；详情列表三要素（test_unsupported_node_diagnostic_shown_in_status）
- [ ] 缺图资源：状态栏 note 点名资源名 + MT-4001，详情列表同源（test_missing_figure_diagnostic_shown）
- [ ] 负控制：正常文档 note 逐字符等于"已打开 <path>"、status_text 帧前后逐字节相同、详情列表空（test_normal_document_status_unchanged）
- [ ] 缓存路径：编辑后重排前后摘要逐字相同（不重排也保留最近诊断）（test_cached_document_diagnostics_survive_relayout）
- [ ] engine 去重计数与缓存标注：同 (code,message) 合并计数、缓存复用时 `diagnostics_cached` 为真（test_recent_diagnostics_dedupes_and_counts / test_cached_diagnostics_are_marked_when_incremental_reuses_cache）

## R-54 收尾（`6897f8a`）
- [ ] 无诊断时视图菜单不渲染「诊断详情…」占位项；有诊断时（同一生产渲染路径）必须出现；正控制「插件主题」排除空帧假绿（test_diagnostics_menu_hidden_when_clean）
- [ ] `recent_diagnostics()` 登记 API 零拷贝借用字段（`as_ptr()` 相等）、内容与唯一真值逐条相等、干净文档空切片（test_recent_diagnostics_api_matches_field）
- [ ] 缓存复用摘要含「缓存」标注且 `starts_with(fresh)`（正文逐字节不变）、`diagnostics_summary()` 语义不变（test_cached_summary_label_text）
