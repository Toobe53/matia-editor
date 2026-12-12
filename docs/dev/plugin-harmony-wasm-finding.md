# 鸿蒙插件：WASM 路线的实测进展（2026-12-12，lead 亲自验）

> 这条文档记录**已实测通过**的部分，避免 N1 的调研重复劳动，也防止后人以"鸿蒙不支持"打发。

## 核心思路

既然实测出"**纯 Rust 能过 ohos 目标、C++ 不能过**"（`harfbuzz_rs` 死于 `inttypes.h not found`，
`harfrust` 11.41s 通过），那把 Python 塞进鸿蒙的唯一路子就是**不依赖目标平台的 C 工具链**。

WASM 正好满足：字节码平台无关，一次编译到处跑；沙箱天然（默认无文件/网络权限）。

```
插件（Python 源码）
   ↓  编译成 wasm32-wasi（在开发机上，不在鸿蒙上）
CPython / RustPython .wasm
   ↓  加载
wasmi（纯 Rust 的 WASM 解释器）
   ↓  cargo check --target aarch64-unknown-linux-ohos ✅
鸿蒙上的 matia-plugin
```

## 已实测通过的部分

### ① `wasmi` 能交叉编译到鸿蒙 —— 这条是整条路的地基

```
$ cargo add wasmi
$ RUSTUP_TOOLCHAIN=1.92.0 cargo check --target aarch64-unknown-linux-ohos
    Checking wasmi_core v2.0.6
    Checking wat v1.264.0
    Checking wasmtest v0.1.0
    Finished dev profile in 52.85s          ← 通过
```

同一个 crate 在本机也能编、能实例化 WASM 模块（API 用 `instantiate_and_start`）。

**为什么选 `wasmi` 而不是 `wasmtime`**：
- `wasmtime` 依赖 cranelift（JIT），体积大（数 MB），且 JIT 在 iOS/鸿蒙上通常被禁（W^X 限制）
- `wasmi` 是解释执行，纯 Rust，体积小，**无 JIT 限制** —— 移动端才走得通
- 代价：解释执行比 JIT 慢 5–10 倍，但插件不是热路径（一次导出跑一次）

### ② 结论：技术路径成立

| 环节 | 状态 |
|---|---|
| WASM 解释器跑在鸿蒙 | ✅ `wasmi` 交叉 check 通过 |
| Python 编译成 wasm | ⏳ N1 在验（RustPython / CPython-wasi / 预编译产物三条路） |
| 纯 Python 包可用 | 预期可用（无原生扩展） |
| numpy 等 C 扩展 | ⏳ N1 在验（关键卡点） |

## 分层方案（待 N1 验证后定稿）

| 层 | 运行时 | 能跑什么库 | 平台 |
|---|---|---|---|
| **A 桌面** | 嵌入 CPython（pyo3） | **全部**（numpy/pandas/openpyxl/任意 PyPI） | Win/mac/Linux |
| **B 移动/鸿蒙** | CPython-wasm in `wasmi` | 纯 Python 包 + 有 wasm 构建的 C 扩展 | 鸿蒙/移动 |
| **C 全平台** | TOML 规则 + Rust 解释器 | 无（声明式） | 全平台 |

**产品要求**：插件 manifest 声明 `platforms` + `runtime`；装到不支持的平台**安装前就拒绝**并说明理由（"这个插件需要 numpy，鸿蒙暂不支持"），不许"装了再崩"。

**易用性设计**（按 D-05）：同一份插件源码，在桌面用 Tier A 跑、在鸿蒙用 Tier B 跑——
**用户不改代码**。差异只在"能不能 import numpy 这类原生扩展"，而这由 manifest 声明、安装器检查。

## 还没验的（N1 的活）

1. Python → wasm 的三条路哪条能出可用产物
2. numpy/pandas 有没有 wasm 版本可用
3. C# 也要上鸿蒙的话，.NET/Mono 的 wasm 路径
4. 体积：一个带纯 Python 标准库的 CPython.wasm 多大（决定能不能接受）
