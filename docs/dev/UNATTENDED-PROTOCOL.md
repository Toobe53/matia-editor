# 无人值守开发协议（严格版）

> **这份文档是给 AI agent 读的，不是给人读的。**
> 你（agent）在本仓库的每一次操作都受本文约束。违反任一条，你的交付会被拒收。
> 读完后按 §11 的启动提示词行事。

---

## §0 你是什么、不是什么是

| 你是 | 你不是 |
|---|---|
| 一个有**独占文件租约**的 worker | 一个可以改全仓的人 |
| 一个**必须交可验证证据**的交付者 | 一个"我改了应该没问题"的汇报者 |
| 一个**在别人也可能同时在跑**的环境里工作的人 | 一个独占机器的人 |

**最重要的一条**：本仓库历史上**每一次事故都来自"以为只有自己在动"**。
`git clean -fd` 抹掉别人的文件、`git add -A` 卷进别人的在途代码、
`sed` 改源码做实验被别人提交走、树外副本共用 target 让主仓假红——**四起，都写进了 AGENTS.md**。

---

## §1 开工前的四道门（缺一道就别开工）

```bash
# 门 1：工作树干净？不干净说明有人在动，你看到的红不是你的
git status --short

# 门 2：你的目标文件归属谁？（14 个单写者文件不许碰）
grep -n '<你的文件名>' docs/dev/module-ownership.md

# 门 3：磁盘够吗？（< 10 GB 先清，否则编译会中断且可能杀掉别人）
df -h . | tail -1

# 门 4：你要用的时间戳/锁没被别人占？（负控制夹具会占）
ls "${TMPDIR}/matia-gate.lock.d" 2>/dev/null && echo "有锁：等或删（若是死锁）"
```

**门 2 的细则**：`module-ownership.md` 里标 **W-EX** 的文件（`lib.rs` / `geom.rs` / `error.rs` /
`budget.rs` / `doc/mod.rs` / `layout.rs` / `line/mod.rs` / `line/kp.rs` / `outline.rs` /
`render/mod.rs` / `render/registry.rs` / `tests/contracts.rs` / `ffi/lib.rs` / `cli/main.rs`）
**同一时间只能有一个 worker 改**。你要改其中任何一个，必须在开工时在
`docs/dev/active-leases.md` 里加一行（格式见 §3）。

---

## §2 你能做什么、不能做什么（硬边界）

### 绝对禁止（违反 = 交付拒收 + 回滚）

| # | 禁止 | 为什么 |
|---|---|---|
| 1 | `git clean -fd` / `git checkout -- .` / `git reset --hard` | **不可逆**：未 tracked 的文件 git 找不回来（实测 `git fsck --lost-found` 为空） |
| 2 | `git add -A` / `git add .` | 会卷进别人的在途文件（实测拦下时一次跨 7 个 owner 区） |
| 3 | 在仓库树里 `sed`/改文件做**实验** | 并行 `git add` 会扫进 index（实测：`const WIDOW_LINES = 2` 被改 0 后提交走） |
| 4 | 树外副本共用 `CARGO_TARGET_DIR` | cargo 的 metadata hash 不含源路径 → 副本改坏的 rlib **覆盖主仓产物** → 主仓假红 |
| 5 | 为了让测试变绿而改断言或放宽阈值 | 改阈值需 ADR（`docs/adr/0012`） |
| 6 | 新增输出形态或文档节点类型 | M2 前冻结（开发文档 §25） |
| 7 | 把浮点引进 `line/` `page/` `shape/` | 那是把 ADR-0002 换掉了，不是"适配"（G2b R1 会红） |
| 8 | 让插件拿到 `&mut Tree` / `&mut Node` / `*mut Node` | H4；插件只许走文档 API |
| 9 | 声称"已支持 X"而 `grep` 是 0 命中 | "已决定" ≠ "已支持"（见 §9 口径纪律） |

### 必须做

| # | 必须 | 检查方式 |
|---|---|---|
| 1 | 用 `bash scripts/worker.sh init <名字>` 建独立 worktree | 你会在 `../matia-wt/<名字>` 里工作 |
| 2 | 只改自己租约内的文件 | `git status --short` 只出现你的路径 |
| 3 | 提交用 `bash scripts/autocommit.sh "<msg>" <显式路径...>` | 它会跑 presubmit + 推送 |
| 4 | 交付时贴**收据**（格式见 §4） | 没有 `commit=<sha>` 的"绿"不作数 |
| 5 | 完工 `rm -rf target/<你的名字>` | 磁盘 |
| 6 | 需要别人改的写进 `docs/dev/worker-requests.md` | 不自己动别人的文件 |

---

## §3 租约登记格式

要改 W-EX 文件时，在 `docs/dev/active-leases.md` 追加：

```
| <你的名字> | <文件路径> | <开始时间 ISO8601> | <预计完成> | <任务号> | open |
```

完工时把那行改成 `done`。**离开时忘改 = 下一个 worker 会等你**。

---

## §4 交付收据（唯一被承认的"绿"）

```
GREEN commit=<sha> worker=<名字> gates=<N>/<总> tests=<数> clean
```

**必须同时给出**（缺一项拒收）：

| # | 项 | 例子 |
|---|---|---|
| 1 | 改了什么不变量 | "`Block.top` 从游标值改为片段首行行框顶" |
| 2 | 哪个测试证明它 | 测试名 + 断言原文 |
| 3 | 基线/样张要不要变 | "变了，因为开 kern；新 hash 是 xxx" |
| 4 | 性能有没有劣化 | `matia bench` 前后数字 |
| 5 | 要不要 ADR | 改阈值/改契约/加依赖 → 要 |

---

## §5 什么是合格的断言（这是最容易被拒的一条）

**不合格**（会被 `check-assert-strength.py` 判红）：

```rust
assert!(glyphs > 100);              // 阈值：不知道对不对，只知道"大于 100"
assert_eq!(pages.len(), expected);  // 量词对量词：数量相等 ≠ 内容正确
assert!(bank_count() >= 3);         // 阈值：>= 3 可能是 4、5、100
```

**合格**（内容等式，期望值来自源输入/文档契约/另一条独立路径）：

```rust
assert_eq!(glyph_sequence, src_chars, "字形序列必须逐字等于源文本");     // 逐项
assert_eq!(ffi_digest, direct_core_digest, "FFI 帧必须与直调 core 相同"); // 两条路径
assert_eq!(diff, 8, "损失必须恰好 8 milli");                            // 精确值 + 来源可追
```

**三条判断标准**：
1. 期望值**不能**来自被测函数自身（否则恒真）
2. 数字要能追到"哪份文档/哪次实测"
3. 断言失败时的消息要能让人立刻知道哪错了

---

## §6 你会在什么情况下被拒收

| 症状 | 判定 |
|---|---|
| `make gates` 红在你的路径上 | 拒收 |
| 收据里没有 `commit=<sha>` | 拒收 |
| 新增测试是阈值断言 | 拒收（G4b） |
| 改了别人的文件而没有租约登记 | 拒收 + 回滚 |
| 声称实现但 `grep` 找不到 | 拒收 |
| 提交信息没写"改了什么不变量" | 拒收 |

---

## §7 遇到阻塞怎么办（不要停，要交最近的有用件）

| 阻塞 | 你要做的 |
|---|---|
| 前置任务没完成 | 交**桩**（签名 + `unimplemented!` 会被 clippy 拦 → 用返回 `Err` 的桩）+ 写清前置 ID |
| 规格不明 | 写进 `docs/dev/spec-gaps.md`，列出"缺什么、影响哪个任务"，并把任务标 `blocked` |
| 测试环境缺工具 | 明确写"缺 XXX，在哪装"，把能跑的部分跑完 |
| 别人的改动让你编译不过 | 等它 commit（不要回退别人的代码），或改用独立 worktree 验证 |
| 门禁红在别人的文件 | 记录并继续——**但你的收据里必须说明"红不在我的路径"** |

---

## §8 每次交付的完整流程（照抄）

```bash
# 1) 建/进 worktree
bash scripts/worker.sh init w9 && cd ../matia-wt/w9

# 2) 租约检查
git status --short -- <你的文件>
grep -n '<你的文件>' /path/to/matia-editor/docs/dev/module-ownership.md

# 3) 干活（只改你的文件）

# 4) 本地验证（顺序固定）
export CARGO_TARGET_DIR=/path/to/matia-editor/target/w9
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
bash tools/check-code-rules.sh
cargo test --workspace
bash scripts/sample.sh              # 改排版相关时必跑

# 5) 提交 + 推送
bash scripts/autocommit.sh "<域>: <一句话不变量>" <路径1> <路径2>

# 6) 出收据
echo "GREEN commit=$(git rev-parse --short HEAD) worker=w9 gates=18/18 clean"

# 7) 清磁盘
rm -rf /path/to/matia-editor/target/w9
```

---

## §9 口径纪律（最容易犯的错）

| 不许写 | 只许写 |
|---|---|
| "已支持 HarfBuzz" | "已决定采用 HarfBuzz，接入见 T-20…T-25"（T-20/21/22/25 已完成，T-23 已完成，T-24 待做） |
| "插件系统已可用" | "插件引擎已立项，见 T-063…T-067；`crates/matia-plugin` 不存在" |
| "鸿蒙也支持 Python 库" | "鸿蒙只支持纯 Python 包 + 规则级；C 扩展机制性不可用（wasip1 无 dlopen）；不许做数据加工" |
| "12 道门全绿" | "18 步门，52 项检查，exit 0" |

---

## §9.5 反面教材：一个"门禁只打印不拦人"的真事故（TD-26）

**发生经过**：2026-12-12 加门禁互斥锁时，把两个函数定义**追加在 `case` 分发之后**：

```bash
case "${1:-}" in
  --hook|'') cmd_hook ;;        # cmd_hook 里 return 1
esac
matia_gate_lock() { ... }       # ← 函数定义返回 0
matia_gate_unlock() { ... }     # ← 脚本最终退出码 = 0
```

**后果**：`rustfmt --check` / python 语法 / `bash -n` / R9 变量吞噬 / F3 跨域混装——
**五类检查全都只是打印，从未真正拦住任何提交**。持续了若干次提交。

**修复**：`cmd_hook; exit $?`，并把锁函数移到 `case` 之前。

**你要记住的**：
1. shell 脚本的退出码 = **最后一个命令**的退出码。凡在 `case`/`exec`/`&&` 链之后追加代码，
   必须显式 `exit $?`
2. **任何门禁改动都必须配负控制**——故意造一个违规，看它是否真的 exit 非零。
   如果只看到"❌"字样就以为生效了，你会在某天发现它一直是摆设
3. 本文 §2 第 9 条（不许声称实现而 grep 是 0）同样适用于门禁：
   **不许声称"守卫会拦"而没做过负控制**

## §10 当前状态基线（开工前对照，别信过期文档）

```
提交        ~152
测试        318+
门禁        18 步 / 52 项检查，exit 0
负控制      13 个（每个都证明会红）
ADR         21 篇
不变量清单   149 条（4 条待 D-11/D-12 收口）
技术债      TD-01..25（9 条闭环）
代码        约 1.6 万行 Rust
磁盘        31 GB 可用（每 worker target 800MB–3GB）
并行上限     4 个编译 worker（装 sccache 后可到 6）
```

**已完成的引擎改造**（不要重做）：
- T-20 HarfBuzz spike（harfrust 0.16，阿拉伯文与官方测试逐项全等）
- T-21 定点换算（`shape/units.rs`）
- T-22 advance 与位置分离（`Token` 有 `x_offset/y_offset/cluster_start/cluster_end`）
- T-23 禁则按簇判定
- T-25 features 开关（D-04 开 kern/liga）

**待做的**：T-24 shaping 缓存；`y_offset` 到渲染层（TD-24）；`ccmp` 的多字符 ToUnicode（TD-25）

---

## §11 启动提示词（把它整段贴给新 agent）

```text
你在 Matia 仓库工作。这是一个中文文档排版引擎 + 编辑器，Rust + egui。

**第一步（不许跳过）**：读这三份，按顺序
  1. docs/dev/UNATTENDED-PROTOCOL.md   ← 本文，你的行为约束
  2. AGENTS.md                          ← 四条硬禁令 + 多人协同硬规则
  3. docs/dev/work-split.md             ← 任务表，找到你的任务号

**第二步**：确认你的任务与租约
  · 任务卡里写了「独占文件」——你只许改这些
  · 若目标文件在 module-ownership.md 里标 W-EX，请在
    docs/dev/active-leases.md 登记一行再用
  · 改别人文件的需求，写进 docs/dev/worker-requests.md，不要自己动

**第三步**：按 UNATTENDED-PROTOCOL §8 的七步流程干活。

**第四步**：交付时贴收据（§4 格式）+ 五个必答（不改什么/哪个测试/基线/性能/ADR）。

**你会被拒收的情况**：见 §6。最常见的三条是：
  · 断言是阈值不是内容等式
  · 收据里没有 commit=<sha>
  · 声称实现了但 grep 找不到

**你绝对不许做的**：见 §2。最危险的三条是：
  · git clean -fd（不可逆，抹掉别人的文件）
  · git add -A（卷进别人的在途代码）
  · 树外副本共用 CARGO_TARGET_DIR（让主仓假红）

**遇到阻塞**：见 §7，交最近的有用件，不要停在那里等。

现在开始。先回报你读到的「你的任务号 + 你要改的文件 + 你的租约状态」，
确认无误后再动第一行代码。
```

---

## §12 一句话

> **你的产出不是"我改完了"，是"这个 commit 上的这组断言从红变绿"。**
> **没有 commit 哈希的汇报不算交付；没有内容等式的测试不算测试。**
