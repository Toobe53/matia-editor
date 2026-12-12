# 公开面收窄迁移计划（§32 R1 → 1.0）

- 日期：2026-12-12
- 状态：**进行中**（S1 已落地；S2–S8 待排期）
- 关联：开发文档 §26（模块契约表）· §27（扩展点）· §28（错误码）· §30（版本矩阵与废弃）
  · §31（增量重排）· §32（接口稳定性 R1–R5）；ADR-0001 / ADR-0006 / ADR-0011
- 一句话：**先把「对外承诺」写成 trait，再把自由函数一个个搬进去，最后才删旧的。**

---

## 0. 为什么要做（不是洁癖）

§32 R1 的原话是「模块对外只见 `trait` 与值类型；自由函数降为 `pub(crate)`，
除 §26 表中列出的」。现在不满足：

| 指标 | HEAD（dd282fc） | 当前树 | 说明 |
|---|---|---|---|
| core `pub fn`（生产代码，含关联函数） | 71 | **81**（不降级会是 89） | 本次降级 **8**；同一窗口他人在途改动**新增 18** |
| core `pub trait` | 1 | **3** | `Exporter` + 本次新增 `LayoutEngine` / `DocumentCodec` |
| core `pub(crate) fn` | 0 | **8** | 本次降级结果 |
| `pub fn` 中**既不在 §26、又无 crate 外调用者** | 20 | 26 | 见 §1.3 表 C（含 6 个本轮他人新增项，见 §1.5） |
| `pub fn` 中**在 §26、但 crate 外无人用** | 0 | 0 | §26 的项都被真实调用（除 `tokenize`，见 §1.4） |

> **这张表本身就是要收窄的理由**：同一个窗口里，公开面被降了 8 个、又被新增了 18 个，
> **净增 10**。§32 R1 只约束"删/降"，**没有任何门禁拦"新增"**——
> §26 写的"任何新增公开函数视为接口变更，需走 §32 流程"目前是一句没有人检查的话。
> 所以本计划的第一步不是删，而是**先立门面 + 先让新增侧有地方可去**（S1/S2），
> 否则今天降的 8 个，下个月会以另外 8 个名字回来。

代价不是"代码不好看"，是三件具体的事：

1. **删不掉**：任何一个 `pub fn` 一旦被人用上，就是对外承诺；0.x 阶段还能破，
   1.0 之后按 §30 要留两个 minor。现在收窄，未来才有删的自由。
2. **找不到扩展点**：`layout` 有 4 个入口（`layout` / `layout_blocks` /
   `layout_blocks_at` / `layout_slides`），调用者不知道该用哪个；
   §27 要求"加一种东西只改一个地方"，入口太多就不可能。
3. **门面不存在，就没法做增量重排**：§31 的 `LayoutCache::relayout` 必须挂在
   一个稳定对象上，否则 M4 拆分时又要动一遍全部调用点。

---

## 1. R1 体检结果（2026-12-12，可复现）

复现方式（判据是 **rustc 的原文**，不是人工数数）：

```bash
# 把所有 core pub fn 一次性降为 pub(crate)，让编译器报出每个"外部调用点"
python3 - <<'PY'
import re, pathlib
for p in pathlib.Path("crates/matia-core/src").rglob("*.rs"):
    t = p.read_text(encoding="utf-8")
    p.write_text(re.sub(r"\bpub ((?:const |unsafe |async )*fn )", r"pub(crate) \1", t),
                 encoding="utf-8")
PY
cargo build --workspace --all-targets --message-format=json   # E0603/E0624 = 被 crate 外引用
cargo clippy --workspace --all-targets -- -D warnings          # dead_code = crate 内也没人用
```

> 结论：**E0603（`function X is private`）的报错位置就是 (b) 类的完整调用点清单**；
> **`dead_code`（`function X is never used`）的报错位置就是 (c) 类**。

### 1.1 分类口径

- (a) §26 契约表承诺的（含"值类型的方法"，如 `PageSetup::content_width`）
- (b) 被 `matia-cli` / `tests/` / `examples/` / 其它 crate 引用
- (c) 谁都不引用（crate 内外都没有调用者）

(a) 与 (b) **不互斥**：(b) 里的 26 项有 21 项同时是 (a)。
下面的表把三项分开列，需要知道"能不能删"时看 (c)，"能不能降级"时看 (b)。

### 1.2 表 B：(b) 类完整调用点清单（29 项，file:line）

| # | pub 项 | 声明位置 | 调用点（全部） |
|---|---|---|---|
| 1 | `Length::to_pt_f64` | geom.rs:41 | cli/src/main.rs:344 · core/tests/contracts.rs:20,24,28,90 |
| 2 | `Length::from_pt` | geom.rs:22 | core/tests/contracts.rs:76,95,100 · examples/font_probe.rs:66 |
| 3 | `Length::from_milli` | geom.rs:26 | cli/src/main.rs:326,327,423 · cli/tests/e2e_content.rs:180 · core/tests/contracts.rs:62,66 · examples/font_probe.rs:51 |
| 4 | `Length::from_em_per_mille` | geom.rs:37 | examples/font_probe.rs:67 |
| 5 | `Length::milli` | geom.rs:18 | cli/tests/e2e_content.rs:180,191 |
| 6 | `Tree::from_canonical` | doc/mod.rs:63 | cli/src/main.rs:156 · core/tests/contracts.rs:51 · core/tests/robustness.rs:50,53,64,75 |
| 7 | `Tree::to_canonical` | doc/mod.rs:39 | core/tests/robustness.rs:53 |
| 8 | `doc::is_readable` | doc/mod.rs:156 | cli/src/main.rs:202 · core/tests/contracts.rs:10 · core/tests/robustness.rs:8 |
| 9 | `Code::number` | error.rs:54 | core/tests/contracts.rs:52 |
| 10 | `PageSetup::a4_default` | layout.rs:69 | cli/src/main.rs:420,534 · cli/tests/e2e_content.rs:97,158,215,278 · core/tests/contracts.rs:18,86 · core/tests/dual_layout_content.rs:95,127 · examples/layout_dump.rs:9 |
| 11 | `PageSetup::slide_16x9` | layout.rs:80 | cli/src/main.rs:418 · core/tests/contracts.rs:36 · core/tests/dual_layout_content.rs:94,126,141 |
| 12 | `PageSetup::content_width` | layout.rs:93 | examples/layout_dump.rs:14 |
| 13 | `PageSetup::content_height` | layout.rs:102 | cli/tests/e2e_content.rs:291,294 |
| 14 | `PageSetup::line_height` | layout.rs:111 | cli/tests/e2e_content.rs:168 |
| 15 | `layout_blocks` | layout.rs:280 | cli/src/main.rs:429,553 · cli/tests/e2e_content.rs:14 · cli/tests/e2e_typeset.rs:22,104,144 · core/tests/dual_layout_content.rs:15 · examples/layout_dump.rs:2 |
| 16 | `layout_slides` | layout.rs:173 | cli/src/main.rs:427 · cli/tests/e2e_typeset.rs:109 · core/tests/dual_layout_content.rs:15 |
| 17 | `page_point` | layout.rs:205 | cli/tests/e2e_content.rs:232 · core/tests/contracts.rs:12 · cli/tests/e2e_typeset.rs (经 `render/*` 间接) |
| 18 | `paragraphs_from_text` | layout.rs:229 | cli/src/main.rs:425 · cli/tests/e2e_content.rs:14 · cli/tests/e2e_typeset.rs:21,53,103,143 · core/tests/dual_layout_content.rs:15 · examples/layout_dump.rs:2 |
| 19 | `outline::glyph_for` | outline.rs:109 | cli/tests/e2e_content.rs:45 · cli/tests/e2e_typeset.rs:57,62 · core/tests/dual_layout_content.rs:67 |
| 20 | `outline::glyph_path` | outline.rs:91 | cli/tests/e2e_content.rs:229 |
| 21 | `line::break_paragraph` | line/mod.rs:380 | cli/src/main.rs:328 |
| 22 | `kp::break_items` | line/kp.rs:198 | core/tests/contracts.rs:13 |
| 23 | `budget::check` | budget.rs:53 | cli/src/main.rs:569 |
| 24 | `Registry::with_builtin` | render/registry.rs:241 | cli/src/main.rs:439 |
| 25 | `Registry::export` | render/registry.rs:261 | cli/src/main.rs:451 |
| 26 | `ExportOpts::new` | render/registry.rs:33 | cli/src/main.rs:440 |
| 27 | `line::is_head_forbidden` | line/mod.rs:19 | tests/gate_g6_typeset.rs:166 · tests/proptest_invariants.rs:153（**新增后回归为 (b)**，见 §1.5） |
| 28 | `line::is_tail_forbidden` | line/mod.rs:24 | tests/gate_g6_typeset.rs:176 · tests/proptest_invariants.rs:172（同上） |
| 29 | `PageSetup::validate` | layout.rs:41 | tests/gate_g6_typeset.rs:112 · tests/proptest_invariants.rs:296,316（同上） |

另外三个"只有核心自身测试用"的（(b) 的弱形式，**不算**上面的 29 项）：
`Registry::get` / `Registry::ids` / `Capabilities::missing`（registry.rs 的 `#[cfg(test)]` 里用），
它们能被安全降级，但属于 §26 承诺的 `Registry`/`Capabilities` 类型方法，
**本次不动**——理由见 §2 的 S2 判据（"类型是承诺的，类型的主方法就是承诺的"）。

### 1.3 表 C：(c) 类——谁都不引用，**就地降级会让门禁变红**

以下 20 个 `pub fn` 在 crate 内外都没有调用者（HEAD 口径；本轮他人新增的 6 个同类项见 §6 第 5 条）。把它们改成 `pub(crate) fn` 会立刻触发
`dead_code`（`-D warnings` 下即 error），因为"`pub(crate)` 但没人用"就是死代码。
`tools/check-dead-code.py` 的 allowlist 只能赦免 `pub fn`，救不了 `pub(crate) fn`。

| 模块 | 函数 | 现状注释里的计划 | 处理 |
|---|---|---|---|
| `page/` | `para_split_allowed` `table_split_allowed` `paginate` `float_area_ok` `balance_columns` | TD-01，待两 pass 接回 | S4（M4 后） |
| `verify/` | `rule_heading_style` `rule_ref_order` | TD-02，待 `matia verify` 接规则库 | S4 |
| `verify/` | `Severity` `Violation`（**类型**，非函数） | 同上 | S4 |
| `font/` | `classify` `split_runs` `shape` `used_chars` | TD-04，待 M1 shaping | S3 |
| `line/` | `compress_consecutive` | TD-04，待 M1 标点挤压 | S3 |
| `line/kp` | `emergency_breaks` | TD-07，称"已由 layout 调用" | **实测无人调用**，见 §6 |
| `layout` | `layout`（吃 `Tree` 的自由函数） | 无 | S3（并进 `LayoutEngine`） |
| `render/` | `plan_pdf` `validate_plan` | TD-03，待删 | S6 |
| `render/svg` | `page_to_svg` `count_glyphs` | TD-07 / TD-03 | S6 |

`render/` 与 `geom` 的另外 2 个：`Length::abs`、`Length::within_ratio`（geom.rs:45,49）——
同样无人调用，**但保留 `pub`**：`within_ratio` 是 `presenter` 与布局校准的容差判定工具
（TD-05 已登记），`abs` 是它的配套。降级它们会把 TD-05 的接线口堵死。

### 1.4 表 A 与代码不一致的两处（本次不改，登记）

| §26 写的 | 代码里实际 | 处理 |
|---|---|---|
| `line`: `tokenize` 是对外承诺 | `fn tokenize`（**私有**，line/mod.rs:103） | 契约表比代码宽；S2 时改文档措辞为"`break_paragraph*` 为唯一入口，`tokenize` 属内部" |
| `outline`/`font`: `advance_pt` | `pub fn advance`（outline.rs:103） | S2：门面里定名 `advance`，`advance_pt` 仅出现在 §26 文字中，需在 v1.4 修正 |

---

### 1.5 本次窗口内的三处变化（为什么计划写 12、实际落 8）

本计划起草与落地之间，仓库里有**四个 agent 同时在改同一棵工作树**。
重跑一遍 §1 的判据后，结论变了三处——**这三处都是实测，不是估算**：

| 变化 | 说明 | 处理 |
|---|---|---|
| `line::kp::break_items_tolerant` **被上游删除** | 换成了 `break_items_converged` + `line_metrics` + `adjust`（收敛式 KP） | 原计划的 1 项降级目标消失；替代品见 §6 |
| `line::is_head_forbidden` / `is_tail_forbidden` **回到 (b) 类** | 新增的 `tests/gate_g6_typeset.rs:166,176` 与 `tests/proptest_invariants.rs:153,172` 直接调用 | **回滚降级**（`pub` 保持） |
| `layout::PageSetup::validate` **回到 (b) 类** | 新增的 `tests/gate_g6_typeset.rs:112`、`tests/proptest_invariants.rs:296,316` 直接调用 | **回滚降级**（`pub` 保持） |

教训写在这里，因为它会再发生一次：
**(b) 类不是静态集合，而是"当下所有调用点"的集合**。降级前必须重跑一次
`E0603/E0624` 采集，而不是复用上周的清单。本文件 §1.2 的表 B 已经是重跑后的结果。

最终落地的 8 项（`git diff` 可核对，全部只改可见性关键字，零行为变更）：

```
line::is_han              line::is_latin_or_digit     line::between_gap
layout::layout_blocks_at  outline::to_svg_path        outline::to_pdf_ops
error::Code::category_key error::MatiaError::new
```

## 2. 阶段计划

每一步都必须以 `make gates` 全绿收尾（9 道：fmt / clippy / 静态规则 / test / verify-list /
standards / dead-code / assert-strength / verify-manifest）。**不许删测试、不许改断言。**

### S1 门面骨架（**本次已完成**）

- 新增 `crates/matia-core/src/facade.rs`，`lib.rs` 加 `pub mod facade;`
- `pub trait LayoutEngine: Send + Sync`：`engine_version` / `supports_incremental_relayout` /
  `validate_setup` / `layout_flow` / `layout_deck` / `page_point`，**全部有默认实现**
- `pub trait DocumentCodec: Send + Sync`：`format_version` / `min_readable_version` /
  `is_readable` / `encode` / `decode`，**全部有默认实现**
- 4 个单元测试 + 2 个 doctest 钉住："默认实现 == 自由函数语义"、"非法 PageSetup 必须报错"
- 不动任何调用点 → 必然绿

### S2 调用点切到门面（不改语义，只改写法）

- 改：`crates/matia-cli/src/main.rs`（`layout_blocks` / `layout_slides` /
  `paragraphs_from_text` / `PageSetup::*` 全部改成 `&dyn LayoutEngine` 调用）
- 改：`crates/matia-cli/tests/e2e_content.rs`、`e2e_typeset.rs`、`matia-core/tests/*`、`examples/*`
- **怎么保持绿**：门面方法内部调的就是原自由函数（S1 已用
  `test_facade_default_impl_equals_free_function` 钉死），所以输出字节不变、基线不变
- 完成判据：`pub fn` 的 (b) 类调用点从 26 项降到 0 项（用 §1 的复现脚本量一次）

### S3 trait 化之后删自由函数（breaking，走 §4 的废弃流程）

- `layout::layout_blocks` / `layout_slides` / `layout` / `layout_blocks_at` →
  只保留 `LayoutEngine`；`layout_blocks_at` 已经是 `pub(crate)`（本次）
- `font::{classify,split_runs,shape,used_chars}` / `line::compress_consecutive`：
  **先接线再降级**（M1 shaping / 标点挤压），否则只能删。删之前必须确认 allowlist 对应行同步移除
- `doc::{to,from}_canonical`、`doc::is_readable` → `DocumentCodec`
- 影响文件：`layout.rs` / `doc/mod.rs` / `font/mod.rs` / `line/mod.rs` / `lib.rs`
- **怎么保持绿**：per crate 做，一次只删一个模块的入口；`tools/dead-code-allowlist.txt`
  每次同步删行（删行不触发新债，加行才要 TD 编号）

### S4 `page/` 与 `verify/` 模块收窄（**必须等接线**）

现状实测（先把 `lib.rs` 改成 `pub(crate) mod page;` / `pub(crate) mod verify;` 再跑 clippy）：

```
error: function `para_split_allowed` is never used      --> src/page/mod.rs:11
error: function `table_split_allowed` is never used     --> src/page/mod.rs:19
error: function `paginate` is never used                --> src/page/mod.rs:27
error: function `float_area_ok` is never used           --> src/page/mod.rs:55
error: function `balance_columns` is never used         --> src/page/mod.rs:62
error: enum `Severity` is never used                    --> src/verify/mod.rs:10
error: struct `Violation` is never constructed          --> src/verify/mod.rs:19
error: function `rule_heading_style` is never used      --> src/verify/mod.rs:29
error: function `rule_ref_order` is never used          --> src/verify/mod.rs:42
```

所以这一步**不能只改两行可见性**。三条路径，任选其一：

- **A（推荐）接线后收窄**：M4 两 pass 把 `paginate` / `para_split_allowed` 真正接进
  `layout`；`matia verify` 接上 `verify::rule_*`。接完这些函数就有 crate 内调用者，
  `pub(crate) mod page; pub(crate) mod verify;` 当场变绿，且 allowlist 里 TD-01/TD-02
  的 7 行可以整段删掉——债是**还掉**的，不是藏起来的。
- **B 删除**：`render::plan_pdf` / `validate_plan` 与 `Registry::Capabilities` 语义重复
  （TD-03 已判"待删"）；`page::paginate` 与 layout 内联分页重复。删 = breaking，走 §4。
- **C `#[allow(dead_code)]` + `pub(crate) mod`**：技术上绿得快，但会让
  `check-dead-code.py` 对这两个模块**永久失明**，与"把隐藏的债变成可见的债"的立项理由相反。
  **不推荐**；若采用，必须在 `docs/tech-debt.md` 写清失效范围与恢复条件。

### S5 等 M4（layout 拆两 pass）之后才能做的

**硬前置**：`layout.rs` 现在单 pass（断行 + 分页在同一循环里）。以下三项**必须**等两 pass：

1. `LayoutEngine::relayout()`（§31）：现在做只能得到"伪增量"——重排全量却报告"只动了一块"，
   这是比不做更糟的失败（能力不诚实）。
2. `page/` 接线（S4-A）：`paginate(heights, page_height)` 需要"先有每块高度、再装箱"，
   单 pass 拿不到块高度。这就是 M4 的第一个理由。
3. `layout_blocks` 的删除（S3）：两 pass 后签名必然变（要传 cache / 返回 fragment 映射），
   先删再改等于让外部实现者破两次。

顺带在 M4 一起做的（§27 反例）：节点类型 match 现在散落在 `doc`/`layout`/`presenter`/`cli`
共 9 处，收敛到 1 张转换表，同时把 `layout::paragraphs` 私有函数搬进 `doc`。

### S6 删重复能力检查（TD-03）

`render::plan_pdf` / `render::validate_plan` / `render::svg::count_glyphs` 与
`Registry::Capabilities::missing` 重复。删这三个 + `PdfPlan` 类型，能少 1 个 `pub struct`、
3 个 `pub fn`。影响文件：`render/mod.rs`、`render/svg.rs`、`render/registry.rs`。
保持绿：`render/mod.rs` 的 4 个 `#[cfg(test)]` 测试整块删除**是删测试**，不允许——
所以正确做法是**先把断言搬进 `registry` 的测试**（等价断言 `missing(&PRINT)` 非空），
再删旧测试与其清单条目（清单条目删除需 ADR，见 G5b）。

### S7 值类型字段（§32 R3：只增不删）

本次不动。登记两个已知的"应该窄"但会破 R3 的项：
`PageSetup` 的 6 个字段全 `pub`（`#[non_exhaustive]` 已挡住字面量构造，但字段仍可写）；
`GlyphBox`/`Line`/`Block` 的内部字段 `pub`（渲染器直接用，收窄要同时改 `render/*`）。
做法：给每个类型加构造函数 + `#[deprecated]` 旧字段的直写，两个 minor 后改 `pub(crate)`。
**必须排在 S5 之后**，否则和两 pass 的字段变更撞车。

### S8 清 allowlist

`tools/dead-code-allowlist.txt` 现有 27 行。S3–S6 每删/接一个，就删对应行。
目标是 1.0 时 allowlist 只剩 TD-05（presenter/FFI 由壳层调用，仓内无调用者是预期）。

---

## 3. 影响面汇总（按文件）

| 文件 | S2 | S3 | S4 | S5 | S6 |
|---|---|---|---|---|---|
| `crates/matia-core/src/lib.rs` | | ✓ | ✓ | ✓ | |
| `crates/matia-core/src/facade.rs` | ✓ | ✓ | | ✓ | |
| `crates/matia-core/src/layout.rs` | | ✓ | | ✓ | |
| `crates/matia-core/src/doc/mod.rs` | | ✓ | | ✓ | |
| `crates/matia-core/src/page/mod.rs` | | | ✓ | ✓ | |
| `crates/matia-core/src/verify/mod.rs` | | | ✓ | | |
| `crates/matia-core/src/font/mod.rs`、`line/mod.rs` | | ✓ | | | |
| `crates/matia-core/src/render/{mod,svg,registry}.rs` | | | | | ✓ |
| `crates/matia-cli/src/main.rs` | ✓ | | | | |
| `crates/*/tests/*.rs`、`crates/matia-core/examples/*.rs` | ✓ | | | | |
| `tools/dead-code-allowlist.txt` | | ✓ | ✓ | | ✓ |
| `docs/verify/*.verify.md` + `tools/verify-manifest.lock` | | | | | ✓（需 ADR） |
| `CHANGELOG.md` | ✓ | ✓ | ✓ | ✓ | ✓ |

---

## 4. `#[deprecated]` 用法与两个 minor 的废弃窗口（§30）

§30 的三步，缺一不可：①`CHANGELOG` 的 `Deprecated` 段写"何时删、替代品"；②代码打
`#[deprecated]`；③**两个 minor 之后**才可删除（1.0 起对公开 API 生效；0.x 阶段可缩短为
一个 minor，但 §32 R5 仍要求进 `CHANGELOG`）。

### 4.1 自由函数 → 门面 的标准写法

```rust
// crates/matia-core/src/layout.rs
/// 直接对"段落序列"布局。
///
/// 已由 [`crate::facade::LayoutEngine::layout_flow`] 取代：门面会先校验 `PageSetup`，
/// 非法输入返回 MT-2002，而不是静默返回空结果。
#[deprecated(
    since = "0.3.0",
    note = "改用 matia_core::facade::LayoutEngine::layout_flow；0.5.0 移除"
)]
pub fn layout_blocks(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> LayoutResult {
    layout_blocks_at(blocks, font, setup, 0) // 保留旧语义直到窗口结束
}
```

### 4.2 trait 方法只能增、且必须带默认实现（§32 R2）

```rust
pub trait LayoutEngine: Send + Sync {
    // ... 已有方法不动 ...

    /// 增量重排（§31）。**M4 两 pass 之后**才可能返回 `true`。
    #[deprecated(since = "0.4.0", note = "M4 前请调 layout_flow 全量重排")]
    fn relayout(&self, blocks: &[(BlockKind, String)], font: &FontRef<'_>, setup: &PageSetup)
        -> Result<bool>
    {
        let _ = self.layout_flow(blocks, font, setup)?;
        Ok(true) // 全量重排 → 一定"有变化"
    }
}
```

要点：**新增方法给默认实现**是唯一能"只增不改"的方式；反过来，给已有方法加参数
（哪怕带默认值）在 Rust 里也是破坏性变更——只能新开一个名字，旧名走 §4.1。

### 4.3 两个 minor 的窗口（§30 落地表）

| 变更 | 打标版本 | 窗口内行为 | 允许删除的版本 | 依据 |
|---|---|---|---|---|
| `layout::layout_blocks` | 0.3.0 | 旧语义，`#[deprecated]` 警告 | 0.5.0 | S3 |
| `layout::layout_slides` | 0.3.0 | 同上 | 0.5.0 | S3 |
| `doc::Tree::{to,from}_canonical` | 0.3.0 | 同上 | 0.5.0 | S3 |
| `render::plan_pdf` / `validate_plan` | 0.3.0 | 同上 | 0.5.0 | S6 |
| `pub(crate) mod page/verify` 收窄 | 0.5.0（M4 后） | 接线完成即收窄，无需窗口 | 即时 | S4 |
| `PageSetup` 字段收窄 | 0.6.0 | 双写（字段 + setter） | 1.0.0 | S7（1.0 前必须做完） |

`CHANGELOG` 对应段落（照抄格式）：

```markdown
## [0.3.0] - YYYY-MM-DD
### Changed
- `layout::layout_blocks` / `layout_slides`、`doc::Tree::{to,from}_canonical`
  弃用，改用 `facade::{LayoutEngine, DocumentCodec}`（§32 R1）

### Deprecated
- `layout::layout_blocks` → `LayoutEngine::layout_flow`（0.5.0 移除）
- `layout::layout_slides` → `LayoutEngine::layout_deck`（0.5.0 移除）
- `doc::Tree::to_canonical` → `DocumentCodec::encode`（0.5.0 移除）
- `doc::Tree::from_canonical` → `DocumentCodec::decode`（0.5.0 移除）
```

`cargo` 侧的验收：`cargo build --workspace --all-targets` 必须**只剩 deprecation 警告**，
`RUSTFLAGS="-D deprecated"` 下 CI 允许失败（那是外部使用者的事），
但仓内调用点必须在同一 PR 内清干净——否则 G2 的 `-D warnings` 会把 deprecation 也变成错误。
**所以 S2 必须先于 S3**：调用点先切干净，S3 打 `#[deprecated]` 才不会把门禁搞红。

---

## 5. 回滚

每一步都是"只改可见性 / 只增 trait"，回滚 = `git revert` 单个 commit，
不需要数据迁移、不影响 `.mta` 格式（`format_version` 不变）。
唯一有风险的是 S7（字段收窄）：必须在 1.0 前完成，且在 0.x 阶段保留双写一个 minor。

---

## 6. 待决策（需要人拍板）

1. **`kp::emergency_breaks` 的 allowlist 注释是错的**：注释写"已由 layout 调用"，
   实测 `page/` 之外无人调用（`layout` 用的是 `break_items_tolerant`）。要么接线，
   要么改注释。属于 TD-07 的账要重算。
2. **`S4-C`（`#[allow(dead_code)]` + `pub(crate) mod`）要不要作为过渡**：
   快的代价是死代码门对 `page/`、`verify/` 失明。建议不采用。
3. **`MatiaError::new` 本次降为 `pub(crate)`**：仓内无外部构造者，符合 R1；
   但 FFI/壳层若要自己造错误就需要它。若 M2 前出现需求，**新开** `MatiaError::from_code`
   而不是回滚本次改动（回滚会把 R1 的收益让回去）。
4. **§26 有两处与代码不符**（§1.4）：改文档还是改代码，需要 §26 的 owner 决定。
5. **本轮他人新增的 6 个 `pub fn` 是否属于稳定面**（本次**没有**降级，因为作者还在改）：
   `line/kp.rs` 的 `break_items_converged` / `line_metrics` / `adjust`；
   `outline.rs` 的 `vertical_metrics`；`page/mod.rs` 的 `snap_up` / `is_on_grid`（`Grid` 的方法）。
   它们目前都只有 crate 内调用者，按 R1 该降；但在同一个窗口里既加又降会让作者
   的改动反复失效。**建议**：由各自作者在合入时同步决定——留 `pub` 就补 §26 一行，
   否则直接改成 `pub(crate)`（一行 diff，无需门面，因为都不是稳定入口）。
6. **新增侧没有门禁**：§26 说"任何新增公开函数视为接口变更"，但
   `tools/check-code-rules.py` / `check-dead-code.py` 都不检查"新增了 `pub fn` 却没进 §26"。
   建议下一条规则 `R7`：`pub fn` 必须出现在 `docs/dev/api-surface.txt`（自动生成）里，
   该文件每次改动都要在 PR 里 diff 出来。没有这条规则，本文件描述的收窄会被新增量吃掉（见 §0 的净增 10）。
