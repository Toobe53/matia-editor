# layout_options 必须验证清单（R-39 统一排版入口，`1a944f1`）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 入口：`LayoutOptions { resources, furniture }` + `layout_with_options`；既有三个入口为薄包装（行为逐字段不变）。

- [ ] 无选项（`LayoutOptions::default()`）结果与 `layout()` 逐字段相同、诊断为空（test_options_none_equals_layout）
- [ ] 仅 resources == `layout_with_resources`（结果与诊断逐项相等）（test_options_resources_equals_resources_entry）
- [ ] 仅 furniture == `layout_with_furniture`；`enabled=false` == `layout()`（test_options_furniture_equals_furniture_entry）
- [ ] 组合（图+页眉页脚）：页数/glyph_count/setup 相同、每页 blocks 逐字段相同、非 Furniture items 逐项相同；含图页 Image 与 Furniture 同页共存；诊断与只开资源逐项相同（test_options_combined_image_and_furniture）
- [ ] 负控制：无 Figure 文档开 furniture == 仅 furniture；无 furniture 开 resources == 仅 resources（test_no_figure_with_furniture_equals_furniture_only / test_no_furniture_with_resources_equals_resources_only）
