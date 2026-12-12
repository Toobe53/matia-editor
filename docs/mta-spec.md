# `.mta` 文档格式规范 v4（公开，当前版本）

> 本规范**对外公开**（PRD 铁律 5 / ADR-0007）。任何人可以实现读写器，无需授权。
> 变更遵循"只加不删"；完整字段定义见《Matia-产品需求文档 v2.0》附录 B。

## 0. v3 → v4 改了什么（D-11，2026-12-13 裁决）

**唯一差异：节点多了块级属性 `props`**（"这一段用 12pt、那一段用 10.5pt"）。

| 项 | v3 | v4 |
|---|---|---|
| `manifest.json` 的 `format_version` | 3 | **4** |
| `content.canonical` 前 5 列 | `id / type / parent / unknown / text` | **不变**（逐字节兼容） |
| `content.canonical` 第 6 列 | 无 | **可选**：节点有属性时才有，`k=v;k=v`（§3.2） |
| `content.json` 的 `props` | 已有（但引擎不读） | 同左；引擎从它**迁移**旧文档（§4） |
| `content.json` 未知属性 | 保留 | 保留（引擎**只读不写** `content.json`） |

**兼容性承诺**：没设任何属性的 v4 文档，`content.canonical` 与 v3 文档**逐字节相同**
（只差头部版本号）——旧的语料、旧的断言、旧的排版产物都不会因为升版而变。

## 1. 容器

`.mta` 是一个 **ZIP** 文件（推荐 DEFLATE，兼容 STORE）。

| 条目 | 必需 | 说明 |
|---|---|---|
| `manifest.json` | ✅ | 版本、标题、加密标记、必需特性 |
| `content.canonical` | ✅ | 语义树（**引擎排版只读它**） |
| `content.json` | — | 同一棵树的 JSON 形态（作者/第三方工具用；引擎不用它排版，但迁移时读它的 `props`） |
| `styles.json` | — | 文档级样式表 |
| `resources/**` | — | 字体（仅在显式嵌入时）/ 位图 |
| `history/**` | — | 版本快照与操作日志 |
| `meta/checksums.txt` | — | sha256 清单（只防损坏，不防篡改） |

## 2. manifest.json

```json
{
  "format_version": 4,
  "engine_version": "0.1.0",
  "created": "2026-12-11T00:00:00Z",
  "modified": "2026-12-11T00:00:00Z",
  "title": "文档标题",
  "author": "AUTHOR_NAME",
  "template": "jiaofu-16k-2col",
  "encrypted": false,
  "checksums": "meta/checksums.txt",
  "features_required": ["footnote", "crossref", "math", "exercise", "multicolumn"]
}
```

- `format_version`：整数，当前 **4**；引擎可读范围是闭区间 `[1, 4]`。
  规格承诺"**至少**能读 当前−2"，而 v1 的节点行（4 列）与 v2 同形、同一解析分支吃得下，
  所以 v1 仍然可读 —— 这是承诺的**超集**，不是违约。高于 4 一律拒绝（`MT-1003`）。
- `features_required`：读者不支持其中任一特性时**必须拒绝打开**，不得静默降级。读取器（编辑器 / 壳层）在打开时必须执行本检查；CLI 的 `verify --strict` 提供同一判据供脚本使用
- `encrypted: true` → 整个 zip 用 AES-256-GCM，密钥由口令经 Argon2id 派生

## 3. content.json（语义树）

节点必须有唯一 `id`（`前缀-4位序号`），顺序即文档顺序，空子节点写 `[]` 不得省略。

**v3 起**：每个节点必须有 `text`（叶子节点为内容，容器为空串）与可选 `props`。

```json
{
  "root": {
    "id": "doc-0001", "type": "Document", "text": "",
    "children": [
      { "id": "sec-0002", "type": "Section",
        "props": { "page_size": "16K", "columns": 2, "margins": [25,25,25,25],
                   "header_odd": "第一章 行列式", "header_even": "线性代数学习指导",
                   "header_first_page": false },
        "children": [
          { "id": "h-0003", "type": "Heading", "props": { "level": 1 },
            "children": [ { "id": "t-0004", "type": "Text", "text": "第一章" } ] },
          { "id": "p-0005", "type": "Paragraph",
            "props": { "font_size": 12000, "line_height": 1500, "space_before": 6000 },
            "text": "这一段的字号是 12pt，与下一段不同。" }
        ] }
    ]
  }
}
```

### 3.1 块级属性（v4 新增，`props` 的**可排版**子集）

长度一律**定点整数**、单位 1/1000 pt（§3 规则 3）。引擎认的键只有这六个，其余键原样保留在
`content.json` 里（引擎不重写它，见 §0）。

| 键 | 类型 | 覆盖什么 | 缺省 | 状态 |
|---|---|---|---|---|
| `font_size` | 整数（毫点） | `PageSetup.body_size` / `heading_size` | 不覆盖 | ✅ 已生效 |
| `line_height` | 整数（千分比，100–10000） | `PageSetup.line_height_permille` | 不覆盖 | ✅ 已生效 |
| `heading_level` | 整数（1–3） | 块类型 → `Heading1`/`Heading2`/`Heading3` | 按节点 `type` 推 | ✅ 已生效 |
| `space_before` | 整数（毫点） | 段前距（页首不叠加） | 0 | ✅ 已生效 |
| `space_after` | 整数（毫点） | 段后距（在"一整行行距"之外**追加**） | 0 | ✅ 已生效 |
| `indent_first` | 整数（毫点） | 首行缩进 | 0 | ⏳ **只存不排**（见下） |

三条细则：

1. **`heading_level` 对任何节点都生效**：把 `type: "Paragraph"` 的节点标成 `heading_level: 2`
   就是把它变成二级标题。这是属性面板与插件都需要的能力，不是漏洞。值为 0 或 >3 时
   按"未设置"处理，回落成 `type` 推导（见 `docs/mta-spec.md` §3.1 上表）。
   它**不能**把 `Table`/`Figure` 拉进排版——那由 `type` 决定，不因属性而复活。
2. **`indent_first` 当前只存不排**（v4.0 的**已知缺口**，不是 bug）：正确实现要求
   **逐行不同的行宽**（首行 = 版心 − 缩进），而断行器今天只吃一个行宽。
   属性值可以写、可以读、可以往返，排版暂不消费；实现时以
   `crates/matia-core/tests/props_channel.rs::test_props_indent_first_is_stored_but_not_yet_laid_out`
   的翻转作为信号（那条测试故意钉住"现在不生效"）。
3. **越界的值按"未设置"处理**（`font_size <= 0`、`line_height ∉ 100..=10000`、
   负数段距夹到 0）：属性来自作者或第三方工具，一条坏属性不该让整篇文档打不开。
   语法错误仍然报错（`MT-1002`），见 §3 规则 2 与 §3.2。

### 3.2 `content.canonical` 的第 6 列（v4 新增）

`content.canonical` 是纯文本 TSV，一行一个节点。**前 5 列的定义与 v3 完全相同**；
v4 只在其后追加一个**可选**的第 6 列，给引擎一条不依赖 `content.json` 的属性通道。

```text
format_version	4
doc-0001	Document	-	0	
h-0003	Heading	0	0	第一章	hl=1
par-0005	Paragraph	0	0	这一段的字号是 12pt。	fs=12000;lh=1500;sb=6000
```

| 规则 | 内容 |
|---|---|
| 键名 | 固定 2 字符：`fs` 字号 / `lh` 行距千分比 / `in` 首行缩进 / `hl` 标题层级 / `sb` 段前距 / `sa` 段后距 |
| 值 | 有符号整数（`hl`/`lh` 为非负）；长度单位 1/1000 pt |
| 分隔 | 键值 `=`，项间 `;`；**键序固定**为上表顺序（`fs;lh;in;hl;sb;sa`），只写设置过的项 |
| 省略 | 节点没有任何属性时**整列不写**（该行就是 5 列）——这是"v4 默认 == v3 逐字节"的机械保证 |
| 版本 | 第 6 列只允许出现在 `format_version >= 4` 的文档里；v3 头部却带第 6 列 → `MT-1002` |
| 严格 | 未知键、缺 `=`、值非法、整型越界 → `MT-1002`（不猜、不丢） |
| 版本号 | 带属性的树写盘时**至少**是 v4（写 v3 头就是静默丢属性） |

### 3.3 分节属性（`Section`，v4 起写明文）

| 键 | 类型 | 说明 |
|---|---|---|
| `page_size` | 字符串 | 如 `"A4"`、`"16K"` |
| `margins` | 4 整数数组 | 上/右/下/左，单位 pt |
| `columns` / `column_gap` / `column_rule` | 整数 / 整数 / 布尔 | 分栏 |
| `page_numbering` | 字符串 | `"roman"`（前置）/ `"arabic"`（正文） |
| `start_parity` | 字符串 | `"odd"` 时插空白页起奇数页 |
| `header_odd` / `header_even` | 字符串 | 奇/偶页页眉文本；空串 = 不印 |
| `header_first_page` | 布尔 | **默认 `false`** |

**`header_first_page = false` 的含义（D-12，2026-12-13 裁决）**：
**章起始页不印页眉**（书籍惯例）。"章起始页"的唯一判据：该页的**第一个块**
是一级标题（`Heading`，`props.level = 1`）的**首片段**——
实现见 `matia_core::layout::is_chapter_start_page`。
渲染器不得自己重写这条判据（"这一页开头是不是标题"只许有一个实现）。

> **实现状态（诚实记账）**：**页眉本身尚未实现**——`crates/matia-core/src/layout/` 与
> `render/` 里没有页眉逻辑（`grep -rn header` 只命中 zlib/CFF 的头字段）。
> 本节记录的是**规格 + 唯一判据函数**；页眉渲染落地时按本节执行，届时
> `docs/verify/page.verify.md` 的页眉条目（`test_header_odd_even_follows_section`）
> 与 `tools/known-missing.txt`（TD-16）同步结清。

### 三条硬规则

1. **未知 `type` 必须原样保留**并标记"不可编辑"，不得丢弃
2. `props` 中未定义字段保留，不得剔除
3. 序列化时 JSON 键按 Unicode 码点排序、长度用**定点整数**（1/1000 pt）、`content.json` 内不含时间戳

## 4. 版本迁移

| 从 | 到 | 动作 |
|---|---|---|
| v1 | v2 | 自动升级（补 `columns: 1` 等默认值），升级前写 `.mta.bak` |
| v2 | v3 | 自动升级：每个节点补 `text: ""`（v2 无此字段） |
| **v3** | **v4** | 自动升级：节点补 `props`（默认全空）；`content.json` 里认识的属性合并进来；版本号写 4。实现：`matia_core::migrate::v3_to_v4(bytes)` |
| v2 | v1 | 拒绝，提示"文档由更新版本创建" |

**v3 → v4 的细则**（`crates/matia-core/src/migrate.rs`）：

1. 入参可以是 `.mta` 容器字节，也可以是裸 `content.canonical` 文本；
2. `content.canonical` 是权威形态：它带了第 6 列就用它，**不被 `content.json` 覆盖**；
3. 没带的属性从 `content.json` 按**节点 id** 补：`font_size` / `line_height` / `indent_first` /
   `space_before` / `space_after` / `Heading` 的 `level`（`TocEntry.props.level` 是目录缩进级，
   **不**当作标题层级）；
4. `content.json` 解析失败只是"没有属性可补"，不拒绝打开文档（正文在 canonical 里且完好）；
5. **幂等**：v4 输入原样通过，`v3_to_v4(v3_to_v4(x)) == v3_to_v4(x)`（字节级）；
6. **正文一字节不动**：迁移前后逐节点比对 `id`/`type`/`parent`/`unknown`/`text` 全等。

> **权威来源**：`crates/matia-core/src/doc/mod.rs` 的 `SUPPORTED_FORMAT` 与
> `MIN_SUPPORTED_FORMAT` 常量。本文件若与代码不一致，以代码为准。

历史样本见 `bench/corpus/formats/v<N>/`（每个版本 3 个样本，永久保留）；
v3 的真样本是 `bench/b1-stress-book/book.mta`（2 363 节点、195 个带 `level` 的 Heading）。

## 5. 最小实现建议（第三方读写器）

1. 用任意 zip 库读 `manifest.json`（先检查 `format_version`）
2. 用任意 JSON 库读 `content.json`；**不要**假设节点类型封闭
3. 写回时保持键序与定点整数，否则同一文档会产生不同字节
4. 只写 `content.canonical` 时：前 5 列按 v3 写，属性写第 6 列（§3.2）；没有属性就不写该列
