// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 壳层对引擎的唯一调用面：**同进程直调 crate**（不走 C ABI）。
//!
//! `product-boundary.md` §2.1 已经定了这条：桌面壳是 Rust，走 FFI 只会多一层空壳。
//! 于是本模块是「引擎 → 壳」的全部接缝，GUI 代码（`app.rs`）只碰这里的类型：
//!
//! ```text
//! mtafile::open(path)          → MtaDoc{tree}          ← 容器 + 特性门 + 解码
//! ShellEngine::new(doc, font)  → 排版（一次）            ← Renderer::layout
//! ShellEngine::relayout()      → 排版（参数变了）        ← validator + layout
//! ShellEngine::rasterize(p,..) → RasterImage            ← Renderer::rasterize
//! ShellEngine::export_pdf()    → Vec<u8>                ← Registry::export(Pdf)
//! ```
//!
//! # 为什么 `layout`/`rasterize` 每次新建 `Renderer`
//!
//! `Renderer<'a>` 借用字体字节（零拷贝）。把它存在结构体里会自引用，壳层就得
//! 自造 unsafe 或 Arc 环。`Renderer::new` 的代价是 `FontRef::new`（解析表目录，
//! 微秒级），比自引用带来的维护面便宜得多 —— 这是刻意取舍，不是偷懒。
//!
//! # 门面（`docs/dev/engine-capability-spec.md` §6）
//!
//! 参数校验走 [`LayoutEngine::validate_setup`]，文档解码走 [`DocumentCodec::decode`]：
//! 两条契约在 `facade.rs` 里带默认实现，壳层 `impl` 空体即合法，
//! 但调用点是**真调用**——不是装饰。

use matia_core::budget::{self, BudgetVerdict};
use matia_core::doc::{Node, Tree};
use matia_core::facade::{DocumentCodec, LayoutEngine};
use matia_core::geom::Length;
use matia_core::layout::{LayoutResult, PageSetup};
use matia_core::raster::{RasterImage, Renderer};
use matia_core::render::registry::{Capabilities, ExportOpts, ExporterId, Registry};
use skrifa::FontRef;

use crate::mtafile::MtaDoc;

/// 门面默认实现（`facade.rs` 的两个 trait 都是「方法只增不改 + 默认实现」）。
///
/// 壳层不重写任何方法：要的是「与自由函数同源」的语义，不是第二套实现。
pub(crate) struct MatiaEngine;

impl LayoutEngine for MatiaEngine {}
impl DocumentCodec for MatiaEngine {}

/// 大纲的一条：标题文本 + 落在第几页（0 基）。
pub(crate) struct OutlineItem {
    /// 标题文本（与 `.mta` 里 `kind == "Heading"` 的节点文本一致）
    pub(crate) text: String,
    /// 该标题所在页下标（0 基）；块被排挤到页外时退化为 0
    pub(crate) page: usize,
}

/// 壳层的引擎句柄：持有文档、字体、当前页面设置与排版结果。
pub(crate) struct ShellEngine {
    doc: MtaDoc,
    font_bytes: Vec<u8>,
    font_path: String,
    font_name: String,
    /// 正在生效的页面设置（`res.setup` 的同一份）
    setup: PageSetup,
    /// R4 面板编辑中的草稿；点「重新排版」才生效
    draft: PageSetup,
    /// 当前排版结果
    res: LayoutResult,
    /// 上一次全量排版耗时（ms）
    layout_ms: u64,
}

impl ShellEngine {
    /// 打开后的第一次排版。
    pub(crate) fn new(doc: MtaDoc, font_bytes: Vec<u8>, font_path: String) -> Result<Self, String> {
        let setup = PageSetup::a4_default();
        let font_name = std::path::Path::new(&font_path)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| font_path.clone());
        let mut me = Self {
            doc,
            font_bytes,
            font_path,
            font_name,
            setup,
            draft: setup,
            res: LayoutResult {
                setup,
                pages: Vec::new(),
                glyph_count: 0,
            },
            layout_ms: 0,
        };
        me.relayout()?;
        Ok(me)
    }

    /// 换文档树（**编辑闭环的唯一树替换入口**，T-E6）。
    ///
    /// 编辑器是 `Tree` 的真值；壳在 `EditorOutcome.relayout == true` 时把它的树搬进来，
    /// 再调 [`ShellEngine::relayout`] 全量重排。为什么不暴露 `doc_mut()`：那会让壳能绕过
    /// `relayout` 改树，排版结果与树静默不一致（`res()` 是只读承诺）。
    ///
    /// **T-E7 落地后**：这里换成 `LayoutCache` 的增量入口（`set_tree` + `relayout_dirty`），
    /// 调用点仍是一行（规格 §6.1 T-E6 的"降级路径"）。
    pub(crate) fn set_tree(&mut self, tree: Tree) {
        self.doc.tree = tree;
    }

    /// 全量重排（`supports_incremental_relayout() == false`，改一个字也得全量）。
    ///
    /// 错误码来源：`validate_setup` → MT-2002/5001；`Renderer::layout` → MT-2002/3001。
    pub(crate) fn relayout(&mut self) -> Result<(), String> {
        // ① 参数校验（门面契约）：非法 setup 必须在排版前拦住，不产出空白页
        MatiaEngine
            .validate_setup(&self.draft)
            .map_err(|e| format!("{e}"))?;
        // ② 排版 + ③ 计时（预算判据用，绑在 PAGE_LAYOUT 上）
        let t0 = std::time::Instant::now();
        let res = {
            let renderer = self.renderer()?;
            renderer
                .layout(&self.doc.tree, &self.draft)
                .map_err(|e| format!("{e}"))?
        };
        let elapsed = t0.elapsed().as_millis() as u64;
        if res.pages.is_empty() {
            // `Renderer::layout` 对「有文字却 0 字形」已报 MT-2002；
            // 走到这里只剩「真空文档」——白纸是合法交付，但壳要说出来。
            self.setup = self.draft;
            self.res = res;
            self.layout_ms = elapsed;
            return Ok(());
        }
        self.setup = self.draft;
        self.res = res;
        self.layout_ms = elapsed;
        Ok(())
    }

    /// 把 R4 的草稿同步回生效值（用于「撤销编辑」）。
    pub(crate) fn reset_draft(&mut self) {
        self.draft = self.setup;
    }

    /// 光栅化一页：`width × height` 画布（px），纸张等比居中。
    pub(crate) fn rasterize(
        &self,
        page: usize,
        width: u32,
        height: u32,
    ) -> Result<RasterImage, String> {
        let renderer = self.renderer()?;
        renderer
            .rasterize(&self.res, page, width, height)
            .map_err(|e| format!("{e}"))
    }

    /// 导出 PDF（`render::Registry` 是唯一扩展点，§22）。
    pub(crate) fn export_pdf(&self) -> Result<Vec<u8>, String> {
        let font =
            FontRef::new(&self.font_bytes).map_err(|e| format!("MT-3001 字体解析失败：{e}"))?;
        let registry = Registry::with_builtin();
        let opts = ExportOpts::new(self.doc.title.clone());
        // need = 文档**实际**用到但格式装不下的东西。当前只有段落/标题，
        // 六项全 false；将来 Page.items 非空时这里必须跟着动（§6.3 的 T4）。
        let need = Capabilities {
            tables: false,
            columns: false,
            math: false,
            floats: false,
            text_layer: false,
            animation: false,
        };
        registry
            .export(ExporterId::Pdf, &self.res, &font, &opts, &need)
            .map_err(|e| format!("MT-4001 导出 PDF 失败：{e}"))
    }

    /// 导出并写盘（返回字节数）。
    pub(crate) fn export_pdf_to(&self, path: &std::path::Path) -> Result<usize, String> {
        let bytes = self.export_pdf()?;
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir).map_err(|e| format!("MT-4002 建目录失败：{e}"))?;
            }
        }
        std::fs::write(path, &bytes).map_err(|e| format!("MT-4002 写出 PDF 失败：{e}"))?;
        Ok(bytes.len())
    }

    /// R5 状态栏文本。**唯一**的页码/字形数/耗时出口（冒烟测试断言的也是它）。
    pub(crate) fn status_text(&self) -> String {
        let pages = self.res.pages.len();
        let glyphs = self.res.glyph_count;
        let per_page = if pages == 0 {
            self.layout_ms
        } else {
            self.layout_ms / pages as u64
        };
        let verdict = match budget::check(budget::PAGE_LAYOUT, per_page) {
            BudgetVerdict::Pass => "预算内",
            BudgetVerdict::Exceeded => "超预算",
        };
        format!(
            "页码 1/{pages} · 字形 {glyphs} · 上次排版 {} ms（{per_page} ms/页 · 预算 {} ms · {verdict}）· 字体 {} · 正文 {} pt",
            self.layout_ms,
            budget::PAGE_LAYOUT.limit_ms,
            self.font_name,
            self.setup.body_size.to_pt_f64()
        )
    }

    /// 大纲：标题 → 页（R2）。块下标与 `layout::paragraphs` 的过滤口径逐条对齐。
    pub(crate) fn outline(&self) -> Vec<OutlineItem> {
        let mut out = Vec::new();
        for (node_idx, block_idx) in self.node_block_index() {
            let Some(node) = self.doc.tree.nodes.get(node_idx) else {
                continue;
            };
            let page = self.page_of_block(block_idx).unwrap_or(0);
            out.push(OutlineItem {
                text: node.text.trim().to_string(),
                page,
            });
        }
        out
    }

    /// 节点下标 → 块下标（`Some` 只给真正进了排版的节点）。
    ///
    /// **口径与 `layout::paragraphs` 一致**（`crates/matia-core/src/layout.rs`）：
    /// `Heading` → 标题块；`Paragraph`/`Exercise`/`Text` → 正文块；其余节点丢弃；
    /// 节点自身 text 为空时聚合直接子节点 text；聚合后仍为空则**不入排版**。
    ///
    /// 这段过滤在引擎里是私有的（`fn paragraphs`），壳层只能照抄一遍才能把
    /// 「标题节点」对到「块下标」。已写进 `docs/dev/engine-requests.md` R-02，
    /// 请求把 `paragraphs(&Tree)` 与 `LayoutEngine::layout_tree(&Tree)` 公开——
    /// 一旦落地，本函数删除。
    fn node_block_index(&self) -> Vec<(usize, u32)> {
        let nodes = &self.doc.tree.nodes;
        let mut out = Vec::new();
        let mut block_seq: u32 = 0;
        for (i, n) in nodes.iter().enumerate() {
            let supported = matches!(
                n.kind.as_str(),
                "Heading" | "Paragraph" | "Exercise" | "Text"
            );
            if !supported {
                continue;
            }
            let mut text = n.text.clone();
            if text.is_empty() {
                text = aggregate_children(nodes, i);
            }
            if text.is_empty() {
                continue;
            }
            if n.kind == "Heading" {
                out.push((i, block_seq));
            }
            block_seq = block_seq.saturating_add(1);
        }
        out
    }

    /// 块下标 → 页下标（该块的任一片段落在这页即可）。
    fn page_of_block(&self, block: u32) -> Option<usize> {
        self.res
            .pages
            .iter()
            .position(|p| p.blocks.iter().any(|b| b.id.0 == block))
    }

    fn renderer(&self) -> Result<Renderer<'_>, String> {
        Renderer::new(&self.font_bytes).map_err(|e| format!("{e}"))
    }

    /// 文档（标题/路径/节点）
    pub(crate) fn doc(&self) -> &MtaDoc {
        &self.doc
    }

    /// 排版结果
    pub(crate) fn res(&self) -> &LayoutResult {
        &self.res
    }

    /// 生效中的页面设置
    pub(crate) fn setup(&self) -> &PageSetup {
        &self.setup
    }

    /// R4 草稿（可变）
    pub(crate) fn draft_mut(&mut self) -> &mut PageSetup {
        &mut self.draft
    }

    /// R4 草稿（只读）
    pub(crate) fn draft(&self) -> &PageSetup {
        &self.draft
    }

    /// 上次排版耗时（ms）
    pub(crate) fn layout_ms(&self) -> u64 {
        self.layout_ms
    }

    /// 字体字节（egui 界面字体也从这里来：界面与正文同一个字体文件）
    pub(crate) fn font_bytes(&self) -> &[u8] {
        &self.font_bytes
    }

    /// 字体路径（"打开另一个文档"时沿用同一份字体）
    pub(crate) fn font_path(&self) -> &str {
        &self.font_path
    }
}

/// 直接子节点文本聚合成一段（口径同 `layout::paragraphs`）。
fn aggregate_children(nodes: &[Node], parent: usize) -> String {
    let mut text = String::new();
    for c in nodes {
        if c.parent == Some(parent) && !c.text.is_empty() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&c.text);
        }
    }
    text
}

/// 用整数毫点构造长度（R4 面板的浮点输入在这里**一次性**落到定点，ADR-0002）。
pub(crate) fn length_from_pt(pt: f32) -> Length {
    let milli = (pt as f64 * 1000.0).round();
    let clamped = milli.clamp(-2_000_000.0, 2_000_000.0);
    Length::from_milli(clamped as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use matia_core::doc::NodeProps;
    use matia_core::doc::Tree;

    #[test]
    fn test_status_text_carries_page_and_glyph_counts() {
        // 状态栏是 R5 的唯一出口：页数与字形数必须出现在文本里（冒烟断言的对象）
        let me = ShellEngine {
            doc: MtaDoc {
                path: "mem://x".into(),
                title: "t".into(),
                tree: Tree {
                    nodes: vec![Node {
                        id: "par-0001".into(),
                        kind: "Paragraph".into(),
                        parent: None,
                        unknown: false,
                        text: "正文".into(),
                        props: NodeProps::default(),
                    }],
                    format_version: matia_core::doc::SUPPORTED_FORMAT,
                },
            },
            font_bytes: Vec::new(),
            font_path: "FONT.otf".into(),
            font_name: "FONT.otf".into(),
            setup: PageSetup::a4_default(),
            draft: PageSetup::a4_default(),
            res: LayoutResult {
                setup: PageSetup::a4_default(),
                pages: Vec::new(),
                glyph_count: 0,
            },
            layout_ms: 0,
        };
        let text = me.status_text();
        assert!(
            text.contains("页") && text.contains("字形"),
            "状态栏必须写明页码与字形：{text}"
        );
        assert!(
            text.contains(&format!("字形 {}", me.res.glyph_count)),
            "字形数必须来自 LayoutResult.glyph_count：{text}"
        );
        // 预算判据必须挂在 PAGE_LAYOUT 上（不是 page-layout 以外的预算项）
        assert!(text.contains(&budget::PAGE_LAYOUT.limit_ms.to_string()));
        // 空文档：状态栏不得 panic，且页数写 0
        assert!(text.starts_with("页码 1/0"), "空文档应写 页码 1/0：{text}");
    }

    #[test]
    fn test_length_from_pt_is_deterministic_fixed_point() {
        // 浮点输入到定点只允许一种换算（ADR-0002：不许 f32 参与布局计算）
        assert_eq!(length_from_pt(10.5), Length::from_milli(10_500));
        assert_eq!(length_from_pt(0.0), Length::ZERO);
        assert_eq!(length_from_pt(72.0), Length::from_pt(72));
        // 越界输入夹住而不是溢出
        assert_eq!(length_from_pt(1e9), Length::from_milli(2_000_000));
        assert_eq!(length_from_pt(-1e9), Length::from_milli(-2_000_000));
    }

    #[test]
    fn test_node_block_index_matches_paragraphs_filter() {
        // 过滤口径必须与 layout::paragraphs 一致：不支持的 kind 与空节点都不占块下标
        let tree = Tree {
            nodes: vec![
                Node {
                    id: "doc-0001".into(),
                    kind: "Document".into(),
                    parent: None,
                    unknown: false,
                    text: String::new(),
                    props: NodeProps::default(),
                },
                Node {
                    id: "h-0002".into(),
                    kind: "Heading".into(),
                    parent: Some(0),
                    unknown: false,
                    text: "第一章".into(),
                    props: NodeProps::default(),
                },
                Node {
                    id: "tb-0003".into(),
                    kind: "Table".into(),
                    parent: Some(0),
                    unknown: false,
                    text: "表格".into(),
                    props: NodeProps::default(),
                },
                Node {
                    id: "par-0004".into(),
                    kind: "Paragraph".into(),
                    parent: Some(0),
                    unknown: false,
                    text: "正文".into(),
                    props: NodeProps::default(),
                },
                Node {
                    id: "par-0005".into(),
                    kind: "Paragraph".into(),
                    parent: Some(0),
                    unknown: false,
                    text: String::new(),
                    props: NodeProps::default(),
                },
            ],
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        };
        let me = ShellEngine {
            doc: MtaDoc {
                path: "mem://x".into(),
                title: "t".into(),
                tree,
            },
            font_bytes: Vec::new(),
            font_path: "FONT.otf".into(),
            font_name: "FONT.otf".into(),
            setup: PageSetup::a4_default(),
            draft: PageSetup::a4_default(),
            res: LayoutResult {
                setup: PageSetup::a4_default(),
                pages: Vec::new(),
                glyph_count: 0,
            },
            layout_ms: 0,
        };
        let idx = me.node_block_index();
        // 标题是第 0 块，正文是第 1 块；Table 与空段落都不占下标
        assert_eq!(
            idx,
            vec![(1usize, 0u32)],
            "只有 Heading 节点进大纲，且块下标必须跳过 Table/空节点"
        );
    }
}
