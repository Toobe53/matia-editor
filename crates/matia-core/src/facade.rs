// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 门面层（开发文档 §32 R1/R2）：模块对外**只见 trait 与值类型**。
//!
//! # 为什么需要这一层
//!
//! §32 R1 要求「自由函数降为 `pub(crate)`，除 §26 表里列出的」。
//! 收窄前的 core 有 71 个 `pub fn`，其中一批既不在 §26 契约表里、也没有任何
//! crate 外调用者——它们只是**恰好**被 `pub` 了。把它们直接删掉是破坏性变更，
//! 所以先把「稳定对外面」定义为两个 trait，再逐 minor 把自由函数搬进来：
//!
//! | 门面 | 收拢的自由函数 | 里程碑 |
//! |---|---|---|
//! | [`LayoutEngine`] | `layout::layout_blocks` / `layout_slides` / `page_point`、`PageSetup::validate` | M1 后半 |
//! | [`LayoutEngine`] | `layout::paragraphs`（R-02：`paragraphs` / `paragraphs_indexed` / `layout_tree`） | R-02 |
//! | [`DocumentCodec`] | `doc::Tree::{to,from}_canonical`、`doc::is_readable` | M1 后半 |
//!
//! # 三条硬规则（改动本文件前先读）
//!
//! 1. **方法只增不改**（§32 R2）：已有签名不得修改，新增方法必须带默认实现，
//!    否则所有外部实现者当场编译失败。
//! 2. **`Send + Sync` 是超 trait**：门面对象要能跨线程传给壳层（FFI/egui 两侧），
//!    不允许用 `Rc`/`RefCell`/`Cell` 之类的内部可变性藏在实现里。
//! 3. **默认实现必须是真实语义**，不是「空实现占位」：拿不到能力的路径要么
//!    `Result::Err`（错误码见 §28），要么用 `supports_*` 这类探测方法**先说出来**——
//!    这就是「能力声明必须诚实」那条不变量在 API 层的落地。
//!
//! # 尚未搬进来的东西
//!
//! `render::registry::Exporter` 已经是门面（§22 完成），无需在此重复。
//! 增量重排（§31 `LayoutCache::relayout`）**必须等 M4 两 pass 之后**再进
//! [`LayoutEngine`]——现在 layout 只有单 pass，接上去只能做出「伪增量」。
//! 迁移步骤见 `docs/dev/api-narrowing-plan.md`。

use crate::doc::Tree;
use crate::error::Result;
use crate::geom::Length;
use crate::layout::{BlockKind, LayoutResult, PageSetup};
use skrifa::FontRef;

/// 排版引擎门面（§32 R2：方法只增不改，新增必须给默认实现）。
///
/// 所有方法都有默认实现，因此 `impl LayoutEngine for X {}` 是一个**合法**的空实现；
/// 这也意味着新增方法不会破坏任何已发布的外部实现者。
///
/// # 示例
///
/// ```
/// use matia_core::facade::LayoutEngine;
///
/// struct Demo;
/// impl LayoutEngine for Demo {}
///
/// let e = Demo;
/// assert_eq!(e.engine_version(), matia_core::ENGINE_VERSION);
/// assert!(!e.supports_incremental_relayout());
/// ```
pub trait LayoutEngine: Send + Sync {
    /// 引擎版本（与 `Cargo.toml` 一致，供 `.mta` 的 `engine_version` 使用）。
    ///
    /// 默认值就是 [`crate::ENGINE_VERSION`]；实现者不应覆盖成别的字符串，
    /// 除非它确实是一个独立引擎实现（例如 M4 之后的增量引擎）。
    fn engine_version(&self) -> &'static str {
        crate::ENGINE_VERSION
    }

    /// 是否支持增量重排（§31）。
    ///
    /// 默认 `false`。这是**能力诚实**：当前的排版是单 pass，改一个字就要全量重排。
    /// 等 M4 拆成「断行 pass + 分页 pass」之后，这里才会变成 `true`，
    /// 并新增 `relayout()`（带默认实现，返回全量结果）。
    fn supports_incremental_relayout(&self) -> bool {
        false
    }

    /// 校验页面设置：参数非法时返回 MT-2002/5001，而不是产出空白页。
    ///
    /// 默认实现直接把 [`PageSetup::validate`] 转出去——**每个**实现者都应该在
    /// 排版前调用它，否则 `margin*2 >= width` 这类输入会静默产出空白页。
    fn validate_setup(&self, setup: &PageSetup) -> Result<()> {
        setup.validate()
    }

    /// 连续版式（A4 书版）：按块顺序填页，块跨页时拆成多个 fragment。
    ///
    /// 与 [`Self::layout_deck`] 的字形序列**必须完全相同**（双版式契约，
    /// `docs/dev/dual-layout.md`），只有位置可以不同。
    fn layout_flow(
        &self,
        blocks: &[(BlockKind, String)],
        font: &FontRef<'_>,
        setup: &PageSetup,
    ) -> Result<LayoutResult> {
        self.validate_setup(setup)?;
        crate::layout::layout_blocks_at(blocks, font, setup, 0)
    }

    /// 演示版式（16:9 等）：**一块一屏**；块高于版心时按行拆到连续多屏。
    ///
    /// 返回的每个 `Block.id` 与 [`Self::layout_flow`] 同源，动效按 id 寻址。
    fn layout_deck(
        &self,
        blocks: &[(BlockKind, String)],
        font: &FontRef<'_>,
        setup: &PageSetup,
    ) -> Result<LayoutResult> {
        self.validate_setup(setup)?;
        Ok(crate::layout::layout_slides(blocks, font, setup))
    }

    /// 版心坐标 → 页面坐标（`docs/dev/coordinate-contract.md`）。
    ///
    /// **渲染器只允许通过这里取坐标**，禁止自己写 `h - y`（G2b R6）。
    /// 默认实现转 [`crate::layout::page_point`]。
    fn page_point(&self, res: &LayoutResult, x: Length, baseline: Length) -> (f64, f64) {
        crate::layout::page_point(res, x, baseline)
    }

    /// 语义树直接排版（引擎请求 **R-02**）。
    ///
    /// 等价于 `self.layout_flow(&self.paragraphs(tree), font, setup)`，且**与它逐字段相同**：
    /// 两条路径都走 [`crate::layout::layout_blocks_at`]，过滤规则都来自同一个
    /// `layout::paragraphs_indexed`。`crates/matia-core/tests/layout_tree_facade.rs`
    /// 用机器断言钉住了这个等式（`layout_tree == layout_blocks(paragraphs)`）。
    ///
    /// 与 `layout_flow` 的区别只有输入形态：这里收**语义树**，省掉调用方自己抽段落
    /// ——桌面壳今天调的是 `raster::Renderer::layout`（存在但没门面背书），
    /// R-02 之后应当换成这个方法。
    ///
    /// 错误路径与 [`Self::layout_flow`] 一致：`PageSetup` 非法时先报 `MT-2002`/`MT-5001`，
    /// 不会静默产出空白页。
    fn layout_tree(
        &self,
        tree: &Tree,
        font: &FontRef<'_>,
        setup: &PageSetup,
    ) -> Result<LayoutResult> {
        self.validate_setup(setup)?;
        // T-019：`TOC`/`PageNumber` 是**生成块**（不进 `paragraphs_indexed`），
        // `layout_blocks_at(paragraphs)` 会把它们静默丢掉——于是 `layout_tree` 与
        // `layout::layout` 对含 TOC 的文档给出两份不同结果。这两个节点存在时改走
        // `layout::layout` 的同一条流路径（含两 pass 不动点）；否则保持原路径，
        // 所以**非 TOC 文档逐字段不变**（`tests/layout_tree_facade.rs` 钉着）。
        if tree
            .nodes
            .iter()
            .any(|n| n.kind == "TOC" || n.kind == "PageNumber")
        {
            return crate::layout::layout_tree_flows_at(tree, font, setup);
        }
        crate::layout::layout_blocks_at(&self.paragraphs(tree), font, setup, 0)
    }

    /// 「哪些节点真的进了排版、各自是第几块」—— 排版侧过滤规则的**公开投影**（R-02）。
    ///
    /// 返回顺序 = 块下标顺序（`res.pages[].blocks[].id.0` 的 0,1,2…）。
    /// 与 `layout_tree` / `layout_flow` 用的是**同一套过滤**：不复制规则，只复用
    /// `layout::paragraphs`。
    ///
    /// ```
    /// use matia_core::doc::{Node, Tree};
    /// use matia_core::facade::LayoutEngine;
    ///
    /// struct Demo;
    /// impl LayoutEngine for Demo {}
    ///
    /// let tree = Tree {
    ///     nodes: vec![
    ///         Node { id: "t-0001".into(), kind: "Table".into(), parent: None, unknown: false, text: "表格".into(), props: Default::default() },
    ///         Node { id: "h-0002".into(), kind: "Heading".into(), parent: None, unknown: false, text: "第一章".into(), props: Default::default() },
    ///     ],
    ///     format_version: 3,
    /// };
    /// // `Table` 不在四类之内 → 不入排版；只剩标题一个块
    /// assert_eq!(Demo.paragraphs(&tree).len(), 1);
    /// ```
    fn paragraphs(&self, tree: &Tree) -> Vec<(BlockKind, String)> {
        crate::layout::paragraphs(tree)
    }

    /// 「节点下标 → (块类型, 文本)」：`paragraphs` 的**带节点下标**版本（R-02 的迁移入口）。
    ///
    /// 这是桌面壳 `engine.rs::node_block_index` 的替代品：壳需要的是
    /// 「第 k 个节点 → 第几个块」，返回的 `Vec` 的**位置下标就是块下标**
    /// （`BlockId.0`），元组第一项是 `tree.nodes` 的节点下标。
    ///
    /// ```text
    /// // 壳侧大纲（标题 → 页码）：
    /// for (block_idx, (node_idx, kind, _text)) in e.paragraphs_indexed(&tree).iter().enumerate() {
    ///     if *kind != BlockKind::Heading1 { continue; }
    ///     let node = &tree.nodes[*node_idx];
    ///     let page = res.pages.iter().position(|p| p.blocks.iter().any(|b| b.id.0 == block_idx as u32));
    ///     // node.text.trim() → page
    /// }
    /// ```
    ///
    /// 为什么不把节点下标塞进 `paragraphs` 的元组：`paragraphs` 的形状已经和
    /// `layout_flow`/`layout_blocks_at` 的入参对齐（`[(BlockKind, String)]`），
    /// 改动它会牵动排版侧签名；这里另给一个投影，规则仍然只有一份。
    fn paragraphs_indexed(&self, tree: &Tree) -> Vec<(usize, BlockKind, String)> {
        crate::layout::paragraphs_indexed(tree)
    }
}

/// 文档编解码门面（§32 R2）。
///
/// 负责 `.mta` 语义树的**规范化文本**形态：编码必须幂等（同一文档两次编码字节相同），
/// 解码必须严格（任何字段非法都报错，不得静默丢数据——开发规范 §3）。
///
/// # 示例
///
/// ```
/// use matia_core::facade::DocumentCodec;
///
/// struct Demo;
/// impl DocumentCodec for Demo {}
///
/// let codec = Demo;
/// assert_eq!(codec.format_version(), 4);
/// assert!(codec.is_readable(codec.format_version()));
/// assert!(!codec.is_readable(codec.format_version() + 9));
/// ```
pub trait DocumentCodec: Send + Sync {
    /// 当前引擎写出的最高格式版本（§30 版本矩阵：`.mta` 为 3）。
    fn format_version(&self) -> u16 {
        crate::doc::SUPPORTED_FORMAT
    }

    /// 引擎至少还能读的旧版本（§30：当前 − 2）。
    fn min_readable_version(&self) -> u16 {
        crate::doc::MIN_SUPPORTED_FORMAT
    }

    /// 某个版本号是否在可读范围内。
    ///
    /// 可读范围是 `[当前-2, 当前]` **闭区间**：比当前高必须拒绝（MT-1003），
    /// 比当前−2 还旧也必须拒绝，不要「尽力而为」地解析。
    fn is_readable(&self, version: u16) -> bool {
        crate::doc::is_readable(version)
    }

    /// 语义树 → 规范化文本（键序稳定，同一输入两次结果字节相同）。
    fn encode(&self, tree: &Tree) -> Result<String> {
        Ok(tree.to_canonical())
    }

    /// 规范化文本 → 语义树（v1/v2 自动迁移到 v3 的内存形态）。
    ///
    /// 错误码：MT-1002 格式错 / MT-1003 版本过高，见 §28。
    fn decode(&self, canonical: &str) -> Result<Tree> {
        Tree::from_canonical(canonical)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Demo;
    impl LayoutEngine for Demo {}
    impl DocumentCodec for Demo {}

    #[test]
    fn test_facade_traits_are_send_sync_and_object_safe() {
        // 门面必须能跨线程交给壳层，并且能装箱（FFI 侧按 dyn 持有）
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Demo>();
        let e: Box<dyn LayoutEngine> = Box::new(Demo);
        let c: Box<dyn DocumentCodec> = Box::new(Demo);
        assert_eq!(e.engine_version(), crate::ENGINE_VERSION);
        assert_eq!(c.format_version(), 4);
    }

    #[test]
    fn test_facade_default_impl_equals_free_function() {
        // 默认实现不得改变语义：门面结果必须与自由函数逐字段相等
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        let Ok(bytes) = std::fs::read(p) else {
            return; // 字体缺失时跳过（bootstrap.sh 会拉）
        };
        let font = match FontRef::new(&bytes) {
            Ok(f) => f,
            Err(_) => return,
        };
        let blocks = crate::layout::paragraphs_from_text("标题\n\n正文一段。");
        let setup = PageSetup::a4_default();
        let via_trait = Demo.layout_flow(&blocks, &font, &setup);
        let direct = crate::layout::layout_blocks(&blocks, &font, &setup);
        assert_eq!(
            via_trait.ok(),
            Some(direct),
            "门面默认实现必须与自由函数同源"
        );
    }

    #[test]
    fn test_facade_rejects_invalid_setup_before_layout() {
        // 能力诚实：非法 PageSetup 必须报错，不得静默返回空白页
        let mut setup = PageSetup::a4_default();
        setup.margin = setup.width; // margin*2 >= width
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        let Ok(bytes) = std::fs::read(p) else {
            return;
        };
        let font = match FontRef::new(&bytes) {
            Ok(f) => f,
            Err(_) => return,
        };
        let blocks: Vec<(BlockKind, String)> = vec![(BlockKind::Paragraph, "x".into())];
        assert!(
            Demo.layout_flow(&blocks, &font, &setup).is_err(),
            "margin*2 >= width 必须在排版前被拦住（MT-2002）"
        );
        let ok_setup = PageSetup::a4_default();
        let res = crate::layout::layout_blocks(&blocks, &font, &ok_setup);
        assert_eq!(
            Demo.page_point(&res, Length::ZERO, Length::ZERO),
            (ok_setup.margin.to_pt_f64(), ok_setup.margin.to_pt_f64()),
            "门面坐标必须与 page_point 契约一致"
        );
    }

    #[test]
    fn test_facade_codec_roundtrip_is_idempotent() {
        let tree = Tree {
            nodes: vec![crate::doc::Node {
                id: "doc-0001".into(),
                kind: "Document".into(),
                parent: None,
                unknown: false,
                text: "含\t制表\n换行".into(),
                props: crate::doc::NodeProps::default(),
            }],
            format_version: crate::doc::SUPPORTED_FORMAT,
        };
        let a = Demo.encode(&tree).expect("编码不得失败");
        let b = Demo.encode(&tree).expect("编码不得失败");
        assert_eq!(a, b, "编码必须幂等");
        assert_eq!(
            Demo.decode(&a).expect("解码不得失败"),
            tree,
            "编解码必须往返一致"
        );
        assert!(
            Demo.decode("format_version\t9\n").is_err(),
            "版本过高必须拒绝"
        );
    }
}
