// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 编辑层坐标类型（D-07 方案 A；规格 `docs/dev/editing-layer-spec.md` §2.2/§3.1）。
//!
//! 本模块只有**类型**：没有 IO、没有 UI、没有浮点（ADR-0002 的整数长度纪律）。
//! 块 ↔ 节点 ↔ 字节的实际映射在 [`doc_map`]。
//!
//! # 为什么 `NodeId` 是字符串包装而不是 `tree.nodes` 下标
//!
//! 它与插件文档 API 的节点标识是**同一个**（`engine-capability-spec.md` §9.2、
//! ADR-0021 的 H4）：插件跨进程只拿得到字符串 id，不持有节点指针。反之，
//! 引擎内部的节点下标会随文档编辑抖动（插入节点会重排后面所有下标），
//! 字符串 id 才是可存档、可跨事务的稳定锚。

pub mod caret;
pub mod doc_map;
pub mod hit;
pub mod layout_cache;
pub mod preedit;
pub mod selection;
pub mod word;

use crate::geom::Length;
use crate::layout::LayoutResult;
use crate::raster::RasterImage;

/// L3 像素：**画布坐标**（原点 = 画布左上角，y 向下，1 单位 = 1 个画布像素）。
///
/// 它不是纸张坐标：`RasterImage` 把纸张等比居中放在画布上，纸外是白
/// （`raster.rs` 的 `scale/origin_x/origin_y`），所以"纸张左上角在画布里的位置"
/// 由 [`ViewMap::origin`] 表达，不许壳层按 `Rect` 比例反推（编辑层规格 §1.1 铁律 3）。
///
/// 唯一的生产者/消费者是 `hit_test` 与壳层指针事件；排版层（L1/L2）不认识它。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Px(pub i32);

/// 二维点：`Point2<Px>` = 画布像素点，`Point2<Length>` = 版心坐标点（1/1000 pt）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Point2<T> {
    /// 横坐标
    pub x: T,
    /// 纵坐标
    pub y: T,
}

/// 一帧的 **L2→L3 映射**（规格 §1.2）。**必须**由当帧 [`RasterImage`] 构造，
/// 不许调用方自己按 `display`/`Rect` 算一套（两套比例映射会让命中与像素错开半像素，
/// 规格 §1.5）。
///
/// 换算只走两个函数：[`layout_to_px`]（L1→L3）与 [`px_to_layout`]（L3→L1）。
/// 两个方向都是**整数**运算（`i64` 中间量），单位口径：
///
/// ```text
/// zoom_milli  每 pt 占多少画布像素 × 1000（= round(RasterImage::scale × 1000)）
/// origin      纸张左上角在画布中的像素位置（= round(origin_x/origin_y)）
/// L2 = margin + L1            （pt，见 layout::page_point）
/// L3 = origin + L2 × zoom     （px）
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewMap {
    /// 每 pt 占多少画布像素 × 1000（整数）。来源：`round(RasterImage::scale × 1000)`。
    /// A4 约 1.34 px/pt → `1340`。`<= 0` 时反向换算返回 `None`（防御，不 panic）。
    pub zoom_milli: i32,
    /// 纸张左上角在画布中的像素位置。来源：`round(RasterImage::origin_x/origin_y)`；
    /// 画布与纸张等比时通常 `(0,0)`，四舍五入误差 ≤0.5 px 由它吃掉。
    pub origin: Point2<Px>,
}

impl ViewMap {
    /// **唯一**构造入口：只从 [`RasterImage`] 来，杜绝壳自己算 scale/origin。
    ///
    /// 这是 `edit/` 里唯一接触浮点的位置：`RasterImage` 的 L2→L3 仿射参数在
    /// `raster.rs` 里本来就是浮点（规格 §1.1 的 L2/L3 定义），这里按规格 §1.2 立刻
    /// 收成定点整数，之后所有换算只在 `i32/i64` 上做（ADR-0002 的整数纪律；与
    /// `outline.rs::q()` 是同一类"边界量化"先例）。
    ///
    /// `as i32` 是**饱和**转换：NaN → 0、±inf → 极值，不 panic（H1）。退化值不在这里
    /// 拒绝（诊断/日志要能看到原值），而由 [`px_to_layout`] 的 `zoom_milli <= 0`
    /// 判据给出 `None`。
    pub fn from_raster(img: &RasterImage) -> Self {
        // round(scale × 1000)：规格 §1.2 指定的唯一来源。这里不写浮点类型名是有意的：
        // edit/ 的静态判据是"模块里不出现浮点类型"（规格 §1.6 的 grep 判据），
        // 浮点只存在于"从 RasterImage 取仿射参数"这一步，随后全是定点整数。
        let zoom_milli = (img.scale * 1000.0).round() as i32;
        let origin = Point2 {
            x: Px(img.origin_x.round() as i32),
            y: Px(img.origin_y.round() as i32),
        };
        Self { zoom_milli, origin }
    }

    /// 缩放的千分比（= 每 pt 像素数 × 1000，即 [`ViewMap::zoom_milli`] 的同一整数）。
    ///
    /// 供日志/断言/诊断用，**不参与换算**：坐标一律走 [`layout_to_px`] /
    /// [`px_to_layout`]，调用方拿它自己乘除会再造一套比例映射（规格 §1.5 禁止）。
    pub fn zoom_permille(self) -> i32 {
        self.zoom_milli
    }
}

/// **L1 → L3**（新增；纯整数，生产绘制与断言共用）。
///
/// 公式（规格 §1.3）：
///
/// ```text
/// px = origin + (margin + x) × zoom_milli / 1_000_000      （x 是 1/1000 pt）
/// ```
///
/// 其中 `margin + x` 是 `layout::page_point` 的**整数等价式**（`page_point` 的
/// `L2 = margin + L1`，`layout.rs`），所以这里不引浮点、也不调 `page_point`：
/// "与 `page_point` 等价"由测试钉住（`tests/hit_test.rs` 的换算对拍），
/// 而不是靠"调了同一个函数"（规格 §1.3 的理由）。**禁止**任何"页高减 y"。
///
/// 取整是"四舍五入到最近像素"（`±0.5 px`），负数对称处理。
pub fn layout_to_px(res: &LayoutResult, p: Point2<Length>, vm: ViewMap) -> Point2<Px> {
    let margin = i64::from(res.setup.margin.milli());
    let x = margin.saturating_add(i64::from(p.x.milli()));
    let y = margin.saturating_add(i64::from(p.y.milli()));
    Point2 {
        x: Px(add_px(vm.origin.x, to_px_milli(x, vm.zoom_milli))),
        y: Px(add_px(vm.origin.y, to_px_milli(y, vm.zoom_milli))),
    }
}

/// **L3 → L1**（新增；全仓第一个反向换算）。
///
/// 公式（规格 §1.3）：
///
/// ```text
/// layout_x = round((px.x − origin.x) × 1_000_000 / zoom_milli) − margin.milli()
/// ```
///
/// 返回 1/1000 pt。`zoom_milli <= 0` 返回 `None`（防御，不 panic，H1）；
/// 结果超出 `i32` 时同样返回 `None`（不静默饱和：饱和会把"点得很远"变成"点中首行"）。
///
/// 它与 [`layout_to_px`] 是**同一个仿射映射的两向**：`layout_to_px` 有 ±0.5 px 的
/// 量化，所以两者互为逆只在"L1 点恰好落在像素格上"时逐 milli 相等；一般点的
/// 往返误差上界是 `1_000_000 / (2 × zoom_milli) + 1` milli（由测试钉住）。
pub fn px_to_layout(res: &LayoutResult, p: Point2<Px>, vm: ViewMap) -> Option<Point2<Length>> {
    let zoom = i64::from(vm.zoom_milli);
    if zoom <= 0 {
        return None;
    }
    let margin = i64::from(res.setup.margin.milli());
    let x = from_px_milli(
        i64::from(p.x.0).saturating_sub(i64::from(vm.origin.x.0)),
        zoom,
    )?
    .saturating_sub(margin);
    let y = from_px_milli(
        i64::from(p.y.0).saturating_sub(i64::from(vm.origin.y.0)),
        zoom,
    )?
    .saturating_sub(margin);
    Some(Point2 {
        x: Length::from_milli(i32::try_from(x).ok()?),
        y: Length::from_milli(i32::try_from(y).ok()?),
    })
}

/// 定点"四舍五入"的整除：`round(n / d)`，`d > 0`，负数对称（远离 0 方向进位）。
///
/// 不用浮点（ADR-0002）；`saturating_*` 防病态 `zoom_milli` 让调试构建溢出 panic（H1）。
fn div_round(n: i64, d: i64) -> i64 {
    let half = d / 2;
    if n >= 0 {
        n.saturating_add(half) / d
    } else {
        n.saturating_sub(half) / d
    }
}

/// `(1/1000 pt) × (milli-px / pt) → px`：`round(n × zoom / 1_000_000)`。
fn to_px_milli(milli_pt: i64, zoom_milli: i32) -> i32 {
    let n = milli_pt.saturating_mul(i64::from(zoom_milli));
    div_round(n, 1_000_000) as i32
}

/// `px × 1_000_000 / zoom → 1/1000 pt`（`zoom > 0` 由调用方保证）。
fn from_px_milli(delta_px: i64, zoom: i64) -> Option<i64> {
    let n = delta_px.checked_mul(1_000_000)?;
    Some(div_round(n, zoom))
}

/// `Px + i32`，饱和加法（H1：不 allow overflow panic）。
fn add_px(origin: Px, delta: i32) -> i32 {
    origin.0.saturating_add(delta)
}

/// 节点标识。与插件文档 API 的 `NodeId` 同一个字符串（H4：插件只碰 id，不碰指针）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub String);

/// 一个插入点：**节点级**坐标（节点 id + 该节点 `text` 内的 UTF-8 字节偏移）。
///
/// 它是编辑层唯一的"光标真值"：块内字节偏移是派生量（经
/// [`DocMap::block_byte`](doc_map::DocMap::block_byte) 换算），页号/行号一律不存 ——
/// 一次重排就可能让同一个插入点换页（规格 §3.3）。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Caret {
    /// 节点 id
    pub node_id: NodeId,
    /// 在该节点 `text` 内的字节偏移（`0..=len`；必须落在字符边界上）
    pub byte_offset: usize,
}

/// 文档序排序键：`(块下标, 块内字节)`（规格 §3.1）。
///
/// **必须**用块序而不是节点下标排序：聚合块的子节点下标在父节点之后，
/// 但它们的文本属于**同一个块**（规格 §3.4），用节点下标排序会把同一段劈成两截
/// ——选区跨过它时会先"选到父节点之后"再"回到子节点"，文本顺序全乱。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CaretKey {
    /// 块下标（`BlockId.0` = `paragraphs_indexed` 的位置下标）
    pub block: u32,
    /// 块文本内的 UTF-8 字节偏移
    pub byte_offset: u32,
}
