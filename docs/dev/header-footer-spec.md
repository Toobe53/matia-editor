# 页眉页脚规格（TD-16 收口）

> **状态**：规格（**技术决策**，参数来自 D-20 第 16 条与 `docs/dev/content-format-rules.md` §4）。
> 实现任务：T-077（页眉页脚 v1）。关闭 TD-16 的"奇偶页眉需 Section 字段规格"缺口：
> v1 **不引入 Section 字段**——章名按"该页之前最近的 Heading1"派生（页是重排后的派生量，章名同理），
> 章节字段留 M2（用户显式分节）。

## 1. 参数（D-20 第 16 条）

| 项 | 值 |
|---|---|
| 字号 | **9pt**（9000 milli） |
| 页眉位置 | 版心顶部之上的页边距区域，水平居中；基线距版心顶 = −(页边距 × 0.6)（round 到 milli） |
| 页脚位置 | 版心底部之下的页边距区域；基线距版心底 = +(页边距 × 0.6) |
| 奇数页（1-based）页眉 | **当前章名** = 该页之前（含该页）最近的 `Heading` level 1 的标题文本（**去掉自动编号前缀**：去掉开头的 `数字[.数字]*` + 全角空格） |
| 偶数页（1-based）页眉 | **书名** = 文档标题（从容器 manifest 的 `title` 读；无标题则空 → 不印） |
| 页脚 | 页码在**外侧**：奇数页右对齐版心右缘，偶数页左对齐版心左缘；只印页码数字（不印"第 x 页"） |
| 目录页 | **印页眉**，**不印页脚页码**（目录页 = 该页含 TOC 生成块） |
| 首页 | 与其它页同规则（v1 不做"首页不印"） |

## 2. 通道与默认行为

- 新增 `PageItem::Furniture(Block)`：承载页眉/页脚的一行文字（`Block` 复用文本流结构，但**不参与分页、
  不进 `Page.blocks`、不进编辑/命中/文本层正文序列**；渲染器从 `items` 通道画它）。
- `layout_with_options` 通过 `LayoutOptions.furniture` 接收 `FurnitureOpts { doc_title, enabled }`。
  直接调用 `layout()` 时不产 Furniture。
- D5：`matia build` 默认开启页眉页脚，书名取容器 manifest 的 `title`。`--no-headers` 关闭，
  `--headers` 兼容旧命令，可显式开启。两个开关都传时以最后一个为准。
- 桌面 v1 在 `ui.conf` 缺少 `headers` 行时默认开启，兼容旧文件中的 `headers=1`。
  只有显式关闭才写 `headers=0`。画布与 PDF 导出共用该配置。
- `matia typeset` 使用纯文本讲义和演示稿入口，沿用原有输出契约。
- 页眉/页脚**不占版心高**（在页边距里），不影响正文分页/孤寡行/浮动体；只影响渲染与文本抽取的
  "页眉页脚序列"（导出文本层可选择不含 furniture——v1 不并入正文文本层，单独在渲染层画）。
- 渲染：PDF 在页内容流画文字（既有 Type0/Type3 字形路径，坐标经 `to_pdf_space`）；SVG `<text>`
  （坐标 pt；若既有 SVG 文本方案是 path/字形，按既有方式）；HTML 绝对定位 `<div>`/`<span>`；
  GUI 光栅器画 Furniture 字形（与正文同一字形绘制路径，y 为负/超版心时不做内容裁剪）。
- R-11 门禁：`Furniture` 视为已支持（三格式 + GUI 都能画）；`Text`/`TableSlice` 仍 MT-4001。

## 3. 验收

- `cargo test -p matia-core --test headers_footers`（名字必须含）：
  - `test_header_odd_even_text`：3 页文档（跨章）→ 奇数页页眉 == 当前章名（去编号）、偶数页 == 书名；
    内容等式逐页断言。
  - `test_footer_page_number_outer`：奇数页页码右对齐（x 右缘 == 版心右缘）、偶数页左对齐（x 左缘 == 版心左缘）、
    字号 9pt、文本 == "n"。
  - `test_toc_page_has_header_without_footer_number`：含 TOC 页 → 有页眉、无页脚页码。
  - `test_furniture_not_in_content_blocks`：Furniture 只出现在 `Page.items`，`Page.blocks` 与
    `LayoutResult` 契约不变（逐字段对比无 furniture 入口）。
  - `test_furniture_does_not_change_pagination`：同一文档开/关页眉页脚 → 页数、每页 blocks/items(Rule/Image)
    与正文几何逐字段相同（只有 Furniture 新增）。
  - 负控制：无标题文档（doc_title=None）→ 偶数页不印页眉，不 panic。
- `matia build --no-headers` 的产物与旧生产入口对照，PDF 逐字节相同且无 9pt 页眉页脚字形。
  默认态与显式开启的产物一致，开关前后页数、正文块数和正文字形数相同。
- `tools/api-surface.txt` 登记新增 pub（R8 也扫 `pub(crate)`）。

## 4. 明确不做（v1）

- 用户自定义页眉页脚内容/位置/字体；Section/分节符级页眉；首页不同；页眉横线装饰；
  页码格式（罗马/中文数字）；"第 x 页 共 y 页"。
