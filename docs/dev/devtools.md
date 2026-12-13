# 开发工具链 onboarding（R-52 收尾）

> **状态：本文件与两个脚本已落地，但尚未接入 `make gates`。**
> 门禁接线（把 `--require` 与负控制加进批次全门）是 integrator 的动作，`Makefile`
> 不在本任务所有权内。装不装 `sccache` / `cargo-nextest` 是**可选项**：不装，
> 现有 `make fast` / `make land` / `make gates` 与 `bash scripts/worker.sh gate <name>`
> 的行为一个字都不变。
>
> 关联：`docs/dev/ai-velocity-guide.md` §3（工具链收益与实测账单）·
> `docs/dev/disk-budget.md`（10 GB 阈值与 target 清理规矩）·
> `docs/dev/parallel-dev.md`（并行时 `CARGO_TARGET_DIR` 规矩）。

---

## 1. 一页速读（四条命令）

```bash
bash tools/devtools-check.sh                          # 体检：缺什么、怎么装、装了快多少（exit 0）
bash tools/devtools-check.sh --require                # 当门禁：缺 sccache / nextest → exit 1 且点名
eval "$(bash tools/devtools-check.sh --apply-env)"    # 当前 shell 启用 sccache（输出可 eval）
bash tools/fixtures/devtools-check-negative.sh        # 负控制 a–e（证明体检能红能绿、不写仓库）
```

体检 6 项：`sccache` / `cargo-nextest` / `cargo`（含 `rust-toolchain.toml` 一致性）/
磁盘可用（10 GB 阈值）/ `[profile.dev]` debug 设置 / `target` 体积（含 `CARGO_TARGET_DIR`）。
缺失**不算失败**（`--check` 永远 exit 0）；要"缺了必须红"就显式加 `--require`。

---

## 2. 现状：已经落地的 vs 还没落地的

### 2.1 已落地（可以直接用，不需要本文件之外的任何动作）

| 项 | 落地点 | 现状/证据 |
|---|---|---|
| **门禁三档** fast / land / gates | `Makefile` 的 `fast` / `land` / `gates`；`scripts/worker.sh gate <name>` 默认 `--fast` | fast < 60 s（fmt + clippy 改动 crate + 单 crate lib 测试 + code-rules）；land < 5 min（fast + 全测试 + 死代码 + G5 + 规范自检）；`gates` 全 23 步，由 integrator **每批只跑一次**（`docs/dev/ai-velocity-guide.md` §2） |
| **G5 清单门缓存** | `tools/check-verify-list.sh` | 键含 docs/verify、verify-manifest.lock、Cargo.lock/toolchain、全部 Cargo.toml/.cargo 与**全部测试源码内容**；命中跳过 `cargo test --list`。实测 cold 72 s → **warm 0.25–0.28 s**；损坏回退重算、`MATIA_G5_NO_CACHE=1` 可禁用。负控制：`tools/fixtures/g5-cache-negative.sh` |
| **dev/test profile 只留行号调试信息** | `Cargo.toml` 的 `[profile.dev]` / `[profile.test]`：`debug = "line-tables-only"` | R-52③ 实测：自有 target **608 M→469 M（−22.9%）**、冷构建 18.25 s→15.97 s，panic 栈仍保留 `file:line`。要完整调试信息时临时 `CARGO_PROFILE_DEV_DEBUG=2`（见 §3.1） |
| **持久 `target/integ`** | `scripts/integrate.sh` | 不再每批 `rm -rf target/integ`；磁盘低于阈值时只清 N 天未动的 `target/<worker>`（`docs/dev/disk-budget.md` 规矩 2/3） |
| **integrate batch 落地模式** | `scripts/integrate.sh land --batch <branches>` | 同批候选逐个合进临时集成树、每候选 `make land`、**全批只跑一次 `make gates`**；绿则整批 ff 落 main，红则指出候选+步骤并回退。`selftest --batch` 自证 |

### 2.2 未落地（本文件要帮你在新机器上补的）

| 项 | 现状 | 缺口 |
|---|---|---|
| **sccache** | 仓里没有任何构建接它（`grep sccache` 只命中文档与体检脚本）；本机未装 | 需要每台机器手动装 + 每个 worker shell `export RUSTC_WRAPPER=sccache`。**未接 CI** |
| **cargo-nextest** | 未安装；测试入口仍是 `cargo test`（fast/land/gates 全部） | 需要手动装。**本仓尚未把任何门切到 nextest**（doctest/串行语义差异未评估，见 §5.2） |
| 快速链接器（`zld`/`lld`） | 未评估 | `docs/dev/ai-velocity-guide.md` §3.2 保留为"先测链接耗时再决定"，不是必做项 |

---

## 3. 安装与预期收益

> **收益数字的来源要读清楚**：冷构建 20–30 分钟、nextest 2–3× 是
> `docs/dev/ai-velocity-guide.md` §1/§3 的**实测账单**（2026-12-13，8 核 macOS，带负载），
> 不是本装置在每台机器上的测量。本机（写本文时）**没装**这两个工具，
> 体检脚本只会报 ⚠️ 并给安装命令，不会伪造收益数字。

### 3.1 sccache（跨 target 共享编译缓存）

```bash
brew install sccache          # 或：cargo install sccache
eval "$(bash tools/devtools-check.sh --apply-env)"   # 本 shell 生效
# 或手动：export RUSTC_WRAPPER=sccache
```

- **收益**：并行开发时 4–6 个 worker 各有 `target/<name>`，**同一批约 340 个依赖在每棵树重复编译**；
  sccache 把编译产物放进跨 target 的共享缓存，**冷构建 20–30 分钟 → 几分钟**
  （`docs/dev/ai-velocity-guide.md` §3.2；§1 账单里"集成 target 冷构建 20–30 分钟"就是这一项）。
- **和磁盘的关系**：`docs/dev/disk-budget.md` 规矩 3 写死了"**超过 4 个并行前先装 sccache**"——
  共享缓存能把 4 份 target 压到约 1.5 份。
- **验证**：`sccache --show-stats` 看 hits / misses / cache size；`bash tools/devtools-check.sh` 的
  `sccache` 项应变成 ✅。
- 注意：`RUSTC_WRAPPER` 是**每个 shell 单独**的环境变量，写在某个终端里不会传给别的 agent；
  要长期生效自己写进 `~/.zshrc`（本仓脚本**不替你改 rc**）。

### 3.2 cargo-nextest（更快的测试执行）

```bash
cargo install cargo-nextest --locked
cargo nextest run --workspace          # 日常；不跑 doctest
```

- **收益**：测试执行快 **2–3×**，`--partition` 可把分片分给多个 agent
  （`docs/dev/ai-velocity-guide.md` §3.2）。
- **与现有门的关系**：`make fast` 里的 `cargo test --workspace --lib` 在 nextest 下可替换为
  `cargo nextest run --workspace --lib`，但**本任务不替换任何门**；先装、先量，替换由 integrator
  在批次里决定（需要 §5.2 的差异评估）。
- **验证**：`cargo nextest --version`；体检脚本应把 `cargo-nextest` 项变成 ✅。

### 3.3 三档门禁与 worker 收据（已落地，这里只放定位）

- worker 只跑 fast：`bash scripts/worker.sh gate <name>`（收据形如
  `GREEN  commit=<sha>  worker=<name>  tier=fast  gates=3/3  <耗时>s  clean`）；
- 全门由 integrator 每批一次：`make gates`（23 步，含负控制/G6/性能门/清单锁）；
- 报绿必须绑 commit（AGENTS.md R4）。工具链加速**不能**代替这条纪律：
  sccache 命中与否，收据里的 commit 和门结果才是证据。

---

## 4. 体检脚本：判据、输出与退出码

### 4.1 六项判据

| # | 项 | ✅ 条件 | ⚠️ 条件 | 阈值/来源 |
|---|---|---|---|---|
| 1 | `sccache` | `command -v sccache` 命中 | 未安装 | 无阈值；安装建议 `brew install sccache` |
| 2 | `cargo-nextest` | `cargo nextest --version` 成功 | 无该子命令 | 安装 `cargo install cargo-nextest --locked` |
| 3 | `cargo` | 有版本且与 `rust-toolchain.toml` 的 `channel` 一致 | 找不到 / 与 toolchain 期望不一致 | `rust-toolchain.toml`（ADR-0003 §5） |
| 4 | 磁盘可用 | `df -k .` 的可用量 ≥ 10 GB | 低于 10 GB / 测不出来 | `docs/dev/disk-budget.md` 规矩 4 |
| 5 | `[profile.dev]` | `debug = "line-tables-only"`（`[profile.test]` 也一并看） | 默认 `debug=2` / 其它值 | `docs/dev/ai-velocity-guide.md` §3.1；R-52③ |
| 6 | `target` 体积 | 目标目录存在且 `du -sk` 可测（附带占可用盘百分比） | 尚不存在 / 测不出来 | `docs/dev/disk-budget.md` 实测占用表 |

目标目录解析：有 `CARGO_TARGET_DIR` 用它的值（并行开发时每个 worker 一个），否则 `<repo>/target`。

### 4.2 输出形状（本机实测，未装两个可选工具）

```text
== Matia 开发工具链体检（--check） ==
工作区：<repo>
目标目录：<repo>/target（默认）
  ⚠️  sccache          未安装（可选；R-52 建议装）
           安装：brew install sccache   # 或 cargo install sccache
           收益：跨 target 共享缓存，冷构建 20–30 分钟 → 几分钟（docs/dev/ai-velocity-guide.md §3.2）
  ✅  cargo            cargo 1.92.0 (...)（与 rust-toolchain.toml channel 1.92.0 一致）
  …
✅ 工具链体检完成（N 项可改进；--check 缺失不算失败）
```

### 4.3 退出码（负控制就按这个钉）

| 模式 | 退出码 | 含义 |
|---|---|---|
| `--check`（默认） | **0** | 体检完成；缺失只是 ⚠️，**不影响退出码** |
| `--require` | 0 / **1** | sccache 与 cargo-nextest 都在 → 0；缺任一 → 1，**每个缺失项一行**
`❌ 缺少必需工具：<名字>（安装：<命令>）` |
| `--apply-env` | **0** | 有 sccache：stdout 恰一行 `export RUSTC_WRAPPER=sccache`；没有：stdout 为空、说明走 stderr |
| 参数错误 / 不在仓库根 | **2** | 用法错误，不冒充"体检失败" |

### 4.4 负控制覆盖（`tools/fixtures/devtools-check-negative.sh`）

| 步骤 | 验什么 | 本机实测 |
|---|---|---|
| a | 正常体检 exit 0；默认目标目录与 `CARGO_TARGET_DIR` 都能被正确解析并打印「target 体积」 | ✅ a1/a2 |
| b | 用 PATH 屏蔽 sccache 后 `--require` exit 1，且输出**点名** sccache、附安装命令 | ✅ |
| b2（自证） | 在屏蔽后的 PATH 前插临时 `sccache` shim → `--require` **不再**点名 sccache | ✅ 证明红/绿来自真实检测，不是硬编码 exit 1 |
| c | PATH 恢复后 `--check` exit 0，sccache 可见性与跑之前一致（无环境残留） | ✅ |
| d | `git status --porcelain` 前后相等（体检脚本与夹具**不写仓库**） | ✅ |
| e | `--apply-env`：无 sccache → exit 0、stdout 为空、stderr 说明缺失；有 sccache → stdout 恰为 export 行且 `eval` 后 `RUSTC_WRAPPER=sccache`；e2 用 shim 自证"有 sccache"分支 | ✅ e0 + SKIP（真机无）+ e2 |

夹具用**独占的临时 `CARGO_TARGET_DIR`** 跑（避免在 `make gates` 里对 6 GB 的真实 target
反复 `du`，脚本语义不变），并全程持门禁锁（`scripts/gate-lock.sh`），结束时释放。

---

## 5. 风险与注意事项

### 5.1 sccache 共享缓存的正确性

- **缓存命中 ≠ 门禁结果**：sccache 只跳过编译，不跳过测试；收据仍必须绑 commit + 门输出。
  怀疑缓存问题时，判据永远是"`unset RUSTC_WRAPPER` 再跑一遍"。
- **缓存键的边界**：sccache 的键覆盖 rustc 版本、编译参数、相关环境变量与源文件内容；
  但它**不能**覆盖本仓 `build.rs` 之外的一切隐式输入（例如依赖数据文件）。
  多套 rustc / 手工改 `RUSTFLAGS` 混用时，缓存会分开或失效——**失效只会变慢，不会让门假绿**；
  真正的风险是**缓存损坏**（磁盘满/进程被杀留下的半成品）。
- **症状与处置**：`cargo` 报 `RUSTC_WRAPPER ... failed` / 编译结果诡异 / 改了半天仍用旧产物时：
  1) `unset RUSTC_WRAPPER` 直接编译复现 → 2) `sccache --stop-server` → 3) 清缓存目录
  （`sccache --show-stats` 里能看到 cache location；默认在 `~/Library/Caches/Mozilla.sccache`，
  也可用 `SCCACHE_DIR` 指定到**共享**位置）→ 4) 重跑受影响门。
- **磁盘**：sccache 缓存本身默认可达 GB 级（`SCCACHE_CACHE_SIZE` 可调），
  与 `docs/dev/disk-budget.md` 的 10 GB 阈值是**两笔账**：装 sccache 后仍要监控可用盘。
- **不要**在没装的机器上 export 一个不存在的 `RUSTC_WRAPPER`：cargo 会直接报错。
  用 `eval "$(bash tools/devtools-check.sh --apply-env)"` 可避免（没装时不输出 export 行）。

### 5.2 nextest 与 `cargo test` 的差异（未评估完，所以本仓还没切）

- **doctest 不跑**：`cargo nextest run` 不执行文档测试；本仓 `make fast/land/gates` 的
  `cargo test --workspace` 覆盖 doctest。切过去必须补 `cargo test --doc`（或保留 land 档的
  `cargo test --workspace`），否则就是**门禁降级**。
- **隔离模型不同**：nextest 默认**每个测试一个进程**（不像 libtest 用线程池），
  依赖"同进程共享状态/顺序"的测试、以及靠 `--test-threads=1` 串行的测试，在 nextest 下
  行为会变（需要 `serial_test` 或 nextest 的 test group）。本仓 g5 夹具注入假测试名时依赖
  `cargo test --list` 的**输出格式**，替换测试入口前必须逐处核对。
- **过滤/输出/重试语义不同**：`--filter`/`--exact` 与 libtest 不同、失败输出格式不同、
  nextest 支持 `--retries`。任何 grep 测试输出的脚本（例如既有负控制）都要同步评估。
- **结论**：nextest 目前只是"装好、可用"，**没有任何门切过去**。切换是一次独立任务，
  必须先有"同一批测试两种入口结果相等"的证据。

### 5.3 其它

- 本装置**只读仓库**：脚本不装包、不改 shell rc、不改 `Cargo.toml`/`Makefile`；
  唯一的写动作是 `--apply-env` 往 stdout 打印 export 行（由调用方决定是否 eval）。
- 只在本机（macOS）实跑过；`df -k` / `du -sk` 是 POSIX 用法，Linux 上预期可用但**未实测**。
- `sccache` / `nextest` 的收益数字引自 `docs/dev/ai-velocity-guide.md` 的实测账单，
  不是本装置测量；换机器要重新记基线。

---

## 6. 回滚

| 回滚什么 | 命令 | 说明 |
|---|---|---|
| sccache（当前 shell） | `unset RUSTC_WRAPPER` | 立刻回到直接调 rustc，下一条 `cargo` 命令生效 |
| sccache 后台进程/缓存 | `sccache --stop-server`；按 `sccache --show-stats` 的 cache location 删缓存目录 | 缓存坏了/要腾磁盘时用；删缓存只会让下次变慢 |
| 长期配置 | 从 `~/.zshrc` 删掉 `export RUSTC_WRAPPER=sccache` | 本仓没有任何文件替你做这件事 |
| nextest | 不用它就等于回滚：`cargo test` 一直是默认入口 | 本仓未接 nextest，无需改任何文件 |
| 本装置本身 | 不做任何操作 | 两个脚本与本文档都是**新文件**，不参与构建；删掉也不影响 `make fast`/`gates` |

回滚后自检：`bash tools/devtools-check.sh && cargo build` 行为应与装之前完全一致
（体检只是报告，不改变任何构建配置）。

---

## 7. 交付证据（本轮）

- `bash -n tools/devtools-check.sh`、`bash -n tools/fixtures/devtools-check-negative.sh` 通过；
- `tools/devtools-check.sh` 三种模式实跑（`--check` exit 0 / `--require` 本机 exit 1 并点名
  sccache、cargo-nextest / `--apply-env` exit 0 且输出可 eval）；
- `tools/fixtures/devtools-check-negative.sh` 五个用例 + b2/e2 自证全绿（本机 ~1.9 s）；
- `bash scripts/worker.sh gate tdevtools`（fast 档）收据绑 commit，收据原文见交付回报。

**接线待办（不在本任务所有权内）**：integrator 把 `bash tools/fixtures/devtools-check-negative.sh`
与 `--require` 接进 `make gates` 批次（改 `Makefile` 属其所有权），并按 `docs/dev/ai-velocity-guide.md`
§2.4 的"错峰"原则决定哪一档跑。
