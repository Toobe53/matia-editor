# STD-A · API 设计规范

> 族前缀 `STD-A`。权威来源：`Matia-产品开发文档-v1.1.md` §22（`Exporter`）、§26（模块契约表）、
> §27（扩展点）、§28（错误码）、§32（接口稳定性 R1–R5），`Matia-开发规范.md` §3/§5/§8。
> 本文件由 `tools/check-standards.py`（G2c）解析：表格格式固定，检查方式只能取 `00-index.md` §2 的标记。

## 1. 适用范围

`crates/` 下所有库 crate 的对外类型、trait、错误枚举、可见性修饰，以及新增导出格式的接入方式。

## 2. 规则表

| 编号 | 等级 | 规则 | 检查方式 | 违反示例 |
|---|---|---|---|---|
| STD-A01 | MUST NOT | `matia-core` 的 `line/`、`page/` 生产代码不得出现 `f32`/`f64`，长度一律 `Length`（1/1000pt，ADR-0002）；**ADR-0018 接入 HarfBuzz 后本条不放松**：`hb_position_t` 是 26.6 定点 `int32`，与 1/1000pt 的换算必须整数完成（见 A16） | G2b R1 | `let w = 12.0 * 1.5;` 或 `box.x as f64 + pad as f64` 或 `pos.x_advance as f32 / 64.0 * 1000.0` |
| STD-A02 | MUST NOT | `matia-core` 非测试代码不得出现 `unwrap() .expect( panic! println! dbg!`，错误必须是值（§3） | G2b R2 | `ZipArchive::new(Cursor::new(bytes)).unwrap()` |
| STD-A03 | MUST NOT | 除 `matia-ffi` 外不得出现 `unsafe`；FFI 内每块必须有 `// SAFETY:` + ADR + 测试（§8 四条） | G2b R3 | `let p = unsafe { &*(ptr as *const LayoutResult) };`（core 内） |
| STD-A04 | MUST | 模块对外只承诺 §26 表内条目，其余一律 `pub(crate)`；新增公开项视为接口变更 | REVIEW | `pub fn layout_everything(tree: &Tree) -> Vec<Page>`（§26 表外的新自由函数） |
| STD-A05 | MUST | 公开 API 变更（新增/改签名/改语义）必须写进 `CHANGELOG.md` 的 `Changed`/`Removed`（§32 R5） | REVIEW | `pub fn page_point(..) -> Pt` 改成 `-> Pt2`，`CHANGELOG` 无对应行 |
| STD-A06 | MUST NOT | 公开类型字段只增不删；删字段=破坏性变更，走 §30 三步（§32 R3） | REVIEW | `pub struct PageSetup { pub width: Length }` 删掉 `pub margin_x` |
| STD-A07 | MUST | 错误码编号只增不改语义、全局唯一（`Code` 枚举显式判别值），`test_error_codes_are_stable_and_unique` 钉死已分配编号（§28 规则 1 / §32 R4） | G4 test_error_codes_are_stable_and_unique | `DocUnreadable = 1009,`（把已发布的 `MT-1001` 改成 1009，老日志与用户手册全部对不上） |
| STD-A08 | MUST | `Display` 必须含编号与类别（`MT-1001（error.cat.doc）`），用户文案由 UI 按编号取，core 不写中文文案（§28 规则 3） | G4 test_error_display_contains_code | `#[error("不是有效的 .mta 容器")]`（硬编码中文、无编号，换语言与检索都做不到） |
| STD-A09 | MUST | 新导出格式 = 实现 `Exporter` + `Registry::with_builtin()` 注册一行，内核零改动（§22 / §27）。**ADR-0019 澄清**：插件运行期导出的格式**不走这条**——它不进 `Registry`、不分配 `ExporterId`、不占用 M7 冻结的"内置输出形态"名额，只经插件导出钩子由 `matia-plugin` 自己写出文件 | G4 test_registry_has_three_builtin_exporters | `pub fn layout_to_docx(res: &LayoutResult) -> Vec<u8>`（第 4 个自由函数，复制遍历页→块→字形）；或把 `plugin.<id>.docx` 塞进 `Registry` |
| STD-A10 | MUST | `ExporterId` 的字符串与枚举往返一致，且是注册表唯一键（大小写/别名不分叉） | G4 test_exporter_id_roundtrip | `id()` 返回 `"pdf"`，`from_str("PDF")` 却 `Err` |
| STD-A11 | MUST | `capabilities()` 必须如实声明"装不下什么"，缺口在导出**前**报错（§22 要求 2，MT-4001） | G4 test_capability_gap_is_reported_before_export | `fn capabilities(&self) -> Capabilities { Capabilities::all() }`（`.xlsx` 谎称支持分栏） |
| STD-A12 | MUST | 新增 trait 方法必须给默认实现，否则破坏既有实现者（§32 R2） | REVIEW | `fn export_batch(&self, n: usize) -> u32;`（无 body，所有实现者编译失败） |
| STD-A13 | MUST | 库 crate 的 `lib.rs`（`matia-cli` 为 `main.rs`）必须有 `#![deny(unsafe_code)]` | G2b R5 | 文件头只有 `use` 语句，没有 `#![deny(unsafe_code)]` |
| STD-A14 | MUST | `Box::leak` 必须同行或上一行有 `LEAK-OK` 标记，否则视为泄漏 | G2b R4 | `let s: &'static str = Box::leak(name.into_boxed_str());` |
| STD-A15 | SHOULD | 错误 `detail` 只放路径/字段名/数值，不得含用户文档正文（§28 规则 2） | REVIEW | `detail: doc.text.chars().take(80).collect::<String>()` |
| STD-A16 | MUST | **HarfBuzz 边界只许整数换算**（ADR-0018 第 1 项）：`hb_position_t`（26.6 定点 `int32`）↔ `Length`（1/1000pt）的换算必须在**受 `G2b R1` 扫描的目录**内实现，用 `i64` 中间量 + 半格进位，**不得经 `f32`/`f64`**；全仓只允许一处实现（禁止第二个平行换算函数） | G2b R1 | 新增 `shape/hbconv.rs` 里写 `(v as f64 / 64.0 * 1000.0).round() as i32`（`shape/` 尚未纳入 R1 扫描 → 该文件放在这里等于逃检） |
| STD-A17 | MUST | **插件宿主 API 的每个 `pub fn` 必须登记公开面**：`matia-plugin` 暴露给插件的每个函数在 `tools/api-surface.txt` 有行、并在 `CHANGELOG.md` 记录；**不得出现接收 `&Tree`/`&mut Tree`/`&Node`/`*mut Node` 的签名**（AGENTS.md H4 的编译期表达） | G2b R8 | `pub fn session(&self) -> &mut Tree`（把文档内存直接交给插件；R8 会让它暴露在公开面里，评审必须当场打回） |

## 2.1 转向后新增的边界（有编号的在上表，未机械化的在这里）

2026-12-12 两项 ADR 让"接口边界"多出了三类东西。**能写编号的已进上表；写不出机械化检查的，写在这里并注明靠什么守。**

| # | 边界 | 依据 | 今天靠什么守 | 机械化在哪 |
|---|---|---|---|---|
| **B-1** | 插件只能经文档 API 读写（AGENTS.md H4）；宿主不给 `&mut` 文档 | ADR-0019 | 上表 A17（R8 公开面会把它暴露出来）+ 评审 | **无**。T-33 要把"`matia-plugin` 的 `pub fn` 参数里不得出现 `Tree`/`Node`/`*mut`"写成静态规则 |
| **B-2** | `presenter` 不得依赖 `matia-plugin`（依赖方向单向） | ADR-0019 | `docs/dev/module-ownership.md` §1.1 的依赖表 + 评审 | **无**。T-30 落地时同步在 `deny.toml` 加 `bans`，或在 ownership 表里登记后人工核对 |
| **B-3** | `shape/` 只出"字形 + 位置"，**不得**出现断行/分页/两端对齐的符号 | ADR-0018 第 6 项 | 评审 | **无**。T-25 落地时用 `grep -n 'fn break_\|fn paginate\|fn justify' crates/matia-core/src/shape/` 作为人工判据 |
| **B-4** | 内置输出形态 / 内置命令表的冻结不受插件影响 | STD-R02（冻结条款）、STD-P08（命令表 230 条） | 已有的两个测试：`test_command_registry_is_platform_independent`（内置表 230 不变）、`test_registry_has_three_builtin_exporters`（内置 3 形态不变） | **已机械化**，见 `00-index.md` §4 的适用性澄清 |

> **为什么 B-1…B-3 不写成 `[REVIEW]` 规则**：本规范集的自检（`[G2c]`）要求每条 `[REVIEW]` 规则在
> `.github/pull_request_template.md` 有逐字一致的勾选项。本轮是**文档重写**（代码一行没改），
> 加 `[REVIEW]` 规则会立刻把模板与族文件拉成不一致 → `make gates` 变红。
> 所以这三条先以 B 编号存在，机械化任务（T-33）落地时再升成正式 STD 规则 + 模板勾选项。

## 3. 反例与正例（代码）

### A01 定点数（ADR-0002）

```rust
// ❌ 反例：line/ 里混浮点，跨端差 1ulp → 断点偏移
let line_width = glyph.advance as f64 * scale;
let fits = line_width <= target as f64;

// ✅ 正例：整数比较，0.5% 容差用乘法表达
let line_width: Length = glyph.advance * scale_milli / 1000;
let fits = line_width <= target;
let within_half_percent = (line_width - target).abs() * 200 <= target.max(1);
```

### A16 HarfBuzz 26.6 定点边界（ADR-0018 第 1 项）

```rust
// ❌ 反例：过 f64/f32。ARM 与 x86 的 round 差 1ulp → 长行 advance 累积 → 断点漂移（ADR-0002 的初衷被绕过）
let adv = Length::from_milli((pos.x_advance as f64 / 64.0 * 1000.0).round() as i32);

// ✅ 正例：全整数。26.6 → 1/1000pt 是 (v*1000)/64，用 i64 中间量 + 半格进位（±32）做四舍五入
// 唯一实现放在受 G2b R1 扫描的目录（T-21 前放 line/，之后随 shape/ 一并纳入）
pub fn hb266_to_milli(v: i32) -> Length {
    let n = i64::from(v);
    let scaled = if n >= 0 { (n * 1000 + 32) / 64 } else { (n * 1000 - 32) / 64 };
    Length::from_milli(scaled as i32)      // 上界：|v| ≤ 2^31/64 px ≈ 3.3e6 px，×1000/64 仍在 i32
}
pub fn milli_to_hb266(v: Length) -> i32 {
    let n = i64::from(v.milli());
    let scaled = if n >= 0 { (n * 64 + 500) / 1000 } else { (n * 64 - 500) / 1000 };
    scaled as i32
}
// 判据：性质测试抽样 1e5 个 i32 值，|hb266_to_milli(v) − v*1000/64| ≤ 32/64 pt = 半格；
//       且 hb266_to_milli(milli_to_hb266(x)) 在 |x| ≤ 16e6 时生产方向 0、反向 ≤ 8 milli（26.6 的格是 15.625 milli，往返必然丢半格）（1/1000pt）
```

### A17 插件边界：不给内存，只给 API

```rust
// ❌ 反例：把文档内存交给插件。插件一崩，宿主的 Tree 处于未定义中间态，撤销栈也对不上
pub fn session(&mut self) -> &mut Tree { &mut self.doc }
pub extern "C" fn matia_plugin_tree(h: *mut MatiaHandle) -> *mut Node { /* … */ }

// ✅ 正例：视图 + 命令式写接口；一次插件调用 = 一个事务 = 一个 Patch
pub struct NodeView<'a> { id: &'a str, kind: &'a str, text: &'a str }   // 只读快照，不持引用回宿主
pub trait DocumentApi {
    fn select(&self, kind: &str) -> Vec<NodeView<'_>>;
    fn set_props(&mut self, id: &str, key: &str, value: &str) -> Result<(), PluginError>;
    fn txn(&mut self, source: PatchSource) -> Result<(), PluginError>;  // 边界由宿主算 diff
}
// 判据（B-1，尚未机械化）：matia-plugin 的全部 pub fn 签名里不得出现
//   &Tree / &mut Tree / &Node / &mut Node / *mut / *const
```

### A02 错误是值

```rust
// ❌ 反例
pub fn load(bytes: &[u8]) -> Document {
    let zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    serde_json::from_reader(zip.by_name("content.json").unwrap()).unwrap()
}

// ✅ 正例
pub fn load(bytes: &[u8]) -> Result<Document, DocumentError> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(DocumentError::NotZip)?;
    let content = zip
        .by_name("content.json")
        .map_err(|_| DocumentError::MissingEntry("content.json"))?;
    serde_json::from_reader(content).map_err(DocumentError::BadJson)
}
```

### A07/A08 错误码（实现：`crates/matia-core/src/error.rs`）

```rust
// ❌ 反例：core 写中文用户文案、无编号 → UI 无法换语言，用户报错无法检索
#[error("打开文件失败")]
Open,

// ✅ 正例：编号是契约（显式判别值不可复用），类别 key 给 UI，detail 只放路径/字段名
pub enum Code {
    DocUnreadable = 1001,   // MT-1001，已发布 → 永不改号、永不复用
    DocMalformed  = 1002,
}
impl fmt::Display for MatiaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}（{}）：{}", self.code, self.code.category_key(), self.detail)
        // => "MT-1001（error.cat.doc）：content.json"
    }
}
```

### A09–A11 只有一个接入点

```rust
// ❌ 反例：第 4 种输出复制一遍"遍历页→块→字形"，且谎报能力
pub fn layout_to_docx(res: &LayoutResult) -> Vec<u8> { /* 260 行复制的遍历 */ }

// ✅ 正例：实现 trait + 注册一行，内核（render/ 之外）零改动
pub struct DocxExporter;
impl Exporter for DocxExporter {
    fn id(&self) -> ExporterId { ExporterId::Docx }
    fn capabilities(&self) -> Capabilities {
        // 诚实：docx 装不下分栏与浮动体
        Capabilities::default().without(Capability::MultiColumn)
    }
    fn export(&self, res: &LayoutResult, opts: &ExportOpts) -> Result<Vec<u8>, ExportError> { /* … */ }
}
// render/registry.rs:  Registry::with_builtin() 里加一行 .with(Box::new(DocxExporter))
```

## 4. 检查方式落地

| 标记 | 实际执行 | 失败长什么样 |
|---|---|---|
| G2b R1–R6 | `bash tools/check-code-rules.sh` → `tools/check-code-rules.py` | `❌ R1 crates/matia-core/src/line/mod.rs:88 出现浮点类型：…` |
| G4 | `cargo test --workspace`，测试名由 `cargo test --list` 核对存在性 | 测试缺失 → G2c 报"引用了不存在的测试" |
| REVIEW | `.github/pull_request_template.md` 的对应勾选项（见 §5） | 勾选项缺失 → G2c 报错 |

## 5. PR 模板勾选文案（与 `.github/pull_request_template.md` 逐字一致，G2c 比对）

- [ ] STD-A04 我只新增了开发文档 §26 表内承诺的公开 API
- [ ] STD-A05 API 变更已写进 CHANGELOG 的 Changed/Removed
- [ ] STD-A06 没有删除任何公开类型字段
- [ ] STD-A12 新增的 trait 方法都带了默认实现
- [ ] STD-A15 错误 detail 里没有用户文档正文（只有路径/字段名/数值）
