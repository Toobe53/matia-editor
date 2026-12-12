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
