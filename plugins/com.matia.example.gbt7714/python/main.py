# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
"""T-067 示例插件 2/3：GB/T 7714-2015 参考文献格式化（Tier A）——纯函数、确定性。

运行前提（口径纪律）：S-20 的 Tier A 真实运行时**尚未正式接入**（ADR-0023 草案）；
本文件今天只作为插件包数据存在，宿主 `PluginBundle::load` 不读 `entry`、不执行它。

规则依据：GB/T 7714-2015《信息与文献 参考文献著录规则》的两种最常用类型——
  专著 [M]：主要责任者. 题名: 其他题名信息[M]. 出版地: 出版者, 出版年: 页码.
  期刊 [J]：主要责任者. 析出文献题名[J]. 刊名, 年, 卷(期): 页码.
本示例只覆盖"给定字段 → 一条字符串"的确定性格式化；作者超过 3 人时的
"等"/"et al."、文献类型标识细分（[M/OL]、[J/OL]）、DOI/URL、标点全角/半角
随语种切换等，属于正式版范围（见 plugin-spec §8.5：插件文案是数据，不进
matia-i18n 的构建期键集合）。

H4：输入是纯 dict，输出是纯 str；不读文档内存、不写文件、不发网络请求。
"""

from __future__ import annotations

# 文献类型代码（GB/T 7714-2015 的"文献类型标识"最小子集）。
BOOK = "book"
JOURNAL = "journal"

# Rust 侧验收测试按**同一张规则表**复刻期望值做内容等式（不执行本文件）：
# crates/matia-plugin/tests/plugin_examples_validate.rs
#   test_plugin_example_gbt7714_formatting_is_deterministic


def format_reference(fields):
    """把一条文献的字段格式化为 GB/T 7714-2015 字符串。

    fields 是纯字典（真实运行时由宿主从文档 API 读出后传入）：
      kind: "book" | "journal"（缺省 "book"）
      authors: 作者名列表（字符串）
      title: 题名
      book:    place / publisher / year
      journal: journal / year / volume / issue / pages
    返回值：单行字符串，确定性、无外部依赖。
    """
    kind = fields.get("kind", BOOK)
    authors = ", ".join(fields["authors"])
    title = fields["title"]
    year = fields["year"]

    if kind == BOOK:
        # 专著 [M]：主要责任者. 题名[M]. 出版地: 出版者, 出版年.
        return "{}. {}[M]. {}: {}, {}.".format(
            authors,
            title,
            fields["place"],
            fields["publisher"],
            year,
        )
    if kind == JOURNAL:
        # 期刊 [J]：主要责任者. 题名[J]. 刊名, 年, 卷(期): 页码.
        return "{}. {}[J]. {}, {}, {}({}): {}.".format(
            authors,
            title,
            fields["journal"],
            year,
            fields["volume"],
            fields["issue"],
            fields["pages"],
        )
    raise ValueError("不支持的文献类型：{!r}".format(kind))


def on_command(command_id, payload=None):
    """on_command 钩子：生成引用字符串交回宿主（不改文档，复制/预览由宿主决定）。"""
    payload = payload or {}
    if command_id.endswith(".format_gbt7714"):
        return {"reference": format_reference(payload)}
    raise ValueError("未知命令：{!r}".format(command_id))
