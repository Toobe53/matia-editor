# AI 加速开发指南（保全部功能 · 不降质量）

> **状态**：2026-12-13 起草，待无人值守开发会话在**下一个任务边界**采纳。
> **适用对象**：本仓库的 orchestrator / worker / integrator / verifier agent。
> **生效方式**：**不回溯当前批次、不中断当前任务**；从下一个任务/批次起生效。
> **前提**：产品范围不变（全部功能保留），只改**顺序、门禁分层、并行方式与文档流程**。
> **绝对路径**（任意 worktree 都可读）：
> `/Users/zhubinqi/Documents/创业项目/latex新时代客户端/docs/dev/ai-velocity-guide.md`

---

## §0 一页速读（六条规则，只记这个）

| # | 规则 | 一句话 |
|---|---|---|
| 1 | **门禁分三档** | `make fast`(<60s) 给 worker；`make land`(<5min) 给合并前；`make gates`(全 22 步) 只在**每批落地一次/夜间**跑 |
| 2 | **构建缓存** | `line-tables-only` + `sccache` + `nextest` + 持久 `target/integ`；禁止每批 `rm -rf target` |
| 3 | **拆串行热点** | `layout.rs` 拆子模块（现在 20/33 个任务都改它，W-EX 一次只许 1 人）；`app.rs` 同理 |
| 4 | **任务卡 + 独立验证** | 任务卡五要素、1–2h 时间盒；实现者不自己判绿，verifier 按验收标准验 |
| 5 | **文档单写者** | worker 只改代码+测试；CHANGELOG/verify/manifest/AGENTS/报告由 integrator 一批改一次；docx 周末生成 |
| 6 | **决策 SLA** | 每个"待拍板"给推荐默认值 + 24h 截止；到点走默认，不让 worker 停工等 |

**一句话**：不是让 AI 写得更快，而是让"写出来的东西"更快变成**绿色主干**。

---

## §1 为什么慢：实测账单（2026-12-13，8 核 macOS，带负载）

| 环节 | 实测 | 说明 |
|---|---|---|
| 温 `cargo check --workspace --all-targets` | **2.4 s** | 写代码内循环不慢 |
| 冷 `cargo check` | 93 s | 换分支/删 target 后 |
| 单 crate 单测（core lib） | 63 s | 编译+跑 |
| `cargo clippy --workspace --all-targets` | **97 s** | 全门固定成本 |
| **G5 清单门** `check-verify-list.sh` | **173 s** | 单步 3 分钟：每次 `cargo test --list` 重编译全部测试 |
| 死代码门 | ~23 s | |
| **全量 `make gates`** | **6–15 分钟** | 空载 160–390 s；本次与 2 个 worker 测试并发时 9 分钟未跑完 |
| 集成 target 冷构建 | **20–30 分钟** | `target/integ` 被删后实测约 25 分钟 |
| 每个 worker 提交前 | **完整 22 门** | `worker.sh gate` 逐行解析 Makefile，全跑 |
| 合并队列每个候选 | **再完整 22 门** | 3 候选 = 3 次全门 |
| 热点文件 | `layout.rs` 3783 行 | 33 个租约任务里 **20 个**要改它，W-EX 同时只许 1 个 writer |
| 文档类改动占比 | **29%** | 1597 次文件改动中 477 次是 md/docx |
| 机器 | 8 核 | 4 worker + integrator + 门禁共享 |
| 待决策 | 26 处"待拍板/待裁决"、12 个"不可派"任务 | worker 会停下等 |
| 工具 | sccache/nextest/快链接器未装；dev 为完整 debug（target 13 GB） | |

**结论**：写代码不是瓶颈；**门禁 ×2 遍、冷构建、单文件串行、文档/决策等待、返工**才是。

---

## §2 规则一：门禁三档（最大收益，先做这个）

### 2.1 三档定义

| 档 | 目标 | 内容 | 谁在什么时候跑 |
|---|---|---|---|
| **fast** | < 60 s | `rustfmt --check`（仅改动文件）+ `cargo clippy -p <改动 crate> --all-targets -- -D warnings` + `cargo test -p <改动 crate> --lib` + `tools/check-code-rules.sh` | **每个 worker 每次改完**；收据写 `fast` |
| **land** | < 5 min | fast + 受影响集成测试（任务卡指定）+ `check-dead-code.py` + **缓存版 G5** | integrator 在**每个候选合并前** |
| **gates** | 全 22 步 | 现有 `make gates` 全套（含负控制、G6、性能门、清单锁） | **每批落地一次 / 夜间 / 发布前**，不阻塞编辑 |

### 2.2 硬规则

1. **worker 禁止跑全门**：`worker.sh gate` 默认走 fast；需要跑全门时显式 `--full` 并在任务卡说明理由。
2. **integrator 每批只跑一次全门**：把同批 2–3 个候选先各自 land，再合进**一个**集成树跑 `make gates`；绿则落 main（main 仍保持绿）。
3. **收据必须绑 commit + 档位 + 耗时**，例如：
   `GREEN  commit=<sha>  tier=land  gates=5/5  212s  clean`
4. **全门失败时**：用候选的 land 收据做二分回退，而不是全批重跑；回退后记录原因。

### 2.3 G5 的 173 秒怎么消掉（必做）

现状：`check-verify-list.sh` 每次都 `cargo test --workspace --all-features -- --list`，重编译全部测试。
改法（任选一，推荐 1+2）：

1. **缓存清单**：键 = `hash(git ls-files docs/verify/*.verify.md tests 相关文件)`；键未变则复用上次的测试名清单，< 5 s；键变才跑 `cargo test --list`。
2. **只在 land 档跑**：fast 档不跑 G5；G5 从"每次编辑"降级为"每个候选合并前"。
3. **对齐 features**：`--list` 与 `cargo test` 用同一套 features，避免因 feature 差异触发二次编译。
4. **负控制必须保留**：造假测试名 → G5 仍必须红（加一条缓存相关的负控制：缓存命中时注入假名仍红）。

### 2.4 哪些门只进夜间/批次（不要删）

- 9 组负控制（r1/r2/r3/r7/r8/pixel/manifest/g6/perf）
- G6 排版熔断、G7 视觉基线（有基线后）、G8 性能门
- 清单锁、known-missing、规范自检、docx 生成
- **它们不是"删掉"，是"错峰"**：夜间跑全量，白天只跑 fast/land。

---

## §3 规则二：构建与测试工具链（半天投入，长期收益）

### 3.1 Cargo profile（先做，零风险）

```toml
# Cargo.toml
[profile.dev]
debug = "line-tables-only"   # 保留行号栈；target 从 13GB 降到约 5–6GB，链接显著变快

[profile.test]
debug = "line-tables-only"
```

- release 已是 `line-tables-only`，dev/test 也已改 `line-tables-only`（R-52③，2026-12-14；调试变量不可见时临时 `CARGO_PROFILE_DEV_DEBUG=2`）。
- 验收：`du -sh target/debug` 明显下降；panic 栈仍有 `file:line`；全门仍绿。

### 3.2 编译缓存与快速链接

```bash
brew install sccache          # 或 cargo install sccache
cargo install cargo-nextest --locked
# 每个 worker 的 shell 里：
export RUSTC_WRAPPER=sccache
```

- 目前 4–6 个 worker 各有 `target/<name>`，**同样的 340 个依赖在每棵树重复编译**；sccache 跨 target 共享缓存，冷构建 20–30 分钟 → 几分钟。
- `cargo nextest run`：测试执行快 2–3 倍，支持 `--partition` 分片给多个 agent。
- 快速链接器（macOS）：`zld`/`lld` 可选，先测 `cargo build` 链接耗时再决定。
- **持久化 `target/integ`**：禁止每批 `rm -rf target/integ`；磁盘不够时优先清旧的 `target/<worker>`，而不是清集成树。

### 3.3 并发与机器

- 8 核上同时跑 4 worker + integrator + 全门会互相踩。规则：
  - 全门测试 `--test-threads=4`，留核给 agent；
  - 重门（G6/性能/负控制）放到 agent 空闲窗口或夜间；
  - 长门禁用 background job，不阻塞 agent 下一步。

---

## §4 规则三：拆串行热点（结构收益最大）

### 4.1 为什么必须拆

`layout.rs` 3783 行，33 个租约任务里 **20 个**要改它；它是 W-EX 单写者文件——**能同时改核心的只有 1 个 worker**。加 agent 只会排队。

### 4.2 拆分顺序（先纯移动，后改语义）

1. **纯移动**（1 天，零行为变化）：`layout.rs` →
   - `layout/mod.rs`（公开门面 + `pub use`，保持 API 一字不变）
   - `layout/blocks.rs`（Block/BlockKind/Line/Glyph 等类型）
   - `layout/items.rs`（PageItem/Page/PageImage 等）
   - `layout/slides.rs`（`layout_slides`/双版式）
   - `layout/coords.rs`（`page_point`/坐标契约）
   - 既有 `build.rs`/`stack.rs` 不动
2. **契约冻结**：`PageSetup` 字段集、`PageItem` 变体、`layout_*` 入口签名、插件文档 API——先写契约测试，再允许并行。
3. **租约改粒度**：W-EX 从"layout.rs 一个文件"改成 `layout/blocks.rs`、`layout/items.rs`、`layout/slides.rs` 各自一个 owner；`layout/mod.rs` 仍单写者（只做 re-export/注册）。
4. `app.rs`（5786 行）同理拆 `app/{mod,canvas,panels,menu}.rs`。

### 4.3 验收

- `cargo test -p matia-core --lib` 全绿；三份样张 sha 不变；`tools/api-surface.txt` 仅 re-export 变化；
- 拆完后 3–4 个 worker 可以同时改不同子模块，W-EX 排队时间显著下降。
- 负控制：故意在两个子模块同时改同一公共类型 → 编译失败（说明边界仍有效）。

---

## §5 规则四：任务卡 + 独立验证（减少返工）

### 5.1 任务卡模板（每个任务必须五要素）

```
目标：一句话（用户可感知的结果）
拥有文件：<显式列表>（不在此列的文件不许改）
验收命令：<fast/land 命令 + 至少一条 e2e>
不许碰：<共享文档/热点文件/别人的 W-EX>
时间盒：1–2 小时；超时先交半成品 + 下一步计划，不许硬拖
```

### 5.2 独立验证

- **实现者不自己判绿**：另派 verifier（只读）按验收标准写/跑测试；实现者只负责让测试变绿。
- 验收标准先于实现（契约测试/失败测试先行），避免"自己写测试证明自己对"。
- 3 处回归全部来自契约变更（见 `docs/dev/architecture-review-2026-12.md`）——**契约先行**是最高杠杆的返工预防。

### 5.3 返工红线

- 同一任务第二次返工 → 停下来写 3 行根因（是契约、测试、还是任务卡不清），再继续。
- 禁止"为了让测试变绿"改断言/放宽阈值（ADR-0012）。

---

## §6 规则五：文档单写者（砍掉 29% 的 churn）

### 6.1 分工

| 文件 | 谁写 | 频率 |
|---|---|---|
| `CHANGELOG.md` | integrator（从本批 commit 自动汇总） | 每批一次 |
| `docs/verify/*.verify.md` + `tools/verify-manifest.lock` | integrator（从测试源码生成 + bless） | 每批一次 |
| `docs/dev/active-leases.md` | integrator（worker 只报，不自己改） | 每批一次 |
| `docs/dev/work-split.md` / `worker-requests.md` | integrator | 每批一次 |
| `progress/*报告` + `*.docx` | integrator / 周末 | **不再每批生成** |
| `AGENTS.md` | 人类 + integrator（保持 ≤300 行） | 低频 |

### 6.2 自动化

- CHANGELOG：`git log --no-merges <last>..HEAD --format=...` 生成草稿，integrator 只补"已知残留"。
- verify 清单：从测试源码抽 `test_*` 名称 + 断言，生成清单候选；只有语义变化才人工 bless。
- docx：`make docs` 改为每周一次或发布前一次，不进入每批门禁。
- AGENTS：详情下沉到 `docs/ai/context.md`，入口只留"能改变行为"的规则。

### 6.3 给 agent 的上下文纪律

- 每个任务只带 **1 页任务卡 + 相关文件清单**；不要要求 worker 通读 2 万行 docs。
- 探索性阅读交给只读 subagent；根 agent 只保留决策与验收上下文。

---

## §7 规则六：合并队列与并行（缩短落地时间）

1. 候选先各自跑 `make land`（快），拿到带 commit 的 land 收据。
2. integrator 把同批 2–3 个候选合进**一个**集成树，跑**一次** `make gates`；绿则 `git merge --ff-only` 落 main。
3. 失败：用各候选的 land 收据二分定位，退回问题候选；**不要**全批重跑。
4. 并发上限：同时最多 8 个 worker，但 W-EX 热点按 §4 拆完后才允许 >4 个同时改 core。
5. **main 永远绿**：全门是准入门，不是事后通知。

---

## §8 规则七：决策 SLA（OPC 的隐形瓶颈）

- `progress/待你拍板-*` 每条必须写：**推荐选项 + 默认生效时间（建议 24h）**。
- 到点未拍板 → 按推荐默认执行，并在报告里记一笔"按默认值执行，可回滚"。
- 当前积压（示例）：页眉页脚是否默认开启、插件 Tier A 分发方案、图标资产、表格 span、模板字号。
- 禁止：worker 因"等决策"停工超过 1 小时——先做不受影响的部分。

---

## §9 指标（每天看这一张表）

| 指标 | 目标 | 采集方式 |
|---|---|---|
| fast 档耗时 | < 60 s | `time make fast` |
| land 档耗时 | < 5 min | `time make land` |
| 全门耗时（温） | < 10 min | `time make gates` |
| 冷构建 | < 8 min | 清 target 后测一次/周 |
| 每批全门次数 | **1** | integrator 收据 |
| feature lead time | < 4 h | 任务卡开始→落 main |
| 落地等待 | < 15 min | 候选完成→ff merge |
| 文档类改动占比 | < 15% | `git log --name-only` 统计 |
| 返工率 | 下降 | 同任务二次改动的提交数 |

周报脚本建议：从 `git log` + gate 日志提取上面数字，一张 Markdown 表，不进代码库或放 `progress/`。

---

## §10 一周迁移计划（不打断当前批次）

| 天 | 动作 | 验收 |
|---|---|---|
| Day 0 | 本指南 + 接管提示词生效；**当前批次不回溯** | 下一任务卡开始使用五要素 |
| Day 1 | `line-tables-only` ✅ 已落地（R-52③；dev/test）+ sccache + nextest | 冷构建 <8 min；target <7 GB |
| Day 2 | 加 `make fast` / `make land`；worker 默认 fast；G5 缓存 | fast <60 s；G5 无变化时 <5 s |
| Day 3 | 持久 `target/integ` + 批量落地 | 每批全门 1 次；落地 <15 min |
| Day 4–5 | `layout.rs` / `app.rs` 拆分（纯移动） | 样张 sha 不变；可 3 人并行改 core |
| Day 6–7 | 独立 verifier + 文档单写者 + 决策 SLA | 文档 churn <15%；无"等决策"停工 |

**回滚条件**：fast/land 漏网导致 main 红 → 该区域恢复全门、补一条针对性测试、记录原因；**不许**把"降门禁"当默认解法。

---

## §11 质量红线（一点都不能降）

以下规则**不由本指南改变**：

- H1–H4 硬禁令（core 禁 unwrap/panic、line/page/shape/edit 禁浮点、render 禁私翻 y、插件不碰文档内存）；
- 负控制必须"能红能绿"；负控制失效本身算 bug；
- verify 清单**只增不删**；删条要 ADR；
- `known-missing` xfail-strict（实现即红）；
- W-EX 租约、禁止 `git clean -fd` / `git add -A` / 仓库树内做实验；
- 报绿必须绑 commit + 档位 + 耗时；全门每天至少跑一次。

**本指南只改"什么时候跑、谁来跑、跑多大范围"，不改"跑不跑"。**

---

## §12 给无人值守 agent 的接手提示词（可直接贴）

```text
【流程更新｜不回溯当前批次｜不中断当前任务】
自下一个任务起，按 docs/dev/ai-velocity-guide.md 执行（绝对路径：
/Users/zhubinqi/Documents/创业项目/latex新时代客户端/docs/dev/ai-velocity-guide.md）。

1) worker 默认只跑 make fast（<60s），不再在 worker 侧跑全 22 门；
2) 全门由 integrator 每批落地跑一次（同批候选合成一个集成树）；
3) 任务卡五要素 + 1–2h 时间盒；不确定就交半成品 + 下一步，不硬拖；
4) 共享文档（CHANGELOG/verify/manifest/AGENTS/报告/leases）由 integrator 单写者改，
   worker 不碰；
5) 质量红线不降：H1–H4、负控制、verify 只增不删、known-missing、W-EX 租约；
6) 当前正在跑的批次继续跑完，不中断、不回滚；切换只发生在任务边界。
7) 落地后请把本指南 + AGENTS.md 三行指向提交进 main，使后续任务自动继承。
```
