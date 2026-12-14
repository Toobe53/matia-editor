# 设计系统 v3（design-system-v3）：Matia 的视觉、布局与交互基准

> **这份文件解决什么**：v2 UI 的**唯一视觉基准**。实现（Flutter，ADR-0025）与设计稿（`design/matia-ui/`）
> 以本文件为准；旧 `docs/dev/shell-ui-spec.md` 的 egui 实现部分只适用于已冻结的 v1 壳。
> **来源**：2026-12-14 基于 KotoCanvas 参考稿重做（用户要求：在 KotoCanvas 构图基础上重设计 Matia UI，
> 覆盖图像/演示/交互三产物、插件设置、插件工作区）。
> **口径**：以下是**设计稿基准**，不是"已实装"。Flutter 壳实装见 MIG-2；实装前的验收以设计稿 golden 为准。

---

## 1. 文件与关系

| 文件 | 作用 |
|---|---|
| `design/matia-ui/tokens.css` | 全部设计变量（颜色/字体/间距/圆角/阴影/动效）；**唯一真源** |
| `design/matia-ui/app.css` | 组件与布局样式（七屏共用 + 屏内特异类） |
| `design/matia-ui/01-editor.html` … `07-plugin-workspace.html` | 7 屏可交互设计稿（含 `data-state` 状态） |
| `design/matia-ui/page-settings.json` | 设计工作台页面设置（屏清单/画幅） |
| `design/matia-ui/README.md` | 需求→落点、MTA 依据、与旧 UI 的差异、诚实边界 |

**画幅**：桌面 1440×900 为基准；Flutter 断点 compact <600 / medium 600–1024 / expanded ≥1024（ADR-0025 §3）。

## 2. 设计语言

- **气质**：「素瓷纸面」——纸是纯白，画布是暖石，界面是发丝线；界面退后，文档在前。
- **主色**：钴蓝 `--accent: #1D4ED8`，只用于主操作、当前项、交叉引用；**不做大面积装饰**。
- **状态色**：成功绿 `#2E7D4F`、警告琥珀 `#B45309`、错误红 `#B91C1C`；只出现在状态/诊断，不用于强调。
- **中性色**：墨 `#141413`、正文 `#2A2A28`、次要 `#6B6B66`、弱 `#8A8A83`、发丝线 `#E2E2DC`、侧栏 `#F6F6F3`、画布 `#F0F0EB`。
- **字体**：界面苹方/系统无衬线 13px（基准，最小 11px）；纸张正文宋体 11px；编号/页码/数据用 SF Mono + `tabular-nums`。
- **圆角**：4/6/8/10（控件/卡片/窗口/浮层），不使用大圆角；**阴影两层**（0 1px 2px + 0 8px 24px）只用于浮层。
- **动效**：120 ms 标准、200 ms 面板、240 ms 浮层；`ease-out`；不做弹跳/视差。

## 3. 七屏信息架构

| 屏 | 路由（Flutter） | 三栏 | 关键内容 |
|---|---|---|---|
| 01 写作 | `/editor` | 书稿目录 244 / 纸张画布 / 大纲+版式+引用+诊断 268 | A4 纸、三线表、图、脚注线、页码；命令面板 `?state=palette` |
| 02 图像 | `/image` | 对象+图库 244 / 画布 620×470 / 参数·样式·图像·印刷 300 | 参数化图形（斜面）、吸附、12 类图库、印刷检查、插入正文 |
| 03 演示 | `/motion` | 页列表 244 / 16:9 舞台 / 动效·页面·主题 300 | 舞台块标签、播放条、时间轴（轨道/关键帧/缓动）、`.mdeck` M3 |
| 04 交互 | `/interactive` | 交互点 244 / 试卷页 / 交互·数据·逻辑 300 | 单选/填空、判定反馈、数据只读挂载、规则沙箱 |
| 05 发布 | `/publish` | 源+产物 244 / 预览 / 发布面板 404 | 一份 `.mta` → PDF/演示/交互三产物、同源校验、验收指标 |
| 06 设置 | `/settings` | 设置导航 232 / 插件列表 / 插件详情 | 插件安装/启用/权限/定义工作区/端口层 Mock 诚实标注 |
| 07 题库工作区 | `/workspace/quizbank` | 桌面：题组 244 / 题目编辑 / 组卷 268；手机：单栏 | 插件定义工作区示例：题组/题干/选项/解析/组卷清单 |

## 4. Token 映射（CSS → Flutter ThemeData）

| CSS 变量 | Flutter |
|---|---|
| `--bg` / `--panel` / `--canvas` | `ColorScheme.surface` / `surfaceContainer` / `scaffoldBackgroundColor` |
| `--ink` / `--text` / `--text-2` / `--text-3` | `onSurface` / `onSurfaceVariant` 三档 |
| `--accent` / `--accent-soft` | `primary` / `primaryContainer` |
| `--ok` / `--warn` / `--danger`（+ soft） | `tertiary` 系 + 自定义 `MatiaStatusColors`（**不要**复用 `error` 语义） |
| `--line` / `--line-2` | `outlineVariant` / `outline` |
| `--radius-*` / `--shadow-*` | `shape` / `elevation`（或自定义 `BoxShadow`） |
| 字号/行高 | `TextTheme` 固定 8 档（11/12/13/14/15/16/22，见 §2），不引第三方字体包 |

**纪律**：Flutter 侧只准从 `tokens` 生成一份 Dart 常量（`flutter/lib/theme/tokens.dart`，由脚本生成，
单一真源 = `tokens.css`），**禁止**在 widget 里写死颜色/字号（H5）。

## 5. 组件约定（实现时逐条对齐）

- 顶栏 48px：窗口留白 / 面包屑 / 分段视图（工作区）/ 右侧操作（已保存·搜索·设置·发布）；**不画窗口按钮**（系统画）。
- 左栏 244px：搜索框（含 `⌘K`）、导航组、树/列表、底部说明；选中项 = 2px 钴蓝左边 + 浅蓝底。
- 右栏 268px（发布 404、设置 336）：标题 + 分组卡片（props 行/卡片/诊断），分隔用发丝线，不用阴影。
- 状态栏 28px：左状态、中部元数据、右指标；数字一律 `tabular-nums`。
- 纸张：A4 545×770（90% 缩放）、页眉 9pt、正文 10.5pt、脚注线 30% 版心、页码外侧。
- 按钮：主按钮钴蓝底白字（34px 高）、次按钮发丝线描边、三档文字按钮；**图标只用 1.5px 线性 SVG**（内联 sprite）。
- 可访问性：对比度 ≥4.5:1（正文）、焦点环 2px 钴蓝、键盘可达；`check_design` 全量 0 问题为门。

## 6. 验收（设计稿冻结口径）

- `check_design` 7 屏 + `01-editor?state=palette`，1440×900：**0 问题**（溢出/叠字/对比度/字号/跳转）；
- `look_design` 人工目检：三产物叙事一致、诚实边界标注（mdeck/交互/图像为 M2/M3/M5；
  v1 真实只 PDF/SVG/HTML；插件端口层 Mock；S-20 未接）；
- 屏间跳转全通；每屏一屏放得下 900 高（可滚动区除外）。

## 7. 与旧 UI 的差异（迁移时注意）

1. 去掉窗内菜单栏与 4 个纯文字活动栏按钮；动作上移顶栏右侧，工作区切换移入分段视图。
2. 底部面板不再常驻：诊断进右栏，插件日志进 07/06 屏。
3. 12 个主题 token **换值不改名**（`shell-ui-spec.md` 的命名继续有效），Flutter 主题直接接管。
4. v1 的 230 条内置命令不变；命令面板在 v2 显示 **248 条**（含插件/工作区命令），以 presenter 快照为准。
