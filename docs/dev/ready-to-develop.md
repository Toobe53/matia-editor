# 开发就绪检查表（每次交接 / 换机器都走一遍）

> 目标：**任何人在任何机器上，15 分钟内到"能改代码 + 能验证"的状态。**
> 全部勾上才算"可随时开发"。

## 一、环境（一次性）

- [ ] `rustc --version` = **1.92.0**（由 `rust-toolchain.toml` 固定，勿手改）
- [ ] `cargo build --workspace` 退出码 0
- [ ] `bash scripts/bootstrap.sh` 完整跑通（工具链 → 字体校验 → 构建 → 九道门 → 样张）
- [ ] `make gates` 退出码 0（12 道门全绿）
- [ ] `make sample` 产出 `out/sample/{lesson.pdf,lesson.svg,lesson.html,page-1.png}`
- [ ] `pdftotext out/sample/lesson.pdf -` 能读出中文（PDF 文本层活着）
- [ ] `pdftoppm` 能把 PDF 转 PNG（看版面用）

## 二、每日循环

```bash
# 改代码
cargo test -p matia-core          # 先跑受影响 crate（秒级）
make gates                        # 全量 12 道门（约 10 秒）
make sample                       # 出样张，肉眼确认版面
```

三个必看数字：
- `cargo test --workspace -- --list | grep -c ': test$'` → 当前 **128**
- `bash tools/check-verify-list.sh` → 清单 **115** 条、缺失 0
- `make gates` 末尾 → 无 ❌

## 三、开工前必读（按顺序，共约 30 分钟）

1. `AGENTS.md`（三条硬禁令 + 必跑命令）
2. `docs/ai/context.md`（模块地图 + 5 个已知坑）
3. `Matia-产品开发文档-v1.1.md` §26 模块契约表 + §32 接口稳定性
4. `docs/dev/standards/00-index.md`（85 条规范的总览）
5. `docs/tech-debt.md`（19 条已知债务，别踩）

## 四、当前可开工的第一个任务

**TD-09：撤销栈内存**（`docs/tech-debt.md`）——平台专家实测每步 9.22MB，
移动端打 30 字必 OOM。修法与验收判据都已写在台账里。

之后的顺序见 `docs/dev/architecture-review-2026-12.md` §二（交付切片 S1–S5）与
`Matia-产品开发文档-v1.1.md` §21。

## 五、安全与合规

- 仓库**包含商业代码**（`matia-presenter`/`matia-ffi`/`matia-cli`），默认 **private**。
- `matia-core` 以 Apache-2.0 开源；对外发布走 `bash tools/mirror-core.sh`（默认 dry-run，43 文件白名单 + 泄漏检查）。
- 提交前 `git status` 必须是干净的；不要提交 `out/`、`target/`、`__pycache__`、密钥。
- DCO：外部 PR 必须带 `Signed-off-by`（`git commit -s`），CI 有 dco 检查。

## 六、出问题时

| 症状 | 先看 |
|---|---|
| 编译不过 | `rust-toolchain.toml` 版本、`cargo clean` 后重试 |
| 字体缺失 | `bash tools/fetch-fonts.sh`（网络受限时见脚本头部 npm 镜像方案） |
| 版面不对 | `make sample` 出图对比；`MATIA_DEBUG=1` 看断行 |
| 门禁红 | 红的那道门自带修法提示；**不要调阈值** |
| 不确定要不要 ADR | 改了跨模块契约、改了阈值、改了格式 → 要 |
