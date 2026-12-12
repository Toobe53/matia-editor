# STD-A · API 设计规范

> 族前缀 `STD-A`。权威来源：`Matia-产品开发文档-v1.1.md` §22（`Exporter`）、§26（模块契约表）、
> §27（扩展点）、§28（错误码）、§32（接口稳定性 R1–R5），`Matia-开发规范.md` §3/§5/§8。
> 本文件由 `tools/check-standards.py`（G2c）解析：表格格式固定，检查方式只能取 `00-index.md` §2 的标记。

## 1. 适用范围

`crates/` 下所有库 crate 的对外类型、trait、错误枚举、可见性修饰，以及新增导出格式的接入方式。

## 2. 规则表

| 编号 | 等级 | 规则 | 检查方式 | 违反示例 |
|---|---|---|---|---|
| STD-A01 | MUST NOT | `matia-core` 的 `line/`、`page/` 生产代码不得出现 `f32`/`f64`，长度一律 `Length`（1/1000pt，ADR-0002） | G2b R1 | `let w = 12.0 * 1.5;` 或 `box.x as f64 + pad as f64` |
| STD-A02 | MUST NOT | `matia-core` 非测试代码不得出现 `unwrap() .expect( panic! println! dbg!`，错误必须是值（§3） | G2b R2 | `ZipArchive::new(Cursor::new(bytes)).unwrap()` |
| STD-A03 | MUST NOT | 除 `matia-ffi` 外不得出现 `unsafe`；FFI 内每块必须有 `// SAFETY:` + ADR + 测试（§8 四条） | G2b R3 | `let p = unsafe { &*(ptr as *const LayoutResult) };`（core 内） |
| STD-A04 | MUST | 模块对外只承诺 §26 表内条目，其余一律 `pub(crate)`；新增公开项视为接口变更 | REVIEW | `pub fn layout_everything(tree: &Tree) -> Vec<Page>`（§26 表外的新自由函数） |
| STD-A05 | MUST | 公开 API 变更（新增/改签名/改语义）必须写进 `CHANGELOG.md` 的 `Changed`/`Removed`（§32 R5） | REVIEW | `pub fn page_point(..) -> Pt` 改成 `-> Pt2`，`CHANGELOG` 无对应行 |
| STD-A06 | MUST NOT | 公开类型字段只增不删；删字段=破坏性变更，走 §30 三步（§32 R3） | REVIEW | `pub struct PageSetup { pub width: Length }` 删掉 `pub margin_x` |
| STD-A07 | MUST | 错误码编号只增不改语义、全局唯一（`Code` 枚举显式判别值），`test_error_codes_are_stable_and_unique` 钉死已分配编号（§28 规则 1 / §32 R4） | G4 test_error_codes_are_stable_and_unique | `DocUnreadable = 1009,`（把已发布的 `MT-1001` 改成 1009，老日志与用户手册全部对不上） |
| STD-A08 | MUST | `Display` 必须含编号与类别（`MT-1001（error.cat.doc）`），用户文案由 UI 按编号取，core 不写中文文案（§28 规则 3） | G4 test_error_display_contains_code | `#[error("不是有效的 .mta 容器")]`（硬编码中文、无编号，换语言与检索都做不到） |
| STD-A09 | MUST | 新导出格式 = 实现 `Exporter` + `Registry::with_builtin()` 注册一行，内核零改动（§22 / §27） | G4 test_registry_has_three_builtin_exporters | `pub fn layout_to_docx(res: &LayoutResult) -> Vec<u8>`（第 4 个自由函数，复制遍历页→块→字形） |
| STD-A10 | MUST | `ExporterId` 的字符串与枚举往返一致，且是注册表唯一键（大小写/别名不分叉） | G4 test_exporter_id_roundtrip | `id()` 返回 `"pdf"`，`from_str("PDF")` 却 `Err` |
| STD-A11 | MUST | `capabilities()` 必须如实声明"装不下什么"，缺口在导出**前**报错（§22 要求 2，MT-4001） | G4 test_capability_gap_is_reported_before_export | `fn capabilities(&self) -> Capabilities { Capabilities::all() }`（`.xlsx` 谎称支持分栏） |
| STD-A12 | MUST | 新增 trait 方法必须给默认实现，否则破坏既有实现者（§32 R2） | REVIEW | `fn export_batch(&self, n: usize) -> u32;`（无 body，所有实现者编译失败） |
| STD-A13 | MUST | 库 crate 的 `lib.rs`（`matia-cli` 为 `main.rs`）必须有 `#![deny(unsafe_code)]` | G2b R5 | 文件头只有 `use` 语句，没有 `#![deny(unsafe_code)]` |
| STD-A14 | MUST | `Box::leak` 必须同行或上一行有 `LEAK-OK` 标记，否则视为泄漏 | G2b R4 | `let s: &'static str = Box::leak(name.into_boxed_str());` |
| STD-A15 | SHOULD | 错误 `detail` 只放路径/字段名/数值，不得含用户文档正文（§28 规则 2） | REVIEW | `detail: doc.text.chars().take(80).collect::<String>()` |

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
