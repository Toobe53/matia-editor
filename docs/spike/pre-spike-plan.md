# 开工前 2 周 spike（T0 = 2026-12-11）

> 目的：在投入 14 个月之前，用 2 周验证"自研 shaping + 自研排版"这条架构能不能立住。
> 决策依据：`Matia-开工决策-12条.md` 的 G5（先做 spike）与 H1（四条硬指标）。

## 四条硬指标（全过才算架构可行）

| # | 指标 | 判定方式 | 通过线 |
|---|---|---|---|
| S1 | 读出真实度量 | 用 `skrifa` 读字体，取"永"的 advance，与独立实现对比 | 误差 ≤ 1/1000 pt —— ✅ **2026-12-11 通过**（`Songti.ttc` 测试用；`skrifa` vs `tools/ttf-metrics.py` 结果完全一致，误差 0） |
| S2 | shaping 正确 | 100 个汉字（含标点、中英混排）shape 出字形 ID 序列 | 与 `harfbuzz`（仅作参照，不进产品）比对，字形 ID 一致率 100% |
| S3 | 能排 20 行 | 用真实度量 + 现有 KP 断行，排出 20 行中文并写出 PDF | PDF 能被 `pdftotext` 提取出正确文本 |
| S4 | 与 xelatex 可解释地对比 | 同一段文本分别用 xelatex 与我们的引擎排，比断点 | 差异**每一处都能归因**（连字/度量/标点规则），而不是随机错乱 |

**S4 的判定方法**：一致率不设硬阈值（因为还没做连字），但要求"逐条差异必须有解释"。若出现"无法解释的差异"，视为架构有问题。

## 两周排期

| 天 | 任务 | 产出 |
|---|---|---|
| D1 | 下载三套 OFL 字体入 `assets/fonts/`，写 `FONTS.md` + sha256 | ⚠️ 脚本就绪（`tools/fetch-fonts.sh`），但本机网络屏蔽 github/jsdelivr → 走 npm 镜像中 |
| D2 | 接 `skrifa`，读 hmtx/cmap，打印"永"的 advance | ✅ S1 通过（已提前完成） |
| D3 | 接轮廓（glyf/CFF），把"永"画成 SVG 路径 | 可视化验证 |
| D4–D6 | shaping 骨架：run 切分 + cmap + GPOS kern | S2 通过 |
| D7–D8 | 与 harfbuzz 参照实现对拍 100 字 | S2 定论 |
| D9–D10 | 用真实度量替换 `LATIN_CHAR_NUM/DEN` 常数，重跑 KP | 断行结果改善 |
| D11–D12 | 写一页 PDF（20 行，真实字形位置） | S3 通过 |
| D13 | 与 xelatex 对比，逐条归因 | S4 结论 |
| D14 | 写 spike 报告 + 决定是否进 M1 | 决策 |

## 失败预案

| 失败点 | 动作 |
|---|---|
| `skrifa` API 不满足（拿不到 GPOS 表） | 换 `ttf-parser`（已确认 0.25.1 可用），多 2 天 |
| 思源字体缺 palt/halt 表 | 标点挤压改为"程序化挤压"（不依赖字体特性），记录到 ADR |
| shaping 对不上 harfbuzz | 缩小范围：先只做 cmap + kern，标点挤压延后 |
| 写不出 PDF | 先用 `text` 操作符 + Helvetica 出框架，字形位置再逐步替换 |
