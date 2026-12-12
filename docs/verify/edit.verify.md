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
