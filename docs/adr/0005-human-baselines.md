# ADR-0005: 视觉基线只能人工批准 / Baselines Require Human Sign-off

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：开发文档 §6.4、§7 G7〔ED07〕〔ED26〕

## 1. 背景 / Context

项目采用“AI 全面写代码、不追溯作者”的模式（ADR-0008）。若 AI 也能修改视觉回归的基准图，它就获得了一种能力：**把排歪的版面“重拍快照”变成正确**。这道门必须由人守。

If AI can rewrite the golden images, it can bless its own regressions.

**不在本 ADR 解决**：不涉及单元测试断言（由 G5 验证清单与 review 守）；不涉及文本内容比对。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 基线只能人工批准 | 无法被绕过 | 每天花 5–10 分钟看图 |
| B AI 可改基线但必须贴 diff | 省事 | AI 常“忘了贴”，监督成本转嫁给自己 |
| C 不做快照只做数值断言 | 简单 | 版面“难看”无法被测试发现 |

## 3. 决定 / Decision

> **Only a human can bless baselines. CI verifies the baseline manifest hash; any change outside the approved flow fails the build.**

选 **A**。`baselines/` 只能由 `tools/bless-baseline.sh`（需人工输入 `yes`）修改，改完必须同步更新 `MANIFEST.sha256`；CI 在固定 Docker 镜像内 `sha256sum -c` 校验，未走流程的改动直接失败。

## 4. 后果 / Consequences

**正面（Pros）**

- 版面回归无法被作弊
- 基线变更本身成为一次 review

**负面（Cons / 我们接受）**

- 每次有意改动版式都要人工看图并重批
- 跨平台差异需靠 Docker 消除（〔ED26〕）

**需要监控的信号（Monitor）**

- 某次 PR 同时改了代码与基线 → 重点复核
- 基线变更频率突然升高 → 说明引擎不稳定

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

基线由 `docker/visual/Dockerfile` 内的 poppler / 字体版本决定；镜像 tag 记录在 `baselines/MANIFEST.sha256` 首行。

## 6. 如果这条被推翻 / If Revisited

若人工看图成为瓶颈（每周 > 1 小时），可引入“只对变化页抽检”的抽样策略，但**批准权仍在人**。
