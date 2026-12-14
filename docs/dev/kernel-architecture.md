# 内核架构规格（kernel-architecture）：排版 / 矢量 / 图像 / 动画 / 插件五域一个内核

> **这份文件解决什么**：ADR-0026 落地成可执行设计——五域职责、共享底座、场景图、服务接口、
> 数据流与三产物、确定性/缓存/性能、crate 映射与迁移顺序。
> **基线**：ADR-0025（Flutter 单壳）、ADR-0027（插件能力模型）、`docs/dev/flutter-shell-spec.md`。
> **口径**：本文是**目标架构**。今天的内核没有 `graphics/`、`image/`（只有 `png` 解码 + 单个 `PageItem::Image`）、
> `anim/`、`matia-kernel` 门面；写"已支持"前先 `grep`/`ls` 自证。

---

## 0. 目标与现状

### 0.1 目标（一句话）

**一个进程、一个文档模型、一套确定性规则，五个能力域（排版/矢量/图像/动画/插件）共享底座，
通过一个门面 `Kernel` 对外，三产物（PDF/SVG/HTML）继续同源。**

### 0.2 今天的现状（HEAD `c989f26`，逐项自证）

| 域 | 今天的实现 | 缺口 |
|---|---|---|
| layout | `matia-core`：`layout/`（build/stack/paginate）、`line/`、`page/`、`shape/`（harfrust）、`render/`（pdf/svg/html）、`raster.rs`（867 行）、`mtafile`、`migrate` | 五域共用模型未抽；`props` 通道、块文本已补（TD-18/0024） |
| graphics | 只有 `PageItem::Rule` + `PageItem::Image`；`outline.rs::PathCmd` 有路径算子雏形；`graphics/` **不存在** | 无参数化图形、无标注/箭头、无吸附、无 SVG/TikZ 导出 |
| image | `png` 解码 + `PageItem::Image` + PDF XObject/SVG/HTML 渲染 | 无 JPEG/WebP、无缩放/ICC/裁剪/蒙版、PDF alpha 无 SMask |
| anim | 无 `anim/`；ADR-0015/0016 只有规格（时间轴采样、`.mdeck` 包） | 无时间轴/关键帧/采样器/打包器/播放器 |
| plugin | `matia-plugin`：manifest/权限/生命周期 + Mock 端口；`presenter/plugin_*`（命令/UI 描述符/文档 API 端口） | 无 worker/RPC、无真实运行时、无工作区描述符渲染、无五域能力 API |
| 门面 | `matia-ffi` 14 函数；`matia-cli` 直连 core | 无 `matia-kernel` 统一门面；ABI 面需要 v3 |

## 1. 架构总览

```
                    ┌────────────── Flutter 壳（Dart，ADR-0025）──────────────┐
                    │  7 屏 / 描述符渲染器 / 命令面板 / IME / 帧显示           │
                    └──────────────────────┬──────────────────────────────────┘
                                           │ matia-abi v3（C ABI，dart:ffi）
                    ┌──────────────────────▼──────────────────────────────────┐
                    │              matia-kernel（组合门面，唯一出口）          │
                    │  Kernel{ open/apply/layout/scene/frame/export/services } │
                    └───┬────────┬──────────┬──────────┬──────────┬───────────┘
                        │        │          │          │          │
                 ┌──────▼──┐ ┌───▼─────┐ ┌──▼─────┐ ┌──▼────┐ ┌───▼────────┐
                 │ layout  │ │ graphics│ │ image  │ │ anim  │ │ plugin host│
                 └────┬────┘ └───┬─────┘ └──┬─────┘ └──┬────┘ └───┬────────┘
                      └──────────┴──────────┴──────────┴──────────┘
                               共享底座：Doc / Txn / Scene / Resource / Cache / Diag
```

- **不新增进程**：内核与 Flutter 同进程（延迟最低）；插件进程外（安全）。
- **服务之间不互相直接改状态**：全部经 `Txn`（文档）/ `SceneBuilder`（场景）/ `ResourceTable`（资源）。
- **CLI 与测试走同一门面**：`matia-cli` 改为 `Kernel` 的薄封装，保证"测试测的就是用户跑的"。

## 2. 五域规格

### 2.1 layout（排版域，已有，重构接入）

- **职责**：文档模型（40 节点）、断行、分页、禁则、网格、两端对齐、编号、注区、目录、浮动体、表格、三格式导出。
- **输入**：`Doc` + `LayoutOpts`（页面设置/字体/编号开关）；**输出**：`LayoutResult`（块/行/字形/块文本/页）。
- **接入方式**：包一层 `layout::Service`，暴露 `layout()/outline()/page_geom()/notes()/diagnostics()`；
  内部实现仍是现有 `layout/` 模块，**不改排版算法**。
- **不可动**：三形态同源（ADR-0011）、`Length` 定点（ADR-0002）、确定性（STD-T02）。
- **验收**：现有 578 测试 + 353 不变量全绿；三产物字节与迁移前一致（除已批准变更）。

### 2.2 graphics（矢量域，新）

- **职责**：路径（SVG path 子集：M/L/C/Q/Z + arc 近似）、参数化图形（12 类：斜面/滑轮/弹簧/电路/光路/分子式/流程图/箭头标注/坐标轴/直方图/饼图/几何作图）、
  标注/箭头/尺寸线、吸附与对齐、路径导出（PDF 算子 / SVG path / TikZ）。
- **数据模型**：
  ```rust
  pub struct FigureSpec { pub kind: FigureKind, pub params: ParamMap, pub transform: Transform, pub style: StyleRef }
  pub struct SceneVector { pub path: Path, pub fill: Fill, pub stroke: Stroke, pub transform: Transform }
  ```
- **单位**：几何全部 `Length`（1/1000 pt）；`f32` 只允许在最终导出到 SVG/TikZ 字符串时一次转换（同 `outline.rs::q()` 通道纪律）。
- **不做**：自由贝塞尔手绘（M5）、位图滤镜、图层蒙版、3D。
- **验收**：参数化图形 → PDF/SVG 与参考图逐像素（ADR-0020）；路径导出 vs 参考 SVG 结构等价；
  吸附测试（网格/对象/交点/角度）；性能：200 图元场景合成 ≤8 ms/帧（1080p）。
- **素材库与约束（D-23.4 新增）**：插件可声明 `asset_library.json`（素材 + 属性 + 约束），宿主在放置/排版时
  校验（`inside`/`not_overlap`/`capacity`/`coupled`/`limits`），违规产出 `MT-86xx` 排版错误（可定位可修）；
  规范见 `docs/dev/asset-library-spec.md`；校验必须确定性、可测试，不能由插件代码旁路。

### 2.3 image（图像域，新）

- **职责（D-23.3 升级为完善引擎）**：解码（PNG/JPEG/WebP，纯 Rust 优先）、缩放（Lanczos3/双线性）、ICC→sRGB、
  裁剪、矩形/圆/路径蒙版、alpha/SMask、DPI、缩略图、资源缓存；**亮度/对比度/饱和度等调整、滤镜算子
  （模糊/锐化/边缘/灰度等）、批处理**；默认 UI 只暴露"插图处理"（放置/尺寸/裁剪/分辨率/印刷检查），
  专业面板由插件用 `image.adjust`/`image.filter` 等能力扩展。
- **数据模型**：`ImageResource { id, pixels, format, dpi, color_space }`；`SceneImage { res, src_rect, dst_rect, mask, opacity }`。
- **PDF 输出**：alpha 图必须写 SMask（当前缺口 R-30）；SVG 用 `<image>` + `<clipPath>`/`<mask>`；HTML 内联 data URI 或资源目录。
- **不做**：RAW 解码、AI 抠图、专业调色工作流、非破坏调整层/图层合成（v3 再议）。
- **验收**：解码失败报 `MT-4001` 不静默降级；ICC 转换色差 ΔE≤2（测试图）；4K 解码 ≤50 ms；缓存命中 ≥95%（重复引用）。

### 2.4 anim（动画域，新）

- **职责（D-23.5 升级为 Flash 式完备引擎）**：多页、多轨道、关键帧（属性/图层/转场）、**完整缓动集合
  （incl. cubic-bezier）**、**运动路径、蒙版、符号嵌套（Flash 式 symbol）**、触发器（进入/点击/计时/交互）、
  采样器 `sample(t) -> SceneDelta`、`.mdeck` 打包（source.json / layout.bin / timeline.json / interactions.json /
  fonts / player.html）；**元数据导出 `anim.json`**（发布物是元数据，默认浏览器播放包）。
- **模型**：动画 = **布局采样**（ADR-0015）：每个关键帧在时间轴上是 `LayoutResult` 的一个采样点；
  属性动画作用于 `Scene` 图元（位置/透明度/缩放/裁剪），不改排版几何。
- **播放**：桌面/移动预览由内核采样、Flutter 渲染；发布走 `player.html`（HTML/CSS/JS，ADR-0016 单向包）。
- **不做**：任意脚本逐帧动画（`onFrame` 执行任意代码；安全与确定性）、3D、视频合成；
  插件可把元数据转成 Lottie/AE/视频等外部格式（插件运行期导出，不进内核 `Exporter`）。
- **开放规范（D-23.5）**：`.mta` 动画/交互规范公开、版本化，面向第三方播放器/交互器实现；
  见 `docs/dev/mta-animation-spec.md`（播放器契约、格式、扩展、兼容性）。
- **验收**：`sample(t)` 确定性（同 t 同输出）；预览 ≥60 fps；`.mdeck` 往返校验哈希；发布包只读校验（不可编辑）。

### 2.5 plugin host（插件域，扩展现有）

- **职责**：worker 进程管理（Tier A）/wasm 沙箱（Tier B）/声明式（Tier C）、RPC 帧、权限、预算、事务、
  命令/面板/工作区描述符注册、插件生命周期、日志。
- **全平台能力对等（D-23.6）**：三档运行时都暴露**同一套 65 个能力方法**（含移动端/鸿蒙）；
  图形/图像/动画等重活由宿主代理执行；差异只在性能与第三方库，**不允许能力阉割**或 `requires_tier_a` 降级。
- **接口**：`plugin::Host { install/enable/disable/list/invoke/command_list/workspace_descriptor/events }`；
  插件能力 API 由 `plugin-capability-model.md` 定义（与五域一一映射）。
- **红线**：H4（不碰文档内存）、一次调用 = 一个事务 = 一个 Patch、命令命名空间 `plugin.<id>.<name>`、
  不许注册内置 Exporter、Tier B 节点预算（128，默认值可显式放宽）/时间预算（2000 ms，默认值）。
- **验收**：示例插件（编号/参考文献/题库）三端跑通；崩溃回滚测试；权限拒绝测试；超时杀进程测试。

## 3. 场景图（Scene）

### 3.1 模型

```rust
pub struct Scene { pub page: PageId, pub size: Size, pub layers: Vec<Layer> }
pub struct Layer { pub z: i32, pub clip: Option<Path>, pub items: Vec<SceneItem> }
pub enum SceneItem {
    Text(TextRun),        // 字形/基线/样式；来自 layout
    Vector(SceneVector),  // 路径/填充/描边；graphics
    Image(SceneImage),    // 图像/蒙版/透明度；image
    Group(Group),         // 变换/透明度/子项；anim 属性作用点
}
```

- `Scene` 由 `LayoutResult` **无损展开**（每个字形/块/页 → 图元；`Rule`/`Image` → 图元）；
- 渲染：`Scene → raster`（CPU，参考实现）；Flutter 侧显示：`Scene → 纹理`（同一光栅器，避免两套视觉）；
- 导出：`Scene → PDF/SVG/HTML`（现有导出器改造为"从 Scene 取图元"，字形仍来自 `LayoutResult` 文本层）；
- **同源判据**：`scene(layout(x))` 的光栅与旧 `layout(x) → raster` 逐像素一致（回归门）。

### 3.2 动画与 Scene 的关系

- 每个动画轨道作用于 `Group`/`SceneItem` 的属性（transform/opacity/clip）；
- 动画采样不重新排版，只产 `SceneDelta`；布局采样点（如"逐段出现"）由 layout 重跑（预算内）；
- `.mdeck` 打包时，`timeline.json` 只存属性轨道与布局采样点索引，不存文档内容（内容在 `layout.bin`）。

## 4. 服务接口与 ABI 映射

| 内核方法 | ABI（v3） | 备注 |
|---|---|---|
| `Kernel::open/save` | `matia_kernel_open/close/save` | 打开/保存 `.mta`（含资源解包） |
| `apply(Txn)` | `matia_apply_txn` + `matia_poll_event` | 编辑事务，返回 Patch |
| `layout()` | `matia_layout` | 异步任务（大文档） |
| `scene(page)` | `matia_scene` | 序列化 Scene（FlatBuffers/CBOR，v1 先 JSON） |
| `frame(req)` | `matia_acquire_frame/present/release_frame` | 纹理/脏矩形（沿用 v1 协议） |
| `export(fmt)` | `matia_export_pdf/svg/html/mdeck` | 任务 + 进度事件 |
| `graphics()` | `matia_graphics_*` | 插件/工作区调用 |
| `image()` | `matia_image_*` | 插件/工作区调用 |
| `anim()` | `matia_anim_*` | 插件/工作区调用 |
| `plugin()` | `matia_plugin_*` | 安装/启用/命令/工作区描述符 |

- ABI 函数总数控制在 ~60；`abi/v3/functions.txt` 单一真源，CI 三方对比（Rust 导出 / 表 / Dart 生成物）。
- 错误码：内核既有 `MT-1xxx..MT-7xxx` 不动；ABI/壳层新增 `MT-8xxx`（8=bridge）。

## 5. 共享底座

| 组件 | 内容 | 纪律 |
|---|---|---|
| **Doc** | 40 节点、`props`、文本、父子、canonical 序列化 | 确定性、`.mta` 兼容矩阵（PDD §11） |
| **Txn / Undo** | 事务、Patch、`PatchSource`（Human/Ai/Plugin）、分桶撤销 | 一次调用=一事务；插件独立桶（ADR-0019） |
| **Scene** | 页面场景图（§3） | 必须可从 layout 无损重建 |
| **Resource** | 字体、图像、图形库、主题、插件资源 | 哈希寻址、缓存 key 含版本 |
| **Cache** | layout/raster/vector/image/shape 五层 | LRU + 预算上限；可诊断命中率 |
| **Diag** | 排版诊断、性能计时、错误码、插件日志 | 三端一致；UI 可读 |
| **调度** | 任务队列（排版/导出/插件/解码）、渲染线程 | UI 线程只做 <1 ms 调用 |

## 6. 确定性（不降级）

1. 同输入 + 同插件版本 → 三产物字节相同（跨平台）；
2. 字体/图像/图元顺序固定（排序键显式，不依赖 HashMap 迭代）；
3. 浮点纪律：`line/`、`page/`、`shape/`、`graphics/` 几何禁止 `f32/f64`（扩 G2b R1 扫描目录）；
   导出到 SVG/TikZ 的字符串化是唯一浮点通道（同 `outline.rs::q()`，每域只许一个）；
4. 插件结果参与确定性：插件版本进缓存 key；Tier B 降级必须显式标记（不许静默）；
5. 兼容基线：三产物 sha 变化必须走 ADR + bless（沿用现有门禁）。

## 7. 性能预算（release，内核侧）

| 项 | 预算 | 现状 |
|---|---|---|
| 排版 | ≤30 ms/页 | 20 ms/页（dev） |
| 整页光栅 | ≤15 ms/页 | 13.8 ms/页 ✓ |
| 局部重绘（改 1 字） | ≤2 ms | 80 µs ✓ |
| Scene 展开 | ≤2 ms/页 | 新增，需测 |
| 图形场景合成 | ≤8 ms/帧（1080p，200 图元） | 新增 |
| 图像 4K 解码 | ≤50 ms | 新增 |
| 动画采样 | ≤1 ms/帧 | 新增 |
| 导出 PDF/SVG/HTML | ≤30 ms/页（单形态） | 18 ms/页（build 口径）✓ |
| 插件钩子 | 200 ms（桌面）/2000 ms（鸿蒙） | 规格已有 |

## 8. crate 结构与迁移顺序

### 8.1 目标 crate 图

```
matia-core       文档/排版/字体/shape/render/raster（现状 + layout::Service 包装）
matia-graphics   矢量域（新）
matia-image      图像域（新）
matia-anim       动画域（新）
matia-plugin     插件（现有 + host/worker/RPC/描述符）
matia-presenter  命令/撤销/选择/编辑/插件 API（现状）
matia-kernel     组合门面 + 服务编排（新，ABI 唯一出口）
matia-ffi        C ABI v3（薄层，转调 kernel）
matia-cli        CLI（改走 kernel）
```

依赖方向：`kernel → {core, graphics, image, anim, plugin, presenter}`；`presenter → core`；
`ffi → kernel`；**禁止反向依赖**（沿用 PDD §10.1）。

### 8.2 迁移顺序（K 队列，见 work-split §2.11）

1. **K0 门面**：建 `matia-kernel`，把 open/layout/frame/export 包进去；FFI 转调；旧测试全绿（行为零变化）。
2. **K1 graphics**：`matia-graphics` + `PageItem::Vector` + 三格式导出 + 参数化图库（12 类）；
   **K1-A 素材库与约束**（`asset_library.json` schema + 校验器 + `MT-86xx` 诊断，规范见 `asset-library-spec.md`）。
3. **K2 image**：扩解码/缩放/ICC/裁剪/蒙版/SMask/缓存 + **调整/滤镜/批处理/色彩管理**（完善引擎，默认 UI 只给插图处理）。
4. **K3 anim**：时间轴/采样/`.mdeck` 打包 + 播放器样例 + **完整动画引擎（运动路径/蒙版/符号嵌套/完整缓动/`anim.json` 元数据）**，
   规范见 `mta-animation-spec.md`。
5. **K4 plugin host**：worker/RPC/三档/工作区描述符（与 MIG-4 并行）。
6. **K5 收口**：Scene 统一、缓存/性能、像素对照、文档与不变量更新。

**顺序理由**：K0 不改变任何行为，先把"谁调谁"理顺；K1/K2 是图像工作区的前置；K3 依赖 K1/K2；
K4 依赖五域接口稳定；K5 是质量收口。

## 9. Q3/Q4/Q5/Q6/Q8/Q10 已拍板（2026-12-14 D-23）

| # | 最终口径（详见决策台账 D-23） |
|---|---|
| Q3 | 图像引擎完善（调整/滤镜/批处理/色彩管理）；默认 UI 只给"插图处理"，专业功能插件扩展 |
| Q4 | 默认基础矢量；插件定义素材库/属性/约束，宿主校验穿模 → `MT-86xx`（`asset-library-spec.md`） |
| Q5 | 动画引擎功能完备（Flash 式、与矢量结合）；导出元数据（`anim.json`）；默认浏览器播放包；规范公开（`mta-animation-spec.md`） |
| Q6 | 插件全平台能力对等（65 方法），重活宿主代理；取消能力阉割 |
| Q8 | 先桌面 → 移动 → 鸿蒙；架构按三端设计 |
| Q10 | 鸿蒙最后做；无第一帧则降级只读+预览发布 |
