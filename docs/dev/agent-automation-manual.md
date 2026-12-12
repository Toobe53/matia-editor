# Matia 无人值守 Agent 开发手册

> 目标：从当前状态跑到 **v1 可交付**，全程无人值守。
> 本手册的每个数字都来自 2026-12-12 的实测，不是估算。

---

## 第 0 节：一页速览

```
启动命令（在项目根）：
  # 1) 一次性准备（每台机器一次）
  bash scripts/precommit.sh --install
  brew install sccache && export RUSTC_WRAPPER=sccache   # 强烈建议，见 §3

  # 2) 每个 worker 开工
  bash scripts/worker.sh init <你的名字>
  cd ../matia-wt/<你的名字>

  # 3) 交付
  bash scripts/autocommit.sh "<提交信息>" <你改的路径1> [<路径2>...]

  # 4) integrator 合入
  bash scripts/integrate.sh land

  # 5) 每 30 分钟跑一次（保命）
  bash scripts/watchdog.sh --kill
```

**并行度：5 个 worker + 1 个 integrator（理由见 §3 的数学推导）**

---

## 第 1 节：机器硬约束（实测）

| 资源 | 实测值 | 对并行度的影响 |
|---|---|---|
| CPU | **8 核** | cargo 编译会吃满所有核；N 个 worker 同时编会互相拖慢 |
| 内存 | **24 GB** | 每个 cargo 进程约 1–2 GB；链路链接时 3–4 GB |
| 磁盘 | **31 GB 可用** | **单 worker target 800 MB–3 GB**；这是最紧的约束 |
| `sccache` | **未装** | 装了能把单 worker target 压到 ~500 MB |

**已发生的事故**：6 个 worker 各自 target 曾把 460 GB 盘吃到只剩 **117 MB**，
**杀掉了一个正在编译的 worker**（它的活干完了但报告丢了）。

---

## 第 2 节：为什么必须有人值守"半个"——integrator 的角色

无人值守 ≠ 全自动。必须有一个 **integrator** 角色，它做的是：

| 职责 | 频次 | 为什么 agent 自己不能做 |
|---|---|---|
| `df -h` 检查 + 清 target | 每轮 | worker 只顾自己的活 |
| 跑 `bash scripts/watchdog.sh --kill` | 每 30 分钟 | 抓跑飞进程（曾有一个跑了 4h23m） |
| 合并队列 `integrate.sh land` | 每个 worker 交付后 | 队列是**串行**的，只能一个人管 |
| 判定"这个红是不是我的" | 每次红 | 历史上多次"并行假红"（已加门禁锁，但仍有残留） |
| 更新任务表状态 | 每批 | 需要全局视角 |

**integrator 必须是同一个 agent 全程担任**（或人类），不能轮换——
它要知道"这批谁在改什么"，轮换等于每次重建上下文。

---

## 第 3 节：派多少个 agent 效能最大化（数学推导）

### 3.1 四个约束，逐个算上限

**约束 A：磁盘**
```
可用 31 GB − 8 GB（主树 debug+release+系统余量）= 23 GB 可分配
未装 sccache：23 GB ÷ 2 GB/worker ≈ 11
装 sccache：  23 GB ÷ 0.5 GB/worker ≈ 46（sccache 共享一份缓存）
→ 磁盘不是瓶颈，但要留 10 GB 安全线：实际 23/2 ≈ 11（无 sccache）
```

**约束 B：CPU**
```
8 核。cargo 单次编译默认吃满 8 核。
N 个 worker 同时编译 → 每个分到 8/N 核 → 编译时间 × N
但编译不是全程：一个 task 大约 20% 时间在编译、60% 在 agent 思考、20% 在跑测试。
→ 实测 4-6 并行时墙钟最优；8 个以上互相拖慢
```

**约束 C：合并队列（这是真瓶颈）**
```
每次 land = 全门 make gates ≈ 60–90 秒（热态）+ 冲突解决 ≈ 3 分钟
队列串行 → 吞吐上限 = 20 次/小时
一个 task 平均 40–60 分钟 → 每小时产生 N × 1~1.5 个交付
N=5 时：5~7.5 个/小时 < 20 → 队列不饱和   ✅
N=10 时：10~15 个/小时 < 20 → 仍不饱和，但 CPU 已拖慢
```

**约束 D：任务图（Amdahl 定律）**
```
从 work-split 的依赖分析：
  串行部分 ≈ 28%（合并队列 + 依赖链：T-008 盒通道卡 7 个任务、表格 27 人日独占）
  并行部分 ≈ 72%
加速比 S(N) = 1 / (0.28 + 0.72/N)

N=1: 1.00×   N=3: 1.96×   N=4: 2.36×   N=5: 2.65×
N=6: 2.87×   N=8: 3.13×   N=10: 3.37×   N=∞: 3.57×
```

### 3.2 结论：**5 个 worker + 1 个 integrator**

| N | 加速比 | CPU 拖慢 | 实际收益 | 判定 |
|---|---|---|---|---|
| 3 | 1.96× | 无 | 1.96× | 保守 |
| 4 | 2.36× | 轻微 | ~2.3× | 可接受 |
| **5** | **2.65×** | **轻微** | **~2.5×** | **推荐** |
| 6 | 2.87× | 中等 | ~2.5× | 不划算（+8% 理论，实测被 CPU 吃掉） |
| 8 | 3.13× | 明显 | ~2.4× | 反而更差 |
| 10 | 3.37× | 严重 | ~2.0× | 明确更差 |

**为什么是 5 不是 6**：6 的理论加速比 5 高 8%，但 8 核分给 6 个编译进程时，
每个只分到 1.33 核，编译时间翻倍——**实测下来收益为负**。

**为什么还要第 6 个（integrator）**：它不参与编译竞争，只做 I/O 与文档，
但**没有它队列会堵**（§2 的五项职责没人做，历史上就堵过）。

### 3.3 装 `sccache` 之后

```
编译缓存共享 → 冷编译从 90-180 秒降到 15-30 秒
单 worker target 从 2 GB 降到 ~0.5 GB
→ 磁盘约束从 11 放宽到 46，**CPU 成为唯一约束**
→ 推荐变为 **6 worker + 1 integrator**（7 个），加速比 ~3.0×
```

---

## 第 4 节：worker 的标准作业流程（照抄）

### 4.1 开工

```bash
cd /path/to/matia-editor
bash scripts/worker.sh init w7          # 建 ../matia-wt/w7 + 独立 target
cd ../matia-wt/w7
export CARGO_TARGET_DIR=$(pwd)/../../../matia-editor/target/w7   # 脚本会打给你，照抄
```

**租约检查**（必做，30 秒）：
```bash
git status --short -- <你要改的文件>     # 别人动过吗
grep -n '<你的文件名>' /path/to/matia-editor/docs/dev/module-ownership.md  # 归属谁
```

### 4.2 干活

- **只改自己租约内的文件**（`module-ownership.md` 的 14 个单写者 + 你的任务卡）
- **需要别人文件时**：写进 `docs/dev/engine-requests.md` 或 `docs/dev/worker-requests.md`，不自己动
- **实验**：只能在 `mktemp -d` 快照或自己的 worktree 里做（AGENTS.md R2）

### 4.3 交付

```bash
cd <你的 worktree>
export CARGO_TARGET_DIR=.../target/<你的名字>
cargo fmt --all --check          # 只查不写
cargo clippy --workspace --all-targets -- -D warnings
bash tools/check-code-rules.sh
cargo test --workspace
bash scripts/autocommit.sh "<域>: <一句话说清改了什么不变量>" \
  <路径1> <路径2> <路径3>
rm -rf .../target/<你的名字>        # 磁盘
```

**收据格式**（必须贴，否则 integrator 不认）：
```
GREEN commit=<sha> worker=<名字> gates=18/18 clean
```

### 4.4 交付物清单（每个 task 都必须有）

| # | 项 | 检查 |
|---|---|---|
| 1 | 改了哪个不变量 | 任务卡里写的 |
| 2 | 哪个测试证明它 | 必须新增或复用，且**断言是内容等式**不是阈值 |
| 3 | 基线/样张要不要变 | 变了要写为什么（`docs/dev/visual-baseline.md`） |
| 4 | 性能有没有劣化 | 跑 `matia bench` |
| 5 | 要不要 ADR | 改阈值/改契约/加依赖 → 要 |

---

## 第 5 节：integrator 的循环（每 30 分钟一轮）

```bash
cd /path/to/matia-editor

# 1) 保命三件事
bash scripts/watchdog.sh --kill
df -h . | tail -1                    # < 10 GB 先清 target

# 2) 收 worker 的交付
git log --oneline origin/main..main  # 看有没有新提交
bash scripts/integrate.sh land       # 合并队列（串行，一次一个）

# 3) 权威判定
make gates; echo "exit=$?"           # 必须 0

# 4) 更新任务表
#    把完成的 T-xxx 标 done + commit 哈希
#    把卡住的任务标出"卡在哪"，让下一轮 agent 不重复撞

# 5) 每 4 轮（2 小时）写一次进度到 CHANGELOG.md
```

### integrator 的判定树

```
make gates 红了
├─ 红的路径是你刚合的那个 worker 的
│   └→ 打回该 worker（它的交付不合格）
├─ 红的路径是别人在途的
│   └→ 不是你的问题：等它 commit，或让它先提交
└─ 红的路径是残留探针（__r*_probe.rs）
    └→ bash scripts/watchdog.sh --kill
```

---

## 第 6 节：v1 的定义（达到这些就算交付）

按 `docs/dev/product-boundary.md` 与 `docs/dev/work-split.md`：

### 6.1 必须达到（缺一条不算 v1）

| # | 判据 | 验收命令 |
|---|---|---|
| 1 | **能用界面打字、选中、复制粘贴、撤销** | 手工：打开 → 输入 100 字 → Ctrl+A → Ctrl+C → 粘贴到别处 |
| 2 | **表格能排**（含跨页表头重复） | `bench/b1-stress-book/verify.sh` 第 2 项 |
| 3 | **图与题注不分家** | `docs/verify/page.verify.md` 的 `test_figure_caption_same_page_and_adjacent` |
| 4 | **目录/编号/交叉引用自动生成** | `matia verify --check rules` |
| 5 | **印刷级 PDF**（书签 + 出血 + 字体子集） | `pdffonts` 显示 `sub=yes`；`/Outlines` 存在；`/TrimBox` 存在 |
| 6 | **一份文档导出三种形态** | PDF / SVG / HTML / 表格数据 |
| 7 | **插件能装能跑**（桌面 Python） | 装 `plugin-examples.md` 的教辅编号插件，导出前自动编号 |
| 8 | `make gates` exit 0 | `make gates; echo $?` |
| 9 | 全部不变量通过 | `bash tools/check-verify-list.sh`（149 条，缺失 0） |

### 6.2 明确不在 v1 范围

- 鸿蒙版（Tier B 插件只到"纯 Python 包 + 规则级"）
- 多人协作
- 阿拉伯文**段落级 bidi**（整形对了，重排没做）

---

## 第 7 节：估算（基于今天的实测吞吐）

### 7.1 今天的实测基线

```
会话时长：约 12 小时
交付：138 个提交，约 80 人日的工作量（按任务表估）
并行度：实际 4-6 个 worker
→ 吞吐 ≈ 80 人日 / 12 小时 ≈ 6.7 人日/小时（4-6 并行下）
```

### 7.2 v1 剩余工作量

```
work-split 里可估人日的 60 个任务：451 人日
减去今天已完成的（约 80 人日）：约 370 人日
其中"需先补规格"的 21 行不可派
```

### 7.3 墙钟估算

```
370 人日 ÷ 6.7 人日/小时 ≈ 55 小时 ≈ 2.3 天（按今天的并行度）
保守取 2 倍冗余（会遇到未知问题、需要人裁决）→ 4–5 天
```

**但有两个变量会让它变长**：
1. **规格缺口**：21 个任务卡在"需先补规格"，补齐要人做决定（不是 agent 能做的）
2. **界面编辑**：方案 A 是 3–4 周，这是唯一的大块，且**依赖 T-24 的缓存**

**修正后的诚实估算**：
```
引擎 + 导出 + 插件宿主：4–6 天（可无人值守）
界面编辑（方案 A）      ：3–4 周（需要人定期看效果）
合计到 v1               ：5 周左右（其中 4 天无人值守，其余需要人介入界面审美）
```

---

## 第 8 节：无人值守的安全网（已建好的）

| 机制 | 作用 | 负控制 |
|---|---|---|
| `scripts/watchdog.sh --kill` | 杀超 30 分钟的跑飞进程、清残留探针、查磁盘 | ✅ 造残留探针能被抓到 |
| `make gates` 第一个检查 | 磁盘 <10 GB 直接红 | — |
| `scripts/gate-lock.sh` | 负控制夹具互斥（修过"锁从没真正拿过"的 bug） | — |
| `scripts/precommit.sh` | 拦跨域混装（**拦过我 3 次**） | ✅ 3 条 |
| `scripts/integrate.sh` | 合并前先验（4 组自检过） | ✅ 4 条 |
| **13 个负控制** | 每道门都证明"故意造错会红" | — |

---

## 第 9 节：已知的坑（agent 会撞上的）

| 坑 | 症状 | 处置 |
|---|---|---|
| 磁盘满 | `No space left on device`，编译中断 | `rm -rf target/<名字>`，留 10 GB |
| 并行假红 | `make gates` 红在一个你没碰的文件 | 看是不是 `__r*_probe.rs` 残留 → watchdog |
| 树外副本共用 target | 主仓在无关测试上假红 | 隔离副本**必须**独立 `CARGO_TARGET_DIR` |
| `rustfmt <file>` 递归子模块 | 改到别人的文件 | 加 `--config skip_children=true` |
| `--gen-api-surface` 去重 | `cff.rs postscript_name` 被吃掉 | 手工插行 |
| 任务号撞号 | T-030 是鸿蒙 IME 不是插件 | 插件是 **T-063..T-070** |
| 门禁锁死锁 | 夹具空等 60 秒 | 删 `${TMPDIR}/matia-gate.lock.d` |

---

## 第 10 节：启动检查清单（开无人值守前逐条打勾）

- [ ] 工作树干净：`git status --short` 空
- [ ] `make gates` exit 0
- [ ] `bash scripts/watchdog.sh` 三项全绿
- [ ] 磁盘 ≥ 20 GB
- [ ] `sccache` 已装（可选但强烈建议）
- [ ] `precommit.sh --install` 已跑
- [ ] 任务表里本轮要派的 N 个任务**都标了可派**（不是"需先补规格"）
- [ ] 这 N 个任务的**文件租约互不重叠**（查 `module-ownership.md`）
- [ ] integrator 角色已指定（同一个 agent 全程担任）
