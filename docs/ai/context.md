# 模块地图与常见任务（AI 上下文补充）

## 模块职责（一句话）

| 模块 | 职责 | 禁止 |
|---|---|---|
| `geom` | 定点数 `Length`（1/1000pt） | 禁止 f64 参与布局 |
| `doc` | 语义树 `.mta` 序列化/迁移（format v3） | 禁止静默丢字段 |
| `line/kp` | Knuth-Plass（Box/Glue/Penalty，千分比整数） | 禁止 f64 |
| `layout` | 树/文本 → 页面（行 + 字形位置），`page_point` 坐标契约 | 禁止自己算设备坐标 |
| `font`/`outline` | 度量（skrifa 只读表）+ 字形轮廓 | 禁止引入 HarfBuzz 系 |
| `render/*` | PDF/SVG/HTML 三个投影 | 禁止各自做 y 翻转 |
| `presenter` | 命令表 230 条、撤销、patch 事务 | 壳层不得含业务逻辑 |

## 常见任务 → 改哪里

| 要做什么 | 改这些文件 | 必须补的测试 |
|---|---|---|
| 改断行策略 | `line/kp.rs`、`line/mod.rs` | 清单 `line.verify.md` |
| 加一种节点 | `doc/mod.rs` + `layout` 抽取 | `doc.verify.md` |
| 加一种导出 | `render/` 新模块 | 三形态一致性 |
| 改版面参数 | `layout::PageSetup` | `layout` 单测 + 样张对比 |
| 调字体度量 | `outline.rs` | `test_*_deterministic` |

## 已知坑（踩过的）

1. KP 的 parfillskip：末行必须豁免 tolerance 与 badness，否则正文被断成碎行。
2. 断点→字形映射：胶项没有字形，必须用**前缀计数**而不是"取到段尾"。
3. 空白字符宽度要计入 x，否则英文词会粘连。
4. 坐标：PDF 原点在左下，只允许在 `render/pdf.rs::to_pdf_space` 翻转。
5. `text` 转义：先解 `\\` 再解 `\t` 会错，必须单遍扫描。
