# AGENTS.md — 给 AI 协作者的上下文包

> 本文件是**唯一入口**。开工前先读本文件，再按需读 `docs/ai/context.md`。

## 你是谁、在什么项目里

Matia：一个自研排版引擎的中文文档编辑器（Rust + egui + 鸿蒙）。
**排版引擎不许套壳**（ADR-0001）；**功能只写在 presenter**（ADR-0006）；**长度一律定点整数**（ADR-0002）。

## 三条硬禁令（违反即失败）

| 禁令 | 检查 |
|---|---|
| `core` 非测试代码出现 `unwrap/expect/panic!/println!` | G2b R2 |
| `line/`、`page/` 出现 `f32/f64` | G2b R1 |
| `render/` 里自己写 `h - y`（应调 `layout::page_point`） | G2b R6 |

## 改完必须跑（顺序固定）

```bash
cargo fmt --all --check        # 只查不写：`cargo fmt --all` 会重排别人未提交的文件
cargo clippy --workspace --all-targets -- -D warnings
bash tools/check-code-rules.sh
cargo test --workspace
bash tools/check-verify-list.sh
bash scripts/sample.sh          # 出样张，肉眼确认版面没坏
```

## 五个必答（写在 PR 描述里）

1. 改了哪个不变量？ 2. 哪个测试证明它？ 3. 基线/样张是否需要变？ 4. 性能是否劣化？ 5. 是否需要 ADR？

## 文档地图

`Matia-产品需求文档-v2.0.md`（做什么）· `Matia-产品开发文档-v1.1.md`（怎么建）
`docs/adr/`（为什么）· `docs/dev/`（坐标/双版式/输出契约等专题）· `docs/verify/`（不变量清单）

## 禁止

**默认不改**：`baselines/`、`rust-toolchain.toml`、`deny.toml`。

**改之前必须在 PR 里写明理由**（这三类会影响所有人和 CI）：
- `docs/verify/*.verify.md` 加条目 → 必须同时加测试并跑 `bash tools/check-verify-manifest.sh --bless`
- `.github/workflows/*` → 必须说明为什么本地 `make gates` 覆盖不到
- `tools/` 下的门禁脚本 → 必须配一条"负控制"（故意造违规，证明它真能红）

**并行开发时**（多人/多 agent 同树）：
- 只用自己的 `CARGO_TARGET_DIR=target/<你的名字>`，避免抢 `target/` 排他锁
- 只对自己独占区跑 `rustfmt <具体文件>`；**不要**跑 `cargo fmt --all`（它写别人的文件）
- 报"绿"时必须绑定 commit：`git rev-parse --short HEAD` + `make gates` 输出一起贴

**永远不要**：
- 为了让测试变绿而改断言或放宽阈值（改阈值需 ADR，见 `docs/adr/0012`）
- 新增输出形态或文档节点类型（M2 前冻结，见开发文档 §25）
- **跑 `git clean -fd` / `git checkout -- .` / `git reset --hard`** —— 会毁掉别人未提交的工作
  （真的发生过：一次 `git clean -fd` 抹掉了另一个 agent 的两个未跟踪文件）
- **`git add -A` / `git add .`** —— 会卷进别人在途的文件
  （真的发生过：被 presubmit 钩子拦下，一次扫进 7 个 owner 区）
- **树外副本共用 `CARGO_TARGET_DIR`** —— cargo 的 metadata hash 不含源路径，
  隔离副本里改坏的 rlib 会**覆盖主仓同名产物**，让主仓"假红"
  （真的发生过：一次负控制让主仓在无关测试上假红，`cargo clean -p` 后才恢复）
- **直接 `sed` 仓库源码做实验** —— 并行 `git add` 会把你的临时改动扫进 index
  （真的发生过：一个 agent 把 `const WIDOW_LINES = 2` 临时改成 0，被别人 commit 走了；
  正确做法是 `mktemp` 拷贝一份改，或开独立 worktree）

## 多人协同（并行开发硬规则）

> 本节把四起**真实发生的事故**固化成规则。操作细则见 `docs/dev/parallel-dev.md`（脚本到底怎么跑）
> 与 `docs/dev/collaboration-checklist.md`（新人第一天照做）；仓库侧设置见 `docs/dev/github-setup.md`。
>
> 事故清单：**E1** `git clean -fd` 抹掉别人未提交的未跟踪文件；
> **E2** 直接用 `sed` 改仓库源码做实验，被并行 `git add` 扫进 index；
> **E3** `git add -A` 几乎把两个 worker 的在途文件一起提交（被 presubmit 拦下，一次跨 7 个 owner 区）；
> **E4** 门禁结论受别人 WIP 影响——"我绿了"不含信息量。

### 并行开发时（一条事故一条硬规则）

| # | 事故 | 硬规则 | 替代做法（照抄即可） |
|---|---|---|---|
| **R1** | E1 未跟踪文件被 `git clean -fd` 抹掉 | **禁止** `git clean -fd` / `git checkout -- .` / `git reset --hard` | 清自己的产物：`rm -rf target/<你的名字>/ out/<你的名字>/`。撤自己的改动：`git restore --source=HEAD -- <只有你的路径>`。index 脏了：`git reset <路径>`（**不带 `--hard`**，只动 index、工作区原样保留——实测见 checklist §6.2） |
| **R2** | E2 `sed` 实验改动被扫进 index | **禁止**在仓库树里做实验性改动 | 实验一律进 `mktemp` 快照或独立 worktree：<br>`T=$(mktemp -d) && git archive HEAD \| tar -x -C "$T"` → 在 `$T` 里随便改<br>或 `bash scripts/worker.sh init <你的名字>`，进 `../matia-wt/<你的名字>` 改 |
| **R3** | E3 `git add -A` 卷进别人的在途文件 | **禁止** `git add -A` / `git add .` | 显式列路径：`git add <你的文件> <你的文件>`。提交前先 `bash scripts/precommit.sh` 看分域结果。收口混装只允许 integrator 用 `MATIA_ALLOW_MIXED=1` |
| **R4** | E4 "我绿了"不含信息量 | **禁止**报绿不带 commit | 只认 `bash scripts/worker.sh gate <你的名字>` 打出的收据：<br>`GREEN  commit=<sha>  worker=<name>  gates=17/17  13s  clean`<br>贴不出 commit= 的"绿"不作数 |

**为什么 R1 是"禁止"而不是"小心"**：`git clean -fd` 删掉的、**从未被 staged 过的**文件，用 git 找不回来
（实测：`git fsck --lost-found` 输出为空）。只有曾经进过 index 的 blob 才能从
`.git/lost-found/other/<sha>` 捞出原文。所以 R1 的代价是**不可逆**的，不是"手滑重来一次"。

**R3 的机械化程度必须说清**（别以为钩子兜住了）：`scripts/precommit.sh` 的混装守卫按 **owner 域**判定，
同一域内两个 worker 的在途文件**不会被拦**——实测 `line/mod.rs` + `page/mod.rs` 都归 `D-P 排版`，
钩子的结论是"✅ 提交只含 1 个 owner 区"。所以 R3 最终靠你自己显式列路径。

**R4 的机械化程度**：`worker.sh gate` 会在收据里绑 commit，但**没有任何东西强迫你用它**，
且 CI 的 `gates` job 只跑 `make gates` 17 步里的 5 步（详见 `docs/dev/github-setup.md` §4）。
所以"绿"目前仍是**本机自证 + 人工核对**。

**收尾：写完自动提交**（每个人每次交付都走这条）

```bash
bash scripts/autocommit.sh "<提交信息>" <你改的路径1> [<路径2> ...]
# 显式暂存 → presubmit → 提交 → push origin/main；失败自动撤回暂存
# 跨域混装默认被拦；integrator 收口时加 MATIA_ALLOW_MIXED=1
```

**开工前一次性的两件事**（不做，上面四条全部失效）：

```bash
bash scripts/precommit.sh --install          # 装 pre-commit 钩子（每台机器一次）
bash scripts/worker.sh init <你的名字>        # 建自己的 worktree + 独立 target
```
