# pyo3 可行性 spike 实测报告（T-074 / D-21 / S-20）

> 状态：**实测完成，全链路绿**（2026-12-13，macOS arm64，worktree `tpyspike/work` @ `90d0f67`）。
> 任务：验证桌面 Tier A"pyo3 嵌入 CPython"的可行性，给 ADR-0023 提供数据。
> 产物：独立 crate `spike/pyo3/`（**不在主仓 workspace**）、ADR 草案 `docs/adr/0023-pyo3-feasibility.md`、本报告。
> 结论：**能编、能链、能跑；许可能过（需 1 行白名单例外）；业务代码可保持 `deny(unsafe_code)`；
> 真正的接入门槛不是代码，是"CPython 运行时如何随应用分发"。**

## 0. 一句话结论与关键数字

| 项 | 实测结果 | 证据 |
|---|---|---|
| 构建 | ✅ `cargo build` 成功，**64.39 s**（冷构建，含下载）；增量 no-op 0.04 s | §2.1 |
| 运行 | ✅ `cargo run` exit 0：`sys.version`=3.14.2 / `1+1`=2 / `add(19,23)`=42，断言全过 | §2.2 |
| 体积 | debug **825,304 B**（806 KiB），release **489,568 B**（478 KiB） | §2.3 |
| 依赖 | **14**（Cargo.lock；macOS 实际编译 13），直连只有 pyo3 1 个 | §3 |
| 许可 | 13/14 直接命中 `deny.toml` 白名单；`target-lexicon`（`Apache-2.0 WITH LLVM-exception`）需加 1 行 | §4 |
| unsafe | ✅ crate 根 `#![deny(unsafe_code)]` 通过；宏面扩到 `#[pyclass]`/`#[pymethods]`/GC 槽后 `forbid(unsafe_code)` 仍通过；负控制证明 lint 有效 | §5 |
| macOS 链接 | ✅ 动态链接 pyenv 的 `libpython3.14.dylib`，**绝对路径 + 0 个 `LC_RPATH`** ← 分发风险 | §6 |
| 门禁影响 | ✅ spike 不在 workspace（`workspace_members=7` 不含它），`worker.sh gate tpyspike` 20/20 | §9 |

## 1. 环境

```text
$ rustc --version
rustc 1.92.0 (ded5c06cf 2025-12-08)
$ cargo --version
cargo 1.92.0 (344c4567c 2025-10-21)
$ python3 --version
Python 3.14.2
$ which python3
/Users/zhubinqi/.pyenv/shims/python3
$ python3 -c 'import sys,sysconfig;print(sys.executable);print(sysconfig.get_config_var("LIBDIR"));print(sysconfig.get_config_var("LDLIBRARY"));print(sysconfig.get_config_var("Py_ENABLE_SHARED"))'
/Users/zhubinqi/.pyenv/versions/3.14.2/bin/python3
/Users/zhubinqi/.pyenv/versions/3.14.2/lib
libpython3.14.dylib
1
$ python3-config --embed --ldflags
-lpython3.14 -lintl -ldl -L/Users/zhubinqi/.pyenv/versions/3.14.2/lib -Wl,-rpath,/Users/zhubinqi/.pyenv/versions/3.14.2/lib -L/opt/homebrew/lib -Wl,-rpath,/opt/homebrew/lib -framework CoreFoundation
```

- 机器：macOS（Apple Silicon arm64），Xcode CLT clang 17；crates.io 网络可用（走 `cargo search` 正常）。
- `cargo deny` **未安装**：`$ cargo deny --version` → `error: no such command: deny`（§4 用 metadata 替代）。
- 主仓 worktree：`/Users/zhubinqi/Documents/创业项目/matia-wt/tpyspike`（分支 `tpyspike/work`，开工时 HEAD=`90d0f67` = main）。
- 构建目标目录：`CARGO_TARGET_DIR=/Users/zhubinqi/Documents/创业项目/latex新时代客户端/target/tpyspike`（worker.sh 约定，不抢 `target/` 锁）。

### pyo3 版本选择

```text
$ cargo search pyo3 --limit 3
pyo3 = "0.30.1"                        # Bindings to Python interpreter
...
$ cargo info pyo3
version: 0.30.1
rust-version: 1.85
license: MIT OR Apache-2.0
$ cargo info pyo3@0.29
version: 0.29.3 (latest 0.30.1)
rust-version: 1.83
license: MIT OR Apache-2.0
```

任务口径是"与 rustc 1.92 兼容的最新 0.2x"→ 选 **0.29.3**（0.2x 系列最新，MSRV 1.83 ≤ 1.92）。
crates.io 当前最新是 **0.30.1**（MSRV 1.85，同样兼容 1.92）；接入时用 lock 钉版本即可，升级前重跑本报告数据。

**API 名注意**：任务书要求 `Python::with_gil`，但 pyo3 0.26 已将其重命名为 `Python::attach`
（`pyo3-0.29.3/CHANGELOG.md` 0.26.0 段："Rename `Python::with_gil` to `Python::attach`. [#5209](...)"）。
0.28/0.29 的 `src/marker.rs` 里只有 `attach`，`with_gil` 已不存在；两者语义相同（取 GIL 后执行闭包），
spike 用 `attach`。**不要再照抄旧教程的 `with_gil`。**

## 2. 产物、构建与运行

### 2.1 产物

```text
$ find spike -type f
spike/pyo3/Cargo.toml
spike/pyo3/Cargo.lock
spike/pyo3/src/main.rs
```

`spike/pyo3/Cargo.toml`：

```toml
[package]
name = "pyo3-spike"
version = "0.1.0"
edition = "2021"
publish = false

[workspace]

[dependencies]
pyo3 = { version = "0.29.3", features = ["auto-initialize"] }
```

- 空 `[workspace]` 表让该 crate 成为**独立 workspace**，主仓根 `members = ["crates/*"]` 不含 `spike/`。
- `src/main.rs` 关键逻辑（完整文件见仓库）：`Python::attach(|py| ...)` 内
  ① 打印 `sys.version/executable/prefix/implementation` 与 `sysconfig SOABI`；
  ② `py.eval(c"1 + 1", None, None)` 取回 `i64`；③ `py.run(c"def add(a, b):\n    return a + b\n", ...)` 定义函数，
  再 `py.eval(c"add")` 取回函数对象并 `.call1((19, 23))`；④ 断言三者内容，失败 `std::process::exit(1)`。
- crate 根带 `#![deny(unsafe_code)]`（§5 的实验项）。

### 2.2 构建耗时（原始输出）

```text
$ cd /Users/zhubinqi/Documents/创业项目/matia-wt/tpyspike
$ export CARGO_TARGET_DIR=/Users/zhubinqi/Documents/创业项目/latex新时代客户端/target/tpyspike
$ /usr/bin/time -p cargo build --manifest-path spike/pyo3/Cargo.toml
    Updating crates.io index
     Locking 14 packages to latest compatible versions
      Adding pyo3 v0.29.3 (available: v0.30.1)
 Downloading crates ...
  Downloaded pyo3-macros v0.29.3
  Downloaded pyo3-build-config v0.29.3
  Downloaded pyo3-macros-backend v0.29.3
  Downloaded pyo3-ffi v0.29.3
   Compiling target-lexicon v0.13.6
   Compiling proc-macro2 v1.0.107
   Compiling quote v1.0.47
   Compiling unicode-ident v1.0.27
   Compiling libc v0.2.191
   Compiling heck v0.5.0
   Compiling once_cell v1.21.4
   Compiling pyo3-build-config v0.29.3
   Compiling syn v2.0.119
   Compiling pyo3-ffi v0.29.3
   Compiling pyo3 v0.29.3
   Compiling pyo3-macros-backend v0.29.3
   Compiling pyo3-macros v0.29.3
   Compiling pyo3-spike v0.1.0 (.../spike/pyo3)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 04s
real 64.39
user 30.44
sys 3.21
```

release 构建（debug 构建之后、同一 target 目录）：

```text
$ /usr/bin/time -p cargo build --release --manifest-path spike/pyo3/Cargo.toml
   ...（13 个依赖 + pyo3-spike 重新按 release 编译）
    Finished `release` profile [optimized] target(s) in 42.59s
real 42.72
user 35.63
sys 3.31
```

> 注：release 用独立 workspace 的默认 profile（无 `lto`/`codegen-units` 优化），与主仓
> `[profile.release]`（`lto="thin"`、`codegen-units=1`）不同，不能直接当发行版体积用。

### 2.3 二进制体积

```text
$ ls -lh $CARGO_TARGET_DIR/debug/pyo3-spike $CARGO_TARGET_DIR/release/pyo3-spike
-rwxr-xr-x  1 zhubinqi  staff   807K Dec 13 11:54 .../debug/pyo3-spike
-rwxr-xr-x  1 zhubinqi  staff   478K Dec 13 11:56 .../release/pyo3-spike
$ wc -c $CARGO_TARGET_DIR/debug/pyo3-spike $CARGO_TARGET_DIR/release/pyo3-spike
  825304 .../debug/pyo3-spike
  489568 .../release/pyo3-spike
$ file $CARGO_TARGET_DIR/debug/pyo3-spike
...: Mach-O 64-bit executable arm64
```

构建占用（target 目录）：debug-only 时 **92 MB**；debug+release **158 MB**（debug 92M + release 66M）。

### 2.4 运行验证（`cargo run` 原文）

```text
$ cargo run --manifest-path spike/pyo3/Cargo.toml
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.04s
     Running `/Users/zhubinqi/Documents/创业项目/latex新时代客户端/target/tpyspike/debug/pyo3-spike`
sys.version      = 3.14.2 (main, Dec 23 2025, 16:01:40) [Clang 17.0.0 (clang-1700.6.3.2)]
sys.executable   = /Users/zhubinqi/Documents/创业项目/latex新时代客户端/target/tpyspike/debug/pyo3-spike
sys.prefix       = /Users/zhubinqi/.pyenv/versions/3.14.2
sys.impl.name    = cpython
sysconfig.SOABI  = Some("cpython-314-darwin")
eval("1 + 1")   = 2
add(19, 23)     = 42
断言全部通过：1+1=2，add(19, 23)=42，CPython=3.14.2 (main, Dec 23 2025, 16:01:40) [Clang 17.0.0 (clang-1700.6.3.2)]
PYO3_SPIKE_OK
(exit 0)
```

- `sys.executable` 在 embedding 模式下是**宿主二进制本身**（不是 `python3`），这是 CPython 嵌入的正常行为；
  `sys.prefix` 仍是 pyenv 的 3.14.2 → site-packages 会从开发机环境解析，**插件包隔离需要接入时专门设计**。
- 启动开销（含 Python 初始化 + import `sys`/`sysconfig`，非最小化基准）：
  debug 二进制 3 次 `real` = 0.08 / 0.08 / 0.07 s；release = 0.10 / 0.21 / 0.22 s（有系统负载抖动）。
- 失败路径：断言失败/`PyErr` 都会 `eprintln` 后 `std::process::exit(1)`，spike 正常路径未触发。

## 3. 依赖树与数量

```text
$ cargo tree --manifest-path spike/pyo3/Cargo.toml
pyo3-spike v0.1.0 (.../spike/pyo3)
└── pyo3 v0.29.3
    ├── libc v0.2.191
    ├── once_cell v1.21.4
    ├── pyo3-ffi v0.29.3
    │   └── libc v0.2.191
    │   [build-dependencies]
    │   └── pyo3-build-config v0.29.3
    │       └── target-lexicon v0.13.6
    │       [build-dependencies]
    │       └── target-lexicon v0.13.6
    └── pyo3-macros v0.29.3 (proc-macro)
        ├── proc-macro2 v1.0.107
        │   └── unicode-ident v1.0.27
        ├── pyo3-macros-backend v0.29.3
        │   ├── heck v0.5.0
        │   ├── proc-macro2 v1.0.107 (*)
        │   ├── quote v1.0.47
        │   │   └── proc-macro2 v1.0.107 (*)
        │   └── syn v2.0.119
        │       ├── proc-macro2 v1.0.107 (*)
        │       ├── quote v1.0.47 (*)
        │       └── unicode-ident v1.0.27
        ├── quote v1.0.47 (*)
        └── syn v2.0.119 (*)
    [build-dependencies]
    └── pyo3-build-config v0.29.3 (*)
```

| 口径 | 数量 | 说明 |
|---|---|---|
| `Cargo.lock` 包数 | **15**（含根 crate）→ **14 个依赖** | 全平台口径 |
| macOS 实际编译 | **13 个依赖**（14 条 `Compiling` 含根 crate） | `portable-atomic` 是其它平台条件依赖，本机不编 |
| 直连依赖 | **1**：pyo3 | 其余全为传递依赖 |

**重要观察（推翻旧预期）**：任务书点名要关注的 `parking_lot` / `indoc` / `unindent`
在 pyo3 **0.29.3 的依赖树里已经不存在**；剩下唯一"非 MIT/Apache 双许可"的是
`target-lexicon 0.13.6`（`pyo3-build-config` 的 build-dep），许可为 `Apache-2.0 WITH LLVM-exception`。

## 4. 许可

本机 `cargo deny` 不可用：

```text
$ cargo deny --version
error: no such command: deny
```

替代做法：`cargo metadata --format-version 1` 取每个包的 license 字段，与 `deny.toml` 的
`[licenses].allow = ["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Unicode-3.0", "Zlib"]`
逐条比对：

| crate | 版本 | license | 白名单 |
|---|---|---|---|
| pyo3 | 0.29.3 | MIT OR Apache-2.0 | ✅ |
| pyo3-ffi | 0.29.3 | MIT OR Apache-2.0 | ✅ |
| pyo3-macros | 0.29.3 | MIT OR Apache-2.0 | ✅ |
| pyo3-macros-backend | 0.29.3 | MIT OR Apache-2.0 | ✅ |
| pyo3-build-config | 0.29.3 | MIT OR Apache-2.0 | ✅ |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 | ✅ |
| quote | 1.0.47 | MIT OR Apache-2.0 | ✅ |
| syn | 2.0.119 | MIT OR Apache-2.0 | ✅ |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | ✅ |
| heck | 0.5.0 | MIT OR Apache-2.0 | ✅ |
| libc | 0.2.191 | MIT OR Apache-2.0 | ✅ |
| once_cell | 1.21.4 | MIT OR Apache-2.0 | ✅ |
| portable-atomic | 1.15.0 | Apache-2.0 OR MIT | ✅（非 macOS 平台） |
| **target-lexicon** | **0.13.6** | **Apache-2.0 WITH LLVM-exception** | ❌ **需加白名单** |

**结论**：14 个依赖里 13 个直接合规；`target-lexicon` 的 SPDX 表达式是
`Apache-2.0 WITH LLVM-exception`，不等于 `Apache-2.0`，需要在 `deny.toml` 的 allow 列表
加 `"Apache-2.0 WITH LLVM-exception"` 这一行（改 `deny.toml` 按仓库规矩需独立 PR 并引用 ADR-0023）。

**残余风险**：以上是 LICENSE 字段的静态比对，**没有真的跑 `cargo deny check licenses`**
（本机未装、也不在 spike 里临时装工具）。CI 上装好 cargo-deny 后必须复核一次。

## 5. `#![deny(unsafe_code)]` 实验（含负控制）

### 5.1 方法

- 正式 spike crate（`spike/pyo3/src/main.rs`）根上 `#![deny(unsafe_code)]`，**纯嵌入调用**（不写任何 unsafe）。
- 宏面实验在**仓库外**的等价副本 `/tmp/pyo3-unsafe-probe` 做（遵守 R2"实验不进仓库树"）：
  把 `deny` 改成更严格的 `forbid`，再追加
  `#[pyfunction]`、`#[pyclass]`+`#[pymethods]`（`#[new]`/`#[staticmethod]`/`#[classmethod]`/
  `#[pyo3(signature)]`/`__repr__`/`__len__`）、`#[pymodule]`、`__traverse__`/`__clear__`（GC 槽）。
- 负控制：故意写一个 `unsafe { *p }`，验证 lint 真的生效。

### 5.2 结果

```text
# 正式 spike（deny）
$ rustfmt --edition 2021 --check spike/pyo3/src/main.rs && echo FMT_OK
FMT_OK
$ cargo build --manifest-path spike/pyo3/Cargo.toml
    Finished `dev` profile ... in 1m 04s          ← deny(unsafe_code) 不影响构建

# 宏面扩展副本（forbid，更严格）
$ cd /tmp/pyo3-unsafe-probe && cargo build
   Compiling pyo3-spike v0.1.0 (/private/tmp/pyo3-unsafe-probe)
warning: function `rust_add` is never used
    Finished `dev` profile ... in 0.84s          ← forbid(unsafe_code) 也通过

# 负控制（同一个 forbid 副本里加 unsafe 块）
$ cargo build
error: usage of an `unsafe` block
   --> src/main.rs:183:13
    |
183 |     let _ = unsafe { *p };
    |             ^^^^^^^^^^^^^
    |
note: the lint level is defined here
   --> src/main.rs:22:11
    |
 22 | #![forbid(unsafe_code)]
    |           ^^^^^^^^^^^
error: could not compile `pyo3-spike` ...       ← 证明 lint 有效，不是"没检查"
```

### 5.3 结论

1. **pyo3 0.29.3 的宏展开不会把 unsafe 带进业务 crate**：`#[pyfunction]` / `#[pyclass]` /
   `#[pymethods]` / `#[pymodule]` / `__traverse__` / `__clear__` 在 `forbid(unsafe_code)` 下全部通过。
   unsafe 封在 pyo3 自己的 crate 内部（那是依赖，不受本仓 lint 约束）。
2. **生产建议**：
   - 桥接模块（建议 `matia-plugin` 内的 `python/` 模块）保持 crate 根的 `#![deny(unsafe_code)]`；
   - 只有必须**直接调 `pyo3::ffi`** 的地方，在该模块内 `#[allow(unsafe_code)]` + 注释边界——
     这正是仓库既有惯例（开发规范 §8："默认禁止 unsafe（FFI 层除外）"）。
   - **crate 根不要改成 `forbid(unsafe_code)`**（`matia-plugin` 现在是 `deny`）：`forbid` 会压掉内层
     `allow`，将来真需要 ffi 就只能拆 crate；保持 `deny` 才有局部例外空间。
3. 本实验**没有覆盖**"插件回调跨 FFI 持有指针"这一类 H4 违规——那不是 pyo3 的问题，是桥接设计问题，
   H4 仍由架构评审把关。

## 6. macOS 链接与运行

### 6.1 实测：成功

- `cargo run` exit 0（§2.4）；Python ABI：`SOABI = cpython-314-darwin`，CPython **3.14.2**。
- 动态链接确认：

```text
$ otool -L $CARGO_TARGET_DIR/debug/pyo3-spike
.../debug/pyo3-spike:
	/Users/zhubinqi/.pyenv/versions/3.14.2/lib/libpython3.14.dylib (compatibility version 3.14.0, current version 3.14.0)
	/usr/lib/libiconv.2.dylib (compatibility version 7.0.0, current version 7.0.0)
	/usr/lib/libSystem.B.dylib (compatibility version 1.0.0, current version 1356.0.0)

$ otool -l $CARGO_TARGET_DIR/debug/pyo3-spike | grep -c LC_RPATH
0
$ otool -l $CARGO_TARGET_DIR/release/pyo3-spike | grep -c LC_RPATH
0
$ otool -D /Users/zhubinqi/.pyenv/versions/3.14.2/lib/libpython3.14.dylib
/Users/zhubinqi/.pyenv/versions/3.14.2/lib/libpython3.14.dylib   ← install name 本身就是绝对路径
```

### 6.2 结论与分发风险（接入前必须解决）

- 本机 pyenv 的 CPython 是 **shared 构建**（`Py_ENABLE_SHARED=1`），所以 pyo3 选择**动态链接** `libpython3.14.dylib`。
- 二进制里 **0 个 `LC_RPATH`**，且该 dylib 的 install name 是**开发机绝对路径**
  → 二进制只在这台机器的 `/Users/zhubinqi/.pyenv/versions/3.14.2/lib/` 存在时能启动。
- **这不是 spike 的失败，是分发布局的必答题**：接入时二选一
  (a) 随应用分发 CPython framework/dylib + `install_name_tool`/rpath 修正；
  (b) 构建期固定发布用解释器（`PYO3_PYTHON`）+ 静态/可重定位链接。
- 构建期解释器发现也是隐式耦合：本机 pyo3-build-config 走 PATH 找到 pyenv `python3` 3.14.2；
  CI/发布机必须显式 `PYO3_PYTHON=/path/to/python3`，否则同一 commit 链到不同 Python。
- 另一个观察：`sys.prefix` = pyenv 3.14.2 → 插件 `import` 会解析开发机 site-packages；
  生产上要给插件包单独的隔离目录/受控 `sys.path`（属 S-20 接入设计，不在本 spike 范围）。

### 6.3 本 spike 未命中的失败模式（但接入时要防）

| 失败模式 | 本机是否命中 | 触发条件 |
|---|---|---|
| `could not find python3` / 头文件缺失 | 未命中（pyenv 有头文件） | CI/容器里没装 dev 包，或 PATH 里没有目标 Python |
| 链接 `-lpython3.14` 失败 | 未命中（pyenv 有 `.dylib`） | 只有静态 `libpython.a` 且未开 `--enable-shared` 的 Python 构建 |
| 运行期 `dyld: Library not loaded` | 未命中（本机路径存在） | 发到用户机器：见 §6.2 |
| 多 Python 版本选错 | 未命中（PATH 只有 pyenv 3.14.2） | 机器上有多个 python3，pyo3 选了非预期版本 |
| abi3 / 跨小版本 ABI | 未测 | 本 spike 绑定 CPython 3.14 具体 ABI，不承诺跨版本 |

## 7. Tier A 接入建议（下一步，不是本 spike 范围）

1. **先做两个决策**（ADR-0023）：`deny.toml` 加 `"Apache-2.0 WITH LLVM-exception"`；
   CPython 运行时分发方案（framework/dylib 随包 or 静态链接）。
2. **依赖门控**：pyo3 必须 optional（feature `python-desktop`）或 `cfg(not(target_os = "ohos"))` 门控，
   否则 Tier B（鸿蒙）交叉编译会被 pyo3 build script 拖死；CI 加一条 ohos `cargo check` 作负控制。
3. **桥接模块**：`matia-plugin` 内新增私有 `python/` 模块（保持 `deny(unsafe_code)`），
   暴露的执行器接口继续走既有 Mock 端口，插件代码只经文档 API（H4 不变）。
4. **线程/预算**：插件钩子跑专用线程，宿主主线程 `py.detach`；用 ADR-0021 的 **200 ms** 桌面预算做超时；
   spike 的 0.07–0.22 s 启动开销说明**解释器要常驻**（应用启动时初始化一次），不能按调用起停。
5. **测试/门禁**：接入 PR 必须在 CI 跑 `cargo deny check licenses`；补一条"嵌入 CPython 执行 1+1/调用函数"
   的集成测试（可选 skipped on ohos），并保留本 spike 作为可复现基线。

## 8. 失败原文汇总（如有）

- 构建/运行：**无失败**。`cargo build`（debug/release）与 `cargo run` 均 exit 0。
- 工具缺失：`cargo deny` → `error: no such command: deny`（因此许可结论是静态比对，见 §4）。
- 实验期失败（**与 pyo3 无关，均为探针自身写错，已修正**）：
  - 宏面探针第一版 `#[pymodule]` 重名：`error: symbol `PyInit_probe_module` is already defined`（写两个 pymodule 探针导致）；
  - `#[classmethod]` 探针漏 import：`error[E0412]: cannot find type `PyType` in this scope`；
  - 修好后 `forbid` 构建通过（§5.2）。这两条留在报告里是为了说明"失败原文"确实被检查过，不是伪造成功。

## 9. 主仓门禁不受影响

- spike 是独立 workspace：`cargo metadata --no-deps` 显示主仓 `workspace_members: 7`，
  `pyo3-spike in members: False`；spike 自己的 `workspace_members` 只有 `pyo3-spike`。
- 主仓门禁脚本扫描面均不包含 `spike/`：`cargo fmt --all --check` / `cargo clippy --workspace` /
  `tools/check-code-rules.py`（`crates/**`）/ `tools/check-dead-code.py`（源码树 `crates/`）/
  `tools/check-standards.py`（只查 docs 与规范族）等。
- 收据：见本任务回报（`bash scripts/worker.sh gate tpyspike` 的 `GREEN commit=... gates=20/20 ... clean`）。

## 10. 复现命令（照抄）

```bash
cd /Users/zhubinqi/Documents/创业项目/matia-wt/tpyspike
export CARGO_TARGET_DIR=/Users/zhubinqi/Documents/创业项目/latex新时代客户端/target/tpyspike

# 构建 + 运行（应看到 PYO3_SPIKE_OK 且 exit 0）
cargo build --manifest-path spike/pyo3/Cargo.toml
cargo run --manifest-path spike/pyo3/Cargo.toml

# 体积 / 依赖 / 许可
ls -lh "$CARGO_TARGET_DIR/debug/pyo3-spike"
cargo tree --manifest-path spike/pyo3/Cargo.toml
cargo metadata --manifest-path spike/pyo3/Cargo.toml --format-version 1 \
  | python3 -c 'import json,sys; [print(p["name"], p["version"], p.get("license")) for p in json.load(sys.stdin)["packages"]]'

# macOS 链接
otool -L "$CARGO_TARGET_DIR/debug/pyo3-spike"
otool -l "$CARGO_TARGET_DIR/debug/pyo3-spike" | grep -c LC_RPATH   # 期望 0

# 门禁（主仓根目录）
cd /Users/zhubinqi/Documents/创业项目/latex新时代客户端
bash scripts/worker.sh gate tpyspike
```

## 11. 未解决风险

1. **许可门未实测**：本机无 cargo-deny；`target-lexicon` 的 LLVM 例外需白名单加行并在 CI 复核。
2. **分发方案未定**：绝对路径动态链接是当前状态，framework/静态方案未验证（含签名/公证/体积）。
3. **GIL 并发/超时/取消未测**：本 spike 单线程一次性调用；200 ms 预算下的行为要接入阶段实测。
4. **Tier B 门控未实测**：pyo3 不能编 ohos 是机制推断，未做交叉编译验证；接入 CI 需加负控制。
5. **Python 版本面窄**：只测 CPython 3.14.2（pyenv shared）；3.12/3.13 与 abi3 未测。
6. **性能面**：只测了启动/构建，未测 Python 调用吞吐、对象往返、内存占用；ADR-0021 的 F3
   （解释器不是瓶颈）来自旧实测，接入后应在本机复测一次。
