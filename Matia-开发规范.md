# Matia 开发规范

> 适用范围：`crates/` `shells/` `tools/` 全部代码，以及 `.github/` 配置
> 执行方式：**能自动检查的都自动检查**（G1/G2/G3），**不能自动检查的靠这份文档 + review**
> 与其它文档的关系：开发文档 v1.1 定"什么时候做什么"；本文定"代码长什么样"

---

## 0. 五条总纲

1. **宁可多写一个类型，不要多传一个 `bool`**（`bool` 参数是 bug 的温床）。
2. **错误是值，不是异常**：能返回 `Result` 的绝不 `panic`。
3. **确定性优先**：任何影响排版输出的计算不得依赖时间、随机、环境（locale/时区/系统字体）。
4. **边界写清楚**：每个跨语言/跨线程/跨进程的接口，必须注释"谁分配、谁释放、多久有效"。
5. **注释解释"为什么"，不解释"是什么"**（代码本身说明是什么）。

---

## 1. 文件与模块组织

| 规则 | 说明 |
|---|---|
| 一个文件一个主概念 | 文件名 = 主概念（`line_break.rs` 只放断行） |
| 文件 ≤ 600 行 | 超过就拆（AI 最容易写超长文件） |
| 函数 ≤ 60 行 | 超过先问"是不是做了两件事" |
| 嵌套 ≤ 4 层 | 超过用早返回或抽函数 |
| `mod.rs` 只做导出 | 不放实现 |

**反例**

```rust
// layout.rs（1800 行，同时做断行、分页、浮动体、脚注）
pub fn layout_everything(...) { /* 1200 行 */ }
```

**正例**

```rust
// line/mod.rs
mod break_paragraph;
mod kinsoku;
mod punctuation;
pub use break_paragraph::break_paragraph;
pub use kinsoku::{is_line_head_forbidden, is_line_tail_forbidden};
pub use punctuation::compress;
```

---

## 2. 命名

| 对象 | 规则 | 例 |
|---|---|---|
| crate | `matia-<层>` | `matia-core` |
| 模块 | 名词、单数 | `font`, `line`, `page` |
| 函数 | 动词短语 | `break_paragraph`, `place_floats` |
| 类型 | 名词、无前缀 | `LayoutResult`, `Length`, `Patch` |
| 常量 | `SCREAMING_SNAKE` | `LINE_PENALTY_HYPHEN` |
| 错误 | `<动作>Error` | `LayoutError`, `ExportError` |
| 测试 | `test_<module>_<行为>` 或 `test_reg_<issue>_<简述>` | `test_line_kinsoku_head_all_chars` |
| 文档清单项 | 与测试名一致 | 见 §7 |

**禁止**：拼音变量名、`data2`、`tmp`、`foo`、单字母（循环下标 `i` 除外）、中文标识符。

**反例**

```rust
let piao_jia = 12;              // 拼音
let data2 = compute();          // 编号后缀
let tmp = layout(b);            // 无意义名
let flag: bool = true;          // bool 参数/变量
```

**正例**

```rust
let line_height: Length = Length::from_pt(12);
let metrics = compute_metrics(&block);
let layout = layout_page(&block);
let is_last_line: bool = line.index + 1 == line_count;   // 名字说清"是什么的 bool"
```

---

## 3. 错误处理

| 层 | 用什么 | 允许 `unwrap` 吗 |
|---|---|---|
| `matia-core` | `thiserror` 自定义枚举 | **不允许**（测试里允许，且要 `expect("原因")`） |
| `matia-presenter` | `thiserror` + 上下文 | 不允许 |
| `shells/*` | `anyhow` 收集上下文 | 只在启动阶段允许，且必须打日志 |
| `tools/` | `anyhow` | 允许（脚本） |

**反例**

```rust
pub fn load(bytes: &[u8]) -> Document {
    let zip = ZipArchive::new(Cursor::new(bytes)).unwrap();   // 用户给个坏文件就崩
    let content = zip.by_name("content.json").unwrap();
    serde_json::from_reader(content).unwrap()
}
```

**正例**

```rust
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("不是有效的 .mta 容器（zip 解析失败）")]
    NotZip(#[source] zip::result::ZipError),
    #[error("缺少必需文件：{0}")]
    MissingEntry(&'static str),
    #[error("content.json 解析失败：{0}")]
    BadJson(#[source] serde_json::Error),
    #[error("文档格式版本 {found} 高于本版本支持的 {supported}")]
    VersionTooNew { found: u16, supported: u16 },
}

pub fn load(bytes: &[u8]) -> Result<Document, LoadError> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(LoadError::NotZip)?;
    let content = zip.by_name("content.json").map_err(|_| LoadError::MissingEntry("content.json"))?;
    let doc = serde_json::from_reader(content).map_err(LoadError::BadJson)?;
    Ok(doc)
}
```

**规则**：
- 错误枚举必须实现 `std::error::Error`（`thiserror` 自动）；
- 面向用户的错误信息用中文，**不含内部路径**；
- 同一个错误不要在两层重复包装。

---

## 4. 日志

| 规则 | 说明 |
|---|---|
| 用 `tracing`，不用 `println!` | `core` 里出现 `println!` 直接 G2 拦（自定义 lint） |
| 级别语义 | `error` 用户可见失败；`warn` 可恢复异常；`info` 关键流程；`debug` 诊断；`trace` 逐帧 |
| 结构化字段 | `tracing::debug!(page = n, "layout page")`，不要拼字符串 |
| **禁止**记录 | 文档正文、用户路径、文件名、剪贴板内容、API key |
| 频率 | 热路径（每帧）只允许 `trace` |

**反例**

```rust
println!("打开文档失败: {}", path);                      // 泄露路径 + 用错工具
tracing::info!("layout took {} ms for page {} with {} boxes", ms, p, n); // 拼字符串，无法筛选
```

**正例**

```rust
tracing::debug!(elapsed_ms = ms, page = p, boxes = n, "layout page done");
```

---

## 5. 定点数（本项目的头号纪律）

**规则**：`crates/matia-core/src/{line,page}/` 下**禁止出现 `f32` / `f64`**。所有长度用 `Length(i32)`，单位 1/1000pt。

**反例**

```rust
let width = 12.0 * 1.5;                       // f64，跨端会漂
let x = box.x as f64 + padding as f64;        // 混用
```

**正例**

```rust
use crate::geom::Length;

let line_height: Length = Length::from_pt_milli(18_000);      // 18pt
let x: Length = box_x + padding;                              // Length 实现 Add
let ratio_ok = (natural - target).abs() * 1000 <= target * 5; // 0.5% 误差，整数比较
```

**验收**：CI 静态检查（G2 的一部分）会在 `line/` `page/` 目录里搜 `f32|f64`，命中即红。

---

## 6. 文档注释

| 规则 | 说明 |
|---|---|
| 公开 API 必须有 `///` | `#![deny(missing_docs)]` 在 `lib.rs` 开启 |
| 注释写"为什么"和"边界条件" | 不写"这个函数计算宽度" |
| 单位必须写 | `/// 行宽，单位 1/1000pt` |
| 不变量写成 `# Panics` / `# Errors` / `# Invariants` 段 | |

**反例**

```rust
/// 计算宽度
pub fn width(b: &Box) -> Length { ... }
```

**正例**

```rust
/// 计算盒子的自然宽度（不拉伸、不断行的理想宽度）。
///
/// # 单位
/// 返回值为 1/1000pt 的定点整数（见 ADR-0002）。
///
/// # 不变量
/// - 返回值 ≥ 0
/// - 对同一输入多次调用结果相同（无缓存副作用）
///
/// # 为什么不是 f64
/// 跨平台浮点结果可能差 1ulp，累积后会导致断页位置不同。
pub fn natural_width(b: &Box) -> Length { ... }
```

---

## 7. 测试

### 7.1 命名

| 类型 | 命名 | 例 |
|---|---|---|
| 单元 | `test_<module>_<行为>` | `test_line_kinsoku_no_head_punct` |
| 回归 | `test_reg_<issue>_<简述>` | `test_reg_412_widow_in_two_column` |
| 差分 | `test_diff_<语料>_<指标>` | `test_diff_plain_han_line_breaks` |
| 三端 | `test_xplat_<层>` | `test_xplat_pdf_coords` |

### 7.2 必须验证清单

每个模块在 `docs/verify/<module>.verify.md` 有清单；**每条必须对应一个测试名**，CI 校验。

**反例（清单有、测试是空的）**

```rust
#[test]
fn test_line_width_tolerance() {
    // TODO
}
```

**正例**

```rust
#[test]
fn test_line_width_tolerance() {
    let doc = fixture("typography_probe.mta");
    let layout = layout(&doc);
    for line in layout.lines() {
        let err = (line.natural - line.target).abs();
        assert!(err * 200 <= line.target.max(1), "行宽误差超 0.5%: {line:?}");
    }
}
```

### 7.3 测试禁止

| 禁止 | 原因 |
|---|---|
| 依赖系统字体 | 换机器就红 |
| 依赖本地时区/locale | 同上 |
| `assert!(true)` / 空断言 | 为过门槛而写 |
| 修改断言使旧测试通过 | 最危险：等于自己改答案 |
| `#[ignore]` 长期挂着 | 要挂就写 issue 并注明原因 |

---

## 8. `unsafe`

**默认禁止。** 例外必须同时满足四条：① 有 `// SAFETY:` 注释说明前置条件；② 有 ADR；③ 有测试覆盖；④ 每个块能被 review 单独指出。

**反例**

```rust
let p = unsafe { &*(ptr as *const LayoutResult) };   // 无 SAFETY 注释、无生命周期说明
```

**正例**

```rust
// SAFETY: 调用方保证 `ptr` 由 matia_layout() 产生、在 matia_free() 之前有效，
// 且同一时刻只有一个线程持有它（由 FFI 层的 Mutex 保证，见 matia-ffi/src/handle.rs）。
let layout = unsafe { &*(ptr as *const LayoutResult) };
```

**允许的例外**（仅这些）：`matia-ffi` 的 FFI 边界、SIMD 加速（如将来需要）、OS 系统调用封装。

---

## 9. 依赖

| 规则 | 说明 |
|---|---|
| 许可证白名单 | MIT / Apache-2.0 / BSD-2 / BSD-3 / ISC / Unicode-3.0 / Zlib |
| 禁止 | GPL / AGPL 系 |
| **采用（允许）** | `HarfBuzz`（ADR-0018）；`rustybuzz`/`harfrust` 备选。边界换算禁过 `f64` |
| 引入前 | 写一行理由进 PR：为什么现有依赖不够 |
| 版本 | 用 workspace 统一版本；升级走月度窗口 |
| 传递依赖 | 同样受 `cargo-deny` 约束 |

**反例**

```toml
[dependencies]
harfbuzz-rs = "0.9"      # 与"字体 shaping 自研"直接冲突
```

**正例**

```toml
[dependencies]
ttf-parser = "0.25"      # 只读 OpenType 表，不做 shaping 决策（ADR-0001 允许）
```

---

## 10. 性能

| 规则 | 阈值 |
|---|---|
| 热路径（每帧）禁止分配 | 用 `SmallVec` / 复用 buffer |
| 禁止在循环里 `clone()` 大结构 | 用引用或 `Arc` |
| 断行 DP 的候选表复用 | 每段不重新分配 |
| 字形缓存必须走 LRU | 命中率 < 90% 要告警 |
| 禁止 `O(n²)` 且 n 可能 > 1000 | 大文档会被打死 |

**反例**

```rust
for box in &page.boxes {
    let copy = page.boxes.clone();          // 每轮克隆整页
    if copy.iter().any(|b| b.id == box.id) { ... }
}
```

**正例**

```rust
let index: HashMap<NodeId, usize> = page.boxes.iter().enumerate().map(|(i,b)| (b.id, i)).collect();
if index.contains_key(&box.id) { ... }
```

---

## 11. 国际化

| 规则 | 说明 |
|---|---|
| 代码里禁止硬编码中文 | 一律 `title_key: I18nKey`，文案在 `crates/matia-i18n/i18n/*.toml` |
| 缺键行为 | **构建期失败**（`cargo test -p matia-i18n` 校验五语言键集合一致），不是运行期回退 |
| 数字/日期 | 走 ICU 格式化，不手工拼 |
| 布局 | 文案容器留 ±40% 余量（德语/阿语更长） |

**反例**

```rust
let title = "导出 PDF";                                  // 硬编码
```

**正例**

```rust
let title = i18n::t(I18nKey::FileExportPdf);             // 键在 i18n/*.toml 里五语言齐备
```

---

## 12. 并发与所有权

| 规则 | 说明 |
|---|---|
| 渲染线程与编辑线程分离 | 编辑线程不直接碰 GPU |
| 跨线程数据 | `Arc<T>` + 不可变快照；禁止 `Arc<Mutex<Document>>` |
| 帧数据 | 双缓冲 + 显式归还（ADR-0010、开发文档 §18.3） |
| 禁止 | `static mut`；裸指针跨线程 |

**反例**

```rust
static mut FONT_CACHE: Option<FontCache> = None;   // 未定义行为
```

**正例**

```rust
static FONT_CACHE: OnceLock<Arc<FontCache>> = OnceLock::new();
```

---

## 13. 提交与 PR

| 项 | 规则 |
|---|---|
| 提交信息 | `type(scope): 中文主题`；body 写"改了哪个不变量"；结尾 `fix #N` |
| 一个提交一件事 | 不要把格式化与功能混在一起 |
| PR 大小 | ≤ 3 天工作量；超过拆 |
| PR 描述 | 用 `.github/pull_request_template.md`，8 道门逐项勾 |
| 禁止 | 直推 main；强推已合入的分支；提交 `dbg!`/`println!`/`todo!()` |

**反例**

```
fix bug
update code, 顺便调整了格式
```

（四个问题：没有 `type(scope)`、没写"改了哪个不变量"、混入了格式化、没有 `fix #N`。）

**正例提交信息**

```
feat(core.page): 跨页表格支持表头重复

为什么：教辅/论文的跨页表需要每页重复表头，人工加不现实。
不变量：B1 压力书第 37–41 页断页位置不变（差异率 0%）。
fix #218
```

---

## 14. 禁止清单（十条，命中即打回）

1. `core` 里 `unwrap` / `expect` / `panic!`
2. `line`/`page` 目录里出现 `f32` / `f64`
3. 硬编码中文文案
4. `println!` / `dbg!` 留在提交里
5. `unsafe` 无 `// SAFETY:` 注释
6. 修改测试断言使失败变通过
7. 修改 `baselines/` 或 `docs/verify/` 条目（非人工批准流程）
8. 引入 GPL 依赖或 HarfBuzz 系
9. 热路径里的 `clone()` / 每次分配
10. 单文件 > 600 行 / 单函数 > 60 行（除非有注释说明原因）

---

## 15. 提交前自检表

```
[ ] cargo fmt --all --check 通过
[ ] cargo clippy --workspace --all-targets -- -D warnings 通过
[ ] cargo deny check 通过
[ ] 新增行为有测试，且测试名进了 docs/verify/
[ ] 没有 unwrap / f64（core/line/page）/ println! / 硬编码中文
[ ] 公开 API 有 /// 注释，单位与不变量写清楚
[ ] commit body 写了"改了哪个不变量"
[ ] PR ≤ 3 天量，描述里的 8 道门已勾
[ ] 若动了基线：走的是 bless 流程，且贴了变化页截图
```

---

## 16. 这份规范的维护

- 新增规则：改本文 + 若可自动检查，同步加到 `ci.yml` / clippy 配置
- 删除规则：**必须写 ADR**（因为每条规则背后都有一次事故或一次权衡）
- 每条规则都应能回答："不遵守会怎样？"——答不上来的规则删掉
