# 引擎请求（桌面壳 v0 → 引擎那一摊）

> 来源：T-024 桌面壳 v0（`crates/matia-desktop/`，架构见 [`desktop-shell.md`](desktop-shell.md)）
> 状态：**R-01 / R-02 已接（引擎侧已交付，等桌面壳切过去）；R-03 / R-04 仍未接** ——
> 壳侧代码里每处都标了 `R-0x`，切的时候照下面"怎么迁"的小节抄。
> 规则：**壳不改引擎**（T-024 的硬约束）。本文件只提请求，签名与理由写到这里。

---

## R-01　把 `.mta` 容器层公开成 `matia_core::container`　✅ **已接**

**交付**（`crates/matia-core/src/container.rs`，**全仓唯一的 zip 读取实现**）

| 形状 | 签名 |
|---|---|
| 自由函数 | `pub fn read_entry(bytes: &[u8], name: &str) -> Option<Vec<u8>>` |
| 归档 | `MtaArchive::open(bytes: &[u8]) -> Result<Self, MatiaError>` |
| 访问器 | `.manifest() -> Option<&[u8]>` / `.canonical() -> Option<&[u8]>` / `.content_json() -> Option<&[u8]>` / `.entries() -> Vec<&str>` |
| 条目名常量 | `MANIFEST_ENTRY` / `CANONICAL_ENTRY` / `CONTENT_JSON_ENTRY` |

**支持面**：STORE（method=0）**与 DEFLATE（method=8）**。DEFLATE 是 `docs/mta-spec.md` §1
"推荐 DEFLATE"与 CLI "只支持 STORE"之间那条 TD 缺陷的正解；解压是手写的 INFLATE
（RFC 1951，`container.rs` 内 `mod inflate`），**没有新增依赖**——core 的依赖表仍然只有
`skrifa` / `read-fonts`。不支持的仍是：ZIP64、加密容器、其他压缩方法（bzip2/lzma…）、
CRC 校验（与 `zipread.rs` 同口径；完整性走 `meta/checksums.txt`）。

**与请求的差异（都是收紧，逐条说明）**

1. `read_entry` 返回 `Option<Vec<u8>>` 而不是 `Result<Vec<u8>>`：它是"取附属条目"的探针
   （`resources/**`、`styles.json`），调用方要的是"有没有"，不是"为什么没有"。
   需要精确错误码用 `MtaArchive::open`。
2. `open` **只做容器层**，不返回 `doc::Tree`：特性门（`doc::check_features` → MT-1005）与
   `Tree::from_canonical` 留在壳/CLI 侧。理由：容器层一旦依赖 `doc`，"读 zip"就得拖上
   语义树与版本矩阵；而 R-01 的验收条件是"两个实现读出的 `content.canonical` **字节**相同"，
   不是"替我打开成树"。壳侧的拼装只有 4 行（见下面"怎么迁"）。
3. **错误码分工变了**：结构坏 = `MT-1001`；结构对但**缺必需条目** = `MT-1004`
   （此前壳把缺条目也报成 MT-1001）。编号语义不得改（§28），要保旧文案就在壳的消息层映射。

**验收证据**：`crates/matia-core/tests/container_api.rs`（13 条）：STORE / DEFLATE / 混装、
`MT-1001` 与 `MT-1004` 的**精确**断言、500 条随机字节序列、**每一个截断前缀**、
逐位比特翻转、仓库真样本（a10：5 152 B / 19 节点；b1：301 153 B / 2 363 节点）。
DEFLATE 夹具由 Python `zipfile` 真实压缩产生，并**与仓库真实样本的前 300 字符逐字节比对**
——即"我的 INFLATE 与 zlib 行为一致"的外部交叉验证。

**桌面壳怎么迁（可照抄）**

```rust
// 1) 删掉 mtafile.rs 里整段 zip 解析：read_entry / find_eocd / u16_at / u32_at（约 120 行）
// 2) 文件头文档里"为什么壳里有一份 zip 读取"整段删除，改成一句：
//    `.mta` 的容器层在 matia_core::container（唯一实现），本文件只保留 manifest 的最小 JSON 扫描。
// 3) open() 改成：
use matia_core::container::MtaArchive;
use matia_core::doc::{self, Tree};

pub(crate) fn open(path: &str) -> Result<MtaDoc, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("MT-1002 无法读取 {path}：{e}"))?;
    // MT-1001 容器无效 / MT-1004 缺必需条目（此前两个都报 MT-1001）
    let ar = MtaArchive::open(&bytes).map_err(|e| e.to_string())?;
    let manifest = String::from_utf8_lossy(ar.manifest().unwrap_or_default()).into_owned();
    let title =
        json_string(&manifest, "title").unwrap_or_else(|| "Matia 文档（未命名）".to_string());
    // 特性门仍在壳里：容器层不认识 features_required（拒绝打开，而不是丢内容）
    let required = json_string_array(&manifest, "features_required");
    if let Err(e) = doc::check_features(&required) {
        return Err(format!("{e}\n这是规范要求的行为：拒绝打开，而不是丢掉排不出来的内容。"));
    }
    let canonical = String::from_utf8_lossy(ar.canonical().unwrap_or_default()).into_owned();
    let tree = Tree::from_canonical(&canonical).map_err(|e| e.to_string())?;
    Ok(MtaDoc { path: path.to_string(), title, tree })
}
```

`mtafile.rs` 现有 19 条测试里：**6 条 zip 层测试（STORE 读取 / 缺条目 / 截断 / 随机字节）
可以整段删除**——它们的强度已经被 `container_api.rs` 覆盖并超过（多了 DEFLATE 与真样本）；
`json_string` / `json_string_array` 的测试**保留**（那是壳自己的 manifest 扫描，不在 R-01 范围）。

---

## R-02　`LayoutEngine::layout_tree(&Tree)` + 公开 `paragraphs(&Tree)`　✅ **已接**

**交付**（`crates/matia-core/src/facade.rs`，新增 3 个方法，全部带默认实现 → 外部实现者零改动）

```rust
// 语义树直接排版：等价于 layout_flow(paragraphs(tree))，逐字段相同
fn layout_tree(&self, tree: &Tree, font: &FontRef<'_>, setup: &PageSetup) -> Result<LayoutResult>;
// 过滤规则的公开投影（与 layout 内部同一套，不复制）
fn paragraphs(&self, tree: &Tree) -> Vec<(BlockKind, String)>;
// 带节点下标：返回 Vec 的**位置**就是块下标（BlockId.0）
fn paragraphs_indexed(&self, tree: &Tree) -> Vec<(usize, BlockKind, String)>;
```

**规则唯一实现**：`layout::paragraphs_indexed`（`pub(crate)`）。`layout::paragraphs` 变成它的
**投影**（`.map(|(_, k, t)| (k, t))`），`layout::layout` / `layout_blocks_at` 的语义一个字节都没变。

**与请求的差异**

1. `layout_tree` 保留 `font` + `setup` 两个参数（请求原文就是这个签名）。任务卡里那版
   `layout_tree(&self, tree: &Tree)` 去掉了它们，但那样产不出真实 `LayoutResult`
   ——门面规则 3 要求"默认实现必须是真实语义"，且"`layout_tree` == `layout_blocks(paragraphs)`"
   的断言两端必须在同一组 `(font, setup)` 下才可比。
2. `paragraphs` 保持 `Vec<(BlockKind, String)>`（与 `layout_blocks_at` 的入参同形），
   **带节点下标的版本另给 `paragraphs_indexed`**：把节点下标塞进 `paragraphs` 的元组会牵动
   排版侧签名（`layout_blocks_at` 收的是 `&[(BlockKind, String)]`），而壳真正要的就是
   "节点下标 → 块下标"这张表。

**机器证明**（`crates/matia-core/tests/layout_tree_facade.rs`，4 条）

| 等式 | 断言 |
|---|---|
| `layout_tree(tree)` == `layout_blocks(paragraphs(tree))` | `LayoutResult` 逐字段相等；A4 与 16:9 **两种** setup 各跑一遍 |
| `layout_tree(tree)` == `layout::layout(tree)` | 门面路径与自由函数路径同源 |
| `paragraphs_indexed` 的位置 == `res.pages[].blocks[].id.0` | 壳的三段映射与排版侧一致 |
| 负控制 | 从块序列里删掉一块 → 立刻不等（等式不是恒真的假绿） |

另有一条"标题 → 页码"端到端断言：120 段的文档排成多页，每个标题节点经
`paragraphs_indexed` 映射到页，页码单调不减且真的跨页。

**桌面壳怎么迁（可照抄）**

```rust
// 1) engine.rs：删掉 node_block_index()（约 35 行，含 aggregate_children 若只被它用）
// 2) outline() 改成（Engine 结构体上已有 `impl LayoutEngine for Engine` 的话直接调方法，
//    没有就 `impl matia_core::facade::LayoutEngine for Engine {}`）：
use matia_core::facade::LayoutEngine;
use matia_core::layout::BlockKind;

fn outline(&self) -> Vec<OutlineItem> {
    let mut out = Vec::new();
    for (block_idx, (node_idx, kind, text)) in self.paragraphs_indexed(&self.doc.tree).iter().enumerate() {
        let _ = node_idx; // 需要 id 之类的元信息时才用得上
        if *kind != BlockKind::Heading1 {
            continue;
        }
        let page = self
            .page_of_block(block_idx as u32)
            .unwrap_or(0);
        // 注意：text 用引擎给的（空标题节点已经被聚合过），不要再用 self.doc.tree.nodes[*node_idx].text
        out.push(OutlineItem { text: text.trim().to_string(), page });
    }
    out
}
// 3) 排版入口：把 raster::Renderer::layout（无门面背书）换成 e.layout_tree(&self.doc.tree, &font, &setup)
```

**测试怎么迁**：`test_node_block_index_matches_paragraphs_filter` 的意图已被
`tests/layout_tree_facade.rs::test_paragraphs_indexed_positions_are_block_ids` 覆盖
（同样含 `Table` 节点丢弃与空段落两条负控制），壳侧该测试可以删除。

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
