# 引擎请求（桌面壳 v0 → 引擎那一摊）

> 来源：T-024 桌面壳 v0（`crates/matia-desktop/`，架构见 [`desktop-shell.md`](desktop-shell.md)）
> 状态：**四条全部未阻塞** —— v0 用现有公开 API + 本地补齐绕过去了，每处代码里都标了 `R-0x`。
> 规则：**壳不改引擎**（T-024 的硬约束）。本文件只提请求，签名与理由写到这里。

---

## R-01　把 `.mta` 容器层公开成 `matia_core::container`

**要什么签名**

```rust
// crates/matia-core/src/container.rs（新增模块）
/// 读一个 STORE 条目（`.mta` 是 STORE zip：manifest.json + content.canonical）
pub fn read_entry(bytes: &[u8], name: &str) -> Result<Vec<u8>>;   // 错误码 MT-1001
/// 容器 → 语义树（特性门 → 解码一次做完）
pub fn open(bytes: &[u8]) -> Result<doc::Tree>;                    // MT-1001/1002/1003/1005
```

**为什么**

`.mta` 的**唯一**现成读者在 `crates/matia-cli/src/zipread.rs`（闭源 crate 的私有模块）。
桌面壳是第二个读者，今天抄了 120 行（`crates/matia-desktop/src/mtafile.rs`）：
STORE-only、无 ZIP64、中央目录逐条目扫描、`find_eocd` 回退 64 KiB 注释。

**卡在哪**

同一个容器格式现在有**两份解析器**。任何格式演进（新增条目、将来支持 deflate）
必须改两处，且第二处是闭源的 —— 这正是 §32「唯一入口」想避免的形态。

**桌面壳今天怎么办**：抄了一份，`mtafile.rs` 里 19 条测试（含 500 次随机字节 + 每一个截断前缀
不得 panic）。R-01 落地后整文件删除。

**风险**：`CLI` 的 `zipread` 有自己的 4 条测试；迁移时两份行为必须逐字节相同
（建议先加一条「同一份 `.mta`，两个实现读出的 `content.canonical` 字节相同」的测试）。

---

## R-02　`LayoutEngine::layout_tree(&Tree)` + 公开 `paragraphs(&Tree)`

**要什么签名**

```rust
// facade.rs：新增方法（按 §32 R2：必须带默认实现）
fn layout_tree(&self, tree: &Tree, font: &FontRef<'_>, setup: &PageSetup) -> Result<LayoutResult> {
    self.validate_setup(setup)?;
    Ok(crate::layout::layout(tree, font, setup))
}
/// 「哪些节点真的进了排版、各自是第几块」—— 双版式与壳层大纲都靠它对账
pub fn paragraphs(tree: &Tree) -> Vec<(BlockKind, String, usize /*node index*/)>;  // 现为私有 fn
```

**为什么**

两个需求叠在一起：

1. `product-boundary.md` §2.4 已经把「门面缺口：`LayoutEngine` 没有 `layout_tree(&Tree)`」
   写在表里。桌面壳今天只能调 `raster::Renderer::layout`（它存在，但没有门面契约背书）。
2. **R2 大纲要「标题 → 页码」**。页码只能从 `LayoutResult.pages[].blocks[].id.0` 反查，
   而块下标是 `paragraphs()` 过滤后的序号 —— 壳层必须**照抄**那份过滤规则
   （`Heading`/`Paragraph`/`Exercise`/`Text` 四类 + 空文本聚合子节点 + 仍为空则不入排版），
   才能把「第 3 个标题」对到「第 5 块」。

**卡在哪**

过滤规则是 `layout.rs` 里的私有 `fn paragraphs`。抄一遍 = 规则一改壳就静默错位
（大纲点某个标题跳到别的页），而且**不会有任何测试红**。

**桌面壳今天怎么办**：`engine.rs::node_block_index()` 逐条镜像那 4 条规则，注释里点名出处，
并有测试 `test_node_block_index_matches_paragraphs_filter` 钉住（含 `Table` 节点与空段落两个负控制）。

---

## R-03　`Node` 需要 `level`（标题层级）

**要什么**

```rust
pub struct Node {
    // …现有 5 个字段一个不动…
    /// 标题层级（1..=6）；仅 `kind == "Heading"` 有意义，其余为 0
    pub level: u8,          // 新增字段（doc/mod.rs）
}
```

或在冻结窗口内先给只读查询：`pub fn heading_level(node: &Node) -> u8`（从 `.mta` 文本里取）。

**为什么**

R2 大纲今天**只有一级**：`Node` 没有 `level`（`product-boundary.md` S0-21 已记），
所有标题平铺在一个列表里。A-10 样张的 `1.1`/`1.2` 在视觉上是二级，在数据上无法区分。

**卡在哪**

`docs/dev/product-boundary.md` §2.2 把这条挂在 **S-08（props 通道）**上，属引擎侧规格缺口，
不是壳能补的。`Node` 加字段是格式变更（`.mta` format_version），要走 §30 版本矩阵。

**桌面壳今天怎么办**：平铺展示（点了照样跳对页），标题文本里自带 `1.1` 前缀，视觉上够用。

---

## R-04　状态栏文案的 i18n 键（5 语言）

**要什么**

```toml
# crates/matia-i18n/i18n/{zh-Hans,en,ja,ko,ar}.toml
"status.page"    = "第 {0}/{1} 页"      # 页码
"status.glyphs"  = "字形 {0}"           # 字形数
"status.elapsed" = "上次排版 {0} ms（{1} ms/页）"
"status.budget"  = "预算 {0} ms · {1}"  # {1} = 通过/超
```

（`build.rs` 的 `required_keys()` 加这几条 → 缺键即编译失败，纪律不变。）

**为什么**

`product-boundary.md` §2.2 R5 要求状态栏四项（页码/字数/编译耗时/字体），且 C-11 要求
界面五语言。但 i18n 现有的 **8 条壳文案里没有一条**能表达这四项（只有 `file.*`/`text.bold`/
`view.command_palette`/`ai.check_compliance`/`err.font_missing`）。

**卡在哪**

`crates/matia-i18n/**` 不是桌面壳的独占区（D-I 国际化），且加键要**五份语言表同步 + build.rs 的
必需键清单**。壳自己改会撞上 `check-code-rules` / build.rs 的一致性断言。

**桌面壳今天怎么办**：状态栏文案写成 `app.rs` 里的中文字面量（含单位与「预算内/超预算」），
R1 的按钮/菜单文案**照常用 `t(lang, key)`**（那里有键：`file.open`、`file.export.pdf`、
230 条命令标题）。所以「界面跟随语言切换」这件事在 R1 是**真的**，在 R5 是**暂时假的**。

---

## 附：不是请求，是给引擎那一摊的三条反向信息

1. **PDF 体积**：同一棵树里 `matia-cli build bench/a10-minimal/book.mta` 现在出 **287,534 B**
   （`product-boundary.md` S0-7 记的是 2,290,182 B）。壳与 CLI 产物 `cmp` 逐字节相同
   ⇒ 这是引擎侧变更（CFF 子集化，ADR-0017 在途）的效果，不是我这一摊改的。
2. **dev vs release**：壳的 `--smoke-test` 是 dev 构建，排版 18–27 ms/页；`raster.rs` 的
   13.8 ms/页是 release。`budget::PAGE_LAYOUT`（30 ms）在 dev 上也是绿的，但余量很薄。
3. **`Page.items` 的空态**：`engine.rs::export_pdf()` 里 `Capabilities{…}` 六项全 false，
   与 CLI 同口径。等 §6.3 的 `Page.items` 落地，壳这边必须跟着改（否则表/图会静默消失），
   已在该处留注释指向 T4。
