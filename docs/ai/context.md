# 模块地图与常见任务（AI 上下文补充）

> **2026-12-14 第二批转向后更新（K0/K1-a 骨架已建）**：UI 全套 Flutter 单壳（ADR-0025）、内核服务化五域（ADR-0026）、
> 插件能力模型（ADR-0027）。本文件的"状态"列区分【已有】、【骨架】与【待建】：`matia-kernel` 门面骨架已建
> （K0-a/K0-b，graphics 等域模块仍为占位）、`matia-graphics` 仅节点/路径骨架（K1-a，未接渲染/PageItem/导出）；
> 其余待建模块今天不存在，别假设有。
> 自证：`ls crates | grep -E 'image|anim|abi'`（今天为空；`matia-graphics`/`matia-kernel` 已建骨架）；
> `grep -rn 'dart:ffi' crates/`（0）；
> `grep -c no_mangle crates/matia-ffi/src/lib.rs`（14，过渡面）。
> 架构细节：`docs/dev/flutter-shell-spec.md`、`docs/dev/kernel-architecture.md`、`docs/dev/plugin-capability-model.md`；
> 任务队列：`docs/dev/work-split.md` §2.10–§2.12。

## 四层与依赖方向（箭头不许反向）

```
flutter/（Dart 单壳，七路由）
   └──只经──► matia-abi（C ABI v3，函数表单一真源 abi/v3/functions.txt）
                 └──► matia-kernel（门面：open/save/apply/layout/scene/frame/export/…）
                        ├──► matia-core {geom, doc, line, layout, font, shape, render}
                        ├──► matia-graphics / matia-image / matia-anim（新，五域中的三域）
                        ├──► matia-presenter {commands, undo, plugin_api}   （业务只在这层）
                        └──► matia-plugin（宿主侧；插件进程/沙箱外，跨 FFI 用 id，不碰内存）
```

- **H5**：Dart 不许写业务（判断/计算/编号/权限/撤销合并）。**H6**：壳只依赖 ABI 生成的 `matia_ffi.dart`，
  不许直连内核内部 crate。**H7**：工作区描述符只按 12 种面板白名单渲染，不执行描述符里的代码/URL。

## 模块职责（一句话）

| 模块 / crate | 职责 | 禁止 | 状态 |
|---|---|---|---|
| `matia-core::geom` | 定点数 `Length`（1/1000pt） | f64 参与布局 | 已有 |
| `matia-core::doc` | 语义树 `.mta` 序列化/迁移（format v3） | 静默丢字段 | 已有 |
| `matia-core::line/kp` | Knuth-Plass（Box/Glue/Penalty，千分比整数） | f64 | 已有 |
| `matia-core::line` | tokenizer（禁则、中西文胶）、`Token` | f64；禁则不得按"字符"判 | 已有，T-23 簇化 |
| `matia-core::layout` | 树/文本→页面（行+字形位置）、`page_point` 坐标契约 | 自己算设备坐标 | 已有 |
| `matia-core::font/outline` | 度量（skrifa 只读表）+ 字形轮廓 | 换字体文件（6 条度量断言会红） | 已有 |
| `matia-core::shape` | HarfBuzz 适配：26.6↔1/1000pt 整数换算、`ShapedRun`、features | 出现 `break_/paginate/justify`；经 f32/f64；依赖 system font | 已有 T-21/22/25；T-23/24 待做 |
| `matia-core::render` | v1 三投影（PDF/SVG/HTML）历史实现 | 各自做 y 翻转 | **冻结**（v1 基准）；K1 后迁 `matia-graphics::render` |
| **`matia-graphics`** | **图形域**：路径、12 类参数化图形、标注箭头、吸附、SVG/TikZ/PDF 矢量导出、Scene 矢量图元 | f32/f64；图层蒙版/滤镜/位图特效；M5 前不做手绘压感 | **骨架（K1-a：仅节点/路径）**，未接渲染/PageItem/导出 |
| **`matia-image`** | **图像域**：PNG/JPEG/WebP 解码、缩放/ICC/裁剪/蒙版/SMask、缩略图缓存 | 滤镜/调色/图层合成（非目标） | **待建（K2）** |
| **`matia-anim`** | **动画域**：时间轴/关键帧/固定缓动/触发器、`sample(t)`、`.mdeck` 数据面 | 脚本动画/3D/视频合成 | **待建（K3）** |
| **`matia-kernel`** | **门面**：五域 + 共享底座（Doc/Txn/Scene/Resource/Cache/Diag）唯一稳定面 | 暴露内部类型给壳；绕过 budget 统计 | **门面骨架已建（K0-a/K0-b）**；graphics 等域模块仍为占位 |
| **`matia-abi`** | **C ABI v3**：函数表单一真源、版本化、错误码、绑定生成 | 手工两份函数表；生命周期不确定的裸指针 | **待建（MIG-0）**（现有 `matia-ffi` 14 函数为过渡） |
| **`flutter/`** | **单壳**：七路由（/editor /image /motion /interactive /publish /settings /workspace/*）、IME、触控、多窗口 | Dart 业务（H5）；直连内核 crate（H6）；执行描述符代码（H7） | **待建（MIG-0…5）** |
| `matia-presenter` | 命令表（内置 230 条）、撤销栈、patch 事务、插件端口 | 壳层含业务；依赖 `matia-plugin` | 已有；迁移不改语言 |
| `matia-plugin` + 能力模型 | 插件引擎：清单/权限/CPython 或 wasmi/超时/`matia` 宿主模块/61 方法/工作区描述符 | `&mut Tree`/`&mut Node`/`*mut Node`（H4）；注册内置 Exporter | 骨架+Mock 已有；真实运行时与五域能力 **待建（P1–P4）** |
| `crates/matia-desktop` | v1 egui 壳，行为基准与实测对照 | 加新功能（冻结在 `c989f26`） | 冻结 |

## 迁移线（三队列，顺序 K → MIG → P）

1. **K 队列（内核）**：K0 `matia-kernel` 门面（行为零变化）→ K1 graphics → K2 image → K3 anim → K4 插件宿主接五域 → K5 收口。
2. **MIG 队列（壳）**：MIG-0 工程基座/ABI/绑定 → MIG-1 帧显示闭环 → MIG-2 七工作区 UI+IME → MIG-3 导出/打包 → MIG-4 五域接线 → MIG-5 三端/鸿蒙/性能收口。
3. **P 队列（插件）**：P1 五域能力 API（61 方法）→ P2 描述符渲染器（12 面板）→ P3 六个行业示例插件 → P4 真实运行时（A/B/C）→ P5 CLI 热加载/check。

> 旧批次 1–6（T-xxx 任务）**冻结**，不再派新活；缺陷照常修，但新能力一律进 K/MIG/P 队列。

## 常见任务 → 改哪里

| 要做什么 | 改这些文件 | 必须补的测试 |
|---|---|---|
| 改断行策略 | `matia-core/src/line/kp.rs`、`line/mod.rs` | `line.verify.md` |
| 加一种节点 | `matia-core/src/doc/mod.rs` + `layout` 抽取 | `doc.verify.md` |
| 改版面参数 | `layout::PageSetup`（字段只增不删） | `layout` 单测 + 样张对比 |
| 调字体度量/轮廓 | `font` / `outline.rs` | `test_*_deterministic` |
| 接/改 shaping | `shape/` + `line/mod.rs::Token` + `layout/build.rs::place_line` | shaping 单测 + 阿拉伯文样张 + 禁则/断点仍绿 |
| **加图形能力** | `crates/matia-graphics`（K1-a 骨架）、`matia-kernel` 门面、`abi/v3/functions.txt` 加函数 | 图形渲染单测 + 三产物字节不变 + 预算（合成 ≤8 ms/帧） |
| **加图像能力** | `crates/matia-image`（新）、同上 | 解码/缩放/ICC 单测 + 4K ≤50 ms + 内存上限 |
| **加动画能力** | `crates/matia-anim`（新）+ `Scene::sample(t)` + `.mdeck` 输出 | 采样 ≤1 ms/帧 + player 回放一致 |
| **加 ABI 函数** | `abi/v3/functions.txt`（单一真源）→ 生成 Dart 绑定 → `matia-abi` 实现 | ABI 契约测试（签名/错误码/生命周期）+ 源快照 |
| **加 Flutter 页面/交互** | `flutter/lib/routes/*`、`flutter/lib/widgets/*` | widget 测试 + golden（3 尺寸）+ `flutter analyze` 0 error |
| **加插件能力 API** | `presenter/plugin_api.rs` + `matia-plugin` + `plugin-capability-model.md` 矩阵 + 权限 | 权限拒绝用例 + 插件崩溃不影响宿主 + Tier B 节点/时间上限 |
| **加插件工作区面板** | 12 面板白名单（`plugin-capability-model.md`）+ 内核 `WorkspaceDescriptor` + Flutter 渲染器 | 描述符合法/非法用例 + H7 不执行代码 |
| **加插件命令/撤销** | `presenter/commands.rs`（内置表不动）+ `plugin_cmds.rs` + `undo.rs` | 前缀断言 + 内置 230 条计数不变 + 不跨插件合并 |
| **改设计/主题** | `design/matia-ui/tokens.css`（单源）→ 生成 Dart tokens；`docs/dev/design-system-v3.md` | `check_design` 0 问题 + golden 更新需 ADR |

## 已知坑（踩过的 + 转向后必踩的）

### 已踩过（代码里有回归测试）

1. KP 的 parfillskip：末行必须豁免 tolerance 与 badness，否则正文被断成碎行。
2. 断点→字形映射：胶项没有字形，必须用**前缀计数**而不是"取到段尾"。
3. 空白字符宽度要计入 x，否则英文词会粘连。
4. 坐标：PDF 原点在左下，只允许在 `render/pdf.rs::to_pdf_space` 翻转。
5. `text` 转义：先解 `\\` 再解 `\t` 会错，必须单遍扫描。
6. `pt()` 丢负号：`milli/1000` 与 `milli%1000` 混用会把 `-0.969` 写成 `0.969`。
7. 分页判断放在行落地之后 → 每页末行压到版心外（8.6–31pt）。

### 转向后必踩（还没踩，但一定会踩）

8. **HarfBuzz 的 `cluster` 是字节索引**，`Token` 数 ≠ 字符数；任何"第 i 字符 = 第 i token"假设都会错。
9. **26.6 定点换算别过 f32**，ARM 与 x86 能差 1ulp，长行累积到断点漂移。
10. **`undo.rs::mergeable` 用 `discriminant` 比较来源**：加 `Plugin(String)` 后必须改成精确比较。
11. **插件命令不许进 `COMMAND_COUNT`**（`registry().len() == 230` 是三端一致硬门）。
12. **插件标题不许进 i18n 5 语言 key 集合**，走插件自带 `title` 字段回落。
13. **shaping 缓存键不能含指针/时间/迭代顺序**；features 用 bitset 而不是 `Vec<String>`。
14. **`shape/` 与 `matia-graphics` 已纳入 G2b R1 扫描**（`R1_SCAN_ROOTS` 含 line/page/shape/edit 与 `crates/matia-graphics/src`），别再造第二个浮点通道。
15. **Flutter 帧通道别在 Dart 里做像素转换**：MIG-1 先用 `ui.Image` 回退（一次拷贝），零拷贝通道按平台表接入；
    所有拷贝路径都要进 budget 统计，否则"三端一致"在低端机上破。
16. **业务逻辑进 Dart 会同时破三端一致和测试**（H5）：任何判断/计算先问"内核有没有"。
17. **ABI 在 MIG-2 后冻结**：改 ABI 必须同步生成的 Dart 绑定 + 契约测试 + 七路由回归，否则界面返工。
18. **插件描述符不是小程序**：除 M3 的 webview 白名单外，不给执行能力（H7）；新面板类型要 ADR。
19. **五域 budget 在内核侧统计**（`core/budget.rs` 已有），壳层自测不算数；CI 用内核计数判定。
20. **v1 冻结壳仍依赖旧 `render/` 路径**：K1 迁移投影时要保留字节一致性，`make gates` 的样张 sha 是唯一裁判。
