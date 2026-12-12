// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 光标叠层（桌面壳侧绘制）：**矢量画在引擎纹理之上，不进纹理、不进 PDF**。
//!
//! 规格：`docs/dev/editing-layer-spec.md` §1.5（`CanvasMap` 是壳侧唯一比例映射）、
//! §4.2（只画光标/选区，不重光栅化；叠层不参与像素一致性判据）、D-20（2 逻辑像素宽、
//! 主题色）。
//!
//! # 颜色从哪来（S-16 主题 token）
//!
//! 光标色 = 主题 `ui.caret`、选区色 = 主题 `ui.selection`（15% 强调色）。
//! 主题在 `app.rs::draw` 顶部应用到 `egui::Context`（`Theme::visuals` 把 12 个 token
//! 落到 egui 语义位）；本模块从 `painter.ctx().global_style().visuals` 取色，所以
//! **token 值不变时逐像素相同**，主题切换只改 chrome、不重光栅化纸面
//! （负控制：`app.rs::tests::test_theme_switch_does_not_rerasterize_paper`）。
//! 光标宽度仍是 D-20 的 2 逻辑像素常量（主题只改色，不改尺寸）。
//!
//! # 为什么必须有 `CanvasMap` 这一层
//!
//! [`caret_rect`] 给的是 **L3 画布像素**（原点 = `RasterImage` 的 `(0,0)`，画布左上），
//! egui 要的是**逻辑点**。两者只差一个比例，但比例必须只写一次（§1.5）：用
//! `page_rect.size() / canvas` 的矩形比例，同时吃掉 `pixels_per_point` 与纹理尺寸的
//! 四舍五入（`app.rs` 的 `tw/th` 是 `round` 过的）。若壳自己用 `pixels_per_point`
//! 另算一套，光标与字形会错开半像素——这正是 §1.5 铁律 3。
//!
//! # 叠层边界
//!
//! - 文字像素来自引擎纹理（D-07 方案 A 的承诺不变）；`painter.rect_filled` 只画光标。
//! - 导出 PDF 不经过本模块（`engine.rs` 的导出路径独立），所以光标永远不进产物。
//! - 颜色/宽度是**占位**：`docs/dev/editing-layer-spec.md` §6.6 的 N-3（光标/选区
//!   主题色设计交付物）还没到。主题 token 化时只改本文件的 [`CARET_COLOR`] 与
//!   [`CARET_WIDTH_LP`] 两个常量，不动坐标系与绘制流程。
//! - 本轮（T-E5）只画**光标**；选区高亮要等 T-E4 的 `selection_rects` 类型落地后
//!   下一波做（规格 §6.1 T-E5 任务卡的边界）。

use eframe::egui;
use matia_core::edit::caret::{caret_blink_visible, caret_rect, RectPx, CARET_BLINK_PERIOD_MS};
use matia_core::edit::doc_map::DocMap;
use matia_core::edit::selection::{selection_rects, Selection};
use matia_core::edit::{Caret, Point2, Px, ViewMap};
use matia_core::layout::LayoutResult;

/// 光标宽度（egui 逻辑点）：**D-20 定 2 逻辑像素**。
///
/// 它和 [`caret_rect`] 给的画布像素宽（≥1 px）是两回事：画布像素在屏幕上可能不足
/// 1 逻辑点（`page_rect.size() / canvas` < 1），而宽度是"视觉最小可辨"问题——
/// 由壳在屏幕空间补齐，**不许**把这个乘进引擎（DPI 不泄漏进 core，规格 §4.1 尾注）。
pub(crate) const CARET_WIDTH_LP: f32 = 2.0;

/// 光标颜色：主题 `ui.caret` 的落点（`Theme::visuals` → `text_cursor.stroke.color`）。
///
/// 取 `Context` 的当前 style 而不是另存一份 token：主题只有一个真源（`ui_theme`），
/// 叠层跟着 `Visuals` 走，不会出现"chrome 已换、光标还是旧色"的中间态。
fn caret_color(painter: &egui::Painter) -> egui::Color32 {
    painter
        .ctx()
        .global_style()
        .visuals
        .text_cursor
        .stroke
        .color
}

/// 选区高亮填充色：主题 `ui.selection` 的落点（`Theme::visuals` → `selection.bg_fill`）。
///
/// spec 的取值是"15% 强调色"（`#0E639C26` / `#3794FF26`），alpha 已含在 token 里；
/// 这里不再二次乘透明度（否则两套主题的 15% 会变成 2.25%）。
fn selection_fill(painter: &egui::Painter) -> egui::Color32 {
    painter.ctx().global_style().visuals.selection.bg_fill
}

/// 画布 ↔ egui 逻辑点的**唯一**比例映射（规格 §1.5）。
///
/// 两个方向都在这里，别处不许再乘除。比例取 `page_rect.size() / canvas`：
/// 它同时吃掉 `pixels_per_point` 与纹理尺寸四舍五入（`app.rs` 的 `tw/th` 是 round 过的），
/// 所以光标叠层与贴图永远对齐。
#[derive(Debug, Clone, Copy)]
pub(crate) struct CanvasMap {
    /// 贴图目标矩形（= 纸张在屏幕上占的矩形，`app.rs` 的 `page_rect`）
    pub(crate) page_rect: egui::Rect,
    /// 画布尺寸（= `RasterImage.width/height`）
    pub(crate) canvas: (u32, u32),
}

impl CanvasMap {
    /// L3 画布像素 → egui 逻辑点：`screen = page_rect.min + canvas_px × scale`。
    pub(crate) fn canvas_to_screen(&self, p: Point2<Px>) -> egui::Pos2 {
        let scale = self.px_scale();
        egui::pos2(
            self.page_rect.min.x + p.x.0 as f32 * scale.x,
            self.page_rect.min.y + p.y.0 as f32 * scale.y,
        )
    }

    /// egui 逻辑点 → L3 画布像素（四舍五入到最近整像素）。
    ///
    /// 取整口径与 `layout_to_px` 一致（"最近像素"），所以"点 → 画布 → 点"的往返
    /// 误差上界是半个画布像素（屏幕空间 ≤0.5 逻辑点，任务卡要求 < 1 逻辑点）。
    ///
    /// 本轮（T-E5）只有 `test_canvas_map_roundtrip` 调用它；生产侧的调用者是 T-E6 的
    /// 点击定位（`hit_test_doc`，规格 §1.5 的 `screen_to_canvas`）。函数本身是规格
    /// 冻结的双向映射，**不删**，先显式豁免 `dead_code`。
    #[allow(dead_code)]
    pub(crate) fn screen_to_canvas(&self, p: egui::Pos2) -> Point2<Px> {
        let scale = self.px_scale();
        Point2 {
            x: Px(round_px((p.x - self.page_rect.min.x) / scale.x)),
            y: Px(round_px((p.y - self.page_rect.min.y) / scale.y)),
        }
    }

    /// L3 矩形 → egui 矩形，**不做任何视觉加宽**（选区高亮用：面积必须精确）。
    ///
    /// 与 [`CanvasMap::rect_px`] 的区别只在"最小宽度"：选区矩形的宽来自簇盒几何，
    /// 不能被 2 逻辑像素的下限改写（否则高亮面积和 != 选中簇盒面积和，§3.3 判据）。
    pub(crate) fn exact_rect(&self, r: RectPx) -> egui::Rect {
        let min = self.canvas_to_screen(Point2 { x: r.x, y: r.y });
        let max = self.canvas_to_screen(Point2 {
            x: Px(r.x.0.saturating_add(r.w.0)),
            y: Px(r.y.0.saturating_add(r.h.0)),
        });
        egui::Rect::from_min_max(min, max)
    }

    /// L3 矩形 → egui 矩形；宽度不足 [`CARET_WIDTH_LP`] 时**以原中心居中补齐**（D-20）。
    ///
    /// 居中而不是向右长：插入点是一根"线"，加宽不能让它在行首/行末看起来偏了半格。
    pub(crate) fn rect_px(&self, r: RectPx) -> egui::Rect {
        let rect = self.exact_rect(r);
        let width = rect.width().max(CARET_WIDTH_LP);
        egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.center().y),
            egui::vec2(width, rect.height()),
        )
    }

    /// 每个画布像素占多少逻辑点（x/y 各一份：贴图非等比时也不混用）。
    ///
    /// 退化输入（画布尺寸为 0 / 贴图宽高为 0）按 1:1 处理而不是除零：叠层宁可不画，
    /// 也不能把 `inf` 传进 egui。
    fn px_scale(&self) -> egui::Vec2 {
        let w = self.page_rect.width();
        let h = self.page_rect.height();
        let sx = if self.canvas.0 == 0 || w <= 0.0 {
            1.0
        } else {
            w / self.canvas.0 as f32
        };
        let sy = if self.canvas.1 == 0 || h <= 0.0 {
            1.0
        } else {
            h / self.canvas.1 as f32
        };
        egui::vec2(sx, sy)
    }
}

/// 一帧光标叠层的输入（收成一个结构：`page`/`vm`/`elapsed_ms` 传错会直接画错页）。
///
/// 字段全部来自当帧：`res` 是排版结果、`vm` 由当帧 `RasterImage` 构造、
/// `canvas` 由 `page_rect` + 画布尺寸构造（三个坐标系各一份，不重算）。
pub(crate) struct CaretFrame<'a> {
    /// 当帧排版结果（簇盒与行带的事实源）
    pub(crate) res: &'a LayoutResult,
    /// 文档 ↔ 块 ↔ 字节映射
    pub(crate) map: &'a DocMap,
    /// 插入点（节点级坐标）
    pub(crate) caret: &'a Caret,
    /// 要画的页（壳层当前页；插入点不在这页就跳过）
    pub(crate) page: usize,
    /// 当帧 L2→L3 映射（必须来自当帧 `RasterImage`）
    pub(crate) vm: ViewMap,
    /// 画布 ↔ 屏幕映射
    pub(crate) canvas: CanvasMap,
    /// 从闪烁相位起点起算的毫秒数（0 = 常亮相位）
    pub(crate) elapsed_ms: u64,
}

/// 在画布纹理之上画光标（矢量叠层）。返回实际画出的 egui 矩形；没画 → `None`。
///
/// 不画的四种情况（都**不是**错误）：
/// 1. 闪烁暗相位（[`caret_blink_visible`]）；
/// 2. 插入点解析不出块/行（空文档、`DocMap` 与排版不同源）；
/// 3. 插入点不在 `page` 这一页（[`caret_rect`] 的页过滤）；
/// 4. 退化映射（`zoom_milli <= 0`）。
///
/// **不读时钟**（相位由 `frame.elapsed_ms` 传入），所以窗口与无头冒烟的行为一致。
pub(crate) fn draw_caret(painter: &egui::Painter, frame: &CaretFrame<'_>) -> Option<egui::Rect> {
    if !caret_blink_visible(frame.elapsed_ms) {
        return None;
    }
    let rect = frame.canvas.rect_px(caret_rect(
        frame.res,
        frame.map,
        frame.caret,
        frame.page,
        frame.vm,
    )?);
    painter.rect_filled(rect, 0.0, caret_color(painter));
    Some(rect)
}

/// 画选区高亮（§3.3/§4.2）：矢量矩形画在引擎纹理之上、纸张矩形之内。
///
/// 输入全部是当帧值：`res` 排版结果、`map` 块↔节点↔字节、`sel` 选区、`page` 当前页、
/// `vm` 由当帧 `RasterImage` 构造、`canvas` 屏幕映射。返回实际画出的矩形个数。
///
/// **不重光栅化**：本函数只调 `painter.rect_filled`，不碰 `ShellEngine`/纹理；叠层也
/// **不进 PDF**（导出路径不经过 `draw_edit_overlay`）。跨页选区只在当前页画——
/// `selection_rects` 返回的 `(page, rect)` 里 `page != 当前页` 的跳过（§3.3：页是派生量，
/// 翻页后自然画到那一页）。
pub(crate) fn draw_selection(
    painter: &egui::Painter,
    res: &LayoutResult,
    map: &DocMap,
    sel: &Selection,
    page: usize,
    vm: ViewMap,
    canvas: CanvasMap,
) -> usize {
    let rects = selection_rects(res, map, sel, vm);
    let mut drawn = 0usize;
    for (rect_page, rect) in rects {
        if rect_page != page {
            continue;
        }
        let screen = canvas.exact_rect(rect);
        if screen.width() <= 0.0 || screen.height() <= 0.0 {
            continue;
        }
        painter.rect_filled(screen, 0.0, selection_fill(painter));
        drawn += 1;
    }
    drawn
}

/// 距离下一次闪烁相位翻转还有多少毫秒（1..=530）。
///
/// 壳层用它 `request_repaint_after`：不主动排重绘的话，egui 空闲时不画帧，
/// 光标会停在当前相位"不闪"。纯函数便于单测。
pub(crate) fn next_blink_wait_ms(elapsed_ms: u64) -> u64 {
    let period = 2 * CARET_BLINK_PERIOD_MS;
    let phase = elapsed_ms % period;
    if phase < CARET_BLINK_PERIOD_MS {
        CARET_BLINK_PERIOD_MS - phase
    } else {
        period - phase
    }
}

/// 浮点逻辑点 → 最近整数画布像素（饱和转换，NaN → 0；不 panic）。
fn round_px(v: f32) -> i32 {
    // `as i32` 在 Rust 里是饱和转换（NaN → 0），所以超过 i32 的 f32 不会回绕。
    v.round().clamp(i32::MIN as f32, i32::MAX as f32) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_canvas_map_roundtrip() {
        // 与 app.rs 的真实比例同量级：A4 595×842pt 贴成 600×849 逻辑点、
        // 画布 840×1189 px（≈ 0.714 逻辑点/画布像素）。
        let page_rect =
            egui::Rect::from_min_size(egui::pos2(123.5, 41.0), egui::vec2(600.0, 849.0));
        let cm = CanvasMap {
            page_rect,
            canvas: (840, 1189),
        };

        // screen → canvas → screen：误差 < 1 逻辑点（T-E5 任务卡判据）。
        let screens = [
            page_rect.min,
            page_rect.max,
            page_rect.center(),
            page_rect.min + egui::vec2(0.5, 0.5),
            page_rect.min + egui::vec2(211.3, 733.9),
            page_rect.min + egui::vec2(599.9, 0.1),
        ];
        for screen in screens {
            let back = cm.canvas_to_screen(cm.screen_to_canvas(screen));
            assert!(
                (back.x - screen.x).abs() < 1.0 && (back.y - screen.y).abs() < 1.0,
                "screen→canvas→screen 误差必须 < 1 逻辑点：in={screen:?} out={back:?}"
            );
        }

        // canvas → screen → canvas：整数像素往返必须**精确**回到同一像素
        // （取整口径是"最近像素"，没有累积误差）。
        for canvas in [
            Point2 { x: Px(0), y: Px(0) },
            Point2 {
                x: Px(839),
                y: Px(1188),
            },
            Point2 {
                x: Px(420),
                y: Px(777),
            },
        ] {
            let back = cm.screen_to_canvas(cm.canvas_to_screen(canvas));
            assert_eq!(back, canvas, "canvas→screen→canvas 必须回到同一整像素");
        }

        // 贴图四角：画布 (0,0) 精确落在 page_rect.min；(w,h) 落在 page_rect.max。
        assert_eq!(
            cm.canvas_to_screen(Point2 { x: Px(0), y: Px(0) }),
            page_rect.min,
            "画布原点必须等于贴图左上角"
        );
        let max = cm.canvas_to_screen(Point2 {
            x: Px(840),
            y: Px(1189),
        });
        assert!(
            (max.x - page_rect.max.x).abs() < 0.01 && (max.y - page_rect.max.y).abs() < 0.01,
            "画布右下角必须贴住贴图右下角：got={max:?} want={:?}",
            page_rect.max
        );
    }

    #[test]
    fn test_rect_px_enforces_two_logical_pixels() {
        // canvas 与 page_rect 同尺寸 → 1 画布像素 = 1 逻辑点，便于精确断言。
        let cm = CanvasMap {
            page_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(840.0, 1189.0)),
            canvas: (840, 1189),
        };
        // 引擎给 1 px 宽：屏幕空间补到 D-20 的 2 逻辑像素，且**以原中心**加宽。
        let narrow = cm.rect_px(RectPx {
            x: Px(100),
            y: Px(200),
            w: Px(1),
            h: Px(30),
        });
        assert!(
            (narrow.width() - 2.0).abs() < 1e-6,
            "光标屏幕宽必须是 D-20 的 2 逻辑像素：{}",
            narrow.width()
        );
        assert!(
            (narrow.center().x - 100.5).abs() < 1e-6,
            "加宽必须居中（不挪插入点）：center={}",
            narrow.center().x
        );
        assert_eq!(narrow.min.y, 200.0);
        assert_eq!(narrow.max.y, 230.0);

        // 已经 ≥ 2 逻辑点宽（高缩放）时不动：宽度来自引擎几何，壳不额外加粗。
        let wide = cm.rect_px(RectPx {
            x: Px(100),
            y: Px(200),
            w: Px(4),
            h: Px(30),
        });
        assert!((wide.width() - 4.0).abs() < 1e-6);
        assert!((wide.center().x - 102.0).abs() < 1e-6);
    }

    #[test]
    fn test_next_blink_wait_ms_flips_at_period_boundaries() {
        // 相位翻转点：0/530/1060/1590…；等待值必须在 1..=530 ms 内。
        assert_eq!(next_blink_wait_ms(0), CARET_BLINK_PERIOD_MS);
        assert_eq!(next_blink_wait_ms(1), CARET_BLINK_PERIOD_MS - 1);
        assert_eq!(next_blink_wait_ms(529), 1);
        assert_eq!(next_blink_wait_ms(530), CARET_BLINK_PERIOD_MS);
        assert_eq!(next_blink_wait_ms(1_060), CARET_BLINK_PERIOD_MS);
        assert_eq!(next_blink_wait_ms(1_589), 1);
    }
}
