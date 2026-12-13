# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
"""Tier B（鸿蒙）reduced 变体：**只给规则、数据留宿主**（T-067 示例的 Tier B 版）。

口径依据：docs/dev/plugin-spec.md §3.15 + ADR-0021 §6.1（N1 实测回填）。
  * Tier B = RustPython-on-wasm（桌面 wasmtime / 鸿蒙 wasmi），**只支持纯 Python 包**
    （wasip1 无 dlopen，C 扩展机制性装不上），所以 `openpyxl` 这种依赖在鸿蒙上不可用；
  * **禁止数据加工**：单次钩子内搬进 Python 的节点数 ≤ TIER_B_NODE_LIMIT（128），
    超了报 MT-7034；整表 csv/json 进出 Python 在 wasmi 上是桌面的 3621×——
    **不是"不推荐"，是禁止**。
  * 数据加工的替代物是宿主侧 `matia.compute`（T-068 才落地；本轮**不存在**）。

所以 reduced 变体不读表格、不遍历行、不做 sum/group：它只声明"映射 + 聚合"的
**规则参数**，由宿主 Rust 侧执行（安装器按 plugin.toml 的 `harmony = "reduced"`
在鸿蒙上自动选它，见 plugin-spec §3.15.5 判定顺序③）。

本文件是**规则数据**，不是可执行入口：不 `import matia`、不调用任何运行时、
不随宿主构建被 import（今天没有 Tier A/B 真实运行时，S-20 未接入）。
"""

from __future__ import annotations

# 安装器选择该变体的标记（plugin-spec §3.15.5：作者提供 harmony = "reduced" 就自动选它）。
HARMONY_VARIANT = "reduced"

# 列映射规则：文档字段 -> 表格列标题。与 Tier A 的 DEFAULT_COLUMNS 同构，
# 但这里只是**声明**；读表由宿主完成（宿主侧 I/O 不受 wasmi 预算限制）。
MAPPING_RULES = {"title": "题名", "kind": "类型", "score": "分值"}

# 聚合规则：只描述"要宿主算什么"，不描述"怎么搬数据"。
# 语义与 T-068 的 matia.compute 对齐：
#   matia.compute.sum_by(kind="Exercise", key="chapter", value="score")
#     -> 按节点的 chapter 属性分组，对 score 求和；返回小规模的 {chapter: total} 映射，
#        **不返回**任何节点列表（避免跨 wasm 边界搬整篇文档）。
#   matia.compute.group_by(kind="Exercise", key="chapter")
#     -> 只返回 {chapter: [node_id, ...]} 的 id 分组（宿主侧可继续渲染/导出）。
AGGREGATE_RULES = {
    "sum": {
        "method": "matia.compute.sum_by",
        "kind": "Exercise",
        "key": "chapter",
        "value": "score",
    },
    "group": {
        "method": "matia.compute.group_by",
        "kind": "Exercise",
        "key": "chapter",
    },
}

# Tier B 的硬性预算（写进规则，供宿主/安装器校验；数字来自 plugin-spec §3.15.2）：
#   单次钩子累计搬入节点数 <= 128（MT-7034）；钩子预算桌面 200 ms / 鸿蒙 2000 ms。
TIER_B_NODE_LIMIT = 128


def describe_reduced_rules():
    """返回 reduced 变体的自述（纯数据；宿主用它渲染"鸿蒙上功能差异"提示）。"""
    return {
        "harmony": HARMONY_VARIANT,
        "data_processing": "host",  # 数据加工交宿主 matia.compute，不搬进 Python
        "mapping": dict(MAPPING_RULES),
        "aggregate": {name: dict(rule) for name, rule in AGGREGATE_RULES.items()},
        "node_limit": TIER_B_NODE_LIMIT,
    }


def to_sum_by_spec(key, value, kind="Exercise"):
    """生成宿主调用参数（只拼参数，不执行；matia.compute 端口 T-068 尚未落地）。"""
    return {
        "method": "matia.compute.sum_by",
        "args": {"kind": kind, "key": key, "value": value},
    }


def to_group_by_spec(key, kind="Exercise"):
    """生成宿主调用参数（同上，只拼参数，不执行）。"""
    return {
        "method": "matia.compute.group_by",
        "args": {"kind": kind, "key": key},
    }
