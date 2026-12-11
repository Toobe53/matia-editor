# ADR-0013: 用“必须验证清单”取代行覆盖率门 / Verification Checklist over Line Coverage

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：开发文档 §6.2、§7 G5〔ED25〕

## 1. 背景 / Context

行覆盖率是最好刷的指标。项目采用 AI 全写模式（ADR-0008），把行覆盖率设为门，等于训练 AI 写“能变绿但断言为空”的测试。

Line coverage is the easiest metric to game, and we let AI write the tests.

**不在本 ADR 解决**：不涉及集成/E2E 比例（由 §6.1 金字塔控制）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 行覆盖率 85% | 直观 | 可刷、鼓励假测试 |
| B 必须验证清单 | 不可刷、与业务不变量对齐 | 需人维护清单 |
| C 行覆盖 + 变异测试 | 较难刷 | 跑得慢、配置复杂 |

## 3. 决定 / Decision

> **Each module maintains a checklist of invariants; CI fails if any listed test name is missing. Line coverage becomes a trend metric only.**

选 **B**。`docs/verify/<module>.md` 列条目与测试名；`tools/check-verify-list.sh` 校验每条都有同名测试；**条目只增不删**（删条需 ADR）。

## 4. 后果 / Consequences

**正面（Pros）**

- 门槛与真实不变量绑定
- 无法用空断言刷过

**负面（Cons / 我们接受）**

- 清单质量取决于人
- 新增重要行为需同步补清单

**需要监控的信号（Monitor）**

- 清单条目数长期不增长
- 出现“清单里有但测试是空断言”

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

无。

## 6. 如果这条被推翻 / If Revisited

若清单维护成本过高，可自动从测试名生成清单的一半，但删除权仍在人。
