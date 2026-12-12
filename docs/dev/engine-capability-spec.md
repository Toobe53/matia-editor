# 引擎能力实现规格（engine-capability-spec）

> **这份文件解决什么**：把"引擎能做到什么、做不到什么、每条边界的**技术根因**"写成**可执行的实现规格**。
> 供后续 agent 照着写代码，不是散文。
>
> **基线**：`git rev-parse --short HEAD` = `a99f4a1`（2026-12-12 18:00，`crates/` 46 个 `.rs` / 12285 行 / 158 个 `#[test]`）。
> `target/release/matia-cli`（built 17:40，晚于全部源文件）为本文件全部实测的执行体。
>
> **硬约束（继承）**：不推翻现有结构，只做增量扩展。每条结论都给出文件:行。
> 写不出可机检判据的，在 §7 明写"需先补规格"，本文**不发明**阈值。

> ## ⚠️ 2026-12-12 架构转向（本篇已按此改写，读前必看）
>
> 老板拍板两项（原文 `docs/adr/0018-adopt-harfbuzz.md`、`docs/adr/0019-plugin-engine.md`）：
> 1. **shaping 改用 HarfBuzz**，不再自研。本文 **§3.4 原来的"永远不做"6 项全部作废**，
>    改为"**由 HarfBuzz 提供**"，接法见 **§3.3（6 项改造，逐文件+签名+验收判据）**。
> 2. **插件引擎立项**，定位为项目最核心的差异化能力。对引擎侧的接口要求见 **§9**。
>
> **口径**：本文所有"能/不能"仍是**今天的实测**（`grep`/`cargo test` 可复算）。
> HarfBuzz 与插件引擎**都还没有一行代码**——本文只写"已决定采用 + 怎么接 + 判据"，
> **不写"已支持"**。判断"改了没有"的唯一方法：`grep -rn 'harfbuzz\|harfrust\|rustybuzz' crates/ --include=*.rs`
> 与 `ls crates/matia-plugin`（今天分别是 0 命中 / 不存在）。
>
> 仍然不变：排版算法自研（KP 断行、分页、禁则、网格）、长度定点（`Length(i32)`，1/1000pt）、输出契约。

---

## 0. 实测证据表（本文所有数字的来源）

每条结论后面标 `[E-n]`，对应下表的一行；`n` 与命令一一对应，可独立复跑。

| # | 命令 | 观测值 | 用途 |
|---|---|---|---|
| **E-1** | `target/release/matia-cli typeset docs/sample/lesson-3p.txt --font assets/fonts/SourceHanSerifSC-Regular.otf --outdir /tmp/o` | 3 页 / 4848 字形；PDF 5,472,783 B（**1.82 MB/页**）；内容流占 98.7%（5,400,811 B）；575 个唯一字形（CharProc 仅 `d0`）；4848 字形实例；1114 B/实例；175,647 条路径算子 | §4 |
| **E-2** | `python3` 对 E-1 的 PDF 逐对象 `zlib.compress(…,9)` | 全对象 5,450,409 → 1,685,178 B（3.23×）；单页 1,816,803 → 561,726 B | §4.2 |
| **E-3** | `fontTools.subset` 取样张 577 个 gid，`layout_features=[]`、去 `BASE/VORG/vhea/vmtx/GSUB/GPOS/GDEF` | 子集 OTF **145,880 B**（flate 122,492）；裸 `CFF ` 表 137,814 B；charstrings 578 个共 105,138 B | §4.3 |
| **E-4** | `for S in 40 120 200; do matia-cli bench --font … --size $S --rounds 5; done` | 3 页 1 ms / 9 页 3 ms / 14 页 4 ms → **layout ≈ 0.29 ms/页**（预算 30 ms/页，已达标 100×） | §4.1 |
| **E-5** | `matia-cli typeset` 计时（3 页 4848 字形 250–260 ms；9 页 5355 字形 360–490 ms） | 导出（三形态合计）≈ **50–70 µs/字形**；密集页 ≈ 84 ms/页 | §4.1 |
| **E-6** | `printf '短文本测试。' > s.txt; matia typeset s.txt --size 200` | **挂死**（N=5/6 字符）；N≤4 正常。`sample(1)` 显示热点全在 `layout_blocks_at` | §2.5 |
| **E-7** | `printf '中文 测试' \| '中文　测试' \| '中文\t测试'` 三份 typeset | 三份 PDF **内容流 sha256 相同**（`01be880c7153c643`，5544 B）→ U+0020 ≡ U+3000 ≡ TAB（都是 0.25 em 胶） | §3.2 |
| **E-8** | `printf '中文😀测试'` → typeset | 4 字形（输入 5 个码位），**无 MT-3003、无警告** | §3.2 |
| **E-9** | 216 字符拉丁词表 typeset → `pdftotext -layout` | `typesett/ing`、`justi/fication`、`typo/graphy` → **词内断行** | §3.2 |
| **E-10** | 三节点 `content.canonical` → `matia build`：① `Document > Paragraph > Text` ② **`docs/mta-spec.md` §3 的示例结构** `Document > Section > Heading > Text` | ① 2 块 / 10 字形 / `pdftotext` 出现**两次**`这是一段话`；② 2 块 / 6 字形 / **`第一章` 出现两次** → 公开规范的示例文档本身就双排 | §1.3、§6 |
| **E-11** | 只含 `content.json` 的 spec 合规 `.mta` → `matia build` | `MT-1001 无法读取 content.canonical：找不到条目` | §1.2 |
| **E-12** | 同上但 `ZIP_DEFLATED` → `matia build` | `MT-1001 … 条目为压缩存储（当前只支持 STORE）` | §1.2 |
| **E-13** | `matia build bench/b1-stress-book/book.mta` | `MT-1005 unsupported feature: crossref`（2363 节点、**18 类**、`features_required` 8 项） | §1、§2 |
| **E-14** | `grep -rn props crates/` | **0 命中**：`doc::Node`（`doc/mod.rs:10-22`）没有 `props` 字段 | §1.2 |
| **E-15** | `grep -o 'TD-[0-9]*' docs/tech-debt.md \| sort -u` | 台账只有 01–05,09,11–13,15–19；`TD-06/07/08/10` 在 `tools/dead-code-allowlist.txt` 里被引用但台账无条目；**`TD-20` 全仓 0 命中** | §5.4 |

---

## 1. 节点类型支持矩阵

### 1.1 "现状"的三种取值（互斥）

| 记号 | 含义 | 判据 |
|---|---|---|
| **已排** | pass 1 真的产出了一个行盒，字形进了 PDF 文本层 | `layout.rs:293-297` 的 match 命中 |
| **已排\*** | 产出盒但**语义错**（已有实测缺陷） | 见 §1.3 |
| **丢** | 节点进 `Tree` 但 pass 1 不认，内容不进版面 | E-13 的丢弃清单 |
| **容** | 纯容器，本就不该产盒（不产盒是正确行为） | `layout.rs:296` 的 `_ => continue` |

### 1.2 矩阵的前置条件（为什么很多行卡在同一处）

在写逐节点方案之前，必须先承认三个**通道级**缺口——它们不属于任何单个节点，但卡住 30+ 行：

| 缺口 | 事实 | 证据 |
|---|---|---|
| **P1 `props` 通道不存在** | `doc::Node { id, kind, parent, unknown, text }`，**没有 `props`**；canonical 序列化固定 5 列（`doc/mod.rs:39-60`）。而 `mta-spec §3` 要求"`props` 中未定义字段保留，不得剔除"。→ 表格的 `colspan`、`Heading` 的 `level`、`Link` 的 URI、`Section` 的 `columns` **全部丢失** | E-14 |
| **P2 `content.json` 读不了** | 引擎只读私有条目 `content.canonical`（`cli/src/main.rs:107,210,292`），**全仓 0 个 JSON 解析器**。规范 §1 把 `content.json` 列为**必需**条目 → 第三方按公开规范写的 `.mta` **打不开** | E-11、E-12 |
| **P3 盒的种类只有一种** | `BlockKind` 只有 2 个变体（`layout.rs:130-135`），`BuiltBlock` 只有 `lines` 一种内容（`build.rs:41-58`），`Page` 只有 `blocks` 一种槽位（`layout.rs:253-259`）→ 定高盒（Rule/图/公式）、表格、浮动体**没有落脚点** | 文件:行 |

> 另一个通道级事实：`.mta` 只支持 **STORE** 压缩（E-12），而规范 §1 写的是"推荐 DEFLATE"。
> 这一条与 P2 是两个独立的规范违背，修法不同（一个补解析器，一个补解压路径）。

**前置代号表**（矩阵"卡在哪"列用到的全部代号；同一节点可被多个前置卡住，§1.5 只记第一个）：

| 代号 | 前置是什么 | 属于 |
|---|---|---|
| **P1** | `Node.props` 通道（读 + 写 + canonical 列扩展） | `doc` |
| **P2** | `content.json` 解析器 + DEFLATE 解压 | `doc` + `cli` |
| **P3** | 盒的和类型：`BuiltItem` / `Footprint` / `PageCursor` / `PageItem`（§6.1-6.3） | `layout` |
| **P4** | 多字面（Bold / Italic / Mono 的 `FontRef` + 度量） | `doc` + `layout/build` |
| **P5** | 注区（页底注文本 + 两 pass 收敛） | `layout/stack` |
| **P6** | 资源管线（`resources/**` 位图/矢量） | `doc` + `render` |
| **P7** | 内容模型裁决（字段定义、映射、寻址） | 产品 + 架构 |
| **P8** | 公式管线（`ratex-layout` + ADR-0014 边界量化） | 新 crate |
| **P9** | 目录/页码两 pass 不动点 | `layout/stack` |
| **P10** | 分栏模型（栏宽/栏高/栏平衡） | `layout` |
| **P11** | 修订模型（TrackedChange） | `doc` + `presenter` |
| **§2.5** | 事务化回滚（跨页表、脚注区、浮动体都依赖它） | `layout/stack` |

### 1.3 完整矩阵

> 覆盖 `Matia-产品需求文档-v2.0.md` §5.2 枚举的全部节点。**该表自称"共 40 种"，实际枚举 55 种**（见 §7-①）。
> 「pass1 盒」写的是**必须产出什么**；「pass2 分页」写的是**要不要特殊规则**（`—` = 走今天的分页判据，不新增）。
> 工作量：**S** ≤ 100 行且 0 新依赖；**M** ≤ 400 行或 1 个新文件；**L** > 400 行或需新数据结构；**XL** 需新 crate / 新 ADR / 跨 crate 接口变更。
>
> **2026-12-12 转向对本矩阵的影响**：本表按**节点类型**分类，shaping 能力不在行内；
> 受 HarfBuzz 影响的是"行内文字怎么变成字形"这一层，逐行影响见 **§1.7**。
> **本表里没有任何一行因为转向而工作量为 0**——HarfBuzz 只解锁"字形整形"，不解锁"节点排版"。

#### 结构（6）

| 节点 | 现状 | pass1 盒 | pass2 分页 | 要支持需要什么 | 卡在哪 | 工作量 |
|---|---|---|---|---|---|---|
| `Document` | 容 | 无 | — | 无（根本不该产盒） | — | **0** |
| `Section` | 容 | 无（`columns=1`）；`columns≥2` 需栏容器 | 栏平衡（`balance_columns` 在 `page/mod.rs:118` 已有，未接线） | `columns` 从 `props` 读 | **P1** + 分栏模型 | S / **L**（分栏） |
| `Chapter` | 丢 | 分章标题盒（= `Heading1` + 章号）| `—` | 组盒表加一行（`layout.rs:293`）；章首页起新页 | — | **S** |
| `Heading(n)` | 已排\* | 行盒，**但 level 被丢**：`paragraphs()` 只判 `"Heading"`，全部当 `Heading1`（`layout.rs:294`）→ 三级标题同字号 | `—` | `props.level` → 3 个 `BlockKind` 变体 + 3 组 `KindMetrics` | **P1** | **S** |
| `Paragraph` | 已排 | 行盒 | `para_split_allowed(total, at, 2, 2)`（`stack.rs:108`） | 无 | — | 0 |
| `SubDocument` | 丢 | 无盒，**展开**其子节点到当前流 | 继承父页 | 跨文档合并：`Tree` 需要 `import(other)` 且 id 前缀不撞 | 需内容模型裁决（id 空间） | **M** |

#### 行内（9）

> 行内节点的现状是**同一个根因**：`paragraphs()` 逐节点扫描，`Text` 既被当成块级类（`layout.rs:295`），父节点又聚合子节点 text（`layout.rs:299-309`）→ **同一段文字排两遍**（E-10）。

| 节点 | 现状 | pass1 盒 | pass2 分页 | 要支持需要什么 | 卡在哪 | 工作量 |
|---|---|---|---|---|---|---|
| `Text` | 已排\* | **不该独立成盒**：它是父块的行内片段 | — | 组盒表把 `Text` 判为**行内**：只有"父节点不是行盒类"时才提升为块（今天无条件对 4 类都提升）| — | **S** |
| `Emphasis` | 丢 | 无独立盒：行内样式通道（斜体）| — | 需要**第二个字面**（Italic）→ `FontRef` 单例假设（`build_blocks(font: &FontRef)`，`build.rs:171`）被打破 | **P4**（多字面） | **M** |
| `Strong` | 丢 | 同上（Bold 字面）| — | 同上 | **P4** | **M** |
| `Code`（行内） | 丢 | 行内：等宽字面 + 0.5 em 胶 | — | 等宽字面必须嵌入，否则宽度错 | **P4** | **M** |
| `Link` | 丢 | 行内：文字 + `/Annots` | — | URI 在 `props` → **P1**；PDF 要发 `/Link` 注解（`render/pdf.rs` 无注解支持） | **P1** + 渲染器 | **M** |
| `Math(inline)` | 丢 | 行内定高盒（w/h/depth，`RatexBox` 量化） | 不可断（PRD §10.1）| `ratex-layout` 产出 f64 → 边界量化（**ADR-0014 已定规则**：`Length::from_milli(round(x*1000.0))`） | **P8**（公式管线） | **L** |
| `FootnoteRef` | 丢 | 行内上标号（缩小字号 + 抬升基线） | 号与注必须同页 → **反向约束分页** | 注区 + 两 pass 收敛（页码/注号都要重排后才知道） | **P5**（注区） | **L** |
| `CrossRef` | 丢 | 行内（同 `Text`）| — | 引用寻址（`props.target` vs `ref-` 前缀）未裁决 | **P7**（TD-18） | **M** |
| `IndexMark` | 丢 | 无盒（零宽锚点） | — | 索引区 + 排序规则 | **P7** | **M** |

#### 块级（6）

| 节点 | 现状 | pass1 盒 | pass2 分页 | 要支持需要什么 | 卡在哪 | 工作量 |
|---|---|---|---|---|---|---|
| `MathBlock` | 丢 | 定高盒（`h`/`depth` 来自 ratex，量化后） | 原子盒，**不切**（超页 → `MT-2003`）| 同 `Math(inline)` + `PageItem::Math` | **P8** + **P3** | **L** |
| `List(ul/ol)` | 丢 | 每个项 = 行盒 + 悬挂缩进；标记（•/1.）占固定宽 | 项间不拆（`total_at` 按项计）| 缩进参数（`PageSetup` 无缩进字段，`content_width()` 是常量）→ 需 `Measure { width, indent, right }` | **P3** + `PageSetup` 扩展（走 §32） | **M** |
| `Quote` | 丢 | 行盒 + 左右各缩进 2em | 同段落 | 同上（缩进通道） | **P3** | **M** |
| `CodeBlock` | 丢 | 逐行等宽行盒；不折行，超宽走 `emergency_breaks` 已有兜底 | 行内不拆、块可跨页 | 等宽字面 + 缩进 | **P4** | **M** |
| `Rule` | 丢 | **零文本定高盒**（`height = 0`、`FixedPayload::Rule{thickness}`）| 原子，不切 | `BuiltItem::Fixed`（§6.1）+ `PageItem::Rule`（§6.3） | — | **S** |
| `MulticolumnBlock` | 丢 | 栏容器（内部再跑一遍 pass1→pass2，栏宽 = 版心宽/列数）| **栏内分页 + 栏平衡** | 递归布局 + `balance_columns` 接线 + 栏高预算 | **P10**（分栏模型）| **L** |

#### 表格（5）

| 节点 | 现状 | pass1 盒 | pass2 分页 | 要支持需要什么 | 卡在哪 | 工作量 |
|---|---|---|---|---|---|---|
| `Table` | 丢 | `TableBox { rows: Vec<TableRowBox> }`，行高 = max(单元格高)，列宽 = 内容宽 / 列数（列宽算法：先 max-内容，再按比例压到版心）| **跨页表**：`table_split_allowed(rows, at, min_side)`（`page/mod.rs:19` 已有，未接线）；片间重印表头 | `BuiltItem::Table` + `PageItem::TableSlice` + 跨页回滚（§2.5） | **P3 + §2.5 + P1**（span/对齐）| **L** |
| `TableRow` | 丢 | 表盒内部结构，不单独产盒 | 行是表的**可分单位** | 同上 | 随 `Table` | **L** |
| `TableCell` | 丢 | `Vec<BuiltBlock>`（单元格内可多段） | 单元格**不跨页** | `colspan/rowspan` 在 `props`；跨页时 rowspan 单元格要切开 → **禁止**（跨页表不允许 rowspan）| **P1** | **L** |
| `TableCaption` | 丢 | 行盒 + 与表**绑定**（`Table { caption }`）| 同页约束：`page(caption) == page(table 首片)` | 绑定关系不是文档顺序能推出来的（题注可能在前也可能在后）| **P1** + 版式裁决 | **M** |
| `TableNote` | 丢 | 小字号行盒（"注：…"），挂在表下 | 与表末片同页 | 表脚注独立字号 → `KindMetrics` 加一档 | **P1** | **M** |

#### 图（5）

| 节点 | 现状 | pass1 盒 | pass2 分页 | 要支持需要什么 | 卡在哪 | 工作量 |
|---|---|---|---|---|---|---|
| `Figure` | 丢 | 定高盒（宽高比自适应版心宽）| 原子，不切；跨页则整体下移 | 资源管线（`resources/**`）+ `PageItem::Image` | **P6**（资源）| **L** |
| `FigureCaption` | 丢 | 行盒 + 与图绑定 | 同页且相邻（`docs/verify/page.verify.md:29` 已写死判据）| 同 `TableCaption` | **P1** | **M** |
| `VectorGraphic` | 丢 | 定高盒 + 路径算子（走 `PathCmd`，`outline.rs:25-36` 已有）| 原子 | 矢量资源解析（SVG path → `PathCmd`）| **P6** | **L** |
| `Image(bitmap)` | 丢 | 定高盒 | 原子 | PDF 需 `/XObject /Image` + DCT/Flate 编码；三形态各一套 | **P6** | **M** |
| `FigureGroup` | 丢 | 子图容器：n 个子图横向排 + 一个总题注 | 整组原子 | `FigureSub`（b1 自造）与 `FigureGroup` 的映射未裁决 | **P7**（TD-17）| **L** |

#### 引用（8）

| 节点 | 现状 | pass1 盒 | pass2 分页 | 要支持需要什么 | 卡在哪 | 工作量 |
|---|---|---|---|---|---|---|
| `Footnote` | 丢 | **注区行盒**（页底，独立字号/行距）| **反向约束**：注区占高由本页有多少引用决定 → 需要"先排正文再放注、放不下就把正文最后一行退回"的**回滚** | 回滚语义（§2.5）+ 注区高度预算 | **P5** + §2.5 | **L** |
| `Endnote` | 丢 | 尾注区（章末/书末）| 无（章末页）| 章边界识别 | **P5** | **L** |
| `Citation` | 丢 | 行内 `[1]` | — | 编号分配（按出现顺序）+ 寻址 | **P7** | **M** |
| `BibEntry` | 丢 | 悬挂缩进行盒（参考文献表）| 同段落 | 排序规则（`props`）| **P1** | **M** |
| `CrossRefTarget` | 丢 | **无盒**（零宽锚点）| — | 只需登记 `(id → 页, y)` | — | **S** |
| `TOC` | 丢 | 行盒（条目 = 标题文字 + 引导点 + 页码）| **两 pass 收敛**：页码依赖最终分页，分页又依赖目录长度 | 迭代到不动点（次数上限未定 → §7-⑦）；`TocEntry.page` 口径已在 `docs/verify/page.verify.md:21` 钉死 | **P9** | **L** |
| `FigureList` | 丢 | 同 `TOC`（按 `Figure` 生成）| 同 `TOC` | 同上 | **P9** | **M** |
| `TableList` | 丢 | 同 `TOC` | 同 `TOC` | 同上 | **P9** | **M** |

#### 页面（6）

| 节点 | 现状 | pass1 盒 | pass2 分页 | 要支持需要什么 | 卡在哪 | 工作量 |
|---|---|---|---|---|---|---|
| `PageBreak` | 丢 | 定高 0 盒 + **强制换页标记** | 强制：`at_page_start = true` + 立刻 close（`stack.rs:126-132` 已有骨架）| `BuiltItem::Fixed` + `force_break: bool` | — | **S** |
| `ColumnBreak` | 丢 | 同上，但进下一栏 | 栏内换栏 | 分栏模型 | **P10** | **L** |
| `Header` | 丢 | **页边盒**（不占版心）| 每页顶部，需页边距预算（`PageSetup.margin` 是四边同值，`layout.rs:32-33`）| 页眉区 + 奇偶页不同（`header_odd/even` 无字段定义 → TD-16）| **P7** | **M** |
| `Footer` | 丢 | 页边盒（版心底）| 同上 | 同上 | **P7** | **M** |
| `PageNumber` | 丢 | 页脚/页眉内的行盒 | 需分页结果 | **P9**（两 pass 收敛）+ `start_parity` 插空白页 | **P9** | **M** |
| `Watermark` | 丢 | 无盒（**背景层**）| — | 渲染器层：PDF 要做 `/OCG` 或提前绘制；三形态各一套 | **P7**（分层裁决）+ 渲染器 | **M** |

#### 题库（8）

| 节点 | 现状 | pass1 盒 | pass2 分页 | 要支持需要什么 | 卡在哪 | 工作量 |
|---|---|---|---|---|---|---|
| `ExerciseSet` | 丢 | 题组容器（标题 + 编号前缀 + 多个题）| 题组**不跨页**（"练习"类版式的惯例）| 组内 item 的 id 引用 | **P1** + 版式裁决 | **M** |
| `Exercise` | 已排 | 行盒（当 `Paragraph`，`layout.rs:295`）| 同段落 | 编号/分值在 `props`；题干/选项是子节点 → 受 E-10 影响**会重复排** | **P1** | **S**（去重）+ M（样式） |
| `ExerciseStem` | 丢 | 行盒（题号 + 题干）| 同段落 | 组盒表加一行 | — | **S** |
| `ExerciseOption` | 丢 | 行盒 + 选项标记（A. B. C.）+ 悬挂缩进 | 选项**不跨页**（一题的选项同页）| 选项分组 + 缩进通道 | **P3** | **S**（无缩进）/ M（有缩进）|
| `ExerciseAnswer` | 丢 | 小字号行盒（"【答案】…"）| 与题同页 | 字号档 | — | **S** |
| `ExerciseSolution` | 丢 | 行盒（"【解析】…"可跨页）| 同段落 | — | — | **S** |
| `ExerciseTag` | 丢 | 行内标记（小字方框）| — | 可先当行内 `Text` | — | **S** |
| `ExerciseScore` | 丢 | 行内（"（5 分）"）| — | 可先当行内 `Text` | — | **S** |

#### 批注（2）

| 节点 | 现状 | pass1 盒 | pass2 分页 | 要支持需要什么 | 卡在哪 | 工作量 |
|---|---|---|---|---|---|---|
| `Comment` | 丢 | **无盒**（不参与排版；批注文本不印在纸上）| — | 显式忽略 + 序列化保留（今天"丢"是**不声明**的丢，需要 `SUPPORTED_FEATURES` 语义化：`comment` 不在 `features_required` 里则不影响打开）| — | **S** |
| `TrackedChange` | 丢 | 无盒（按"接受全部"渲染）| — | 修订模型（插入/删除/替换 + 作者 + 时间）| **P11**（M5 才启用，PRD §5.2）| **XL** |

### 1.4 计数（回答"多少类可做/需前置"）

| 分类 | 数量 | 明细 |
|---|---|---|
| **A 已正确支持** | **4** | `Document`（容器）、`Section`（容器，`columns=1`）、`Paragraph`、`Exercise` |
| **B 立刻可做**（工作量 S 且前置为空） | **12** | `Text`（修重复排，E-10）、`Chapter`、`Rule`、`PageBreak`、`CrossRefTarget`、`ExerciseStem`、`ExerciseOption`（无缩进版）、`ExerciseAnswer`、`ExerciseSolution`、`ExerciseTag`、`ExerciseScore`、`Comment` |
| **C 需要前置** | **39** | 其余（含 `Heading`——`level` 在 `props` 里，见 P1）|
| **合计** | **55** | = PRD §5.2 **实际枚举**数（不是它自称的 40，见 §7-①）|

> `B` 里 8 条（`ExerciseStem/Option/Answer/Solution/Tag/Score/Chapter/Rule/PageBreak/CrossRefTarget/Comment` 中的多数）
> 能"立刻做"的共同原因是：它们**只需要一个行盒或一个零文本定高盒**，而今天的 `BuiltBlock` + `FixedBox`（§6.1）就够用。
> 唯一需要先改代码的是 `Text`（今天是**错的**，不是缺的）。

### 1.5 39 类"需前置"按前置聚类（决定批次顺序）

> 每个节点只记**第一个**卡住它的前置（按下面的批次顺序算），所以列内相加 = 39。

```
P1  props 通道 .......................... 8 类
    Heading / Link / TableCell / TableCaption / TableNote / FigureCaption / BibEntry / ExerciseSet
P3  定高盒 + PageItem ................... 4 类
    List / Quote / Table / TableRow
P4  多字面（Bold/Italic/Mono） ........... 4 类
    Emphasis / Strong / Code / CodeBlock
P5  注区 ............................... 3 类
    FootnoteRef / Footnote / Endnote
P6  资源管线（resources/**） ............. 3 类
    Figure / VectorGraphic / Image
P7  内容模型裁决 ........................ 8 类
    SubDocument / CrossRef / IndexMark / FigureGroup / Citation / Header / Footer / Watermark
P8  公式管线（ratex + ADR-0014） ......... 2 类
    Math(inline) / MathBlock
P9  目录页码收敛（两 pass 不动点） ........ 4 类
    TOC / FigureList / TableList / PageNumber
P10 分栏模型 ............................ 2 类
    MulticolumnBlock / ColumnBreak
P11 修订模型（M5） ...................... 1 类
    TrackedChange
                                    ─────────
                                    合计 39
```

**批次顺序建议（依赖序，不按产品价值排）**：
`P2（能打开别人的文档）→ B 的 12 类 → P3 → P1 → §2.5 回滚 → 表格（随 P3）→ P5 → P8 → P9 → P6 → P7 → P10 → P11`。

三条排序理由：
1. **P2 必须最先**：今天连 spec 合规的 `.mta` 都打不开（E-11/E-12），任何验收都无从谈起。
2. **P3 是 4 类的公共地基**，且它只要求 `BuiltItem::Fixed` + `PageItem`（§6.1/§6.3），是纯增量、零 ADR。
3. **表格排在 §2.5 之后**：跨页表要"放不下 → 撤回 → 换页重试"，而今天的撤回不终止（E-6）。先把 §2.5 的事务化回滚做掉，表才不会变成第二个死循环。

### 1.6 组盒表的唯一入口（`§27 反例`的收敛）

`Matia-产品开发文档-v1.1.md` §27 写"节点类型 match 散落在 9 处，M4 拆分时一并收敛到 **1 个转换表**"。当前事实：

| 位置 | 现在做什么 | 收敛后 |
|---|---|---|
| `layout.rs:290-316` | `paragraphs()`：`kind.as_str()` → `BlockKind` | **改为**查 `NODE_TABLE` |
| `layout.rs:293-297` | 4 类白名单 + `_ => continue` | **删掉**（白名单移进表） |
| `cli/src/main.rs:407` | `if f[1] == "Heading"` | 保留（`verify --check rules` 的独立判据，不是排版的表）|

目标形态（**签名级，M4 剩余工作**）：

```rust
// layout.rs —— 唯一转换表：节点类型 → (盒种类, 是否容器, 是否行内, 需要哪些 props)
pub(crate) struct NodeRule {
    pub kind: BlockKind,      // 有盒的节点给具体 kind；容器/行内给 `None`
    pub box_kind: BoxClass,   // Lines | Fixed | Table | Float | Inline | Container | Anchor
    pub needs: &'static [Prop],  // 缺哪个 prop 就 MT-2004（新错误码，需分配）
}
pub(crate) fn rule_for(node_type: &str) -> Option<&'static NodeRule>;
```

判据：`grep -c '"Heading"\|"Paragraph"\|"Exercise"\|"Table"' crates/matia-core/src/layout*` 必须 ≤ 1（今天 4）。

---

### 1.7 shaping 解锁对矩阵的影响（逐行，2026-12-12）

**先纠正一个容易有的误解**：HarfBuzz 只把"文本 → 字形序列 + 位置"这一段做好。
**它不解锁任何一个节点类型的排版**——表格还是没盒、图还是没资源管线、公式还是没语义层。
所以 §1.3 的 55 行里**没有一行因为转向变成 0**。真正变化的是下面 4 行：

| 节点 | 转向后的变化 | 工作量变化 | 任务号 |
|---|---|---|---|
| `Paragraph`（已排） | **"已排"的判据多一条回归门**：同一段中文语料走 HarfBuzz 与走今天 cmap 路径，在无 kerning/连字的条件下**布局几何逐字节相同**（ADR-0018 验收第 2 条）。差一个 milli 就说明 26.6 换算出错 | 0（加门，不加功能） | T-21、T-22 |
| `Text`（行内片段，已排\*） | **契约被打破**：今天是"一字符 = 一 token = 一 Box"。连字让多个码点共用一个字形 → token 数 ≠ 字符数。`BreakToLine` 的行号空间要改成**簇下标**，并保留 `cluster→char` 映射给 ToUnicode | **S → M**（原表写 S 的那一行升级） | T-23 |
| `Section` | **必须新增一个属性位** `props.writing_mode`（`horizontal-tb` / `vertical-rl`）。这不是"新增节点类型"（不改 `format_version` 语义，只加 props 键），但 `props` 通道本身还不存在（**P1**）→ 竖排卡在 P1 + 坐标轴模型两处 | 竖排 **XL**（原 N-03 的"不做"变成"要做，但先解 P1"） | T-23、T-40 |
| `FootnoteRef` | 上标抬升量可由 HarfBuzz 的 `sups` 特性给出（替代手工"缩小字号 + 抬升基线"）。但注区与两 pass 收敛（**P5**）没解决，这一行仍是 L | 不变（**L**） | 不在本轮 |

> 结论一句话：**转向把"不可能"变成"可能"，但没有把任何一个"L"变成"S"。**
> 谁把 §1.3 的工作量按"shaping 有了"整体下调，谁的排期就是假的。

---

## 2. 五个结构纠缠点

> 前两条**已修**，本节把它们写成**冻结契约**并给出"不许改回去"的机械判据。
> 后三条给出方案 + 签名 + 验收测试。

### 2.1 `Block.top` 语义（已修，冻结）

**契约正文**（唯一来源 `layout.rs:185-209`，实现 `stack.rs:143-147`）：

```text
Block.top = lines[0].baseline − ascent(该块字号)
```

- **坐标系**：原点 = 版心左上、y 向下、定点 1/1000pt（ADR-0002）——与 `Line::baseline` 同系。
- **页内绝对坐标**：每页从版心顶重新起算；`fragment = 0,1,2…` 各带自己的 `top`。
- **换页不归零**：旧实现换页后恒为 0（提交 `f369d0e`），已修。
- 三条不变量（`crates/matia-core/tests/top_semantics.rs` 全称命题，不是抽样）：

| # | 不变量 | 测试里的形状 |
|---|---|---|
| 1 | `top ≤ lines[0].baseline`，且**等于** `baseline − ascent` | 逐块等式 |
| 2 | 同页按 `blocks` 顺序不重叠：`blocks[i].top ≥` 上一块末片段底（末行基线 + 该块 descent）| 跨块不等式 |
| 3 | 换页后片段 `top ≠ 0`，且 A4 正文必须 = `330` 毫点（`12416−12086`）| 钉死数值 |

- **为什么是 `基线 − ascent` 而不是另外两个候选**（`layout.rs:199-205`）：① 不用首行基线（浮动体/表格要的是**顶边**）；② 不用 `基线 − ascent − 行距上半份`（那会把 `line_height_permille` 这个**版式参数**掺进块几何，同一内容在书版与演示版下顶边不同，跨版式比较失效）。
- **消费者**：`crates/matia-core/examples/layout_dump.rs:25,28`（唯一读它的生产/示例代码，`tests/top_semantics.rs` 是唯一的断言方）+ 将来的浮动体/表格居中/跨页续接。**渲染器不读**（PDF/SVG/HTML 只按 `Line::baseline` 落笔，`render/pdf.rs:66-108`）→ 这条契约的修正**不改变任何产物字节**，这是它敢改的前提。

**"别改回去"的判据**：`git log -S 'frag_top' -- crates/matia-core/src/layout` 必须为空；`tests/top_semantics.rs` 三条断言必须全绿；`cargo test -p matia-core --test top_semantics` 是 PR 必跑项。

### 2.2 `BreakToLine` 契约（已修，冻结）

**问题背景**：M4 拆 pass 后，孤寡行判据的两个入参从"断点数"变成"行数"，两者只在"行号 ≡ 断点号"时相等。旧代码用一句 `debug_assert_eq!(lines.len(), breaks.len())` 钉着这条等号——**release 版没有它**，破了就把判据判到错的行上。

**契约**（`build.rs:60-156`）：

```rust
pub(crate) struct BreakToLine { prefix: Vec<usize>, lines: usize }
// prefix[k] = 前 k 个断点产出的行数；长度 = 断点数 + 1；prefix[0] == 0
// 记账同源：note_line()（产出行）/ note_empty()（零高度断点，行数原地不动）
pub(crate) fn total_lines(&self) -> usize;                    // pass 2 的 `total`
pub(crate) fn lines_before_break(&self, at: usize) -> usize;  // 越界夹到总行数
pub(crate) fn break_of_line(&self, line: usize) -> usize;     // 逆映射：取**最后**一个 prefix[k] ≤ line
pub(crate) fn split_point(&self, placed: usize) -> usize;     // = lines_before_break(break_of_line(placed))
```

四条性质：

| # | 性质 | 由什么保证 |
|---|---|---|
| 1 | `prefix[0] == 0` 且 `prefix[末] == lines.len()` | **构造**（`note_line` 是唯一 push 点，紧随 `lines.push`，`build.rs:285-291`）|
| 2 | `prefix` **单调不减**（零高度断点允许相邻相等）| 构造 |
| 3 | `split_point(i) == i`（往返恒等）| 构造；单元测试 `test_break_to_line_zero_height_break` 逐行钉 |
| 4 | 生产语料上 `prefix` **严格递增**（每断点恰好一行）| **实测**，不是前提：`tests/break_index_invariant.rs` 从公开 API 独立复算；`build.rs:579-635` 钉死 `(25 块, 119 行)` |

**pass 2 的唯一换算入口**：`stack.rs:105` `let split = b.break_to_line.split_point(bi);`，`total` 取 `total_lines()`（`stack.rs:88`，**不是** `b.lines.len()`）。判据：`grep -n 'lines.len()' crates/matia-core/src/layout/stack.rs` 必须为 0。

**与 §2.5 的关系**：`split_point` 是"行号 → 断点空间"的换算；§2.5 的回滚是"行号空间"的记账。两者不冲突：回滚改的是 `bi`（行号），换算仍走 `split_point`。

### 2.3 `page_empty` 靠"页上有没有已收口的块"观察 → 换成显式 `PageCursor`

**现状与根因**（`stack.rs:80,91,97,120,130,150,155`）：

```rust
let mut page_has_block = false;   // :80  只在"块末收进页"时置 true（:156）
let mut frag_lines = 0usize;      // :91  注释说"本片段已收进本页的行数"
let page_empty = !page_has_block && frag_lines == 0;   // :97
if baseline + m.descent > setup.content_height() && !page_empty { … }  // :98
```

三处失真，**全部可机检**：

| # | 失真 | 证据 | 后果 |
|---|---|---|---|
| 1 | `frag_lines` **换页时从不归零**（全文件只在 `:91` 初始化、`:122` 自减、`:150` 自增，**没有 `= 0`**）| `grep -n frag_lines stack.rs` | `page_empty` 对"已跨过页的块"永远为假 |
| 2 | `page_has_block` 只在**块末**置真（`:155-157`），块进行中恒为假 | 同上 | "页上已有本块前几行"**不被计为已占用** |
| 3 | 判据只看"有没有块"，不看"占了多少高" | `:98` | 表格/脚注/浮动体**占高度但不产生 `Block`** 时，页面被判定为空 → 溢出检查被跳过 → 内容冲出页面底部 |

第 1 条直接反噬成 **E-6 的死循环**：块跨页后 `page_empty` 永久为假，若首个留存行本身就超版心（`--size≥200` 时单行含行距 > 版心高），则"放不下 → 换页 → 还是放不下"无限循环。

**方案：把"观察"换成"记账"。** 一个结构，三个字段，一个判据函数：

```rust
/// 一页的占用状态。pass 2 的**唯一**分页依据（取代 stack.rs:80,91,97 的三处内联观察）。
pub(crate) struct PageCursor {
    /// 已占用高度：从版心顶量到最后一个占位物的**底边**（含段后距）
    used: Length,
    /// 页上是否已有任何占位物：行 / 表 / 图 / 公式 / 分隔线 / 脚注区 / 浮动体。
    /// **由每个放置动作置真**，不由"块是否收口"推断。
    has_content: bool,
    /// 本片段已收进**本页**的行数（跨页时归零 —— 修 E-6）
    frag_lines: usize,
    /// 本块跨页片段号（跨页时 +1，与 `Block::fragment` 同源）
    fragment: u16,
}

impl PageCursor {
    fn open_page(&mut self)   { self.used = Length::ZERO; self.has_content = false; self.frag_lines = 0; }
    /// **唯一**的放置记账点。任何占高不超过这里：放行盒、放表片、放图、放分隔线、放注区。
    fn advance(&mut self, h: Length) { self.used += h; self.has_content = true; }
    /// 本行/盒的底边是否越过版心（负数已由 `Length` 定义域保证）
    fn overflows(&self, item_bottom: Length, content_height: Length) -> bool {
        item_bottom > content_height && self.has_content
    }
}
```

规则：
1. **`page_empty` 这个名字消失**。需要它的两个地方分别读 `!pc.has_content`（能不能靠换页解决）与 `pc.frag_lines`（孤寡行判据）。
2. **每个占位动作必须调一次 `advance`**，包括"不产行"的（`PageItem::Rule`/`TableSlice`/`Image`/`Math`）。这是 §6 的 `Footprint` 契约的另一半。
3. **终止性的结构保证**（这是 E-6 的根治法）：`overflows` 只在 `has_content == true` 时才允许换页；而换页必然 `open_page()`，把 `has_content` 置假 → **下一次循环不可能再走换页分支**，只能放置。于是"每一次换页都恰好对应一次实际放置"，循环次数 ≤ 单位总数（`units()` 有限）。
   副产品：一个**单盒高于整页**时必须"放下并报 `MT-2003`"，而不是把它推到一张永远放不下的新页上——这正是今天挂死的那个分支。

**验收（三条，全部可机检）**：

| # | 断言 | 形状 |
|---|---|---|
| a | **不存在空页**（除 `PageBreak` 强制页） | `forall p in pages: !p.blocks.is_empty() \|\| !p.items.is_empty()` |
| b | **每页占高不越界**，唯一例外是"单盒高于版心" | `pc.used ≤ content_height` 或该页只有一个盒且记录 `MT-2003` |
| c | **E-6 回归**：`--size 200` + 5 字文本必须**终止**且恰 2 页 | `test_oversized_line_does_not_loop`（今天挂死，见 §2.5 验收 3） |

### 2.4 段后距用名义行高、行距用 `max(名义,墨迹)` → 段间不对齐网格

**现状**（两处口径不同）：

```rust
// build.rs:200-208 —— 行距：max(名义, 墨迹)（STD-T16）
pitch = max(setup.line_height(size), ascent + descent)

// stack.rs:157 —— 段后距：纯名义（不看墨迹）
cursor_y += setup.line_height(m.size);
```

**什么时候出错**：`line_height_permille ≤ 1000/1.437 ≈ 1437` 时 `墨迹 > 名义`，于是 `段后距 < pitch`。
A4 默认 1500 → `15750 > 15089` → 两者相等，**今天看不出问题**；一旦模板用 1.4 倍（演示版就是 1400，`layout.rs:100`），立刻变形：

| 参数 | 名义 | 墨迹 | pitch | 段后距 | 结果 |
|---|---|---|---|---|---|
| A4 正文 10.5pt / 1.5 | 15750 | 15089 | **15750** | 15750 | 段间距 = 1 pitch ✓ |
| A4 正文 10.5pt / 1.4 | 14700 | 15089 | **15089** | 14700 | 段间距 = 0.974 pitch，且段首基线贴网格时**被向上取整吃掉** → 段间距在 0 与 1.03 pitch 之间抖动 |

**根因不是"取整不够"，是"两处用了不同的尺"**：段后距用"名义行高"这把尺，行距用"max(名义,墨迹)"这把尺。

**方案：段后距在 pass 1 量化成**整数个网格行**，pass 2 只做整数加法。**

```rust
// build.rs:26-35 —— KindMetrics 增一个字段（纯增量）
pub(crate) struct KindMetrics {
    pub size: Length,
    pub ascent: Length,
    pub descent: Length,
    pub pitch: Length,
    /// **段后距，单位 = 网格行数**（≥ 1）。由 pass 1 把"名义段距"向上取整到网格步长后得出。
    /// pass 2 只做 `cursor_y += space_rows * grid.pitch`，不再碰 `line_height_permille`。
    pub space_rows: u32,
}

// build.rs —— 唯一的量化点（`grid` 在 build_blocks 内可得，pass 1 已经算它，:182）
fn space_rows_ceil(nominal_gap: Length, grid: Grid) -> u32 {
    let p = grid.pitch.milli().max(1) as i64;
    let g = nominal_gap.milli().max(0) as i64;
    // ceil: (g + p - 1) / p，至少 1 行（段间距不允许为 0，否则两段会粘成一段）
    (((g + p - 1) / p).max(1)) as u32
}
```

```rust
// stack.rs:157 —— 替换一行
cursor_y += grid.pitch * m.space_rows;          // 原来是 setup.line_height(m.size)
```

**为什么这是增量而不是重构**：
- A4 默认下 `15750 = 7 × 2250` → `space_rows = 7` → **产物逐字节不变**（`make sample` 可直接验证）。
- `PageSetup` **不动**（`test_contract_page_setup_fields` 钉着字段集，`docs/dev/module-ownership.md` §3.3）。
- 网格定义（`build.rs:320-331` 的 gcd）**不动**。

**验收（可机检）**：

| # | 断言 | 测量方法 |
|---|---|---|
| a | 相邻块：`(next.blocks[0].lines[0].baseline − prev.blocks[last].lines[last].baseline) % grid.pitch == 0` 且商 ≥ 1 | 遍历所有页所有相邻块对（全称命题，非抽样）|
| b | 段间距**不随字号抖动**：同一文档 `--size 10.5` 与 `--size 10.5`+`line_height_permille=1400` 下，段间距（以 pitch 为单位）必须是整数且两值只差整数行 | 构造 2 段文本 × 2 组参数，量 `gap / pitch` |
| c | A4 默认产物字节不变 | `cmp` 改前/改后 `lesson-3p.pdf` |

**注意**：`(b)` 会改变 1.4 倍行距下的版面 → 若基线库里有 1400 的样张，必须 `--bless`。属"版面参数变化"，按 ADR-0012 需在 PR 里写明。

### 2.5 孤寡行撤回不回滚 `cursor_y` → 需要事务化回滚 + 终止性

**现状**（`stack.rs:99-133`）：

```rust
let split = b.break_to_line.split_point(bi);            // :105
if !page::para_split_allowed(total, split, 2, 2) {      // :108
    let mut at = split;
    while at > frag_start && !page::para_split_allowed(total, at, 2, 2) { at -= 1; }  // :112
    let back = (bi - at).min(frag_lines);               // :120
    plan.truncate(plan.len() - back);                   // :121
    frag_lines -= back;                                 // :122
    bi = at;                                            // :123
}
page_has_block = false; at_page_start = true;            // :126-127
fragment += 1; frag_start = bi; cursor_y = Length::ZERO; // :128-130
continue;                                                // :132
```

**它做不到的三件事**（逐条给根因）：

| # | 做不到 | 根因（文件:行） | 后果 |
|---|---|---|---|
| 1 | **"少放一行、其余留本页"**（把页内已排的最后 N 行退回去，让后续块继续在本页排）| 撤回只发生在"本块"的 `while` 里，且下界是 `frag_start`（`:112`）——**已经落在本页的别的块回不去** | 页尾出现一个"块高 - k·pitch"的空洞，无法用"退回 1 行"填平 |
| 2 | **不终止**：撤回把 `bi` 归零后，新页上重复同一决策 | `frag_start = bi`（`:129`）在 `bi == 0` 时等于 0 → 新页重新从 0 开始；判据 `para_split_allowed(total, at)` 与页无关 → **同一裁决无限重复** | **E-6 实测死循环**：3 行块 / 每页 2 行时 `at=2` 永远留下 1 行 → 撤回 → 重来 |
| 3 | **状态不可快照**（浮动体/脚注要"先试放、放不下退回再试别的策略"）| `cursor_y`、`has_content`、`fragment` 都散在局部变量里（`:79-81`），没有"页状态"这个对象 | 脚注区、跨页表、浮动体的"试探-回退"都无法表达 |

**方案：`PageMark` 事务 + 每页一次的撤回额度 + 强制收口。**

```rust
/// 一页的可回滚状态快照。`plan` 的长度也在快照里，回滚必须把它一起截回去。
#[derive(Clone, Copy)]
pub(crate) struct PageMark {
    cursor: Length,        // 距版心顶
    pc: PageCursor,        // §2.3
    frag_start: usize,     // 本片段起点（行号）
    plan_len: usize,       // `plan.len()`，回滚时 truncate 到它
    bi: usize,             // 本块已排行数（行号），回滚时还原
}

impl Planner<'_> {
    fn mark(&self) -> PageMark;
    /// 逐项还原：`plan.truncate(m.plan_len)`、`cursor_y = m.cursor`、`pc = m.pc`、
    /// `frag_start = m.frag_start`、`bi = m.bi`。**五个字段 + plan 截断，一项都不能少还** ——
    /// 少还一项就是今天这种"半回滚"：`plan` 截了、`frag_lines` 减了，但游标没退。
    fn rollback(&mut self, m: PageMark);
}

/// 每个 (块, 页) 只允许撤回一次。第二次必须**接受现状**，否则 E-6 的循环无法打断。
struct RetreatBudget { used: bool; }
```

三条硬规则（缺一条就有死循环或错位）：

1. **`open_page()` 清空 `RetreatBudget`**（新页重新有一次额度）。
2. 撤回**用掉额度**；额度用尽后，`split_allowed` 返回假时**不再撤回**，改为"按能放下的行数硬切"（`at = lines_that_fit`），并记 `MT-2003`（块超页）。
3. **回滚有两种后继，今天的代码只会一种**：
   - **(a) 换页**（今天唯一的一种）：`at` 之后的行放不进本页 → 回滚后 `close_page()`，游标由 `open_page()` 归零。此时"回滚 `cursor_y`"看起来多余，**但它是 (b) 的前提**。
   - **(b) 留本页**（新能力，"少放一行其余留本页"的字面含义）：注区/浮动体要腾地方 → 回滚后**不换页**，`cursor_y` 必须等于 `m.cursor`（= 第 `at` 行的行框顶），其余块从那里接着排。
   - 今天的代码把两者合并成了"撤回 + 无条件换页 + `cursor_y = ZERO`"（`:126-130`），于是 (b) **在结构上不可达** —— 这就是第 1 条"做不到"的真正原因。

**算法（替换 `stack.rs:99-133`，其余不动）**：

```text
on_overflow(bi, total):
  mark   = self.mark()                       # (cursor, pc, frag_start, plan.len(), bi)
  budget = self.retreat_budget(b.id)         # 每个 (块,页) 一个
  at = split_point(bi)
  while at > frag_start and not split_allowed(total, at):
      if budget.exhausted: break
      at -= 1
  if at < bi and budget.spend():
      self.rollback(mark)                    # 五项全还
      self.truncate_plan_to(at)              # plan 截到"本块只排了 at 行"的样子
      self.bi = at
      if next_unit_fits_on_this_page(at):    # 后继 (b)：留本页
          self.cursor = self.cursor_of_line(at)
      else:                                  # 后继 (a)：换页
          self.close_page(); self.open_page()
      continue
  else:
      # 额度用尽或已到 frag_start：硬切，绝不循环
      self.accept_partial(min(bi, lines_that_fit_on_this_page()), total)
```

**验收（四条，逐条可机检）**：

| # | 断言 | 今天 |
|---|---|---|
| 1 | **终止性**：任意输入都在有限步内完成 | ❌ E-6 挂死 |
| 2 | **不存在 1 行片段**（`docs/verify` 已有该条，`tests/widow_orphan.rs`）| ✓ |
| 3 | **E-6 回归**：`--size 200` + 5 字符 → 恰 2 页、无 1 行片段 | ❌ 挂死 |
| 4 | **页面利用率**：非末页的 `used ≥ content_height − pitch`，除非该页只有一个"不可切盒" | 今天无此断言 |

测试形状（照 `tests/widow_orphan_trigger.rs` 的写法：**几何独立预测 + 规则裁决 + 实测生效**，三条缺一不可）：

```rust
#[test]
fn test_three_line_block_over_two_page_capacity_terminates() {
    // 版心高反解到"恰放 2 行"，块 3 行 → at=2 违反 widow=2 → 撤回 → 必须终止
    // 断言 (a) 返回（用 std::thread + recv_timeout 5s 兜底，超时 = 失败）
    //      (b) pages.len() == 2
    //      (c) 任何片段行数 >= 2（无 1 行片段）
}
```

> `recv_timeout` 兜底在测试里是必要的：**判据是"不挂死"，不是"排版好看"**。

---

## 3. shaping：今天的边界 + HarfBuzz 接入方案（★2026-12-12 已转向）

> 本节结构（改写后）：
> **3.1** 今天能做什么（**接入前实测**，函数级）· **3.2** 今天不能做什么（**接入前的缺口清单**，每条在 3.4.1 有去向）
> **3.3** 已决定采用 HarfBuzz：**6 项改造**（文件/签名/判据）· **3.4** 原"永远不做"6 项**全部作废**，改由 HarfBuzz 提供

### 3.1 今天（HarfBuzz 接入前）**能**做什么（逐函数，无一遗漏）

| 能力 | 实现 | 语义 |
|---|---|---|
| 字符 → 字形 | `outline::glyph_for`（`outline.rs:109-111`）= `font.charmap().map(c)` | 单字体、单码位、无 UVS/变体选择 |
| 步进 | `outline::advance`（`:103-106`）= `glyph_metrics.advance_width(gid)` @ size，立即 `q()` 量化 | 只读 `hmtx`，**不读 `kern` 表、不读 GPOS** |
| 纵向度量 | `outline::vertical_metrics`（`:119-132`）= `hhea` ascender/descender（OS/2 置 USE_TYPO_METRICS 时用 typo）| 无 `vhea/vmtx`（字体里有，未读）|
| 字形轮廓 | `outline::glyph_path`（`:91-100`）→ `Vec<PathCmd>`，全程定点 | 唯一浮点入口是 `to_pt_f64() as f32`，出口立即量化 |
| 中西文间距 | `line::between_gap`（`line/mod.rs:51-60`）= Han↔Latin 边界 0.25 em，其余 0 | **只在两个汉字/两个拉丁字母之间为 0** |
| 禁则 | `is_head_forbidden` / `is_tail_forbidden` + `INF_PENALTY` 惩罚点（`line/mod.rs:168-197`）| 行首禁则/行尾禁则落地在 token 层 |
| 断行 | `kp::break_items_converged`（`kp.rs:191-209`）+ 应急硬切 `emergency_breaks`（`kp.rs:557`）| Knuth-Plass + 收敛判据（0.5% 版心）|
| 两端对齐 | `build.rs:456-489` 累计取整 | 末字右边缘**精确**等于版心宽（不是阈值）|
| 标点挤压 | `line::compress_consecutive`（`line/mod.rs:62`）**存在但未接线**（TD-04 死代码）| 连续标点 ≤ 1 em 的规则**没有生效** |

### 3.2 **不能**做什么（逐项 + 在什么文档上显形）

| # | 不能做 | 会显形的文档 | 现状实测 |
|---|---|---|---|
| 1 | **OpenType 连字（`liga`/`dlig`/`clig`）** | 任何西文正文：`fi` `fl` `ffi` 不合成 → 字距出现缝隙；小型大写、老式数字全无 | 未读 GSUB（字体里有 `GSUB` 表，`E-3` 的 `tables` 可见）|
| 2 | **字偶距（`GPOS` PairPos / `kern`）** | 西文封面、数字表、`A`+`V`、`T`+`o`、`"`+`A`；中文不受影响（全角等宽）| 同上，未读 GPOS |
| 3 | **附标定位（`GPOS` MarkBase/MarkMark）** | 越南文、阿拉伯文、天城文、注音符号、组合声调、`é` 的分解写法 | 无 attachment 解析 |
| 4 | **复杂脚本整形**（阿拉伯连写、天城文重排、泰文） | 阿拉伯语/印地语/泰语文档 | PRD §4.2 推到 M6 |
| 5 | **竖排变体**（`vert`/`vrt2`、`vmtx`、竖排标点位置） | 直排中文：括号方向、句读位置、`—` 旋转全错 | `vhea/vmtx` 在字体里但未读 |
| 6 | **空格宽度不分种类** | **公文/教辅的段首缩进**（两个全角空格 = 2 em）| **实测 E-7**：U+0020 / U+3000 / TAB 三份 PDF 内容流 **sha256 相同**（全是 0.25 em 胶）→ 缩进只有应有宽度的 1/4 |
| 7 | **缺字处理**：静默丢弃 | 生僻字、日文人名、emoji、行业符号 | **实测 E-8**：`中文😀测试` → 4 字形（丢 1 个），**无 MT-3003、无日志、无警告** |
| 8 | **词内不断行** | **任何含拉丁词的文档** | **实测 E-9**：`typesett/ing`、`justi/fication`、`typo/graphy`。根因：`tokenize_items` 在**每对相邻非空白字符**之间插 Glue（`line/mod.rs:183-197`），`between_gap` 对拉丁对返回 0 → 零宽胶（`kp.rs:160-166` `legal_break` 认为"胶 + 其后是 Box"可断）→ **词内每个位置都是合法断点** |
| 9 | **变体选择**（`ss01`/`cvXX`/`locl`/`onum`/`tnum`） | 学术排版、法语标点间距 | 无 |
| 10 | **RTL / bidi** | 希伯来/阿拉伯/乌尔都 | PRD §4.2 M6 |
| 11 | **中西文间距可配置** | 需要 1/4 em 以外间距的版式（教辅常用 1/8 em）| 硬编码 250‰（`line/mod.rs:55`）|
| 12 | **标点挤压** | 连续 `，。、` 与 `……` 在两端对齐行里出现大洞 | 函数在、未接线（TD-04）|

> 第 6、7、8 三条是**实测出来的缺陷**，不是"能力缺失"——它们有 `S` 级修法（见 §3.3.7），应优先于任何新特性。
>
> **本表第 1–5、9、10 行的去向（2026-12-12 转向后）**：全部由 HarfBuzz 提供，接法与"我们仍要做什么"见 **§3.4.1**。
> 第 6/7/8/11/12 行与 HarfBuzz **无关**，仍是我们的活（§3.3.7）。

### 3.3 已决定采用 HarfBuzz：6 项改造（文件 / 签名 / 验收判据）

> 本节**取代**原 §3.3"在禁 HarfBuzz 前提下，每一项能不能自己实现"。
> 依据：**ADR-0018**（`docs/adr/0018-adopt-harfbuzz.md`）。原表与 §3.4 的"永远不做"原文留在 §3.4.2（不删）。
> 状态：**全部 6 项都是"待做"**，仓库里 `grep -rn 'harfbuzz\|harfrust\|rustybuzz' crates/ --include=*.rs` = 0。

#### 3.3.0 前置：依赖与禁令（T-20）

| 项 | 决定 | 落地 |
|---|---|---|
| 绑定 | 优先 `harfbuzz_rs`（FFI 到 C++ libharfbuzz，能力最全，含 `vert/vrt2`）；构建/分发受限时退 `harfrust`（fontations 纯 Rust）；**不许**退到自研 shaping | `matia-core/Cargo.toml` 加依赖 |
| `deny.toml` | 移除 `bans` 里的 `harfbuzz-rs` / `rustybuzz` / `harfrust` / `swash` 四项 | 唯一允许改 `deny.toml` 的窗口；PR 必须引用 ADR-0018 |
| 交叉编译 | 鸿蒙目标需预编译 `libharfbuzz.so` 或 vendor 源码；**这是 T-20 的真正风险项**，不是 `cargo add` 一下 | `docs/dev/desktop-shell.md` 的鸿蒙章节同步 |

判据：`cargo tree -p matia-core | grep -c harfbuzz` ≥ 1；`cargo deny check bans` exit 0；
`bash tools/check-code-rules.sh` 仍 exit 0（R1/R2 不因新依赖放松）。

#### 3.3.1 单位系统：26.6 定点 ↔ 1/1000pt，**整数换算，不过 f64**

- **改哪个文件**：新增 `crates/matia-core/src/shape/mod.rs`（待建）。在 `shape/` 被纳入 G2b R1 扫描（T-21）之前，
  换算函数放 **`line/` 或 `page/` 之下**（唯一现存的浮点→定点通道是 `outline.rs::q()`，不许造第二个）。
- **签名**：

  ```rust
  /// HarfBuzz 的 hb_position_t（26.6 定点，1/64 px）→ Length（1/1000pt）。全整数。
  pub fn hb266_to_milli(v: i32) -> Length;
  /// 反向：Length → 26.6（只用于把 our 期望值喂给 HarfBuzz 做对拍）
  pub fn milli_to_hb266(v: Length) -> i32;
  ```
- **验收判据**：
  1. `grep -n 'f32\|f64' crates/matia-core/src/shape/` = 0（T-21 后由 G2b R1 强制；之前靠 STD-A16 的人工判据）；
  2. 性质测试：抽样 1e5 个 `i32`，`|hb266_to_milli(v) − v·1000/64| ≤ 0.5 milli`；
     `hb266_to_milli(milli_to_hb266(x))` 在 `|x| ≤ 16e6` 时往返误差 ≤ 1 milli；
  3. 溢出：`i32::MIN`/`i32::MAX` 输入不 panic、结果饱和到 `Length` 可表示范围（对应 `test_outline_quantization_roundtrip` 的 NaN/Inf 处理风格）。

#### 3.3.2 advance 与位置分离：`Token` 吃 `x_offset/y_offset`

- **改哪个文件**：`line/mod.rs:100`（`Token`）、`layout/build.rs:231`（回填 gid 处）、`layout/build.rs:357`（`place_line`）、
  `layout/build.rs:456-489`（两端对齐的余量摊派）。
- **签名/结构**（**只增字段，不删**，STD-A06）：

  ```rust
  pub struct Token {
      pub ch: char,        // 主码点（簇首码点；连字时簇内其余码点进 cluster 表）
      pub gid: u32,
      pub adv: Length,     // 来自 hb_glyph_position_t.x_advance
      pub size: Length,
      pub x_off: Length,   // ★新增：来自 x_offset（mark 定位/复合字形）
      pub y_off: Length,   // ★新增：来自 y_offset
  }
  // place_line 内：字形落点 = pen_x + tok.x_off；pen_x += tok.adv（不是 += cmap 宽度）
  ```
- **验收判据**：
  1. `test_line_tokenize_items_boxes_match_tokens_and_kinsoku` **仍绿**（加字段不许破"一 token 一 Box"契约）；
  2. 新增断言：构造 `x_off ≠ 0` 的用例（可用组合声调或 `locl`），断言字形 x = `pen_x + x_off`，
     而**行宽只由 `adv` 决定**（把 `x_off` 算进行宽 = 类内挤压，会与 G6 行宽门冲突）；
  3. 两端对齐后末字右边缘**精确**等于版心宽（`test_layout_justify_fills_measure` 仍绿）。

#### 3.3.3 禁则按**簇**判定（cluster 是字节索引）

- **改哪个文件**：`line/mod.rs:128`（`tokenize_items`）、`layout/build.rs::BreakToLine`（行/断点记账）、
  `render/pdf_text.rs`（ToUnicode 的 字→字形 映射）。
- **签名变化**（新旧并存一轮，旧签名保留给中文单码点路径的回归测试）：

  ```rust
  /// 现状：一字符一问宽度
  pub fn tokenize_items(text: &str, em: Length, available: Length,
                        measure: &mut dyn FnMut(char) -> Option<Length>) -> (Vec<Item>, Vec<Token>);

  /// 接入后：直接吃 shaping 结果（簇 = HarfBuzz 的 cluster 分组）
  pub struct ShapedRun { pub glyphs: Vec<ShapedGlyph>, pub clusters: Vec<ClusterSpan> }
  pub struct ShapedGlyph { pub gid: u32, pub adv: i32, pub x_off: i32, pub y_off: i32, pub cluster: u32 }
  pub struct ClusterSpan { pub byte_start: u32, pub byte_end: u32, pub token_range: std::ops::Range<usize> }
  pub fn tokenize_items_shaped(run: &ShapedRun, em: Length, available: Length)
        -> (Vec<Item>, Vec<Token>, Vec<ClusterSpan>);
  ```
- **禁则判定的语义变更**：`is_head_forbidden(c)` / `is_tail_forbidden(c)` 改为吃**簇的首码点/末码点**
  （`text[cluster_start..cluster_end].chars()` 的首尾），否则一个 `，` 只要与前一字符连成簇就绕过了禁则。
- **验收判据**：
  1. `test_shape_cluster_never_splits_ligature`：含 `fi`/`ffi` 的英文段，任意行宽（8 档）下断点**不落在连字内部**；
  2. `test_line_kinsoku_not_at_line_start` / `test_line_tokenize_items_boxes_match_tokens_and_kinsoku` **仍绿**（中文路径不许退化）；
  3. `BreakToLine` 的行号空间改为簇下标后，**行数守恒**不变量（§6.4 I1）仍成立，且 `total_lines()` 与 `lines.len()` 的等价关系有测试；
  4. PDF 文本层：`pdftotext` 取回的字符序列与源文本**逐字符相同**（连字不许把 `fi` 变成不可复制）。

#### 3.3.4 shaping 结果缓存（命中率决定增量重排能不能 <5ms）

- **改哪个文件**：新增 `crates/matia-core/src/shape/cache.rs`（待建）；失效键接进 `layout` 的增量重排（T-24，前置是 M4 两 pass）。
- **结构**：

  ```rust
  pub struct ShapeKey {
      pub font_hash: u64,     // 字体字节哈希（换字体 = 全失效，对齐 STD-T12 的"字体哈希"失效键）
      pub size_milli: i32,    // Length.milli()，不用 f32
      pub script: u16,        // ISO 15924（HarfBuzz hb_script_t 的 tag）
      pub dir: u8,            // LTR/RTL/TTB/BTT
      pub features: FeatureBits,   // u64 bitset，★不用 Vec<String>：Hash 顺序不稳会破 STD-T02
      pub run_hash: u64,      // 该 run 的文本字节哈希（不用 &str 做键：省内存、可跨进程）
  }
  pub struct ShapeCache { /* 双向 LRU，容量按"字形数"而非"run 数"计 */ }
  ```
- **验收判据**：
  1. `test_shape_cache_hit_rate_above_95`：200 段语料二次排版，命中率 > 95%（ADR-0018 验收第 3 条）；
  2. `test_shape_cache_key_is_deterministic`：同输入两次运行 key 逐字节相同（键里不许有指针/时间/迭代序）；
  3. 失效正确性：改 `PageSetup` 字号 → 命中率归零但不崩；改字体文件（模拟哈希变）→ 全失效；
  4. 端到端仍 <30ms/页（ADR-0018 验收第 4 条，口径见 §4.4）。

#### 3.3.5 features 开关（中文默认 kern/liga；阿语强制 init/medi/fina/isol/rlig）

- **改哪个文件**：`layout.rs:18`（`PageSetup`，**字段只增不删**）、新增 `shape/features.rs`（待建）、
  `doc` 侧的样式继承（依赖 **P1 props 通道**，今天不存在）。
- **签名**：

  ```rust
  pub struct FeatureBits(u64);           // 位图，不是字符串集合
  pub const ZH_DEFAULT: FeatureBits;     // kern | liga
  pub const AR_MANDATORY: FeatureBits;   // init | medi | fina | isol | rlig（模板不许关掉）
  // PageSetup 新增字段（只增不删）：
  pub shape_features: FeatureBits,
  ```
- **验收判据**：
  1. `test_shape_arabic_mandatory_features_always_on`：构造 `PageSetup { shape_features: 空 }` + 阿拉伯文段落，
     断言实际生效的 features 仍含 5 项（**静默关掉 = 阿语散字母，比报错更坏**）；
  2. `test_shape_ss01_only_when_requested`：不请求 `ss01` 时输出字形序列与不开特性的基线相同；
  3. `test_contract_page_setup_fields` 更新（新字段进契约，STD-Q02 要求先绿）。

#### 3.3.6 **不接管排版**（HarfBuzz 只出字形 + 位置）

- **改哪个文件**：`shape/` 的公开面（新增模块的红线，不改任何现有文件）。
- **约定**：`shape/` 只暴露 `shape_run(...) -> ShapedRun`；断行、分页、禁则惩罚点、两端对齐**一律不进来**。
- **验收判据**：`grep -n 'fn break_\|fn paginate\|fn justify\|Infinity\|badness' crates/matia-core/src/shape/` = **0**。
  （今天靠人工；T-25 落地时把这条写成静态规则，见 `docs/dev/standards/01-api.md` §2.1 的 B-3。）

#### 3.3.7 与 HarfBuzz **无关**、仍然必须做的 4 项 S 修法（不许被"接了 HarfBuzz"冲掉）

原 §3.3 的 #6 #7 #8 #12 是**实测缺陷**，HarfBuzz 一个都不解决：

| # | 项 | 为什么 HarfBuzz 不解决 | 判据（不变） |
|---|---|---|---|
| 6 | **空格分类宽度**（U+0020 vs U+3000 vs TAB） | 空格是"胶"不是字形，HarfBuzz 只给字形 advance；三类空格我们全映射成 0.25em 胶（实测 E-7 三份 PDF 内容流 sha256 相同） | 三种空格产出的 PDF 内容流**必须不同**；U+3000 = 1em |
| 7 | **缺字不静默**（MT-3003） | HarfBuzz 的 `.notdef` 也是"一个字形"，它不会替我们决定"缺字是硬错还是警告" | `中文😀测试` → 必须报 `MT-3003`，不得静默出 4 字形（实测 E-8） |
| 8 | **词内不断行**（`typesett/ing`） | 这是 **KP 的胶建模**问题（每对相邻字符之间插零宽胶 → 处处可断），与整形无关 | 词内断行 0 处（实测 E-9） |
| 12 | **标点挤压接线**（`compress_consecutive` 未接线，TD-04） | 挤压是行内几何规则，HarfBuzz 不管 | G6 的连续标点用例进样张且不再出现大洞 |

> 优先级：**这 4 项高于任何 HarfBuzz 工作**——它们不动 `Item`/`Token`/`BreakToLine` 契约，
> 而 §3.3.1–§3.3.5 每一项都在动契约。

### 3.4 原"永远不做"6 项：**全部作废**，改由 HarfBuzz 提供

> **作废依据**：ADR-0018（2026-12-12 老板拍板）。原 §3.4 的六条理由**技术上都还成立**，
> 但它们成立的前提是"shaping 自研"——前提没了，结论就没了。
> 原文保留在 **§3.4.2**，供后人知道"为什么曾经这么定"。

#### 3.4.1 逐项：原来"永不做" → 现在"由 HarfBuzz 提供" → **我们还要做什么**

| # | 原"永不做" | 原理由（摘要，原文见 3.4.2） | HarfBuzz 给什么 | **我们仍要做**（这才是真工作量） | 任务 |
|---|---|---|---|---|---|
| 1 | **OpenType 连字（GSUB 全部）** | 它改变字形数，而行/断点记账建立在"一字符一 token 一 Box" | `liga`/`dlig`/`clig` 由 `GSUB` 查表 + cluster 归并 | **契约改造**：token 数 ≠ 字符数 → `cluster→char` 映射表、`BreakToLine` 行号空间、禁则按簇、ToUnicode、**子集收集必须用整形后的 gid**（否则连字 gid 不在子集里 → PDF 出豆腐块） | T-22、T-23 |
| 2 | **附标定位（MarkBase/MarkMark/mkmk）** | 只有复杂脚本需要，且没有 oracle | `GPOS` attachment 直接给 `x_offset/y_offset` | `Token` 吃 `x_off/y_off`（T-22）；**行高不能再用字面 ascent/descent 拍**，附标可能超出 → 行距取 `max(名义, 墨迹)`（已在 STD-T16） | T-22 |
| 3 | **复杂脚本整形（阿拉伯/天城文/泰文）** | 等于重写 HarfBuzz 核心 | 阿拉伯 `init/medi/fina/isol` + `rlig`；天城文 reordering 全内置 | **不要当它免费**：① 脚本/语言要正确传（`hb_buffer_set_script/language/direction`），否则阿拉伯文照样散字母；② 行宽/坏行判定要按簇；③ **段落级 bidi（UAX#9）不是 HarfBuzz 的职责**——它只按 run 整形，重排要我们自己接 `unicode-bidi` | T-23、T-41 |
| 4 | **竖排（`vert`/`vrt2`/`vmtx`/标点竖排）** | 要交换 layout 的 x/y 语义 | `vert/vrt2` 特性 + `vmtx` 度量（选 `harfbuzz_rs` 的理由之一） | **坐标轴模型还得我们做**：`page_point`、`Grid`、`Baseline` 各要一套竖排语义；`Section.props.writing_mode` 要新字段（卡 **P1** props 通道） | T-40 |
| 5 | **变体选择（`ssXX`/`cvXX`/`locl`/`onum`/`tnum`）** | 需要字体 UI + 样式继承模型 | features 直接透传 | **样式继承模型仍是我们的**：`PageSetup.shape_features` + 块级覆盖（卡 P1）；字体 UI 是壳层活 | T-25 |
| 6 | **RTL / bidi（UAX#9）** | 会打破"逻辑顺序 = 排版顺序"的隐含前提 | **只**做 RTL **run 内**整形（`direction=RTL`） | **段落级 bidi 重排仍是我们的**：接 `unicode-bidi` 做 UAX#9 → 得到视觉 run 序列 → 再逐 run 送给 HarfBuzz；`paragraphs()` 的顺序扫描假设（`layout.rs:292`）要改成"按视觉顺序遍历 run" | T-41 |

> **一句话**：这 6 项从"永远不做"变成"能做"，但**没有一项变成"不用做"**。
> 真正省下来的是"写一个正确的 OpenType 整形器"（HarfBuzz 十年 + 全脚本测试集），
> 换上去的是"把整形结果接进一条以字符下标为记账单位的排版管线"（§3.3 的 6 项）。

#### 3.4.2 原文保留（2026-12-12 之前的结论，**已作废**，仅作历史）

| 项 | 当时的理由（技术，不是"没时间"） |
|---|---|
| ~~OpenType 连字（GSUB 全部）~~ | 它**改变字形数**，而本引擎的行/断点记账建立在"一字符一 token 一 Box"。引入 GSUB 要把 `BreakToLine` 的行号空间再映射一层，收益（西文连字）与"中文为主的 95% 场景"不匹配。**代价不是写不出来，是整条不变量链要重新证明一遍。** |
| ~~附标定位（MarkBase / MarkMark / mkmk）~~ | 只有复杂脚本需要；中英混排不需要；实现成本 = 一套 attachment 引擎 + 每个脚本一套锚点规则，且**没有可对拍的 oracle**。 |
| ~~复杂脚本整形（阿拉伯/天城文/泰文）~~ | 等于重写 HarfBuzz 的核心；PRD §4.2 已把它排除到 M6 之外；`deny.toml` 的存在就是为了防止"哪天顺手引进"。 |
| ~~竖排（`vert`/`vrt2`/`vmtx`/标点竖排）~~ | 需要交换 layout 的 x/y 语义 → `page_point`、`Grid`、`Baseline` 全部要再定义一套；PRD §4.2 明确 M6。 |
| ~~变体选择（`ssXX`/`cvXX`/`locl`/`onum`/`tnum`）~~ | 需要字体 UI + 样式继承模型；单字体、固定字面。 |
| ~~RTL / bidi（UAX#9）~~ | 会改变"逻辑顺序 = 排版顺序"这条当前成立的隐含前提（`paragraphs()` 是顺序扫描）。 |

> **为什么留着**：上面每一条的技术判断今天仍然成立（尤其第 1 条的"整条不变量链要重新证明一遍"——
> 它正是 §3.3.3 要做的事）。变的不是技术判断，是**要不要自己写整形器**这个前置决策。

---

---

## 4. 性能与体积

### 4.1 先校正两个数（实测与任务书不一致的地方）

| 任务书 | 实测 | 结论 |
|---|---|---|
| "release 118ms/页" | **layout**：`matia bench --size 200 --rounds 5` → 14 页 / 8931 字形 / **中位 4 ms** → **0.29 ms/页**（预算 `PAGE_LAYOUT` = 30 ms，已达标 100×）<br>**导出**：`matia typeset` 3 页 4848 字形 250–260 ms、9 页 5355 字形 360–490 ms → 减掉 layout ≈ **50–70 µs/字形（三形态合计）**，密集页 ≈ **84 ms/页** | 118 ms/页 不是 layout 的账，是**导出**的账。`PAGE_LAYOUT` 预算已绿；真正超预算的是"三种导出各跑一遍 `glyph_path`" |
| "PDF 2.4MB/页" | `out/sample/lesson-3p.pdf` = 5,472,783 B / 3 页 = **1.82 MB/页**（`out/b1.pdf` 是 781 B 的骨架，不可用）| 量级同（2 MB 级），具体值随页面密度变：3 页密集样张 1.82 MB/页，9 页稀疏文档 0.90 MB/页 |

`[E-1][E-4][E-5]`

**体积的字节账**（E-1/E-2，逐对象统计）：

```
内容流（可见轮廓）  5,400,811 B   98.7%   ← 就是"每个字形每次出现都重新画一遍"
CharProc（d0 空壳）    25,192 B    0.5%   ← 575 个唯一字形，每个只声明宽度，不画
字体字典（Type3×3）    15,819 B    0.3%
ToUnicode              8,075 B    0.1%
其余（页树/xref）          800 B   0.0%
```

**重复率**：4848 字形实例 / 575 唯一字形 = **8.43×**。每个实例 1114 B 的路径算子（36.2 条算子 × 30.7 B/算子）。
→ **同一页上，同一个字被画了 8 次以上**。这是 1.82 MB/页的唯一原因。

### 4.2 体积：三级方案（按依赖代价排序，每级独立可验收）

#### 级 1——合并重复绘制（**0 新依赖、0 ADR**）

把轮廓搬进 Type3 的 CharProc，页面流只剩 `Tj` 定位：

| 改动 | 位置 | 预期 |
|---|---|---|
| `TextLayer::char_procs` 从 `"{} 0 d0\n"`（`pdf_text.rs:159-164`）改为 **`"w 0 d0" + 轮廓算子 + "0 0 d1"`** | `render/pdf_text.rs` + `render/pdf.rs:30-44`（在 intern 时把路径一起登记） | CharProc 从 43 B/个 涨到 ~1100 B/个 × 575 = **632 KB 总量**（3 页）|
| 页面流删掉"可见轮廓"整段（`pdf.rs:92-108`），文本层从 `3 Tr`（不可见）改为可见 + 用 `Tf` 定位 | `render/pdf.rs` | 内容流从 **1.80 MB/页 → ~17 KB/页** |

> 内容流的新公式：`≈ 11 B/字形 × 每页字形数`（`<XXXX>` 4 字符 + 定位/微调）。密集样张 1616 字形/页 → 17 KB/页；
> 稀疏文档 595 字形/页 → 6.5 KB/页。**推导过程写在这里，是为了让验收对得上账，而不是给一个漂亮数字。**

合计（3 页密集样张）：632 KB + 3×17 KB = 683 KB → **228 KB/页**（未压缩）→ 相对 1.82 MB/页 **8.0×**。
并可删掉整段"同一字形画两遍"的逻辑（今天可见层与不可见文本层各画一遍）。

#### 级 2——Flate 压缩（**1 个新依赖**，`flate2` 或 `miniz_oxide`，两者都在 G3 白名单内）

E-2 实测：全对象 5,450,409 → 1,685,178 B（**3.23×**），单页 1,816,803 → 561,726 B。
级 1 + 级 2 叠加：228 KB/页 × (1/3.23) ≈ **71 KB/页**（相对基线 **25×**）。
PDF 侧只需 `/Filter /FlateDecode` + `/Length` 换成压缩后长度（`pdf.rs:170-176` 的对象组装处）。

> 压缩率对"路径算子"这类熵不低的文本，实测只有 3.23×——**别指望 Flate 单独解决体积**。
> 级 1 的前提（去重）比级 2 重要得多：重复率 8.43× 才是主因。

#### 级 3——CFF 子集嵌入（**端局方案，需 ADR**）

E-3 的实测：把样张用到的 577 个 gid 做成 CFF 子集（去 `GSUB/GPOS/GDEF/BASE/VORG/vhea/vmtx`）→ **145,880 B（flate 122,492 B）**；裸 `CFF ` 表 137,814 B；charstrings 578 个共 105,138 B。

也就是说：**字体成本是一次性固定成本（~120 KB flate 后），页数越多越摊薄**：

| 场景 | 内容流（`Tj` 定位，11 B/字形）| 字体子集 | 总计 | 每页 | 同日现状 | 倍数 |
|---|---|---|---|---|---|---|
| 3 页密集（1616 字形/页）| 53 KB | 122 KB | 175 KB | **58 KB/页** | 1.82 MB/页 | **31×** |
| 100 页中等密度（600 字形/页）| 660 KB | 122 KB | 782 KB | **7.8 KB/页** | 0.90 MB/页 | **115×** |

（"同日现状"取 E-1 的实测：密集页 1.82 MB/页、稀疏页 0.90 MB/页。同一密度下比较，不跨密度比。）

**`skrifa` 能不能子集？——不能。** `skrifa` 是只读加载器（`read-fonts` 的表解析 + 轮廓提取 + 度量），API 面里没有写出路径。四条可行路线，逐条给结论：

| 路线 | 事实 | 结论 |
|---|---|---|
| **(a) `klippa`** | 它是 **fontations 仓库里 `hb-subset` 的 Rust 移植**（`googlefonts/fontations/klippa`），支持 CFF/CFF2/glyf。**但它没有以 lib 形态发布到 crates.io**：crates.io 上的 [`klippa` 0.2.6](https://crates.io/crates/klippa) 是另一个 crate（"Geometry clipper using rectangular window"，MIT，508 行，仓库 `alamminsalo/klippa`），**与字体无关**。→ 只能 **vendor 成 path 依赖**；而 `deny.toml` 的 `[sources] unknown-git = "deny"` **禁止 git 依赖**，`unknown-registry = "deny"` 也不允许随便加 registry | 可用，但要走 **vendor + ADR**（两个问题：① 供应商代码入库；② `klippa` 是 hb-subset 血统，D12 的"禁 HarfBuzz **系**"是否覆盖**子集器**（非整形器）必须显式裁决——`deny.toml` 只机械禁了 4 个名字，不含 `klippa`）|
| **(b) `subsetter`** | 只支持 `glyf`（TrueType），**不支持 CFF**（业界共识，见 `harumi` 的注释"subsetter does not support CFF fonts; only TrueType (glyf) is supported"）。而 `assets/fonts/` 两个字体都是 **CFF**（`CFF ` 表，E-3）| **不可用** |
| **(c) 自研 CFF 子集（保留 gid 编号）** | **读的那一半已经在树里**：`read-fonts 0.47.0`（`skrifa` 的传递依赖）带 `src/tables/cff.rs` + `cff2.rs`，CFF INDEX/DICT/charset/FDSelect/FDArray/charstrings 都能读；缺的只是**写**（表重建）。子集做法**不重编号**：把未用的 gid 的 charstring 换成 1 字节 `endchar`，其余原样保留，只重建 `CharStrings INDEX`。→ charset / FDSelect / FDArray / Private DICT 全部不用动 | **推荐**。工作量 **L**（~600 行 + 一组 round-trip 测试）。**收益是双份的**：gid 稳定 ⇒ PDF 可以用 `Identity-H`（2 字节码 = gid）⇒ `pdf_text.rs` 的 **255 码位分仓机制整个删掉**（`CODES_PER_BANK`、`bank_count`、多 `/F0../F2` 字体字典、跨仓 TJ 断流，`pdf.rs:60-88`）|
| **(d) 不做子集，改 Type3 + Flate** | 见级 1+2 | 永久兜底：无新依赖、无 ADR，**27×** 已足够出成品 |

**推荐路径**：`级 1 → 级 2`（当天可做，无 ADR）→ `级 3(c)`（自研、保留 gid、Identity-H，需 1 个 ADR 说明"不引 klippa"）→ 若 `(c)` 卡住，退到 `(a)` 但必须过 ADR。

PDF 侧级 3 的具体形态（签名级）：

```text
/Font << /F0 <CIDFontType0 对象> >>
  /Subtype /CIDFontType0
  /BaseFont /SourceHanSerifSC-Regular
  /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >>
  /FontDescriptor << /FontFile3 <CFF 子集流> /Flags 4 /FontBBox […] /ItalicAngle 0
                     /Ascent 1151 /Descent -286 /CapHeight 700 /StemV 80 >>
  /DW 1000  /W [ <gid> [w1 w2 …] ]        ← 只列用到的 gid，可稀疏
  /CIDToGIDMap /Identity                   ← gid 稳定的直接好处
/Encoding /Identity-H                      ← 2 字节码 = gid，无分仓
/ToUnicode <CMap: <gid> → UTF-16>
```

### 4.3 时间：从"导出 84 ms/页"到"≤ 30 ms/页"

导出慢的根因不是算法，是**同一件事做了三遍**（PDF/SVG/HTML 各自对每个字形实例调一次 `outline::glyph_path`）。三条措施：

| # | 措施 | 预期 | 判据 |
|---|---|---|---|
| 1 | **轮廓缓存**：一次 layout 内按 `(gid, size)` 缓存 `Vec<PathCmd>`，三个渲染器共享（今天每个实例都重新 `glyph.outline_glyphs().get(gid)` + `draw`，`outline.rs:91-100`）| 唯一字形 575 / 实例 4848 = **8.43×** 省；导出 ≈ 84 → **10 ms/页**（三形态合计）| 缓存命中数 == 唯一字形数；`export_ms_per_page ≤ 30` |
| 2 | **PDF 不再画路径**（走 §4.2 级 3）：PDF 导出从 ~28 ms/页 降到 ~2 ms/页（只剩 `Tj` 串拼装）| 三形态合计 ≈ **6 ms/页** | 同上 |
| 3 | **增量重排**：`BuiltBlock` 按 `(BlockId, content_width, style_id, font_fingerprint)` 缓存；改一个字 → 只重排该块 → 从该块重跑 pass 2 的 plan（plan 是纯整数游标运算，`stack.rs:77-161`，0.29 ms/页）| 100 页全量重排 = 29 ms；**从脏块起重算**（前缀页按 `PageMark` 快照复用，§2.5 顺带产物）→ 单次编辑 ≈ 1 页 ≈ **0.3 ms + 该块重排** | 已有预算 `INCREMENTAL_RELAYOUT = 16 ms`（`budget.rs`），判据现成 |

> 增量重排的**前提**是 §2.5 的 `PageMark`：没有可快照的页状态，"从脏块起重算"就只能全量重跑。
> 这是 §2.5 不只修 bug、还是性能地基的原因。

### 4.4 验收数字与测量方法（每项都要能给 CI 判）

| # | 指标 | 基线（实测） | 目标 | 怎么量 |
|---|---|---|---|---|
| V1 | `layout_ms_per_page` | **0.29 ms** | ≤ 30 ms（预算项 `PAGE_LAYOUT`）| `matia bench --font … --size 200 --rounds 5`，读 `page-layout` 行 |
| V2 | `export_ms_per_page`（单形态） | ≈ 28 ms | ≤ 30 ms（**新预算项**，见 §7-⑨）| `matia typeset` 墙钟 ÷ 页数 − V1；`hyperfine --warmup 3` 取中位 |
| V3 | `pdf_bytes_per_page`（3 页密集样张） | **1,782,000 B** | ≤ 250,000 B（级 1+2）→ ≤ 70,000 B（级 3）| `stat -f%z out/sample/lesson-3p.pdf` ÷ `pdfinfo \| grep Pages` |
| V4 | `pdf_font_bytes`（100 页） | 无字体（Type3） | ≤ 150,000 B 总量 | 解 PDF 取 `/FontFile3` 流长度 |
| V5 | `pdf_text_fidelity` | 99.96%（TD-11 的 4846/4848）| **100.0%**（序列匹配，不是位置匹配）| `pdftotext -layout` vs 源文本 `difflib.SequenceMatcher` |
| V6 | `incremental_relayout_ms` | 未实现 | ≤ 16 ms（预算项已有）| 改 1 字 → 重排，取 100 次中位 |
| V7 | `glyph_path_calls_per_export` | 3 × 实例数 = 14,544 | == 唯一字形数（575）| 计数器断言（测试内 `AtomicUsize`），不是靠"看起来快了" |

---

## 5. 模块所有权（更新版）

### 5.1 与 `docs/dev/module-ownership.md` 的差异（那份是几轮前的）

| 项 | 旧文件写的 | 现在实测 | 差异原因 |
|---|---|---|---|
| `.rs` 文件数 | 38 | **46** | 新增 `layout/build.rs`、`layout/stack.rs`、`i18n/build.rs`、5 个测试文件 |
| 行数 | 8428 | **12285** | 同上 |
| `#[test]` 数 | 133 | **158** | 同上 |
| 单写者 | 14 | **16**（+2） | 两 pass 拆分把"排版枢纽"从一个文件变成三个 |

### 5.2 新的单写者清单（16 个，必须占租约）

```
crates/matia-core/src/lib.rs               ← 模块声明汇点（不变）
crates/matia-core/src/geom.rs              ← 19 文件扇入（不变）
crates/matia-core/src/error.rs             ← 错误码契约（不变）
crates/matia-core/src/budget.rs            ← 产品阈值承诺（不变）
crates/matia-core/src/doc/mod.rs           ← 4 个 crate 扇入 + 版本门（不变；§1.2 的 P1 落点）
crates/matia-core/src/layout.rs            ← 门面 + 页级数据模型（Block/Page/PageSetup）
crates/matia-core/src/layout/build.rs      ← ★新：唯一碰字体的 pass（度量/shaping/断行/行内定位）
crates/matia-core/src/layout/stack.rs      ← ★新：唯一做纵向决策的 pass（分页/孤寡行/贴网格/Block::top）
crates/matia-core/src/line/mod.rs          ← Token 契约（不变）
crates/matia-core/src/line/kp.rs           ← Item 契约（与上一条必须同一 worker）
crates/matia-core/src/outline.rs           ← 3 渲染器 + 6 条度量断言（不变）
crates/matia-core/src/render/mod.rs        ← 子模块声明汇点（不变）
crates/matia-core/src/render/registry.rs   ← 唯一扩展点（不变）
crates/matia-core/tests/contracts.rs       ← 契约测试本体（不变）
crates/matia-ffi/src/lib.rs                ← 跨语言 ABI（不变）
crates/matia-cli/src/main.rs               ← 集成汇点（不变）
```

### 5.3 两个新增文件的所有权判定（为什么升 W-EX 而不是 W-DM）

| 文件 | 扇入 | 为什么必须单写者 |
|---|---|---|
| `layout/build.rs`（636 行）| 3（`layout.rs` 的 `mod`、`stack.rs` 的 `BuiltBlock`、`tests/break_index_invariant.rs` 经公开 API 复算）| 它是**唯一碰字体**的地方（`build.rs:5-8` 自述）。任何"改度量/改 shaping/改断行"都必须经过它，且它的产物契约（`BuiltBlock` + `BreakToLine`）是 pass 2 全部判据的输入 → 与 `line/mod.rs`、`line/kp.rs`、`outline.rs` **必须串行**（新 S1/S6）|
| `layout/stack.rs`（253 行）| 1（`layout.rs`）| 扇入小但**决策权力最大**：分页、孤寡行、`Block::top`、基线贴网格全在这 253 行里。且它与 `page/mod.rs` 的 `Grid` + `para_split_allowed` 强耦合（`:96,108,113`）→ 与 `page/mod.rs` **必须串行**（新 S3'）|

### 5.4 串行文件对（更新 §7）

| # | 文件对 | 为什么必须同一个人 |
|---|---|---|
| S1 | `line/mod.rs` ↔ `line/kp.rs` | 不变（`Item` 定义/生产/消费三处，两个 tokenizer 见 §5.5）|
| **S1'（新）** | `layout/build.rs` ↔ `line/mod.rs` | `build.rs:226-233` 消费 `tokenize_items` 的**三条约定的全部**（Box↔token 一对一、空白不是 token、禁则在 token 层）。改任一侧，另一侧的 `place_line`（`build.rs:357-491`）索引立刻错位——**编译器不报错**，只是字形错位 |
| S2 | `render/pdf.rs` ↔ `render/pdf_text.rs` | 不变 |
| **S3'（新）** | `layout/stack.rs` ↔ `page/mod.rs` | `Grid`（`page/mod.rs:61-108`）+ `para_split_allowed`（`:11-16`）的唯一生产消费者从 `layout.rs` 搬到了 `stack.rs`（`:96,108,113`），10 条实例值断言（`page/mod.rs:186` 的 `test_grid_snap_up_and_lines_for`，钉 `15_750`/`12_416`/`28_166`；`module-ownership.md` 写的"16 条"已过期）钉在那里 |
| **S3''（新）** | `layout/build.rs` ↔ `outline.rs` | `build.rs:201,224,230` 调 `vertical_metrics`/`glyph_for`/`advance`；`outline.rs` 的 6 条度量断言钉死了 hhea 数值（`12086`/`3003`）。改任一侧，另一侧的常量立刻与现实脱节 |
| S4 | `render/registry.rs` ↔ `cli/src/main.rs` | 不变 |
| S5 | `tests/gate_g6_typeset.rs` ↔ `cli/tests/e2e_typeset.rs` | 不变 |

### 5.5 已知缺陷的归属（写进所有权表，避免"没人认领"）

| 缺陷 | 归属 | 依据 |
|---|---|---|
| 两个 tokenizer（`tokenize_items` `line/mod.rs:128` 是生产路径；`tokenize` `line/mod.rs:225` 是 CLI/proptest 路径）| **D-L**（`line/` 一个 owner）| `module-ownership.md` §7.1。**注意：任务书称其为"TD-20"，但 `docs/tech-debt.md` 里没有 TD-20**（E-15）；台账里 06/07/08/10 也在 allowlist 里被引用而无条目 → 台账本身有 4 条悬空引用 |
| 拉丁词被切开（E-9）| **D-L** | 根因在 `tokenize_items` 的胶插入策略（`line/mod.rs:183-197`），不在 KP |
| 全角空格 ≡ 半角（E-7）| **D-L** | `between_gap`（`line/mod.rs:51-60`）+ 空白分支（`:155-165`）|
| 缺字静默（E-8）| **D-F + D-P 联合** | `glyph_for` 返回 `None`（`outline.rs:109`）是字体侧；"丢了不报"是 `build.rs:222-233` 的排版侧。**必须同一批人改**，否则又变成"两边都以为对方管" |
| `frag_lines` 不归零 / E-6 死循环 | **D-P** | `stack.rs:91,122,150` |
| `content.json` 读不了（E-11/E-12）| **D-D + D-X** | 解析器在 `doc/`，zip 解压在 `cli/src/zipread.rs` |

---

## 6. 后续 agent 的接口契约（签名级）

> 后续 agent 要加表格/图/公式，**只允许**按本节扩展。本节之外的新增一律视为接口变更，走 §32。
> 三条铁律：① 现有 `BuiltBlock`/`Block`/`Line`/`GlyphBox` 的字段**一个不改**；② 新增一律走"新增字段/新增变体/新增函数"，不改旧签名；③ 每条契约配一条可机检测试。

### 6.1 `build_blocks` 的返回类型怎么扩展

```rust
// ── layout/build.rs ─────────────────────────────────────────────
// 【不变】今天的入口与它的返回类型仍然存在，一行都不改调用方：
pub(crate) fn build_blocks(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
    id_offset: u32,
) -> BuiltBlocks;                       // 内部改为 `flows.iter().map(Flow::text).collect()` 后转调 build_flows

// 【新增】pass 1 的输入流。`Flow::Text` 就是今天的一切，其余是本规格新增。
pub(crate) enum Flow {
    Text { id: BlockId, kind: BlockKind, text: String },
    /// 定高盒：**不产行**，只占 `height`。Rule / PageBreak / Image / MathBlock 占位都用它。
    Fixed { id: BlockId, kind: BlockKind, height: Length, payload: FixedPayload },
    /// 表格：行盒的二维数组。行高 = max(该行单元格高)，列宽由列宽算法给出。
    Table { id: BlockId, rows: Vec<TableRowBox>, caption: Option<Box<BuiltBlock>> },
    /// 浮动体：不进正文流，由 pass 2 放到页边（`float_area_ok` 在 page/mod.rs:111 已有）。
    Float { id: BlockId, size: (Length, Length), payload: FixedPayload, anchor: BlockId },
}

pub(crate) enum FixedPayload {
    Empty,                                    // Rule / PageBreak
    Rule { thickness: Length },
    Image { resource: ResourceId },
    Math { width: Length, height: Length, depth: Length, ops: Vec<MathOp> }, // ADR-0014 边界量化
}

pub(crate) struct TableRowBox { pub cells: Vec<TableCellBox>, pub height: Length }
pub(crate) struct TableCellBox {
    pub content: Vec<BuiltItem>,   // 单元格内可多段（递归：行盒/定高盒/嵌套表——嵌套表 M2 前禁止）
    pub colspan: u16, pub rowspan: u16,
}
pub(crate) struct TableBox {
    pub id: BlockId,
    pub rows: Vec<TableRowBox>,
    /// 每列宽（已按版心归一）；`sum(widths) == setup.content_width()`
    pub widths: Vec<Length>,
    pub header_rows: u16,        // 表头行数（跨页重印用）
    pub caption: Option<Box<BuiltBlock>>,
}

// 【签名变更】BuiltBlocks 的**唯一**改动：`blocks: Vec<BuiltBlock>` → `items: Vec<BuiltItem>`
pub(crate) struct BuiltBlocks { pub items: Vec<BuiltItem>, pub grid: Grid }

// 【新增】盒子的和类型。`Lines` 就是今天的 `BuiltBlock`，逐字段不变。
pub(crate) enum BuiltItem {
    Lines(BuiltBlock),     // 行盒（今天唯一的形态）
    Fixed(FixedBox),       // 定高盒
    Table(TableBox),       // 表盒
    Float(FloatBox),       // 浮动体（不进正文流）
}
pub(crate) struct FixedBox { pub id: BlockId, pub kind: BlockKind, pub height: Length, pub payload: FixedPayload }
```

**兼容性论证（可机检）**：`build_blocks` 用今天的入参 → `items` 里每一项都是 `BuiltItem::Lines(b)`，且 `b` 与今天逐字段相同。
判据：`tests/two_pass_identity.rs`（新增）——同一语料，`build_blocks` 的 `items` 展开成 `Vec<BuiltBlock>` 后必须与"旧路径"逐字段相等；`cmp` 改前/改后的 `lesson-3p.pdf` 必须字节相同。

### 6.2 `stack_blocks` 怎么知道一个块"占多高但不产生行"

**答：给每个盒一个 `Footprint`，pass 2 只透过它看世界。**"不产行"= `lines()` 为空 + `first_baseline_offset()` 返回 `None`，高度照常从 `height()` 拿。

```rust
// ── layout/stack.rs ─────────────────────────────────────────────
/// pass 2 需要的全部信息。**加任何新盒类型都必须实现它**——这是唯一扩展点。
pub(crate) trait Footprint {
    /// 盒的总高：含盒内行距/边框/内边距，**不含**盒外间距（段后距另算）
    fn height(&self) -> Length;

    /// 盒顶 → 首基线。`None` = 该盒没有文本基线（定高盒/图/线），pass 2 **不贴网格**
    fn first_baseline_offset(&self) -> Option<Length>;

    /// 行数（行盒）/ 表行数（表盒）/ 1（定高盒）。孤寡行判据的 `total`
    fn units(&self) -> usize;

    /// 本页只剩 `avail` 时能切出几个单位。`None` = 原子盒（定高盒、图、公式）
    fn split_at(&self, avail: Length, grid: Grid) -> Option<usize>;

    /// 切分合法性闸门：行盒 → `para_split_allowed(units, at, 2, 2)`；
    /// 表盒 → `table_split_allowed(units, at, min_side)`；定高盒 → `false`
    fn split_allowed(&self, at: usize) -> bool;

    /// 切出**前** `k` 个单位的盒（不消耗原盒）。`k == units()` 时返回自身等价物
    fn head(&self, k: usize) -> BuiltItem;
    /// 切掉前 `k` 个单位后的**剩余**盒。`k == units()` 时返回 `None`
    fn tail(&self, k: usize) -> Option<BuiltItem>;

    /// 落进 `Page` 的形态（行盒 → 无，因为它经 `Block` 落地；表/定高 → `PageItem`）
    fn page_items(&self, top: Length) -> Vec<PageItem>;
}
```

三个实现的关键数值（**这就是"占多高"的定义**）：

| 实现 | `height()` | `first_baseline_offset()` | `units()` |
|---|---|---|---|
| `BuiltBlock`（行盒）| `(n-1) * metrics.pitch + metrics.ascent + metrics.descent` | `metrics.ascent + (pitch - ascent - descent)/2`（= `first_baseline(0,…)`，`layout.rs:349`）| `break_to_line.total_lines()` |
| `FixedBox` | `height`（字段直给）| `None` | `1` |
| `TableBox` | `Σ rows[i].height + rules_total` | `None` | `rows.len()` |

`stack_blocks` 的新签名（旧签名保留为薄包装，供今天的测试继续编译）：

```rust
// 【新增】主入口
pub(crate) fn stack_items(
    items: Vec<BuiltItem>,
    setup: &PageSetup,
    grid: Grid,
) -> (Vec<Page>, usize);          // (页, 字形总数) —— 与今天同返回值

// 【保留】今天的签名，内部转调 stack_items
pub(crate) fn stack_blocks(blocks: Vec<BuiltBlock>, setup: &PageSetup, grid: Grid) -> (Vec<Page>, usize);
```

放置主循环的形状（替换 `stack.rs:83-159`；**只列契约里存在的调用**，实现细节留给实现者）：

```text
for item in items:
    let fp = item.footprint();
    let mut placed = 0;                                   // 本块已落进「当前页」的单位数
    while placed < fp.units():
        // ① 算"下一个单位会落在哪里"——有首基线的盒贴网格，没有的盒按顶边累加
        let bottom = match fp.first_baseline_offset() {
            Some(off) => grid.snap_up(cursor.used + offset_of_unit(placed)) + descent_of(item),
            None      => cursor.used + fp.height(),
        };
        // ② 唯一分页判据（§2.3）
        if cursor.overflows(bottom, setup.content_height()) {
            match decide_break(fp, placed, cursor) {       // §2.5
                Break::Retreat(at) => { self.rollback(mark); placed = at; continue; }
                Break::NewPage     => { self.close_page(); self.open_page(); continue; }
                Break::Accept      => { /* 硬切 + MT-2003 */ }
            }
        }
        // ③ 落地 + 记账（★两个动作必须成对，§2.3 规则 2）
        self.place(item.slice(placed));                    // 行 → Block；表/定高 → PageItem
        cursor.advance(extent_of_unit(item, placed));      // 占高
        placed += 1;
    }
    cursor.advance(grid.pitch * item.metrics.space_rows);  // 段后距（§2.4），不是 line_height(size)
```

> `lines()` 不存在了：行盒的 `units()` 就是它的行数，`head(k)`/`tail(k)` 按行切。
> **"不产生行"的盒在 pass 2 眼里就是 `units() == 1` + `first_baseline_offset() == None`** ——
> 它占高、占位、参与溢出判定，但**不产生 `Block`**。这正是 §2.3 要修的那条：
> 今天 pass 2 只认 `Block`，所以任何"占高不产块"的东西都会被误判成"页是空的"。

### 6.3 跨页表怎么在 pass 2 里表达

**原则：表的切片是 `plan` 级的决定（和孤寡行同级），落地是 `Page.items` 里的一串 `TableSlice`，靠 `(id, fragment)` 关联。**

```rust
// ── layout.rs（Page 的数据模型）────────────────────────────────
pub struct Page {
    pub blocks: Vec<Block>,        // 不变：所有行盒（今天唯一的槽位）
    pub grid: Grid,                // 不变
    /// 【新增】非行内容。**空 vec ⇒ 与今天的 PDF 逐字节相同**（级 1 黄金判据）
    pub items: Vec<PageItem>,
}

/// 【新增】落进页的非行内容。坐标系与 `Block::top` 完全相同（页内绝对 y、原点=版心左上）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageItem {
    TableSlice(TableSlice),
    Rule { top: Length, thickness: Length },
    Image { top: Length, size: (Length, Length), resource: ResourceId },
    Math { top: Length, size: (Length, Length), ops: Vec<MathOp> },
}

/// 【新增】一段跨页表的切片。首片 `fragment == 0`，续片递增，与 `Block.fragment` 同语义。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableSlice {
    pub id: BlockId,
    /// 片段号：0 = 首片
    pub fragment: u16,
    /// 本片顶（页内绝对坐标）。**与 `Block::top` 同口径**：`top = 本片首行行框顶`
    pub top: Length,
    /// 本片占高（含框线/表头重复）
    pub height: Length,
    /// 本片包含的表行区间 `[start, end)`
    pub rows: core::ops::Range<usize>,
    /// 续片是否重印表头（`rows.start < header_rows` 时为 false）
    pub repeat_header: bool,
    /// 首片画上框线 + 表头下线；末片画下框线
    pub first: bool,
    pub last: bool,
}
```

**跨页表的四条不变量（全部可机检，缺一条就是"表丢行"）**：

| # | 不变量 | 检查 |
|---|---|---|
| T1 | **行覆盖完整**：同一 `id` 的所有 `TableSlice` 按页序 `rows` 首尾相接，且并集 == `0..rows.len()` | `Σ slice.rows.len() == n` 且 `slice[i].rows.end == slice[i+1].rows.start` |
| T2 | **片不越界**：`slice.top + slice.height ≤ content_height`（唯一例外：单行高于版心 → `MT-2003`）| 逐片 |
| T3 | **合法切点**：非末片必须满足 `table_split_allowed(n, at, min_side)` | 逐片 |
| T4 | **上下框线不重复**：`first` 的片画上框，`last` 的片画下框，中间片不画外框 | 渲染器断言（`PageItem` 序列）|

`Page` 加字段的**接口影响**（必须走 §32）：
- 构造点 **2 处**：`stack.rs:166-167`、`stack.rs:179-180`（`layout.rs:392` 是 `LayoutResult` 的构造，不是 `Page`）→ 必须同批加 `items: Vec::new()`。
- 读者：`render/pdf.rs:60,92`、`render/svg.rs`、`render/html.rs`（都只读 `page.blocks`）→ **不改就不报错**，但表/图会"消失"（静默降级）。**这是最危险的形态**：因此新增一条门禁判据——`Page.items` 非空而渲染器未消费 `items` 时，导出必须失败（`MT-4001`，不是警告）。

### 6.4 四条不可违反的不变量（每条配一个测试）

| # | 不变量 | 测试文件（新增） |
|---|---|---|
| I1 | **行数守恒**：pass 1 产出的行数 == pass 2 计划的行数 == 落进页的行数（今天 `stack.rs:48-52` 已有 `debug_assert`，要升成 release 断言 + 集成测试）| `tests/line_conservation.rs` |
| I2 | **`Page.items` 为空时产物逐字节不变**（增量扩展的黄金判据）| `tests/two_pass_identity.rs` |
| I3 | **每页占高 ≤ 版心**，唯一例外记 `MT-2003` | `tests/page_fill.rs` |
| I4 | **表片覆盖完整**（T1..T4）| `tests/table_split.rs` |

---

## 7. 写不出可机检判据的，明确"需先补规格"

| # | 缺什么 | 为什么本文不能定 | 谁来定 |
|---|---|---|---|
| ① | **节点类型到底是 40 种还是 55 种** | `Matia-产品需求文档-v2.0.md` §5.2 标题写"共 40 种"，表里**实际枚举 55 个**（我逐组数过：结构 6 + 行内 9 + 块级 6 + 表格 5 + 图 5 + 引用 8 + 页面 6 + 题库 8 + 批注 2）。开发文档 §25 又规定"M2 前不新增节点类型，现有 40 种"。**55 ≠ 40 → "新增"这条禁令无法判定** | 产品 + 架构（建议：以 55 为准改文档，或明示哪 15 个不在 v2 内）|
| ② | `FigureSub`（b1 自造 28 个）↔ `FigureGroup`（PRD）的映射 | 两个都有人写，映射方向影响 3 个渲染器 | 产品（TD-17）|
| ③ | `Section.header_odd/header_even` 的字段定义 | `mta-spec §3` 里不存在这两个字段（TD-16）| 格式 owner |
| ④ | 注区/图注/表注的**版式参数**（区高上限、分隔线、字号、行距）| 没有产品值，写不出"占多高"的判据 | 排版规范（U-01..U-05 类）|
| ⑤ | `table_split_allowed` 的 `min_side` | 现写死 2（同 TD-01 备注），产品未定 | 模板规格 |
| ⑥ | 段后距的产品值（0.5 行 / 1 行 / 0.5em）| 本文只规定"必须是整数个网格行"，**不给具体值** | 排版规范 |
| ⑦ | 目录/页码的**不动点迭代上限** | 没人定过，无上限就无法判"收敛" | 架构（建议写进 ADR）|
| ⑧ | **是否允许 hb-subset 血统的实现进入依赖树**（`klippa`）| `deny.toml` 机械只禁 4 个名字；D12 原文是"禁 HarfBuzz **系**"，子集器算不算"系"没裁决过 | 架构（ADR）|
| ⑨ | **新预算项 `page-export` 的阈值** | `budget.rs` 注释写明"绝对阈值不随机器调整，改它等于改产品承诺"；本文**不自建阈值**，只给实测（≈28 ms/页/形态）| PRD §23.1 |
| ⑩ | 缺字是**硬错**（拒绝导出）还是**警告** | 影响 `MT-3003` 的语义与三条 e2e | 产品 |
| ⑪ | 标点挤压的产品规则（哪些标点、挤到几成）| `compress_consecutive` 已实现"连续标点总宽 ≤ 1em"，但"哪些算连续"未定 | 排版规范 |
| ⑫ | `TD-20` 这个编号 | 任务书引用它，**仓库里不存在**（E-15）；台账只增不删（STD-D10），要新分配 | D-A（台账 owner）|

---

## 8. 一页速查（给实现者）

```
能排什么：Paragraph / Text / Exercise / Heading（全部降级为一级）
唯一的盒：BlockKind{Heading1, Paragraph}  ×  BuiltBlock{lines, break_to_line, metrics}
唯一的页：Page{blocks, grid}              ×  Block{id, fragment, kind, lines, top}

像素/坐标：一切经 layout::page_point（坐标契约）；Block.top = 首行基线 − ascent（页内绝对）
行/断点：只经 BreakToLine::split_point 换算；total 取 total_lines()，不取 lines.len()
分页：PageCursor{used, has_content, frag_lines}(§2.3) + PageMark 回滚(§2.5)
段距：grid.pitch × space_rows(§2.4)，不是 line_height(size)

shaping（★2026-12-12 已转向 HarfBuzz，ADR-0018）：
  今天（接入前）：cmap + hmtx advance + hhea 度量 + 0.25em 中西文胶 + 禁则惩罚点
  之后（T-21…T-25）：HarfBuzz 出 (gid, x_advance, y_advance, x_offset, y_offset, cluster)
     → 26.6 定点换 1/1000pt 只许整数（STD-A16）；Token 吃 x_off/y_off
     → 禁则按**簇**（连字 1 字形 N 码点）；BreakToLine 行号空间 = 簇下标
     → 缓存键 {font_hash, size, script, dir, features(bitset), run_hash}，命中率 >95%
  仍是我们做（与 HarfBuzz 无关，S 级）：空格分类宽度、缺字报错 MT-3003、词内不断行、标点挤压接线
  仍是我们做（HarfBuzz 给了原料，但活没少）：段落级 bidi（UAX#9）、竖排坐标轴、变体选择的样式继承
  不许做：shape/ 里出现 break_/paginate/justify（不接管排版，§3.3.6）

插件引擎（★ADR-0019，0 行）：
  边界：插件只碰 NodeId + NodeView + 命令式写接口；不碰 Tree/Node 指针（H4）
  钩子：before_layout（可改文档）/ after_layout（只回注解，不许改几何 —— 否则三形态同源失效）
  presenter：546 行 → 约 1,000–1,150 行（plugin_api / plugin_cmds / undo 三处）
  命令：内置 230 条不动；插件命令一律 plugin.<id>.name，不进 COMMAND_COUNT
  撤销：PatchSource::Plugin(id) 独立桶；mergeable 的 discriminant 比较必须改成精确比较
  错误码：MT-7xxx + category_key 加 error.cat.plugin + 5 语言（STD-P13 会硬红）
  前置卡点：Node 没有 props（P1）→ 题目编号/参考文献/条款编号这 3 类插件今天写不出来

导出：PDF 1.82MB/页（98.7% 是可见轮廓，同字重复 8.43×）
  级1 Type3 CharProc 携带轮廓  → 228KB/页（无新依赖、0 ADR）
  级2 Flate                   → 71KB/页（+1 依赖）
  级3 CFF 子集 + Identity-H   → 58KB/页（3 页密集）/ 7.8KB/页（100 页）  [skrifa 不能子集]
```

---

## 9. 插件引擎对引擎侧的接口要求（ADR-0019）

> **定位**（ADR-0019）：插件是**项目最核心的差异化能力**，不是附属功能。
> 本节只回答一个问题：**为了给插件当宿主，`core` / `presenter` / `render` 各自要长成什么样。**
> 插件 ABI 的 Python 侧细节不在这里（见 ADR-0019 与 T-30 的规格产出）。
> 状态：**全部待做**。今天 `ls crates/matia-plugin` = 不存在，`grep -rn 'plugin' crates/ --include=*.rs` = 0 命中。

### 9.1 三层边界（一句话说清"插件能碰什么"）

| 层 | 谁拥有 | 插件能碰 | 插件**不能**碰 |
|---|---|---|---|
| 文档模型 | `core::doc` | `NodeId` 字符串 + 只读 `NodeView` 快照 + 命令式写接口（`set_props`/`insert`/`remove`） | `Tree` / `Node` 的引用或指针（AGENTS.md **H4**） |
| 排版几何 | `core::{line,page,layout}` | 只在 **before/after layout 两个钩子**上收发"请求与注解" | `GlyphBox` 的坐标、`Block.top`、断点序列 |
| 视图 / 命令 | `presenter` | 注册菜单项 / 工具栏按钮 / 面板；执行命令 | 直接改 `UndoStack` 的内部队列、抢内置 230 条命令 ID |

**依赖方向硬约束**：`matia-plugin → {matia-core, matia-presenter}`；**`presenter` / `core` 不得依赖 `matia-plugin`**
（否则 CLI 与 FFI 全被迫背 Python 运行时，`docs/dev/module-ownership.md` 的依赖图会变成环）。

### 9.2 对 `core` 的要求

#### 9.2.1 只读快照（今天可做的最小接口）

```rust
// 放 crates/matia-core/src/facade.rs（已有 DocumentCodec/ 门面，不新开文件）
pub struct NodeView<'a> { pub id: &'a str, pub kind: &'a str, pub text: &'a str, pub parent: Option<&'a str> }
pub trait DocumentSnapshot {
    fn root(&self) -> &str;
    fn children(&self, id: &str) -> Vec<NodeView<'_>>;
    fn select(&self, kind: &str) -> Vec<NodeView<'_>>;      // ADR-0019 示例里的 doc.select(kind="Exercise")
}
```

**注意一个真实卡点**：ADR-0019 的示例插件写 `q.props["number"] = ...`，而 `doc::Node` **没有 `props` 字段**
（本文 §1.2 的 **P1**，实测 E-14）。所以**第一阶段的插件只能改 `text` / 插入删除节点，改不了属性**；
要支持"题目编号/参考文献格式"这类核心场景，**P1 必须先解决**——这不是插件引擎的活，是文档模型的活。
排期必须把这条单列（见 §9.7）。

#### 9.2.2 排版钩子（ADR-0019 的"before/after layout"）

```rust
pub struct LayoutRequest<'a> { pub setup: &'a PageSetup, pub doc: &'a dyn DocumentSnapshot }
// after_layout 只能回"注解"，不能回几何
pub struct LayerAnnotations { pub highlights: Vec<(BlockId, Range<usize>, u8)>, pub warnings: Vec<String> }

pub trait LayoutHooks {
    fn before_layout(&mut self, req: &mut LayoutRequest<'_>) -> Result<(), Box<dyn std::error::Error>>;
    fn after_layout(&mut self, res: &LayoutResultView<'_>) -> Result<LayerAnnotations, Box<dyn std::error::Error>>;
}
```

**红线（必须写成测试）**：`after_layout` 的返回值**不得**改变任何 `GlyphBox` 的坐标/字形/页归属。
理由：三个渲染器共用同一份 `LayoutResult`（STD-T03），一旦允许插件改几何，而 PDF/SVG/HTML 各自已渲染完，
"三形态同源"当场失效。插件想改版面 → 改文档 + 重新跑 `layout`，不是 patch 结果。

判据：`test_layout_hook_cannot_change_geometry`——钩子返回注解后，`LayoutResult` 的
`(page, block, line, gid, x, y)` 五元组序列**逐字节相同**；`test_layout_hook_annotations_do_not_break_exports`——
三形态导出的字节与"无插件"时相同（注解只进 GUI 叠加层，不进 PDF）。

#### 9.2.3 与 shaping 缓存的关系（容易被忽略）

插件在 `before_layout` 里改文本 → 需要让 shaping 缓存失效。**天然满足**：`ShapeKey.run_hash` 变了键就变了（§3.3.4）。
但**不许**给插件一个"清空缓存"的接口——那会让"增量重排 <5ms"变成不可证明的承诺
（`budget.rs` 的 `INCREMENTAL_RELAYOUT = 16ms` 是产品阈值，改它要 ADR）。

### 9.3 对 `presenter` 的要求（逐项，含行数估算）

现状：`presenter` 共 **546 行**（`lib.rs` 11 / `commands.rs` 107 / `undo.rs` 428，实测 `wc -l`）。
插件接入后**估 1,000–1,150 行**（+85%~110%）。这个数字是**估算**，判据是落地后 `wc -l` 实测，别把它当承诺。

| # | 改什么 | 现状 | 改成 | 估算行数 | 验收判据 | 任务 |
|---|---|---|---|---|---|---|
| 1 | **文档 API（端口）** | 无 | 新增 `presenter/plugin_api.rs`：`DocumentApi` trait（`select`/`get_props`/`set_props`/`insert`/`remove`/`txn`）+ `NodeView` 转发 | +250~350 | 插件侧**只能**拿到这个 trait 对象；`grep -n 'Tree\|&mut Node' crates/matia-presenter/src/plugin_api.rs` 只允许出现在 `impl` 内部、不出现在 `pub` 签名（B-1，人工判据） | T-33 |
| 2 | **动态命令表** | `commands.rs`：`GROUPS` + `COMMAND_COUNT=230` + `OnceLock<Vec<Command>>`，`Command{id:&'static str, title_key:&'static str}` | 拆成 `CommandTable { builtin: &'static [Command], dynamic: BTreeMap<CommandId, DynCommand> }`；`DynCommand{ id: Box<str>, title: Box<str>, plugin: Box<str> }` | 107 → ~170~200 | ① `registry()` **仍是 230 条**（`test_command_registry_is_platform_independent` 不许改）；② 新增 `test_plugin_command_id_prefixed`（ID 必须 `plugin.<id>.` 开头）；③ 新增 `test_plugin_commands_never_enter_builtin_registry` | T-31 |
| 3 | **撤销栈加 `PatchSource::Plugin`** | `PatchSource{Human, Ai(String), Import}`；`UndoStack{human, ai}` 两桶 | 加 `Plugin(String)` 变体 + `plugin: BTreeMap<String, VecDeque<Patch>>` 按插件分桶；新增 `undo_plugin(&str)` / `redo(&mut self, p: Patch)` | 428 → ~470~490 | 见下方"撤销栈的三个坑" | T-32 |
| 4 | **`lib.rs` 挂模块** | 11 行 | +2 行 `pub mod plugin_api; pub mod plugin_cmds;`（**末尾追加**，不重排） | +2 | `#![deny(unsafe_code)]` 仍在（G2b R5） | T-31 |

#### 撤销栈的三个坑（这一节比行数重要）

**坑 1：`mergeable()` 用 `discriminant` 比较来源，加 `Plugin(String)` 后会串味。**

```rust
// 现状（undo.rs:100）：只看"变体种类"是否相同
if std::mem::discriminant(&self.source) != std::mem::discriminant(&next.source) { return false; }
// Plugin("A") 与 Plugin("B") 的 discriminant 相同 → 两个插件的改动会被误合并成一步
```

必须改成**精确来源比较**（`PartialEq` 已有 derive；`Ai`/`Plugin` 比名字）。
判据：`test_undo_does_not_merge_across_plugins`——两个插件在 500ms 内各改同一节点，`undo_plugin("A")` 只撤销 A 的那一次。

**坑 2：`redo_human()` 会把 patch 塞进人类栈。**

```rust
// 现状注释（undo.rs:200-203）已经说清"不按 source 分发"，但实现是 push 进 human
pub fn redo_human(&mut self, p: Patch) { self.human.push_back(p); /* … */ }
// 插件改动撤销后走到这里 → 它变成"人类改动"，下一次 undo_human 会把插件的改动撤掉
```

必须新增 `pub fn redo(&mut self, p: Patch)`：按 `p.source` 回**原来的桶**；`redo_human` 保留给壳层兼容（STD-A06 不删公开项）。

**坑 3：插件事务边界与 patch 生成。**

一次插件调用 = 一个事务 = 一个 `Patch`，**由宿主在事务边界算 diff**（`Patch::from_diff(before, after, PatchSource::Plugin(id), now)`），
不是插件自己拼 patch。理由：插件进程崩溃/超时时，宿主手里必须有"调用前"的快照才能回滚；
插件自报 patch 等于让崩溃的进程决定宿主状态。

判据：`test_plugin_txn_rolls_back_on_crash`——模拟插件在事务中途 panic，`Tree` 与调用前**逐字段相等**，`UndoStack` 深度不变。

### 9.4 对 `render` 的要求

| 项 | 要求 | 判据 |
|---|---|---|
| 导出钩子 | 插件只拿到 **只读** `LayoutResultView` + `ExportOpts`，返回"要不要继续"或者"我自己写完了"；**不许**注册 `Exporter`、不许拿 `ExporterId` | `grep -c 'ExporterId' crates/matia-plugin/` = 0；`test_registry_has_three_builtin_exporters` 仍绿 |
| 自定义输出 | 插件要写 `.docx`/自定义格式，**自己写文件**（走了 `fs.write` 权限），不经过 `Registry` | M7 冻结只约束**内置**形态（见 `00-index.md` §4） |
| 三形态一致性 | 插件导出**不**参与 STD-T03（"三形态同源"只约束 PDF/SVG/HTML） | 文档不新增不变量，只澄清范围 |

### 9.5 错误码与 i18n（会立刻红的两处）

插件新增错误段 **MT-7xxx**。**注意 `Code::category_key()` 的 `match` 是 `number()/1000`**，
今天只覆盖 1/2/3/4，**5 与 7 全部落到 `_ => "error.cat.internal"`**：

| 编号 | 语义 | 触发面 |
|---|---|---|
| MT-7001 | 插件清单非法（`plugin.toml` 解析失败 / 缺 `api_version`） | 安装/加载 |
| MT-7002 | `api_version` 不兼容（宿主 1，插件要求 2） | 加载 |
| MT-7003 | 权限未授予（`net`/`fs.*`/`exec` 未授权就被调用） | 运行期 |
| MT-7004 | 插件超时（默认 5s，可配上限 30s） | 运行期 |
| MT-7005 | 插件崩溃（进程异常退出 / Python 异常） | 运行期 |
| MT-7006 | 插件事务被拒（越权改节点 / 改几何） | 事务边界 |

两处必改（不改就红）：
1. `error.rs` 的 `category_key()` 加 `7 => "error.cat.plugin"`（并按 §28 规则 3 只给 key、不写中文文案）；
2. `crates/matia-i18n/i18n/` **五个语言文件**都要加 `error.cat.plugin` 键——`test_i18n_key_sets_equal` 是构建期硬门，
   漏一个语言的 key 就直接编不过（这是**好事**：它证明 i18n 的键集合契约仍然有效）。

### 9.6 插件明确**不做**的（写死，防止后期发散）

| 不做 | 理由 |
|---|---|
| 插件改排版几何 | 三形态同源（STD-T03）当场失效；要改版面就改文档再重排（§9.2.2） |
| 插件给 `.mta` 引入新节点类型 | `format_version` 与向后兼容是全局契约（STD-D03/D04）；M7 冻结（STD-R02） |
| 插件注册 `Exporter` / 占用 `ExporterId` | 内置形态冻结（§9.4）；插件自有格式自己写文件 |
| 插件命令进 `COMMAND_COUNT` | 三端命令表必须相等（STD-P08 的适用范围见 `00-index.md` §4） |
| 插件直接碰文档内存 | AGENTS.md **H4**；`01-api.md` STD-A17 的公开面登记会把它暴露出来 |
| 插件在渲染管线里拦截字形 | 那等于让插件决定"印出来是什么"，与"能付印、能过审"的产品承诺冲突 |

### 9.7 工作量（第一阶段，估；判据是落地后实测）

| 工作 | 人日 | 备注 |
|---|---|---|
| `matia-plugin` 骨架 + `plugin.toml` 解析 + 权限模型 | 8 | 权限枚举第一批 7 个（`doc.read`/`doc.write`/`ui.menu`/`fs.read`/`fs.write`/`net`/`exec`，来自 ADR-0019；**细化粒度以 `docs/dev/plugin-spec.md` 为准**，本文不重复它） |
| CPython 嵌入（pyo3）+ `matia` 宿主模块 + 异常/超时 | 12 | GIL 与"插件卡死不卡界面"必须一起解决（ADR-0019 验收第 2 条） |
| `presenter` 的 `plugin_api` + 动态命令表 + 撤销栈（§9.3 四项） | 10 | 含 §9.3 的三个坑 |
| `LayoutHooks`（§9.2.2）+ 注解层 | 4 | 只做"注解"，不做"改几何" |
| 3 个示例插件（题目编号 / 参考文献 GB/T 7714 / Excel 导入） | 9 | ADR-0019 验收第 5 条硬要求 |
| 错误码 + 5 语言文案 + 文档 | 3 | §9.5 |
| **合计** | **46 人日** | 不含 **P1 props 通道**（那是文档模型的活，见 §9.2.1 的真实卡点） |

> **不要把这 46 人日当成"插件就做完了"**：§9.2.1 指出的 **P1（`Node` 没有 props）** 是插件核心场景
> （题目编号、参考文献格式、条款编号）的**前置**。P1 不做，3 个示例插件里 2 个写不出来。

---
