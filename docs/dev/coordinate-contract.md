# 坐标契约（P0-1）

> 为什么需要这份文件：三个渲染器曾经各自写 `y = h - (top + baseline)`，一旦某个改了约定，
> 另外两个**不会报错，只会悄悄错位**——而 PRD §18.4 承诺"PDF 与 HTML 块坐标逐一相同"。

## 1. 三层坐标（唯一权威）

| 层 | 名称 | 原点 | y 方向 | 单位 | 谁产生 |
|---|---|---|---|---|---|
| L1 | **排版坐标** | 版心左上角 | **向下** | 1/1000pt（`Length`） | `layout` |
| L2 | **页面坐标** | 纸张左上角 | **向下** | pt（f64） | `layout::page_point()` |
| L3 | 设备坐标 | 各后端自己的 | 各自 | 各自 | 渲染器**最后一层**转换 |

**铁律**：
1. `layout` 只输出 L1 与 L2；**渲染器只允许调用 `layout::page_point()`，禁止自己算偏移**；
2. 唯一允许把 y 翻成"向上"的地方是 `render/pdf.rs::to_pdf_space()`（PDF 原点在左下）；
3. G2b 规则 R6：`render/` 目录下出现 `h -` 或 `height -` 即失败（白名单：`to_pdf_space` 内）。

## 2. 转换公式

```
L2.x = margin + L1.x                (pt)
L2.y = margin + L1.baseline         (pt)

PDF:  (x, y_pdf) = (L2.x, page_height - L2.y)
SVG/HTML: (x, y) = (L2.x, L2.y)
```

## 3. 验收

- `test_xplat_page_point_matches_pdf_svg`：同一字形在 PDF 文本层与 SVG 坐标中的换算结果一致（容差 0.01pt）
- G2b R6 通过
