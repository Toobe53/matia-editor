# headers 必须验证清单（T-077 页眉页脚 v1，TD-16）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 规格：`docs/dev/header-footer-spec.md`（D-20 第 16 条）。入库 `e77dacc`（经 `c8f48e3` 进 main）。
> 口径提醒：**引擎/四端渲染已交付，但 CLI/桌面尚未默认开启**（`layout()` 不产 Furniture，接线下批）。

- [ ] 奇偶页眉文本：奇数页 == 当前章名（去自动编号前缀）、偶数页 == 书名；9pt、水平居中、基线在版心之上（负 y）（test_header_odd_even_text）
- [ ] 页脚页码外侧：奇数页右缘贴版心右缘、偶数页左缘贴版心左缘；文本 == 页码数字、字号 9000、基线在版心之下（test_footer_page_number_outer）
- [ ] 目录页：印页眉、不印页脚页码；非目录页必须有页脚页码（test_toc_page_has_header_without_footer_number）
- [ ] Furniture 只在 `Page.items`：`enabled=false` 与 `layout()` 逐字段相同；页 blocks/grid/Rule/Image 不变；默认 `layout()` 零 Furniture（test_furniture_not_in_content_blocks）
- [ ] 页眉页脚不占版心高：开/关页数、正文字形数、每页 Rule/Image 几何逐字段相同（test_furniture_does_not_change_pagination）
- [ ] 负控制：`doc_title=None` → 偶数页无页眉、不 panic、页脚不受影响（test_no_title_even_page_has_no_header）
- [ ] 四端渲染：PDF/SVG/HTML 内容含 Furniture 字形/节点、GUI 光栅在页眉/页脚带有墨且正文不带（test_furniture_rendered_in_four_outputs）

## 生产接线（V-2，`38d78eb`）
- [ ] 无 `--headers` 时 CLI 产物与旧生产入口逐字节相同（test_build_without_headers_is_byte_identical_to_old_entry）
- [ ] `--headers` 时 PDF 里 9pt 页眉页脚字形轮廓条数 == 复算 Furniture 字形数（内容等式），页码/章名/书名文本正确（test_build_with_headers_renders_furniture_in_pdf）
- [ ] 开/关 `--headers` 页数、页/块/字形统计相同（页眉页脚不改分页与正文）（test_headers_switch_adds_furniture_without_changing_pagination）
- [ ] 无 manifest title → 偶数页只有页脚页码、不印页眉（test_build_with_headers_without_manifest_title_omits_even_header）
- [ ] R-38：非法 UTF-8 canonical → MT-1002、非零退出、不写产物（test_invalid_utf8_canonical_is_rejected_with_mt1002）
- [ ] 桌面 `ui.conf headers=1` → GUI 光栅页眉带有墨；关闭 → 回 `layout()` 逐字段结果；默认不写 headers 行（test_ui_conf_headers_switch_drives_engine_and_raster）
