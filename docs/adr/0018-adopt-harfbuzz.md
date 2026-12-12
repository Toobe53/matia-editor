# ADR-0018：采用 HarfBuzz，放弃自研 shaping

- 状态：**已接受**（2026-12-12，老板拍板）
- 取代：**ADR-0001 的第 3 条**（"文字整形必须自研，禁用 HarfBuzz"）与 **ADR-0002 的禁依赖条款**中关于 harfbuzz/rustybuzz/swash 的部分
- 保留：ADR-0001 的**核心主张不变**——排版算法（断行 Knuth-Plass、分页、禁则、网格）仍然自研；ADR-0002 的**定点长度**仍然是铁律

---

## 背景

原决策把"排版引擎自研"扩大解释成了"连文字整形（shaping）也自研"。
实测代价已经显形：

| 自研 shaping 的能力边界 | 后果 |
|---|---|
| 只有 cmap 查表 + advance | 无 kerning、无连字、无 mark 定位 |
| 无 GSUB/GPOS | 阿拉伯文排成散字母、印度文无法连写 |
| 无 vert/vrt2 | 竖排做不了 |
| 无变体选择 | ssXX/cvXX/locl/onum 全不支持 |

这不是"做得糙一点"，是**根本无法正确显示多种语言**。而 i18n 已做了 5 种语言界面，
其中阿拉伯语界面存在但**排不了阿拉伯文正文**——这是自相矛盾的承诺。

## 决策

**采用 HarfBuzz 作为文字整形引擎**，原则改为：

> **能用成熟开源方案的地方都用，但都要针对本项目做改造；只有图像引擎（栅格化/排版几何）自研。**

## 什么是"针对本项目做改造"

不是原样接进来就完事。必须做的适配：

1. **单位系统**：HarfBuzz 内部是 `int32` 的 26.6 定点（1/64 px）。我们的 `Length` 是 1/1000pt 定点。
   必须在边界做**精确换算**，不许过 `f32/f64`（ADR-0002 仍生效）。
2. **advance 与位置分离**：HarfBuzz 给的是 `(glyph_id, x_advance, y_advance, x_offset, y_offset)`。
   我们的 `Token` 要能吃这些字段，`place_line` 的两端对齐要改用 `x_advance` 而非 cmap 宽度。
3. **聚类边界**：HarfBuzz 的 `cluster` 是字节索引。中文/阿拉伯文的多个码点可能属于一个字形簇（连字），
   禁则判断必须**按簇**而不是按字符，否则会把一个连字从中间切断。
4. **缓存**：shaping 结果按 `(font, size, script, direction, features, text_run)` 缓存，
   命中率决定增量重排能不能做到 <5ms。缓存键与失效策略要写进 `docs/dev/`。
5. **特性开关（features）**：中文字体默认开 `kern`/`liga`，但 `ss01`/`onum` 这类要由模板控制；
   阿拉伯文必须开 `init/medi/fina/isol` 与 `rlig`。
6. **不接管排版**：HarfBuzz **只做整形**（文本 → 字形序列 + 位置），
   **不做**断行、分页、禁则、两端对齐。这些仍是我们自己的代码。

## 依赖选择

| 选项 | 评价 |
|---|---|
| `harfbuzz_rs`（FFI 绑定 C++ libharfbuzz） | 能力最全（含 vert/vrt2）；需要系统库或 vendored 编译 |
| `harfrust`（fontations 的纯 Rust 移植） | 无 C++ 依赖，但覆盖度需逐特性验证 |
| `rustybuzz` | 纯 Rust，成熟，但已较少维护 |

**决定**：优先 `harfbuzz_rs`（能力最全，能与 XeLaTeX 的版面做真实差分），
若构建/分发受限则退 `harfrust`，**不许**退到"自研 shaping"。
`deny.toml` 的 bans 列表要相应地移除这三项。

## 后果

**解锁**：
- 阿拉伯文/印度文/泰文正确排版
- 西文 kerning + 连字（LaTeX 级质量的一半靠这个）
- 竖排（需 vert/vrt2 特性 + 我们的竖排布局）
- 变体选择（旧风格数字、小型大写等）

**代价**：
- 引入 C++ 依赖（若用 harfbuzz_rs）：交叉编译到鸿蒙需要预编译 .so
- shaping 结果缓存成为性能关键路径（原来 cmap 查表很快，现在要缓存）
- 现有 55 个节点矩阵里"shaping 6 项永不做"的结论全部作废，改为"由 HarfBuzz 提供"
- 需要重新验证：文本层 ToUnicode、字形 id 稳定性、禁则按簇判断

**不变**：
- 排版算法自研（KP 断行、分页、孤寡行、禁则规则、网格对齐）
- 长度定点（`Length(i32)`，1/1000pt）
- 输出契约（`.mta` / PDF / SVG / HTML）

## 验收

- [ ] 阿拉伯文样张能正确连写（与 HarfBuzz 官方 test suite 的期望输出比对）
- [ ] 中英混排样张的 PDF 与改前**排版几何不变**（cmap 路径与 HarfBuzz 路径在无 kerning 时结果应相同）
- [ ] shaping 缓存命中率 >95%（200 段语料）
- [ ] 端到端排版仍 <30ms/页

## 推翻条件（If Revisited）

> 补记（K1，2026-12-12）：本 ADR 初稿缺 STD-D02 要求的"推翻条件"段，此处补上；**上面的决策正文一字未改**。

| 触发信号 | 应对 |
|---|---|
| `harfbuzz_rs` 在鸿蒙目标（aarch64-unknown-linux-ohos）无法构建或无法分发 | 退 `harfrust`（纯 Rust）。**不许**退回自研 shaping |
| shaping 缓存命中率长期 < 80%，端到端排版 > 60ms/页 | 先查缓存键与失效粒度（`engine-capability-spec` §3.3.4），不要急着换库 |
| HarfBuzz 版本升级导致中英混排样张几何变化 | 按 ADR-0011 第 1 层比对拦下；几何变化必须走 ADR，不许"顺手接受" |
| 有人提出"干脆连断行/分页也用现成库" | **不在本 ADR 的授权范围内**：ADR-0001 的排版算法自研仍然有效，要走需新的 ADR |
