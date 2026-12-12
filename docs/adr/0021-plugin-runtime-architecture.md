# ADR-0021：插件运行时架构——让"运行时"变得不重要

- 状态：**已接受**（2026-12-12，老板要求"性能最优 + 可移植性最强 + 尽量支持 Python 库"）
- 取代：ADR-0019 的"先做 CPython、C# 第二阶段"的朴素方案
- 保留：ADR-0019 的权限模型、独立撤销栈、命令命名空间三条线

---

## 背景

ADR-0019 立项了插件引擎，定了"Python 优先、C# 第二阶段"。但落地时撞到一个硬事实：
**HarmonyOS 上没有可用的 Python 与 .NET 运行时**（无系统 Python、CPython 无上游 OpenHarmony
支持、PyPI 无 ohos 产物）。ADR-0019 写的"h1 声明式插件"是个可接受的退路，但退得太多——
它放弃了"用 Python 库"这个插件生态的核心价值。

老板的追加要求：**性能最优、可移植性最强、尽量支持 Python 库**，且不许用"鸿蒙不支持"打发。

## 选项

| 方案 | 性能 | 可移植性 | Python 库 | 否决理由 |
|---|---|---|---|---|
| **A** 全平台嵌入 CPython（pyo3） | 原生 | ❌ 鸿蒙编不了 | 全部 | 鸿蒙这条死的 |
| **B** CPython 交叉编译到 ohos | 原生 | ⚠️ 自己维护 fork | 需逐个编 .so | 上游无支持，维护成本以年计 |
| **C** RustPython（纯 Rust） | 慢 10–100× | ✅ 四端 | ❌ 无 C 扩展 | 慢且用不了 numpy |
| **D** 每平台不同运行时 + 语言中立 ABI | 取决于 ABI 粒度 | ✅ 四端 | 分档 | **采用** |
| **E** 远程插件宿主（云端执行） | 网络延迟 | ✅ 四端 | 全部 | 离线不可用，且文档要离开设备 |

**选 D 的关键**：实测 F3 证明"解释器速度不是瓶颈"，所以"为了性能必须原生"这个前提不成立；
一旦不成立，"每平台换运行时 + 把性能押在 ABI 粒度上"就同时满足了性能与可移植性。

## 1. 先说三个实测事实，方案由它们推出来

| # | 事实 | 来源 |
|---|---|---|
| **F1** | **numpy 在 PyPI 上没有任何 wasm32-wasi 构建**（2387 个 wheel，平台标签里 `wasm`/`wasi` 均为 0） | 本次实测，`pypi.org/pypi/numpy/json` |
| **F2** | `wasmi`（纯 Rust WASM 解释器）**交叉编译到 `aarch64-unknown-linux-ohos` 通过**（52.85s） | 本次实测 |
| **F3** | b1 全书 2363 节点 / 301KB，Python 侧**全量解析 1.92 ms**；而导出一次 3 页 PDF 是 250–260 ms | K2 实测 |
| **F4** | **`wasmtime` 无法交叉到 ohos**：它的 build script 要编 `src/runtime/vm/helpers.c`，同样死在缺 C 交叉编译器上（与 `harfbuzz_rs` 同一类问题）。**`wasmi` 是纯 Rust，能过** | 本次实测 |

**F1 决定了**：「鸿蒙上能用 numpy」今年做不到——不是工程问题，是生态问题。
**F2 决定了**：WASM 是鸿蒙上唯一可行的语言运行时载体。
**F3 决定了**：**解释器的速度根本不是瓶颈**（1.92ms vs 250ms），所以"为了性能选原生"这个理由不成立。
**F4 决定了**：鸿蒙上的 WASM 运行时**只能是 `wasmi`**（纯 Rust 解释器），
`wasmtime` 的 AOT 快路径被排除——除非装上 OHOS NDK 再试。
但因为 F3，这个性能损失不重要：瓶颈在 IPC 粒度与导出，不在解释器。

## 2. 核心设计：三层解耦，让运行时成为可替换件

```
┌──────────────────────────────────────────────────────┐
│ 插件（业务逻辑）                                       │
│   Python / TOML 声明式 / 未来其他语言                  │
└──────────────────┬───────────────────────────────────┘
                   │  语言中立 ABI（IPC：长度前缀 + CBOR）
┌──────────────────▼───────────────────────────────────┐
│ 宿主能力层（Rust，原生速度）    ← 重活都在这里          │
│  · 文档快照/批量命令   · 排序/过滤/分组/正则            │
│  · 数组与统计（matia.compute）  · Excel/CSV/JSON 读写   │
│  · 编号/交叉引用解析   · 排版                 │
└──────────────────┬───────────────────────────────────┘
                   │  可替换运行时
┌──────────────────▼───────────────────────────────────┐
│ Tier A 桌面：CPython 常驻 worker 进程（全 PyPI）        │
│ Tier B 鸿蒙：CPython-wasm in wasmi/wasmtime AOT        │
│ Tier C 全平台：TOML 规则 + Rust 解释器（无 CPython）    │
└──────────────────────────────────────────────────────┘
```

### 2.1 为什么"性能最优"的答案是**批处理**，不是选快解释器

实测 F3：Python 解析 301KB 文档只要 **1.92 ms**。但若每个节点访问都是一次 RPC：

```
逐节点 RPC：2363 节点 × ~50 µs = 118 ms      ← 慢 60 倍
快照+批量：  1 次快照（1.92ms）+ 1 次命令批 = ~3 ms
```

**所以性能来自 ABI 粒度，不来自解释器。** 一旦把 ABI 设计成"快照 + 批量命令"，
「Python 比 Rust 慢 50 倍」这个事实就变得无关——因为 Python 只处理业务逻辑，
数据处理、排版、导出全在宿主的 Rust 侧。

**这也是唯一能让"同一份插件在桌面上原生跑、在鸿蒙上 WASM 跑"性能可接受的前提**：
WASM 比原生慢 3–10 倍，但 3ms × 5 = 15ms，用户感知不到。

### 2.2 为什么"可移植性最强"的答案是 WASM，而不是 CPython 交叉编译

| 方案 | Win | macOS | Linux | **HarmonyOS** | 结论 |
|---|---|---|---|---|---|
| 嵌入 CPython（pyo3） | ✅ | ✅ | ✅ | ❌ 无官方支持 | 桌面专用 |
| CPython 交叉编译到 ohos | — | — | — | ⚠️ 无上游支持，自己维护 | 不划算 |
| **CPython-wasm in wasmi** | ✅ | ✅ | ✅ | ✅ **已验** | **可移植性最强** |
| RustPython | ✅ | ✅ | ✅ | ✅ | 但无 C 扩展、慢 10–100× |
| WASM + wasmtime AOT | ✅ | ✅ | ✅ | ⏳ 待验（cranelift 体积大） | 性能更好 |

WASM 是**唯一一份代码四处都能跑**的载体。这是"可移植性最强"的字面答案。

### 2.3 关于 Python 库：三档承诺，不夸大

| 库类别 | Tier A 桌面 | Tier B 鸿蒙 | 说明 |
|---|---|---|---|
| **纯 Python 包**（`json`/`re`/`datetime`/`openpyxl` 的纯 py 部分） | ✅ | ✅ | 同理 |
| **有 wasm 构建的 C 扩展** | ✅ | ❌ **N1 已验：没有** | PyPI 上 `wasm32-wasip1` 的 numpy/pandas 一个都没有；Pyodide 的是 emscripten ABI |
| **numpy / pandas / lxml** | ✅ | ❌ **生态没有 wasm 构建** | F1 实测 |

**对"必须有 numpy"的插件，替代方案不是"等生态"，而是宿主提供等价能力**：

```python
# 插件写这个
totals = matia.compute.sum_by(group_keys, value_column)

# 而不是这个
import numpy as np
totals = {k: np.array(v).sum() for k, v in groups.items()}
```

`matia.compute` 是宿主侧的 Rust 实现（ndarray 生态），覆盖插件真实需要的
**数组运算、分组统计、排序、去重、矩阵基本运算**——这些占教辅/论文/文书插件
对 numpy 依赖的绝大多数。**它比 numpy 快**（无 Python→C 的 marshalling），
且**四端一致**。

## 3. 插件 manifest（三档统一）

```toml
[plugin]
id = "com.example.jiaofu"
api_version = "1"

[runtime]
kind = "python"            # python | declarative
min_python = "3.11"

[capabilities]             # 装之前就检查，不支持则拒绝安装
needs = ["matia.compute", "matia.fs.read"]   # 宿主能力（四端一致）
python_packages = ["openpyxl"]                # 需要 pip 的（仅桌面）
native = []                                   # numpy 之类，仅桌面

[platforms]                # 插件作者声明支持面
desktop = "full"
harmony  = "reduced"       # 用 matia.compute 代替 numpy 的版本
```

**安装器的判定顺序**（产品体验的关键，按 D-05 的"易用优先"）：
1. 插件要的平台在这一端支持吗？→ 不支持**先拒绝并说明**
2. 要的宿主能力（`matia.compute` 等）这一端有吗？→ 没有则拒绝
3. 要的 `python_packages` 能装吗？→ 鸿蒙上不能 → 若作者提供了 `harmony = "reduced"` 变体，**自动选它**并告知差异
4. 全过才装

## 4. 后果

**解锁**：
- 四端同一套插件（桌面全能力、鸿蒙降级能力），用户**不改代码**
- 插件性能不受运行时影响（批处理 ABI 把解释器速度变成非瓶颈）
- 宿主能力下沉后，插件代码量显著变小（重活不用写）

**代价**：
- `matia.compute` 要实现一遍（约 8 人日），这是"鸿蒙上没有 numpy"的真实补偿
- 两套运行时要各自维护测试矩阵（Tier A 与 Tier B 行为差异必须有对拍测试）
- WASM 里跑 Python 的体积**已测**：RustPython 的 `rustpython.wasm` = **35.5 MiB**；CPython 的 wasm 产物**没能产出**（见 §6）

**不做**：
- 不为 numpy 自己编译 wasm 版（工作量以月计，且要跟 numpy 上游版本）
- 不做 C# 优先（.NET 的 ohos 支持同样不存在；WASM 路线下 Python 与 C# 等价，
  先做 Python 生态更大的那个）

## 5. 推翻条件

1. ~~若 CPython 的 wasm32-wasi 产物**体积 > 40 MB**（含标准库），则 Tier B 改用 **RustPython**~~
   → **已触发（2026-12-12，N1）**：CPython 的 wasm 产物**根本没产出**（不是体积问题），
   Tier B 定为 **RustPython**，产物 35.5 MiB（`docs/dev/plugin-harmony-plan.md` HP-E6）
2. 若 `wasmi` 在真实插件上的启动时间 **> 500ms**（每次导出重开），则改为**常驻 WASM 实例**
   （预热一次，后续复用）
3. 若 N1 验出**有可用的 numpy wasm 构建**，则 Tier B 的承诺从"纯 Python"升到"含 numpy"
4. 若装上 OHOS NDK 后 `wasmtime` 能交叉过去，则 Tier B 可换 AOT 快路径
   （预期提速 5–10×，但按 F3 判断用户感知不到，属优化不属必需）

## 6. N1 实测回填（2026-12-12，完整证据见 `docs/dev/plugin-harmony-plan.md` §12）

本 ADR 第 2.3 节与第 5 节把若干项记为"待 N1 验"。以下是回填结果，**每条都有命令与原始输出**：

| 本 ADR 的待验项 | N1 实测结论 | 是否触发推翻条件 |
|---|---|---|
| Tier B 的解释器到底用谁（CPython-wasm / RustPython） | **RustPython**：tag `2025-11-10-main-55`（MSRV 1.89，本仓 1.92 可用）编 `wasm32-wasip1`，**37,242,029 B = 35.5 MiB**，`print(1+1)`→`2`，能跑多行脚本、能从 `.whl` import 纯 Python 包 | **推翻条件 1 已触发** → 定 RustPython |
| CPython 的 wasm32-wasi 产物体积 | **没有产物可测**：`python-build-standalone` 991 个产物里 **wasi = 0**；从源码编时 `configure` ✅、核心对象 ✅，但链接卡在 zig-wasi-libc 的符号缺口（本机无 wasi-sdk） | 同上 |
| 有没有可用的 numpy wasm 构建 | **没有**：`pip download --platform wasm32-wasip1 numpy` → `from versions: none`；numpy 2.5.5 的 66 个 wheel 平台标签里无 wasm；Pyodide 的 numpy 是 `pyodide_2025_0_wasm32`（emscripten ABI，wasmtime/wasmi 都加载不了） | **推翻条件 3 不成立** → 承诺保持"纯 Python" |
| `wasmi` 的启动/编译时间是否 > 500 ms | **不超**：wasmi 编译 35.5 MiB 模块 **62 ms**（解释器不做 JIT）；`instantiate` 4 ms；`_start` 25 ms | 推翻条件 2 不成立 |
| `wasmtime` 是否真的过不去 ohos | **确认过不去，而且比预想更彻底**：默认特性死在 `zstd-sys`（`string.h: not found`）；`--no-default-features --features runtime,pulley,std` 死在 **wasmtime 自带的 `src/runtime/vm/helpers.c`**（`setjmp.h: not found`） | — |
| 有没有比 wasmi 更快的 ohos 选项 | **有候选：`wasmer 6.1 + cranelift`**，`cargo check --target aarch64-unknown-linux-ohos` **36.25 s 通过**（cranelift 纯 Rust）。但 JIT 需要运行期可执行内存（W^X），**鸿蒙真机是否允许未验证**（T-40） | 新增推翻条件 R7（见下） |

**由 N1 实测推出、本 ADR 必须补的三条**：

1. **Tier B 的解释器性能分层必须写进预算**：RustPython + wasmtime 比桌面 CPython 慢 3–8×（CPU/正则），
   **纯 Python 的 `json` 慢 400×**（2000 节点 2.6 s）；wasmi 再慢 ~15×。所以：
   - 本 ADR §2.1 的"解释器速度不是瓶颈"**只在"数据留在 Rust 侧"成立**；
   - 一旦插件把**整篇文档序列化成 json** 在 Python 里处理，这条前提立刻失效 → 规格要禁止这种用法。
2. **沙箱是可硬停的**：wasm 的 fuel 预算能在**指令级**停住 `while True: pass` 的插件
   （`wasm trap: all fuel consumed by WebAssembly`），不需要信号、不需要杀进程。
   这条比"worker 进程 + 超时 kill"更细，Tier B 应当用它做第一道预算闸。
3. **wasmi 是 v1 唯一依赖**（3.58 MB 宿主侧可执行文件量级）；wasmer+cranelift 作为可选提速后端，
   在 T-40 拿到真机结论前**不得**进入性能承诺。

**新增推翻条件**：

7. 若鸿蒙真机**允许** wasmer+cranelift 的 JIT（W^X 放行），则 Tier B 的鸿蒙预算从 2000 ms 收紧到 200 ms
   （wasmi 的 15× 惩罚消失），T-39 的验收门同步收紧；若不允许，则**永久钉 wasmi**，并把
   "鸿蒙上只做小数据 + 文本规则"写进产品文档。

---

## 7. N1 实测后的修正（**本节推翻了我自己在 §2.1 的 F3 推论**）

> **诚实记录**：本 ADR 第 2.1 节把"性能押在批处理 ABI 上"的论证用的是 **F3（CPython 解析 301KB 要 1.92ms）**。
> 但 **F3 只在桌面成立**——鸿蒙上没有 CPython，只有 RustPython-on-wasm。N1 实测：

| 负载 | 桌面 CPython | RustPython+wasmtime | RustPython+wasmi | wasmi/CPython |
|---|---|---|---|---|
| `print(1+1)` | ✅ | ✅ | ✅ | — |
| `re.sub` 400 行 | 0.41 ms | 11.6–13.7 ms | 74.0 ms | **181×** |
| Python 循环 30 万 | 20.0 ms | 61–67 ms | 1027 ms | 51× |
| **json 2000 节点往返** | 6.4 ms | 2618–3477 ms | **23139 ms** | **3621×** |
| 整段脚本总计 | ~26 ms | 2.9–10.8 s | **73.4 s** | 2823× |

**所以 F3 的推论必须收窄**：批处理 ABI 解决的是"IPC 粒度"，它救不了"解释器本身慢 3600 倍"。

### 7.1 由此产生的三条硬约束

1. **Tier B（鸿蒙）禁止做数据加工**：整篇文档的 JSON 序列化/反序列化不许进 Tier B
   （实测 2000 节点 2.6s → 23s）。插件的职责必须是"**给选择器和规则，让宿主干活**"，
   不是"拿到全部数据自己算"。
2. **Tier B 的钩子预算必须显式**：桌面 wasmtime 200 ms、鸿蒙 wasmi 2000 ms；
   超预算即中止并提示"这个插件在移动端太慢，请用桌面版"。
3. **数据密集的插件上 Tier C（声明式）或 Tier A（桌面）**，不要试图在鸿蒙上用 Python 硬扛。

### 7.2 四个推翻条件的裁决（N1 实测）

| 原推翻条件 | 裁决 | 依据 |
|---|---|---|
| 1. CPython wasm > 40MB → 改 RustPython | **触发** | 官方 CPython 的 `python.wasm` 根本没产出（缺真 wasi-sdk）；RustPython 35.5 MiB 是唯一可行产物 |
| 2. wasmi 启动 > 500ms → 改常驻实例 | **不成立** | wasmi 加载 35.5 MiB 模块只要 **62 ms** |
| 3. 若有 numpy wasm 构建 → 升级承诺 | **不成立（机制性）** | `pip download --platform wasm32-wasip1 numpy` → `from versions: none`；numpy 2.5.5 的 66 个 wheel 无 wasm 标签；Pyodide 的 numpy 是 **emscripten ABI**（要 JS glue），wasmi/wasmtime 加载不了；wasip1 无 `dlopen`，唯一出路是把 numpy 静态链进解释器 = 自建发行版 |
| **4. wasmtime 能交叉 → 换 AOT** | **不成立（新发现）** | **wasmtime 已不是纯 Rust**：它自带 `src/runtime/vm/helpers.c`，`setjmp.h: not found`。与 `harfbuzz_rs` 撞同一堵墙。**`wasmi` 交叉只要 6.94s / 3.58 MB** |

**新增候选**：`wasmer 6.1 + cranelift` 能交叉（36.25s），理论提速 5–10×，
但 **JIT 需运行期 W^X，移动端通常禁用**——记为待真机验证（T-40）。

### 7.3 一个意外的收获：wasmtime 的 fuel 机制

N1 实测：`Store::set_fuel(5_000_000)` 能让 `while True: pass` 的插件直接
`wasm trap: all fuel consumed` —— **指令级预算，不需要信号或杀进程**。
这是"插件卡死"问题的干净解法，Tier B 应当默认启用（按钩子预算折算 fuel 配额）。
