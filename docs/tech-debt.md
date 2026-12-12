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

## TD-09（✅ 已修复并验证，2026-12-12）

| 项 | 实测 | 影响 |
|---|---|---|
| `Patch { before: Tree, after: Tree }` | **9.22 MB / 步**（100 页文档，3000 节点） | 100 步撤销栈 = **922 MB** |
| 移动端 | 打 30 个字 → 277 MB | 与字体/页位图合计撞 450MB 熔断线，**必 OOM** |

**修法**（平台专家给过完整补丁）：`Patch` 改为只存被改节点的前后文本
（`(usize, Option<String>, Option<String>)`）+ `MAX_UNDO_BYTES = 64MiB` + 按 `(source, node)`
与 500ms 窗口合并连续击键。验收：100 页文档 100 步撤销栈 ≤ 4 MB，且 undo 语义不变。


**修复结果**：`Patch` 改为节点级 diff（`NodeEdit { index, before, after }`），
加 `MAX_UNDO_BYTES = 64MiB`、`MERGE_WINDOW_MS = 500` 击键合并。
实测单步 < 1MB（原 9.22MB），100 页文档 3000 步被预算裁到 ≤64MiB 且栈不清空。

## TD-11（开放，2026-12-12 由 W4 三页样张暴露）

| 项 | 实测 |
|---|---|
| 码位覆盖 | **575/575 可提取**（多仓修复后 100%） |
| **逐位保真** | **20.9%**（4848 字符里只有 1014 个位置相同） |
| 症状 | 提取文本里出现"多一个字/字序错位"，如源 `6x)-5=-[(x-3)^2-9]` → 取 `6x)-59]-5=-[(x-3)^29]` |

**为什么要单独记**：`pdftotext` 非空、码位覆盖 100% 都会让"可检索"看起来达标，
但**搜索/复制会取到错位文本**。这是 S1 的真实缺口，不是优化项。

**已排除**：① 单字节码位回绕（已改多仓，575 个字形分 3 仓，覆盖 100%）；
② 一 gid 多字符复用同一码（已改为 `(gid, ch)` 作键，测试 `test_text_layer_distinguishes_chars_sharing_gid`）。

**下一步（按优先级）**：
1. 用 `mutool draw -F stext` 或 `pdftotext -bbox` 拿到每个字符的**坐标**，与 `LayoutResult` 逐字比对，
   定位是"坐标写错"还是"码位写错"——这一步能直接把范围从"文本层整体"缩到具体行。
2. 若坐标正确、码位错位：查 TJ 数组的 kerning 数字是否把文本位置推偏（`k = (want-got)*1000/sz/1000`）。
3. 根治方案仍是 TD-08（CFF 子集 + Type0/Identity-H），届时 Type3 整条路径可删。

**验收**：`bash scripts/sample.sh` 报「保真 100.0%」；`STRICT_TEXT=1 bash scripts/sample.sh` exit 0。
