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
