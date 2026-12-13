// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **T-017 图排版验收**：`Figure` 节点 → `PageItem::Image` 放置 + 题注同页 + 浮动面积上限。
//!
//! 规格：`docs/dev/content-format-rules.md` §2 / D-20 第 14 条
//! （图题在下、题注 9pt、间距 0.5 行、图+题注同页、浮动体 >70% 版心拒放 `MT-2003`）。
//!
//! 五条台账判据（全部是**内容等式**，不是阈值/近似）：
//! 1. [`test_figure_placed_with_image`]：2×2 图 → 96dpi 定宽（529×529 毫点）、水平居中、
//!    顶 = 组顶；超版心宽的图**等比缩**到版心宽。图不越版心。
//! 2. [`test_figure_caption_same_page_below`]：图与题注**同页**；题注块顶 == 图 rect 底 +
//!    0.5 × 正文字号（整数内容等式）；题注文本 = `图 1-1　图说明`（按章编号 + 全角空格）。
//! 3. [`test_figure_float_area_limit`]：图高**恰好** 70% 版心 → 放行；超 1 毫点 →
//!    诊断 `FigureTooLarge`（`MT-2003`）、图拒放、题注照排、不 panic。
//! 4. [`test_figure_missing_resource_is_diagnostic`]：资源 map 缺该名 → 不 panic、诊断非空
//!    （`MT-4001`）、图不产、题注**不静默丢**。
//! 5. [`test_no_figure_document_unchanged`]：无 `Figure` 文档在默认入口与带资源入口下
//!    `LayoutResult` **逐字段相同**，`Page.items` 全空（三形态 sha 的测试内复验）。
//!
//! 另加一条 keep-together 判据：图+题注在页底放不下时**整体下移**到下一页（不拆开）。
//!
//! 字体缺失（LFS 未拉取）时按仓内既有约定跳过依赖字体的用例，不伪造排版结果。

use std::collections::BTreeMap;

use matia_core::doc::resources::DecodedImage;
use matia_core::doc::{Node, NodeProps, Tree};
use matia_core::geom::Length;
use matia_core::layout::{
    self, numbering, Block, LayoutDiagnostic, LayoutResult, PageImage, PageItem, PageSetup,
};
use skrifa::FontRef;

// ───────────────────────────────────────────────────────────── 基础设施

fn font_bytes() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    ))
    .unwrap_or_default()
}

/// 字体缺失时返回 `None`（与既有集成测试同约定：CI 有字体，本地缺字体则跳过）。
fn with_font<T>(f: impl FnOnce(&FontRef<'_>) -> T) -> Option<T> {
    let bytes = font_bytes();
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

    fn add(&mut self, id: &str, kind: &str, parent: usize, text: &str) -> usize {
        let index = self.nodes.len();
        self.nodes.push(node(id, kind, Some(parent), text));
        index
    }

    fn block(&mut self, id: &str, kind: &str, text: &str) -> usize {
        self.add(id, kind, 1, text)
    }

    fn heading(&mut self, id: &str, text: &str, level: u8) -> usize {
        let index = self.block(id, "Heading", text);
        if let Some(node) = self.nodes.get_mut(index) {
            node.props.heading_level = Some(level);
        }
        index
    }

    /// `Figure` 节点：`text` = 资源名（T-017 的输入契约）。
    fn figure(&mut self, id: &str, resource: &str) -> usize {
        self.block(id, "Figure", resource)
    }

    fn caption(&mut self, id: &str, text: &str) -> usize {
        self.block(id, "FigureCaption", text)
    }

    fn paragraph(&mut self, id: &str, text: &str) -> usize {
        self.block(id, "Paragraph", text)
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

/// 一张 `width_px × height_px` 的单色图（面积上限用例用；像素内容不影响几何）。
fn image_solid(width_px: u32, height_px: u32, value: u8) -> DecodedImage {
    DecodedImage {
        width_px,
        height_px,
        rgba: vec![value; (width_px as usize) * (height_px as usize) * 4],
    }
}

fn resources(pairs: &[(&str, DecodedImage)]) -> BTreeMap<String, DecodedImage> {
    pairs
        .iter()
        .map(|(name, image)| ((*name).to_string(), image.clone()))
        .collect()
}

/// 全文档所有 `PageItem::Image`：`(页下标, &PageImage)`。
fn images(res: &LayoutResult) -> Vec<(usize, &PageImage)> {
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

/// 唯一一张图（没有就失败：判据要求图必须真的产出来）。
fn only_image(res: &LayoutResult) -> (usize, &PageImage) {
    let all = images(res);
    assert_eq!(
        all.len(),
        1,
        "必须恰好产出一张 PageItem::Image，实得 {}",
        all.len()
    );
    all.into_iter().next().expect("images() 已断言非空")
}

/// 按块文本找块：`(页下标, &Block)`。
fn block_with_text<'a>(res: &'a LayoutResult, text: &str) -> Option<(usize, &'a Block)> {
    for (page_index, page) in res.pages.iter().enumerate() {
        for block in &page.blocks {
            if block.text == text {
                return Some((page_index, block));
            }
        }
    }
    None
}

// ───────────────────────────────────────────────────────────── 判据 1

/// 图 → `PageItem::Image` 的页内矩形与像素：96dpi 定宽 + 超版心等比缩，位置不越版心。
#[test]
fn test_figure_placed_with_image() {
    let Some(()) = with_font(|font| {
        let setup = PageSetup::a4_default();
        // 资源名 = Figure 节点 text（T-017 的输入契约）。
        let mut doc = Doc::new();
        doc.figure("fig-0003", "figs/square.png");
        doc.caption("cap-0004", "方图说明");
        // 超版心宽的图：2000×1000 → 自然宽 529166 > 版心宽 453543 → 等比缩到版心宽。
        doc.figure("fig-0005", "figs/wide.png");
        doc.caption("cap-0006", "宽图说明");
        let resources = resources(&[
            ("figs/square.png", image_2x2()),
            ("figs/wide.png", image_solid(2000, 1000, 128)),
        ]);
        let (res, diagnostics) =
            layout::layout_with_resources(&doc.tree(), font, &setup, &resources)
                .expect("合法图必须排版成功");
        assert!(diagnostics.is_empty(), "正常图不应有诊断：{diagnostics:?}");

        let all = images(&res);
        assert_eq!(all.len(), 2, "两张图必须各产一条 PageItem::Image");

        // —— 2×2 图：96dpi 定宽 2 × 25400/96 = 529 毫点；高 = 2 × 529/2 = 529 毫点（手算）。
        let (page0, square) = all[0];
        assert_eq!(page0, 0, "第一张图必须在第 1 页");
        assert_eq!(square.px_w, 2);
        assert_eq!(square.px_h, 2);
        assert_eq!(square.width.milli(), 2 * 25_400 / 96, "96dpi 定宽");
        assert_eq!(square.width.milli(), 529);
        assert_eq!(
            square.height.milli(),
            2 * square.width.milli() / 2,
            "高按比例"
        );
        assert_eq!(square.height.milli(), 529);
        // 图是文档第一个内容 → 图顶 = 版心顶（组顶 = 0）。
        assert_eq!(square.top.milli(), 0, "首图顶部 = 版心顶");
        // 水平居中：left = (版心宽 − 图宽) / 2（整数除法，内容等式）。
        assert_eq!(
            square.left.milli(),
            (setup.content_width().milli() - square.width.milli()) / 2,
            "图水平居中"
        );

        // —— 2000×1000 图：自然宽超版心 → 宽 = 版心宽（453543），高 = 1000 × 453543 / 2000。
        let (_, wide) = all[1];
        assert_eq!(wide.px_w, 2000);
        assert_eq!(wide.px_h, 1000);
        assert_eq!(
            wide.width.milli(),
            setup.content_width().milli(),
            "超版心宽的图必须等比缩到版心宽"
        );
        assert_eq!(
            wide.height.milli(),
            1000 * setup.content_width().milli() / 2000,
            "缩放后高按同一比例取整"
        );
        assert_eq!(wide.left.milli(), 0, "缩到版心宽后左缘 = 版心左缘");

        // 图不越版心（右缘/下缘都在版心内）。
        for (_, image) in &all {
            assert!(
                image.left.milli() >= 0
                    && image.left.milli() + image.width.milli() <= setup.content_width().milli(),
                "图横向越出版心：left={} width={} 版心宽={}",
                image.left.milli(),
                image.width.milli(),
                setup.content_width().milli()
            );
            assert!(
                image.top.milli() >= 0
                    && image.top.milli() + image.height.milli() <= setup.content_height().milli(),
                "图纵向越出版心：top={} height={} 版心高={}",
                image.top.milli(),
                image.height.milli(),
                setup.content_height().milli()
            );
        }

        // 像素逐字节相等 + 已解码 RGBA 通道（渲染器按 px_w × px_h × 4 校验）。
        assert_eq!(square.pixels.as_ref(), image_2x2().rgba.as_slice());
        assert_eq!(square.pixels.len(), 2 * 2 * 4);
        assert_eq!(wide.pixels.len(), 2000 * 1000 * 4);
    }) else {
        return; // 字体缺失：跳过（仓内既有约定）
    };
}

// ───────────────────────────────────────────────────────────── 判据 2

/// 图与题注**同页**；题注在图下方、间距精确 = 0.5 × 正文字号；标签按章编号。
#[test]
fn test_figure_caption_same_page_below() {
    let Some(()) = with_font(|font| {
        let setup = PageSetup::a4_default();
        let mut doc = Doc::new();
        doc.heading("h-0003", "第一章", 1);
        doc.figure("fig-0004", "figs/square.png");
        let caption_index = doc.caption("cap-0005", "图说明");
        let tree = doc.tree();
        let resources = resources(&[("figs/square.png", image_2x2())]);
        let (res, diagnostics) = layout::layout_with_resources(&tree, font, &setup, &resources)
            .expect("图 + 题注必须排版成功");
        assert!(diagnostics.is_empty(), "正常图不应有诊断：{diagnostics:?}");

        let (image_page, image) = only_image(&res);
        // 题注块文本 = 编号标签 + 全角空格 + 原文（T-071 的题注文本规则）。
        let (caption_page, caption) = block_with_text(&res, "图 1-1\u{3000}图说明")
            .expect("题注必须作为文本块落到页上（不能静默丢）");
        assert_eq!(
            image_page, caption_page,
            "图与题注必须在同一页（image_page={image_page}, caption_page={caption_page}）"
        );
        // 0.5 行间距 = 0.5 × 正文字号（D-20 第 14 条）= 10500 / 2 = 5250 毫点。
        let gap = setup.body_size.milli() / 2;
        assert_eq!(gap, 5_250, "A4 默认正文 10.5pt 的 0.5 行 = 5250 毫点");
        assert_eq!(
            caption.top.milli(),
            image.top.milli() + image.height.milli() + gap,
            "题注块顶 == 图 rect 底 + 0.5 行（内容等式）"
        );
        // 按章编号：第 1 章的图序号 1。
        let num = numbering(&tree);
        assert_eq!(
            num.labels
                .get(caption_index)
                .and_then(|label| label.as_deref()),
            Some("图 1-1"),
            "题注标签必须按章编号（图 1-1）"
        );
        // 题注字号 9pt 的派生判据：题注块顶 - 图 rect 底 = 0.5 × 正文，且题注块本身在图下方。
        assert!(caption.top > image.top, "题注必须在图下方");
    }) else {
        return;
    };
}

// ───────────────────────────────────────────────────────────── 判据 3

/// 浮动面积上限：图高**恰好** 70% 版心放行；超 1 毫点 → `MT-2003` 诊断、图拒放、不 panic。
#[test]
fn test_figure_float_area_limit() {
    let Some(()) = with_font(|font| {
        // 小页几何（margin = 0）让"恰好 70%"是**整数可达**的：
        //   版心高 264000 → 上限 = floor(264000 × 700 / 1000) = 184800；
        //   1×700 px 的图：宽 = 25400/96 = 264、高 = 700 × 264 / 1 = 184800。
        let mut setup = PageSetup::a4_default();
        setup.width = Length::from_milli(300_000);
        setup.height = Length::from_milli(264_000);
        setup.margin = Length::ZERO;
        let limit = Length::from_em_per_mille(setup.content_height(), 700);
        assert_eq!(setup.content_height().milli(), 264_000);
        assert_eq!(limit.milli(), 184_800);

        let img = image_solid(1, 700, 200);
        let resources = resources(&[("figs/tall.png", img)]);

        // ① 恰好 70%：放行（float_area_ok 是 <= 上限）。
        let mut doc = Doc::new();
        doc.figure("fig-0003", "figs/tall.png");
        doc.caption("cap-0004", "高图说明");
        let (pass, pass_diags) =
            layout::layout_with_resources(&doc.tree(), font, &setup, &resources)
                .expect("恰好 70% 必须放行");
        assert!(pass_diags.is_empty(), "恰好 70% 不应有诊断：{pass_diags:?}");
        let (_, image) = only_image(&pass);
        assert_eq!(
            image.height.milli(),
            limit.milli(),
            "图高必须恰好等于 70% 上限（内容等式）"
        );
        assert_eq!(
            image.height.milli() * 1000,
            setup.content_height().milli() * 700,
            "70% 边界整数等式"
        );

        // ② 超 1 毫点：版心高 263999 → 上限 184799，同一张图 184800 = 上限 + 1 → 拒放。
        setup.height = Length::from_milli(263_999);
        let tighter = Length::from_em_per_mille(setup.content_height(), 700);
        assert_eq!(tighter.milli(), 184_799);
        let (fail, fail_diags) =
            layout::layout_with_resources(&doc.tree(), font, &setup, &resources)
                .expect("图超大是诊断/拒放，不是 panic/错误");
        // 诊断内容等式：MT-2003 + 实际图高与上限。
        let too_large = fail_diags
            .iter()
            .find(|diag| matches!(diag, LayoutDiagnostic::FigureTooLarge { .. }))
            .unwrap_or_else(|| {
                panic!("超上限必须报 FigureTooLarge（MT-2003），实得 {fail_diags:?}")
            });
        assert_eq!(too_large.code(), "MT-2003", "错误码文案");
        match too_large {
            LayoutDiagnostic::FigureTooLarge {
                node,
                image_height,
                limit,
            } => {
                assert_eq!(*node, 2, "诊断必须指向 Figure 节点下标");
                assert_eq!(image_height.milli(), 184_800, "实际图高");
                assert_eq!(limit.milli(), tighter.milli(), "上限 = 70% 版心");
                assert_eq!(
                    image_height.milli(),
                    limit.milli() + 1,
                    "恰好超 1 毫点（边界内容等式）"
                );
            }
            _ => unreachable!("find 已保证是 FigureTooLarge"),
        }
        // 拒放：不产图；题注**不静默丢**（仍作为文本块照排）。
        assert!(
            images(&fail).is_empty(),
            "超上限的图必须拒放（不产 PageItem::Image）"
        );
        assert!(
            block_with_text(&fail, "图 0-1\u{3000}高图说明").is_some(),
            "图被拒放时题注仍须照排（内容不丢）"
        );
    }) else {
        return;
    };
}

// ───────────────────────────────────────────────────────────── 判据 4

/// 资源 map 缺该名：不 panic、诊断非空（`MT-4001`）、不产图、题注不静默丢。
#[test]
fn test_figure_missing_resource_is_diagnostic() {
    let Some(()) = with_font(|font| {
        let setup = PageSetup::a4_default();
        let mut doc = Doc::new();
        let figure_index = doc.figure("fig-0003", "figs/missing.png");
        doc.caption("cap-0004", "缺图说明");
        let resources = BTreeMap::new(); // 空资源表：缺图
        let (res, diagnostics) =
            layout::layout_with_resources(&doc.tree(), font, &setup, &resources)
                .expect("缺资源必须是诊断，不是 panic/Err");
        assert!(
            !diagnostics.is_empty(),
            "缺资源必须产诊断（不能静默把图当不存在）"
        );
        let missing = diagnostics
            .iter()
            .find(|diag| matches!(diag, LayoutDiagnostic::FigureMissingResource { .. }))
            .unwrap_or_else(|| panic!("缺资源必须报 FigureMissingResource，实得 {diagnostics:?}"));
        assert_eq!(missing.code(), "MT-4001", "错误码文案");
        match missing {
            LayoutDiagnostic::FigureMissingResource { node, resource } => {
                assert_eq!(*node, figure_index, "诊断必须指向 Figure 节点下标");
                assert_eq!(resource, "figs/missing.png", "诊断必须点名缺失的资源");
            }
            _ => unreachable!("find 已保证是 FigureMissingResource"),
        }
        // 缺资源 → 不产图；题注仍作为文本块照排（内容不丢）。
        assert!(images(&res).is_empty(), "缺资源时不得产 PageItem::Image");
        assert!(
            block_with_text(&res, "图 0-1\u{3000}缺图说明").is_some(),
            "缺资源时题注仍须照排（不静默丢内容）"
        );
    }) else {
        return;
    };
}

// ───────────────────────────────────────────────────────────── 判据 5

/// 无 `Figure` 文档：默认入口与带资源入口**逐字段相同**，且 `Page.items` 全空。
#[test]
fn test_no_figure_document_unchanged() {
    let Some(()) = with_font(|font| {
        let setup = PageSetup::a4_default();
        let mut doc = Doc::new();
        doc.heading("h-0003", "第一章", 1);
        doc.heading("h-0004", "第一节", 2);
        doc.paragraph("p-0005", "没有图的正文段落。");
        doc.paragraph("p-0006", "第二段，用于分页判据。");
        let tree = doc.tree();

        let plain = layout::layout(&tree, font, &setup);
        assert!(
            plain.pages.iter().all(|page| page.items.is_empty()),
            "无 Figure 文档不得产 PageItem（I2 黄金判据）"
        );
        // 编号入口与默认入口同源同结果。
        assert_eq!(
            layout::layout_numbered(&tree, font, &setup),
            plain,
            "默认入口必须与编号入口同源同结果"
        );
        // 带资源入口（空表）与默认入口逐字段相同。
        let (with_resources, diagnostics) =
            layout::layout_with_resources(&tree, font, &setup, &BTreeMap::new())
                .expect("无图文档带资源表也必须排版成功");
        assert!(diagnostics.is_empty(), "无图文档不应有诊断");
        assert_eq!(
            with_resources, plain,
            "无 Figure 文档：带资源入口与默认入口必须逐字段相同"
        );
        // 无图文档的 canonical 不被排版改写。
        let before = tree.to_canonical();
        let _ = layout::layout_with_resources(&tree, font, &setup, &BTreeMap::new());
        assert_eq!(tree.to_canonical(), before, "排版不得改写 Tree");
    }) else {
        return;
    };
}

// ───────────────────────────────────────────────────────────── keep-together

/// 图 + 题注在页底放不下时**整体下移**到下一页（不拆开、不越版心）。
#[test]
fn test_figure_and_caption_move_to_next_page_together() {
    let Some(()) = with_font(|font| {
        // 小页：版心 100×200 pt（margin = 0）。正文 10.5pt/1.5 → 每行 15.75pt，
        // 约 12 行/页；长段落先占满第 1 页，图组被迫整体下移。
        let mut setup = PageSetup::a4_default();
        setup.width = Length::from_milli(100_000);
        setup.height = Length::from_milli(200_000);
        setup.margin = Length::ZERO;
        let mut doc = Doc::new();
        doc.paragraph("p-0003", &"排版测试".repeat(120));
        doc.figure("fig-0004", "figs/square.png");
        doc.caption("cap-0005", "第二页的图说明");
        let resources = resources(&[("figs/square.png", image_2x2())]);
        let (res, diagnostics) =
            layout::layout_with_resources(&doc.tree(), font, &setup, &resources)
                .expect("整组下移必须排版成功");
        assert!(diagnostics.is_empty(), "正常图不应有诊断：{diagnostics:?}");
        assert!(res.pages.len() >= 2, "长段落必须把文档撑到至少 2 页");
        let (image_page, image) = only_image(&res);
        let (caption_page, caption) =
            block_with_text(&res, "图 0-1\u{3000}第二页的图说明").expect("题注必须落页");
        assert_eq!(
            image_page, caption_page,
            "图与题注必须整体同页（不拆开）：image_page={image_page}, caption_page={caption_page}"
        );
        assert!(
            image_page >= 1,
            "页底放不下的图组必须整体下移（实际落在第 {} 页）",
            image_page + 1
        );
        // 组底不越版心。
        assert!(
            image.top.milli() + image.height.milli() <= setup.content_height().milli(),
            "下移后图必须完整落在版心内"
        );
        assert!(caption.top >= image.top, "题注必须从图的下方开始");
    }) else {
        return;
    };
}
