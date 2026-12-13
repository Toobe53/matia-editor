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

## 文档 API（T-066，`98dbca5`）
- [ ] Tier B 批量形态拒绝：`walk()` 整树 → MT-7034；小范围 `children` 可通过并扣预算（test_plugin_api_tier_b_bulk_is_denied）
- [ ] 公开面拿不到文档内存（H4）：NodeView 无借用字段，Tree/Node 引用只在 impl 内，公开签名静态扫描为 0（test_plugin_api_never_exposes_tree）
- [ ] `after_layout` 只回注解：调用前后 `LayoutResult` 逐字段相等，注解内容逐一相等（test_layout_hook_cannot_change_geometry）
- [ ] 权限默认拒绝：缺 `doc.write` → MT-7003；只读钩子写 → 7017（test_plugin_api_permission_denied_is_mt_7003）
- [ ] 写入 = 一个 `PatchSource::Plugin` Patch，T-065 桶可撤销，撤销后 canonical 逐字节回改前（test_plugin_api_write_is_plugin_patch_and_undoable）
- [ ] Tier B 节点上限边界：128 过 / 129 拒（MT-7034），Tier A 可读 129（test_plugin_api_tier_b_node_limit_boundary_is_128）
- [ ] 预算按钩子累计：100+100 第二次拒绝、detail 含已搬入节点数（test_plugin_api_tier_b_budget_accumulates_across_calls）
- [ ] 27 个 `doc.*` 方法逐个可用（读/遍历/写/事务内容等式）（test_plugin_api_27_doc_methods_round_trip）
- [ ] 选区 get/set 往返；无 `ui.selection` 权限拒绝（test_plugin_api_selection_round_trip）
- [ ] 上限常量被钉住：128 / 8 MiB / 错误码字符串格式（test_plugin_api_limits_are_pinned）
- [ ] 复制/移动深拷贝保留 v4 块级属性（canonical 逐字节相等）（test_plugin_api_move_and_duplicate_preserve_block_props）

## 插件 UI 描述符（T-V2 前置第一阶段，`0c3f27b`）
- [ ] 12 个主题 token 名字与 spec 逐字一致；未知 token/非法颜色拒该套；白名单内逐 token 生效（test_ui_theme_token_whitelist）
- [ ] 主题合并只覆盖不删除：覆盖 `ui.accent` 生效 == 贡献值，其余 10 个 token 逐个 == base（test_ui_theme_merge_order）
- [ ] 未知命令 id 拒该条；已知内置/插件命名空间命令过（test_ui_menu_unknown_command_rejected）
- [ ] icon 白名单：12 个合法 icon 逐个生效；未知/路径/URL/data URI 拒（test_ui_icon_whitelist）
- [ ] `when` 复用 T-064 解析器：AST 逐字段相等、错误原样携带（负控制：非法 when 两处都拒）（test_ui_when_reuses_plugin_desc_parser）
- [ ] §2.3 长度/条数上限逐项钉住（64KiB、菜单 20、工具栏 12、主题 4、title 64、name 40、when 256、order ±1000）（test_ui_limits_are_pinned）
- [ ] 未知字段拒绝：顶层整份拒收；单条未知字段只拒该条、其它条仍生效（test_ui_unknown_field_rejected）
- [ ] 错误码钉住：MT-7001/7003/7025 的 number()/as_str() 逐项（test_ui_error_codes_are_pinned）
- [ ] 锚点白名单：未知锚点拒该条；合法锚点过（test_ui_when_and_anchor_whitelist）
- [ ] 主题随安装授权不依赖 `ui.menu`；菜单无 `ui.menu` → 7003（test_ui_theme_base_and_grant）
- [ ] 手写 JSON 子集严格性：非法 JSON 7 例全拒、`\uXXXX`+代理对解码、id 形状/重复、i18n 缺 en/"*" 拒（test_ui_json_subset_is_strict）

## 插件加载与 `[ui]` 段（`28e777c`）
- [ ] `PluginBundle::load` 合法插件：命令 id、菜单 id/slot/命令引用、主题 `ui.accent` 生效值逐项内容等式；`ui.rejected` 为空（test_plugin_loader_validates_ui_contributions）
- [ ] 非法主题 JSON（未知 token / 非法颜色）→ `Err`，码 7001、detail 含文件名与原因（test_plugin_loader_rejects_invalid_theme_json）
- [ ] 路径穿越 `../outside.json` → `Err`（路径形状即拒），包根外"诱饵"文件未被读取（test_plugin_loader_rejects_path_traversal）
- [ ] manifest `[ui]` 段三字段逐字解析；缺 `[ui]` → `None`；部分字段 → 其余 `None`（test_plugin_manifest_parses_ui_section）
- [ ] 无 `[ui]` 的旧插件向后兼容：加载成功、UI 贡献为空、commands 不变（test_plugin_loader_absent_ui_is_backwards_compatible）
- [ ] UI 文件 >64KiB → `Err`（detail 含 MT-7025/65536 上限，按实际字节数二次复查）（test_plugin_loader_rejects_oversized_ui_file）

## 插件安装流程（`b2e8f04`）
- [ ] 安装/列表/移除往返：`list` 与 `install` 返回逐字段相等、plugin.toml 落盘逐字节相等、移除后目录已删、无临时残留（test_plugin_store_install_list_remove_roundtrip）
- [ ] 校验先于落盘：非法插件 → `Err` 且**仓库根未创建**（一个字节都不落盘）（test_plugin_store_rejects_invalid_bundle）
- [ ] 符号链接拒绝（含指向包外）：`Err` 且 detail 点名路径、根未创建；非 Unix 显式跳过（test_plugin_store_rejects_symlink）
- [ ] 升级/重复：同 id 同版本 → `Err`；升版本 → list 指向新版本且旧版本目录保留（test_plugin_store_upgrade_and_duplicate）
- [ ] 移除未知 id / 非法 id → `Err` 且不越界（test_plugin_store_remove_unknown）
- [ ] 总量 >32MiB 拒绝且根未创建（test_plugin_store_rejects_oversized_total）

## 插件 when 求值（R-28③，`bba7e32`）
- [ ] 三种单谓词（selection.kind== / doc.has_kind() / export.format==）真值 = 宿主上下文：同一菜单在两组上下文下的可见 label 内容等式（test_plugin_when_filters_menu_items）
- [ ] 未知谓词/and/or/not/裸路径/!= 在 UI 解析期被拒（原样携带 T-064 的错误），求值器对未知形态返回 false 不 panic（test_plugin_when_unknown_predicate_is_rejected）
- [ ] 无 when / 空串 / 空白串恒可见（test_plugin_when_empty_always_true）
- [ ] 桌面菜单按上下文过滤 + 工具栏 false 灰显：真实画布事件切上下文后可见项内容等式（test_plugin_menu_when_filters_by_context）

## 命令面板命令级 when（R-28 收口，`7be4758`）
- [ ] 插件命令表按 when 求值：同一张表在两组上下文下可见命令集内容等式、逐条真值、无 when 恒 true、空表为空（test_plugin_command_table_when_evaluation）
- [ ] 桌面命令面板候选 = when 求值为 true 的插件命令（隐藏 false 项）；真实事件切上下文后集合变化；菜单与面板候选 id 集合相等（同一份上下文）（test_palette_filters_plugin_commands_by_when）
- [ ] 内置 230 条 + 已实现 2 条候选逐条不变；插件命令全隐藏时面板仍含内置候选；过滤语义不受影响（test_palette_keeps_builtin_commands）

## 示例插件包（T-067 数据/校验，`5139a7e`）
- [ ] `plugins/` 恰好 3 个示例包，每个含 manifest/ui/python 入口与 README 前提说明；Tier B 规则文件含 `matia.compute.sum_by/group_by` 语义与 `TIER_B_NODE_LIMIT`（test_plugin_examples_tree_has_three_packages）
- [ ] 三个示例 `PluginBundle::load` 全部成功、`ui.rejected` 为空、命令 id 内容等式且都在 `plugin.<plugin_id>.` 命名空间、权限为最小集（无 net/exec/fs.write）（test_plugin_examples_load_and_validate）
- [ ] 示例逻辑确定性（Rust 复刻期望内容等式）：编号/GB/T 7714/CSV 映射各一条（test_plugin_example_numbering_is_deterministic / _gbt7714_formatting_is_deterministic / _excel_mapping_is_deterministic）
- [ ] 负控制：改坏 manifest（plugin_spec_version=2）→ load 必须 Err（7001），还原后成功（test_plugin_examples_negative_control_rejects_broken_manifest）
