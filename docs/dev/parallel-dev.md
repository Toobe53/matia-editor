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

# 2) 进树干活（照抄脚本打印的这两行：是**绝对路径**）
export CARGO_TARGET_DIR=<仓库绝对路径>/target/w3
cd <仓库父目录>/matia-wt/w3

# 3) 只改自己「触碰的文件」列出的路径
#    fmt 只查不写；真要大范围格式化，只 rustfmt 自己的文件
cargo fmt --all --check

# 4) 报绿（一条命令跑完门并打印可贴 PR 的收据）
bash scripts/worker.sh gate w3
#   → GREEN  commit=1a2b3c4  worker=w3  gates=17/17  13s  clean

# 5) 交接：把收据 + 改了哪些路径报给 integrator
bash scripts/worker.sh status          # 谁在跑、领先/落后、未提交数
```

> **不要自己写 `$PWD/target/w3`**。`$PWD` 取决于你在哪敲：在 worktree 里敲就变成
> `<worktree>/target/w3`，多一份编译产物，且破坏"一 worker 一 target"的约定。
> 脚本打印的那行是 `target_of()` 算好的绝对路径（`scripts/worker.sh:46,74`）。

### 1.1 从 worktree 里跑脚本要带 `MATIA_REPO`

脚本用 `ROOT="${MATIA_REPO:-$(cd "$(dirname "$0")/.." && pwd)}"`（`scripts/worker.sh:24`）定位主仓。
**在 worktree 里**直接跑 `bash scripts/worker.sh gate w3` 会失败——实测：

```
$ cd <仓库>/../matia-wt/w3 && bash scripts/worker.sh path w3
  ❌ 没有 worktree：<仓库>/../matia-wt/matia-wt/w3        [exit 2]
```

因为 `ROOT` 变成了 worktree 自己，`WT_ROOT` 于是算成 `<仓库>/../matia-wt/matia-wt`。
两种正确用法，任选：

```bash
# A) 在主仓树里跑（推荐，最短）
cd <仓库> && bash scripts/worker.sh gate w3

# B) 在 worktree 里跑（脚本头注释 line 23 承诺的就是这个用法）
export MATIA_REPO=<仓库绝对路径>
bash scripts/worker.sh gate w3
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

1. `git worktree add --detach <tmp>/wt main`
2. **能快进就快进**：`main` 是候选祖先 → `git merge --ff-only <候选>`；只有真分叉才
   `git merge --no-ff`（消息 `Merge <分支> (<sha>): <主题>`）—— 冲突则 `merge --abort` + 退回，main 未动
3. 在临时树跑 `make gates`（`CARGO_TARGET_DIR=target/integ`，与任何 worker 不抢锁）
4. 绿 → `git merge --ff-only <合并 sha>` 让 main 前进；红 → 打印门日志末 20 行并退回

> 第 2 步的 ff/no-ff 分支由 `scripts/integrate.sh:76-92` 的 `merge-base --is-ancestor` 决定；
> 旧版本这里写的是无条件 `--no-ff`，与脚本不符，已按脚本更正。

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
| ① `rustfmt --edition 2021 --check` 只对暂存的 `.rs` | `cargo fmt --all` 会改别人的文件 | 未格式化 `.rs` → 挡住 |
| ② `python3 -m py_compile` 暂存的 `.py` | 脚本语法错不该进主干 | — |
| ③ `bash -n` 暂存的 `.sh` | 同上 | — |
| ④ 全角字符吞变量名（字节级正则） | bash 3.2（macOS 自带）按**字节**解析变量名：`$VAR，` 会被当成变量 `VAR\xef\xbc\x8c`，`set -u` 下直接崩；而且只在运行到那一行才崩 | 写成 `$VAR` 后紧跟中文标点 → 挡住 |
| ⑤ 混装守卫（>1 个 owner 区） | F3：bisect 失焦 | 跨区暂存 → 挡住，`MATIA_ALLOW_MIXED=1` 放行 |
| ⑥ 大文件守卫 | 误把产物塞进 git | >2MB 且非 `.mta`/`.pdf`/字体 → **仅警告，不阻断** |

旧版此表只列了 5 行，漏了 ④——它是本仓最容易踩的一类（中文注释 + 全角标点 + `set -u`），
实现见 `scripts/precommit.sh:121-151`。

**⑤ 的真实边界**（别以为钩子兜住了一切）：混装守卫按 **owner 域**判定，不是按"人"判定。
`line/*` 与 `page/*` 都映射到 `D-P 排版`（`scripts/precommit.sh:35-36`），所以
两个 worker 在这两个目录里的在途文件同时进暂存区时，钩子的结论是"✅ 提交只含 1 个 owner 区"。
**实测**：

| 暂存内容 | 钩子结论 |
|---|---|
| `line/mod.rs` + `line/kp.rs` | ✅ 通过（同属 D-P） |
| `line/mod.rs` + `page/mod.rs` | ✅ 通过（跨目录但同域） |
| `doc/mod.rs` + `line/mod.rs` | ❌ 挡住（2 个 owner 区） |

所以"显式列路径"（AGENTS.md R3）是**最后一道人工防线**，不是冗余礼貌。

跳过：`git commit --no-verify`。旧版这里写的是"会被 integrator 的全门抓到，不是逃逸通道"——
**这句只对 ①–③ 成立**：`make gates` 的 17 步（`Makefile:14-31`）里有 fmt / clippy / test，
语法与格式确实会再红一次。但 **④ 与 ⑤ 不会被全门抓到**：`make gates` 没有任何一步检查
"提交是否跨域混装"，也重跑不了 `bash -n` 之外的 shell 语义。所以 `--no-verify`
对混装是**真逃逸**，只能靠 code review 和 `integrate.sh land` 之前的人为核对。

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

## 9. 勘误：文档与脚本行为不一致之处（以脚本为准）

本节是**逐条对照** `scripts/worker.sh` / `scripts/precommit.sh` / `scripts/integrate.sh` 的实际行为做的核对。
凡是文档与脚本不一致，一律改文档（脚本是可执行事实）。核对基线：`c19b36c`。

| # | 位置 | 旧文档说法 | 脚本实际行为 | 处置 |
|---|---|---|---|---|
| 1 | §1 步骤 2 | `export CARGO_TARGET_DIR=$PWD/target/w3` | 脚本打印**绝对路径** `target_of()`（`worker.sh:46,74`）；`$PWD` 在 worktree 里会算错 | 已改 |
| 2 | §1 步骤 4 示例 | `gates=9/9` | `make gates` 是 **17 步**（`Makefile:14-31`）；示数随手写会误导 | 已改 |
| 3 | §1（缺） | 未提 `MATIA_REPO` | 从 worktree 里跑脚本必须带，否则 `❌ 没有 worktree：…/matia-wt/matia-wt/…` exit 2（实测） | 已加 §1.1 |
| 4 | §2 步骤 2 | 无条件 `git merge --no-ff <候选>` | 先判 `merge-base --is-ancestor`，**能 ff 就 ff**，只有真分叉才 `--no-ff`（`integrate.sh:76-92`） | 已改 |
| 5 | §3 检查表 | 只列 5 项 | 实际 **6 项**：漏了「全角字符吞变量名」（`precommit.sh:121-151`） | 已补 ④ |
| 6 | §3 大文件行 | 写作"警告"但列在守卫表里易被读成阻断 | 只 `warn`，`fail` 不变（`precommit.sh:179`） | 已明确"仅警告，不阻断" |
| 7 | §3 跳过段 | "`--no-verify` 会被 integrator 的全门抓到" | 只对 ①②③ 成立；`make gates` 17 步里**没有**任何提交粒度检查，⑤ 是真逃逸 | 已改 |
| 8 | §3 混装守卫 | 隐含"能挡住混装" | 按**域**判定：`line/*` 与 `page/*` 同属 `D-P 排版`，跨目录也不拦（实测） | 已加边界说明 |
| 9 | §2 `--dry-run` | "只验不合（预演，不动 main）" | 成立，但 **preflight 在解析参数之前**，干净主干是 `--dry-run` 的前置条件（`integrate.sh:136`） | 已加备注 |
| 10 | 全文（缺） | 只提到 2 个环境变量 | 脚本实际支持 **9 个**：`MATIA_REPO` / `MATIA_WT_ROOT` / `MATIA_MAIN` / `MATIA_ALLOW_MIXED` / `MATIA_ALLOW_DIRTY` / `MATIA_GATES_CMD` / `MATIA_INTEG_TARGET` / `MATIA_KEEP` / `MATIA_EXTRA_GATE` | 见 `collaboration-checklist.md` 附录 B |
| 11 | §3 混装守卫（缺） | 隐含"跨域 = 出事了" | **根目录 `*.md` 一律落到 `其他`**（`domain_of()` 没有根级文档规则，`precommit.sh:31-60`），而 `docs/*` 是 `D-DOC 文档`。于是一次纯文档交付（`AGENTS.md` + `docs/dev/*.md`）会被判为 2 个域而**阻断** | 见下方 §9.1 |

**`MATIA_EXTRA_GATE` 值得单独说**：`worker.sh gate` 会在全门之后额外跑你指定的命令
（`worker.sh:140-142`），用于"本任务自己的验收物"。它的存在理由是本轮踩过的洞——
`make gates` 12/12 全绿，而 B1 压力书的 `verify.sh` 自己崩着，直到落地后才被人工发现。
用法：

```bash
MATIA_EXTRA_GATE='bash bench/<你的交付物>/verify.sh' bash scripts/worker.sh gate <名字>
```

### 9.1 已知误报：一次纯文档交付会被自己的混装守卫挡住

实测（把本批 5 个文档文件显式 `git add` 后干跑 presubmit）：

```
== presubmit（只看暂存区：0 .rs / 0 .py / 0 .sh） ==
  ⚠ 暂存区跨 2 个 owner 区（F3：提交粒度混装）
       D-DOC 文档     docs/dev/collaboration-checklist.md
       D-DOC 文档     docs/dev/github-setup.md
       D-DOC 文档     docs/dev/parallel-dev.md
       其他           AGENTS.md
       其他           CONTRIBUTING.md
  ❌ presubmit 未通过，提交已阻止
```

根因：`domain_of()` 里没有任何 `*.md` 根级规则，`AGENTS.md` / `CONTRIBUTING.md` 落到兜底的
`其他`，而 `docs/*` 是 `D-DOC 文档`。这是**误报**——上面 5 个文件是同一件事（协同文档）。

两种处置，按适用性选：

```bash
# ① 拆成两个 commit（推荐，且不破坏 F3 的本意）
git add AGENTS.md CONTRIBUTING.md && git commit -m "docs(agents): 并行开发硬规则"
git add docs/dev/parallel-dev.md docs/dev/collaboration-checklist.md docs/dev/github-setup.md
git commit -m "docs(dev): 协同操作手册 / 清单 / GitHub 设置"

# ② 明确知道这是一件事时放行（收口场景）
MATIA_ALLOW_MIXED=1 git commit -m "docs(dev): 多人协同文档一批"
```

**根治**（需改 `scripts/`，本批不动）：在 `domain_of()` 的 `case` 里加一行
`*.md) printf 'D-DOC 文档' ;;`，位置放在 `docs/*` 规则之前。这样根级文档与专题文档同域，
纯文档交付不再误报。


## 10. 文档说了、但没有任何脚本/钩子强制的规则

"我绿了"这类规则的价值取决于**有没有机械件**。逐条盘点（截至 `c19b36c`）：

### 10.1 已机械化（有钩子 / 有门）

| 规则 | 机械件 | 位置 |
|---|---|---|
| 暂存 `.rs` 必须 rustfmt 干净 | pre-commit 钩子 | `precommit.sh:88-99` |
| 暂存 `.py` / `.sh` 语法必须过 | pre-commit 钩子 | `precommit.sh:101-119` |
| `$VAR` 后不许紧跟全角字符 | pre-commit 钩子 | `precommit.sh:121-151` |
| 暂存区不许跨 >1 个 owner 域（部分，见 §3） | pre-commit 钩子 | `precommit.sh:154-169` |
| 不变量清单条目只增不删 | `make gates` 第 14 步 | `tools/check-verify-manifest.sh`（`Makefile:28`） |
| `docs/verify` 加条目必须同步锁文件 | 同上（`--bless` 才能写） | 同上 |
| DCO 签署 | CI `dco` job | `.github/workflows/ci.yml:59-67` |
| 禁 f64 / unwrap / unsafe / 裸 leak | `make gates` 第 3 步 + 3 组负控制 | `tools/check-code-rules.sh`（`Makefile:17-20`） |
| 门禁脚本自身必须能红 | 负控制 fixtures | `Makefile:18-20,25-26,30` |

### 10.2 需人工遵守（无法机械化，或机械化成本 > 收益）

| 规则 | 为什么不能机械化 | 现状 |
|---|---|---|
| **禁止 `git clean -fd` / `checkout -- .` / `reset --hard`** | git **没有** `pre-clean` / `pre-reset` 钩子；`clean.requireForce` 默认 true 但 `-f` 直接绕过 | 纯人工。唯一机械化的路是 PATH 里放一个 `git-clean` 包装脚本——`scripts/` 之外才能做，本批不动 |
| **禁止 `cargo fmt --all`** | 写操作无钩子；pre-commit 只看暂存区，别人文件被重排后只要你不 stage 它就看不见 | 人工 + 自查 `git status --porcelain` |
| **14 个单写者文件必须占租约** | `module-ownership.md` §3.2 是散文，无锁、无工具、无文件 | 纯人工。可机械化为 `worker.sh claim <path>`，未做（见 10.3） |
| **只改自己租约内的文件** | 同上；CODEOWNERS 只在 PR 阶段生效，且需开分支保护才真拦 | 人工 + PR 阶段 |
| **实验只在 `mktemp` / worktree 里做** | worktree 提供了结构性隔离，但没人强制你进去 | 人工；`worker.sh init` 降低了成本 |
| **`tools/` 改门禁必须配负控制** | 无任何检查 | 人工（PR review） |
| **`.github/workflows/*` 改动必须写理由** | 只有 PR 模板的提示语 | 人工（PR review） |
| **一个 PR 一件事 / ≤ 3 天** | 无检查 | 人工 |
| **大文件（>2MB）不进 git** | 只 `warn`，不 `fail` | 人工 |
| **报绿必须用 `worker.sh gate` 并贴收据** | 没有任何东西强迫你用；CI 也验不了（见 10.3 第 4 条） | 人工 |

### 10.3 可机械化但尚未做（按性价比排序，附实现点）

| # | 缺口 | 怎么做 | 代价 |
|---|---|---|---|
| 1 | `worker.sh init` **不检查 pre-commit 钩子是否装了** —— 钩子没装时一切照常跑，所有提交流程静默失去 presubmit | `cmd_init()` 里加 4 行：`[ -x "$ROOT/.git/hooks/pre-commit" ] \|\| warn "未装钩子：bash scripts/precommit.sh --install"`（`worker.sh:53-80`） | 极小 |
| 2 | CI 的 `gates` job **只跑了 `make gates` 17 步中的 5 步** | 实测未覆盖 12 步：`r1-float` / `r2-unwrap` / `r3-continuation` / `check-standards.py` / `check-dead-code.py` / `r7-negative` / `r8-api-negative` / `check-assert-strength.py` / `check-verify-manifest.sh` / `check-known-missing.sh` / `manifest-negative.sh` / `gate-g6-typeset.sh`。加一个 `run: make gates` 的 job 即可 | 小（CI 时长 +30s） |
| 3 | CI 不校验 PR 是否贴了 `GREEN commit=` 收据 | 一个小 job 用正则匹配 PR body：`grep -qE 'GREEN +commit=[0-9a-f]{7,}'` | 小，但收据可伪造 |
| 4 | 单写者租约无工具 | `worker.sh claim <path>` 在 `.git/matia-lease/` 建带 `worker`/`sha`/`时间` 的文件，`init`/`gate` 时检查冲突 | 中 |
| 5 | 同域多 worker 混装检测不住 | 无法从暂存区反推"这是谁的改动"；可行替代是比对 `git diff --cached` 与各 worker 分支的改动集合，成本高 | 大，不建议 |
| 6 | 根级 `*.md` 落到 `其他`，导致纯文档交付误报跨域 | `domain_of()` 加一行 `*.md) printf 'D-DOC 文档' ;;`（放在 `docs/*` 规则之前） | 极小 |

**结论**：并行安全目前是「**worktree 隔离（强）+ presubmit 钩子（中）+ 显式列路径（纯人工）**」的三层结构。
第一层是结构性的（做对了就不可能撞），第二层有真实边界（同域不拦），第三层没有兜底。
新人最容易高估第二层——`collaboration-checklist.md` §4.1 用实测表格把边界写清了。
