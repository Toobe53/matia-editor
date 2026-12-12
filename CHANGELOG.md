# 变更日志（Changelog）

格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)；版本号遵循语义化版本。

## [Unreleased]

### Added
- **统一错误模型** `error.rs`：MT-1xxx…5xxx 编号，只增不改，`detail` 不含文档内容
- **性能预算** `budget.rs`：5 项绝对上限（100 页 3s / 单页 30ms / 单段 1ms / 增量 16ms / 导出 10s）
- **导出器注册表** `render::registry`：`Exporter` trait + `Capabilities`，能力缺口在导出前报错
- **演示版排版** `layout_slides`：一块一屏，`matia typeset --deck` 出 960×540pt 6 页
- 开发文档升 **v1.3**：§26 模块契约表 / §27 扩展点 / §28 错误码 / §29 性能预算 / §30 版本矩阵 / §31 增量重排 / §32 接口稳定性
- **四类输出契约**（`docs/dev/output-matrix.md`）：演示 `.mdeck` / 文档 / 表格数据 `.xlsx`+`.csv` / 交互层
- **ADR-0016**：`.mdeck` 是单向发布包（source.json 哈希绑定），不是第二种可编辑源
- **坐标契约**（`docs/dev/coordinate-contract.md`）+ `layout::page_point()`，G2b 新增 R6 规则
- **双版式参数**（`docs/dev/dual-layout.md`）：16:9 / 4:3 / A4L / iPad / custom，24pt，一块一屏，各自重排
- **`.mta` v3**：节点增加 `text`，支持 v1–v3 读取与 v2 自动迁移
- **交付切片**（S1–S5）与**架构评审**（`docs/dev/architecture-review-2026-12.md`，M1–M7）
- **开发体验**：`scripts/sample.sh` / `scripts/bootstrap.sh` / `Makefile` / `AGENTS.md` / `docs/ai/context.md`
- **端到端成品测试** 4 条（三形态同源 / PDF 合法 / HTML 自包含 / 确定性）
- 首个第三方依赖 `skrifa 0.50`（只读 OpenType 表，不做 shaping）
- 字体资产：思源宋体 SC + 思源黑体 SC（OFL-1.1，Git LFS 管理，SHA256SUMS 校验）
- `tools/font_probe`（example）：读真实字形度量；`tools/ttf-metrics.py`：独立的第二实现，用于交叉验证
- `tools/fetch-fonts.sh`：多源拉取字体（github → jsdelivr → npm 镜像提示），快速失败
- 整数版 Knuth-Plass 断行（`crates/matia-core/src/line/kp.rs`），含逐级宽容度与应急断行
- `matia lines` 子命令：直接观察断行结果与 badness
- G2b 静态规则门：禁 `f64`（line/page）、禁 `unwrap/expect/panic!/println!`（core）、禁 `unsafe`、禁裸 `Box::leak`
- 差分测试链路（`tools/diff-xelatex.sh`，含 `--self-test`）与语料说明 `bench/oracle/README.md`
- 13 条 ADR、开发手册（入门/日常）、架构图（Mermaid + ASCII）、开发规范（13 组正反例）

### Changed
- `panic` 策略：`abort` → `unwind` + 分离调试符号（ADR-0009）
- FFI 帧协议：全局静态量 → 按 handle 隔离（ADR-0010）
- 命令表从"每次调用泄漏"改为 `OnceLock` 单次初始化

### Fixed
- zip 解析器在畸形输入上 panic（20 处裸索引）
- 文档反序列化静默丢字段（父下标非法时变根节点）
- `undo` 语义错误（弹出后又压回，等于没有撤销）
- PDF 输出含非 ASCII 字节且每次导出字节不同（破坏确定性）

## [0.1.0] - 2026-12-11

### Added
- 仓库骨架：5 个 crate + 55 个测试 + 8 道质量门 + 5 个 CI 工作流
