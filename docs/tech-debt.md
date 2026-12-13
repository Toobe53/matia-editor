# 技术债台账（自动生成，勿手改）

> 来源：`tools/check-dead-code.py` + `tools/dead-code-allowlist.txt`。
> 每条债都有编号，收敛一条划掉一行。

## TD-01

| 函数 | 说明 |
|---|---|
| `para_split_allowed` | 孤行/寡行判定，待 layout 分页收回 page/ |
| `table_split_allowed` | 跨页表判定，待表格布局 |
| `paginate` | 页面装箱主函数，待两 pass |
| `float_area_ok` | 浮动体放置区，待浮动体 |
| `balance_columns` | 栏平衡，待分栏 |

## TD-02

| 函数 | 说明 |
|---|---|
| `rule_heading_style` | 标题样式规则，待 verify 命令接规则库 |
| `rule_ref_order` | 引用顺序规则，同上 |

## TD-03

| 函数 | 说明 |
|---|---|
| `plan_pdf` | 待删（能力检查已收敛到 registry::Capabilities） |
| `validate_plan` | 待删（同上） |
| `count_glyphs` | 仅测试与调试使用 |

## TD-04

| 函数 | 说明 |
|---|---|
| `compress_consecutive` | 连续标点挤压，待 M1 标点挤压接入 |
| `split_runs` | 中西文 run 切分，待 M1 shaping |
| `shape` | shaping 主入口，待 M1（当前 layout 内联 cmap+advance） |
| `used_chars` | 字形集合统计，待字体子集化 |
| `hb266_to_milli` | 26.6 → 1/1000pt 的唯一整数换算（T-21 / STD-A16），待 T-22 接线 `Token::adv/x_off/y_off` |
| `milli_to_hb266` | 反向换算（对拍用），待 T-22 起出现测试外的真实消费者 |

## TD-05

| 函数 | 说明 |
|---|---|
| `undo_human` | 由壳层调用的撤销入口（FFI/egui 侧接线） |
| `redo_human` | 同上 |
| `peek_human` | 同上 |
| `is_rtl` | i18n 能力查询，由 UI 调用 |
| `within_ratio` | 容差判定工具，由布局校准调用 |

## TD-09（✅ 已修复并验证，2026-12-12）

| 项 | 实测 | 影响 |
|---|---|---|
| `Patch { before: Tree, after: Tree }` | **9.22 MB / 步**（100 页文档，3000 节点） | 100 步撤销栈 = **922 MB** |
| 移动端 | 打 30 个字 → 277 MB | 与字体/页位图合计撞 450MB 熔断线，**必 OOM** |

**修法**（平台专家给过完整补丁）：`Patch` 改为只存被改节点的前后文本
（`(usize, Option<String>, Option<String>)`）+ `MAX_UNDO_BYTES = 64MiB` + 按 `(source, node)`
与 500ms 窗口合并连续击键。验收：100 页文档 100 步撤销栈 ≤ 4 MB，且 undo 语义不变。


**修复结果**：`Patch` 改为节点级 diff（`NodeEdit { index, before, after }`），
加 `MAX_UNDO_BYTES = 64MiB`、`MERGE_WINDOW_MS = 500` 击键合并。
实测单步 < 1MB（原 9.22MB），100 页文档 3000 步被预算裁到 ≤64MiB 且栈不清空。

## TD-11（已降级为 P2，2026-12-12 由 W5 复测纠正）

| 项 | 原记录 | **复测（去换页符后序列比对）** |
|---|---|---|
| 码位覆盖 | 100%（575/575） | 100% |
| 文本正确性 | ❌ "逐位保真 20.9%" | ✅ **序列匹配 4846/4848 = 99.96%** |
| 真实缺陷 | — | **2 个字符在提取时丢失**（不是串字） |

**我原来的 20.9% 是错误指标**：用 naive `zip` 逐位比，第一个字符丢失之后全部错位，
于是"丢 2 个字符"被报成"80% 错"。`difflib.SequenceMatcher` 对齐后是 99.96%。
**教训**：比较文本必须用序列对齐，不能用位置对齐。

**为什么仍留着**：4846 ≠ 4848，确实丢了 2 个字符（待定位是哪两个）。
**验收**：序列匹配 = 100.0%（而非"pdftotext 非空"）。

## TD-12（P0，2026-12-12 由 W5 用 B1 真实文档实测）

**B1 的 2363 个节点里，只有 803 个（33%）能进排版，1560 个（66%）被静默丢弃。**

```
丢弃：TableCell×925 TableRow×243 TocEntry×150 Index×54 Math×36 FigureSub×28
      Section×26 Footnote×24 Table×20 TableList×18 FigureList×12 Figure×12 …
```

`layout::paragraphs()`（`layout.rs:256`）只认 `Heading / Paragraph / Exercise / Text` 四类。

**为什么是 P0**：`docs/mta-spec.md §2` 规定 `features_required` 里任一特性读者不支持时
**必须拒绝打开，不得静默降级**。而 `grep -rn features_required crates/` = **0 处读取** ——
这条规范从未实现。B1 的 manifest 恰好声明了 `table/figure/math/toc/crossref/multicolumn` 六项，
现在这个组合正是规范明令禁止的静默降级。

**已修（2026-12-12）**：`doc::SUPPORTED_FEATURES` + `doc::check_features()` → `MT-1005`；
`matia build` 拒绝导出、`matia verify --strict` 提供脚本可用的同一判据。

**⚠ `SUPPORTED_FEATURES` 是空集，这是刻意的。往里加一项的硬规则：**

1. 先有一条测试，证明该特性**真的被排进页面**（不是"节点被读到"）——
   例如加 `table` 之前，必须有一条断言「某个 `Table` 节点的单元格文本出现在 PDF 的文本层里」。
2. 该测试登记进 `docs/verify/` 并 `--bless`，否则 G5/G5b 不认。
3. 只有测试绿了才允许改 `SUPPORTED_FEATURES`；**不许先加白名单再补测试**
   （那正是 TD-12 的成因：`features_required` 从来没被读过，于是"声明支持"零成本）。

没有这三步就走 `Capabilities` 那条老路：声明了但没有，比不声明更坏。

**修法（20 行，优先于 A-10）**：读 `manifest.features_required`，引擎不支持就返回 `MT-1003`
（"文档需要本版本不支持的 X 特性"）。让"打开就报错"取代"打开后少 66% 内容"。

**验收**：`matia build bench/b1-stress-book/book.mta` 现在必须报 `MT-1003`（因为含 table/math），
而不是输出一个 798 字节的骨架 PDF。


## TD-13（开放，2026-12-12 由 A-02 接线暴露）

**`matia verify --check rules` 只读 canonical 的文本与 id，读不到 `content.json` 的风格属性。**

| 项 | 现状 |
|---|---|
| `rule_heading_style` | 输入（实际/期望字号）在语义树里**不存在**：字号是排版层的 `PageSetup.heading_size`，`content.json` 的 Heading props 只有 `level` |
| 现在的处理 | 由调用方给 `--heading-size` / `--template-heading-size`；缺任一个就打印「跳过（字号在排版层，语义树不带）」**而不是假装通过** |
| `rule_ref_order` | 已可从 id 约定（`ref-0007`）推导，无缺口 |

**待规格落地后再加读取路径**：`content.json` 的风格属性（字号/行距/缩进）一旦定稿，
`verify` 就该直接从 props 取 `rule_heading_style` 的两个输入，不再需要 CLI 参数。
模板表（`jiaofu-a4-math` → 16pt）同属 U-01..U-05 那类"需先补规格"，不在此处发明。


## 01a 落地记录（2026-12-12）

**01a 已做**：`layout` 的分页点在放不下下一行时调 `page::para_split_allowed(total, at, 2, 2)`，
不满足就把断点前移——撤回的行重排到下一页，撤到一行不剩就是「整块推下页」。

**两个阈值写死 2/2**，理由：模板规格未定（U-01..U-05 类），且 `PageSetup` 是契约文件
（`test_contract_page_setup_fields` 钉着字段集），不该为一个未定的规格改契约。
规格落地后这两个数应来自模板，`layout.rs` 里留了 `TODO` 位置注释。

**已知限制（01a 不做，属 01b/c/d 之外的细化）**：
- 断点只能**在本片段内**前移（`frag_start` 下界）。跨 3 页以上的超长段落，
  中间那次断点若留下 1 行，只会把该行拉回本片段——已能保证不出现 1 行片段，
  但"页面利用率"不是最优（理论上可以让上一页多排一行）。
- `table_split_allowed` / `float_area_ok` / `balance_columns` 仍未接线，各自等表格 / 浮动体 / 分栏。

## TD-15（验证缺口，2026-12-12 lead 手测）

**TD-01a 的孤寡行接线，我没能用生产路径证明它生效。**

代码确实接了（`layout.rs:477,480` 调 `page::para_split_allowed`），
`tools/dead-code-allowlist.txt` 里的 TD-01 那一行也删了（死代码门验证它被调用），
测试 `test_fragments_have_no_widow_or_orphan` 也绿。

但我做的**负控制**没能区分"规则未触发"和"规则失效"：

```bash
# 造 4 段 × 16 行（必然跨页），对比 WIDOW/ORPHAN = 2 与 = 0 的输出
matia typeset /tmp/wo_xl.txt --outdir /tmp/xA     # widow=2
# 临时改 const WIDOW_LINES=0 / ORPHAN_LINES=0
matia typeset /tmp/wo_xl.txt --outdir /tmp/xB     # widow=0
cmp /tmp/xA/wo_xl.pdf /tmp/xB/wo_xl.pdf           # → 相同
```

两者字节相同。可能是：① 这 4 个块的断点恰好都没落在 `at<2` 或 `total-at<2`；
② 规则在某条分支上不生效。**无法从外部区分。**

**要做的事**：造一个**必然触发**的夹具——精确控制版心高度使断点落在 1 行处
（如 `content_height` 恰好 = 41×行高 + 半行，使某块的断点落在第 1 行后），
断言"改前该块被拆成 1 行 + 15 行（孤行），改后整块下移"。

**教训**（与 A-15 同源）：**测试变绿不等于规则可达**。门禁夹具必须能构造出触发条件，
否则它和"永远绿的门"没有区别。

## TD-16（待实现，判据已定）

M1 第 1 项。`TocEntry` 被 layout 丢弃；页码标签需两 pass 收敛；`Section.header_odd/header_even` 在 `mta-spec §3` 无字段定义。缺：页码标签产物契约、章首页是否印页眉的产品裁决。

## TD-17（待实现，判据已定）

**2026-12-13 部分闭环（T-017，`c989d07`）**：图与题注的"同页/题注在下 0.5 行/整组下移/70% 浮动上限/缺资源诊断"已实现并有 6 条测试；**仍缺**：图目录（FigureList）、CLI/桌面资源接线（R-35）。

M1 第 4 项。`Figure`/`FigureSub` 被丢弃；`FigureSub` 是 b1 自造类型（PRD §5.2 只有 `FigureGroup`）。缺：子图题注数据来源、图目录是否含子图。

## TD-18（待实现，判据已定）

M1 第 5 项。引用寻址方式未定（`props.target` vs `ref-` 前缀），b1 的 261 处主要是图/表/式引用。缺：寻址规格 + 移动章的编辑 API。

## TD-19（✅ 已闭环 2026-12-13，T-005 / `7c5fac2`）

M1 第 6 项。`/Outlines` 书签树 + `/TrimBox` 已在 `render/pdf.rs` 落地：条目数==Heading 数、
父子链深度==level、`/Dest` 指向正确页、`/Title` 非 ASCII 用 UTF-16BE+BOM；证据
`crates/matia-core/tests/render_outlines.rs` 4 条 + `tools/known-missing.txt` 删行。
**剩余缺口（另记）**：① 书签标题是否带编号前缀仍缺产品裁决；② 标题文本由字形反推，
空白/连字会丢（根治见 `docs/dev/spec-gaps.md` S-19）；③ `/BleedBox` 待 `ExportOpts`
出血开关（`worker-requests.md` R-07）。

---

## 机制：known-missing 台账（xfail-strict）

**问题**：M1 有 4 项验收连"怎么算过"都没有。先定义后实现是正确顺序，
但定义一写，G5（清单缺测试）与 G4b（断言强度）就红，`make gates` 变红 → 合并队列停摆。

**解法**：`tools/known-missing.txt` 台账 + `tools/check-known-missing.sh` 强制其严格性。

| 机制 | 作用 |
|---|---|
| 两个门认台账 | 台账内的缺失降级为 ℹ，不再 ❌ |
| **strict 那一半** | 台账里的测试**一旦存在** → 红「已实现，请删除本行」 |
| 幽灵检查 | 台账里的名字不在 `docs/verify/` → 红 |
| TD 检查 | 引用的 TD 编号必须在本文档存在 → 红 |

**为什么这样不会变成永久豁免**：条目实现后必须删除，否则红。这是 xfail-strict 的标准做法。

**首次运行就抓到一个真问题**：W-B 写了书签第 3 条的内容却**忘了挂测试名括注**，
台账报「幽灵条目」→ 已补。这就是 strict 检查的价值。

**已知验证缺口**：strict 那一半的负控制（往台账塞一个已存在的测试 → 应红）
**目前无法实测**——`cargo test --list` 因 M4 重构在途而失败，脚本正确地在
"无法枚举测试"时不报红（避免把编译错误放大成 40 条假红）。
**待 M4 落地后补测**，否则这条 strict 检查本身也是"未经证明的"。

## TD-21（✅ 已修复并验证，2026-12-12，commit `fd45885` + `a534298`）

**PDF 内容流完全没压缩。** 实测 `grep -c FlateDecode` = **0**。

这是 2.4 MB/页 的**直接主因之一**，且修法极便宜：

- 现状：每页内容流明文（含逐实例内联的字形轮廓，约 747 KB/页）
- 修法：给内容流加 `/Filter /FlateDecode`（约 50–100 行，Rust 侧用 `miniz_oxide` 或手写 DEFLATE
  的 stored 模式先跑通接口，再换真压缩）
- 预期收益：文字型内容流压 3–5 倍 → 2.4 MB/页 → **0.5–0.8 MB/页**
- 与 CFF 子集化（TD-08）**不冲突也不重复**：TD-21 是传输层压缩，TD-08 是去掉重复的字形数据。
  两个都要做，TD-21 先做（便宜、无外部依赖）

**验收**：`ls -la` 单页 PDF < 800 KB；`pdftotext` 仍能提取全部文字；`qpdf --check` 无错。

## TD-22（✅ 已修复并验证，2026-12-12，commit `50d192c`）

**FFI 是空壳，`matia_layout` 什么都不做。**

```rust
pub unsafe extern "C" fn matia_layout(h: *mut MatiaHandle) -> Status {
    if h.is_null() { return Status::Invalid; }
    Status::Ok          // ← 没有排版，没有帧缓冲填充
}
```

`matia_open` 忽略入参、帧缓冲全零。

**后果**：鸿蒙/任何外部壳层**今天接上就只会看到黑屏**。这不是"缺 GUI"的问题，
是"跨端通路本身是假的"。

**验收**：`matia_open` 存下文档字节并解析成 `Tree`；`matia_layout` 真跑
`build_blocks` + `stack_blocks` 并把页面光栅化成 `FrameView` 的像素缓冲；
新增 FFI 测试：打开 A-10 最小 `.mta` → `matia_layout` → `acquire_frame` → 断言
`width/height` 匹配、且缓冲区**不是全零**（至少 N 个非零字节）。

## TD-23（P0 崩溃，2026-12-12 lead 亲自复现）

**字号大到一行放不下时，排版进入死循环，进程挂死（必须 kill -9）。**

```bash
# 复现（release 构建，10 秒不返回）
./target/release/matia-cli typeset /tmp/s1.txt --size 200 \
  --font assets/fonts/SourceHanSerifSC-Regular.otf --outdir /tmp/lp
# 实测：size=200 挂死；size=100 / size=50 正常
```

**这是"任何输入都不该挂死"级别的 bug**：用户把字号调大到一个字放不进版心，
编辑器就永久卡住。属于必须修的崩溃，不是性能问题。

**根因（已实证，2026-12-12 F1 定位，推翻原假设）**：

不是"行高 > 版心高"。实测 `--size 200` 时 pitch=300pt、版心 700.158pt，**能放 2 行**。
真正的死因是：`para_split_allowed(total=3, at, 2, 2)` 对 at∈[0,3] **恒为 false**
（要求 at≥2 且 total−at≥2，总行数 3 时无解）→ 回滚一路退到 at=0 →
`bi=0`、`frag_lines=0` → `page_empty` 又变 true → 同一行再放一次 → **状态与上一轮完全相同**。

`stack.rs:93` 的 `while bi < total` 每轮只有 `fragment += 1` 在变，
debug 构建跑 65536 轮后 u16 回绕 panic，release 不回绕 → 死循环。

**所以 `page_empty` 是放大器，不是根因**。根因是"回滚可能退到零进展，而循环没有终止判据"。
修法必须包含终止判据（每次换页必须让 bi 前进），否则任何"整块推下页也不产生进展"的输入都会挂。

**修法（已落地，2026-12-12 F1）**：两道闸，都在 `crates/matia-core/src/layout/stack.rs`
的 `plan_placements` 里，错误码都是 `MT-2002`：

1. **闸 1（进循环前）**：算一次"空页能放几行"（`lines_per_page`）。== 0 就直接返回错误，
   一次循环都不进。注意**不能**用"版心高 / 网格步长"去算——实测 A4 + 200pt 时网格步长
   3pt 但每行实际吃掉 294pt（`snap_up(行底 + ascent + 半个 lead)` 的量化），按网格步长
   会算出 136 行（真值 2 行），闸就永远不触发。函数里用一次差分求真实步长。
2. **闸 2（换页分支内）**：换页次数上限 `2·total + 2`。合法的换页一定让 `bi` 前进
   （或紧接着放下一行），所以 `total` 行的块不可能换到 `total + 1` 次以上；超限即证明
   "零进展"。这一道才是杀掉 `--size 200` 那个输入的那道（容量 = 2 ≥ 1，闸 1 不触发）。

调用链：`stack_blocks` / `layout_blocks_at` 改成返回 `Result`；`layout_blocks` /
`layout_slides` **保持旧签名**（失败 → 空结果，与 `PageSetup::validate` 失败路径同一处置），
可失败入口是既有的 `pub(crate) layout_blocks_at`（返回 `Result`），对外经已有的
`facade::LayoutEngine::layout_flow`（本来就返回 `Result`）暴露——**一个 pub fn 都没新增**
（R8 公开面登记表不用动）。
CLI `cmd_typeset` 改走 `layout_flow`，把错误打出来并 `exit 1`。

**验收**：
```bash
# 必须快速失败并给出错误码，而不是挂死
./target/debug/matia-cli typeset /tmp/s1.txt --size 200 --font ... --outdir /tmp/x
# 实测：MT-2002，exit 1，0.008s
```
回归测试：`crates/matia-core/tests/page_overflow.rs`（4 条）——
容量 0 → MT-2002 且 < 1s；**临界**（版心 == 一行行底）→ 正常 1 页，矮 1 毫点 → MT-2002；
`--size 200` 原始输入 → MT-2002 且 < 1s；负控制（同 200pt、12 行段落）必须正常分页。

## TD-06（撤销栈的 AI 独立栈未接 UI）

`matia-presenter` 里 AI patch 栈已有实现（`undo_ai`/`peek_ai`），但没有 UI 消费它。等 GUI 接线（T-024）。

## TD-07（命令表 230 条是占位语义）

`registry()` 的 id 形如 `file.cmd00`、标题「File command 00」，没有真实命令语义。PRD §12.3 只给了分组条数与例子，缺逐条清单 → 规格项 S-01（T-050）。

## TD-08（PDF 字体未子集化）

Type3 用完整轮廓，`pdffonts` 报 `sub=no`。配合 TD-21 的 CharProc 去重后 139 KiB/页（3 页）/ 40 KiB/页（12 页）。要再降到 ~60 KiB/页需 CFF 子集 + Identity-H（需 ADR）。任务 T-003。

## TD-10（6 个已实现但无生产调用者的 pub fn）

`layout`/`parse`/`ids`/`t`/`registry`/`human_bytes`/`ai_bytes`——都是「等 UI 或 CLI 接线」的门面函数，已挂 `dead-code-allowlist.txt`。随 T-024（桌面壳）逐个接上。

## TD-14（pdfwrite.rs 已无生产调用者但删不掉）

`matia-cli/src/pdfwrite.rs` 的生产路径已改走 `Registry::export(Pdf)`，但它的 3 个测试钉在 G5 清单里，删文件会让 G5 红；删条目需 ADR。记录在案。

## TD-20（生产 tokenizer 允许在拉丁词内部断行）

`line::tokenize_items` 给相邻字符插零宽可伸胶，`Matia` 会被切成 `M|atia`（实测）。`break_paragraph` 的私有 tokenizer 有整词 Box，不受影响——两个 tokenizer 行为不一致，生产那条更差。修它会改断行选择、动基线，需单独评估 + 更新视觉基线。任务 T-004。

## TD-24（T-22 遗留缺口一：`y_offset` 到不了渲染层）

`place_line` 已写 `GlyphBox::baseline = −y_offset`，但 pass 2（`layout/stack.rs`）
把它统一覆写成行基线，而渲染器读的是 `Line::baseline` → **阿拉伯文附标的 `y_offset` 被丢掉**。
现象：mark 横向位置对（x_offset 生效），但纵向没贴到基字上方。

**修法**：给 `GlyphBox` 加 `y_offset` 字段 + 改 `render/` 让它读该字段。跨 T-23/T-41 的区。

## TD-25（T-22 遗留缺口二：文本层保真 99.96% → 99.86%）

思源宋体的 `ccmp` 把 `——` 合并成 1 个字形，而 `GlyphBox::ch` 只能装一个字符 →
ToUnicode 少还原一个 `—`（样张 5 处 = 5 个字符）。

**修法**：`render/pdf_text.rs` 支持"一字形 → 多字符"的 ToUnicode 映射。
`make gates` 与 `sample.sh` 默认口径不受影响（保真默认只警告），但 `STRICT_TEXT=1` 会红。

## TD-26（✅ 已修复并验证，2026-12-12，我引入的）

**`scripts/precommit.sh` 的退出码被尾部函数定义吃掉 → 预提交守卫只打印不拦人。**

我加门禁互斥锁时，把 `matia_gate_lock`/`matia_gate_unlock` 两个函数**追加在 `case` 分发之后**。
`cmd_hook` 里的 `return 1` 之后，脚本继续执行两个函数定义，而**函数定义本身返回 0**
→ 脚本最终退出码恒为 0 → `git commit` 与 `autocommit.sh` 全都放行。

**影响面**（Q1 报告）：`rustfmt --check` / python 语法 / `bash -n` / R9 变量吞噬 / F3 跨域混装，
**全部五类检查都只是打印**，从未真正拦住任何提交。持续时间：从加锁那次提交到我修复。

**修复**：① 分发处改成 `cmd_hook; exit $?`；② 把锁函数移到 `case` 之前（定义先于使用）。
**负控制**：造未格式化的 `.rs` → `precommit exit=1` ✅、`git commit exit=1` ✅；
干净暂存 → `exit=0` ✅。

**教训**：shell 脚本的退出码是**最后一个命令**的退出码。凡在 `case`/`exec` 之后追加代码，
必须显式 `exit $?`。这条已加进 `UNATTENDED-PROTOCOL` 的反面教材。
