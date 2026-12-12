# ADR-0016: `.mdeck` 是发布包，不是第二种可编辑源 / A Deck Is a Release Artifact

- **日期 / Date**：2026-12-12
- **状态 / Status**：已接受
- **关联 / Related**：ADR-0015（动效=布局采样）、`docs/dev/output-matrix.md` K1/L1

## 1. 背景 / Context

产品需要"演示文档"这一交付形态（K1：自家独立文件 + 可导出 HTML）。
最直觉的做法是造一个可编辑的 `.mdeck` 文档类型，但那会立刻产生第二个内容模型：

- 同一份内容在 `.mta` 与 `.mdeck` 里各存一份 → 改一处不同步 → 违反 ADR-0015 的"单一布局来源"；
- 交互定义、时间轴也会随之分叉。

**不在本 ADR 解决**：交互类型清单（见 output-matrix §4.1）、演讲者视图实现（§1.3）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A `.mdeck` = 可编辑源（第二种文档） | 演示可独立交付 | 两套内容模型，必然分叉 |
| B `.mdeck` = 单向发布包（本 ADR） | 单一内容源，验证简单 | 改内容必须回 `.mta` |
| C 不造 `.mdeck`，直接发 HTML | 最省 | 无法携带交互定义与演讲者信息 |

## 3. 决定 / Decision

> **One editable source (.mta). Every `.mdeck` is a build artifact, signed by its source hash.**

选 **B**。`.mdeck` 内容：

```
deck.mdeck (zip)
├── source.json        源 .mta 的 id + 内容哈希 + 版本（**用于校验、不用于回写**）
├── layout.bin         deck 版 LayoutResult（块序列 + 字形位置）
├── timeline.json      时间轴（ADR-0015）
├── interactions.json  交互定义（折叠/单选/跳转…）
├── fonts/             仅本文档用到的字形子集（L3）
└── player.html        播放器（可脱离 .mdeck 单独导出）
```

三条硬约束：

1. **单向**：只能 `.mta → .mdeck`；`.mdeck` 打开时内容只读；
2. **可校验**：`source.json` 里的哈希与 `layout.bin` 绑定，篡改可被发现；
3. **不做双向同步**：允许"解包查看"，但不允许在 Matia 里编辑 `.mdeck` 后回写 `.mta`（那是选项 A）。

## 4. 后果 / Consequences

**正面**：内容永远单一来源；一致性契约（output-matrix §5）只需比对"块序列/字形序列"，不必处理合并冲突。

**负面**：用户想改演示内容必须回到 `.mta`——这是**有意为之**的摩擦；单文件体积取决于字形子集（L3：通常 0.3–1MB）。

**需要监控**：`.mdeck` 与源 `.mta` 的哈希不匹配时（源已更新），播放器提示"此演示已过期"。

## 5. 版本与配置

`deck_format_version` 独立于 `.mta` 的 `format_version`；播放器必须能读 `当前-1`。

## 6. 如果这条被推翻

若将来确实需要"把演示发给不懂 Matia 的同事并让他改"，那是**内嵌编辑器**（L2：M5，只改文字）的场景——仍在 `.mdeck` 上做，但改完导出的是**新的 `.mta`**，不是回写 `.mdeck`。
