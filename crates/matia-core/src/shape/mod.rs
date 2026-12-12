// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 整形（shaping）适配层：**只出字形 + 位置**，ADR-0018 第 6 项。
//!
//! 本模块是 HarfBuzz 接入（T-20…T-25）的唯一落脚点：`line/mod.rs` 只吃
//! `shape::ShapedRun`，**不直接 use 整形库的 crate**，这样"换整形库"只影响本目录。
//!
//! # 1. 两套单位系统，以及边界画在哪
//!
//! | 系统 | 单位 | 载体 | 1 单位的实际长度 |
//! |---|---|---|---|
//! | HarfBuzz 内部 | 26.6 定点（`hb_position_t = i32`） | `hb_glyph_position_t.x_advance/y_advance/x_offset/y_offset` | 1/64 pt |
//! | Matia 内部 | 1/1000 pt 定点 | [`Length`](crate::geom::Length) | 1/1000 pt |
//!
//! **边界就是 [`units`] 里的两个函数**，全仓只此一处（STD-A16：禁止第二个平行换算函数）：
//!
//! - [`units::hb266_to_milli`]：26.6 → 1/1000pt，HarfBuzz 的输出进引擎走这里；
//! - [`units::milli_to_hb266`]：1/1000pt → 26.6，只用于把引擎期望值喂回 HarfBuzz 对拍。
//!
//! 边界之外，`shape/` 内部的 `ShapedRun`/`ShapedGlyph` 用 `Length` 与 `u32`（gid/cluster），
//! **不保留 26.6 原始值**：让"引擎内部还有一套定点"这件事只活在本模块，不泄漏到 line/layout。
//!
//! # 2. 为什么边界上一步浮点都不许走
//!
//! 先看清"到底丢在哪"，别用一句"精度不够"糊过去：
//!
//! - **32 位浮点一定会丢**：`v × 125/8` 在 `|v|` 接近 `2^31` 时需要约 38 位尾数，
//!   而 32 位浮点只有 24 位。AGENTS.md H2 的反例用的正是它（`pos.x_advance as <32 位> / 64.0 * 1000.0`）。
//! - **64 位浮点单步恰好不丢**：`125/8` 在二进制里是精确数（分母是 2 的幂），单步乘除在本定义域内
//!   逐步可复现 —— `tests/shape_units.rs::test_reference_ieee754_double_agrees_within_one` 实测偏差 **0**。
//!   **但"恰好"不是"安全"**：它依赖"只乘一次、不复合、不换比例"这一串偶然条件。一旦中间插进
//!   ppi 缩放、em 乘法或多字体缩放链，就成了多步复合舍入，而**没有任何门禁能发现**
//!   （R1 只能发现"出现了浮点"，发现不了"浮点误差变大了"）。
//! - **反向的 64/1000 = 8/125 在二进制里是无限循环小数**（分母含因子 5）→ 反向换算连"恰好"都没有。
//!
//! 再叠上三件事，结论就是**结构上不许**，而不是"精度上不够"：
//!
//! 1. **跨端一致性**：IEEE 754 定死了 +−×÷ 与 sqrt 的结果，但 FMA 收缩、x87 的 80 位中间量、
//!    `libm` 的 `round` 语义都不在标准里 —— ARM 与 x86 在边界值上可能差 1ulp；
//! 2. **误差会累积**：advance 是**逐字形累加**的，一行 40 个汉字后 1ulp 级别的差足以让
//!    "刚好放得下"翻成"放不下"→ 断点漂移、两端对齐余量抖动、样张跨端不一致；
//! 3. **可判定性**：ADR-0002 要求长度全链路定点、同输入同输出。一旦有浮点，"同输出"就从
//!    **性质**退化成**经验**（"在哪些机器上一致"没人说得清，也就没法写进验收）。
//!
//! # 3. `shape/` 只做整形（ADR-0018 第 6 项）
//!
//! 本目录的公开面**只允许**产出"字形 + 位置"：字形 id、advance、offset、cluster 分组、
//! features bitset、缓存键。**不做**下面这些（它们属于 `line/`、`page/`、`layout/`）：
//!
//! - **断行**（Knuth-Plass、紧急断点、行宽收敛）—— `line/kp.rs`；
//! - **分页**（装箱、跨页拆分、浮动体、栏平衡）—— `page/`、`layout/stack`；
//! - **对齐**（两端对齐余量摊派、末行处理）—— `layout/build.rs::place_line`；
//! - **禁则**（行首/行尾禁排）—— `line/mod.rs`（按**簇**判定时吃 `ClusterSpan` 的首尾码点）。
//!
//! 人工判据（STD B-3，T-25 落地时机械化）：
//! `grep -n 'fn break_\|fn paginate\|fn justify' crates/matia-core/src/shape/` 必须为空。
//! 理由：整形是"给定一段文本 → 一串带位置的字形"，断行是"给定可用宽度 → 怎么切"。
//! 一旦整形层开始关心宽度，shaping 结果就不能跨行宽复用，T-24 的缓存也就失去意义。
//!
//! # 4. 今天的完成度（口径纪律：已决定 ≠ 已支持）
//!
//! | 任务 | 状态 | 文件 |
//! |---|---|---|
//! | T-21 单位换算 | **已落地** | [`units`] |
//! | T-25 script/direction 推断 | **已落地** | [`script`] |
//! | T-25 特性开关 | **已落地**（**已被 `line/` 消费**，见 T-22） | [`features`] |
//! | T-20 spike（验证用，不进生产） | 已落地 | [`spike`] |
//! | T-22 正式入口 [`shape_runs`] / [`ShapedRun`] / [`Shaper`] | **已落地**（接进 `line/mod.rs`） | 本文件 |
//! | T-23 禁则按簇判定、T-24 缓存 | **未落地** | — |
//!
//! **对外只许说**"已决定采用 HarfBuzz；整形已接进排版主路径（T-20/T-21/T-22/T-25），
//! 簇级禁则（T-23）与 shaping 缓存（T-24）未落地"。`PageSetup::shape_features` **不再是纯数据**：
//! `layout/build.rs::build_one` 把它交给 [`shape_runs`]，所以 D-04（中文默认开 `kern`/`liga`）
//! **从 T-22 起改变几何**——`baselines/` 与样张的重新 bless 记录在
//! `docs/dev/visual-baseline.md` 的 §「D-04 基线重 bless」。
//!
//! 口径的机械判据：`crates/` 的 `.rs` 里一旦出现整形库的**小写 crate 名**（`harf` 开头那几个），
//! 说明依赖已经真接进来了；注释里出现也算命中（本条注释故意不写那个名字，免得自己污染判据）。

// T-20 spike（`spike.rs`，验证用，T-22 会替换成契约版 `ShapedRun`）：
// 它真的 `use` 了整形库，所以上面那条"注释里出现也算命中"的口径判据**从 T-20 起必然命中**——
// 判据该改成"生产路径（line/layout/page/render）里出现才命中"。
pub mod features;
pub mod script;
pub mod spike;
pub mod units;

pub mod cache;

pub use units::{hb266_to_milli, milli_to_hb266};

// ---------------------------------------------------------------- 生产契约（T-22）

use crate::geom::Length;
use crate::shape::features::ShapeFeatures;
use crate::shape::script::{split_runs, Direction, Script, TextRun};
use harfrust::{Buffer, ShapeOptions, ShaperFont};

/// 整形失败的原因。**不 panic**：字体坏了/属性不对是数据问题，不是程序错误（H1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeError {
    /// 字体字节解析不了（坏文件、不支持的容器、TTC 索引越界）
    FontUnreadable,
    /// 字号非正（`size.milli() <= 0`）：这种 scale 下 HarfBuzz 没有意义
    BadSize,
    /// 整形引擎拒绝（缺 shaper / 内部失败）
    ShapeFailed,
}

/// 一个已定位的字形：字段与 `hb_glyph_info_t` + `hb_glyph_position_t` 一一对应，
/// 但单位**已经换成 [`Length`]**（1/1000pt）——`shape/` 内部不保留第二套定点。
///
/// # 为什么 advance 与 offset 是两个字段（ADR-0018 第 2 项）
///
/// HarfBuzz 的字形位置公式是
/// `落点 = 笔位 + (x_offset, y_offset)`、`笔位 += (x_advance, y_advance)`。
/// 阿拉伯文的元音符号就是"advance = 0、只靠 offset 贴到基字上"：
/// 把两者合并成一个宽度（cmap 路径只能这么干），附标就会**全部跑到行首**。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShapedGlyph {
    /// 字形号（`gid = 0` 是 `.notdef`：源文本在这个字体里缺字）
    pub gid: u32,
    /// 簇起点，**相对本条 [`ShapedRun`] 的 `start`** 的 UTF-8 字节下标
    /// （与 `Token::cluster_start` 不同：那里已经是整段文本的绝对下标）
    pub cluster: u32,
    /// 水平步进：**唯一**推进笔位的量
    pub x_advance: Length,
    /// 垂直步进（横排恒为 0）
    pub y_advance: Length,
    /// 水平偏移：只影响落点，不影响笔位
    pub x_offset: Length,
    /// 垂直偏移：只影响落点，不影响笔位
    pub y_offset: Length,
}

/// 一个**簇**：一段源文本字节区间 ↔ 一组字形（下标落在 [`ShapedRun::glyphs`] 里）。
///
/// 连字（`fi` → 1 个字形）会让簇覆盖 2 个以上码点；阿拉伯文的 mark 会让一个簇里
/// 有多个字形。**这就是"token 数 ≠ 字符数"的载体**（ADR-0018 第 3 项）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClusterSpan {
    /// 起点（整段源文本的 UTF-8 字节下标，含）
    pub byte_start: usize,
    /// 终点（整段源文本的 UTF-8 字节下标，不含）
    pub byte_end: usize,
    /// 首个字形在 [`ShapedRun::glyphs`] 里的下标（含）
    pub glyph_start: usize,
    /// 末个字形之后的下标（不含）
    pub glyph_end: usize,
}

/// 一条 run 的整形结果：字形（**视觉序**，即 HarfBuzz 的输出序）+ 簇表（**逻辑序**，按字节升序）。
///
/// `start`/`end`/`ClusterSpan::byte_*` 都是**整段源文本**的字节下标，与
/// [`TextRun`] 同一坐标系——`line/` 拿它切 `&text[..]` 不需要任何换算。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapedRun {
    /// 本 run 在整段文本中的字节起点（含）
    pub start: usize,
    /// 字节终点（不含）
    pub end: usize,
    /// 书写系统
    pub script: Script,
    /// 书写方向
    pub direction: Direction,
    /// 字形（HarfBuzz 输出序：LTR 是文本序，RTL 是视觉逆序）
    pub glyphs: Vec<ShapedGlyph>,
    /// 簇表（按 `byte_start` 升序）
    pub clusters: Vec<ClusterSpan>,
}

impl ShapedRun {
    /// 取某个字形所属的簇（`None` = 下标越界或该字形没有对应的簇条目）。
    ///
    /// 用二分找：簇表按 `byte_start` 升序，一字形一次 `O(log n)`。线性扫会让
    /// 900 字的段落退化成 81 万次比较（每个字形扫一遍簇表）。
    #[must_use]
    pub fn cluster_of(&self, glyph_index: usize) -> Option<ClusterSpan> {
        let want = self.start + self.glyphs.get(glyph_index)?.cluster as usize;
        let at = self
            .clusters
            .binary_search_by_key(&want, |c| c.byte_start)
            .ok()?;
        self.clusters.get(at).copied()
    }
}

/// 整形入口：**`line/` 只认这个 trait**，不认识整形库。
///
/// 这样"换整形库只影响 `shape/`"（ADR-0018 第 6 项的架构承诺）才是结构性的，
/// 而不是文档里的约定：`line/mod.rs` 的 `use` 列表里没有任何整形库的 crate 名。
pub trait Shaper {
    /// 整形**一个 run**（同一书写系统 + 同一方向）。`run.start`/`run.end` 是整段文本的
    /// 字节区间，`text` 必须是该区间的内容，否则簇下标会错位。
    ///
    /// # Errors
    ///
    /// - [`ShapeError::BadSize`]：`size.milli() <= 0`
    /// - [`ShapeError::ShapeFailed`]：整形引擎拒绝（字体缺表、属性不匹配）
    fn shape_run(
        &self,
        text: &str,
        run: TextRun,
        size: Length,
        features: &ShapeFeatures,
    ) -> Result<ShapedRun, ShapeError>;
}

/// 生产整形器：**自己持有字体字节**（整形引擎的 `Font` 内部是 `Arc` 共享，克隆廉价）。
///
/// # 为什么必须拷一次字体字节（诚实记账）
///
/// 整形引擎的 `Font::new(source, index)` 只接受**拥有所有权**的字节源（`Vec<u8>` / `Arc`），
/// 而引擎上游传下来的是 `skrifa::FontRef<'_>`（借的）。所以 `layout/build.rs` 在
/// `build_blocks` 里拷一次（思源宋体 10.4 MB，一次排版一次）。T-24 做缓存时把
/// `Arc<Vec<u8>>` 一路传下来即可消掉这次拷贝——**今天不预支**，因为那要改
/// `layout.rs` 的公开签名（别人的 owner 区）。
pub struct ShapeFont {
    font: harfrust::Font,
}

impl ShapeFont {
    /// 从字体文件字节构造。`index` 是 TTC/OTC 容器内的字体序号（单字体传 0）。
    ///
    /// # Errors
    ///
    /// 字节不是可解析的 SFNT/OpenType（或 `index` 越界）时返回 [`ShapeError::FontUnreadable`]。
    pub fn new(bytes: Vec<u8>, index: u32) -> Result<Self, ShapeError> {
        harfrust::Font::new(bytes, index)
            .map(|font| Self { font })
            .ok_or(ShapeError::FontUnreadable)
    }
}

impl Shaper for ShapeFont {
    fn shape_run(
        &self,
        text: &str,
        run: TextRun,
        size: Length,
        features: &ShapeFeatures,
    ) -> Result<ShapedRun, ShapeError> {
        if size.milli() <= 0 {
            return Err(ShapeError::BadSize);
        }
        // S = 1/1000pt：输出整数**直接就是** Length 的 milli，边界上零换算、零浮点
        // （T-20 spike §4.1：S = size×64 再走 hb266_to_milli 会白丢半格 = 7.8 milli）。
        let shaper = ShaperFont::new(&self.font).with_scale(size.milli());
        let mut buffer = Buffer::new();
        buffer.push_str(text);
        // script/direction **显式**设进去：不设的话阿语会被 guess 成错的方向，
        // 排出来是散字母（这正是 `line/` 拿着 run 来调用的原因）。
        buffer.set_script(run.script.shaper_script());
        buffer.set_direction(run.direction.shaper_direction());
        let ot_features = features.effective_for(run.script).ot_features();
        let options = ShapeOptions::new().features(&ot_features);
        harfrust::shape(&shaper, &mut buffer, options).map_err(|_| ShapeError::ShapeFailed)?;

        let infos = buffer.glyph_infos();
        let positions = buffer.glyph_positions();
        let mut glyphs: Vec<ShapedGlyph> = Vec::with_capacity(infos.len());
        for (info, pos) in infos.iter().zip(positions.iter()) {
            glyphs.push(ShapedGlyph {
                gid: info.glyph_id,
                cluster: info.cluster,
                x_advance: Length::from_milli(pos.x_advance),
                y_advance: Length::from_milli(pos.y_advance),
                x_offset: Length::from_milli(pos.x_offset),
                y_offset: Length::from_milli(pos.y_offset),
            });
        }
        let clusters = build_clusters(run.start, run.end, &glyphs);
        Ok(ShapedRun {
            start: run.start,
            end: run.end,
            script: run.script,
            direction: run.direction,
            glyphs,
            clusters,
        })
    }
}

/// 把字形序列按 `cluster` 归并成簇表（按字节升序）。
///
/// 归并而不是"逐个字形一个簇"：连字会让多个码点共用一个字形，附标会让一个码点拥有
/// 多个字形 —— 两个方向的"不相等"都必须表达出来，否则 `line/` 无法知道
/// "这个字形覆盖了哪几个字符"（ToUnicode / 禁则 / 断点记账都吃这个）。
fn build_clusters(run_start: usize, run_end: usize, glyphs: &[ShapedGlyph]) -> Vec<ClusterSpan> {
    // 按 cluster 值稳定排序字形下标：RTL 的输出序是视觉逆序，但簇表必须是逻辑序。
    let mut order: Vec<usize> = (0..glyphs.len()).collect();
    order.sort_by_key(|&i| glyphs.get(i).map_or(0, |g| g.cluster));
    let mut out: Vec<ClusterSpan> = Vec::new();
    let mut k = 0usize;
    while k < order.len() {
        let first = match order.get(k).and_then(|&i| glyphs.get(i)) {
            Some(g) => g.cluster,
            None => break,
        };
        let glyph_start = order.get(k).copied().unwrap_or(0);
        let mut glyph_end = glyph_start + 1;
        let mut j = k + 1;
        while j < order.len() {
            match order.get(j).and_then(|&i| glyphs.get(i)) {
                Some(g) if g.cluster == first => {
                    glyph_end = order.get(j).map_or(glyph_end, |&i| glyph_end.max(i + 1));
                    j += 1;
                }
                _ => break,
            }
        }
        // 簇的字节区间 = [本簇 cluster, 下一个簇的 cluster)；末簇收到 run 末尾
        let next = order
            .get(j)
            .and_then(|&i| glyphs.get(i))
            .map_or(run_end, |g| run_start + g.cluster as usize);
        out.push(ClusterSpan {
            byte_start: run_start + first as usize,
            byte_end: next.max(run_start + first as usize),
            glyph_start,
            glyph_end,
        });
        k = j;
    }
    out
}

/// **正式入口**：切 script run → 逐 run 整形（ADR-0018 第 2/3/5/6 项，T-22）。
///
/// 每个 run 的特性 = `features.effective_for(run.script)`：调用方给的是**基线**（来自
/// `PageSetup::shape_features`，D-04 默认 `kern`/`liga`），阿语的四形态 + `rlig` 由
/// `effective_for` 无条件叠加（关不掉）。
///
/// **不接管排版**（第 6 项）：本函数只回答"这段文本排成哪些字形、每个字形什么位置"，
/// 不断行、不分页、不算 badness —— 那些在 `line/`、`page/`、`layout/`。
///
/// # Errors
///
/// 任一条 run 整形失败即整段返回 `Err`（调用方 `line/` 会退回逐字符 cmap 路径，
/// 见 `line::tokenize_items`）。半成功的结果不给：一半整形一半不回退，排出来是乱码。
pub fn shape_runs(
    shaper: &dyn Shaper,
    text: &str,
    size: Length,
    features: &ShapeFeatures,
) -> Result<Vec<ShapedRun>, ShapeError> {
    let runs = split_runs(text);
    let mut out: Vec<ShapedRun> = Vec::with_capacity(runs.len());
    for run in runs {
        out.push(shaper.shape_run(run.of(text), run, size, features)?);
    }
    Ok(out)
}
