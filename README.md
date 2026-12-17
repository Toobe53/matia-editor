# Matia

> **开发仓库**：`github.com/Toobe53/matia-editor`（private）
> `matia-core` 以 Apache-2.0 开源，其余为商业代码；对外发布走 `bash tools/mirror-core.sh`（ADR-0016）。
> 上手先读 [`AGENTS.md`](AGENTS.md) 与 [`docs/dev/ready-to-develop.md`](docs/dev/ready-to-develop.md)。

> 一个"会自己排版"的文档编辑器：你只管写字，版面由引擎算；同一份文档在电脑、平板、手机上打开，排出来一模一样，导出能直接送印刷厂。

**当前状态**：仓库可编译、可测试，质量门 `make gates`（23 步）可运行。测试数与门禁步数以当日命令输出为准（例如 `grep -rho '#\[test\]' crates --include='*.rs' | wc -l`）；当日实测值见下方"质量门"一节。真实排版在 M1 实现。

---

## 30 秒上手

```bash
cargo build
cargo test --workspace                    # 测试数随代码增长，以当日输出为准
./target/debug/matia-cli build bench/b1-stress-book/book.mta -o out/b1.pdf
./target/debug/matia-cli dump-doc bench/b1-stress-book/book.mta -o out/b1.canonical
./target/debug/matia-cli verify out/b1.canonical --check all
./target/debug/matia-cli lines bench/oracle/sample.txt --width 80 --em 10  # 看断行结果
```

## 本地打包（不经 GitHub Actions）

```bash
make app        # macOS：scripts/package-macos.sh → dist/Matia.app（未签名 ad-hoc）
make app-win    # Windows：ssh matia-win 在真机本地构建（C 盘工具链/缓存）→ dist/Matia-Windows-<stamp>-<sha>.zip
```

Windows 工具链/缓存/仓库/产物放 C 盘 NVMe SSD，D 盘只放 Flutter/Rust 安装包冷归档（实测 D 是 USB 机械盘，解压/编译慢）；一次性和排障说明见
[`packaging/README.md`](packaging/README.md#windows)。Windows 真机本地构建脚本：
`scripts/build-windows-local.ps1`（Windows 侧）/ `scripts/remote-windows-build.sh`（Mac 侧）。

## 质量门

> 数字以当日命令输出为准：`make gates` = **23 步**；测试数 = `grep -rho '#\[test\]' crates --include='*.rs' | wc -l`（2026-12-15 实测 764）。下面是旧的手工分项清单：

```bash
cargo fmt --all --check                                            # G1
cargo clippy --workspace --all-targets -- -D warnings              # G2
cargo deny check licenses advisories bans                          # G3（需先安装 cargo-deny）
cargo test --workspace                                             # G4
bash tools/check-code-rules.sh                                     # G2b 项目自有静态规则
bash tools/check-verify-list.sh                                    # G5 必须验证清单
bash tools/diff-xelatex.sh --self-test                             # G6 链路自测（不需要 TeX）
bash tools/diff-xelatex.sh bench/oracle/plain-latin.tex out/b1.pdf  # G6 真实差分（需 xelatex + poppler）
bash tools/check-baseline.sh                                       # G7 视觉基线（无基线时 SKIP）
./target/debug/matia-cli bench-check out/bench.env                  # G8 性能绝对阈值
```

## 从哪读起

| 目的 | 入口 |
|---|---|
| 今天就开始写代码 | [`AGENTS.md`](AGENTS.md) → [`docs/ai/context.md`](docs/ai/context.md) |
| 全部文档索引 | [`docs/README.md`](docs/README.md) |
| 查旧版需求、立项决策和早期项目简报 | [历史资料与原件校验](archive/2026-12-17/README.md) |
| 交付切片与当前状态 | [`docs/dev/architecture-review-2026-12.md`](docs/dev/architecture-review-2026-12.md) |
| 产品做什么 | [`Matia-产品需求文档-v2.0.md`](Matia-产品需求文档-v2.0.md) |
| 工程怎么跑 | [`Matia-产品开发文档-v1.1.md`](Matia-产品开发文档-v1.1.md) |

## 目录

```
crates/matia-core/        排版引擎（开源 Apache-2.0）
  font / line(+kp) / page / doc / render / verify / geom
crates/matia-presenter/   功能层：命令 230 条、撤销栈、AI patch 事务（闭源）
crates/matia-ffi/         C ABI / NAPI（帧双缓冲 + 显式归还）
crates/matia-cli/         build / dump-doc / verify / bench-check / gates
crates/matia-i18n/        五语言文案（zh-Hans/en/ja/ko/ar）

tools/                    G5–G8 与符号还原脚本
docs/adr/                 13 条架构决策记录
docs/verify/              11 份"必须验证清单"（55 条不变量）
bench/b1-stress-book/     B1 压力书样本（.mta）
bench/oracle/             差分测试语料（.tex）
baselines/                视觉基线（只能人工批准）
docker/visual/            基线固定镜像

.github/workflows/        ci / visual / ohos / fuzz / nightly
```

## 文档

| 文档 | 回答什么 |
|---|---|
| `Matia-产品需求文档-v2.0.md` | 做什么（55 条决策、验收标准） |
| `Matia-产品开发文档-v1.1.md` | 怎么建（35 条工程决策；质量门以 `make gates` 为准） |
| `Matia-ADR-合集.md` | 每个技术选择为什么这么定（13 条） |
| `Matia-开发手册-入门篇.md` | 外行 30 分钟看懂 |
| `Matia-开发手册-日常篇.md` | 每天怎么干活、红了怎么排 |
| `Matia-架构图.md` | 9 张图（Mermaid + ASCII） |
| `Matia-开发规范.md` | 代码怎么写（13 组正/反例） |
| `Matia-架构审计记录.md` | 17 类问题 → 18 条修正的台账 |

## 三条铁律（不可协商）

1. **排版引擎自研**（ADR-0001）
2. **功能只写在 presenter**，壳层只做窗口/输入/系统能力（ADR-0006）
3. **长度用定点整数**，`line/` 与 `page/` 下禁止 `f32`/`f64`（ADR-0002）

## 许可

- `crates/matia-core`：Apache-2.0（开源）
- 其余 crate 与 `shells/`：商业许可，保留所有权利
- 字体：仅使用 OFL/Apache 字体（见 `assets/fonts/`）
