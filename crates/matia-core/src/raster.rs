// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 光栅化：`LayoutResult` → 8bit 墨覆盖率 → RGBA8 帧缓冲（FFI/壳层的最后一步）。
//!
//! # 为什么这一层必须存在
//!
//! PDF/SVG/HTML 三个导出器都能"自己画"，但**跨端壳层（鸿蒙/桌面）只能拿一块像素**。
//! 没有这一层，`matia_layout` 交了 `LayoutResult` 也没人能把它变成可见的墨——
//! 帧缓冲永远是全零，外部接上就是黑屏（TD-22）。
//!
//! # 坐标（`docs/dev/coordinate-contract.md`）
//!
//! 本模块是 **L3 设备坐标**的落点：
//!
//! ```text
//! L1 排版坐标（版心左上、y 向下、1/1000pt 定点）  ← layout
//!   ↓ layout::page_point()          ← 唯一允许的换算入口
//! L2 页面坐标（纸张左上、y 向下、pt）
//!   ↓ × scale + origin               ← 本模块（只缩放/平移，不翻页）
//! L3 像素坐标（画布左上、y 向下、px）
//! ```
//!
//! 两个容易混淆的 y：
//! - **轮廓** `outline::PathCmd` 的 y **向上**（字体坐标，原点在基线左端）；
//!   落点时取 `baseline_px − y_pt × scale`，这是"相对基线的偏移取反"，不是翻页；
//! - **页面** L2 的 y 向下；本模块从不写 `page_height − y`（那是 `render/pdf.rs`
//!   `to_pdf_space` 的事，PDF 原点在左下才需要）。
//!
//! 本模块因此不出现"页高减 y"的写法，R6 的同一套纪律照样成立。
//!
//! # 算法（最小可信版本，不是最终质量版）
//!
//! 1. **展平**：`MoveTo/LineTo/QuadTo/CurveTo/Close` → 折线多边形，
//!    弦高上限 [`FLATTEN_TOLERANCE_PX`]（二次/三次各自按控制多边形长度定段数并夹上限）；
//! 2. **填充**：非零环绕（nonzero winding）扫描线；
//!    纵向 [`SUBSAMPLES_Y`] 条子扫描线、横向**解析**覆盖率（区间与像素列的重叠长度），
//!    等效于 `N×∞` 超采样，比纯 2×2 更干净且不慢；
//! 3. **合成**：字形按 `(gid, 字号)` 缓存位图，逐字形 `max` 合成（覆盖率不是透明度，
//!    重叠不应越叠越黑）；
//! 4. **非行内容**：`Page.items` 按 items 顺序消费——
//!    [`crate::layout::PageItem::Rule`] / [`crate::layout::PageItem::RuleSegment`] 画成
//!    实心横线（R-29①；后者是注区分隔线，任意横向范围）、
//!    [`crate::layout::PageItem::Image`] 按页内矩形缩放绘制（R-34①），
//!    [`crate::layout::PageItem::Vector`] 复用扫描线绘制黑色填充及描边；
//!    几何与 PDF/SVG/HTML 导出同口径（见 [`ItemCanvas::draw_rule`] /
//!    [`ItemCanvas::draw_rule_band`] / [`ItemCanvas::draw_image`]）；
//! 5. **输出**：灰度覆盖率 → RGBA8（白纸黑字，alpha 恒 255）。
//!
//! 已知边界（**诚实清单**，M1 之前不修）：
//! - 不做 hinting/gamma/subpixel，只有覆盖率抗锯齿；
//! - 不做裁剪路径（clip）、复合轮廓（COLR）、彩色字体；
//! - 一份画布一次只画一页（多页由调用方按页调用）；
//! - 位图按整数像素落点（亚像素定位误差 ≤ 0.5px，肉眼不可见）；
//! - `PageItem::Rule` / `PageItem::RuleSegment` 画成**整数像素整行/整列**（无抗锯齿、
//!   无亚像素），与字形的覆盖率抗锯齿不同——表格三线与注区分隔线在 1–2px 量级，
//!   实心比"一行 128 + 一行 127"更像印刷。
//! - `PageItem::Image` 用**最近邻**缩放（v1 的确定性选择，见
//!   [`ItemCanvas::draw_image`]）：导出把原图交给 PDF/SVG/HTML 由阅读器做高质量缩放，
//!   GUI 预览在非整数倍缩放下会有锯齿/摩尔纹；这是有意的"简单确定"而不是最终质量版。
#![deny(missing_docs)]

use crate::doc::Tree;
use crate::error::{Code, MatiaError, Result};
use crate::geom::Length;
use crate::layout::{LayoutResult, PageImage, PageItem, PageSetup, PageVector, VectorPaint};
use crate::outline::PathCmd;
use skrifa::FontRef;
use std::collections::HashMap;

/// 纵向子扫描线数（抗锯齿的 y 向分辨率）。
const SUBSAMPLES_Y: usize = 4;
/// 曲线展平的弦高上限（px）：越小越圆，代价是段数变多。
const FLATTEN_TOLERANCE_PX: f64 = 0.35;
/// 单段曲线展平的最大段数（防病态字体把 CPU 打满）。
const MAX_FLATTEN_STEPS: usize = 64;
/// 单字形位图的最大边长（px）：超过就**放弃**该字形，不分配巨块内存。
const MAX_GLYPH_PX: i64 = 4096;

/// 一页的光栅化结果：灰度覆盖率 + 页 → 像素的仿射参数。
///
/// 画布（`width`×`height`）里纸张等比缩放后**居中**放置，纸外区域是纯白。
#[derive(Debug, Clone, PartialEq)]
pub struct RasterImage {
    /// 画布宽（px）
    pub width: u32,
    /// 画布高（px）
    pub height: u32,
    /// 墨覆盖率，行主序，长度 = `width × height`；0 = 纸白，255 = 全墨
    pub gray: Vec<u8>,
    /// 缩放：像素 / 磅（= DPI / 72）
    pub scale: f64,
    /// 纸张左上角在画布中的 x（px）
    pub origin_x: f64,
    /// 纸张左上角在画布中的 y（px）
    pub origin_y: f64,
}

impl RasterImage {
    /// 页内坐标 → 画布像素坐标（**唯一**的 L2→L3 换算出口，命中测试也走这里）。
    ///
    /// `x`/`baseline` 走的是与排版、PDF、SVG 同一个 [`crate::layout::page_point`]，
    /// 所以"字形画在哪里"与"指针点到了哪个字"永远是同一套坐标。
    pub fn page_to_px(&self, res: &LayoutResult, x: Length, baseline: Length) -> (f64, f64) {
        let (px, py) = crate::layout::page_point(res, x, baseline);
        (
            self.origin_x + px * self.scale,
            self.origin_y + py * self.scale,
        )
    }

    /// 灰度覆盖率 → RGBA8 帧缓冲（白纸黑字，alpha 恒 255）。
    ///
    /// 输出长度 = `width × height × 4`，行步长 = `width × 4`（与 FFI 的
    /// `FrameView::stride` 同口径）。
    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.gray.len().saturating_mul(4));
        for &a in &self.gray {
            let ink = 255u8.saturating_sub(a);
            out.extend_from_slice(&[ink, ink, ink, 255]);
        }
        out
    }

    /// 墨覆盖率高于 `threshold` 的像素数（0..=255 的阈值，`128` = 半覆盖）。
    ///
    /// 壳层用它做"这一帧到底有没有内容"的冒烟判断；测试用它证明不是黑屏。
    pub fn ink_pixels(&self, threshold: u8) -> usize {
        self.gray.iter().filter(|v| **v > threshold).count()
    }
}

/// 画布几何：纸张等比缩放后**居中**放在画布上（整页与局部光栅化共用同一份仿射参数）。
///
/// 这是 L2（页面坐标，pt）→ L3（画布像素）的唯一来源：`rasterize` / `rasterize_rect`
/// 内部用它，壳层的"脏矩形 → 上传像素矩形"换算也必须用它，不许另算一套
/// （`docs/dev/coordinate-contract.md`、编辑层规格 §1.5 的同一条纪律）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasGeometry {
    /// 缩放：像素 / 磅（= DPI / 72）
    pub scale: f64,
    /// 纸张左上角在画布中的 x（px）
    pub origin_x: f64,
    /// 纸张左上角在画布中的 y（px）
    pub origin_y: f64,
}

impl CanvasGeometry {
    /// 由排版结果与画布尺寸求几何参数。
    ///
    /// 错误：`width`/`height` 为 0 → MT-5001（调用方参数没校验）。纸张尺寸为 0 的
    /// 病态 setup 本该在 `PageSetup::validate` 被拦，这里再兜一次底，防除零。
    pub fn for_canvas(res: &LayoutResult, width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(MatiaError::new(
                Code::InternalInvariant,
                "光栅化目标尺寸为 0",
            ));
        }
        let setup = &res.setup;
        let page_w = {
            let v = setup.width.to_pt_f64();
            if v > 0.0 {
                v
            } else {
                1.0
            }
        };
        let page_h = {
            let v = setup.height.to_pt_f64();
            if v > 0.0 {
                v
            } else {
                1.0
            }
        };
        let scale = (width as f64 / page_w).min(height as f64 / page_h);
        Ok(Self {
            scale,
            origin_x: (width as f64 - page_w * scale) * 0.5,
            origin_y: (height as f64 - page_h * scale) * 0.5,
        })
    }

    /// 纸张坐标（pt，纸张左上、y 向下）→ 画布像素（f64，未取整）。
    ///
    /// 取整口径由调用方决定：字形落点用 `round`（见模块文档），脏矩形边界用
    /// `floor`/`ceil` 向外取整（宁可多画一行，不可漏像素）。
    pub fn page_pt_to_px(&self, x_pt: f64, y_pt: f64) -> (f64, f64) {
        (
            self.origin_x + x_pt * self.scale,
            self.origin_y + y_pt * self.scale,
        )
    }
}

/// 画布上的整数像素矩形（局部光栅化的输出区域）。
///
/// 坐标是 L3 画布像素、原点 = 画布左上、y 向下；`x + width <= 画布宽` 等越界
/// 输入由 [`Renderer::rasterize_rect`] 拒绝（MT-5001），不静默裁剪。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RasterRect {
    /// 左边界（px）
    pub x: u32,
    /// 上边界（px）
    pub y: u32,
    /// 宽（px，必须 > 0）
    pub width: u32,
    /// 高（px，必须 > 0）
    pub height: u32,
}

/// 排版 + 光栅化器（**零拷贝**借用字体字节，不做 IO）。
///
/// 使用顺序就是壳层的调用顺序：
///
/// ```ignore
/// let r = Renderer::new(&font_bytes)?;      // MT-3001
/// let res = r.layout(&tree, &setup)?;       // MT-2002/5001
/// let img = r.rasterize(&res, 0, 1024, 1448)?;
/// let rgba = img.to_rgba8();
/// ```
pub struct Renderer<'a> {
    font_bytes: &'a [u8],
}

impl<'a> Renderer<'a> {
    /// 校验字体字节能否解析（失败 → MT-3001，不是 panic）。
    pub fn new(font_bytes: &'a [u8]) -> Result<Self> {
        if FontRef::new(font_bytes).is_err() {
            return Err(MatiaError::new(Code::FontUnreadable, "字体解析失败"));
        }
        Ok(Self { font_bytes })
    }

    /// 语义树 → 布局结果。
    ///
    /// **先** [`PageSetup::validate`]：`margin*2 >= width` 这类输入必须报错
    /// （MT-2002），不得静默产出空白页（门面层 `LayoutEngine::validate_setup`
    /// 同一条纪律）。
    pub fn layout(&self, tree: &Tree, setup: &PageSetup) -> Result<LayoutResult> {
        setup.validate()?;
        let font = self.font()?;
        let res = crate::layout::layout(tree, &font, setup);
        // `layout::layout` 是 infallible 的（失败退回空结果）。有文字却一个字形都没排出来
        // 时，这里必须**说出来**——否则壳层拿到的是一张白纸，正是 TD-22 的黑屏模式。
        ensure_laid_out(tree, &res)?;
        Ok(res)
    }

    /// 第 `page` 页 → `width`×`height` 画布的灰度光栅化。
    ///
    /// 等比缩放：`scale = min(宽比, 高比)`，纸张居中（纸外纯白）。
    ///
    /// 错误：
    /// - `width`/`height` 为 0 → MT-5001（调用方参数没校验）；
    /// - `page` 越界 → MT-5001；**空文档**（`pages` 为空）不算越界，画白纸。
    pub fn rasterize(
        &self,
        res: &LayoutResult,
        page: usize,
        width: u32,
        height: u32,
    ) -> Result<RasterImage> {
        self.rasterize_in_region(res, page, width, height, None, None)
    }

    /// 同 [`Renderer::rasterize`]，但复用调用方持有的字形位图缓存。
    ///
    /// **会话级缓存**（壳层跨帧持有一份）：同一份字体、同一缩放下的字形位图只栅格化
    /// 一次；编辑后的局部重绘只需要栅格化"新出现的字形"（通常 1–2 个），这是把
    /// 改 1 字的总耗时压到一帧内的关键。缓存键含 `scale` 的位模式，跨缩放不会串味。
    pub fn rasterize_with_cache(
        &self,
        res: &LayoutResult,
        page: usize,
        width: u32,
        height: u32,
        cache: &mut GlyphCache,
    ) -> Result<RasterImage> {
        self.rasterize_in_region(res, page, width, height, None, Some(cache))
    }

    /// **局部光栅化**：只画与 `rect`（画布像素矩形）相交的字形。
    ///
    /// 返回的 [`RasterImage`] 以 `rect` 为画布大小（`width = rect.width`,
    /// `height = rect.height`），`scale/origin_*` 已平移到子画布坐标系；`rect` 之外的
    /// 区域是纯白（与整页光栅化的纸外一致）。
    ///
    /// **不变量（逐字节）**：对任意合法 `rect`，
    /// `rasterize_rect(..).gray == rasterize(..).gray 的同一矩形子块`。
    /// 原因是字形位图只由 `(gid, 字号, scale)` 决定、落点是整像素，`blit_glyph` 的
    /// `max` 合成与画布位置无关——局部路径只是把同一批写入平移到子画布，并跳过
    /// 明显不相交的行/字形（跳过判据用块的行度量外扩，见实现）。
    ///
    /// 错误：尺寸为 0 / 矩形越界 → MT-5001；`page` 越界同 [`Renderer::rasterize`]。
    pub fn rasterize_rect(
        &self,
        res: &LayoutResult,
        page: usize,
        width: u32,
        height: u32,
        rect: RasterRect,
    ) -> Result<RasterImage> {
        self.rasterize_rect_in_region(res, page, width, height, rect, None)
    }

    /// 同 [`Renderer::rasterize_rect`]，但复用调用方持有的字形位图缓存。
    pub fn rasterize_rect_with_cache(
        &self,
        res: &LayoutResult,
        page: usize,
        width: u32,
        height: u32,
        rect: RasterRect,
        cache: &mut GlyphCache,
    ) -> Result<RasterImage> {
        self.rasterize_rect_in_region(res, page, width, height, rect, Some(cache))
    }

    /// `rasterize_rect(_with_cache)` 的共同实现：参数校验 + 调共同区域实现。
    fn rasterize_rect_in_region(
        &self,
        res: &LayoutResult,
        page: usize,
        width: u32,
        height: u32,
        rect: RasterRect,
        cache: Option<&mut GlyphCache>,
    ) -> Result<RasterImage> {
        let x_end = u64::from(rect.x) + u64::from(rect.width);
        let y_end = u64::from(rect.y) + u64::from(rect.height);
        if rect.width == 0
            || rect.height == 0
            || x_end > u64::from(width)
            || y_end > u64::from(height)
        {
            return Err(MatiaError::new(
                Code::InternalInvariant,
                "局部光栅化矩形为空或越过画布边界",
            ));
        }
        self.rasterize_in_region(res, page, width, height, Some(rect), cache)
    }

    /// `rasterize` / `rasterize_rect` 的共同实现：`region == None` 即整页。
    fn rasterize_in_region(
        &self,
        res: &LayoutResult,
        page: usize,
        width: u32,
        height: u32,
        region: Option<RasterRect>,
        cache: Option<&mut GlyphCache>,
    ) -> Result<RasterImage> {
        if width == 0 || height == 0 {
            return Err(MatiaError::new(
                Code::InternalInvariant,
                "光栅化目标尺寸为 0",
            ));
        }
        if !res.pages.is_empty() && page >= res.pages.len() {
            return Err(MatiaError::new(
                Code::InternalInvariant,
                "页码越界（page >= pages.len()）",
            ));
        }
        let geom = CanvasGeometry::for_canvas(res, width, height)?;
        // 子画布尺寸与整画布内的平移量（整页时是恒等）。
        let (cw, ch, off_x, off_y) = match region {
            None => (width, height, 0u32, 0u32),
            Some(r) => (r.width, r.height, r.x, r.y),
        };
        let mut gray = vec![0u8; (cw as usize).saturating_mul(ch as usize)];
        let mut image = RasterImage {
            width: cw,
            height: ch,
            gray: Vec::new(),
            scale: geom.scale,
            origin_x: geom.origin_x - f64::from(off_x),
            origin_y: geom.origin_y - f64::from(off_y),
        };

        let Some(pg) = res.pages.get(page) else {
            // 空文档：交付一张白纸，而不是报错（打开空文件不该是错误）
            image.gray = gray;
            return Ok(image);
        };
        // 该区域在**整页画布**里的像素范围（决定哪些行需要光栅化；整页时是恒真）。
        let (rx0, ry0, rx1, ry1) = match region {
            None => (0i64, 0i64, i64::from(width), i64::from(height)),
            Some(r) => (
                i64::from(r.x),
                i64::from(r.y),
                i64::from(r.x) + i64::from(r.width),
                i64::from(r.y) + i64::from(r.height),
            ),
        };
        let font = self.font()?;
        // 没有会话缓存时用一次性的（整页/局部各自的现有调用方语义不变）。
        let mut local_cache = GlyphCache::default();
        let cache = match cache {
            Some(cache) => cache,
            None => &mut local_cache,
        };
        for block in &pg.blocks {
            blit_block_glyphs(
                &mut gray, cw, ch, off_x, off_y, &geom, res, region, rx0, ry0, rx1, ry1, block,
                &font, cache,
            );
        }
        // P3 非行内容通道（R-29①/R-34①）：`PageItem::Rule` / `PageItem::Image`
        // 与 PDF/SVG/HTML 同几何（L1→L2 走 `page_point`，L2→L3 走 `CanvasGeometry`）。
        // 按 items 顺序叠放；合成沿用字形的 `max`（覆盖率取并集，图/线/字重叠不互相擦除）。
        // `items` 为空时这个循环零次迭代，像素输出与改前逐字节相同（I2）。
        let canvas = ItemCanvas {
            geom: &geom,
            res,
            buf_w: cw,
            buf_h: ch,
            off_x,
            off_y,
        };
        for item in &pg.items {
            match item {
                PageItem::Rule { top, thickness } => {
                    canvas.draw_rule(&mut gray, *top, *thickness);
                }
                // 注区分隔线（D-20 第 13 条）：与 `Rule` 同一条实心横线通道，
                // 横向范围由 `left`/`width` 给出（版心左缘起、版心宽 30%）。
                PageItem::RuleSegment {
                    left,
                    width,
                    top,
                    thickness,
                } => {
                    canvas.draw_rule_band(&mut gray, *left, *width, *top, *thickness);
                }
                PageItem::Image(img) => canvas.draw_image(&mut gray, img),
                PageItem::Vector(vector) => canvas.draw_vector(&mut gray, vector),
                // TD-16 / T-077：页眉页脚画字形（与正文同一绘制路径）。页眉基线为负 y、
                // 页脚超过版心高——按规格 §2 不做"版心内裁剪"，只受画布边界约束。
                PageItem::Furniture(block) => blit_block_glyphs(
                    &mut gray, cw, ch, off_x, off_y, &geom, res, region, rx0, ry0, rx1, ry1, block,
                    &font, cache,
                ),
                // 其它变体（`Text`/`TableSlice`）今天在 GUI 也还没有消费者；
                // 与导出侧的 MT-4001 门禁不同，GUI 预览跳过它们（渲染预览不是交付物，
                // 报错会让"打开文档"直接失败）。接上消费者时同批改这里。
                _ => {}
            }
        }
        image.gray = gray;
        Ok(image)
    }

    fn font(&self) -> Result<FontRef<'a>> {
        FontRef::new(self.font_bytes)
            .map_err(|_| MatiaError::new(Code::FontUnreadable, "字体解析失败"))
    }
}

/// 把一个块的所有字形画进画布（正文块与 [`PageItem::Furniture`] 共用；TD-16 / T-077）。
///
/// 局部光栅化时按行带粗筛 + 字形包围盒跳过区域外字形——**只是跳过**：
/// [`blit_glyph`] 自身对子画布边界裁剪，所以区域内像素与整页路径逐字节相同
/// （`test_furniture_partial_raster_equals_full` 钉着页眉页脚也遵守这条不变量）。
///
/// 字形原点落点由 [`crate::layout::page_point`]（L1→L2）与 [`CanvasGeometry`]（L2→L3）
/// 两级既有映射给出（H3：这里不自己算页边距、不写 `h - y`）；量化口径与正文相同
/// （`round` 到整像素）。
#[allow(clippy::too_many_arguments)] // 画布/几何/区域/块/字体/缓存的完整输入，显式列出便于核对同源性
fn blit_block_glyphs(
    gray: &mut [u8],
    cw: u32,
    ch: u32,
    off_x: u32,
    off_y: u32,
    geom: &CanvasGeometry,
    res: &LayoutResult,
    region: Option<RasterRect>,
    rx0: i64,
    ry0: i64,
    rx1: i64,
    ry1: i64,
    block: &crate::layout::Block,
    font: &FontRef<'_>,
    cache: &mut GlyphCache,
) {
    let margin_pt = res.setup.margin.to_pt_f64();
    // 行带外扩量：`2 × (ascent + descent)` 覆盖字体 head bbox 的绝大多数越界
    // （样张 SourceHanSerifSC：hhea = 1.151/−0.286 em，head.yMax/yMin = 1.809/−1.049 em）。
    let pad_pt = 2.0 * (block.ascent.to_pt_f64() + block.descent.to_pt_f64());
    for line in &block.lines {
        // 行级粗筛：与区域不相交的行整个跳过，不构造任何字形位图。
        // 这**只是跳过**，不参与像素生成；精确判据在下面的字形包围盒。
        if region.is_some() {
            let baseline_pt = margin_pt + line.baseline.to_pt_f64();
            let (_, top_px) = geom.page_pt_to_px(0.0, baseline_pt - pad_pt);
            let (_, bottom_px) = geom.page_pt_to_px(0.0, baseline_pt + pad_pt);
            let top = top_px.floor() as i64;
            let bottom = bottom_px.ceil() as i64;
            if bottom < ry0 || top >= ry1 {
                continue;
            }
        }
        for g in &line.glyphs {
            let (px, py) = crate::layout::page_point(res, g.x, line.baseline);
            // 字形原点（基线左端）在画布上的落点；四舍五入到整像素（见模块文档）
            let ox = (geom.origin_x + px * geom.scale).round();
            let oy = (geom.origin_y + py * geom.scale).round();
            if !(ox.is_finite() && oy.is_finite()) {
                continue;
            }
            // 落点离谱（字体数据异常/坐标溢出）时整字形跳过，不做巨量越界裁剪
            if !(-1.0e6..=1.0e6).contains(&ox) || !(-1.0e6..=1.0e6).contains(&oy) {
                continue;
            }
            let bmp = cache.get(font, g.gid, g.size, geom.scale);
            // 字形包围盒（整页画布坐标）与区域不相交 → 它一个像素也写不进区域。
            if region.is_some() && !bmp.is_empty() {
                let bx0 = ox as i64 + i64::from(bmp.left);
                let by0 = oy as i64 + i64::from(bmp.top);
                let bx1 = bx0 + i64::from(bmp.width);
                let by1 = by0 + i64::from(bmp.height);
                if bx1 <= rx0 || bx0 >= rx1 || by1 <= ry0 || by0 >= ry1 {
                    continue;
                }
            }
            // 平移到子画布坐标系；`blit_glyph` 自身对子画布边界裁剪，
            // 因此区域内的写入与整页路径逐像素相同。
            blit_glyph(
                gray,
                cw,
                ch,
                bmp,
                (ox as i64 - i64::from(off_x)) as i32,
                (oy as i64 - i64::from(off_y)) as i32,
            );
        }
    }
}

/// 一次光栅化的画布上下文（`PageItem` 绘制用；R-29①/R-34①）。
///
/// 整页路径下它就是整条画布（`off_x`/`off_y` = 0）；局部路径下它是 `rect` 子画布，
/// `off_*` 是子画布在整页画布中的平移量。图元的**几何**来自 `geom`/`res`，
/// **写入位置**来自画布的尺寸与平移——两者分开，是"局部 == 整页逐字节相同"的前提。
struct ItemCanvas<'a> {
    /// 画布几何（L2→L3 的唯一来源）
    geom: &'a CanvasGeometry,
    /// 排版结果（边距/版心宽与 Rule 的坐标口径、Image 的 page_point 口径都在里面）
    res: &'a LayoutResult,
    /// `gray` 的画布宽（像素）
    buf_w: u32,
    /// `gray` 的画布高（像素）
    buf_h: u32,
    /// 子画布在整页画布中的 x 平移（整页路径为 0）
    off_x: u32,
    /// 子画布在整页画布中的 y 平移（整页路径为 0）
    off_y: u32,
}

impl ItemCanvas<'_> {
    /// 矢量路径在整页像素空间展平，扫描时只写纸张与目标区域的交集。
    fn draw_vector(&self, gray: &mut [u8], vector: &PageVector) {
        let (x, y) = crate::layout::page_point(self.res, vector.left, vector.top);
        let (ox, oy) = self.geom.page_pt_to_px(x, y);
        let scale = self.geom.scale;
        let dev = |p: &crate::outline::Point| {
            (ox + p.x.to_pt_f64() * scale, oy - p.y.to_pt_f64() * scale)
        };
        let subpaths = flatten_subpaths(&vector.path, dev);
        let stroke = if vector.paint != VectorPaint::Fill && vector.stroke_width > Length::ZERO {
            stroke_polygons(&subpaths, vector.stroke_width.to_pt_f64() * scale * 0.5)
        } else {
            Vec::new()
        };
        let fill: Vec<_> = if vector.paint == VectorPaint::Stroke {
            Vec::new()
        } else {
            subpaths.into_iter().map(|p| p.points).collect()
        };

        let (paper_l, paper_t) = self.geom.page_pt_to_px(0.0, 0.0);
        let (paper_r, paper_b) = self.geom.page_pt_to_px(
            self.res.setup.width.to_pt_f64(),
            self.res.setup.height.to_pt_f64(),
        );
        let mut left = f64::INFINITY;
        let mut top = f64::INFINITY;
        let mut right = f64::NEG_INFINITY;
        let mut bottom = f64::NEG_INFINITY;
        for &(x, y) in fill.iter().chain(&stroke).flatten() {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
        let x0 = (left.max(paper_l).floor() as u32).max(self.off_x);
        let y0 = (top.max(paper_t).floor() as u32).max(self.off_y);
        let x1 = (right.min(paper_r).ceil() as u32).min(self.off_x + self.buf_w);
        let y1 = (bottom.min(paper_b).ceil() as u32).min(self.off_y + self.buf_h);
        if x1 <= x0 || y1 <= y0 || paper_r <= paper_l || paper_b <= paper_t {
            return;
        }
        let bounds = ScanBounds {
            x: f64::from(x0),
            y: f64::from(y0),
            width: x1 - x0,
            height: y1 - y0,
            clip: (paper_l, paper_t, paper_r, paper_b),
        };
        scan_polygons(&fill, &stroke, bounds, |row, coverage| {
            let stride = self.buf_w as usize;
            let start =
                (y0 as usize + row - self.off_y as usize) * stride + (x0 - self.off_x) as usize;
            for (dst, &cov) in gray[start..start + coverage.len()].iter_mut().zip(coverage) {
                *dst = (*dst).max(coverage_to_ink(cov));
            }
        });
    }

    /// 把一条 [`PageItem::Rule`] 画成**版心宽**实心横线（整页与局部光栅化共用；R-29①）。
    ///
    /// 等价于 [`ItemCanvas::draw_rule_band`] 取 `left = 0`、`width = 版心宽`：两个变体
    /// 共用同一条落笔路径，所以同一 `(top, thickness)` 的 `Rule` 像素与改前逐字节相同。
    fn draw_rule(&self, gray: &mut [u8], top: Length, thickness: Length) {
        self.draw_rule_band(
            gray,
            Length::ZERO,
            self.res.setup.content_width(),
            top,
            thickness,
        );
    }

    /// 把一条横线（[`PageItem::Rule`] / [`PageItem::RuleSegment`]）画成实心横线
    /// （整页与局部光栅化共用；R-29①，注区分隔线走同一条通道）。
    ///
    /// # 几何（与三个导出器同口径）
    ///
    /// - 横向：`left` → `left + width`（L2 的 `[margin + left, margin + left + width]`）；
    ///   `Rule` 取 `left = 0`、`width = 版心宽`，`RuleSegment` 取自己的 `left`/`width`
    ///   （注区分隔线 = 版心左缘起、版心宽 30%）；
    /// - 纵向：线带占 L2 的 `[margin + top, margin + top + thickness]`，中心
    ///   `margin + top + thickness/2`（公式同 `render/pdf.rs` 的规则内容流与
    ///   `render/svg.rs` 的 `<line>`）；
    /// - L1→L2 走 [`crate::layout::page_point`]（H3 的同一套纪律：本模块不自己加页边距
    ///   偏移、不写"页高减 y"），L2→L3 走 [`CanvasGeometry::page_pt_to_px`]。
    ///
    /// # 量化（整数像素）
    ///
    /// 跨过上面两个既有映射后**立刻量化成整数像素**（行带 = 真实线带里居中的
    /// `h_px` 行、列范围 = 取整后的左右缘），之后全是整数运算：浮点只用于把既有映射的
    /// `f64` 输出**一次性**量化（`round` 与半像素居中），没有新增浮点字段/结构，也没有
    /// 第二套坐标换算（本模块的浮点地图仍只有 `CanvasGeometry`）。
    ///
    /// 为什么量化成整行而不是做抗锯齿：导出里的线是**实心黑线**，GUI 的 1–2px
    /// 三线做覆盖率抗锯齿会发灰（1pt 线在 2× 缩放下变成"一行 128 + 一行 127"），
    /// 与"三线表"的观感不符；整数落点也让"局部 == 整页逐字节相等"不依赖浮点求值次序。
    ///
    /// 取整口径：`h_px = round(thickness × scale)`，**下限 1px**（0.5pt 细线在低 DPI 下
    /// 会四舍五入成 0，取 1 保证线在 GUI 里真的可见——R-29 的原始症状）；整条线
    /// 在真实线带内**居中**，所以线中心的误差 ≤ 0.5px。零/负线宽不写任何像素。
    ///
    /// 写入坐标是"整页绝对坐标 − 平移"（`buf_*` = 画布尺寸、`off_*` = 平移量，
    /// 整页路径 `off = 0`），因此局部结果与整页结果的同区域逐像素相同；
    /// 合成沿用字形的 `max`（覆盖率取并集，线与文字重叠不叠黑）。
    fn draw_rule_band(
        &self,
        gray: &mut [u8],
        left: Length,
        width: Length,
        top: Length,
        thickness: Length,
    ) {
        let (geom, res, buf_w, buf_h, off_x, off_y) = (
            self.geom, self.res, self.buf_w, self.buf_h, self.off_x, self.off_y,
        );
        if thickness.milli() <= 0 {
            // 零/负线宽没有可见墨（导出侧同样画不出线），不碰像素
            return;
        }
        // L1→L2：与三个导出器同一个入口（不自己算页边距偏移）
        let (x0_pt, y_band_pt) = crate::layout::page_point(res, left, top);
        let (x1_pt, _) = crate::layout::page_point(res, left + width, top);
        // L2→L3：唯一来源；这两次映射之后全部量化成整数
        let (x0_px, _) = geom.page_pt_to_px(x0_pt, 0.0);
        let (x1_px, _) = geom.page_pt_to_px(x1_pt, 0.0);
        let (_, band_top_px) = geom.page_pt_to_px(0.0, y_band_pt);
        let (_, band_bottom_px) = geom.page_pt_to_px(0.0, y_band_pt + thickness.to_pt_f64());
        let band_h_px = band_bottom_px - band_top_px;
        if !(x0_px.is_finite()
            && x1_px.is_finite()
            && band_top_px.is_finite()
            && band_h_px.is_finite())
        {
            // 字体/设置异常导致的非有限坐标：跳过这条线，不写半画布黑条
            return;
        }
        // 线宽 px：四舍五入，下限 1px（保证细线可见）
        let height_px = (band_h_px.round() as i64).max(1);
        // 像素带在真实线带里居中（中心误差 ≤ 0.5px）
        let top_px = (band_top_px + (band_h_px - height_px as f64) * 0.5).round() as i64;
        let (x0_px, x1_px) = (x0_px.round() as i64, x1_px.round() as i64);
        if x1_px <= x0_px {
            // 版心宽在像素网格上退化为 0：没有可画的水平跨度
            return;
        }
        // 与子画布求交（整页路径 off = 0、buf = 整画布）
        let row_start = top_px.max(i64::from(off_y));
        let row_end = top_px
            .saturating_add(height_px)
            .min(i64::from(off_y) + i64::from(buf_h));
        let col_start = x0_px.max(i64::from(off_x));
        let col_end = x1_px.min(i64::from(off_x) + i64::from(buf_w));
        if row_end <= row_start || col_end <= col_start {
            return;
        }
        let stride = buf_w as usize;
        let a = (col_start - i64::from(off_x)) as usize;
        let b = (col_end - i64::from(off_x)) as usize;
        for row in row_start..row_end {
            let dst_row = (row - i64::from(off_y)) as usize;
            let base = dst_row.saturating_mul(stride);
            let Some(line) = gray.get_mut(base.saturating_add(a)..base.saturating_add(b)) else {
                continue;
            };
            for px in line.iter_mut() {
                if *px < 255 {
                    *px = 255;
                }
            }
        }
    }

    /// 把一张 [`PageItem::Image`] 按页内矩形缩放绘制成墨覆盖率（R-34①）。
    ///
    /// # 几何（与三个导出器同口径）
    ///
    /// - 矩形：`left/top/width/height` 是版心坐标（L1，1/1000pt），与 [`crate::layout::Block::top`]
    ///   同口径；`width/height` 是页内**绘制**尺寸（pt），与源图像素尺寸 `px_w/px_h` 无关
    ///   （排版/调用方可以缩放图片）；
    /// - L1→L2 走 [`crate::layout::page_point`]（H3：本模块不自己加页边距、不写"页高减 y"），
    ///   L2→L3 走 [`CanvasGeometry::page_pt_to_px`]，四个边各自 `round` 到整数像素。
    ///   导出侧（PDF `/ImageMatrix`、SVG `<image>` 的 x/y/w/h、HTML 的绝对定位）用的是
    ///   同一组 L2 坐标，本模块只多一步像素量化；
    /// - 写入坐标是"整页绝对坐标 − 子画布平移"（`off_*`），量化之后**全是整数运算**，
    ///   所以局部路径与整页路径的同一矩形逐像素相同（T-E7 不变量）。
    ///
    /// # 缩放：最近邻（v1 的有意选择）
    ///
    /// 目标像素中心映射到源图坐标后取整：
    /// `sx = (2·dx+1)·px_w / (2·dst_w)`（行同理，`dy` 换成 `sy/px_h/dst_h`），其中
    /// `dx ∈ [0, dst_w)` 是目标像素相对图矩形左上角的偏移。整除全是整数，没有浮点
    /// **换算**（浮点只用于既有两个映射的一次性量化）。
    ///
    /// 与导出渲染的差异（诚实清单）：导出把**原图**交给 PDF/SVG/HTML，缩放算法由
    /// 阅读器决定（通常平滑/双线性）；GUI 预览用最近邻——实现简单、结果确定（同一
    /// 像素任何平台一致），非整数倍缩放时会有锯齿/摩尔纹。v1 先保证"看得见图"，
    /// 质量版换双线性不需要改本函数的几何/合成契约。
    ///
    /// # 颜色与合成（全整数）
    ///
    /// - 颜色 → 亮度：整数公式 `luma = (r·299 + g·587 + b·114) / 1000`（整除/floor，
    ///   值域 0..=255；`299+587+114 = 1000`，纯白得 255）；
    /// - alpha 混合到**白底**：`ink = ((255 − luma) · a + 127) / 255`（四舍五入；
    ///   `a = 255` 时就是 `255 − luma`，`a = 0` 时是 0 = 纸白）；
    /// - 写入与字形同一个 `max` 合成：灰度通道是**覆盖率不是透明度**（重叠不越叠越黑），
    ///   图与文字/表格线重叠时后来者不会擦掉先画的内容（"互不覆盖"）。
    ///
    /// # 防御性检查（不 panic、不越界读）
    ///
    /// `px_w == 0` / `px_h == 0` / `pixels.len() != px_w·px_h·4` / 矩形宽高非正 /
    /// 坐标非有限时**跳过**该图（[`PageImage`] 文档说明这是防御性检查，正常解码路径
    /// 不可达；三个导出器也是同一口径）。
    fn draw_image(&self, gray: &mut [u8], img: &PageImage) {
        let (geom, res, buf_w, buf_h, off_x, off_y) = (
            self.geom, self.res, self.buf_w, self.buf_h, self.off_x, self.off_y,
        );
        // 防御：空图 / 像素长度不自洽（手工构造的坏 PageImage）直接跳过，不读越界。
        let (px_w, px_h) = (img.px_w, img.px_h);
        if px_w == 0 || px_h == 0 {
            return;
        }
        let expected_len = (px_w as usize)
            .saturating_mul(px_h as usize)
            .saturating_mul(4);
        if img.pixels.len() != expected_len {
            return;
        }
        if img.width.milli() <= 0 || img.height.milli() <= 0 {
            return;
        }
        // L1→L2：与三个导出器同一个入口（不自己算页边距偏移）
        let (x0_pt, y0_pt) = crate::layout::page_point(res, img.left, img.top);
        let (x1_pt, y1_pt) =
            crate::layout::page_point(res, img.left + img.width, img.top + img.height);
        // L2→L3：唯一来源；这两次映射之后全部量化成整数
        let (fx0, fy0) = geom.page_pt_to_px(x0_pt, y0_pt);
        let (fx1, fy1) = geom.page_pt_to_px(x1_pt, y1_pt);
        if !(fx0.is_finite() && fy0.is_finite() && fx1.is_finite() && fy1.is_finite()) {
            return;
        }
        let (x0, y0) = (fx0.round() as i64, fy0.round() as i64);
        let (x1, y1) = (fx1.round() as i64, fy1.round() as i64);
        let (dst_w, dst_h) = (x1 - x0, y1 - y0);
        if dst_w <= 0 || dst_h <= 0 {
            // 矩形在像素网格上退化为 0（小于半个像素）：没有可见像素
            return;
        }
        // 与子画布求交（整页路径 off = 0、buf = 整画布）
        let row_start = y0.max(i64::from(off_y));
        let row_end = y1.min(i64::from(off_y) + i64::from(buf_h));
        let col_start = x0.max(i64::from(off_x));
        let col_end = x1.min(i64::from(off_x) + i64::from(buf_w));
        if row_end <= row_start || col_end <= col_start {
            return;
        }
        let stride = buf_w as usize;
        let src_stride = px_w as usize;
        // 最近邻的分母：2 × 目标边长（目标像素中心 → 源坐标，见函数文档）
        let denom_x = dst_w.saturating_mul(2);
        let denom_y = dst_h.saturating_mul(2);
        let (px_w_i, px_h_i) = (i64::from(px_w), i64::from(px_h));
        for y in row_start..row_end {
            let dy = y - y0; // 0 .. dst_h
            let sy = (dy.saturating_mul(2).saturating_add(1)).saturating_mul(px_h_i) / denom_y;
            let src_row = (sy as usize).saturating_mul(src_stride);
            let dst_row = (y - i64::from(off_y)) as usize;
            let base = dst_row.saturating_mul(stride);
            for x in col_start..col_end {
                let dx = x - x0; // 0 .. dst_w
                let sx = (dx.saturating_mul(2).saturating_add(1)).saturating_mul(px_w_i) / denom_x;
                let src_idx = (src_row + sx as usize).saturating_mul(4);
                let Some(px4) = img.pixels.get(src_idx..src_idx.saturating_add(4)) else {
                    continue;
                };
                let r = u32::from(px4[0]);
                let g = u32::from(px4[1]);
                let b = u32::from(px4[2]);
                let a = u32::from(px4[3]);
                // 颜色 → 亮度（整数/floor，公式见函数文档）
                let luma = (r * 299 + g * 587 + b * 114) / 1000;
                // alpha 混合到白底 → 该像素的墨覆盖率（0..=255）
                let ink = (((255 - luma) * a + 127) / 255) as u8;
                let dst = base.saturating_add((x - i64::from(off_x)) as usize);
                if let Some(px) = gray.get_mut(dst) {
                    if *px < ink {
                        *px = ink;
                    }
                }
            }
        }
    }
}

/// 把"排版把错误吞掉了"这种状态判成错误（MT-2002）。
///
/// `layout::layout` 保持 infallible 签名（TD-23 的修法在排版模块，不在这里），
/// 所以失败会退回 `pages: [] / glyph_count: 0`。**有文字却 0 字形**只有三种可能：
/// 版心放不下一行（MT-2002）、字体缺字形（MT-3003）、排版 bug（MT-5001）；
/// 一律按"排不出来"报错，不交付白纸。
fn ensure_laid_out(tree: &Tree, res: &LayoutResult) -> Result<()> {
    let has_text = tree.nodes.iter().any(|n| !n.text.trim().is_empty());
    if has_text && res.glyph_count == 0 {
        return Err(MatiaError::new(
            Code::LayoutPageTooShort,
            "排版未产出任何字形（版心放不下一行，或字体缺字形）",
        ));
    }
    Ok(())
}

/// 一个字形在**设备像素**里的覆盖率位图。
///
/// 坐标约定：`left`/`top` 是位图左上角**相对字形原点（基线左端）**的像素偏移，
/// y 向下为正（与 L3 一致）。
struct GlyphBitmap {
    left: i32,
    top: i32,
    width: u32,
    height: u32,
    alpha: Vec<u8>,
}

impl GlyphBitmap {
    fn empty() -> Self {
        Self {
            left: 0,
            top: 0,
            width: 0,
            height: 0,
            alpha: Vec::new(),
        }
    }
    fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// 字形位图缓存：键 = `(字形 ID, 字号毫点, scale 位模式)`。
///
/// **可跨 `rasterize` 调用复用**（会话级，见 [`Renderer::rasterize_with_cache`]），
/// 所以键里必须带 `scale`：同一个字形在 100% 与 150% 缩放下的位图不同。
///
/// 中文正文字符重复率极高（一页 1568 个字形里常常只有 300 多个不同字形），
/// 这层缓存把轮廓展平 + 填充的活砍掉约 80%；会话级复用时，编辑后的局部重绘
/// 只需栅格化"新出现的字形"（通常 1–2 个），而不是整行/整页。
///
/// 内存有界：条目数到 [`MAX_GLYPH_CACHE_ENTRIES`] 时整体清空（不引 LRU 依赖）。
#[derive(Default)]
pub struct GlyphCache {
    map: HashMap<(u32, i32, u64), GlyphBitmap>,
}

/// 会话级字形缓存的最大条目数（每条约几百字节；8192 条约数 MiB）。
///
/// 上限触发时**整体清空**而不是 LRU：清空后下一帧重新栅格化，正确性不受影响；
/// 正常会话（一套字体、一两个缩放档）远达不到这个数量。
const MAX_GLYPH_CACHE_ENTRIES: usize = 8192;

impl GlyphCache {
    fn get(
        &mut self,
        font: &FontRef<'_>,
        gid: skrifa::GlyphId,
        size: Length,
        scale: f64,
    ) -> &GlyphBitmap {
        use std::collections::hash_map::Entry;
        let key = (gid.to_u32(), size.milli(), scale.to_bits());
        if !self.map.contains_key(&key) && self.map.len() >= MAX_GLYPH_CACHE_ENTRIES {
            self.map.clear();
        }
        match self.map.entry(key) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(v) => v.insert(rasterize_glyph(font, gid, size, scale)),
        }
    }
}

/// 一个字形 → 设备像素覆盖率位图。
fn rasterize_glyph(
    font: &FontRef<'_>,
    gid: skrifa::GlyphId,
    size: Length,
    scale: f64,
) -> GlyphBitmap {
    if !(scale.is_finite() && scale > 0.0) {
        return GlyphBitmap::empty();
    }
    let cmds = crate::outline::glyph_path(font, gid, size);
    if cmds.is_empty() {
        return GlyphBitmap::empty();
    }
    let polys = flatten_path(&cmds, scale);
    if polys.is_empty() {
        return GlyphBitmap::empty();
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (x, y) in polys.iter().flatten() {
        if !(x.is_finite() && y.is_finite()) {
            continue;
        }
        if *x < min_x {
            min_x = *x;
        }
        if *y < min_y {
            min_y = *y;
        }
        if *x > max_x {
            max_x = *x;
        }
        if *y > max_y {
            max_y = *y;
        }
    }
    if !(min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite()) {
        return GlyphBitmap::empty();
    }
    // 外扩 1px 给抗锯齿留边
    let left = min_x.floor() as i64 - 1;
    let top = min_y.floor() as i64 - 1;
    let right = max_x.ceil() as i64 + 1;
    let bottom = max_y.ceil() as i64 + 1;
    let w = right - left;
    let h = bottom - top;
    if w <= 0 || h <= 0 || w > MAX_GLYPH_PX || h > MAX_GLYPH_PX {
        return GlyphBitmap::empty();
    }
    let alpha = fill_polygons(&polys, left as f64, top as f64, w as u32, h as u32);
    GlyphBitmap {
        left: left as i32,
        top: top as i32,
        width: w as u32,
        height: h as u32,
        alpha,
    }
}

/// 轮廓指令 → 设备像素折线多边形（闭合子路径各一个 `Vec`）。
///
/// 字体坐标 y 向上、原点基线左端；换算到"相对字形原点的设备像素、y 向下"：
/// `x_px = x_pt × scale`、`y_px = −y_pt × scale`。
fn flatten_path(cmds: &[PathCmd], scale: f64) -> Vec<Vec<(f64, f64)>> {
    let dev = |p: &crate::outline::Point| (p.x.to_pt_f64() * scale, -(p.y.to_pt_f64()) * scale);
    flatten_subpaths(cmds, dev)
        .into_iter()
        .map(|p| p.points)
        .collect()
}

type DevicePoint = (f64, f64);

struct Subpath {
    points: Vec<DevicePoint>,
    closed: bool,
}

fn flatten_subpaths(
    cmds: &[PathCmd],
    dev: impl Fn(&crate::outline::Point) -> DevicePoint,
) -> Vec<Subpath> {
    let mut polys = Vec::new();
    let mut cur = Vec::new();
    let mut pen = (0.0f64, 0.0f64);
    let mut start = (0.0f64, 0.0f64);
    for c in cmds {
        match c {
            PathCmd::MoveTo(p) => {
                if cur.len() >= 2 {
                    polys.push(Subpath {
                        points: std::mem::take(&mut cur),
                        closed: false,
                    });
                }
                cur.clear();
                let q = dev(p);
                cur.push(q);
                pen = q;
                start = q;
            }
            PathCmd::LineTo(p) => {
                let q = dev(p);
                cur.push(q);
                pen = q;
            }
            PathCmd::QuadTo(cp, end) => {
                let a = dev(cp);
                let b = dev(end);
                let n = flatten_steps(pen, &[a, b]);
                for i in 1..=n {
                    let t = i as f64 / n as f64;
                    cur.push(quad_at(pen, a, b, t));
                }
                pen = b;
            }
            PathCmd::CurveTo(c0, c1, end) => {
                let a = dev(c0);
                let b = dev(c1);
                let c2 = dev(end);
                let n = flatten_steps(pen, &[a, b, c2]);
                for i in 1..=n {
                    let t = i as f64 / n as f64;
                    cur.push(cubic_at(pen, a, b, c2, t));
                }
                pen = c2;
            }
            PathCmd::Close => {
                if cur.len() >= 2 {
                    polys.push(Subpath {
                        points: std::mem::take(&mut cur),
                        closed: true,
                    });
                }
                cur.clear();
                cur.push(start);
                pen = start;
            }
        }
    }
    if cur.len() >= 2 {
        polys.push(Subpath {
            points: cur,
            closed: false,
        });
    }
    polys
}

/// Butt caps and miter joins (SVG defaults); over-limit miters become bevels.
/// Segment and join polygons have the same winding so overlaps form a union.
fn stroke_polygons(subpaths: &[Subpath], radius: f64) -> Vec<Vec<DevicePoint>> {
    let mut polygons = Vec::new();
    for path in subpaths {
        let mut points = path.points.clone();
        points.dedup();
        if path.closed && points.first() == points.last() {
            points.pop();
        }
        if points.len() < 2 {
            continue;
        }
        let n = points.len();
        let count = if path.closed { n } else { n - 1 };
        let mut normals = Vec::with_capacity(count);
        for i in 0..count {
            let a = points[i];
            let b = points[(i + 1) % n];
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy);
            let u = (-dy / len, dx / len);
            normals.push(u);
            let (nx, ny) = (u.0 * radius, u.1 * radius);
            polygons.push(vec![
                (a.0 - nx, a.1 - ny),
                (b.0 - nx, b.1 - ny),
                (b.0 + nx, b.1 + ny),
                (a.0 + nx, a.1 + ny),
            ]);
        }
        let joins = if path.closed { 0..n } else { 1..n - 1 };
        for i in joins {
            let p = points[i];
            let a = normals[(i + count - 1) % count];
            let b = normals[i];
            let cross = a.0 * b.1 - a.1 * b.0;
            if cross.abs() <= 1e-12 {
                continue;
            }
            let r = -cross.signum() * radius;
            let mut join = vec![p, (p.0 + a.0 * r, p.1 + a.1 * r)];
            let denom = 1.0 + a.0 * b.0 + a.1 * b.1;
            // Miter length / radius = sqrt(2 / denom); default miter limit is 4.
            if denom >= 2.0 / 16.0 {
                join.push((p.0 + (a.0 + b.0) * r / denom, p.1 + (a.1 + b.1) * r / denom));
            }
            join.push((p.0 + b.0 * r, p.1 + b.1 * r));
            if cross < 0.0 {
                join.reverse();
            }
            polygons.push(join);
        }
    }
    polygons
}

/// 按控制多边形长度定展平段数（弦高近似），并夹在 `1..=MAX_FLATTEN_STEPS`。
fn flatten_steps(from: (f64, f64), ctrl: &[(f64, f64)]) -> usize {
    let mut len = 0.0;
    let mut prev = from;
    for &p in ctrl {
        len += ((p.0 - prev.0).powi(2) + (p.1 - prev.1).powi(2)).sqrt();
        prev = p;
    }
    if !len.is_finite() || len <= 0.0 {
        return 1;
    }
    let n = (len / FLATTEN_TOLERANCE_PX).ceil();
    if !n.is_finite() || n < 1.0 {
        return 1;
    }
    if n > MAX_FLATTEN_STEPS as f64 {
        MAX_FLATTEN_STEPS
    } else {
        n as usize
    }
}

/// 二次贝塞尔在 `t` 处的点。
fn quad_at(p0: (f64, f64), c: (f64, f64), p1: (f64, f64), t: f64) -> (f64, f64) {
    let mt = 1.0 - t;
    (
        mt * mt * p0.0 + 2.0 * mt * t * c.0 + t * t * p1.0,
        mt * mt * p0.1 + 2.0 * mt * t * c.1 + t * t * p1.1,
    )
}

/// 三次贝塞尔在 `t` 处的点。
fn cubic_at(p0: (f64, f64), c0: (f64, f64), c1: (f64, f64), p1: (f64, f64), t: f64) -> (f64, f64) {
    let mt = 1.0 - t;
    let a = mt * mt * mt;
    let b = 3.0 * mt * mt * t;
    let c = 3.0 * mt * t * t;
    let d = t * t * t;
    (
        a * p0.0 + b * c0.0 + c * c1.0 + d * p1.0,
        a * p0.1 + b * c0.1 + c * c1.1 + d * p1.1,
    )
}

/// 非零环绕扫描线填充：纵向 `SUBSAMPLES_Y` 子扫描线 + 横向解析覆盖率。
///
/// `origin_x`/`origin_y` 是位图左上角在设备空间的位置（`polys` 的坐标减去它即像素列）。
fn fill_polygons(
    polys: &[Vec<(f64, f64)>],
    origin_x: f64,
    origin_y: f64,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let mut alpha = Vec::with_capacity((width as usize).saturating_mul(height as usize));
    let bounds = ScanBounds {
        x: origin_x,
        y: origin_y,
        width,
        height,
        clip: (
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::INFINITY,
        ),
    };
    scan_polygons(polys, &[], bounds, |_, coverage| {
        alpha.extend(coverage.iter().map(|&c| coverage_to_ink(c)));
    });
    alpha
}

struct ScanBounds {
    x: f64,
    y: f64,
    width: u32,
    height: u32,
    clip: (f64, f64, f64, f64),
}

fn coverage_to_ink(c: f32) -> u8 {
    (c * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Two independent nonzero fills are unioned before coverage is accumulated.
fn scan_polygons(
    fill: &[Vec<DevicePoint>],
    stroke: &[Vec<DevicePoint>],
    bounds: ScanBounds,
    mut output: impl FnMut(usize, &[f32]),
) {
    let w = bounds.width as usize;
    let h = bounds.height as usize;
    let mut cov = vec![0f32; w];

    // 边表：统一成 y 向下、y0 < y1，并用 ±1 记录方向（非零环绕）
    let mut edges = Vec::new();
    for (group, polys) in [fill, stroke].into_iter().enumerate() {
        for poly in polys {
            let n = poly.len();
            if n < 2 {
                continue;
            }
            for i in 0..n {
                let (x0, y0) = poly[i];
                let (x1, y1) = poly[(i + 1) % n];
                if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
                    continue;
                }
                if (y1 - y0).abs() < 1e-12 {
                    continue; // 水平边不参与扫描线
                }
                if y1 > y0 {
                    edges.push((x0, y0, x1, y1, 1, group));
                } else {
                    edges.push((x1, y1, x0, y0, -1, group));
                }
            }
        }
    }

    let sub_rows = h.saturating_mul(SUBSAMPLES_Y);
    let weight = 1.0 / SUBSAMPLES_Y as f64;
    let mut xs: Vec<(f64, i32, usize)> = Vec::new();
    for sy in 0..sub_rows {
        if sy % SUBSAMPLES_Y == 0 {
            cov.fill(0.0);
        }
        let y = bounds.y + (sy as f64 + 0.5) / SUBSAMPLES_Y as f64;
        xs.clear();
        for &(x0, y0, x1, y1, dir, group) in &edges {
            // 半开区间 [y0, y1)：共享顶点只算一次，不会重复计覆盖
            if y >= y0 && y < y1 && y >= bounds.clip.1 && y < bounds.clip.3 {
                let t = (y - y0) / (y1 - y0);
                xs.push((x0 + (x1 - x0) * t, dir, group));
            }
        }
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut wind = [0i64; 2];
        for pair in xs.windows(2) {
            wind[pair[0].2] += i64::from(pair[0].1);
            let a = pair[0].0.max(bounds.clip.0);
            let b = pair[1].0.min(bounds.clip.2);
            if wind != [0, 0] && b > a {
                accumulate_span(&mut cov, a - bounds.x, b - bounds.x, weight);
            }
        }
        if sy % SUBSAMPLES_Y == SUBSAMPLES_Y - 1 {
            output(sy / SUBSAMPLES_Y, &cov);
        }
    }
}

/// 一行内把 `[x0, x1)` 的覆盖率按像素列的**重叠长度**累加进去（横向解析抗锯齿）。
fn accumulate_span(row: &mut [f32], x0: f64, x1: f64, weight: f64) {
    let w = row.len();
    if w == 0 {
        return;
    }
    if !(x0.is_finite() && x1.is_finite()) {
        return;
    }
    let (a, b) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    let lo = if a > 0.0 { a } else { 0.0 };
    let hi = if b < w as f64 { b } else { w as f64 };
    if hi <= lo {
        return;
    }
    let first = lo.floor() as usize;
    let last = (hi.ceil() as usize).min(w);
    for col in first..last {
        let left = lo.max(col as f64);
        let right = hi.min(col as f64 + 1.0);
        let overlap = right - left;
        if overlap > 0.0 {
            if let Some(cell) = row.get_mut(col) {
                *cell += (overlap * weight) as f32;
            }
        }
    }
}

/// 把字形覆盖率和画布取 `max` 后写入（覆盖率不是透明度，重叠不该叠黑）。
fn blit_glyph(dst: &mut [u8], dst_w: u32, dst_h: u32, bmp: &GlyphBitmap, ox: i32, oy: i32) {
    if bmp.is_empty() {
        return;
    }
    let dw = dst_w as i64;
    let dh = dst_h as i64;
    for row in 0..bmp.height as i64 {
        let dy = oy as i64 + bmp.top as i64 + row;
        if dy < 0 || dy >= dh {
            continue;
        }
        let base = dy as usize * dst_w as usize;
        for col in 0..bmp.width as i64 {
            let dx = ox as i64 + bmp.left as i64 + col;
            if dx < 0 || dx >= dw {
                continue;
            }
            let src_idx = row as usize * bmp.width as usize + col as usize;
            let Some(&a) = bmp.alpha.get(src_idx) else {
                continue;
            };
            if a == 0 {
                continue;
            }
            if let Some(px) = dst.get_mut(base + dx as usize) {
                if *px < a {
                    *px = a;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::PageSetup;

    fn font_bytes() -> Vec<u8> {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        std::fs::read(p).unwrap_or_default()
    }

    fn laid_out(text: &str) -> Option<(Vec<u8>, LayoutResult)> {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return None;
        }
        let r = Renderer::new(&bytes).ok()?;
        let tree = Tree {
            nodes: vec![crate::doc::Node {
                id: "par-0001".into(),
                kind: "Paragraph".into(),
                parent: None,
                unknown: false,
                text: text.into(),
                props: crate::doc::NodeProps::default(),
            }],
            format_version: crate::doc::SUPPORTED_FORMAT,
        };
        let res = r.layout(&tree, &PageSetup::a4_default()).ok()?;
        Some((bytes, res))
    }

    #[test]
    fn test_raster_ink_appears_and_margins_stay_white() {
        // 核心验收：有字的地方必须落墨，版心之外必须纯白（否则就是"黑屏/花屏"）
        let Some((bytes, res)) = laid_out("光栅化必须真的画出字形，否则外部壳层看到的是黑屏。")
        else {
            return;
        };
        let r = Renderer::new(&bytes).expect("字体");
        let img = r.rasterize(&res, 0, 800, 1131).expect("光栅化");
        assert_eq!(img.width, 800);
        assert_eq!(img.height, 1131);
        assert_eq!(img.gray.len(), 800 * 1131);
        // 实测（dev 构建，800×1131）：ink(127)=963 / ink(16)=2190 / ink(1)=2406。
        // 26 个 10.5pt 汉字在 1.34 倍缩放下约 14px 高，笔画细 → 半覆盖以上的像素不到千个。
        let ink = img.ink_pixels(127);
        assert!(ink > 500, "墨像素太少（{ink}），光栅化没画出内容");
        assert!(
            img.ink_pixels(16) > 1500,
            "含抗锯齿的墨像素也太少（{}），字形没真正落下",
            img.ink_pixels(16)
        );
        // 顶部边距带（远在版心之上）必须一尘不染
        let mut top_band = 0usize;
        for y in 0..20usize {
            for x in 0..800usize {
                if img.gray[y * 800 + x] > 8 {
                    top_band += 1;
                }
            }
        }
        assert_eq!(top_band, 0, "页边距里不该有墨（坐标契约被破坏）");
    }

    #[test]
    fn test_raster_page_to_px_agrees_with_page_point() {
        // page_to_px 必须与 layout::page_point 同源：不许另算一套偏移
        let res = LayoutResult {
            setup: PageSetup::a4_default(),
            pages: Vec::new(),
            glyph_count: 0,
        };
        let img = RasterImage {
            width: 595,
            height: 842,
            gray: vec![0; 595 * 842],
            scale: 1.0,
            origin_x: 0.0,
            origin_y: 0.0,
        };
        let (x, y) = img.page_to_px(&res, Length::ZERO, Length::ZERO);
        let (px, py) = crate::layout::page_point(&res, Length::ZERO, Length::ZERO);
        assert!((x - px).abs() < 1e-9, "x 必须等于 page_point.x");
        assert!((y - py).abs() < 1e-9, "y 必须等于 page_point.y");
    }

    #[test]
    fn test_raster_empty_document_is_white_paper_not_error() {
        // 空文档：白纸，不是错误，也不是黑屏
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let r = Renderer::new(&bytes).expect("字体");
        let res = LayoutResult {
            setup: PageSetup::a4_default(),
            pages: Vec::new(),
            glyph_count: 0,
        };
        let img = r.rasterize(&res, 0, 64, 64).expect("空文档必须能出图");
        assert_eq!(img.ink_pixels(0), 0, "白纸不该有任何墨");
        let rgba = img.to_rgba8();
        assert_eq!(rgba.len(), 64 * 64 * 4);
        assert_eq!(&rgba[0..4], &[255, 255, 255, 255], "纸是白的");
    }

    #[test]
    fn test_raster_rejects_degenerate_target_and_bad_page() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let r = Renderer::new(&bytes).expect("字体");
        let res = LayoutResult {
            setup: PageSetup::a4_default(),
            pages: vec![],
            glyph_count: 0,
        };
        assert!(r.rasterize(&res, 0, 0, 10).is_err(), "0 宽必须报错");
        assert!(r.rasterize(&res, 0, 10, 0).is_err(), "0 高必须报错");
        let mut one = res.clone();
        one.pages = vec![crate::layout::Page {
            blocks: Vec::new(),
            grid: crate::page::Grid {
                origin: Length::ZERO,
                pitch: Length::from_milli(1),
            },
            // P3 通道（T-008）：本测试只造"空页"，非行内容恒空。
            items: Vec::new(),
        }];
        assert!(r.rasterize(&one, 1, 10, 10).is_err(), "页码越界必须报错");
        assert!(r.rasterize(&one, 0, 10, 10).is_ok(), "合法页必须能出图");
    }

    #[test]
    fn test_raster_layout_failure_is_not_swallowed_as_blank_page() {
        // 有文字 + 0 字形 = 排不出来，必须报 MT-2002，不能当"排版成功、白纸一张"
        let tree = Tree {
            nodes: vec![crate::doc::Node {
                id: "par-0001".into(),
                kind: "Paragraph".into(),
                parent: None,
                unknown: false,
                text: "有字".into(),
                props: crate::doc::NodeProps::default(),
            }],
            format_version: crate::doc::SUPPORTED_FORMAT,
        };
        let empty = LayoutResult {
            setup: PageSetup::a4_default(),
            pages: Vec::new(),
            glyph_count: 0,
        };
        let err = ensure_laid_out(&tree, &empty).expect_err("有文字却 0 字形必须报错");
        assert_eq!(err.code, Code::LayoutPageTooShort, "错误码应是 MT-2002");
        // 负控制：真空文档（没有文字）是合法白纸，不该报错
        let blank_tree = Tree {
            nodes: Vec::new(),
            format_version: crate::doc::SUPPORTED_FORMAT,
        };
        assert!(
            ensure_laid_out(&blank_tree, &empty).is_ok(),
            "空文档必须允许交付白纸"
        );
        // 负控制：正常排版结果（有字形）当然通过
        let tree2 = Tree {
            nodes: vec![crate::doc::Node {
                id: "par-0001".into(),
                kind: "Paragraph".into(),
                parent: None,
                unknown: false,
                text: "正文".into(),
                props: crate::doc::NodeProps::default(),
            }],
            format_version: crate::doc::SUPPORTED_FORMAT,
        };
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let r = Renderer::new(&bytes).expect("字体");
        let ok = r.rasterize(
            &r.layout(&tree2, &PageSetup::a4_default())
                .expect("正常排版必须成功"),
            0,
            200,
            283,
        );
        assert!(ok.is_ok(), "正常文档必须能出图");
    }

    #[test]
    fn test_raster_flatten_curves_within_tolerance() {
        // 展平：二次曲线的折线顶点必须落在曲线上（误差 ≤ 1/1000pt 的量化误差）
        let cmds = vec![
            PathCmd::MoveTo(crate::outline::Point {
                x: Length::ZERO,
                y: Length::ZERO,
            }),
            PathCmd::QuadTo(
                crate::outline::Point {
                    x: Length::from_pt(10),
                    y: Length::from_pt(10),
                },
                crate::outline::Point {
                    x: Length::from_pt(20),
                    y: Length::ZERO,
                },
            ),
        ];
        let polys = flatten_path(&cmds, 1.0);
        assert_eq!(polys.len(), 1, "未闭合子路径也要成多边形");
        let poly = &polys[0];
        assert!(poly.len() > 3, "曲线必须展平成多点，不能只剩端点");
        // 终点 (20, 0)（y 取反后仍是 0）
        let last = poly[poly.len() - 1];
        assert!((last.0 - 20.0).abs() < 1e-6, "终点 x 应≈20，实得 {last:?}");
        assert!(last.1.abs() < 1e-6, "终点 y 应≈0，实得 {last:?}");
        // 曲线上的点必须在弦上方（字体 y 向上 → 设备 y 为负）
        let mid = poly[poly.len() / 2];
        assert!(mid.1 < -1.0, "控制点在弦上方，设备 y 应为负：{mid:?}");
    }
}
