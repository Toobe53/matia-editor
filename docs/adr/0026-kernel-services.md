# ADR-0026：内核服务化——排版 / 矢量 / 图像 / 动画 / 插件五域一个内核

- **日期 / Date**：2026-12-14
- **状态 / Status**：**已接受（方向）**——老板 m02210 拍板"新增对 core 内核的设计，要支持排版、矢量图绘制、
  图像处理、动画设计、插件引擎整合在一起"；**具体接口细节待老板拍板（见 `progress/待你拍板-内核与换壳设计细节.md` Q1–Q10）**
- **决策人 / Decision owner**：项目负责人（老板）　**评审人**：内核 owner、排版 owner、图形/图像/动画 owner、插件 owner
- **关联 / Related**：ADR-0001（图像引擎自研，不变）；ADR-0002（`Length` 定点，不变）；ADR-0006（功能只在 presenter）；
  ADR-0015（动画=布局采样）；ADR-0016（`.mdeck` 单向发布包）；ADR-0018（HarfBuzz）；
  ADR-0019/0021/0022/0027（插件）；ADR-0020（像素对照两准则）；ADR-0025（Flutter 单壳）；
  `docs/dev/kernel-architecture.md`（实施规格）
- **落地 / Implementation**：新增组合门面 crate `matia-kernel`（ABI 唯一出口）+ 三个能力 crate
  （`matia-graphics` / `matia-image` / `matia-anim`）+ 插件宿主并入 `matia-plugin`（新增 host 侧）；
  任务见 `docs/dev/work-split.md` §2.11 内核服务化队列（K 队列）

---

## 1. 背景 / Context

v1 的内核是"能排版、能出三格式"的最小闭环：`matia-core`（doc / layout / render / raster / font / shape）、
`matia-presenter`（命令、撤销、选择、编辑）、`matia-ffi`（14 个 C 函数，只够开文档/排版/出帧）。
v2 的四个新工作区与"插件是灵魂"把能力面一下子拉宽：

- 图像工作区要**矢量图形绘制**（参数化物理图、标注、箭头、吸附）与**图像处理**（解码、缩放、ICC、裁剪、蒙版）；
- 演示工作区要**动画设计**（时间轴、关键帧、触发器、采样）且输出 `.mdeck` 播放包；
- 交互工作区要**数据 + 自定义逻辑**（题库/表单/成绩），逻辑由插件提供；
- 插件要能调用"引擎的全部能力"，而不只是改文档文本。

如果每个新能力都各造一套数据结构、各写一套导出，会出现"五套模型、五套缓存、三产物不同源"。
因此内核必须**一个进程、一个文档模型、一套确定性规则**，五个能力域以**服务**的形式共享底座。

## 2. 选项 / Options

| 选项 | 说法 | 问题 |
|---|---|---|
| A 保持现状，功能直接塞 `core` | 最快 | `core` 会膨胀成上帝 crate；插件拿不到清晰能力面；导出路径分叉 |
| B 每能力一个独立进程/服务 | 最解耦 | 三端部署复杂；帧延迟与共享缓存不可控；移动端内存翻倍 |
| C **单进程内核 + 五域服务 + 组合门面**（采纳） | 共享 Doc/Scene/Time/Resource/Diag；对外只有一个 ABI | 需要一次服务化重构（4–6 周） |
| D 把能力全放 presenter | 壳最薄 | 引擎能力耦合 UI 状态，CLI/插件/FFI 无法复用；违反 ADR-0006 分层 |

## 3. 决定 / Decision

### 3.1 一个内核，五域服务

```
matia-kernel（组合门面，唯一对外出口）
├─ ① layout   排版：文档模型、断行、分页、禁则、网格、编号、注区、目录、三产物
├─ ② graphics 矢量：路径、参数化图形、标注箭头、吸附/对齐、SVG/TikZ/PDF 路径算子
├─ ③ image    图像：解码、缩放、ICC/色彩、裁剪、蒙版、alpha、DPI、资源缓存
├─ ④ anim     动画：时间轴、关键帧、缓动、触发器、采样器、.mdeck 打包
└─ ⑤ plugin   插件宿主：worker 进程/RPC、权限、预算、事务、命令/面板/工作区描述符
共享底座：Doc 模型（40 节点）/ 事务与撤销 / 资源管线 / 缓存 / 诊断 / 调度 / 确定性序列化
```

- **服务之间只通过内核内部接口与共享底座通信**，不绕开事务直接改文档；
- 对外（FFI、CLI、插件 ABI）**只暴露 `Kernel` 门面**，不暴露内部 crate；
- 五域都可以被插件调用（能力矩阵见 ADR-0027），但**三产物（PDF/SVG/HTML）只能由内核导出器产生**，
  插件通过改文档/场景参与，不许注册内置 `Exporter`（继承 ADR-0019 的边界）。

### 3.2 场景图（Scene）是五域的共同货币

- 排版产出 `LayoutResult`（几何 + 字形 + 块文本）→ 转成**页面场景图** `Scene`（页面 → 图层 → 图元）；
- 矢量图形、图像、动画层都是 `Scene` 的图元（`SceneItem::Vector / Image / Text / Group / Clip`）；
- 渲染（屏幕纹理）= `Scene → raster`；导出 = `Scene → PDF/SVG/HTML`；
  `LayoutResult` 仍是"三形态同源"的唯一素材层（ADR-0011），`Scene` 是它的**可视化展开**，不改变排版结果。
- 动画 = 在 `Scene` 上做**属性/图层**采样（ADR-0015 的延伸）：`sample(t) → SceneDelta`；
  布局本身仍按时间轴采样点重新求值，动画不改排版几何（除布局采样点）。

### 3.3 数字与边界

| 域 | 必须支持 | 明确不做（v2） |
|---|---|---|
| layout | 现有 40 节点 / 编号 / 目录 / 注区 / 表格 / 图 / 三格式 | 嵌套表格、竖排（M2） |
| graphics | 路径（SVG path 子集）、12 类参数化图形、标注/箭头/尺寸线、吸附与对齐、SVG/TikZ/PDF 导出；**插件可声明的素材库、素材属性与约束校验**（越界/穿模/属性不符 → 排版错误 `MT-86xx`，见 `asset-library-spec.md`） | 自由曲线手绘（M5）、位图滤镜、图层蒙版、3D |
| image | **完善的图像处理引擎（D-23.3）**：PNG/JPEG/WebP 解码、缩放（Lanczos/双线性）、ICC→sRGB、裁剪、矩形/圆/路径蒙版、alpha/SMask、DPI、**亮度/对比度/饱和度等调整、滤镜算子、批处理、缩略图缓存**；默认 UI 只暴露"插图处理"，专业功能由插件扩展 | RAW 解码、AI 抠图、专业调色工作流、图层合成（v3 再议） |
| anim | **功能完备的动画引擎（D-23.5）**：多页、多轨道、关键帧、**完整缓动集合（含 cubic-bezier）**、**运动路径、蒙版、符号嵌套（Flash 式）**、进入/强调/转场/触发器、`sample(t)`、`.mdeck` 打包（ADR-0016）、**元数据导出 `anim.json`**、默认浏览器播放包；规范见 `mta-animation-spec.md` | 任意脚本逐帧动画（安全边界）、3D、视频合成（插件可把元数据转成 Lottie/AE/视频等外部格式） |
| plugin | **全平台能力对等（65 方法，D-23.6）**：桌面/移动/鸿蒙同一套能力面；Tier A/B/C 只是运行时实现与性能差异，**不再按平台阉割能力**；移动/鸿蒙的图形/图像/动画重活由宿主代理执行；命令/面板/工作区/主题/导出钩子 | 插件注册内置 Exporter、插件持有 `*mut Node`（H4） |

### 3.4 组合门面 `matia-kernel`

```rust
pub struct Kernel { /* 打开的内核实例：Doc + Cache + Services */ }

impl Kernel {
    pub fn open(bytes: &[u8], opts: OpenOpts) -> Result<Kernel, KernelError>;
    pub fn save(&self) -> Result<Vec<u8>, KernelError>;
    pub fn apply(&mut self, txn: Transaction) -> Result<Patch, KernelError>;
    pub fn layout(&mut self, opts: LayoutOpts) -> Result<Arc<LayoutResult>, KernelError>;
    pub fn scene(&self, page: usize) -> Result<Arc<Scene>, KernelError>;
    pub fn frame(&mut self, req: FrameRequest) -> Result<Frame, KernelError>;  // 纹理/脏矩形
    pub fn export(&self, fmt: ExportFormat, opts: &ExportOpts) -> Result<Vec<u8>, KernelError>;
    pub fn graphics(&self) -> &graphics::Service;   // 插件与工作区可用
    pub fn image(&self) -> &image::Service;
    pub fn anim(&self) -> &anim::Service;
    pub fn plugin(&self) -> &plugin::Host;
}
```

FFI（`matia-abi` v3）是 `Kernel` 的 C 投影：**只加不删**，错误码统一 `MT-8xxx` 段；每增加一个能力，
先在 `Kernel` 加方法，再在 ABI 加函数，最后在 Dart 侧生成绑定。

### 3.5 确定性与性能（不降级）

- 同输入 + 同版本 → 同字节：字体、图元顺序、动画采样、插件结果都必须固定；
  插件不允许引入平台相关浮点（`shape/`、`line/`、`page/` 的定点纪律扩大到 `graphics/` 几何）。
- 内核预算（release）：排版 ≤30 ms/页、整页光栅 ≤15 ms/页（现状 13.8 已达标）、
  图形场景合成 ≤8 ms/帧（1080p）、图像 4K 解码 ≤50 ms、动画采样 ≤1 ms/帧、插件钩子 ≤200 ms（桌面）。
- 缓存分层：`LayoutCache`（增量重排）/ `RasterCache`（页纹理 LRU）/ `VectorCache`（路径细分/批处理）/
  `ImageCache`（解码纹理，按内存上限 LRU）/ `ShapeCache`（原有）。缓存 key 必须含插件版本与资源哈希。

## 4. 后果 / Consequences

**正面**

- 五域共享 Doc/Scene/Time/Resource，三产物继续同源；插件有了清晰的能力面（ADR-0027）；
- Flutter 壳只需 `Kernel` 一个门面 + 帧通道，ABI 面可控（约 60 函数）；
- CLI / 插件 / FFI / 测试全部复用同一条内核路径（确定性可证）。

**负面**

- 一次 4–6 周服务化重构（K 队列），期间 v1 壳冻结、v2 功能停摆；
- 新增 3–4 个 crate，编译时间与门禁时长增加 → 继续用 `make fast` / `make land` / `make gates` 分档
  （`docs/dev/ai-velocity-guide.md`）；
- 场景图与 `LayoutResult` 双模型需要"同源"测试（scene 必须可从 layout 无损重建，且像素对照）；
- 图像/动画/插件的性能与内存约束需要新的基准与门禁（`flutter-shell-spec.md` §9/§11）。

## 5. 迁移顺序（K 队列，详见 work-split §2.11）

| 阶段 | 内容 | 出口 |
|---|---|---|
| K0 | `matia-kernel` 门面 + ABI v3 冻结；现有能力（open/layout/frame/export）迁移到门面 | 旧 14 函数语义不变，CLI 全绿 |
| K1 | graphics 域：路径/参数化图形/标注/吸附 + SVG/TikZ/PDF 导出 | 图像工作区可用；参数化图形三产物一致 |
| K2 | image 域：解码/缩放/ICC/裁剪/蒙版/SMask/缓存 | 图像工作区可用；PDF alpha 有 SMask |
| K3 | anim 域：时间轴/采样/`.mdeck` 打包 | 演示工作区可用；播放包可播 |
| K4 | plugin host：worker 进程/RPC/三档/工作区描述符 | 示例插件三端跑通 |
| K5 | 场景图统一 + 缓存/性能收口 | 三产物像素对照 + 性能报告 |

**不动的东西**：既有 268 个测试、353 条不变量、三产物字节基线（除编号默认等已批准变更）——
K 队列只加能力，不改排版结果；任何行为变化都要单独 ADR + bless。

## 6. 推翻条件 / Revisit

1. `matia-kernel` 门面让排版关键路径回退 >10%（对比 K0 前基线）；
2. 五域服务化导致确定性（三产物 sha）无法维持，且无法用接口边界修复；
3. Scene 统一后导出器出现不可接受的复杂度（>2 倍代码量且无像素收益）——则 Scene 降为"仅渲染用"，导出仍走 LayoutResult；
4. 插件能力接口（K4）被证明无法在安全隔离下实现——先冻结 P1–P4，回到 ADR-0019/0021 讨论。

## 7. 修订记录 / Amendments

### 2026-12-14 D-23（Q1–Q10 拍板回填）

- **图像域升级（D-23.3）**：原"不做滤镜/特效"作废——内核要有**完善的图像处理引擎**（调整、滤镜算子、批处理、
  色彩管理、缩略图缓存）；但**默认 UI 只暴露"插图处理"**，专业功能由插件提供；新增 `image.adjust`、
  `image.filter` 两个插件能力方法（能力总数 61 → 65）。
- **矢量域新增素材库（D-23.4）**：插件可声明素材库、素材属性与约束（如"烧杯只能装液体"），宿主在放置/
  排版时校验（穿模、越界、属性不符 → `MT-86xx` 排版错误，不静默）；规范见 `docs/dev/asset-library-spec.md`；
  新增 `graphics.asset_define`、`graphics.constraint_check` 两个方法。
- **动画域升级（D-23.5）**：原"固定缓动、不做符号嵌套"作废——升级为**功能完备的 Flash 式动画引擎**
  （完整缓动含 cubic-bezier、运动路径、蒙版、符号嵌套），与矢量图形深度结合；**导出的是元数据**
  （`anim.json` / 时间轴描述），默认发布**浏览器播放包**；`.mta` 动画规范公开、面向第三方播放器/交互器
  （见 `docs/dev/mta-animation-spec.md`）；仍不做任意脚本逐帧（安全与确定性）。插件可把元数据转成
  Lottie/AE/视频等外部格式（插件运行期导出，不进内核 `Exporter`）。
- **插件全平台对等（D-23.6）**：取消原 Tier B 能力子集；三档运行时（桌面 CPython / 移动·鸿蒙 WASM /
  声明式）能力面相同（65 方法），差异只在性能与第三方库；重活由宿主代理，不允许 `requires_tier_a` 式降级。
