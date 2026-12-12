# W-EX 文件租约登记

> 协议见 `docs/dev/UNATTENDED-PROTOCOL.md` §3。
> **规则**：改 `module-ownership.md` 里标 W-EX 的 14 个文件之一前，在这里登记。
> 完工改成 `done`。离开忘改 = 下一个 worker 会等你。

| worker | 文件 | 开始 (ISO8601) | 预计完成 | 任务号 | 状态 |
|---|---|---|---|---|---|
| （空） | 当前无活跃租约，14 个 W-EX 全部可开工 | — | — | — | — |
| s1-props | `crates/matia-core/src/doc/mod.rs` | 2026-12-13T00:30+08:00 | — | D-11 | **done**（91d56a1） |
| s1-props | `crates/matia-core/src/layout.rs` | 2026-12-13T00:30+08:00 | — | D-11 | **done**（91d56a1） |
| s2-notdef | `crates/matia-core/src/line/mod.rs` | 2026-12-13T00:30+08:00 | 2026-12-13T02:00+08:00 | D-13 | done |

## 14 个 W-EX 文件（同一时间只许一个 worker）

```
crates/matia-core/src/lib.rs
crates/matia-core/src/geom.rs
crates/matia-core/src/error.rs
crates/matia-core/src/budget.rs
crates/matia-core/src/doc/mod.rs
crates/matia-core/src/layout.rs
crates/matia-core/src/line/mod.rs
crates/matia-core/src/line/kp.rs
crates/matia-core/src/outline.rs
crates/matia-core/src/render/mod.rs
crates/matia-core/src/render/registry.rs
crates/matia-core/tests/contracts.rs
crates/matia-ffi/src/lib.rs
crates/matia-cli/src/main.rs
```
