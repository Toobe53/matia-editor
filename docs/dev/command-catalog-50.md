# 命令清单候选：前 50 条真名（S-01 / D-08）

> 版本：2026-12-13　状态：**候选表（待产品勾选）**，不是已实现规格
> 依据：**D-08**（230 条命令只起第一批 50 条：文件 / 编辑 / 格式）、**D-20**（命令面板 + 先做 20 条核心快捷键）、
> PRD v2.0 §12.3（230 条 = 14 组）、`crates/matia-presenter/src/commands.rs`（现状）
> 交叉：[`desktop-shell.md`](desktop-shell.md)（R1 菜单/工具栏）、[`plugin-spec.md`](plugin-spec.md) §8.1（插件命令不进 230）、
> [`work-split.md`](work-split.md) 的 **T-050 = S-01**（命令表 230 条真实 id 与标题，规格未定）、[`spec-gaps.md`](spec-gaps.md) S-01
> 口径纪律：**"已决定" ≠ "已支持"**。本表是候选清单；50 条**没有一条**已经接进命令注册表（详见 §1 的现状判据）。

---

## 0. 一页速查

| 项 | 数字 / 结论 |
|---|---|
| 候选条数 | **50**（文件 18 + 编辑 16 + 格式 14 + 视图 2） |
| 现状（按 §1 口径） | **已实现 2**（`file.open` / `file.export.pdf`，且是壳层按钮直连）· **占位 45** · **未实现 3** |
| ★ 标记 | **20 条**，建议作为 D-20 "先做 20 条核心快捷键"的第一批 |
| id 形状 | `area.action`，全小写 snake_case；动作名可含 `.` 子段（如 `file.export.pdf`，沿用既有 i18n 键）；**area 只用 `commands.rs::GROUPS` 里已有的组前缀**（本表用到 file / edit / text / para / style / view） |
| 不在这 50 条里 | 其余 **180** 条继续用 `cmdNN` 占位、界面灰显（D-08 原文） |
| 需要产品拍板的 | §6 的 6 条待确认（分组边界 / id 命名法 / 快捷键冲突 / 能力冻结项 / 五语文案 / 20 条选取） |

> 快捷键列的来源：PRD 附录 D.1 已有的按 PRD；其余是按 VS Code / Word 惯例给的**建议值**，
> 一律标在表里，冲突与未定项见 §6。**快捷键不是本表的验收对象**——验收对象是"产品勾选后的 50 行定稿"。

---

## 1. 现状判据（怎么读"现状"这一列）

**按 `crates/matia-presenter/src/commands.rs` 与桌面壳 `crates/matia-desktop/src/app.rs` 的实际接线核对**，
只有三种值：

| 值 | 定义 | 今天有谁 |
|---|---|---|
| **已实现** | 桌面壳里能触发、动作完整。**注意：今天的两条是按钮/菜单直连，不是命令注册表** | `file.open`（R1 按钮 + 文件菜单 → 打开对话框）、`file.export.pdf`（R1 按钮 + 文件菜单 → 导出 PDF） |
| **占位** | 在 230 表里有槽位（今天显示为 `cmdNN`，标题来自 i18n 的 `cmdNN.title`），界面按 `add_enabled(false)` 灰显、点击无效、**没有 handler** | 45 条 |
| **未实现** | 除"占位"外还多一层缺口：**所需能力被冻结或推迟**（M2 / M7 冻结窗口），本批只起名、不排实现 | `file.print`、`file.print_preview`（应用内打印 M2）、`file.export.docx`（M7 冻结窗口内"加一先砍一"，D-07 未决） |

行尾上标含义：

- **†** 已实现，但走的是壳层按钮/菜单直连（`app.rs`），**不在** `commands::registry()` 里，也不在 230 表里。
- **‡** i18n 已有**真文案键**（`crates/matia-i18n/build.rs` 的 `SHELL_KEYS` 8 条之一），不是待造的词。
- **§** 引擎/壳侧能力已在，只差**界面接线**（行内注明是哪一项能力）。

> 为什么"占位"占大多数：`commands.rs` 今天把 230 条全部生成为 `{group}.cmdNN` 占位 id
> （`registry()` 的 `Box::leak` 循环），标题键为 `{id}.title`，壳层一律画成禁用并悬停提示"S-01 未补规格"。
> 所以对**任一**真名命令，今天的事实都是"表里有个占位槽，但它不叫这个名字"。

---

## 2. 文件（18 条）

| 命令 id | 中文标题 | 建议快捷键（macOS） | 建议快捷键（其它平台） | 现状 |
|---|---|---|---|---|
| `file.new` | 新建文档 ‡ | ⌘N | Ctrl+N | 占位 |
| `file.open` | 打开… | ⌘O | Ctrl+O | **已实现**† |
| `file.save` | 保存 ‡ | ⌘S | Ctrl+S | 占位（缺 `.mta` 写回：`crates/matia-desktop/src/mtafile.rs` 只有 `open`） |
| `file.save_as` | 另存为… | ⇧⌘S | Ctrl+Shift+S | 占位 |
| `file.save_all` | 全部保存 | ⌥⌘S | Ctrl+Alt+S | 占位 |
| `file.recent` | 最近打开 | — | — | 占位 |
| `file.revert` | 重新加载（丢弃改动） | — | — | 占位 |
| `file.close` | 关闭窗口 | ⌘W | Ctrl+W | 占位 |
| `file.page_setup` | 页面设置… | — | — | 占位§（R4 已有页边距/字号/行距参数面板，缺对话框与命令接线） |
| `file.print` | 打印… | ⌘P | Ctrl+P | **未实现**¶（应用内打印 M2，`product-boundary.md` §2.5） |
| `file.print_preview` | 打印预览 | — | — | **未实现**¶（同上） |
| `file.export.pdf` | 导出 PDF | ⌥⌘P | Ctrl+Alt+P | **已实现**†（快捷键来自 PRD 附录 D.1） |
| `file.export.svg` | 导出 SVG | — | — | 占位§（引擎 `ExporterId::Svg` 已在册） |
| `file.export.html` | 导出 HTML | — | — | 占位§（引擎 `ExporterId::Html` 已在册） |
| `file.export.docx` | 导出 DOCX | — | — | **未实现**¶（M7 冻结窗口内"加一先砍一"；D-07 未决） |
| `file.export.png` | 逐页导出（PNG） | — | — | 占位§（`raster::Renderer` 已有光栅化） |
| `file.info` | 文档属性 | — | — | 占位 |
| `file.quit` | 退出 | ⌘Q | Ctrl+Q | 占位 |

> **导出这一组只列了 5 条**（PDF/SVG/HTML/DOCX/逐页 PNG）。PRD §12.3 的"导出×7"其余两种
> 依赖 D-07（输出格式从 10 种砍到几种）的最终裁决，本批不占名额；D-07 定稿后再补。

---

## 3. 编辑（16 条）

| 命令 id | 中文标题 | 建议快捷键（macOS） | 建议快捷键（其它平台） | 现状 |
|---|---|---|---|---|
| `edit.undo` | 撤销 ★ | ⌘Z | Ctrl+Z | 占位§（`crates/matia-presenter/src/undo.rs` 已有 `UndoStack`；桌面壳编辑闭环未接，见 T-E6） |
| `edit.redo` | 重做 ★ | ⇧⌘Z | Ctrl+Y | 占位§（同上；Win/Linux 用 Ctrl+Y 是 PRD 附录 D.1 的原值） |
| `edit.cut` | 剪切 ★ | ⌘X | Ctrl+X | 占位 |
| `edit.copy` | 复制 ★ | ⌘C | Ctrl+C | 占位 |
| `edit.paste` | 粘贴 ★ | ⌘V | Ctrl+V | 占位 |
| `edit.paste_plain` | 粘贴为纯文本 | ⌥⇧⌘V | Ctrl+Shift+V | 占位 |
| `edit.select_all` | 全选 ★ | ⌘A | Ctrl+A | 占位 |
| `edit.find` | 查找… ★ | ⌘F | Ctrl+F | 占位 |
| `edit.replace` | 替换… ★ | ⌥⌘F | Ctrl+H | 占位 |
| `edit.find_next` | 查找下一个 | ⌘G | Ctrl+G | 占位 |
| `edit.find_prev` | 查找上一个 | ⇧⌘G | Ctrl+Shift+G | 占位 |
| `edit.goto` | 定位到页… ★ | — | — | 占位§（R2 大纲点击已能跳页，命令未注册） |
| `edit.delete` | 删除 | Delete | Delete | 占位 |
| `edit.select_block` | 选中当前段落 | — | — | 占位 |
| `edit.duplicate` | 就地复制所选 | ⌘D | Ctrl+D | 占位 |
| `edit.undo_history` | 撤销历史… | — | — | 占位 |

> **编辑组的前置**：桌面壳 v0 是只读的（`desktop-shell.md` §7），编辑闭环依赖 T-E1…T-E7；
> 因此这 16 条真名先起、`handler` 后接——**起名不等于能用**，界面仍灰显到 handler 就绪。

---

## 4. 格式（14 条）

> **分组口径**：D-08 说的"格式"是**功能分组**，230 表的 14 组里没有 `format` 这个前缀。
> 本表把 14 条格式命令落到三个**既有组前缀**上：`text.*`（字符格式）、`para.*`（段落格式）、`style.*`（样式与模板）。
> 这样不需要改 `GROUPS` / `COMMAND_COUNT` / i18n 构建期硬门；若产品坚持统一 `format.*` 前缀，见 §6 待确认 P1。

| 命令 id | 中文标题 | 建议快捷键（macOS） | 建议快捷键（其它平台） | 现状 |
|---|---|---|---|---|
| `text.bold` | 加粗 ‡ ★ | ⌘B | Ctrl+B | 占位（真名目录在 `text` 组；字体资产 T-023 阻塞于 T-061，今天是 Regular-only） |
| `text.italic` | 斜体 ★ | ⌘I | Ctrl+I | 占位（D-20 口径：先"合成倾斜"，见台账 D-20 组 12–17） |
| `text.underline` | 下划线 ★ | ⌘U | Ctrl+U | 占位 |
| `text.strikeout` | 删除线 | — | — | 占位 |
| `text.superscript` | 上标 | ⌘⇧= | Ctrl+Shift+= | 占位 |
| `text.subscript` | 下标 | ⌘= | Ctrl+= | 占位 |
| `text.clear_format` | 清除格式 | ⌘\ | Ctrl+\ | 占位 |
| `para.align_left` | 左对齐 ★ | ⇧⌘L | Ctrl+Shift+L | 占位 |
| `para.align_center` | 居中 ★ | ⇧⌘E | Ctrl+Shift+E | 占位 |
| `para.align_right` | 右对齐 | ⇧⌘R | Ctrl+Shift+R | 占位 |
| `para.align_justify` | 两端对齐 | ⇧⌘J | Ctrl+Shift+J | 占位（引擎已有两端对齐算法；段落级开关未接） |
| `para.line_spacing` | 行距… | — | — | 占位§（R4 有**全局**行距，缺段落级） |
| `para.indent_first_line` | 首行缩进 | — | — | 占位 |
| `style.apply_paragraph` | 应用段落样式… | — | — | 占位 |

---

## 5. 视图（2 条）

| 命令 id | 中文标题 | 建议快捷键（macOS） | 建议快捷键（其它平台） | 现状 |
|---|---|---|---|---|
| `view.command_palette` | 命令面板 ‡ ★ | ⇧⌘P | Ctrl+Shift+P | 占位（壳层已有"命令面板"开关，只显示 230 条列表、**条目点击无效**；i18n 键 `view.command_palette` 已是真文案） |
| `view.zoom_reset` | 缩放 100% ★ | ⌘0 | Ctrl+0 | 占位§（R1 缩放滑杆已有，命令未注册） |

> **为什么只有 2 条视图**：D-08 说"文件/编辑/格式三组"，D-20 额外要"命令面板"。
> 视图组本批只占 2 个名额给这两条最刚需的；`view.fit_width`（适宽）、翻页、单双页等在剩余 180 条里。

---

## 6. 这份清单怎么用（D-08 的落地方式）

1. **只改这 50 条**：把 50 个真名/真标题替换进 230 表对应的**现有槽位**；其余 **180 条**保持 `cmdNN` 占位、
   继续 `add_enabled(false)` 灰显 + 悬停说明"S-01 未补规格"。**不要在 230 条之外新增命令**：
   `COMMAND_COUNT = 230` 与 `test_command_registry_is_platform_independent` 是钉死的（STD-P08），
   追加 50 条会让总数变 280，三端一致性门当场红。
2. **"起名"与"能用"分开**：本表只是名字与快捷键定稿。除 `file.open` / `file.export.pdf` 外，
   其余 48 条在 handler 就绪前**继续灰显**——**有真名 ≠ 能执行**，不要为了让工具栏"看起来活"而假接线。
3. **i18n 是三处同步，不是加一个文件**（实现前先读 `crates/matia-i18n/build.rs` 的头注释）：
   - `Command.title_key` 必须等于 `{id}.title`（`commands.rs` 的 `test_command_ids_unique` 有这条内容断言）；
   - 五份语言表（zh-Hans/en/ja/ko/ar）**键集合必须完全相等**，多一个键也要五份都写；
   - `build.rs` 里有"命令标题正好 230 条"的计数护栏与 `REQUIRED_GROUPS` 副本（与 `commands.rs::GROUPS` 逐项比对），
     50 条真名落地要同步改 `required_keys()` 与护栏，并加对应测试——**这是代码改动，不在本清单的射程内**。
4. **20 条核心快捷键**：带 ★ 的 20 条建议作为 D-20 "先做 20 条核心快捷键"的第一批（选取理由：最高频的
   文件/撤销/剪贴板/查找/字符格式/命令面板）。快捷键实现要等命令系统接上真实 handler，否则只是空挂。
5. **顺序建议**：先落 `file.open` / `file.export.pdf` 两条**从"按钮直连"改为走命令表**（顺便验证命令分发闭环），
   再按 ★ 的 20 条铺开，最后补其余 28 条。这样每一步都有可演示的增量，且不会一次把 50 条灰按钮变成"假活"。
6. **插件命令不混进来**：插件命令 id 一律 `plugin.<plugin_id>.<name>`，走独立的 `plugin_cmds.rs`（T-064），
   **不进**这 230 条、不进本清单（`plugin-spec.md` §8.1/§8.5，STD-P08 的适用性澄清）。

---

## 7. 待确认点（产品拍板后才能定稿）

| # | 待确认 | 现状与选项 | 本表的默认选择 |
|---|---|---|---|
| **P1** | "格式"组与 id 前缀 | 230 表的 14 组里**没有 `format` 组**（`commands.rs::GROUPS` 是单一真源）。甲：格式命令落到 `text`/`para`/`style` 三个既有前缀（不改组表）；乙：新增/改名出一个 `format` 组（要改 `GROUPS`、`COMMAND_COUNT` 校验、i18n `REQUIRED_GROUPS` 与五份语言表的 230 个键，属代码变更且会让已发布 id 变化） | **甲**（本表已按甲写） |
| **P2** | id 命名法 | 仓库现状全小写（`file.open`）；PRD §12.2 的示例却是驼峰（`exercise.insert` / `table.insertRow`）。两者不能混用 | 本表统一 **snake_case**（与插件命令 `plugin.<id>.<name>` 的既有风格一致）；若产品要驼峰，需一次性定死并重打这 50 条 |
| **P3** | 快捷键冲突 | ① 命令面板：PRD 附录 D.1 写 **⌘K**，D-20 写 **Ctrl/Cmd+Shift+P**——本表按 D-20（更新的裁决）；② `file.page_setup` 若给 ⇧⌘P 会与命令面板撞，故留空；③ 插件命令快捷键"冲突时插件让路"（`plugin-spec.md` §8.1）已定，但内置命令之间谁优先没有表 | 本表只给唯一值、不重复占用；冲突裁决要产品/交互定 |
| **P4** | 3 条"未实现"是否留在本批 | `file.print` / `file.print_preview`（M2）、`file.export.docx`（M7 冻结窗口）本批**只起名不排实现**。甲：保留（占本批 3 个名额，界面灰显但可搜到）；乙：移到 M2 再起名，本批换 3 条可近期实现的（如 `view.fit_width`） | **甲**（D-08 的口径是"起名"不是"实现"） |
| **P5** | 五语言标题 | 本表只给中文；五语文案要另起翻译/审校。`file.new`/`file.save`/`text.bold`/`view.command_palette` 四条的**壳文案**已有真键，但**命令标题键**（`{id}.title`）仍要新建 | 中文定稿后一次性翻五语，避免二次返工 |
| **P6** | 20 条核心快捷键的选取 | 本表按高频选了 20 条（★）。D-20 只说"先做 20 条"，没给名单；产品若增减，本表相应改 ★ | 以 §0 的 20 条为准（待审） |
| **P7** | `file.save` 的写回通道 | 今天 `.mta` 只有读（`mtafile.rs::open`），没有写回；`file.save`/`save_as`/`save_all` 三条都依赖它。是随编辑闭环一起做，还是先做只读版"另存为导出"？ | 随编辑闭环（T-E6 之后）；本批只起名 |

---

## 8. 与既有文档的交叉引用（改一处要回看的地方）

| 你在改 | 必须同时看 | 为什么 |
|---|---|---|
| 本表的 id/标题/快捷键 | `crates/matia-presenter/src/commands.rs`、`crates/matia-i18n/build.rs`、五份 `crates/matia-i18n/i18n/*.toml` | 三处是硬关联（`{id}.title`、230 计数护栏、键集合五份相等） |
| 230 表结构（分组/条数） | PRD v2.0 §12.3、`docs/dev/standards/03-platform.md` 的 STD-P08 | 总数钉死、三端一致 |
| 命令面板与快捷键 | 台账 D-20、PRD 附录 D.1 | 快捷键口径有两处，见 P3 |
| 插件命令/菜单 | [`plugin-spec.md`](plugin-spec.md) §8.1、[`plugin-ui-extension.md`](plugin-ui-extension.md) | 插件命令独立命名空间，不占内置 230 |
| 命令能否执行（handler） | [`desktop-shell.md`](desktop-shell.md)、[`editing-layer-spec.md`](editing-layer-spec.md) | 桌面壳 v0 只读；编辑闭环任务在 T-E1…T-E7 |
