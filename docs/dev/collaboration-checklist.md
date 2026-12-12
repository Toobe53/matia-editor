# 多人协同开工清单（新人第一天照做）

> **这份文件解决什么**：四个人同时在一个仓库里干活，已经有四起真实事故——
> 未提交的文件被 `git clean -fd` 抹掉、实验改动被别人的 `git add` 扫走、
> `git add -A` 差点提交两个 worker 的在途文件、以及"我绿了"因为别人 WIP 而不算数。
>
> 本文件是**逐条能照做的动作**，按一天的时间顺序排列。
> 规则原文见 `AGENTS.md` §「多人协同（并行开发硬规则）」；
> 脚本到底怎么跑见 `docs/dev/parallel-dev.md`；仓库设置见 `docs/dev/github-setup.md`。
>
> **有分歧时以脚本为准**：`scripts/worker.sh` / `scripts/precommit.sh` / `scripts/integrate.sh`
> 是可执行的事实，本文与 `parallel-dev.md` 只是它们的说明书。

---

## 0. 三十秒版

```bash
bash scripts/precommit.sh --install           # ① 装钩子（每台机器一次）
bash scripts/worker.sh init <你的名字>         # ② 建自己的 worktree + 独立 target
# 复制脚本打印的两行：export CARGO_TARGET_DIR=… / cd …
git status --porcelain                        # ③ 必须为空
# …只改自己租约内的文件…
git add <你的文件>                             # ④ 显式列路径，永不 -A / .
bash scripts/worker.sh gate <你的名字>          # ⑤ 拿绑 commit 的收据
```

五步缺任何一步，"并行安全"就不成立。下面逐节展开。

---

## 1. 开工前（这台机器只做一次）

### 1.1 装 pre-commit 钩子

```bash
bash scripts/precommit.sh --install
```

它把 `.git/hooks/pre-commit` 写成对 `scripts/precommit.sh --hook` 的调用（`scripts/precommit.sh:195-211`）。
若已有别的 pre-commit 钩子，脚本会先备份成 `pre-commit.bak.<时间戳>`，不静默覆盖。

**验证钩子真的装上了**：

```bash
test -x .git/hooks/pre-commit && echo "hook OK" || echo "hook MISSING"
grep -q 'scripts/precommit.sh' .git/hooks/pre-commit && echo "是我们的钩子"
```

> **现状提醒（已知缺口）**：`scripts/worker.sh init` **不会**帮你装、也不会检查这个钩子。
> 钩子缺失时一切照常跑，只是所有提交都不再经过 presubmit。
> 所以这一步必须你自己确认——见 `docs/dev/parallel-dev.md` §9「需人工遵守」清单第 5 条。

### 1.2 建自己的 worktree

```bash
bash scripts/worker.sh init <你的名字>
```

名字只许字母数字 `_` `-`，不以 `.` 或 `-` 开头（`scripts/worker.sh:38-42`）。脚本做三件事：

| 产物 | 位置 | 用途 |
|---|---|---|
| worktree | `<仓库父目录>/matia-wt/<你的名字>` | 你的独立工作树（`MATIA_WT_ROOT` 可改） |
| 分支 | `<你的名字>/work` | 你的候选分支，基于 `main` |
| target | `<仓库>/target/<你的名字>` | 你的编译目录，避开 `target/` 排他锁 |

重跑 `init` 会复用已有的树和分支，不破坏内容。

### 1.3 把脚本打印的两行放进 shell

`init` 结尾会打印（`scripts/worker.sh:73-75`）：

```bash
export CARGO_TARGET_DIR=<仓库绝对路径>/target/<你的名字>
cd <仓库父目录>/matia-wt/<你的名字>
```

**照抄脚本打印的绝对路径**，不要自己写 `$PWD/target/<你的名字>`——`$PWD` 取决于你在哪敲，
在 worktree 里敲就变成 `<worktree>/target/<名字>`，等于多一份 800MB 编译产物，并且破坏了
"一 worker 一 target" 的约定。

### 1.4 确认自己的 target 目录

```bash
echo "$CARGO_TARGET_DIR"                       # 必须是 <仓库>/target/<你的名字>
mkdir -p "$CARGO_TARGET_DIR"
ls -d "$CARGO_TARGET_DIR"
```

没设 `CARGO_TARGET_DIR` 时，`cargo` 会去抢 `<仓库>/target/` 的排他锁，和所有没设的人排队等锁。
这是"我这边 cargo 卡住不动"的最常见原因。

---

## 2. 开工前（每次动手之前）

### 2.1 确认工作树干净

```bash
git status --porcelain        # 必须为空
git rev-parse --short HEAD    # 记住这个 sha，报绿要用
```

**不干净就不要开始改代码。** 脏树里的改动在 `git checkout` / `git stash` / 别人 `git clean` 面前
没有任何保护，而且你后续的每一次 `git add` 都可能顺手带走别人的东西。

不干净时的**安全**处置（按优先级）：

```bash
git stash push -m "wip: <一句话>" -- <只有你的路径>   # 只暂存你自己的文件
# 或：直接在 worktree 里提交一个 wip commit（内容进了 object 库，怎么都找得回来）
```

**禁止**用 `git reset --hard` / `git checkout -- .` / `git clean -fd` 来"清干净"——那是事故 E1。

### 2.2 同步主干（按需，不要每天强制）

```bash
git log --oneline -5                 # 看主干最近改了什么
git rebase main                      # 或 git merge main，团队内统一一种
```

rebase 只允许对自己的 `<你的名字>/work` 分支做，**永远不要**对 `main` 做。

### 2.3 看清队列状态

```bash
bash scripts/worker.sh status        # 谁的树领先/落后多少、各自有几个未提交文件
bash scripts/integrate.sh list       # 谁在排队等着落地
```

`status` 里别人的"未提交 N"不是八卦，是提醒：那棵树上还有未提交工作，此刻**任何全仓破坏性命令
（`clean` / `reset --hard` / `checkout -- .`）都会毁掉它**。

---

## 3. 改代码：只动自己租约内的文件

### 3.1 先查这个文件归谁

权威表：`docs/dev/module-ownership.md` §2.2「逐文件所有权表（38 个 `.rs` 全覆盖）」。
三种写模式（`module-ownership.md:179-182`）：

| 写模式 | 含义 | 你要做什么 |
|---|---|---|
| **W-EX** 单写者 | 同时只允许一个 worker 改 | **先占租约**，在 PR 描述 / 派工单写 `持锁: <路径> (worker <名字>, 目标: …)` |
| **W-DM** 域内独占 | 只需域内不撞车 | 同域其他人没在改就行 |
| **RO** 只读共享 | 任何域可读，只有 owner 在协议下可写 | 你要改 → 提需求单给 owner，不要自己动手 |

### 3.2 14 个单写者文件（碰之前必须占租约）

```
crates/matia-core/src/lib.rs               ← 模块声明汇点
crates/matia-core/src/geom.rs              ← 19 文件扇入
crates/matia-core/src/error.rs             ← 错误码契约
crates/matia-core/src/budget.rs            ← 产品阈值承诺
crates/matia-core/src/doc/mod.rs           ← 4 个 crate 扇入 + 版本门
crates/matia-core/src/layout.rs            ← 全仓枢纽，13 读者
crates/matia-core/src/line/mod.rs          ← Token 契约
crates/matia-core/src/line/kp.rs           ← Item 契约（与上一条必须同一 worker）
crates/matia-core/src/outline.rs           ← 3 渲染器 + 6 条度量断言
crates/matia-core/src/render/mod.rs        ← 子模块声明汇点
crates/matia-core/src/render/registry.rs   ← 唯一扩展点
crates/matia-core/tests/contracts.rs       ← 契约测试本体
crates/matia-ffi/src/lib.rs                ← 跨语言 ABI
crates/matia-cli/src/main.rs               ← 集成汇点
```

（来源：`module-ownership.md` §3.2 单写者清单；统计口径见 §2.2「W-EX = 14」。）

### 3.3 最容易违反的三条

1. **`lib.rs` / `render/mod.rs` 只许末尾追加一行 `pub mod`**（R-3/R-4 追加不重排）——重排会让所有人的
   分支在同一个 hunk 上冲突。
2. **`line/mod.rs` 与 `line/kp.rs` 必须同一个 worker 改**（`module-ownership.md` §7-S1）：
   `Item` 定义在 `kp`、生产在 `mod`、消费在 `layout`，拆给两个人必然有一个编不过。
3. **`cli/main.rs` 是集成汇点**：同一批次只能一个 worker 改，其他人提"接线需求单"。

### 3.4 实验性改动（E2 的根因）

**不要在仓库树里 `sed` 源码做实验。** 实测代价：一个 agent 把 `const WIDOW_LINES = 2` 临时改成 `0`
验证分页，被并行的 `git add` 扫进 index 并 commit 走了。

正确姿势，两选一：

```bash
# 方案 A：mktemp 快照（一次性实验，最快）
T=$(mktemp -d) && git archive HEAD | tar -x -C "$T" && cd "$T"
# ……在这里爱怎么改怎么改，仓库树一个字都没动……

# 方案 B：独立 worktree（实验要跑 cargo / 要反复试）
bash scripts/worker.sh init exp-<你的名字>
cd ../matia-wt/exp-<你的名字>
```

方案 B 的额外好处：你在独立的树里，别人的 `git add -A` **物理上**扫不到你的文件——
这正是事故 E2/E3 的结构性解法。

---

## 4. 提交前：`scripts/precommit.sh` 到底检查什么

装了钩子后每次 `git commit` 自动跑；也可以手工干跑：

```bash
bash scripts/precommit.sh
```

**它只看暂存区**（`git diff --cached --name-only --diff-filter=ACMR`，`scripts/precommit.sh:64`），
不碰别人未提交的工作区。共 **6 项**检查（前 4 项对具体文件，5 项对提交粒度，6 项仅告警）：

| # | 检查 | 判据 | 结果 | 代码位置 |
|---|---|---|---|---|
| 1 | **Rust 格式** | 对暂存的每个 `.rs` 跑 `rustfmt --edition 2021 --check`（只查不改） | 不过 → **阻断** | `:88-99` |
| 2 | **Python 语法** | 对暂存的 `.py` 跑 `python3 -m py_compile` | 不过 → **阻断** | `:101-108` |
| 3 | **Shell 语法** | 对暂存的 `.sh` 跑 `bash -n` | 不过 → **阻断** | `:110-119` |
| 4 | **全角字符吞变量名** | 字节级正则找 `$VAR` 紧跟非 ASCII（bash 3.2 会把它当成变量名的一部分，`set -u` 下崩） | 命中 → **阻断** | `:121-151` |
| 5 | **混装守卫（F3）** | 暂存区跨 **>1 个 owner 域** 时报错（域映射见 `:31-60`） | 跨域 → **阻断**，`MATIA_ALLOW_MIXED=1` 放行 | `:154-169` |
| 6 | **大文件守卫** | 单个文件 >2MB 且不在白名单（`.mta` / `.pdf` / `assets/fonts/*`） | **仅警告，不阻断** | `:171-184` |

### 4.1 第 5 项的真实边界（必须知道）

它按 **owner 域**判定，不是按"人"判定。第 4 节的映射是这样的：

```
line/*  → D-P 排版        page/*  → D-P 排版        doc/*  → D-A 文档模型
render/*→ D-R 渲染        src/*.rs→ D-A 核心杂项    tests/* → D-T 测试
```

**实测**（把两个 worker 的在途文件放进同一暂存区）：

| 暂存内容 | 钩子结论 |
|---|---|
| `line/mod.rs` + `line/kp.rs` | ✅ 通过（同属 D-P） |
| `line/mod.rs` + `page/mod.rs` | ✅ 通过（**都**算 D-P，跨目录也没拦） |
| `doc/mod.rs` + `line/mod.rs` | ❌ 阻断（2 个 owner 区） |

结论：**同一域内两个 worker 的在途文件，钩子不会拦你。** 所以 §2.1 的"只加显式路径"不是礼貌建议，
是最后一道人工防线。

### 4.1.1 已知误报：纯文档交付会被判跨域

根目录的 `AGENTS.md` / `CONTRIBUTING.md` 在 `domain_of()` 里没有规则，落到兜底的 `其他`；
而 `docs/*` 是 `D-DOC 文档`。所以"改根级文档 + 改 `docs/dev/`"这一件**单一的事**会被判成 2 个域并阻断
（实测输出见 `parallel-dev.md` §9.1）。这不是你做错了，按下面任一种过：

```bash
# ① 拆两个 commit（推荐）
git add AGENTS.md CONTRIBUTING.md
git commit -m "docs(agents): …"
git add docs/dev/xxx.md
git commit -m "docs(dev): …"

# ② 确认是一件事时显式放行
MATIA_ALLOW_MIXED=1 git commit -m "…"
```

### 4.2 第 6 项不阻断

大文件只警告。真要拦得靠 `land` 时的全门，而全门也不查文件大小——所以大文件靠自觉。

### 4.3 不要用 `--no-verify` 当常规通道

`git commit --no-verify` 能跳过全部 6 项。**注意**：`parallel-dev.md` 旧版说"会被 integrator 的全门抓到"，
这句话对第 1–4 项成立（`make gates` 里有 fmt / clippy / test），对**第 5 项混装不成立**——
`make gates` 的 17 步（`Makefile:14-31`）没有任何一步检查提交粒度。已在该文件 §9 更正。

---

## 5. 交付：`scripts/integrate.sh land` 的语义

### 5.1 一句话

**候选先验后合**：你的 `<名字>/work` 分支先在临时树里与 `main` 合并、跑全门，**全绿之后**才允许进主干。
红门只退回你的候选，`main` 一动不动。

### 5.2 完整动作序列（`scripts/integrate.sh:59-131`）

| 步 | 动作 | 失败时 |
|---|---|---|
| 0 | **preflight**：主干树有未提交改动 → `exit 2`，拒绝运行 | 把改动搬进 worktree 或 `git stash`（`:136-143`） |
| 1 | 选候选：所有领先 `main` 的 `*/work` 分支 | 队列为空 → 提示无事可做 |
| 2 | `git worktree add --detach <tmp>/wt main` | 建树失败 → 退回 |
| 3 | **能快进就快进**：`main` 是候选祖先 → `git merge --ff-only`；否则 `--no-ff` 造合并提交，消息 `Merge <分支> (<sha>): <主题>` | 冲突 → `merge --abort` + 退回，`main` 未动（`:83-90`） |
| 4 | 在临时树跑 **`make gates`**，`CARGO_TARGET_DIR=<仓库>/target/integ` | 红 → 打印门日志末 20 行并退回（`:99-106`） |
| 5 | 绿 → `git merge --ff-only <合并 sha>` 让 `main` 前进 | 快进失败 → 提示清理后手工 `git merge --ff-only <sha>` 收口 |

### 5.3 你要会用的四条命令

```bash
bash scripts/integrate.sh list             # 谁在排队
bash scripts/integrate.sh land --dry-run   # 预演：合到临时树 + 跑全门，不落地（main 不动）
bash scripts/integrate.sh land             # 真落地：绿则 ff，红则退回
bash scripts/integrate.sh selftest         # 4 组控制：能落 / 能挡 / 冲突能退 / 分叉造合并提交
```

> `--dry-run` 也要求主干树干净（preflight 在解析参数之前），这点与"预演不动 main"并列记住。

### 5.4 队列是串行的

一次只验一个候选。这是 bors/homu 的原始设计：**用排队换主干可信**。
想并行验证多个候选，用 `land --dry-run` 批跑，再按顺序真落。
因此**不要**在 `land` 跑着的时候去改 `main` 树——第 5 步的 `--ff-only` 会失败。

---

## 6. 出问题：四种典型事故的恢复步骤

> 原则：**先停手、先看清、再动手**。任何恢复动作之前先跑 `git status --porcelain` 和
> `git diff --cached --name-only`，把现状写下来。

### 6.1 事故 E1：文件被 `git clean -fd` 清掉了

**先判断它有没有进过 index**——这决定了能不能找回。

```bash
# ① 从"曾经 staged 过"的 blob 里捞（这是唯一可靠的 git 恢复路径）
git fsck --lost-found
find .git/lost-found/other -type f -newer .git/HEAD 2>/dev/null | while read -r f; do
  echo "=== $f ==="; head -20 "$f"
done
```

**实测结论（必须记住）**：

| 文件状态 | 被 `git clean -fd` 删除后 | 证据 |
|---|---|---|
| 从未被 staged 过 | **git 找不回来**，`git fsck --lost-found` 输出为空 | 沙箱实测 |
| 曾经 `git add` 过 | blob 留在 object 库，`git fsck --lost-found` 落到 `.git/lost-found/other/<sha>`，`cat` 即原文 | 沙箱实测，内容完整 |

```bash
# ② 找回曾经入库的 blob（上一步给出的 <sha>）
git cat-file -p <sha> > 恢复的文件名
# 或直接抄 .git/lost-found/other/<sha> 的内容
```

**③ 其他辅助路径**（不能当主要依赖）：

- **编辑器本地历史**：VS Code 在
  `~/Library/Application Support/Code/User/History/`（本机实测存在）。
  每个文件一个目录，内容是历次保存的快照——非常适合找回"刚被删的未提交文件"。
- **APFS 本地快照**：`tmutil listlocalsnapshots /`。本机实测只有 `com.apple.os.update-*`
  系统更新快照，**没有**小时级 Time Machine 本地快照 → 本机这条路走不通。

**④ 预防（比恢复重要）**

- 重要但未跟踪的文件，先 `git add <文件>` 一次：内容进了 object 库，之后怎么删都能捞。
- 更彻底：在自己的 worktree 里提交 wip commit（`git commit -m "wip: …"`），分支上的东西不会丢。
- 看到别人 `worker.sh status` 里有"未提交 N"时，**不要**在任何共享树上跑破坏性命令。

### 6.2 事故 E2：index 被污染（别人的/实验的改动被 `git add` 扫进暂存区）

```bash
# ① 看清暂存区到底有什么
git diff --cached --name-only
git diff --cached --stat

# ② 逐条撤出（不带 --hard，只动 index，工作区一个字都不变）
git reset <不该在里面的路径>
git reset <另一个不该在里面的路径>

# ③ 确认：暂存区只剩你自己的文件，且工作区内容还在
git diff --cached --name-only
git status --porcelain          # 被撤出的文件应显示为 " M"（未暂存但内容保留）
```

**关键区别（实测）**：

| 命令 | 动 index | 动工作区 | 能不能用 |
|---|---|---|---|
| `git reset <路径>` | ✅ | ❌ | **可以**，这是正确工具 |
| `git reset --hard` | ✅ | ✅ **毁掉全部未提交改动** | **禁止** |
| `git checkout -- .` | ✅ | ✅ **毁掉未暂存改动** | **禁止** |
| `git restore --staged <路径>` | ✅ | ❌ | 可以，与 `git reset <路径>` 等价 |

撤出后重新 `bash scripts/precommit.sh` 干跑一遍，确认 6 项都过。

### 6.3 事故 E3：提交混装了（一个 commit 里有两个域/两个 worker 的东西）

**先确认这个提交有没有推出去。**

```bash
git log --oneline -1
git show --stat HEAD            # 看它到底装了什么
git branch -r --contains HEAD   # 空输出 = 还没推出去，可以安全重写
```

**情况 A：没推出去（最常见）——拆成两个 commit**

```bash
git reset --soft HEAD~1         # 只回退"提交"这个动作：改动全部留在暂存区，工作区不动
git reset                       # 把暂存区全部撤出（同样只动 index）
git add <你这一批的文件>          # 显式列路径，第一件事
bash scripts/precommit.sh        # 确认只含 1 个 owner 区
git commit -m "<域 A>: …"

git add <另一批文件>
bash scripts/precommit.sh
git commit -m "<域 B>: …"
```

`--soft` 是安全的：它不碰工作区，也不碰 index 的内容（只是把 HEAD 指回去）。

**情况 B：已经推出去（公共分支）——不要重写历史**

```bash
git revert <混装提交>            # 先在主干上撤掉
# 然后按情况 A 的方式重新拆成两个干净提交再推
```

只有**你自己独占、确定没人基于它工作**的 `<你的名字>/work` 分支才允许 `git rebase -i` 重写。

**情况 C：integrator 收口时确实要混装**

```bash
MATIA_ALLOW_MIXED=1 git commit -m "chore(integrate): 收口…"
```

这个环境变量**只给 integrator 收口用**。普通 worker 用它 = 绕过唯一的混装守卫。

### 6.4 事故 E4：门禁结论被别人的 WIP 污染（"我绿了"不算数）

**症状**：同一小时内 `make gates` 红→绿→红；你什么都没改。

**根因**：在共享树里跑门，门的结论是"全树状态（含别人未提交文件）"的函数。

```bash
# ① 确认自己在自己的 worktree 里，而不是共享树
pwd; git rev-parse --show-toplevel

# ② 确认树是干净的——脏树的"绿"只覆盖已提交内容
git status --porcelain

# ③ 用脚本拿收据（它会打印 commit + 是否 dirty）
bash scripts/worker.sh gate <你的名字>
```

收据只有两种可信形态：

```
GREEN  commit=<sha>  worker=<名字>  gates=17/17  13s  clean              ← 可信
GREEN  commit=<sha>  worker=<名字>  gates=17/17  13s  未提交=3（收据只覆盖已提交内容）  ← 只覆盖 commit
```

（`scripts/worker.sh:150-165`。第二种说明你还有未提交改动：先把它们提交，再重跑一次。）

**④ 如果门在 integrator 树里红、在你树里绿**——两边 commit 不同，**以 integrator 的 commit 为准**
（队列就是这么设计的，见 `parallel-dev.md` §6）。不要争"我这里是绿的"。

**⑤ 报绿模板**（直接贴 PR）：

```
GREEN  commit=<sha>  worker=<你的名字>  gates=17/17  <耗时>  clean
```

---

## 7. 收工

```bash
bash scripts/worker.sh status                    # 确认你的树已交接（未提交 0）
git -C ../matia-wt/<你的名字> log --oneline -3    # 交了什么
bash scripts/integrate.sh list                   # 你的分支在不在队列里
```

磁盘吃紧时（`du -sh target/*` 合计 > 4GB）：

```bash
bash scripts/worker.sh rm <你的名字>              # 树是脏的会拒绝，说明还有未提交工作
rm -rf target/<你的名字>                          # 只删自己的 target
```

`rm` 默认不动分支（分支留着，宁可占几百字节也不要丢工作）。

---

## 附录 A：命令速查

| 我要… | 命令 |
|---|---|
| 装钩子（一次） | `bash scripts/precommit.sh --install` |
| 建/复用我的树 | `bash scripts/worker.sh init <名字>` |
| 我的树在哪 | `bash scripts/worker.sh path <名字>` |
| 干跑 presubmit | `bash scripts/precommit.sh` |
| 跑门拿收据 | `bash scripts/worker.sh gate <名字>` |
| 快速自查（约 3s） | `bash scripts/worker.sh gate <名字> --fast` |
| 我的交付物自己的验收 | `MATIA_EXTRA_GATE='bash bench/<你的>/verify.sh' bash scripts/worker.sh gate <名字>` |
| 看全局 | `bash scripts/worker.sh status` |
| 看队列 | `bash scripts/integrate.sh list` |
| 预演落地 | `bash scripts/integrate.sh land --dry-run` |
| 真落地 | `bash scripts/integrate.sh land` |
| 验证队列本身没坏 | `bash scripts/integrate.sh selftest` |

## 附录 B：环境变量

| 变量 | 默认 | 作用 | 文档状态 |
|---|---|---|---|
| `MATIA_REPO` | 脚本所在仓库 | 从**任意** worktree 跑脚本时的主仓路径 | `parallel-dev.md` §1.1 |
| `MATIA_WT_ROOT` | `<仓库>/../matia-wt` | worktree 根目录 | 本节 |
| `MATIA_MAIN` | `main` | 主干分支名 | 本节 |
| `MATIA_ALLOW_MIXED` | `0` | `1` = 放行跨域混装提交（**仅 integrator**） | `parallel-dev.md` §3 |
| `MATIA_ALLOW_DIRTY` | `0` | `1` = 队列容忍脏主干（**不推荐**） | `parallel-dev.md` §6 |
| `MATIA_GATES_CMD` | `make gates` | 队列用的全门命令 | 本节 |
| `MATIA_INTEG_TARGET` | `<仓库>/target/integ` | 队列的编译目录 | 本节 |
| `MATIA_KEEP` | `0` | `1` = 保留临时集成树（排障） | 本节 |
| `MATIA_EXTRA_GATE` | 空 | 额外跑一条"本任务自己的验收命令" | 本节 |
