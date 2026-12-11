# ADR-0009: 放弃 panic=abort，改 unwind + 分离调试符号 / Drop panic=abort

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：开发文档 §19〔ED18〕〔ED33〕；PRD §23.2、§25.7

## 1. 背景 / Context

v1.0 的 `panic = "abort"` 与 PRD 两条承诺直接冲突：崩溃后要能恢复到 30 秒内、崩溃日志要含调用栈。abort 会立即杀进程，两条都做不到。

`panic=abort` kills the process before autosave and makes stack traces impossible.

**不在本 ADR 解决**：不涉及 core dump 策略（桌面端可选开启，规范另定）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 保持 abort | 包小、性能好 | 无法救内容、无栈 |
| B unwind + split-debuginfo | 可捕获、可还原栈 | 包大 5–15MB |
| C abort + 后台快照线程 | 包最小 | 多一套并发快照机制 |

## 3. 决定 / Decision

> **panic = "unwind"; ship stripped binaries but archive split debug symbols per release.**

选 **B**。`[profile.release]` 用 `panic="unwind"`、`debug="line-tables-only"`、`strip="none"`；构建后 `objcopy --only-keep-debug` 生成 `.debug`，符号归档到私有存储（开发文档 §19.4）。

## 4. 后果 / Consequences

**正面（Pros）**

- 能写 autosave、能捕获栈
- 单条命令失败不拖垮应用

**负面（Cons / 我们接受）**

- 发布包变大
- 符号归档丢失则栈只剩地址

**需要监控的信号（Monitor）**

- 符号归档缺失或超过保留期
- `MT-7002 命令执行出错` 频率

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

`rust-toolchain.toml` 的 `1.92.0`；符号命名 `matia-vX.Y.Z-<target>.debug`。

## 6. 如果这条被推翻 / If Revisited

若包体积成为分发障碍，可对移动端单独用 abort + 更激进快照（仍在评估）。
