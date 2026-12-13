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
use matia_core::doc::resources::{decode_resources, ResourceIssue, ResourceMap};
use matia_core::doc::{Node, Tree};
use matia_core::edit::layout_cache::{DirtySet, LayoutCache, ReflowStats};
use matia_core::facade::{DocumentCodec, LayoutEngine};
use matia_core::geom::Length;
use matia_core::layout::{
    Block, FurnitureOpts, LayoutDiagnostic, LayoutOptions, LayoutResult, Line, PageSetup,
};
use matia_core::raster::{GlyphCache, RasterImage, RasterRect, Renderer};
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

/// 一页的**脏矩形**（局部重绘用）：页号 + L1 版心坐标系下的矩形（1/1000 pt）。
///
/// `x` 恒为 `-margin`、`width` 恒为页面宽：行级重绘在横向上整宽覆盖，避免字形
/// 左右越界（斜体/悬垂）与"行末半个字"的裁剪问题；面积占比只由纵向行带决定。
/// 由 [`ShellEngine::dirty_pages`] / [`ShellEngine::dirty_rect_on_page`] 只读暴露。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DirtyPage {
    /// 页下标（0 基）
    pub(crate) page: usize,
    /// 左边界（L1，1/1000 pt；恒为 `-margin`）
    pub(crate) x: Length,
    /// 上边界（L1，1/1000 pt）
    pub(crate) y: Length,
    /// 宽（L1，1/1000 pt；恒为页面宽）
    pub(crate) width: Length,
    /// 高（L1，1/1000 pt）
    pub(crate) height: Length,
}

/// 启动时对**崩溃恢复 journal** 的判定结果（R-50②）。
///
/// journal 是文档同目录的隐藏文件 `.<文件名>.matia-journal`，内容是一个**完整 `.mta`
/// 容器**（只有 `manifest.json` + `content.canonical` 两个必需条目）：复用 core
/// `save_book` 的原子写盘（临时文件 → fsync → rename），所以"写盘中断不产生半截 journal"
/// 与正式保存是同一套保证；恢复侧也能用本仓唯一解码器校验，坏文件不会当成内容。
///
/// 为什么存完整容器而不是裸 canonical：容器自描述（magic + CRC），坏/截断能明确判出来；
/// 恢复逻辑只需读 `content.canonical`，不需要重建 manifest/资源（编辑改的是树，
/// manifest 与 `resources/**` 打开时就已读进内存，恢复后原文件仍是它们的所有者）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum JournalState {
    /// 没有 journal（或文档没有可写路径：内存文档不写 journal）。
    None,
    /// 有 journal 且比原文件新 → 可恢复。
    Recoverable {
        /// journal 路径（状态栏/对话框展示与"丢弃"用）。
        path: std::path::PathBuf,
    },
    /// 有 journal 但已无需恢复（内容与当前树一致，或比原文件旧）→ 安全忽略。
    Stale {
        /// journal 路径（决定是否清理）。
        path: std::path::PathBuf,
        /// 忽略原因（状态栏诊断用，明确、不静默）。
        reason: String,
    },
    /// journal 损坏（读不出/解不开/不是合法 canonical）→ **忽略并诊断，原文件不动**。
    Corrupt {
        /// journal 路径（留给人工排查，不删）。
        path: std::path::PathBuf,
        /// 损坏原因（状态栏诊断用）。
        reason: String,
    },
}

/// 壳层的引擎句柄：持有文档、字体、当前页面设置与排版结果。
pub(crate) struct ShellEngine {
    doc: MtaDoc,
    /// **打开时/上次成功保存时**的 `content.canonical` 字节（R-50④ 一致性基线）。
    ///
    /// 用途：保存时判断"打开后树是否真的改过"。改过 → 容器里从原文件透传的
    /// `content.json` 一定与新的 canonical 不一致（引擎不重写 JSON 形态），
    /// [`ShellEngine::save_to`] 会删掉它并在诊断里说明（见 `matia_core::mtafile`
    /// 的模块文档）。守恒真值只有一份：每次成功保存后更新为本 tree 的序列化。
    baseline_canonical: Vec<u8>,
    /// `.mta` 里 `resources/**` 解码出的图像资源表（V-1 图的生产接线）。
    ///
    /// `new` 打开文档时从 `doc.path` 读容器建表；编辑/增量重排路径不重建它
    /// （资源表属于文档内容，改文字不会改图）。空表 = 无图文档，排版走旧路径，
    /// 结果与改前逐字段相同。
    resources: ResourceMap,
    /// 是否启用页眉页脚（`ui.conf` 的 `headers=1`；默认 `false` = 与改前逐字段相同）。
    ///
    /// 由 [`ShellEngine::set_headers`] 在打开文档时按配置置位。`true` 时排版走
    /// [`matia_core::layout::layout_with_options`]（与图资源表**同一入口**），
    /// `Page.items` 追加 [`matia_core::layout::PageItem::Furniture`]
    /// （页眉页脚不占版心高、不改分页；含图文档同样生效）。
    headers: bool,
    /// 打开容器时 [`decode_resources`] 的非致命诊断（V-2 GUI 诊断通道的输入之一）。
    ///
    /// 坏图/超限只跳过并在这里留一条，不阻断打开；`diagnostics_summary` 把它们
    /// 点名到状态栏（"哪张图 + MT-xxxx"），而不是让用户拿到一份"图悄悄没了"的文档。
    resource_issues: Vec<ResourceIssue>,
    /// 最近一次排版的布局诊断（缺图 / 图超高 / 悬空引用；V-2 GUI 诊断通道的输入之一）。
    ///
    /// 由统一入口 [`matia_core::layout::layout_with_options`] 返回；默认
    /// 缓存路径不产诊断（再排一遍会让打开耗时翻倍），改由
    /// [`ShellEngine::default_layout_diagnostics`] 用同一判据补缺图/引用/不支持节点。
    layout_diagnostics: Vec<LayoutDiagnostic>,
    /// 最近一次诊断的**结构化快照**（R-48）：状态栏摘要与「文档诊断」窗口共用的数据源。
    ///
    /// 由 [`ShellEngine::set_layout_diagnostics`] 在每次排版/缓存复用后刷新。R-54 起本字段
    /// **降为私有**：展示层只能经登记 API [`ShellEngine::recent_diagnostics`] 只读快照，
    /// 写入仍只有 `set_layout_diagnostics` 一条路——两条展示路径看到的永远是同一份
    /// "最近一次诊断"，也不会有人绕过统一落点直接改条目。
    recent_diagnostics: Vec<DiagnosticEntry>,
    /// 最近一次诊断是否**沿用缓存**（R-48："缓存结果"标注的唯一真值）。
    ///
    /// 只有含图/开页眉页脚的文档走增量重排时才会为 `true`：那次编辑没有重建流，
    /// `layout_diagnostics` 仍是上一次全量建流的产物（文本块编辑不改变诊断来源）。
    /// 其余路径（打开/全量/默认缓存路径重算）都是新鲜诊断 → `false`。
    pub(crate) diagnostics_cached: bool,
    font_bytes: Vec<u8>,
    font_path: String,
    font_name: String,
    /// 正在生效的页面设置（`res.setup` 的同一份）
    setup: PageSetup,
    /// R4 面板编辑中的草稿；点「重新排版」才生效
    draft: PageSetup,
    /// 当前排版结果
    res: LayoutResult,
    /// 上一次排版耗时（ms）
    layout_ms: u64,
    /// **会话级增量重排缓存**（T-E7）：整形器与 shaping 缓存只建一次。
    /// `None` = 不可用（字体解析失败等）→ 编辑路径回退全量 [`ShellEngine::relayout`]。
    cache: Option<LayoutCache>,
    /// 最近一次增量重排的诊断（重建块数/收敛点/是否升级），供状态栏与测试读。
    last_reflow: Option<ReflowStats>,
    /// 最近一次增量重排的**变化页与脏矩形**（局部重绘的输入）。
    ///
    /// `None` = 没有局部信息（首次打开/全量重排/升级/页数或块集合变化）→ 壳层必须
    /// 整页重光栅化；`Some(vec![])` = 文档变了但没有任何页的可见像素变化。
    last_dirty: Option<Vec<DirtyPage>>,
    /// **会话级字形位图缓存**：整页/局部光栅化共用同一份，跨帧、跨编辑复用。
    ///
    /// 这是"改 1 字只重画一行"在时间上成立的关键：字形位图只由 `(gid, 字号, scale)`
    /// 决定，编辑后局部重绘通常只需要栅格化 1–2 个新字形（其余全部命中）。
    /// `RefCell` 是因为 `rasterize` 的既有签名是 `&self`（只读承诺不变）。
    glyph_cache: std::cell::RefCell<GlyphCache>,
}

impl ShellEngine {
    /// 打开后的第一次排版。
    ///
    /// V-1 图的生产接线：先从 `doc.path` 读回容器字节建图像资源表（`resources/**`），
    /// 再交给 [`ShellEngine::new_with_resources`]。读不到文件（内存文档/已删除路径）
    /// 时退化为空表——与改前行为相同；真正的容器错误由 `mtafile::open` 在更早的
    /// 步骤报 `MT-1001`/`MT-1005`。
    pub(crate) fn new(doc: MtaDoc, font_bytes: Vec<u8>, font_path: String) -> Result<Self, String> {
        // V-2：`decode_resources` 的 issue 也一并收下（坏图/超限要在状态栏点名），
        // 不再只取资源表、把诊断丢掉。
        let (resources, resource_issues) = match std::fs::read(&doc.path) {
            Ok(bytes) => decode_resources(&bytes),
            Err(_) => (ResourceMap::new(), Vec::new()),
        };
        Self::new_with_resources_and_issues(doc, font_bytes, font_path, resources, resource_issues)
    }

    /// 首次排版的实体（资源表由调用方给）：生产路径经 [`ShellEngine::new`]，
    /// 测试可直接注入资源表，不必先造一个 `.mta` 文件。
    ///
    /// - 资源表**为空**：走既有 `LayoutCache` 全量路径（与改前逐字段相同，编辑可增量）；
    /// - 资源表**非空**：走统一入口 [`matia_core::layout::layout_with_options`]，并把
    ///   `LayoutCache` 置 `None`——缓存入口不认识资源表/页眉页脚，若让它接手会静默排丢；
    ///   代价是含图文档的编辑路径回退全量重排（正确性优先，增量优化留给后续任务）。
    #[cfg(test)]
    fn new_with_resources(
        doc: MtaDoc,
        font_bytes: Vec<u8>,
        font_path: String,
        resources: ResourceMap,
    ) -> Result<Self, String> {
        Self::new_with_resources_and_issues(doc, font_bytes, font_path, resources, Vec::new())
    }

    /// [`ShellEngine::new_with_resources`] 的完整版：额外接收容器解码的非致命诊断。
    fn new_with_resources_and_issues(
        doc: MtaDoc,
        font_bytes: Vec<u8>,
        font_path: String,
        resources: ResourceMap,
        resource_issues: Vec<ResourceIssue>,
    ) -> Result<Self, String> {
        let setup = PageSetup::a4_default();
        let font_name = std::path::Path::new(&font_path)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| font_path.clone());
        // 一致性基线必须在 `doc` 被搬进结构体之前取（R-50④）。
        let baseline_canonical = doc.tree.to_canonical().into_bytes();
        let mut me = Self {
            doc,
            baseline_canonical,
            resources,
            headers: false,
            resource_issues,
            layout_diagnostics: Vec::new(),
            recent_diagnostics: Vec::new(),
            diagnostics_cached: false,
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
            cache: None,
            last_reflow: None,
            last_dirty: None,
            glyph_cache: std::cell::RefCell::new(GlyphCache::default()),
        };
        let t0 = std::time::Instant::now();
        // 首次全量：优先用 `LayoutCache` 建（一次排版就留下整形器与全部中间物）。
        // **R-41③ 起含图 / 开页眉页脚文档也走这条**：缓存的建流入口接资源表、
        // 落页后附页眉页脚，于是编辑路径能走增量；结果与 `layout_with_options`
        // 逐字段相同（`test_incremental_with_figure_matches_full` 等测试钉着）。
        let options_active = me.uses_layout_options();
        match me.rebuild_cache() {
            Ok(()) => {
                if options_active {
                    // 诊断来自同一次建流（缺图/图超高/交叉引用与 `layout_with_options`
                    // 同源），不重排一遍。
                    let diagnostics = me
                        .cache
                        .as_ref()
                        .map(|cache| cache.diagnostics().to_vec())
                        .unwrap_or_default();
                    me.set_layout_diagnostics(diagnostics);
                    // 与 `relayout_with_options` 同一条 MT-2002 判据：有文字却 0 字形
                    // 不能交付白纸（默认路径无此检查，保持改前行为）。
                    let has_text = me
                        .doc
                        .tree
                        .nodes
                        .iter()
                        .any(|node| !node.text.trim().is_empty());
                    if has_text && me.res.glyph_count == 0 {
                        me.cache = None;
                        return Err("MT-2002 排版未产出任何字形（版心放不下一行，或字体缺字形）"
                            .to_string());
                    }
                } else {
                    // 缓存路径只给结果、不产诊断：用同一判据补缺图/引用/不支持节点
                    // （不重排，打开耗时不变）。
                    let diagnostics = me.default_layout_diagnostics();
                    me.set_layout_diagnostics(diagnostics);
                }
                me.layout_ms = t0.elapsed().as_millis() as u64;
            }
            Err(_) => {
                // 缓存建不起来（字体解析失败等）退回全量入口：两条路径产物逐字段相同。
                me.cache = None;
                me.relayout()?;
            }
        }
        // 诊断快照必须与持久字段对齐（R-48：缓存路径也能显示"最近一次诊断"）。
        me.refresh_diagnostics();
        Ok(me)
    }

    /// 换文档树（**编辑闭环的唯一树替换入口**，T-E6）。
    ///
    /// 编辑器是 `Tree` 的真值；壳在 `EditorOutcome.relayout == true` 时把它的树搬进来，
    /// 再调 [`ShellEngine::relayout`] 全量重排。为什么不暴露 `doc_mut()`：那会让壳能绕过
    /// `relayout` 改树，排版结果与树静默不一致（`res()` 是只读承诺）。
    ///
    /// **T-E7**：调用方在 `EditorOutcome.relayout` 后把编辑器树搬进来，然后走
    /// [`ShellEngine::relayout_dirty`]（增量）；增量不可用时它自动回退全量。
    pub(crate) fn set_tree(&mut self, tree: Tree) {
        self.doc.tree = tree;
    }

    /// 开关页眉页脚（`ui.conf` 的 `headers=1/0`）：状态变了才重排。
    ///
    /// 默认 `false`：不重排、结果与改前逐字段相同（"默认入口零行为变化"的壳层保证）。
    /// `MatiaApp` 在构造时按 `ui.conf` 调一次；**失败回滚开关**并返回错误——排版成功前
    /// `res` 不会被改，所以旧版面保留，开关与结果不会静默不一致。
    pub(crate) fn set_headers(&mut self, enabled: bool) -> Result<(), String> {
        if self.headers == enabled {
            return Ok(());
        }
        self.headers = enabled;
        if let Err(e) = self.relayout() {
            self.headers = !enabled;
            return Err(e);
        }
        Ok(())
    }

    /// 页眉页脚开关的当前值（测试断言 `ui.conf` → 引擎的接线）。
    pub(crate) fn headers(&self) -> bool {
        self.headers
    }

    /// 是否走统一入口的选项路径（含图或开页眉页脚）。
    ///
    /// R-41③ 之前它决定"禁用增量缓存"；现在只决定诊断口径与局部重绘（这两类文档的
    /// `Page.items` 变化无法用行级脏矩形表达 → 整页重绘），排版本身照样走缓存增量。
    fn uses_layout_options(&self) -> bool {
        !self.resources.is_empty() || self.headers
    }

    /// 当前生效的排版选项（`LayoutOptions` 借用 `self` 的字段）。
    ///
    /// 注意：只在"不又借 `self` 其他字段做可变操作"的地方调用；`relayout_dirty`
    /// 里需要同时可变借 `cache`，所以那边内联展开（字段级借用互不冲突）。
    fn layout_options(&self) -> LayoutOptions<'_> {
        LayoutOptions {
            resources: if self.resources.is_empty() {
                None
            } else {
                Some(&self.resources)
            },
            furniture: self.headers.then(|| FurnitureOpts {
                doc_title: self.doc_title(),
                enabled: true,
            }),
        }
    }

    /// 全量重排（`supports_incremental_relayout() == false`，改一个字也得全量）。
    ///
    /// 错误码来源：`validate_setup` → MT-2002/5001；`Renderer::layout` → MT-2002/3001。
    /// 含图文档（资源表非空）或开页眉页脚时改走 [`ShellEngine::relayout_with_options`]
    /// （R-39 统一入口：两样东西可同时生效）；其余走既有 `LayoutCache` 路径。
    pub(crate) fn relayout(&mut self) -> Result<(), String> {
        if !self.resources.is_empty() || self.headers {
            return self.relayout_with_options();
        }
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
            self.rebuild_cache_quiet();
            self.last_dirty = None;
            let diagnostics = self.default_layout_diagnostics();
            self.set_layout_diagnostics(diagnostics);
            return Ok(());
        }
        self.setup = self.draft;
        self.res = res;
        self.layout_ms = elapsed;
        self.last_reflow = None;
        let diagnostics = self.default_layout_diagnostics();
        self.set_layout_diagnostics(diagnostics);
        // 全量路径不提供"哪里变了"的局部信息 → 调用方整页重光栅化。
        self.last_dirty = None;
        // 全量排版后重建缓存（参数面板改字号/边距后，后续编辑仍可走增量）。
        // 重建失败只是"增量不可用"，不影响本次结果：`cache = None` → 编辑回退全量。
        self.rebuild_cache_quiet();
        Ok(())
    }

    /// 含图 / 开页眉页脚时的全量重排：优先用会话级 [`LayoutCache`] 重排（R-41③：
    /// 一次排版留下整形器与中间物，后续编辑可走增量），缓存建不起来时退回自由函数
    /// 入口 [`matia_core::layout::layout_with_options`]。
    ///
    /// 两条路径的结果与诊断**逐字段相同**：`LayoutCache::new_with_options` 内部就是
    /// `layout_with_options` 同一条"建流（含图）→ 分页 → 附页眉页脚"链，core 测试与
    /// engine 的 `test_incremental_with_*_matches_full` 都钉着这一点。
    ///
    /// 失败时**不改 `self.res`**（旧版面保留）：与改前"先算后提交"的记账纪律一致。
    fn relayout_with_options(&mut self) -> Result<(), String> {
        // ① 参数校验：与无图路径同一道门面契约
        MatiaEngine
            .validate_setup(&self.draft)
            .map_err(|e| format!("{e}"))?;
        let has_text = self
            .doc
            .tree
            .nodes
            .iter()
            .any(|node| !node.text.trim().is_empty());
        // ② 缓存优先：一次排版同时留下结果、诊断与整形器（编辑路径因此可增量）。
        let t0 = std::time::Instant::now();
        let cache = {
            let font =
                FontRef::new(&self.font_bytes).map_err(|e| format!("MT-3001 字体解析失败：{e}"))?;
            let options = self.layout_options();
            LayoutCache::new_with_options(&self.doc.tree, &font, &self.draft, &options).ok()
        };
        if let Some(cache) = cache {
            let res = cache.result().clone();
            // ③ 与 `Renderer::layout` 的 `ensure_laid_out` 同判据：有文字却 0 字形 =
            //    排不出来，不能交付白纸（这里没有 `Renderer` 的包装，就地复算同一条不变量）。
            if has_text && res.glyph_count == 0 {
                self.cache = None;
                return Err(
                    "MT-2002 排版未产出任何字形（版心放不下一行，或字体缺字形）".to_string()
                );
            }
            let diagnostics = cache.diagnostics().to_vec();
            self.setup = self.draft;
            self.res = res;
            self.cache = Some(cache);
            self.layout_ms = t0.elapsed().as_millis() as u64;
            self.last_reflow = None;
            self.set_layout_diagnostics(diagnostics);
            // 含图 / 页眉页脚不提供局部重绘信息（图/题注/Furniture 的 items 变化时
            // 整页重绘更安全）。
            self.last_dirty = None;
            return Ok(());
        }
        // ④ 缓存建不起来：退回自由函数入口（产物与缓存路径逐字段相同；本次无增量，
        //    下次全量会再尝试建缓存）。
        self.cache = None;
        let t0 = std::time::Instant::now();
        let (res, diagnostics) = {
            let font =
                FontRef::new(&self.font_bytes).map_err(|e| format!("MT-3001 字体解析失败：{e}"))?;
            let options = self.layout_options();
            matia_core::layout::layout_with_options(&self.doc.tree, &font, &self.draft, &options)
                .map_err(|e| format!("{e}"))?
        };
        if has_text && res.glyph_count == 0 {
            return Err("MT-2002 排版未产出任何字形（版心放不下一行，或字体缺字形）".to_string());
        }
        let elapsed = t0.elapsed().as_millis() as u64;
        self.setup = self.draft;
        self.res = res;
        self.layout_ms = elapsed;
        self.last_reflow = None;
        self.set_layout_diagnostics(diagnostics);
        self.last_dirty = None;
        Ok(())
    }

    /// **增量重排**（T-E7）：编辑后只重排脏块，失败/升级一律回退全量。
    ///
    /// 调用前提：`set_tree` 已把编辑器的树搬进来；`dirty` 是 `Editor::take_dirty()` 的
    /// 返回值（`None` 表示壳层不知道改了什么，调用方应走 [`ShellEngine::relayout`]）。
    ///
    /// **不得静默丢内容**：`LayoutCache::relayout_in_place` 内部对块集合变化/样式变化/
    /// 记账不自洽一律升级全量；这里再兜一层——返回 `Err` 时已经回退全量并保留结果，
    /// 错误只用于提示（旧版面不会丢）。
    pub(crate) fn relayout_dirty(&mut self, dirty: &DirtySet) -> Result<(), String> {
        // ① 参数校验（与全量路径同一道门面契约）
        MatiaEngine
            .validate_setup(&self.draft)
            .map_err(|e| format!("{e}"))?;
        // ② 缓存不可用 / 页面设置草稿变了 → 全量（正确性优先）
        let setup_changed = self
            .cache
            .as_ref()
            .is_none_or(|cache| cache.result().setup != self.draft);
        if setup_changed {
            return self.relayout();
        }
        let font =
            FontRef::new(&self.font_bytes).map_err(|e| format!("MT-3001 字体解析失败：{e}"))?;
        // R-41③：含图 / 开页眉页脚文档也走缓存增量。资源表内容 + furniture 开关/书名
        // 进缓存键——任一变化（例如 `set_headers` / 换资源表）会在 `relayout_in_place_
        // with_options` 内部触发**升级全量**，绝不误复用旧结果。
        //
        // 这里用字段级借用内联展开而不是 `self.layout_options()`：接下来要可变借
        // `self.cache`，而方法调用会把整个 `&self` 借走。
        let options_active = self.uses_layout_options();
        let doc_title = {
            let title = self.doc.title.as_str();
            if title == crate::mtafile::UNTITLED {
                None
            } else {
                Some(title)
            }
        };
        let options = LayoutOptions {
            resources: if self.resources.is_empty() {
                None
            } else {
                Some(&self.resources)
            },
            furniture: self.headers.then_some(FurnitureOpts {
                doc_title,
                enabled: true,
            }),
        };
        // ③ 增量重排（只重排脏块）；失败回退全量
        let t0 = std::time::Instant::now();
        let outcome = match self.cache.as_mut() {
            Some(cache) => {
                match cache.relayout_in_place_with_options(&self.doc.tree, dirty, &font, &options) {
                    // 新结果从缓存搬回壳层（缓存内部另存一份供下一次增量）。
                    Ok(stats) => Ok((stats, cache.result().clone(), cache.diagnostics().to_vec())),
                    Err(error) => Err(error),
                }
            }
            None => return self.relayout(),
        };
        let elapsed = t0.elapsed().as_millis() as u64;
        let (reflow, new_res, cache_diagnostics) = match outcome {
            Ok(ok) => ok,
            Err(e) => {
                // 增量失败：回退全量（含重建缓存），错误只作提示。
                let mut fallback = self.relayout();
                if fallback.is_ok() {
                    fallback = Err(format!("{e}"));
                }
                return fallback;
            }
        };
        // ④ 结果搬回壳层（`res` 已由缓存产出，不重复排版）。
        //    旧结果用 `mem::replace` 换出来做"哪里变了"的差分，不克隆。
        let old_res = std::mem::replace(&mut self.res, new_res);
        self.setup = self.draft;
        self.layout_ms = elapsed;
        self.last_reflow = Some(reflow);
        // 仅"增量且未升级"才谈局部化；升级 = 块集合/样式/缓存键变了（§5.3 的规则表 +
        // R-41③ 的资源表/furniture 变化），一律退回整页重光栅化。含图/页眉页脚文档
        // 的 `Page.items` 变化（图/Furniture）无法用行级脏矩形表达 → 也整页重绘。
        // `diff_dirty_pages` 在页数/块集合/非行内容变化时同样返回 `None`。
        self.last_dirty = if reflow.escalated || options_active {
            None
        } else {
            diff_dirty_pages(&old_res, &self.res)
        };
        if options_active {
            // 诊断与全量入口同源（来自最近一次全量建流；文本块编辑不会改变诊断来源）。
            self.set_layout_diagnostics(cache_diagnostics);
            // 未升级 = 本次没有重建流 → 诊断是缓存里的旧结果，详情窗口据此标注。
            self.diagnostics_cached = !reflow.escalated;
        } else {
            // 默认路径保持改前口径：按节点 kind 与资源表重算缺图/引用/不支持节点，不再排版。
            let diagnostics = self.default_layout_diagnostics();
            self.set_layout_diagnostics(diagnostics);
            // 默认路径每次都按当前树重算（含 V-6 不支持节点），不是缓存结果。
            self.diagnostics_cached = false;
        }
        Ok(())
    }

    /// 最近一次增量重排的诊断（`None` = 上次排版走了全量/尚未排版）。
    pub(crate) fn last_reflow(&self) -> Option<ReflowStats> {
        self.last_reflow
    }

    /// 重建会话级缓存（成功 = 后续编辑可走增量）。
    ///
    /// R-41③ 起含图 / 开页眉页脚文档也走这里：资源表与 furniture 进缓存键，缓存
    /// 建流入口接资源表、落页后附页眉页脚，结果与 `layout_with_options` 逐字段相同。
    /// 失败（字体解析 / `PageSetup` 非法 / 分页错误）→ 调用方回退自由函数入口。
    fn rebuild_cache(&mut self) -> Result<(), String> {
        let font =
            FontRef::new(&self.font_bytes).map_err(|e| format!("MT-3001 字体解析失败：{e}"))?;
        let cache = {
            let options = self.layout_options();
            LayoutCache::new_with_options(&self.doc.tree, &font, &self.draft, &options)
                .map_err(|e| format!("{e}"))?
        };
        self.res = cache.result().clone();
        self.setup = self.draft;
        self.cache = Some(cache);
        // 缓存重建后旧结果已被整体替换，没有可用的"哪里变了"信息。
        self.last_dirty = None;
        Ok(())
    }

    /// [`ShellEngine::rebuild_cache`] 的静默版：失败只意味着"增量不可用"，结果不受影响。
    fn rebuild_cache_quiet(&mut self) {
        if self.rebuild_cache().is_err() {
            self.cache = None;
        }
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
        let mut cache = self.glyph_cache.borrow_mut();
        renderer
            .rasterize_with_cache(&self.res, page, width, height, &mut cache)
            .map_err(|e| format!("{e}"))
    }

    /// **局部光栅化**一页的矩形区域（画布像素）；语义与 [`ShellEngine::rasterize`] 同。
    ///
    /// 返回的图以 `rect` 为画布大小；其 `gray` 与整页光栅化的同区域逐字节相同
    /// （`matia_core::raster::Renderer::rasterize_rect` 的不变量，负控制见
    /// `app.rs::tests::test_partial_repaint_equals_full_repaint`）。
    pub(crate) fn rasterize_rect(
        &self,
        page: usize,
        width: u32,
        height: u32,
        rect: RasterRect,
    ) -> Result<RasterImage, String> {
        let renderer = self.renderer()?;
        let mut cache = self.glyph_cache.borrow_mut();
        renderer
            .rasterize_rect_with_cache(&self.res, page, width, height, rect, &mut cache)
            .map_err(|e| format!("{e}"))
    }

    /// 最近一次增量重排**哪些页的可见像素变了**。
    ///
    /// - `None`：没有局部信息（首次/全量重排/升级/页数或块集合变化）→ 必须整页重绘；
    /// - `Some(pages)`：可安全局部化；空切片表示文档变了但没有任何页的可见像素变化。
    pub(crate) fn dirty_pages(&self) -> Option<&[DirtyPage]> {
        self.last_dirty.as_deref()
    }

    /// 指定页的脏矩形（L1 版心坐标，1/1000 pt）。
    ///
    /// `None` 有两种含义，调用方先看 [`ShellEngine::dirty_pages`] 区分：
    /// 没有局部信息（`dirty_pages() == None`）或**该页没变**（`dirty_pages()` 里没有它）。
    pub(crate) fn dirty_rect_on_page(
        &self,
        page: usize,
    ) -> Option<(Length, Length, Length, Length)> {
        self.last_dirty
            .as_ref()?
            .iter()
            .find(|dirty| dirty.page == page)
            .map(|dirty| (dirty.x, dirty.y, dirty.width, dirty.height))
    }

    /// 从持久字段**构造**结构化诊断（R-48）：资源 issue + 布局诊断，去重合并后按出现顺序。
    ///
    /// 持久字段是 [`ShellEngine::resource_issues`]（打开容器时的解码诊断）与
    /// [`ShellEngine::layout_diagnostics`]（最近一次排版/缓存复用的布局诊断），所以
    /// **缓存默认路径**（默认入口不重排，见 [`ShellEngine::default_layout_diagnostics`]）
    /// 也能显示"最近一次诊断"——不需要为了显示诊断再排一遍。
    ///
    /// 去重口径：`(code, message)` 完全相同的两条合并成一条并累加 [`DiagnosticEntry::count`]；
    /// 不同资源/不同 kind 各占一条（用户要看到"是哪张图/哪类节点"）。
    fn build_diagnostic_entries(&self) -> Vec<DiagnosticEntry> {
        let mut out: Vec<DiagnosticEntry> =
            Vec::with_capacity(self.resource_issues.len() + self.layout_diagnostics.len());
        for issue in &self.resource_issues {
            push_diagnostic_entry(
                &mut out,
                &resource_issue_code(issue),
                resource_issue_message(issue),
            );
        }
        for diagnostic in &self.layout_diagnostics {
            push_diagnostic_entry(
                &mut out,
                diagnostic.code(),
                layout_diagnostic_message(diagnostic),
            );
        }
        out
    }

    /// 诊断变更的**唯一落点**：写入布局诊断并刷新结构化快照（R-48）。
    ///
    /// 所有排版路径（打开/全量/缓存增量/默认缓存路径重算）都经这里落诊断，
    /// 因此 `recent_diagnostics` 与 `layout_diagnostics` 不会出现"一个更新一个没更新"。
    fn set_layout_diagnostics(&mut self, diagnostics: Vec<LayoutDiagnostic>) {
        self.layout_diagnostics = diagnostics;
        self.refresh_diagnostics();
    }

    /// 从持久字段重算 [`ShellEngine::recent_diagnostics`] 快照（去重 + 合并计数）。
    fn refresh_diagnostics(&mut self) {
        self.recent_diagnostics = self.build_diagnostic_entries();
    }

    /// 最近一次诊断的结构化快照（R-54 登记 API）：状态栏摘要与「文档诊断」窗口的唯一数据源。
    ///
    /// 只读返回 `&[DiagnosticEntry]`：调用方**不能**改快照，诊断写入仍只有
    /// [`ShellEngine::set_layout_diagnostics`] 一条路径（R-48 的唯一落点）。R-54 起
    /// `recent_diagnostics` 字段降为私有，本方法替代字段直读（登记见 `tools/api-surface.txt`）。
    pub(crate) fn recent_diagnostics(&self) -> &[DiagnosticEntry] {
        &self.recent_diagnostics
    }

    /// GUI 状态栏的诊断摘要（V-2 诊断通道 / R-48）：资源 issue + 布局诊断，多条截断 + 计数。
    ///
    /// 返回 `None` = 没有任何诊断（状态栏 note 保持原样——正常文档零变化）。
    /// 每条都点名**具体资源/节点类型 + MT 编号**，用户能据此定位"哪张图没了/哪些节点没排"；
    /// 超过 [`MAX_DIAGNOSTIC_ITEMS`] 条时只显示前几条，末尾给剩余条数（不无限拉长状态栏）。
    pub(crate) fn diagnostics_summary(&self) -> Option<String> {
        let entries = self.build_diagnostic_entries();
        if entries.is_empty() {
            return None;
        }
        let total = entries.len();
        let shown = total.min(MAX_DIAGNOSTIC_ITEMS);
        let mut summary = entries[..shown]
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("；");
        if total > shown {
            summary.push_str(&format!("；另 {} 条", total - shown));
        }
        Some(summary)
    }

    /// **状态栏展示**的诊断摘要（R-54）：在 [`ShellEngine::diagnostics_summary`] 之上追加缓存标注。
    ///
    /// 缓存复用（`diagnostics_cached == true`，只有含图/开页眉页脚的增量重排会出现）时，
    /// 摘要末尾追加 [`CACHED_DIAGNOSTICS_NOTE`]——状态栏那条 `· … 摘要` 因此不再把
    /// "最近一次全量建流的旧诊断"伪装成新鲜诊断。无诊断时仍是 `None`（正常文档 note 逐字节不变）。
    pub(crate) fn diagnostics_display_summary(&self) -> Option<String> {
        let mut summary = self.diagnostics_summary()?;
        if self.diagnostics_cached {
            summary.push('（');
            summary.push_str(CACHED_DIAGNOSTICS_NOTE);
            summary.push('）');
        }
        Some(summary)
    }

    /// 容器 manifest 的**真实书名**（偶数页页眉用）：占位名不算标题。
    ///
    /// [`crate::mtafile::open`] 在 manifest 缺 `title` 时填 [`crate::mtafile::UNTITLED`]；
    /// 页眉页脚规格要求"无标题 → 偶数页不印页眉"，所以占位名必须回到 `None`。
    fn doc_title(&self) -> Option<&str> {
        let title = self.doc.title.as_str();
        if title == crate::mtafile::UNTITLED {
            None
        } else {
            Some(title)
        }
    }

    /// 默认缓存路径的布局诊断（**不重排**）：与 `layout_with_resources` / 编号表同一判据。
    ///
    /// 为什么不在默认路径调 `layout_with_diagnostics` 再取诊断：那是**第二遍完整排版**，
    /// 会让打开耗时翻倍；命中默认路径的是无图文档，缺图与交叉引用的输入（节点 kind /
    /// 资源表）本来就不需要排版。
    fn default_layout_diagnostics(&self) -> Vec<LayoutDiagnostic> {
        default_layout_diagnostics(&self.doc.tree, &self.resources)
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

    /// R5 状态栏文本（**接收**壳层当前页，0 基）。**唯一**的页码/字形数/耗时出口。
    ///
    /// 页码真值只在壳层（翻页 PageUp/PageDown/◀▶/滚轮、大纲跳转、光标跟随都改
    /// `MatiaApp::page`）；引擎**只接收、不记账**——两份状态必然漂移，R-57① 的成因
    /// 正是引擎把页码写死成 1、而壳层前缀「第 x/y 页」是对的。
    ///
    /// `page` 越界（空文档 / 编辑后页数变少）夹到 `[1, max(1, pages)]`：空文档保持
    /// 既有 `页码 1/0` 语义；末页之后仍写末页，不会出现 `页码 2/1`。
    pub(crate) fn status_text(&self, page: usize) -> String {
        let pages = self.res.pages.len();
        let shown = page.saturating_add(1).clamp(1, pages.max(1));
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
        let mode = match self.last_reflow() {
            Some(stats) if !stats.escalated => {
                format!("增量重排 {} 块", stats.rebuilt_blocks)
            }
            Some(_) => "全量重排（缓存升级）".to_string(),
            None => "全量重排".to_string(),
        };
        format!(
            "页码 {shown}/{pages} · 字形 {glyphs} · 上次排版 {} ms（{per_page} ms/页 · 预算 {} ms · {verdict}）· 字体 {} · 正文 {} pt · {mode}",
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

    /// 当前文档路径（Ctrl/Cmd+S 的默认保存目标；另存为后跟着更新）
    pub(crate) fn doc_path(&self) -> &str {
        &self.doc.path
    }

    /// 把**当前语义树 + 打开时保留的原始条目**原子写回 `path`（V-5 保存闭环）。
    ///
    /// 实现在 [`crate::mtafile::save`] → `matia_core::mtafile::save_book`：
    /// 同目录临时文件 → fsync → rename → fsync 目录；失败时原文件不变。
    /// 成功后 `doc.path` 更新为 `path`（另存为后继续保存写新文件）。
    ///
    /// R-50 起额外做三件收尾（**保存成功才算数**）：
    /// ① `content.json` 一致性：打开后树真的改过 → 删掉透传的旧 JSON 条目并进诊断
    ///    （不做静默；理由见 `matia_core::mtafile` 模块文档）。保存失败时把条目**放回**
    ///    内存里的 passthrough，不因一次失败丢作者数据；
    /// ② 保存成功 → 删除崩溃恢复 journal（新的磁盘内容 = 内存内容，journal 已无意义）；
    /// ③ 更新 `content.canonical` 基线（下次保存重新判断"改没改"）。
    pub(crate) fn save_to(
        &mut self,
        path: &std::path::Path,
    ) -> Result<matia_core::mtafile::SaveReport, String> {
        // ① content.json 一致性：基线 vs 当前树。改过 → 旧 JSON 必然过期。
        let current_canonical = self.doc.tree.to_canonical().into_bytes();
        let stale_content_json = current_canonical != self.baseline_canonical;
        let removed_content_json = if stale_content_json {
            self.doc
                .passthrough
                .iter()
                .position(|(name, _)| name == "content.json")
                .map(|index| self.doc.passthrough.remove(index))
        } else {
            None
        };
        let saved = crate::mtafile::save(&mut self.doc, path);
        let mut report = match saved {
            Ok(report) => report,
            Err(e) => {
                // 保存失败：把删掉的条目放回内存（磁盘与原文件都没变，内存也不该变）。
                if let Some(entry) = removed_content_json {
                    self.doc.passthrough.push(entry);
                }
                return Err(e);
            }
        };
        if removed_content_json.is_some() {
            report.diagnostics.push(
                "已删除 content.json：内容对应打开时的旧 canonical（与本次保存不一致）；\
                 引擎不重写 JSON 形态，如需 JSON 请由外部工具重新生成"
                    .to_string(),
            );
        }
        // ② 保存成功 → journal 已无存在意义；清理失败只记诊断（不能反过来报保存失败）。
        if let Some(journal) = self.journal_path() {
            match std::fs::remove_file(&journal) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => report.diagnostics.push(format!(
                    "崩溃恢复 journal 清理失败 {journal:?}：{e}（文件已写出）"
                )),
            }
        }
        // ③ 新基线 = 刚写出的内容。
        self.baseline_canonical = current_canonical;
        Ok(report)
    }

    /// 崩溃恢复 journal 的路径（R-50②）：同目录隐藏文件 `.<文件名>.matia-journal`。
    ///
    /// `None` = 文档没有可写路径（内存文档/占位路径）：这类文档不写 journal——
    /// 没有"同目录"可放，恢复后也没有落点。保存到真实路径后（另存为）自然有了。
    pub(crate) fn journal_path(&self) -> Option<std::path::PathBuf> {
        let raw = self.doc.path.as_str();
        if raw.is_empty() || raw.starts_with("mem://") {
            return None;
        }
        let path = std::path::Path::new(raw);
        let name = path.file_name()?.to_string_lossy().into_owned();
        let parent = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => std::path::Path::new("."),
        };
        Some(parent.join(format!(".{name}.matia-journal")))
    }

    /// 把当前树（未保存内容）写进 journal（R-50②，**原子写**）。
    ///
    /// 内容 = 完整 `.mta` 容器（manifest + 当前 canonical），复用 core `save_book`
    /// 的临时文件 → fsync → rename 保证：写盘中断不会留下半截 journal（要么旧要么新）。
    /// 返回 `Ok(false)` = 文档没有可写路径（内存文档），不写也不报错（保存路径出现前的
    /// 已知限制，状态栏在 app 层说明一次）。
    pub(crate) fn write_journal(&self) -> Result<bool, String> {
        let Some(path) = self.journal_path() else {
            return Ok(false);
        };
        if self.doc.manifest.is_empty() {
            return Err(format!(
                "崩溃恢复 journal 写入失败：manifest.json 原始字节为空（{path:?}），拒绝写假 manifest"
            ));
        }
        matia_core::mtafile::save_book(&path, &self.doc.tree, Some(&self.doc.manifest), &[])
            .map_err(|e| format!("崩溃恢复 journal 写入失败 {path:?}：{e}"))?;
        Ok(true)
    }

    /// 启动时判定 journal 状态（R-50②；只读：不删、不改、不 panic）。
    ///
    /// 判定顺序：
    /// 1. 没有 journal / 文档无路径 → [`JournalState::None`]；
    /// 2. 读不出/解不开/没有 canonical / canonical 解析失败 → [`JournalState::Corrupt`]
    ///    （原文件一个字节都不改，状态栏明确报"已忽略"）；
    /// 3. journal 的 canonical **等于**当前树序列化 → [`JournalState::Stale`]（保存后
    ///    清理 journal 的删除失败等场景，恢复没有意义）；
    /// 4. journal 的文件 mtime **早于**原文件 → [`JournalState::Stale`]（原文件在 journal
    ///    之后被保存过：journal 已过期）；时间戳不可读时宁可信其新（可恢复）。
    ///
    /// 4 的保守取向：误报可恢复只是多问用户一次；漏报才是丢未保存内容。
    pub(crate) fn journal_state(&self) -> JournalState {
        let Some(path) = self.journal_path() else {
            return JournalState::None;
        };
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return JournalState::None,
            Err(e) => {
                return JournalState::Corrupt {
                    path,
                    reason: format!("读不出：{e}"),
                }
            }
        };
        let canonical = match matia_core::container::MtaArchive::open(&bytes) {
            Ok(archive) => match archive.canonical() {
                Some(canonical) => canonical.to_vec(),
                None => {
                    return JournalState::Corrupt {
                        path,
                        reason: "容器里没有 content.canonical".to_string(),
                    }
                }
            },
            Err(e) => {
                return JournalState::Corrupt {
                    path,
                    reason: format!("容器解不开：{e}"),
                }
            }
        };
        if matia_core::doc::Tree::from_canonical_bytes(&canonical).is_err() {
            return JournalState::Corrupt {
                path,
                reason: "content.canonical 不是合法语义树".to_string(),
            };
        }
        // 内容与当前树一致 = 上次保存已写盘，journal 只是没删掉（无恢复价值）。
        if canonical == self.doc.tree.to_canonical().into_bytes() {
            return JournalState::Stale {
                path,
                reason: "内容与当前文档一致（上次保存后未清理）".to_string(),
            };
        }
        let journal_mtime = std::fs::metadata(&path)
            .ok()
            .and_then(|m| m.modified().ok());
        let doc_mtime = std::fs::metadata(self.doc.path.as_str())
            .ok()
            .and_then(|m| m.modified().ok());
        if let (Some(journal_time), Some(doc_time)) = (journal_mtime, doc_mtime) {
            if journal_time < doc_time {
                return JournalState::Stale {
                    path,
                    reason: "journal 比原文件旧（原文件在 journal 之后保存过）".to_string(),
                };
            }
        }
        JournalState::Recoverable { path }
    }

    /// 应用 journal 里的未保存内容（R-50②）：读 journal → 解 canonical → 换树 → 重排。
    ///
    /// **恢复失败不破坏原文件**：本函数只读 journal、只改内存（`doc.tree` 是编辑器副本的
    /// 来源，磁盘上的原文件在下次保存前一个字节都不动）。重排失败时把旧树放回去再重排，
    /// 不让"恢复失败"留下排版与树不一致的半状态。
    ///
    /// 成功后 journal **保留**：恢复的内容还没落盘，再崩一次仍然可恢复；正式保存成功时
    /// 才由 [`ShellEngine::save_to`] 删除。
    pub(crate) fn recover_journal(&mut self) -> Result<usize, String> {
        let Some(path) = self.journal_path() else {
            return Err("当前文档没有可写路径，没有崩溃恢复 journal".to_string());
        };
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("恢复失败：读不出 journal {path:?}：{e}（原文件未改动）"))?;
        let archive = matia_core::container::MtaArchive::open(&bytes)
            .map_err(|e| format!("恢复失败：journal 容器解不开：{e}（原文件未改动）"))?;
        let canonical = archive
            .canonical()
            .ok_or_else(|| "恢复失败：journal 缺 content.canonical（原文件未改动）".to_string())?;
        let tree = matia_core::doc::Tree::from_canonical_bytes(canonical)
            .map_err(|e| format!("恢复失败：journal 的 canonical 解析失败：{e}（原文件未改动）"))?;
        let nodes = tree.nodes.len();
        let previous = self.doc.tree.clone();
        self.set_tree(tree);
        if let Err(e) = self.relayout() {
            self.set_tree(previous);
            let _ = self.relayout();
            return Err(format!("恢复失败：恢复后的树排不出来：{e}（原文件未改动）"));
        }
        Ok(nodes)
    }

    /// 丢弃 journal（用户明确选择"不恢复"；R-50②）。
    ///
    /// 只删 journal 文件，原文件不动。`NotFound` 视为成功（已经被清理过）。
    pub(crate) fn discard_journal(&self) -> Result<(), String> {
        let Some(path) = self.journal_path() else {
            return Ok(());
        };
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("删除 journal {path:?} 失败：{e}")),
        }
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

// ─────────────────────────────────────────────────────────────────────────────
// 局部重绘：新旧 `LayoutResult` 差分 → 每页脏矩形（`repaint_page` 的引擎侧）
//
// 只依赖 `layout` 的**公开结构**（`Page.blocks[].lines[].baseline/glyphs`），不改任何
// 排版数据；`raster::rasterize` 只读这些字段，所以"块/行/字形不变"⇒"像素不变"。
// ─────────────────────────────────────────────────────────────────────────────

/// 比较新旧排版结果，求**每页的脏矩形**（行级、整页宽）。
///
/// 返回 `None` = 无法安全局部化，调用方必须整页重绘：
/// - 页面设置变了（字号/边距/行距：全页度量全变）；
/// - 页数变了（分页边界移动，任何页都可能是新内容）；
/// - 某页的 `Page.items` **变了**（表格/图/公式通道：光栅化今天不读它，所以 items
///   逐字段相同时局部重绘仍像素正确；一旦 items 变化就整页重绘——将来光栅化开始
///   消费 items 时这条守卫依然安全。T-020 起表格页带三线表 `PageItem::Rule`，
///   若沿用"非空即整页"会让所有含表文档永远整页重绘）；
/// - 某页的块集合变了（有块进出本页 / 块顺序变了）：整页更安全。
///
/// 行级判据：同一块内逐行比较（`Line` 的 `PartialEq` 覆盖 baseline/width/glyphs），
/// 变化的行把 **旧位置与新位置** 的行带一起并入矩形；行数变化时，`old[i] != new[i]`
/// 自然把插入/删除之后的所有行标脏（它们的位置/内容确实变了）。
///
/// 行带外扩 `2 × (ascent + descent)`：样张字体 head bbox 的 yMax 可达 1.809 em
/// （hhea ascent 1.151 em），只扩 ascent+descent 可能漏掉越界字形；光栅化的行级
/// 粗筛用同一个外扩量，保证"脏矩形覆盖的像素"与"局部重绘实际画的像素"同源。
fn diff_dirty_pages(old: &LayoutResult, new: &LayoutResult) -> Option<Vec<DirtyPage>> {
    if old.setup != new.setup || old.pages.len() != new.pages.len() {
        return None;
    }
    let margin = new.setup.margin;
    let page_width = new.setup.width;
    let page_x = Length::from_milli(margin.milli().saturating_neg());
    let mut dirty = Vec::new();
    for (page, (old_page, new_page)) in old.pages.iter().zip(new.pages.iter()).enumerate() {
        if old_page.items != new_page.items {
            return None;
        }
        if old_page.blocks == new_page.blocks {
            continue;
        }
        if old_page.blocks.len() != new_page.blocks.len() {
            return None;
        }
        let mut band: Option<(i64, i64)> = None;
        for (old_block, new_block) in old_page.blocks.iter().zip(new_page.blocks.iter()) {
            if old_block.id != new_block.id || old_block.fragment != new_block.fragment {
                return None;
            }
            if old_block.lines == new_block.lines {
                continue;
            }
            let n = old_block.lines.len().max(new_block.lines.len());
            for i in 0..n {
                let old_line = old_block.lines.get(i);
                let new_line = new_block.lines.get(i);
                if old_line == new_line {
                    continue;
                }
                if let Some(line) = old_line {
                    include_line_band(&mut band, old_block, line);
                }
                if let Some(line) = new_line {
                    include_line_band(&mut band, new_block, line);
                }
            }
        }
        // 块不等但行全等（比如只有 `top` 这类光栅化不读的字段变了）→ 像素没变，跳过。
        let Some((top, bottom)) = band else {
            continue;
        };
        dirty.push(DirtyPage {
            page,
            x: page_x,
            y: Length::from_milli(top as i32),
            width: page_width,
            height: Length::from_milli(bottom.saturating_sub(top) as i32),
        });
    }
    Some(dirty)
}

/// 把一行对纵向脏带的影响并入 `band`（`(top, bottom)`，单位 1/1000 pt）。
fn include_line_band(band: &mut Option<(i64, i64)>, block: &Block, line: &Line) {
    let pad = 2 * (i64::from(block.ascent.milli()) + i64::from(block.descent.milli()));
    let baseline = i64::from(line.baseline.milli());
    let top = baseline.saturating_sub(pad);
    let bottom = baseline.saturating_add(pad);
    *band = Some(match *band {
        None => (top, bottom),
        Some((t, b)) => (t.min(top), b.max(bottom)),
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// V-2 诊断通道：资源 issue / 布局诊断 → 状态栏摘要
// ─────────────────────────────────────────────────────────────────────────────

/// 状态栏诊断摘要最多显示几条（剩下的折成"另 N 条"）。
///
/// 3 条的依据：状态栏是一行文本，2~3 条已经能覆盖"坏图 + 缺图 + 图超高"这类典型组合；
/// 再多就该看日志而不是挤在状态栏里。
pub(crate) const MAX_DIAGNOSTIC_ITEMS: usize = 3;

/// 缓存复用时的诊断文案（R-54：**状态栏摘要与「文档诊断」窗口共用这一句**）。
///
/// 只有含图/开页眉页脚的文档走增量重排且未重建流时，`diagnostics_cached` 才为 `true`——
/// 那时诊断来自最近一次全量建流，不是本次编辑的产物，两条展示路径都必须把它标出来。
pub(crate) const CACHED_DIAGNOSTICS_NOTE: &str =
    "缓存结果：本次增量重排未重建流，诊断来自最近一次全量排版";

/// [`crate::doc::resources::ResourceIssue`] → 稳定 `MT-xxxx` 编号。
///
/// `ResourceIssue.message` 的约定是"以错误码开头"（`decode_png` 的错误 `Display` 同款）；
/// 解析不出来时按图像资源统一编号 `MT-4001` 兜底——resources 层所有失败都属于这一类。
fn resource_issue_code(issue: &ResourceIssue) -> String {
    let message = issue.message.trim();
    let Some(at) = message.find("MT-") else {
        return "MT-4001".to_string();
    };
    let digits: String = message[at + 3..]
        .chars()
        .take_while(char::is_ascii_digit)
        .take(4)
        .collect();
    if digits.is_empty() {
        "MT-4001".to_string()
    } else {
        format!("MT-{digits}")
    }
}

/// 一条结构化诊断：状态栏摘要与"诊断详情"窗口共用的唯一形态（R-48）。
///
/// 代号与文案分开存：摘要拼一行，详情窗口逐条展示代号 + 文案；两者不会各写一份码表。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiagnosticEntry {
    /// 稳定 `MT-xxxx` 编号（布局诊断走 [`LayoutDiagnostic::code`]，资源 issue 从消息解析）。
    pub(crate) code: String,
    /// 点名到资源/节点类型的一句话（不含编号；同类节点已带数量，如 "2 个 Formula 节点不支持"）。
    pub(crate) message: String,
    /// 去重合并次数（`(code, message)` 相同的出现次数；通常 1）。
    pub(crate) count: usize,
}

impl std::fmt::Display for DiagnosticEntry {
    /// 一行文案：`<message>（<code>）`；同一诊断重复出现时附 "，共 N 处"。
    ///
    /// 用 `Display` 而不是 `pub(crate) fn line`：这是纯展示转换，不新增公开面
    /// （app 侧 `format!("{entry}")` / `to_string()` 直接用）。
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.count > 1 {
            write!(
                formatter,
                "{}（{}，共 {} 处）",
                self.message, self.code, self.count
            )
        } else {
            write!(formatter, "{}（{}）", self.message, self.code)
        }
    }
}

/// 把一条诊断并入 `out`：`(code, message)` 相同则只累加计数，不重复占行。
fn push_diagnostic_entry(out: &mut Vec<DiagnosticEntry>, code: &str, message: String) {
    if let Some(existing) = out
        .iter_mut()
        .find(|entry| entry.code == code && entry.message == message)
    {
        existing.count += 1;
        return;
    }
    out.push(DiagnosticEntry {
        code: code.to_string(),
        message,
        count: 1,
    });
}

/// [`ResourceIssue`] → 一句点名资源的文案（编号由 [`resource_issue_code`] 单独给）。
fn resource_issue_message(issue: &ResourceIssue) -> String {
    format!("图资源 {} 已跳过", issue.name)
}

/// [`LayoutDiagnostic`] → 一句点名到资源/引用/节点类型的文案（编号走
/// `diagnostic.code()`，不在这里另写一份码表）。
fn layout_diagnostic_message(diagnostic: &LayoutDiagnostic) -> String {
    match diagnostic {
        LayoutDiagnostic::DanglingCrossRef { target, .. } => {
            format!("交叉引用 {target} 不存在")
        }
        LayoutDiagnostic::DuplicateCrossRefTarget { target, .. } => {
            format!("交叉引用 {target} 重复")
        }
        LayoutDiagnostic::FigureMissingResource { resource, .. } => {
            format!("缺图资源 {resource}")
        }
        LayoutDiagnostic::FigureTooLarge { .. } => "图超高被拒放".to_string(),
        // V-6/R-48（跨 owner 最小 arm，2026-12-13 tbugcap 加；与 tsave 协调过位置）：
        // 布局不支持节点类型时**必须点名**（类型 + 数量），不许静默少排。
        LayoutDiagnostic::UnsupportedNode { kind, count } => {
            format!("{count} 个 {kind} 节点不支持")
        }
    }
}

/// 默认缓存路径的诊断（**不重排**）：
///
/// - 缺图：`Figure` 节点的资源名不在资源表里 → [`LayoutDiagnostic::FigureMissingResource`]
///   （与 `layout_with_resources` 对空资源表的判据逐条同源）；
/// - 交叉引用：树里真有 `CrossRef` 时才调公开的 [`matia_core::layout::numbering`] 取诊断
///   （无引用的文档零额外开销）；
/// - 不支持节点（V-6）：纯计算 [`matia_core::layout::unsupported_node_kinds`]，同 kind 合并计数。
fn default_layout_diagnostics(tree: &Tree, resources: &ResourceMap) -> Vec<LayoutDiagnostic> {
    let mut out = Vec::new();
    for (node, item) in tree.nodes.iter().enumerate() {
        if item.kind != "Figure" {
            continue;
        }
        let resource = item.text.trim();
        if !resources.contains_key(resource) {
            out.push(LayoutDiagnostic::FigureMissingResource {
                node,
                resource: resource.to_string(),
            });
        }
    }
    if tree.nodes.iter().any(|item| item.kind == "CrossRef") {
        out.extend(matia_core::layout::numbering(tree).diagnostics);
    }
    // V-6 / R-48：缓存默认路径**不重排**，但"哪些节点类型没被排版"是纯计算
    // （core 的 [`matia_core::layout::unsupported_node_kinds`] 与建流同一份白名单判据），
    // 直接补进诊断——MT-2005（类型 + 数量）不因走缓存而消失。
    out.extend(
        matia_core::layout::unsupported_node_kinds(tree)
            .into_iter()
            .map(|(kind, count)| LayoutDiagnostic::UnsupportedNode { kind, count }),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use matia_core::doc::NodeProps;
    use matia_core::doc::Tree;
    use matia_core::layout::Page;
    use matia_core::layout::PageItem;
    use matia_core::page::Grid;

    #[test]
    fn test_status_text_carries_page_and_glyph_counts() {
        // 状态栏是 R5 的唯一出口：页数与字形数必须出现在文本里（冒烟断言的对象）
        let me = ShellEngine {
            baseline_canonical: Vec::new(),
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
                manifest: Vec::new(),
                passthrough: Vec::new(),
            },
            resources: ResourceMap::new(),
            headers: false,
            resource_issues: Vec::new(),
            layout_diagnostics: Vec::new(),
            recent_diagnostics: Vec::new(),
            diagnostics_cached: false,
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
            cache: None,
            last_reflow: None,
            last_dirty: None,
            glyph_cache: std::cell::RefCell::new(GlyphCache::default()),
        };
        // 当前页未翻页（0 基 0 = 第 1 页）：空文档仍写 `页码 1/0`。
        let text = me.status_text(0);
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

    /// R-57① 测试夹具：N 个**空页**的引擎（状态栏页码只数 `res.pages.len()`，页内容不参与）。
    fn engine_with_pages(pages: usize) -> ShellEngine {
        ShellEngine {
            baseline_canonical: Vec::new(),
            doc: MtaDoc {
                path: "mem://pages".into(),
                title: "pages".into(),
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
                manifest: Vec::new(),
                passthrough: Vec::new(),
            },
            resources: ResourceMap::new(),
            headers: false,
            resource_issues: Vec::new(),
            layout_diagnostics: Vec::new(),
            recent_diagnostics: Vec::new(),
            diagnostics_cached: false,
            font_bytes: Vec::new(),
            font_path: "FONT.otf".into(),
            font_name: "FONT.otf".into(),
            setup: PageSetup::a4_default(),
            draft: PageSetup::a4_default(),
            res: LayoutResult {
                setup: PageSetup::a4_default(),
                pages: (0..pages)
                    .map(|_| Page {
                        blocks: Vec::new(),
                        grid: Grid::new(Length::from_milli(1), Length::from_milli(0)),
                        items: Vec::new(),
                    })
                    .collect(),
                glyph_count: 0,
            },
            layout_ms: 0,
            cache: None,
            last_reflow: None,
            last_dirty: None,
            glyph_cache: std::cell::RefCell::new(GlyphCache::default()),
        }
    }

    /// R-57①：翻页后状态栏的**引擎摘要**必须跟当前页（缺陷：`"页码 1/{pages}"` 写死）。
    ///
    /// 翻页页码由壳层（`MatiaApp::page`）经 [`ShellEngine::status_text`] 传进来；
    /// 负控制：未翻页时仍是 `页码 1/N`。
    #[test]
    fn test_status_text_page_follows_navigation() {
        let me = engine_with_pages(3);
        // 负控制：没有翻页 → 仍写第 1 页（既有行为不变）。
        let first = me.status_text(0);
        assert!(
            first.starts_with("页码 1/3 · "),
            "负控制：未翻页必须写 页码 1/3：{first}"
        );

        // 翻到第 2 页：app 的 goto_page / next_page / 大纲跳转最终都把 page=1 传进来。
        let second = me.status_text(1);
        assert!(
            second.starts_with("页码 2/3 · "),
            "翻到第 2 页后必须写 页码 2/3：{second}"
        );
        // 内容等式：翻页只改页码段，其余 R5 字段（字形/预算/字体/模式）逐字节不变。
        assert_eq!(
            second,
            first.replacen("页码 1/3", "页码 2/3", 1),
            "翻页只许改页码段，状态栏其余内容必须不变"
        );
    }

    /// R-57①：首页/末页边界与越界页必须夹到 `[1, max(1, pages)]`（不 panic）。
    #[test]
    fn test_status_text_page_clamped() {
        let me = engine_with_pages(3);
        // 首页、末页：页码精确。
        assert!(me.status_text(0).starts_with("页码 1/3 · "));
        assert!(me.status_text(2).starts_with("页码 3/3 · "));
        // 越界（编辑后页数变少等）：夹到末页，不出现 页码 4/3，更不 panic。
        assert!(
            me.status_text(99).starts_with("页码 3/3 · "),
            "越界页必须夹到末页：{}",
            me.status_text(99)
        );
        assert!(
            me.status_text(usize::MAX).starts_with("页码 3/3 · "),
            "page 溢出必须饱和处理（不得 panic）"
        );
        // 空文档：保持既有 `页码 1/0` 语义，越界页也一样（不出现 页码 2/0）。
        let empty = engine_with_pages(0);
        assert!(empty.status_text(0).starts_with("页码 1/0 · "));
        assert!(
            empty.status_text(5).starts_with("页码 1/0 · "),
            "空文档越界页必须仍是 页码 1/0：{}",
            empty.status_text(5)
        );
    }

    /// 引擎级增量重排：编辑 → dirty → `relayout_dirty` 只重排 1 块，结果与全量逐字段相等。
    ///
    /// 这条测试同时钉住 T-E7 的接线：`ShellEngine` 持有 `LayoutCache`（会话级），
    /// 编辑路径走 `relayout_dirty`，并且 `last_reflow` 能报告"重建了几块"。
    #[test]
    fn test_relayout_dirty_uses_incremental_cache() {
        use matia_core::edit::doc_map::DocMap;
        use matia_core::edit::layout_cache::DirtySet;
        use matia_core::layout::layout as layout_doc;

        let font_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        let Ok(font_bytes) = std::fs::read(font_path) else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        if font_bytes.is_empty() {
            eprintln!("跳过：字体为空（scripts/bootstrap.sh 未拉字体）");
            return;
        }
        let nodes: Vec<Node> = (0..8)
            .map(|i| Node {
                id: format!("par-{i:04}"),
                kind: "Paragraph".into(),
                parent: None,
                unknown: false,
                text: format!("第{i}段：增量重排的验收语料。"),
                props: NodeProps::default(),
            })
            .collect();
        let tree = Tree {
            nodes,
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        };
        let doc = MtaDoc {
            path: "mem://incremental".into(),
            title: "incremental".into(),
            tree: tree.clone(),
            manifest: Vec::new(),
            passthrough: Vec::new(),
        };
        let font_for_check = font_bytes.clone();
        let mut engine = ShellEngine::new(doc, font_bytes, "FONT.otf".into()).expect("首次排版");
        let font = skrifa::FontRef::new(&font_for_check).expect("字体解析");
        assert_eq!(
            engine.res(),
            &layout_doc(&tree, &font, engine.setup()),
            "首次排版（LayoutCache::new）必须与全量逐字段相同"
        );

        let mut edited = tree.clone();
        edited.nodes[3].text.insert(0, 'A');
        let map = DocMap::build(&edited).expect("DocMap");
        let dirty = DirtySet::from_changed_nodes(&map, &[3], false);
        assert!(!dirty.escalated());
        engine.set_tree(edited.clone());
        engine.relayout_dirty(&dirty).expect("增量重排");
        let stats = engine.last_reflow().expect("必须记录增量诊断");
        assert!(!stats.escalated, "改一个字不得升级全量");
        assert_eq!(
            stats.rebuilt_blocks, 1,
            "只重排脏块：rebuilt_blocks 必须 == 1（实得 {}）",
            stats.rebuilt_blocks
        );
        assert_eq!(
            engine.res(),
            &layout_doc(&edited, &font, engine.setup()),
            "增量路径的引擎结果必须与全量逐字段相等"
        );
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
            baseline_canonical: Vec::new(),
            doc: MtaDoc {
                path: "mem://x".into(),
                title: "t".into(),
                tree,
                manifest: Vec::new(),
                passthrough: Vec::new(),
            },
            resources: ResourceMap::new(),
            headers: false,
            resource_issues: Vec::new(),
            layout_diagnostics: Vec::new(),
            recent_diagnostics: Vec::new(),
            diagnostics_cached: false,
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
            cache: None,
            last_reflow: None,
            last_dirty: None,
            glyph_cache: std::cell::RefCell::new(GlyphCache::default()),
        };
        let idx = me.node_block_index();
        // 标题是第 0 块，正文是第 1 块；Table 与空段落都不占下标
        assert_eq!(
            idx,
            vec![(1usize, 0u32)],
            "只有 Heading 节点进大纲，且块下标必须跳过 Table/空节点"
        );
    }

    // ─────────────────────────────────────────────────────────────
    // V-1 图的生产接线：资源表 → layout_with_resources → items / 光栅墨像素
    // ─────────────────────────────────────────────────────────────

    /// 8×8 不透明黑 PNG（74 字节；容器接线测试用，与 CLI e2e 同一夹具）。
    const DOT_PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 8, 0, 0, 0, 8, 8, 6,
        0, 0, 0, 196, 15, 190, 139, 0, 0, 0, 17, 73, 68, 65, 84, 120, 218, 99, 96, 96, 96, 248, 79,
        0, 143, 4, 5, 0, 130, 72, 63, 193, 149, 116, 84, 103, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66,
        96, 130,
    ];

    fn shell_font() -> Option<Vec<u8>> {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        ))
        .ok()?;
        if bytes.is_empty() {
            None
        } else {
            Some(bytes)
        }
    }

    fn plain_tree() -> Tree {
        Tree {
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
                    id: "par-0002".into(),
                    kind: "Paragraph".into(),
                    parent: Some(0),
                    unknown: false,
                    text: "无图文档：正文第一段。".into(),
                    props: NodeProps::default(),
                },
            ],
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        }
    }

    fn figure_tree(resource: &str) -> Tree {
        Tree {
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
                    id: "par-0002".into(),
                    kind: "Paragraph".into(),
                    parent: Some(0),
                    unknown: false,
                    text: "图前正文。".into(),
                    props: NodeProps::default(),
                },
                Node {
                    id: "fig-0003".into(),
                    kind: "Figure".into(),
                    parent: Some(0),
                    unknown: false,
                    text: resource.into(),
                    props: NodeProps::default(),
                },
                Node {
                    id: "cap-0004".into(),
                    kind: "FigureCaption".into(),
                    parent: Some(0),
                    unknown: false,
                    text: "图说明".into(),
                    props: NodeProps::default(),
                },
                Node {
                    id: "par-0005".into(),
                    kind: "Paragraph".into(),
                    parent: Some(0),
                    unknown: false,
                    text: "图后正文。".into(),
                    props: NodeProps::default(),
                },
            ],
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        }
    }

    fn black_image(width_px: u32, height_px: u32) -> matia_core::doc::resources::DecodedImage {
        let mut rgba = Vec::with_capacity(width_px as usize * height_px as usize * 4);
        for _ in 0..width_px as usize * height_px as usize {
            rgba.extend_from_slice(&[0, 0, 0, 255]);
        }
        matia_core::doc::resources::DecodedImage {
            width_px,
            height_px,
            rgba,
        }
    }

    /// 一级标题 + 图 + 题注 + 正文的单页树：奇数页同时有 Image、页眉（章名）与页脚（页码）。
    fn image_headers_tree() -> Tree {
        let mut nodes = vec![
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
                id: "par-0003".into(),
                kind: "Paragraph".into(),
                parent: Some(0),
                unknown: false,
                text: "图前正文。".into(),
                props: NodeProps::default(),
            },
            Node {
                id: "fig-0004".into(),
                kind: "Figure".into(),
                parent: Some(0),
                unknown: false,
                text: "figs/dot.png".into(),
                props: NodeProps::default(),
            },
            Node {
                id: "cap-0005".into(),
                kind: "FigureCaption".into(),
                parent: Some(0),
                unknown: false,
                text: "图说明".into(),
                props: NodeProps::default(),
            },
            Node {
                id: "par-0006".into(),
                kind: "Paragraph".into(),
                parent: Some(0),
                unknown: false,
                text: "图后正文。".into(),
                props: NodeProps::default(),
            },
        ];
        nodes[1].props.heading_level = Some(1);
        Tree {
            nodes,
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        }
    }

    fn mem_doc(tree: Tree) -> MtaDoc {
        MtaDoc {
            path: "mem://engine-figure".into(),
            title: "engine-figure".into(),
            tree,
            manifest: Vec::new(),
            passthrough: Vec::new(),
        }
    }

    /// 含图文档：`items` 里有 `PageItem::Image`（96dpi 定宽几何）+ 光栅墨像素**多**于无图版，
    /// 且引擎结果与 `layout_with_resources` 的独立复算逐字段相等。
    #[test]
    fn test_resource_document_places_image_and_raster_ink_increases() {
        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let tree = figure_tree("figs/dot.png");
        let mut resources = ResourceMap::new();
        resources.insert("figs/dot.png".into(), black_image(96, 48));

        let engine = ShellEngine::new_with_resources(
            mem_doc(tree.clone()),
            font_bytes.clone(),
            "FONT.otf".into(),
            resources.clone(),
        )
        .expect("含图文档必须能排版");
        let image = engine
            .res()
            .pages
            .iter()
            .flat_map(|page| page.items.iter())
            .find_map(|item| match item {
                PageItem::Image(image) => Some(image),
                _ => None,
            })
            .expect("含图文档必须产 PageItem::Image");
        assert_eq!(
            (image.px_w, image.px_h),
            (96, 48),
            "Image 携带的像素尺寸必须来自解码资源"
        );
        // 96 dpi 定宽：96px × 25400/96 = 25400 毫点；48px → 12700 毫点（整数内容等式）。
        assert_eq!(image.width, Length::from_milli(25_400));
        assert_eq!(image.height, Length::from_milli(12_700));

        // 同一棵树、空资源表：图被跳过（与改前 `layout()` 行为相同），只有文字。
        let without = ShellEngine::new_with_resources(
            mem_doc(tree.clone()),
            font_bytes.clone(),
            "FONT.otf".into(),
            ResourceMap::new(),
        )
        .expect("无图版必须能排版");
        let ink_with = engine
            .rasterize(0, 1024, 1448)
            .expect("含图页光栅化")
            .ink_pixels(16);
        let ink_without = without
            .rasterize(0, 1024, 1448)
            .expect("无图页光栅化")
            .ink_pixels(16);
        assert!(
            ink_with > ink_without,
            "图是黑块，含图版的墨像素必须严格更多：{ink_with} vs {ink_without}"
        );

        // 独立复算：引擎结果 == `layout_with_resources`（同一资源表、同一 setup）。
        let font = FontRef::new(&font_bytes).expect("字体解析");
        let (expected, _diagnostics) =
            matia_core::layout::layout_with_resources(&tree, &font, engine.setup(), &resources)
                .expect("复算排版");
        assert_eq!(
            engine.res(),
            &expected,
            "引擎首次排版必须与 layout_with_resources 逐字段相等"
        );
    }

    /// 无图文档：空资源表走既有缓存路径，结果与自由函数 `layout()` 逐字段相同（改前行为）。
    #[test]
    fn test_no_resource_document_layout_unchanged() {
        use matia_core::layout::layout as layout_doc;

        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let tree = plain_tree();
        let engine = ShellEngine::new_with_resources(
            mem_doc(tree.clone()),
            font_bytes.clone(),
            "FONT.otf".into(),
            ResourceMap::new(),
        )
        .expect("无图文档必须能排版");
        let font = FontRef::new(&font_bytes).expect("字体解析");
        assert_eq!(
            engine.res(),
            &layout_doc(&tree, &font, engine.setup()),
            "资源表为空时引擎结果必须与 layout() 逐字段相同（无图文档零行为变化）"
        );
        assert!(
            engine.res().pages.iter().all(|page| page.items.is_empty()),
            "无图文档的 Page.items 必须为空"
        );
    }

    /// 生产入口：`ShellEngine::new` 从 `doc.path` 读回容器，解出 `resources/**` 并按图排版。
    #[test]
    fn test_open_reads_resources_from_mta_container() {
        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let canonical = "format_version\t3\n\
                         doc-0001\tDocument\t-\t0\t\n\
                         par-0002\tParagraph\t0\t0\t图前正文。\n\
                         fig-0003\tFigure\t0\t0\tfigs/dot.png\n\
                         cap-0004\tFigureCaption\t0\t0\t图说明\n";
        let manifest = br#"{"title":"engine-figure","format_version":3}"#;
        let entries: [(&str, &[u8]); 3] = [
            ("manifest.json", manifest),
            ("content.canonical", canonical.as_bytes()),
            ("resources/figs/dot.png", DOT_PNG),
        ];
        let mta = store_zip(&entries);
        let dir = std::env::temp_dir().join(format!(
            "matia-engine-figure-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let path = dir.join("book.mta");
        std::fs::write(&path, &mta).expect("写测试 .mta");

        let doc = crate::mtafile::open(&path.to_string_lossy()).expect("测试容器必须能打开");
        let engine = ShellEngine::new(doc, font_bytes, "FONT.otf".into()).expect("含图容器排版");
        let found = engine
            .res()
            .pages
            .iter()
            .flat_map(|page| page.items.iter())
            .any(
                |item| matches!(item, PageItem::Image(image) if (image.px_w, image.px_h) == (8, 8)),
            );
        assert!(
            found,
            "`ShellEngine::new` 必须从 .mta 的 resources/** 解出图并产 PageItem::Image"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ─────────────────────────────────────────────────────────────
    // V-2：页眉页脚开关 + GUI 诊断通道
    // ─────────────────────────────────────────────────────────────

    /// 2 页文档：`第一章` 标题 + 30 个单行段落（每段行高 + 段后距约 31.5pt）。
    fn two_page_tree() -> Tree {
        let mut nodes = vec![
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
        ];
        for i in 3..=32u32 {
            nodes.push(Node {
                id: format!("par-{i:04}"),
                kind: "Paragraph".into(),
                parent: Some(0),
                unknown: false,
                text: format!("第{i:02}段填充文字用于控制分页并保持版面稳定可复现"),
                props: NodeProps::default(),
            });
        }
        Tree {
            nodes,
            format_version: matia_core::doc::SUPPORTED_FORMAT,
        }
    }

    /// 一页里的 Furniture 文本（页眉/页脚按 items 顺序）。
    fn furniture_texts(page: &matia_core::layout::Page) -> Vec<&str> {
        page.items
            .iter()
            .filter_map(|item| match item {
                PageItem::Furniture(block) => Some(block.text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// 光栅图的纵向行带里有多少墨像素（灰度 > 0）。
    fn band_ink(img: &RasterImage, rows: std::ops::Range<usize>) -> usize {
        let width = img.width as usize;
        rows.map(|row| &img.gray[row * width..(row + 1) * width])
            .flat_map(|line| line.iter())
            .filter(|value| **value > 0)
            .count()
    }

    /// `headers=1`：`Page.items` 多出 Furniture（奇页章名/偶页书名 + 页脚页码），
    /// 页数/正文档流/字形数不变；GUI 光栅器的页眉带/页脚带有墨。`headers=0` 恢复原结果。
    #[test]
    fn test_headers_switch_adds_furniture_without_changing_pagination() {
        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let tree = two_page_tree();
        let mut engine = ShellEngine::new_with_resources(
            mem_doc(tree.clone()),
            font_bytes.clone(),
            "FONT.otf".into(),
            ResourceMap::new(),
        )
        .expect("首次排版");
        let font = FontRef::new(&font_bytes).expect("字体解析");
        let plain = matia_core::layout::layout(&tree, &font, engine.setup());
        // ① 默认关：与 `layout()` 逐字段相同（既有行为零变化）。
        assert!(!engine.headers(), "headers 默认必须是 false");
        assert_eq!(
            engine.res(),
            &plain,
            "headers=0 时必须与 layout() 逐字段相同"
        );
        assert!(
            engine.res().pages.iter().all(|page| page.items.is_empty()),
            "headers=0 时 Page.items 必须为空"
        );

        // 对照组光栅（同一画布尺寸）。
        let (w, h) = (600u32, 848u32);
        let without = engine.rasterize(0, w, h).expect("无页眉页脚光栅化");

        // ② 开：页数/块/字形不变，items 多出 Furniture。
        engine.set_headers(true).expect("启用页眉页脚");
        assert!(engine.headers());
        let res = engine.res();
        assert_eq!(res.pages.len(), plain.pages.len(), "页眉页脚不得改变页数");
        assert_eq!(
            res.glyph_count, plain.glyph_count,
            "字形数只由正文档流决定（Furniture 不计入 glyph_count）"
        );
        for (with, base) in res.pages.iter().zip(plain.pages.iter()) {
            assert_eq!(with.blocks, base.blocks, "页眉页脚不得进 Page.blocks");
        }
        assert_eq!(res.pages.len(), 2, "夹具必须恰好排 2 页");
        let page1 = furniture_texts(&res.pages[0]);
        let page2 = furniture_texts(&res.pages[1]);
        assert!(
            page1.contains(&"第一章") && page1.contains(&"1"),
            "页 1 页眉=章名、页脚=页码：{page1:?}"
        );
        assert!(
            page2.contains(&"engine-figure") && page2.contains(&"2"),
            "页 2 页眉=manifest 书名、页脚=页码：{page2:?}"
        );

        // ③ GUI 光栅器：页眉带/页脚带在关时纯白、开时有墨（负控制 + 正样本）。
        let with_ink = engine.rasterize(0, w, h).expect("有页眉页脚光栅化");
        let margin = i64::from(engine.setup().margin.milli());
        let offset = if margin >= 0 {
            (margin * 6 + 5) / 10
        } else {
            (margin * 6 - 5) / 10
        };
        let header_baseline = Length::from_milli(-offset as i32);
        let (_, header_y) = with_ink.page_to_px(engine.res(), Length::ZERO, header_baseline);
        let header_rows = 0..(header_y.ceil() as usize + 1);
        let (_, content_bottom_y) =
            with_ink.page_to_px(engine.res(), Length::ZERO, engine.setup().content_height());
        let footer_rows = (content_bottom_y.ceil() as usize + 1)..h as usize;
        assert_eq!(
            band_ink(&without, header_rows.clone()),
            0,
            "headers=0 时页眉带必须纯白"
        );
        assert!(
            band_ink(&with_ink, header_rows) > 0,
            "headers=1 时 GUI 光栅器必须画出页眉字形（页边距区，负 y 不裁剪）"
        );
        assert_eq!(
            band_ink(&without, footer_rows.clone()),
            0,
            "headers=0 时页脚带必须纯白"
        );
        assert!(
            band_ink(&with_ink, footer_rows) > 0,
            "headers=1 时 GUI 光栅器必须画出页脚页码字形"
        );

        // ④ 关回去：结果必须逐字段回到 `layout()`（开关可逆，缓存重建不改变结果）。
        engine.set_headers(false).expect("关闭页眉页脚");
        assert_eq!(
            engine.res(),
            &plain,
            "关闭页眉页脚后必须回到 layout() 的逐字段结果"
        );
        assert!(!engine.headers());
    }

    /// 诊断 summary：缺图（MT-4001）、图超高（MT-2003）各一例，内容点名字符串。
    #[test]
    fn test_diagnostics_summary_reports_missing_and_too_large_figures() {
        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        // ① 缺图：Figure 指向资源表里没有的名字 → 点名字符串 + MT-4001。
        let missing = ShellEngine::new_with_resources(
            mem_doc(figure_tree("figs/absent.png")),
            font_bytes.clone(),
            "FONT.otf".into(),
            ResourceMap::new(),
        )
        .expect("缺图文档仍须排版");
        let summary = missing.diagnostics_summary().expect("缺图必须产诊断");
        assert!(
            summary.contains("figs/absent.png") && summary.contains("MT-4001"),
            "诊断摘要必须点名缺图资源与 MT-4001：{summary}"
        );
        // ② 图超高：注入 8×4000 黑图（96dpi → 1058pt > 70% 版心）→ MT-2003。
        let mut resources = ResourceMap::new();
        resources.insert("figs/huge.png".into(), black_image(8, 4000));
        let too_large = ShellEngine::new_with_resources(
            mem_doc(figure_tree("figs/huge.png")),
            font_bytes,
            "FONT.otf".into(),
            resources,
        )
        .expect("图超高文档仍须排版");
        let summary = too_large.diagnostics_summary().expect("图超高必须产诊断");
        assert!(
            summary.contains("MT-2003"),
            "诊断摘要必须含图超高编号 MT-2003：{summary}"
        );
    }

    /// 生产入口：含坏 `resources/**` 的容器 → `decode_resources` 的 issue 进诊断摘要
    /// （坏图静默跳过不可接受，状态栏必须点名"哪张图 + MT-4001"）。
    #[test]
    fn test_diagnostics_summary_reports_bad_resource_from_container() {
        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let canonical = "format_version\t3\n\
                         doc-0001\tDocument\t-\t0\t\n\
                         par-0002\tParagraph\t0\t0\t坏图容器：正文照排。\n";
        let manifest = br#"{"title":"bad-resource","format_version":3}"#;
        let entries: [(&str, &[u8]); 3] = [
            ("manifest.json", manifest),
            ("content.canonical", canonical.as_bytes()),
            ("resources/figs/bad.png", b"not a png"),
        ];
        let mta = store_zip(&entries);
        let dir = std::env::temp_dir().join(format!(
            "matia-engine-bad-resource-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let path = dir.join("book.mta");
        std::fs::write(&path, &mta).expect("写测试 .mta");

        let doc = crate::mtafile::open(&path.to_string_lossy()).expect("测试容器必须能打开");
        let engine = ShellEngine::new(doc, font_bytes, "FONT.otf".into()).expect("坏图容器排版");
        let summary = engine.diagnostics_summary().expect("坏图必须产诊断");
        assert!(
            summary.contains("figs/bad.png") && summary.contains("MT-4001"),
            "诊断摘要必须点名坏图资源与 MT-4001：{summary}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 多条诊断截断 + 计数；无诊断 → `None`（状态栏 note 保持原样）。
    #[test]
    fn test_diagnostics_summary_truncates_and_is_none_when_clean() {
        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let mut engine = ShellEngine::new_with_resources(
            mem_doc(plain_tree()),
            font_bytes,
            "FONT.otf".into(),
            ResourceMap::new(),
        )
        .expect("正常文档排版");
        // 正常文档：无诊断（`status_note` 什么都不加）。
        assert_eq!(engine.diagnostics_summary(), None, "正常文档不得有诊断");
        // 5 条资源诊断 → 只显示 3 条 + "另 2 条"（不无限拉长状态栏）。
        engine.resource_issues = (0..5)
            .map(|i| ResourceIssue {
                name: format!("figs/bad{i}.png"),
                message: "MT-4001 图像：坏数据".to_string(),
            })
            .collect();
        let summary = engine.diagnostics_summary().expect("有诊断");
        assert!(
            summary.contains("另 2 条"),
            "超过 3 条必须折叠成计数：{summary}"
        );
        assert_eq!(
            summary.matches("图资源").count(),
            3,
            "截断后只显示 3 条条目：{summary}"
        );
        assert!(
            summary.contains("MT-4001"),
            "每条诊断都必须带 MT 编号：{summary}"
        );
    }

    /// R-48：`(code, message)` 相同的诊断去重合并计数（"共 N 处"），不重复占状态栏行；
    /// 不同资源仍各占一条（用户要看到是哪张图）。
    #[test]
    fn test_recent_diagnostics_dedupes_and_counts() {
        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let mut engine = ShellEngine::new_with_resources(
            mem_doc(plain_tree()),
            font_bytes,
            "FONT.otf".into(),
            ResourceMap::new(),
        )
        .expect("正常文档排版");
        let duplicate = ResourceIssue {
            name: "figs/bad.png".to_string(),
            message: "MT-4001 图像：坏数据".to_string(),
        };
        engine.resource_issues = vec![
            duplicate.clone(),
            duplicate,
            ResourceIssue {
                name: "figs/other.png".to_string(),
                message: "MT-4001 图像：坏数据".to_string(),
            },
        ];
        // 直接改私有字段后刷新快照（与生产路径 `set_layout_diagnostics` 同一条刷新入口）。
        engine.refresh_diagnostics();
        let entries = engine.recent_diagnostics();
        assert_eq!(entries.len(), 2, "同一条诊断必须合并：{entries:?}");
        assert_eq!(entries[0].count, 2, "重复出现次数必须计数：{entries:?}");
        let summary = engine.diagnostics_summary().expect("有诊断");
        assert!(
            summary.contains("共 2 处"),
            "摘要必须显示合并计数：{summary}"
        );
        assert!(
            summary.contains("figs/other.png"),
            "不同资源必须各占一条：{summary}"
        );
    }

    /// R-54②：诊断快照从 pub(crate) 字段改为**登记 API**（`recent_diagnostics()`）——
    /// 访问器返回的就是私有字段本身的只读切片（零拷贝借用，不是每调一次现算的新 Vec），
    /// 且内容与唯一真值 [`ShellEngine::build_diagnostic_entries`] 逐条相等。
    #[test]
    fn test_recent_diagnostics_api_matches_field() {
        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let mut engine = ShellEngine::new_with_resources(
            mem_doc(plain_tree()),
            font_bytes,
            "FONT.otf".into(),
            ResourceMap::new(),
        )
        .expect("正常文档排版");
        // 干净文档：登记 API 返回空切片（正常文档零诊断）。
        assert!(
            engine.recent_diagnostics().is_empty(),
            "正常文档的诊断快照必须为空"
        );
        // 注入一条资源诊断并走 R-48 的唯一刷新入口。
        engine.resource_issues = vec![ResourceIssue {
            name: "figs/bad.png".to_string(),
            message: "MT-4001 图像：坏数据".to_string(),
        }];
        engine.refresh_diagnostics();
        let api = engine.recent_diagnostics();
        let field_snapshot: &[DiagnosticEntry] = &engine.recent_diagnostics;
        // ① 登记 API = 私有字段的同一份切片（指针相等 → 只读借用，不复制）。
        assert_eq!(api.len(), field_snapshot.len(), "API 与字段长度必须一致");
        assert_eq!(
            api.as_ptr(),
            field_snapshot.as_ptr(),
            "登记 API 必须直接借用字段切片，而不是复制一份"
        );
        assert_eq!(
            api,
            engine.build_diagnostic_entries().as_slice(),
            "登记 API 的内容必须与唯一真值 build_diagnostic_entries 逐条相等"
        );
        // ② 调用方拿到的是 `&[DiagnosticEntry]`：展示层（app）只能读、不能改快照。
        let _typed: &[DiagnosticEntry] = api;
        assert_eq!(api.len(), 1);
        assert_eq!(api[0].code, "MT-4001");
        assert_eq!(api[0].message, "图资源 figs/bad.png 已跳过");
    }

    /// R-48：含图文档（统一入口）走**缓存增量**时，诊断沿用上次全量建流 → 标注"缓存结果"，
    /// 且摘要不因编辑丢失 MT-2003。
    #[test]
    fn test_cached_diagnostics_are_marked_when_incremental_reuses_cache() {
        use matia_core::edit::doc_map::DocMap;
        use matia_core::edit::layout_cache::DirtySet;

        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        // 8×4000 黑图（96dpi → 1058pt > 70% 版心）→ MT-2003；资源表非空 → 统一入口。
        let tree = figure_tree("figs/huge.png");
        let mut resources = ResourceMap::new();
        resources.insert("figs/huge.png".into(), black_image(8, 4000));
        let mut engine = ShellEngine::new_with_resources(
            mem_doc(tree.clone()),
            font_bytes,
            "FONT.otf".into(),
            resources,
        )
        .expect("图超高文档首次排版");
        let before = engine.diagnostics_summary().expect("图超高必须产诊断");
        assert!(
            before.contains("MT-2003"),
            "首次摘要必须含 MT-2003：{before}"
        );
        assert!(!engine.diagnostics_cached, "首次全量建流是新鲜诊断");
        // 改末段一个字 → 缓存增量（未重建流）。
        let mut edited = tree.clone();
        let last = edited.nodes.len() - 1;
        edited.nodes[last].text.push('。');
        let map = DocMap::build(&edited).expect("DocMap");
        let dirty = DirtySet::from_changed_nodes(&map, &[last], false);
        engine.set_tree(edited);
        engine.relayout_dirty(&dirty).expect("含图增量重排");
        let stats = engine.last_reflow().expect("必须记录增量诊断");
        assert!(!stats.escalated, "改段落文本不得升级全量");
        assert!(
            engine.diagnostics_cached,
            "增量未重建流 → 诊断必须标注缓存结果"
        );
        assert_eq!(
            engine.diagnostics_summary().as_deref(),
            Some(before.as_str()),
            "缓存复用的诊断摘要必须与上次全量逐字相同"
        );
    }

    /// R-54③：**缓存复用时展示摘要必须带「缓存」标注**（状态栏与详情窗口同一句文案），
    /// 新鲜诊断不带标注；标注只追加在末尾，诊断正文逐字节不变（不污染 MT 编号点名）。
    #[test]
    fn test_cached_summary_label_text() {
        use matia_core::edit::doc_map::DocMap;
        use matia_core::edit::layout_cache::DirtySet;

        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        // 8×4000 黑图（96dpi → 1058pt > 70% 版心）→ MT-2003；资源表非空 → 统一入口。
        let tree = figure_tree("figs/huge.png");
        let mut resources = ResourceMap::new();
        resources.insert("figs/huge.png".into(), black_image(8, 4000));
        let mut engine = ShellEngine::new_with_resources(
            mem_doc(tree.clone()),
            font_bytes,
            "FONT.otf".into(),
            resources,
        )
        .expect("图超高文档首次排版");
        // ① 首次全量建流 = 新鲜诊断：展示摘要不含缓存标注。
        let fresh = engine
            .diagnostics_display_summary()
            .expect("图超高必须产诊断");
        assert!(fresh.contains("MT-2003"), "新鲜摘要必须含 MT-2003：{fresh}");
        assert!(
            !fresh.contains("缓存"),
            "首次全量建流是新鲜诊断，不得带缓存标注：{fresh}"
        );
        // ② 改末段一个字 → 缓存增量（未重建流）→ 展示摘要必须追加缓存标注文案。
        let mut edited = tree.clone();
        let last = edited.nodes.len() - 1;
        edited.nodes[last].text.push('。');
        let map = DocMap::build(&edited).expect("DocMap");
        let dirty = DirtySet::from_changed_nodes(&map, &[last], false);
        engine.set_tree(edited);
        engine.relayout_dirty(&dirty).expect("含图增量重排");
        assert!(engine.diagnostics_cached, "增量未重建流 → 诊断来自缓存");
        let cached = engine
            .diagnostics_display_summary()
            .expect("缓存复用仍须显示诊断");
        assert!(
            cached.contains(CACHED_DIAGNOSTICS_NOTE),
            "缓存复用的展示摘要必须含「缓存」标注（状态栏与详情窗口共用文案）：{cached}"
        );
        // ③ 标注只追加在末尾：缓存前后的诊断正文逐字节相同（MT-2003 不因标注丢失）。
        assert!(
            cached.starts_with(fresh.as_str()),
            "缓存标注必须追加在摘要末尾、诊断正文逐字节不变：{cached} vs {fresh}"
        );
        // ④ 原始摘要仍是诊断正文本身（缓存标注只加在展示层，不改诊断内容）。
        assert_eq!(
            engine.diagnostics_summary().as_deref(),
            Some(fresh.as_str()),
            "缓存标注不得改变 diagnostics_summary 的诊断正文"
        );
    }

    /// 含图文档 + `headers=1`（R-39 统一入口）：**图与页眉页脚同时生效**——
    /// `PageItem::Image` 与 `PageItem::Furniture` 同页共存，结果与
    /// `layout_with_options` 独立复算逐字段相等，不再有"保图舍页眉页脚"的降级摘要。
    #[test]
    fn test_headers_switch_on_image_document_keeps_images_and_furniture() {
        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        // 带一级标题的含图树：奇数页页眉 = 章名，页脚 = 页码（与 Image 同页）。
        let tree = image_headers_tree();
        let mut resources = ResourceMap::new();
        resources.insert("figs/dot.png".into(), black_image(96, 48));
        let mut engine = ShellEngine::new_with_resources(
            mem_doc(tree.clone()),
            font_bytes.clone(),
            "FONT.otf".into(),
            resources.clone(),
        )
        .expect("含图文档排版");
        engine
            .set_headers(true)
            .expect("含图文档开页眉页脚不得报错");
        let res = engine.res();
        // ① 图与页眉页脚**同页共存**：含 Image 的那一页必须有 Furniture。
        let image_page = res
            .pages
            .iter()
            .position(|page| {
                page.items
                    .iter()
                    .any(|item| matches!(item, PageItem::Image(_)))
            })
            .expect("含图文档必须保住 PageItem::Image");
        let page = &res.pages[image_page];
        assert!(
            page.items
                .iter()
                .any(|item| matches!(item, PageItem::Furniture(_))),
            "同一页必须同时有 Image 与 Furniture（R-39 组合生效）"
        );
        let texts = furniture_texts(page);
        assert!(
            texts.contains(&"第一章") && texts.contains(&"1"),
            "含图页的页眉=章名、页脚=页码：{texts:?}"
        );
        // ② 独立复算：统一入口（同一资源表 + 页眉页脚）逐字段相等。
        let font = FontRef::new(&font_bytes).expect("字体解析");
        let options = LayoutOptions {
            resources: Some(&resources),
            furniture: Some(FurnitureOpts {
                doc_title: Some("engine-figure"),
                enabled: true,
            }),
        };
        let (expected, diagnostics) =
            matia_core::layout::layout_with_options(&tree, &font, engine.setup(), &options)
                .expect("统一入口复算");
        assert!(
            diagnostics.is_empty(),
            "夹具不应有布局诊断：{diagnostics:?}"
        );
        assert_eq!(
            res, &expected,
            "含图 + headers=1 的引擎结果必须与 layout_with_options 独立复算逐字段相等"
        );
        // ③ 降级告警已删除：正常文档的诊断摘要必须是 None（不是"页眉页脚未启用"）。
        assert_eq!(
            engine.diagnostics_summary(),
            None,
            "统一入口下含图 + headers 不得再产出降级说明"
        );
    }

    // ─────────────────────────────────────────────────────────────
    // R-41③：含图 / 开页眉页脚文档的增量缓存（正确性 = 全量结果）
    // ─────────────────────────────────────────────────────────────

    /// R-41③：**含图文档**改末字 → 走缓存增量（只重排 1 块），结果与"统一入口全量"
    /// (`layout_with_options`) **逐字段相等**，图不丢。
    #[test]
    fn test_incremental_with_figure_matches_full() {
        use matia_core::edit::doc_map::DocMap;
        use matia_core::edit::layout_cache::DirtySet;

        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let font = FontRef::new(&font_bytes).expect("字体解析");
        let tree = figure_tree("figs/dot.png");
        let mut resources = ResourceMap::new();
        resources.insert("figs/dot.png".into(), black_image(96, 48));
        let mut engine = ShellEngine::new_with_resources(
            mem_doc(tree.clone()),
            font_bytes.clone(),
            "FONT.otf".into(),
            resources.clone(),
        )
        .expect("含图文档首次排版");
        let setup = *engine.setup();
        let full = |tree: &Tree| {
            matia_core::layout::layout_with_options(
                tree,
                &font,
                &setup,
                &matia_core::layout::LayoutOptions {
                    resources: Some(&resources),
                    furniture: None,
                },
            )
            .expect("统一入口全量复算")
            .0
        };
        assert_eq!(
            engine.res(),
            &full(&tree),
            "含图首次排版必须与 layout_with_options 逐字段相等"
        );
        let total_blocks: usize = engine
            .res()
            .pages
            .iter()
            .map(|page| page.blocks.len())
            .sum();
        assert!(
            total_blocks > 1,
            "夹具必须有多块（实得 {total_blocks}），否则 rebuilt < total 无意义"
        );

        // 改末段（图后正文）的一个字。
        let mut edited = tree.clone();
        let last = edited.nodes.len() - 1;
        edited.nodes[last].text.push('。');
        let map = DocMap::build(&edited).expect("DocMap");
        let dirty = DirtySet::from_changed_nodes(&map, &[last], false);
        assert!(!dirty.escalated(), "改段落文本不得被 DocMap 升级");
        engine.set_tree(edited.clone());
        engine.relayout_dirty(&dirty).expect("含图增量重排");
        let stats = engine.last_reflow().expect("必须记录增量诊断");
        assert!(
            !stats.escalated,
            "含图文档改一个字不得升级全量（escalated = true 说明缓存键/脏块折算误判）"
        );
        assert_eq!(
            stats.rebuilt_blocks, 1,
            "只重排脏块：rebuilt_blocks 必须 == 1（实得 {}）",
            stats.rebuilt_blocks
        );
        assert!(
            stats.rebuilt_blocks < total_blocks,
            "增量必须只重排少数块：rebuilt={} total={total_blocks}",
            stats.rebuilt_blocks
        );
        assert_eq!(
            engine.res(),
            &full(&edited),
            "含图增量结果必须与全量统一入口逐字段相等（正确性不变量）"
        );
        assert!(
            engine
                .res()
                .pages
                .iter()
                .flat_map(|page| page.items.iter())
                .any(|item| matches!(item, PageItem::Image(_))),
            "增量后图必须还在（不得静默丢图）"
        );
    }

    /// R-41③：**开页眉页脚**的文档改末字 → 走缓存增量，结果（含每页 Furniture）与
    /// "统一入口全量"逐字段相等，页数不变。
    #[test]
    fn test_incremental_with_headers_matches_full() {
        use matia_core::edit::doc_map::DocMap;
        use matia_core::edit::layout_cache::DirtySet;

        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let font = FontRef::new(&font_bytes).expect("字体解析");
        let tree = two_page_tree();
        let mut engine = ShellEngine::new_with_resources(
            mem_doc(tree.clone()),
            font_bytes.clone(),
            "FONT.otf".into(),
            ResourceMap::new(),
        )
        .expect("首次排版");
        engine.set_headers(true).expect("启用页眉页脚");
        let setup = *engine.setup();
        let full = |tree: &Tree| {
            matia_core::layout::layout_with_options(
                tree,
                &font,
                &setup,
                &matia_core::layout::LayoutOptions {
                    resources: None,
                    furniture: Some(matia_core::layout::FurnitureOpts {
                        doc_title: Some("engine-figure"),
                        enabled: true,
                    }),
                },
            )
            .expect("统一入口全量复算")
            .0
        };
        assert_eq!(
            engine.res(),
            &full(&tree),
            "headers 首次全量必须与 layout_with_options 逐字段相等"
        );
        assert_eq!(engine.res().pages.len(), 2, "夹具必须恰好排 2 页");
        let total_blocks: usize = engine
            .res()
            .pages
            .iter()
            .map(|page| page.blocks.len())
            .sum();

        // 改末段一个字。
        let mut edited = tree.clone();
        let last = edited.nodes.len() - 1;
        edited.nodes[last].text.push('。');
        let map = DocMap::build(&edited).expect("DocMap");
        let dirty = DirtySet::from_changed_nodes(&map, &[last], false);
        engine.set_tree(edited.clone());
        engine.relayout_dirty(&dirty).expect("headers 增量重排");
        let stats = engine.last_reflow().expect("必须记录增量诊断");
        assert!(
            !stats.escalated,
            "开页眉页脚的纯文本编辑不得升级全量（escalated = true 说明键误判）"
        );
        assert_eq!(
            stats.rebuilt_blocks, 1,
            "只重排脏块：rebuilt_blocks 必须 == 1（实得 {}）",
            stats.rebuilt_blocks
        );
        assert!(
            stats.rebuilt_blocks < total_blocks,
            "增量必须只重排少数块：rebuilt={} total={total_blocks}",
            stats.rebuilt_blocks
        );
        assert_eq!(
            engine.res(),
            &full(&edited),
            "headers 增量结果必须与全量逐字段相等（含每页 Furniture）"
        );
        // 页眉页脚必须还在（增量落页后按整份结果重算，不是只重排正文）。
        let page1 = furniture_texts(&engine.res().pages[0]);
        assert!(
            page1.contains(&"第一章") && page1.contains(&"1"),
            "增量后页 1 页眉=章名、页脚=页码：{page1:?}"
        );
        assert_eq!(engine.res().pages.len(), 2, "增量不得改页数");
    }

    /// R-41③：**换资源表** → 缓存键变化 → 必须失效并全量；新图生效且结果 == 全量。
    #[test]
    fn test_resource_change_invalidates_cache() {
        use matia_core::edit::doc_map::DocMap;
        use matia_core::edit::layout_cache::DirtySet;

        let Some(font_bytes) = shell_font() else {
            eprintln!("跳过：字体缺失（scripts/bootstrap.sh 未拉字体）");
            return;
        };
        let font = FontRef::new(&font_bytes).expect("字体解析");
        let tree = figure_tree("figs/dot.png");
        let mut resources = ResourceMap::new();
        resources.insert("figs/dot.png".into(), black_image(96, 48));
        let mut engine = ShellEngine::new_with_resources(
            mem_doc(tree.clone()),
            font_bytes.clone(),
            "FONT.otf".into(),
            resources.clone(),
        )
        .expect("含图首次排版");
        let setup = *engine.setup();
        let last = tree.nodes.len() - 1;

        // ① 资源表没变：文本编辑走增量（对照组，证明缓存确实在复用）。
        let mut edited = tree.clone();
        edited.nodes[last].text.push('。');
        let dirty = {
            let map = DocMap::build(&edited).expect("DocMap");
            DirtySet::from_changed_nodes(&map, &[last], false)
        };
        engine.set_tree(edited.clone());
        engine.relayout_dirty(&dirty).expect("资源未变时的增量重排");
        assert!(
            !engine.last_reflow().expect("增量诊断").escalated,
            "资源表未变时文本编辑必须走增量（对照组）"
        );

        // ② 换一张不同尺寸的图（生产路径资源表在打开时固定；这里直接改私有字段
        //    模拟"文档资源变化"，正是缓存键必须挡住的那类输入）。
        let mut new_resources = resources.clone();
        new_resources.insert("figs/dot.png".into(), black_image(32, 64));
        engine.resources = new_resources.clone();
        let mut edited_twice = edited.clone();
        edited_twice.nodes[last].text.push('。');
        let dirty_twice = {
            let map = DocMap::build(&edited_twice).expect("DocMap");
            DirtySet::from_changed_nodes(&map, &[last], false)
        };
        engine.set_tree(edited_twice.clone());
        engine.relayout_dirty(&dirty_twice).expect("换资源后重排");
        let stats = engine.last_reflow().expect("必须记录增量诊断");
        assert!(
            stats.escalated,
            "资源表内容变化必须失效并全量（escalated=false 说明旧图被误复用）"
        );
        let options = matia_core::layout::LayoutOptions {
            resources: Some(&new_resources),
            furniture: None,
        };
        let expected =
            matia_core::layout::layout_with_options(&edited_twice, &font, &setup, &options)
                .expect("统一入口全量复算")
                .0;
        assert_eq!(
            engine.res(),
            &expected,
            "换资源后结果必须 == 全量统一入口（新图生效）"
        );
        let image = engine
            .res()
            .pages
            .iter()
            .flat_map(|page| page.items.iter())
            .find_map(|item| match item {
                PageItem::Image(image) => Some(image),
                _ => None,
            })
            .expect("换图后必须仍有 PageItem::Image");
        assert_eq!(
            (image.px_w, image.px_h),
            (32, 64),
            "新资源表必须生效（换资源不得复用旧图的像素尺寸）"
        );
    }

    /// 最小 STORE zip 写入器（测试专用；容器层不校验 CRC）。
    fn store_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = out.len() as u32;
            let name_len = name.len() as u16;
            let size = data.len() as u32;
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(&[0, 0]); // STORE
            out.extend_from_slice(&[0, 0, 0, 0]);
            out.extend_from_slice(&[0, 0, 0, 0]); // crc
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            central.extend_from_slice(b"PK\x01\x02");
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&[0, 0]);
            central.extend_from_slice(&[0, 0]);
            central.extend_from_slice(&[0, 0, 0, 0]);
            central.extend_from_slice(&[0, 0, 0, 0]); // crc
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&[0, 0]); // extra
            central.extend_from_slice(&[0, 0]); // comment
            central.extend_from_slice(&[0, 0]); // disk
            central.extend_from_slice(&[0, 0]); // internal attrs
            central.extend_from_slice(&[0, 0, 0, 0]); // external attrs
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let central_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&central_offset.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }
}
