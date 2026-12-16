//! 首批 20 个类型化插件能力端口。
//!
//! 每个方法的 Rust 参数/结果类型就是 RPC schema 的边界；宿主执行前按明确权限门控。
//! 图形、图像、动画及部分布局/export 后端仍是确定性 Mock，不代表真实引擎已接入。
#![deny(missing_docs)]

use std::collections::BTreeMap;

use matia_core::compute;

use crate::plugin_api::{
    DocumentApi, GrantSet, HostDocApi, NodeView, PluginApiCode, PluginApiError, PluginPermission,
    Selection, WalkOrder,
};

/// API 面版本。
pub const CAPABILITY_API_VERSION: &str = "1.0";
/// 首批实现的方法数。
pub const INITIAL_METHOD_COUNT: usize = 20;

/// 五域能力方法标识；每个变体对应一个有类型 schema 的 RPC 方法。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CapabilityMethod {
    /// doc.get_node。
    DocGetNode,
    /// doc.walk。
    DocWalk,
    /// doc.children。
    DocChildren,
    /// doc.get_text。
    DocGetText,
    /// doc.get_props。
    DocGetProps,
    /// doc.selection。
    DocSelection,
    /// layout.page_count。
    LayoutPageCount,
    /// layout.page_geom。
    LayoutPageGeom,
    /// export.export。
    Export,
    /// graphics.figure_create。
    GraphicsFigureCreate,
    /// graphics.path_build。
    GraphicsPathBuild,
    /// graphics.measure。
    GraphicsMeasure,
    /// image.decode。
    ImageDecode,
    /// image.metadata。
    ImageMetadata,
    /// image.thumbnail。
    ImageThumbnail,
    /// anim.timeline_create。
    AnimTimelineCreate,
    /// anim.sample。
    AnimSample,
    /// ui.panel_register。
    UiPanelRegister,
    /// ui.workspace_register。
    UiWorkspaceRegister,
    /// compute.sum。
    ComputeSum,
}

impl CapabilityMethod {
    /// RPC 方法名（schema ID）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DocGetNode => "doc.get_node",
            Self::DocWalk => "doc.walk",
            Self::DocChildren => "doc.children",
            Self::DocGetText => "doc.get_text",
            Self::DocGetProps => "doc.get_props",
            Self::DocSelection => "doc.selection",
            Self::LayoutPageCount => "layout.page_count",
            Self::LayoutPageGeom => "layout.page_geom",
            Self::Export => "export.export",
            Self::GraphicsFigureCreate => "graphics.figure_create",
            Self::GraphicsPathBuild => "graphics.path_build",
            Self::GraphicsMeasure => "graphics.measure",
            Self::ImageDecode => "image.decode",
            Self::ImageMetadata => "image.metadata",
            Self::ImageThumbnail => "image.thumbnail",
            Self::AnimTimelineCreate => "anim.timeline_create",
            Self::AnimSample => "anim.sample",
            Self::UiPanelRegister => "ui.panel_register",
            Self::UiWorkspaceRegister => "ui.workspace_register",
            Self::ComputeSum => "compute.sum",
        }
    }

    /// 方法所需权限。导出按请求格式检查，计算由宿主沙箱直接执行。
    pub const fn authorization(self) -> CapabilityAuthorization {
        use CapabilityAuthorization::{ExportFormat, Granted, Sandbox};
        match self {
            Self::DocGetNode
            | Self::DocWalk
            | Self::DocChildren
            | Self::DocGetText
            | Self::DocGetProps
            | Self::DocSelection => Granted(PluginPermission::DocRead),
            Self::LayoutPageCount | Self::LayoutPageGeom => Granted(PluginPermission::LayoutRead),
            Self::Export => ExportFormat,
            Self::GraphicsFigureCreate | Self::GraphicsPathBuild | Self::GraphicsMeasure => {
                Granted(PluginPermission::GraphicsWrite)
            }
            Self::ImageDecode | Self::ImageMetadata | Self::ImageThumbnail => {
                Granted(PluginPermission::ImageRead)
            }
            Self::AnimTimelineCreate | Self::AnimSample => Granted(PluginPermission::AnimWrite),
            Self::UiPanelRegister => Granted(PluginPermission::UiMenu),
            Self::UiWorkspaceRegister => Granted(PluginPermission::UiWorkspace),
            Self::ComputeSum => Sandbox,
        }
    }
}

/// 方法的授权方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityAuthorization {
    /// 需要宿主已授权的权限。
    Granted(PluginPermission),
    /// 需要请求格式对应的 `export.*` 权限。
    ExportFormat,
    /// 纯宿主沙箱计算，无需授权。
    Sandbox,
}

/// 类型化能力调用错误；稳定错误码复用插件权限拒绝 `MT-7003`。
pub type CapabilityResult<T> = Result<T, PluginApiError>;

/// 图形/排版的定点矩形，坐标和尺寸均为 1/1000pt。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectSchema {
    /// 左侧坐标。
    pub x_milli_pt: i32,
    /// 顶端坐标。
    pub y_milli_pt: i32,
    /// 宽度。
    pub width_milli_pt: i32,
    /// 高度。
    pub height_milli_pt: i32,
}

/// 图像元信息。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageMetadataSchema {
    /// 像素宽。
    pub width: u32,
    /// 像素高。
    pub height: u32,
    /// MIME 类型。
    pub mime: ImageMime,
}

/// 解码后的宿主图像资源及其只读元信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedImage {
    /// 用于图像查询的资源 ID。
    pub id: String,
    /// 可直接读取的图像元信息。
    pub metadata: ImageMetadataSchema,
}

/// 已允许的图像格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageMime {
    /// PNG。
    Png,
    /// JPEG。
    Jpeg,
    /// WebP。
    Webp,
}

/// UI 面板的声明式白名单类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    /// 只读大纲。
    Outline,
    /// 只读画布。
    Canvas,
    /// 属性表。
    Props,
    /// 列表。
    List,
    /// 表格。
    Table,
    /// 表单。
    Form,
    /// 日志。
    Log,
    /// 预览。
    Preview,
    /// 只读时间线。
    Timeline,
    /// 答题卡。
    AnswerSheet,
    /// 统计。
    Stats,
}

/// 声明式面板注册输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelRegistration {
    /// 插件命名空间下的面板 ID。
    pub id: String,
    /// 面板标题。
    pub title: String,
    /// 只允许宿主已知的数据绑定 ID。
    pub source: Option<String>,
    /// 允许的面板种类。
    pub kind: PanelKind,
}

/// 声明式工作区注册输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRegistration {
    /// 插件命名空间下的工作区 ID。
    pub id: String,
    /// 展示名。
    pub label: String,
    /// 面板 ID 列表。
    pub panels: Vec<String>,
}

/// 可测的五域 Mock/运行时端口。
///
/// 用关联运行时接口保留真实后端替换点；默认的 [`MockCapabilityRuntime`] 提供确定性结果。
pub trait CapabilityRuntime {
    /// layout.page_count。
    fn page_count(&mut self) -> usize;
    /// layout.page_geom。
    fn page_geom(&mut self, page: usize) -> Option<RectSchema>;
    /// export.export(format, options)。
    fn export(
        &mut self,
        format: ExportFormat,
        options: &ExportOptions,
    ) -> CapabilityResult<Vec<u8>>;
    /// graphics.figure_create。
    fn figure_create(&mut self, kind: &str, bounds: RectSchema) -> String;
    /// graphics.path_build。
    fn path_build(&mut self, commands: &[PathCommand]) -> Result<usize, &'static str>;
    /// graphics.measure。
    fn measure(&mut self, figure_id: &str) -> Option<RectSchema>;
    /// image.decode。
    fn image_decode(&mut self, bytes: &[u8]) -> Result<DecodedImage, &'static str>;
    /// image.metadata。
    fn image_metadata(&mut self, image_id: &str) -> Option<ImageMetadataSchema>;
    /// image.thumbnail。
    fn image_thumbnail(&mut self, image_id: &str, max_edge: u32) -> Option<Vec<u8>>;
    /// anim.timeline_create。
    fn timeline_create(&mut self, name: &str, duration_ms: u64) -> String;
    /// anim.sample。
    fn sample(&mut self, timeline_id: &str, at_ms: u64) -> Option<AnimationSample>;
}

/// 导出格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// PDF。
    Pdf,
    /// SVG。
    Svg,
    /// HTML。
    Html,
}

impl ExportFormat {
    /// 导出格式对应的权限。
    pub const fn permission(self) -> PluginPermission {
        match self {
            Self::Pdf => PluginPermission::ExportPdf,
            Self::Svg => PluginPermission::ExportSvg,
            Self::Html => PluginPermission::ExportHtml,
        }
    }
}

/// 导出选项。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportOptions {
    /// 可选标题。
    pub title: Option<String>,
}

/// 有限路径指令 schema。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathCommand {
    /// 移动到定点坐标。
    MoveTo(i32, i32),
    /// 直线到定点坐标。
    LineTo(i32, i32),
    /// 闭合子路径。
    Close,
}

/// 动画时间点采样结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimationSample {
    /// 采样时间（毫秒）。
    pub at_ms: u64,
    /// 线性插值权重，千分比定点。
    pub progress_permille: u16,
}

/// 确定性 Mock 后端；不声称真实 graphics/image/anim 引擎已经接入。
#[derive(Debug, Default)]
pub struct MockCapabilityRuntime {
    figures: BTreeMap<String, RectSchema>,
    images: BTreeMap<String, ImageMetadataSchema>,
    timelines: BTreeMap<String, u64>,
    next_id: u64,
}

impl MockCapabilityRuntime {
    /// 构造空 Mock。
    pub fn new() -> Self {
        Self::default()
    }

    fn id(&mut self, prefix: &str) -> String {
        self.next_id += 1;
        format!("{prefix}-{:04}", self.next_id)
    }
}

impl CapabilityRuntime for MockCapabilityRuntime {
    fn page_count(&mut self) -> usize {
        1
    }
    fn page_geom(&mut self, page: usize) -> Option<RectSchema> {
        (page == 0).then_some(RectSchema {
            x_milli_pt: 0,
            y_milli_pt: 0,
            width_milli_pt: 595_276,
            height_milli_pt: 841_890,
        })
    }
    fn export(
        &mut self,
        format: ExportFormat,
        options: &ExportOptions,
    ) -> CapabilityResult<Vec<u8>> {
        let title = options.title.as_deref().unwrap_or_default();
        Ok(format!(
            "MOCK:{}:{title}",
            match format {
                ExportFormat::Pdf => "pdf",
                ExportFormat::Svg => "svg",
                ExportFormat::Html => "html",
            }
        )
        .into_bytes())
    }
    fn figure_create(&mut self, _kind: &str, bounds: RectSchema) -> String {
        let id = self.id("figure");
        self.figures.insert(id.clone(), bounds);
        id
    }
    fn path_build(&mut self, commands: &[PathCommand]) -> Result<usize, &'static str> {
        if !commands.is_empty() && !matches!(commands.first(), Some(PathCommand::MoveTo(_, _))) {
            return Err("path must begin with MoveTo");
        }
        Ok(commands.len())
    }
    fn measure(&mut self, figure_id: &str) -> Option<RectSchema> {
        self.figures.get(figure_id).copied()
    }
    fn image_decode(&mut self, bytes: &[u8]) -> Result<DecodedImage, &'static str> {
        if bytes.len() < 24 || &bytes[..16] != b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR" {
            return Err("invalid PNG header");
        }
        let width = u32::from_be_bytes(bytes[16..20].try_into().map_err(|_| "invalid PNG width")?);
        let height =
            u32::from_be_bytes(bytes[20..24].try_into().map_err(|_| "invalid PNG height")?);
        if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
            return Err("invalid PNG dimensions");
        }
        let metadata = ImageMetadataSchema {
            width,
            height,
            mime: ImageMime::Png,
        };
        let id = self.id("image");
        self.images.insert(id.clone(), metadata);
        Ok(DecodedImage { id, metadata })
    }
    fn image_metadata(&mut self, image_id: &str) -> Option<ImageMetadataSchema> {
        self.images.get(image_id).copied()
    }
    fn image_thumbnail(&mut self, image_id: &str, max_edge: u32) -> Option<Vec<u8>> {
        (max_edge > 0 && self.images.contains_key(image_id))
            .then(|| format!("MOCK-THUMBNAIL:{image_id}:{max_edge}").into_bytes())
    }
    fn timeline_create(&mut self, _name: &str, duration_ms: u64) -> String {
        let id = self.id("timeline");
        self.timelines.insert(id.clone(), duration_ms);
        id
    }
    fn sample(&mut self, timeline_id: &str, at_ms: u64) -> Option<AnimationSample> {
        let duration = *self.timelines.get(timeline_id)?;
        if duration == 0 {
            return None;
        }
        Some(AnimationSample {
            at_ms: at_ms.min(duration),
            progress_permille: ((u128::from(at_ms.min(duration)) * 1000) / u128::from(duration))
                as u16,
        })
    }
}

/// 带授权快照的能力宿主。
pub struct CapabilityHost<R> {
    plugin_id: String,
    grants: GrantSet,
    runtime: R,
    panels: BTreeMap<String, PanelRegistration>,
    workspaces: BTreeMap<String, WorkspaceRegistration>,
}

impl<R: CapabilityRuntime> CapabilityHost<R> {
    /// 初始化宿主；权限缺省为调用方提供的授权集合。
    pub fn new(plugin_id: impl Into<String>, grants: GrantSet, runtime: R) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            grants,
            runtime,
            panels: BTreeMap::new(),
            workspaces: BTreeMap::new(),
        }
    }

    fn authorize(&self, method: CapabilityMethod) -> CapabilityResult<()> {
        match method.authorization() {
            CapabilityAuthorization::Granted(permission) => self.grants.check(permission),
            CapabilityAuthorization::Sandbox => Ok(()),
            CapabilityAuthorization::ExportFormat => Err(PluginApiError {
                code: PluginApiCode::PermissionDenied,
                detail: "export format required for authorization".into(),
            }),
        }
    }
    fn invalid(detail: impl Into<String>) -> PluginApiError {
        PluginApiError {
            code: PluginApiCode::InvalidReference,
            detail: detail.into(),
        }
    }

    fn authorize_doc(
        &self,
        method: CapabilityMethod,
        doc: &HostDocApi<'_>,
    ) -> CapabilityResult<()> {
        self.authorize(method)?;
        if self.plugin_id != doc.plugin_id() {
            return Err(PluginApiError {
                code: PluginApiCode::PermissionDenied,
                detail: "document port belongs to another plugin".into(),
            });
        }
        Ok(())
    }

    /// doc.get_node(id) -> NodeView|null。
    pub fn doc_get_node(
        &self,
        doc: &HostDocApi<'_>,
        id: &str,
    ) -> CapabilityResult<Option<NodeView>> {
        self.authorize_doc(CapabilityMethod::DocGetNode, doc)?;
        doc.capability_get(id)
    }
    /// doc.walk(start, kind, order) -> NodeView[]；Tier B/C 按 128 节点/钩子计费。
    pub fn doc_walk(
        &self,
        doc: &HostDocApi<'_>,
        start: Option<&str>,
        kind: Option<&str>,
        order: WalkOrder,
    ) -> CapabilityResult<Vec<NodeView>> {
        self.authorize_doc(CapabilityMethod::DocWalk, doc)?;
        doc.capability_walk(start, kind, order)
    }
    /// doc.children(parent, kind) -> NodeView[]；沿用现有节点预算。
    pub fn doc_children(
        &self,
        doc: &HostDocApi<'_>,
        parent: &str,
        kind: Option<&str>,
    ) -> CapabilityResult<Vec<NodeView>> {
        self.authorize_doc(CapabilityMethod::DocChildren, doc)?;
        doc.children(parent, kind)
    }
    /// doc.get_text(id, deep) -> UTF-8 string。
    pub fn doc_get_text(
        &self,
        doc: &HostDocApi<'_>,
        id: &str,
        deep: bool,
    ) -> CapabilityResult<String> {
        self.authorize_doc(CapabilityMethod::DocGetText, doc)?;
        doc.capability_text(id, deep)
    }
    /// doc.get_props(id) -> string map or None. Matches the v1 `NodeView.props`
    /// projection: an existing node has an empty map until the props channel is available.
    pub fn doc_get_props(
        &self,
        doc: &HostDocApi<'_>,
        id: &str,
    ) -> CapabilityResult<Option<BTreeMap<String, String>>> {
        self.authorize_doc(CapabilityMethod::DocGetProps, doc)?;
        doc.capability_get_props(id)
    }
    /// doc.selection() -> owned block-level selection or None.
    pub fn doc_selection(&self, doc: &HostDocApi<'_>) -> CapabilityResult<Option<Selection>> {
        self.authorize_doc(CapabilityMethod::DocSelection, doc)?;
        doc.capability_selection()
    }

    /// layout.page_count() -> unsigned page count（Mock 可测）。
    pub fn layout_page_count(&mut self) -> CapabilityResult<usize> {
        self.authorize(CapabilityMethod::LayoutPageCount)?;
        Ok(self.runtime.page_count())
    }
    /// layout.page_geom(page) -> Rect|null。
    pub fn layout_page_geom(&mut self, page: usize) -> CapabilityResult<Option<RectSchema>> {
        self.authorize(CapabilityMethod::LayoutPageGeom)?;
        Ok(self.runtime.page_geom(page))
    }
    /// export.export(format, options) -> bytes, never a filesystem write.
    pub fn export(
        &mut self,
        format: ExportFormat,
        options: &ExportOptions,
    ) -> CapabilityResult<Vec<u8>> {
        self.grants.check(format.permission())?;
        if options
            .title
            .as_ref()
            .is_some_and(|title| title.chars().count() > 256)
        {
            return Err(Self::invalid("export: title exceeds 256 characters"));
        }
        self.runtime.export(format, options)
    }
    /// graphics.figure_create(kind, bounds) -> opaque figure id。
    pub fn graphics_figure_create(
        &mut self,
        kind: &str,
        bounds: RectSchema,
    ) -> CapabilityResult<String> {
        self.authorize(CapabilityMethod::GraphicsFigureCreate)?;
        if kind.is_empty()
            || kind.len() > 64
            || bounds.width_milli_pt <= 0
            || bounds.height_milli_pt <= 0
        {
            return Err(Self::invalid("graphics.figure_create: invalid kind/bounds"));
        }
        Ok(self.runtime.figure_create(kind, bounds))
    }
    /// graphics.path_build(commands) -> segment count；路径 schema 必须以 MoveTo 起始。
    pub fn graphics_path_build(&mut self, commands: &[PathCommand]) -> CapabilityResult<usize> {
        self.authorize(CapabilityMethod::GraphicsPathBuild)?;
        if commands.len() > 4096 {
            return Err(Self::invalid("graphics.path_build: command limit 4096"));
        }
        self.runtime.path_build(commands).map_err(Self::invalid)
    }
    /// graphics.measure(figure_id) -> Rect|null。
    pub fn graphics_measure(&mut self, id: &str) -> CapabilityResult<Option<RectSchema>> {
        self.authorize(CapabilityMethod::GraphicsMeasure)?;
        Ok(self.runtime.measure(id))
    }
    /// image.decode(png) -> resource and metadata；Mock 限 PNG 首部。
    pub fn image_decode(&mut self, bytes: &[u8]) -> CapabilityResult<DecodedImage> {
        self.authorize(CapabilityMethod::ImageDecode)?;
        if bytes.len() > 8 * 1024 * 1024 {
            return Err(Self::invalid("image.decode: byte limit 8388608"));
        }
        self.runtime.image_decode(bytes).map_err(Self::invalid)
    }
    /// image.metadata(id) -> metadata|null。
    pub fn image_metadata(&mut self, id: &str) -> CapabilityResult<Option<ImageMetadataSchema>> {
        self.authorize(CapabilityMethod::ImageMetadata)?;
        Ok(self.runtime.image_metadata(id))
    }
    /// image.thumbnail(id, max_edge) -> encoded Mock bytes|null。
    pub fn image_thumbnail(
        &mut self,
        id: &str,
        max_edge: u32,
    ) -> CapabilityResult<Option<Vec<u8>>> {
        self.authorize(CapabilityMethod::ImageThumbnail)?;
        if !(1..=4096).contains(&max_edge) {
            return Err(Self::invalid("image.thumbnail: max_edge must be 1..=4096"));
        }
        Ok(self.runtime.image_thumbnail(id, max_edge))
    }
    /// anim.timeline_create(name, duration_ms) -> opaque timeline id。
    pub fn anim_timeline_create(
        &mut self,
        name: &str,
        duration_ms: u64,
    ) -> CapabilityResult<String> {
        self.authorize(CapabilityMethod::AnimTimelineCreate)?;
        if name.is_empty() || name.len() > 128 || duration_ms == 0 {
            return Err(Self::invalid("anim.timeline_create: invalid name/duration"));
        }
        Ok(self.runtime.timeline_create(name, duration_ms))
    }
    /// anim.sample(id, at_ms) -> deterministic sample|null。
    pub fn anim_sample(
        &mut self,
        id: &str,
        at_ms: u64,
    ) -> CapabilityResult<Option<AnimationSample>> {
        self.authorize(CapabilityMethod::AnimSample)?;
        Ok(self.runtime.sample(id, at_ms))
    }
    /// ui.panel_register(schema) -> panel id；仅接受枚举中的声明式类型。
    pub fn ui_panel_register(&mut self, panel: PanelRegistration) -> CapabilityResult<String> {
        self.authorize(CapabilityMethod::UiPanelRegister)?;
        Self::validate_name(&panel.id, "panel")?;
        if panel.title.is_empty()
            || panel.title.chars().count() > 64
            || panel.source.as_ref().is_some_and(|s| {
                s.is_empty()
                    || s.len() > 128
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            })
            || self.panels.len() >= 32
        {
            return Err(Self::invalid("ui.panel_register: invalid title/source"));
        }
        let id = format!("{}.{}", self.plugin_id, panel.id);
        if self.panels.contains_key(&id) {
            return Err(Self::invalid("ui.panel_register: duplicate id"));
        }
        self.panels.insert(id.clone(), panel);
        Ok(id)
    }
    /// ui.workspace_register(schema) -> namespaced workspace id。
    pub fn ui_workspace_register(
        &mut self,
        workspace: WorkspaceRegistration,
    ) -> CapabilityResult<String> {
        self.authorize(CapabilityMethod::UiWorkspaceRegister)?;
        Self::validate_name(&workspace.id, "workspace")?;
        if workspace.label.is_empty()
            || workspace.label.chars().count() > 64
            || workspace.panels.is_empty()
            || workspace.panels.len() > 32
        {
            return Err(Self::invalid("ui.workspace_register: invalid label/panels"));
        }
        for panel in &workspace.panels {
            if !self.panels.contains_key(panel) {
                return Err(Self::invalid("ui.workspace_register: unknown panel"));
            }
        }
        let id = format!("{}.{}", self.plugin_id, workspace.id);
        if self.workspaces.contains_key(&id) {
            return Err(Self::invalid("ui.workspace_register: duplicate id"));
        }
        self.workspaces.insert(id.clone(), workspace);
        Ok(id)
    }
    /// compute.sum(values) -> saturated i64 sum; pure host sandbox, no permission.
    pub fn compute_sum(&self, values: &[i64]) -> i64 {
        compute::sum(values)
    }

    fn validate_name(name: &str, what: &str) -> CapabilityResult<()> {
        if name.is_empty()
            || name.len() > 64
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            return Err(Self::invalid(format!("{what} id is invalid")));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "capability_api_tests.rs"]
mod tests;
