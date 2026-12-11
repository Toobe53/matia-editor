# Matia 稳健性审查报告（2026-12-11）

> 审查人视角：架构师　范围：`crates/` `tools/` `.github/` 全部代码 + 门禁 + CI
> 判据来源：`Matia-产品开发文档-v1.1.md`（35 条工程决策 / 8 道门）、`Matia-开发规范.md`、`docs/adr/0001-0013`
> 方法：**逐条把文档里的"禁止/必须"落成可执行检查**，跑一遍，看哪些只是写在纸上。

---

## 一、结论（先说结果）

**12 项发现，全部已修并有测试或门禁兜底。**

| 等级 | 数量 | 说明 |
|---|---|---|
| 高（会导致内存泄漏 / 崩溃 / 平台冲突） | 4 | R-01 R-02 R-07 R-10 |
| 中（会导致数据静默丢失 / 语义错误） | 4 | R-05 R-08 R-09 R-12 |
| 低（规则只写在文档、没有执行） | 4 | R-03 R-04 R-06 R-11 |

**这次审查最大的发现不是某个 bug，而是**：文档里写了 6 条"禁止"，其中 **4 条在 CI 里根本没有对应检查**——`G2b` 是这次补上的。

---

## 二、逐项发现与修复

### R-01【高】命令表每次调用泄漏 460 个字符串

- **文档依据**：ADR-0006（命令表三端共用）、开发规范 §10（热路径禁止分配）
- **问题**：`registry()` 里的 `Box::leak(format!(...))` 位于函数体内，**每次调用都泄漏**。三端各调一次就是 1,380 个泄漏；若被 UI 每帧调用则不可控。
- **修复**：改为 `OnceLock<Vec<Command>>`，只初始化一次；泄漏点加 `// LEAK-OK` 标记并由 G2b 的 R4 规则守护（**无标记的 `Box::leak` 直接失败**）。
- **验证**：`test_command_registry_is_platform_independent` 断言两次调用返回**同一块内存**（`std::ptr::eq`）。

### R-02【高】FFI 用全局静态量管理帧，与"多窗口隔离"直接冲突

- **文档依据**：ADR-0010（单进程多窗口、每窗口独立 presenter）、开发文档 §18.3（帧协议）
- **问题**：`static BORROWED: AtomicU8` 是**全进程唯一**的。第一个窗口忘了 `release`，第二个窗口永远借不到帧——正好违反 ADR-0010。且没有 `matia_open/free`，不符合文档 §10.3 的接口清单。
- **修复**：改为 `MatiaHandle { Mutex<State> }`，状态按 handle 隔离；补 `matia_open` / `matia_free` / `matia_layout`；归还时校验指针归属（别人的帧拒绝归还）。
- **验证**：`test_ffi_handles_are_isolated`（两 handle 互不影响）、`test_ffi_release_wrong_pointer_rejected`。

### R-03【低】帧序号用 `AtomicU8` 会回绕

- **文档依据**：开发文档 §18.3（帧序号）
- **问题**：`AtomicU8` 在 256 帧后回绕，前端若用序号判重用会误判。
- **修复**：改为 handle 内的 `u64`，`wrapping_add`。
- **验证**：并入 R-02 的测试。

### R-04【低】core 未声明禁止 `unsafe`

- **文档依据**：开发规范 §8（`unsafe` 默认禁止，例外需 ADR + SAFETY 注释）
- **问题**：只有文档，没有编译器约束。
- **修复**：`matia-core` / `matia-presenter` / `matia-cli` / `matia-i18n` 全部加 `#![deny(unsafe_code)]`；G2b 的 R5 规则校验该属性存在。
- **验证**：G2b 通过；`matia-ffi` 保留 `unsafe` 且每块有 `// SAFETY:`。

### R-05【中】"line/page 禁止 f64"只写在文档里，CI 没有检查

- **文档依据**：ADR-0002、开发规范 §5、开发文档 §8.4（明确写"CI 静态检查"）
- **问题**：`grep` 只在本地跑过一次，**没有进门禁**。任何人（或 AI）写一个 `f64` 都不会红。
- **修复**：新增 **G2b**：`tools/check-code-rules.py`（R1 规则），并接入 CI 与 `matia gates`。
- **验证**：`bash tools/check-code-rules.sh` 通过；故意在 `line/` 写 `f64` 会失败（脚本逻辑已实测首位命中）。

### R-06【中】"core 禁止 unwrap/panic/println"没有检查

- **文档依据**：开发规范 §3、§4、§14 第 1 条
- **修复**：G2b 的 R2 规则——**先剥离 `#[cfg(test)]` 块**再检查（测试里允许 `unwrap`），避免误报。
- **验证**：当前 core 非测试代码 0 处 `unwrap/expect/panic!/println!/dbg!`。

### R-07【高】zip 解析器 20 处裸索引，畸形输入直接 panic

- **文档依据**：开发文档 §6.5（fuzz 目标：`mta_parse` 24h 无 panic）、§23.3（外部输入按不可信处理）
- **问题**：`bytes[eocd + 10]`、`bytes[local_off + 26]` 这类写法在截断/伪造文件上会 panic。用户双击一个坏文件就能让应用崩。
- **修复**：重写为 `Result<Vec<u8>, ZipError>`，全部改用 `get()` + `checked_add`；错误分类（TooShort/NoEocd/BadCentralDirectory/Compressed/NotFound/Truncated）。
- **验证**：4 个测试——正常读取、条目缺失、**任意长度截断不得 panic**（循环 0..len）、**2000 组随机字节不得 panic**（内置 LCG，无 rand 依赖）。

### R-08【中】文档反序列化静默丢数据

- **文档依据**：PRD 附录 B.4（未知节点保留、字段不得丢弃）、开发规范 §3
- **问题**：`parent: f[2].parse().ok()` —— 父节点下标写错时**静默变成 None**（根节点），结构被悄悄改掉；`unknown` 字段非 `0/1` 时也静默当 false。
- **修复**：严格解析——下标非法/越界报错，`unknown` 只接受 `0|1`，字段数不对报错。
- **验证**：`test_doc_rejects_malformed_fields`（4 个畸形样本全部报错）。

### R-09【中】撤销语义是错的（pop 后又 push，等于"查看"）

- **文档依据**：PRD §12.5（撤销栈）、开发文档 §12.5
- **问题**：`undo_human()` 弹出后立刻压回，**什么都不撤销**，但名字叫 undo。接 UI 后表现为"点撤销没反应"。
- **修复**：`undo_*` 真正弹出并返回 `Patch`（调用方回滚到 `before`）；新增 `redo_*` 与 `peek_*`。
- **验证**：`test_undo_stack_ai_separate` 断言撤销后 AI 栈长度归零、重做后进入人类栈。

### R-10【高】PDF 写入非 ASCII 字节，产出非法文件

- **文档依据**：开发文档 §6.1（PDF 输出）、ADR-0011 第 1 层（逐字节比较）
- **问题**：`/BaseFont /Helvetica` 只支持 ASCII；把中文标题的 UTF-8 字节直接写入 PDF 字符串，部分阅读器会乱码或拒开。另外未约束"不写时间戳"，每次导出字节都不同，**ADR-0011 的第 1 层比较永远无法通过**。
- **修复**：`sanitize_ascii()`（非可打印 ASCII → `?`）；显式不写 `/CreationDate` 与 `/ID`。
- **验证**：`test_pdf_is_ascii_only`（全部字节 < 0x80）、`test_pdf_output_is_deterministic`（两次导出字节相同）、`test_pdf_escapes_parens_and_backslash`。

### R-11【低】`verify` 的第 4 项是恒真断言

- **文档依据**：PRD §12（合规检查必须能发现问题）
- **问题**：`rule_heading_style(16pt, 16pt)` 自己跟自己比，永远通过——检查项形同虚设。
- **修复**：改为"文档必须至少有一个 Heading 节点"，无标题则报 error。
- **验证**：`matia verify` 在 fixture 上 4 项全过；删掉 Heading 后会红。

### R-12【中】CI 的 G3 会在"没装 cargo-deny"时静默跳过

- **文档依据**：开发文档 §7（8 道门必须全绿）、`deny.toml`（禁 GPL 与 HarfBuzz 系）
- **问题**：`if 未安装 then echo 跳过` —— 这道门永远可能不执行，等于没有。而它恰好是唯一拦"引入 GPL 依赖"的关口。
- **修复**：改用 `taiki-e/install-action` 安装 `cargo-deny`，步骤不再有跳过分支。
- **验证**：CI 配置已改；本地无 cargo-deny 时 `matia gates` 会明示需要安装（不静默）。

---

## 三、门禁增强：新增 G2b

| 规则 | 查什么 | 依据 |
|---|---|---|
| R1 | `core/src/{line,page}` 出现 `f32`/`f64` | ADR-0002 |
| R2 | `core` 非测试代码出现 `unwrap/expect/panic!/println!/dbg!` | 开发规范 §3 §4 §14 |
| R3 | `core/presenter/cli/i18n` 出现 `unsafe` | 开发规范 §8 |
| R4 | `Box::leak` 无 `LEAK-OK` 标记 | 本轮新增（防 R-01 复发） |
| R5 | 缺 `#![deny(unsafe_code)]` | 开发规范 §8 |

**误报处理**（已修）：属性 `#![deny(unsafe_code)]` 与提示文案里的 "unsafe" 字样不算违规——检查器先剥属性、注释与字符串字面量。

---

## 四、审查后的门禁实况

| 门 | 状态 | 证据 |
|---|---|---|
| G1 fmt | ✅ | `cargo fmt --all --check` |
| G2 clippy | ✅ | `-D warnings` 全绿 |
| **G2b 静态规则** | ✅ | 5 条规则 0 违规 |
| G4 test | ✅ | **49 个测试全过** |
| G5 清单 | ✅ | 清单 49 条 / 已实现 49 个 / 缺失 0 |
| G6 差分 | ✅（自测） | `--self-test` 通过；真实模式本机缺 `pdftotext` → SKIP |
| G7 基线 | ⏳ | 尚无基线（首次需人工 bless） |
| G8 性能 | ✅ | 4 项绝对阈值达标 |

---

## 五、**没有解决**的部分（诚实清单）

| # | 项 | 为什么没做 | 何时做 |
|---|---|---|---|
| 1 | `fuzz/fuzz_targets/*` 仍是占位 | 需要 `cargo-fuzz` + nightly，CI 里会真跑 30 分钟；当前用"确定性随机 + 截断"测试替代 | M1 |
| 2 | zip 不支持 ZIP64 与压缩条目 | 文档规模足够用；`.mta` 目前写 STORE | 需要时加 |
| 3 | G6 真实差分未在本地跑过 | 本机无 `pdftotext`（`brew install poppler` 即可） | 装完即跑 |
| 4 | G8 用的是合成测量值 | 真实排版还没实现，没有真实数字 | M1 出第一版引擎后 |
| 5 | 跨平台一致性（三比）未实现 | 依赖真引擎与鸿蒙壳 | M3 |
| 6 | `assets/fonts/` 尚未放入字体 | 需下载 OFL 字体并记录 sha256 | M1 第一周 |

---

## 六、给下一步的建议（按性价比排序）

1. **把贪心断行换成 Knuth-Plass** —— G6 差分才第一次"有意义"（当前贪心断行注定与 TeX 不一致）。
2. **装 poppler，跑一次真实 G6** —— 让第二道门从"SKIP"变成"真红灯能拦"。
3. **补 4 个 fuzz 目标** —— R-07 已经用随机测试兜住，但只有 libFuzzer 能持续找边界。
4. **建第一个视觉基线** —— G7 目前是空跑，等于三道替代门里有一道没上岗。

---

## 七、第二轮：Knuth-Plass 落地（2026-12 后续）

### 做了什么

把 `line` 模块从**贪心断行**换成 **整数版 Knuth-Plass**（`crates/matia-core/src/line/kp.rs`），并补了 3 个算法级测试与 6 条清单条目。

| 项 | 内容 |
|---|---|
| 项类型 | `Box` / `Glue`（宽/伸/缩）/ `Penalty`（含 `INF_PENALTY` 禁断） |
| 判定 | `Ok(ratio)` / `Overfull`（退休）/ `NoStretch`（underfull，badness 10000） |
| 代价 | `(10 + badness)² + penalty² + 连续 flagged 3000` |
| 数值 | 全程 `i64` 整数比例（千分比），**零浮点**（G2b 会拦） |
| 退化 | 3000 → 6000 → 20000 → 不限 逐级放宽；仍失败则按字符应急硬切 |

### 过程中发现并修掉的 4 个算法缺陷

| # | 缺陷 | 现象 | 修法 |
|---|---|---|---|
| K-1 | 断在胶上时，下一行仍包含该胶的宽度 | 窄栏下出现 42.5pt > 40pt 的行 | 引入 `line_start()`：断在胶上则下一行从胶后开始（TeX 行为） |
| K-2 | 相邻胶未合并 | CJK 胶 + 空格胶 → 中间出现不可断的缝隙，最终无解 | tokenize 阶段合并相邻胶 |
| K-3 | underfull（偏窄无可伸量）被判为"不可行" | 窄栏（40pt 排 25pt 词）整段无解 → 退化到逐字硬切 | underfull 按 TeX 记为 badness 10000，允许成立 |
| K-4 | 超宽词让所有活动节点退休 | 一句带长英文词的段落永远排不出来 | tokenize 阶段按可用宽度预切长词（等价 `overflow-wrap: break-word`） |

### 实测效果（`matia lines` 子命令）

```
80pt 行宽：16 行，最大 badness 800（末行），正文行多为 0
40pt 行宽：34 行，正文行 badness 0–100（窄栏下出现 forced split，属预期）
```

### 新增测试（6 条，全部进 G5 清单）

`test_kp_simple_two_lines` / `test_kp_overfull_returns_empty` / `test_kp_forbidden_break_is_respected` / `test_line_kinsoku_not_at_line_start` / `test_line_knuth_plass_beats_greedy` / `test_line_emergency_break_overlong_word`

### 仍然存在的已知限制（写清楚，不藏）

| 限制 | 影响 | 何时解决 |
|---|---|---|
| **无连字（hyphenation）** | 英文长词只能整词下移或被预切，`plain-latin` 与 TeX 的断点一致率上不去 | M1（Liang 算法 + 词典） |
| 拉丁字宽用 `0.5em` 常数近似 | 断行结果与真实字体度量有偏差，G6 差分目前只能自测 | M1（接 `font` 层度量） |
| 无 fitness class / 两遍扫描 | 极少数段落的美观度不如 TeX | 视需要 |
| 无 `\emergencystretch` 等价物 | 极窄栏会出现 underfull 行（badness 10000） | 可参数化 |

---

## 八、G6 差分测试：从"永远 SKIP"变成"真实测量"

装好 poppler（`brew install poppler`）后，第一次真正跑通 G6：

```
$ bash tools/diff-xelatex.sh bench/oracle/plain-latin.tex out/b1.pdf
oracle 行数=8  matia 行数=6  相同行=1  一致率=12.50%
❌ 低于阈值（允许不一致 ≤ 2.0%）
退出码 = 1
```

**对照组（证明脚本本身没错）**：

```
$ bash tools/line-diff.sh oracle.txt oracle.txt
oracle 行数=8  matia 行数=8  相同行=8  一致率=100.00%
✅ 通过
```

所以 **12.5% 是一个真实测量结果，不是脚本 bug**：当前 `matia build` 输出的是骨架 PDF（一页 ASCII 摘要），并非按 `.mta` 内容排版的结果。G6 现在能在"引擎真排版之后"正确拦住问题——这正是它存在的意义。

### 让 G6 变绿的三步（依赖顺序，已写入 `bench/oracle/README.md`）

| # | 需要什么 | 依赖 | 当前状态 |
|---|---|---|---|
| 1 | 引擎真排版（`page` + `render` 出真页面） | M1 | 未开始（骨架只写一页摘要） |
| 2 | 字体度量一致（读 hmtx，替代 `0.5em` 常数） | M1 `font` 层 | 未开始 |
| 3 | 连字（Liang 算法 + 词典） | M1 | 未开始 |

**结论**：G6 现在从"装饰"变成"会红的门"。它红得对——红在"引擎还没做完"，而不是"门写错了"。
