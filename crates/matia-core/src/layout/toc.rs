// SPDX-License-Identifier: Apache-2.0
//! 目录/页码两 pass 不动点的数据类型（T-019 / TD-17）。
//!
//! R-53 第三步从 `layout/mod.rs` **纯移动**：TOC 轮数/缩进常量、迭代报告
//! [`TocReport`]、每轮页码标签 [`GeneratedLabels`] 与生成块定位 [`GeneratedBlocks`]。
//! 两 pass 驱动本身在 `flows.rs`；本文件只放状态模型。

use super::{BlockId, LayoutDiagnostic};

/// 目录/页码两 pass 迭代的轮数上限（T-019）。
///
/// `docs/verify/page.verify.md:27` 钉死"最多 5 轮；第 5 轮仍变化即判失败"。
/// 这是那一句的**唯一实现值**：`layout_with_toc_report` 把实际轮数报给调用方；
/// 超过上限时用最后一轮结果并置 `converged = false`（不 panic、不产空白页）。
pub const TOC_MAX_ROUNDS: usize = 5;

/// 目录条目的层级缩进（em/级）：层级 1/2/3 → 0/2em/4em（T-019）。
///
/// 目录行是**生成块**（不在 `paragraphs_indexed` 里），层级映射无法从 `BlockKind`
/// 反读（整块是 `Paragraph`），所以缩进就是层级的公开可观测形态：
/// 第 i 条的首字形 x == `(level − 1) × TOC_INDENT_PER_LEVEL_EM × em`。
pub const TOC_INDENT_PER_LEVEL_EM: i32 = 2;

/// 目录/页码两 pass 迭代的诊断（T-019）。
///
/// 任务书允许"实现里暴露迭代轮数"以便把上限 ≤5 轮钉成测试；`LayoutResult` 契约
/// 不加字段，所以轮数走独立入口 [`layout_with_toc_report`] 返回。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TocReport {
    /// 实际执行的迭代轮数（无 `TOC`/`PageNumber` 节点的文档为 0：不需要迭代）
    pub rounds: usize,
    /// 是否在 [`TOC_MAX_ROUNDS`] 内到达不动点（页码标签不再变化）
    pub converged: bool,
}

/// 一轮迭代的页码标签状态（T-019）。
///
/// 三个向量分别对应"标题（目录条目的目标）"、"`PageNumber` 节点"与"图目录条目
/// 的目标（`Figure` 的题注块）"，元素都是**阿拉伯页码标签**（页下标 + 1）。
/// 首轮全部 `"0"`（占位），之后每轮用上一轮分页结果刷新。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct GeneratedLabels {
    /// 每条目录条目的页码标签（顺序 == Heading 文档顺序）
    pub(super) heading: Vec<String>,
    /// 每个 `PageNumber` 节点的页码标签（顺序 == 节点文档顺序）
    pub(super) page: Vec<String>,
    /// 每个图目录条目的页码标签（顺序 == 关联到 `Figure` 的 `FigureCaption` 文档顺序）
    pub(super) figure: Vec<String>,
}

/// 一轮建流里生成块的定位信息（两 pass 不动点用）。
///
/// 生成块（表格/TOC/PageNumber）的 `BlockId` 落在文本 id 空间之后；这里记下
/// "哪个 id 是标题块 / 哪个 id 是 PageNumber 块"，下一轮才能从分页结果反查页号。
#[derive(Debug, Default)]
pub(super) struct GeneratedBlocks {
    /// 标题块 id（文档顺序；目录条目的目标）
    pub(super) heading_ids: Vec<BlockId>,
    /// `PageNumber` 生成块 id（文档顺序）
    pub(super) page_ids: Vec<BlockId>,
    /// 图目录条目的目标块 id（顺序 == 图目录条目文档顺序；`None` = 该图这次没排出来，
    /// 例如默认入口缺资源表）。落页后用它反查 figure 所在页。
    pub(super) figure_ids: Vec<Option<BlockId>>,
    /// 建流阶段产生的诊断（T-017 图资源相关；编号/引用的诊断在 [`Numbering`] 里）。
    ///
    /// 与 [`GeneratedLabels`] 一样随每一轮建流重算：两 pass 不动点只关心"最终那份流"，
    /// 诊断也必须来自最终那份（否则同一张缺图会被报 2~5 次）。
    pub(super) diagnostics: Vec<LayoutDiagnostic>,
}
