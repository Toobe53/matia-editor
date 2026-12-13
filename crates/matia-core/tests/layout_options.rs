// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **R-39 统一排版入口验收**：`layout_with_options`（图资源表 + 页眉页脚**同时**生效）。
//!
//! 为什么要这个文件：R-39 之前图（V-1 `layout_with_resources`）与页眉页脚（V-2
//! `layout_with_furniture`）是两个入口，含图文档开页眉页脚只能二选一。统一入口把
//! 两条路径合成一条，本文件用**内容等式**钉住三件事：
//!
//! 1. 既有三个入口是统一入口的薄包装——**逐字段不变**：
//!    - [`test_options_none_equals_layout`]：无选项 == `layout()`；
//!    - [`test_options_resources_equals_resources_entry`]：仅资源 == `layout_with_resources`；
//!    - [`test_options_furniture_equals_furniture_entry`]：仅 furniture == `layout_with_furniture`
//!      （含 `enabled=false` == `layout()`）。
//! 2. 组合语义：[`test_options_combined_image_and_furniture`]——含 Figure 文档同时开
//!    资源 + 页眉页脚：`PageItem::Image` 与 `PageItem::Furniture` **同页共存**，页数 /
//!    每页正文块 / 正文字形数与"只开资源"逐字段相同，诊断与"只开资源"**逐项相等**
//!    （建流期诊断合并不丢、不重复）。
//! 3. 负控制（互不干扰）：无 Figure 文档开 furniture == 仅 furniture
//!    （[`test_no_figure_with_furniture_equals_furniture_only`]）；无 furniture 开 resources
//!    == 仅 resources（[`test_no_furniture_with_resources_equals_resources_only`]）。
//!
//! 全部判据是**内容等式**（逐字段 / 逐项比较），不是阈值/近似。字体缺失（LFS 未拉取）时
//! 按仓内既有约定跳过依赖字体的用例，而不是伪造排版结果。
//!
//! 跑：`cargo test -p matia-core --test layout_options`

use std::collections::BTreeMap;

use matia_core::doc::resources::DecodedImage;
use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::geom::Length;
use matia_core::layout::{
    self, Block, FurnitureOpts, LayoutDiagnostic, LayoutOptions, LayoutResult, Page, PageItem,
    PageSetup,
};
use skrifa::FontRef;

const DOC_TITLE: &str = "排版选项验收书名";

// ───────────────────────────────────────────────────────────── 夹具

fn asset(rel: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 字体缺失时返回 `None`（与既有集成测试同约定：CI 有字体，本地缺字体则跳过）。
fn with_font<T>(f: impl FnOnce(&FontRef<'_>) -> T) -> Option<T> {
    let bytes = std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf")).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let font = FontRef::new(&bytes).ok()?;
    Some(f(&font))
}

fn node(id: &str, kind: &str, parent: Option<usize>, text: &str) -> Node {
    Node {
        id: id.to_string(),
        kind: kind.to_string(),
        parent,
        unknown: false,
        text: text.to_string(),
        props: NodeProps::default(),
    }
}

/// 文档构造器：`Document(0) > Section(1) > 块级节点`。
struct Doc {
    nodes: Vec<Node>,
}

impl Doc {
    fn new() -> Self {
        Self {
            nodes: vec![
                node("doc-0001", "Document", None, ""),
                node("sec-0002", "Section", Some(0), ""),
            ],
        }
    }

    fn add(&mut self, id: &str, kind: &str, text: &str) -> usize {
        let index = self.nodes.len();
        self.nodes.push(node(id, kind, Some(1), text));
        index
    }

    fn heading(&mut self, id: &str, text: &str, level: u8) -> usize {
        let index = self.add(id, "Heading", text);
        if let Some(node) = self.nodes.get_mut(index) {
            node.props.heading_level = Some(level);
        }
        index
    }

    fn paragraph(&mut self, id: &str, text: &str) -> usize {
        self.add(id, "Paragraph", text)
    }

    /// `Figure` 节点：`text` = 资源名（T-017 的输入契约）。
    fn figure(&mut self, id: &str, resource: &str) -> usize {
        self.add(id, "Figure", resource)
    }

    fn caption(&mut self, id: &str, text: &str) -> usize {
        self.add(id, "FigureCaption", text)
    }

    fn tree(&self) -> Tree {
        Tree {
            nodes: self.nodes.clone(),
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        }
    }
}

/// 一张 2×2 的 RGBA 图（4 个像素颜色互不相同，便于"像素逐字节相等"判据）。
fn image_2x2() -> DecodedImage {
    DecodedImage {
        width_px: 2,
        height_px: 2,
        rgba: vec![
            255, 0, 0, 255, // 左上：红
            0, 255, 0, 255, // 右上：绿
            0, 0, 255, 255, // 左下：蓝
            255, 255, 255, 255, // 右下：白
        ],
    }
}

fn image_resources() -> BTreeMap<String, DecodedImage> {
    let mut map = BTreeMap::new();
    map.insert("figs/ok.png".to_string(), image_2x2());
    map
}

/// 纯文字树（无 Figure）：标题 + 若干段落（页眉页脚路径的夹具）。
fn plain_tree() -> Tree {
    let mut doc = Doc::new();
    doc.heading("h-0003", "第一章", 1);
    doc.paragraph("p-0004", "纯文字文档的第一段正文。");
    doc.paragraph("p-0005", "纯文字文档的第二段正文。");
    doc.tree()
}

/// 含 Figure 树：**一张有资源 + 一张缺资源**，所以只开资源时诊断非空——组合入口的
/// "诊断合并内容等式"才有东西可验。
///
/// 返回 `(tree, 缺资源 Figure 的节点下标)`。
fn figure_tree() -> (Tree, usize) {
    let mut doc = Doc::new();
    doc.heading("h-0003", "第一章", 1);
    doc.paragraph("p-0004", "图的接线验收：图前正文。");
    doc.figure("fig-0005", "figs/ok.png");
    doc.caption("cap-0006", "图说明");
    doc.paragraph("p-0007", "图后的正文。");
    let missing = doc.figure("fig-0008", "figs/absent.png");
    doc.caption("cap-0009", "缺图说明");
    for i in 10..=16u32 {
        doc.paragraph(
            &format!("p-{i:04}"),
            &format!("第{i:02}段填充文字用于让文档跨页并保持版面稳定可复现"),
        );
    }
    (doc.tree(), missing)
}

/// 小页几何：版心高 120pt（约 7 行正文/页），让含图夹具稳定跨 ≥2 页；
/// 图（2×2 px = 529 毫点高）不受影响。
fn compact_setup() -> PageSetup {
    let mut setup = PageSetup::a4_default();
    setup.height = setup.margin + setup.margin + Length::from_pt(120);
    setup
}

fn furniture_opts() -> FurnitureOpts<'static> {
    FurnitureOpts {
        doc_title: Some(DOC_TITLE),
        enabled: true,
    }
}

// ───────────────────────────────────────────────────────────── 断言助手

/// 全文档所有 `PageItem::Image`：`(页下标, &PageImage)`。
fn images(res: &LayoutResult) -> Vec<(usize, &matia_core::layout::PageImage)> {
    let mut out = Vec::new();
    for (page_index, page) in res.pages.iter().enumerate() {
        for item in &page.items {
            if let PageItem::Image(image) = item {
                out.push((page_index, image));
            }
        }
    }
    out
}

/// 一页里的 Furniture 块（按 items 顺序）。
fn furniture_blocks(page: &Page) -> Vec<&Block> {
    page.items
        .iter()
        .filter_map(|item| match item {
            PageItem::Furniture(block) => Some(block),
            _ => None,
        })
        .collect()
}

/// 一页里 Furniture 块的文本（页眉/页脚按 items 顺序）。
fn furniture_texts(page: &Page) -> Vec<&str> {
    furniture_blocks(page)
        .iter()
        .map(|block| block.text.as_str())
        .collect()
}

fn furniture_count(res: &LayoutResult) -> usize {
    res.pages
        .iter()
        .map(|page| furniture_blocks(page).len())
        .sum()
}

/// 一页的非 Furniture items（组合入口必须与"只开资源"逐项相同）。
fn items_without_furniture(page: &Page) -> Vec<&PageItem> {
    page.items
        .iter()
        .filter(|item| !matches!(item, PageItem::Furniture(_)))
        .collect()
}

// ───────────────────────────────────────────────────────────── 1) 无选项 == layout()

#[test]
fn test_options_none_equals_layout() {
    let Some(()) = with_font(|font| {
        let setup = compact_setup();
        let tree = plain_tree();
        let plain = layout::layout(&tree, font, &setup);
        let (options_res, options_diags) =
            layout::layout_with_options(&tree, font, &setup, &LayoutOptions::default())
                .expect("无选项入口不得失败");

        // 逐字段相等：setup / pages / glyph_count（`LayoutResult: PartialEq` 覆盖全部字段）。
        assert_eq!(
            options_res, plain,
            "无选项（LayoutOptions::default()）必须与 layout() 逐字段相同"
        );
        assert_eq!(
            options_diags,
            Vec::<LayoutDiagnostic>::new(),
            "无选项入口不得多出诊断（layout() 本身无诊断通道）"
        );
        // 默认选项的第二重校验：显式写 None 与 Default 等价（防止 Default 将来漂移）。
        let (explicit, _) = layout::layout_with_options(
            &tree,
            font,
            &setup,
            &LayoutOptions {
                resources: None,
                furniture: None,
            },
        )
        .expect("显式 None 选项不得失败");
        assert_eq!(explicit, plain, "显式 None 选项必须与 Default 等价");
        // 负控制：默认选项不产 Image / Furniture（图片通道与页眉页脚都未开）。
        assert!(images(&plain).is_empty(), "纯文字文档不得产 Image");
        assert_eq!(
            furniture_count(&plain),
            0,
            "无 furniture 选项不得产 Furniture"
        );
    }) else {
        return;
    };
}

// ───────────────────────────────────────────────────────────── 2) 仅资源 == 资源入口

#[test]
fn test_options_resources_equals_resources_entry() {
    let Some(()) = with_font(|font| {
        let setup = compact_setup();
        let (tree, missing) = figure_tree();
        let resources = image_resources();
        let (expected_res, expected_diags) =
            layout::layout_with_resources(&tree, font, &setup, &resources)
                .expect("资源入口夹具必须排成功");
        let options = LayoutOptions {
            resources: Some(&resources),
            furniture: None,
        };
        let (got_res, got_diags) =
            layout::layout_with_options(&tree, font, &setup, &options).expect("统一入口不得失败");

        assert_eq!(
            got_res, expected_res,
            "只给 resources 的 LayoutOptions 必须与 layout_with_resources 逐字段相同"
        );
        assert_eq!(
            got_diags, expected_diags,
            "只给 resources 的诊断必须与 layout_with_resources 逐项相同"
        );
        // 夹具前提（否则上面的等式没有内容）：恰好一张图产出、一条缺图诊断。
        assert_eq!(images(&expected_res).len(), 1, "夹具必须恰好产出一张图");
        assert_eq!(expected_diags.len(), 1, "夹具必须恰好一条缺图诊断");
        match &expected_diags[0] {
            LayoutDiagnostic::FigureMissingResource { node, resource } => {
                assert_eq!(*node, missing, "诊断必须指向缺资源的 Figure 节点下标");
                assert_eq!(resource, "figs/absent.png", "诊断必须点名缺失的资源");
                assert_eq!(expected_diags[0].code(), "MT-4001", "缺图诊断码");
            }
            other => panic!("夹具诊断必须是 FigureMissingResource，实得 {other:?}"),
        }
        // 负控制：只给 resources 不产 Furniture。
        assert_eq!(
            furniture_count(&got_res),
            0,
            "只给 resources 不得产 Furniture（furniture=None 的通道隔离）"
        );
    }) else {
        return;
    };
}

// ───────────────────────────────────────────────────────────── 3) 仅 furniture == 页眉页脚入口

#[test]
fn test_options_furniture_equals_furniture_entry() {
    let Some(()) = with_font(|font| {
        let setup = compact_setup();
        let tree = plain_tree();
        let opts = furniture_opts();
        let (expected_res, expected_diags) =
            layout::layout_with_furniture(&tree, font, &setup, &opts);
        let options = LayoutOptions {
            resources: None,
            furniture: Some(opts),
        };
        let (got_res, got_diags) =
            layout::layout_with_options(&tree, font, &setup, &options).expect("统一入口不得失败");

        assert_eq!(
            got_res, expected_res,
            "只给 furniture 的 LayoutOptions 必须与 layout_with_furniture 逐字段相同"
        );
        assert_eq!(
            got_diags, expected_diags,
            "只给 furniture 的诊断必须与 layout_with_furniture 逐项相同"
        );
        // 夹具前提（内容等式）：1 页，页眉 = 章名、页脚 = 页码，顺序 = 页眉在前。
        assert_eq!(expected_res.pages.len(), 1, "夹具必须恰好 1 页");
        assert_eq!(
            furniture_texts(&expected_res.pages[0]),
            vec!["第一章", "1"],
            "第 1 页的 Furniture 必须恰好是（页眉=章名, 页脚=页码）"
        );
        // `enabled=false` 与无 furniture 等价（入口级零行为变化）。
        let disabled = LayoutOptions {
            resources: None,
            furniture: Some(FurnitureOpts {
                doc_title: Some(DOC_TITLE),
                enabled: false,
            }),
        };
        let (disabled_res, disabled_diags) =
            layout::layout_with_options(&tree, font, &setup, &disabled).expect("统一入口不得失败");
        assert_eq!(
            disabled_res,
            layout::layout(&tree, font, &setup),
            "furniture.enabled=false 必须与 layout() 逐字段相同"
        );
        assert_eq!(disabled_diags, Vec::new(), "enabled=false 不得多出诊断");
        assert_eq!(
            furniture_count(&disabled_res),
            0,
            "enabled=false 不得产 Furniture"
        );
    }) else {
        return;
    };
}

// ───────────────────────────────────────────────────────────── 4) 组合：图 + 页眉页脚

#[test]
fn test_options_combined_image_and_furniture() {
    let Some(()) = with_font(|font| {
        let setup = compact_setup();
        let (tree, missing) = figure_tree();
        let resources = image_resources();
        let opts = furniture_opts();
        let combined_options = LayoutOptions {
            resources: Some(&resources),
            furniture: Some(opts),
        };
        let (combined, combined_diags) =
            layout::layout_with_options(&tree, font, &setup, &combined_options)
                .expect("组合入口必须成功");

        // —— 与"只开资源"的内容等式：页数 / 每页正文块 / 非 Furniture items / 正文字形数不变。
        let (resources_only, resource_diags) =
            layout::layout_with_resources(&tree, font, &setup, &resources)
                .expect("资源入口对照必须成功");
        assert_eq!(
            combined.pages.len(),
            resources_only.pages.len(),
            "页眉页脚不占版心高：组合入口的页数必须与只开资源相同"
        );
        assert_eq!(
            combined.glyph_count, resources_only.glyph_count,
            "正文字形数只由文档流决定（Furniture 不计入 glyph_count）"
        );
        assert_eq!(combined.setup, resources_only.setup, "页面设置必须相同");
        for (index, (page, base)) in combined.pages.iter().zip(&resources_only.pages).enumerate() {
            assert_eq!(
                page.blocks, base.blocks,
                "第 {index} 页正文块必须逐字段不变"
            );
            assert_eq!(
                items_without_furniture(page),
                base.items.iter().collect::<Vec<&PageItem>>(),
                "第 {index} 页非 Furniture items（Image/Rule）必须逐项不变"
            );
        }

        // —— Image 与 Furniture **同页共存**（R-39 的核心组合判据）。
        let image_pages = images(&combined);
        assert_eq!(image_pages.len(), 1, "夹具必须恰好产出一张图");
        let image_page = image_pages[0].0;
        let image_furniture = furniture_texts(&combined.pages[image_page]);
        assert!(
            !image_furniture.is_empty(),
            "含图的那一页必须有 Furniture（Image 与页眉页脚同页共存，第 {} 页）",
            image_page + 1
        );
        // 含图页的页眉/页脚文本：奇数页 = 章名；页码 = 该页 1-based 序号。
        assert!(
            image_furniture.contains(&"第一章"),
            "含图页的页眉必须是章名：{image_furniture:?}"
        );
        assert!(
            image_furniture.contains(&(image_page + 1).to_string().as_str()),
            "含图页的页脚必须是页码 {}：{image_furniture:?}",
            image_page + 1
        );
        // 每页都有页眉页脚（标题在页 1，奇数页章名与偶数页书名都不为空）。
        for (index, page) in combined.pages.iter().enumerate() {
            assert!(
                !furniture_blocks(page).is_empty(),
                "第 {} 页必须至少有一项 Furniture（页眉或页脚）",
                index + 1
            );
        }

        // —— 诊断合并内容等式：与只开资源**逐项相等**（不丢、不重复、顺序相同）。
        assert_eq!(
            combined_diags, resource_diags,
            "组合入口的诊断必须与只开资源逐项相同（建流期诊断合并不改内容/顺序）"
        );
        assert_eq!(combined_diags.len(), 1, "夹具必须恰好一条缺图诊断");
        match &combined_diags[0] {
            LayoutDiagnostic::FigureMissingResource { node, resource } => {
                assert_eq!(*node, missing, "诊断必须仍指向缺资源的 Figure 节点下标");
                assert_eq!(resource, "figs/absent.png", "诊断必须仍点名缺失的资源");
            }
            other => panic!("组合入口诊断必须是 FigureMissingResource，实得 {other:?}"),
        }
        // 夹具前提：图确实落在正文（不是被拒放），否则"同页共存"判据会假绿。
        assert_eq!(image_pages[0].1.px_w, 2, "图必须来自夹具资源（2×2 px）");
    }) else {
        return;
    };
}

// ───────────────────────────────────────────────────────────── 负控制 1

/// 无 Figure 文档 + 资源表（含未被引用的图）：开 furniture **等于**仅 furniture——
/// Figure 通道对无图文档零影响，furniture 行为不受资源表接线影响。
#[test]
fn test_no_figure_with_furniture_equals_furniture_only() {
    let Some(()) = with_font(|font| {
        let setup = compact_setup();
        let tree = plain_tree();
        let resources = image_resources(); // 有资源条目，但文档没有 Figure 节点
        let opts = furniture_opts();
        let (expected_res, expected_diags) =
            layout::layout_with_furniture(&tree, font, &setup, &opts);
        let options = LayoutOptions {
            resources: Some(&resources),
            furniture: Some(opts),
        };
        let (got_res, got_diags) =
            layout::layout_with_options(&tree, font, &setup, &options).expect("统一入口不得失败");
        assert_eq!(
            got_res, expected_res,
            "无 Figure 文档开 furniture 必须与仅 furniture 逐字段相同"
        );
        assert_eq!(got_diags, expected_diags, "无 Figure 文档不得多出图诊断");
        assert!(images(&got_res).is_empty(), "无 Figure 节点不得产 Image");
        // 内容等式：furniture 必须照常生效（页眉=章名、页脚=页码，顺序同仅 furniture）。
        assert_eq!(
            furniture_texts(&got_res.pages[0]),
            vec!["第一章", "1"],
            "无 Figure 文档的页眉页脚内容不得因资源表接线而变"
        );
    }) else {
        return;
    };
}

// ───────────────────────────────────────────────────────────── 负控制 2

/// 含 Figure 文档不开 furniture：给 resources + furniture=None **等于**仅 resources——
/// 资源通道不会被 furniture 路径污染（负控制的另一半）。
#[test]
fn test_no_furniture_with_resources_equals_resources_only() {
    let Some(()) = with_font(|font| {
        let setup = compact_setup();
        let (tree, _missing) = figure_tree();
        let resources = image_resources();
        let (expected_res, expected_diags) =
            layout::layout_with_resources(&tree, font, &setup, &resources)
                .expect("资源入口夹具必须排成功");
        let options = LayoutOptions {
            resources: Some(&resources),
            furniture: None,
        };
        let (got_res, got_diags) =
            layout::layout_with_options(&tree, font, &setup, &options).expect("统一入口不得失败");
        assert_eq!(
            got_res, expected_res,
            "无 furniture 开 resources 必须与仅 resources 逐字段相同"
        );
        assert_eq!(got_diags, expected_diags, "不得多出/丢失诊断");
        assert_eq!(
            furniture_count(&got_res),
            0,
            "furniture=None 时不得出现任何 Furniture（通道隔离）"
        );
        assert_eq!(images(&got_res).len(), 1, "图资源必须照常生效");
    }) else {
        return;
    };
}
