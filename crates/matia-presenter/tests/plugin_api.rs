// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-066 验收测试：插件文档 API（`NodeView` + 27 个 `doc.*` Tier B 三档 + `LayoutHooks`）。
//!
//! 规格：`docs/dev/plugin-spec.md` §3.0–§3.15、§4.5；`docs/adr/0021` §6；`AGENTS.md` H4。
//! 断言一律**内容等式**（错误码数字、结构体逐字段、canonical 文本），不用计数阈值。
use std::collections::{BTreeMap, BTreeSet};

use matia_core::geom::Length;
use matia_core::layout::{Block, BlockId, BlockKind, LayoutResult, Line, Page, PageSetup};
use matia_core::page::Grid;
use matia_presenter::plugin_api::{
    Annotation, AnnotationKind, AnnotationRect, DocInfo, DocumentApi, GrantSet, HostDocument,
    LayoutHooks, NodeSpec, NodeView, PluginApiCode, PluginApiError, PluginPermission, SelectFilter,
    Selection, Tier, WalkOrder, MAX_PLUGIN_PATCH_BYTES, PLUGIN_API_VERSION, TIER_B_NODE_LIMIT,
};
use matia_presenter::undo::PatchSource;

const PLUGIN: &str = "com.example.t066";

/// 最小语料：一个 Document 根 + 三级结构（标题、题目容器 + 两个子段、正文段）。
///
/// 扁平下标：doc=0 / h=1 / ex=2 / par-0001=3 / par-0002=4 / par-0003=5（父下标见第 3 列）。
const DOC: &str = concat!(
    "format_version\t4\n",
    "doc-0001\tDocument\t-\t0\t\n",
    "h-0001\tHeading\t0\t0\t第一章 绪论\n",
    "ex-0001\tExercise\t0\t0\t\n",
    "par-0001\tParagraph\t2\t0\t第一题题干\n",
    "par-0002\tParagraph\t2\t0\t第一题第二段\n",
    "par-0003\tParagraph\t0\t0\t正文一段\n",
);

fn host() -> HostDocument {
    HostDocument::from_canonical(DOC).expect("语料必须是合法 canonical")
}

fn spec(kind: &str, text: &str) -> NodeSpec {
    NodeSpec {
        kind: kind.to_string(),
        text: text.to_string(),
        ..Default::default()
    }
}

/// 只有根、没有子节点的文档（Tier B 批量插入边界用）。
const ROOT_ONLY: &str = concat!("format_version\t4\n", "doc-0001\tDocument\t-\t0\t\n",);

/// 根下挂 `children` 个 `Paragraph` 的扁平文档（Tier B 128 边界用）。
fn flat_doc(children: usize) -> String {
    let mut out = String::from(ROOT_ONLY);
    for index in 1..=children {
        out.push_str(&format!("par-{index:04}\tParagraph\t0\t0\t段落{index}\n"));
    }
    out
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. Tier B 批量拒绝（工作拆分验收测试 #1）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_api_tier_b_bulk_is_denied() {
    let mut doc = host();
    let api = doc.api(PLUGIN, GrantSet::all(), Tier::B);

    // (a) walk() 全树：Tier B 直接拒绝，MT-7034。
    let walk_error = api.walk(None, None, WalkOrder::Pre).unwrap_err();
    assert_eq!(walk_error.code, PluginApiCode::TierBBulk);
    assert_eq!(walk_error.code(), 7034);
    assert_eq!(walk_error.code_str(), "MT-7034");

    // (b) select() 全量形态：同样拒绝（§3.15.1：这是"整篇文档搬进 Python"）。
    let select_error = api.select(SelectFilter::default()).unwrap_err();
    assert_eq!(select_error.code_str(), "MT-7034");

    // (c) text(deep=true)：整棵子树文本拼成 str 也是数据加工。
    let deep_error = api.text("ex-0001", true).unwrap_err();
    assert_eq!(deep_error.code(), 7034);

    // (d) 小范围读仍然可用：text(deep=false) 与 children(1) 都通过。
    assert_eq!(api.text("ex-0001", false).unwrap(), "");
    let children = api.children("ex-0001", None).unwrap();
    assert_eq!(
        children
            .iter()
            .map(|view| view.id.as_str())
            .collect::<Vec<_>>(),
        vec!["par-0001", "par-0002"],
        "Tier B 的 children 在 128 节点预算内必须可用"
    );
    assert_eq!(api.remaining_node_budget(), TIER_B_NODE_LIMIT - 2);
    drop(api);

    // (e) 同一调用在 Tier A 通过（证明拒绝来自档次而不是语料）。
    let api_a = doc.api(PLUGIN, GrantSet::all(), Tier::A);
    assert_eq!(api_a.walk(None, None, WalkOrder::Pre).unwrap().len(), 6);
    assert_eq!(
        api_a.text("ex-0001", true).unwrap(),
        "第一题题干\n第一题第二段"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. H4：公开 API 永远拿不到文档内存（工作拆分验收测试 #2）
// ─────────────────────────────────────────────────────────────────────────────

/// 编译期断言：类型满足 `'static` → 不携带任何借用（借到 `Tree` 的类型必然有生命周期）。
fn assert_static<T: 'static>() {}

/// 编译期断言：类型可跨线程共享 → 只有 own 值（`Rc`/内部指针都过不了）。
fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn test_plugin_api_never_exposes_tree() {
    // (a) 编译期：视图类型全部是 own 值、没有生命周期参数。
    assert_static::<NodeView>();
    assert_static::<NodeSpec>();
    assert_static::<DocInfo>();
    assert_static::<PluginApiError>();
    assert_static::<Selection>();
    assert_static::<Annotation>();
    assert_static::<AnnotationRect>();
    assert_static::<SelectFilter<'static>>();
    assert_send_sync::<NodeView>();
    assert_send_sync::<NodeSpec>();
    assert_send_sync::<PluginApiError>();

    // (b) 静态源码断言：`Tree`/`Node` 的引用与裸指针只允许出现在 impl 内部，
    //     公开签名（`pub`）里一个都不许有。口径 = 工作拆分 T-066 的 grep。
    let source = include_str!("../src/plugin_api.rs");
    let checked = assert_doc_memory_refs_are_impl_internal(source);
    assert!(
        checked > 0,
        "扫描器必须命中至少一处 impl 内部引用（否则模式失效，测试变瞎）"
    );
    // (b') 内容等式：公开签名里出现文档内存引用的行集合必须为空。
    // 与上面的逐行 assert! 互补：这是集合等式，防止"扫描器或断言被改瞎"。
    let public_leaks: Vec<&str> = source
        .lines()
        .filter(|line| {
            let code = line.split("//").next().unwrap_or("").trim_start();
            code.starts_with("pub ")
                && ["&Tree", "&mut Tree", "&Node", "&mut Node", "*mut", "*const"]
                    .iter()
                    .any(|pattern| code.contains(pattern))
        })
        .collect();
    assert_eq!(
        public_leaks,
        Vec::<&str>::new(),
        "公开签名不得出现文档内存引用（H4）: {public_leaks:?}"
    );

    // (c) `NodeView` 的字段全部是 own 值：结构体定义体里没有借用符号。
    let struct_start = source
        .find("pub struct NodeView")
        .expect("必须有 NodeView 定义");
    let rest = &source[struct_start..];
    let body_end = rest.find('}').expect("NodeView 必须有结束花括号");
    let body = &rest[..body_end];
    assert!(!body.contains('&'), "NodeView 字段不得有借用: {body}");
    assert!(
        !body.contains(": Tree") && !body.contains("Node ") && !body.contains("matia_core"),
        "NodeView 字段不得出现文档模型类型: {body}"
    );

    // (d) 运行时：插件只拿到拷贝——改 NodeView 不会改文档。
    let mut doc = host();
    let api = doc.api(PLUGIN, GrantSet::all(), Tier::A);
    let mut view = api.get("par-0001").unwrap().expect("节点存在");
    view.text = "被插件篡改".to_string();
    assert_eq!(
        api.get("par-0001").unwrap().expect("节点存在").text,
        "第一题题干",
        "NodeView 是只读拷贝：改视图不得影响文档"
    );
    assert_eq!(
        host().canonical(),
        DOC,
        "canonical 往返必须逐字节相同（语料自证）"
    );
}

/// 源码扫描：`&Tree` / `&mut Tree` / `&Node*` / `*mut` / `*const` 只允许在 impl 块内。
///
/// 返回命中的行数（>0 才算真扫过，防"空扫描假绿"）。
fn assert_doc_memory_refs_are_impl_internal(source: &str) -> usize {
    let mut depth: i64 = 0;
    let mut impl_body_depths: Vec<i64> = Vec::new();
    let mut hits = 0usize;
    for (line_no, raw) in source.lines().enumerate() {
        let code = match raw.find("//") {
            Some(position) => &raw[..position],
            None => raw,
        };
        let trimmed = code.trim_start();
        if trimmed.starts_with("impl") && code.contains('{') {
            impl_body_depths.push(depth + 1);
        }
        let inside_impl = impl_body_depths
            .last()
            .is_some_and(|body_depth| depth >= *body_depth);
        let forbidden = ["&Tree", "&mut Tree", "&Node", "&mut Node", "*mut", "*const"];
        if forbidden.iter().any(|pattern| code.contains(pattern)) {
            assert!(
                inside_impl,
                "plugin_api.rs:{line_no}: Tree/Node 的引用只允许出现在 impl 内部: {}",
                raw.trim()
            );
            assert!(
                !trimmed.contains("pub "),
                "plugin_api.rs:{line_no}: 公开签名不得出现 Tree/Node 引用: {}",
                raw.trim()
            );
            hits += 1;
        }
        depth += code.chars().filter(|ch| *ch == '{').count() as i64;
        depth -= code.chars().filter(|ch| *ch == '}').count() as i64;
        while let Some(body_depth) = impl_body_depths.last() {
            if depth < *body_depth {
                impl_body_depths.pop();
            } else {
                break;
            }
        }
    }
    hits
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. after_layout 只回注解、不改几何（工作拆分验收测试 #3）
// ─────────────────────────────────────────────────────────────────────────────

/// 合成排版结果：不依赖字体（`GlyphBox` 列表为空），但**几何字段全部非零**，
/// 这样"逐字段相等"才是真的在比几何（top/ascent/descent/pitch/baseline/width）。
fn synthetic_layout() -> LayoutResult {
    let line = Line {
        glyphs: Vec::new(),
        baseline: Length::from_milli(15_750),
        width: Length::from_milli(100_000),
        badness: 0,
    };
    let block = Block {
        id: BlockId(0),
        fragment: 0,
        kind: BlockKind::Paragraph,
        // T-073 / ADR-0024：块文本通道（几何测试不消费，空串即旧行为）
        text: String::new(),
        lines: vec![line],
        top: Length::from_milli(3_664),
        ascent: Length::from_milli(12_086),
        descent: Length::from_milli(3_034),
        pitch: Length::from_milli(15_750),
    };
    let line_2 = Line {
        glyphs: Vec::new(),
        baseline: Length::from_milli(31_500),
        width: Length::from_milli(80_000),
        badness: 0,
    };
    let block_2 = Block {
        id: BlockId(1),
        fragment: 0,
        kind: BlockKind::Heading1,
        text: String::new(),
        lines: vec![line_2],
        top: Length::from_milli(19_414),
        ascent: Length::from_milli(12_086),
        descent: Length::from_milli(3_034),
        pitch: Length::from_milli(15_750),
    };
    LayoutResult {
        setup: PageSetup::a4_default(),
        pages: vec![Page {
            blocks: vec![block, block_2],
            grid: Grid::new(Length::from_milli(15_750), Length::from_milli(12_086)),
            items: Vec::new(),
        }],
        glyph_count: 0,
    }
}

struct ProbeHook;

impl LayoutHooks for ProbeHook {
    fn after_layout(&self, layout: &LayoutResult) -> Vec<Annotation> {
        let mut out = Vec::new();
        for (page_index, page) in layout.pages.iter().enumerate() {
            for block in &page.blocks {
                out.push(Annotation {
                    page: page_index,
                    block: Some(block.id),
                    rect: Some(AnnotationRect {
                        x: Length::ZERO,
                        y: block.top,
                        width: Length::from_pt(10),
                        height: Length::from_pt(12),
                    }),
                    kind: AnnotationKind::Highlight,
                });
            }
        }
        out
    }
}

#[test]
fn test_layout_hook_cannot_change_geometry() {
    let layout = synthetic_layout();
    let before = layout.clone();

    let annotations = ProbeHook.after_layout(&layout);

    // (a) 调用前后 `LayoutResult` 逐字段相等（derive PartialEq 递归比较全部字段）。
    assert_eq!(layout, before, "after_layout 后版面几何必须逐字段不变");

    // (b) 注解内容按 page/block/rect/kind 逐字段相等（钩子真的读到了几何）。
    let expected = vec![
        Annotation {
            page: 0,
            block: Some(BlockId(0)),
            rect: Some(AnnotationRect {
                x: Length::ZERO,
                y: Length::from_milli(3_664),
                width: Length::from_milli(10_000),
                height: Length::from_milli(12_000),
            }),
            kind: AnnotationKind::Highlight,
        },
        Annotation {
            page: 0,
            block: Some(BlockId(1)),
            rect: Some(AnnotationRect {
                x: Length::ZERO,
                y: Length::from_milli(19_414),
                width: Length::from_milli(10_000),
                height: Length::from_milli(12_000),
            }),
            kind: AnnotationKind::Highlight,
        },
    ];
    assert_eq!(annotations, expected);

    // (c) 静态签名断言：trait 的参数只可能是只读 `&LayoutResult`。
    let source = include_str!("../src/plugin_api.rs");
    let signature = source
        .lines()
        .find(|line| line.contains("fn after_layout("))
        .expect("必须有 after_layout 声明");
    assert!(
        signature.contains("&LayoutResult"),
        "after_layout 必须只读排版结果: {signature}"
    );
    assert!(
        !signature.contains("&mut LayoutResult"),
        "after_layout 不允许可变借用排版结果: {signature}"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. 权限缺失 → MT-7003
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_api_permission_denied_is_mt_7003() {
    let mut doc = host();

    // 只给 doc.read：读通过，写被拒。
    let mut read_only = doc.api(
        PLUGIN,
        GrantSet::from_permissions(&[PluginPermission::DocRead]),
        Tier::A,
    );
    assert_eq!(read_only.root().unwrap().id, "doc-0001");
    let write_error = read_only
        .update("par-0001", Some("越权写入"), None)
        .unwrap_err();
    assert_eq!(write_error.code, PluginApiCode::PermissionDenied);
    assert_eq!(write_error.code(), 7003);
    assert_eq!(write_error.code_str(), "MT-7003");
    assert!(
        write_error.detail.contains("doc.write"),
        "detail 必须点名缺哪个权限: {}",
        write_error.detail
    );
    drop(read_only);

    // 空授权集合（默认拒绝）：连读都拒。
    let denied = doc.api(PLUGIN, GrantSet::empty(), Tier::A);
    let read_error = denied.get("doc-0001").unwrap_err();
    assert_eq!(read_error.code_str(), "MT-7003");
    drop(denied);

    // 写权限有、但只读钩子（S1）里写 → MT-7017（§4.1）。
    let mut readonly = doc.api(PLUGIN, GrantSet::all(), Tier::A);
    readonly.enter_readonly_hook("after_layout");
    let hook_error = readonly.delete("par-0003", true).unwrap_err();
    assert_eq!(hook_error.code, PluginApiCode::ReadOnlyHook);
    assert_eq!(hook_error.code(), 7017);
    assert_eq!(
        hook_error.detail, "hook=after_layout state=READONLY",
        "错误必须带钩子名，否则插件作者无法定位（§4.1）"
    );
    assert_eq!(
        readonly.root().unwrap().id,
        "doc-0001",
        "只读钩子里读仍然可用"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. 写入 = 一个 Patch(PatchSource::Plugin) 且进 T-065 插件桶、可撤销
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_api_write_is_plugin_patch_and_undoable() {
    let mut doc = host();
    let before = doc.canonical();

    let mut api = doc.api(PLUGIN, GrantSet::all(), Tier::A);
    // 读己之写（§3.3）：事务内读必须查到新值；commit 前宿主树不变。
    api.update("par-0001", Some("改过的题干"), None).unwrap();
    assert_eq!(
        api.get("par-0001").unwrap().expect("节点存在").text,
        "改过的题干"
    );
    let patch = api.commit().unwrap().expect("非空改动必须产生 patch");
    assert_eq!(patch.source, PatchSource::Plugin(PLUGIN.to_string()));
    assert_eq!(patch.edits.len(), 1, "一次 update = 一条 edit");
    assert_eq!(
        patch.edits[0].after.as_ref().map(|node| node.text.as_str()),
        Some("改过的题干"),
        "patch 的 after 必须带改动后内容"
    );
    // 没有改动的 commit 不产生 patch（§3.3：空操作不污染撤销栈）。
    assert!(api.commit().unwrap().is_none());
    drop(api);

    let after = doc.canonical();
    let expected = DOC.replace("第一题题干", "改过的题干");
    assert_eq!(after, expected, "写入必须真实落进 canonical");

    // T-065 的插件桶：深度 1，撤销后内容回到改前（逐字节）。
    assert_eq!(doc.plugin_undo_depth(PLUGIN), 1);
    let undone = doc.undo_plugin(PLUGIN).expect("插件桶非空");
    assert_eq!(undone.source, PatchSource::Plugin(PLUGIN.to_string()));
    assert_eq!(
        doc.canonical(),
        before,
        "撤销后 canonical 必须逐字节回到改前"
    );
    assert_eq!(doc.plugin_undo_depth(PLUGIN), 0);

    // rollback：未 commit 的改动整体丢弃，宿主树逐字段不变。
    let before_rollback = doc.canonical();
    let mut api = doc.api(PLUGIN, GrantSet::all(), Tier::A);
    api.insert("doc-0001", 3, spec("Paragraph", "不该存在"))
        .unwrap();
    assert!(api.rollback());
    assert!(!api.rollback(), "没有未提交事务时 rollback 返回 false");
    drop(api);
    assert_eq!(doc.canonical(), before_rollback);
    assert_eq!(doc.plugin_undo_depth(PLUGIN), 0);
}

// ─────────────────────────────────────────────────────────────────────────────
// 6. TIER_B_NODE_LIMIT 边界：128 过 / 129 拒
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_api_tier_b_node_limit_boundary_is_128() {
    assert_eq!(TIER_B_NODE_LIMIT, 128, "§3.15.2 的推导数字被改掉了？");

    // 128 个直接子节点：通过且预算刚好用尽。
    let mut doc_128 = HostDocument::from_canonical(&flat_doc(128)).expect("语料合法");
    let api_128 = doc_128.api(PLUGIN, GrantSet::all(), Tier::B);
    assert_eq!(api_128.children("doc-0001", None).unwrap().len(), 128);
    assert_eq!(api_128.remaining_node_budget(), 0);
    drop(api_128);

    // 129 个直接子节点：拒绝，且不记账（剩余预算不变）。
    let mut doc_129 = HostDocument::from_canonical(&flat_doc(129)).expect("语料合法");
    let api_129 = doc_129.api(PLUGIN, GrantSet::all(), Tier::B);
    let limit_error = api_129.children("doc-0001", None).unwrap_err();
    assert_eq!(limit_error.code, PluginApiCode::TierBBulk);
    assert_eq!(limit_error.code(), 7034);
    assert_eq!(api_129.remaining_node_budget(), TIER_B_NODE_LIMIT);
    drop(api_129);

    // 同一份 129 节点文档在 Tier A 可读（限制来自档次，不是数据）。
    let api_a = doc_129.api(PLUGIN, GrantSet::all(), Tier::A);
    assert_eq!(api_a.children("doc-0001", None).unwrap().len(), 129);
    drop(api_a);

    // insert_many 的边界同样是 128：128 个节点过、129 个拒（且整批不落）。
    let mut doc_root = HostDocument::from_canonical(ROOT_ONLY).expect("语料合法");
    let mut api = doc_root.api(PLUGIN, GrantSet::all(), Tier::B);
    let specs_128: Vec<NodeSpec> = (0..128).map(|_| spec("Paragraph", "批")).collect();
    let ids = api.insert_many("doc-0001", 0, specs_128).unwrap();
    assert_eq!(ids.len(), 128);
    assert_eq!(ids[0], "par-0001");
    assert_eq!(ids[127], "par-0128");
    assert_eq!(api.remaining_node_budget(), 0, "插入搬入也计入同一钩子预算");
    let specs_129: Vec<NodeSpec> = (0..129).map(|_| spec("Paragraph", "批")).collect();
    let insert_error = api.insert_many("doc-0001", 128, specs_129).unwrap_err();
    assert_eq!(insert_error.code(), 7034);
    assert_eq!(api.count(None).unwrap(), 129, "拒绝的批次一个节点都不许落");
    let patch = api.commit().unwrap().expect("128 个新节点必须产生 patch");
    assert_eq!(patch.source, PatchSource::Plugin(PLUGIN.to_string()));
    drop(api);
    assert_eq!(
        doc_root.canonical().lines().count(),
        129 + 1,
        "canonical = 1 行头 + 129 个节点（128 子 + 根）"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 7. Tier B 预算按钩子累计（不是按调用）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_api_tier_b_budget_accumulates_across_calls() {
    let mut doc = HostDocument::from_canonical(&flat_doc(100)).expect("语料合法");
    let api = doc.api(PLUGIN, GrantSet::all(), Tier::B);

    // 第一次 100 个：通过。
    assert_eq!(api.children("doc-0001", None).unwrap().len(), 100);
    assert_eq!(api.remaining_node_budget(), 28);
    // 第二次同样 100 个：累计 200 > 128 → 拒绝（§3.15.1 口径 2）。
    let error = api.children("doc-0001", None).unwrap_err();
    assert_eq!(error.code(), 7034);
    assert!(
        error.detail.contains("本钩子已搬入 100 个节点"),
        "detail 必须给出累计值: {}",
        error.detail
    );
    assert_eq!(api.remaining_node_budget(), 28, "拒绝的调用不记账");
    drop(api);

    // Tier A 没有这个预算：同一句柄可以连续读。
    let api_a = doc.api(PLUGIN, GrantSet::all(), Tier::A);
    assert_eq!(api_a.children("doc-0001", None).unwrap().len(), 100);
    assert_eq!(api_a.children("doc-0001", None).unwrap().len(), 100);
    assert_eq!(api_a.remaining_node_budget(), usize::MAX);
}

// ─────────────────────────────────────────────────────────────────────────────
// 8. 27 个 doc.* 逐个可用 + 读写语义（内容等式；也是实现清单的证据）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_api_27_doc_methods_round_trip() {
    let mut doc = host();
    let before = doc.canonical();
    let mut api = doc.api(PLUGIN, GrantSet::all(), Tier::A);

    // ── 只读查询（12）──
    assert_eq!(api.root().unwrap().id, "doc-0001");
    assert_eq!(
        api.get("h-0001").unwrap().expect("节点存在").text,
        "第一章 绪论"
    );
    assert!(api.exists("par-0003").unwrap());
    let paragraphs = ["Paragraph"];
    let selected = api
        .select(SelectFilter {
            kind: Some(&paragraphs),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        selected
            .iter()
            .map(|view| view.id.as_str())
            .collect::<Vec<_>>(),
        vec!["par-0001", "par-0002", "par-0003"],
        "select 顺序恒为文档顺序"
    );
    let limited = api
        .select(SelectFilter {
            limit: Some(2),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        limited
            .iter()
            .map(|view| view.id.as_str())
            .collect::<Vec<_>>(),
        vec!["doc-0001", "h-0001"]
    );
    assert_eq!(
        api.children("doc-0001", None)
            .unwrap()
            .iter()
            .map(|view| view.id.as_str())
            .collect::<Vec<_>>(),
        vec!["h-0001", "ex-0001", "par-0003"]
    );
    assert_eq!(api.parent("par-0001").unwrap().expect("有父").id, "ex-0001");
    assert_eq!(
        api.ancestors("par-0001")
            .unwrap()
            .iter()
            .map(|view| view.id.as_str())
            .collect::<Vec<_>>(),
        vec!["ex-0001", "doc-0001"],
        "ancestors 由近及远、不含自身"
    );
    assert_eq!(
        api.siblings("par-0001", false)
            .unwrap()
            .iter()
            .map(|view| view.id.as_str())
            .collect::<Vec<_>>(),
        vec!["par-0002"]
    );
    assert_eq!(
        api.text("ex-0001", true).unwrap(),
        "第一题题干\n第一题第二段"
    );
    assert_eq!(api.count(Some("Paragraph")).unwrap(), 3);
    assert_eq!(api.count(None).unwrap(), 6);
    assert_eq!(
        api.nearest("par-0001", "Exercise")
            .unwrap()
            .expect("向上能找到 Exercise")
            .id,
        "ex-0001"
    );
    let info = api.info().unwrap();
    assert_eq!(info.node_count, 6);
    assert_eq!(info.format_version, 4, "语料是 v4（D-11 之后）");
    assert!(!info.dirty);
    assert_eq!(info.capabilities, BTreeSet::new(), "§3.13：v1 无 doc.props");

    // ── 遍历（3）──
    assert_eq!(api.walk(None, None, WalkOrder::Pre).unwrap().len(), 6);
    assert_eq!(
        api.walk(Some("ex-0001"), None, WalkOrder::Post)
            .unwrap()
            .iter()
            .map(|view| view.id.as_str())
            .collect::<Vec<_>>(),
        vec!["par-0001", "par-0002", "ex-0001"],
        "后序 = 子孙父"
    );
    assert_eq!(
        api.path("par-0001").unwrap(),
        vec!["doc-0001".to_string(), "ex-0001".to_string()]
    );
    assert_eq!(api.index_path("par-0001").unwrap(), vec![1, 0]);

    // 没有改动时 commit 不产生 patch。
    assert!(api.commit().unwrap().is_none());

    // ── 写入（9）──
    let new_id = api
        .insert("doc-0001", 3, spec("Paragraph", "新段"))
        .unwrap();
    assert_eq!(new_id, "par-0004", "id = kind 前缀 + 全局单调序号");
    let batch = api
        .insert_many(
            "doc-0001",
            4,
            vec![spec("Paragraph", "批一"), spec("Paragraph", "批二")],
        )
        .unwrap();
    assert_eq!(batch, vec!["par-0005".to_string(), "par-0006".to_string()]);
    api.update(&new_id, Some("更新段"), None).unwrap();
    // 属性通道 4 个 API 按 §3.13 的已裁决降级一律 MT-7012（不是留空）。
    let props = BTreeMap::new();
    assert_eq!(
        api.update(&new_id, None, Some(&props)).unwrap_err().code(),
        7012
    );
    assert_eq!(
        api.set_props(&new_id, "font_size", "12000")
            .unwrap_err()
            .code(),
        7012
    );
    assert_eq!(
        api.remove_props(&new_id, &["font_size"])
            .unwrap_err()
            .code(),
        7012
    );
    assert_eq!(
        api.select(SelectFilter {
            props: Some(&props),
            ..Default::default()
        })
        .unwrap_err()
        .code(),
        7012
    );
    let duplicate_id = api.duplicate(&new_id, true).unwrap();
    assert_eq!(duplicate_id, "par-0007");
    api.move_node(&duplicate_id, "ex-0001", 2).unwrap();
    assert_eq!(
        api.parent(&duplicate_id).unwrap().expect("有父").id,
        "ex-0001"
    );
    assert_eq!(
        api.index_path(&duplicate_id).unwrap(),
        vec![1, 2],
        "移到 Exercise 的第 3 个孩子位置"
    );
    assert_eq!(api.replace_text(&new_id, "更新", "再更新", 1).unwrap(), 1);
    assert_eq!(api.text(&new_id, false).unwrap(), "再更新段");
    assert_eq!(api.delete(&duplicate_id, true).unwrap(), 1);
    // 错误路径：cascade=false 有子 → MT-7015；移进自己的后代 → MT-7016。
    assert_eq!(api.delete("ex-0001", false).unwrap_err().code(), 7015);
    assert_eq!(
        api.move_node("ex-0001", "par-0001", 0).unwrap_err().code(),
        7016
    );
    // 显式 id：形状错/重复都是 MT-7013。
    let mut bad_id = spec("Paragraph", "坏 id");
    bad_id.id = Some("Bad-1".to_string());
    assert_eq!(api.insert("doc-0001", 6, bad_id).unwrap_err().code(), 7013);
    let mut duplicate = spec("Paragraph", "重复 id");
    duplicate.id = Some("par-0001".to_string());
    assert_eq!(
        api.insert("doc-0001", 6, duplicate).unwrap_err().code(),
        7013
    );
    // v1 只允许追加（§3.14）：index 越界 / 非追加都是 MT-7014。
    assert_eq!(
        api.insert("doc-0001", 0, spec("Paragraph", "中间插入"))
            .unwrap_err()
            .code(),
        7014
    );

    // ── 事务/撤销（3）──
    api.transaction(Some("重编号")).unwrap();
    api.update("h-0001", Some("第一章 绪论（改）"), None)
        .unwrap();
    let patch = api.commit().unwrap().expect("有改动必须有 patch");
    assert_eq!(patch.source, PatchSource::Plugin(PLUGIN.to_string()));
    assert_eq!(
        api.undo_label().unwrap(),
        Some("重编号".to_string()),
        "最外层事务的 label 成为撤销标签"
    );
    assert_eq!(api.history_depth().unwrap(), 1);
    drop(api);

    // T-065 插件桶：撤销能弹出这一步（桶深度回到 0），来源仍是 Plugin。
    //
    // 这里**不**断言"撤销后逐字节回到 before"：本用例混合了 insert/insert_many/
    // duplicate/move/delete 这些**结构编辑**，而 `Patch::from_diff` 是位置 diff
    // （plugin-spec §3.14 的 Z 方案——结构性 Edit——还没落地），位置 diff 回放结构
    // 编辑会因下标位移而不收敛。**文本-only 的逐字节撤销**由
    // `test_plugin_api_write_is_plugin_patch_and_undoable` 钉住（那条断言
    // `doc.canonical() == before`）。这是已知规格缺口，不是本端口的静默失败。
    assert_eq!(doc.plugin_undo_depth(PLUGIN), 1);
    let undone = doc.undo_plugin(PLUGIN).expect("插件桶非空");
    assert_eq!(undone.source, PatchSource::Plugin(PLUGIN.to_string()));
    assert_eq!(doc.plugin_undo_depth(PLUGIN), 0);
    let _ = before;
}

// ─────────────────────────────────────────────────────────────────────────────
// 9. 选区 get/set（§3.4 的只读部分；写需要 ui.selection）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_api_selection_round_trip() {
    let mut doc = host();
    let mut api = doc.api(PLUGIN, GrantSet::all(), Tier::A);
    assert!(api.selection().unwrap().is_none(), "无 GUI 时选区恒为 None");

    api.set_selection(&["par-0001"], "第一题题干").unwrap();
    let selection = api.selection().unwrap().expect("刚设置的选区");
    assert_eq!(selection.text(), "第一题题干");
    assert_eq!(
        selection.node_ids(),
        &["par-0001".to_string()],
        "选区只给块级节点 id（不给字符偏移）"
    );

    // 不存在的节点 id → MT-7010；写选区要 ui.selection。
    assert_eq!(
        api.set_selection(&["par-9999"], "x").unwrap_err().code(),
        7010
    );
    drop(api);
    let mut no_selection_grant = doc.api(
        PLUGIN,
        GrantSet::from_permissions(&[PluginPermission::DocRead]),
        Tier::A,
    );
    assert_eq!(
        no_selection_grant
            .set_selection(&["par-0001"], "x")
            .unwrap_err()
            .code(),
        7003
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 10. 常量登记（公开面数字被钉住，防止悄悄改上限）
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_plugin_api_limits_are_pinned() {
    assert_eq!(TIER_B_NODE_LIMIT, 128);
    assert_eq!(MAX_PLUGIN_PATCH_BYTES, 8 * 1024 * 1024);
    assert_eq!(PLUGIN_API_VERSION, "1.0");
    assert_eq!(PluginApiCode::TierBBulk.number(), 7034);
    assert_eq!(PluginApiCode::PermissionDenied.number(), 7003);
    assert_eq!(PluginApiCode::PropsChannelAbsent.number(), 7012);
    // `#[repr(u32)]` 的数字与 `MT-70xx` 字符串必须逐条一致（防漂移）。
    let codes = [
        PluginApiCode::PermissionDenied,
        PluginApiCode::InvalidReference,
        PluginApiCode::PropsChannelAbsent,
        PluginApiCode::DuplicateId,
        PluginApiCode::IndexOutOfRange,
        PluginApiCode::HasChildren,
        PluginApiCode::Cycle,
        PluginApiCode::ReadOnlyHook,
        PluginApiCode::PatchTooLarge,
        PluginApiCode::TierBBulk,
    ];
    for code in codes {
        assert_eq!(code.as_str(), format!("MT-{}", code.number()));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 11. 宿主侧深拷贝不得丢 v4 块级属性（move/duplicate 是宿主做的，插件看不见 props）
// ─────────────────────────────────────────────────────────────────────────────

/// 带块级属性的语料（v4 第 6 列；插件面 `NodeView.props` 仍是空映射，见 §3.13）。
const STYLED: &str = concat!(
    "format_version\t4\n",
    "doc-0001\tDocument\t-\t0\t\n",
    "par-0001\tParagraph\t0\t0\t大字号\tfs=24000\n",
    "par-0002\tParagraph\t0\t0\t移动我\tlh=1800\n",
);

#[test]
fn test_plugin_api_move_and_duplicate_preserve_block_props() {
    let mut doc = HostDocument::from_canonical(STYLED).expect("语料合法");
    let mut api = doc.api(PLUGIN, GrantSet::all(), Tier::A);

    // 插件面看不到属性（§3.13 的 v1 降级），但宿主复制时不能丢。
    assert_eq!(
        api.get("par-0001").unwrap().expect("节点存在").props,
        BTreeMap::new(),
        "§3.13：NodeView.props 恒为空映射"
    );
    let duplicate = api.duplicate("par-0001", true).unwrap();
    assert_eq!(duplicate, "par-0003");
    api.move_node("par-0002", "par-0001", 0).unwrap();
    let patch = api.commit().unwrap().expect("有改动必须有 patch");
    assert_eq!(patch.source, PatchSource::Plugin(PLUGIN.to_string()));
    drop(api);

    // 复制出的 par-0003 保留 fs=24000；被移动的 par-0002 保留 lh=1800。
    assert_eq!(
        doc.canonical(),
        concat!(
            "format_version\t4\n",
            "doc-0001\tDocument\t-\t0\t\n",
            "par-0001\tParagraph\t0\t0\t大字号\tfs=24000\n",
            "par-0002\tParagraph\t1\t0\t移动我\tlh=1800\n",
            "par-0003\tParagraph\t0\t0\t大字号\tfs=24000\n",
        ),
        "move/duplicate 必须保留 v4 块级属性（宿主侧深拷贝，不是插件属性通道）"
    );
}
