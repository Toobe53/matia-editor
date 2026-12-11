# ADR-0010: 单进程多窗口 + 共享缓存池 / One Process, Many Windows, Shared Caches

- **日期 / Date**：2026-12-11
- **状态 / Status**：已接受（Accepted）
- **关联 / Related**：开发文档 §18〔ED20〕〔ED24〕

## 1. 背景 / Context

产品需要多窗口（PRD 〔D44〕）。若每窗口一个进程，字体图集（几十 MB）与 GPU 上下文各一份，内存翻倍；若每窗口一套独立引擎且不共享，同样翻倍。

Per-window processes duplicate the font atlas and GPU context.

**不在本 ADR 解决**：不涉及跨窗口协作编辑（明确不做实时协作）。

## 2. 选项 / Options

| 选项 | 优点 | 缺点 |
|---|---|---|
| A 每窗口独立进程 | 崩溃隔离 | 内存翻倍、冷启动 2s/窗 |
| B 单进程多窗口 + 共享池 | 内存省、启动快 | 一个窗口崩可能全崩 |
| C 先只做单窗口 | 最省事 | 与 PRD 决策冲突 |

## 3. 决定 / Decision

> **Single process; each window has its own presenter, document and undo stack; font atlas, GPU device, AI config and recent files are shared.**

选 **B**。共享：字体引擎与字形图集、wgpu device/queue、AI 配置、最近文件、界面语言；独立：Document、UndoStack、Viewport。同文档二次打开 → **聚焦已有窗口**。

## 4. 后果 / Consequences

**正面（Pros）**

- 内存约 1.6× 单窗口（而非 3×）
- 新窗口几乎瞬时

**负面（Cons / 我们接受）**

- 进程级崩溃影响所有窗口
- 需单实例锁与跨窗口资源生命周期管理

**需要监控的信号（Monitor）**

- 三窗口内存是否 ≤ 单窗口 × 1.6
- 单实例锁异常退出后是否残留

## 5. 版本与配置（两处写，以配置文件为准）/ Versions

无。

## 6. 如果这条被推翻 / If Revisited

若“一个窗口崩溃导致全部文档丢失”，改为文档级子进程（选项 A 的变体）。
