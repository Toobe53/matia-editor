// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `matia.compute`：Tier B（鸿蒙）数据加工的**宿主侧替代物**（T-068）。
//!
//! # 为什么有这个模块
//!
//! ADR-0021 §2.3 / §6.1 的 N1 实测：鸿蒙上只有 RustPython-on-wasmi，且
//! `numpy`/`pandas` **没有可用的 wasm 构建**（`wasip1` 无 `dlopen`，PyPI 的 66 个
//! numpy wheel 里没有 wasm 标签）。把 2000 个节点的 json 搬进 Python 再算：
//! 桌面 CPython 6.4 ms、wasmi **23 139 ms**（3621 倍）。所以 `plugin-spec.md`
//! §3.15.1 把"整篇文档进 Python 做数据加工"列为**禁止**（单钩子搬运量 >
//! `TIER_B_NODE_LIMIT` = 128 即 `MT-7034`），§3.15.5 给出替代路径：
//! **插件给选择器和规则，让宿主干活**。
//!
//! 本模块就是"宿主干活"的落点：选择、分组统计、排序、去重、数组运算、矩阵基本运算
//! 全部用 Rust 整数实现，**四端一致**（桌面 / 鸿蒙 / CLI / FFI 同一份代码，无
//! Python→C 的 marshalling）。它对应 `docs/dev/work-split.md` 的 T-068，是
//! `docs/dev/product-boundary.md` N-19 的正面对价。
//!
//! # 边界：插件只拿结果，不拿数据
//!
//! 本模块的公开函数只在**宿主内部**被调用：未来的插件 RPC 层（T-069）把
//! `matia.compute.sum_by(selector, field)` 翻译成这里的调用，**`&Tree` 只由宿主持有**，
//! 不进任何 RPC 参数。插件侧能看到的只有下面这些结果：
//!
//! | API | 插件侧拿到的结果 | 规模 |
//! |---|---|---|
//! | [`select`] | 节点 **id 字符串**列表 | O(k)，k = 选择器命中数 |
//! | [`sum_by`] | 一个 [`SumResult`]（两个整数） | **O(1)** |
//! | [`group_by`] | `BTreeMap<String, GroupStat>` | O(分组数) |
//! | [`sort_by`] | id 字符串列表 | O(k) |
//! | [`dedup_texts`] | `(不同文本, 次数)` 列表 | O(不同文本数) |
//!
//! **插件永远拿不到 `Node`/`NodeView` 快照，也拿不到整篇文档的 JSON。**
//! [`TransferStats::copied_nodes`] 是这条不变量的宿主计数器：本模块所有 API 都**不写**
//! 它（结构上就没有拷贝节点的代码路径）。判据：
//! `tests/compute.rs::test_compute_never_copies_document_into_plugin` —— 运行时计数
//! 器 = 0 + 输出规模不随节点数增长 + 源码静态扫描（公开签名不返回节点类型、源码无
//! `f32`/`f64`）。
//!
//! # 计算纪律（ADR-0002 精神）
//!
//! - **全整数**：输入输出是 `i64`，累加用 `i128` 后**饱和**回 `i64`
//!   （不 panic、不 wrap，见 [`clamp_i64`]）；
//! - **零浮点**：本模块不出现 `f32`/`f64`；`mean_floor` 用整数地板除（负数向下取整）；
//! - **零新依赖**：只用 `std`（`BTreeMap` 由 std 提供）；
//! - **确定性**：分组/去重结果用 `BTreeMap`（字符串序），排序给出全序（见 [`sort_by`]），
//!   同一输入两次调用结果逐值相同；
//! - **只读**：全部 API 只借 `&Tree`，没有任何写文档的路径。
//!
//! # 复杂度
//!
//! 读侧 API 都是**单趟扫 `Tree::nodes`**：O(n) 时间、O(1) 额外状态（结果规模见上表）；
//! [`sort_by`] 额外 O(k log k)，[`group_by`] 额外 O(g)（g = 分组数）。数组/矩阵 API 与
//! 文档无关：`O(n)` / `O(mkn)`。

mod aggregate;
mod array;
mod dedup;
mod matrix;
mod select;
mod sort;

pub use aggregate::{group_by, sum_by, GroupKey, GroupStat, NumberField, SumResult};
pub use array::{max, mean_floor, min, prefix_sums, sum};
pub use dedup::dedup_texts;
pub use matrix::{mat_mul, transpose};
pub use select::{select, Selector};
pub use sort::{sort_by, SortOrder};

use crate::doc::Tree;

/// 把 `i128` 累加值**饱和**回 `i64`（不 panic、不 wrap）。
///
/// 为什么需要它：`NodeProps` 的字段是 `i32`/`u16`/`u8`，但一本教材可能有上万段，
/// 累加在极端输入下仍可能越过 `i64`；debug 构建的整数溢出会 panic（违反 H1 精神）。
/// 用 `i128` 累加 + 饱和收口是**零依赖、确定性**的做法：溢出时钉在
/// `i64::MIN`/`i64::MAX`，不静默回绕、不中止。
pub(crate) fn clamp_i64(value: i128) -> i64 {
    value.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

/// 一次插件钩子内**跨进插件侧（Python）的文档节点数**（Tier B 的搬运量口径）。
///
/// `plugin-spec.md` §3.15.1 的判定标准是"搬运量"而不是函数名：单次钩子累计搬进
/// 插件侧的节点数 > `TIER_B_NODE_LIMIT`（128）即拒绝。计数器由宿主持有，
/// `matia.compute` 的返回值（id 列表 / 聚合数字 / 文本分组）**都不是节点**，
/// 所以本模块跑完这个数恒为 0。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransferStats {
    /// 已经复制进插件侧的 `Node`/`NodeView` 快照个数（id 与聚合结果**不计**）。
    pub copied_nodes: usize,
}

impl TransferStats {
    /// 记账入口：宿主 RPC 层（T-069）每把一个节点序列化进插件侧就调一次。
    ///
    /// 本模块**不调用它**——compute 的所有 API 都直接产出结果，没有节点拷贝路径。
    /// 保留入口是为了让计数器不是"永远 0 的装饰"：`tests/compute.rs` 先证明它能涨
    /// （`add(7)` → 7），再证明 compute 跑完整套 API 后它仍是 0。
    pub fn add(&mut self, nodes: usize) {
        self.copied_nodes = self.copied_nodes.saturating_add(nodes);
    }
}

/// 宿主侧计算会话（一次插件钩子 = 一个会话）。
///
/// 为什么要有会话而不是只有自由函数：Tier B 的搬运量按**钩子**累计
/// （`plugin-spec.md` §3.15.2：预算按钩子记，不按调用记），统计必须挂在一个跨多次
/// 调用的对象上。会话持有宿主自己的 `&Tree`（只读借用，**不出现在任何 RPC 参数里**），
/// 插件侧只拿到各方法返回的结果。
#[derive(Debug)]
pub struct Compute<'a> {
    tree: &'a Tree,
    stats: TransferStats,
}

impl<'a> Compute<'a> {
    /// 在给定文档上开一个计算会话（只读借用，不改文档）。
    pub fn new(tree: &'a Tree) -> Self {
        Self {
            tree,
            stats: TransferStats::default(),
        }
    }

    /// 本次会话累计的搬运量（`copied_nodes` 恒为 0；判据见模块文档）。
    pub fn transfer_stats(&self) -> TransferStats {
        self.stats
    }

    /// 见 [`select`]。
    pub fn select(&self, selector: &Selector) -> Vec<String> {
        select(self.tree, selector)
    }

    /// 见 [`sum_by`]。
    pub fn sum_by(&self, selector: &Selector, field: NumberField) -> SumResult {
        sum_by(self.tree, selector, field)
    }

    /// 见 [`group_by`]。
    pub fn group_by(
        &self,
        selector: &Selector,
        key: GroupKey,
        field: NumberField,
    ) -> std::collections::BTreeMap<String, GroupStat> {
        group_by(self.tree, selector, key, field)
    }

    /// 见 [`sort_by`]。
    pub fn sort_by(
        &self,
        selector: &Selector,
        field: NumberField,
        order: SortOrder,
    ) -> Vec<String> {
        sort_by(self.tree, selector, field, order)
    }

    /// 见 [`dedup_texts`]。
    pub fn dedup_texts(&self, selector: &Selector) -> Vec<(String, usize)> {
        dedup_texts(self.tree, selector)
    }
}
