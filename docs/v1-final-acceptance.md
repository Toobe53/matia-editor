# Matia v1 最终验收报告

> **报告日期**：2026-12-14 · **验收快照**：`HEAD = bec2b74`（`tfinal/work` = `main` = `bec2b74`，394 个提交，工作树 clean）
> **环境**：Apple M2 / macOS 26.3 / arm64 / 8 核 / Rust 1.92.0；除标注 release 外均为 debug 构建
> **口径**：只认可**可复核**的证据（commit / 测试名 / 命令 / 本轮实跑输出）。**"已决定" ≠ "已支持"。**
> 本报告所有数字均为本轮在 `bec2b74` 上亲自复跑所得（§5.2 给出逐项复核方法）；跑不了的逐条登记为"未复跑 + 原因"（§5.3）。
> **9 条硬标准来源**：[项目报告-给老板-2026-12-13.md](../archive/2026-12-17/交付/项目报告-给老板-2026-12-13.md) §八（"达到这些才算交付，缺一条不算"）。

---

## 0. 一句话结论

**v1 当前不可交付。9 条硬标准 8 条达成、1 条部分达成（标准 7 插件真实运行时）。**

机器可验的部分已经全部就绪：21 页验收书 **40/40 断言全过**、文本层 **100.0000%**、
D-20 **page-layout 3 / export-pdf 5 ms/页**、`.app` 冒烟 PASS、全门 **23 步**最近一次收据绿、
不变量 **472 条缺失 0**（本轮复跑 G5）。距离"可交付"只差三件**不是代码量**的事：

1. **插件真实运行时（标准 7）**：先在 §4 的 3 项未决决策上拍板，再接入 Tier A；若决定砍到 M2（方案 d），
   必须同步修订标准 7 的 v1 验收口径（"插件能装、能配、能显示，但 v1 不执行"）。
2. **真机 10 条人工验收（A1–A10）**：清单已就绪，但**执行记录 0/10**（§2.3）。IME/剪贴板/崩溃恢复/五语言
   这些只能在真实窗口里过一遍，机器测试不能替代。
3. **发布打包收尾**：`.app` 仍未签名/未公证；**已在批次 28 补齐**通用二进制（arm64+x86_64）、占位图标、`.mta` 文件关联注册（`f3425b7`/`63687c4`）；Apple Event 未接（Finder 双击 `.mta` 不保证自动打开）。

> 一句话版本：**"8/9 已达成；v1 差的不是功能，而是 1 项决策/接入 + 人工验收 + 打包收尾。"**

---

## 1. 九条硬标准逐项判定

### 1.1 判定总表

| # | 标准 | 判定 | 证据（commit · 测试名 · 命令） | 边界/口径 |
|---|---|---|---|---|
| 1 | 能用界面打字、选中、复制粘贴、撤销 | ✅ **达成** | `61293b5`（IME+编辑闭环）、`398965a`（编辑手感）、`a13659d`（增量+剪贴板）、`449e237`（保存写回）、`ce5b30c`（自动保存/崩溃恢复）；测试 `test_app_ime_commit_roundtrip_headless`、`test_copy_selection_writes_clipboard`、`test_paste_inserts_text_at_caret`、`test_save_clears_dirty_and_reopens_identical`、`test_crash_recovery_restores_unsaved_changes`（desktop）；`selection.rs` 11 条 + `caret.rs` 6 条 + `save_roundtrip.rs` 4 条 + presenter `undo.rs` 11 条（core/presenter） | 编辑→保存→重开→崩溃恢复闭环成立；真实窗口 IME/剪贴板手感留给人工 A2/A3/A9 |
| 2 | 表格能排（含跨页表头重复） | ✅ **达成（v1 范围）** | `677dade`（T-015 表格+跨页表）、`0fab1d0`（三线表框线）、`af56632`（GUI 画线）、`b1c0ad1`（span 拒绝）；测试 `test_table_header_repeats_across_pages`、`test_table_cell_text_in_pdf_text_layer`、`test_table_split_points_are_legal`、`test_table_rows_cover_all_content`（`table_split.rs` 10 条）；验收书断言"表头文本出现 2 次 + 表格字符 100%" | 单元格不换行、无 rowspan/colspan；越界按 MT-1005/MT-1002 **明确报错**，不静默 |
| 3 | 图与题注不分家 | ✅ **达成** | `c989d07`（T-017 图排版）、`99528fb`（T-075 PNG/`PageItem::Image` 四端）、`f1e38f3`（V-1 生产接线）、`9d31f9a`（题注/图目录收口）、`6e3386a`（GUI 画图）；测试 `test_figure_placed_with_image`、`test_figure_caption_same_page_below`、`test_figure_and_caption_move_to_next_page_together`（`figure.rs` 6 条）、`image_pipeline.rs` 5 条、`e2e_figure.rs` 5 条；验收书 PDF/SVG/HTML **各 14 图**、14 个图题各出现 ≥2 次 | 缺资源报 MT-4001/MT-2003 诊断；图目录 FigureList 已支持 |
| 4 | 目录/编号/交叉引用自动生成 | ✅ **达成** | `41fef1e`（TOC 两 pass 不动点）、`cafa3f7`（编号+CrossRef）、`80e14a9`（默认启用）、`9d31f9a`（TableCaption/FigureList）；测试 `test_toc_entries_match_headings_in_order`、`test_toc_converges_within_five_rounds`（`toc.rs` 6 条）、`test_numbering_is_contiguous_per_chapter`、`test_crossref_has_no_dangling_targets`（`numbering.rs` 5 条）；验收书 10 个标题各出现 ≥2 次、9 处 CrossRef 无 `REF:` 字面量 | 表目录 `TableList` 仍不支持（MT-2005 点名） |
| 5 | 印刷级 PDF（书签+出血+字体子集+文本层） | ✅ **达成** | `7c5fac2`（`/TrimBox`+`/Outlines` 书签树）、`6ca25d8`（`/BleedBox` 开关）、`d24170a`+`fd45885`（自研 CFF 子集、Flate+字形去重）、`80e14a9`+`8efbf26`（文本层 100%）；测试 `render_outlines.rs` 4 条、`pdf_text_100.rs` 7 条、`pdf_subset.rs` 6 条、`pdf_size.rs` 6 条；验收书文本层 **100.0000%**（正文 13405 + 表格 3986 字符）、单页 **40013 B** < 120000（G6） | RTL/bidi 文本层仍走旧路径（T-41，非 v1 硬要求） |
| 6 | 一份文档导出三种形态（PDF/SVG/HTML） | ✅ **达成** | `2be9e10`（CLI `--format pdf,svg,html`）、`e2e_formats.rs` 8 条（含逐字节等式）；三格式同源 `Registry`；验收书 PDF **840284 B** / SVG **22471571 B** / HTML **22480605 B**，三格式各 21 页、各 14 图，CLI 与独立核验器 PDF 逐字节相同 | 见下方"口径说明②"：原标准括注的"表格数据"形态未做 |
| 7 | 插件能装能跑（桌面 Python） | ⚠️ **部分达成** | **已做**：骨架 `cfc7cf7`、命令表 `a97f12d`、撤销分桶 `3ba06ff`、文档 API 27/27 `98dbca5`、`matia.compute` `32ec241`、UI/加载/安装/菜单/工具栏/`when`（`0c3f27b`/`28e777c`/`93125b1`/`bf4b24c`/`8499b49`/`bba7e32`/`7be4758`）、示例包 `5139a7e`；测试 `plugin_store`/`plugin_api`/`skeleton.rs`/`plugin_examples_*`。**未做**：真实 CPython（Tier A）与 wasmi（Tier B）运行时——`grep -rn 'pyo3\|wasmi' crates/` 只有注释，`crates/matia-plugin/Cargo.toml` 明示零第三方依赖；ADR-0023 仍是 **Proposed**（`311d6f8`） | 点插件命令只提示"插件运行时未接入（S-20）"（`palette.rs`）；待 §4.2/§4.3 拍板后接入 |
| 8 | `make gates` exit 0 | ✅ **达成** | `Makefile` 的 `gates:` 共 **23 步**（fmt/clippy/R1–R14/10 组负控制/全仓测试/清单锁/G5/G6/性能门）；最近一次全门收据：**`5c259e8` GREEN 23/23**（`progress/2026-12-13-技术进度报告.md` 批次 27） | 本报告**未复跑全门**（新流程每批由 integrator 跑一次；见 §5.3）。`bec2b74` 相对 `5c259e8` 共 **2 个提交**：`4b84186`（批次 27 收口：docs/verify、manifest、CHANGELOG、progress 等 12 文件）+ `bec2b74`（租约 +3 行） |
| 9 | 不变量清单全部通过 | ✅ **达成** | 本轮复跑：`bash tools/check-verify-list.sh` → **清单条目 472 条，已实现测试 752 个，缺失 0 条**（另有 0 条已知未实现台账；`docs/verify/` 27 个族文件）；`bash tools/check-known-missing.sh` → **0 条**，exit 0；`make land` 全仓测试 **93 个 test binary 全绿、0 失败** | v1 起草时清单 149 条，随实现增长到 472 条（条目只增不删） |

**判定统计**：**8 ✅ + 1 ⚠️**。

### 1.2 口径说明（两处必须如实交代）

1. **标准 5 的"文本层"**：`pdf_text_100` 判据只覆盖 LTR 正文/生成块；RTL 文本层仍是旧路径（T-41），
   属"v1 明确不做"，不影响本项判定，但写进限制清单（§3-11）。
2. **标准 6 的"表格数据"**：标准原文括注为"（PDF/SVG/HTML/表格数据）"。v1 交付的是**三形态**
   （PDF/SVG/HTML），`.xlsx`/CSV 表格数据导出（T-037，10 人日）**未做、未列入 v1 范围**。本报告按
   现行 v1 口径（三形态）判 ✅；若验收方要求按标准原文**四形态**字面判定，本项应记 ⚠️（差 T-037）。

---

## 2. 验收材料实测汇总（本轮亲自复跑）

### 2.0 三条验收材料的复跑收据

| 材料 | 本轮命令 | 结果 |
|---|---|---|
| 21 页验收书 | `python3 bench/v1-acceptance/make_book.py && bash bench/v1-acceptance/verify.sh` | **PASS：40 项断言全过（0 项失败）**，exit 0 |
| macOS `.app` | `bash scripts/build-macos-app.sh --check-only`；`out/Matia.app/Contents/MacOS/matia-desktop --smoke-test`；`open -W -n out/Matia.app --args --smoke-test` | check-only 通过；**SMOKE PASS**；LaunchServices **exit 0** |
| 10 条人工清单 | 读 `docs/dev/manual-acceptance.md`（A1–A10），执行记录 | 清单就绪；**0/10 已执行**（汇总表空白，见 §2.3） |

### 2.1 21 页验收书 `bench/v1-acceptance/`

样张结构（`README.md` 记录，本轮复核了其中可由产物复算的量）：TOC、FigureList、10 个标题、101 段、
3 张表（表 1-1 为 60 行跨页表）、14 图+图题、3 表题、3 条脚注、9 处 CrossRef、PageNumber、页眉页脚。

**本轮实测数字**（`verify.sh` 全部从**成品产物字节**复算，不读引擎自报值）：

| 指标 | 本轮实测 | 判据 |
|---|---|---|
| 断言 | **40 项全过 / 0 失败** | exit 0 |
| 页数 | **21**（≥20） | `pdfinfo` |
| 字形数 | **18733** | `export3` 统计 |
| 图对象 | **14 / 14 / 14**（PDF `/Subtype /Image`、SVG `<image>`、HTML `<img>`） | 产物字节 |
| 页眉页脚 | **41 个**（`--headers`）/ **0 个**（默认）；开关前后页数、字形数不变 | 页面元素 + 开关等式 |
| PDF 字节 | **840284**（单页 **40013 B** < 120000，G6 口径） | `wc -c`、PDF 总字节÷页数 |
| SVG / HTML 字节 | **22471571 / 22480605** | 产物文件 |
| 文本层一致率 | **100.0000%**（正文 13405 字符按序 + 表格 3986 字符多重集） | `pdftotext` + `text_report.py` |
| 脚注 / 目录 / 图目录 / 表头重印 | 3 条脚注逐字出现；10 标题各 ≥2 次；14 图题各 ≥2 次；表头出现 **2 次** | 文本层 |
| 交叉引用 | 无 `REF:`/目标 id 字面量；图/表/章三种标签齐 | 文本层 |
| 确定性 | `book.mta` 重跑**逐字节相同**（sha256 `8d660894c965d0ae…`，386183 B）；CLI `--headers` PDF 与独立核验器 PDF **逐字节相同** | 脚本断言 |
| 构建耗时 | build 墙钟 **3544.3 ms**（168.8 ms/页，含进程启动、字体解析、14 张大图 PNG 编码）；layout 内部 **23.2 ms/页**；export-pdf **138.9 ms/页**（debug + 14 张大图 RGB DEFLATE，**不是** D-20 口径） | 记录用 |
| **D-20 双口径** | `matia bench --size 100 --rounds 5`：**page-layout 3 ms/页、export-pdf 5 ms/页**（上限各 30；b1-100p-total 外推 271 ms / 上限 3000） | 官方装置，不拿本样张墙钟冒充 |

### 2.2 macOS `.app`

| 项 | 本轮复核结果 | 说明 |
|---|---|---|
| 现有产物（批次 28 更新） | 通用二进制 `.app` **59 MB**（二进制 19 MB + 字体 39 MB）、`lipo -archs = x86_64 arm64`、`CFBundleIdentifier=com.matia.editor`、版本 **0.1.0**、`LSMinimumSystemVersion=11.0` | `--universal`（`63687c4`，aarch64 176s + x86_64 96s + lipo） |
| 图标 / 文件关联 | `AppIcon.icns` 127 KB（占位设计）；`CFBundleDocumentTypes[0] = Matia Document / .mta / Editor / Owner`（`CFBundleIconFile=AppIcon`） | `f3425b7`+`63687c4`；Apple Event 未接 → 双击 `.mta` 不保证自动打开 |
| 签名 | `codesign -dv` → **"code object is not signed at all"** | 未签名/未公证（预期，R-57 ③） |
| 包内冒烟 | `Contents/MacOS/matia-desktop --smoke-test` → **SMOKE PASS**：pages=2 / glyphs=1573 / regions R1–R5=ok；`arch -x86_64` Rosetta 下也 **SMOKE PASS** | 双架构两个 slice 都可执行 |
| LaunchServices | `open -W -n out/Matia.app --args --smoke-test` → **exit 0** | 双击链路 PASS（不含 .mta 双击打开） |
| 组装体检 | `bash scripts/build-macos-app.sh --check-only` → **check-only 通过**：工具链 / Info.plist（含关联字段）/ 字体 sha256 / 样张 / 图标工具 / universal 可行性 | 不构建，只体检 |
| **未复跑** | release 冷重建绑定本报告快照 | 批次 28 的产物构建于 `bec2b74`；报告快照 `bec2b74` 之后仅有 docs/脚本提交（见 §6） |

### 2.3 10 条人工验收清单状态

- 文件：`docs/dev/manual-acceptance.md`，含 **A1–A10**：打开文档 / IME 打中文 / 选区复制粘贴 / 翻页 /
  调字号 / 导出 PDF / 打印预览（**明确不支持**，预期 N/A）/ 装插件（**运行时未接入**为预期提示）/
  崩溃恢复 / 五语言切换；每项都给了步骤、预期、证据位置。
- **执行状态：0/10 已填**（§2 汇总表全空）。本报告为无人值守代码会话，**不能替代**真机人工验收。
- 本轮核对发现**清单 1 处已陈旧**（不改他人文档，仅在此登记）：A4 步骤 5 写"状态栏页码 `1/y` 不随翻页更新，
  本条不因该缺陷判 FAIL"——该缺陷已在 **`5adcd1b`（R-57①）** 修复（`test_status_text_page_follows_navigation`
  钉住"翻页后页码随之变化"）。执行 A4 时应按"页码随翻页更新"判 PASS，建议 integrator 更新清单措辞。

---

## 3. 已知限制清单（每条给影响）

| # | 限制 | 现状/证据 | 影响 |
|---|---|---|---|
| 1 | **页眉页脚默认关** | 功能已实现并接进生产入口（CLI `--headers`；桌面 `ui.conf` 写 `headers=1`），默认关；桌面无菜单开关（`crates/matia-desktop/src/ui_theme.rs`） | 开箱导出**没有页码/页眉**；普通用户基本发现不了隐藏开关；默认态不符 D-20 第 16 条 → 属产品决策（§4.1） |
| 2 | **PDF 页眉页脚不进文本层** | 页眉页脚是字形轮廓，视觉可见、不可搜索/复制（`docs/dev/header-footer-spec.md` §2；验收书用"页面元素 41 个 + 开关不改页数/字形"判，而非文本层） | 电子交付时页码/书名搜不到、复制不到；印刷场景可接受（既有规格，不是 bug） |
| 3 | **SVG/HTML 体积大（各约 22 MB）** | 字形按路径逐字输出、图片 data URI 内嵌（`bench/v1-acceptance/README.md` §5⑦；本轮实测 22471571/22480605 B） | 不能直接把 SVG/HTML 当分发格式；需要先做字形复用/压缩（非 v1 阻塞项） |
| 4 | **debug 大图导出慢** | 本样张 export-pdf 内部 **~139 ms/页**（14 张 1400×875 PNG 在 debug 下纯 Rust DEFLATE）；**不是** D-20 口径（D-20 用 `matia bench` 合成语料，实测 3/5 ms/页） | debug 构建导出大图文档慢；release + 图片编码优化前，大图样张墙钟只记录、不判红 |
| 5 | **插件运行时未接（S-20）** | 包能发现/校验/安装/启用/禁用，贡献菜单/工具栏/命令/主题；点命令只提示"插件运行时未接入（S-20）"（`palette.rs`）；`crates/matia-plugin` 零第三方依赖 | 标准 7 只到"能装能配能显示"；v1 不能宣称"插件能跑"；示例插件只能做数据/校验，不能执行 |
| 6 | **鸿蒙未开始（Tier B）** | 无 ArkTS 渲染器/壳；缺外部 SDK/设备（D-20 已定 v1 不做；`docs/v1-readiness-report.md` V-4） | v1 只覆盖 macOS 桌面 + CLI；跨端能力（含鸿蒙 pure-Python 插件）排在 M2+ |
| 7 | **打包未签名/公证、Apple Event 未接** | `codesign`：未签名；通用二进制/图标/`.mta` 关联已在批次 28 补齐（`63687c4`/`f3425b7`）；壳未接 Apple Event（`odoc`） | 首次需右键打开（Gatekeeper 拦一次）；Finder 双击 `.mta` 不保证自动打开，可用「文件→打开」/`--open`；R-57 ③④ |
| 8 | **230 条内置命令只有 4 条真实现** | `file.open` / `file.save` / `file.save_as` / `file.export.pdf`；其余为禁用占位（点击提示"未实现（占位命令）"）（`docs/dev/manual-acceptance.md` §3） | 菜单里大量灰色项；v1 定位是"能开、能编辑、能存、能导出"的最小闭环 |
| 9 | **打印预览/系统打印不支持** | 无打印菜单项、无打印命令（A7 验收目的就是确认"明确不支持"） | 用户需"导出 PDF → 用预览打印"；明确记录，不算失败 |
| 10 | **表格 v1 限制** | 单元格不换行、无 rowspan/colspan、无表目录（`TableList`）；越界按 MT-1005/MT-1002 拒绝 | 复杂表格（合并单元格/多行单元格）不能排；表目录生成不了（MT-2005 点名） |
| 11 | **RTL/bidi 文本层走旧路径（T-41）** | 阿拉伯文排版已能出字形，但文本层不保证 100% | 阿拉伯语等 RTL 文档的"可搜索/可复制"不达标；v1 非硬要求 |
| 12 | **首行缩进只存不排** | `props.indent_first` 写入文档但不参与排版（`bench/v1-acceptance/README.md` §5⑧） | 首行缩进不生效；中文段落观感不完整 |
| 13 | **i18n 部分硬编码** | 菜单栏/侧栏/打开对话框等仍硬编码中文；阿拉伯语只切文案不镜像 RTL；语言选择不持久化（A10 步骤 4） | 五语言只覆盖"演示级"；正式发布前需补 i18n 收口 |
| 14 | **D-12 口径冲突未裁决** | `mta-spec` §3.3/`page.verify` 写"章起始页不印页眉"（`header_first_page=false`），实现 `attach_furniture_with_toc_ids` 是"每页同规则"、未调用 `is_chapter_start_page` | **默认开启页眉页脚之前必须裁决**（§4.1）；否则默认体验与已拍板口径冲突 |
| 15 | **无已 bless 的视觉基线** | `baselines/` 不存在；像素比对工具与负控制在，但无基线目录（CI 视觉作业会 SKIP） | 视觉回归只能靠"三 sha 不变"与负控制；G7 没真正启用 |

---

## 4. 未决决策 3 项（推荐值 / 影响 / 回滚方案）

> 决策材料：`progress/待你拍板-页眉页脚默认开启.md`、`progress/待你拍板-插件运行时分发方案.md`。
> 注意：前者的"两个入口还没合并（tmerge 在途）"**已过时**——R-39 统一入口 `LayoutOptions`（`1a944f1`）
> 已落地，测试 `test_options_combined_image_and_furniture` 钉住"图 + 页眉页脚同时生效"；
> 验收书本身就是"14 图 + 41 个页眉页脚"同页出的证据。

### 4.1 页眉页脚是否默认开启（A 默认开 / B 保持 opt-in）

| 项 | 内容 |
|---|---|
| **推荐值** | **选 A（默认开启）**，并**同时裁 D-12**：推荐 **D-12 选 (a) 补实现**（章起始页不印页眉，约 0.5 天，改 `attach_furniture_with_toc_ids` 一处 + 新增测试 + 改 1 条既有期望），保持"已拍板口径"与实现一致；若排期紧，退而选 (b) 正式把口径改为"v1 同规则、M2 再实现"并同步 `mta-spec`/`page.verify` 措辞 |
| 影响 | 默认导出物变化（每页多页眉/页脚字形）：三形态样张 sha 变、需人工重 bless `visual-baseline.md`；`e2e_header_footer`/desktop 两个开关测试断言需按新默认改写；smoke 截图重采；老用户升级后导出物变化（发布说明写明）。正面：开箱即得页码/页眉，D-20 第 16 条默认生效。工作量约 0.5 天 + 人工审图 0.5–1 小时 |
| 回滚 | 默认值改回 `false` 一个开关提交即可（`UiConfig::default().headers=false` + CLI 默认不加 `--headers`）；测试与基线随提交 revert，无数据迁移 |

### 4.2 Tier A（桌面 CPython）运行时分发方案（a 随包 CPython / d 先 Mock 过渡）

| 项 | 内容 |
|---|---|
| **推荐值** | **选 a（随应用打包裁剪 CPython + rpath/`@loader_path`/`PYO3_PYTHON`）**，但先做 **3–5 天打包 spike**（macOS 优先，Windows/Linux 各 1 天），带**熔断**：5 天内任一平台做不出"装到干净机器能启动"的包 → **退回 d**（v1 发 Mock，Tier A 排 M2） |
| 影响 | 选 a 且 spike 成功：标准 7 可转 ✅，但还需 GIL/200 ms 预算实测、Tier B 门控（optional feature/`cfg`）、CPython 再分发许可声明；体积增量 = 嵌入层 ~478 KiB（ADR 实测）+ CPython 运行时（本机 `libpython` 5.68 MiB + 裁剪 stdlib，**未实测**）；macOS 签名嵌套 framework + 公证。选 d：v1 可立即发，标准 7 保持 ⚠️，需改验收口径 |
| 回滚 | pyo3 做成 optional feature 且只进 `matia-plugin`；回滚 = 关 feature / 移除可选依赖 + 运行时端口退回 Mock，宿主与插件包格式不变 |

### 4.3 pyo3 依赖引入 + `deny.toml` 例外

| 项 | 内容 |
|---|---|
| **推荐值** | **批准**：`pyo3` 作为 **optional feature（只进 `matia-plugin`）** 引入；`deny.toml` 加 **1 行** `"Apache-2.0 WITH LLVM-exception"`（唯一命中项 `target-lexicon 0.13.6`），独立 PR 引用 **ADR-0023**。前置：CI 装 `cargo-deny` 并把 `cargo deny check licenses` 做成机械门（本机**无 cargo-deny**，当前许可结论是 `cargo metadata` 静态比对，不能当门） |
| 影响 | 许可白名单放宽**一行、一个 license 组合、一个依赖**；pyo3 宏面需 `#![deny(unsafe_code)]` 局部 `allow` 策略（spike 已验证可行）；不批则 Tier A 无法开工，标准 7 只能走 d |
| 回滚 | 单个 PR revert（移除依赖 + 删除白名单行）；不影响已有 crates（当前 `crates/` 里 pyo3/wasmi 仅注释出现） |

---

## 5. 复现命令与"如何核对本报告数字"

### 5.1 复现命令（主仓 `/Users/zhubinqi/Documents/创业项目/latex新时代客户端`）

```bash
cd /Users/zhubinqi/Documents/创业项目/latex新时代客户端
git rev-parse --short HEAD && git status --short

# 门禁三档（并行开发时先 export CARGO_TARGET_DIR=target/<你的名字>）
make fast     # worker 档：fmt --check / 静态规则 / cargo test --workspace --lib
make land     # 合并前档：fast + 全仓测试 + 死代码 + 清单锁 + 规范自检（本报告实测 4m44.7s）
make gates    # 全门 23 步（每批落地一次/发布前；本报告未复跑，见 §5.3）

# 21 页验收书（40 项断言 + 所有实测数字）
python3 bench/v1-acceptance/make_book.py
bash    bench/v1-acceptance/verify.sh
EXPORT_DIR=/tmp/v1-acceptance bash bench/v1-acceptance/verify.sh   # 想保留产物时

# macOS .app
bash scripts/build-macos-app.sh --check-only          # 体检（不构建）
bash scripts/build-macos-app.sh --smoke               # release 构建 + 组装 + 冒烟
out/Matia.app/Contents/MacOS/matia-desktop --smoke-test
open -W -n out/Matia.app --args --smoke-test          # 双击链路（LaunchServices）

# D-20 官方装置 / 纯文本样张
./target/debug/matia-cli bench --font assets/fonts/SourceHanSerifSC-Regular.otf --size 100 --rounds 5
bash scripts/sample.sh

# 清单与台账
bash tools/check-verify-list.sh        # 期望：清单条目 472 条，已实现测试 752 个，缺失 0 条
bash tools/check-known-missing.sh     # 期望：已知未实现台账 0 条，exit 0
```

### 5.2 如何核对本报告的数字

| 本报告数字 | 核对方 |
|---|---|
| **40/40 断言**、页数 21、PDF 840284/单页 40013、SVG/HTML 字节、14 图、41/0 页眉页脚、文本层 100.0000%、确定性 sha | `bash bench/v1-acceptance/verify.sh`：结尾必须打印 `PASS：40 项断言全过（0 项失败）`；§7/§8 重打全部数字；`§[8] 实测摘要` 逐行可抄 |
| D-20 `page-layout 3 / export-pdf 5 ms/页` | 同上，§7 中 `matia bench --size 100 --rounds 5` 的 `page-layout 实测 3 ms`、`export-pdf 实测 5 ms/页` 两行 |
| 页数/单页字节 | `pdfinfo <产物>.pdf`；`wc -c <pdf>` ÷ 页数（G6 口径 120000） |
| 文本层 100% | verify.sh §6 或直接 `pdftotext -enc UTF-8 <pdf> -` 后跑 `python3 bench/v1-acceptance/text_report.py bench/v1-acceptance/book.mta <txt>` |
| `.app` 59 MB universal / 图标 / 关联 / 冒烟 / LaunchServices / 未签名 | `du -sh out/Matia.app`；`lipo -archs`；`plutil -extract CFBundleDocumentTypes json`；`codesign -dv out/Matia.app`（§5.1） |
| 472 条不变量 / 752 个测试 / 缺失 0 | `bash tools/check-verify-list.sh` 输出原文；`docs/verify/*.verify.md` 27 个族文件 |
| `make land` 结果 | `time make land`（同 target 目录二次跑更快；本报告首次冷跑 **4m44.663s**） |
| 全仓测试全绿 | `make land` 中 `cargo test --workspace`：93 个 test binary、0 failed |
| `make gates` 23 步 / 最近收据 | `grep -A24 '^gates:' Makefile`；收据原文在 `progress/2026-12-13-技术进度报告.md` 批次 27（`5c259e8` GREEN 23/23） |
| 10 条人工清单 0/10 | `docs/dev/manual-acceptance.md` §2 汇总表（当前全空） |
| commit 证据 | 表格里每个短 sha：`git show <sha> --stat` / `git log -1 <sha>` |

### 5.3 本报告未复跑项及原因（诚实登记）

| 未复跑项 | 原因 | 替代证据 |
|---|---|---|
| `make gates` 全门 23 步 | 全门由 integrator 每批跑一次，报告快照上未单独复跑（§5.3）；本轮**实跑 `make land`（4m44.663s）全绿** + `verify.sh` 40/40 | 批次 27 收据 `5c259e8` GREEN 23/23；`bec2b74-5c259e8` 为 2 个提交（`4b84186` 收口 + `bec2b74` 租约） |
| macOS `.app` release 重建 + 组装 | 时间盒（release 冷构建 + 组装不在 60–80 分钟内；且会写 `out/`） | 本轮 `--check-only` 通过、现有包冒烟/LaunchServices 复跑 PASS；批次 26 的构建记录（`e1ef7b1` / CHANGELOG，2026-12-14） |
| 10 条人工验收 A1–A10 | 需要真实窗口 + 人（IME/剪贴板/五语言/崩溃恢复手感） | 清单与预期已就绪（§2.3）；机器侧无头自动化全绿 |
| 鸿蒙壳/Tier B | 缺外部 SDK/设备，v1 不做 | 记录在 §3-6 / V-4 |
| `cargo deny check licenses` | 本机未安装 `cargo-deny` | ADR-0023 的 `cargo metadata` 静态比对结论；建议 CI 补机械门（§4.3） |
| CI（GitHub Actions）/ 视觉基线 | 本机不跑 CI；`baselines/` 不存在，G7 未启用 | 本机 `make gates` 与收据；§3-15 |
| 数字排版（math）/T-037 表格数据导出 | 不在 v1 范围（MT-1005 拒绝 / 未派） | §1.2 口径说明 |

---

## 6. 版本与日期

### 6.1 验收快照

| 项 | 值 |
|---|---|
| **HEAD** | **`bec2b74`**（`docs: 租约登记——tfinal(最终验收报告) / tpack2(打包收尾) / tdevtools(工具链 onboarding)`） |
| 分支 | `tfinal/work` = `main` = `bec2b74`（0/0；工作树 clean） |
| 提交数 | **394**（`git rev-list --count HEAD`） |
| **日期** | **2026-12-14**（Asia/Shanghai，本轮实测约 02:30） |
| 环境 | Apple M2 / macOS 26.3 / arm64 / 8 核 / Rust 1.92.0 / debug 构建 |
| 关键基线 | 不变量清单 **472 条**（缺失 0，已知未实现 0）；已实现测试 **752 个**；全门 **23 步**；`make land` **4m44.663s** |
| 报告自身提交 | 本文件提交后，由 `bash scripts/worker.sh gate tfinal` 出 fast 收据（`GREEN commit=<本文件提交 sha> worker=tfinal tier=fast gates=… clean`），收据原文随交付消息附上 |

### 6.2 与既有文档的关系（差异登记）

- 本报告是 **2026-12-14 最终验收快照**，证据与数字以本报告本轮复跑为准。
- 与 `docs/v1-readiness-report.md`（2026-12-13 14:10，HEAD `075334a`）相比，此后已关闭的缺口包括：
  V-1 图生产接线（`f1e38f3`）、V-2 页眉页脚生产接线（`38d78eb`）、V-5 保存闭环（`449e237`+`ce5b30c`）、
  R-39 统一入口（`1a944f1`）、R-56① 特性门 8 项（`62716f2`）、R-56② 多格式 CLI（`2be9e10`）、
  R-57① 页码 bug（`5adcd1b`）、TD-17 known-missing 清零（`9d31f9a`）；全门 22→23 步。
- `progress/待你拍板-页眉页脚默认开启.md` §1 的"两个入口还没合并"已过时（R-39 已落地），其余数据仍成立。
- 本报告只新建本文件，不改代码/其它文档；发现的两处他人文档陈旧（人工清单 A4 页码缺陷、决策材料 tmerge 状态）
  已在 §2.3/§4 登记，建议 integrator 下批更新。

---


---

## 7 最终验证快照（最后一轮，2026-12-14 02:55 +08:00）

> 本节由 integrator 在最终轮补记；快照代码 = `HEAD 1362ea5`（406 提交，`main = origin/main` 0/0，工作树 clean）。
> 之后的提交仅本文件/进度报告等文档收口，不含代码。

| 项 | 最终实测 | 结论 |
|---|---|---|
| `make gates` | **23 步 exit 0**（fmt/clippy/R1–R14/10 组负控制/全仓测试/G5 缓存+负控制/G6/性能门） | 绿 |
| v1 验收书 `verify.sh` | **PASS 40/40**：21 页、文本层一致率 **100.0000%**、PDF 840284B（单页 40013B）、三格式成功、`book.mta` 确定性 sha 不变、D-20 **page-layout 3 / export-pdf 5 ms/页** | 绿 |
| S1 样张三形态 | PDF `175883f948830aa6…`、SVG `2157bec76f44e478…`、HTML `9965415ad7b9c2cf…`（3 页 / 4844 字形）——与 `docs/dev/visual-baseline.md` 基线**逐字节相同** | 无回归 |
| `.app` 打包 `--check-only` | 通过（工具链 / Info.plist（含 .mta 关联+图标）/ 字体 sha256 / 样张 / universal 可行性） | 就绪 |
| 工作树 / 远端 | `main = origin/main`（0/0），clean；本轮无阈值放宽、无断言删除 | 干净 |

**最终结论不变：v1 当前不可交付（9 条硬标准 8 ✅ + 1 ⚠️）**，阻塞为：
① **3 项用户产品决策**（页眉默认开启 A/B + D-12 口径；Tier A 分发 a/d；pyo3+deny 例外）——已询问 ≥9 轮未答复；
② **真机 10 条人工验收 0/10**（需要人按 `docs/dev/manual-acceptance.md` 执行）；
③ 发布打包收尾（签名/公证、Apple Event 双击关联、正式图标）与鸿蒙壳（外部 SDK/设备）。
**下一步只取决于 ①/②/③ 的推进，不再缺"再开发一批功能"。**

*本报告由 worker `tfinal` 在 `bec2b74` 上实测生成；报告中的每个数字都可用 §5.2 的命令复算。*
