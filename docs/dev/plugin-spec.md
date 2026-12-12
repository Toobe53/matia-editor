# 插件引擎正式规格（plugin-spec）

> **这份文件解决什么**：把 ADR-0019 的草案细化成**能照着写代码的正式规格**——
> 文档 API 的逐条签名、钩子时机与文档状态、运行时隔离方案、ABI 版本策略、
> "支持所有库"的边界、命令与 UI 扩展点、鸿蒙怎么办。
>
> **口径（读之前先认这个）**：2026-12-13 起 `crates/matia-plugin` **已存在**：T-063 骨架（manifest/
> 权限/生命周期 + **Mock** 运行时端口）+ T-064 命令表（presenter）+ T-065 撤销分桶 +
> T-066 文档 API 端口（`presenter/plugin_api.rs`）+ **T-068 `matia.compute` 宿主侧计算**
> （`core/compute/`：select/sum_by/group_by/sort/dedup/array/matrix）**已落地**；但 `grep -rn 'pyo3\|wasmi'
> crates/matia-plugin` = **0**，**真实 Tier A/B 后端未接**，示例插件（T-067）与对拍/预算
> 测试（T-069/T-070）未做。
> 所以本文里每一个 API 仍是**规格要求**，不是"已经能用"。文中的状态标记只有三种：
>
> | 标记 | 含义 |
> |---|---|
> | `[已存在]` | 仓库里今天就有这段代码/这个断言，行号可查 |
> | `[规格要求]` | 本文规定的接口/行为，**尚未实现** |
> | `[待实现]` | 已排任务（T-30…T-34 或本文新增任务），判据已写死 |
>
> **上位文件（本文不重复其数值，只引用）**：
> - 决策：[ADR-0019](../adr/0019-plugin-engine.md)（插件引擎立项）
> - 引擎侧接口契约：[`engine-capability-spec.md`](engine-capability-spec.md) **§9**（三层边界、`NodeView`、
>   `LayoutHooks`、`presenter` 四项改动、MT-7xxx 错误段、46 人日估算）
> - 安全模型：[`plugin-security.md`](plugin-security.md)（**权限枚举、拦截点、签名、崩溃处置的唯一权威**）
> - 示例：[`plugin-examples.md`](plugin-examples.md)（3 个完整插件）
> - 模块边界：[`module-ownership.md`](module-ownership.md)、[`../ai/context.md`](../ai/context.md)（已知坑 10/11/12）
> - 规范：`docs/dev/standards/01-api.md` STD-A17（插件公开面）、`03-platform.md` STD-P05/P06（unsafe 例外）

---

## 0. 证据表（本文所有数字的来源，可独立复跑）

| # | 命令 | 实测 | 用在哪 |
|---|---|---|---|
| **PS-E1** | `ls crates/matia-plugin` | 不存在 | 全文口径 |
| **PS-E2** | `grep -rn 'props' crates/matia-core/src/doc/mod.rs` | **0 命中**；`Node { id, kind, parent, unknown, text }` | §2.1、§3.13 |
| **PS-E3** | `wc -l crates/matia-presenter/src/*.rs` | `lib.rs` 11 / `commands.rs` 107 / `undo.rs` 428 | §2.3、§2.4 |
| **PS-E4** | `grep -n 'COMMAND_COUNT' crates/matia-presenter/src/commands.rs` | `= 230`，`registry()` 的 id 是 `&'static str`，`OnceLock<Vec<Command>>` | §2.4、§8.1 |
| **PS-E5** | `grep -n 'discriminant' crates/matia-presenter/src/undo.rs` | `undo.rs:100` 用 `discriminant` 比较来源 | §2.3、§5 |
| **PS-E6** | Python 复算 b1（`bench/b1-stress-book/book.mta`） | **2363 节点 / `content.canonical` 301,153 B / 127.4 B/节点**；`content.json` 807,264 B | §3.14、§5.4、§7.7 |
| **PS-E7** | 用 `Patch::from_diff` 的语义（位置比较）复算"在第 5 个 flat 位置插 1 个节点" | **2359 条 `NodeEdit` / 1,270,683 B（1.21 MiB）**；同样插入追加到末尾 = **1 条 / 319 B** | §3.14（这是 `insert` 语义的硬约束） |
| **PS-E8** | Python 解析 b1 的 canonical（2363 行 `split('\t')`） | **1.92 ms** | §5.4（快照往返成本的上界） |
| **PS-E9** | `grep -c 'pub unsafe extern "C" fn matia_' crates/matia-ffi/src/lib.rs` + `MATIA_ABI_VERSION` | **13 个符号 / ABI = 2**；`FrameView` 是 `repr(C)` | §2.5、§8.3 |
| **PS-E10** | `grep -n 'REQUIRED_GROUPS\|ENTRIES' crates/matia-i18n/src/lib.rs crates/matia-i18n/build.rs` | 构建期硬门：230 命令标题 + 14 错误码 + 5 分类 + 8 壳文案，**五种语言键集合必须相等** | §2.4、§8.1 |
| **PS-E11** | `grep -n 'R3\|R5\|R8' tools/check-code-rules.py` | R3 扫 `matia-core/matia-presenter/matia-cli/matia-i18n` 的 `unsafe`；R5 要求这 4 个 crate 有 `#![deny(unsafe_code)]`；R8 要求新增 `pub fn` 进 `tools/api-surface.txt` | §2.6 |
| **PS-E12** | `python3` 统计 CPython 3.14.2 标准库 | `.py` 载荷 **10.1 MiB / 581 文件**，`lib-dynload` 8.2 MiB；`openpyxl` 3.1.5 = 2.7 MB | §7.7 |

---

## 1. 决策速查（九个决策点，一页看完）

| # | 决策点 | 结论 | 关键依据 | 落地 |
|---|---|---|---|---|
| D1 | 运行时 | **CPython 先行，C# 第二阶段，同一 ABI**（**已收窄，见 ADR-0021 §6**：C# 只承诺**桌面**；鸿蒙走 D8 的 Tier B/C，不是 C#） | ADR-0019（生态）+ ADR-0021 §6 | T-30 → `work-split.md` 的 T-063 |
| D2 | 隔离 | **每插件一个常驻 worker 进程（方案 C）；进程内模式只作开发用** | §5.2（崩溃必然性 + 无法杀线程） | T-30/T-33 |
| D3 | 文档访问 | **插件永不持有 `Tree`；快照 + 命令式写接口；事务由宿主算 diff** | H4、STD-A17、§9.3 坑 3 | T-33 |
| D4 | 事务粒度 | **一次钩子调用 = 一个事务 = 一个 `Patch`，`PatchSource::Plugin(id)`** | §9.3 | T-32 |
| D5 | 撤销 | **按插件分桶 + 全局 `seq` 排序的跨桶撤销**（见 §5.9 的选项与代价） | §2.3 三个坑 | T-32 |
| D6 | ABI 版本 | **`MAJOR.MINOR`：MAJOR 破兼容，MINOR 只增；插件声明"最低 minor + 同 major"** | §6 | T-30 |
| D7 | 库 | **宿主自带 CPython + 每插件独立 venv（`--require-hashes --only-binary`）**（**已收窄，见 ADR-0021 §6**：这是 **Tier A 的做法**；Tier B 无 pip、无 venv，只有冻进 `rustpython.wasm` 的 stdlib + `.whl` 里的**纯 Python 包**） | §7 + ADR-0021 §6 | T-30 → `work-split.md` 的 T-063 |
| D8 | 鸿蒙 | **三层制（ADR-0021 已实测）：A 桌面 CPython / B WASM 里的 Python（纯 Python 包，wasmi 在 ohos 实测通过）/ C 声明式规则。C 扩展（numpy 等）鸿蒙不可用，安装前拒绝**；**Tier B 禁止数据加工**（ADR-0021 §6.1-1，见 §3.15） | §7.5 + [`plugin-harmony-plan.md`](plugin-harmony-plan.md) | T-35…T-40 |
| D9 | 命令/UI | **命令进独立 `plugin_cmds` 表（不进 230）；UI 用声明式 JSON 描述符，egui 与 ArkTS 各写一个渲染器** | §8、PS-E4/PS-E10 | T-31 |

**一句话**：插件跑在**独立进程**里，只经**请求-应答式文档 API** 改文档，一次调用落一个**插件专属撤销桶**的 patch；
UI 是**数据**不是代码，所以鸿蒙壳与 egui 壳吃同一份描述符。

---

## 2. 与现有代码的硬约束（先认这些，再设计 API）

> 这一节不是"注意事项"，是**不可协商的既有事实**。任何一条被违反，规格当场作废。

### 2.1 `Node` 没有 `props`，而 ADR-0019 的示例用了它 `[已存在]`

```rust
// crates/matia-core/src/doc/mod.rs:10-21（今天就是这样）
pub struct Node { pub id: String, pub kind: String, pub parent: Option<usize>,
                  pub unknown: bool, pub text: String }
```

`Tree::to_canonical()` 固定 **5 列**（`doc/mod.rs:39-60`）：`id \t kind \t parent \t unknown \t text`。
而 `docs/mta-spec.md` §3 要求"`props` 中未定义字段保留，不得剔除"，ADR-0019 的示例写 `q.props["number"] = …`。

**这是全仓已登记的通道级缺口（`engine-capability-spec.md` §1.2 **P1** / `product-boundary.md` S-08 / TD-13）。**
处理方式见 §3.13（选项 + 代价 + 推荐），结论：**P1 不是插件 v1 的阻塞项**（§11.1 给了修正论证），
但 `props` 相关的 4 个 API 必须有**能力探测**与**明确报错**，不许静默吞掉。

### 2.2 `Tree` 是扁平 `Vec<Node>`，父子靠**下标** `[已存在]`

```rust
pub struct Node { …, pub parent: Option<usize> }   // 下标，不是 id
```

后果（三条，都会打到插件 API 上）：

1. **文档顺序 = `nodes` 的 Vec 顺序**（`layout.rs:319-345` 的 `paragraphs_indexed` 就这么扫）。
   所以"插到第 k 个兄弟位置"在存储层是"插到某个 flat 下标"。
2. **中间插入会平移所有后继下标**，后继节点的 `parent` 字段若指向被平移的区域也必须重写。
3. **`Patch` 是位置 diff**（`undo.rs:72-91` 按下标比较），所以中间插入的 patch 成本 = `O(剩余节点数)`。
   实测：b1（2363 节点）在 flat 位置 5 插 1 个节点 → **2359 条 edit / 1.21 MiB**；
   同一次插入若追加到末尾 → **1 条 edit / 319 B**（PS-E7）。
   `test_undo_memory_is_bounded_per_patch` 的判据是"单步 < 1 MiB 且不随文档规模增长"
   （`undo.rs:318-343`）——**位置 diff + 中间插入会把这条断言打红**。

→ §3.14 给三个选项与推荐（结论：给 `Patch` 加**结构性 edit**，把中间插入的 patch 降到 O(1)；
在它落地前，插件 `insert` 的 `index` 只允许 `== len(children)`，即"追加"）。

### 2.3 撤销栈现在是**两个桶 + 按变体种类合并** `[已存在]`

```rust
// undo.rs:20-28
pub enum PatchSource { Human, Ai(String), Import }
// undo.rs:99-107
fn mergeable(&self, next: &Patch) -> bool {
    if std::mem::discriminant(&self.source) != std::mem::discriminant(&next.source) { return false; }
    …
}
```

加 `Plugin(String)` 之后 **`Plugin("A")` 与 `Plugin("B")` 的 discriminant 相同 → 会被误合并**
（`docs/ai/context.md` 已知坑 10 已预警）。三个坑的完整修法见 §9.3（`engine-capability-spec.md` 原文），
本文只加一条：**桶的归属必须与"全局撤销顺序"解耦**（§5.9）。

### 2.4 命令表 230 条是**编译期常量**，标题进 i18n 的**构建期硬门** `[已存在]`

```rust
// commands.rs:8-13 / 34 / 42-56
pub struct Command { pub id: &'static str, pub title_key: &'static str }
pub const COMMAND_COUNT: usize = 230;
pub fn registry() -> &'static [Command]      // OnceLock<Vec<Command>>，指针相等有测试
```

`crates/matia-i18n/build.rs` 在**编译时**要求 230 条 `{id}.title` × 5 语言齐全，且五份键集合必须**完全相等**
（PS-E10）。`test_command_registry_is_platform_independent` 断言 `registry().len() == 230`（STD-P08）。

→ **插件命令不得进 `registry()`，插件标题不得进 `matia-i18n` 的 5 语言表**（`docs/ai/context.md` 坑 11/12）。
插件命令走 `presenter/plugin_cmds.rs`（待建）的独立表，标题由插件自带并按语言回落（§8.1）。

### 2.5 FFI 是**已发布的 C ABI**（v2，13 个符号）`[已存在]`

`MATIA_ABI_VERSION = 2`，`FrameView` 是 `repr(C)`，`Status` 是 `repr(i32)` 且**取值只增不改**。
ArkTS 壳与桌面壳都从这层取数据（`crates/matia-ffi/src/lib.rs`）。插件 UI 描述符要让鸿蒙壳消费，
**必须新增 ABI 函数并把 `MATIA_ABI_VERSION` 递增**（§8.3 给了函数签名与 v3 的增量清单）。

### 2.6 门禁对新增 crate 的射程（**必须逐条处理，否则第一批提交就红**）

| 门 | 规则原文 | 对 `matia-plugin` 的影响 | 处置 |
|---|---|---|---|
| G2b **R3** | "除 `matia-ffi` 外不得出现 `unsafe`" | R3 的扫描列表里**没有** `matia-plugin`（PS-E11），所以机械上不会红；但 `03-platform.md` STD-P05 的**文字**说"除 ffi 外任何 crate"，评审会打回 | **规格要求**：把 STD-P05/P06 的例外从"`matia-ffi`"改成"`matia-ffi` 与 `matia-plugin`"，并在 R3/R5 的 crate 列表里显式登记 `matia-plugin`（见 §10.3 的精确改动） |
| G2b **R5** | 库 crate 必须有 `#![deny(unsafe_code)]`（ffi 除外） | pyo3 的宏展开会产生 `unsafe`；`deny(unsafe_code)` 是否被宏展开触发**未实测** | **规格要求**：T-30 第一天就做 20 行 spike 验证；若触发，`matia-plugin` 与 `matia-ffi` 同档（`#![deny(unsafe_code)]` 不写，改由 R5 白名单 + STD-P06 的 `// SAFETY:` 规则接管） |
| G2b **R8** | 新增 `pub fn` 必须进 `tools/api-surface.txt` | 宿主 API 的每个 `pub fn` 都要登记 | STD-A17 已规定（`01-api.md`）；T-33 落地时同批 `--gen-api-surface` |
| G2c | `docs/dev/**/*.md` 里的路径引用必须可解析 | 本文引用的 `crates/matia-plugin/...` 全部写成**行内代码**（反引号前导不参与匹配，实测 `tools/check-standards.py` 的 `PATH_RE` 负向前瞻） | 已遵守；新增文档必须照做 |
| G3 `deny.toml` | 许可证白名单 | pyo3 是 `Apache-2.0 OR MIT` ✅；`pyo3-build-config`/`target-lexicon` 同族 ✅；**`matia-plugin` 若引入任何 GPL 依赖即拒** | 规格要求：`cargo deny check` 进 T-30 的门 |

### 2.7 两条架构约束 `[已存在]`

- **ADR-0006**：功能只写在 `presenter`。插件引擎是**新 crate**（`matia-plugin`），依赖方向
  `matia-plugin → {core, presenter}`，**`presenter` 不得依赖 `matia-plugin`**（否则 CLI/FFI 全被迫背 Python 运行时）。
- **ADR-0010**：单进程多窗口。插件 worker 进程**不属于窗口**，属于**应用**：一份插件宿主服务 N 个窗口的文档会话
  （每个会话有独立的 `doc_id`，插件 API 的句柄按会话隔离，与 FFI 的 handle 隔离同构）。

---

## 3. 文档 API（插件能调什么）

### 3.0 五条设计原则（先立规矩，再列签名）

| # | 原则 | 具体含义 | 反例 |
|---|---|---|---|
| P1 | **只给视图，不给内存** | 所有读返回**own 值** `NodeView`（拷贝），不返回引用、不返回指针、不返回可写句柄 | `doc.tree() -> Tree`、`node._raw` |
| P2 | **写只走命令** | 写接口的返回值只有 `None` / 新 id / 计数；错误是值（异常），不是"返回 false" | `doc.set_text(id, s) -> bool` |
| P3 | **一次调用 = 一个事务** | 每次钩子调用由宿主开事务；插件内可以多次 `insert/update`，摊薄在一次 `Patch` 里 | 每个 `insert` 一个 patch（撤销栈爆炸） |
| P4 | **能力必须可探测** | 任何"本版本可能做不到"的能力，先能用 `matia.capabilities()` 查，再调用 | 调用了才报"未知错误" |
| P5 | **id 是唯一地址** | 节点地址一律 `str`（`前缀-4位序号`）；不提供"第 N 个节点"作为稳定地址 | `doc.get_by_index(17)` |

> **`NodeView` 的字段（规格要求，与 `engine-capability-spec.md` §9.2.1 对齐并扩一列）**：
> ```python
> class NodeView:            # 只读，属性访问；不可被插件构造
>     id: str                # "ex-0042"
>     kind: str              # "Exercise"
>     text: str              # 自身文本（容器为空串）
>     parent: str | None     # 父 id（根为 None）
>     index: int             # 在父节点 children 里的序号（0 基）
>     unknown: bool          # 引擎不认识的类型（原样保留、插件也当不透明处理）
>     props: Mapping[str, str]   # 读：属性通道（未落地时为空映射，见 §3.13）
> ```

### 3.1 只读查询 —— `doc.read` 权限，**12 个**

> **Tier B（鸿蒙）**：这 12 个里 `select` 的全量形态**不可用**（改用宿主侧选择器），`children`/`siblings`
> 只能在 `TIER_B_NODE_LIMIT` 内用，其余 9 个可用。**逐条见 §3.12 的 Tier B 表**。

```python
doc.root() -> NodeView
doc.get(node_id: str) -> NodeView | None
doc.exists(node_id: str) -> bool
doc.select(kind=None, *, id=None, props=None, within=None, limit=None) -> list[NodeView]
doc.children(parent_id: str, kind=None) -> list[NodeView]
doc.parent(node_id: str) -> NodeView | None
doc.ancestors(node_id: str) -> list[NodeView]
doc.siblings(node_id: str, include_self=False) -> list[NodeView]
doc.text(node_id: str, deep=False) -> str
doc.count(kind=None) -> int
doc.nearest(node_id: str, kind) -> NodeView | None
doc.info() -> DocInfo
```

**逐条语义（写死，避免实现时各理解一套）**：

| 方法 | 语义要点 |
|---|---|
| `root()` | 返回 `kind == "Document"` 的唯一根；文档没有根时抛 `MT-7010 doc_malformed`（不返回空壳） |
| `get` | 不存在返回 `None`；**不抛异常**（查询不到是正常结果） |
| `exists` | 等价于 `get(id) is not None`，但允许宿主走索引（O(1)） |
| `select` | `kind` 可为 `str` 或 `list[str]`（`None` = 全部）；`id` 给定时等价 `get`；`props` 是**子集匹配**（不是精确相等），键不存在即不匹配；`within` 限定子树（含自身）；`limit` 截断（`None` = 不限）；**顺序恒为文档顺序**（宿主按 `nodes` 下标升序返回，不按 `kind` 分组） |
| `children` | 只回**直接子节点**，按 `index` 升序；`kind` 过滤同上 |
| `parent` | 根的父为 `None` |
| `ancestors` | 由近及远（父、祖父、…、根）；**不含自身** |
| `siblings` | 同一父下的兄弟；`include_self=True` 时含自身且保持文档顺序 |
| `text` | `deep=False` 返回节点自身 `text`；`deep=True` 返回**含全部后代**的文本，用 `\n` 连接非空叶子（**不用空格**——空格会把段落焊成一行，见下） |
| `count` | `kind is None` 时为节点总数（= `len(doc.select())`） |
| `nearest` | 自身命中即返回自身；否则向上找第一个 `kind`；到根不命中返回 `None`。用于"题号往上看最近的 `ExerciseSet`" |
| `info()` | `DocInfo{format_version:int, node_count:int, path:str|None, dirty:bool, capabilities:frozenset[str]}` |

> **`text(deep=True)` 为什么用 `\n` 而不是空格**：引擎排版侧聚合子节点文本用的是空格
> （`layout.rs:328-337`），那是**排版语义**；插件侧拿到的是**结构语义**，用空格会让
> "第 1 段 第 2 段"不可再分。两者不许混用——插件要的是段落边界。

### 3.2 遍历 —— `doc.read` 权限，**3 个**

> **Tier B（鸿蒙）**：`walk` 的**全树**形态不可用（2363 次跨界，wasmi 上数十秒）——改用宿主侧选择器或规则；
> `path`/`index_path` 可用（返回树深量级的列表）。**逐条见 §3.12 的 Tier B 表**。

```python
doc.walk(start=None, kind=None, order="pre") -> Iterator[NodeView]
doc.path(node_id: str) -> list[str]                          # 根→父（不含自身）
doc.index_path(node_id: str) -> list[int]                    # 兄弟序号路径，根处为 []
```

| 方法 | 语义要点 |
|---|---|
| `walk` | `order="pre"` 前序（父子孙），`"post"` 后序（子孙父），`"flat"` 直接按 `nodes` 顺序；`start` 为起点子树根，`None` = 整树。**迭代过程对文档的写操作会导致迭代器失效**（宿主检测到文档版本号变化即抛 `MT-7011 iteration_invalidated`），不静默跳过 |
| `path` | 用于打印"你在哪"；`path(root())` = `[]` |
| `index_path` | 用于稳定比较两处位置的先后（`<` 元组比较），不依赖 id 字典序 |

### 3.3 写入 —— `doc.write` 权限，**9 个**

> **Tier B（鸿蒙）**：9 个都可用；只有 `insert_many` 受 `TIER_B_NODE_LIMIT` 限制（>128 请拆事务或改 Tier A/C）。
> 子树删除/深拷贝/环检测都在宿主侧做，插件只给 id。**逐条见 §3.12 的 Tier B 表**。

```python
doc.insert(parent_id: str, index: int, node: NodeSpec) -> str
doc.insert_many(parent_id: str, index: int, nodes: list[NodeSpec]) -> list[str]
doc.update(node_id: str, *, text=None, props=None) -> None
doc.set_props(node_id: str, key: str, value: str) -> None
doc.remove_props(node_id: str, keys: list[str]) -> None
doc.delete(node_id: str, *, cascade=True) -> int
doc.move(node_id: str, new_parent_id: str, index: int) -> None
doc.duplicate(node_id: str, *, deep=True) -> str
doc.replace_text(node_id: str, old: str, new: str, count=1) -> int
```

**`NodeSpec`（插件构造新节点时唯一允许的入参形态）**：

```python
class NodeSpec:
    kind: str                        # 必填；未知 kind 允许（引擎按 unknown 保留）
    text: str = ""                   # 叶子内容
    props: dict[str, str] = {}       # 需属性通道（§3.13），否则 MT-7012
    children: list[NodeSpec] = []    # 深拷贝进文档；不许共享引用
    id: str | None = None            # 分配规则见下；显式给出时必须全局唯一且符合 ^[a-z]+-\d{4}$
```

**id 分配规则（`[规格要求]`，实现处：`matia-plugin` 的 id 分配器）**：

1. 缺省（`id=None`）→ 宿主按 `kind` 前缀 + 全局单调序号分配，格式 `前缀-4位序号`（与现有 `doc-0001`/`par-0004` 同构，
   `doc/mod.rs:11` 的约定）；前缀表由 `kind` 映射，**与 `bench/` 语料一致**（`Paragraph→par`、`Exercise→ex`、`Heading→h`、`TableCell→tcell` …），
   未登记的 `kind` 取 `kind` 小写前 3 个合法字母。
2. **4 位序号用尽（> 9999）→ 扩到 5 位**，且**不回退**（不能在删除后用空出来的号，否则引用会串）。
3. 插件给的显式 id 必须先过 `exists()` 与正则，重复/越界 → `MT-7013 duplicate_id`。

**逐条语义**：

| 方法 | 语义要点 |
|---|---|
| `insert` | `index` 是**兄弟序号**（0 基，`index == len(children)` 表示追加），**不是 flat 下标**。`index` 越界（`<0` 或 `> len`）→ `MT-7014 index_out_of_range`。返回新 id。**v1 只允许 `index == len(children)`**（追加），原因与解禁条件见 §3.14 |
| `insert_many` | 原子批量插入，返回 id 列表（与入参同序）；任一失败整批回滚 |
| `update` | `text`/`props` 都可为 `None`（表示"这个字段不动"）；两者都 `None` 是**空操作**且不产生 patch（避免污染撤销栈） |
| `set_props`/`remove_props` | AGENTS.md H4 点名的命令式属性写接口；依赖属性通道 |
| `delete` | `cascade=True` 删整棵子树，返回删除节点数（含自身）；`cascade=False` 时若有子节点 → `MT-7015 has_children`（不静默"删父留孤儿子"） |
| `move` | 同文档内移动；`new_parent_id` 是自己或自己的后代 → `MT-7016 cycle`（**必须检测**，否则 a 环会让 layout 无限递归） |
| `duplicate` | 深拷贝自己（含子树）到同一父的下一个兄弟位置，返回新 id；子树内 id 全部重新分配，**不做 id 引用重写**（引用重写是语义决策，属插件自己的事——见示例 1） |
| `replace_text` | 在节点自身 `text` 里替换前 `count` 处（`count=0` = 全部），返回替换次数。**不跨节点**（跨节点替换是 `select` 的事） |

> **事务内的可见性（读己之写）**：一次事务里 `insert` 之后立刻 `select`，必须能查到新节点。
> 实现要求：宿主在事务开始时克隆一份工作树（b1 实测 301,153 B / 克隆一次可接受），
> 事务内所有读走工作树，`commit` 时用 `Patch::from_diff(before, working)` 算一次 diff；`rollback` 直接丢弃工作树。

### 3.4 选区 —— 读 `doc.read`，写 `ui.selection`，**6 个（`doc` 上 1 个属性 + `Selection` 上 5 个方法）**

```python
ctx.selection -> Selection | None          # 无选区/不在编辑器上下文时为 None

class Selection:
    def text(self) -> str
    def nodes(self) -> list[NodeView]       # 与选区相交的块级节点（文档顺序）
    def expand_to(self, kind: str) -> Selection   # 扩展到最近的祖先 kind（如"选中整题"）
    def collapse(self, to="start") -> None         # "start" | "end"
    def replace(self, text: str) -> None           # 等价 delete + insert(text)，一次事务
```

| 要点 | 规格 |
|---|---|
| 选区不可用 | 无 GUI（CLI 导出、批处理）时恒为 `None`；**插件必须处理 None**，不许假设有 GUI |
| 选区的坐标 | 选区**只暴露块级粒度**（`nodes()` 返回节点）与纯文本（`text()`）。**不给字符偏移**——字符偏移是 layout 层的簇下标（`engine-capability-spec.md` §3.3 的 cluster 语义），插件拿它一定会错位 |
| `replace` | 写操作，需要 `doc.write` **且** `ui.selection` 两个权限；只替换选中节点的 `text`，不做富文本重排 |
| 只读钩子里 | 任何 `Selection` 写方法 → `MT-7017 readonly_hook`（§4.1 的 S1/S3 状态） |

### 3.5 事务与撤销边界 —— `doc.write` 权限，**5 个**

> **Tier B（鸿蒙）**：`doc.*` 里的 3 个（`transaction`/`undo_label`/`history_depth`）都可用——
> 事务边界与 diff 本来就在宿主侧算（§3.5 R1/R2），Tier B 只是把命令送进来。
> 另 2 个（`ctx.commit`/`ctx.rollback`）是 `Context` 上的，同理可用。**逐条见 §3.12 的 Tier B 表**。

```python
doc.transaction(label=None) -> Context      # 上下文管理器：with doc.transaction("重编号") as tx: ...
doc.undo_label() -> str | None              # 最近一次可撤销操作的标签（给 UI 显示"撤销 重编号"）
doc.history_depth() -> int                  # 当前会话的可撤销步数（含插件桶）
ctx.commit() -> None                        # 提前提交（with 退出时也会自动提交）
ctx.rollback() -> None                      # 丢弃本事务全部改动
ctx.mark_undo_boundary(label: str) -> None  # 在事务内切一刀：之前/之后成为两步撤销
```

**撤销边界规格（这是插件最容易做坏的地方）**：

| 规则 | 内容 |
|---|---|
| R1 | 宿主为**每次钩子调用**开一个隐式事务；插件显式 `doc.transaction()` 是**嵌套**（内层提交并入外层，不产生额外 patch） |
| R2 | 一次事务 = **一个 `Patch`**，`source = PatchSource::Plugin(plugin_id)`，由宿主算 diff（`engine-capability-spec.md` §9.3 坑 3） |
| R3 | 事务**失败/超时/崩溃** → 工作树丢弃，`Tree` 与调用前逐字段相等，`UndoStack` 深度不变（判据 `test_plugin_txn_rolls_back_on_crash`，`[待实现]`） |
| R4 | 连续击键合并（`MERGE_WINDOW_MS=500`）**不适用于插件**：插件 patch 一律不合并（插件一次调用就是一次语义操作） |
| R5 | 一次事务的 patch 字节超 `MAX_PLUGIN_PATCH_BYTES`（**规格要求：8 MiB**，取 `MAX_UNDO_BYTES` 的 1/8）→ 拒绝提交并回滚，报 `MT-7018 patch_too_large`。理由：撤销栈预算是全局的（64 MiB），一个插件不能吃掉 1/4 以上 |
| R6 | 插件**不许**清空/裁剪撤销栈（无此 API）；`mark_undo_boundary` 只切分自己那一步 |

### 3.6 上下文 `Context` —— 只读，**9 个成员**

```python
ctx.doc -> Document                     # 当前文档 API 句柄
ctx.plugin_id -> str
ctx.hook -> str                         # "before_export" 等，钩子内才有值
ctx.chapter -> str                      # 当前"章"的编号标签（见下）
ctx.selection -> Selection | None
ctx.locale -> str                       # BCP-47，如 "zh-Hans"
ctx.now_utc -> datetime                 # 宿主冻结的时间（确定性，见 §7.6）
ctx.argv -> Mapping[str, str]           # 命令参数（on_command 才有）
ctx.log(level, msg) -> None             # level ∈ {"debug","info","warn","error"}；进插件日志，不进 UI 弹窗
```

**`ctx.chapter` 的精确定义**（ADR-0019 的示例直接用了它，必须写死，否则每个插件各算一套）：

1. 取当前选区（无选区则取 `ctx.hook` 的锚点，再没有则取文档第一个节点）向上找最近的 `Chapter`；
2. 没有 `Chapter` 时，向上找最近的 `Heading`，取其**编号标签**：优先 `props["numbering"]`，
   其次从文本前缀里解析 `第X章`/`X.`/`一、`（正则固定，写进实现）；
3. 都没有 → 返回 `""`（空串，**不是 None**，避免插件到处判空）；
4. 附录章节：`props["appendix"] == "true"` 时返回 `A`/`B`…（按附录出现顺序）。

### 3.7 导出 —— `export.*` 权限，**5 个**

```python
ctx.export_job -> ExportJob | None         # 导出钩子内才有值

class ExportJob:
    format: str                            # "pdf" | "svg" | "html" | 插件自定义 id
    target_path: str                       # 宿主已解析的沙箱内路径（fs.write 才可读）
    pages() -> list[PageInfo]              # 只读版面摘要，不暴露字形坐标
    write_bytes(data: bytes) -> None       # 需要 fs.write；原子写（先写 .tmp 再 rename）
    write_text(text: str, encoding="utf-8") -> None
```

| 要点 | 规格 |
|---|---|
| 不给 `ExporterId` | 插件**不进** `Registry`、不分配 `ExporterId`（STD-A09 澄清 + `engine-capability-spec.md` §9.4）；判据 `grep -c 'ExporterId' crates/matia-plugin/` = 0 |
| `pages()` 的形状 | `PageInfo{index:int, width_milli:int, height_milli:int, block_ids:list[str], glyph_count:int}`——**只到"哪块落在哪页"**，不给坐标（给了就等于给了几何，见 §4.5 红线） |
| 自定义格式 | 插件钩子内**自己写文件**并返回 `PluginExportResult(done=True, path=...)`；宿主不接管内容 |
| 原子性 | `write_bytes` 必须原子（`.tmp` + `rename`），失败不得留下半个文件（判据：故意在一次写中抛异常，目标路径不存在） |

### 3.8 文件系统 —— `fs.read` / `fs.write` 权限，**5 个**

```python
fs.read_text(path, encoding="utf-8") -> str
fs.read_bytes(path) -> bytes
fs.list_dir(path) -> list[DirEntry]        # DirEntry{name, is_dir, size}
fs.exists(path) -> bool
fs.write_text(path, text, *, encoding="utf-8", atomic=True) -> None
```

**路径沙箱（拦截点见 `plugin-security.md` §2.3，本文只定语义）**：

1. 允许的根：`PLUGIN_DATA_DIR/<plugin_id>/`（插件私有，读写）、`DOC_DIR/`（当前文档所在目录，读）、
   用户经 `ui.open_dialog()`/`save_dialog()` **显式选中的**单个路径（一次性授权，事务结束失效）。
2. 相对路径一律相对 `PLUGIN_DATA_DIR/<plugin_id>/` 解析，**不相对进程 cwd**（cwd 是不可控的）。
3. 符号链接：解析后必须仍在允许根内；**解析与使用之间必须用同一个已打开的 fd**（防 TOCTOU，见安全 §2.3）。
4. `..` 越界、绝对路径越界、Windows 盘符/UNC 越界 → `MT-7019 path_denied`。

### 3.9 网络 —— `net` 权限，**1 个方法 + 1 个返回类型**

```python
net.http(method, url, *, headers=None, body=None, timeout_s=10, max_bytes=8*1024*1024) -> Response

class Response:
    status: int
    headers: Mapping[str, str]
    body: bytes
    def json(self) -> Any        # 解析失败抛 ValueError（不返回 None）
    def text(self) -> str
```

| 要点 | 规格 |
|---|---|
| 默认策略 | **v1 默认不开放 `net`**：市场插件申请 `net` 必须人工审核 + 用户二次确认（安全文档 §3.2） |
| 出网路径 | 一律经宿主的 **egress 代理**（`127.0.0.1:<动态端口>`），插件进程本身被 OS 沙箱禁止直连（安全 §2.4） |
| 允许的主机 | `plugin.toml` 的 `net_allow = ["api.example.com"]`，**逐主机**授权；通配符只允许 `*.example.com` 一级 |
| 超时 | 两道：`timeout_s`（连接+读）与钩子总 deadline；后者先到先杀进程 |
| 上限 | `max_bytes` 默认 8 MiB，超限抛 `MT-7020 response_too_large`（**流式截断，不 OOM**） |
| 不许做的事 | 监听端口、UDP、raw socket、DNS 任意解析（安全 §3.2） |

### 3.10 UI 扩展 —— `ui.*` 权限，**9 个**

```python
ui.register_command(spec: CommandSpec) -> None
ui.menu(item: MenuSpec) -> None
ui.toolbar(btn: ToolbarSpec) -> None
ui.status_item(spec: StatusSpec) -> None
ui.panel(spec: PanelSpec) -> PanelHandle
panel.update(descriptor: Descriptor) -> None     # 面板内容刷新
ui.dialog(spec: DialogSpec) -> dict              # 模态，返回用户选择
ui.notify(text, level="info") -> None            # 应用内通知
ui.open_dialog(kind="open_file", filters=None) -> str | None   # 系统文件选择器（拿一次性路径授权）
```

详细字段与"双方消费"的实现见 §8。**这 9 个方法的权限粒度在安全文档 §2.1 里逐条列出**
（`ui.menu`/`ui.toolbar`/`ui.panel`/`ui.status`/`ui.dialog`/`ui.notification`/`ui.command`/`ui.selection`/`ui.picker`）。

### 3.11 插件元信息与设置 —— 无权限（作用域自带），**4 个**

```python
matia.api_version() -> str                  # 宿主 API 版本，如 "1.0"
matia.capabilities() -> frozenset[str]      # 见 §3.13
matia.data_dir() -> str                     # 插件私有目录绝对路径
matia.settings.get(key, default=None) / .set(key, value)   # 落 PLUGIN_DATA_DIR/<id>/settings.json
```

### 3.12 计数与权限矩阵（**这是任务要的分类计数**）

| 分类 | 数量 | 方法 |
|---|---|---|
| **只读查询** | **12** | `root` `get` `exists` `select` `children` `parent` `ancestors` `siblings` `text` `count` `nearest` `info` |
| **遍历** | **3** | `walk` `path` `index_path` |
| **写入** | **9** | `insert` `insert_many` `update` `set_props` `remove_props` `delete` `move` `duplicate` `replace_text` |
| **选区** | **6** | `ctx.selection` + `Selection.{text,nodes,expand_to,collapse,replace}` |
| **事务/撤销** | **5** | `transaction` `undo_label` `history_depth` `commit` `rollback`（另 `mark_undo_boundary` 记在 `Context` 上） |
| **上下文** | **9** | `doc` `plugin_id` `hook` `chapter` `selection` `locale` `now_utc` `argv` `log` |
| **导出** | **5** | `export_job` + `ExportJob.{format,target_path,pages,write_bytes,write_text}` |
| **文件系统** | **5** | `read_text` `read_bytes` `list_dir` `exists` `write_text` |
| **网络** | **1** | `net.http`（返回值是 `Response`，5 个成员：`status` `headers` `body` `json()` `text()`；类型成员不计入方法数） |
| **UI** | **9** | `register_command` `menu` `toolbar` `status_item` `panel` `panel.update` `dialog` `notify` `open_dialog` |
| **元信息/设置** | **4** | `api_version` `capabilities` `data_dir` `settings.get/set` |
| **合计** | **68** | 其中"真正的 `doc.*` 方法" = 12 读 + 3 遍历 + 9 写 + `transaction`/`undo_label`/`history_depth` = **27 个** |

> **口径说明**：**68** 是"插件可见的 API 面"总数（含 `Context`/`Selection`/`ExportJob` 的成员）。
> 如果只数 `doc.*` 命名空间下的方法，是 **27 个**（12 读 + 3 遍历 + 9 写 + `transaction` + `undo_label` + `history_depth`）。
> 两个数字都给，因为"文档 API 有几个方法"这句问法本身有歧义；**报数时必须带口径**。

**Tier B（鸿蒙）逐条可用性 —— 27 个 `doc.*` 一个不漏（规则正文见 §3.15）**

> 依据 [ADR-0021](../adr/0021-plugin-runtime-architecture.md) §6.1 的三条硬约束。
> 三档的含义：
> **可用** = 单次调用的搬运量与文档规模无关，2000 ms 预算吃得下；
> **有条件** = 只在规模上限内可用，超限即 `MT-7034 tier_b_bulk`（`TIER_B_NODE_LIMIT = 128`，推导见 §3.15）；
> **不可用** = 机制性（§6.1-1 禁止数据加工）→ **必须改用宿主侧选择器，或把该插件降级到 Tier C / 只在桌面跑**。

| # | 方法 | Tier B | 为什么 / Tier B 里该怎么写 |
|---|---|---|---|
| 1 | `root` | **可用** | 1 个 `NodeView`，与文档规模无关 |
| 2 | `get` | **可用** | 1 个 `NodeView`；`exists` 走宿主索引时是 O(1) |
| 3 | `exists` | **可用** | 只回 `bool`，数据不离开宿主 |
| 4 | `select` | **不可用（全量形态）**<br>有条件（`limit ≤ 128`） | **b1 实测 2363 节点**：全量 `select` 就是"整篇文档搬进 Python"，正是 §6.1-1 禁止的那件事。**Tier B 里应改用宿主侧选择器**（`matia.compute.select(...)`，谓词留在 Rust 侧，只回命中的 id 列表） |
| 5 | `children` | **有条件**（≤128） | 直接子节点列表；宽父节点（一章 300 段）会超限 → 改用宿主侧选择器 |
| 6 | `parent` | **可用** | 1 个 `NodeView` |
| 7 | `ancestors` | **可用** | 规模 = 树深（b1 个位数量级），天然在预算内 |
| 8 | `siblings` | **有条件**（≤128） | 兄弟数与文档规模相关，宽父节点同 `children` |
| 9 | `text` | **可用**（`deep=False`）<br>**不可用**（`deep=True`） | `deep=True` 会把**整棵子树**文本拼成一个 str 搬过来（b1 全文 301 KB）——这是数据加工。要全文统计，用宿主侧 `matia.compute` |
| 10 | `count` | **可用** | 只回 `int`；计数在宿主侧算（这正是 §6.1-1 说的"让宿主干活"） |
| 11 | `nearest` | **可用** | 1 个 `NodeView`，向上找在宿主侧 |
| 12 | `info` | **可用** | 5 个小字段的 `DocInfo` |
| 13 | `walk` | **不可用（全树）**<br>有条件（`start`+`kind`+`limit ≤ 128`） | 全树前序 = 2363 次跨界，wasmi 上实测单价 11.6 ms/节点 → 数十秒。**Tier B 里应改用宿主侧选择器/规则**，别在 Python 里 for 循环遍历文档 |
| 14 | `path` | **可用** | 返回 id 列表（树深量级） |
| 15 | `index_path` | **可用** | 返回整数列表（树深量级） |
| 16 | `insert` | **可用** | 单节点写入；重活在宿主的工作树上做 |
| 17 | `insert_many` | **有条件**（≤128） | 批量构造新节点 = 数据加工入口；>128 请拆成多次事务或改 Tier A/C |
| 18 | `update` | **可用** | 单节点文本/属性 |
| 19 | `set_props` | **可用** | 单节点单键（另有 §3.13 的能力探测） |
| 20 | `remove_props` | **可用** | 同上 |
| 21 | `delete` | **可用** | `cascade` 的子树删除在宿主侧做，插件只给 id |
| 22 | `move` | **可用** | 环检测在宿主侧做 |
| 23 | `duplicate` | **可用** | 深拷贝在宿主侧做，插件只拿新 id |
| 24 | `replace_text` | **可用** | 单节点内替换 |
| 25 | `transaction` | **可用** | 事务边界本来就在宿主（§3.5 R1/R2） |
| 26 | `undo_label` | **可用** | 只回标签字符串 |
| 27 | `history_depth` | **可用** | 只回整数 |

**计数（报数时带这一行）**：**27 个里 Tier B 机制性不可用的有 3 个方法 / 3 个形态**
——`doc.select`（全量）、`doc.walk`（全树）、`doc.text(deep=True)`（每个方法各只有一种禁用形态，其余形态仍可用）；
**另有 3 个方法只能受限使用**（`children` / `siblings` / `insert_many`，必须 ≤ `TIER_B_NODE_LIMIT`）；
其余 **21 个**完全可用。**这三个"不可用"全都在说同一件事：不要让 Python 侧拿到整篇文档。**

**权限矩阵（`doc.read` 是最低门槛；每个方法标注额外权限）**：

| 分类 | 所需权限 |
|---|---|
| 只读查询 / 遍历 / `info` | `doc.read` |
| 写入 9 个 | `doc.read` + `doc.write` |
| `Selection` 读 | `doc.read` |
| `Selection.collapse/replace` | + `ui.selection`（`replace` 还要 `doc.write`） |
| 事务 5 个（`transaction`/`undo_label`/`history_depth`/`commit`/`rollback`） | `doc.write`（`undo_label`/`history_depth` 只读，也要 `doc.read`） |
| `export_job` / `ExportJob.pages` | `export.read` |
| `ExportJob.write_*` | `export.read` + `fs.write` |
| `fs.*` | 对应 `fs.read` / `fs.write` |
| `net.http` | `net`（且 `net_allow` 非空） |
| UI 9 个 | 见安全文档 §2.1 的逐项映射 |
| 元信息/设置 | 无 |

### 3.13 属性通道（P1 / S-08）：三个选项、代价、推荐

**事实**：`Node` 没有 props（PS-E2），而 `mta-spec` §3 承诺保留 props，ADR-0019 的示例直接用了它。
插件侧有 4 个 API 依赖它：`select(props=…)`、`update(props=…)`、`set_props`、`remove_props`，以及 `NodeView.props`。

| 选项 | 做法 | 代价 | 收益 |
|---|---|---|---|
| **A（推荐）** | `Node` 加 `props: BTreeMap<String,String>` + `content.canonical` 加第 6 列（转义规则同 `text`），`format_version: 3 → 4` | ① 格式版本 +1：可读范围按 `当前−2` 变成 `2..=4`，**v1 文档被拒读**（STD-D03/D04 的测试要跟着改）；② `Node` 尺寸 +24 B，`NodeEdit::bytes()` 要把 props 计入 → 撤销栈预算按"节点数 × 24 B"上升（b1 2363 节点 ≈ +55 KiB/整树，**单步 patch 仍远小于 1 MiB**）；③ 需 ADR（格式变更走 §30 版本矩阵）；④ `content.json` 与 canonical 双表示要同批改 | 单一真源；`Heading.level`/`TableCell.colspan`/`Link.href`/题号全部到位；S-08/TD-13/P1 三处债务一起还 |
| B | 侧表：容器内新增可选条目 `props.json`（`{node_id: {k: v}}`），`Node`/canonical 不动 | ① 两份真源：删节点/复制节点/导入时侧表必须跟着维护，**漏一处就是幽灵属性**；② `Patch::from_diff` 只看 `Tree` → 必须新增 `Patch` 变体与 `from_diff_with_props`；③ 导出/共享文档时多一个文件要考虑 | 零格式版本变更、零基线影响；可以先上线 |
| C | 用子节点 `Prop{name, value}` 表达 | ① 违反"M2 前不新增节点类型"（STD-R02）；② `select(kind="Prop")` 噪音、`text(deep=True)` 会混入属性值；③ 排版侧虽会丢弃未知 kind，但 `paragraphs_indexed` 的"聚合子节点 text"规则会把属性值**排进正文**（`layout.rs:328-337`） | 不用改格式 |

**推荐 A，但排期上分层**：

1. **v1（本文对应的版本）**：`matia.capabilities()` **不含** `"doc.props"`；属性相关 4 个 API 调用时抛
   `MT-7012 props_channel_absent`（错误文案里点明"等 P1 / S-08"）。`NodeView.props` 恒为只读空映射。
   **这不是"待定"，是已决定的降级行为**——因为 P1 是文档模型的活（`engine-capability-spec.md` §9.7 已把 46 人日
   单列且注明"不含 P1"）。
2. **v1.1**：P1 落地（走 ADR + format v4），`capabilities()` 增加 `"doc.props"`，4 个 API 同批解禁。
3. **插件侧写法不受影响**：`plugin-examples.md` 的 3 个示例**全部不依赖 props**（§11.1 说明为什么这可行）。

### 3.14 `insert` 的中间插入：为什么 v1 只允许追加，以及解禁条件

**问题（实测）**：`Patch::from_diff` 是位置 diff。b1（2363 节点）在 flat 位置 5 插 1 个节点 → **2359 条 edit / 1.21 MiB**
（PS-E7），直接打穿 `test_undo_memory_is_bounded_per_patch` 的 `< 1 MiB` 与"不随文档规模增长"两条断言。

| 选项 | 做法 | 代价 | 评价 |
|---|---|---|---|
| **X** | 保持位置 diff，接受 O(n) patch | 2363 节点的书插一段 → 1.21 MiB；6000 节点 → ~3 MiB；**每次中间插入都逼近 8 MiB 的 R5 上限**，撤销栈 64 MiB 只能存 ~8 步 | ❌ 不可接受：这是"改一题全乱"的反面——"改一题卡三秒" |
| **Y** | 追加语义（v1 就这样）：`insert` 只允许 `index == len(children)` | 插件要"插在第 3 题后面"得自己 `duplicate` 尾部节点再 `move`… 而 `move` 也是结构操作，同样 O(n) | ⚠️ 可用但别扭 |
| **Z（推荐）** | `Patch` 加**结构性 edit**：`Edit::{Set{index,node}, Insert{at,subtree}, Remove{at,count}, Move{from,to,count}}`；`apply_patch` 逐变体处理；`Insert` 里的子树节点 `parent` 用**相对下标**存（`parent_abs = at + rel`），回放时自动复原 | ① `undo.rs` 从 428 行涨到 ~520 行；② 现有 4 条 undo 测试必须继续绿（它们只覆盖 `Set`）；③ 需要新的 `test_undo_structural_insert_is_o1`（插 1 个节点 → `edits.len() == 1`，字节 < 1 KiB，与文档规模无关） | ✅ 中间插入成本降到 O(1)，**顺带把人编辑的"中间粘贴一段"也修好**（今天同样 1.21 MiB） |

**决定**：**Z 是目标态，v1 用 Y 过渡**。理由：Z 改的是 `presenter/undo.rs`（T-32 的同一块租约），
不能与插件引擎并行开工；而 Y 的代价只落在插件作者身上（`insert` 只追加），不会在用户面前暴露正确性问题。
解禁条件写死：**`test_undo_structural_insert_is_o1` 绿 + `undo.rs` 的 4 条既有测试仍绿**，两者缺一不许放开。

### 3.15 Tier B（鸿蒙）限制 —— N1 实测后的三条硬约束（**规格要求，尚未实现**）

> **本节依据**：[ADR-0021](../adr/0021-plugin-runtime-architecture.md) **§6.1**（三条硬约束）、**§6.2**（四个推翻条件的裁决）、
> **§6.3**（fuel 预算）。全部数字来自 **N1 实测**，复跑方法在
> [`plugin-harmony-plan.md`](plugin-harmony-plan.md) §12/§14（HP-E16/E22）。
>
> **本节不描述"已实现"**：`crates/matia-plugin` 不存在，下面每一条都是**规格要求**。

#### 3.15.1 硬约束 1：Tier B **禁止做数据加工**（ADR-0021 §6.1-1）

**测出来的事实**（同一份脚本，2000 节点 json 往返）：

| 运行时 | json 2000 节点往返 | 单价 | 相对桌面 |
|---|---|---|---|
| 桌面 CPython 3.14 | 6.4 ms | 0.0032 ms/节点 | 1× |
| RustPython + wasmtime | 2618–3477 ms | **1.31 ms/节点** | 410–544× |
| RustPython + wasmi（鸿蒙） | **23 139 ms** | **11.57 ms/节点** | **3621×** |

**所以禁掉的是"整篇文档进出 Python"这一类写法**，不是"Python 不能用"：

```python
# ❌ Tier B 禁止（ADR-0021 §6.1-1）：整篇文档搬进 Python 自己加工
data = [{"id": n.id, "text": n.text} for n in doc.walk()]   # 2363 次跨界
s = json.dumps(data)                                        # 纯 Python json → 秒级
totals = {}
for row in json.loads(s): ...                               # wasmi 上 23 s 起

# ✅ Tier B 的写法：**给选择器和规则，让宿主干活**
totals = matia.compute.sum_by(kind="Exercise", key="points", value="score")
```

**三条口径**（一条都不许省）：

1. **整篇文档的 JSON 序列化/反序列化进 Tier B 是禁止的**（不是"不推荐"）。见过的形态包括：
   `json.dumps(doc.walk())`、把 `NodeView` 列表 pickle 进文件再读回、把文档塞进 `sqlite3` 再查。
2. **判断标准是"搬运量"，不是"函数名"**：单次钩子内搬进 Python 的节点数 > `TIER_B_NODE_LIMIT` → 拒绝
   （`MT-7034 tier_b_bulk`，文案："这个插件在移动端不支持这种用法，请用桌面版或声明式规则"）。
3. **数据加工的替代物是宿主侧的 `matia.compute`**（ADR-0021 §2.3：数组运算、分组统计、排序、去重、矩阵基本运算，
   宿主 Rust 实现，四端一致）——**它今天也不存在**，落地任务是 `work-split.md` 的 T-068（8 人日）。

#### 3.15.2 `TIER_B_NODE_LIMIT` 的推导（这个数字怎么来的，别背，能复算）

```
实测单价（§3.15.1 表）：
  桌面 wasmtime  2618 ms ÷ 2000 节点 = 1.31  ms/节点
  鸿蒙 wasmi    23139 ms ÷ 2000 节点 = 11.57 ms/节点
预算（ADR-0021 §6.1-2）：
  桌面 200 ms  ÷ 1.31  = 152 节点
  鸿蒙 2000 ms ÷ 11.57 = 172 节点
取两者较小值 152，再留 ~15% 余量 → TIER_B_NODE_LIMIT = 128
验算：128 × 1.31 = 168 ms  ≤ 200 ms ✔（wasmtime）
      128 × 11.57 = 1.48 s ≤ 2.0 s ✔（wasmi）
```

> **`128` 是"单次调用/单次钩子内累计"的上限**，不是"整篇文档可以有 128 个节点"。
> 一个钩子里调 10 次 `select(limit=128)`，累计 1280 个节点照样超预算——预算按**钩子**记，不按调用记。
>
> **旧推导已作废**：[`plugin-harmony-plan.md`](plugin-harmony-plan.md) §7 曾用"桌面 200 ms ÷ 再除 15×"
> 推出"鸿蒙 ≈ 10 节点"，那一步把**桌面预算**用在了鸿蒙上，与 ADR-0021 §6.1-2 的 2000 ms 冲突。
> **以 ADR-0021 §6.1-2 为准**，改由上式推导（约 172 节点，取 128 留余量）。

#### 3.15.3 硬约束 2：钩子预算显式化（ADR-0021 §6.1-2）

| 平台 | Tier B 运行时 | 钩子预算（**上限**） | 来源 |
|---|---|---|---|
| 桌面 | RustPython + **wasmtime** | **200 ms** | ADR-0021 §6.1-2 |
| 鸿蒙 | RustPython + **wasmi** | **2000 ms** | 同上（wasmi 比 wasmtime 慢 ~15×，实测 `loop` 1027/67） |

**Tier B 的预算与 §4.3 的关系（这条最容易读错，写死）**：

- §4.3 的表是**按钩子**给的，Tier B 与它**取更严的那个**——ADR-0021 §6.1-2 给的是**上限**，不是豁免。
- 直接后果：**打字路径上的钩子（`before_layout` 50 ms / `after_layout` 20 ms / `on_document_change` 10 ms /
  `on_selection_change` 10 ms）在 Tier B 上实际上挂不住**——wasmi 慢 15–180×，10–50 ms 内只能处理几十个节点。
  所以 **Tier B 的推荐钩子是用户主动触发的那些**（`on_command` / `before_export` / `on_save`），
  挂打字路径钩子的插件必须在 `plugin.toml` 里被判为"鸿蒙 unsupported"（§6.3 的安装器判定顺序）。
- 超预算的行为沿用 §4.3/§4.4 的阶梯：**中止本次钩子 → 跳过并计数 → 连续 5 次摘钩 → 提示用户**。
  Tier B 的文案固定为"这个插件在移动端太慢，请用桌面版"（ADR-0021 §6.1-2 原文）。

#### 3.15.4 硬约束 2 的加强项：fuel 指令级预算（ADR-0021 §6.3）

Tier B 的第一道闸不是秒表，是 **wasm 的 fuel**：

| 项 | 规格 |
|---|---|
| 机制 | `wasmtime::Store::set_fuel(n)`（N1 实测：`while True: pass` 的插件直接得到 `wasm trap: all fuel consumed by WebAssembly`） |
| 换算 | 每个钩子按其 200 ms / 2000 ms 预算折算 fuel 配额；配额用完即 trap，**不需要信号、不需要杀进程** |
| 与秒表的关系 | fuel 是**第一道**（确定性、可复现），wall-clock deadline 是**第二道**（兜住宿主侧 I/O 等待）；两道都要有 |
| 鸿蒙侧 | `wasmi` 的 fuel/资源限制等价物在 T-35 落地时钉死（`[待实现]`）；拿不到等价物的兜底是"每次钩子新起 Store" |
| 判据 | 新 `test_tier_b_infinite_loop_is_trapped_by_fuel`（`[待实现]`，work-split T-070） |

#### 3.15.5 硬约束 3：数据密集的插件走 Tier C 或 Tier A（ADR-0021 §6.1-3）

| 插件要干的事 | Tier A（桌面 CPython） | Tier B（鸿蒙 wasm） | Tier C（声明式） |
|---|---|---|---|
| 按规则改文本/编号 | ✅ | ✅ | ✅ |
| 读纯 Python 包（`openpyxl` 纯 py 部分、`six`、`dateutil`） | ✅ | ✅ | ❌（无解释器） |
| 整表统计、分组汇总、排序去重 | ✅ | ❌ → 用 `matia.compute` | ⚠️ 若规则引擎支持聚合算子 |
| 整篇文档进出（导出前全量规范化） | ✅ | ❌ **禁止** | ❌ |
| `numpy`/`pandas`/`lxml` | ✅ | ❌ **机制性**（wasip1 无 `dlopen`） | ❌ |

**安装器的判定顺序**（ADR-0021 §3，逐条可机检）：① 平台支持吗 → 否则拒绝；② 宿主能力（`matia.compute` 等）这一端有吗 →
否则拒绝；③ `python_packages` 能装吗 → 鸿蒙不能 → **若作者提供了 `harmony = "reduced"` 变体就自动选它并告知差异**；
④ 全过才装。**不许"装完再崩"**（§7.5 末段同一条）。

#### 3.15.6 与本文其它小节的索引（改一处必须看另一处）

| 如果你在改 | 必须同时看 | 为什么 |
|---|---|---|
| §3.1/§3.2/§3.3/§3.5 的签名 | §3.12 的 Tier B 表 | 新方法必须给 Tier B 档次，否则 27 个的口径失效 |
| §4.3 的钩子预算 | §3.15.3 | 两者**取更严**，不是各说各的 |
| §7.5 的鸿蒙能力矩阵 | §3.15.1、§3.15.5 | "纯 Python 包 ✅"不等于"能拿它做数据加工" |
| `plugin.toml` 的 `runtime`/`platforms`（§9.2） | §3.15.5 的判定顺序 | 平台矩阵由静态 import 扫描生成，不由作者手填 |

---

## 4. 事件钩子（在哪插进去）

### 4.1 文档状态机（**每个钩子必须回答"此时文档处于什么状态"**）

| 状态 | 名字 | 可读 | 可写 | layout 是否可用 | 说明 |
|---|---|---|---|---|---|
| **S0** | `NO_DOC` | ✗ | ✗ | ✗ | 应用启动/插件启用，还没打开文档 |
| **S1** | `READONLY` | ✓ | ✗ | 看情况（`layout_ready` 字段） | 排版已算完、导出已开始、保存已落盘之后 |
| **S2** | `MUTABLE` | ✓ | ✓（事务内） | ✗（`before_layout` 例外：可用**上一次**的结果，但必须视为陈旧） | 打开后 / 命令执行 / 保存前 / 导出前 |
| **S3** | `FROZEN` | ✓ | ✗（连 props 都不许） | ✓ | 导出写出阶段（防止"导出到一半文档变了"） |

**规则**：任何写调用在 `S1`/`S3` → `MT-7017 readonly_hook`；
在 `S0` 调用任何 `doc.*` → `MT-7021 no_document`。**错误必须带钩子名**（`detail` = `hook=after_layout state=READONLY`），
否则插件作者无法定位（STD-A15 允许 `detail` 放字段名与数值）。

### 4.2 钩子表（11 个）

| 钩子 | 时机 | 文档状态 | 能做什么 | 不能做什么 | 通道/超时 |
|---|---|---|---|---|---|
| **`on_load`** | 插件被启用（应用启动或用户启用），**无文档** | S0 | 读配置、`ui.register_command`、`ui.menu`、建缓存目录 | 任何 `doc.*`（`MT-7021`）；读 layout；`net`（避免启动即联网） | 进程内·**一次性**·2 s |
| **`on_unload`** | 插件被禁用/应用退出 | S1 | 落盘设置、关连接、`panel.update` 收尾 | 写文档（`MT-7017`）；阻塞退出 | 进程内·2 s |
| **`on_open`** | `.mta` 解析成功、特性门通过、**首次排版之前** | **S2** | 读全文、补节点、规范化编号、`select` 大范围 | 读 layout（还没排）；`export.*`；递归 `on_open` | worker 进程·5 s |
| **`on_save`** | 用户保存**之前**（写盘前最后机会） | **S2** | 改文本/插入节点/规范化；改动**同时**进 `.mta` 与撤销栈 | 触发保存（重入）；改名/改路径 | worker 进程·**2 s**（保存是用户主动动作，超过 300 ms 就出进度条；5 s 的冻结不可接受） |
| **`before_layout`** | 每次排版**之前**（含每次重排，打字也会触发） | **S2**（但 layout 结果是陈旧的） | 修文本、补节点（**改动会参与本次排版**） | 改几何（`PageSetup`）；读"本次"结果；`fs.write`/`net`/`exec`（默认禁止，见下） | **进程内**·预算 50 ms（见 §4.3） |
| **`after_layout`** | 排版**完成后** | **S1** | 读 `layout.pages()` 摘要、算统计、`panel.update`、`notify` | **改文档**（`MT-7017`）；**改几何**（红线，§4.5）；写文件 | 进程内·预算 20 ms |
| **`before_export`** | 用户/脚本发起导出，**渲染前** | **S2** | 改文档（编号、参考文献、目录）、读全文、`fs.read`、`net`（若授权） | 改 `PageSetup`；递归导出；`ctx.chapter` 之外依赖 GUI 的东西（CLI 下无选区） | worker 进程·5 s |
| **`after_export`** | 文件**已写出** | **S1** | 读统计、写日志、`notify`、`fs.write`（写旁路报告） | 改文档（改动进不了已写出的文件 → 会误导用户）；删文件 | worker 进程·5 s |
| **`on_command`** | 插件命令被触发（菜单/工具栏/命令面板/脚本） | **S2** | 任意文档读写在事务内、`ui.dialog`、`ctx.argv` | 重入同名命令；`ui.dialog` 里再开 `ui.dialog`（嵌套模态禁止） | worker 进程·5 s |
| **`on_document_change`** | 文档**语义变化**后（节流，**不是每次击键**） | **S1** | 读文档、更新面板、写缓存 | 写文档（会形成回环：改 → 触发 → 改）；`net` | 进程内·预算 10 ms，**节流 200 ms** |
| **`on_selection_change`** | 选区变化（节流） | **S1** | 读选区/文档、更新面板 | 改选区（`ui.selection` 写；会造成回环）、改文档 | 进程内·预算 10 ms，节流 100 ms |

**11 个钩子的注册方式**（`plugin.toml`，见 §9.2）：`[hooks] on_open = "main:on_open"`，
每项是 `模块:函数`；一个钩子只能注册一个函数（多插件串联靠钩子顺序，见 §4.4）。

### 4.3 钩子的执行通道与预算（**这是"插件卡住 = 界面卡住"的正面回答**）

| 通道 | 哪些钩子 | 为什么 | 超时语义 |
|---|---|---|---|
| **worker 进程**（默认） | `on_open` `on_save` `before_export` `after_export` `on_command` | 可能重活（读 Excel、请求网络）；**必须可被硬杀** | 超时 → kill 进程 → 事务回滚 → 提示（§5.5） |
| **进程内（宿主线程池）** | `before_layout` `after_layout` `on_document_change` `on_selection_change` | 每次打字都会触发；一次 RPC 往返（~0.1–1 ms）+ 进程调度会把 30 ms/页的预算吃穿 | 超时 → **只跳过本次并计数**，不清进程；连续 5 次超时 → 自动降级为"不在本钩子上调用该插件"并提示 |

> **`before_layout` 的预算为什么是 50 ms**：`layout` 实测 0.29 ms/页（`engine-capability-spec.md` E-4），
> 预算 30 ms/页；一个"修改文本"的钩子如果吃掉 50 ms，就已经比排版本身贵 170 倍。
> 所以规格要求：**`before_layout` 里禁止 `fs.*`/`net`/`exec`/`select()` 全表扫描**（宿主拒绝时抛 `MT-7022 hook_budget`），
> 只允许"按已知 id 集合做 O(小) 次 update"。

### 4.4 钩子失败策略（**每一项都有用户可见后果**）

| 情形 | 宿主行为 | 用户看到 |
|---|---|---|
| 钩子抛异常（Python `Exception`） | 记录 traceback（截断 8 KiB）→ 回滚事务 → 该钩子本次跳过 | 状态栏一条 `插件 X 在 before_export 出错（MT-7005）`，可点开看详情 |
| 超时（worker） | `SIGTERM` → 2 s → `SIGKILL`；回滚；**熔断计数 +1** | `插件 X 超时已终止（MT-7004）`，导出继续（用未修改的文档） |
| 超时（进程内钩子） | 仅跳过本次 + 计数；5 次连续 → 摘掉该钩子 | 一次提示，之后静默（避免每次打字弹窗） |
| 崩溃（进程异常退出 / 信号） | 回滚 + 熔断计数 +1；**文档不受影响** | `插件 X 崩溃（MT-7005）`，可选"禁用该插件" |
| 熔断（同一插件 10 分钟内 3 次故障） | 该插件**本轮禁用**，不再自动重启 | 插件面板里显示"已暂停（连续故障）"，带"重试"按钮 |
| 事务被拒（越权/过大/环） | 回滚，返回错误码 | 同异常 |

### 4.5 `after_layout` 的红线（引用 `engine-capability-spec.md` §9.2.2，此处只写插件侧措辞）

- **不许改几何**：`after_layout` 只能在**注解通道**里返回 `LayerAnnotations{highlights, warnings}`。
  一旦允许改 `GlyphBox` 坐标，PDF/SVG/HTML 三形态同源（STD-T03）当场失效——三个渲染器吃的是同一份 `LayoutResult`。
- **插件侧表现**：`ExportJob.pages()` 只给 `block_ids`/`glyph_count`，**不给坐标**（§3.7）。
  想改版面 → 改文档 + 触发重排，而不是 patch 结果。
- 判据（`[待实现]`）：`test_layout_hook_cannot_change_geometry`、
  `test_layout_hook_annotations_do_not_break_exports`。

---

## 5. 运行时隔离（本文最关键的一节）

### 5.1 三个方案的正面对比（代价用本仓库实测数字，不用"一般来说"）

| 维度 | A 主线程 + GIL | B 独立线程 + 通道 | **C 独立进程（选它）** |
|---|---|---|---|
| 插件卡死 | **界面直接卡死**（无法挽回） | 界面不卡，但**杀不掉**：Rust 无安全线程终止；`PyThreadState_SetAsyncExc` 只在字节码边界生效，**C 扩展里的阻塞（`requests.get`、BLAS 循环、`time.sleep`）根本收不到** | **可硬杀**（`SIGKILL`/`TerminateProcess`），2 s 内回收 |
| 插件崩溃（segfault） | **整个应用死**（numpy/BLAS 段错误是常态化风险，见 §5.2 理由 2） | 同样**整个应用死**（同一地址空间） | **只死 worker**，宿主继续 |
| 内存隔离 | 无（一个地址空间，OOM 一起死） | 无 | 有：`RLIMIT_AS` / Job object 硬上限 |
| 权限拦截强度 | 只能靠 Python 层（可绕过） | 同 A | OS 沙箱（seccomp/AppContainer/sandbox_init）+ Python 审计钩子双层 |
| 文档同步成本 | 0 | 0 | 快照/应答：b1 全量 canonical **301 KB**，Python 侧解析 **1.92 ms**（PS-E6/PS-E8）→ 粗钩子可承受 |
| 每次调用延迟 | ~0 | ~0 | 冷启动 ~80–200 ms（进程已常驻时，单次 RPC ~0.2–1 ms） |
| 实现复杂度 | 最低 | 中 | 最高（IPC + 生命周期 + 沙箱三件套） |

### 5.2 决定：**方案 C（每插件一个常驻 worker 进程）**，五条理由

1. **ADR-0019 的验收条款是硬约束**：「插件崩溃/超时**不影响宿主**（宿主继续工作，提示"插件 X 出错"）」。
   在 A/B 下这条**物理上不可能成立**——同地址空间的 segfault 与无法终止的线程都不是"不影响"。
2. **「支持所有库」= 必然加载会崩的 C 扩展**。`numpy` 的 BLAS、`openpyxl` 的 lxml、`pandas` 的 Arrow 都有
   已知会段错误的输入。既然一定会崩，隔离就不是"加固"，是**功能前提**。
3. **GIL 在 A/B 下仍然是共享的**：一个 `while True: []` 的插件会持续抢 GIL，宿主每次 `Python::with_gil` 都要排队。
   C 下宿主**完全不碰 GIL**（解释器只活在 worker 里）。
4. **超时只能靠杀**。规格要求"超时后怎么杀"（任务书原文），而"杀"在 A/B 下没有可靠实现；C 有。
5. **成本可量化且可接受**：文档快照不用每次都传全量——插件 API 是**请求-应答**（`select` 只回命中的节点），
   只有 `on_open`/`before_export` 这类"要全貌"的钩子才传一次全量，实测 301 KB / 1.92 ms（PS-E6/PS-E8），
   相对"导出一次 3 页 PDF 250–260 ms"（`engine-capability-spec.md` E-5）是 0.8% 的噪声。

**A/B 保留为开发模式**：`MATIA_PLUGIN_DEBUG=inproc` 让插件作者在 `cargo run` 里直接调试（无沙箱、无隔离、
**启动时打印红色警告并要求显式确认**）。发行版默认值恒为 `proc`；配置里出现 `inproc` 时安装器要警告。

### 5.3 进程模型与 RPC 帧格式（**可实现到字节**）

```
┌────────────────────────── 宿主进程（Rust） ──────────────────────────┐
│ UI 线程(egui)   presenter(命令/撤销/事务)   PluginHost(服务多窗口)    │
│                                    │  Unix socket / 命名管道           │
└────────────────────────────────────┼──────────────────────────────────┘
                                     │  长度前缀 + CBOR（见下）
┌────────────────────────────────────┼──────────────────────────────────┐
│ worker 进程（matia-plugin-host，Rust + pyo3 内嵌 CPython）            │
│   读线程：loop { read_msg → 派发到解释器（持 GIL） }                   │
│   Python 侧：import matia（纯 Python shim）→ 全部函数 = RPC 调用        │
│   插件代码：main.py                                                   │
└───────────────────────────────────────────────────────────────────────┘
```

**帧格式（`[规格要求]`）**：

```
frame  := u32 be length | u8 kind | payload[length-1]
kind   := 0 REQUEST | 1 RESPONSE | 2 EVENT | 3 CANCEL | 4 LOG | 5 HEARTBEAT
payload:= CBOR（RFC 8949），map 键为短字符串
REQUEST := { "id": u64, "hook": str, "fn": str, "args": {...}, "deadline_ms": u32, "txn": u64 }
RESPONSE:= { "id": u64, "ok": bool, "err": {"code": "MT-70xx", "detail": str}, "result": any }
```

选 CBOR 而不是 JSON 的理由：`bytes`（Excel/PNG 数据）在 JSON 里要 base64（体积 ×1.37 + 编解码开销），
CBOR 原生支持；且 CBOR 的 map 顺序不影响语义（不受 `HashMap` 迭代序影响，符合 STD-T02 的确定性要求）。
**上限**：单帧 32 MiB（超限断开并记 `MT-7023 frame_too_large`）。

### 5.4 内存模型：**插件永远拿不到宿主的 `Tree`**

| 问题（任务书原文） | 答案 | 依据 |
|---|---|---|
| 插件能不能拿到宿主的 `Tree` 引用？ | **不能，一个字节都不给** | AGENTS.md **H4**；`01-api.md` STD-A17（公开面登记会把 `&Tree` 暴露出来）；`engine-capability-spec.md` §9.2.1 |
| 必须序列化拷贝？ | **是**，但**按需**：`select` 只回命中节点的 `NodeView`；全量快照只在 `on_open`/`before_export` 且插件主动 `doc.info()`+`walk()` 时才逐批拉取（分页 512 节点/帧） | PS-E6/PS-E8（全量 301 KB / 1.92 ms，逐批更省） |
| 写怎么回传？ | 不传树，只传**命令**：`insert/update/delete/move` 逐条 RPC → 宿主在工作树上执行 → 提交时算 1 个 patch | §3.5 R2/R3 |
| 为什么不用共享内存？ | 共享内存 = 共享可变状态 = 崩溃后宿主状态不可知（H4 的理由）。且 `Tree` 的 `Vec<Node>` 布局不是 `repr(C)`，跨语言读它等于给插件一个"半合法指针" | — |

### 5.5 超时与杀进程（阶梯，逐平台）

```
T0   钩子开始 → 宿主记 deadline = T0 + hook_timeout（§4.3 的表）
T1   deadline 到 → 发 CANCEL（kind=3），给插件 200 ms 做清理（可选响应）
T2   T1 + 200 ms 未回 RESPONSE → SIGTERM（POSIX）/ GenerateConsoleCtrlEvent（Windows）
T3   T2 + 2 s 未退出 → SIGKILL（POSIX）/ TerminateProcess(JobObject)（Windows）
T4   回收：丢弃未提交事务 → 回滚工作树 → 熔断计数 +1 → 若还有排队调用，全部以 MT-7004 失败
T5   重启：指数退避 1s/2s/4s（上限 30 s），3 次故障内不自动重启（§4.4 熔断）
```

| 平台 | 杀进程实现 | 进程组 | 备注 |
|---|---|---|---|
| macOS/Linux | `kill(pid, SIGTERM)` → `SIGKILL` | `setsid()` 建新进程组，杀整组（防止插件 `subprocess` 带出孙进程） | 需 `unsafe`（`libc`），属 `matia-plugin` 的 FFI 边界，走 STD-P06 |
| Windows | `TerminateProcess(hProcess, 1)` + **Job Object**（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`） | Job 自动带走子进程 | 不用 `taskkill`（会漏掉 job 外进程） |
| 鸿蒙 | 同 Linux（`SIGKILL`） | `setsid()` | 但 v1 不在鸿蒙跑 CPython（§7.5） |

**超时的可观测性**：每次超时写一条结构化日志（`plugin_id`、`hook`、`deadline_ms`、`elapsed_ms`、`stage`），
落 `PLUGIN_DATA_DIR/<id>/logs/`（**不落文档目录**，避免污染用户文件）。

### 5.6 内存配额

| 项 | 值 | 实现 | 超限行为 |
|---|---|---|---|
| worker 地址空间 | **1 GiB**（默认；`plugin.toml` 的 `limits.memory_mb` 可申请到 4096，安装时提示用户） | POSIX `setrlimit(RLIMIT_AS)`；Windows Job `JOB_OBJECT_LIMIT_PROCESS_MEMORY` | 分配失败 → Python `MemoryError` → 钩子失败（MT-7005），**不拖垮宿主** |
| 单帧 | 32 MiB | 宿主侧计数器 | 断开 + `MT-7023` |
| 单事务 patch | 8 MiB | `Patch::bytes()`（已有） | 回滚 + `MT-7018` |
| 撤销栈（全插件合计） | **48 MiB**（`MAX_UNDO_BYTES` 64 MiB 的 3/4，留 16 MiB 给人编辑） | 复用 `UndoStack` 的字节预算，按插件桶的比例淘汰 | 从最老的插件桶淘汰 |
| 插件总内存（多插件） | 宿主进程 RSS + Σworker；超过 `MEMORY_BUDGET`（PRD §20.2）时**优先停掉最久未用的 worker** | 宿主内存监控线程 | 提示"插件 X 已休眠" |

### 5.7 确定性环境（**不改这些，`STD-T02` 的"同输入两次字节相同"必红**）

worker 启动时必须设的环境（`[规格要求]`）：

```
PYTHONHASHSEED=0          # dict/set 迭代序稳定
PYTHONDONTWRITEBYTECODE=1 # 不写 .pyc（避免插件目录被写污染 + 首次/二次运行差异）
PYTHONNOUSERSITE=1        # 不吃用户 site-packages
PYTHONUTF8=1              # 文本编码固定 UTF-8
TZ=UTC                    # datetime.now() 不随机器变
LC_ALL=C.UTF-8            # 排序/locale 不随机器变
OMP_NUM_THREADS=1  OPENBLAS_NUM_THREADS=1  MKL_NUM_THREADS=1  NUMEXPR_NUM_THREADS=1   # BLAS 归约序固定
SOURCE_DATE_EPOCH=<构建时冻结值>   # 若插件库引用它
TMPDIR=<PLUGIN_DATA_DIR/<id>/tmp>  # 临时目录进沙箱
```

> **为什么 `OMP_NUM_THREADS=1` 是硬要求**：多线程 BLAS 的浮点累加顺序随线程数变化，
> 同一份 Excel 两次导入可能得到差 1 ulp 的结果，进而让"编号/合计"类输出不稳定。
> 这是**功能正确性**问题，不是性能问题。

### 5.8 开发模式 `inproc`（明确写"不安全"）

| 项 | 规格 |
|---|---|
| 开关 | `MATIA_PLUGIN_DEBUG=inproc`（环境变量）；`plugin.toml` 里**不允许**声明它（防止随插件分发） |
| 行为 | 插件跑在宿主的 Python 解释器里（单解释器、单 GIL、宿主主线程外的工作线程） |
| 安全性 | **无沙箱、无内存上限、无硬超时**：插件崩 = 应用崩。启动时打印 `⚠ 开发模式：插件不受隔离（仅用于插件作者）` 并要求 3 秒内 Ctrl-C 可取消 |
| 上线校验 | `cargo test` 里有一条 `test_release_build_refuses_inproc`（`[待实现]`）：release profile 下该开关直接启动失败 |
| 为什么还要它 | 插件作者调 `pdb`/断点/热重载必须同进程；没有它，插件生态的迭代速度会塌 |

### 5.9 撤销桶与全局顺序（**本规格对 `engine-capability-spec.md` §9.3 的补充**）

§9.3 定了"按插件分桶"，但没定"Ctrl+Z 撤谁"。三个选项：

| 选项 | 行为 | 代价 | 评价 |
|---|---|---|---|
| O1 | 只分桶，Ctrl+Z 只撤人类 | 插件改完文档，用户按 Ctrl+Z 撤不动，以为软件坏了 | ❌ |
| **O2（推荐）** | 分桶 + 每个 `Patch` 带全局单调 `seq`；`undo_next()` 取**所有桶里 seq 最大**的那个 | `Patch` +8 B；新增 `undo_index()`；"撤销此插件的全部改动"= 逐条回放该桶 | ✅ 用户视角顺序自然；桶仍用于归属/淘汰/按插件撤销 |
| O3 | 单栈 + 来源标签 | 实现最简，但"撤销此插件的全部改动"要扫全栈，且插件的 300 次编辑会挤掉人的 300 步 | ⚠️ 可用，但违反"独立撤销栈"的字面要求 |

**推荐 O2**，并在 `plugin.toml` 里给一个开关 `undo_scope = "global" | "isolated"`（默认 `global`）：
`isolated` 时该插件的 patch **不参与 Ctrl+Z**，只能通过"撤销插件 X 的改动"命令撤回（适合"批量重编号"这类
用户希望一次撤完的操作）。判据（`[待实现]`）：`test_undo_global_order_across_sources`、
`test_undo_does_not_merge_across_plugins`、`test_undo_structural_insert_is_o1`。

---

## 6. ABI 版本策略

### 6.1 三个版本号，别混

| 名字 | 谁写 | 语义 | 例子 |
|---|---|---|---|
| `plugin_spec_version` | 宿主（本文） | **清单格式**的版本（`plugin.toml` 的字段集） | `1` |
| `api_version` | 插件声明 / 宿主提供 | **插件 API 面**（Python/C# 函数签名与语义）的版本 | 插件要 `"1.3"`，宿主是 `"1.5"` |
| `abi_schema_hash` | 宿主计算 / 插件清单可选钉住 | RPC 方法表的哈希（防"版本号对了但方法表不一样"的部署事故） | `sha256:CHECK_VALUE` |

### 6.2 `api_version` 语义（`MAJOR.MINOR` 两个整数）

| 规则 | 内容 |
|---|---|
| **MAJOR** | **不兼容**变更（删函数、改语义、改参数含义、改错误码语义） |
| **MINOR** | **只增**（新增函数、新增可选参数、新增能力字符串、放宽限制） |
| **PATCH** | 不参与兼容判定（宿主内部修 bug，插件不感知） |
| 插件声明 | `[plugin] api_version = "1.3"` 的语义是「**需要宿主 ≥ 1.3 且 MAJOR == 1**」 |
| 可选上限 | `api_max = "1.9"`（"我知道 1.10 改了行为，别升我"）；缺省 = 同 major 任意 minor |
| 能力探测 | 版本号只说"函数在不在"，**行为差异**一律走 `matia.capabilities()`（§3.13 的 `doc.props` 就是范例） |

### 6.3 兼容矩阵（宿主侧判定，写死成表）

| 宿主 | 插件 | 结果 | 用户文案（i18n key `plugin.err.api_mismatch`） |
|---|---|---|---|
| 1.5 | `"1.0"` | ✅ 加载（旧 minor，函数都在） | — |
| 1.5 | `"1.5"` | ✅ 加载 | — |
| 1.5 | `"1.7"` | ❌ 拒绝（`MT-7002`） | "插件需要新版 Matia（API 1.7），当前 1.5，请升级应用" |
| 1.5 | `"2.0"` | ❌ 拒绝（`MT-7002`） | "插件要求 API 2.x，与当前 1.5 不兼容，请联系插件作者" |
| 1.5 | 缺 `api_version` | ❌ 拒绝（`MT-7001`） | "插件清单缺 `api_version`" |
| 1.5 | `abi_schema_hash` 不匹配 | ❌ 拒绝（`MT-7008`） | "插件与当前版本的方法表不一致（部署异常）" |

### 6.4 宿主升版时怎么处理老插件（**不许静默失效**）

| 宿主动作 | 老插件会怎样 | 规格要求 |
|---|---|---|
| MINOR 升版（1.5 → 1.6） | 全部继续可用 | 升版**必须**跑"插件兼容测试矩阵"（仓库内 3 个示例插件 + 1 个"故意用已废弃函数"的夹具） |
| MAJOR 升版（1.x → 2.0） | 全部**拒绝加载** | ① 应用启动时列出"因 API 升级被禁用的插件"，给"检查更新"按钮；② **旧 major 的兼容层**只保留 1 个 major（见下） |
| 删除某个函数 | — | 走 STD-D05 废弃三步：CHANGELOG `Deprecated` → Python shim 里该函数打 `DeprecationWarning`（**用 `warnings.warn`，默认可见**）→ **满 2 个 minor 才删** |
| 改某个函数语义 | — | **禁止在同一 major 内改语义**；只能新增 `*_v2` 并让旧名转发 |
| 宿主降版（用户装回旧版） | 新插件被拒 | 同上，文案说清"插件需要 API 1.7，当前 1.5" |

**兼容层要不要做？**（任务书要求"禁用？警告？兼容层？"三选一）

| 选项 | 代价 | 推荐 |
|---|---|---|
| A：只拒绝 + 提示升级 | 生态会断一代；但实现成本 0，语义清晰 | ❌ 单独用会伤生态 |
| B：只警告 + 照跑 | 函数不存在时插件在运行期崩，用户看到"插件坏了" | ❌ 最坏：把兼容问题变成运行期随机故障 |
| **C（推荐）：拒绝加载 + 一个 major 的薄兼容层** | 兼容层 = 旧函数名转发到新实现（Python shim 里 30–80 行），只在"可机械映射"时提供；映射不了的函数**不假装有** | ✅ 既保留生态又不在运行期埋雷 |

兼容层的**硬约束**：兼容层里每个函数必须标 `# COMPAT: api 1.x → 1.y, remove at 2.0`，
并有 `test_compat_shim_only_maps_mechanically_equivalent`（`[待实现]`）防止有人把语义不同的函数接到一起。

### 6.5 C# 第二阶段怎么共用同一 ABI

**结论：RPC 帧格式就是 ABI，C# 只是另一个客户端实现。** 具体：

1. `matia-plugin-host` 的 worker 进程变成**可插拔**：`--runtime python` / `--runtime dotnet`（后者用 `nethost` + `hostfxr` 内嵌 .NET，ADR-0019 原案）。
2. 两种 worker **吃同一份 RPC 协议**（§5.3），因此 `plugin.toml` 只多一个字段 `runtime = "python" | "wasm" | "dotnet" | "declarative"`，
   文档 API 的**签名与语义一字不改**（这就是 ADR-0019 "同一套插件 ABI，文档 API 只写一遍"的落地形态）。
   > **C# 的收窄（依据 ADR-0021 §6 / §4「不做」）**：`runtime = "dotnet"` **只承诺桌面**。
   > 鸿蒙上没有 .NET 运行时；N1 另测：`dotnet workload` 需要管理员权限，装不上时 `dotnet publish`
   > 只产 IL、**产不出 `.wasm`**——所以"WASM 路线下 C# 与 Python 等价"这句话**只在桌面成立**。
   > 鸿蒙上 C# 插件的正确处理是**安装前拒绝**（`MT-7002`），不是"试试看"。
3. UI 描述符（§8）是 JSON，两种 runtime 输出格式相同。
4. **不做的**：不试图让 C# 与 Python 共享内存对象模型（那是 ADR-0019 明确否掉的"两套运行时互相调"）。

---

## 7. "支持所有库"的具体含义与边界

### 7.1 Python 从哪来（三选一 + 推荐）

| 选项 | 做法 | 代价 | 评价 |
|---|---|---|---|
| A 系统 Python | 找 `python3`，`sys.path` 直接用 | 用户机器上版本五花八门（实测本机 3.14.2，macOS 自带 3.9/3.13），**ABI 与 wheel tag 全不可控**；有的机器根本没有 | ❌ 不可发布 |
| B 自带 CPython（bundled） + 系统库混用 | 分发一个固定 CPython，但允许 `pip install --user` | 半可控：用户的 user site 会污染（`PYTHONNOUSERSITE=1` 能挡） | ⚠️ 过渡 |
| **C（推荐）自带 CPython + 每插件独立 venv** | 应用包内 `runtime/python/<platform>/` 固定版本；每个插件安装时建 `<PLUGIN_DATA_DIR>/<id>/venv`，只装该插件声明过的包 | 安装体积（§7.7）+ 首次装包时间（~2–10 s/插件） | ✅ 版本可钉、插件之间不打架、卸载干净 |

**版本钉法**：`runtime/python/VERSION`（与 `rust-toolchain.toml` 同风格的"一处写"），
T-30 实测后回填；**不许**在文档里写具体版本号（STD-D01：数值只在一处）。

### 7.2 装包的时点与锁（`[规格要求]`）

| 项 | 规格 |
|---|---|
| 装包时点 | **安装插件时**，不在运行期。运行期 `import` 失败 = `MT-7024 missing_dependency`，提示"重新安装该插件" |
| 命令 | `uv pip install --python <venv>/bin/python --require-hashes --only-binary :all: -r requirements.lock` |
| 锁文件 | 插件**必须**带 `requirements.lock`（`pip freeze` + `--hash=sha256:…` 每行）；无锁文件 → 安装时警告"不可复现"，用户可选继续 |
| 禁止 | 运行期 `pip install`、`sys.path.insert` 到任意目录、`--index-url` 指向非白名单源（企业内网镜像走 `plugin.toml` 的 `[index] mirror = "https://TARGET.example/simple"` 且需 `net` 权限 + 用户确认） |
| 纯 Python 包 vs 原生包 | `--only-binary :all:` 意味着**只要没有匹配平台的 wheel 就装不上**（不试图在用户机器上编译；见 §7.3） |
| 缓存 | 宿主维护一个内容寻址的 wheel 缓存（`~/.cache/matia/wheels/<sha256>/`），离线安装时可用 |

### 7.3 原生扩展（`numpy` 的 `.so`）怎么加载

| 环节 | 规格 |
|---|---|
| wheel tag 匹配 | 只接受与宿主 CPython 完全匹配的 tag（如 `cp312-cp312-macosx_11_0_arm64`、`cp312-cp312-win_amd64`、`cp312-cp312-manylinux_2_28_x86_64`）。**不匹配就是"装不上"**，不尝试源码编译 |
| 加载方式 | CPython 的 importer 正常 `dlopen`；宿主额外做三件事：① 校验文件哈希与锁文件一致；② `RTLD_LOCAL`（避免插件间符号冲突）；③ 每插件独立 `LD_LIBRARY_PATH`/`DYLD_LIBRARY_PATH`（只含自己 venv 的 `lib/`） |
| `abi3` | 优先选 `abi3` wheel（跨 minor 兼容），可以在升级 CPython minor 时少踩雷；但 `numpy` 2.x 已提供 `abi3` 轮子仍是分平台分版本的，仍需 §7.4 的矩阵逐个验证 |
| 禁止 | `ctypes.CDLL` 打开**宿主二进制**或系统任意 `.so`（安全 §2.6）；`sys.setdlopenflags` 全局改标志（会影响同进程其他插件） |
| 已知踩坑 | Windows 上 `.pyd` 依赖的 VC 运行库（`vcruntime140.dll`）必须随 venv 带；macOS 上 arm64/x86_64 不能混装（Rosetta 下不保证） |

### 7.4 四平台矩阵（**每一格都要在 T-30 实测后回填**）

| 平台 | 目标三合一 | CPython 来源 | 原生 wheel | 沙箱手段 | 状态 |
|---|---|---|---|---|---|
| macOS 14+ (arm64) | `aarch64-apple-darwin` | bundled | `macosx_11_0_arm64` | `sandbox_init`（seatbelt profile）+ 审计钩子 | `[待实现]` |
| macOS 14+ (x86_64) | `x86_64-apple-darwin` | bundled | `macosx_10_9_x86_64` | 同上 | `[待实现]` |
| Windows 10+ | `x86_64-pc-windows-msvc` | bundled | `win_amd64` | AppContainer / 受限令牌 + Job Object | `[待实现]` |
| Linux (glibc 2.28+) | `x86_64-unknown-linux-gnu` | bundled | `manylinux_2_28_x86_64` | `seccomp-bpf` + `landlock`（内核 ≥5.13）+ 审计钩子 | `[待实现]` |
| Linux (arm64) | `aarch64-unknown-linux-gnu` | bundled | `manylinux_2_28_aarch64` | 同上 | `[待实现]` |
| **鸿蒙** | `aarch64-unknown-linux-ohos` | **见 §7.5** | **无 PyPI wheel** | 见 §7.5 | `[待实现]` |

### 7.5 鸿蒙：能不能跑 CPython，插件在鸿蒙上怎么办（**单独回答，不回避**）

**先给事实（三条，都可核）**：

1. **HarmonyOS 没有系统 Python**：应用沙箱里没有解释器，官方对"在鸿蒙上装本地 Python 环境"的答复是
   "应用侧更推荐 ArkTS/Native 或云侧服务承接"（[华为开发者问答](https://developer.huawei.com/consumer/cn/forum/topic/0202202242498800349?fid=0109140870620153026)）。
2. **CPython 上游没有正式发布 OpenHarmony 支持**：只有 PR 在提议加平台标识
   （[python/cpython#162322](https://github.com/python/cpython/pull/162322)，截至本规格撰写时**未并入稳定版**）。
   因此 `python-build-standalone` 与 PyPI **都没有 ohos 产物**——这不是"配置问题"，是"根本没有产物"。
3. **PyPI 的 wheel 全平台 tag 里没有 ohos**：即使自己交叉编译出 CPython，`numpy`/`openpyxl` 的
   `.so` 也要逐个用 OHOS NDK 交叉编译；`pip install` 在 ohos 上**必然**失败（无匹配 wheel）。

**结论：「支持所有库」是桌面承诺，不是鸿蒙承诺。** 鸿蒙上必须换一套机制，三个选项：

| 选项 | 做法 | 代价 | 能跑什么 |
|---|---|---|---|
| **H1（推荐 v1）声明式插件** | 插件用 **TOML 规则** 表达（编号、编号分组重排、文献格式模板、Excel 字段映射），由 **Rust 侧的解释器**执行（同一份代码四端可用，无 CPython） | 表达力有限：写不了任意算法；但覆盖"教辅编号 / 参考文献格式 / 条款编号 / 批量字段映射"这四类真实场景 | 规则型插件（本文示例 1 与示例 2 的**规则子集**可移植） |
| **H2 自建 CPython（OHOS 交叉编译）** | 用 OHOS NDK 编 CPython（**minor 必须与桌面 runtime 相同**，否则插件要写两套；纯 Python 部分），扩展模块只允许**宿主自带的纯 Python 包**（无 `.so`） | ① 工具链 Tier 3（`ADR-0003` 已钉：鸿蒙构建失败率高）；② 体积 +25 MB；③ **不可能支持 numpy/pandas**；④ 应用市场对"内嵌解释器 + 动态执行代码"的审核风险**未验证**（待 spike 确认） | 纯 Python 插件 |
| **H3 远程插件宿主** | 鸿蒙客户端把文档快照发给用户自己的桌面/内网服务，插件在那边跑，回传 patch | 离线不可用；隐私面变大（文档离开设备）；需配对与鉴权 | 全功能，但依赖网络 |

| **H4 WASM 里的 Python（2026-12-12 实测新增）** | 把 **RustPython 编成 `wasm32-wasip1`**（不依赖目标平台 C 工具链），鸿蒙侧只挂**纯 Rust 的 wasmi**。桌面用 wasmtime（JIT），鸿蒙用 wasmi（解释器） | ① `rustpython.wasm` **35.5 MiB**；② 鸿蒙侧 wasmi 比 wasmtime 慢 ~15×，只适合"小数据 + 文本规则"；③ **C 扩展（numpy/pandas/lxml）机制上不可用**（wasip1 无动态链接、RustPython 无 C-ABI） | **纯 Python 包 + stdlib 子集**（实测：`six`/`dateutil` 直接从 `.whl` import 成功） |

**推荐组合（ADR-0021 已改）：A 桌面 CPython / B = H4（WASM Python，`runtime = "wasm"`）/ C = H1（声明式）。
H2 降级为不承诺的备选（它需要 OHOS NDK，与"不依赖目标平台 C 工具链"这条原则相悖）；
H3 作为企业内网可选项（默认关闭）。**

> **H4 的全部实测数据（含"哪条路走不通、卡在哪"）在
> [`plugin-harmony-plan.md`](plugin-harmony-plan.md)**，本文不重复。
> 三条与本文直接相关的新事实：
> ① `wasmi` 交叉到 `aarch64-unknown-linux-ohos` **13.37 s 通过**（纯 Rust，零 C 依赖）；
> ② **`wasmtime` 过不去**——即使 `--no-default-features`，它运行时自带 `src/runtime/vm/helpers.c`，
> 与 `harfbuzz_rs` 撞的是同一堵墙；
> ③ `python-build-standalone` 的 **991 个产物里 wasi = 0**，PyPI 上 `wasm32-wasip1` 的 numpy **一个都没有**。

**H2 的 spike 与 kill 条件（`[待实现]`，新任务）**：

| 阶段 | 判据 | 失败即 kill |
|---|---|---|
| S1 | `aarch64-unknown-linux-ohos` 上 `./configure && make` 出 `libpython3.12.a` 与 `python3` 可执行 | 2 周内不出 → kill |
| S2 | 静态链进 `libmatia_host.so`，`Py_Initialize` 成功，`import json`/`re` 成功 | 1 周内不成功 → kill |
| S3 | 连续 100 次 `eval` + 中断/重启不死；HAP 体积增量 ≤ 30 MB | 超限 → kill |
| S4 | 应用市场审核通过"内嵌解释器"（法务 + 审核沟通） | 不通过 → kill，永久走 H1 |

**鸿蒙上的能力矩阵（必须对用户可见，不许藏着）**：

| 插件能力 | macOS / Windows / Linux | 鸿蒙 |
|---|---|---|
| `doc.*` 读写、事务、撤销 | ✅（27 个全可用） | ⚠️ **已收窄，见 ADR-0021 §6**：**21 个可用**；`select` 全量、`walk` 全树、`text(deep=True)` 不可用（改用宿主侧选择器），`children`/`siblings`/`insert_many` 限 `TIER_B_NODE_LIMIT`。逐条见 **§3.12 的 Tier B 表**与 §3.15 |
| **纯 Python 包（`runtime = "wasm"`）** | ✅（Tier B，wasmtime） | ✅（Tier B，wasmi；实测 `six`/`dateutil` 从 `.whl` 直接 import 成功）**但不许拿它做数据加工**（§3.15.1） |
| 任意 PyPI 库 | ✅ | ❌（鸿蒙侧没有原生 CPython：H1 无 Python、H2 只纯 Python、**H4 无 C-ABI**） |
| 全功能 Python 插件（含 numpy/pandas/openpyxl） | ✅ | ❌ → 安装时**直接显示"此插件不支持鸿蒙"**，不允许"装了再崩" |
| UI 扩展（菜单/面板/工具栏） | ✅ | ✅（声明式描述符，ArkTS 渲染器） |

**产品要求**：插件详情页必须显示平台支持矩阵（数据来自 `plugin.toml` 的 `platforms` 字段）；
`platforms` **由静态 import 扫描生成**而不是作者手填（判据见
[`plugin-harmony-plan.md`](plugin-harmony-plan.md) §6.2）；
把 Python 插件装到鸿蒙上时，**在安装前**就拒绝并给理由（`MT-7002`），不许"装完运行时才发现"。

### 7.6 确定性与可复现（引用 §5.7，不重复）

一句话：**插件的输出必须只由"文档 + 插件参数 + 冻结的时间"决定**。
`ctx.now_utc` 由宿主在钩子开始时冻结；`random` 不禁止，但需要随机的插件必须用**稳定输入**做 seed
（例如 `doc.info()` 的节点数或文档指纹；3 个示例都没用随机，所以它们的输出天然可复现），
`fs.list_dir` 的返回顺序固定为"按名字的 UTF-8 字节序"（不受文件系统顺序影响）。

### 7.7 体积与冷启动（实测，给决策用）

| 项 | 实测/估算 | 来源 |
|---|---|---|
| CPython 标准库 `.py` 载荷 | **10.1 MiB / 581 文件** | PS-E12（本机 3.14.2） |
| `lib-dynload`（`.so`） | 8.2 MiB | PS-E12 |
| 单平台 runtime 打包（压缩后，量级） | **15–25 MB**（T-30 用真实产物钉死，不在文档写死） | PS-E12 推算 |
| **Tier B 的解释器：`rustpython.wasm`** | **35.5 MiB**（37,242,029 B，tag `2025-11-10-main-55`，`wasm32-wasip1`） | N1 实测，`plugin-harmony-plan.md` HP-E6 |
| **Tier B 的宿主侧运行时：`wasmi`** | **3.58 MB**（交叉到 `aarch64-unknown-linux-ohos` 6.94 s 通过；纯 Rust，零 C 依赖） | N1 实测，ADR-0021 §6.2 |
| **Tier B 的模块加载** | **62 ms**（wasmi 编译 35.5 MiB；不 JIT）+ instantiate 4 ms + `_start` 25 ms | N1 实测，ADR-0021 §6.2 推翻条件 2 的裁决 |
| `openpyxl` | 2.7 MB | PS-E12 |
| worker 冷启动 | ~80–200 ms（T-30 实测后回填） | `[待实现]` |
| 单次 RPC | ~0.2–1 ms（b1 全量解析上界 1.92 ms，单方法远小于此） | PS-E8 |

---

## 8. 命令与 UI 扩展（**必须被 egui 与 ArkTS 双方消费**）

### 8.1 命令：独立表，不进 230

```rust
// crates/matia-presenter/src/plugin_cmds.rs（待建；T-31）
pub struct PluginCommand {
    pub id: String,          // 必须以 "plugin." 开头：plugin.<plugin_id>.<name>
    pub title: I18nText,     // 插件自带，按 locale 回落（不进 matia-i18n 的构建期键）
    pub group: Option<String>,   // 归到内置分组（menu 位置）或 None = 自己的子菜单
    pub icon: Option<String>,    // 图标名（白名单），或 None
    pub shortcut: Option<String>,// "CmdOrCtrl+Alt+R" 形式；冲突时**插件让路**
    pub when: Option<String>,    // 可用性条件，见下
    pub plugin_id: String,
}
pub fn plugin_registry() -> &'static [PluginCommand];        // 与内置 registry() 并列，不混
```

| 规则 | 内容 | 判据 |
|---|---|---|
| ID 形状 | `^plugin\.[a-z][a-z0-9_]{1,31}\.[a-z][a-z0-9_.-]{0,47}$` | `test_plugin_command_id_prefixed`（`[待实现]`） |
| 与内置隔离 | `commands::registry()` 仍是 **230 条**，`test_command_registry_is_platform_independent` 不许改 | 既有测试（PS-E4） |
| 不串味 | `test_plugin_commands_never_enter_builtin_registry`（`[待实现]`） | — |
| 标题 | `title` 是**数据**：`{ "zh-Hans": "重编号题目", "en": "Renumber exercises", "*": "Renumber" }`；查找顺序 `locale → 语言主标签 → en → "*" → id`。**缺 en 与 "\*" 时安装即警告** | `test_plugin_command_title_fallback`（`[待实现]`） |
| 快捷键冲突 | 内置优先；插件之间先装先得，后来者在命令面板显示"快捷键冲突，可手动改" | `test_plugin_shortcut_loses_to_builtin`（`[待实现]`） |
| `when` 条件 | 只允许**声明式**谓词：`selection.kind == "Exercise"`、`doc.has_kind("Table")`、`export.format == "pdf"`。**不许写脚本**（PRD §13.2 的"不允许写脚本"同样适用于命令可用性） | 解析器在 `plugin_cmds.rs`，无 `eval` |
| 卸载 | 禁用/卸载插件 → 该插件命令从表里移除，快捷键释放，命令面板里不再出现 | `test_plugin_unload_removes_commands`（`[待实现]`） |

### 8.2 UI 扩展的形态：**声明式描述符（数据），不是代码**

> 依据：PRD §13.2 明确"面板内容由 `panel.id` 决定……**不允许写脚本**；同一断点下不同设备必须长得一样"。
> 插件 UI 必须遵守同一条规则——否则 egui 与 ArkTS 就得各跑一套插件代码，那等于把壳层变成解释器。

**描述符（JSON，`ui.panel`/`panel.update` 的入参；`[规格要求]`）**：

```json
{
  "schema": "matia.ui/1",
  "title": {"zh-Hans": "题目编号", "en": "Exercise numbering"},
  "layout": "form",
  "items": [
    {"type": "label", "text": {"zh-Hans": "共 104 题"}},
    {"type": "text_input", "id": "prefix", "label": {"zh-Hans": "前缀"}, "value": "3-",
     "on_change": "cmd:plugin.com.example.jiaofu.preview"},
    {"type": "number", "id": "start", "label": {"zh-Hans": "起始号"}, "value": 1, "min": 1, "max": 999},
    {"type": "checkbox", "id": "attach_answer", "label": {"zh-Hans": "答案与题目关联"}, "value": true},
    {"type": "button", "text": {"zh-Hans": "执行重编号"}, "command": "plugin.com.example.jiaofu.renumber"},
    {"type": "table", "id": "preview", "columns": [{"key": "old", "title": {"zh-Hans": "原号"}},
                                                   {"key": "new", "title": {"zh-Hans": "新号"}}],
     "rows": [["1", "3-1"], ["2", "3-2"]], "max_rows": 200},
    {"type": "doc_link", "text": {"zh-Hans": "跳到第 12 题"}, "node_id": "ex-0042"}
  ]
}
```

**widget 白名单（v1 只有这 10 种，多一种都要走 ADR）**：

| `type` | 语义 | 两端实现要点 |
|---|---|---|
| `label` | 纯文本 | egui `Label` / ArkUI `Text` |
| `text_input` | 单行文本 | 变化时**不**自动回调（防抖动）；`on_change` 只在失焦/回车触发 |
| `number` | 数值 + `min`/`max`/`step` | 定点整数或十进制字符串，**不许传浮点**（ADR-0002 的精神：跨端一致） |
| `checkbox` | 布尔 | — |
| `select` | 单选下拉，`options: [{value,label}]` | — |
| `button` | 触发命令（`command` 必须是已注册的命令 id） | 两端都走命令表，不直连插件函数 |
| `table` | 只读表格，`rows` 是字符串矩阵 | `max_rows` 默认 200；超出显示"仅预览前 200 行" |
| `progress` | 只读进度（0–1000 千分比） | 与 `ctx.progress` 对齐 |
| `separator` | 分隔 | — |
| `doc_link` | 可点击跳转（只带 `node_id`，不带页码——页码是排版结果） | 两端都调"跳到节点"命令 |

**明确不允许的**：自绘 canvas、任意 HTML/Markdown 渲染、`eval`、内联脚本、网络图片、外部字体、
不在白名单里的 widget、超过 64 KiB 的描述符（超限 `MT-7025 ui_descriptor_too_large`）。

### 8.3 双端消费：一份描述符，两个渲染器，一层 ABI

```
插件（Python 进程） ──JSON──► 宿主 matia-plugin ──► presenter::ui_ext（数据）
                                                        │
                        ┌───────────────────────────────┴──────────────────────────┐
                        ▼                                                          ▼
             matia-desktop（egui）                                    FFI（ABI v3）→ ArkTS 壳
             plugin_ui::render(&Descriptor)                            ArkUI 渲染器（相同的 JSON）
```

**FFI 增量（ABI v2 → v3，`MATIA_ABI_VERSION = 3`；`[规格要求]`）**：

```c
// 4 个新符号（只增不改；旧壳层不看它们也不会崩）
const uint8_t *matia_plugin_ui_manifest(matia_handle_t h, uint64_t *out_len); // 返回 JSON（UTF-8），宿主持有
int32_t        matia_plugin_ui_invoke(matia_handle_t h, const char *command_id,
                                      const uint8_t *payload_json, uint64_t len); // 触发命令
int32_t        matia_plugin_set_node(matia_handle_t h, const char *node_id);      // doc_link 跳转
int32_t        matia_plugin_ui_free(uint8_t *buf);                                // 归还 manifest 缓冲
```

| 要求 | 内容 |
|---|---|
| ABI 号 | `MATIA_ABI_VERSION` 递增到 3；`Status` 只加新取值（`PluginDisabled = 6`） |
| 内存归属 | manifest 缓冲由宿主持有直到下一次调用；壳层**只读**；`matia_plugin_ui_free` 只是显式释放（重复释放返回 `Status::Invalid`） |
| 跨语言宽度 | 长度一律 `uint64_t`（与 `FrameView.len` 同规则：`usize` 跨 32/64 位不安全） |
| 两个消费者的一致性 | egui 与 ArkTS 渲染同一个 JSON，**不许各自解释一套**；判据：`test_plugin_ui_manifest_identical_across_shells`（`[待实现]`，比对两端拿到的 JSON 字节） |
| ArkTS 侧边界 | `shells/ohos/**` 里不许出现 `matia_core::*`/`Tree`（`product-boundary.md` §3.2 的机检判据），只能 `nativeBridge.*` |

### 8.4 面板刷新协议（谁在什么时候推）

| 时机 | 动作 |
|---|---|
| 插件加载 | `ui.panel(spec)` 注册；宿主取一次初始描述符（`on_load` 返回或后续 `panel.update`） |
| 文档/选区变化 | `on_document_change`/`on_selection_change` 里插件调 `panel.update` |
| 面板按钮 | 走命令表（`button.command`），不直连插件函数 → 复用撤销/事务/权限 |
| 面板不可见 | 宿主**不**推送事件（省电）；插件可用 `matia.settings` 记状态 |
| UI 与 worker 不同进程 | 描述符经宿主转发；**单次描述符 ≤ 64 KiB**，面板刷新节流 100 ms |

### 8.5 与"内置 230 条"的关系（一句话）

**内置命令表是三端一致性的锚（STD-P08），插件命令是运行期数据。两者不混、不互相影响、
且插件被禁用后必须干净消失。** 这条要在 `08` 的测试里各有一个断言（§10.2）。

---

## 9. 插件包格式与生命周期

### 9.1 目录布局（`[规格要求]`）

```
com.example.jiaofu/
├── plugin.toml            # 清单（唯一入口）
├── main.py                # 入口模块（hooks 指向这里）
├── i18n/                  # 可选：命令/面板标题的独立文案（zh-Hans.toml / en.toml）
├── requirements.lock      # 可选：第三方库锁（带 --hash）
├── assets/                # 可选：图片/模板（只读，随包）
└── tests/                 # 可选：插件自带测试（不参与宿主构建）
```

### 9.2 `plugin.toml` 全字段（ADR-0019 草案的超集）

```toml
[plugin]
id = "com.example.jiaofu"          # 反向域名，^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)+$
name = "教辅排版助手"
version = "1.0.0"                  # SemVer
plugin_spec_version = 1            # 清单格式版本（宿主提供）
api_version = "1.0"                # 插件需要的 API（§6.2）
api_max = "1.9"                    # 可选：上限
runtime = "python"                 # "python"(Tier A) | "wasm"(Tier B, 见 ADR-0021) | "dotnet" | "declarative"(Tier C)
entry = "main.py"                  # 入口（declarative 时是规则文件）
platforms = ["macos", "windows", "linux"]   # 由静态 import 扫描生成，缺 ohos 即"鸿蒙不支持"（§7.5）
author = "AUTHOR_NAME"
license = "MIT"
description = "导出前自动给题目编号，答案与题目关联"

permissions = ["doc.read", "doc.write", "ui.menu", "ui.command"]

[hooks]
on_load = "main:on_load"
before_export = "main:renumber"
on_command = "main:on_command"

[[commands]]
name = "renumber"                  # → plugin.com.example.jiaofu.renumber
title = { "zh-Hans" = "重编号题目", "en" = "Renumber exercises", "*" = "Renumber" }
group = "exercise"
shortcut = "CmdOrCtrl+Alt+R"
when = "doc.has_kind(\"Exercise\")"

[ui.panel]
id = "jiaofu"
side = "right"
title = { "zh-Hans" = "题目编号", "en" = "Exercise numbering" }
order = 30

requirements = ["openpyxl==3.1.5"]  # 可选：第三方依赖（安装时进 venv，§7.2）
requirements_lock = "requirements.lock"   # 可选：带 --hash 的锁文件（缺省时安装会警告"不可复现"）

[limits]
timeout_ms = 5000                  # 钩子默认超时（上限 30000）
memory_mb = 512                    # §5.6，默认 1024，可申请到 4096
net_allow = []                     # net 的主机白名单（§3.9）；为空 = 该权限无意义
exec_allow = []                    # exec 的可执行文件白名单 [{path, sha256}]（安全 §3.3 X4）

[undo]
scope = "global"                   # "global" | "isolated"（§5.9）
```

**校验规则（加载期，全部 `MT-7001`）**：必填字段缺失；`id` 不合法或与已装插件冲突；
`api_version` 缺失或不合法；`hooks` 指向的 `模块:函数` 不存在；`commands[].name` 不合法或与同插件内重名；
`permissions` 里有未知权限名（**未知权限必须拒绝加载，不许忽略**——忽略等于给了免费的未知能力）；
`when` 表达式解析失败；`platforms` 与当前平台不匹配（`MT-7002` 的另一分支，文案不同）。

**`runtime` 的合法值（单一真源就是这一行，别处只许引用）**：

| 合法值 | 档位 | 什么意思 | 依据 |
|---|---|---|---|
| `"python"` | **Tier A** | 桌面：宿主自带 CPython + 每插件 venv，全 PyPI | ADR-0019 / ADR-0021 §2 |
| `"wasm"` | **Tier B** | RustPython-on-wasm（桌面 wasmtime / 鸿蒙 wasmi），**只有纯 Python 包**，**禁止数据加工** | ADR-0021 §6.1 |
| `"dotnet"` | Tier A 的第二个客户端 | **只承诺桌面**；鸿蒙上安装前拒绝 | ADR-0021 §4「不做」+ §6.5 |
| `"declarative"` | **Tier C** | TOML 规则 + 宿主 Rust 解释器，四端一致 | ADR-0021 §2 |

> **枚举之外的取值一律拒绝加载**（不许当"未知值"放过）：Tier B 的预算与 §3.15 的限制全靠这个字段判定，
> 放过一个拼错的 `runtime`，等于让插件绕过 2000 ms 预算与数据加工禁令。
>
> **不引入同义词**：[`plugin-harmony-plan.md`](plugin-harmony-plan.md) §6.1 曾用 `"native"`/`"builtin"` 描述档位，
> 它们分别是 `"python"`/`"declarative"` 的同义说法。**同义词不许进 manifest**（STD-D01：一处定义），
> 档位由 `runtime` 推导即可。

**`runtime = "wasm"` 时的追加校验**（依据 ADR-0021 §6，缺一条即拒绝）：

| 项 | 规格 | 为什么 |
|---|---|---|
| `[wasm] artifact` + `[wasm] sha256` | 必填；`sha256` 与加载产物逐一比对 | 内容寻址；防"版本号对了、跑的是别的模块"（同 `abi_schema_hash` 的理由） |
| `requirements` / `requirements_lock` | **禁止非空**——Tier B 不装包（无 pip、无 venv） | 冻进 `rustpython.wasm` 的只有 stdlib；纯 Python 包随插件包分发，由 `imports_scan` 列明 |
| `platforms` 里的 `ohos` | 由静态 import 扫描生成；出现任何 C 扩展 import → 该平台判 unsupported | §7.5 末段 + `plugin-harmony-plan.md` §6.2 |
| `limits.timeout_ms` | 不得超过 2000（鸿蒙 wasmi 预算），超了按 2000 截断并警告 | ADR-0021 §6.1-2 |
| 钩子组合 | 声明了打字路径钩子（`before_layout`/`after_layout`/`on_document_change`/`on_selection_change`）→ `ohos` 判 unsupported | §3.15.3（wasmi 在 10–50 ms 内只能处理几十个节点） |

### 9.3 生命周期状态机

```
DISCOVERED ──校验清单──► VALIDATED ──用户授权──► GRANTED ──spawn worker──► RUNNING
     │                       │                    │                        │
     │                    清单错                拒绝授权                  崩溃/超时
     ▼                       ▼                    ▼                        ▼
  SKIPPED                REJECTED            DISABLED                 FAULTED ──退避──► RUNNING
                                                                           │
                                                                     3 次故障/10min
                                                                           ▼
                                                                      QUARANTINED（需用户手动重试）
```

| 状态 | 用户可见 | 可否执行钩子 |
|---|---|---|
| `VALIDATED` | 插件列表里显示"需要授权 N 项" | ✗ |
| `GRANTED` | 正常 | ✓（首次钩子调用时起 worker） |
| `DISABLED` | 灰显 + 原因 | ✗ |
| `FAULTED` | 黄标"插件 X 出错过" | ✓（退避后） |
| `QUARANTINED` | 红标"已暂停" + "重试" | ✗ |

### 9.4 签名与信任

**单一事实源在 [`plugin-security.md`](plugin-security.md) §5**（本地插件 / 市场插件、ed25519 清单签名、
TOFU、撤销列表）。本文只规定插件包格式侧的三条：签名覆盖 `plugin.toml` + 所有文件哈希；
**权限集属于被签名内容**（改权限必须重签）；未签名插件在 `plugin.toml` 之外**再存一份**用户信任记录（含目录哈希）。

---

## 10. 落地任务与验收

### 10.1 任务映射（沿用现有编号；新增任务由 D-A 分配，STD-D10 只增不删）

| 任务 | 内容 | 本文对应章节 | 依赖 |
|---|---|---|---|
| **T-30** | `matia-plugin` 骨架 + `plugin.toml` 解析 + 权限模型 + 进程隔离骨架 | §2.6 §5 §9 | 无 |
| **T-31** | `presenter/plugin_cmds.rs` 动态命令表 | §8.1 | T-30 |
| **T-32** | `undo.rs` 加 `PatchSource::Plugin` + 分桶 + 精确来源比较 + `redo()` | §2.3 §5.9 | T-30 |
| **T-33** | `presenter/plugin_api.rs`（`DocumentApi` 端口）+ 本文 §3 的 69 个 API 面 | §3 | T-30/T-32 |
| **T-34** | 3 个示例插件 + 测试 | `plugin-examples.md` | T-31/T-33 |
| **新增 A** | **结构性 patch（`Edit::{Insert,Remove,Move}`）**：解禁中间插入 | §3.14 | T-32（同租约） |
| **新增 B** | **UI 描述符 + 双端渲染器 + ABI v3** | §8.2–8.3 | T-31、FFI 租约 |
| **新增 C** | **鸿蒙声明式插件解释器（H1）** | §7.5 | T-33 |
| **新增 D** | **P1 属性通道（format v4）** | §3.13 | 独立 ADR（格式变更） |
| **新增 E** | **鸿蒙 CPython spike（H2，带 kill 条件）** | §7.5 | OHOS SDK（`tools/fetch-ohos-sdk.sh`） |
| **新增 F** | **`matia.compute` 能力下沉**（数组运算 / 分组统计 / 排序 / 去重 / 矩阵基本运算，宿主 Rust 实现）——**Tier B 禁止数据加工后的替代物** | §3.15.1 §3.15.5 | ADR-0021 §2.3；`work-split.md` 的 **T-068**（8 人日） |
| **新增 G** | **两套运行时对拍测试矩阵**（同一插件在 Tier A 与 Tier B 上行为一致：同一输入 → 同一 `Patch`/同一输出字节） | §3.15 §7.4 | ADR-0021 §4「代价」；`work-split.md` 的 **T-069**（5 人日） |
| **新增 H** | **Tier B 性能预算测试**（200 ms / 2000 ms 两个预算 + fuel trap + `TIER_B_NODE_LIMIT` 边界） | §3.15.2–3.15.4 | `work-split.md` 的 **T-070**（3 人日） |

> **任务编号的对照（别把两套编号混了）**：本表沿用的是 **ADR-0019 的两位数 T-30…T-34**；
> `docs/dev/work-split.md` 用的是 **三位数 T-0NN**，其中 **`T-030`…`T-034` 已被"三端壳/测量口径/视觉基线/`.mdeck`"占用**
> （编号只增不删、不复用）。所以插件任务在 `work-split.md` 里落成 **T-063…T-067**（依次对应 T-30…T-34），
> 新增的 F/G/H 落成 **T-068/T-069/T-070**。**鸿蒙侧运行时任务（T-35…T-40）不在这张表里**，
> 在 [`plugin-harmony-plan.md`](plugin-harmony-plan.md) §10。

### 10.2 机检判据表（**每条测试名都是 `[待实现]`，今天不存在**）

| # | 要求 | 测试/命令 | 状态 |
|---|---|---|---|
| N1 | 插件命令前缀 `plugin.<id>.` | `test_plugin_command_id_prefixed` | `[待实现]` |
| N2 | 插件命令不进内置 230 | `test_plugin_commands_never_enter_builtin_registry` | `[待实现]` |
| N3 | 内置表仍是 230 | `test_command_registry_is_platform_independent`（既有） | `[已存在]` |
| N4 | 跨插件不误合并撤销 | `test_undo_does_not_merge_across_plugins` | `[待实现]` |
| N5 | 全局撤销顺序（O2） | `test_undo_global_order_across_sources` | `[待实现]` |
| N6 | 中间插入 O(1) patch | `test_undo_structural_insert_is_o1` | `[待实现]` |
| N7 | 插件崩溃不影响宿主 | `test_plugin_crash_does_not_kill_host` | `[待实现]` |
| N8 | 超时被硬杀且回滚 | `test_plugin_timeout_kills_and_rolls_back` | `[待实现]` |
| N9 | 事务回滚逐字段相等 | `test_plugin_txn_rolls_back_on_crash` | `[待实现]` |
| N10 | 未授权 `net` 必拒 | `test_plugin_net_denied_without_permission` | `[待实现]` |
| N11 | 未授权 `fs.write` 必拒 | `test_plugin_fs_write_denied_without_permission` | `[待实现]` |
| N12 | 只读钩子写文档必拒 | `test_plugin_write_in_readonly_hook_rejected` | `[待实现]` |
| N13 | `after_layout` 不改几何 | `test_layout_hook_cannot_change_geometry` | `[待实现]` |
| N14 | 插件不进 `Registry` | `grep -c 'ExporterId' crates/matia-plugin/` = 0 | `[待实现]` |
| N15 | 插件公开面不含 `&Tree`/`*mut` | `grep -nE '&(mut )?Tree|&(mut )?Node|\*mut|\*const' crates/matia-plugin/src/**/*.rs` 只出现在 `impl` 内部 | `[待实现]` |
| N16 | API 版本门 | `test_plugin_api_version_gate` | `[待实现]` |
| N17 | 确定性（同输入两次同字节） | `test_e2e_deterministic_across_runs`（既有）+ 插件版 `test_plugin_export_is_deterministic` | 既有 + `[待实现]` |
| N18 | UI 描述符两端一致 | `test_plugin_ui_manifest_identical_across_shells` | `[待实现]` |
| N19 | release 拒绝 `inproc` | `test_release_build_refuses_inproc` | `[待实现]` |
| N20 | 错误码 7xxx 与 i18n | `test_error_codes_are_stable_and_unique`（既有）+ `test_i18n_key_sets_equal`（既有，**加 `error.cat.plugin` 后必须仍绿**） | 既有 |

### 10.3 需要改动其他文档/脚本的精确清单（**不由本文作者直接改，交给 owner**）

| 目标 | 改什么 | 理由 |
|---|---|---|
| `docs/dev/standards/03-platform.md` STD-P05/P06 | "除 `matia-ffi` 外" → "除 `matia-ffi` 与 `matia-plugin` 外" | pyo3/进程控制需要 FFI 边界（§2.6） |
| `tools/check-code-rules.py` | R3/R5 的 crate 列表加 `matia-plugin`（并给它同 `matia-ffi` 的待遇） | 让例外界限可机检，而不是靠评审记忆 |
| `docs/dev/engine-capability-spec.md` §9.5 | 错误段追加 `MT-7007..7034`（本文用到的编号；**7034 = `tier_b_bulk`，本次 Tier B 收窄新增**） | 单一事实源在 §9.5，本文只引用（STD-D01） |
| `docs/dev/engine-capability-spec.md` §9.7 | 修正"P1 是 3 个示例中 2 个的前置"这一结论 | 见 §11.1（示例改为 text 落编号，不依赖 props） |
| `docs/dev/product-boundary.md` N-14 / §2.5 | 把"插件/脚本/扩展点 = M6+ / 不做"改为指向 ADR-0019（已立项，T-30…T-34） | 同一事实两处矛盾（STD-D01）；现在 §2.5 写着"不做"，ADR-0019 写着"最核心" |
| `tools/api-surface.txt` | T-33 落地时 `--gen-api-surface` 重生成 | R8 |
| `crates/matia-i18n/i18n/*.toml`（5 份） | 加 `error.cat.plugin` + `plugin.err.*` 文案 | STD-P13 构建期硬门 |
| `docs/verify/presenter.verify.md` | 加 N1/N2/N4/N5 四条 + 测试 | G5 清单 |

### 10.4 未决项（每条：选项 + 代价 + 我的推荐；**没有"待定就完事"**）

| # | 未决 | 选项与代价 | 推荐 |
|---|---|---|---|
| U1 | 中间插入 | X 位置 diff（1.21 MiB/次）/ Y 只追加 / Z 结构性 patch（O(1)） | **Z 为目标，v1 用 Y**（§3.14） |
| U2 | 撤销顺序 | O1 只撤人类 / O2 分桶+全局 seq / O3 单栈 | **O2**（§5.9） |
| U3 | 属性通道 | A Node 加字段 v4 / B 侧表 / C 子节点 | **A**，v1 走"能力探测 + 明确报错"（§3.13） |
| U4 | Python 分发 | 系统 / bundled / bundled+venv | **bundled + 每插件 venv**（§7.1） |
| U5 | 鸿蒙 | H1 声明式 / H2 自建 CPython / H3 远程 | **H1 上线；H2 只 spike（有 kill 条件）；H3 企业可选**（§7.5） |
| U6 | `inproc` 是否保留 | 删 / 保留（release 禁用） | **保留但 release 硬禁**（§5.8） |
| U7 | `net` 默认是否放开 | 默认放 / 默认关 | **默认关**（安全 §3.2） |
| U8 | `before_layout` 是否可写 | 可写（每次重排 RPC）/ 只读注解 | **可写但禁用 `fs/net/exec` + 50 ms 预算 + 5 次超时自摘**（§4.3） |

---

## 11. 与前序文档的三处冲突（必须由 owner 裁决，本文给立场）

### 11.1 P1（props）是不是示例的前置？——**不是，可绕开**（修正 `engine-capability-spec.md` §9.7 的结论）

§9.7 写"3 个示例里 2 个写不出来（因为没 props）"。**这个结论不成立**，理由：

1. **编号是"派生内容"，本质属于 `text`**：排版印出来的是"3-2"这串字符，`props.number` 只是索引用的元数据。
   把编号写进 `text` 既能让版面正确，又能在导出/检索/打印后仍然对——**props 反而不是必需**。
2. **答案与题目的关联可以用生成的引用文本表达**：`Answer.text = "见例 3-2"` 是可见内容；
   若插件需要"点一下跳到题目"，那才是 props 的需求，属于**增强**（v1.1，P1 落地后）。
3. **参考文献格式化同理**：输出是一批 `Paragraph` 的 `text`（GB/T 7714 的字符串），按文档顺序插入即可。
4. **Excel 导入**：输出是 `Table/TableRow/TableCell` 的 `text`（引擎今天就认这三类 `kind`，虽不排版但能存能导出——
   `engine-capability-spec.md` §1.3 说 `TableCell` 是"丢"，指排版丢弃，**不指存不下**）。

所以：**3 个示例全部不依赖 props**，`plugin-examples.md` 就是按这个口径写的；P1 仍要做（S-08/TD-13），
但它从"插件前置"降级为"插件增强"。这条修正**不减少** P1 的价值（`Heading.level`/`Link.href` 仍然需要它），
只是把插件引擎从一串依赖里解放出来。

### 11.2 `product-boundary.md` N-14 / §2.5 说"插件 M6+ / 不做"

原文（`docs/dev/product-boundary.md:95`、`:262`）：`N-14 插件系统 / 扩展包商城 … M2 前范围冻结`、`§2.5 插件/脚本/扩展点 → M6+`。
而 ADR-0019（更晚的决策，老板拍板）说"插件是项目最灵魂的地方"。

**裁决建议**：ADR-0019 优先；`product-boundary.md` 的 N-14 改为"**引擎能力已立项（ADR-0019），商城仍 M6+**"——
即把"插件引擎"与"插件市场"拆开，前者已立项，后者仍是 N-14。这样两处不再矛盾（STD-D01）。

### 11.3 `MT-6xxx` 在 `Code` 枚举里**不存在**（既有漂移，顺手记一笔）

`03-platform.md` STD-P02 与 `docs/verify/ffi.verify.md` 引用了 `MT-6003`，`Matia-产品需求文档-v2.0.md` §28 列了
`MT-6001/6002/6003`，但 `crates/matia-core/src/error.rs:14-52` 的 `Code` 只到 `InternalInvariant = 5001`。
→ **插件错误段（MT-7xxx）落地时必须同时决定 6xxx 怎么办**（补进枚举 / 从文档删除），
否则 `test_error_codes_are_stable_and_unique` 与文档会长期对不上。这不是本文范围，但**必须有人认领**。
