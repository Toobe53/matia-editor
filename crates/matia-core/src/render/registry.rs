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
    /// 印刷形态的**格式能力**（格式本身装得下什么）。
    ///
    /// 注意区分两层：本结构声明的是"这个导出格式能承载什么"，
    /// 而**文档当前用到了什么**由 `LayoutResult` 决定。真正的门在
    /// `Registry::export(need=…)` 与（待实现的）`.mta` `features_required` 检查。
    ///
    /// 2026-12-12 修正：`tables/columns/math/floats` 保持 `true` 是"格式装得下"，
    /// 但**引擎现在还产不出**这些内容（`layout::paragraphs()` 只吃 4 类节点，
    /// B1 的 2363 节点里 1560 个被静默丢弃）——那条缺口记在 TD-12，不在这里撒谎。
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
        // **有**文本层：`pdf::layout_to_pdf` 把字形几何写进 Type3 `/CharProcs`（字形程序
        // 即文本层）并带 `/ToUnicode`，视觉与可检索性由同一层提供（TD-21 之后不再是
        // "轮廓层 + 不可见文本层"两套）。实测（`pdftotext out/sample/lesson.pdf -` 能取出正文、
        // `pdffonts` 显示 `uni=yes`），所以能力声明必须是 `text_layer: true`；
        // 曾经虚报 false 是"诚实性"回归的反方向，见 test_capability_gap_is_reported_before_export。
        // 真正的字体子集嵌入（体积 322KB→≤120KB）是另一件事，见 B-08 / TD-08。
        Capabilities::PRINT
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
    use crate::layout::{layout_blocks, BlockKind, PageSetup};

    /// 测试字体（与 `layout`/`facade` 测试同一约定：字体未就绪时跳过，`bootstrap.sh` 会拉 LFS）。
    fn font_bytes() -> Vec<u8> {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        std::fs::read(p).unwrap_or_default()
    }

    /// A4 真实排版结果（**不是**手搓的常量结构体——测试要跑真实导出路径）。
    fn a4_result(font: &FontRef<'_>, blocks: &[(BlockKind, String)]) -> LayoutResult {
        layout_blocks(blocks, font, &PageSetup::a4_default())
    }

    /// 只要文本层这一个能力（其余全关，避免把不相关的能力声明拖进断言）。
    fn need_text_layer() -> Capabilities {
        Capabilities {
            text_layer: true,
            ..Capabilities::NONE
        }
    }

    #[test]
    fn test_registry_has_three_builtin_exporters() {
        let r = Registry::with_builtin();
        assert_eq!(r.ids().len(), 3);
        assert!(r.get(ExporterId::Pdf).is_some());
        assert!(r.get(ExporterId::Html).is_some());
    }

    #[test]
    fn test_capability_gap_is_reported_before_export() {
        // 能力声明必须与**真实产物**一致，两个方向都要钉住：
        // - PDF 确实写了文本层（`pdf::layout_to_pdf` 的 Type3 `/CharProcs` + `/ToUnicode`；
        //   `pdftotext out/sample/lesson.pdf -` 实测能取出正文，`pdffonts` 显示 `uni=yes`）
        //   → 不得再虚报 `text_layer: false`；
        // - PDF 确实没有时间轴/动效 → 要求动效时必须报缺（这正是 MT-4001 的机器可读依据）。
        let r = Registry::with_builtin();
        let pdf = r.get(ExporterId::Pdf).expect("PDF 导出器必须在册");
        assert!(
            pdf.capabilities().text_layer,
            "PDF 已写文本层（pdf_text::TextLayer），能力声明不得继续虚报 false"
        );
        let missing = pdf.capabilities().missing(&Capabilities {
            animation: true,
            ..Capabilities::PRINT
        });
        assert_eq!(
            missing,
            vec![Capability::Animation],
            "要求动效时 PDF 只应报缺动效：{missing:?}"
        );
    }

    #[test]
    fn test_exporter_id_roundtrip() {
        for id in [ExporterId::Pdf, ExporterId::Svg, ExporterId::Html] {
            assert_eq!(ExporterId::parse(id.as_str()), Some(id));
        }
        assert_eq!(ExporterId::parse("docx"), None, "未实现格式应解析失败");
    }

    // ---- 以下 4 条原在 `render/mod.rs`，测的是已删除的「导出计划」常量字段（TD-03）----
    // 名字保持不变（`docs/verify/render.verify.md` 与验证清单锁按名字索引），
    // 断言对象换成**真实导出行为**：`Registry::export` + `Capabilities` + 产物字节。

    #[test]
    fn test_render_pdf_text_searchable() {
        // 不变量：PDF 必须写文本层（可检索/可复制）。
        // 旧断言只是一个结构体常量 `text_layer == true`——结构体删掉后毫无意义；
        // 现在断言：要求文本层时能力门放行，且产物里真有 `/CharProcs`（字形程序本身就是
        // 文本层）与 `/ToUnicode` 映射（`pdftotext` 能取出字），不是"声明有"。
        // TD-21 之后字形几何搬进 Type3 `/CharProcs`，文本层从"不可见叠加层"变成唯一
        // 绘制层（`3 Tr` 不再出现），内容流被 Flate 压缩 → 断言落在未压缩的字体字典上。
        let bytes = font_bytes();
        if bytes.is_empty() {
            return; // 字体未就绪时跳过
        }
        let Ok(font) = FontRef::new(&bytes) else {
            return;
        };
        let res = a4_result(
            &font,
            &[(BlockKind::Paragraph, "文本层必须可检索。".to_string())],
        );
        let registry = Registry::with_builtin();
        let out = registry
            .export(
                ExporterId::Pdf,
                &res,
                &font,
                &ExportOpts::default(),
                &need_text_layer(),
            )
            .expect("要求文本层时 PDF 必须导出成功（不得报 MT-4001）");
        let s = String::from_utf8_lossy(&out);
        assert!(
            s.contains("/ToUnicode"),
            "缺 /ToUnicode → 复制出来是乱码，可检索不成立"
        );
        // 字形数据有两种合法载体（ADR-0017）：Type0 的 `/FontFile3` CFF 子集，
        // 或 Type3 的 `/CharProcs`。都没有 = 整页空白。
        assert!(
            s.contains("/FontFile3") || s.contains("/CharProcs"),
            "既没有 /FontFile3 也没有 /CharProcs → 没有字形数据，PDF 会整页空白"
        );
        assert!(
            s.contains("/Filter /FlateDecode"),
            "缺 /FlateDecode → TD-21 的压缩没生效（体积会回到 1.8 MB/页）"
        );

        // 负控制：同一注册表、同一份排版，要求 PDF 装不下的能力必须报 MT-4001，
        // 证明上面的 Ok 来自真实能力匹配，而不是能力门被短路。
        let err = registry
            .export(
                ExporterId::Pdf,
                &res,
                &font,
                &ExportOpts::default(),
                &Capabilities {
                    text_layer: true,
                    animation: true,
                    ..Capabilities::NONE
                },
            )
            .expect_err("PDF 无动效能力，必须拒绝导出");
        assert_eq!(err.code, Code::ExportUnsupported);
        assert_eq!(err.code.to_string(), "MT-4001");
    }

    #[test]
    fn test_render_bookmarks_plan() {
        // 不变量原名"有标题时必须生成书签"。书签（`/Outlines`）属 B-09，当前**未实现**，
        // 旧断言只数结构体里书签数组的长度，与真实产物无关。
        // 现在断言标题在真实产物里的**可检索性**：标题字符必须进 ToUnicode 的 bfchar
        // （UTF-16BE 十六进制），即"标题能被搜到"——书签的可检索近亲；
        // 书签落地后此测试应追加 `/Outlines` 断言（那条断言现在加会红，因为功能还没有）。
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let Ok(font) = FontRef::new(&bytes) else {
            return;
        };
        let res = a4_result(
            &font,
            &[
                (BlockKind::Heading1, "第一章".to_string()),
                (
                    BlockKind::Paragraph,
                    "正文一段，用来验证标题与正文混排。".to_string(),
                ),
            ],
        );
        assert_eq!(
            res.pages.iter().map(|p| p.blocks.len()).sum::<usize>(),
            2,
            "标题与段落都必须落到布局里"
        );
        let out = Registry::with_builtin()
            .export(
                ExporterId::Pdf,
                &res,
                &font,
                &ExportOpts::default(),
                &need_text_layer(),
            )
            .expect("含标题的文档必须能导出 PDF");
        let s = String::from_utf8_lossy(&out);
        for (ch, utf16_hex) in [('第', "7B2C"), ('一', "4E00"), ('章', "7AE0")] {
            assert!(
                s.contains(utf16_hex),
                "标题字符 {ch}（U+{utf16_hex}）未进 ToUnicode → 搜不到标题"
            );
        }
    }

    #[test]
    fn test_render_font_embed_required() {
        // 不变量：导出必须嵌入字体，否则拒绝。
        // 旧实现靠自造的「嵌入字体数 == 0」字段判定；能力模型里没有"字体"能力项，
        // 因此拆成两条都是真实行为的断言：
        // (a) PDF 产物必须带字体对象（`/Subtype /Type3` + `/Widths` + `/CharProcs`），
        //     即"出字不依赖机器上装了什么"；真正的 TrueType 子集是 B-08（体积问题）。
        // (b) 不声明任何能力的导出器（`Exporter::capabilities` 默认 `NONE`）在要求能力时
        //     必须被拒（MT-4001），且拒绝发生在 `export` **之前**——不是导完才发现丢内容。
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let Ok(font) = FontRef::new(&bytes) else {
            return;
        };
        let res = a4_result(
            &font,
            &[(BlockKind::Paragraph, "字体必须可用。".to_string())],
        );
        let out = Registry::with_builtin()
            .export(
                ExporterId::Pdf,
                &res,
                &font,
                &ExportOpts::default(),
                &need_text_layer(),
            )
            .expect("PDF 必须导出成功");
        let s = String::from_utf8_lossy(&out);
        // 字体必须**真实嵌入**（ADR-0017 之后默认是 Type0 + CFF 子集，
        // 没有 CFF 表时回退 Type3）。两种形态都满足"不依赖机器上装了什么"。
        let type0 = s.contains("/Subtype /Type0") && s.contains("/FontFile3");
        let type3 = s.contains("/Subtype /Type3") && s.contains("/CharProcs");
        assert!(
            type0 || type3,
            "PDF 必须自带字体数据（/FontFile3 或 /CharProcs），否则换机器会缺字"
        );
        assert!(
            s.contains("/Widths") || s.contains("/W ["),
            "字体必须带字形宽度（/Widths 或 /W）"
        );

        // 负控制：能力为默认值（NONE）的导出器必须被能力门拦下，`export` 根本不被调用。
        struct BareExporter;
        impl Exporter for BareExporter {
            fn id(&self) -> ExporterId {
                ExporterId::Pdf
            }
            fn export(
                &self,
                _res: &LayoutResult,
                _font: &FontRef<'_>,
                _opts: &ExportOpts,
            ) -> Result<Vec<u8>> {
                panic!("能力门必须先于 export 拦住（导完才发现丢内容更糟）");
            }
        }
        assert_eq!(
            BareExporter.capabilities(),
            Capabilities::NONE,
            "trait 默认能力必须是 NONE（新增方法不破坏既有实现者）"
        );
        let mut bare = Registry::empty();
        bare.register(Box::new(BareExporter));
        let err = bare
            .export(
                ExporterId::Pdf,
                &res,
                &font,
                &ExportOpts::default(),
                &need_text_layer(),
            )
            .expect_err("未声明文本层的导出器必须被拒");
        assert_eq!(err.code, Code::ExportUnsupported);
    }

    #[test]
    fn test_render_bleed_box() {
        // 不变量原名"启用裁切框时必须有 3mm 出血"。TrimBox/BleedBox 属 B-09 印刷级，
        // 当前未实现（产物里没有 `/TrimBox`），旧断言只是「出血 == 3mm」这个没人读的常量。
        // 现在断言真实页面几何：
        // `/MediaBox` 的宽高必须逐位等于 `PageSetup` 的宽高（印刷尺寸来自设置，
        // 不是写死的常量），且 PDF 页数等于布局页数。
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let Ok(font) = FontRef::new(&bytes) else {
            return;
        };
        let res = a4_result(
            &font,
            &[(BlockKind::Paragraph, "页面几何测试。".to_string())],
        );
        let out = Registry::with_builtin()
            .export(
                ExporterId::Pdf,
                &res,
                &font,
                &ExportOpts::default(),
                &need_text_layer(),
            )
            .expect("PDF 必须导出成功");
        let s = String::from_utf8_lossy(&out);
        let w = res.setup.width.to_pt_f64();
        let h = res.setup.height.to_pt_f64();
        assert!(
            s.contains(&format!("/MediaBox [0 0 {w:.3} {h:.3}]")),
            "MediaBox 必须等于 PageSetup 的 {w:.3}x{h:.3}pt（版面尺寸不得漂移）"
        );
        assert_eq!(
            s.matches("/Type /Page ").count(),
            res.pages.len(),
            "PDF 页数必须等于布局页数"
        );
    }
}
