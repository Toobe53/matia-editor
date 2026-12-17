# 文档索引（先读这个）

> 面向"接手这个项目的人"。按你的目的选入口，不要从头读。

## 按目的导航

| 你想…… | 读这份 | 行数级 |
|---|---|---|
| **今天就开始写代码** | [`AGENTS.md`](../AGENTS.md) → [`docs/ai/context.md`](ai/context.md) | 短 |
| 知道这个产品给谁用、做什么 | [`Matia-产品需求文档-v2.0.md`](../Matia-产品需求文档-v2.0.md) | 1.7k |
| 知道工程怎么跑、质量门、里程碑 | [`Matia-产品开发文档-v1.1.md`](../Matia-产品开发文档-v1.1.md) | 1.3k |
| 知道某个技术选择为什么这么定 | [`docs/adr/`](adr/)（16 条，每条 50 行） | 800 |
| 查某个专题规格 | [`docs/dev/`](dev/)：坐标契约 / 双版式 / 四类输出契约 / 基准机 | 500 |
| 知道"什么算做完了" | [`docs/verify/`](verify/)（11 份、65 条不变量） | 400 |
| 看架构图 | [`Matia-架构图.md`](../Matia-架构图.md)（9 张，Mermaid + ASCII） | 360 |
| 看交付切片与当前状态 | [`docs/dev/architecture-review-2026-12.md`](dev/architecture-review-2026-12.md) | 200 |
| 看代码规范 | [`Matia-开发规范.md`](../Matia-开发规范.md)（13 组正反例） | 460 |
| 看所有决策的来龙去脉 | [`Matia-开工决策台账.md`](../Matia-开工决策台账.md)（32 条 G/H/I/K/L/M/N） | 170 |
| 查 v1.0 需求、38 条立项决策和早期交付记录 | [历史资料与原件校验](../archive/2026-12-17/README.md) | 8 组 |
| **查错误码含义** | 开发文档 §28 + `crates/matia-core/src/error.rs` | — |
| **查性能上限** | 开发文档 §29 + `crates/matia-core/src/budget.rs` | — |
| **查某文件的兼容版本** | 开发文档 §30 版本矩阵 | — |
| **加一种导出/节点** | 开发文档 §27 扩展点规则 | — |

## 新机器三步

```bash
bash scripts/bootstrap.sh   # 装工具链 → 校验字体 → 构建 → 跑门 → 出样张
make gates                  # 以后每次改完跑这个
make sample                 # 出样张，肉眼看版面
```

## 三条铁律（违反即失败）

1. **排版引擎自研**（ADR-0001）——不许套壳 TeX/Typst
2. **功能只写在 presenter**（ADR-0006）——壳层只做窗口/输入/系统能力
3. **长度一律定点整数**（ADR-0002）——`line/`、`page/` 禁 `f32/f64`

## 文档之间谁说了算

| 主题 | 唯一权威 |
|---|---|
| 导出矩阵 / 四类输出契约 | [`docs/dev/output-matrix.md`](dev/output-matrix.md) |
| 坐标转换 | [`docs/dev/coordinate-contract.md`](dev/coordinate-contract.md) |
| 编辑区命中/选区/光标/IME/增量重排（D-07 方案 A） | [`docs/dev/editing-layer-spec.md`](dev/editing-layer-spec.md) |
| 讲义/演示两版参数 | [`docs/dev/dual-layout.md`](dev/dual-layout.md) |
| `.mta` 格式 | [`docs/mta-spec.md`](mta-spec.md) |
| 质量门定义 | [`Matia-产品开发文档-v1.1.md`](../Matia-产品开发文档-v1.1.md) §7 |
| 某技术决策的原因 | `docs/adr/` |
| 验收判据 | `docs/verify/` |
