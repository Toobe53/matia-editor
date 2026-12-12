# 技术债台账（自动生成，勿手改）

> 来源：`tools/check-dead-code.py` + `tools/dead-code-allowlist.txt`。
> 每条债都有编号，收敛一条划掉一行。

## TD-01

| 函数 | 说明 |
|---|---|
| `para_split_allowed` | 孤行/寡行判定，待 layout 分页收回 page/ |
| `table_split_allowed` | 跨页表判定，待表格布局 |
| `paginate` | 页面装箱主函数，待两 pass |
| `float_area_ok` | 浮动体放置区，待浮动体 |
| `balance_columns` | 栏平衡，待分栏 |

## TD-02

| 函数 | 说明 |
|---|---|
| `rule_heading_style` | 标题样式规则，待 verify 命令接规则库 |
| `rule_ref_order` | 引用顺序规则，同上 |

## TD-03

| 函数 | 说明 |
|---|---|
| `plan_pdf` | 待删（能力检查已收敛到 registry::Capabilities） |
| `validate_plan` | 待删（同上） |
| `count_glyphs` | 仅测试与调试使用 |

## TD-04

| 函数 | 说明 |
|---|---|
| `compress_consecutive` | 连续标点挤压，待 M1 标点挤压接入 |
| `split_runs` | 中西文 run 切分，待 M1 shaping |
| `shape` | shaping 主入口，待 M1（当前 layout 内联 cmap+advance） |
| `used_chars` | 字形集合统计，待字体子集化 |

## TD-05

| 函数 | 说明 |
|---|---|
| `undo_human` | 由壳层调用的撤销入口（FFI/egui 侧接线） |
| `redo_human` | 同上 |
| `peek_human` | 同上 |
| `is_rtl` | i18n 能力查询，由 UI 调用 |
| `within_ratio` | 容差判定工具，由布局校准调用 |
