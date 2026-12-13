# save 必须验证清单（V-5 保存闭环，`449e237`）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 核心不变量：写读互操作、确定性（同 entries 同字节）、原子性（失败原文件不变/无 tmp 残留）、
> 透传不丢条目（content.json/resources/meta/未知条目）、读兼容性不破坏、脏状态唯一真值。

- [ ] a10 往返：打开→保存→再打开 Tree 逐字段相等、canonical/manifest 逐字节相等、透传条目逐字节（test_save_roundtrip_a10）
- [ ] 含资源容器：resources/** 与未知条目逐字节、坏图仅 1 条诊断、真 PNG 像素正确（test_save_roundtrip_with_resources）
- [ ] 原子写失败：父路径/只读目录注入 → Err(MT-4002)、原文件字节不变、无 `.tmp-` 残留（test_atomic_save_failure_keeps_original）
- [ ] 写出容器可读：`MtaArchive::open`+`read_entries` 成功、中央目录 CRC 与独立 CRC-32 相等、两次保存逐字节相同（test_saved_container_readable）
- [ ] CLI `matia save`：`-o` 往返 canonical/manifest/资源逐字节；原地保存原子且不丢条目、无 tmp；自动建输出目录（e2e_save 4 条）
- [ ] CLI 坏输入：MT-1001/MT-1004/MT-1002 + 非零退出且不创建输出文件（e2e_save::test_save_rejects_bad_inputs）
- [ ] 桌面：编辑→保存→清脏→重开内容一致、标题星号/状态栏（test_save_clears_dirty_and_reopens_identical）
- [ ] 桌面失败：只读目标 → 原文件不变、脏状态保留（test_save_failure_keeps_dirty_and_original）

## 保存收尾（R-50 收尾，`8dd303f`）
- [ ] 自动保存 30s：注入时钟 29s 不触发（磁盘字节不变）、30s 触发且写出 canonical == 编辑后树、失败保留脏状态（test_autosave_after_edit_interval）
- [ ] 崩溃恢复：journal 内 canonical == 未保存树；重开后检测可恢复、原文件不动；恢复后内容逐字节等于崩溃前；损坏 journal 明确忽略且原文件不动（test_crash_recovery_restores_unsaved_changes）
- [ ] 命令面板 file.save：候选解析成 Save 动作、执行成功清脏；内存文档执行 file.save 打开另存为（不静默）（test_palette_executes_file_save）
- [ ] content.json 一致性：树未变逐字节保留；过期则删除并进 SaveReport 诊断（不静默保留）（test_save_removes_stale_content_json_or_keeps_consistent）
