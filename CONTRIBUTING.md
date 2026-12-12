# 贡献指南（Contributing）

感谢关注 Matia。**本仓库是混合许可**：`crates/matia-core` 为 Apache-2.0 开源，其余部分为商业代码。

## 可以贡献什么

| 路径 | 是否接受外部贡献 |
|---|---|
| `crates/matia-core/**` | ✅ 接受 |
| `docs/adr/**`、`docs/mta-spec.md` | ✅ 接受（文档修正、错别字也欢迎） |
| `bench/oracle/**`、`docs/verify/**` | ✅ 接受（新增测试语料尤其欢迎） |
| 其余（presenter / ffi / cli / shells / tools 的业务部分） | ❌ 不接受（商业代码） |

## DCO（Developer Certificate of Origin）

本项目**不使用 CLA**，但要求每个提交签署 DCO 1.1。做法是在提交信息末尾加一行：

```
Signed-off-by: 你的名字 <你的邮箱>
```

`git commit -s` 会自动加上。这一行表示你声明：

1. 该贡献是你创作的，或你有权以本项目的许可证提交；
2. 你同意该贡献以 `Apache-2.0` 发布（针对 `matia-core`）。

未签 DCO 的 PR 会被 CI 拦下（见 `.github/workflows/ci.yml` 的 dco 检查）。

## 提交前

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
bash tools/check-code-rules.sh     # 项目自有静态规则（禁 f64 / 禁 unwrap / 禁 unsafe）
cargo test --workspace
bash tools/check-verify-list.sh    # 必须验证清单
```

## 代码风格

见 `Matia-开发规范.md`。三条最容易踩的：

1. `matia-core` 里禁止 `unwrap/expect/panic!/println!`
2. `line/` 与 `page/` 目录禁止 `f32/f64`（长度一律 `Length(i32)`，单位 1/1000pt）
3. 对外 API 必须有 `///` 文档注释，数据结构的单位要写清

## 提 PR

- 一个 PR 一件事，≤ 3 天工作量
- PR 描述用 `.github/pull_request_template.md` 的模板，8 道门逐项勾
- 新增行为必须补测试，并在 `docs/verify/` 对应清单里加一条（清单条目只增不删）

## 多人并行（多 worker / 多 agent 同仓）

本仓常态是**几个人（和几个 AI agent）同时在一棵仓上干活**。这带来一类普通 git 教程不会讲的事故：
你的"清理"会删掉别人未提交的工作，你的"提交"会卷进别人的在途文件，你的"绿了"会因为别人的
WIP 而毫无信息量。四条硬规则（原文见 `AGENTS.md` §「多人协同」）：

| 禁止 | 为什么 | 替代做法 |
|---|---|---|
| `git clean -fd` / `git checkout -- .` / `git reset --hard` | 会毁掉别人未提交的工作；**从未 staged 过的文件删了就找不回来**（`git fsck --lost-found` 也捞不到） | 清自己的产物用 `rm -rf target/<你>/`；撤自己的改动用 `git restore --source=HEAD -- <你的路径>`；index 脏了用 `git reset <路径>`（不带 `--hard`） |
| 在仓库树里 `sed` 源码做实验 | 并行 `git add` 会把你的临时改动扫进 index 并提交走 | 实验进 `mktemp` 快照（`git archive HEAD \| tar -x -C "$T"`）或独立 worktree |
| `git add -A` / `git add .` | 会卷进别人在途的文件 | 显式列路径 `git add <文件>`；提交前 `bash scripts/precommit.sh` |
| 报"绿了"不带 commit | 别人无法验证，也无法复现 | 只认 `bash scripts/worker.sh gate <名字>` 的收据：`GREEN  commit=<sha>  …  clean` |

### 开工三件套

```bash
bash scripts/precommit.sh --install        # ① 装 pre-commit 钩子（每台机器一次）
bash scripts/worker.sh init <你的名字>      # ② 独立 worktree + 独立 target/<名字>
git status --porcelain                     # ③ 必须为空
```

照抄 `init` 打印的两行（是绝对路径）。**不要**自己写 `$PWD/target/<名字>`。
从 worktree 里跑脚本时记得 `export MATIA_REPO=<仓库绝对路径>`。

### 提交粒度

- **一个 commit 只含一个 owner 域**。`scripts/precommit.sh` 的第 5 项会按域判定并阻断跨域提交。
- 它的边界要说清：`line/*` 与 `page/*` 同属 `D-P 排版`，**同域内的两个 worker 在途文件不会被拦**。
  所以"显式列路径"是最后一道人工防线。
- 确实要混装（integrator 收口）→ `MATIA_ALLOW_MIXED=1 git commit …`，仅限收口。

### 交付

```bash
bash scripts/worker.sh gate <你的名字>      # 跑全门 + 打印绑 commit 的收据
bash scripts/integrate.sh land --dry-run   # 预演：合到临时树跑全门，不落地
bash scripts/integrate.sh land             # 真落地：绿则 ff，红则退回（main 不动）
```

候选**先验后合**：红门只退回你的分支，不影响主干。队列是串行的，别在 `land` 跑着时改 `main`。

**逐条动作清单**见 [`docs/dev/collaboration-checklist.md`](docs/dev/collaboration-checklist.md)（新人第一天照做）；
**脚本行为细节**见 [`docs/dev/parallel-dev.md`](docs/dev/parallel-dev.md)；
**仓库设置（分支保护 / CODEOWNERS / 权限）**见 [`docs/dev/github-setup.md`](docs/dev/github-setup.md)；
**文件归谁**见 [`docs/dev/module-ownership.md`](docs/dev/module-ownership.md)。

DCO 与并行不冲突：`git commit -s -m "…"` 一次带上签署行即可。

## 安全漏洞

**不要开公开 issue**，见 `SECURITY.md`。
