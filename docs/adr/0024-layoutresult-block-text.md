# ADR-0024：`LayoutResult` 的块文本通道——书签标题按块文本、PDF 文本层 100%

- **日期 / Date**：2026-12-13
- **状态 / Status**：**草案（Proposed）**——2026-12-13 T-073（S-19）实现完成后提出，待 D-21 决策人复核后转 Accepted
- **决策人 / Decision owner**：**<待填：项目负责人（老板）>**　**评审人 / Reviewers**：**<待填：架构 / 排版 owner>**
- **关联 / Related**：D-21（S-19 裁决：做）；`docs/dev/spec-gaps.md` S-19；`docs/dev/work-split.md` T-073；
  `docs/dev/numbering-crossref-spec.md`（T-071/T-072 的编号文本）；`docs/dev/editing-layer-spec.md` §2.1/§3.4
  （"块文本"的既有定义与被否决的"从字形反查"三条理由）；ADR-0011（`LayoutResult` 是唯一素材层）；
  ADR-0017（Type0/CID 文本层）；`docs/verify/render.verify.md`（书签判据）
- **落地 / Implementation**：T-073（`crates/matia-core/src/layout.rs` / `layout/build.rs` /
  `layout/stack.rs` / `render/pdf.rs` / `render/pdf_text.rs`；任务 T-072 把编号接成默认后同批交付）；
  测试 `crates/matia-core/tests/pdf_text_100.rs`（2 条任务书钉死名字的判据 + 1 条通道判据）

---

## 1. 背景 / Context

S-19 的原文：**"书签标题的文本来源：`LayoutResult` 没有块文本，T-005 只能从标题块字形的
`ch` 按簇反推 → 空白（KP 胶）丢失、连字只取首码点。"** D-21 的裁决只有一句话：**做**——
块文本/簇→文本映射进 `LayoutResult`（或等价通道），书签标题按块文本、文本层 100%。

### 1.1 病根是**通道形态**，不是某处实现笔误

- 排版 pass 1（`layout/build.rs`）手里**有**块文本（`Flow::Text.text`），但它只被用来
  tokenize，随后被丢弃：`BuiltBlock` 只有行/字形/度量，`Block` 再带走行与纵向几何。
  于是 `LayoutResult` 的公开面**只有字形**。
- 字形上确实有 `GlyphBox::ch` 与 `cluster_start/cluster_end`（T-E1 为编辑层加的）。
  但两者**都不足以还原文本**：
  1. **空白是 KP 的胶，不产字形**——`office flow` 的英文空格在字形序列里根本不存在；
     从字形反推必然丢空格（书签 `/Title` 与文本层都丢）。
  2. **连字一个字形覆盖多个码点**：`fi`/`fl`/`ffi` 在 `GlyphBox::ch` 里只能装第一个
     码点（`fi` → `f`），另一个码点没有载体。
  3. 反过来"把整段源文本塞进 `ch` 之类"也不行：`ch` 是 `char`，且排版几何/编辑层
     都依赖它等于簇首字符。
- 这三个事实在 D-21 之前都是**已登记的限制**：`render/pdf.rs` 的 `OutlineEntry` 注释、
  `docs/tech-debt.md` TD-19、`shape_wire.rs` 的大幅面测试注释都写着同一句话
  （"修它要给 ToUnicode 做一字形→多字符映射，那是 S-19 的活"）。

### 1.2 为什么不能"给 PDF 导出传 `Tree`"（S-19 列的替代方案）

`Exporter::export(&LayoutResult, &FontRef, &ExportOpts)` 是渲染层的**唯一扩展点**
（开发文档 §22）。给 PDF 导出塞 `&Tree` 会：
1. 打破渲染层与语义树的解耦（HTML/SVG 不读树，PDF 却要读，三个导出器从此契约不同）；
2. 让"同一次 layout、三份输出"的前提失效（PDF 拿到的文本可能来自另一棵树），
   `scripts/sample.sh` 的"三份输出来自同一次 layout"与 I2 黄金判据都失去意义；
3. 引擎缓存/增量重排（`LayoutCache`）返回的可能不是原始树，导出器却要反查树。

所以 S-19 的"或等价通道"必须落在 `LayoutResult` 这一层：**排版结果自带块文本**。

## 2. 选项 / Options

| 方案 | 形态 | 优点 | 代价 | 结论 |
|---|---|---|---|---|
| **A. `Block.text: String`**（选定） | 每个块（含跨页片段）带完整块文本；生成块（表格/目录/页码/注区）为空串 | 与既有 `Block` 生命周期完全同构；`Clone/PartialEq/Eq` 可派生；PDF 侧"块 → 文本"零查找；编辑层已有"块文本"概念（`DocMap`）可直接对齐 | `Block` 字面量构造点必须同批补字段（见 §4 兼容性）；片段重复携带整块文本（几 KB 级） | **选定** |
| B. `LayoutResult.block_texts: Vec<String>`（按 `BlockId` 索引） | 结果级平行表 | 不碰 `Block` | ① 生成块的 id 在文本 id 空间外（表格/TOC/页码），表要么留空洞、要么引入第二套 id 规则；② 跨页片段仍要按块 id 查表；③ 编辑层/渲染层每个消费者都要多查一次表，且 `LayoutResult` 的 `Eq` 语义变复杂 | 否决 |
| C. 在 `GlyphBox` 上塞"整簇文本"（如 `cluster_text: String`） | 每字形一份 | 文本层映射最直接 | ① 每字形一次分配（4843 字形/3 页；大文档放大）；② 书签标题仍需把整块拼出来；③ 编辑层"块文本"概念没落地，`DocMap` 仍要另找来源 | 否决 |
| D. 渲染入口加 `Tree` 参数 | 换 `Exporter` 签名 | 不碰 `LayoutResult` | 见 §1.2 的三条理由 | 否决 |

**为什么"块文本"而非"簇→文本映射"单独建表**：S-19 的措辞是"块文本/簇→文本映射"，
两者等价（簇区间已经是块文本的字节区间，`GlyphBox::cluster_start/cluster_end` 的不变量
就是"块文本的 UTF-8 边界"）。选块文本只要**一个字段**，簇映射是从它派生的。

## 3. 决定 / Decision

1. **`Block` 增加 `pub text: String`**（通道的唯一定义见 `layout.rs` 该字段文档）：
   - 普通文本块：pass 1 实际 tokenize 的字符串（标题在编号入口下含 `编号 + 全角空格`；
     聚合块是子节点 text 用 `' '` 拼接后的串——与 `paragraphs_indexed` 第 3 项**逐字节相同**，
     即编辑层规格 §3.4 的"块文本"，**不是** `Node.text`）；
   - 同块的多个跨页片段**各带完整块文本**（簇字节偏移是块内绝对偏移，不做片段切片）；
   - 生成块（表格/目录/页码/注区/定高盒）为**空串**：它们没有"单一源文本"的对齐关系
     （簇区间按单元格/条目局部编号），渲染侧见到空串走旧的字形反推兜底——这是
     它们**正确**的行为，不是缺省。
   - `BuiltBlock.text` 是 pass 1 的载体；`stack.rs` 落页时查表（`block_texts`）带到 `Block`；
     `edit/layout_cache.rs` 的 pass 1 产物同样携带，所以增量结果与全量继续逐字段相等。
2. **PDF `/Outlines` 标题取块文本**（`render/pdf.rs::outline_entries`）：`/Title` 直接是
   `block.text`（编号入口下含 `1　` 前缀），逐字保真；无块文本的标题块才退回字形反推
   （防御路径，今天的标题块都有块文本）。
3. **PDF 文本层映射按块文本对齐**（`render/pdf.rs::text_items`，两条写入路径 Type0/Type3
   共用；`render/pdf_text.rs::TextLayer` 的键从 `(gid, char)` 扩展为 `(gid, 映射文本)`，
   ToUnicode 目标串允许 0..n 个 UTF-16 码元）：
   - **一码一字形实例**：`text_items` 与 `line.glyphs` **一一对应**，文本层码数仍等于
     排版字形实例数（`tests/pdf_size.rs` 的码数不变量不破）；
   - **多码点簇**：同一簇的连续字形按字符序分摊簇文本（1 字形多码点 = 连字；
     多字形簇的后续字形分不到字符时映射为空串，不写 ToUnicode 条目）；
   - **空白回填**：两个簇之间的空白（KP 胶，源文本里有、字形里没有）挂到**前一个**
     簇最后一个字形的映射尾部（`"o" + " " → "o "`；行末同理，下一行首簇之前只消费一次）。
     全角空格 U+3000 也走这条（编号与标题之间的分隔因此 100% 保留）。
   - 公开可观测面：`render/pdf::to_pdf_text(&LayoutResult) -> String`（行分隔 `\n`；
     去掉行分隔后 == 源块文本序列，逐字节相等）。它与两条写入路径共用 `text_items`，
     不是平行实现。
4. **`to_pdf_text` 进入公开面**（`tools/api-surface.txt` 登记）；`TextLayer::intern` 保留为
   `intern_mapped` 的单字符包装（既有调用方/文档不破）。

### 3.1 明确不做（保留缺口）

1. **生成块（表格/目录/页码/注区）的文本层仍是字形反推**：它们的"文本"是排版期生成的，
   没有块文本对齐关系；其间的空白（如目录条目标题里的空格）仍可能丢。要根治得给
   生成块也带"分条目的块文本"，立项另议。
2. **RTL（T-41）**：`text_items` 假定簇起点单调不减（LTR 视觉序）；RTL 段落的簇序是
   逻辑逆序时**整体退回字形反推**（旧行为），不产错序文本。T-41 接 bidi 时同批改这里。
3. **纯语法层面的 bidi/ZWJ 等**：不在本 ADR 范围。
4. `/Title` 的可点击性（`/Link`）、图/表目录属 T-019/T-005 后续，不在本通道范围。

## 4. 后果 / Consequences

### 4.1 契约与兼容性

- **`LayoutResult` 的契约变更点只有一个**：`Block` 多一个 `pub text: String`。
  `PageSetup` 字段集不变（`tests/contracts.rs` 钉着），`Page`/`Line`/`GlyphBox` 不变。
- **构造字面量必须同批更新**：`Block` 是 `pub` 结构体、字段全 `pub`，加字段会让所有字面量
  编译失败。这是**有意**的（Rust 的穷举性在这里是优点：编译器把所有消费者点出来）。
  本批更新了：`layout/stack.rs`（生产构造点 2 处 + 注区块）、`tests/hit_test.rs`、
  `tests/selection.rs`、`tests/caret.rs`、`crates/matia-presenter/tests/plugin_api.rs`
  （合成几何的夹具，补 `text: String::new()` 不改变任何断言语义）。
- **几何零变化**：`text` 不参与 `stack` 的任何纵向/横向决策，三个渲染器的字形位置只读
  `lines`；`tests/two_pass_identity.rs`、`tests/incremental_relayout.rs`、样张 sha
  证明"加字段本身不改几何"（**有意的**字节变化来自 T-072 编号默认与 T-073 ToUnicode，
  见 `docs/dev/visual-baseline.md` 的记账）。
- **与编辑层的对齐**：`Block::text` 的字节坐标系 == `GlyphBox::cluster_start/end` 的坐标系
  == `DocMap` 的块文本坐标。这一条让 R-27② 的"编辑层未接编号入口"仍是**记账中的缺口**
  （缓存块文本现已与全量同源同编号，`tests/incremental_relayout.rs` 钉着），但 `DocMap`
  的节点级映射按设计仍以未编号文本为准（改标题编号不产生编辑偏移，见编辑层规格 §3.4）。

### 4.2 产物变化（明确基线变更，T-072 同批）

- 含标题样张的 PDF/SVG/HTML 字节**必然变**：标题块多出编号字形（`1` / `1.2` / `1.2.3`；
  编号与标题之间的全角空格是胶、不产字形），字形数 4843 → 4844（lesson-3p）。
  旧 sha `a0b2026…/294ff18…/53dfe10…` → 新 sha `175883f…/2157bec…/9965415…`
  （记账位置：`docs/dev/visual-baseline.md`，由 integrator 收口）。
- 文本层 ToUnicode 目标串会出现**多码点**（连字/带空白的映射）：`tests/pdf_size.rs` 的
  "唯一字形数"判据因此升级为"唯一 (gid, 映射文本) 数"（T-073 有据更新；码数不变量不变）。
- 书签 `/Title` 从"字形反推"变成"块文本"：既有 `tests/render_outlines.rs` 的期望
  （源标题 + 编号规则）同批更新——**不是放宽**，而是书名号/空格/连字从今天开始必须
  逐字相等。

### 4.3 性能

- 排版：每个文本块多一次 `String`（pass 1 的 `Flow` 里本来就有，克隆一次量级 ~KB/块）；
  落页阶段每个片段头查一次表 + 克隆一次块文本，O(块数 + 片段数)。
- 增量重排：**必须避免**每轮 O(块数) 的文本复制——`block_texts` 只登记 `&str` 借用
  （T-073 实测：带 clone 的实现让 B1 压力书（846 块）的增量从 3 ms 抬到 21 ms，
  超 16 ms 预算；改成借用后回到 3 ms，`tests/incremental_relayout.rs` 钉着）。
- 同批把 `numbering()` 里 `node_block_with` 的 O(n²) 子节点扫描改成预计算
  `crossref_parents`（编号默认启用的前置优化；见该字段文档）。

### 4.4 可观测面

- 新增 `pub fn to_pdf_text(&LayoutResult) -> String`（`tools/api-surface.txt` 非契约）；
- `pub fn TextLayer::intern_mapped`（非契约；`intern` 保留）；
- `Block.text` 是新的公开字段（API 面变更，ADR 本条目即记录）。

## 5. 推翻条件 / Reversal conditions

出现以下任一情况时重开本 ADR：

1. **渲染层被迫读 `Tree`**：如果 PDF 之外的导出器也需要语义树才能正确出字，说明块文本
   通道不完整，应重新考虑"给导出传树"而不是继续在 `Block` 上加字段。
2. **`Block` 字面量构造点扩散到仓库外**（如插件/第三方渲染器直接构造 `Block`）：
   再加字段的成本不可控，应改为"带默认值的构造函数 + 私有字段"或版本化布局结果。
3. **文本层保真要求从"序列 100%"升级到"位置级 100%"**（如逐字符 caret 到 PDF 坐标）：
   需要给每个字符记来源区间/位置，单靠 `Block.text + cluster 区间` 不一定够。
4. **T-41（bidi/RTL）落地**：`text_items` 的单调解假定会失效，需要按 bidi 重写映射
   （见 §3.1-2），届时本 ADR 的"决定 3"要重写。

## 更新（2026-12-13）：生成块已接入（R-33，`8efbf26`）

§3.1-1 的"生成块仍走字形反推"已过时：表格行块/目录行/页码/脚注区块现在都填 `Block.text`，
文本层对含表/目录/脚注文档也 100% 序列保真。仍保留的旧路径只有 RTL/bidi 行（T-41 未做）。
