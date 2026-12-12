// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 光标矩形（插入点 → 页内像素矩形）与光标闪烁相位。
//!
//! 规格：`docs/dev/editing-layer-spec.md` §1.3（L1→L3 换算）、§1.5（壳侧 `CanvasMap`
//! 与本模块的分工）、§3.3（页是派生量）、§4.1（`caret_rect` 正向算，不反查
//! `hit_test`）、§4.2（矢量叠层、530 ms）、§8（默认值表）。
//!
//! # 方向：字节 → 点
//!
//! [`hit_test`](super::hit) 是"点 → 字节"，本模块是"字节 → 点"：两者共享同一套簇盒
//! 口径（§2.3-6），但方向相反。用 `hit_test` 反查光标需要"猜一个点再验"，在行末/段尾/
//! 零宽簇上不收敛（§4.1 开头的三条理由），所以光标位置**正向算**。
//!
//! # 页是派生量，不是状态
//!
//! [`Caret`] 只有节点 id + 节点内字节，没有页号（§3.3）：一次重排就可能让同一个插入点
//! 换页。本模块先扫 `LayoutResult` 算出插入点落在哪一页，再和调用方的当前页比对；
//! 不相等 → `None`（壳层只在当前页画光标）。
//!
//! # 纪律
//!
//! 全整数：行的比较在 L1（1/1000 pt）上做，L1→L3 只走
//! [`layout_to_px`](super::layout_to_px)（±0.5 px 取整）；本文件不出现浮点类型名
//! （ADR-0002 / 编辑层规格 §1.6 的整数判据），也没有 `unwrap/expect` 或断言宏（H1）。
#![deny(missing_docs)]

use crate::geom::Length;
use crate::layout::{Block, BlockId, LayoutResult, Line};

use super::doc_map::DocMap;
use super::hit::hit_test_mapped;
use super::word::word_span_at;
use super::{layout_to_px, Caret, Point2, Px, ViewMap};

/// 光标闪烁周期（毫秒）：规格 §8 的默认值（530 ms，主流编辑器默认）。
///
/// 它是**占位**（§8 明说"改它不需要 ADR"），不是视觉设计交付物：颜色/宽度才是
/// `docs/dev/editing-layer-spec.md` §6.6 的 N-3（待设计交付）。
pub const CARET_BLINK_PERIOD_MS: u64 = 530;

/// 光标插件的页内像素矩形（L3 画布坐标，原点 = 画布左上、y 向下）。
///
/// 与 [`Px`] 同一层；`w`/`h` 恒为正（≥1 px）：零宽矩形在叠层上不可见，§4.1 第 6 步
/// 要求钳到最小 1 px。壳层再按 D-20 把屏幕上的最小宽度补到 2 逻辑像素
/// （`crates/matia-desktop/src/edit_view.rs` 的 `CanvasMap::rect_px`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectPx {
    /// 左上角 x（画布像素）
    pub x: Px,
    /// 左上角 y（画布像素）
    pub y: Px,
    /// 宽（≥1 画布像素）
    pub w: Px,
    /// 高（≥1 画布像素）
    pub h: Px,
}

/// 插入点是否处于光标**亮**相位。
///
/// `elapsed_ms` 从"文档获得焦点/应用启动"起算；第 0 相位（`0..530`）是亮的，
/// 打开文档的第一眼就能看到光标。纯函数（不读时钟）：无头冒烟与单测可以用固定
/// 毫秒值断言，不受机器时钟影响。
///
/// 周期值见 [`CARET_BLINK_PERIOD_MS`]（规格 §8）。
pub fn caret_blink_visible(elapsed_ms: u64) -> bool {
    (elapsed_ms / CARET_BLINK_PERIOD_MS).is_multiple_of(2)
}

/// 插入点的**页内像素矩形**（L3 画布坐标）。
///
/// `page` 是调用方要画的页（壳层的当前页）：插入点算出来落在别的页 → `None`。
/// 页号由排版结果**现算**（扫 `res.pages` 找该块的片段），不存进 `Caret`（§3.3）。
///
/// `vm` 必须由当帧 `RasterImage` 构造（[`ViewMap::from_raster`]）：光标与光栅化共用
/// 同一套 L2→L3 映射，否则光标与字形会错开半像素（§1.5 的铁律 3）。
/// **注意**：任务书给的签名漏了 `vm`，而 `RectPx` 是 L3 像素、没有 `vm` 就无法做
/// §1.3 的换算（规格 §4.1 的原始签名同样带 `vm`），故这里补上并放在最后。
///
/// 定位规则（§4.1，逐步）：
///
/// 1. 节点级 caret → 块内字节：[`DocMap::block_byte`]；
/// 2. 找页与片段：片段字节区间 = 首行首簇 `cluster_start` .. 末行末簇 `cluster_end`，
///    按页序取**第一个覆盖** `byte` 的片段（区间闭）。于是跨页边界上的字节（= 前片段
///    末字 = 后片段首字）落在前一片段，和第 3-b 步的软换行同一口径：光标留在上一行右端；
/// 3. 找行：行字节区间同理，取第一个 `byte <= 行末簇.cluster_end` 的行——
///    行间边界（软换行）的字节因此落到**上一行**；`byte == 块尾` 自然落到末行；
/// 4. 求 x（L1）：`byte == 某簇.start` → 簇盒 left；`byte == 某簇.end` → 簇盒 right；
///    其余（簇间空隙，§3.7 保证不可达）→ 后一簇 left；行尾之后 → 末簇 right；
/// 5. 求 y 与高：行带 = `[line.baseline − block.ascent, line.baseline + block.descent]`
///    （`Block::ascent/descent` 由 T-E1 透传）；
/// 6. 宽 = `max(1, zoom_milli / 1000)` px（§4.1 第 6 步的整数除法）。
///
/// 坐标只走整数：`px = origin + (margin + x) × zoom / 1_000_000`（§1.3），
/// 本函数不写"页高减 y"，也不引浮点。`zoom_milli <= 0`（退化映射）→ `None`
/// （与 [`px_to_layout`](super::px_to_layout) 同口径的防御，不 panic，H1）。
pub fn caret_rect(
    res: &LayoutResult,
    map: &DocMap,
    caret: &Caret,
    page: usize,
    vm: ViewMap,
) -> Option<RectPx> {
    if vm.zoom_milli <= 0 {
        return None;
    }
    let (block_id, byte) = map.block_byte(caret)?;
    let located = locate(res, block_id, byte)?;
    if located.page != page {
        return None;
    }
    let x = caret_x(&located.clusters, byte)?;
    // 行带（L1）：基线 − ascent .. 基线 + descent。saturating_* 防病态度量溢出。
    let top_milli = located
        .line
        .baseline
        .milli()
        .saturating_sub(located.block.ascent.milli());
    let bottom_milli = located
        .line
        .baseline
        .milli()
        .saturating_add(located.block.descent.milli());
    let x_len = Length::from_milli(x);
    let top = layout_to_px(
        res,
        Point2 {
            x: x_len,
            y: Length::from_milli(top_milli),
        },
        vm,
    );
    let bottom = layout_to_px(
        res,
        Point2 {
            x: x_len,
            y: Length::from_milli(bottom_milli),
        },
        vm,
    );
    // §4.1 第 6 步：宽 = max(1px, zoom_milli/1000)；高同理钳到 ≥1（取整后可能相等）。
    let w = (vm.zoom_milli / 1000).max(1);
    let h = bottom.y.0.saturating_sub(top.y.0).max(1);
    Some(RectPx {
        x: top.x,
        y: top.y,
        w: Px(w),
        h: Px(h),
    })
}

/// 一次键盘移动的语义（编辑层规格 `docs/dev/editing-layer-spec.md` §3.7）。
///
/// 纯数据枚举：不含页号/行号（页/行是派生量，§3.3），也不含字符（移动目标由
/// [`move_caret`] 按 `DocMap` + 排版结果现算）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaretMove {
    /// 退一个字符（块文本的 UTF-8 字符边界，不是字形边界）
    Left,
    /// 进一个字符
    Right,
    /// 退到前一个"可选单元"（§3.6 的双击单元）的起点
    WordLeft,
    /// 进到当前"可选单元"的终点
    WordRight,
    /// 上一视觉行，横向尽量保持列（x 不变）
    LineUp,
    /// 下一视觉行，横向尽量保持列（x 不变）
    LineDown,
    /// 视觉行首（Home）
    LineStart,
    /// 视觉行尾（End）
    LineEnd,
    /// 文档首（Ctrl/Cmd+Home）
    DocStart,
    /// 文档尾（Ctrl/Cmd+End）
    DocEnd,
}

/// 按 [`CaretMove`] 移动插入点（规格 §3.7）；无法映射/无法移动时返回原 caret
/// （no-op，不 panic，也不发明"越界吸附"）。
///
/// # 各变体的口径
///
/// - [`CaretMove::Left`] / [`CaretMove::Right`]：按**块文本**的 UTF-8 字符边界走。
///   规格原句写的是"节点 `text` 的字节上走 `char_indices`"；对单节点块两者逐字节
///   相同，对聚合块只有块文本才能从一个子节点走到下一个子节点（节点文本在子节点
///   末尾就断了，按节点文本走会跳过同一块里的后一个子节点）。块文本里的聚合分隔符
///   不可落光标，`DocMap::caret_at` 会把它吸附到前一段末尾（§3.5）。
/// - [`CaretMove::WordLeft`] / [`CaretMove::WordRight`]：§3.6 的单元级。
///   `WordLeft` 退到"前一个字符所在单元"的起点；`WordRight` 进到"当前字节所在
///   单元"的终点（单元边界上的字节属于后一单元，所以一次跨过一个单元）。
/// - [`CaretMove::LineUp`] / [`CaretMove::LineDown`]：先 [`caret_rect`] 拿列 x，
///   再按 `baseline ± Block.pitch` 求目标 y，最后 `hit_test_mapped(res, page, (x, y))`
///   （规格 §3.7 的字面步骤）。**连按 ↓ 保列**：每步都从当前 caret 重新求 x。
///   本页没有上一/下一视觉行时跨页取上一页末行/下一页首行；首尾页则停在首/末行。
/// - [`CaretMove::LineStart`] / [`CaretMove::LineEnd`]：定位插入点所在**视觉行**
///   （经 [`locate`]），取该行首簇 `.start` / 末簇 `.end`；跨页片段行同样适用。
/// - [`CaretMove::DocStart`] / [`CaretMove::DocEnd`]：第一个块的块首 / 最后一个块的块尾。
///
/// `vm.zoom_milli <= 0`（退化映射）→ 原 caret（与 [`caret_rect`] 同口径的防御）。
pub fn move_caret(
    map: &DocMap,
    res: &LayoutResult,
    caret: &Caret,
    mv: CaretMove,
    vm: ViewMap,
) -> Caret {
    let target = match mv {
        CaretMove::Left => block_step(map, caret, false),
        CaretMove::Right => block_step(map, caret, true),
        CaretMove::WordLeft => word_step(map, caret, false),
        CaretMove::WordRight => word_step(map, caret, true),
        CaretMove::LineUp => line_step(map, res, caret, false, vm),
        CaretMove::LineDown => line_step(map, res, caret, true, vm),
        CaretMove::LineStart => line_edge(map, res, caret, false),
        CaretMove::LineEnd => line_edge(map, res, caret, true),
        CaretMove::DocStart => doc_edge(map, false),
        CaretMove::DocEnd => doc_edge(map, true),
    };
    target.unwrap_or_else(|| caret.clone())
}

/// 字符级移动（`Left`/`Right`）：在块文本上走 UTF-8 字符边界，跨块到前块块尾/后块块首。
fn block_step(map: &DocMap, caret: &Caret, forward: bool) -> Option<Caret> {
    let (block_id, byte) = map.block_byte(caret)?;
    let entry = map.block(block_id)?;
    let text_len = u32::try_from(entry.text.len()).ok()?;
    if forward {
        if byte < text_len {
            let next = next_char_boundary(&entry.text, byte as usize);
            map.caret_at(block_id, u32::try_from(next).ok()?)
        } else {
            let next = block_id.0.checked_add(1)?;
            map.caret_at(BlockId(next), 0)
        }
    } else if byte > 0 {
        let prev = prev_char_boundary(&entry.text, byte as usize);
        map.caret_at(block_id, u32::try_from(prev).ok()?)
    } else {
        let previous = BlockId(block_id.0.checked_sub(1)?);
        let len = u32::try_from(map.block(previous)?.text.len()).ok()?;
        map.caret_at(previous, len)
    }
}

/// 单元级移动（`WordLeft`/`WordRight`）：§3.6 的 `word_span_at` 单元边界。
fn word_step(map: &DocMap, caret: &Caret, forward: bool) -> Option<Caret> {
    let (block_id, byte) = map.block_byte(caret)?;
    let entry = map.block(block_id)?;
    let text_len = u32::try_from(entry.text.len()).ok()?;
    if forward {
        if byte >= text_len {
            let next = block_id.0.checked_add(1)?;
            return map.caret_at(BlockId(next), 0);
        }
        let span = word_span_at(&entry.text, byte as usize)?;
        map.caret_at(block_id, u32::try_from(span.end).ok()?)
    } else if byte == 0 {
        let previous = BlockId(block_id.0.checked_sub(1)?);
        let len = u32::try_from(map.block(previous)?.text.len()).ok()?;
        map.caret_at(previous, len)
    } else {
        let previous = prev_char_boundary(&entry.text, byte as usize);
        let span = word_span_at(&entry.text, previous)?;
        map.caret_at(block_id, u32::try_from(span.start).ok()?)
    }
}

/// 行首/行尾（`LineStart`/`LineEnd`）：定位视觉行后取首簇起点 / 末簇终点。
fn line_edge(map: &DocMap, res: &LayoutResult, caret: &Caret, at_end: bool) -> Option<Caret> {
    let (block_id, byte) = map.block_byte(caret)?;
    let located = locate(res, block_id, byte)?;
    let cluster = if at_end {
        located.clusters.last()?
    } else {
        located.clusters.first()?
    };
    let target = if at_end { cluster.end } else { cluster.start };
    map.caret_at(block_id, target)
}

/// 文档首/尾（`DocStart`/`DocEnd`）：首块块首 / 末块块尾。
fn doc_edge(map: &DocMap, at_end: bool) -> Option<Caret> {
    let last = map.len().checked_sub(1)?;
    let last = u32::try_from(last).ok()?;
    if at_end {
        let len = u32::try_from(map.block(BlockId(last))?.text.len()).ok()?;
        map.caret_at(BlockId(last), len)
    } else {
        map.caret_at(BlockId(0), 0)
    }
}

/// 视觉行上/下移动（`LineUp`/`LineDown`）：保列 + `baseline ± pitch` + `hit_test`。
///
/// 步骤与规格 §3.7 一致：`caret_rect` 给列 x（L3），`baseline ± Block.pitch` 给目标
/// y（L1，经 [`layout_to_px`] 变 L3），`hit_test_mapped` 在目标页做纵向最近行命中。
///
/// 跨页判据是"本页还有没有更靠下/靠上的视觉行"（扫页内 `blocks[].lines[].baseline`），
/// 而不是"目标 y 是否越过版心"：块的末行常常离版心底还有一段距离，只看版心会把
/// 末行的 ↓ 误判成"同一行内做横向吸附"。
fn line_step(
    map: &DocMap,
    res: &LayoutResult,
    caret: &Caret,
    down: bool,
    vm: ViewMap,
) -> Option<Caret> {
    if vm.zoom_milli <= 0 {
        return None;
    }
    let (block_id, byte) = map.block_byte(caret)?;
    let located = locate(res, block_id, byte)?;
    let page = located.page;
    let rect = caret_rect(res, map, caret, page, vm)?;
    let baseline = located.line.baseline.milli();
    let pitch = located.block.pitch.milli();
    let content_h = res.setup.content_height().milli();
    let target_y = if down {
        baseline.saturating_add(pitch)
    } else {
        baseline.saturating_sub(pitch)
    };
    let (target_page, y_milli) = if down {
        if has_line_after(res, page, baseline) {
            (page, target_y.clamp(0, content_h))
        } else if page + 1 < res.pages.len() {
            (page + 1, 0)
        } else {
            (page, target_y.clamp(0, content_h))
        }
    } else if has_line_before(res, page, baseline) {
        (page, target_y.clamp(0, content_h))
    } else if page > 0 {
        (page - 1, content_h)
    } else {
        (page, target_y.clamp(0, content_h))
    };
    let p = Point2 {
        x: rect.x,
        y: layout_to_px(
            res,
            Point2 {
                x: Length::ZERO,
                y: Length::from_milli(y_milli),
            },
            vm,
        )
        .y,
    };
    let hit = hit_test_mapped(res, target_page, p, vm)?;
    map.caret_at(hit.block, hit.byte_offset)
}

/// `page` 上是否存在 baseline 严格大于 `baseline` 的视觉行（= 还有更靠下的行）。
fn has_line_after(res: &LayoutResult, page: usize, baseline: i32) -> bool {
    let Some(page) = res.pages.get(page) else {
        return false;
    };
    page.blocks.iter().any(|block| {
        block
            .lines
            .iter()
            .any(|line| line.baseline.milli() > baseline)
    })
}

/// `page` 上是否存在 baseline 严格小于 `baseline` 的视觉行（= 还有更靠上的行）。
fn has_line_before(res: &LayoutResult, page: usize, baseline: i32) -> bool {
    let Some(page) = res.pages.get(page) else {
        return false;
    };
    page.blocks.iter().any(|block| {
        block
            .lines
            .iter()
            .any(|line| line.baseline.milli() < baseline)
    })
}

/// `text` 里 `byte` 的前一个字符边界（`byte == 0` 时返回 0）。
fn prev_char_boundary(text: &str, byte: usize) -> usize {
    let mut offset = byte.min(text.len());
    if offset == 0 {
        return 0;
    }
    offset -= 1;
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// `text` 里 `byte` 的后一个字符边界（`byte >= len` 时返回 `len`）。
fn next_char_boundary(text: &str, byte: usize) -> usize {
    let mut offset = byte.min(text.len());
    if offset >= text.len() {
        return text.len();
    }
    offset += 1;
    while offset < text.len() && !text.is_char_boundary(offset) {
        offset += 1;
    }
    offset
}

/// 定位结果：插入点落在哪一页的哪个块的哪一行，以及该行合并后的簇盒。
struct Located<'a> {
    /// 页下标（0 基）
    page: usize,
    /// 片段所在的块（`ascent/descent` 取这一份）
    block: &'a Block,
    /// 命中的视觉行
    line: &'a Line,
    /// 该行合并后的簇盒（与 `hit.rs` 的簇盒同口径，见 [`clusters_of`]）
    clusters: Vec<ClusterBox>,
}

/// 扫排版结果，定位插入点（块内字节）的页/块/行。
///
/// 页序即阅读顺序；同一块的多片段按 `res.pages` 的页序出现（`materialize` 保证）。
/// 找不到该块（`DocMap` 与 `LayoutResult` 不同源）→ `None`，不猜。
fn locate(res: &LayoutResult, block_id: BlockId, byte: u32) -> Option<Located<'_>> {
    let mut chosen: Option<(usize, &Block)> = None;
    let mut last: Option<(usize, &Block)> = None;
    'pages: for (page_index, page) in res.pages.iter().enumerate() {
        for block in &page.blocks {
            if block.id != block_id {
                continue;
            }
            let Some((_, fragment_end)) = fragment_span(block) else {
                continue;
            };
            last = Some((page_index, block));
            if byte <= fragment_end {
                chosen = Some((page_index, block));
                break 'pages;
            }
        }
    }
    // `byte` 在末片段之后（块尾的字节没有任何字形，防御路径）→ 落到末片段。
    let (page, block) = chosen.or(last)?;

    let mut line_choice: Option<&Line> = None;
    let mut last_line: Option<&Line> = None;
    for line in &block.lines {
        let Some((_, line_end)) = line_span(line) else {
            continue;
        };
        last_line = Some(line);
        if byte <= line_end {
            line_choice = Some(line);
            break;
        }
    }
    let line = line_choice.or(last_line)?;
    let clusters = clusters_of(line);
    Some(Located {
        page,
        block,
        line,
        clusters,
    })
}

/// 片段在块文本里的字节闭区间 `[最小 cluster_start, 最大 cluster_end]`。
///
/// 用所有字形的 min/max 而不是"首行首字形 / 末行末字形"：RTL 行内字形顺序与字节
/// 顺序相反，min/max 才与方向无关。没有字形（不该出现的空片段）→ `None`。
fn fragment_span(block: &Block) -> Option<(u32, u32)> {
    let mut start: Option<u32> = None;
    let mut end: u32 = 0;
    for line in &block.lines {
        for glyph in &line.glyphs {
            start = Some(match start {
                Some(s) => s.min(glyph.cluster_start),
                None => glyph.cluster_start,
            });
            end = end.max(glyph.cluster_end);
        }
    }
    let start = start?;
    if end <= start {
        None
    } else {
        Some((start, end))
    }
}

/// 一行在块文本里的字节闭区间（口径同 [`fragment_span`]）。
fn line_span(line: &Line) -> Option<(u32, u32)> {
    let mut start: Option<u32> = None;
    let mut end: u32 = 0;
    for glyph in &line.glyphs {
        start = Some(match start {
            Some(s) => s.min(glyph.cluster_start),
            None => glyph.cluster_start,
        });
        end = end.max(glyph.cluster_end);
    }
    let start = start?;
    if end <= start {
        None
    } else {
        Some((start, end))
    }
}

/// 行内一个**簇**的横向盒（L1，1/1000 pt）。
#[derive(Debug, Clone, Copy)]
struct ClusterBox {
    /// 簇在块文本中的字节起点（含）
    start: u32,
    /// 簇的字节终点（不含）
    end: u32,
    /// 盒左边界（L1）
    left: i32,
    /// 盒右边界（L1）
    right: i32,
}

/// 把行内字形合并成簇盒（口径与 `edit/hit.rs` 的 §2.3-6 相同）。
///
/// 为什么这里再写一遍、不调 `hit.rs` 的私有函数：`caret.rs` 与 `hit.rs` 是两个
/// owner 的文件（`module-ownership.md`），T-E5 的文件所有权只到 `caret.rs`；规则本身
/// 很短（同 `(start,end)` 合并 + 零宽继承），重复的代价远小于跨文件改签。
/// 若 T-E9 把 `edit/` 纳入 R1/R6 扫描时想抽公共函数，两边一起搬即可。
fn clusters_of(line: &Line) -> Vec<ClusterBox> {
    let mut clusters: Vec<ClusterBox> = Vec::with_capacity(line.glyphs.len());
    for glyph in &line.glyphs {
        let left = glyph.x.milli();
        let right = left.saturating_add(glyph.advance.milli());
        if let Some(prev) = clusters.last_mut() {
            if prev.start == glyph.cluster_start && prev.end == glyph.cluster_end {
                prev.left = prev.left.min(left);
                prev.right = prev.right.max(right);
                continue;
            }
        }
        clusters.push(ClusterBox {
            start: glyph.cluster_start,
            end: glyph.cluster_end,
            left,
            right,
        });
    }
    inherit_zero_width(&mut clusters);
    clusters
}

/// 零宽簇的盒继承（`hit.rs::inherit_zero_width` 的同一规则）：
/// 宽度 ≤ 0 的簇（零宽附标）继承前一个簇的盒；行首零宽则继承后一个；整行只有一个
/// 零宽簇时保留原盒（这是防御路径，正常字体不会出现）。
fn inherit_zero_width(clusters: &mut [ClusterBox]) {
    for index in 0..clusters.len() {
        if clusters[index].right > clusters[index].left {
            continue;
        }
        let (left, right) = if index > 0 {
            (clusters[index - 1].left, clusters[index - 1].right)
        } else if clusters.len() > 1 {
            (clusters[1].left, clusters[1].right)
        } else {
            (clusters[index].left, clusters[index].right)
        };
        clusters[index].left = left;
        clusters[index].right = right;
    }
}

/// 行内求插入点的 x（L1，1/1000 pt），规则见 [`caret_rect`] 第 4 步。
///
/// 顺序是**规格的字面顺序**：先找 `start`（簇左边界），再找 `end`（簇右边界），
/// 最后才是簇间空隙（不可达，取后一簇 left）。三遍扫描而不是一遍，是为了让
/// "边界字节同时是前簇 end 与后簇 start"时规则 a 优先——与本文件之外无耦合。
fn caret_x(clusters: &[ClusterBox], byte: u32) -> Option<i32> {
    if clusters.is_empty() {
        return None;
    }
    if let Some(cluster) = clusters.iter().find(|cluster| cluster.start == byte) {
        return Some(cluster.left);
    }
    if let Some(cluster) = clusters.iter().find(|cluster| cluster.end == byte) {
        return Some(cluster.right);
    }
    if let Some(cluster) = clusters.iter().find(|cluster| cluster.start > byte) {
        return Some(cluster.left);
    }
    clusters.last().map(|cluster| cluster.right)
}
