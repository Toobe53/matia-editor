# 并行开发操作手册（可执行版）

> 本文件是 `docs/dev/work-split.md`《并行运行协议》的**机械落地版**。
> 协议说"报绿要绑 commit"，本文件给出跑这件事的三条命令；
> 协议说"一人一 commit"，本文件给出**会挡住混装 commit 的 hook**。
> 出现分歧时以本文件为准（它对应的是本机实测过的脚本，不是意图）。

## 0. 三层模型

```
main ──────────────────────────────────────────────●────●────●──  永远绿
        ▲ 合并队列（scripts/integrate.sh land）    ▲    ▲
        │ 合并到临时树 → 全门绿 → ff 落地            │    │
   ┌────┴────┐      ┌─────────┐      ┌─────────┐   │    │
   │ w1/work │      │ w2/work │      │ w3/work │───┘    │
   └─────────┘      └─────────┘      └─────────┘        │
   每个 worker 一棵独立 git worktree（仓外的 ../matia-wt/<name>）
   各自 CARGO_TARGET_DIR=<repo>/target/<name>
```

三层各管一件事，缺一层就退回"同树并行"的老问题：

| 层 | 解决什么 | 机械件 |
|---|---|---|
| **worktree** | `make gates` 的结论不再受别人未提交文件影响（F1） | `scripts/worker.sh init` |
| **presubmit** | `cargo fmt --all` 不再重排别人的文件；混装 commit 进不来（F2/F3） | `scripts/precommit.sh --install` |
| **合并队列** | 红门只影响候选，不影响主干；"谁先提交谁污染 main"消失 | `scripts/integrate.sh land` |
| **CODEOWNERS** | 路径越界在 PR 阶段就暴露，而不是在散文里 | `.github/CODEOWNERS` |

## 1. worker：开工到报绿

```bash
# 1) 建自己的树（仓外，一次即可；重跑会复用）
bash scripts/worker.sh init w3

# 2) 进树干活（脚本会打印这两行）
export CARGO_TARGET_DIR=$PWD/target/w3
cd ../matia-wt/w3

# 3) 只改自己「触碰的文件」列出的路径
#    fmt 只查不写；真要大范围格式化，只 rustfmt 自己的文件
cargo fmt --all --check

# 4) 报绿（一条命令跑完门并打印可贴 PR 的收据）
bash scripts/worker.sh gate w3
#   → GREEN  commit=1a2b3c4  worker=w3  gates=9/9  34s  clean

# 5) 交接：把收据 + 改了哪些路径报给 integrator
bash scripts/worker.sh status          # 谁在跑、领先/落后、未提交数
```

**为什么 worker 现在可以跑全门**：独立 worktree 里只有你自己的改动，所以「全绿」是有意义的；再退回子集反而是浪费。

`worker.sh gate` 的门清单**只认 `Makefile` 的 `gates:` recipe**（解析 tab 缩进逐条执行），不在脚本里另抄一份。这条是踩坑换来的：早先脚本抄了 8 道、`make gates` 是 12 道，worker 报绿而清单锁/G6 红——正是要消灭的假绿。改 Makefile 就等于改所有人的门，不会漂移。

`--fast` 只跑 fmt / code-rules / verify-list（约 3s），用于改到一半的自查。

## 2. integrator：合并队列

```bash
bash scripts/integrate.sh list            # 谁在排队（*/work 领先 main 的分支）
bash scripts/integrate.sh land --dry-run  # 预演：合到临时树、跑全门，但不落地
bash scripts/integrate.sh land            # 真落地：绿则 ff，红则退回
bash scripts/integrate.sh selftest        # 4 组控制：能落 / 能挡 / 冲突能退 / 分叉造合并提交
```

`land` 的每一步都可回滚：

1. `git worktree add --detach <tmp> main`
2. `git merge --no-ff <候选>` —— 冲突则 `merge --abort` + 退回，main 未动
3. 在临时树跑 `make gates`（`CARGO_TARGET_DIR=target/integ`，与任何 worker 不抢锁）
4. 绿 → `git merge --ff-only <合并 sha>` 让 main 前进；红 → 打印门日志末 20 行并退回

`land` 的三条健壮性约定（都有 selftest 覆盖）：

- **能快进就快进**：候选包含 main 时走 `--ff-only`，历史保持线性；只有真分叉才 `--no-ff`，合并消息写成 `Merge <分支> (<sha>): <主题>`。
- **脏主干早退**：preflight 发现主干树有未提交改动直接 exit 2，不白跑一整轮全门（实测踩过一次：主干脏 → `--ff-only` 在最后一步才失败，错误信息还误指向"main 被并发改动"）。
- **冲突必退**：`merge --abort` + 退回，main 不动。

**green main 的代价**：队列是串行的（一次一个候选）。这是 bors/homu 的原始设计——用排队换主干可信。想并行验证多个候选，用 `land --dry-run` 批跑，再按顺序真落。

## 3. presubmit：每次提交前

```bash
bash scripts/precommit.sh --install   # 每台机器一次，写入 .git/hooks/pre-commit
```

hook 只查**暂存区**（这是 Chromium presubmit / Rust tidy 的形状）：

| 检查 | 为什么 | 负控制 |
|---|---|---|
| `rustfmt --check` 只对暂存的 `.rs` | `cargo fmt --all` 会改别人的文件 | 未格式化 `.rs` → 挡住 |
| `python3 -m py_compile` 暂存的 `.py` | 脚本语法错不该进主干 | — |
| `bash -n` 暂存的 `.sh` | 同上 | — |
| 混装守卫（>1 个 owner 区） | F3：bisect 失焦 | 跨区暂存 → 挡住，`MATIA_ALLOW_MIXED=1` 放行 |
| 大文件守卫 | 误把产物塞进 git | >2MB 且非 `.mta`/`.pdf`/字体 → 警告 |

跳过：`git commit --no-verify`（会被 integrator 的全门抓到，不是逃逸通道）。

## 4. 与成熟方案的对应关系

| 本仓 | 业界对应 | 取的是什么 |
|---|---|---|
| `scripts/worker.sh`（worktree 隔离） | Chromium/Gerrit 的 per-change checkout；Rust 的 `git worktree` 流程 | 把"未提交状态"从别人的判定里移除 |
| `scripts/integrate.sh`（先测后落） | **bors / homu**（Rust 语言项目）、GitHub merge queue | green main；红门只阻塞候选 |
| `scripts/precommit.sh`（只查暂存区） | Chromium `presubmit_support.py`、Rust `tidy` | 快 + 不越界写 |
| `.github/CODEOWNERS` | Bazel/Chromium `OWNERS` 文件 | 路径所有权机械化 |
| `make gates` 绑 commit 报绿 | Google 的 presubmit + "green build" 纪律 | "我绿了"变成可验证的事实 |
| 失败先 revert 再修 | Google/Meta 的 revert-first | 主干不停摆（本仓用队列实现同一效果） |

**没抄的部分**：不做远程 CI-as-source-of-truth（本仓无 CI 队列），不做 Bazel 级远端缓存（见下）。

## 5. 成本与容量

实测（Apple Silicon / macOS / `target/w5` 热态）：

| 动作 | 耗时 |
|---|---|
| `cargo clippy --workspace -D warnings` | 10.0s |
| `cargo test --workspace`（138 个测试） | 20.5s |
| `tools/gate-g6-typeset.sh` | 2.7s |
| `make gates` 全条（cold target） | **32.5s** |
| `worker.sh gate`（warm target） | **13s** |
| `integrate.sh land`（含合并 + 全门） | **18–33s** |
| `scripts/integrate.sh selftest` | 4s |

**磁盘**：worktree 共享 `.git`（几乎不额外占），但每个 worker 一个 `target/<name>`。实测 5 个 worker = **2.9 GB**（w1 809M / w2 875M / w4 237M / w5 653M / w6 353M）。

- 建议上限：**4 个常驻 target**（≈2.4 GB）+ 1 个 `target/integ`（队列用）。
- 再多就上 `sccache`（`RUSTC_WRAPPER`），一台机器共享编译缓存，代价是首次冷编译；本机当前**未安装** sccache，需要时 `brew install sccache` 再设 `RUSTC_WRAPPER=$(command -v sccache)`。这是唯一没落地的一块，属于容量问题不是正确性问题。

## 6. 故障处置表

| 现象 | 判据 | 处置 |
|---|---|---|
| worker 说"绿了"但没绑 commit | 收据里没有 `commit=xxxxxxx` | 不认；让他跑 `worker.sh gate <name>` |
| `make gates` 在 integrator 树里红，在 worker 树里绿 | 两边 commit 不同 | 以 integrator 的 commit 为准（队列就是这么设计的） |
| 队列连续退回同一个候选 | 同一门连续红 3 次 | 停止重试，把门日志交给该 worker；按 work-split «3 次无新证据即登记死路» 处理 |
| 队列报「主干树有未提交改动」并 exit 2 | 有人在 main 树上直接改了文件 | 把改动搬进 worktree 或 `git stash`；**不要** `MATIA_ALLOW_DIRTY=1` 绕过 |
| `--ff-only` 失败 | main 在集成期间被手工改动，或工作树有冲突的未提交改动 | 不要强推；清理干净后按提示 `git merge --ff-only <sha>` |
| worktree 删不掉 | 树是脏的 | `worker.sh rm <name> --force`（分支保留） |
| 磁盘吃紧 | `du -sh target/*` 合计 > 4 GB | `worker.sh rm` 掉已交接的树 + 删 `target/<name>` |
| presubmit 挡住但你觉得没错 | 跨区混装 | 拆成两个 commit（正确做法）；只有 integrator 收口时 `MATIA_ALLOW_MIXED=1` |

## 7. 三条不许做的事（与 AGENTS.md 对齐）

1. **不许** `cargo fmt --all`（写别人文件）——用 `cargo fmt --all --check` + 对自己的文件 `rustfmt`。
2. **不许** 在 main 树上开发（那是队列的树）——`worker.sh init` 之后就在仓外那棵。
3. **不许** 为了让门变绿改断言/放宽阈值/删清单条目——改阈值需 ADR-0012。

## 8. 自检

```bash
bash scripts/integrate.sh selftest      # 队列：能落 / 能挡 / 冲突能退 / 分叉造合并提交
bash scripts/worker.sh status           # 谁在跑、领先多少、target 占多大
bash scripts/precommit.sh               # 对当前暂存区干跑一次 presubmit
```

三条都绿，说明并行基础设施可用；任意一条红，先修基础设施再派活——否则每个 worker 都会重复踩同一个坑。
