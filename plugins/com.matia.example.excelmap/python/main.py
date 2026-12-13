# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
"""T-067 示例插件 3/3：表格导入映射（Tier A）——纯函数、确定性、无第三方依赖。

运行前提（口径纪律）：S-20 的 Tier A 真实运行时**尚未正式接入**（ADR-0023 草案）；
本文件今天只作为插件包数据存在，宿主 `PluginBundle::load` 不读 `entry`、不执行它。

正式版 vs 本示例：
  * 正式版（Tier A 桌面）用 `openpyxl.load_workbook(path)` 读 `.xlsx`，并在
    `plugin.toml` 的 `requirements` 里声明 `openpyxl==3.1.5`（+ 带 --hash 的锁）；
  * 本示例**只用标准库 `csv`**，把"表格文本"当输入模拟工作表，便于离线验证且
    不引入第三方包（T-067 的交付物不得夹带运行时依赖）。
  * 鸿蒙 Tier B（纯 Python-on-wasm，wasip1 无 dlopen → 装不了 openpyxl）不跑这份
    代码，改用 `harmony = "reduced"` 变体：**只给规则、数据留宿主**，见
    `python/tier_b_rules.py`（matia.compute.sum_by / group_by 语义，T-068 尚未落地）。

H4：输入是纯文本/列表，输出是纯数据；不持有文档内存、不拼 Patch、不写文件。
"""

from __future__ import annotations

import csv
import io

# 默认列映射：文档字段 -> 表格列标题。真实运行时由宿主在导入向导里让用户改写。
DEFAULT_COLUMNS = {"title": "题名", "kind": "类型", "score": "分值"}

# Rust 侧验收测试按**同一张规则表**复刻映射期望值做内容等式（不执行本文件）：
# crates/matia-plugin/tests/plugin_examples_validate.rs
#   test_plugin_example_excel_mapping_is_deterministic


def parse_table(text, delimiter=","):
    """用标准库 csv 读"表格文本"，返回按表头键化的行（dict 列表）。

    这是对正式版 `openpyxl` 读工作表的**纯文本替身**：首行当表头，其余当数据行；
    保持输入行序（确定性 STD-T02）。空单元格读成空字符串。
    """
    reader = csv.DictReader(io.StringIO(text), delimiter=delimiter)
    return [dict(row) for row in reader]


def map_rows(rows, columns=None):
    """按 `columns`（文档字段 -> 表格列标题）把行映射成目标字段字典。

    规则：只取映射里列出的字段；值 `strip()` 后保留；缺列/空单元格读成 ""；
    输出行序 = 输入行序（确定性）；不猜测类型、不做单位换算。
    """
    columns = columns or DEFAULT_COLUMNS
    mapped = []
    for row in rows:
        mapped.append(
            {
                target: (row.get(source) or "").strip()
                for target, source in columns.items()
            }
        )
    return mapped


def summarize_scores(mapped):
    """合计分值（整数、确定性）。

    注意：这只用于**桌面 Tier A** 的小表演示；Tier B 的整表统计必须交给宿主
    `matia.compute.sum_by`（plugin-spec §3.15.1：禁止把整表搬进 Python 加工）。
    """
    total = 0
    for row in mapped:
        text = row.get("score") or ""
        if text:
            total += int(text)
    return total


def on_load():
    """on_load 钩子：返回插件自述（真实运行时由宿主校验形状后丢弃）。"""
    return {"capability": "table_import", "tier": "A"}


def on_command(command_id, payload=None):
    """on_command 钩子：host 把表格文本与列映射交进来，插件只回纯数据。"""
    payload = payload or {}
    columns = payload.get("columns") or DEFAULT_COLUMNS
    rows = parse_table(payload.get("table_text", ""))
    mapped = map_rows(rows, columns)
    if command_id.endswith(".map_columns"):
        return {"rows": mapped, "score_total": summarize_scores(mapped)}
    if command_id.endswith(".preview_mapping"):
        return {"columns": columns, "row_count": len(mapped)}
    raise ValueError("未知命令：{!r}".format(command_id))
