# ui 必须验证清单（T-V1 桌面壳主题 / VS Code 式布局 / 命令面板）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 本文件对应 `docs/dev/shell-ui-spec.md`（S-16 / S-17 / D-18 / D-20 的实现契约）。
> 判据登记：T-V1（`29eec43`，经 `2d01370` 进 main）。

## 主题（S-16）
- [ ] 12 个语义 token 的亮/暗值逐项等于 spec 表；`ui.caret == ui.accent`；颜色解析正/负例（test_theme_tokens_light_dark_differ）
- [ ] `ui.conf` 持久化 roundtrip 逐字段相等；损坏/缺失文件回落全默认且不 panic（test_theme_persist_roundtrip）
- [ ] **负控制**：亮/暗切换不重排、不重光栅化纸面（`tex_key`/墨像素数/`LayoutResult`/`layout_ms` 全不变），只改 chrome（test_theme_switch_does_not_rerasterize_paper）

## 布局（S-17）
- [ ] 默认 6 区可见性逐项等于 spec；Ctrl/Cmd+B 折叠侧栏、Ctrl/Cmd+J 折叠底部面板后逐项相等；折叠不重排（test_layout_regions_visibility）
- [ ] 活动栏 4 个按钮各自 dispatch 恰好一次（打开/导出/主题切换/命令面板），主题翻转立即写回 ui.conf（test_activity_bar_buttons_dispatch）

## 命令面板（D-20 第 4 条）
- [ ] 过滤结果内容等式（大小写不敏感；空查询前 12 条）；Esc 关闭（test_command_palette_filter_and_escape）
- [ ] 只执行已实现的命令（导出/打开计数 +1）；占位命令不执行且提示"未实现（占位命令）"（test_command_palette_execute_implemented_only）
- [ ] 快捷键注册为 Ctrl/Cmd+Shift+P；缺修饰键/换键为负控制（test_command_palette_shortcut_registered）

## 插件 UI 贡献渲染（T-V2 第一阶段，`93125b1`）
- [ ] 插件主题 = 内置 base + 插件 tokens 覆盖：覆盖 token 逐值相等，未覆盖的 10 个 token 逐字节等于 base（只覆盖不删除）；`applied_theme` 身份正确（test_plugin_theme_applied）
- [ ] 插件主题持久化：`ui.conf` 写 `theme=plugin:<plugin_id>:<theme_id>`，读回重启后 12 token 逐 token 相等（test_plugin_theme_persist）
- [ ] 插件命令进命令面板候选（按 id 可搜）；执行后 note 逐字 `"插件运行时未接入（S-20）"`、不执行其它动作、面板关闭（test_plugin_commands_in_palette）
- [ ] 坏插件包不阻塞启动：合法插件仍加载、错误列表点名目录名与码 `MT-7001`、状态栏 note 逐字（test_invalid_plugin_bundle_does_not_crash）
- [ ] 配置的插件主题找不到 → 回退内置亮色 + note 含"插件主题/回退"（test_plugin_theme_missing_falls_back_with_note）

## 插件菜单与热更新（T-V2 第二阶段，`bf4b24c`）
- [ ] 插件菜单渲染：条目 label 顺序（插件发现序→描述符序、不按 order 排）与命令 id 内容等式；点击后 note 逐字 `"插件运行时未接入（S-20）"` 且不执行打开/导出动作；内置命令走既有执行入口（test_plugin_menus_rendered）
- [ ] 禁用热更新：禁用插件后菜单/命令面板候选立即消失、已选插件主题回退内置 light（12 token 逐项相等）、`ui.conf` 写 `plugins_disabled=` 且 theme 不残留 plugin: 引用；再启用后恢复且该行消失（test_plugin_disable_hides_menus_and_falls_back_theme）
- [ ] 重新加载：启动空目录无插件菜单；写入新插件后 reload → 菜单/命令面板出现且内容等式、note 逐字 `"插件已重新加载（1 个插件）"`（test_plugin_reload_discovers_new_plugin）

## 插件工具栏与菜单 slot（T-V2 第三阶段，`8499b49`）
- [ ] 工具栏按钮渲染（描述符顺序、i18n label），点击走与菜单一致执行入口（插件命令→「插件运行时未接入（S-20）」、内置命令→既有入口）；无插件时工具栏整行不画、6 区可见性不变（test_plugin_toolbar_buttons_rendered）
- [ ] 菜单 slot 分派 + `order` 升序稳定排序：file/edit/insert/view 入对应宿主菜单、未知 slot 入兜底「插件」菜单；同 order 按发现序稳定；禁用插件后条目同步消失（test_plugin_menu_slot_mapping_and_order）

## 状态栏页码（R-57①，`5adcd1b`）
- [ ] 翻页后引擎摘要页码同步：`status_text(1)` == `status_text(0)` 仅把"页码 1/N"换成"页码 2/N"（其余逐字节不变），未翻页仍 1/N（test_status_text_page_follows_navigation）
- [ ] 边界与空文档：首页/末页/越界（99、usize::MAX）/空文档夹取语义内容等式（test_status_text_page_clamped）
- [ ] app 级：下一页/上一页/跳页后状态栏"第 x/y 页"与"页码 x/y"同时更新（test_status_text_updates_after_page_navigation）
