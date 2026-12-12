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
cargo fmt --all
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

不要改 `baselines/`、`docs/verify/` 的条目、任何 workflow、`rust-toolchain.toml`；
不要为了让测试变绿而改断言；不要新增输出形态（M2 前冻结，见架构建议 R4）。
