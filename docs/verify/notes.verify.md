# notes 必须验证清单（T-016 注区 v1：脚注）

> 规则：每条以括号标出的测试名，必须在 `cargo test --list` 中存在（G5）。**条目只增不删**。
> 本文件对应 `docs/dev/work-split.md` 的 T-016 行；参数权威源 `docs/dev/content-format-rules.md` §1
> （D-20：注文 9pt=9000 milli、行距 1.3×、区高 ≤ 1/3 版心、每页重编号）。
> 判据登记：T-016（`cd2c145`，经 `1b3fdfd` 进 main）。

## 反向约束与内容等式
- [ ] **引用与注文同页**：逐页引用编号集合 == 该页注文编号集合；注区块 `fragment` == 页下标、注文文本逐字相等（test_footnote_same_page）
- [ ] **注区放不下 → 正文回退**：带注文档正文末行页号从 0 变 1（控制文档为 0 的负控制）；回退后引用/注文仍同页、注区高 ≤ 版心/3（test_footnote_rollback_when_notes_overflow）
- [ ] **每页重编号**：逐页编号 == 1..=k；跨页重新从 1；上标字号 6300 / 抬升 3675（= 正文 0.6× / 0.35×，内容等式）（test_footnote_numbers_contiguous_per_page）
- [ ] **注区几何**：逐页注区高 ≤ 版心高/3 且有注页 >0；注区 top ≥ 正文末行行底；注文字号逐字形 == 9000；行距 == pitch（test_note_area_height_within_limit）
- [ ] **无脚注文档零变化**：样张 pages/glyphs 与改前内容等式；孤立 `Footnote`（无引用）不改变任何页；无 `FOOTNOTE_AREA_ID` 块（test_no_footnote_document_unchanged）

## 终止性与缓存
- [ ] 60 条脚注文档 < 5s 排完、引用全部落版且逐页 1..k（反向回退不破坏 T-009 终止性）（test_many_footnotes_under_watchdog）
- [ ] 含脚注文档增量缓存：`cache.result() == layout()` 且编辑后 `escalated == true`（每页重编号依赖整页引用集合）（test_footnote_cache_matches_full_layout）
- [ ] 夹具非空转：夹具确有 3 个引用 / 2 个非空页（防断言空对空）（test_fixture_is_not_vacuous）
