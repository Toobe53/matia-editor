# STD-T · 排版正确性规范

> 族前缀 `STD-T`。权威来源：`docs/dev/coordinate-contract.md`（三层坐标）、`docs/dev/dual-layout.md`（两版版式）、
> `docs/dev/output-matrix.md` §5（四形态一致性），`Matia-产品开发文档-v1.1.md` §29（性能预算）、§31（增量重排）。
> 本文件由 `tools/check-standards.py`（G2c）解析：表格格式固定，检查方式只能取 `00-index.md` §2 的标记。

## 1. 适用范围

`layout`、`line`、`page`、`render` 四个模块里任何影响"字落在哪里、行怎么断、页怎么分"的代码，
以及 PDF/SVG/HTML 三种输出之间的坐标与保真一致性。

## 2. 规则表

| 编号 | 等级 | 规则 | 检查方式 | 违反示例 |
|---|---|---|---|---|
| STD-T01 | MUST | 渲染器只允许调 `layout::page_point()` 拿页面坐标；y 翻转只有 `render/pdf.rs::to_pdf_space()` 一处（坐标契约铁律 1/2） | G2b R6 | `let y_pdf = page_h - (box.top + baseline);`（render/svg.rs 内自算） |
| STD-T02 | MUST | 同一输入两次生成必须字节相同：不得依赖时间戳、随机、`HashMap` 遍历序 | G4 test_e2e_deterministic_across_runs | `pdf.extend_from_slice(b"/CreationDate (D:20261212)");` |
| STD-T03 | MUST | PDF/SVG/HTML 共享同一份 `LayoutResult`，字形数相同；不得各排一遍 | G4 test_e2e_three_outputs_share_one_layout | `let svg_layout = layout_blocks(&tree, setup); // 每个渲染器各自重排` |
| STD-T04 | MUST | 末行 parfillskip 豁免：末行过松不得因此碎行（§24 回归 3 之一） | G4 test_kp_simple_two_lines | `if badness > 1000 && !is_last_line { ... }` 的反面：末行也套 badness 上限 |
| STD-T05 | MUST | 非末行必须填满版心，行宽误差 ≤0.5%；判据用整数乘法 `(a-b).abs()*200 <= b` | G4 test_line_width_tolerance | `assert!(line.width <= available);`（只查上界，右不齐也能过） |
| STD-T06 | MUST | 多档行宽下行首永不出现行首禁则字符（，。、）」等） | G4 test_line_kinsoku_not_at_line_start | `let _ = is_line_head_forbidden(c); // TODO: 禁则待接` |
| STD-T07 | MUST | 同一字形在 PDF 文本层与 SVG 坐标经 `page_point` 换算后一致（容差 0.01pt） | G4 test_e2e_three_outputs_same_glyph_coordinates | `write!(svg, "{:.0},{:.0}", x, h - y)`（渲染器各自取整，两边差 0.5pt） |
| STD-T08 | MUST | 轮廓坐标一律 1/1000pt 定点；SVG 输出保留三位小数 | G4 test_outline_coordinates_are_fixed_point | `write!(svg, "M{} {} L", p.x as f32 / 1000.0, p.y as f32 / 1000.0)` |
| STD-T09 | MUST | 基线步长恒等于行高，不得额外加偏移 | G4 test_e2e_baselines_step_by_line_height | `baseline += line_height + Length::from_milli(2000);` |
| STD-T10 | MUST | 分页必须在块/行落地**之前**判版心；每页最后一行不得越过版心底（qa 实测过 8.6–31pt 溢出） | G4 test_e2e_pagination_fills_and_splits_long_document | `y += line.height; if y > bottom { pages.push(cur); }`（先落地后判断） |
| STD-T11 | MUST | 双版一致性只承诺内容（块序列、字形序列）；行断点与坐标允许不同，两版各自重排 | G4 test_dual_layout_block_sequence_identical | `let deck_layout = &handout_layout; // 演示版复用讲义版断行` |
| STD-T12 | MUST | 增量重排三条失效键（块文本 / `PageSetup` / 字体哈希）任一变化必须重排该块；复用后仍要重做 pass 2 堆叠（§31） | REVIEW | `LayoutCache::relayout` 的键只有 `content_hash`，改了字号却命中缓存 |
| STD-T13 | MUST | 缺字形必须报错（MT-3003），不得静默替换 `.notdef`（否则导出件缺字无人知） | G4 test_font_missing_is_error | `glyph_for(c).unwrap_or(GlyphId(0))` |
| STD-T14 | MUST | 版面参数唯一来源是 `PageSetup` 预设；渲染器里不得出现写死的 mm/pt 常数 | G4 test_page_point_follows_contract | `let margin = 25.4; // A4 边距，写死在 render/html.rs` |
| STD-T15 | MUST | 同一段落两次断行结果相同：断行函数不得持有全局/静态缓存 | G4 test_line_deterministic | `static mut LAST_BREAK: Option<Break> = None;` |
| STD-T16 | MUST | 行距 = `max(line_height_permille×size, ascent+descent)`：行不得比字形墨迹矮（大字号/小行距时用墨迹高兜底） | G4 test_layout_line_height_not_less_than_ink | `let pitch = setup.line_height(size);`（思源宋体 24pt/1.4 时行距 33.6pt < 墨迹 34.488pt，行会咬字） |
| STD-T17 | MUST | 首基线含行距上半份；页内所有基线落在 `origin + k·pitch` 的网格上，标题占整数个网格行 | G4 test_layout_baselines_on_grid | `let baseline = top + line_height;`（基线贴行框底、跨块累积漂移） |
| STD-T18 | MUST | 禁则与中西文间距在 token 层落地：行首禁则字符前、行尾禁则字符后必须是禁止断点的惩罚；每个 token 恰好一个 `Box` | G4 test_line_tokenize_items_boxes_match_tokens_and_kinsoku | `if is_han(c) { items.push(Glue{..}) }`（汉字后无条件放可断胶 → 「，」被顶到行首） |
| STD-T19 | MUST | 非末行必须**精确**撑满版心（末字右边缘 == 版心宽）：余量用累计取整摊到每个胶，不得逐胶取整 | G4 test_layout_justify_fills_measure | `x += adjust(glue.width, glue.stretch, ratio);`（逐胶取整每个胶丢 ≤1 毫点，40 个胶右边缘差 40 毫点） |

## 3. 反例与正例（代码）

### T01 三层坐标（唯一权威：`docs/dev/coordinate-contract.md`）

```rust
// ❌ 反例：render/svg.rs 自己翻转 y。三个渲染器各写一遍，改一处另外两个悄悄错位
let y = page_height - (box.top + baseline);

// ✅ 正例：L1/L2 只由 layout 产生，渲染器只做最后一层转换
let p = layout::page_point(setup, box.top + baseline, box.left); // L2，pt
// PDF 原点在左下：唯一允许翻转的地方
fn to_pdf_space(page_height: Pt, y: Pt) -> Pt { page_height - y }
```

### T04/T05 断行正确性

```rust
// ❌ 反例：只查"没超宽"，右不齐 / 末行被强行撑满都发现不了
assert!(line.width <= content_width);

// ✅ 正例：非末行必须填满（±0.5%），末行豁免
for (i, line) in lines.iter().enumerate() {
    let is_last = i + 1 == lines.len();
    if !is_last {
        assert!((line.width - content_width).abs() * 200 <= content_width.max(1), "行宽误差超 0.5%: {line:?}");
    }
}
```

### T08 定点轮廓

```rust
// ❌ 反例：轮廓点先转 f32 再除，大坐标丢精度；小数位数随机
write!(svg, "M{} {} L", p.x as f32 / 1000.0, p.y as f32 / 1000.0);

// ✅ 正例：定点整除 + 定点取余，三位小数完全确定
let (whole, frac) = (p.x / 1000, (p.x % 1000).abs());
write!(svg, "M{}.{:03} ", whole, frac);
```

### T10 分页顺序（qa 实测过的溢出）

```rust
// ❌ 反例：行先落到页上，再判断是否越界 → 每页最后一行压到版心外
page.lines.push(line);
cursor += line.height;
if cursor > content_height { new_page(); }

// ✅ 正例：先算"放下之后会不会越界"，放不下就先翻页
if cursor + line.height > content_height && !page.lines.is_empty() {
    new_page();
}
page.lines.push(line);
cursor += line.height;
```

### T12 增量重排的失效键（§31）

```rust
// ❌ 反例：键只有文本哈希 —— 用户把字号从 10.5 改成 12，缓存照样命中
struct BlockKey { content_hash: u64 }
impl LayoutCache {
    fn hit(&self, k: &BlockKey) -> bool { self.map.contains_key(&k.content_hash) }
}

// ✅ 正例：三条失效规则都在键里；未命中才重排，命中复用后仍重做 pass 2
#[derive(Hash, PartialEq, Eq)]
struct BlockKey { content_hash: u64, setup_hash: u64, font_hash: u64 }
fn hit(&self, k: &BlockKey) -> bool { self.map.contains_key(k) }
```

## 4. 检查方式落地

| 标记 | 实际执行 | 失败长什么样 |
|---|---|---|
| G2b R6 | `tools/check-code-rules.py`，白名单只有 `to_pdf_space` | `❌ R6 crates/matia-core/src/render/svg.rs:41 render/ 内私自做 y 翻转` |
| G4 | `cargo test --workspace`；测试名经 `cargo test --list` 核对 | 本轮实测样本：`test_e2e_three_outputs_same_glyph_coordinates` 抓出 SVG 坐标精度分叉 |
| REVIEW | PR 勾选项（§5）；T12 的验收测试（开发文档 §31 命名）尚未落地，落地前只能人工评审 | 勾选项未勾 → G2c 报错 |

## 5. PR 模板勾选文案（与 `.github/pull_request_template.md` 逐字一致，G2c 比对）

- [ ] STD-T12 增量重排的缓存键里，块文本/PageSetup/字体哈希三者都在
