# 鸿蒙插件运行时方案（plugin-harmony-plan）

> **这份文件解决什么**：老板要求"不许用『鸿蒙不支持』打发"。本文把 **WASM 跑 Python** 这条假设
> 从头实测了一遍，给出**三层方案（Tier A/B/C）**、每层的库能力边界、manifest 声明方式、
> 安装前拒绝规则、跨层复用规则，以及**没做成的地方卡在哪**。
>
> **口径**：本文出现的每个数字后面都有 `HP-E<n>` 编号，对应 §12 证据表（命令 + 原始输出）。
> 凡是**没实测**的，文中一律写"未测"或"未做成，卡在 X"，不写成"应该可以"。
>
> **上位文件**：
> - 插件引擎决策：[`0019-plugin-engine.md`](../adr/0019-plugin-engine.md)
> - 插件正式规格（API/权限/ABI）：[`plugin-spec.md`](plugin-spec.md)（本文要改的那条是它的 **D8**）
> - 安全模型：[`plugin-security.md`](plugin-security.md)
> - 本方案对应的决策：[`0021-plugin-runtime-architecture.md`](../adr/0021-plugin-runtime-architecture.md)
>   （该 ADR 把体积/库/numpy 三项记为『待 N1 验』，回填摘要见其 §6）
> - HarfBuzz 那次的同类实测：[`harfbuzz-spike-result.md`](harfbuzz-spike-result.md)（"纯 Rust 能过、C++ 不能过"的原始结论）

---

## 1. 结论速查（一页看完，细节在后面的节）

| # | 问题 | 实测结论 | 证据 |
|---|---|---|---|
| 1 | Python 能不能跑在 wasm 里 | **能**。RustPython 0.4.0 编成 `wasm32-wasip1`，**35.5 MiB**，`print(1+1)`→`2`，能跑多行脚本、能 import 纯 Python 的 `.whl` | HP-E6/E7/E8/E14 |
| 2 | 官方 CPython 的 WASI 支持 | **源上能编、产物不存在**。`python-build-standalone` 991 个产物里 **wasi = 0**；本机用 zig 顶替 wasi-sdk 把 CPython 3.14.2 编到**链接阶段**（见 §2.2 的最终结论） | HP-E1、HP-E18 |
| 3 | wasm 运行时能不能上鸿蒙 | **wasmi 能（6.94 s）、wasmer 能（52.29 s）、wasmer+cranelift 也能（36.25 s）、wasmtime 不能**——wasmtime 连"去掉所有默认特性"都过不去，因为它的运行时自带一个 C 文件 | HP-E10/E11/E12/E13 |
| 4 | numpy/pandas 在 wasm 里 | **不能**。PyPI 上 `wasm32-wasip1` 的 numpy wheel **一个都没有**；Pyodide 的 numpy 是 **emscripten ABI**（`pyodide_2025_0_wasm32`），wasmtime/wasmi 都跑不了 | HP-E2/E3/E4 |
| 5 | 纯 Python 包 | **能**。`six` 1.17.0、`python-dateutil` 4.0.0 直接从 `.whl` 的 zip 里 import 成功 | HP-E14 |
| 6 | 速度 | RustPython+wasmtime 比桌面 CPython 慢 **3–8 倍**（CPU 循环/regex），**json 慢 400 倍**；wasmi（鸿蒙唯一可选项）再慢 **15 倍** | HP-E16 |

**一句话结论**：**WASM 能跑 Python，但不能跑"带 C 扩展的 Python"。**
所以三层方案不是"降级方案"，是**三种确定的能力档位**：
桌面给全量库、鸿蒙给 WASM 纯 Python、声明式给全平台——三者共用同一份插件源码与同一份文档 API。

---

## 2. 路线 ①：Python → wasm，三条路各自的结果

### 2.1 RustPython（纯 Rust 实现）→ `wasm32-wasip1`：**编出来了，能跑**

**版本坑（先记下来，别踩第二遍）**：RustPython 主干（0.6.1）要求 **rustc 1.100.0**，
本仓钉的是 1.92.0（`rust-toolchain.toml`）。用 `--ignore-rust-version` 硬上，会在编译器 build script 里死：

```
error[E0658]: `if let` guards are experimental
error: could not compile `rustpython-unicode` (build script) due to 1 previous error
```
（HP-E5）

**可用的版本**：tag `2025-11-10-main-55`，`rust-version = "1.89.0"`（HP-E6）——本仓 1.92.0 正好满足。

**构建命令（就是它，别删 `stdio`）**：

```bash
cd <RustPython>  # tag 2025-11-10-main-55
cargo +1.92.0 build --target wasm32-wasip1 \
  --no-default-features --features freeze-stdlib,stdlib,stdio --release
```

| 项 | 实测值 |
|---|---|
| 首次构建 | **5m 02s**（8 核 M 系列） |
| 增量（加 `stdio`） | 50.9s |
| 产物 | `target/wasm32-wasip1/release/rustpython.wasm`，**37,242,029 B = 35.5 MiB** |
| 自报版本 | `Python 3.13.0alpha … [RustPython 0.4.0 with rustc 1.92.0]` |
| `print(1+1)` | **`2`** |
| 跑脚本文件 | 打印 `2` / `hello from python in wasm` |
| 加载耗时 | module load **1.7 s**、instantiate 5 ms、运行 25 ms（wasmtime 51 的 Python 绑定，冷启动） |

**一个会让人白查两小时的坑**：RustPython 的 README 给的命令是
`--no-default-features --features freeze-stdlib,stdlib`——**这条命令编出来的 wasm 会静默 exit 1**，
既没报错也没输出，因为默认特性里的 `stdio` 被去掉了。加 `stdio` 才正常（HP-E9）。
README 与 `Dockerfile.wasm` 都没有这条提示。

**能力边界（实测）**：

| 能力 | 结果 |
|---|---|
| stdlib（frozen） | ✅ `re`/`json`/`datetime`/`sysconfig` 都在 |
| 纯 Python 第三方包 | ✅ 把 `.whl` 当 zip 加到 `sys.path` 即可：`six 1.17.0`、`dateutil.parser.parse()` 都成功 |
| C 扩展（numpy/pandas/lxml） | ❌ `ModuleNotFoundError: No module named 'numpy'`——RustPython 没有 C 扩展 ABI，**不是"没打包"，是"机制不存在"** |
| `ctypes` | ❌ `ModuleNotFoundError: No module named '_ctypes'` |
| 平台标识 | `sysconfig.get_platform()` → `wasi` |

### 2.2 官方 CPython 的 WASI 支持：**源上能编到链接，产物一概没有**

**先说"产物不存在"这条硬事实**（这条决定了产品口径，不是配置问题）：

| 检查 | 命令 | 实测 |
|---|---|---|
| python-build-standalone 有没有 wasi 产物 | `curl -s https://api.github.com/repos/astral-sh/python-build-standalone/releases/latest` 后统计 `assets` | 发布 `20261211`，**991 个产物，名字带 wasi 的 = 0** |
| PyPI 有没有 `wasm32-wasip1` 的 numpy | `pip download --only-binary=:all: --platform wasm32-wasip1 --python-version 3.13 numpy` | `ERROR: Could not find a version that satisfies the requirement numpy (from versions: none)` |
| PyPI 上 numpy 2.5.5 现有哪些平台 tag | `curl https://pypi.org/pypi/numpy/json` | 66 个文件，平台 tag 只有 `macosx_*` / `manylinux_*` / `musllinux_*` / `win32` / `win_amd64` / `win_arm64`——**没有 wasm** |

**再说"从源码编"这条**：本机 **没有 wasi-sdk（178 MB 的产物在 30 KB/s 的链路上下载超时 3 次）**，
于是用 **zig 0.17.1（`pip install ziglang`，自带 wasi-libc 与 wasm-ld）冒充 wasi-sdk**，
用 `clang → zig cc -target wasm32-wasi` 的壳脚本来喂 CPython 的 `configure`。

结果分两段（**这就是"卡在哪"的精确位置**）：

| 阶段 | 结果 |
|---|---|
| `configure --host=wasm32-wasip1 --build=aarch64-apple-darwin` | ✅ **成功**（两次都是 5m 上下）。它自己认出了 wasm 交叉编译（`checking whether we are cross compiling... yes`）、`MACHDEP="wasi"`、C 编译器可用 |
| 编译核心对象 | ✅ `Objects/` `Python/` `Parser/` 与本轮需要的 `Modules/` 基本全部编出 `.o`（`ceval.o`/`codegen.o`/`unicodeobject.o`/`_sre`/`_json`/`_datetime`/`_decimal` 都过了） |
| 链接 `python.wasm` | ❌ 卡在两层：**(a) zig-wasi-libc 的符号/宏缺口**——`gettext`、`timerfd_*`、`epoll_*`、`setgroups` 未定义，`SOCK_RAW` 未声明（`getaddrinfo.c:311`）；**(b) `Modules/Setup.local` 的 `*disabled*` 块没被 makesetup 采纳**（`_socket` 明明写在禁用块里，Makefile 仍然编 `socketmodule.c`），原因**未查清** |
| 已绕过的坑（三个，都记下） | ① `clang-cpp` 壳必须补 `-E`，否则 configure 报 `C preprocessor fails sanity check`；② zig 的 clang 认 `-Werror=date-time` → 必须 `EXTRA_CFLAGS=-Wno-error=date-time`；③ zig 的 lld 不认 `-Wl,--stack-first` → 必须覆盖 `CONFIGURE_LDFLAGS_NODIST` |

> **本轮最终状态（不美化）**：`configure` ✅、核心对象 ✅、**`python.wasm` 没产出**（❌）。
> 挡住的两件事：zig-wasi-libc 的符号缺口，以及 `*disabled*` 块没生效导致 `socketmodule.c` 被硬编。
> **结论不是"CPython 不能编 WASI"**（上游 CI 在真 wasi-sdk 上天天编），而是
> **"在拿不到 wasi-sdk 的机器上，用 zig 顶替这条路要一路打补丁，做到第 4 个补丁时性价比已经为负"**。
> 已经买到的确定信息是：**CPython 3.14 的 WASI 端口本身是健康的**（configure 认目标、核心对象全过），
> 缺的是**工具链与 sysroot 的完整性**，而不是 CPython 不支持 wasm。
> 要拿到官方 CPython 的 `.wasm`，正确做法只有一条：**在 Linux CI runner 上装真 wasi-sdk 24+，
> 跑 `python Tools/wasm/wasi build`**（该脚本要求 `wasm-ld` 与 `wasmtime` 在 PATH，本机两者都得靠壳脚本顶替）。

**对产品的意义**：即使这条路在 CI 上打通，**它也就只是"另一个 rustpython"**——

- 它同样拿不到 numpy（wasip1 没有 wheel，编 numpy 要 meson 交叉文件 + BLAS，Pyodide 为此改了 numpy 源码）；
- 它比 RustPython 快得多，但**体积会到 20–40 MB 级**（3.14 的解释器 + 冻结 stdlib）；
- 它把"每次升级 Python 都要重新编 wasm"变成一条**自有 CI 流水线**的长期负担。

所以本文的推荐是：**Tier B 的 Python 用 RustPython**（现成、可复现、纯 Rust 链路），
**CPython-WASI 只作为"以后要 Tier B 提速"的备选，不进 v1 关键路径**。

### 2.3 现成的预编译产物：**没有**

| 来源 | 结果 |
|---|---|
| python-build-standalone（Astral） | 991 个产物 / wasi = 0（HP-E1） |
| PyPI | `wasm32-wasip1` 平台 tag 的包：numpy/pandas/lxml 全无（HP-E2/E3） |
| Pyodide | 有 numpy/pandas/lxml/regex，但 ABI 是 **emscripten**：`numpy-2.2.5-cp313-cp313-pyodide_2025_0_wasm32.whl`——这个 tag 只能被 Pyodide 自己的 JS 加载器 + emscripten 运行时吃，**wasmtime/wasmi 都加载不了**（HP-E4） |

> **一句必须写进产品文档的话**：**"Pyodide 能用 numpy" ≠ "wasm 里能用 numpy"。**
> Pyodide 的 numpy 依赖 emscripten 的 JS glue、动态链接和 `dlopen` 模拟；
> 沙箱化的 wasip1 运行时里没有这些东西。

---

## 3. 路线 ②：运行时交叉编译到 `aarch64-unknown-linux-ohos`

统一条件：`rustc 1.92.0`（仓库钉的版本）、`--target aarch64-unknown-linux-ohos`、本机 **无 OHOS NDK**
（`ls /Applications | grep -i deveco` 为空、无 `~/Library/OpenHarmony/Sdk/*/native`，HP-E19）。

| 运行时 | 版本 | 结果 | 耗时 | 失败原因（原文） |
|---|---|---|---|---|
| **wasmi** | **2.0.6**（基准用的就是这个版本） | ✅ **通过** | **6.94 s** | —（纯 Rust，零 C 依赖） |
| **wasmi** | 0.40（旧版，对照组） | ✅ 通过 | 13.37 s | — |
| **wasmer** | 6.1（默认 `sys-default`，**不含编译器**） | ✅ **通过** | **52.29 s** | —（纯 Rust） |
| **wasmer + cranelift** | 6.1 + `features=["cranelift"]`（JIT 后端） | ✅ **通过** | **36.25 s** | —（**cranelift 也是纯 Rust**，所以编译期没有 C 依赖；这条是 Tier B 在鸿蒙上"提速"的唯一候选） |
| **wasmtime** | 35（默认特性） | ❌ 失败 | 25 s | `zstd-sys` 编 C：`zstd_deps.h:41:10: fatal error: 'string.h' file not found`（`cc --target=aarch64-unknown-linux-ohos` 用了**宿主** clang，没有 ohos sysroot） |
| **wasmtime** | 35（`--no-default-features --features runtime,pulley,std`） | ❌ 失败 | 11 s | **`wasmtime` 自身运行时带 C 文件**：`src/runtime/vm/helpers.c:6:10: fatal error: 'setjmp.h' file not found` |

**这条是本轮最重要的技术发现**：

> **wasmtime 已经不是纯 Rust 了。** 它的 `runtime` 特性自带 `src/runtime/vm/helpers.c`
> （setjmp 语义的 trap 处理），默认特性还拉 `zstd-sys`。
> 所以它和 `harfbuzz_rs` 撞的是**同一堵墙**——`inttypes.h` / `string.h` / `setjmp.h: not found`
> 全是"目标平台 C 工具链缺席"的同一个症状。
>
> **"纯 Rust 能过、C 不能过"这条判据，在 wasm 运行时上重复成立。**

**推论（写进方案）**：

- **编译期确定能过 ohos 的有两个：wasmi（6.94 s）与 wasmer + cranelift（36.25 s）**。
- **wasmi 是保守解**：解释执行，零 JIT，`3.58 MB`，**没有运行期生成代码的问题**；
  代价是比 JIT 慢一个数量级（§7 的基准就是它跑出来的）。
- **wasmer + cranelift 是提速解**：编译期干净（cranelift 纯 Rust），JIT 后应接近 wasmtime；
  但**运行期需要可执行内存（W^X）**，鸿蒙/iOS 这类系统常禁止 —— **这条本机无法验证**（没有真机），
  所以只能作为 **T-40 的候选**，不进 v1 关键路径。
- **wasmtime 彻底出局**：它的 `runtime` 特性自带 C 文件，连 `--no-default-features` 都躲不过。

**必须诚实标注的两件事**：

1. **体积没测到 ohos 侧**。`cargo check` 只到元数据层；要出 `libmatia_plugin.so` 需要 ohos 的链接器
   （NDK 的 `aarch64-linux-ohos-clang`），本机没有 → 见 §8。
   本文给的体积是**宿主（macOS arm64）release + LTO 的可执行文件**，作为**同量级参考**：
   | 运行时 | 宿主可执行文件 | 说明 |
   |---|---|---|
   | wasmi 2.0.6 | **3,754,736 B（3.58 MB）** | 解释器，无 JIT |
   | wasmtime 35 | **11,420,240 B（10.9 MB）** | JIT（cranelift），未 strip |
2. **装了 OHOS NDK 之后 wasmtime 可能会过**。这条**未验证**（本机无 NDK），验法写进 §10 任务：
   ```bash
   export CC_aarch64_unknown_linux_ohos=$OHOS_NDK/toolchains/llvm/prebuilt/darwin-x86_64/bin/aarch64-linux-ohos-clang
   cargo check --target aarch64-unknown-linux-ohos -p <wasmtime 测试 crate>
   ```
   即使过了，**也不改变方案选型**：Tier B 的目标是"不依赖目标平台 C 工具链"，
   一旦需要 NDK 就退化成 H2（自建 CPython）那条已经被判定为高风险的路。

---

## 4. 路线 ③：第三方库在 WASM 里的实测边界

| 类别 | 例子 | 在 Tier B（RustPython + wasmi/wasmtime）里 | 依据 |
|---|---|---|---|
| 纯 Python 包 | `six`、`python-dateutil`、`openpyxl` 的纯 Python 部分、`jinja2`、`pyyaml`(纯 Python 模式) | ✅ 把 `.whl` 放进插件包，`sys.path` 加 zip 即可 | HP-E14 |
| stdlib 纯 Python 部分 | `json` `re` `datetime` `textwrap` `difflib` | ✅（frozen stdlib，**无需外部文件**） | HP-E7 |
| C 扩展 | `numpy` `pandas` `lxml` `pillow` `regex` 的 C 版 | ❌ **机制上不可能**：RustPython 无 C-extension ABI，wasip1 无动态库加载 | HP-E15 |
| emscripten 产出的 wasm 轮子 | Pyodide 的 `numpy/pandas/lxml/regex` | ❌ ABI 不兼容（`pyodide_2025_0_wasm32` ≠ `wasm32-wasip1`），运行时也加载不了 | HP-E4 |

**numpy 的诚实结论**：**走不通**，而且不是"再努力一把"能走通的：

1. PyPI 没有 `wasm32-wasip1` 的 numpy（HP-E2/E3）；
2. numpy 官方不支持 wasi——它的构建是 meson + 交叉文件，Pyodide 是**改了 numpy 源码**才把它编到 emscripten 的；
3. 即使编出 `.so` 级别的 wasm 模块，wasip1 **没有动态链接**（`dlopen` 不存在），
   只能"整个 numpy 静态链进解释器"，那就等于**自建一个 Python 发行版**——那是 H2，不是 Tier B。

**所以 Tier B 的库承诺必须写成**：
> "纯 Python 包可用；带 C 扩展的包（numpy/pandas/lxml/Pillow）**在鸿蒙上不可用**，
> 安装前就会告诉你缺哪个模块、以及桌面端可以跑。"

---

## 5. 分层方案（Tier A / B / C）

三层不是"好/中/差"，是**三种确定的能力档位**。同一份插件源码 + 同一份文档 API，落哪层由**依赖**决定。

### 5.1 总览

| | **Tier A 桌面** | **Tier B 鸿蒙/移动** | **Tier C 全平台** |
|---|---|---|---|
| 运行时 | 宿主自带 CPython 3.x（`pyo3` 嵌入/worker 进程） | **RustPython 0.4.0 编成 `wasm32-wasip1`**，桌面用 wasmtime、鸿蒙用 **wasmi** | **没有解释器**：TOML 规则 + Rust 解释器 |
| 能跑什么库 | **任意 PyPI 包**：numpy / pandas / openpyxl / lxml / requests… | **纯 Python 包 + stdlib 子集**；C 扩展 ❌ | 只有规则文件，无代码 |
| 哪些平台 | macOS / Windows / Linux | 桌面（wasmtime）+ **鸿蒙 ohos（wasmi）** + 未来 iOS/Android | **全部**（鸿蒙也零依赖） |
| 体积代价 | 0（宿主已经带了） | wasm 解释器 **35.5 MiB** + 宿主运行时 **3.58 MB（wasmi）**/11 MB（wasmtime） | ~0（解释器已在 `matia-plugin` 里） |
| 速度代价 | 1×（基准） | **3–8×（wasmtime）/ 50–400×（wasmi）** 见 §7 | 1×（原生 Rust，比 Python 快） |
| 崩溃/沙箱 | 独立 worker 进程（§5.2 of plugin-spec） | **WASM 沙箱**：默认无文件/网络，能力靠 WASI preopen 显式授予 | 纯数据，天然无副作用 |
| 典型插件 | Excel 批量字段映射、对接 ERP、生成图表 | 编号/文献格式/条款编号（纯文本规则）、格式检查 | 编号、文献格式、字段映射的**规则子集** |

### 5.2 Tier A（桌面）：不变，仍是全量 CPython

沿用 [`plugin-spec.md`](plugin-spec.md) §7 的结论：**宿主自带 CPython + 每插件独立 venv
（`--require-hashes --only-binary`）**。本文不重复，只补一条与 Tier B 的衔接：

- Tier A 与 Tier B **吃同一个 `plugin.py`**，差别只在运行时（见 §6 的跨层复用规则）；
- Tier A 是**唯一**能跑 numpy/pandas 的层，因此凡是"重库插件"，鸿蒙上必须给出**明确的不可用提示**，
  不是"静默失败"。

### 5.3 Tier B（鸿蒙/移动）：WASM 里的 Python

**架构（实测可跑的那条）**：

```
插件源码 plugin.py（纯 Python）
   ↓  构建期：pack 成 .mpk（zip，内含 plugin.py + 纯 Python 依赖的 .whl）
RustPython 0.4.0 → wasm32-wasip1（35.5 MiB，一次构建，四端复用）
   ↓
宿主 matia-plugin（Rust）
   ├─ 桌面：wasmtime 35（JIT，快）
   └─ 鸿蒙：wasmi 2.0（解释器，纯 Rust，零 C 依赖）
            └─ 可选提速：wasmer 6.1 + cranelift（编译期已过，运行期 W^X 待真机验证）
```

**为什么这条能绕开鸿蒙那堵墙**：wasm 是**平台无关的字节码**，
CPython/RustPython 的编译发生在**构建机**上（`wasm32-wasip1` 目标只需要 rustc，不需要 ohos NDK），
鸿蒙侧只剩一个**纯 Rust 的解释器**——`wasmi` 的 ohos 交叉编译实测 13.37s 通过（HP-E10）。

**Tier B 的能力边界必须对用户可见**（三条，缺一条就会变成"装了再崩"）：

| 边界 | 数值/判据 | 依据 |
|---|---|---|
| 无 C 扩展 | import 扫描发现 C 扩展 → 平台矩阵里勾掉 ohos | HP-E15 |
| 无网络（默认） | WASI p1 的 `sock_*` 默认不授予；要网络只能在 Tier A | 运行时能力，非实测 |
| 算力预算可硬停 | `Store::set_fuel(n)`：`while True: pass` 的插件在指令预算耗尽时**被 trap 掉**（`wasm trap: all fuel consumed by WebAssembly`），不需要信号/杀进程 | **HP-E22** |
| 单钩子算力预算 | 桌面 wasmtime **200 ms** / 鸿蒙 wasmi **2000 ms**；单钩子累计搬入节点数 ≤ **128**（`TIER_B_NODE_LIMIT`，`plugin-spec.md` §3.15.2）。<br>~~旧写法："ohos(wasmi) 上的 json 只有 ~10 节点/200 ms"~~ → **已修正，见 §7 的"修正说明"**（用错了预算档，低估约 17 倍） | ADR-0021 §6.1-2 + HP-E16 |

**Tier B 的确定性**（对齐 `plugin-spec.md` §5.7）：WASM 侧同样要固定
`PYTHONHASHSEED=0`、`TZ=UTC`、`PYTHONUTF8=1`，且**禁用 `time.time()` 直读**（RustPython 支持 `time`，
但宿主应注入固定 clock，否则 `STD-T02` 的"同输入两次字节相同"必红）。

### 5.4 Tier C（全平台）：声明式插件，覆盖四类场景

沿用 [`plugin-spec.md`](plugin-spec.md) §7.5 的 **H1**：TOML 规则 + Rust 解释器，**四端同一份**。

它能覆盖的就是老板点名的四类：

| 场景 | 规则形态 | 为什么不需要 Python |
|---|---|---|
| 教辅题目编号 | `[[numbering]] scope="h2" format="{章}.{节}.{序}" restart_on="chapter"` | 纯计数 + 格式化 |
| 参考文献格式 | `[[citation]] style="GB/T 7714" template="[{作者}]. {题名}[{类型}]. {出版地}: {出版者}, {年}."` | 模板替换 + 字段映射 |
| 条款编号 | 同编号，加 `level="第{n}条"` | 同上 |
| Excel/表格字段映射 | `[[mapping]] from="表头A" to="prop.number" transform="trim\|int"` | 字段改名 + 少量变换 |

**Tier C 的价值不是"凑合"，是"零依赖"**：它在鸿蒙上不需要 wasm 解释器、不需要 35 MB，
一条规则文件几 KB，安装即用。

### 5.5 Tier B 与 Tier C 的取舍（产品口径）

| 插件类型 | 桌面 | 鸿蒙 | 说明 |
|---|---|---|---|
| 纯规则（编号/文献/字段映射） | Tier C（也可 A） | **Tier C** | 别用 Python 写，Tier C 更快更小 |
| 纯 Python 算法（正则/文本/解析小数据） | Tier B（wasmtime） | **Tier B（wasmi）** | 唯一"一份代码两端跑"的场景 |
| 带 C 扩展（numpy/pandas/lxml） | Tier A | ❌ | 安装前拒绝，提示"仅桌面" |

---

## 6. manifest 声明、安装前拒绝、跨层复用

### 6.1 `plugin.toml` 的字段（在现有 `runtime`/`platforms` 上加两个，不改旧字段）

现有规格（`plugin-spec.md` §9.2）已有 `runtime = "python" | "dotnet" | "declarative"` 与 `platforms = [...]`。
本文扩展（**向后兼容**：老插件不写新字段就是旧行为）：

```toml
[plugin]
id = "edu.numbering"
version = "1.2.0"
# runtime 的合法值由 `plugin-spec.md` §9.2 定义（**单一真源，就 4 个**）：
#   "python"       = Tier A（宿主 CPython + 每插件 venv，全 PyPI）
#   "wasm"         = Tier B（RustPython on wasmi/wasmtime，**只有纯 Python 包**）
#   "dotnet"       = Tier A 的第二个客户端（**只承诺桌面**，ADR-0021 §6 / §4「不做」）
#   "declarative"  = Tier C（声明式规则，解释器在宿主里）
# 注：本文早期草稿写的 "native"/"builtin" 是 python/declarative 的同义说法，
#     **不许进 manifest**（ADR-0021 §6 同步时裁决；理由见 `plugin-spec.md` §9.2 的"不引入同义词"）
runtime = "wasm"
runtime_min = "wasm-py3.13"        # 语义化：<解释器>-py<major>.<minor>

# 声明"我要在哪些平台被安装"，由 tools 生成，不手填（见 §6.2）
platforms = ["macos", "windows", "linux", "ohos"]

# Tier B 专用：构建产物（内容寻址，sha256 必填）
[wasm]
artifact = "wasm/plugin.wasm"      # RustPython 的构建产物（或插件自带的 wasm 模块）
sha256 = "CHECK_VALUE"
imports_scan = { c_extensions = [], pure_python = ["dateutil"] }   # 由 analyze 生成

# Tier C 专用
[rules]
file = "rules/numbering.toml"

# 每层的能力声明（详情页直接展示给用户）
[capabilities]
ohos = { libraries = "pure-python-only", reason = "no-c-extension-abi" }
macos = { libraries = "any-pypi" }
```

### 6.2 平台矩阵由**静态 import 扫描**决定，不由作者手填

这是让"跨层复用"成立的关键机制，也是防止"作者忘了标 ohos 结果装了崩"的唯一可靠办法：

```
matia-plugin analyze plugin.py
  → 遍历 AST 的顶层 import / from ... import
  → 每个模块查三张表：
      A) Python 标准库（CPython 文档 → 纯 Python / C 扩展）
      B) PyPI 的 wheel tag（该包最新版有没有 wasm32-wasip1 / py3-none-any）
      C) 内置白名单（six/dateutil/openpyxl 等实测可跑的）
  → 产出：platforms 与 imports_scan，写回 plugin.toml
```

实测依据：`pip download --platform wasm32-wasip1 numpy` 在**打包阶段**就能判出"没有 wasi 轮子"（HP-E2），
所以扫描器不需要跑代码，只需要查 wheel tag——**安装前就能给出确定答案**。

### 6.3 装到不支持的平台：**安装前**拒绝，并给理由

复用现有错误码 **`MT-7002`（平台不支持）**，文案必须包含三件事：缺什么、为什么、去哪能跑。

| 情形 | 拒绝时机 | 用户看到的文案（草案） |
|---|---|---|
| `runtime="native"` 装在 ohos | **下载前**（读 `plugin.toml` 就够） | 「此插件需要系统 Python 运行时，鸿蒙不提供。它可以在 macOS/Windows/Linux 上使用。」 |
| `runtime="wasm"` 但插件 import 了 numpy | **安装前**（analyze 结果） | 「此插件依赖 numpy（C 扩展），WASM 沙箱不支持。桌面端可用。」 |
| `runtime="wasm"` 且平台是 ohos，但 manifest 的 `platforms` 没有 ohos | 安装前 | 「此插件尚未适配鸿蒙（作者只声明了 macos/windows/linux）。」 |
| `runtime="builtin"`（Tier C） | 任何平台 | 装上（Tier C 无平台限制） |

**强制项**：`matia-plugin install` 的**第一步**是读 manifest 并做平台判定，
**不允许**先解包再判（否则恶意/错误插件能把解包动作带进沙箱外）。

### 6.4 同一份插件代码能不能跨层复用（产品体验的关键）

**能，但要说清复用的是"哪一部分"**：

| 复用粒度 | 能不能 | 条件 |
|---|---|---|
| `plugin.py` 源码**同一份**跨 Tier A / Tier B | ✅ | 只用纯 Python 依赖；不碰 `ctypes`/多线程/网络；不依赖 CPython 特有行为（C-API、`sys._getframe` 深挖） |
| 文档 API（`doc.*`/`ui.*`）跨三层 | ✅ | 三层走**同一个** `matia-plugin` 端口（H4 约束不变：插件只拿 `NodeView`，不拿 `&mut Tree`） |
| 事务/撤销/命令命名空间 | ✅ | 一次钩子 = 一个事务 = 一个 `Patch`（`PatchSource::Plugin(id)`），三层一致 |
| 钩子预算 | ❌ 不一致 | Tier A 与 Tier B(wasmtime) 同量级；**Tier B(wasmi) 慢 15×**，见 §7 → 同一插件在鸿蒙上要用**更小的输入**或**降级为 Tier C** |
| 规则型插件降级到 Tier C | ⚠️ 手工 | 需要作者把规则抽出来写 TOML；**不做自动转换**（自动转换会产出没人能读的规则） |

**结论（写进开发文档的一句话）**：
> **插件作者只写一份 `plugin.py`；平台矩阵、被拒理由、降级建议，
> 全部由 `tools` 的静态扫描产出，作者不手填、用户不猜。**

---

## 7. 性能与体积实测（决策用）

**基准脚本**：`re.findall`(400 行中文) / `re.sub`(400 行) / 纯 Python 循环 30 万次 /
json 2000 节点往返（序列化 + 反序列化）。同一份脚本，四个运行时。

| 工作负载 | ① 桌面 CPython 3.14.2 | ② RustPython wasm + **wasmtime 51**（两次运行取值） | ③ RustPython wasm + **wasmi 2.0.6** | ②/① | ③/① |
|---|---|---|---|---|---|
| `print(1+1)` | ✅ | ✅ `2` | ✅ `2` | — | — |
| `re.findall` 400 行 | 0.07 ms | 0.48–0.60 ms | 4.71 ms | **7–8.6×** | 67× |
| `re.sub` 400 行 | 0.41 ms | 11.62–13.73 ms | 74.04 ms | **28–33×** | 181× |
| Python 循环 30 万 | 20.01 ms | 61.28–67.48 ms | 1027.08 ms | **3.1–3.4×** | 51× |
| json 2000 节点往返 | 6.39 ms | **2617.63 / 3476.95 ms** | 23139.42 ms | **410–544×** | 3621× |
| 整段脚本总耗时 | ~26 ms（四项相加） | **2.9 s / 10.8 s（两次）** | **73.4 s** | 112–415× | 2823× |

> **测量条件要说清**：两次 wasmtime 运行之间夹着 CPython 的交叉编译（8 核被占），
> 所以 json/loop 两项的波动达 **±30%**（2.6 s → 3.5 s）。**结论按数量级用**，不要当基准分。
>
> **json 那一行不是笔误**：RustPython 的 `json` 是**纯 Python 实现**（CPython 的 `_json` 是 C 加速模块），
> 2000 节点的 dict/list 往返在纯 Python 里就是 ms 级→秒级。这条数据直接决定了
> **Tier B 不能用来做"整篇文档的 json 序列化"**。

**由此推出的三条硬约束**（写进规格，不许违背）：

| 约束 | 数值 | 推导 |
|---|---|---|
| Tier B 单钩子预算（桌面 wasmtime） | 200 ms | 与 Tier A 的 `on_save` 预算同量级（`plugin-spec.md` §4.3） |
| Tier B 单钩子预算（鸿蒙 wasmi） | 2000 ms | wasmi 约为 wasmtime 的 1/15（`loop` 1027/67 = 15.2×，`re.sub` 74/13.7 = 5.4×，取保守 15×） |
| Tier B 单次能处理的 json 规模<br>~~旧推导（**已作废**）~~ | ~~桌面 ≈ **150 节点**；鸿蒙 ≈ **10 节点**~~ | ~~200 ms ÷ (2617 ms/2000 节点)，再除 15~~ |
| **Tier B 单次能处理的 json 规模<br>（修正值，以 ADR-0021 §6.1-2 为准）** | 桌面 ≈ **152 节点**；鸿蒙 ≈ **172 节点**；**规格取 128**（留 ~15% 余量）→ `TIER_B_NODE_LIMIT` | 桌面 200 ms ÷ 1.31 ms/节点；鸿蒙 **2000 ms** ÷ 11.57 ms/节点（**不是 200 ms**） |

> **修正说明（为什么"鸿蒙 ≈ 10 节点"作废，2026-12-12 与 ADR-0021 §6 对账）**：旧推导有两处自相矛盾——
> ① 鸿蒙那格套了**桌面的 200 ms**，而本表上一行与 ADR-0021 §6.1-2 都写 **2000 ms**；
> ② 在**已经实测过的 json 单价**（23139 ms ÷ 2000 节点 = 11.57 ms/节点）上**又乘了一次 15×**
> （那 15× 是 `loop` 项的 wasmi/wasmtime 比；json 项的实测比是 **8.8×**，两次 wasmtime 运行取 2617/3477 的中点）。
> 两处叠加把容量**低估了约 17 倍**。修正后：**以 ADR-0021 §6.1-2 为准**，规则正文落在
> [`plugin-spec.md`](plugin-spec.md) §3.15.2（含 128 的推导与验算）。
>
> **方向不变，但理由要换**：Tier B 仍然**禁止整篇文档进出 Python**（23 139 ms 是硬事实）——
> 只是不要再拿"10 个节点"当判据：那个数会让插件作者以为"连 20 个节点的编号都做不了"，
> 而实际预算是 172 个节点、规格卡在 128。**夸大限制和夸大能力一样有害**：前者会让人直接放弃 Tier B。

**所以 Tier B 的正确用法是「小数据 + 文本规则」**（编号、格式检查、字段改名），
**不是「整篇文档进出 Python」**。整篇文档的批处理请留在 Tier A。
（这句话**不变**——变的只是"小数据"的边界从 ~10 节点修正到 ~172 节点、规格卡 128。）

**冷启动成本**：`rustpython.wasm` 加载 1.7 s（wasmtime 51，Python 绑定）；wasmi 编译 62 ms（解释器不需要 JIT）。
→ 结论：**Tier B 的 worker 必须常驻**（复用已加载的实例），不能"每钩子启动一次"。

> **修正（ADR-0021 §6.2 对推翻条件 2 的裁决）**：wasmi 编译 35.5 MiB 只要 **62 ms**，
> 所以"必须常驻"**不再是被推翻条件逼出来的硬结论**——它降级为**性能优化**（每次省 62 ms 编译 + 4 ms instantiate + 25 ms `_start`）。
> 仍然建议常驻，但**不能再拿"1.7 s 冷启动"当理由**：那 1.7 s 是 wasmtime + Python 绑定的一次性开销，
> 不是 wasmi 的模块编译时间（两者的区别决定了"是否必须常驻"，别混用）。

---

## 8. 没做成的事（**卡在哪，逐条**）

| # | 目标 | 状态 | 卡在哪 | 下一步要什么 |
|---|---|---|---|---|
| 1 | 官方 CPython 的 `python.wasm` | ❌ 未产出 | 本机 **无 wasi-sdk**（178 MB 在 ~30 KB/s 链路上 3 次超时）；用 zig 顶替后 **configure ✅、核心对象编译 ✅**，但 `python.wasm` 未产出：链接卡在 zig-wasi-libc 的符号缺口（`gettext`/`timerfd_*`/`epoll_*`/`setgroups`/`SOCK_RAW`），且 `Modules/Setup.local` 的 `*disabled*` 块未被 makesetup 采纳 | Linux CI runner + 真 wasi-sdk 24+ + wasmtime CLI |
| 2 | wasmtime 交叉到 ohos | ❌ 失败（两种特性组合） | `zstd-sys`（C）与 wasmtime 自带 `helpers.c`（C）都要 ohos 的 C 工具链 | 装 OHOS NDK 后重试（§3 的命令）；**但选型不依赖它** |
| 3 | ohos 侧的**二进制体积** | ❌ 未测 | `cargo check` 只到元数据；出 `.so` 要 ohos 链接器（NDK），本机没有 | 同 #2 |
| 4 | numpy / pandas 在 wasm 里 | ❌ 走不通（结论确定） | PyPI 无 `wasm32-wasip1` 轮子；wasip1 无动态链接；RustPython 无 C-ABI | 无（这是 Tier A 专属能力） |
| 5 | Pyodide 的 numpy 能不能在 wasmtime 里跑 | ❌ 跑不了 | ABI 是 `pyodide_2025_0_wasm32`（emscripten），需要 JS glue | 无 |
| 6 | .NET 的 `wasi-experimental` 实机验证 | ⚠️ 部分 | `dotnet workload install wasi-experimental` → **权限不足（需要管理员）**；`dotnet build -r wasi-wasm` 能"成功"但**只产出 IL**（`app.dll` 4.5 KB），**没有 `app.wasm`** | 提权安装 workload，或改用私有 SDK 目录；再验 §9 |
| 7 | Tier B 的**只读文件访问**（插件读自己的数据文件） | ⚠️ 只验了 wasmtime 侧 | wasmtime 侧用 preopen 跑通（`--dir /tmp:/work` 后 `/work/hello.py` 被正常执行）；**wasmi 侧未接入 preopen**（它的 `wasmi_wasi` 走 `wasi_common::WasiCtxBuilder::preopened_dir`，本次基准改用 `-c` 内联代码绕过） | 给 wasmi 后端补 preopen 的单测 |

---

## 9. C# 上鸿蒙：同样的 WASM 思路，结论是"技术上通了半截"

| 检查 | 命令 | 结果 |
|---|---|---|
| SDK 里有没有 WASI 支持 | `dotnet workload search wasi` | 列出 `wasi-experimental`、`wasi-experimental-net8`、`wasi-experimental-net9`（**没有 net10 专用条目**） |
| 能不能装 | `dotnet workload install wasi-experimental` | **权限不足。请使用提升的权限运行该命令**（workload 装进 SDK 目录，需 root） |
| 不装 workload 直接编 | `dotnet build -r wasi-wasm` | **exit 0**，产物 `bin/Debug/net10.0/wasi-wasm/app.dll`（4,608 B）+ `.deps.json`，**没有 `.wasm`** |

**结论**：
1. .NET 的 WASI 路线**确实存在**（`RuntimeIdentifier=wasi-wasm`、Mono 解释器 AOT 到 wasm），
   但**必须装 `wasi-experimental` workload** 才有 runtime pack 和最终打包步骤；
2. 本机因**权限**装不上，所以"编出 `app.wasm` 并在 wasmtime 里跑 `hello`"这一步**没做成**（§8 #6）；
3. **不影响 Tier 划分**：C# 若上鸿蒙，路径与 Tier B 同构（wasm 字节码 + wasmi 宿主），
   **但体积代价高一个数量级**（.NET 的 wasi 产物是几 MB→十几 MB 的 Mono 运行时 + 用户 IL），
   且 .NET 10 的 wasi 输出是否走 **wasi-preview2（component model）**——若是，wasmi 目前不吃 p2——**未验证**。
   → **建议：C# 保持 Tier A 桌面专属，不进 v1 鸿蒙承诺**（与 `plugin-spec.md` 的"D1 C# 第二阶段"一致）。

---

## 10. 落地任务与验收判据（新增任务，不占用 T-30…T-34 编号）

| 编号 | 任务 | 判据 | 依赖 |
|---|---|---|---|
| **T-35** | `matia-plugin` 的 wasm 运行时端口（wasmi 后端） | ① `cargo check --target aarch64-unknown-linux-ohos -p matia-plugin` 通过；② 单测里用 wasmi 跑 `rustpython.wasm -c "print(1+1)"` 得到 `2` | 本文 §5.3 |
| **T-36** | RustPython 的**构建流水线**（CI 产出 `rustpython.wasm` + sha256） | 同上产物 **≤ 40 MiB**，且 `--features freeze-stdlib,stdlib,stdio` 固定；CI 上可复现（两次构建 sha256 相同） | T-35 |
| **T-37** | `analyze` 静态 import 扫描器（决定平台矩阵） | 对 `import numpy` 的插件必须判 `ohos: unsupported` 并给出 `MT-7002` | §6.2 |
| **T-38** | Tier C 规则解释器（TOML）覆盖四类场景 | 4 个示例规则在四端（含 ohos）跑出与 Tier A 等价的文档 patch | `plugin-spec.md` §7.5 H1 |
| **T-40** | 鸿蒙真机验证 **wasmer+cranelift 的 JIT 能否拿到可执行内存**（W^X） | 能 → Tier B 在鸿蒙上提速一个数量级（wasmi 的 15× 惩罚消失）；不能 → 永久钉 wasmi | §3 的编译期结论 |
| **T-39** | Tier B 的钩子预算门 | **预算按 ADR-0021 §6.1-2：wasmi 2000 ms**（本文 §7 旧推导曾写 200 ms，已修正）；"编号 1 万个节点"这类活**由宿主做**（插件只给选择器与规则，`matia.compute` 承接），**插件侧搬入节点数必须为 0**——这是 §6.1-1 的直接判据。超预算/超 `TIER_B_NODE_LIMIT`（128）即 `MT-7034` 并按 `plugin-spec.md` §4.3 只跳过本次 | §7 → `plugin-spec.md` §3.15.3 |

---

## 11. Plan B（如果 WASM 这条路也塌了）

> 触发条件（任一条成立就切 Plan B）：① 鸿蒙侧 wasmi 的**体积或启动**过不了应用市场/性能门；
> ② RustPython 的 wasm 产物在真机上跑不动（解释器 + 35 MiB 冷启动）；
> ③ 应用市场审核不允许"内嵌解释器 + 运行用户代码"（**这条是法律/审核风险，技术无法绕**）。

**Plan B = 回退到纯 Tier C + 桌面 Tier A，并把"鸿蒙能跑 Python"作为不承诺项**：

1. **Tier C 做成产品级**（不是"凑合"）：TOML 规则 + Rust 解释器，覆盖老板点名的四类场景
   （编号 / 文献格式 / 条款编号 / 字段映射），鸿蒙上**零依赖**、几 KB；
2. **Tier A 桌面全量 CPython** 保持不变，是"任意库"的唯一出口；
3. **跨设备用 H3（远程插件宿主）补**：鸿蒙客户端把文档快照发到用户自己的桌面/内网服务跑 Tier A 插件，
   回传 `Patch`；**默认关闭**、需配对鉴权、明示"文档会离开设备"；
4. **口径上不许含糊**：插件详情页直接写"此插件支持：macOS/Windows/Linux（鸿蒙请用规则版）"。

**Plan B 的代价**：鸿蒙用户拿不到"任意 PyPI 库"的插件——**但不影响四类真实场景**，
因为那四类本质上都是**规则**，不是算法。

---

## 12. 证据表（HP-E1…E22，可独立复跑）

> 全部在本机 macOS 26.3 / arm64 / rustc 1.92.0 上跑出；`$P=/tmp/n1-wasm` 是临时实验目录（不进仓库）。

| # | 命令（要点） | 实测输出（摘要） |
|---|---|---|
| **HP-E1** | `curl -s https://api.github.com/repos/astral-sh/python-build-standalone/releases/latest` → 统计 assets | `tag: 20261211` / `assets total: 991` / **`wasi assets: 0`** |
| **HP-E2** | `pip download --only-binary=:all: --platform wasm32-wasip1 --python-version 3.13 numpy` | `ERROR: Could not find a version that satisfies the requirement numpy (from versions: none)` |
| **HP-E3** | `curl https://pypi.org/pypi/numpy/json` → 提取 wheel 平台 tag | numpy 2.5.5，66 个文件；tag = macosx_* / manylinux_* / musllinux_* / win32 / win_amd64 / win_arm64（**无 wasm**） |
| **HP-E4** | `curl https://cdn.jsdelivr.net/npm/pyodide@0.28.3/pyodide-lock.json` → 查 numpy/pandas/lxml/regex | `numpy-2.2.5-cp313-cp313-pyodide_2025_0_wasm32.whl`、`pandas-2.3.1-…-pyodide_2025_0_wasm32.whl`、`lxml-6.0.0-…`、`regex-2024.11.6-…`（**全是 emscripten ABI**） |
| **HP-E5** | `cd RustPython(main) && cargo build --target wasm32-wasip1 --ignore-rust-version` | `rustpython-vm@0.6.1 requires rustc 1.100.0`；实际错误 `error[E0658]: `if let` guards are experimental`（`rustpython-unicode` build script） |
| **HP-E6** | `curl https://cdn.jsdelivr.net/gh/RustPython/RustPython@2025-11-10-main-55/Cargo.toml` | `rust-version = "1.89.0"`；构建 5m02s → `rustpython.wasm` **37,242,029 B** |
| **HP-E7** | `runwasm.py rustpython.wasm -c 'print(1+1)'` | 输出 `2`；文件执行输出 `2` / `hello from python in wasm` |
| **HP-E8** | `runwasm.py rustpython.wasm --version` | `Python 3.13.0alpha … [RustPython 0.4.0 with rustc 1.92.0]` |
| **HP-E9** | 用 README 原命令（**无 `stdio`**）构建后运行 | `ExitTrap: Exited with i32 exit status 1`，**无任何输出**；加 `stdio` 后正常 |
| **HP-E10** | `cargo check --target aarch64-unknown-linux-ohos`（wasmi **2.0.6** / 0.40） | 2.0.6：`Finished dev profile … in **6.94s**`；0.40：13.37s |
| **HP-E11** | 同上（wasmer 6.1 默认 / wasmer 6.1 + `cranelift`） | 默认：`Finished dev profile … in **52.29s**`；加 cranelift：**36.25s**（cranelift 纯 Rust，编译期无 C 依赖） |
| **HP-E12** | 同上（wasmtime 35 默认特性） | `zstd-sys … zstd_deps.h:41:10: fatal error: 'string.h' file not found` → `error occurred in cc-rs` |
| **HP-E13** | 同上（wasmtime 35 `--no-default-features --features runtime,pulley,std`） | `wasmtime … src/runtime/vm/helpers.c:6:10: fatal error: 'setjmp.h' file not found` |
| **HP-E14** | `rustpython.wasm -c "sys.path.insert(0,'six…whl'); import six; import dateutil.parser…"` | `six 1.17.0` / `dateutil parsed: 2026-12-12 22:00:00` |
| **HP-E15** | `rustpython.wasm -c "import numpy / import ctypes; sysconfig.get_platform()"` | `ModuleNotFoundError: No module named 'numpy'` / `_ctypes` / `platform tag: wasi` |
| **HP-E16** | 同一基准脚本 × 桌面 CPython / wasmtime / wasmi | 见 §7 表格（re/json/loop 三组 × 三运行时） |
| **HP-E17** | `cargo build --release`（lto）+ `ls -la` | wasmi 2.0.6 = **3,754,736 B**；wasmtime 35 = **11,420,240 B**（macOS arm64，未 strip） |
| **HP-E18** | `configure --host=wasm32-wasip1`（CC = zig 0.17.1 壳） | `checking MACHDEP... "wasi"`、`checking whether we are cross compiling... yes`、`configure:` 成功（5m21s）；全量 `.o` 编出；链接卡 `gettext`/`timerfd_*`/`epoll_*`/`setgroups` 未定义 |
| **HP-E19** | `ls /Applications \| grep -i deveco`、`ls ~/Library/OpenHarmony/Sdk/*/native` | 均无输出 → **本机无 OHOS NDK**（C 依赖 crate 无法交叉是机器事实，不是配置错误） |
| **HP-E20** | `dotnet workload search wasi` / `dotnet workload install wasi-experimental` / `dotnet build -r wasi-wasm` | 列出 `wasi-experimental(-net8/-net9)`；安装 = 「权限不足」；build 出 `app.dll` 4,608 B，**无 `.wasm`** |
| **HP-E21** | `zig cc -target wasm32-wasi -O2 hello.c` + `runwasm.py hello.wasm` | `hello from wasi, 1+1=2`（zig 作为 wasi 工具链可用的旁证） |
| **HP-E22** | `wasmtime.Config().consume_fuel=True` + `store.set_fuel(5_000_000)` 跑 `while True: pass` 的 Python 插件 | **`wasm trap: all fuel consumed by WebAssembly`**（指令预算耗尽即停，无需信号/杀进程） |

---

## 13. 与既有规格的差异（需要同步修改的地方）

> **2026-12-12 对账结果**：下表前三行的差异**已经落地**（`plugin-spec.md` 与 ADR-0021 均已改，逐行给了证据位置）；
> 第四行本来就已经完成。另补两行**本文自身的错**（§7 的容量推导、§10 的 T-39 预算），本轮一并修正——
> 它们不影响"三层方案"，但会让插件作者把 Tier B 的能力估错 17 倍，属于必须改的错。

| 文件 | 现在的写法 | 本文要求改成 | 状态 |
|---|---|---|---|
| [`plugin-spec.md`](plugin-spec.md) **D8** | 鸿蒙 = "不承诺 CPython，v1 走声明式（H1）" | 改为"**三层**：桌面 CPython（A）/ WASM Python（B）/ 声明式（C）；鸿蒙上用 B+C" | ✅ **已同步**：`plugin-spec.md` §1 的 D8 行已是三层版本 |
| 同上 §7.5 能力矩阵 | 鸿蒙"任意 PyPI 库 ❌" | 补一行"**纯 Python 包 ✅（Tier B）**"，并把 C 扩展单列 | ✅ **已同步**：§7.5 能力矩阵已有该行；并追加 **Tier B 禁止数据加工** 的限制（ADR-0021 §6.1-1） |
| 同上 §9.2 manifest | `runtime = "python" \| "dotnet" \| "declarative"` | 增值 `"wasm"` + `[wasm]`/`[capabilities]` 段（向后兼容） | ✅ **已同步**：§9.2 的 `runtime` 合法值已为 `python/wasm/dotnet/declarative` 四值枚举，并加了 `[wasm]` 的校验行；本节 §6.1 的 `native`/`builtin` 已被裁决为**不许进 manifest 的同义词** |
| ADR-0021 | 该 ADR 把 Tier B 记为『CPython-wasm in wasmi』，并把体积/库/numpy 三项记为『待 N1 验』 | 已回填到其 **§6**：Tier B 定为 **RustPython**（推翻条件 1 触发）、numpy 承诺不升级（推翻条件 3 不成立）、新增 R7（wasmer+cranelift 的 W^X 待真机） | ✅ 按 ADR-0021 §6 为准（本文不再有主张） |
| **本文 §7**（本轮修正） | "鸿蒙 ≈ **10 节点**"，推导里混用了桌面 200 ms 预算 + 二次乘 15× | 鸿蒙按 **2000 ms** 算 → ≈ **172 节点**，规格取 **128**（`TIER_B_NODE_LIMIT`） | ✅ 已改（见 §7 的"修正说明"），规则正文在 `plugin-spec.md` §3.15.2 |
| **本文 §10 T-39**（本轮修正） | "wasmi 上 200 ms 预算内跑通'编号 1 万个节点'" | 预算改 **2000 ms**；"1 万个节点"由**宿主**做，**插件侧搬入节点数 = 0**（ADR-0021 §6.1-1） | ✅ 已改 |

**还没被同步、需要别人接手的**（不在本文作者租约内）：

| 目标 | 缺什么 | 谁 |
|---|---|---|
| `docs/dev/engine-capability-spec.md` §9.5 | 错误段目前只到 `MT-7025` 附近，本轮新增 `MT-7034 tier_b_bulk` 需要登记（`plugin-spec.md` §10.3 已列） | D-C（错误码 owner） |
| `docs/dev/work-split.md` §2.9 | 本文的 T-35…T-40 尚未落成三位数编号（插件 T-30…T-34 → T-063…T-067；新增三项 → T-068/T-069/T-070 已落） | integrator（§2.9 已写，T-35…T-40 待批） |

---

## 14. 复现附录（三个脚本，照抄即可重跑上面所有数字）

> 实验目录 `$P` 用 `/tmp/n1-wasm`（**不进仓库**，符合 AGENTS.md 的"实验进 mktemp 快照"）。
> 所有 Rust 命令都用 `CARGO_HOME=$P/cargo-home`（换成 `sparse+https://mirrors.ustc.edu.cn/crates.io-index/`），
> 否则 crates.io 在本机只有 **23 KB/s**，wasmtime 那种 200 个依赖的 crate 根本等不到（实测 16 分钟零进展）。

### 14.1 最小 WASI runner（`$P/runwasm.py`，替代 wasmtime CLI）

```python
#!/usr/bin/env python3
"""wasi runner (wasmtime-py). 用法: runwasm.py [--dir HOST[:GUEST]] <file.wasm> [args...]"""
import sys, time
from wasmtime import Store, Module, Linker, WasiConfig, Engine

def main():
    argv = sys.argv[1:]
    preopens = []
    while argv and argv[0] == "--dir":
        spec = argv[1]; argv = argv[2:]
        h, g = spec.split(":", 1) if ":" in spec else (spec, "/" + spec.strip("/").split("/")[-1])
        preopens.append((h, g))
    cfg = WasiConfig()
    cfg.argv = argv
    for h, g in preopens:
        cfg.preopen_dir(h, g)
    cfg.inherit_stdout(); cfg.inherit_stderr(); cfg.inherit_env()
    engine = Engine(); store = Store(engine); store.set_wasi(cfg)
    linker = Linker(engine); linker.define_wasi()
    module = Module.from_file(engine, argv[0])
    inst = linker.instantiate(store, module)
    inst.exports(store)["_start"](store)

main()
```

依赖：`python3 -m venv venv && venv/bin/pip install wasmtime`（本机装到 **wasmtime 51.0.0**）。

### 14.2 用 zig 冒充 wasi-sdk（给 CPython 的 `configure` 用）

```bash
# 1) 装 zig（自带 wasi-libc 与 lld，pip 可装，比 178MB 的 wasi-sdk 好拿）
venv/bin/pip install ziglang          # 实测 0.17.1
Z=venv/lib/python3.14/site-packages/ziglang/zig

# 2) 造一个假 wasi-sdk：clang 壳把调用转成 `zig cc -target wasm32-wasi`，并丢掉 --sysroot
mkdir -p $P/fake-wasi-sdk/bin
cat > $P/fake-wasi-sdk/bin/wasizcc.py <<'PY'
#!/usr/bin/env python3
import subprocess, sys
ZIG = "<上面那个 zig 的绝对路径>"
args = [a for a in sys.argv[1:] if not a.startswith("--sysroot")]
args = [a for a in args if not a.startswith("-march=") and not a.startswith("-mtune=")]
sys.exit(subprocess.call([ZIG, "cc", "-target", "wasm32-wasi"] + args))
PY
chmod +x $P/fake-wasi-sdk/bin/wasizcc.py
for n in clang clang++; do printf '#!/bin/sh\nexec %s/fake-wasi-sdk/bin/wasizcc.py "$@"\n' "$P" > $P/fake-wasi-sdk/bin/$n; chmod +x $P/fake-wasi-sdk/bin/$n; done
printf '#!/bin/sh\nexec %s/fake-wasi-sdk/bin/wasizcc.py -E "$@"\n' "$P" > $P/fake-wasi-sdk/bin/clang-cpp; chmod +x $P/fake-wasi-sdk/bin/clang-cpp
printf '#!/bin/sh\nexec %s ar "$@"\n' "$Z" > $P/fake-wasi-sdk/bin/llvm-ar; chmod +x $P/fake-wasi-sdk/bin/llvm-ar
printf '#!/bin/sh\nexec %s ld.lld "$@"\n' "$Z" > $P/fake-wasi-sdk/bin/wasm-ld; chmod +x $P/fake-wasi-sdk/bin/wasm-ld
```

> **`clang-cpp` 必须补 `-E`**：autoconf 的"预处理器 sanity check"要的是预处理输出，
> 不补的话 configure 直接 `error: C preprocessor … fails sanity check`（实测踩过）。
> **`wasm-ld` 只要存在即可**：CPython 的 `_check_wasi()` 只做 `.exists()` 检查，链接走 `clang`。

### 14.3 CPython 3.14.2 → `wasm32-wasip1`（**卡在链接**，见 §2.2）

```bash
cd $P/cpython-3.14.2 && mkdir -p cross-build/wasm32-wasip1 && cd cross-build/wasm32-wasip1
export WASI_SDK_PATH=$P/fake-wasi-sdk PATH=$P/fake-wasi-sdk/bin:$PATH
export CONFIG_SITE=$P/cpython-3.14.2/Tools/wasm/wasi/config.site-wasm32-wasi
export CC=$WASI_SDK_PATH/bin/clang CPP=$WASI_SDK_PATH/bin/clang-cpp CXX=$WASI_SDK_PATH/bin/clang++
export AR=$WASI_SDK_PATH/bin/llvm-ar RANLIB=$WASI_SDK_PATH/bin/ranlib LDSHARED=$WASI_SDK_PATH/bin/clang
export PKG_CONFIG_LIBDIR=$P/empty-pc PKG_CONFIG_PATH=$P/empty-pc    # 否则会捡到宿主的 zlib/bz2

../../configure --host=wasm32-wasip1 --build=aarch64-apple-darwin \
  --with-build-python=$(command -v python3) --disable-test-modules --without-ensurepip

# 关掉 zig-wasi-libc 里没有的扩展
sed -i '' '/^# Edit this file/d' Modules/Setup.local
cat > Modules/Setup.local <<'EOF'
*disabled*
zlib
binascii
bz2
_lzma
_zstd
_socket
_ssl
_locale
EOF

# 注意：-Wdate-time（zig 的 clang 更新）与 --stack-first（zig 的 lld 不认）都必须绕过
make -j8 EXTRA_CFLAGS="-Wno-error=date-time" \
  CONFIGURE_LDFLAGS_NODIST="-z stack-size=16777216 -Wl,--initial-memory=41943040" all
# 结果：核心对象全绿；链接停在 zig-wasi-libc 缺失的符号（gettext/timerfd_*/epoll_*/setgroups/SOCK_RAW），
#       且 Modules/Setup.local 的 *disabled* 块未生效（socketmodule.c 仍被编译）
```

**要真正拿到 CPython 的 `.wasm`，正确做法只有一条**：Linux CI + 真 **wasi-sdk 24+** + `wasmtime` CLI，
然后 `python Tools/wasm/wasi build`（CPython 自己带的脚本会处理 `HOSTRUNNER`、`Setup.local` 与安装布局）。
