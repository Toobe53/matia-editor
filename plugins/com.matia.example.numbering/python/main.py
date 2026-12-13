# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
"""T-067 示例插件 1/3：题目编号（Tier A）——纯函数、无第三方依赖、确定性。

运行前提（口径纪律，别写成"已支持"）：
  S-20 的 Tier A 真实运行时（桌面 CPython，ADR-0023 草案）**尚未正式接入**。
  本文件今天只作为插件包的**数据**存在：宿主 `PluginBundle::load` 只读
  `plugin.toml` 与 `[ui]` 描述符，不读 `entry`，更不会 import/执行本模块。
  真实接线后的钩子签名见 docs/dev/plugin-spec.md §4.2（本轮不实现）。

H4（插件边界）：本模块的输入输出都是**纯数据**（字符串/列表/字典），
不持有任何文档内存/节点指针；"改动文档"由宿主在事务边界按插件返回的
标签列表计算 Patch，插件自己不拼 Patch、不碰 Node。
"""

from __future__ import annotations

# ── 规则表（唯一真源）─────────────────────────────────────────────────────────
# 节点种类只有两种；编号规则：
#   chapter  → 章号自增（1、2、…），章内题目计数清零；
#   exercise → 章内题目序号自增（<章号>.<题号>，如 1.1 / 1.2）。
# Rust 侧验收测试按**同一张规则表**复刻期望值做内容等式（不执行本文件）：
# crates/matia-plugin/tests/plugin_examples_validate.rs
#   test_plugin_example_numbering_is_deterministic
CHAPTER = "chapter"
EXERCISE = "exercise"


def renumber(kinds):
    """按节点种类重编号。

    kinds: 节点种类序列，元素只能是 "chapter" / "exercise"。
    返回: 与输入等长的标签列表。
         ["chapter", "exercise", "exercise"] -> ["1", "1.1", "1.2"]
         ["chapter", "exercise", "chapter", "exercise", "exercise"]
             -> ["1", "1.1", "2", "2.1", "2.2"]
    确定性：同一输入永远得到同一输出；不依赖时间/随机/环境。
    """
    labels = []
    chapter_no = 0
    exercise_no = 0
    for kind in kinds:
        if kind == CHAPTER:
            chapter_no += 1
            exercise_no = 0
            labels.append(str(chapter_no))
        elif kind == EXERCISE:
            if chapter_no == 0:
                raise ValueError("exercise 出现在任何 chapter 之前，无法编号")
            exercise_no += 1
            labels.append("{}.{}".format(chapter_no, exercise_no))
        else:
            raise ValueError("未知节点种类：{!r}".format(kind))
    return labels


def renumber_numbers(old_numbers):
    """最小伪规则（验收测试用）：旧号列表中第一个当章号，其余当章内题号。

    [1, 2, 3] -> ["1", "1.1", "1.2"]
    空列表 -> []
    确定性：只用输入列表，无外部状态。
    """
    if not old_numbers:
        return []
    chapter_no = old_numbers[0]
    return [str(chapter_no)] + [
        "{}.{}".format(chapter_no, index)
        for index in range(1, len(old_numbers))
    ]


# ── 钩子（真实运行时的入口形状；今天不会被执行）───────────────────────────────
def on_load():
    """on_load 钩子：返回插件自述（真实运行时由宿主校验形状后丢弃）。"""
    return {"capability": "renumber", "tier": "A"}


def on_command(command_id, payload=None):
    """on_command 钩子：宿主把命令 id 与纯 JSON 参数交进来，插件只回纯数据。

    返回的 `labels` 由宿主换算成文档 Patch（H4：插件不碰文档内存）。
    """
    payload = payload or {}
    if command_id.endswith(".renumber") or command_id.endswith(".preview"):
        return {"labels": renumber(payload.get("kinds", []))}
    raise ValueError("未知命令：{!r}".format(command_id))
