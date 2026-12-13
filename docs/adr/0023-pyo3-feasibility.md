# ADR-0023：桌面 Tier A 用 pyo3 嵌入 CPython——可行性结论与接入边界

- **状态 / Status**：**草案（Proposed）**——2026-12-13 T-074 spike 实测完成，待 D-21 / S-20 决策人复核后转 Accepted
- **关联**：ADR-0019（插件引擎）、ADR-0021（按平台分档运行时：桌面 Tier A = CPython，鸿蒙 Tier B = pure-Python-on-wasm）、S-20、T-074
- **证据**：`spike/pyo3/`（独立 crate，不在 workspace 生产面）+ `docs/dev/pyo3-spike-report.md`（全部命令与原始输出）
- **不改变**：H4（插件只能经文档 API，不给 `&mut Tree`/节点指针）；依赖方向（`matia-plugin → {core, presenter}`，presenter 不依赖 plugin）；Tier B 不用 CPython

## 1. 背景 / Context

ADR-0021 已决定"每平台换运行时"：桌面走 CPython（Tier A），鸿蒙走 RustPython-on-wasm（Tier B），
真实运行时都还没接（S-20）。桌面侧的技术路径是 **pyo3 把 CPython 嵌进 Rust 宿主**——它是 Tier A 的
前提，但一直没有实测证据回答五个问题：

1. 能不能编、能不能在 macOS 上链到 Python 并跑起来？
2. 依赖面多大、许可能不能过仓库的 `deny.toml` 白名单？
3. 仓库"默认禁止 unsafe"（`#![deny(unsafe_code)]`，6 个生产 crate 已开）与 pyo3 宏/FFI 是否冲突？
4. 构建时长、二进制体积、target 占用的量级？
5. 分发时对 Python 运行时的耦合有多深？

T-074 在 `spike/pyo3/` 建了最小独立 crate 实测上述五项（D-21/S-20 已批准半天验证窗口）。
**结论先行：桌面 Tier A 用 pyo3 可行，本地全链路绿；但接入生产前必须先解决两条前提——
许可白名单加一行（`target-lexicon` 的 LLVM 例外）、CPython 运行时随应用分发（不能依赖开发机 pyenv）。**

## 2. 选项 / Options

| 方案 | 构建 | 许可 | unsafe 面 | 分发 | 结论 |
|---|---|---|---|---|---|
| **A. pyo3 嵌入 CPython**（spike 实测） | 14 依赖，release 42.7s | 全部 permissive；1 项需白名单加行 | 业务代码可保持 `deny(unsafe_code)` | 必须随应用带 CPython | **建议**（数据见 §4 / 报告） |
| **B. 子进程 Python + IPC** | 无 FFI 依赖 | 无新增 | 无 | 仍要带 CPython，但可隔离 | 备选：崩溃隔离/降级路径；进程生命周期 + 管道协议 + 每次调用 IPC 成本，插件访问文档 API 还要再设计一层 RPC 镜像 |
| **C. RustPython（纯 Rust 解释器）** | 纯 Rust 可交叉 | 宽松 | 无 | 无 Python 运行时 | **不选**：C 扩展（numpy 等）机制性不可用，与 Tier A"尽量支持 Python 库"的目标冲突（ADR-0021 §6 的 F1 实测亦已否定 wasm 侧的 numpy） |
| **D. 不接，保持 Mock/端口层** | 零成本 | — | — | — | 阻止 S-20 验收，插件引擎停在骨架 |

选 A 的关键：Tier A 的价值就是"桌面能用完整 Python 生态（含 C 扩展）"，只有嵌入 CPython 能同时满足
"原生速度 + C 扩展 + 不走 IPC"；B 保留为隔离/降级方案，C 的能力上限已被 ADR-0021 的实测排除。

## 3. 决定 / Decision（建议）

**接 A，但按下述边界接**（本 ADR 是草案，落地以 S-20 计划的接入 PR 为准）：

1. **版本与依赖位置**：pyo3 **0.29.3**（任务口径"与 rustc 1.92 兼容的最新 0.2x"，MSRV 1.83）。
   crates.io 当前最新为 0.30.1（MSRV 1.85，同样兼容 1.92），API 同为 `Python::attach` 世代；
   接入时以 `Cargo.lock` 钉死并重跑一次 spike 数据即可。依赖只进 `matia-plugin`，
   不得进 `matia-core`/`matia-presenter`/`matia-cli`。
   **pyo3 必须走 optional feature（如 `python-desktop`）或 `cfg(not(target_os = "ohos"))` 门控**：
   Tier B 的 ohos 交叉编译不能拉 pyo3（其 build script 需要目标平台的 Python 配置），
   否则桌面/鸿蒙共用 `matia-plugin` 时鸿蒙交叉编译会被拖死；默认构建不得拉入 pyo3。
2. **API 墓代**：任务书写的 `Python::with_gil` 在 pyo3 0.26 已重命名为 `Python::attach`
   （CHANGELOG 0.26.0，PR #5209），0.29.x 里 `with_gil` 已不存在；spike 用 `attach`（语义相同：
   取 GIL 后执行闭包）。**别照抄旧文档/tutorial 里的 `with_gil`。**
3. **unsafe 边界**：spike crate 根 `#![deny(unsafe_code)]` 构建通过（纯嵌入调用）；
   在等价副本上把宏面扩到 `#[pyfunction]` / `#[pyclass]` / `#[pymethods]` / `#[pymodule]` /
   `__traverse__` / `__clear__` 后，`#![forbid(unsafe_code)]` 仍通过；负控制（故意 `unsafe {}`）
   报 `error: usage of an `unsafe` block`，证明 lint 确实开着。→ **生产建议：桥接模块保持
   crate 根的 `deny(unsafe_code)`；只有必须直接调 `pyo3::ffi` 的地方，在该模块内 `#[allow(unsafe_code)]`。
   crate 根不要改 `forbid`——`forbid` 会压掉内层 `allow`，将来真要 ffi 就得拆 crate。**
4. **许可**：14 个依赖里 13 个直接落在 `deny.toml` 的 `[licenses].allow` 白名单内；
   唯一例外是 `target-lexicon 0.13.6`（`pyo3-build-config` 的 build-dependency），
   许可为 `Apache-2.0 WITH LLVM-exception`。**接入前需在 `deny.toml` 的 allow 列表加
   `"Apache-2.0 WITH LLVM-exception"`**（按仓库规矩"默认不改 deny.toml"，该项改动需独立 PR 并引用本 ADR）。
   本机 `cargo deny` 不可用（`error: no such command: deny`），上述结论由 `cargo metadata` 的
   license 字段比对得出；CI 上必须用 `cargo deny check licenses` 复核。
5. **打包（硬前提）**：本机实测二进制**动态链接**开发机 pyenv 的
   `libpython3.14.dylib`，且是**绝对 install path、0 个 `LC_RPATH`**——离开该路径就跑不起来。
   接入必须二选一：(a) 随应用分发 CPython framework/dylib，并用 `install_name_tool`/rpath 修正加载路径；
   (b) 构建期用 `PYO3_PYTHON` 固定发布用解释器，走静态/可重定位链接。**这是 S-20 的验收项，不是可选优化。**
6. **线程与超时**：GIL 是进程级全局锁。插件钩子必须在专用线程执行、宿主主线程 `detach`；
   ADR-0021 的桌面钩子预算 **200 ms** 作为超时阈值。本 spike 只做单线程一次性调用，
   **并发/超时/取消未测**，列为接入阶段的实测项。

## 4. 后果 / Consequences

### 4.1 实测数字（完整原文见 `docs/dev/pyo3-spike-report.md`）

| 指标 | 实测值 | 条件 |
|---|---|---|
| 工具链 | rustc / cargo **1.92.0** | 主仓 `rust-toolchain.toml` 钉死 |
| pyo3 | **0.29.3**（`auto-initialize`） | 任务口径最新 0.2x；MSRV 1.83 |
| CPython | **3.14.2**（pyenv，shared `libpython3.14.dylib`，SOABI `cpython-314-darwin`） | 本机 `python3` |
| debug 冷构建 | **64.39 s**（`Finished dev ... in 1m 04s`） | 含首次下载；增量 no-op 0.04 s |
| release 构建 | **42.72 s**（`Finished release ... in 42.59s`） | 默认 release profile（非仓库 lto 配置） |
| 二进制体积 | debug **825,304 B**（806 KiB）；release **489,568 B**（478 KiB） | Mach-O arm64 |
| 依赖数 | **14**（`Cargo.lock`；macOS 实际编译 13，`portable-atomic` 为其它平台条件依赖） | 直连依赖仅 pyo3 1 个 |
| 构建占用 | debug-only **92 MB**；debug+release **158 MB**（target 目录） | 未含主仓产物 |
| 运行 | `cargo run` exit 0，`sys.version`=3.14.2，`1+1`→2，`add(19,23)`→42 | macOS arm64，本地 pyenv |
| 启动开销 | debug 0.07–0.08 s / release 0.10–0.22 s | 含 import sys/sysconfig；非最小化基准 |
| 许可 | 13/14 直接命中白名单；`target-lexicon` 需加一行 LLVM 例外 | `cargo-deny` 本机不可用，按 metadata 比对 |

### 4.2 正面

- **能编、能链、能跑**：macOS arm64 + Python 3.14 全程绿，嵌入闭环（版本、表达式求值、定义并调用函数）一次通过。
- **依赖面比预期小**：14 个包，全部 permissive；旧版 pyo3 常见的 `parking_lot`/`indoc`/`unindent`
  在 0.29.3 的依赖树里**已不存在**（只剩 `target-lexicon` 一个 build-dep 许可例外）。
- **unsafe 边界干净**：业务代码可以保持仓库既有的 `deny(unsafe_code)`，pyo3 宏不污染业务 crate；
  只有直接碰 `pyo3::ffi` 才需要局部例外，范围可控。
- **生态价值**：C 扩展（numpy 等）可用——这是 Tier A 与 Tier B（纯 Python-on-wasm）的本质差别。

### 4.3 负面 / 风险（接入前必须处理）

- **分发必须带 CPython**：体积、签名/公证、Python 版本与 C 扩展 ABI 绑定（3.14 编的扩展不能给 3.12 用）；
  当前实测的绝对路径链接是**不可分发**状态。
- **构建环境耦合**：pyo3 构建期要发现解释器（本机靠 pyenv `python3`），CI/发布机必须显式固定 `PYO3_PYTHON`，
  否则同一 commit 在不同机器上链到不同 Python。
- **Tier B 构建污染**：pyo3 若未做 feature/target 门控，ohos 交叉编译会在 pyo3 build script 处失败
  （机制上必然，本 spike 未实测）；接入时必须门控，并在 CI 保留 ohos `cargo check` 作为负控制。
- **GIL**：插件调用串行化；钩子预算（200 ms）下的超时/取消/死锁需要专门设计，本 spike 未测。
- **许可门**：`deny.toml` 是一行改动，但按仓库约定需独立 PR/ADR 依据，不能顺手改。
- **版本漂移**：pyo3 跨小版本的 API 改名已发生一次（`with_gil`→`attach`，0.26），升级要有测试兜底。

### 4.4 失败模式清单（本 spike 的命中情况）

| 失败模式 | 是否命中 | 说明 / 应对 |
|---|---|---|
| 找不到 Python / 头文件 | 未命中 | 本机 pyo3-build-config 找到 pyenv 3.14.2；CI 需固定 `PYO3_PYTHON` |
| `libpython` 动态链接路径失效 | **风险已观察**（未触发失败） | 绝对路径 + 0 rpath；打包时必须修正 |
| 许可门红 | 未命中本地（无法跑 cargo-deny） | 预计 `target-lexicon` 需白名单加一行；CI 复核 |
| pyo3 宏触发 unsafe_code 门 | 未命中 | `deny` 与 `forbid` 均通过；负控制证明 lint 有效 |
| 多 Python 版本 / abi3 | 未测 | 本 spike 只测 CPython 3.14.2 具体 ABI；打包方案定了再测 |
| GIL 死锁 / 主线程卡顿 / 超时 | 未测 | 单线程一次性调用；接入阶段用 200 ms 预算实测 |

## 5. 推翻条件 / Reversal conditions

- **打包不可行**：若"随应用分发 CPython + 签名/公证"在发布链路里做不成，或体积预算不可接受
  → 退回 B（子进程 IPC）或重新评估 C。
- **构建环境不可复现**：CI/发布机无法稳定提供固定 CPython（`PYO3_PYTHON`/头文件/动态库）
  → 暂停接入，先修构建链路。
- **许可例外不被批准**：`deny.toml` 不能加 `Apache-2.0 WITH LLVM-exception`
  → 不接（或等 pyo3 去掉 `target-lexicon` 依赖）。
- **GIL 实测过不了预算**：200 ms 钩子预算下超时/取消不可控 → 改 B 子进程，或按 ADR-0021 调整 ABI 粒度。
- **pyo3 再次 breaking 且迁移成本失控**：以接入时锁定的版本为准，升级走独立 PR；必要时换 B。

## 附录：分发方案选项（2026-12-13，供决策）

> 性质：**决策材料，不改变本 ADR 的 Status（Proposed）/ Decision（§3）/ Consequences（§4）原文**。
> 本附录只把“CPython 运行时如何随应用分发”的候选方案与六个评估维度摊开，供决策人拍板；
> 完整论证（本机参考体积、平台差异、熔断条件）见 `progress/待你拍板-插件运行时分发方案.md`。

| 方案 | 做法一句话 | 体积增量 | 构建复杂度 | 许可风险 | 平台支持 | 打包/签名风险 | GIL/200 ms |
|---|---|---|---|---|---|---|---|
| **a. 随包 CPython**（推荐） | framework/dylib + rpath/`@loader_path`/`$ORIGIN`，构建期固定 `PYO3_PYTHON` | 嵌入层 spike release 二进制 **478 KiB**（§4.1 实测）；CPython 运行时**未实测**（§4.1/§4.3 的绝对路径现状即缺口） | 中（三平台各一套 CPython + 路径规则） | 低（PSF-2.0 可再分发，附 LICENSE；`target-lexicon` 一行白名单例外另算） | mac/win/linux 全 | 中高（macOS 嵌套 framework 签名+公证、Windows Authenticode） | 需专用线程/进程 + 超时；未测 |
| b. 静态链接 CPython | `--enable-static` 的 `libpython.a` 静态链入 + 仍带标准库 | 更大且标准库仍要带（未实测） | 高（static 构建；Windows 官方不支持静态嵌入） | 低（同 a） | 差（Windows 基本不可行） | 中 | 同 a |
| c. 依赖系统 Python | 启动时找用户机器 `python3`，不打包 | 0 | 低（仅开发期） | 无 | 不可控（版本/ABI/发行版各异） | 无（成本转嫁用户） | 同 a |
| d. 先发 Mock（延后） | 保持现状端口层，v1 插件不执行，Tier A 排 M2 | 0 | 0 | 0 | 全平台 | 无 | 无 GIL |

**摘要**：

- **a 是唯一同时满足“C 扩展可用 + 不要求用户装 Python + 三平台”的方案**，也是 §3.5 点名的 (a) 路径；
  §4.1 实测的“绝对路径动态链接、0 个 `LC_RPATH`”（§4.3 记为分发风险）正是本附录要解决的缺口。
- **b 不推荐**（Windows 官方不支持静态嵌入，构建复杂度换不到实质收益）；**c 只用于开发/内部版**；
  **d 是打包/签名流程不可控时的退路**（代价：v1 标准 7 保持部分达成）。
- **建议**：选 a，但先做 3–5 天“三平台可分发安装包”打包 spike；任一平台做不出或体积不可接受 → 回退 d。
- **分发方式与进程模型解耦**：D-20 已定“桌面进程隔离”，a/b/c 均可让插件跑在独立 worker 子进程内；
  §2 的“B. 子进程 Python + IPC”可作为崩溃隔离/降级兜底，与 a 并存。
- **正式接 Tier A 前必须解决**（§3.5/§3.6 + `worker-requests.md` R-31）：分发、`deny.toml` 的
  `"Apache-2.0 WITH LLVM-exception"` 例外、GIL 并发/超时（200 ms 预算）、Tier B（pyo3）门控；
  另有 CPython 版本面、签名/公证、Windows/Linux 未测。
