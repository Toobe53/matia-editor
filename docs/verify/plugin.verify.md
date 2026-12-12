# plugin 必须验证清单（插件引擎 / ADR-0019 + ADR-0021）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 本文件对应 `docs/dev/plugin-spec.md`。
> **口径**：T-063 只落地**骨架**（manifest/权限/生命周期 + Mock 运行时端口）；真实
> Tier A（pyo3）与 Tier B（wasmi）后端未接，见 `docs/dev/spec-gaps.md` S-20。
> 已实现的条目才列在这里；T-064…T-070 的条目在他们落地时追加。

## manifest 与权限（T-063，`cfc7cf7`）
- [ ] manifest 的 `runtime` 只认 `python`/`wasm`/`dotnet`/`declarative`；`native` 等同义词必须拒（test_plugin_manifest_rejects_unknown_runtime）
- [ ] manifest 全字段解析（id/name/version/api_version/runtime/permissions/hooks）（test_plugin_manifest_parses_full_fields）
- [ ] 非法 plugin_id 形状必须拒（test_plugin_manifest_rejects_bad_plugin_id）
- [ ] 缺必填字段必须拒（test_plugin_manifest_rejects_missing_field）
- [ ] 未知权限名必须拒（test_plugin_manifest_rejects_unknown_permission）
- [ ] 未授权调用必须报 MT-7003；空授权集合对 7 个权限全拒（test_plugin_permission_denied_without_grant）
- [ ] 非法生命周期转移必须报 MT-7007（test_plugin_lifecycle_rejects_illegal_transition）
- [ ] 同一 manifest + 同一宿主代码在两种运行时端口上都能启动并产生同形状 HookOutcome（test_plugin_skeleton_boots_under_both_backends）

## 插件命令表（T-064 / R-09，`a97f12d`）
- [ ] 命令 ID 一律 `plugin.<plugin_id>.<name>` 且形状受正则约束；非法形状逐个按完整错误结构拒绝（test_plugin_command_id_prefixed）
- [ ] 插件命令永不进内置 registry：注册前后内置表同指针且仍是 230 条，内置 ID 无 `plugin.` 前缀（test_plugin_commands_never_enter_builtin_registry）
- [ ] `when` 只接受声明式谓词：合法 AST 内容相等（test_plugin_when_accepts_declarative_predicates）
- [ ] `when` 非法谓词按错误种类+偏移拒绝（test_plugin_when_rejects_non_declarative_predicates）
- [ ] 标题按 locale → 语言主标签 → en → `*` → id 的顺序回落（test_plugin_command_title_fallback）
- [ ] 卸载插件后其命令干净消失（test_plugin_unload_removes_commands）
- [ ] manifest 的命令声明转成 presenter 描述符（带 plugin_id 与 `plugin.*` 前缀）（test_plugin_manifest_commands_become_presenter_descriptors）
- [ ] manifest 里非声明式 `when` 在安装前被拒（MT-7001）（test_plugin_manifest_rejects_non_declarative_when）

## 撤销分桶（T-065，`3ba06ff`）
- [ ] 两个不同插件在 500ms 内连续 push 不得合并（各自桶各 1 条；A 桶只有 A 的 patch；插件 patch 不进人类桶）（test_undo_does_not_merge_across_plugins）
- [ ] 全局 seq 跨来源撤销：H→A→B→H 交错，`undo_last_any` 依次返回 H3→B2→H0 并维护 `last_seq`，空桶返回 None（O2）（test_undo_global_order_across_sources）
- [ ] 合并必须精确同来源：不同 AI 模型不得合并，同模型仍可（负控制）（test_undo_merge_requires_exact_source）
- [ ] `redo_any` 按 patch 来源回原桶：插件 patch 不得被塞进人类栈（test_redo_routes_patch_back_to_own_bucket）
