# Worker 跨区需求登记

> 协议见 `UNATTENDED-PROTOCOL.md` §2 必须做第 6 条。
> **你不许改别人的文件**——写在这里，由那个区的 owner 接。

| # | 提出者 | 目标文件/区 | 要什么（签名级） | 为什么（卡住哪个任务） | 状态 |
|---|---|---|---|---|---|
| R-01 | lead | `matia-core::container` | `.mta` 容器层公开：`MtaArchive::open/manifest/canonical` | 桌面壳抄了 120 行 zip 解析 | **已接**（J2，5e499c3） |
| R-02 | lead | `LayoutEngine` trait | `layout_tree(&Tree)` + `paragraphs_indexed` | 桌面壳抄了 4 条过滤规则 | **已接**（J2，5e499c3） |
| R-03 | lead | `doc::Node` | `props`（字号/行距/缩进/标题级别） | 块级属性、大纲层级、竖排全卡它 | **在接**（S1，D-11） |
| R-04 | lead | `matia-i18n` | 状态栏 4 个键（页码/字数/耗时/预算） | 桌面壳状态栏暂用中文字面量 | 待接 |
