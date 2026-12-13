# GitHub 侧协同设置（要真正多人协同，仓库还需要开什么）

> **本文件只写文档，不改任何仓库设置。** 以下每条给出「在哪设置」，
> 以及「不开会怎样」。核对基线：`c19b36c`。
>
> 前提认知：本仓的并行基础设施（`scripts/worker.sh` / `precommit.sh` / `integrate.sh`）
> **全部跑在本机**。GitHub 侧目前只是一个远端仓库，它**不知道**你有没有装钩子、
> 有没有跑门、有没有跨域混装。也就是说：`AGENTS.md` 的四条硬规则今天**没有一道来自远端的强制**。
> 本文件是把它们变成远端强制的路线。

---

## 0. 一句话结论

最少要开 **5 件事**，否则"多人协同"只是本机约定：

| # | 要开的 | 不开会怎样 |
|---|---|---|
| 1 | `main` 分支保护：禁直接 push + 必须 PR | 任何人（含 AI agent）一条 `git push` 就进了主干，`integrate.sh` 的队列形同虚设 |
| 2 | 必须过 CI 才能合（required status checks） | 红门可以被合进 main，"green main"不存在 |
| 3 | 必须 CODEOWNERS review | `.github/CODEOWNERS` 只是一份没人看的说明文件 |
| 4 | 禁 force push / 禁删除分支 | 历史可被重写，`bisect` 与"绑 commit 报绿"同时失效 |
| 5 | 明确 integrator 的 bypass 或改走 merge queue | 要么队列推不进 main（保护拦自己），要么保护被全局绕过（等于没开）——见 §6 |

---

## 1. `main` 分支保护

**设置路径**：`Settings → Branches → Branch protection rules → Add branch protection rule`
（新版 UI：`Settings → Rules → Rulesets → New branch ruleset`，两者都可，Rulesets 更细）

| 选项 | 设成 | 理由 |
|---|---|---|
| Branch name pattern | `main` | — |
| **Require a pull request before merging** | ✅ 开 | 直接 push 一律拒绝 |
| ↳ Require approvals | **1**（单人 owner / AI 为主时可先 0 但必须开 CODEOWNERS review） | 见 §2 权限矩阵 |
| ↳ Dismiss stale pull request approvals when new commits are pushed | ✅ 开 | 否则批了一次就能塞任意后续提交 |
| ↳ **Require review from Code Owners** | ✅ 开 | 这是唯一让 `.github/CODEOWNERS`（56 行）真正生效的开关 |
| ↳ Require approval of the most recent reviewable push | ✅ 开（若有） | 防"自己批自己最后一推" |
| **Require status checks to pass before merging** | ✅ 开 | 见 §4 的具体 check 名 |
| ↳ Require branches to be up to date before merging | ✅ 开 | 保证测的是"合并后的结果"，与 `integrate.sh land` 的语义一致 |
| **Require conversation resolution before merging** | ✅ 开（建议） | 未回的 review comment 不许合 |
| **Require linear history** | ⚠️ **先别开** | 见下方陷阱 |
| **Require signed commits** | 可选 | 与 DCO（CI `dco` job）叠加会双重负担，二选一 |
| **Do not allow bypassing the above settings** | ✅ 开（**关键**） | 不开时管理员/owner 可以直接 push，保护对"能改设置的人"等于不存在 |
| **Restrict who can push to matching branches** | ✅ 开，只留 integrator + CI | 见 §6 |
| **Allow force pushes** | ❌ 关 | 见 §3 |
| **Allow deletions** | ❌ 关 | 删 main = 灾难 |

> **陷阱：`Require linear history` 与 `integrate.sh --no-ff` 冲突。**
> `scripts/integrate.sh:76-92` 的策略是"能快进就快进，**真分叉才造合并提交**"。
> 一旦开了 linear history，分叉场景下队列产出的合并提交会被保护拒绝落地，
> 表现为"本地 `land` 成功、push 被拒"。要么不开 linear history，
> 要么改成"严禁分叉"（`land` 前强制 rebase）——二选一，别两套并存。

---

## 2. 权限矩阵（谁能做什么）

GitHub 的仓库角色是四档：`Read` / `Triage` / `Write` / `Maintain` / `Admin`。
本仓建议：

| 角色 | 谁 | 仓库角色 | 能改 workflow？ | 能合 PR？ | 能改分支保护？ | 能 force push？ |
|---|---|---|---|---|---|---|
| **Owner / Admin** | 仓库所有者（当前 `@Toobe53`） | Admin | ✅ | ✅ | ✅ | ❌（保护生效后自己也不能） |
| **Integrator** | 负责 `integrate.sh land` 收口的人 | Maintain | ❌（建议由 CODEOWNERS 拦） | ✅ | ❌ | ❌ |
| **Worker** | 各功能域 worker / AI agent 提交者 | Write | ❌ | ❌（只能推自己的 `<名字>/work`） | ❌ | ❌ |
| **外部贡献者** | 开源侧（仅 `matia-core`） | 走 Fork + PR | ❌ | ❌ | ❌ | ❌ |

**怎么落地**

- 角色：`Settings → Collaborators and teams → Add people`（或 org 里的 Team 权限）
- "谁能合 PR"不是独立开关，它等于 `Write` 及以上；**限制手段是 required reviews（§1）而不是权限本身**
- "谁能改 workflow"：GitHub 没有"按路径给权限"的原生功能。实际做法两条并用：
  1. `.github/CODEOWNERS:54` 已有 `/.github/  @Toobe53` → 配合 §1 的 "Require review from Code Owners"
  2. 给 `.github/workflows/` 单独加一条更窄的 CODEOWNERS 规则（见 §5 的补充建议）
- 若用 PAT/机器人推 workflow 文件：token 必须带 `workflow` scope；**不要**给 worker 的 token 这个 scope

---

## 3. force push 权限

| 对象 | 建议 | 路径 |
|---|---|---|
| `main` | **完全禁止**，对所有人（含 admin） | §1 的 `Allow force pushes` ❌ + `Do not allow bypassing` ✅ |
| `<名字>/work`（个人分支） | 允许本人 force push | 个人分支不在保护规则内，天然允许 |
| 保护标签（`v*`、里程碑标签） | 禁止移动/删除 | `Settings → Tags → New rule`（或 Rulesets 的 target = tags） |

**为什么 main 必须禁 force push**：
`AGENTS.md` R4 要求"报绿必须绑 commit"。如果历史可被强推重写，那么
① `GREEN commit=<sha>` 的 sha 可能不再存在；② `git bisect` 失去意义；
③ `integrate.sh` 的 `merge-base --is-ancestor` 判断会失效（它假设 `main` 只前进）。
三件事一起塌。

---

## 4. Required status checks（必须过 CI）

**设置路径**：§1 的 `Require status checks to pass before merging → 搜索并勾选`

勾选这些（名字取自实际 workflow 的 job `name:` 字段，**必须逐字一致**）：

| Check 名 | 来自 | 内容 |
|---|---|---|
| `G1+G2+G3` | `.github/workflows/ci.yml:14` | fmt / clippy / 静态规则 / `cargo deny` |
| `G4 test (ubuntu-latest)` | `ci.yml:33` | `cargo test --workspace --all-features` |
| `G4 test (macos-14)` | 同上 | 同上 |
| `G4 test (windows-latest)` | 同上 | 同上 |
| `DCO（外部贡献者必须签署）` | `ci.yml:60` | 每个 commit 带 `Signed-off-by` |
| `G5+G6+G7+G8（骨架可跑）` | `ci.yml:79` | 清单 / G6 差分 / G7 基线 / G8 性能 |
| `golden` | `.github/workflows/visual.yml` | 视觉基线（PR 触发） |

### 4.1 必须知道：CI ≠ `make gates`

`make gates` 当前是 **22 步**（`Makefile:22-44`，2026-12-13 实测；本文初稿时是 17 步，
之后新增了 G6 排版门、性能门及其负控制）。逐条比对 CI 覆盖（实测）：

**CI 已覆盖 5 步**：`fmt` / `clippy` / `check-code-rules.sh` / `cargo test` / `check-verify-list.sh`

**CI 未覆盖 12 步**：

```
bash tools/fixtures/r1-float/run.sh          bash tools/fixtures/r7-negative.sh
bash tools/fixtures/r2-unwrap/run.sh         bash tools/fixtures/r8-api-negative.sh
bash tools/fixtures/r3-continuation/run.sh   python3 tools/check-assert-strength.py
python3 tools/check-standards.py             bash tools/check-verify-manifest.sh
python3 tools/check-dead-code.py             bash tools/check-known-missing.sh
bash tools/fixtures/manifest-negative.sh     bash tools/gate-g6-typeset.sh
```

后果：一个 PR 可以 **CI 全绿 + required checks 全过**，却在本地 `make gates` 红
（典型：`check-verify-manifest.sh` 报"清单条目被删除"、`check-dead-code.py` 报新增死代码）。
这与"green main"的承诺直接矛盾。

**修法**（一条即可）：在 `ci.yml` 加一个 job

```yaml
  gates:
    name: make gates（全 17 步）
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@1.92.0
        with: { components: rustfmt, clippy }
      - uses: Swatinem/rust-cache@v2
      - run: make gates
```

> 注意：现在 `ci.yml` 里**已经**有一个 job id 叫 `gates`（`ci.yml:78`）。
> 上面这段要合并进那个 job 或改 id，否则 YAML 里会出现重复 key。

> **2026-12-13 更新（R-49）**：`ci.yml` 已有独立的 `full-gates` job 跑了 `make gates`
> （`fetch-depth: 0` + 装字体 + poppler），所以"全门不在 CI"这条已部分落地；它是否作为
> required check 仍取决于远端分支保护设置（§4 表）。同日新增的字体 preflight / G8 真实 bench /
> fuzz 真目标见 **§11**。

---

## 5. CODEOWNERS 生效的三个前提

`.github/CODEOWNERS` 存在 ≠ 生效。必须同时满足：

1. **文件在默认分支上**（`main`）。放在侧分支上不生效。
2. **开关打开**：§1 的 `Require review from Code Owners` ✅。
3. **owner 是真的 owner**：当前 56 行**全部**指向 `@Toobe53`（单人多 agent 现状）。
   团队化后按文件头注释的升级路径（`CODEOWNERS:9-12`）逐行替换成 `@matia/d-core` 等团队。

### 5.1 已知缺口：14 个单写者文件里有 4 个没有显式规则

`docs/dev/module-ownership.md` 定义 **14 个 W-EX 单写者文件**。逐条核对 CODEOWNERS 覆盖：

| # | 单写者文件 | CODEOWNERS 命中行 | 状态 |
|---|---|---|---|
| 1 | `crates/matia-core/src/lib.rs` | `:20` | ✅ 显式 |
| 2 | `crates/matia-core/src/geom.rs` | `:17`（`*` 兜底） | ❌ **缺显式规则** |
| 3 | `crates/matia-core/src/error.rs` | `:17`（`*` 兜底） | ❌ **缺显式规则** |
| 4 | `crates/matia-core/src/budget.rs` | `:17`（`*` 兜底） | ❌ **缺显式规则** |
| 7 | `crates/matia-core/src/line/mod.rs` | `:28`（`line/`） | ✅ |
| 8 | `crates/matia-core/src/line/kp.rs` | `:28`（`line/`） | ✅ |
| 9 | `crates/matia-core/src/layout.rs` | `:21` | ✅ 显式 |
| 11 | `crates/matia-core/src/outline.rs` | `:17`（`*` 兜底） | ❌ **缺显式规则** |
| 13 | `crates/matia-core/src/doc/mod.rs` | `:27`（`doc/`） | ✅ |
| 14 | `crates/matia-core/src/render/mod.rs` | `:22` + `:30` | ✅ |
| 15 | `crates/matia-core/src/render/registry.rs` | `:30`（`render/`） | ✅ |
| 23 | `crates/matia-ffi/src/lib.rs` | `:31` | ✅ |
| 24 | `crates/matia-cli/src/main.rs` | `:23` | ✅ |
| 28 | `crates/matia-core/tests/contracts.rs` | `:36`（`crates/*/tests/`） | ✅ |

**10 / 14 有显式规则；4 个缺**：`geom.rs`（19 文件扇入，全仓第一）、`error.rs`（错误码契约）、
`budget.rs`（产品阈值承诺）、`outline.rs`（3 渲染器 + 6 条度量断言）。

**为什么这是真缺口而不是形式问题**：这 4 个文件今天靠顶行 `*  @Toobe53` 兜底，
owner 恰好正确；但一旦按 `CODEOWNERS:9-12` 的升级路径把团队接进来，`*` 会指向一个
"仓库兜底组"，而 `geom.rs` 应该指向 `@matia/d-core`——**扇入最大的文件会掉进没人负责的桶**。
另外，显式规则丢失了"W-EX 需占租约"这个语义提示，review 的人看不出它是单写者文件。

**需要补的 4 行**（`.github/CODEOWNERS` 属于 `D-OPS`，**不在 E3 的独占文件清单内**，
本批未改，交 owner 落）：

```gitignore
/crates/matia-core/src/geom.rs       @Toobe53   # D-A；W-EX，19 文件扇入，改表示法 = 破坏性变更
/crates/matia-core/src/error.rs      @Toobe53   # D-A；W-EX，错误码只增不改
/crates/matia-core/src/budget.rs     @Toobe53   # D-A；W-EX，改阈值 = 改产品承诺（PRD §23.1）
/crates/matia-core/src/outline.rs    @Toobe53   # D-F；W-EX，3 渲染器 + 6 条度量断言
```

插入位置：紧接 `:24`（`/crates/matia-cli/src/cmd/` 之后、`# ---- 域内独占（W-DM）` 之前），
放在「单写者汇点」区块里语义最贴。

> 另建议一条（本批未改）：`/.github/workflows/  @Toobe53`。
> 现在 `/.github/` 整目录归 owner，粒度够用；团队化后需要把 workflow 单独收紧，
> 对应 `AGENTS.md`「改 `.github/workflows/*` 必须说明理由」这条人工规则。

---

## 6. 合并方式：本地队列 vs GitHub 原生

这是本仓最容易踩的设置坑。

### 6.1 冲突点

`scripts/integrate.sh land` 的落地动作是 **`git merge --ff-only <合并sha>` 到本地 `main`**，
之后要 **`git push origin main`** 才算到远端。而 §1 的分支保护要求"必须 PR"——
**integrator 的这次 push 会被保护拒绝**。

三种解法，选一个：

| 方案 | 做法 | 代价 |
|---|---|---|
| **A. bypass 名单**（最贴近现状） | Rulesets → 把 integrator 加进 `Bypass list`；`Do not allow bypassing` 只对其他人开 | 保护对 integrator 失效，靠流程纪律 |
| **B. 本地队列降级为预检**（最稳） | `land --dry-run` 只做预检；真落地走 PR + GitHub merge queue | 每个候选要开 PR，人工成本高 |
| **C. GitHub 原生 merge queue** | `Settings → General → Pull Requests → Allow merge queue`；分支保护里勾 `Require merge queue`；禁掉本地 push main | 与 `integrate.sh` 功能重叠，两套队列并存要先决定谁是权威 |

**建议**：单人 owner + 多 AI worker 的现状用 **A**（保住 `integrate.sh` 的权威性，
它的 `selftest` 已经证明能落能挡）；出现第二个人类 maintainer 时切 **C**。

### 6.2 合并按钮设置

`Settings → General → Pull Requests`

| 选项 | 建议 | 理由 |
|---|---|---|
| Allow merge commits | ✅ | 与 `land` 的分叉合并一致 |
| Allow squash merging | ⚠️ 建议关 | squash 会把 `<名字>/work` 的多个提交压成一个，`land` 的候选边界消失，R4 的"绑 commit"对不上 |
| Allow rebase merging | ⚠️ 建议关 | 同上（会重写 sha） |
| **Allow auto-merge** | 可选 | 与 `land` 串行语义冲突，建议关 |
| Automatically delete head branches | ✅ | 分支清理，不影响 worktree |

---

## 7. 其他建议开的项

| 项 | 路径 | 为什么 |
|---|---|---|
| Secret scanning / Push protection | `Settings → Code security and analysis` | 有 `docs/` 与 `bench/` 大量非代码文件，误提交 token 风险真实存在 |
| Dependabot alerts | 同上 | `Cargo.lock` 已在 CODEOWNERS 里，配合告警 |
| Actions 权限收紧 | `Settings → Actions → General → Workflow permissions` | 设 `Read repository contents permission`，除非某 job 明确需要写 |
| Fork PR 的 workflow 批准 | `Settings → Actions → General → Fork pull request workflows` | 外部贡献者 PR 需要人工批准才跑 CI（防 `pull_request_target` 提权） |
| 保护标签 | `Settings → Tags` | 版本标签禁移动 |
| `CODEOWNERS` 语法自检 | 本地：`gh api repos/{owner}/{repo}/codeowners/errors` | 写错一行会让**整个文件**静默失效 |

---

## 8. 一次性核对清单（只读命令，不改设置）

```bash
# 1) 分支保护到底开没开
gh api repos/{owner}/{repo}/branches/main/protection 2>&1 | head -40

# 2) 有没有 bypass 名单（谁在保护之外）
gh api repos/{owner}/{repo}/rulesets 2>&1 | head -40

# 3) CODEOWNERS 语法错在自己仓里报不报
gh api repos/{owner}/{repo}/codeowners/errors

# 4) main 上有哪些 required checks
gh api repos/{owner}/{repo}/branches/main/protection/required_status_checks

# 5) 最近 20 个直接推到 main 的提交（保护生效后应为 0）
git log --first-parent --oneline -20 main
```

> 把 `{owner}/{repo}` 换成实际值。以上命令在**只读**前提下即可判断 §1–§5 是否已落地。

---

## 9. 与本仓脚本的对应关系

| 本机机械件 | GitHub 侧对应 | 谁更权威 |
|---|---|---|
| `scripts/integrate.sh land`（先验后合） | Merge queue / required checks | **本地为权威**（方案 A）或远端（方案 C），不能两套都算数 |
| `scripts/worker.sh gate` 的 `GREEN commit=` 收据 | required status checks | 远端更权威；本地收据是前置自证 |
| `scripts/precommit.sh`（只查暂存区） | 无对应（GitHub 没有 pre-commit 钩子） | 本地唯一 |
| `.github/CODEOWNERS` | Branch protection 的 "Require review from Code Owners" | 远端唯一 |
| `AGENTS.md` 四条硬规则 | **无对应** | 本地唯一，且靠人工 |

---

## 10. 尚未解决的机制缺口（如实记录）

| # | 缺口 | 影响 | 能补吗 |
|---|---|---|---|
| 1 | `precommit.sh` 是**本地钩子**，GitHub 完全不知道 | 跳过 `--install` 或 `--no-verify` 就绕过全部 6 项检查 | 部分：CI 重跑 ①②③ 可以；④⑤ 不能 |
| 2 | `gates` job 只跑 `make gates` 22 步里的 5 步（另有 `full-gates` job 跑全门） | "CI 绿" ≠ "`make gates` 绿" | ✅ 部分：加 job 已做，是否 required 看远端（§4.1） |
| 3 | 没有任何东西强制"报绿贴收据" | R4 仍是人工核对 | ⚠️ 可用正则查 PR body，但收据可伪造 |
| 4 | 单写者租约（14 个 W-EX）无任何工具 | 两人同时改同一枢纽文件，编译器不报、测试也不报 | ⚠️ 需自建 `worker.sh claim`，YAML 见 `parallel-dev.md` §10.3 |
| 5 | 同域多 worker 的在途文件混装（`line/` + `page/`）不被 precommit 拦 | E3 类事故仍可能发生 | ❌ 技术上无法从暂存区反推归属 |
| 6 | `main` 保护与 `integrate.sh` 的 push 天然冲突 | 必须显式选 A/B/C 之一，否则保护会拦自己 | ✅ 决策项，见 §6.1 |

**这就是为什么 `AGENTS.md` 把"显式列路径"写成硬规则而不是建议**：第 5 条缺口没有技术解，
只能靠纪律；而纪律只有在有人照做清单时才有用——清单见
[`collaboration-checklist.md`](collaboration-checklist.md)。

---

## 11. CI 信任链加固（R-49，外部审查 P0②，2026-12-13）

> 背景：外部审查的结论是「本机绿但 CI 可信度未证」，拆成可机检的缺口：
> ① 字体走 LFS，但 CI 的 checkout 不拉 LFS；② G8 性能判据是**手写数字**；
> ③ 视觉基线未人工 bless，G7 仍 SKIP；④ fuzz 目标缺失时静默 SKIP（永远绿）。
> 本轮（worker `tci`）落 ①②④；③ 属 visually-bless 流程，本轮**不做**，仍记录在 §4.1/§10。
> 本节只写「改了什么、怎么验证、哪些没在本地验证」——不写没跑过的结果。

### 11.1 字体 preflight（R-49 ①）

新增 `tools/font-preflight.sh`：对 `assets/fonts/` 的两个生产字体逐项检查，
任一项不过 **exit 1 并点名是哪个字体、哪一项**：

| 检查 | 为什么 |
|---|---|
| 文件存在且可读 | LFS 目录被 sparse/清理时明确报缺哪个 |
| 不是 Git LFS 指针 | ~130 B 的指针文件不是字体；先于大小检查报，「没拉 LFS」的归因才清楚 |
| 大小 ≥ 下限 | 下限取实测 ~85%（Serif 20 MiB / Sans 12 MiB），抓截断/占位文件 |
| 前 4 字节是 SFNT/OpenType 魔数 | 抓「文件名对但内容不是字体」 |
| sha256 与 `assets/fonts/SHA256SUMS` 一致 | 内容真源；不新造第二份哈希清单（记录文件已在库） |

**负控制**：`bash tools/fixtures/font-preflight-negative.sh`，六步（a 真绿 / b 移走 Serif 必红且点名 /
c 截断必红「大小不足」/ d 同尺寸改 1 字节必红「sha256 不符」/ e 复原绿且 `git status` 前后相等 /
f 归因自证）。破坏性实验全部在 `mktemp` 夹具目录里做（`MATIA_FONT_PREFLIGHT_DIR` 是**只给夹具用**的
覆盖钩子，生产/CI 永不设置），不碰多个 worker 共享的 LFS 资产。

**CI 接线**（需要字体的 job 一律 `lfs: true`，checkout 拉取失败即红）：

| workflow / job | 改动 |
|---|---|
| `.github/workflows/ci.yml` · `G4 test`（三平台） | checkout `lfs: true`；ubuntu 上多一步显式 preflight |
| `.github/workflows/ci.yml` · `G5+G6+G7+G8` | checkout `lfs: true` + preflight 步 |
| `.github/workflows/ci.yml` · `全门（make gates 全部步骤）` | checkout `lfs: true` +（fetch-fonts 之后）preflight |
| `.github/workflows/visual.yml` · `golden` | 容器镜像无 git-lfs：先 `apt-get install git-lfs`，再 `lfs: true` checkout + preflight |
| `.github/workflows/nightly.yml` · `trend` | checkout `lfs: true` + preflight |

为什么 test/nightly 也要拉：仓库里一批中文排版测试的约定是「字体缺失则 SKIP」
（如 `crates/matia-core/tests/robustness_adversarial.rs` 自述）。不拉 LFS 时它们不跑，
G4 绿不能证明中文路径没坏——这正是要消灭的假绿。

### 11.2 G8 改成真实 bench（R-49 ②）

`ci.yml` 的 G8 原来是：

```bash
printf 'layout_b1_ms=1820\nline_1000_ms=740\nexport_pdf_ms=6400\nmem_peak_mb=612\n' > out/bench.env
./target/debug/matia-cli bench-check out/bench.env
```

数字是**手抄**的，runner 再慢都恒绿。现在改为 `bash tools/gate-perf.sh`（T-056 的唯一实现）：

- 真跑 `matia bench --font assets/fonts/SourceHanSerifSC-Regular.otf --size 100 --rounds 5`；
- 判据沿用 `crates/matia-core/src/budget.rs` 的 `PAGE_LAYOUT.limit_ms`（page-layout ≤ 30 ms/页）
  与 D-20 单形态导出（export-pdf ≤ 30 ms/页），**workflow 里不再出现任何阈值数字**；
- 超限 exit 1、测不出来 exit 2 —— 两种都让 job 红，没有 `|| true`；
- 负控制：`bash tools/fixtures/perf-gate-negative.sh`（既有，make gates 已包含）。

### 11.3 fuzz 两个真目标（R-49 ④）

原有 `fuzz/` 目录**不存在**，`fuzz.yml` 对四个目标全是「文件不在 → 打印 SKIP」，等于没有 fuzz。
本轮落独立 cargo-fuzz 工程（**不加入**根 workspace，不改根 `Cargo.toml`）：

| 文件 | 内容 |
|---|---|
| `fuzz/Cargo.toml` | 独立 workspace（空 `[workspace]` 表隔离）+ `libfuzzer-sys` + path 依赖 `matia-core`，**不引新生产依赖** |
| `fuzz/fuzz_targets/mta_parse.rs` | `.mta` 容器：`MtaArchive::open` → canonical 解析/往返，只许 Err |
| `fuzz/fuzz_targets/font_parse.rs` | 字体：`ShapeFont::new`（index 0/1）→ `shape_runs`，含非法字号 `BadSize` 负分支 |

`fuzz.yml` 同步收紧：`mta_parse` / `font_parse` 缺失即 job 红；M1 计划中的 `cls_translate` /
`pdf_emit` 仍允许 SKIP 并打印原因；`cargo install cargo-fuzz` 不再 `|| true`（装不上直接红，
不再等下一步报 "no such command"）。

本地冒烟：`bash tools/fuzz-smoke.sh`——有 nightly + cargo-fuzz 时逐目标 `fuzz build` + 限时 run；
环境缺失时打印 `SKIP:` 与原因（exit 0，但明确写「libFuzzer 未运行/未验证」），并降级跑
`cargo test -p matia-core --test robustness`（仓库既有的确定性畸形样本，见 `robustness.rs` 文件头）；
`--self-test` 自证「目标缺失必红、目标齐全不假红」。

### 11.4 本地验证记录（2026-12-13，macOS 14 · rustc 1.92.0 稳定版）

| 命令 | 结果 |
|---|---|
| `bash tools/font-preflight.sh` | exit 0：Serif/Sans 的 sha256 与 SHA256SUMS 一致 |
| `bash tools/fixtures/font-preflight-negative.sh` | exit 0：a–f 六步全过（缺字体/截断/改字节都按预期红并点名） |
| `bash tools/gate-perf.sh` | exit 0：真实数字见 §11.4.1 |
| YAML 解析：`python3 -c "import yaml,glob; [yaml.safe_load(open(p)) for p in glob.glob('.github/workflows/*.yml')]; print('yaml ok')"` | `yaml ok`（5 个 workflow 全部可解析） |
| `bash tools/fuzz-smoke.sh` | exit 0 + `SKIP: 缺 nightly 工具链`；降级 `robustness` 3 passed |
| `cargo check --manifest-path fuzz/Cargo.toml --bins` | exit 0（两个目标在 stable 下可编译；libFuzzer 运行仍需 nightly） |

#### 11.4.1 G8 真实数字（本机，`matia bench --size 100 --rounds 5`）

安静窗口（其它 worker 的门禁已跑完、`load1≈9`）实测 **exit 0**：

```text
  │ 测量：7 页 / 4472 字形 / 中位耗时 28 ms（5 轮）
  │   page-layout        实测 4 ms / 上限 30 ms  ✅
  │   b1-100p-total      外推 400 ms / 上限 3000 ms  ✅
  │   export-pdf         实测 7 ms/页（排版+导出 50 ms，PDF 23208 字节）/ 100 页外推 714 ms / 上限 10000 ms  ✅
  page-layout  实测 4 ms/页 / 上限 30 ms/页  PASS（来源：budget::PAGE_LAYOUT.limit_ms）
  export-pdf   实测 7 ms/页 / 上限 30 ms/页  PASS（来源：D-20 单形态导出）
✅ 性能门禁通过（page-layout 4 ≤ 30 ms/页；export-pdf 7 ≤ 30 ms/页）
```

**反证「不再是手写恒绿」**：本轮在多个 worker 并发跑门禁时实测到两类红——
`page-layout 99 / export-pdf 148`（load1≈68）与 `page-layout 24 / export-pdf 42`（load1≈68）。
同一 commit、同一 CLI，只是机器负载不同：这说明 G8 现在是**真在量**（绝对值门对 CPU 竞争敏感是
预期行为，不是缺陷；生产口径见 `perf-measurement.md` 的「机器太慢就换机器，不改阈值」）。

### 11.5 未本地验证（必须如实标注，不冒充 CI 结果）

| 项 | 原因 |
|---|---|
| 真实 GitHub-hosted runner 上的 LFS checkout / preflight / visual 容器 job | 本机只读、不 push；要 PR 跑到远端才有结论 |
| `cargo +nightly fuzz build/run` | 本机无 nightly、无 cargo-fuzz（`cargo +nightly` 还会卡在 rustup 网络同步）；CI 的 fuzz job 现场装 |
| ubuntu runner 上的 G8 绝对值 | 阈值是绝对 ms/页（ADR-0012），Mac 实测通过不等于 2-core runner；若红应换 runner/优化，不放宽阈值 |
| G7 视觉基线真跑 | 仍需人工 bless（R-49 ③，本轮不做；无基线时 `check-baseline.sh` 仍 SKIP） |

### 11.6 复跑清单

```bash
bash tools/font-preflight.sh                    # 字体内容（存在/大小/SFNT/sha256）
bash tools/fixtures/font-preflight-negative.sh  # 负控制：证明缺字体/截断/改字节会红
bash tools/gate-perf.sh                         # G8：真实 bench 双口径 ms/页
bash tools/fuzz-smoke.sh                        # fuzz 冒烟（环境缺失会打印 SKIP，不冒充通过）
python3 -c "import yaml,glob; [yaml.safe_load(open(p)) for p in glob.glob('.github/workflows/*.yml')]; print('yaml ok')"
bash scripts/worker.sh gate tci                 # 22 步门禁收据（绑 commit）
```
