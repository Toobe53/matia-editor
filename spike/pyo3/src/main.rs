//! T-074 pyo3 可行性 spike：Rust 侧嵌入 CPython 的最小闭环。
//!
//! 独立 crate：不在主仓 workspace 内，不会被主仓的 fmt/clippy/test/gates 扫描到。
//! 跑法（主仓根目录）：
//!
//! ```text
//! CARGO_TARGET_DIR=<repo>/target/tpyspike cargo run --manifest-path spike/pyo3/Cargo.toml
//! ```
//!
//! 验证三件事并断言：
//! 1. 打印 `sys.version`（以及 executable / implementation / SOABI，供报告取证）；
//! 2. 执行 Python 表达式 `1 + 1` 取回 `2`；
//! 3. 在 Python 里定义 `def add(a, b): return a + b`，从 Rust 取回函数对象并调用。
//!
//! 关于 API 名：任务书写的是 `Python::with_gil`，但 pyo3 0.26 已把它重命名为
//! `Python::attach`（pyo3 CHANGELOG 0.26.0 "Rename `Python::with_gil` to
//! `Python::attach`"，PR #5209），0.29.x 里 `with_gil` 已不存在。两者语义相同
//! （取 GIL 后执行闭包），本 spike 用现名 `attach`。
//!
//! `#![deny(unsafe_code)]` 是本 spike 的一个实验项：整个 crate 不写 unsafe，
//! 由 pyo3 安全封装承担 FFI；构建结果写进报告。
#![deny(unsafe_code)]

use pyo3::prelude::*;

const ONE_PLUS_ONE: i64 = 2;
const ADD_LEFT: i64 = 19;
const ADD_RIGHT: i64 = 23;

fn main() {
    match Python::attach(run_spike) {
        Ok(()) => println!("PYO3_SPIKE_OK"),
        Err(err) => {
            eprintln!("PYO3_SPIKE_FAILED: {err:?}");
            std::process::exit(1);
        }
    }
}

fn run_spike(py: Python<'_>) -> PyResult<()> {
    let sys = py.import("sys")?;
    let version: String = sys.getattr("version")?.extract()?;
    let executable: String = sys.getattr("executable")?.extract()?;
    let implementation: String = sys.getattr("implementation")?.getattr("name")?.extract()?;
    let prefix: String = sys.getattr("prefix")?.extract()?;
    let sysconfig = py.import("sysconfig")?;
    let soabi: Option<String> = sysconfig
        .call_method1("get_config_var", ("SOABI",))?
        .extract()?;

    println!("sys.version      = {version}");
    println!("sys.executable   = {executable}");
    println!("sys.prefix       = {prefix}");
    println!("sys.impl.name    = {implementation}");
    println!("sysconfig.SOABI  = {soabi:?}");

    // 1) Rust 侧求值一个 Python 表达式，取回整数。
    let sum: i64 = py.eval(c"1 + 1", None, None)?.extract()?;
    println!("eval(\"1 + 1\")   = {sum}");

    // 2) 在 Python 里定义一个函数，再从 Rust 取回函数对象并调用。
    py.run(c"def add(a, b):\n    return a + b\n", None, None)?;
    let add = py.eval(c"add", None, None)?;
    let called: i64 = add.call1((ADD_LEFT, ADD_RIGHT))?.extract()?;
    println!("add({ADD_LEFT}, {ADD_RIGHT})     = {called}");

    // 3) 断言三者内容，任何一项不符都 exit 1。
    assert_eq!(sum, ONE_PLUS_ONE, "1 + 1 必须等于 2");
    assert_eq!(called, ADD_LEFT + ADD_RIGHT, "add(19, 23) 必须等于 42");
    assert!(!version.trim().is_empty(), "sys.version 不能为空");
    assert!(
        version.starts_with("3."),
        "sys.version 应以 3. 开头：{version}"
    );
    assert_eq!(implementation, "cpython", "期望 CPython 实现");
    assert!(!executable.is_empty(), "sys.executable 不能为空");

    println!("断言全部通过：1+1=2，add({ADD_LEFT}, {ADD_RIGHT})=42，CPython={version}");
    Ok(())
}
