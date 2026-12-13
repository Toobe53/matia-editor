// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 段落抽取与派生编号：语义树 → 块文本序列、标题/图/表编号、`CrossRef` 标签与诊断。
//!
//! 过滤规则（`paragraphs_indexed`）仍是全仓唯一实现（R-02）；`mod.rs` 的门面
//! `pub(crate) use` 保持既有路径可用。纯移动自 `layout/mod.rs`（R-53① 第二步），零行为变化。
#![deny(missing_docs)]

use std::collections::{HashMap, HashSet};

use crate::doc::Tree;
use crate::geom::Length;

use super::blocks::{style_for, BlockKind, BlockStyle};
use super::{
    caption_block_text, caption_owner, caption_style, heading_number, is_caption_kind,
    node_block_numbered, node_block_with, PageSetup,
};

/// 纯文本 → 段落序列（`# ` 开头为标题，空行分段）。spike 用入口。
pub fn paragraphs_from_text(text: &str) -> Vec<(BlockKind, String)> {
    let mut out = Vec::new();
    for para in text.split("\n\n") {
        let t = para.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = t.strip_prefix("# ") {
            out.push((BlockKind::Heading1, rest.trim().to_string()));
        } else {
            out.push((BlockKind::Paragraph, t.replace('\n', " ")));
        }
    }
    out
}

/// 从语义树里抽出"段落文本"序列（[`paragraphs_indexed`] 的投影）。
///
/// 为什么保留这个形状：`layout::layout` 与既有调用方要的就是 `(BlockKind, String)`；
/// 但**过滤规则只在 [`paragraphs_indexed`] 里写一次**，这里只做投影，不再复制任何判断。
pub(crate) fn paragraphs(tree: &Tree) -> Vec<(BlockKind, String)> {
    paragraphs_indexed(tree)
        .into_iter()
        .map(|(_, kind, text)| (kind, text))
        .collect()
}

/// 语义树 → `(节点下标, 块类型, 文本)`：**排版侧过滤规则的全仓唯一实现**（引擎请求 R-02）。
///
/// 四条规则（`docs/dev/product-boundary.md` §2.4、PRD §7.1）：
///
/// 1. `Heading` → 标题块；`Paragraph` / `Exercise` / `Text` → 正文块；**其余节点丢弃**；
/// 2. 节点自身 `text` 为空时，聚合**直接子节点**的非空 `text`（空格连接，按节点顺序）；
/// 3. 聚合后仍为空 → **不入排版**（空章节不产生空行）；
/// 4. 留下的节点按文档顺序编号，这个序号就是 `BlockId.0`（块下标）。
///
/// 返回的 `usize` 是**节点下标**（`tree.nodes` 的下标），调用方拿它把"第 k 个标题"
/// 对回"第几个块" —— 桌面壳 R2 的「标题 → 页码」大纲就靠这条对应关系，
/// 此前它在壳里照抄了这四条规则（`engine.rs::node_block_index`）。
///
/// 谁在消费：`layout::layout`（经 [`paragraphs`]）与门面
/// [`crate::facade::LayoutEngine::paragraphs_indexed`]。**改这里就是改排版语义**，
/// 两处会一起变 —— 这正是 R-02 想要的效果（壳不会再静默错位）。
pub(crate) fn paragraphs_indexed(tree: &Tree) -> Vec<(usize, BlockKind, String)> {
    let mut out = Vec::new();
    for i in 0..tree.nodes.len() {
        if let Some((kind, text)) = node_block(tree, i) {
            out.push((i, kind, text));
        }
    }
    out
}

/// 单个节点 → 一个排版块 `(BlockKind, 文本)`；不参与排版返回 `None`。
///
/// 这是 [`paragraphs_indexed`] 四条规则的**唯一实现**（候选类型 / 子节点文本聚合 /
/// 空文本不入排版 / 标题层级），抽出来给 [`flows_styled`] 复用——文本块与表格混排时
/// 两边的过滤规则不能各写一份（否则表格文档与纯文本文档会对同一节点给出不同答案）。
pub(crate) fn node_block(tree: &Tree, i: usize) -> Option<(BlockKind, String)> {
    node_block_with(tree, i, None)
}
/// 节点 `kind` 是否**被布局消费/已知**（V-6 的不支持节点判据的唯一实现）。
///
/// 白名单而不是黑名单：布局只认这几类节点，其余 kind 没有排版语义（`Formula`/
/// `Index`/`TocEntry`/`Math`/任意规范外未知 kind），必须由
/// [`unsupported_node_kinds`] 报出来，**禁止静默丢弃**（外部审查 ⑤ / R-48）。
///
/// 白名单按"这一段代码怎么消费它"分组：
/// - 文本块：`is_layout_candidate` 的四类（[`paragraphs_indexed`] 的唯一过滤规则）；
/// - 生成块：`flows_styled_once` 主循环显式 match 的 `Table`/`TOC`/`PageNumber`/
///   `FigureList`/`Figure`（T-015/T-017/T-019/TD-17）；
/// - 题注：`FigureCaption`/`TableCaption`（编号入口下作为正文块；空题注不产块
///   但**不是**不支持——它是"没有可排的文本"，不是"这个类型不认识"）；
/// - 表格子树：`TableRow`/`TableCell`（`layout/table.rs::build_table` 按父节点消费）；
/// - 行内：`Span`（既有测试/迁移夹具的行内文本载体：父块文本为空时被**聚合**进块
///   文本，见 [`node_block_with`]）、`CrossRef`（编号替换）、`FootnoteRef`（注区引用）；
/// - 脚注正文：`Footnote`（`footnote_input` → 页底注区）；
/// - 结构容器：`Document`（根）/`Section`（块级容器）——本就不产块，不是丢弃。
fn is_layout_known_kind(kind: &str) -> bool {
    matches!(
        kind,
        // 文本块（is_layout_candidate）
        "Heading" | "Paragraph" | "Exercise" | "Text"
        // 生成块（flows_styled_once 主循环显式消费）
        | "Table" | "TOC" | "PageNumber" | "FigureList" | "Figure"
        // 题注（随宿主/正文块；空题注不产块 ≠ 不支持）
        | "FigureCaption" | "TableCaption"
        // 表格子树（layout/table.rs 消费）
        | "TableRow" | "TableCell"
        // 行内节点（聚合进父块文本 / 引用替换 / 注区引用）
        | "Span" | "CrossRef" | "FootnoteRef"
        // 脚注正文（注区消费）
        | "Footnote"
        // 结构容器（本就不产块）
        | "Document" | "Section"
    )
}

/// 文档里被布局**丢弃**的节点类型统计（V-6 / R-48）：`(kind, count)`。
///
/// 返回顺序 = 每类首个节点在 `tree.nodes` 里的文档顺序；同类节点合并成一条
/// （`count` = 该 kind 的节点数）。判据是 [`is_layout_known_kind`] 的白名单——
/// 与 [`flows_styled_once`] 建流时用的是**同一份判据**，不会出现"建流丢了但诊断没报"
/// 或反过来"报了但内容其实排进去了"的分叉。
///
/// 空 `Tree` / 全部节点的 kind 都被支持时返回空 `Vec`（不产空诊断：正常文档零噪音）。
///
/// 为什么独立成 `pub fn`（与 [`numbering`] 同款纯计算）：桌面壳的**缓存路径不重排**
/// （`default_layout_diagnostics`），R-48 下一批要展示"哪些节点没排"时可以直接用这份
/// 纯计算补诊断，不必为了诊断再排一遍整本书。
pub fn unsupported_node_kinds(tree: &Tree) -> Vec<(String, usize)> {
    // 不同 kind 的数量在真实文档里是个位数（B1 压力书 18 类里 7 类不支持），
    // 线性查找比哈希表更省——而且天然保持"首次出现"的文档顺序。
    let mut out: Vec<(String, usize)> = Vec::new();
    for node in &tree.nodes {
        if is_layout_known_kind(&node.kind) {
            continue;
        }
        match out
            .iter_mut()
            .find(|(kind, _)| kind.as_str() == node.kind.as_str())
        {
            Some((_, count)) => *count += 1,
            None => out.push((node.kind.clone(), 1)),
        }
    }
    out
}
// ─────────────────────────────────────────────────────────────────────────────
// 自动编号 + 交叉引用（T-071 / TD-18 收口）
//
// 规格：`docs/dev/numbering-crossref-spec.md`。三句话：
//   1. 编号是**派生量**：每次布局从语义树现场算，**不回写 `Tree`**、不加 props；
//   2. 标题 = `编号 + 全角空格 + 原标题`（同字号、同行首、不新增块）；
//      图/表按章编号（章号取最近 `Heading` level 1 的编号，章前对象章号 0），
//      题注文本前缀 `图 X-Y　` / `表 X-Y　`；
//   3. `CrossRef` 的 `node.text` 存目标 id，解析成**行内文本**；悬空/重复目标只记
//      诊断（不 panic、不静默改内容），入口见 [`layout_with_diagnostics`]。
//
// # 为什么不改旧入口的行为
//
// 规格 §1 要求"编号是派生量"，而 R2 判据 5（`tests/props_channel.rs` 的
// `test_props_default_layout_is_unchanged_from_kind_path` /
// `test_props_default_matches_txt_pipeline_including_grid`）钉死了
// "`layout(tree)` == `layout_blocks(paragraphs(tree))`"——树路径一旦给标题加编号，
// 两条旧断言当场变红。所以编号走**新入口** [`layout_numbered`] /
// [`layout_with_diagnostics`]，[`layout`] 与 [`layout_with_toc_report`] 零行为变化。
// 这是一处**已登记的规格偏离**（T-071 报告 §偏离），后续若要 `layout` 默认编号，
// 必须同批更新那两条 R2 判据并重 bless 样张。
//
// # T-072（D-21）：编号已接为默认
//
// T-071 的"编号走独立入口"是一处**已登记**的阶段性偏离（D-21 之前的保守选择）。
// T-072 按 D-21 把编号接成默认行为：[`layout`] / [`layout_with_toc_report`] /
// 门面 [`crate::facade::LayoutEngine::layout_tree`] 全部走编号路径，
// [`layout_numbered`] / [`layout_with_diagnostics`] 与 [`layout`] **同源同结果**
// （诊断/轮数只是额外返回值）。同批有据更新：`tests/props_channel.rs` 判据 5
// 改为比较"同一 numbered 入口"（`layout(tree) == layout_blocks(numbered_paragraphs(tree))`），
// `tests/toc.rs` 的标题期望改成 `编号 + 全角空格 + 标题`，样张三形态 sha 是有意的基线变更
// （每个标题多若干编号字形，见 T-072 报告）。
// ─────────────────────────────────────────────────────────────────────────────
/// 编号与交叉引用的诊断（T-071）。
///
/// 诊断是**派生量**：只报告"引用没解析成功"，不 panic、不改写内容。旧入口
/// （[`layout`]）不应用编号也不产诊断；要拿诊断走 [`layout_with_diagnostics`]
/// （或纯计算的 [`numbering`]）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutDiagnostic {
    /// `CrossRef` 的目标不存在，或目标节点没有可引用的标签（例如目标是正文段落）：
    /// 引用**保留原文**（目标 id）并记一条诊断。
    DanglingCrossRef {
        /// `CrossRef` 节点在 `tree.nodes` 里的下标
        node: usize,
        /// 原始目标 id（`node.text` 去首尾空白后的原样内容）
        target: String,
    },
    /// 目标 id 在树里重复：取**文档顺序第一个**目标，并记一条诊断。
    DuplicateCrossRefTarget {
        /// `CrossRef` 节点在 `tree.nodes` 里的下标
        node: usize,
        /// 目标 id
        target: String,
    },
    /// `Figure` 节点找不到资源（T-017）：**不产图、不 panic**。
    ///
    /// 题注仍按普通文本块照排（内容不丢）；调用方从诊断里拿到缺失的资源名，
    /// 决定提示/补资源——**不静默把图当不存在**。
    FigureMissingResource {
        /// `Figure` 节点在 `tree.nodes` 里的下标
        node: usize,
        /// 缺失的资源名（`Figure` 节点 `text` 去首尾空白后的原样内容）
        resource: String,
    },
    /// 图超过浮动体面积上限（T-017，`MT-2003`：图高 > 70% 版心）：**拒放**。
    ///
    /// 拒放 = 不产 `PageItem::Image`（题注照排），并给出实际图高与上限的**内容等式**
    /// 判据（调用方可直接显示/断言，不靠猜）。不静默降级成"没有这张图"。
    FigureTooLarge {
        /// `Figure` 节点在 `tree.nodes` 里的下标
        node: usize,
        /// 实际计算出的图高（1/1000 pt）
        image_height: Length,
        /// 上限（`float_area_ok(content_height, [image_height], 700)` 的边界值）
        limit: Length,
    },
    /// 布局**不支持**的节点类型（V-6 / R-48）：**不静默丢弃**。
    ///
    /// 同一 kind 在文档里的所有节点**合并成一条**（`count` = 节点数），按文档顺序
    /// 首次出现排列。判据是白名单 [`unsupported_node_kinds`]：文本块四类、表格/图/
    /// 题注/目录等已接通节点、行内节点与结构容器之外的一切 kind（`Formula`/`Index`/
    /// `TocEntry`/`Math`/规范外未知 kind……）都报。
    ///
    /// 这些节点没有对应的排版语义（块级节点内容不进版面；行内子节点可能被父块的
    /// "空父节点聚合子节点文本"规则降级成普通正文，但节点语义/样式丢失）。
    /// 诊断只报告"哪些类型没被支持"，**不改写内容、不 panic、不降级成错误**：
    /// 内容照旧原样留在 `Tree` 里（未知节点保留是 `doc` 层契约，`doc.verify.md` 钉着），
    /// 调用方（CLI stderr / 桌面状态栏，R-48 下一批接线）据此提示用户"这份文档里
    /// 有 N 个 X 节点没有被排版"。
    ///
    /// 空节点（如 `Paragraph` 无文本）**不算**不支持：它们按 PRD §7.1 本就不产块。
    UnsupportedNode {
        /// 节点 kind（`doc::Node::kind` 原样，不做大小写/别名归一）
        kind: String,
        /// 该 kind 在文档里被布局丢弃的节点数（同类合并）
        count: usize,
    },
}

impl LayoutDiagnostic {
    /// 稳定错误码（`MT-xxxx`）——诊断与错误对账的唯一编号，不随文案变化。
    ///
    /// - 悬空/重复引用 → `MT-2001`（`numbering-crossref-spec.md` §3：MT-2001 级警告）；
    /// - 缺图资源 → `MT-4001`（与 `doc::resources` 的解码失败同一类"图像装不下"）；
    /// - 图超大 → `MT-2003`（`Code::LayoutBlockOverflow`，`content-format-rules.md` §2）；
    /// - 不支持节点 → `MT-2005`（V-6 分配；`MT-2004` 被 PRD 附录 D 的"表格跨页失败"与
    ///   `engine-capability-spec.md` 的插件 prop 预留，不复用）。
    pub fn code(&self) -> &'static str {
        match self {
            LayoutDiagnostic::DanglingCrossRef { .. }
            | LayoutDiagnostic::DuplicateCrossRefTarget { .. } => "MT-2001",
            LayoutDiagnostic::FigureMissingResource { .. } => "MT-4001",
            LayoutDiagnostic::FigureTooLarge { .. } => "MT-2003",
            LayoutDiagnostic::UnsupportedNode { .. } => "MT-2005",
        }
    }
}

/// 派生编号表（T-071）：标题编号 + 图/表编号 + 交叉引用标签。
///
/// **派生量，不回写 `Tree`**（`numbering-crossref-spec.md` §1）：每次布局现场算，
/// 不新增 props、不引第二份真源；移动章/改标题只需重排，编号与引用自然重算。
///
/// 由 [`numbering`] 计算；测试用它做**逐条内容等式**（`labels[i] == Some("图 1-2")`），
/// 两个编号布局入口把它落成行内文本。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Numbering {
    /// 每个节点下标 → 标签：
    /// - `Heading`（会产出标题块的）→ `1` / `1.2` / `1.2.3`；
    /// - `Figure` / `Table` → `图 1-2` / `表 2-3`；
    /// - `FigureCaption` / `TableCaption`（宿主图/表存在时）→ 宿主的标签；
    /// - 其余节点、不进排版的空标题、孤立题注 → `None`。
    pub labels: Vec<Option<String>>,
    /// 每个节点下标 → `CrossRef` 解析后的**行内标签**（`None` = 悬空/重复/目标无标签）。
    pub references: Vec<Option<String>>,
    /// 诊断（按 `CrossRef` 的文档顺序）。
    pub diagnostics: Vec<LayoutDiagnostic>,
    /// 有 `CrossRef` **直接子节点**的父节点下标集合（内部加速表，不是契约）。
    ///
    /// 为什么要它：`node_block_with` 在"节点自身 text 非空"的保守分支里要把
    /// CrossRef 标签追加到块末，旧实现为此**逐节点扫全树**找子节点（O(n²)）。
    /// 编号默认启用（T-072）后这条路径每次排版都走，B1 压力书（846 块）的
    /// **增量重排**预算（16 ms）因此被吃掉几毫秒——把它预计算成集合后恢复 O(n)。
    pub(crate) crossref_parents: std::collections::BTreeSet<usize>,
}

/// 计算派生编号（T-071 的**唯一实现**）：不回写 `Tree`、不 panic。
///
/// 规则（`numbering-crossref-spec.md` §2/§3）：
/// - 只有**会产出排版块**的标题才有编号（空标题被 `paragraphs_indexed` 丢弃，不占号，
///   这样显示出来的编号永远连续）；
/// - 图/表序号在**本章内**从 1 起；章号 = 该对象之前最近一级标题的编号，章前对象 = 0；
/// - 题注跟随宿主标签：图题在 `Figure` 下方（紧跟），表题在 `Table` 上方（紧邻）；
/// - `CrossRef` 目标是 `Heading` → 标题编号；是 `Figure`/`Table`（含题注）→ 图/表标签；
///   目标不存在/无标签 → 保持原文并记 [`LayoutDiagnostic::DanglingCrossRef`]；
///   目标 id 重复 → 取文档顺序第一个并记 [`LayoutDiagnostic::DuplicateCrossRefTarget`]。
pub fn numbering(tree: &Tree) -> Numbering {
    let node_count = tree.nodes.len();
    let mut out = Numbering {
        labels: vec![None; node_count],
        references: vec![None; node_count],
        diagnostics: Vec::new(),
        crossref_parents: std::collections::BTreeSet::new(),
    };
    // 1) 标题块表：与 TOC 的标题清单同源（`paragraphs_indexed` 的唯一过滤规则）。
    let mut heading_kind: Vec<Option<BlockKind>> = vec![None; node_count];
    for (index, kind, _text) in paragraphs_indexed(tree) {
        if kind.is_heading() {
            if let Some(slot) = heading_kind.get_mut(index) {
                *slot = Some(kind);
            }
        }
    }
    // 2) 文档顺序一遍：标题编号（1 / 1.2 / 1.2.3）+ 图/表按章编号。
    let mut counts = [0u32; 3];
    let mut chapter: u32 = 0;
    let mut figure_seq: u32 = 0;
    let mut table_seq: u32 = 0;
    for index in 0..node_count {
        if let Some(Some(kind)) = heading_kind.get(index) {
            if let Some(level) = kind.heading_level() {
                let slot = usize::from(level - 1);
                if let Some(counter) = counts.get_mut(slot) {
                    *counter = counter.saturating_add(1);
                }
                // 进入更深/同级标题时，其下各级计数器归零（1.2 之后下一个二级是 1.3）。
                for deeper in counts.iter_mut().skip(slot.saturating_add(1)) {
                    *deeper = 0;
                }
                if level == 1 {
                    chapter = counts.first().copied().unwrap_or(0);
                    figure_seq = 0;
                    table_seq = 0;
                }
                let end = slot.saturating_add(1).min(counts.len());
                out.labels[index] = Some(heading_number(&counts[..end]));
            }
        }
        let node_kind = match tree.nodes.get(index) {
            Some(node) => node.kind.as_str(),
            None => continue,
        };
        match node_kind {
            "Figure" => {
                figure_seq = figure_seq.saturating_add(1);
                out.labels[index] = Some(format!("图 {chapter}-{figure_seq}"));
            }
            "Table" => {
                table_seq = table_seq.saturating_add(1);
                out.labels[index] = Some(format!("表 {chapter}-{table_seq}"));
            }
            _ => {}
        }
    }
    // 3) 题注跟随宿主标签（宿主关联规则见 [`caption_owner`]）。
    for index in 0..node_count {
        let is_caption = tree
            .nodes
            .get(index)
            .map(|node| is_caption_kind(&node.kind))
            .unwrap_or(false);
        if !is_caption {
            continue;
        }
        if let Some(owner) = caption_owner(tree, index) {
            if let Some(label) = out.labels.get(owner).and_then(|label| label.clone()) {
                out.labels[index] = Some(label);
            }
        }
    }
    // 4) CrossRef 解析：目标 id 重复只记诊断（取第一个），悬空保留原文。
    let mut first_index: HashMap<&str, usize> = HashMap::with_capacity(node_count);
    let mut duplicated: HashSet<&str> = HashSet::new();
    for (index, node) in tree.nodes.iter().enumerate() {
        if first_index.contains_key(node.id.as_str()) {
            duplicated.insert(node.id.as_str());
        } else {
            first_index.insert(node.id.as_str(), index);
        }
        // 加速表：父节点只要有一个 CrossRef 直接子节点，`node_block_with` 才需要去
        // 扫子节点（见 `Numbering::crossref_parents`）。
        if node.kind == "CrossRef" {
            if let Some(parent) = node.parent {
                out.crossref_parents.insert(parent);
            }
        }
    }
    for (index, node) in tree.nodes.iter().enumerate() {
        if node.kind != "CrossRef" {
            continue;
        }
        let target = node.text.trim();
        if target.is_empty() {
            out.diagnostics.push(LayoutDiagnostic::DanglingCrossRef {
                node: index,
                target: String::new(),
            });
            continue;
        }
        match first_index.get(target) {
            None => out.diagnostics.push(LayoutDiagnostic::DanglingCrossRef {
                node: index,
                target: target.to_string(),
            }),
            Some(&target_index) => {
                if duplicated.contains(target) {
                    out.diagnostics
                        .push(LayoutDiagnostic::DuplicateCrossRefTarget {
                            node: index,
                            target: target.to_string(),
                        });
                }
                match out.labels.get(target_index).and_then(|label| label.clone()) {
                    Some(label) => {
                        if let Some(slot) = out.references.get_mut(index) {
                            *slot = Some(label);
                        }
                    }
                    None => out.diagnostics.push(LayoutDiagnostic::DanglingCrossRef {
                        node: index,
                        target: target.to_string(),
                    }),
                }
            }
        }
    }
    out
}
/// 编号版"块文本"序列（T-071）：[`paragraphs_indexed`] 的编号投影。
///
/// 与旧序列的差别（**只在新入口里用**）：
/// - 标题块文本 = `编号 + 全角空格 U+3000 + 原标题`；
/// - 聚合块里 `CrossRef` 子节点的文本换成行内标签（悬空时保留原文 id）；
/// - 题注节点（`FigureCaption`/`TableCaption`）作为正文块出现，文本 =
///   `图 X-Y　` / `表 X-Y　` + 题注原文（无宿主时只排原文）。
///
/// 这是测试的**公开可观测面**：块文本按文档顺序给出，下标即编号布局里文本块的
/// `BlockId.0`（题注块也算文本块，因此后续块 id 与旧入口不同——新入口的契约）。
pub fn numbered_paragraphs(tree: &Tree) -> Vec<(usize, BlockKind, String)> {
    let num = numbering(tree);
    let mut out = Vec::with_capacity(tree.nodes.len());
    for index in 0..tree.nodes.len() {
        if let Some((kind, text)) = node_block_numbered(tree, index, &num) {
            out.push((index, kind, text));
        } else if let Some(text) = caption_block_text(tree, index, &num) {
            out.push((index, BlockKind::Paragraph, text));
        }
    }
    out
}
/// 语义树 → `(节点下标, 块类型, 文本, 生效样式)`：props 通道的**唯一**入口（D-11）。
///
/// 与 [`paragraphs_indexed`] 共用同一份过滤规则（[`is_layout_candidate`] + 子节点文本聚合），
/// 只多做一件事：把 `tree.nodes[i].props` 按 `PageSetup` 解析成 [`BlockStyle`]。
///
/// **这是 v4 的字号/行距/段距真正进入排版的地方**：
/// - `props.font_size` → `BlockStyle::size` → 断行度量 + `GlyphBox::size` + 行距；
/// - `props.line_height` → `BlockStyle::line_height_permille` → 行距 → 基线网格；
/// - `props.heading_level` → `BlockKind::HeadingN`；
/// - `props.space_before` / `space_after` → pass 2 的游标（段前段后距）。
///
/// `props.indent_first` **不在**这里生效（只存不排，理由见 [`crate::doc::NodeProps::indent_first`]）。
///
/// **T-072 编号默认启用**：这里产出的是**落版块文本**（标题带 `编号 + 全角空格`、
/// 题注块作为 9pt 正文块出现），与 [`flows_styled_once`] 的文本块序列逐项相同。
/// 编辑层缓存（`edit::layout_cache`）用它做"块下标 → 块文本"的映射：编号默认后
/// 缓存与全量才能继续逐字段相等（`tests/incremental_relayout.rs`）。题注块也在这里
/// 出现（块下标 == 落版文本块 id），否则含题注文档的缓存块 id 会整体错位。
pub(crate) fn paragraphs_styled(
    tree: &Tree,
    setup: &PageSetup,
) -> Vec<(usize, BlockStyle, String)> {
    let num = numbering(tree);
    let mut out = Vec::with_capacity(tree.nodes.len());
    for i in 0..tree.nodes.len() {
        if let Some((kind, text)) = node_block_numbered(tree, i, &num) {
            let props = tree.nodes.get(i).map(|n| n.props).unwrap_or_default();
            out.push((i, style_for(&props, kind, setup), text));
        } else if let Some(text) = caption_block_text(tree, i, &num) {
            out.push((i, caption_style(), text));
        }
    }
    out
}
