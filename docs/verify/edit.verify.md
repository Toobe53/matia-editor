# edit 必须验证清单（编辑层 / D-07 方案 A）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 本文件对应 `docs/dev/editing-layer-spec.md`（任务 T-E1…T-E7）。
> **T-E1 / T-E3 的条目暂记在 `typeset.verify.md`**（只增不删，不搬家）。
> 判据登记：T-E1（`99f2bb2`）、T-E3（`5007284`）、T-E2（`b698828`，经 `dad4c5e` 进 main）。

## hit_test（T-E2）
- [ ] **点击 → 块内字节偏移（主力判据）**：样张每个字形的左点命中其簇 `cluster_start`、右点命中 `cluster_end`（逐字形内容等式，不是抽样）（test_hit_test_roundtrip_all_glyphs）
- [ ] 中西文间距（胶）里点击吸附到相邻簇、平局取左（test_hit_test_cjk_latin_gap_snaps_to_cluster）
- [ ] 连字簇只能返回簇两端，绝不返回簇内中间字节（test_hit_test_ligature_snaps_to_cluster_bounds）
- [ ] 多字形簇先合并成一簇再命中，同簇两字形给出同一答案（test_hit_test_multi_glyph_cluster_merges）
- [ ] 零宽附标继承相邻簇的盒（test_hit_test_zero_width_mark_inherits_box）
- [ ] 跨页片段的行号**累计**、`byte_offset` 永远是块内绝对字节（test_hit_test_across_page_fragment_line_index）
- [ ] 行尾空白吸附到末簇末尾（不用 `line.width` 反推）（test_hit_test_line_tail_snaps_to_end）
- [ ] 段间空白取最近行、平局取下一行（test_hit_test_between_paragraphs_picks_nearest_line）
- [ ] 版心外（四方向）返回 `None`（test_hit_test_outside_content_box_is_none）
- [ ] 空文档是白纸不是错误（test_hit_test_empty_doc_is_none）
- [ ] 首行上方仍命中首行（test_hit_test_above_first_line_hits_first）
- [ ] 同一 L1 点在 6 档缩放下逐字段相同（test_hit_test_zoom_invariant）
- [ ] 坏 zoom（0/负/NaN-scale）返回 `None` 不 panic（test_hit_test_rejects_bad_zoom）
- [ ] 禁则超宽行仍可命中（test_hit_test_overwide_line_still_hits）
- [ ] 行首禁则短行用末簇而不是 `line.width`（test_hit_test_kinsoku_short_line_uses_last_cluster）
- [ ] 合成入口 `hit_test_doc` 把块字节映射成节点 id + 节点内字节（test_hit_test_doc_maps_block_byte_to_node）

## 坐标换算（T-E2，编辑层规格 §1.6）
- [ ] `layout_to_px` 与既有 `page_point` 数学等价（整数半格；无损档 ≤0.01pt）（test_layout_to_px_matches_page_point）
- [ ] `px_to_layout` 是 `page_point` 的整数逆（无损档 0 误差、真实档有理论界）（test_px_to_layout_inverts_page_point）
- [ ] 各缩放档 L1→L3→L1 往返有界（test_px_to_layout_roundtrip_bounded_at_each_zoom）

## 选区与分词（T-E4，`8d430ed`）
- [ ] 复制文本 = `Node.text` 源文本（聚合块合成空格不复制；跨块不合成换行）（test_selection_text_equals_source）
- [ ] 聚合块的合成 `' '` 分隔符不属于任何节点 → 复制时跳过（test_selection_text_skips_aggregation_separator）
- [ ] 跨页选择文本 == 源片段；删除后节点文本 == 源文本去掉该区间（test_selection_spans_two_pages）
- [ ] 反向选区合法，`selection_text` 仍按文档序（不是倒序）（test_reverse_selection_text_order）
- [ ] Shift+点击只动 focus、不动 anchor（test_shift_click_extends_reverse）
- [ ] 三击选整块（聚合块 = 首个子节点起点 → 末个子节点末尾）（test_triple_click_selects_whole_block）
- [ ] 双击单元：汉字/假名各一字、拉丁数字同类连续段（含 `'`/`-`）、标点/空白各自成段、跨类必断（6 组）（test_double_click_word_unit）
- [ ] 删除 + 在返回的 caret 处重插 = 逐字节回到原树（含 561 组跨块反例）（test_delete_selection_inverse）
- [ ] 折叠选区复制为空；非法 caret 返回 None 不 panic（test_collapsed_selection_is_empty）

## 光标矩形（T-E5，`bf097fd`）
- [ ] 同一簇 start/end 矩形：同行同 y、x 差 == 簇宽（内容等式）（test_caret_rect_at_cluster_start_and_end）
- [ ] 块内字节递增 → 行内 x 单调、跨行 y 严格递增（test_caret_rect_byte_monotone）
- [ ] 跨页块 caret 落在正确页/片段，其余页 `None`（test_caret_rect_page_and_fragment）
- [ ] 光标闪烁周期 530 ms（0/529 亮、530/1059 暗、1060 亮）（test_caret_blink_uses_530ms_cycle）
- [ ] 空文档 / 坏 zoom 返回 `None` 不 panic（test_caret_rect_empty_doc_and_bad_zoom_are_none）

## 预编辑串（T-E6，`61293b5`）
- [ ] 预编辑串按版心宽换行：每行宽 ≤ 版心、各行字符区间拼接 == 源串、换行点在合法字符边界（test_preedit_lines_wrap_at_content_width）
- [ ] 首行可用宽变小 → 首行不变长、行数不减；每行宽 ≤ 该行可用宽（test_preedit_lines_first_available_monotonic）
- [ ] 预编辑换行遵守行首禁则（test_preedit_lines_kinsoku_not_at_line_start）

## IME 编辑闭环（T-E6，`61293b5`）
- [ ] IME 提交恰好一步撤销：text +3 字节、`undo.human_len() == 1`、撤销后 Tree 逐字段回到改前、caret 前移 3（test_ime_commit_roundtrip）
- [ ] Preedit 存在时 `Event::Text` 被忽略（同帧不双计，只插入一次）（test_ime_does_not_double_count_text_event）
- [ ] 点击 → `hit_test` → `DocMap` caret，结果逐字段相等（test_click_sets_caret_via_hit_test）
- [ ] Right / Shift+Right / End / Home 的 caret 移动与选区扩展（test_keyboard_moves_caret_and_shift_extends）
- [ ] 5 次上屏后文本恰好 +15 字节（test_type_to_relayout_latency_measured）
- [ ] app 端到端无头：点画布 → IME 锚点置位 → Commit → `ShellEngine` 收到编辑后的树并重光栅化（test_app_ime_commit_roundtrip_headless）

## 编辑手感补齐（T-E6 未覆盖项，`398965a`）
- [ ] 选区高亮矩形面积和 == 选中各簇盒面积和（容许 overlap=0）；折叠选区/退化缩放到空 `Vec`（test_selection_rects_cover_exactly）
- [ ] 跨页选区 page 集合 == {0,1}，两侧矩形与 `caret_rect` 同源（test_selection_rects_spans_two_pages）
- [ ] 同段连按 5 次 ↓：caret 落到第 step 个视觉行同一列，x 不变、y 精确（§3.7 保列）（test_caret_arrow_down_keeps_column）
- [ ] 双击选词：`selection_text` == 单个汉字（test_double_click_selects_word）
- [ ] 三击选段：`selection_text` == 整块文本（test_triple_click_selects_block）
- [ ] Shift+点击保持 anchor 不动、focus 扩展（test_shift_click_extends）
- [ ] Backspace：无选区删前一字且一步撤销回原树；有选区删选区（test_backspace_deletes_char_or_selection）
- [ ] Delete 删除选区 / 无选区删后一字（test_delete_selection_removes_text）
- [ ] Editor 级 ↑/↓ 保列（字节位置与矩形 x 同源）（test_arrow_up_down_keep_column）
- [ ] 拖选只重画叠层，不触发重光栅化（tex_key 与墨像素数不变）（test_drag_select_does_not_rerasterize）
- [ ] 键盘移动后当前页跟随 caret（Ctrl/Cmd+End → 末页）（test_keyboard_follows_caret_page）

## 增量重排（T-E7，`a13659d`）
- [ ] 改块 3 一字：`rebuilt_blocks == 1`；非脏块五元组逐字段相同；脏块至少 1 个字形位置变化；结果 == 全量（test_incremental_only_dirty_block_relayouts）
- [ ] 200 组随机编辑（跨块/跨页/清空块）增量结果与全量逐字段相等；增量/升级分布 (184,16) 被钉住（test_incremental_equals_full_relayout）
- [ ] 清空块 → `escalated == true` 且结果 == 全量（不静默丢内容）（test_incremental_escalates_on_block_disappear）
- [ ] b1 全书改 1 字：增量 ≤16ms（阈值未放宽）、`rebuilt_blocks == 1`、pass-2 重放 ≤ 每页块数×2（test_incremental_relayout_under_budget）
- [ ] 引擎级：`relayout_dirty` 后 `last_reflow().rebuilt_blocks == 1` 且结果 == 全量（test_relayout_dirty_uses_incremental_cache）

## 剪贴板（T-E6 补齐，`a13659d`）
- [ ] Ctrl+C 把选区文本写入剪贴板、文档不变、无脏块（test_copy_selection_writes_clipboard）
- [ ] Ctrl+X 复制 + 删除、一步撤销回原树、脏块 `[0]`（test_cut_removes_and_copies）
- [ ] Ctrl+V 在 caret 处插入、一步撤销；有选区时替换（test_paste_inserts_text_at_caret）
- [ ] 文本编辑产出脏块（供增量重排）（test_text_edit_yields_dirty_blocks）

## 打字体感：局部重绘（`4e375bb`）
- [ ] 局部光栅化结果与整页光栅化的同一矩形逐字节相同（边界/跨行/多块 4 种矩形，且脏矩形有墨）（test_partial_repaint_equals_full_repaint）
- [ ] 改 1 字走局部路径：`tex_key` 页/尺寸不变、上传面积 ≤ 画布 35%、上传像素 == 整页重光栅化、变化像素不越出脏矩形（test_edit_frame_uses_partial_texture_update）
- [ ] 页数/页布局变化必须回退整页重光栅化且内容等于新版面（负控制：清空全文页数 2→0）（test_edit_frame_falls_back_on_page_change）
- [ ] 性能：b1 一行字编辑走局部路径、局部光栅化显著快于整页、release 合计 ≤16ms（debug 2× 预算）（test_partial_repaint_perf_budget）

## 含图/页眉页脚增量缓存（`d898cdb`，R-41③）
- [ ] 缓存键含资源内容指纹/furniture 开关/书名/尺寸：同尺寸换像素、开关、书名、None-vs-空表都必须失效（test_layout_cache_key_includes_resources_and_furniture）
- [ ] 同键复用：不升级全量、`rebuilt_blocks == 1`、结果 == 全量（test_layout_cache_reuses_with_same_resources）
- [ ] 含图文档改 1 字：不升级全量、rebuilt < 总块数、结果 == `layout_with_options` 全量逐字段、Image 仍在（test_incremental_with_figure_matches_full）
- [ ] headers=1 文档改 1 字：增量 == 全量逐字段、页眉/页脚/页数不变（test_incremental_with_headers_matches_full）
- [ ] 资源表内容变化：`escalated == true` 全量且新资源生效（test_resource_change_invalidates_cache）

## 含图落页增量（`5685e4a`，R-43②）
- [ ] 5 步编辑（图前正文/同页正文/跨页下移/回缩/题注）增量结果 == 全量逐字段（页/块/items/glyph_count、Image 逐项）；跨页步骤证明图真的换页（test_figure_document_incremental_matches_full）
- [ ] 页级增量：改第一页 1 字 → `rebuilt_pages < 总页数`、含图页逐字段复用、`rebuilt_blocks == 1 < total`（test_figure_incremental_rebuilds_only_dirty_pages）
- [ ] 题注编辑：不升级全量、图与题注同页（原子组）、题注文本内容等式、结果==全量（test_figure_caption_edit_matches_full）
- [ ] 图目录安全阀：图不换页→增量且标签逐字节不变；图换页/题注文本变→升级全量且标签==全量；无资源表仍增量（test_figure_list_document_escalates_and_matches_full）
