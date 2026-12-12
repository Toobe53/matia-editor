# Matia 开发手册 · 日常篇

> 读者：每天要在这个仓库里干活的人（现在只有你）
> 目标：**从零到跑通一次构建 60 分钟；之后每天照着做，不用再想"下一步该干嘛"**
> 上游：`Matia-产品开发文档-v1.1.md`（流程与质量门的定义）、`Matia-开发规范.md`（代码怎么写）

---

## 第 1 章 · 第一天：60 分钟从零到跑起来

### 1.1 需要装什么

| 工具 | 版本 | 用途 | 装法 |
|---|---|---|---|
| Rust | `1.92.0` | 全部代码 | `rustup toolchain install 1.92.0` |
| Xcode CLT（macOS） | 最新 | 链接器、dSYM | `xcode-select --install` |
| `cargo-nextest` | 最新 | 跑测试更快、输出更好读 | `cargo install cargo-nextest --locked` |
| `cargo-deny` | 最新 | 许可证与安全审计（G3） | `cargo install cargo-deny --locked` |
| `cargo-llvm-cov` | 最新 | 覆盖率趋势（仅报告） | `cargo install cargo-llvm-cov --locked` |
| `cargo-fuzz` | 最新 | fuzz 目标 | `cargo install cargo-fuzz --locked` |
| **xelatex** | TeX Live 最新 | 差分测试真值（**仅测试**，不进产品） | `brew install --cask mactex-no-gui` 或最小 `texlive` |
| `poppler` | 最新 | PDF 转图、提取文本层 | `brew install poppler` |
| Docker Desktop | 最新 | 视觉基线（固定环境） | 官网下载 |
| DevEco Studio | `DEVECO_VERSION` | 鸿蒙壳 | 华为官网（**注册账号后才能下**） |

> **注意**：`xelatex` 与 `poppler` 只用于测试与基线，**永远不进 `Cargo.toml`、永不进发布包**（ADR-0004）。

### 1.2 拉代码并跑通

```bash
git clone <REPO_URL> matia && cd matia
rustup show                     # 应显示 1.92.0
cargo build                     # 第一次约 3–8 分钟
cargo run -p matia-cli -- --help
cargo run -p matia-cli -- build bench/b1-stress-book/book.mta -o out/b1.pdf
open out/b1.pdf                 # 能看到 100 页压力书即算跑通
```

### 1.2.1 一条命令搞定（推荐）

```bash
bash scripts/bootstrap.sh   # 新机器：工具链 → 字体校验 → 构建 → 门 → 样张
make gates                  # 日常：G1+G2+G2b+G4+G5
make sample                 # 出样张，肉眼看版面有没有坏
```

### 1.3 跑一遍全部门禁（本地版，等价于 make gates）

```bash
cargo fmt --all --check                     # G1
cargo clippy --workspace --all-targets -- -D warnings   # G2
cargo deny check licenses advisories bans   # G3
cargo nextest run --workspace --all-features             # G4
./tools/check-verify-list.sh                # G5（必须验证清单）
./tools/diff-xelatex.sh bench/oracle/plain-latin.tex out/b1.pdf   # G6
docker run --rm -v $PWD:/w matia-visual:latest /w/tools/check-baseline.sh  # G7
cargo run -p matia-cli -- bench-check       # G8（绝对阈值）
```

**全部绿 = 环境就绪。** 有一条红，先看第 7 章排错。

### 1.4 目录导航（三十秒找到东西）

```
crates/matia-core/        排版引擎（开源）
crates/matia-presenter/   功能与命令（闭源）
crates/matia-ffi/         NAPI / C ABI
crates/matia-cli/         命令行：build / verify / bench-check
shells/shell-desktop/     桌面三平台
shells/shell-ohos/        鸿蒙（ArkTS + eframe-ohos）
bench/b1-stress-book/     100 页压力书（防回归）
bench/oracle/             差分测试语料（含 .tex）
bench/corpus/formats/     历史格式语料（每版 3 份）
baselines/                视觉基线（人工批准，AI 禁止写）
docs/adr/                 13 条决策记录
docs/verify/              必须验证清单（每模块一份）
templates/                模板 T1–T10
```

---

## 第 2 章 · 仓库使用约定（速览）

| 事 | 怎么做 |
|---|---|
| 开工 | 先建 issue；分支名 `feat/<slug>` 或 `fix/<slug>` |
| 分支寿命 | **≤ 3 天**；超了就拆成两个 PR |
| 提交信息 | `type(scope): 中文主题`，body 写"为什么"；结尾 `fix #123` |
| 合并 | 只能 PR 合入 main；PR 描述必须勾完附录 C 检查单 |
| 发布 | 从 `release/mX` 打 tag，跑完整 CI，手动上传产物 |

`type` 取值：`feat|fix|docs|test|refactor|perf|chore|bench`
`scope` 取值：`core.font|core.line|core.page|core.doc|core.render|presenter|ffi|cli|shell.desktop|shell.ohos|i18n|ci|docs`

---

## 第 3 章 · 每天怎么开始（10 分钟）

```bash
git pull --rebase
gh run list --limit 3           # 看昨夜构建结果
```

**夜构建报告怎么读**（写在 issue #1 里）：

```
## nightly 2026-12-15
build   ✅  3 平台
test    ✅  1284 passed / 0 failed
verify  ✅  必须验证清单 62/62 命中
diff    ✅  断行一致 98.7% / 不变量全过
visual  ✅  B1 100 页 0 差异
bench   ✅  layout 1.82s / line 0.74ms / export 6.4s
```

- 任一行 ❌ → **今天第一件事就是修它**，不要先写新功能。
- `diff` 一致率比昨天掉 0.5% 以上 → 即使还过线，也要看一眼昨天的提交。
- `bench` 数字接近阈值（如 layout 2.9s / 3.0s）→ 提前处理，别等它红。

---

## 第 4 章 · 一周的节奏

| 时间 | 动作 | 产出 |
|---|---|---|
| 周一 | 开本周分支；把本周要做的事拆成 issue 并估时；Projects 看板更新 | 5–8 个 issue |
| 周二–周四 | 干活；每天 ≤ 3 天必须合入 | PR |
| 周三 | 自查：本周分支是否已超过 3 天没合 | 拆 PR 或降范围 |
| 周五 | 跑全门 → 发周构建 → 写周报（4 问） | `docs/weekly/YYYY-WW.md` |
| 周五晚 | 每周 fuzz 自动跑（`fuzz.yml`） | 结果进 issue #1 |

**周报 4 问**（20 行以内，别写流水账）：

1. 本周哪道门拦住了一次真实错误？（**没有 = 门形同虚设**）
2. AI 产出的代码被 review 改过几次？改在哪类问题（`unwrap`/浮点/超长函数/空断言）？
3. 有没有出现"想跳过 G6/G7"的冲动？为什么？
4. 下周如果不做事，最坏后果是什么？

---

## 第 5 章 · 一个功能从 0 到合并（完整走一遍）

**例子：给合规规则库加一条"章标题必须从奇数页开始"。**

### 步骤 1 · 开 issue

```markdown
## 要做什么
新增规则 rule/page.chapter-odd，检查每章是否从奇数页开始。

## 为什么
PRD §12 合规规则库；教辅/学位论文常见要求。

## 验收（必须可机器判定）
- [ ] 命令：`cargo nextest run -p matia-core rule_page_chapter_odd`
- [ ] 通过线：正例通过、反例报 error 且给出 fix
- [ ] 不影响 B1 排版（G7 不红）
```

### 步骤 2 · 开分支并写测试（先写测试）

```bash
git checkout -b feat/rule-chapter-odd-start
```

```rust
// crates/matia-core/src/verify/rules/page.rs
#[test]
fn test_rule_page_chapter_odd_detects_even_start() {
    let doc = fixture("chapter_starts_on_even_page.mta");
    let report = check(&doc, RulesetId::from("gb-thesis-cn"));
    assert!(report.has_error("page.chapter-odd"));
}

#[test]
fn test_rule_page_chapter_odd_passes_odd_start() {
    let doc = fixture("chapter_starts_on_odd_page.mta");
    let report = check(&doc, RulesetId::from("gb-thesis-cn"));
    assert!(!report.has_error("page.chapter-odd"));
}
```

### 步骤 3 · 实现（规则表 + check 函数）

```rust
[[rule]]
id = "page.chapter-odd"
title = "章标题必须从奇数页开始"
severity = "error"
check = "chapter_starts_on_odd_page"
fix   = "insert_blank_page_before_chapter"
```

### 步骤 4 · 补"必须验证清单"

`docs/verify/core.verify.md` 追加两行（**只增不删**）：

```
- [ ] 章从偶数页开始时能报错（test_rule_page_chapter_odd_detects_even_start）
- [ ] 章从奇数页开始时通过（test_rule_page_chapter_odd_passes_odd_start）
```

### 步骤 5 · 跑门 → 提交 → PR

```bash
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace --all-features
./tools/check-verify-list.sh
cargo run -p matia-cli -- build bench/b1-stress-book/book.mta -o out/b1.pdf
docker run --rm -v $PWD:/w matia-visual:latest /w/tools/check-baseline.sh
git commit -am "feat(core.verify): 新增章标题奇数页规则

为什么：教辅/学位论文常要求章从奇数页开始，人工检查易漏。
不变量：规则不应改变已有文档的排版结果（B1 基线不变）。
fix #123"
gh pr create --fill && gh pr checks --watch
```

### 步骤 6 · 合并后

- 确认 issue 自动关闭（`fix #123`）
- 若这条规则会影响模板 T1，另开 issue 更新模板与基线

---

## 第 6 章 · 修一个排版 bug（必须带回归用例）

**流程差异只有一处：第 1 步必须写出"能复现原 bug 的测试"。**

```rust
// 命名规则：test_reg_<issue号>_<简述>（ADR 见开发文档 §15.1）
#[test]
fn test_reg_412_widow_in_two_column() {
    let doc = fixture("bug_412_widow_2col.mta");   // 由缺陷样本裁出来
    let layout = layout(&doc);
    assert_eq!(widow_count(&layout), 0, "双栏下出现孤行");
}
```

- `sev:1` / `sev:2` → **没有这个测试，issue 不允许关闭**（会挂 `regression-required` 标签）。
- 修完之后，把该样本加入 `bench/b1-stress-book/`（如果它足够极端），让它以后每次 CI 都被排一遍。

---

## 第 7 章 · 排错清单（红了怎么办）

| 症状 | 先查什么 | 常见原因 |
|---|---|---|
| **G1 fmt 红** | `cargo fmt --all` 后看 diff | 手写缩进；AI 生成了非标准格式 |
| **G2 clippy 红** | 报错行 + `#[allow]` 是否滥用 | 未使用变量、`clone` 可省、`unwrap` |
| **G3 deny 红** | `cargo deny check` 详细输出 | 新依赖是 GPL；新依赖有 RUSTSEC 公告 |
| **G4 测试红** | `cargo nextest run --no-capture` | 环境差异（字体/时区）；快照过期 |
| **G5 清单红** | `./tools/check-verify-list.sh --verbose` | 测试改名了但清单没改；新增了清单条目但没写测试 |
| **G6 差分红** | 先看是 `plain-*` 还是 `typography-probe` | `plain` 红 = 断行算法变了；`probe` 红 = 标点规则变了 |
| **G7 基线红** | `docker run ... check-baseline.sh` 看是哪几页 | 有人改了 `baselines/` 没走人工流程；或镜像版本变了 |
| **G8 性能红** | `matia bench-check --verbose` 看哪个指标 | 新加了 O(n²) 循环；字体缓存命中率掉了 |
| **鸿蒙构建失败** | `ohos.yml` 日志找 Rust target / SDK 路径 | SDK 未缓存；`aarch64-unknown-linux-ohos` 未装 |
| **测试本机过、CI 红** | 差异通常是字体与 locale | 测试里禁止依赖系统字体与本地时区 |

**连着两次同一条红都修不掉 → 第三次不要再试**，按开发文档 §16 记录到风险登记册，换个思路。

---

## 第 8 章 · AI 协作手册（这是本项目的核心工作方式）

### 8.1 给 AI 下任务的模板

```
上下文：仓库 matia，PRD v2.0 §X，开发文档 v1.1 §Y，本次任务 issue #N。
约束：
1. 长度只用 Length（i32，1/1000pt），禁止 f32/f64；
2. core 层禁止 unwrap/expect/println/文件 IO；
3. 改动必须附单元测试；若影响排版输出，说明期望的版面变化；
4. 不要修改 baselines/、tools/bless-baseline.sh、docs/verify/ 的任何条目、任何 workflow；
5. 完成后回答五个问题。
```

### 8.2 五个必答问题（AI 的交付物不是代码，是这五个答案）

1. **改了哪个不变量？**
2. **哪个测试证明它？**
3. **基线是否需要变？如果需要，是哪几页、为什么？**
4. **性能是否劣化？**
5. **是否需要 ADR？**

答案含糊 → 打回，不要看代码。

### 8.3 AI 绝对不能做的事

| 禁止 | 为什么 |
|---|---|
| 改 `baselines/` 或 `MANIFEST.sha256` | 等于给自己发合格证（ADR-0005） |
| 删 `docs/verify/` 里的条目 | 等于降低门槛（ADR-0013） |
| 关闭/跳过任何一道门 | ADR-0008 的整个前提就是门不可绕 |
| 改 `rust-toolchain.toml` 的版本 | 走月度窗口（ED16） |
| 把测试改成"能过"而不是"能验" | 最常见、最危险 |

### 8.4 AI 产出被 review 打回的五个高频原因

| 症状 | 真实原因 | 怎么改 |
|---|---|---|
| 大量 `unwrap` | 模型倾向"先跑通" | 要求返回 `Result` + 明确错误枚举 |
| 用 `f64` 绕开定点数 | 不知道跨端一致性约束 | 提示词里明确写，CI 也会拦 |
| 写 3000 行工具函数 | 不知道项目已有同类实现 | 先让它 `grep` 现有模块 |
| 测试断言为空 | 为过门槛而写 | G5 清单门会拦（但清单本身要人写） |
| 顺手改了不相关文件 | 缺边界意识 | 提示词里列出"只改这几个文件" |

---

## 第 9 章 · 每个月的固定动作

| 时间 | 动作 | 为什么 |
|---|---|---|
| 每月第一个周一 | 依赖批量升级（`cargo update`）+ 跑全门 | 〔ED16〕；升级可能改变渲染输出，要留出处理时间 |
| 每月第一周 | 看性能趋势（issue #1 里的历史） | 缓慢劣化只有趋势能发现 |
| 每月 | 新增 1 个历史格式语料（若该月有 format_version 变化） | 〔ED34〕 |
| 每月 | 更新 `docs/verify/` 清单（新增的重要不变量） | 清单只增不删，必须有人维护 |
| 每个 release | 归档调试符号 + 更新 CHANGELOG | 〔ED33〕、开发文档 §13.3 |

---

## 第 10 章 · 危险操作（做之前先想 30 秒）

| 操作 | 危险在哪 | 正确做法 |
|---|---|---|
| 改 `baselines/` | 会把"排歪"变成"正确" | 只能 `./tools/bless-baseline.sh` 且人工看图 |
| 删 `docs/verify/` 条目 | 降低质量门槛 | 删条必须写 ADR |
| 升级 Rust 版本 | 鸿蒙 target 可能挂 | 走月度窗口 + 单独跑 `ohos.yml` |
| 改 `.mta` 格式 | 旧文档打不开 | 新增 `Migration` + 语料库样本 |
| 加 GPL 依赖 | 与 Apache-2.0 引擎冲突 | `cargo deny` 会拦；别绕过 |
| 把真教辅放进仓库 | 版权事故 | 只放脱敏仿稿（〔ED32〕） |
| 在 core 里加文件 IO | 破坏可测试性与确定性 | IO 由上层注入 |

---

## 第 11 章 · 提交前自检（贴在显示器上）

```
[ ] 我改了哪个不变量，写进 commit body 了吗？
[ ] 新增行为有测试吗？测试名进清单了吗？
[ ] 有没有引入 f64 / unwrap / println？
[ ] G6 差分跑了吗？一致率变化能解释吗？
[ ] 如果基线变了，是我有意改的吗？走过 bless 流程吗？
[ ] 有没有动到 baselines/ docs/verify/ 的条目？
[ ] 这个 PR 是否 ≤ 3 天的量？
```

---

## 第 12 章 · 常见错误 10 条（都是真会发生的）

1. **在 `core` 里 `println!` 调试** —— 用 `tracing::debug!`，否则库会把日志喷到宿主。
2. **`Length` 和 `f64` 混用** —— `Length::from_pt(12)` 之后不要 `.0 as f64 / 1000.0` 再参与布局。
3. **测试依赖系统字体** —— 用 `bench/fixtures/fonts/` 里的固定字体。
4. **改了测试名却没改清单** —— G5 会红，但你会以为是测试挂了。
5. **以为 CI 与本地结果一样** —— 视觉/差分都依赖 Docker 与环境，务必用同一镜像。
6. **把 `main` 上的实验代码直接提交** —— 单人也要走分支，因为 AI 会大段改。
7. **忘记 `fix #N`** —— issue 不会自动关，看板会烂掉。
8. **性能问题到最后才发现** —— 每天看 bench 数字，不要等到 2.9s。
9. **同一个坑踩三次** —— 按规则，第三次必须记录到风险登记册并换方案。
10. **为了赶进度跳过 G6/G7** —— 这是唯一一条"跳过就等于项目失去安全网"的操作；真跳过必须在 PR 里附 ADR。

---

## 第 13 章 · 一句话总结

> **每天 10 分钟看夜构建，每周 5 个 issue，每月一次依赖升级，每个 PR 过 8 道门。**
> 这套节奏不需要天赋，只需要不被"这次先跳过"说服。
