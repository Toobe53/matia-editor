# 待你拍板：把桌面 UI 从 egui 换到 Flutter，性能值不值？

> 日期：2026-12-14 · 评估基线：HEAD `c989f26`（v1 代码冻结）· 机器：Apple M2 / 24 GiB / macOS
> 结论先行：**纯性能不值得换；战略上（移动/平板/鸿蒙 + 强动效 + 新 UI）可能是对的时间点。**
> 本文件只评估，不改代码、不改 ADR。

---

## 1. 一句话结论

今天这套 UI 的耗时 **99% 在自研引擎（排版 + 光栅化），不在 egui**。换 Flutter 不改变引擎耗时，
只会替换「面板系统 + 输入/IME + 纹理上屏」这一层，最多持平；启动、内存、跨语言边界还会略变差。
Flutter 真正的收益在**桌面以外**（Android/iOS/鸿蒙平板）和**动效/触屏/无障碍**，那是产品范围问题，
不是性能问题。

---

## 2. 先看数字：当前壳到底慢在哪（本机实测 / 仓库记录）

### 2.1 本机现测（release，HEAD `c989f26`，空载）

```bash
target/release/matia-desktop --smoke-test   # 打开样张 → 排版 → 光栅 → 3 帧 UI → 导出 PDF → PNG
```

| 指标 | 实测 |
|---|---|
| 墙钟（进程起 → 自检完成） | **0.17–0.21 s**（3 次） |
| 峰值 RSS | **139 MB**（146,325,504 B） |
| `out/Matia.app` 体积 | **49 MB**（universal，Intel + Apple 芯片） |
| 首屏光栅 | 1024×1448，8.26% 墨像素 |

### 2.2 仓库已记录的引擎侧数字（与 UI 框架无关）

| 项 | 数值 | 出处 |
|---|---|---|
| 排版（layout） | 20 ms/页（dev，2 页样张）；纯口径待 T-032/T-056 | `docs/dev/desktop-shell.md` §5.1 |
| 整页光栅（release） | **13.8 ms/页** | 同文件 §1 |
| 局部重绘（改 1 字） | **release 80 µs** / debug 4.04 ms | `docs/dev/worker-requests.md` R-14 |
| 改 1 字重排 | 1 ms 级 | 同上 |
| 导出 PDF | 18 ms/页（build 口径，含排版） | `docs/dev/perf-measurement.md` §3.4 |
| 预算 | 打字 E2E ≤16 ms；翻页 ≤50 ms；单形态导出 ≤30 ms/页；100 页 B1 ≤3000 ms | D-20 / `budget.rs` |

### 2.3 当前 UI 的技术形态（决定了换框架能改什么）

```
matia-core 排版 ──> CPU 光栅化器（13.8 ms/页 release）──> RGBA8
   ──> egui::TextureHandle ──> glow(OpenGL) ──> 屏幕
```

- 页面文字**不走 egui 的文本渲染**，是自研光栅器 + 一张纹理（ADR-0003 已定）。
- egui 只负责：五个面板、菜单、命令面板、对话框、光标/预编辑串、一次纹理 blit。
- 同进程直调，**零 FFI**（`docs/dev/desktop-shell.md` §2.1）。
- 壳 = 16.3k 行 Rust（`app.rs` 7.3k、`engine.rs` 3.0k、`editor.rs` 2.1k、其余 ~4k），
  其中真正「UI 框架相关」的约 10k 行。

**所以换 Flutter 后：13.8 ms/页光栅、1 ms 重排、5.9 MB/页纹理、目录/大纲计算……一分不少。**
换掉的只是每帧几毫秒的面板绘制与输入处理。

---

## 3. Flutter 会更快还是更慢（分场景）

| 场景 | 现在（egui） | 换 Flutter 后预期 | 判断 |
|---|---|---|---|
| **打字延迟** | 改 1 字 80 µs 重绘 + 光栅；输入同线程直达 | 多一层 Dart↔Rust FFI + 平台输入通道；Flutter 管线通常多 1 帧（60 Hz 16.7 ms） | **持平或略差**；预算 16 ms 仍可满足，但不会更快 |
| **翻页** | 整页光栅 13.8 ms（release）阻塞 UI 线程 1 帧 | 引擎成本不变；Flutter 可把光栅放后台 isolate/线程，UI 不掉帧 | **Flutter 略好**（但 egui 加页缓存 + 后台光栅也能达到，成本 <1 周） |
| **缩放** | 换分辨率重光栅 13.8 ms/页 | 同样重光栅；纹理上传多一次拷贝（除非做平台零拷贝纹理） | **持平或略差** |
| **长文档滚动** | 当前壳无连续滚动（翻页式）；M2 要加页缓存/预取 | Flutter 保留式控件 + 光栅线程，滚动更顺；页纹理成本相同 | **Flutter 略好**（M2 特性，非今天） |
| **面板/列表/设置页** | immediate-mode 每帧重建，简单面板亚毫秒级 | Flutter 保留式，GPU 合成，120 Hz 稳 | **Flutter 明显好**（但绝对值都很小） |
| **动效预览（v2 演示）** | 手写 tween/帧驱动，能做但费工 | Ticker/AnimationController/GPU 合成成熟 | **Flutter 明显好**；但发布形态是 `player.html`（浏览器），不在 Flutter 里跑 |
| **冷启动** | 0.17–0.21 s（含打开+排版+光栅+自检） | 多 Dart AOT + Flutter 引擎初始化；公开数据 macOS ~244 ms（仅框架启动） | **egui 更好** |
| **常驻内存** | 峰值 139 MB（含字体 10 MB + 2 页布局） | + Flutter 引擎/Skia 约 40–60 MB；有文档时核心内存占大头 | **egui 更好** |
| **安装包** | 49 MB universal | Flutter 桌面单架构约 30–44 MB（公开数据）+ Rust 核心 | 大致同量级，Flutter 略大 |
| **中文 IME** | 已自建（锚点 + 预编辑串，T-E6 完成，可跑） | Flutter 走平台 IME，理论上更成熟；自定义编辑器要接 `TextInputClient`，候选窗定位仍需调 | **不确定**（要 spike） |
| **无障碍/读屏** | egui 有 AccessKit，但桌面读屏覆盖弱 | Flutter Semantics 成熟 | **Flutter 更好** |
| **多窗口**（ADR-0010） | eframe 有多视口（当前壳未用） | 桌面多窗口 API 2026 年仍是 **preview**（Flutter 3.44 与 Canonical 合作预览） | **风险项** |
| **移动端/鸿蒙** | egui 移动端弱（触摸/手势/IME/商店审核要自建） | Flutter 移动端成熟；鸿蒙走社区 fork | **战略上 Flutter 明显更强** |

---

## 4. 换 Flutter 的隐藏成本（性能相关）

1. **跨语言帧传输**：一页 1024×1448 RGBA = **5.9 MB**。默认 FFI 拷贝 + Dart `ui.Image` 上传，
   翻页/缩放时多 2–5 ms；要平滑就得做**平台零拷贝纹理**（macOS IOSurface/Metal、Windows D3D11 共享纹理、
   鸿蒙 DMA），每平台一个小插件。好消息：现在的局部重绘只产脏矩形，打字只传小块。
2. **双运行时**：Dart AOT + Rust；启动 +200–400 ms、内存 +40–60 MB，换来的是 UI 生态。
3. **IME/光标/选区要重接**：现在 `editor.rs` 的编辑状态在 Rust（好），但 Flutter 侧要把
   按键/预编辑/候选窗事件送进来再取回 caret/selection——这是最容易回归的一块（当年 T-E6 花了整批）。
4. **门禁与测试要重建**：现有 `--smoke-test` 的 CPU 无头画布（同一个 `draw()` 出 PNG，与真窗口逐像素对照）、
   6 条断言、截图比对、23 步 `make gates`，其中 UI 部分要换成 Flutter integration test / golden；
   桌面 golden 跨平台易 flaky，这是质量体系的一次降级风险。
5. **包体/签名/分发**：Flutter 桌面要带引擎，macOS 公证、Windows 安装器、自动更新全部重做。

---

## 5. 迁移工作量（粗估，不是承诺）

| 工作 | 量级 |
|---|---|
| Dart UI（7 屏设计稿 → 真界面：面板/菜单/对话框/命令面板/设置/插件工作区） | 8–12k 行 |
| FFI 扩面（现在只有 14 个函数：open/layout/frame；要补编辑、撤销、命令、导出、插件 UI、journal） | 2–4k 行 Rust + 1–2k 行 Dart 绑定 |
| 平台层（零拷贝纹理 / IME / 剪贴板 / 文件对话框 / 多窗口 / 菜单） | 每平台 0.5–1k 行原生 |
| 测试/门禁/打包/手工验收 | 2–4k 行 + 全部文档改写 |

按本仓库无人值守的节奏，大约 **等于 2–3 个月的全部并行容量**（原本用来做 v2 的图像/演示/交互三工作区）。
**决策窗口是现在**：v2 三工作区还没在 egui 上实装，现在换不用返工；一旦做完再换，等于白做一遍。

---

## 6. 2026-12 的 Flutter 生态现状（外部公开信息，标注可信度）

- Flutter 3.47（2026-08）：**Impeller 成为桌面默认渲染器**（macOS Metal / Windows ANGLE D3D11），
  桌面对焦 GPU 合成与文字清晰度。可信度：高（官方发布说明）。
- 桌面**多窗口**：3.44 起与 Canonical 合作**预览**，3.35 已有引擎层支持；仍非稳定 API。
  可信度：高（官方 blog/roadmap）。
- 鸿蒙版由 **OpenHarmony SIG 社区**维护：稳定线 3.27.4，3.41 已发布（2026 下半年），
  3.47 计划 2026-12；通常**滞后源社区 4–7 个月**，非官方。可信度：高。
- Flutter-OH 3.41 优化：图片 **DMA 零拷贝**（内存约 −10%）、后台释放图片缓存约 40 MB、
  不可见页面暂停动画（指令约 −35%）、平板/折叠屏适配改善。可信度：中高（华为/社区发布稿）。
- 社区反馈的鸿蒙掉帧问题仍存在（如 3.41.10 二级页面掉帧 issue）。可信度：中（个例）。
- 第三方横评（仅供参考）：Flutter macOS 启动约 244 ms、Windows 约 1.0 s；
  macOS 单架构包约 44 MB、Windows 约 30 MB。可信度：中（第三方基准，非本机）。

---

## 7. 三条路线与建议

### A. 留在 egui，只做壳的性能优化（推荐，若桌面优先）

不动架构，1–2 周内可做：
1. 页纹理 **LRU 缓存 + 邻居页预光栅**（翻页/回翻不重算，翻页稳定 <16 ms）；
2. **光栅移出 UI 线程**（后台线程 + 双缓冲，翻页时面板不掉帧）；
3. 输入合并（一帧内多个按键只重排一次）+ 光标闪烁只在需要时 `request_repaint`。

预期：打字、翻页、滚动都进预算，且保留现有门禁/无头截图体系。**性能问题到此为止，不是 Flutter 能解决的。**

### B. 加 Flutter 第二壳（推荐，若移动/平板/鸿蒙是必达）

三壳架构本来就是「每平台一壳 + presenter 共享」，`matia-ffi` 已有双缓冲帧协议/多窗口 handle/ABI v2，
架构上是预留了路的（ADR-0003 §6 明写：壳可换、presenter 保留）。做法：
- 桌面继续 egui（专业版，键鼠/印刷）；
- Flutter 做 **Android / iOS / 鸿蒙平板** 消费端（阅读、演示播放、交互作答、轻编辑）；
- 用 2 周 spike 验证本文 §8 的 6 项指标，达标再立项。

### C. 单壳 Flutter，扔掉 egui（不推荐直接做）

性能不增、成本最高（§5），且在 IME/多窗口/门禁/鸿蒙 fork 四处同时冒险。
**只有一种情况值得**：产品明确「桌面只是过渡，主战场是移动+鸿蒙」，且愿意为此推迟 v2 三工作区。
即便如此也应先 spike，不允许大爆炸式替换。

---

## 8. 如果要做，先跑 2 周 spike（6 项硬指标，不达标就不换）

在现有仓库内加一个 `shells/flutter-spike`（不改主线 `crates/matia-desktop`），用 `dart:ffi` 直连
`matia-ffi`（帧协议已经是 C ABI）：

1. 打字：键 → 上屏 p95 **≤16 ms**（60 Hz）/ ≤8.3 ms（120 Hz 屏）；
2. 翻页：p95 **≤50 ms**；
3. 缩放 200%：重光栅 p95 **≤100 ms**，缓存命中 <16 ms；
4. 冷启动：≤1.0 s（空文档）；
5. 100 页文档常驻内存 ≤250 MB；
6. 鸿蒙：Flutter-OH 3.41 fork + `aarch64-unknown-linux-ohos` 的 Rust core 能出帧（真机或模拟器）。

另加两条不做数字的检查：
- 页面内容与 egui 版**逐像素一致**（同一光栅器直出，除 UI 字体外不允许差）；
- 中文 IME 候选窗/光标定位在 macOS + Windows 可用（人工验收）。

> 判据：6 项里 ≥5 项达标且 IME 人工通过 → 写 ADR-0025 正式立项；否则回路线 A。

---

## 9. 需要你拍板的问题

1. **产品主战场**：未来 12 个月是「桌面专业排版」还是「移动/平板/鸿蒙消费端」？后者才值得 Flutter。
2. **v2 三工作区（图像/演示/交互）的优先级**：换壳会占用 2–3 个月容量，v2 是否可等？
3. **鸿蒙是否必达**：若必达，ArkTS 壳 vs Flutter-OH 壳要二选一（Flutter 可同时覆盖 Android/iOS）。
4. **是否接受测试体系重建**：现有无头截图/像素门禁要换 Flutter 方案，期间质量保障会弱一段。

---

## 10. 参考链接

- Flutter 3.47 / Impeller 桌面默认：<https://docs.flutter.dev/perf/impeller>
- Flutter 桌面多窗口（3.44 预览）：<https://flutter.dev/blog/whats-new-in-flutter-3-44>
- 桌面 Windowing API：<https://flutter.dev/blog/desktop-windowing-apis>
- Flutter-OH 版本规划（滞后 4–7 个月）：<https://atomgit.com/zhong_ning/flutter_flutter_0806/blob/br_3.27.4-ohos-1.0.4/docs/roadmap/Flutter-OH-Roadmap.md>
- Flutter-OH 3.41 发布（零拷贝/内存优化）：<https://www.zhiding.cn/cooperation/2026/0915/3199327.shtml>
- 第三方框架横评（启动/包体，仅供参考）：<https://ui.surf/fr/articles/gpu-ui-frameworks-ai-era>
