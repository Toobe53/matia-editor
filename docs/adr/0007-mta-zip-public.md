# ADR-0007: .mta 是 zip 且规范公开 / .mta Is a Zip, Spec Is Public

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：PRD 铁律 5〔D26〕〔D32〕；开发文档 §11

## 1. 背景 / Context

文档格式决定用户是否被锁死。机构采购的第一个问题通常是“数据能不能带走”。同时，格式公开能让人帮你写导入导出。

A closed format buys lock-in and loses institutional trust.

**不在本 ADR 解决**：不涉及加密实现（可选 AES-256-GCM 包整个 zip，规范里写清）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 私有二进制格式 | 性能最好、防逆向 | 机构不信任、无生态 |
| B zip + JSON + 公开规范 | 可直接 unzip 查看、可第三方读写 | 文件较大、易被解析 |
| C SQLite 容器 | 事务性好 | 不易 diff、不便人工查看 |

## 3. 决定 / Decision

> **The document is a zip container with manifest.json + content.json + resources; the spec is published with the product.**

选 **B**。规范见 PRD 附录 B；`content.json` 键序固定、坐标用定点整数（ADR-0002）、不含时间戳。

## 4. 后果 / Consequences

**正面（Pros）**

- 用户可自行检查内容
- 第三方可写导入导出
- 版本迁移规则可公开承诺

**负面（Cons / 我们接受）**

- 体积略大
- 需要一个 fuzz 目标保证解析器安全

**需要监控的信号（Monitor）**

- `mta_parse` fuzz 出现 panic
- 第三方读写器兼容性问题

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

`format_version` 独立于应用版本；引擎至少读 `当前 - 2`；语料库见开发文档 §11.3.1。

## 6. 如果这条被推翻 / If Revisited

若体积成为问题，可在 zip 内对 `content.json` 用 zstd——但**容器格式不变**。
