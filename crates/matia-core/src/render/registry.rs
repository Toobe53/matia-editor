// SPDX-License-Identifier: Apache-2.0
//! 导出器注册表（M4：强制只有一个接入点）。
//!
//! **唯一扩展点**：新增一种输出格式 = 实现 `Exporter` + 在 `Registry::with_builtin()`
//! 里加一行注册。**不得修改** `render/` 之外的任何文件（验收判据，见开发文档 §22）。
#![deny(missing_docs)]

use crate::error::{Code, MatiaError, Result};
use crate::layout::LayoutResult;
use skrifa::FontRef;
use std::collections::BTreeMap;

/// 导出格式标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum ExporterId {
    /// 矢量多页 PDF
    Pdf,
    /// 单页/多页 SVG
    Svg,
    /// 单文件 HTML（含时间轴）
    Html,
}

impl std::fmt::Display for ExporterId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl ExportOpts {
    /// 构造（non_exhaustive 后外部不能用 struct literal）
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
        }
    }
}

impl ExporterId {
    /// 命令行/文件名用的短名
    pub fn as_str(self) -> &'static str {
        match self {
            ExporterId::Pdf => "pdf",
            ExporterId::Svg => "svg",
            ExporterId::Html => "html",
        }
    }
    /// 从短名解析
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pdf" => Some(ExporterId::Pdf),
            "svg" => Some(ExporterId::Svg),
            "html" => Some(ExporterId::Html),
            _ => None,
        }
    }
}

/// 单项能力（用于"装不下什么"的机器可读表达）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Capability {
    /// 表格
    Tables,
    /// 分栏
    Columns,
    /// 公式
    Math,
    /// 浮动图
    Floats,
    /// 可检索文本层
    TextLayer,
    /// 动效
    Animation,
}

/// 某格式"装得下什么"——决定导出前能否警告，而不是导完才发现丢内容。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// 能装下表格
    pub tables: bool,
    /// 能装下分栏
    pub columns: bool,
    /// 能装下公式
    pub math: bool,
    /// 能装下浮动图
    pub floats: bool,
    /// 有可检索文本层
    pub text_layer: bool,
    /// 有时间轴/动效
    pub animation: bool,
}

impl Capabilities {
    /// 全能力（PDF 的印刷形态）
    pub const PRINT: Self = Self {
        tables: true,
        columns: true,
        math: true,
        floats: true,
        text_layer: true,
        animation: false,
    };
    /// 全 false
    pub const NONE: Self = Self {
        tables: false,
        columns: false,
        math: false,
        floats: false,
        text_layer: false,
        animation: false,
    };
    /// 屏幕阅读形态
    pub const SCREEN: Self = Self {
        tables: true,
        columns: true,
        math: true,
        floats: true,
        text_layer: true,
        animation: true,
    };
    /// 判断某文档需要但本格式装不下的能力（返回机器可读枚举，文案由 i18n 取）
    pub fn missing(&self, need: &Capabilities) -> Vec<Capability> {
        let mut v = Vec::new();
        if need.tables && !self.tables {
            v.push(Capability::Tables);
        }
        if need.columns && !self.columns {
            v.push(Capability::Columns);
        }
        if need.math && !self.math {
            v.push(Capability::Math);
        }
        if need.floats && !self.floats {
            v.push(Capability::Floats);
        }
        if need.text_layer && !self.text_layer {
            v.push(Capability::TextLayer);
        }
        if need.animation && !self.animation {
            v.push(Capability::Animation);
        }
        v
    }
}

/// 导出参数。
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ExportOpts {
    /// 文档标题（用于 HTML `<title>`）
    pub title: String,
}

impl Default for ExportOpts {
    fn default() -> Self {
        Self {
            title: "Matia 文档".to_string(),
        }
    }
}

/// **唯一扩展点**：所有输出格式都实现这个 trait。
pub trait Exporter: Send + Sync {
    /// 格式标识
    fn id(&self) -> ExporterId;
    /// 能力声明（有默认实现：新增方法不破坏既有实现者，§32 R2）
    fn capabilities(&self) -> Capabilities {
        Capabilities::NONE
    }
    /// 执行导出
    fn export(&self, res: &LayoutResult, font: &FontRef<'_>, opts: &ExportOpts) -> Result<Vec<u8>>;
}

/// PDF 导出器
pub struct PdfExporter;
impl Exporter for PdfExporter {
    fn id(&self) -> ExporterId {
        ExporterId::Pdf
    }
    fn capabilities(&self) -> Capabilities {
        // 当前用字形轮廓填充，**没有文本层**（M1 嵌入字体后改回 PRINT）
        Capabilities {
            text_layer: false,
            ..Capabilities::PRINT
        }
    }
    fn export(&self, res: &LayoutResult, font: &FontRef<'_>, _o: &ExportOpts) -> Result<Vec<u8>> {
        Ok(crate::render::pdf::layout_to_pdf(res, font))
    }
}

/// SVG 导出器
pub struct SvgExporter;
impl Exporter for SvgExporter {
    fn id(&self) -> ExporterId {
        ExporterId::Svg
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::PRINT
    }
    fn export(&self, res: &LayoutResult, font: &FontRef<'_>, _o: &ExportOpts) -> Result<Vec<u8>> {
        Ok(crate::render::svg::all_pages_to_svg(res, font).into_bytes())
    }
}

/// 单文件 HTML 导出器
pub struct HtmlExporter;
impl Exporter for HtmlExporter {
    fn id(&self) -> ExporterId {
        ExporterId::Html
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities::SCREEN
    }
    fn export(&self, res: &LayoutResult, font: &FontRef<'_>, o: &ExportOpts) -> Result<Vec<u8>> {
        Ok(crate::render::html::to_single_html(
            &o.title,
            res,
            font,
            &crate::render::html::Timeline::default(),
        )
        .into_bytes())
    }
}

/// 导出器注册表。
pub struct Registry {
    map: BTreeMap<ExporterId, Box<dyn Exporter>>,
}

impl Registry {
    /// 空表（测试用）
    pub fn empty() -> Self {
        Self {
            map: BTreeMap::new(),
        }
    }
    /// 内置三种（生产用）
    pub fn with_builtin() -> Self {
        let mut r = Self::empty();
        r.register(Box::new(PdfExporter));
        r.register(Box::new(SvgExporter));
        r.register(Box::new(HtmlExporter));
        r
    }
    /// 注册（同 ID 覆盖，便于测试替换）
    pub fn register(&mut self, e: Box<dyn Exporter>) {
        self.map.insert(e.id(), e);
    }
    /// 按 ID 查
    pub fn get(&self, id: ExporterId) -> Option<&dyn Exporter> {
        self.map.get(&id).map(|b| b.as_ref())
    }
    /// 已注册的 ID（按字典序，保证输出稳定）
    pub fn ids(&self) -> Vec<ExporterId> {
        self.map.keys().copied().collect()
    }
    /// 导出：先做能力检查，缺能力直接报 MT-4001（**导完才发现丢内容**是更糟的失败）
    pub fn export(
        &self,
        id: ExporterId,
        res: &LayoutResult,
        font: &FontRef<'_>,
        opts: &ExportOpts,
        need: &Capabilities,
    ) -> Result<Vec<u8>> {
        let e = self.get(id).ok_or_else(|| {
            MatiaError::new(
                Code::ExportUnsupported,
                format!("unregistered exporter: {}", id.as_str()),
            )
        })?;
        let missing = e.capabilities().missing(need);
        if !missing.is_empty() {
            return Err(MatiaError::new(
                Code::ExportUnsupported,
                format!("{} missing capabilities: {:?}", id.as_str(), missing),
            ));
        }
        e.export(res, font, opts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_registry_has_three_builtin_exporters() {
        let r = Registry::with_builtin();
        assert_eq!(r.ids().len(), 3);
        assert!(r.get(ExporterId::Pdf).is_some());
        assert!(r.get(ExporterId::Html).is_some());
    }

    #[test]
    fn test_capability_gap_is_reported_before_export() {
        // HTML 没有"关掉动效"的问题，但 PDF 没有动效能力 → 要求动效必须报错
        let r = Registry::with_builtin();
        let need = Capabilities {
            animation: true,
            ..Capabilities::PRINT
        };
        let pdf = r.get(ExporterId::Pdf).unwrap();
        let missing = pdf.capabilities().missing(&need);
        // PDF 当前无文本层（轮廓填充），要求 text_layer 时也必须报缺失——
        // 这是"能力声明必须诚实"的回归测试（曾经虚报 text_layer: true）
        assert!(
            missing.contains(&Capability::Animation),
            "PDF 应声明装不下动效：{missing:?}"
        );
        assert!(
            missing.contains(&Capability::TextLayer),
            "PDF 当前无文本层，必须声明：{missing:?}"
        );
    }

    #[test]
    fn test_exporter_id_roundtrip() {
        for id in [ExporterId::Pdf, ExporterId::Svg, ExporterId::Html] {
            assert_eq!(ExporterId::parse(id.as_str()), Some(id));
        }
        assert_eq!(ExporterId::parse("docx"), None, "未实现格式应解析失败");
    }
}
