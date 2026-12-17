// SPDX-License-Identifier: Apache-2.0
//! 布局公开入口 + 行距/块布局 helpers。
//!
//! R-53 第三步从 `layout/mod.rs` **纯移动**（零行为变化）：树入口与选项入口
//! （`layout*`）、统一选项 [`LayoutOptions`]、纯块入口 `layout_blocks*`、行距
//! （[`line_pitch`] / [`first_baseline`]）与章起始页判据。所有入口路径由 mod.rs
//! 的 `pub use` / `pub(crate) use` 保持为 `crate::layout::...`。
//!
//! 唯一非移动改动（拆分必需、非行为变化）：原来直接调私有两 pass 驱动
//! `flows_styled_with_numbering` 的三处改为调 `flows_styled_with_resources`
//! （同一实现、同一 `numbering` 调用、返回的诊断逐字段相同）。

use std::collections::{BTreeMap, HashSet};

use skrifa::FontRef;

use crate::doc::resources::{DecodedImage, VectorMap};
use crate::doc::Tree;
use crate::geom::Length;

use super::build;
use super::stack;
use super::{
    attach_furniture_with_toc_ids, empty_result, flows_styled_with_resources, layout_flows,
    number_heading_blocks, style_from_kind, BlockId, BlockKind, BlockStyle, FurnitureOpts,
    LayoutDiagnostic, LayoutResult, PageSetup,
};

/// 执行布局。
///
/// **props 通道的消费点**：走 [`flows_styled`]，每个块带自己的字号/行距/段距；
/// 块没有属性时解析结果与 `PageSetup` 逐位相同（见 [`BlockStyle`]）。
///
/// **表格（T-015）**：`Table` 节点不再被丢弃，而是转成 [`build::Flow::Table`]
/// （行块策略：一行表 = 一个可跨页切片的行）。单元格文本进入 `Block.lines[].glyphs`，
/// 所以 PDF/SVG/HTML 三个渲染器**一行都不用改**就能画出表格、文本层也自动含单元格文本。
///
/// **目录与页码（T-019）**：`TOC` 节点 → 一条目一行的目录块（标题 + 页码标签，
/// 行块策略，渲染器零改动）；`PageNumber` 节点 → 一行"当前页阿拉伯标签"。
/// 两者都要求"页码依赖分页、分页又可能依赖目录高度"的两 pass 不动点，迭代在
/// [`flows_styled_with_numbering`] 里完成（上限 [`TOC_MAX_ROUNDS`]；诊断见
/// [`layout_with_toc_report`]）。
///
/// **无编号对象文档零行为变化**：没有 `Heading`/题注/`CrossRef` 的文档，编号投影与
/// [`paragraphs_indexed`] 逐项相同，流序列因此与改前一致；三形态 sha256 的兜底见
/// `tests/two_pass_identity.rs` 与 `bash scripts/sample.sh`。**含标题的样张字节会变**
/// （标题多出编号字形），这是 T-072 的**有意基线变更**（见提交信息与报告）。
///
/// **编号默认启用（T-072 / D-21）**：本函数等价于 [`layout_with_diagnostics`] 丢弃
/// 诊断后的结果，也等价于 [`layout_numbered`]。标题带 `1` / `1.2` / `1.2.3` 编号
/// （编号 + 全角空格 U+3000 + 标题），图/表题注按章编号，`CrossRef` 默认解析成行内标签。
/// 编号是**派生量**，不回写 `Tree`（规格 `docs/dev/numbering-crossref-spec.md` §1）。
///
/// **R-39 起是统一入口 [`layout_with_options`] 的薄包装**（无资源表 + 无页眉页脚 =
/// [`LayoutOptions::default`]），结果与改前逐字段相同（`tests/layout_options.rs` 钉着）。
pub fn layout(tree: &Tree, font: &FontRef<'_>, setup: &PageSetup) -> LayoutResult {
    match layout_with_options_inner(tree, font, setup, &LayoutOptions::default()) {
        Ok((result, _diagnostics)) => result,
        Err(_) => empty_result(setup),
    }
}
/// 应用**派生自动编号**的布局入口（T-071 / TD-18 收口）。
///
/// 与 [`layout`] 是**同一条** pass 1/2 链，只在建流时多叠三样派生文本
/// （规格 `docs/dev/numbering-crossref-spec.md`）：
/// 1. 标题块 = `编号 + 全角空格 U+3000 + 原标题`（`1` / `1.2` / `1.2.3`，同字号、同行首）；
/// 2. 图/表题注块 = `图 <章>-<序>　` / `表 <章>-<序>　` + 题注原文（题注 9 pt）；
/// 3. `CrossRef` 节点解析成的行内标签（目标不存在时**保留原文**并产诊断，
///    诊断走 [`layout_with_diagnostics`]）。
///
/// **编号不回写 `Tree`**：`tree.to_canonical()` 在调用前后逐字节相同。
/// **T-072 起这是默认行为**：[`layout`] 与 [`layout_with_toc_report`] 也走编号路径，
/// 本入口与它们同源同结果，保留是为了调用方语义清晰（以及历史测试名）；
/// 要悬空/重复引用诊断用 [`layout_with_diagnostics`]。
pub fn layout_numbered(tree: &Tree, font: &FontRef<'_>, setup: &PageSetup) -> LayoutResult {
    layout_with_diagnostics(tree, font, setup).0
}

/// [`layout_numbered`] 的诊断版：额外返回悬空/重复引用诊断（文档顺序）。
///
/// [`LayoutResult`] 的契约不加字段（`PageSetup` 同理），诊断因此走这个独立入口
/// ——与 T-019 的 [`layout_with_toc_report`] 同一处置方式。
///
/// 无 `CrossRef` 的文档返回空诊断（不是错误）；无效 `PageSetup` 与 [`layout`]
/// 同处置：返回空结果 + 空诊断（不 panic）。
pub fn layout_with_diagnostics(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> (LayoutResult, Vec<LayoutDiagnostic>) {
    if setup.validate().is_err() {
        return (empty_result(setup), Vec::new());
    }
    // R-53 拆分：两 pass 驱动在 flows.rs；本入口调同实现的 `flows_styled_with_resources`
    //（内部先算 `numbering(tree)`，返回的建流诊断与驱动逐字段相同）。
    let (flows, styles, notes, diagnostics) = flows_styled_with_resources(tree, setup, font, None);
    match layout_flows(&flows, &styles, &notes, font, setup) {
        Ok(res) => (res, diagnostics),
        Err(_) => (empty_result(setup), diagnostics),
    }
}
/// 带**图像资源表**的排版入口（T-017）：`Figure` 节点的 `node.text` = 资源名。
///
/// 与 [`layout`] 是**同一条** pass 1/2 链（含编号、两 pass 不动点），差别只在
/// "`Figure` 节点进不进排版"：
///
/// - 资源表里**有**该名字 → 按 96 dpi 定宽（`px_w × 25400/96` 毫点；超版心等比缩到
///   版心宽）产 [`PageItem::Image`]（页内绝对 rect、水平居中），题注排在图下方
///   ——9 pt、间距 `0.5 × 正文字号`、**图 + 题注同一页**；整组放不下时整体下移；
/// - **缺**该名字 → 记 [`LayoutDiagnostic::FigureMissingResource`]（不 panic、不静默）；
///   题注按普通文本块照排；
/// - 图高 > 70% 版心 → 记 [`LayoutDiagnostic::FigureTooLarge`]（`MT-2003`）并拒放图。
///
/// 默认入口 [`layout`] 传空资源表（签名不变、无图文档零行为变化）；资源字节的
/// 容器侧通道是 [`crate::container::read_entry`]（`resources/**` 条目），
/// CLI/desktop 的"读容器 → 建资源表 → 调本入口"接线留后续。
///
/// **R-39 起是统一入口 [`layout_with_options`] 的薄包装**（只给 `resources`），
/// 结果与改前逐字段相同。
///
/// # Errors
///
/// - `PageSetup` 非法 → 与 `validate()` 同码（`MT-2002`/`MT-5001`）；
/// - 图 + 题注整组**高于一整页**（图本身已受 70% 上限约束，通常只可能由超长题注造成）
///   → `MT-2003`（`Code::LayoutBlockOverflow`）：宁可拒绝也不静默把内容排出版心。
pub fn layout_with_resources(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
    resources: &BTreeMap<String, DecodedImage>,
) -> crate::error::Result<(LayoutResult, Vec<LayoutDiagnostic>)> {
    layout_with_options_inner(
        tree,
        font,
        setup,
        &LayoutOptions {
            resources: Some(resources),
            furniture: None,
        },
    )
    .map_err(|(error, _diagnostics)| error)
}

/// 带**页眉页脚**的排版入口（TD-16 / T-077；规格 `docs/dev/header-footer-spec.md`）。
///
/// 与 [`layout_with_diagnostics`] 是**同一条** pass 1/2 链，差别只在分页完成后给每页
/// `Page.items` 追加 [`PageItem::Furniture`]：
///
/// - **页眉**：9 pt、水平居中，基线距版心顶 `−(页边距 × 0.6)`（round 到 1/1000pt）；
///   奇数页（1-based）= **当前章名** = 该页之前（含该页）最近的 `Heading1` 块文本去掉
///   自动编号前缀（去掉开头 `数字[.数字]*` + 全角空格 U+3000）；偶数页 =
///   [`FurnitureOpts::doc_title`]（无标题不印）；
/// - **页脚**：9 pt、只印页码数字；**外侧**（奇数页右缘贴版心右缘、偶数页左缘贴版心
///   左缘），基线距版心底 `+(页边距 × 0.6)`；
/// - **目录页**（该页含 TOC 生成块）：页眉照印、页脚页码不印（规格 §1）。
///
/// **不占版心高**：页眉页脚在页边距区、不进 `Page.blocks`，不参与分页/孤寡行/浮动体，
/// 所以同一文档开/关页眉页脚时页数、每页 `blocks`、Rule/Image 几何逐字段相同
/// （`tests/headers_footers.rs::test_furniture_does_not_change_pagination` 钉着）。
///
/// 默认入口 [`layout`] **不产** Furniture；本入口在 `opts.enabled == false` 时同样不产。
///
/// **R-39 起是统一入口 [`layout_with_options`] 的薄包装**（只给 `furniture`），
/// 结果（含错误路径的空结果 + 诊断）与改前逐字段相同。
pub fn layout_with_furniture(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
    opts: &FurnitureOpts<'_>,
) -> (LayoutResult, Vec<LayoutDiagnostic>) {
    match layout_with_options_inner(
        tree,
        font,
        setup,
        &LayoutOptions {
            resources: None,
            furniture: Some(*opts),
        },
    ) {
        Ok(ok) => ok,
        Err((_error, diagnostics)) => (empty_result(setup), diagnostics),
    }
}
/// 统一排版入口的选项（R-39）：图资源表与页眉页脚**可同时生效**。
///
/// 组合语义（[`layout_with_options`]）：
///
/// - `resources = None`：`Figure` 节点**不进排版**（与默认入口 [`layout`] 的图路径相同）；
/// - `resources = Some(表)`：走 [`layout_with_resources`] 的图路径（96 dpi 定宽 /
///   超版心等比缩 / 缺图与超高诊断照旧）；
/// - `furniture = None`：不产 [`PageItem::Furniture`]；
/// - `furniture = Some(opts)` 且 `opts.enabled`：分页完成后按页追加页眉页脚
///   （[`layout_with_furniture`] 的路径）；`enabled == false` 与 `None` 等价。
///
/// 两者都开时顺序固定为**先排图、后附页眉页脚**：页眉页脚在页边距区、不占版心高，
/// 所以图/题注/正文的分页与几何与只开资源时逐字段相同；同一页的 `Page.items` 里
/// [`PageItem::Image`] 与 [`PageItem::Furniture`] 共存、互不覆盖。
///
/// 默认值 = 无资源 + 无页眉页脚 = 旧 [`layout`] 的输入（[`LayoutOptions::default`]）。
#[derive(Debug, Default, Clone, Copy)]
pub struct LayoutOptions<'a> {
    /// 图资源表：`Figure` 节点的 `text` = 资源名（[`layout_with_resources`] 的输入）。
    pub resources: Option<&'a BTreeMap<String, DecodedImage>>,
    /// 页眉页脚参数（[`FurnitureOpts`]）；`None` 或 `enabled == false` = 不产 Furniture。
    pub furniture: Option<FurnitureOpts<'a>>,
}

/// **统一排版入口**（R-39）：图资源表 + 页眉页脚一次排版同时生效。
///
/// 组合语义/优先级见 [`LayoutOptions`]。与既有三个入口的等价关系（**逐字段**，
/// 由 `tests/layout_options.rs` 钉着）：
///
/// - [`LayoutOptions::default`] == 旧 [`layout`]；
/// - 只给 `resources` == [`layout_with_resources`]；
/// - 只给 `furniture` == [`layout_with_furniture`]；
/// - 两者都开 = 先建流排图（编号 / 两 pass 不动点同 [`layout_with_resources`]），
///   再 pass 2 分页，最后 [`attach_furniture`] 给每页追加页眉页脚。
///
/// **诊断合并**：返回的诊断 = 建流期诊断（编号/引用 + 图资源，顺序与
/// [`layout_with_resources`] 相同）；页眉页脚只消费已分页结果，不产诊断。
///
/// # Errors
///
/// 与 [`layout_with_resources`] 同处置：`PageSetup` 非法 → `validate()` 同码
/// （`MT-2002`/`MT-5001`）；图 + 题注整组高于一整页 → `MT-2003`。
pub fn layout_with_options(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
    options: &LayoutOptions<'_>,
) -> crate::error::Result<(LayoutResult, Vec<LayoutDiagnostic>)> {
    layout_with_options_inner(tree, font, setup, options).map_err(|(error, _diagnostics)| error)
}

/// Layout raster and vector figures through the same atomic figure/caption flow.
/// Vector resources use their natural milli-pt viewport, constrained to content width.
pub fn layout_with_vectors(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
    options: &LayoutOptions<'_>,
    vectors: &VectorMap,
) -> crate::error::Result<(LayoutResult, Vec<LayoutDiagnostic>)> {
    layout_with_options_and_vectors(tree, font, setup, options, Some(vectors))
        .map_err(|(error, _)| error)
}
/// [`layout_with_options`] 的实体：错误时把**本次建流已产出的诊断**一起交回。
///
/// 为什么不用 `Result<_, MatiaError>` 直接实现：既有 [`layout_with_furniture`] 的
/// 错误路径返回（空结果, 诊断），诊断不能在薄包装里丢；错误 + 诊断的内部通道
/// 让三个既有入口的行为逐字段保持不变。
fn layout_with_options_inner(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
    options: &LayoutOptions<'_>,
) -> Result<(LayoutResult, Vec<LayoutDiagnostic>), (crate::error::MatiaError, Vec<LayoutDiagnostic>)>
{
    layout_with_options_and_vectors(tree, font, setup, options, None)
}

fn layout_with_options_and_vectors(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
    options: &LayoutOptions<'_>,
    vectors: Option<&VectorMap>,
) -> Result<(LayoutResult, Vec<LayoutDiagnostic>), (crate::error::MatiaError, Vec<LayoutDiagnostic>)>
{
    setup.validate().map_err(|error| (error, Vec::new()))?;
    // ① 建流：图资源在 build 阶段进 `Flow::Figure`（不改页眉页脚路径）。
    // R-53 拆分：两 pass 驱动在 flows.rs；这里调同实现的 `flows_styled_with_resources`
    //（内部先算 `numbering(tree)`，返回的建流诊断与驱动逐字段相同）。
    let (flows, styles, notes, diagnostics) =
        super::flows::flows_styled_with_vectors(tree, setup, font, options.resources, vectors);
    // ② pass 2 分页；失败时把诊断带回（既有 furniture 入口的错误路径契约）。
    let mut result = match layout_flows(&flows, &styles, &notes, font, setup) {
        Ok(result) => result,
        Err(error) => return Err((error, diagnostics)),
    };
    // ③ 分页**之后**才附页眉页脚（不占版心高、不参与分页；规格 §2 第一条硬约束）。
    if let Some(furniture) = &options.furniture {
        if furniture.enabled {
            attach_furniture(&mut result, &flows, font, setup, furniture);
        }
    }
    Ok((result, diagnostics))
}
/// 给每页追加页眉/页脚（TD-16 / T-077 的唯一实现点）。
///
/// 输入是**已经分页完成**的 `LayoutResult`：页眉页脚不占版心高，所以它们必须在
/// pass 2 之后生成——早于分页就必然改变游标/分页（规格 §2 的第一条硬约束）。
///
/// 目录页判定用 pass 1 的流：`Flow::Toc` 的 id 就是 TOC 生成块的 `BlockId`
/// （`flows_styled_once` 的 BlockId 契约），页里含该 id 的块即目录页。
/// 用流而不是新增 `GeneratedBlocks` 字段：本函数已经在调用链上拿到了流。
fn attach_furniture(
    res: &mut LayoutResult,
    flows: &[build::Flow],
    font: &FontRef<'_>,
    setup: &PageSetup,
    opts: &FurnitureOpts<'_>,
) {
    let toc_ids: HashSet<BlockId> = flows
        .iter()
        .filter_map(|flow| match flow {
            build::Flow::Toc(toc) => Some(toc.id),
            _ => None,
        })
        .collect();
    attach_furniture_with_toc_ids(res, &toc_ids, font, setup, opts);
}

/// [`layout`] 的可失败实现：非法 `PageSetup` 退回空结果（与旧路径同处置）。
///
/// `pub(crate)` 给门面 [`crate::facade::LayoutEngine::layout_tree`] 用（T-019）：
/// 含 `TOC`/`PageNumber` 的文档必须走与 [`layout`] 同一条流路径（生成块 + 两 pass
/// 不动点），否则门面会静默丢掉目录/页码。
pub(crate) fn layout_tree_flows_at(
    tree: &Tree,
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> crate::error::Result<LayoutResult> {
    if let Err(e) = setup.validate() {
        debug_assert!(false, "PageSetup 非法：{e}");
        return Ok(empty_result(setup));
    }
    // T-072：门面与 [`layout`] 必须逐字段相等（`tests/toc.rs` 钉着），编号同样默认启用。
    // R-53 拆分：两 pass 驱动在 flows.rs；这里调同实现的 `flows_styled_with_resources`
    //（编号默认启用由它内部的 `numbering(tree)` 保证）。
    let (flows, styles, notes, _diagnostics) = flows_styled_with_resources(tree, setup, font, None);
    layout_flows(&flows, &styles, &notes, font, setup)
}

/// 直接对"段落序列"布局（typeset 命令走这条）。
///
/// 保持 infallible 签名：失败时退回**空结果**（与 [`PageSetup::validate`] 失败路径同一处置）。
/// 需要拿到错误码的调用方走门面 [`crate::facade::LayoutEngine::layout_flow`]（TD-23）。
///
/// 这条入口**没有 props 通道**（公开 API 只认 `(BlockKind, String)`）：每个块按类型取
/// `PageSetup` 的字号，段距 0 —— 与 v3 行为逐字节相同。
///
/// **编号默认启用（T-072 / D-21）**：`BlockKind::Heading1/2/3` 的块文本 = 标题编号
/// （`1` / `1.2` / `1.2.3`）+ 全角空格 U+3000 + 原文本（编号规则与树入口
/// [`numbering`] 的标题分支同源）。`layout_flow`（门面）/ CLI `typeset` / 演示版
/// [`layout_slides`] 都经过本入口，所以**样张 PDF/SVG/HTML 的字节会变**（每个标题
/// 多若干编号字形）——这是 T-072 的有意基线变更。纯文本入口没有 `Figure`/`Table`/
/// `CrossRef` 语义，图/表编号与引用解析只在语义树入口 [`layout`] 生效。
pub fn layout_blocks(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> LayoutResult {
    match layout_blocks_at(blocks, font, setup, 0) {
        Ok(res) => res,
        Err(_) => empty_result(setup),
    }
}
/// 行距（pitch）：`max(line_height_permille × size, ascent + descent)`（STD-T16）。
///
/// 只按行距千分比算会让墨迹互相咬合：思源宋体在 24pt/1.4 倍行距下行距 33.6pt，
/// 而 `hhea` 墨迹高 34.488pt（1151+286 millem）。取较大者，行永远不会比字矮。
pub fn line_pitch(setup: &PageSetup, size: Length, ascent: Length, descent: Length) -> Length {
    line_pitch_at(size, setup.line_height_permille, ascent, descent)
}

/// [`line_pitch`] 的显式千分比版本（v4：块级 `props.line_height` 从这条进来）。
///
/// 与公开的 `line_pitch` 是**同一个公式**，公开那条只是用 `setup.line_height_permille` 调它——
/// 所以 props 全默认时两条路径逐位相同（`tests/props_channel.rs` 钉着）。
pub(crate) fn line_pitch_at(
    size: Length,
    permille: i32,
    ascent: Length,
    descent: Length,
) -> Length {
    let named = Length::from_em_per_mille(size, permille);
    let ink = ascent + descent;
    if named > ink {
        named
    } else {
        ink
    }
}

/// 首基线：`top + ascent + (pitch − ascent − descent)/2`（行距在基线上下各半份，STD-T17）。
///
/// 基线不再贴在行框底部，行距的一半留在字形上方——否则大字号标题会顶到页边。
pub fn first_baseline(top: Length, pitch: Length, ascent: Length, descent: Length) -> Length {
    let lead = pitch - ascent - descent;
    let lead = if lead.milli() > 0 { lead } else { Length::ZERO };
    top + ascent + Length::from_milli(lead.milli() / 2)
}

/// 带 id 偏移的排版（供 `layout_slides` 逐块调用时保持全局 id 连续）。
///
/// 两 pass 的串联点（开发文档 §23）——**除此之外本函数不再做任何排版决策**：
/// 1. [`build::build_blocks`]：文本 → 盒子（断行 + 行内定位，唯一碰字体）；
/// 2. [`stack::stack_blocks`]：盒子 → 页（分页 + 孤寡行 + 基线网格，不碰字体）。
///
/// 无 props 通道：样式按 [`BlockKind`] 从 `PageSetup` 取（v3 行为）。
pub(crate) fn layout_blocks_at(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
    id_offset: u32,
) -> crate::error::Result<LayoutResult> {
    let numbered = number_heading_blocks(blocks);
    let styles: Vec<BlockStyle> = numbered
        .iter()
        .map(|(kind, _)| style_from_kind(*kind, setup))
        .collect();
    layout_blocks_styled_at(&numbered, &styles, font, setup, id_offset)
}
/// [`layout_blocks_at`] 的带样式版本（props 通道的落点）。
///
/// `styles` 与 `blocks` **必须等长且同序**：长度不一致时按"缺的块用类型默认样式"补齐，
/// 多出来的忽略（防御性，不是正常路径——两个调用点都由同一个序列生成）。
pub(crate) fn layout_blocks_styled_at(
    blocks: &[(BlockKind, String)],
    styles: &[BlockStyle],
    font: &FontRef<'_>,
    setup: &PageSetup,
    id_offset: u32,
) -> crate::error::Result<LayoutResult> {
    if let Err(e) = setup.validate() {
        // 参数非法：返回空结果（调用方应先用 validate() 拦截）
        debug_assert!(false, "PageSetup 非法：{e}");
        return Ok(empty_result(setup));
    }

    let built = build::build_blocks(blocks, styles, font, setup, id_offset);
    // 两 pass 的串联点：pass 1 产出**和类型**盒子（今天全是 `BuiltItem::Lines`），
    // pass 2 的新入口 `stack_items` 消费它。旧签名 `stack_blocks` 保留为薄包装
    // （`layout_blocks_at` 的测试与调用方不受影响）。
    let (pages, glyph_count) = stack::stack_items(
        built.items,
        built.block_refs,
        setup,
        built.grid,
        &built.notes,
    )?;

    Ok(LayoutResult {
        setup: *setup,
        pages,
        glyph_count,
    })
}

/// 某页是不是**章起始页**（D-12 的唯一判据实现）。
///
/// 定义（`docs/verify/page.verify.md` 页眉条目的口径）：该页的**第一个块**是
/// `BlockKind::Heading1`（= `Heading(props.heading_level = 1)`）的**首片段**
/// （`fragment == 0`）。三条推论，逐条都有测试（`tests/props_channel.rs`）：
///
/// - 章首页 1 页 → 该页为真；
/// - 同一章的第 2 页 → 首个块不是 Heading1 → 假（防"整章都不印页眉"）；
/// - 章中某页恰好以 `Heading2` 开头 → 假（只有一级标题开新章）。
///
/// **页眉本身还没实现**（`grep -rn header crates/matia-core/src/render` 只命中 zlib/CFF 的
/// 头字段；`layout/` 里没有页眉逻辑）。D-12 的裁决是"章起始页不印页眉"，
/// 今天它只落成两处：本条判据 + 规格条目。实现页眉时**必须**调用本函数跳过章首页，
/// 不许在渲染器里另写一遍"这一页开头是不是标题"。
///
/// `page_index` 越界 → `false`（不是"越界为真"：假值更安全，页眉会照印）。
pub fn is_chapter_start_page(res: &LayoutResult, page_index: usize) -> bool {
    let Some(page) = res.pages.get(page_index) else {
        return false;
    };
    let Some(first) = page.blocks.first() else {
        return false; // 空页不是章首页（空白页也不印页眉，那是另一条规则）
    };
    first.kind == BlockKind::Heading1 && first.fragment == 0
}
