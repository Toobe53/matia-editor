# Flutter 单壳实施规格（flutter-shell-spec）

> **这份文件解决什么**：ADR-0025 落地成可执行规格——版本基线、三端一致与小屏简易模式、FFI 契约、
> 帧与纹理、输入/IME、多窗口、UI 描述符渲染、性能与图形专项、测试体系重建、迁移阶段与验收。
> **基线**：ADR-0025（已接受）、ADR-0026（内核五域）、ADR-0027（插件能力模型）、`design/matia-ui/`（v2 设计稿 7 屏）。
> **口径**：本文件是**目标规格**；Flutter 壳**尚未实装**（今天 0 行 Dart）。所有"已支持"字样禁止出现。

---

## 0. 一页速读

| 决策点 | 结论 |
|---|---|
| 壳 | 一套 Flutter（Dart）覆盖 macOS / Windows / Linux / Android / iOS / OHOS |
| 内核连接 | `matia-abi` C ABI v3 + `dart:ffi`（ffigen 生成绑定），**无 IPC**（内核同进程） |
| 业务逻辑 | 全部在 Rust（ADR-0006 保留）；Dart 只做壳与渲染 |
| 小屏（<600dp） | **只读预览**（阅读/翻页/缩放/演示播放/导出物预览）；**不可编辑、不可装插件、无手机高级模式**；完整工作只在 ≥600dp（平板/折叠屏展开/桌面） |
| 版本基线 | 桌面/移动 Flutter stable ≥3.47（Impeller 桌面默认）；OHOS 用 Flutter-OH 3.41 fork（锁版本，3.47 稳定后升级） |
| 性能目标 | 冷启动 ≤1.0 s（桌面）/≤1.8 s（移动）；打字 p95 ≤16 ms；翻页 p95 ≤50 ms；100 页 RSS ≤350 MB（移动 ≤250 MB） |
| 测试 | Rust 内核门保留；新增 Flutter widget/golden/integration/perf 四层，golden 固定字体与后端 |
| 迁移 | MIG-0…MIG-5，约 4–6 个月（并行 3–5 worker），任务见 `work-split.md` §2.10 |

## 1. 版本与技术基线

| 项 | 选型 | 理由 / 风险 |
|---|---|---|
| Flutter 桌面/移动 | **stable 3.47+**（本机现有 3.38.5，MIG-0 升级） | 3.47 起 Impeller 桌面默认；多窗口仍在 preview（3.44+） |
| Dart | 随 Flutter 自带（3.10+） | AOT 发布、isolate 可用 |
| FFI 绑定 | `package:ffi` + `ffigen`（首次生成后入库，CI 校验漂移） | 避免手写 ABI 映射；生成物进版本库 |
| OHOS | **Flutter-OH 3.41 fork**（社区维护，锁 commit） | 滞后源社区 4–7 个月、非官方；需真机回归 |
| 渲染 | Impeller（macOS Metal / Windows ANGLE-D3D11 / Android Vulkan-GLES / OHOS 跟随 fork） | 若某平台 Impeller 不稳定，回退 Skia 作为该平台白名单 |
| 状态管理 | 轻量：`ValueNotifier`/`ChangeNotifier` + 自建 `KernelConnection`；不引大型框架 | 壳层状态少，避免过度工程 |
| 工程结构 | `apps/matia_flutter/`（单 app）+ `packages/matia_ui/`（组件与描述符渲染器） | 便于三端复用与 UI 测试 |

## 2. 三端一致

### 2.1 判据（机器可检，写进 CI）

1. 命令快照：三端 `COMMAND_COUNT` 与 ID 集合一致（presenter 出，Dart 只渲染）；
2. 命令面板数据一致：同一 `CommandDescriptor` 列表（标题/keybinding/when/分组）；
3. `.mta` 输入 → `LayoutResult` → 三产物（PDF/SVG/HTML）字节一致（跨平台 CI 对比，沿用 ADR-0011）；
4. 工作区描述符在三端渲染出**同一语义树**（golden 按平台/密度矩阵归一化后比对结构，不比对像素密度）。

### 2.2 断点与布局

| 断点 | 宽度 | 布局 |
|---|---|---|
| `compact` | <600 dp | 单栏；底部导航/抽屉；**只读预览模式**（`CapabilityProfile::Preview`） |
| `medium` | 600–1024 dp | 双栏（目录 + 画布），右侧面板可抽屉化 |
| `expanded` | ≥1024 dp | v2 设计稿完整布局（导航 + 画布 + 右侧检查器；桌面 6 区语义） |

- 布局按断点与可用空间计算，**禁止** `Platform.isAndroid` 分支布局（继承 PRD A2）；
- 触控/鼠标/键盘是输入差异，不是布局差异；密度按 `MediaQuery.devicePixelRatio` 与文本缩放（无障碍）适配。

### 2.3 小屏只读预览模式（功能矩阵，D-23.2 最终口径）

> **2026-12-14 用户拍板（D-23.2）**：小屏设备做**只读（预览）**；**只有大屏（折叠屏展开、平板、桌面）才能完整工作**。
> 手机不再提供"简易编辑"或"高级模式"入口；预览态是只读的，任何写操作都不出现在命令表里。

| 能力 | 预览（<600dp，手机） | 完整（≥600dp：平板/折叠屏展开/桌面） |
|---|---|---|
| 阅读/翻页/缩放/大纲 | ✅ | ✅ |
| 演示播放（`.mdeck` 预览、页面动画） | ✅ | ✅ |
| 交互文件**预览**（题目/表单只读展示） | ✅ | ✅（可作答/写回） |
| 交互作答写回（题库/表单） | ❌（只读预览） | ✅ |
| 轻编辑：选区、替换字、批注、撤销/重做 | ❌ | ✅ |
| 段落/样式/页面设置/表格编辑 | ❌（只读展示 + "在平板/桌面打开以编辑"提示） | ✅ |
| 图像/矢量/动画编辑 | ❌（只读查看） | ✅ |
| 插件安装/工作区切换/插件面板 | ❌（入口隐藏；预览只显示文档内容） | ✅ |
| 发布/导出 | ❌（只读预览；导出物由桌面端产生） | ✅ 全部 |

- **能力分级由 presenter 给出**（`CapabilityProfile::{Preview, Full}`），按断点与可用空间选择；Dart 只按 profile
  渲染菜单与入口，**不得**用 `Platform.isAndroid` / 设备型号判断"手机"（继承 PRD A2）；
- 折叠屏按**展开后的可用宽度**判档（≥600dp 即 Full）；展开/折叠切换要实时重算 profile；
- 判据：`Preview` 的命令集合必须是 `Full` 的**子集**（同一份 `CommandDescriptor` 过滤，不另建表），
  CI 用命令快照断言"Preview 集合 ⊆ Full 集合" 且不含任何写命令。

## 3. 进程与线程模型

```
Flutter UI isolate（Dart）
  ├─ 手势/输入 → KernelConnection（dart:ffi 调用，短调用同步、长调用异步）
  ├─ 帧请求 → matia_frame_acquire（返回纹理句柄/脏矩形）→ 绘制 → present/release
  └─ 描述符/命令/诊断事件 ← 内核事件队列（poll 或回调）

Rust 内核（同进程，单实例）
  ├─ UI 线程调用：命令、编辑事务、查询（<1 ms 级）
  ├─ 渲染线程（可选，MIG-1 后引入）：光栅化/场景合成，产出帧纹理
  └─ 插件 worker 进程（Tier A）/ wasm 沙箱（Tier B）
```

- 内核同进程（低延迟、零 IPC）；插件**必须进程外**（安全/崩溃隔离，沿用 ADR-0019/0021）；
- 任何 >1 ms 的内核调用在 Dart 侧走 `Isolate.run` 会引发线程亲和问题 → **统一用内核的异步任务队列**：
  `matia_task_submit` + 事件轮询，Dart 侧用 `Future` 包装（避免 Dart 线程直接碰内核对象）。

## 4. FFI 契约（matia-abi v3）

### 4.1 命名与规则

- 函数前缀 `matia_`，错误码 `i32`（0 成功，负数为 `MT-8xxx` 编码，`matia_last_error` 取详情）；
- 所有 handle 为 `u64`（内核实例/页面/场景/任务/插件）；字符串 UTF-8 + len（禁止 NUL 结尾假设）；
- **只增不删**；ABI 版本 `matia_abi_version()` 返回 `(major, minor)`；Dart 启动校验；
- 线程规则：标 `sync` 的函数只许在 UI isolate 调用；标 `async` 的返回任务 handle，事件在 poll 中取；
- 帧缓冲：`acquire_frame → present → release` 三段式（v1 已如此，沿用），脏矩形列表随帧返回；
- 所有 `*const` 传入指针在内核返回后即可释放（内核不持有 Dart 内存）。

### 4.2 函数分组（约 60 个，MIG-0 冻结清单）

| 组 | 数量 | 代表 |
|---|---|---|
| 生命周期 | 4 | `matia_kernel_open/close/abi_version/last_error` |
| 文档 | 10 | `open/save/doc_len/page_count/apply_txn/undo/redo/selection_*` |
| 排版/页面 | 8 | `layout/page_size_px/page_geom/outline/notes` |
| 帧/纹理 | 6 | `acquire_frame/present/release_frame/set_zoom/request_page` |
| 命令 | 6 | `command_list/command_invoke/command_state/keymap` |
| 查询/事件 | 6 | `poll_event/subscribe/diagnostics` |
| 导出 | 4 | `export_pdf/export_svg/export_html/export_mdeck`（进度用任务） |
| 图形 | 8 | `graphics_scene/graphics_figure_create/path_*`（插件与工作区用） |
| 图像 | 5 | `image_decode/thumbnail/metadata/mask` |
| 动画 | 5 | `anim_timeline/sample/play_control` |
| 插件 | 6 | `plugin_install/enable/command_invoke/workspace_descriptor/list` |
| 诊断/设置 | 4 | `font_status/perf_stats/settings_get/settings_set` |

> 冻结方式：`abi/v3/functions.txt`（一张表，CI 校验 Rust 导出与 Dart 生成物一致）；
> 任何新增走 minor 版本 + 兼容矩阵测试。

H-15 的四种导出返回非零任务句柄。`matia_poll_event` 每次返回一条 UTF-8 JSON 完成事件 `{"task_id":1,"error":0}`（`error` 为 MT 编号，0 为成功）。轮询返回零字节表示当前无事件，长度探测和缓冲不足均保留事件。每个内核最多有 16 个尚未取出完成事件的任务，提交失败时返 0 并经 `matia_last_error` 取错误。导出使用已打开的文档和提交时的字体，`.mdeck` 从 `anim/source.json` 构建。目标路径的父目录应已存在。关闭内核时等待已提交的导出任务完成，需读取结果的调用方应先轮询。

标题示例通过 `matia_plugin_enable` 授权后，壳层以 `kind=1` 调用 `matia_task_submit`，参数为 `plugin.com.matia.example.heading.prefix_heading` 或 `plugin.com.matia.example.heading.undo_prefix_heading` 的 UTF-8 字节。两条命令和导出共享队列，每个文档同时接受一个标题任务。插件事件增加 `changed` 布尔字段，应用必须归还借出的页帧才能取出带改动的事件。读出完整事件时内核提交标题改动，壳层随后刷新排版。关闭文档会丢弃未取出的插件改动。

### 4.3 帧与纹理通道

| 平台 | 首选（零拷贝） | 回退 |
|---|---|---|
| macOS | IOSurface/Metal 纹理（通过平台插件注册 `FlutterTexture`） | `ui.Image`（5.9 MB/页拷贝，约 2–5 ms） |
| Windows | D3D11 shared texture（ANGLE） | `ui.Image` |
| Linux | DMA-BUF（若可） | `ui.Image` |
| Android | `SurfaceTexture`/`ImageReader` | `ui.Image` |
| iOS | `CVPixelBuffer` | `ui.Image` |
| OHOS | DMA buffer（Flutter-OH 3.41 支持） | `ui.Image` |

- **MIG-1 先统一走 `ui.Image` 回退**（简单、可测），MIG-5 前按平台补零拷贝；
- 脏矩形：局部重绘帧只携带脏区（`Frame.dirty: Vec<Rect>`），Dart 侧用局部覆盖绘制（避免整页重传）；
- 页纹理缓存：Flutter 侧保留最近 N 页（`ui.Image` 池），滚动/翻页命中不重传；
- 动画播放：内核按时间轴采样出帧（或出属性 + Dart 侧插值，MIG-3 决策），播放器不阻塞 UI。

## 5. 输入 / IME / 光标 / 选区 / 触控

### 5.1 桌面键盘

- 快捷键表来自 presenter（`CommandDescriptor.keybinding`），Dart 只做分发；
- 输入法：Flutter `TextInput` 焦点 → `TextInputClient` 桥 → 内核 `ime_*` 事件（composition 串、提交、取消）；
- 光标/选区/候选窗位置由内核给几何（页面坐标 → 屏幕坐标），Dart 侧 `TextInput.setCaretRect` 与候选窗定位。

### 5.2 移动触控

- 单击定位、长按选择、拖拽手柄（左右各一）、双击选词（按内核的"一字一选"规则扩展为触控容差 2mm）；
- 放大镜：选区手柄拖动时显示局部放大（Flutter 侧绘制，内核提供像素）；
- 滚动：单指滚动页面（非翻页模式）→ 页面级虚拟滚动 + 预取；双指缩放 → 缩放请求（内核重光栅/缓存）。

### 5.3 验收

- 中文 IME 在 macOS/Windows/Android 输入候选、预编辑串、提交、取消全流程可用（人工）；
- 打字 p95 ≤16 ms（60 Hz）/≤8.3 ms（120 Hz）；触控选择手柄命中 ≥44 dp。

## 6. 多窗口（ADR-0010）

- Flutter 3.44+ 桌面多窗口是 **preview**：MIG-2 评估，满足三条才启用：
  ① macOS/Windows 均能稳定开第二窗口；② IME 在第二窗口正常；③ 内核多窗口 handle（v1 ABI 已有）零改动可用；
- 不满足时：v2 先"单窗口 + 内嵌浮层/标签页"实现多文档，ADR-0010 的多窗口顺延到 Flutter stable；
- 判据：打开第二文档不复制内核状态、撤销/选区互不串（沿用 ADR-0010 测试用例）。

## 7. UI 实现（v2 七屏 + 描述符）

- 以 `design/matia-ui/` 的 7 屏为视觉基线（写作/图像/演示/交互/发布/设置/插件工作区），
  `tokens.css` 的 12 个语义 token 原样映射到 Dart `ThemeExtension`（亮/暗两套 + 插件 JSON 覆盖）；
- 组件库 `packages/matia_ui/`：面板、检查器、时间轴、命令面板、对话框、状态栏、工作区切换器；
- **工作区描述符渲染器**：读 `WorkspaceDescriptor`（ADR-0027 §3.3）→ 生成面板树；
  12 种面板类型白名单；未知类型降级为"插件需要更新"提示（不崩溃、不静默丢）；
- 命令面板：数据来自内核（230+ 内置 + 插件命令），快捷键注册走 Dart `Shortcuts/Actions`；
- 无障碍：语义标签（Semantics）、键盘全导航、文本缩放 200% 不破版（golden 覆盖）；
- i18n：`app_zh.arb` / `app_en.arb`（`flutter_localizations`），命令标题仍取自内核 i18n 表（避免两套）。

## 8. 性能预算与调优

### 8.1 指标（release，M2/中端安卓参考机）

| 指标 | 目标 | 测量 |
|---|---|---|
| 冷启动（到首帧） | 桌面 ≤1.0 s；移动 ≤1.8 s | `Timeline` 首帧时间 + 内核 open/layout 耗时 |
| 打字端到端 | p95 ≤16 ms（120 Hz ≤8.3 ms） | 输入事件 → 帧提交（`addTimingsCallback`） |
| 翻页 | p95 ≤50 ms（含光栅） | 一次翻页请求 → 新页首帧 |
| 缩放 | 200% 重光栅 p95 ≤100 ms；缓存命中 <16 ms | 手势结束 → 清晰帧 |
| 滚动 | ≥60 fps（高档 120），掉帧率 <1% | `FrameTiming` |
| 内存 | 100 页文档 ≤350 MB（移动 ≤250 MB） | `ps`/Android Studio（RSS），含内核 |
| 动画播放 | 预览 ≥60 fps；`.mdeck` 播放 ≥30 fps（低端机） | 播放 30 s 的帧时间分布 |

### 8.2 调优清单（按收益排序）

1. 页纹理缓存 + 邻居页预光栅（翻页/回翻不重算）；
2. 光栅移出 UI 线程（内核渲染线程）+ 帧就绪回调；
3. 脏矩形局部更新（打字/编辑只传小图）；
4. 平台零拷贝纹理（MIG-5 前完成 macOS/Windows，移动端用 `ui.Image` 池）；
5. 避免 Dart 侧每帧 `setState`：用 `ValueListenableBuilder` 粒化；
6. 长任务（导出/大文档打开）走内核任务队列 + 进度事件；
7. 字体/图像/路径缓存命中率纳入诊断面板（`matia_diagnostics`）；
8. 启动期延迟初始化插件宿主（首次需要时才起 worker）。

### 8.3 图形性能专项（矢量 + 图像 + 动画）

- **矢量**：Scene 图元按"静态层/动态层"分组；静态层预合成为一张纹理（页面级），动态层每帧重绘；
  路径缓存：`Path` → `ui.Path` 的细分结果按 (路径哈希, 缩放档) 缓存；复杂图形用 `drawAtlas` 批处理；
- **图像**：解码在 isolate/内核线程；纹理按内存上限 LRU；大图按显示尺寸预缩放（mip 链，避免每帧 GPU 缩小）；
- **动画**：属性动画优先走 `Transform`/`Opacity`（GPU 合成层，避免重排）；布局采样动画由内核重出帧（预算内）；
  预览播放时暂停非可见页的绘制；`.mdeck` 播放器用 HTML/CSS 动画（ADR-0016），不走 Flutter 运行时；
- **三端**：移动端限制同时缓存的整页纹理数（按设备内存分档），桌面可多缓存。

## 9. 测试体系重建（接受）

### 9.1 四层金字塔

| 层 | 工具 | 覆盖 | 门禁 |
|---|---|---|---|
| 内核（Rust） | 现有 578 测试 + 353 不变量 + golden 三产物 | 排版/导出/插件/图形/图像/动画内核 | 保留 `make gates`（Rust 部分） |
| ABI 契约 | Rust 导出表 ↔ `abi/v3/functions.txt` ↔ ffigen 生成物三方对比；错误码快照 | FFI 稳定 | `make abi-check` |
| Flutter widget/golden | `flutter test` + golden（固定字体、固定 Impeller/Skia 后端、按密度矩阵） | 面板/检查器/命令面板/描述符渲染 | `make fast-flutter` |
| Flutter integration/perf | `integration_test`（真机/桌面 e2e：打开→编辑→撤销→导出）+ `addTimingsCallback` 阈值 | 用户流程与性能预算 | `make land-flutter` / 夜间 `make gates-flutter` |

### 9.2 像素对照

- 内核 CPU 参考光栅（v1 的 `--smoke-test` 路径保留）vs Flutter 纹理截图：按 ADR-0020 的**两准则**比对
  （结构性差异 + 像素差异），阈值沿用既有基线；UI 文字不参与页面像素对照；
- 三端同一页面截图归一化后结构一致（密度不同，按逻辑尺寸缩放）。

### 9.3 旧壳（egui）去向

- `crates/matia-desktop` 冻结在 `c989f26`：保留可构建（v1 可复现），不再进 v2 门禁；
- 其"无头 CPU 三角形 painter 与真窗口逐像素一致"的测试思路**继承**到 Flutter 像素对照；
- v1 壳层相关的 `docs/verify` 条目标注"v1 壳冻结"，v2 壳新条目另立（不删旧条目，避免破坏 353 条基线）。

### 9.4 门禁命令（MIG-0 起）

```bash
make fast            # Rust 快速门（worker，<60s）
make fast-flutter    # flutter analyze + test（worker，MIG-1 起）
make land            # Rust 合并前全门（<5min）
make land-flutter    # 增加 golden + integration smoke（<8min）
make gates           # 每批/夜间：Rust 全门 + Flutter 全门 + 像素对照 + perf
```

## 10. 迁移阶段与验收（MIG 队列）

| 阶段 | 交付 | 出口判据（可机检） |
|---|---|---|
| **MIG-0** | ADR 接受、本规格、`apps/matia_flutter/` 骨架、ABI v3 冻结、ffigen 绑定、CI 骨架、golden 基础设施、版本升级到 3.47 | `flutter run` 空壳三端启动；打开 `.mta` 显示第 1 页（回退 `ui.Image`）；`make abi-check` 绿 |
| **MIG-1** | 阅读/渲染：翻页、缩放、大纲、页缓存、预光栅、渲染线程 | 三端同帧；翻页 p95 ≤50 ms；滚动 ≥60 fps；像素对照通过 |
| **MIG-2** | 编辑：IME/光标/选区/撤销/命令面板/查找替换/快捷键 | 打字 p95 ≤16 ms；编辑 e2e（输入→撤销→保存）绿；中文 IME 人工通过 |
| **MIG-3** | 四工作区：图像（graphics+image）、演示（anim+时间轴）、交互（题库/表单）、发布（三产物 + mdeck） | 7 屏设计落地；三产物导出 e2e；动画预览 ≥60 fps |
| **MIG-4** | 插件宿主（worker/RPC/三档）+ 工作区描述符渲染器 + 示例插件 | 示例插件三端跑通；插件工作区三端语义一致；H4 审计通过 |
| **MIG-5** | **移动只读预览模式**、鸿蒙 Flutter-OH 适配、零拷贝纹理、打包/公证/商店、性能报告 | 三端发布包；性能预算全表达标；v2 验收清单通过；**移动端所有写命令不可达（预览）** |

**里程碑纪律**：每个 MIG 阶段独立可演示、独立绿；不完成出口判据不进下一阶段；阶段之间允许并行
（MIG-3 的三个工作区可三 worker 并行，租约按域）。

**交付顺序（D-23.8）**：先桌面（macOS/Windows，MIG-0…MIG-4 在桌面上收口）→ 再移动（Android/iOS，
只读预览）→ 最后鸿蒙（Flutter-OH 3.41 fork）。三端架构第一天就按同一套 ABI/规格设计，但验收按此顺序；
鸿蒙若在 MIG-2 后仍无第一帧，降级为"只读 + 预览发布"先发，不阻塞桌面版本。

## 11. 风险登记（Owner 每批复核）

| # | 风险 | 缓解 |
|---|---|---|
| R1 | 鸿蒙 Flutter-OH fork 滞后/掉帧（已知 3.41.10 二级页 bug） | 锁版本 + 真机矩阵 + 关键路径不依赖新 API；桌面/移动先行 |
| R2 | 桌面多窗口 preview 不稳 | 单窗口+内嵌兜底；满足三条才启用（§6） |
| R3 | IME 重接回归（T-E6 的坑） | MIG-2 专项 e2e + 人工验收 + 三平台矩阵 |
| R4 | golden 跨平台 flaky | 固定字体/后端；结构比对优先；密度矩阵归一化 |
| R5 | FFI 漂移/内存错误 | 三方对比（Rust/表/Dart）+ ASAN 夜间 + 不变量测试 |
| R6 | 性能回退（启动/内存） | 预算门禁 + 每批 perf 报告；不达标不放行 |
| R7 | 测试重建期质量下降 | 内核门不降；新旧对照；MIG-2 前保留 egui 参考截图 |
| R8 | 迁移期 v2 功能停摆 | 阶段并行 + 只在新内核加功能；v1 冻结不再改 |

## 12. Q1–Q10 已拍板（2026-12-14，D-23；详见决策台账 D-23 与 `progress/待你拍板-内核与换壳设计细节.md` 裁决表）

| # | 最终口径 |
|---|---|
| Q1 | 三端一致 = 排版与产物字节一致 + 功能/命令一致；屏幕像素不强求 |
| Q2 | **小屏只读预览**；完整工作只在 ≥600dp（平板/折叠屏展开/桌面）；手机无高级模式 |
| Q3 | 内核图像引擎完善（调整/滤镜/批处理/色彩管理）；默认 UI 只给"插图处理"，专业功能由插件扩展 |
| Q4 | 默认基础矢量功能；插件定义**素材库/素材属性/约束**，宿主校验穿模等 → `MT-86xx` |
| Q5 | 动画引擎功能完备（Flash 式）+ 与矢量结合；导出**元数据**；默认浏览器播放包；规范公开，第三方可开发播放器；插件可转外部格式 |
| Q6 | 插件**全平台能力对等（65 方法）**，含移动端；差异只在性能；取消能力阉割与 `requires_tier_a` |
| Q7 | 12 面板白名单拼积木，不执行描述符代码（H7） |
| Q8 | 先桌面 → 移动 → 鸿蒙；架构按三端设计 |
| Q9 | 测试四层 + 迁移期双基准（3 屏像素对照 ≤0.1%） |
| Q10 | 鸿蒙最后做；仍无第一帧则降级只读+预览发布，不阻塞桌面 |
