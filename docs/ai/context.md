# 模块地图与常见任务（AI 上下文补充）

> **2026-12-12 转向后更新**：新增两级—— shaping 交给 HarfBuzz（ADR-0018）、插件引擎立项（ADR-0019）。
> 本文件的"模块"一列区分【已有】与【待建】，**待建的模块今天不存在**，别假设有。

## 模块职责（一句话）

| 模块 | 职责 | 禁止 | 状态 |
|---|---|---|---|
| `geom` | 定点数 `Length`（1/1000pt） | 禁止 f64 参与布局 | 已有 |
| `doc` | 语义树 `.mta` 序列化/迁移（format v3） | 禁止静默丢字段 | 已有 |
| `line/kp` | Knuth-Plass（Box/Glue/Penalty，千分比整数） | 禁止 f64 | 已有 |
| `line` | tokenizer（禁则、中西文胶）、`Token` | 禁止 f64；禁则不得回到"按字符"判（连字会被切断） | 已有，T-23 要簇化 |
| `layout` | 树/文本 → 页面（行 + 字形位置），`page_point` 坐标契约 | 禁止自己算设备坐标 | 已有，T-22/T-25 要改 `place_line`/`PageSetup` |
| `font`/`outline` | 度量（skrifa 只读表）+ 字形轮廓 | 换字体文件（6 条度量断言会红） | 已有 |
| **`shape`** | **HarfBuzz 适配层**：26.6↔1/1000pt 整数换算、`ShapedRun`、缓存、features | **不许出现 `break_`/`paginate`/`justify`（不接管排版）；不许经 f32/f64 换算；不许依赖 system font / locale** | **待建（T-21…T-25）** |
| `render/*` | PDF/SVG/HTML 三个投影 | 禁止各自做 y 翻转 | 已有；shaping 接入后 ToUnicode 与 gid 稳定性要复核 |
| `presenter` | 命令表（内置 230 条）、撤销栈、patch 事务 | 壳层不得含业务逻辑；**不得依赖 `matia-plugin`** | 已有（546 行），T-31…T-33 要扩 |
| **`matia-plugin`** | **插件引擎**：`plugin.toml` 清单、权限检查、CPython 嵌入（pyo3）、隔离与超时、`matia` 宿主模块 | **不许把 `&mut Tree`/`&mut Node`/`*mut Node` 交给插件（AGENTS.md H4）；不许做排版/渲染，只发钩子** | **待建（T-30…T-34）** |

模块依赖（新增的边都是箭头方向，**不许反向**）：

```
matia-plugin ──► matia-core {doc, facade, error}  ──► (skrifa, harfbuzz_rs)
     └────────► matia-presenter {undo, commands, plugin_api}
matia-presenter ──► matia-core {doc}          ✘ 不许 ──► matia-plugin
matia-core/src/shape ──► geom, font           （唯一碰 harfbuzz 的模块）
matia-core/src/line   ──► geom, shape::ShapedRun（只吃结果，不碰 harfbuzz FFI）
```

## 常见任务 → 改哪里

| 要做什么 | 改这些文件 | 必须补的测试 |
|---|---|---|
| 改断行策略 | `line/kp.rs`、`line/mod.rs` | 清单 `line.verify.md` |
| 加一种节点 | `doc/mod.rs` + `layout` 抽取 | `doc.verify.md` |
| 加一种导出 | `render/` 新模块 | 三形态一致性 |
| 改版面参数 | `layout::PageSetup`（字段只增不删） | `layout` 单测 + 样张对比 |
| 调字体度量 | `outline.rs` | `test_*_deterministic` |
| **接/改 shaping** | 新 `shape/`（T-21…T-25）；`line/mod.rs::Token`、`layout/build.rs::place_line` | `test_shape_*` + 阿拉伯文样张 + `line` 的禁则/断点测试必须仍绿 |
| **加插件 API** | `presenter/plugin_api.rs`（待建）；`matia-plugin/`（待建） | 权限拒绝用例 + 插件崩溃不影响宿主 |
| **加插件命令** | `presenter/commands.rs`（内置表不动）+ `plugin_cmds.rs`（待建） | `test_plugin_command_id_prefixed` + 内置 230 条计数不变 |
| 插件撤销 | `presenter/undo.rs`（`PatchSource::Plugin`） | `test_undo_does_not_merge_across_plugins` |

## 已知坑（踩过的 + 转向后必踩的）

### 已踩过（代码里有回归测试）

1. KP 的 parfillskip：末行必须豁免 tolerance 与 badness，否则正文被断成碎行。
2. 断点→字形映射：胶项没有字形，必须用**前缀计数**而不是"取到段尾"。
3. 空白字符宽度要计入 x，否则英文词会粘连。
4. 坐标：PDF 原点在左下，只允许在 `render/pdf.rs::to_pdf_space` 翻转。
5. `text` 转义：先解 `\\` 再解 `\t` 会错，必须单遍扫描。
6. `pt()` 丢负号：`milli/1000` 与 `milli%1000` 混用会把 `-0.969` 写成 `0.969`（12.5% 轮廓点 y 镜像）。
7. 分页判断放在行落地之后 → 每页末行压到版心外（8.6–31pt）。

### 转向后必踩（还没踩，但一定会踩）

8. **HarfBuzz 的 `cluster` 是"字节索引"不是"字符下标"**。中文/阿拉伯文的多个码点可能共用一个字形（连字），
   所以 `Token` 数 ≠ 字符数。任何"第 i 个字符 = 第 i 个 token"的假设都会错，尤其是
   `BreakToLine` 的行号换算与 `docs/verify/` 里以字符下标表达的那批断言。
9. **26.6 定点换算别过 f32**。`x_advance / 64.0 * 1000.0` 在 ARM 与 x86 上能差 1ulp，
   长行累积到断点漂移——正是 ADR-0002 当初要防的那件事。
10. **`undo.rs::mergeable` 用 `std::mem::discriminant` 比较来源**。加 `PatchSource::Plugin(String)` 后，
    两个不同插件的改动 discriminant 相同 → **会被误判成"可合并"**。必须改成精确来源比较。
11. **插件命令不许进 `COMMAND_COUNT`**。`test_command_registry_is_platform_independent` 断言
    `registry().len() == 230`，把插件命令塞进去会让三端一致性当场破。
12. **插件标题不许进 i18n 的 5 语言 key 集合**。`test_i18n_key_sets_equal` 是构建期硬门，
    插件文案是运行期数据，走插件自带 `title` 字段回落。
13. **shaping 缓存键不能含指针地址 / 时间 / 迭代顺序**（STD-T02 要求同输入两次运行字节相同）。
    `Vec<String>` 当 features 集合会让 `Hash` 顺序不稳定——用 bitset。
14. **`shape/` 目前不在 G2b R1 扫描范围**（R1 只扫 `line/`、`page/`）。T-21 之前，
    换算函数放在 `line/`/`page/` 之下；T-21 之后必须确认 `check-code-rules.py` 的扫描目录已含 `shape/`。
