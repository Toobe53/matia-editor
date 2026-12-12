# Matia 开发规范（规范性文档集）

> 本目录是**强制规范**。每条规则都有编号与检查方式，没写编号的"要求"不算规范。
> 用语按 RFC 2119：**MUST**（必须）/ **MUST NOT**（禁止）/ **SHOULD**（应当，偏离需说明）/ **MAY**（可以）。

## 规范族与编号

| 族 | 前缀 | 管什么 | 文件 |
|---|---|---|---|
| API 设计 | `STD-A` | 类型、trait、错误、可见性 | `01-api.md` |
| 排版正确性 | `STD-T` | 断行、度量、坐标、输出保真 | `02-typography.md` |
| 平台与 FFI | `STD-P` | C ABI、并发、鸿蒙、内存 | `03-platform.md` |
| 质量与测试 | `STD-Q` | 门禁、测试层级、可测性 | `04-quality.md` |
| 文档 | `STD-D` | 单一事实源、ADR、版本 | `05-docs.md` |
| 交付 | `STD-R` | 切片、关键路径、范围 | `06-delivery.md` |

## 检查方式（每条规则必须落到其中一种）

| 标记 | 含义 | 谁执行 |
|---|---|---|
| `[G2b]` | 静态规则脚本 `tools/check-code-rules.sh` | CI / 本地 |
| `[G4]` | 单元/集成测试 | CI |
| `[G5]` | 必须验证清单 `docs/verify/` | CI |
| `[G8]` | `matia bench` 预算 | CI（nightly） |
| `[REVIEW]` | 人工评审（PR 模板勾选） | 评审者 |
| `[DOC]` | 文档对齐检查（本目录内部校验） | 评审者 |

**规则**：凡标 `[REVIEW]` 的，必须在 `.github/pull_request_template.md` 里有一条对应的勾选项，
否则视为"说了但没法检查"，**不得进入本规范集**。

## 现有规则总览（自动生成，勿手改）

| 编号 | 等级 | 规则摘要 | 检查 |
|---|---|---|---|
| STD-A01 | MUST NOT | `line/`、`page/` 出现 `f32`/`f64` | G2b R1 |
| STD-A02 | MUST NOT | `core` 非测试代码出现 `unwrap/expect/panic!/println!` | G2b R2 |
| STD-A03 | MUST NOT | 出现 `unsafe`（除审计过的 FFI 模块） | G2b R3 |
| STD-A04 | MUST | 每模块对外只承诺开发文档 §26 表内条目 | REVIEW |
| STD-A05 | MUST | 公开 API 变更写进 CHANGELOG 的 Changed/Removed | REVIEW |
| STD-A06 | MUST NOT | 删除公开类型字段（只能加） | REVIEW |
| STD-T01 | MUST | 渲染器不得自己算设备坐标，只调 `layout::page_point` | G2b R6 |
| STD-T02 | MUST | 同一输入两次生成字节相同（确定性） | G4 e2e |
| STD-T03 | MUST | 三形态字形数一致 | G4 e2e |
| STD-T04 | MUST | 末行 parfillskip 豁免（不得因末行过松而碎行） | G4 |
| STD-Q01 | MUST | 清单条目 = 已实现测试（零缺口） | G5 |
| STD-Q02 | MUST | 改契约前对应契约测试必须绿 | G4 |
| STD-Q03 | MUST | 性能超预算按 bug 处理，不得改阈值 | G8 |
| STD-D01 | MUST | 同一事实只有一个权威文件，其余引用 | DOC |
| STD-D02 | MUST | ADR 具备背景/选项/决定/后果/推翻条件五段 | DOC |
| STD-R01 | MUST | 每 2 周一个可交付切片 | REVIEW |
| STD-R02 | MUST NOT | M2 前新增输出形态或节点类型 | REVIEW |

> 本表随各分册更新；`make std-check` 会校验编号连续性与 PR 模板覆盖。
