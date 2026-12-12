// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! Knuth-Plass 断行（整数版）
//!
//! 约束（ADR-0002）：本模块**不得出现 f32/f64**，比例一律用千分比整数。
//!
//! 与 TeX 的差异（落在 ADR-0012 的范围内）：
//! - 不做连字（无词典），`flagged` 断点暂不产生
//! - 不做 fitness class 与两遍扫描（简化版，复杂度 O(n·active)）
#![deny(missing_docs)]

use crate::geom::Length;

/// 断行项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// 不可断的盒子
    Box {
        /// 宽度
        width: Length,
    },
    /// 可伸可缩的胶（胶后通常是合法断点）
    Glue {
        /// 自然宽度
        width: Length,
        /// 可伸展量
        stretch: Length,
        /// 可收缩量
        shrink: Length,
    },
    /// 惩罚点：`cost >= INF_PENALTY` 表示禁止在此断
    Penalty {
        /// 附加宽度（一般为 0）
        width: Length,
        /// 惩罚值（负数表示"鼓励在此断"）
        cost: i32,
        /// 是否为带连字符的断点
        flagged: bool,
    },
}

/// 禁止断行的惩罚值。
pub const INF_PENALTY: i32 = 10_000;

/// underfull 的 badness（TeX 用 10000 表示"太松但可接受"）。
const UNDERFULL_BADNESS: i64 = 10_000;

/// 行的基础惩罚（TeX 的 `\linepenalty`）。
const LINE_PENALTY: i64 = 10;

/// 一次断行的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Break {
    /// 断点所在的项下标（该行在 `item` 之前结束）
    pub item: usize,
    /// 该行伸缩比（千分比，正=拉伸，负=压缩）
    pub ratio_permille: i32,
    /// 该行 badness（0 最好）
    pub badness: i64,
}

#[derive(Debug, Clone, Copy)]
struct Node {
    item: usize,
    prev: Option<usize>,
    demerits: i64,
    flagged: bool,
}

/// 三种行状态（对应 TeX 的 fit / loose-overfull / underfull 判定）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    /// 可以排（ratio 可能为负）
    Ok(i64),
    /// 内容超宽：压缩超过可缩量，或根本没有可缩量
    Overfull,
    /// 内容偏窄但没有可伸量（一般出现在文末最后一行）
    NoStretch,
}

fn classify(natural: i64, stretch: i64, shrink: i64, width: i64) -> Fit {
    let deficit = width - natural;
    if deficit >= 0 {
        if stretch <= 0 {
            if deficit == 0 {
                Fit::Ok(0)
            } else {
                Fit::NoStretch
            }
        } else {
            Fit::Ok(deficit.saturating_mul(1000) / stretch)
        }
    } else if shrink <= 0 {
        Fit::Overfull
    } else {
        let r = deficit.saturating_mul(1000) / shrink;
        if r < -1000 {
            Fit::Overfull
        } else {
            Fit::Ok(r)
        }
    }
}

/// badness：`|r| = 1000`（正好伸缩 100%）对应 TeX 的 badness 100。
fn badness(ratio_permille: i64) -> i64 {
    let r = ratio_permille.unsigned_abs().min(20_000) as i64;
    r.saturating_mul(r).saturating_mul(r) / 10_000_000
}

/// 前缀和（宽度/伸展/收缩）。
struct Prefixes {
    w: Vec<i64>,
    s: Vec<i64>,
    h: Vec<i64>,
}

impl Prefixes {
    fn build(items: &[Item]) -> Self {
        let n = items.len();
        let mut w = vec![0i64; n + 1];
        let mut s = vec![0i64; n + 1];
        let mut h = vec![0i64; n + 1];
        for (i, it) in items.iter().enumerate() {
            let (iw, is, ih) = match *it {
                Item::Box { width } => (width.0 as i64, 0, 0),
                Item::Glue {
                    width,
                    stretch,
                    shrink,
                } => (width.0 as i64, stretch.0 as i64, shrink.0 as i64),
                Item::Penalty { width, .. } => (width.0 as i64, 0, 0),
            };
            w[i + 1] = w[i] + iw;
            s[i + 1] = s[i] + is;
            h[i + 1] = h[i] + ih;
        }
        Self { w, s, h }
    }
    fn natural(&self, from: usize, to: usize) -> i64 {
        self.w[to] - self.w[from]
    }
    fn stretch(&self, from: usize, to: usize) -> i64 {
        self.s[to] - self.s[from]
    }
    fn shrink(&self, from: usize, to: usize) -> i64 {
        self.h[to] - self.h[from]
    }
}

/// 断点之后那一行的起始项：若断在胶上，胶被丢弃（TeX 行为）。
pub(crate) fn line_start(items: &[Item], break_item: usize) -> usize {
    match items.get(break_item) {
        Some(Item::Glue { .. }) => break_item + 1,
        _ => break_item,
    }
}

fn legal_break(items: &[Item], i: usize) -> bool {
    match items.get(i) {
        Some(Item::Penalty { cost, .. }) => *cost < INF_PENALTY,
        Some(Item::Glue { .. }) => matches!(items.get(i + 1), Some(Item::Box { .. })),
        _ => false,
    }
}

fn penalty_of(items: &[Item], i: usize) -> i64 {
    match items[i] {
        Item::Penalty { cost, .. } => cost as i64,
        _ => 0,
    }
}

fn flagged_of(items: &[Item], i: usize) -> bool {
    matches!(items[i], Item::Penalty { flagged: true, .. })
}

/// 行宽误差容差（千分比）：非末行必须把行填到版心的 0.5% 以内。
///
/// 这是 ADR-0012 的排版不变量之一，也是 `Length::within_ratio` 的唯一现实调用点：
/// 断行解只有在**每一条非末行都收敛**时才算可用。
pub const LINE_WIDTH_TOL_PER_MILLE: i32 = 5;

/// 带渐进宽容度 **且带收敛判据** 的断行：3000 → 6000 → 20000 → 不限。
///
/// 旧实现只判"能否排完"（`break_items` 非空即接受），于是"排得松得离谱"的解也算成功；
/// 现在多一条：若存在**有可伸量却没填到版心 0.5%**的非末行，视为未收敛，换更宽的宽容度重排。
/// 超长词被硬切开的那一行没有可伸量（物理上填不满），不算未收敛。
///
/// 返回第一个收敛解；都不收敛时返回第一个可行解（排版不该因为"不够漂亮"而丢内容）。
pub fn break_items_converged(items: &[Item], width: Length, tolerance: i32) -> Vec<Break> {
    let mut first: Option<Vec<Break>> = None;
    for tol in [
        tolerance,
        tolerance.max(6_000),
        tolerance.max(20_000),
        i32::MAX / 2,
    ] {
        let cand = break_items(items, width, tol);
        if cand.is_empty() {
            continue;
        }
        if lines_converged(items, &cand, width) {
            return cand;
        }
        if first.is_none() {
            first = Some(cand);
        }
    }
    first.unwrap_or_default()
}

/// 收敛判据：每个非末行要么没有可伸量，要么实现宽度落在 `width` 的 0.5% 内。
fn lines_converged(items: &[Item], breaks: &[Break], width: Length) -> bool {
    (0..breaks.len()).all(|i| {
        let m = line_metrics(items, breaks, i);
        i + 1 == breaks.len()
            || m.stretch == Length::ZERO
            || m.realized.within_ratio(width, LINE_WIDTH_TOL_PER_MILLE)
    })
}

/// 一行在给定断点序列下的度量。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineMetrics {
    /// 自然宽度（胶取自然宽）
    pub natural: Length,
    /// 本行胶的总可伸量（0 = 不可两端对齐，例如超长词被硬切开）
    pub stretch: Length,
    /// 按断点记录的伸缩比实现后的宽度；末行不伸缩，等于 `natural`
    pub realized: Length,
}

/// 计算第 `i` 个断点所结束的那一行的度量。
///
/// `i + 1 == breaks.len()` 视为段末最后一行：TeX 的 `\parfillskip` 给末行无限可伸量，
/// 所以末行**不做两端对齐**，实现宽 = 自然宽。
pub fn line_metrics(items: &[Item], breaks: &[Break], i: usize) -> LineMetrics {
    let Some(b) = breaks.get(i) else {
        return LineMetrics {
            natural: Length::ZERO,
            stretch: Length::ZERO,
            realized: Length::ZERO,
        };
    };
    let from = match i {
        0 => line_start(items, 0),
        _ => line_start(items, breaks[i - 1].item),
    };
    let (natural, stretch, shrink) = measure(items, from, b.item);
    let realized = if i + 1 == breaks.len() {
        natural
    } else {
        adjust(natural, stretch, shrink, b.ratio_permille)
    };
    LineMetrics {
        natural,
        stretch,
        realized,
    }
}

/// 把一个宽度按伸缩比调整（定点：正比用可伸量，负比用可缩量）。
///
/// 行级的"实现宽度"与胶级的"实现宽度"用同一口径，保证字形位置之和 == 行宽。
pub fn adjust(natural: Length, stretch: Length, shrink: Length, ratio_permille: i32) -> Length {
    let basis = if ratio_permille >= 0 {
        stretch.0 as i64
    } else {
        shrink.0 as i64
    };
    let delta = basis.saturating_mul(ratio_permille as i64) / 1000;
    let total = natural.0 as i64 + delta;
    Length(total.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
}

/// 一段项区间的 `(自然宽, 可伸量, 可缩量)`。
fn measure(items: &[Item], from: usize, to: usize) -> (Length, Length, Length) {
    let (mut w, mut s, mut h) = (0i64, 0i64, 0i64);
    for it in items.get(from..to).unwrap_or(&[]) {
        match *it {
            Item::Box { width } => w += width.0 as i64,
            Item::Glue {
                width,
                stretch,
                shrink,
            } => {
                w += width.0 as i64;
                s += stretch.0 as i64;
                h += shrink.0 as i64;
            }
            Item::Penalty { width, .. } => w += width.0 as i64,
        }
    }
    let c = |v: i64| Length(v.clamp(i32::MIN as i64, i32::MAX as i64) as i32);
    (c(w), c(s), c(h))
}

/// Knuth-Plass 主循环：返回最优断点序列；走不到文末则返回空（交由上层应急处理）。
pub fn break_items(items: &[Item], line_width: Length, tolerance_permille: i32) -> Vec<Break> {
    let n = items.len();
    if n == 0 {
        return Vec::new();
    }
    let width = (line_width.0 as i64).max(1);
    let tol = tolerance_permille as i64;
    let px = Prefixes::build(items);

    // nodes[0] 是虚拟起点（item 0），active 存节点下标
    let mut nodes: Vec<Node> = vec![Node {
        item: 0,
        prev: None,
        demerits: 0,
        flagged: false,
    }];
    let mut active: Vec<usize> = vec![0];
    let terminal = n - 1;

    for j in 0..n {
        if !legal_break(items, j) {
            continue;
        }
        let cost = penalty_of(items, j);
        let flagged = flagged_of(items, j);
        // 文末强制断点等价于 TeX 的 \parfillskip：末行有无限可伸量，
        // 因此既不受 tolerance 限制，也不计 badness。
        let is_forced = cost <= -(INF_PENALTY as i64);

        let mut best: Option<(i64, usize)> = None;
        let mut next_active: Vec<usize> = Vec::with_capacity(active.len());

        for &ai in &active {
            let a = nodes[ai];
            if a.item >= j {
                next_active.push(ai);
                continue;
            }
            let from = line_start(items, a.item);
            if from >= j {
                next_active.push(ai);
                continue;
            }
            let natural = px.natural(from, j);
            let stretch = px.stretch(from, j);
            let shrink = px.shrink(from, j);

            match classify(natural, stretch, shrink, width) {
                Fit::Overfull => { /* 节点退休：这一行怎么都塞不下 */ }
                Fit::NoStretch => {
                    // 内容偏窄且无可伸量：TeX 记为 underfull（badness 10000）；
                    // 末行则视为 parfillskip，代价为 0。
                    next_active.push(ai);
                    if is_forced {
                        let dem = a.demerits + LINE_PENALTY.pow(2);
                        if best.map(|(bd, _)| dem < bd).unwrap_or(true) {
                            best = Some((dem, ai));
                        }
                    } else if cost < INF_PENALTY as i64 {
                        let dem = a.demerits + (LINE_PENALTY + UNDERFULL_BADNESS).pow(2);
                        if best.map(|(bd, _)| dem < bd).unwrap_or(true) {
                            best = Some((dem, ai));
                        }
                    }
                }
                Fit::Ok(ratio) => {
                    next_active.push(ai);
                    let feasible = is_forced || (ratio <= tol && cost < INF_PENALTY as i64);
                    if !feasible {
                        continue;
                    }
                    let bad = if is_forced { 0 } else { badness(ratio) };
                    let mut dem = a.demerits + (LINE_PENALTY + bad).pow(2);
                    if cost != 0 && cost.abs() < INF_PENALTY as i64 {
                        dem += cost.pow(2);
                    }
                    if flagged && a.flagged {
                        dem += 3000;
                    }
                    if best.map(|(bd, _)| dem < bd).unwrap_or(true) {
                        best = Some((dem, ai));
                    }
                }
            }
        }

        active = next_active;

        if let Some((dem, ai)) = best {
            nodes.push(Node {
                item: j,
                prev: Some(ai),
                demerits: dem,
                flagged,
            });
            active.push(nodes.len() - 1);
        }
    }

    let Some(final_idx) = active
        .iter()
        .copied()
        .filter(|&i| nodes[i].item > 0)
        .max_by_key(|&i| nodes[i].item)
    else {
        return Vec::new();
    };
    if nodes[final_idx].item < terminal {
        return Vec::new(); // 没能排到文末
    }

    let mut items_break: Vec<usize> = Vec::new();
    let mut cur = Some(final_idx);
    while let Some(i) = cur {
        if i == 0 {
            break;
        }
        items_break.push(nodes[i].item);
        cur = nodes[i].prev;
    }
    items_break.reverse();

    let mut out = Vec::new();
    let mut from = 0usize;
    for item in items_break {
        let start = if from == 0 {
            line_start(items, 0)
        } else {
            line_start(items, from)
        };
        if item <= start {
            continue;
        }
        let fit = classify(
            px.natural(start, item),
            px.stretch(start, item),
            px.shrink(start, item),
            width,
        );
        let (ratio, bad) = match fit {
            Fit::Ok(r) => (r, badness(r)),
            Fit::NoStretch => (1000, UNDERFULL_BADNESS),
            Fit::Overfull => (-1000, UNDERFULL_BADNESS),
        };
        out.push(Break {
            item,
            ratio_permille: ratio as i32,
            badness: bad,
        });
        from = item;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(w: i32) -> Item {
        Item::Box {
            width: Length::from_pt(w),
        }
    }
    fn glue(w: i32, st: i32, sh: i32) -> Item {
        Item::Glue {
            width: Length::from_pt(w),
            stretch: Length::from_pt(st),
            shrink: Length::from_pt(sh),
        }
    }
    fn pen(cost: i32) -> Item {
        Item::Penalty {
            width: Length::ZERO,
            cost,
            flagged: false,
        }
    }

    #[test]
    fn test_kp_simple_two_lines() {
        // 10pt 盒子 + 2.5pt 胶，行宽 25pt → 每行两个盒子
        let items = vec![
            boxed(10),
            glue(2, 2, 1),
            boxed(10),
            glue(2, 2, 1),
            boxed(10),
            glue(2, 2, 1),
            boxed(10),
            glue(0, 0, 0),
            pen(-INF_PENALTY),
        ];
        let br = break_items(&items, Length::from_pt(25), 3000);
        assert!(!br.is_empty(), "应能断行");
        assert_eq!(br.last().unwrap().item, items.len() - 1, "必须排到文末");
    }

    #[test]
    fn test_kp_overfull_returns_empty() {
        // 单个 100pt 盒子放不进 25pt 行 → 无法排，返回空
        let items = vec![boxed(100), glue(0, 0, 0), pen(-INF_PENALTY)];
        assert!(break_items(&items, Length::from_pt(25), 3000).is_empty());
    }

    #[test]
    fn test_kp_forbidden_break_is_respected() {
        // 中间用 INF 惩罚点禁止断行 → 只能一行装下两个盒子
        let items = vec![
            boxed(10),
            pen(INF_PENALTY),
            boxed(10),
            glue(0, 0, 0),
            pen(-INF_PENALTY),
        ];
        let br = break_items(&items, Length::from_pt(25), 3000);
        assert_eq!(br.len(), 1, "禁止断点处不得断行（整段应在文末一次断开）");
        assert_eq!(br[0].item, items.len() - 1);
    }
}

#[cfg(test)]
mod diag {
    use super::*;
    #[test]
    fn diag_46_cjk() {
        // 46 个 10.5pt 汉字，字间 0.5em 可伸胶，行宽 453.6pt
        let mut items = Vec::new();
        for _ in 0..46 {
            items.push(Item::Box {
                width: Length::from_milli(10_500),
            });
            items.push(Item::Glue {
                width: Length::ZERO,
                stretch: Length::from_milli(5_250),
                shrink: Length::ZERO,
            });
        }
        items.push(Item::Penalty {
            width: Length::ZERO,
            cost: -INF_PENALTY,
            flagged: false,
        });
        let br = break_items(&items, Length::from_milli(453_600), 3000);
        eprintln!(
            "diag breaks: {:?}",
            br.iter().map(|b| b.item).collect::<Vec<_>>()
        );
        assert!(!br.is_empty());
        // 首行至少用满 80% 行宽（每字 2 项，46 字）
        assert!(br[0].item >= 73, "首行填充不足：item={}", br[0].item);
    }
}

/// 无可行断点时的兜底：按项硬切，保证**任何输入都产出至少一行**。
///
/// 背景：扩展区汉字若不在 `is_han` 表内，则没有字间胶 → KP 判 Overfull →
/// `break_items` 返回空 → 段落被静默丢弃（内容丢失且无信号）。
pub fn emergency_breaks(items: &[Item], width: Length) -> Vec<Break> {
    let mut out = Vec::new();
    let mut acc = Length::ZERO;
    for (i, it) in items.iter().enumerate() {
        if let Item::Penalty { cost, .. } = *it {
            if cost <= -INF_PENALTY {
                out.push(Break {
                    item: i,
                    ratio_permille: 0,
                    badness: UNDERFULL_BADNESS,
                });
                return out;
            }
        }
        let w = match *it {
            Item::Box { width } | Item::Glue { width, .. } | Item::Penalty { width, .. } => width,
        };
        if i > 0 && acc + w > width {
            out.push(Break {
                item: i,
                ratio_permille: -1000,
                badness: UNDERFULL_BADNESS,
            });
            acc = Length::ZERO;
        }
        acc += w;
    }
    out
}

#[cfg(test)]
mod emergency_tests {
    use super::*;
    #[test]
    fn test_emergency_breaks_never_empty() {
        // 无任何胶/断点的 60 个 Box：KP 返回空，兜底必须给出多行
        let items: Vec<Item> = (0..60)
            .map(|_| Item::Box {
                width: Length::from_milli(10_500),
            })
            .chain(std::iter::once(Item::Penalty {
                width: Length::ZERO,
                cost: -INF_PENALTY,
                flagged: false,
            }))
            .collect();
        let br = emergency_breaks(&items, Length::from_milli(453_600));
        assert!(!br.is_empty(), "兜底必须产出至少一行");
        assert_eq!(
            br.last().unwrap().item,
            items.len() - 1,
            "最后一行必须到文末"
        );
        assert!(br.len() >= 2, "60 个 10.5pt 字在 453.6pt 行宽下应多行");
    }
}
