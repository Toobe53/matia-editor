# AGENTS.md — 给 AI 协作者的上下文包

> 本文件是**唯一入口**。开工前先读本文件，再按需读 `docs/ai/context.md`。

## 你是谁、在什么项目里

Matia：一个自研排版引擎的中文文档编辑器（Rust + egui + 鸿蒙）。
**排版引擎不许套壳**（ADR-0001）；**功能只写在 presenter**（ADR-0006）；**长度一律定点整数**（ADR-0002）。

## 三条硬禁令（违反即失败）

| 禁令 | 检查 |
|---|---|
| `core` 非测试代码出现 `unwrap/expect/panic!/println!` | G2b R2 |
| `line/`、`page/` 出现 `f32/f64` | G2b R1 |
| `render/` 里自己写 `h - y`（应调 `layout::page_point`） | G2b R6 |

## 改完必须跑（顺序固定）

```bash
cargo fmt --all --check        # 只查不写：`cargo fmt --all` 会重排别人未提交的文件
cargo clippy --workspace --all-targets -- -D warnings
bash tools/check-code-rules.sh
cargo test --workspace
bash tools/check-verify-list.sh
bash scripts/sample.sh          # 出样张，肉眼确认版面没坏
```

## 五个必答（写在 PR 描述里）

1. 改了哪个不变量？ 2. 哪个测试证明它？ 3. 基线/样张是否需要变？ 4. 性能是否劣化？ 5. 是否需要 ADR？

## 文档地图

`Matia-产品需求文档-v2.0.md`（做什么）· `Matia-产品开发文档-v1.1.md`（怎么建）
`docs/adr/`（为什么）· `docs/dev/`（坐标/双版式/输出契约等专题）· `docs/verify/`（不变量清单）

## 禁止

**默认不改**：`baselines/`、`rust-toolchain.toml`、`deny.toml`。

**改之前必须在 PR 里写明理由**（这三类会影响所有人和 CI）：
- `docs/verify/*.verify.md` 加条目 → 必须同时加测试并跑 `bash tools/check-verify-manifest.sh --bless`
- `.github/workflows/*` → 必须说明为什么本地 `make gates` 覆盖不到
- `tools/` 下的门禁脚本 → 必须配一条"负控制"（故意造违规，证明它真能红）

**并行开发时**（多人/多 agent 同树）：
- 只用自己的 `CARGO_TARGET_DIR=target/<你的名字>`，避免抢 `target/` 排他锁
- 只对自己独占区跑 `rustfmt <具体文件>`；**不要**跑 `cargo fmt --all`（它写别人的文件）
- 报"绿"时必须绑定 commit：`git rev-parse --short HEAD` + `make gates` 输出一起贴

**永远不要**：为了让测试变绿而改断言或放宽阈值（改阈值需 ADR，见 `docs/adr/0012`）；
不要新增输出形态或文档节点类型（M2 前冻结，见开发文档 §25）。
