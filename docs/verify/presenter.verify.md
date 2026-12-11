# presenter 必须验证清单

- [ ] 命令表总数钉死且三端一致（test_command_registry_is_platform_independent）
- [ ] AI 的 patch 单独成栈（test_undo_stack_ai_separate）
- [ ] 事务中任一 op 失败则整体回滚（test_patch_txn_rollback）
- [ ] 命令 ID 全局唯一（test_command_ids_unique）
