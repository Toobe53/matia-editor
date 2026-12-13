# v1 验收文档（外部审查 P1④）

**一份可以跑的验收样本**：用 21 页中文教材章节覆盖 v1 已支持的语义节点与导出能力，
再用脚本从**产物字节**把它一条条验回来。目的不是"看起来能排"，而是让外部审查能
用两条命令复算每一个结论。

```bash
python3 bench/v1-acceptance/make_book.py     # 生成 book.mta（确定性容器）
bash    bench/v1-acceptance/verify.sh        # 40 项断言 + 实测数字（exit 0 = 全过）
```

退出码：`0` 全过 / `1` 有断言失败 / `2` 前置条件缺失（缺 poppler、缺字体、缺 CLI）。
保留产物：`EXPORT_DIR=/tmp/v1-acceptance bash bench/v1-acceptance/verify.sh`。

---

## 1. 文件

| 文件 | 作用 |
|---|---|
| `make_book.py` | 生成 `book.mta`（STORE zip、固定时间戳、字节可复现）。容器写法与 `bench/a10-minimal/make_book.py` / `bench/b1-stress-book/build_book.py` 同款；图片全部用标准库 `zlib` 现画，无外部资源 |
| `content.py` | 正文内容（纯数据；14 图 / 3 表 / 3 脚注 / 10 个标题）。拆开只为让 `make_book.py` 的容器逻辑读起来清楚 |
| `text_report.py` | 文本层判据的唯一实现（正文序列 / 表格字符 / 脚注 / 目录 / 图目录 / 表头重印 / 引用解析），按 `KEY=VALUE` 输出给 `verify.sh` |
| `verify.sh` | 全部断言与实测；不读引擎自报统计，只从 PDF/SVG/HTML 字节复算 |
| `export3/` | 独立的小工具（`cargo build --manifest-path …`）：把 `.mta` 按**与 CLI 完全相同的 core 入口**导出 PDF/SVG/HTML 并打印结构化统计。见 §5 偏离 ① |
| `book.mta` | 生成产物（提交版本；重跑生成脚本应逐字节相同） |

`book.mta` 结构：`Document > Section > {TOC, FigureList, Heading×10, Paragraph×82, Figure×14(+FigureCaption), Table×3(+TableCaption), Paragraph(行内 Span/CrossRef/FootnoteRef)+Footnote×3, PageNumber}`，
共 725 节点（Heading 10 / Paragraph 101 / Figure 14 / Table 3 / 表格行×120 / 表格单元格×421）、
canonical 70 856 字节（UTF-8）、14 个 `resources/figs/*.png`。

---

## 2. 覆盖的特性（逐项在文档中出现的位置）

| 特性 | 语义树形态 | 文档位置 | 机器判据（verify.sh） |
|---|---|---|---|
| 标题 + 章编号 | `Heading` + canonical 第 6 列 `hl=1/2`（v4 props） | 全章 10 个标题，自动编号 `1` / `1.1…1.9` | 目录条目/正文标题各出现 ≥2 次 |
| 中英混排段落 | `Paragraph` | 全章 82 段（A4 / mm / pt / 96 dpi / Unicode 等） | 正文序列可提取率 100% |
| 三线表（跨页表头） | `Table > TableRow > TableCell`，首行自动表头 | §1.3 表 1-1（60 行，跨第 6→7 页） | 表头文本出现 2 次；PDF 有 3 条线（视觉） |
| 图 + 图题 | `Figure`（text=资源名）+ `FigureCaption` | 14 幅图，每图下方题注 | PDF `/Subtype /Image`=14；图题各出现 ≥2 次 |
| 表题 | `TableCaption`（紧邻在 `Table` 之前） | 表 1-1 / 1-2 / 1-3 上方 | 表题文本在文本层可提取 |
| 目录（TOC） | `TOC`（条目来自全部标题，页码两 pass 回填） | 第 1 页开头 | 10 个标题各出现 ≥2 次 |
| 插图目录（FigureList） | `FigureList`（条目来自关联到图的图题） | 第 1 页目录之后 | 14 个图题各出现 ≥2 次 |
| 脚注 | `FootnoteRef`（行内槽位）+ `Footnote`（注文，不进正文流） | §1.5 三条脚注（按页重编号 + 页底注区 + 分隔线） | 3 条注文逐字出现在文本层 |
| 交叉引用（图/表/章） | `CrossRef`（text=目标节点 id） | §1.3/§1.5 共 9 处（图 1-1 / 表 1-1 / 第 1 章 / §1.2） | 无 `REF:`/目标 id 字面量；三种标签都在 |
| 页码节点 | `PageNumber` | 章末（落版为所在页页码 21） | 末页文本层含 `21` |
| 页眉页脚 | **不在内容树**：`matia build --headers` 参数 | 奇数页=章名、偶数页=书名、页脚页码在外侧 | 带 flag：41 个页面元素；不带：0 个；页数/字形数不变 |

---

## 3. 实测结果（2026-12-14，Apple M2 / macOS 26.3 / **debug 构建**）

| 指标 | 实测值 | 判据 |
|---|---|---|
| 页数 | **21** | ≥ 20（pdfinfo 从成品 PDF 读） |
| 字形数 | **18 733** | > 0 |
| 图片对象 | **14**（PDF `/Subtype /Image`）/ 14（SVG `<image>`）/ 14（HTML `<img>`） | == 语义树 Figure 数 |
| 页眉页脚 | 41 个页面元素（--headers）/ 0 个（默认） | >0 / ==0；页数、字形数逐字段不变 |
| PDF 字节 | **840 284**（单页 **40 013 B**） | 单页 < 120 000（G6 口径） |
| SVG / HTML 字节 | 22 471 571 / 22 480 605（`--headers`） | 三格式均成功（字节无上限判据） |
| 文本层一致率 | **100.0000 %**（正文序列 13 405 字符 + 表格字符 3 986 字符） | 100% |
| build 墙钟 | 3 415 ms（**162.6 ms/页**，含进程启动、字体解析、14 张大图的 PNG 编码；同一台机器重复跑 ±5%） | 记录用；**不是 D-20 口径**（见 §4） |
| 文档级 layout | **22.3 ms/页**（21 页 468 ms，debug） | ≤30（D-20 page-layout 口径） |
| D-20 双口径（`matia bench --size 100 --rounds 5`） | page-layout **3 ms/页**、export-pdf **5 ms/页** | 各 ≤30（上限 30 是 `gate-perf.sh` / `budget.rs` 的既有阈值，本样张不改） |

`pdfinfo`：`Pages: 21`；`pdftotext` 每页非空；`verify.sh` 末段会把这组数字全部重打一遍。

**确定性**：`make_book.py` 重跑两次 → `book.mta` 逐字节相同（**verify.sh 断言这条**）；
`matia build` 重跑两次 → PDF 逐字节相同（导出器不写时间戳；本次已独立手工复跑 4 次确认，
`verify.sh` 未把 PDF 确定性做成断言）。

---

## 4. 判据为什么这样写

`verify.sh` 的核心断言从产物字节复算；仅页眉页脚/furniture/字形数等"结构化计数"取 `export3` 打印的统计（见 §5 ②），不依赖引擎自报的页数/字形声明：

- **页数**：`pdfinfo`。**图**：PDF 字节里 `/Subtype /Image` 计数。**三格式**：SVG 的
  `clipPath id="pg*"` 数、HTML 的 `class="slide"` 数都等于 PDF 页数。**字节/页**：
  PDF 总字节 ÷ 页数（G6 口径）。
- **页眉页脚是否真的生效**：`matia build --headers` 的 PDF 与 `export3 --headers` 的 PDF
  **逐字节相同**，而 `export3` 的统计里 `furniture = 41` —— 两条合起来证明生产构建真的带上了
  页眉页脚（不依赖 PDF 文本层，见 §5 ②）。开关前后页数、字形数逐字段相同，证明页眉页脚
  只是页面附加物。
- **文本层一致率**（`text_report.py`，四条"只增不减"的判据）：
  1. **正文序列 100%**：源文正文（段落/标题/题注，去空白）整体**按序**出现在
     `pdftotext` 结果里（`difflib` 匹配块）。生成内容（目录条目、页码、上标编号）是
     **多出来**的字符，不影响这条；
  2. **表格字符 100%**：续页的文本层可能按**列**输出（不是按行），所以按字符多重集
     判覆盖率，而不是按序列（不做逐单元格子串检查，`text_report.py` 只有多重集覆盖判据）；
  3. **脚注**逐字出现（脚注在页底，天然不在正文序列里）；
  4. 目录/图目录/表头重印按**出现次数**判（≥2 = 生成块 + 本体各一次），引用解析按
     "文本层里不存在 `REF:`/`fig-`/`tab-` 等字面量"判。
  
  一致率 =（正文匹配 + 表格覆盖）/（正文 + 表格源字符），阈值 100%。

**为什么不用 `scripts/sample.sh` 的单一整篇序列比对**：`sample.sh` 面向纯文本样张；
本样张的 PDF 文本层里有目录/图目录/页码/脚注编号等**源文没有**的生成字符，且表格续页
会改变阅读顺序。直接对整篇做序列比对只会得到 ~92% 的假阴性，所以拆成上面四条。

---

## 5. 已知限制 / 偏离（必须知道）

1. **CLI 已支持多格式导出（R-56②）**：`matia build … --format pdf,svg,html`（默认 pdf；
   逗号/重复 flag 均可，`-o` 多格式时为目录）。本目录的 `export3` 小工具**保留**为独立交叉
   核验器：它**完全复用 CLI 的入口**（`MtaArchive::open` → `Tree::from_canonical_bytes` →
   `decode_resources` → `layout_with_options` → `Registry::export`）并打印结构化统计，
   `verify.sh` 用它断言"CLI --headers PDF 与 export3 --headers PDF 逐字节相同"。
2. **页眉页脚不进 PDF 文本层**：它们是字形轮廓（9 pt 路径），视觉可见、不可复制/搜索。
   这是有意的取舍（页眉页脚是版式装置，不是内容），所以 `verify.sh` 用"页面元素数量 +
   开关前后页数/字形数不变"来断言，而不是从文本层找书名。
3. **不支持节点报 MT-2005**：`TocEntry` / `TableList` / `Math` / 任意规范外节点类型
   没有排版语义，会按 `LayoutDiagnostic::UnsupportedNode` 报 `MT-2005`（stderr，不影响
   导出）。本样张**刻意不含**这些节点 —— 验收文档断言"构建 stderr 零诊断"，把
   "不支持节点会被点名" 作为限制记录在这里，而不是塞进样张制造噪音。
4. **`features_required` 已声明 R-56① 登记的 8 项**（`table/figure/footnote/toc/figure-list/crossref/page-number/header-footer`）：
   `doc::SUPPORTED_FEATURES` 现在就是这 8 项（2026-12-14 登记；每项都先有"真的排出来了"
   的测试）。`image`（位图只在 `figure` 语义下进排版）与 `math/exercise/multicolumn/endnote`
   等**仍会被 MT-1005 拒绝**——这正是规范要求的诚实拒绝。**注意**：`header-footer` 的能力已
   登记，但渲染是显式开启（CLI `--headers` / 桌面 `headers=1`；默认关以保样张字节），
   默认是否开启属产品决策（R-39），本样张用 `--headers` 验证。
5. **表格 v1**：单元格不换行、不支持 rowspan/colspan、没有表目录（`TableList` 见 ③）。
   表 1-1 的行文本刻意控制在一行内，避免把"列宽分配"与"单元格换行"混在一起验。
6. **debug 构建的导出很慢**：本样张 14 张 1400×875 PNG 在 debug 构建里用纯 Rust DEFLATE
   压 RGB，`export-pdf` 内部约 **137 ms/页**（PDF 21 页合计 2.9 s）。这**不是** D-20 的
   30 ms/页口径（D-20 用 `matia bench` 的合成语料，实测 page-layout 3 / export-pdf 5
   ms/页）；release 构建 + 图片编码优化前，本样张的 `build` 墙钟只记录、不判红。
7. **SVG/HTML 体积大**（各 ~22 MB）：字形是按路径逐字输出、图片按 data URI 内嵌。
   三格式的内容断言不受影响；若要把这两个格式当分发格式，需要先做字形复用/压缩。
8. **首行缩进只存不排**（v1 已知缺口，`props.indent_first`）；本样张未使用该属性。

---

## 6. 与其它 bench 的关系

| 目录 | 目的 | 特性门 |
|---|---|---|
| `bench/a10-minimal` | A-10 最小路径：只用标题/段落，验"语义树 → layout → PDF" | 不写 `features_required` |
| `bench/b1-stress-book` | B1 压力书：36 类边界、20 种节点 | 声明 8 项 → **MT-1005 拒绝**（诚实拒绝） |
| **`bench/v1-acceptance`** | **v1 验收：已支持节点的真实合排 + 从产物复算** | 声明 R-56① 的 8 项（全部已登记） |

---

## 7. 跑门

```bash
# 只改本目录（bench/v1-acceptance/**），不碰 src/docs
cd /Users/zhubinqi/Documents/创业项目/latex新时代客户端
bash scripts/worker.sh gate <worker>          # fast：fmt --check / check-code-rules / cargo test --workspace --lib
```

本目录不含 workspace 成员：`export3/` 是独立 Cargo 包（自带 `[workspace]` 与 `Cargo.lock`），
不参与根 workspace 的 `cargo fmt --all` / `cargo test --workspace`，也不会被
`cargo run -p …` 误带进构建。它只依赖 `matia-core`（path）与 `skrifa`，构建命令：

```bash
CARGO_TARGET_DIR=target/<worker> cargo build --manifest-path bench/v1-acceptance/export3/Cargo.toml --offline
# 离线缺依赖时去掉 --offline 重跑一次
```
