// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 断行层（ADR-0001/0002）：避头尾、标点挤压、中西文间距、Knuth-Plass 断行。
//!
//! 本模块禁止 `f32`/`f64`（由 G2b 静态检查）。
#![deny(missing_docs)]

pub mod kp;

use crate::geom::Length;
use crate::shape::features::ShapeFeatures;
use crate::shape::{shape_runs, ShapedRun, Shaper};
use kp::{Item, INF_PENALTY};

/// 行首禁则字符（不能出现在行首）。
pub const FORBIDDEN_HEAD: &str = "，。、；：？！）〕］｝〉》」』】”’%‰℃・～…—,.;:?!)]}>";
/// 行尾禁则字符（不能出现在行尾）。
pub const FORBIDDEN_TAIL: &str = "（〔［｛〈《「『【“‘$£¥#([{<";

/// 判断字符是否禁止出现在行首。
pub fn is_head_forbidden(c: char) -> bool {
    FORBIDDEN_HEAD.contains(c)
}

/// 判断字符是否禁止出现在行尾。
pub fn is_tail_forbidden(c: char) -> bool {
    FORBIDDEN_TAIL.contains(c)
}

/// 是否为汉字（CJK 统一表意文字基本区）。
pub(crate) fn is_han(c: char) -> bool {
    matches!(c as u32,
        0x3400..=0x4DBF   | // CJK 扩展 A
        0x4E00..=0x9FFF   | // 基本区
        0xF900..=0xFAFF   | // 兼容汉字
        0x20000..=0x2FA1F | // 扩展 B–F（含 𠮷 等）
        0x30000..=0x3134F | // 扩展 G
        0x3040..=0x30FF   | // 平假名/片假名
        0xAC00..=0xD7AF) // 谚文
}

/// 是否为拉丁字母或数字。
pub(crate) fn is_latin_or_digit(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

/// 是否为需要挤压的全角标点。
fn is_fullwidth_punct(c: char) -> bool {
    is_head_forbidden(c) || is_tail_forbidden(c)
}

/// 两个相邻字符之间应插入的间距（0.25em 规则）。
pub(crate) fn between_gap(prev: char, next: char, em: Length) -> Length {
    let mixed =
        (is_han(prev) && is_latin_or_digit(next)) || (is_latin_or_digit(prev) && is_han(next));
    if mixed {
        Length::from_em_per_mille(em, 250)
    } else {
        Length::ZERO
    }
}

/// 空白字符的胶宽（T-047 / E-7）：**不同种类的空白不是同一个宽度**。
///
/// | 字符 | 自然宽 | 可断 |
/// |---|---|---|
/// | U+3000 全角空格（IDEOGRAPHIC SPACE） | 1 em | 是 |
/// | U+0020 半角空格 | 1/4 em | 是 |
/// | U+00A0 不换行空格（NBSP） | 1/4 em，**保留** | **否**（见 [`items_from_atoms`]） |
/// | U+2009 THIN SPACE | 1/5 em | 是 |
/// | 其它空白（含 TAB U+0009） | 1/4 em（现状） | 是 |
///
/// # 为什么"空白"要按字符分类
///
/// 空白在 tokenizer 里被建模成**胶**（不是字形），所以它没有 `adv` 可查——宽度只能由
/// 字符种类决定。E-7 实测（`docs/dev/engine-capability-spec.md` §2）三种空白都退化成
/// 同一根 0.25em 胶，于是公文/教辅的"两个全角空格 = 2em 段首缩进"只有应有宽度的 1/4。
/// §3.3.7 #6 要求把它们分开；本函数是唯一判定点（两条 tokenizer 都走它）。
fn space_width(c: char, em: Length) -> Length {
    match c {
        '\u{3000}' => em,
        '\u{2009}' => Length::from_em_per_mille(em, 200),
        _ => Length::from_em_per_mille(em, 250),
    }
}

/// 一根空白胶的（自然宽, 可伸, 可缩）。
///
/// 自然宽按 [`space_width`] 分类；可伸/可缩**不随宽度放大**（全角空格仍是 0.5em 可伸、
/// 0.1em 可缩）。理由：段首缩进的空白不该参与两端对齐的摊派——把 1em 空格的可伸量
/// 按比例放大到 2em 以上，会让缩进在松行里被拉得更开，比"排得松"更难看。
fn space_glue(c: char, em: Length) -> (Length, Length, Length) {
    (
        space_width(c, em),
        Length::from_em_per_mille(em, 500),
        Length::from_em_per_mille(em, 100),
    )
}

/// 连续标点挤压：第一个占 0.5em，其后每个 0.25em，总宽不超过 1em。
pub fn compress_consecutive(em: Length, count: usize) -> Vec<Length> {
    let half = Length::from_em_per_mille(em, 500);
    let quarter = Length::from_em_per_mille(em, 250);
    let cap = em;
    let mut out = Vec::with_capacity(count);
    let mut used = Length::ZERO;
    for i in 0..count {
        let w = if i == 0 { half } else { quarter };
        let next = used + w;
        if next > cap {
            out.push(Length::ZERO);
        } else {
            out.push(w);
            used = next;
        }
    }
    out
}

/// 参与连续挤压的全角标点：**闭合类**（句读、右括号、右引号）。
///
/// # 为什么只收闭合类（不是 `is_fullwidth_punct` 全集）
///
/// 挤压只裁掉字形**右侧**的空白，字形本身不动（"不改字形"）。闭合标点的墨迹在 em 框的
/// **左半**（思源宋体实测 bbox 右边界 ≤ 0.46 em），裁到 0.5em 甚至 0.25em 都不会让墨迹
/// 越出笔位。左括号/左引号（`（「《【` 等）的墨迹在**右半**（`（` = 0.65–0.94 em），
/// 挤压必须先平移字形（`x_offset`），那是行首挤压/竖排的规则，不在 T-044 范围。
/// 破折号 `—`、省略号 `…` 的墨迹横贯整个 em 框（`…` = 0.11–0.89 em），压到半宽以下
/// 会让两个字形的墨迹互相叠压，也不进集合（"哪些算连续"的产品规则见
/// `docs/dev/engine-capability-spec.md` §7-⑪，本任务按最小可用集合落地）。
fn is_compressible_punct(c: char) -> bool {
    matches!(
        c,
        '，' | '。'
            | '、'
            | '；'
            | '：'
            | '？'
            | '！'
            | '）'
            | '〕'
            | '］'
            | '｝'
            | '〉'
            | '》'
            | '」'
            | '』'
            | '】'
            | '”'
            | '’'
    )
}

/// 把一段连续标点的 token 步进换成 [`compress_consecutive`] 的宽度（T-044 的接线点）。
///
/// # 判据
///
/// - **连续**：`atoms` 里紧挨着的两个 `Glyph`（中间夹空白/其它字符即断开），且前一个
///   token 的簇末字节 == 后一个 token 的簇首字节；
/// - **单码点簇**：只有"一个字符正好一个 token"的簇才算一个标点。多字形簇（连字/附标，
///   T-23 的 KI1）内部不是"两个相邻标点"，不能挤压——否则会把一个字的两个字形
///   按两个标点的宽度排；
/// - **闭合类全角标点**（[`is_compressible_punct`]）。
///
/// 连续的 run 长度 ≥ 2 时，第 k 个标点的 `adv` = [`compress_consecutive`] 的第 k 项
/// （首字 0.5em、其后各 0.25em，总宽 ≤ 1em）。**只改 `adv`**：`ch`/`gid`/簇区间不动，
/// 所以字形与文本层不变；行宽、断点、字形落点都只认 `adv`（`place_line` 的三条推论），
/// 因此这一处改动同时作用于 KP 的行宽与最终落点。
///
/// 单个标点（run 长度 1）**不压缩**：那属于"行首尾半宽"的产品规则（§6.3），
/// 改它会让全仓每个逗号/句号的度量都变，行数/分页/金标整体漂移，风险与本任务不匹配。
fn compress_punctuation_runs(atoms: &[Atom], tokens: &mut [Token], em: Length) {
    let mut run: Vec<usize> = Vec::new();
    let mut prev_end: Option<usize> = None;
    for (pos, atom) in atoms.iter().enumerate() {
        let Atom::Glyph(i) = *atom else {
            flush_punct_run(&mut run, tokens, em);
            prev_end = None;
            continue;
        };
        let Some(tok) = tokens.get(i).copied() else {
            flush_punct_run(&mut run, tokens, em);
            prev_end = None;
            continue;
        };
        let span_len = tok.cluster_end.saturating_sub(tok.cluster_start);
        // 单码点簇 + 同簇没有邻字形 = 这一个 token 就是"一个标点"
        let unit = span_len == tok.ch.len_utf8()
            && is_compressible_punct(tok.ch)
            && !has_same_cluster_neighbor(atoms, tokens, pos);
        let adjacent = prev_end == Some(tok.cluster_start);
        if !(unit && adjacent) {
            flush_punct_run(&mut run, tokens, em);
        }
        if unit {
            run.push(i);
        }
        prev_end = Some(tok.cluster_end);
    }
    flush_punct_run(&mut run, tokens, em);
}

/// 把攒下的连续标点 run 落成挤压宽度（长度 < 2 的 run = 单标点，不压缩）。
fn flush_punct_run(run: &mut Vec<usize>, tokens: &mut [Token], em: Length) {
    if run.len() >= 2 {
        let widths = compress_consecutive(em, run.len());
        for (k, &ti) in run.iter().enumerate() {
            if let Some(w) = widths.get(k) {
                if let Some(tok) = tokens.get_mut(ti) {
                    tok.adv = *w;
                }
            }
        }
    }
    run.clear();
}

/// `atoms[pos]` 这个字形是否还有**同一簇**的邻字形（多字形簇，T-23 的 KI1）。
fn has_same_cluster_neighbor(atoms: &[Atom], tokens: &[Token], pos: usize) -> bool {
    fn span_of(atoms: &[Atom], tokens: &[Token], pos: usize) -> Option<(usize, usize)> {
        match atoms.get(pos) {
            Some(Atom::Glyph(j)) => tokens.get(*j).map(|t| (t.cluster_start, t.cluster_end)),
            _ => None,
        }
    }
    match span_of(atoms, tokens, pos) {
        Some(span) => {
            span_of(atoms, tokens, pos.wrapping_sub(1)) == Some(span)
                || span_of(atoms, tokens, pos + 1) == Some(span)
        }
        None => false,
    }
}

/// 断行结果：每行的字符区间 `[start, end)`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineSpan {
    /// 起始字符下标（含）。
    pub start: usize,
    /// 结束字符下标（不含）。
    pub end: usize,
    /// 该行自然宽度（未拉伸）。
    pub width: Length,
    /// 该行胶的总可伸量（0 = 物理上不可两端对齐，例如超长词被硬切开）。
    pub stretch: Length,
    /// 按断行伸缩比实现后的宽度；段末最后一行不伸缩，等于 `width`。
    pub justified: Length,
    /// 该行 badness（0 = 完美；越大越难看）。
    pub badness: i64,
}

/// 一个排版字符：字形层的最小单元（**空白不是 token**，它只贡献一根胶）。
///
/// # 一个字形一个 token（T-22）
///
/// 字段与 `hb_glyph_info_t` + `hb_glyph_position_t` 一一对应，但单位已换成 [`Length`]。
/// 五条不变量（`tests/shape_wire.rs` 与 `layout/build.rs` 的单元测试钉着）：
///
/// 1. **`adv` 是唯一推进笔位的量**；`x_offset`/`y_offset` **只挪落点**。
///    阿拉伯文的元音符号 `adv == 0`、只靠 offset 贴基字——把两者合并成一个宽度，
///    附标会全部跑到行首（ADR-0018 第 2 项）。
/// 2. **token 数 ≠ 字符数**：连字（`fi` → 1 个字形）让一个 token 覆盖 2 个以上码点。
///    覆盖范围由 `[cluster_start, cluster_end)` 给出（**UTF-8 字节**下标，与 HarfBuzz
///    的 `cluster` 同一坐标系）。**T-23 没有把它改成"一簇一个 Box"**：一簇多字形时
///    token 数 > 簇数，但簇内被 `INF_PENALTY` 钉成不可分（不变量 5），
///    于是"一 token 一 Box""一断点一行"两条契约都原样成立——`BreakToLine`、
///    `place_line`、`render` 的记账单位一个都不用动，回归面因此只有禁则一处。
/// 3. `ch` 是**簇的首字符**（代表字符）。整簇的字符要反查时用 `cluster_start`/`cluster_end`
///    （簇末字符见 [`Token::last_char`]）。
/// 4. **禁则按簇的两端判**（T-23，ADR-0018 第 3 项）：行首禁则看簇的**首**字符
///    （= `ch`），行尾禁则看簇的**末**字符（= `cluster_end` 前一个码点）。
///    两侧都从 `[cluster_start, cluster_end)` 这个**字节区间**取，所以簇覆盖几个码点、
///    有几个字形都不影响判据——否则 `，` 只要与前一字符连成一簇就绕过了禁则。
/// 5. **簇是不可分割的排版单位**（T-23，KI1）：同一簇的多个字形之间**不得有断点**
///    （连字不许劈、基字与附标不许分家）。`items_from_atoms` 在簇内放的是
///    `Penalty{cost: INF_PENALTY}`，不是胶。
/// 6. `gid == 0` 有**两段**含义，以 `layout/build.rs` 的回填为分界：
///    - 回填**前**（`line/` 的输出）：字形号还没解析。cmap 路径的 token 全是 0，
///      整形路径只有 `.notdef` 是 0。
///    - 回填**后**（`layout` 的 `GlyphBox`）：`0` = 字体里没有这个字（缺字），
///      渲染层按 `.notdef` 画方框（D-13）。正常字符回填成真 gid。
///
///    因此 `line/` 不需要 `missing: bool` 字段：`Token` 的体积（40 字节）由
///    `tests/cluster_kinsoku.rs::test_token_layout_is_pinned` 钉着，而这个判据
///    在 `layout/` 侧由"回填后仍为 0"唯一确定（`tests/notdef_box.rs` 钉着）。
///
/// 不变量 4/5 的方向前提写在 [`items_from_atoms`] 的文档里：token 流序 = 整形输出序
/// = **视觉序**；RTL run 的视觉序是逻辑逆序，禁则方向要反判——那是 T-41（段落级
/// bidi 重排）的事，本层不假装做了。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Token {
    /// 簇的**首字符**（文本层按它写 ToUnicode，不必反查 cmap）
    pub ch: char,
    /// 字体字形号；`line/` 不认识字体，由调用方回填（0 = 未解析）
    pub gid: u32,
    /// 步进（来自 HarfBuzz 的 `x_advance`）：**唯一**推进笔位的量
    pub adv: Length,
    /// 字号
    pub size: Length,
    /// 水平偏移（来自 `x_offset`）：只挪落点，不进笔位、不进行宽
    pub x_offset: Length,
    /// 垂直偏移（来自 `y_offset`）：基线上方向的位移（**向上为正**）
    pub y_offset: Length,
    /// 本字形所属**簇**在源文本中的字节起点（含）
    pub cluster_start: usize,
    /// 簇的字节终点（不含）——`cluster_start == cluster_end` 只可能是构造错误
    pub cluster_end: usize,
}

impl Token {
    /// 簇的**末**字符：行尾禁则的唯一判据（[`Token`] 不变量 4）。
    ///
    /// # 为什么是方法，不是 `ch_last: char` 字段（T-23 的决定）
    ///
    /// 1. **体积**：`Token` 现在是 40 字节（`tests/cluster_kinsoku.rs::test_token_layout_is_pinned`
    ///    钉着）。加一个 4 字节的 `char` 会把它推到 48 字节——多出的不止 4：`ch_last`
    ///    落在 `x_offset`/`y_offset` 之后、两个 `usize` 之前，会多出 4 字节对齐填充，
    ///    每个字形都付一次（`Vec<Token>` 按字形数分配）。
    /// 2. **单一事实源**：簇的语义是 `[cluster_start, cluster_end)` 这个**字节区间**。
    ///    再存一份"末字符"就有两个可以不同步的表达：连字、附标、将来的 T-24 缓存
    ///    与 T-41 的 bidi 切分都可能重算区间，字段忘了更新不会报错，方法不会错。
    /// 3. **调用点没有成本**：禁则的唯一判定点是 [`items_from_atoms`]，它本来就有
    ///    源文本 `text`（两条 tokenizer 都传了进来）。`Token::default()` 也不会
    ///    多出一个意义不明的 `'\0'`（`layout/build.rs` 的单元测试在用 `..Default::default()`）。
    ///
    /// 区间非法或不在字符边界（理论上不可能，构造错误）时返回 `None`，
    /// **不 panic**（H1）；调用方用 `unwrap_or(tok.ch)` 退回簇首。
    #[must_use]
    pub(crate) fn last_char(&self, text: &str) -> Option<char> {
        text.get(self.cluster_start..self.cluster_end)
            .and_then(|s| s.chars().next_back())
    }
}

/// 一个"元素"：字形，还是空白。
///
/// 空白**不进整形**、也**不是** token：它在 KP 里是一根胶（`Item::Glue`）。
/// 抽成元素流是为了让"整形路径"和"cmap 回退路径"共用同一段禁则/间距代码——
/// 两条路径若各写一遍，禁则规则迟早在其中一条里腐烂。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Atom {
    /// `tokens` 里的下标
    Glyph(usize),
    /// 一根空白胶（带字符：宽度按 [`space_width`] 分类，T-047）
    Space(char),
}

/// 把文本切成"KP 项序列 + 字形 token"——**唯一的** tokenizer，禁则在此落地。
///
/// 调用方（layout）依赖这四条约定，缺一条都无法把断点映射回字形：
/// 1. **每个 token 恰好对应一个 `Item::Box`**，且顺序一致 → 按序消费即可；
/// 2. 空白**不是** token：它产生一根 `Glue`（可断/可伸/可缩），所以行尾空白不留位；
/// 3. 断点合法性在 token 层判定：行首禁则字符**前**、行尾禁则字符**后**放
///    `Penalty{cost: INF_PENALTY}`（禁断）；合法断点放 `Glue`，自然宽取
///    [`between_gap`]（中西文之间 0.25em，其余 0）。
/// 4. **空白不豁免禁则**：空白本身是胶（`kp::legal_break` 认为「胶 + 其后是 Box」
///    可断），所以「空白 → 行首禁则字符」这一对若不管，`：`／`，` 会被顶到行首。
///    判定看空白**两侧的非空白字符**：空白前最后一个非空白字符是行尾禁则、
///    或空白后第一个非空白字符是行首禁则时，在胶后补一个 `INF_PENALTY` 惩罚点——
///    胶的宽度/伸缩量不动（"空白处可断"这个正确行为在合法位置照旧成立）。
///
/// # 这是 **cmap 回退路径**（T-22 之后的定位）
///
/// 生产路径是 [`tokenize_items_shaped`]（吃 HarfBuzz 的整形结果）。本函数保留两个用途：
/// ① 整形器不可用/整形失败时的确定性回退（字体字节拿不到、或整形库拒收）；
/// ② 只关心"字符 → 宽度"的回归测试（`tests/kinsoku_whitespace.rs`、
///    `test_line_tokenize_items_boxes_match_tokens_and_kinsoku`）用它，不必起整形器。
///
/// 两条路径的**几何不保证逐 milli 相同**：整形路径会应用 `kern`/`liga`（D-04），
/// 而 cmap 路径给的是"逐字符 cmap 步进"。所以"改前改后逐字节相同"这条门在 D-04 之后
/// 不成立（见 `docs/dev/visual-baseline.md`）。
///
/// `measure` 返回 `None` 表示该字缺字（cmap 未覆盖）。**D-13：缺字不再跳过**——
/// 产一个 `gid = 0` 的 `.notdef` token、照常产盒子，步进取 1em（见循环里的注释）。
/// 字形号回填在 `layout/build.rs`：cmap 里没有就留在 0，渲染层据此画方框。
/// `available` 是断行带宽；超宽词的预切由 `kp::emergency_breaks` 兜底。
pub fn tokenize_items(
    text: &str,
    em: Length,
    available: Length,
    measure: &mut dyn FnMut(char) -> Option<Length>,
) -> (Vec<Item>, Vec<Token>) {
    // 带宽为 0 时 KP 会退化成"每项一行"，属于调用方的错，不该静默产出怪版面
    debug_assert!(available.milli() > 0, "断行带宽必须 > 0");
    let mut atoms: Vec<Atom> = Vec::with_capacity(text.len());
    let mut tokens: Vec<Token> = Vec::with_capacity(text.len());
    for (bidx, c) in text.char_indices() {
        if c.is_whitespace() {
            atoms.push(Atom::Space(c));
            continue;
        }
        // D-13（老板拍板）：缺字**不得静默跳过**——用户看到空位会以为软件漏字。
        // 缺字产一个 `.notdef` token（`gid = 0`）：
        // - 步进取 **1em**。`line/` 不认识字体，拿不到 gid 0 的真实 advance；
        //   CJK 字体的 `.notdef` 通例是 1000/1000 em（思源宋体实测 = 1em，
        //   `tests/notdef_box.rs::test_source_han_notdef_outline_is_a_visible_box` 钉着），
        //   而渲染层画出的方框正是按这个步进落位的。
        // - `gid` 留给 `layout/build.rs` 回填：缺字的 `glyph_for(ch)` 返回 `None`，
        //   所以它**留在 0**，PDF/光栅化按 `.notdef` 取轮廓（外框 + 叉，一定看得见）。
        //   正常字符照旧被回填成真 gid，行为不变（不含缺字时逐字段相同）。
        let adv = measure(c).unwrap_or(em);
        let idx = tokens.len();
        tokens.push(Token {
            ch: c,
            gid: 0,
            adv,
            size: em,
            x_offset: Length::ZERO,
            y_offset: Length::ZERO,
            cluster_start: bidx,
            cluster_end: bidx + c.len_utf8(),
        });
        atoms.push(Atom::Glyph(idx));
    }
    items_from_atoms(&atoms, tokens, text, em)
}

/// 走 **HarfBuzz 整形**的统一 tokenizer（ADR-0018 第 2/3/5 项，T-22 的落地点）。
///
/// 步骤与任务书一致：
/// 1. `shape_runs` 内部按 [`split_runs`](crate::shape::script::split_runs) 切 script run，
///    每个 run 用 `features.effective_for(script)` 整形（阿语强制项由此叠加）；
/// 2. 每个字形 → 一个 [`Token`]（`adv` / `x_offset` / `y_offset` 三个量分开存）；
/// 3. 每个字形带着自己所属**簇**的字节区间（连字时 token 数 < 字符数）；
/// 4. 空白仍按老逻辑：一根胶、不进整形、不成 token。
///
/// 整形失败（或整形器给不出结果）时**整段**退回 [`tokenize_items`] 的 cmap 路径：
/// 一半整形一半不回退会排成乱码，而"确定性回退"至少版面自洽。
///
/// `measure` 只在回退路径上用得到；整形路径靠字体自己的 cmap+GSUB/GPOS，
/// 不再逐字符问宽度。
pub fn tokenize_items_shaped(
    text: &str,
    em: Length,
    available: Length,
    shaper: &dyn Shaper,
    features: &ShapeFeatures,
    measure: &mut dyn FnMut(char) -> Option<Length>,
) -> (Vec<Item>, Vec<Token>) {
    debug_assert!(available.milli() > 0, "断行带宽必须 > 0");
    match shape_runs(shaper, text, em, features) {
        Ok(runs) => {
            let (atoms, tokens) = shaped_atoms(text, em, &runs);
            items_from_atoms(&atoms, tokens, text, em)
        }
        Err(_) => tokenize_items(text, em, available, measure),
    }
}

/// 整形结果 → 元素流 + token 流。
///
/// **字形顺序 = HarfBuzz 的输出顺序**（视觉序）。RTL 的 run 里这就是从右到左读的
/// 视觉逆序，而笔位是正向累加的，所以按输出序落点才正确；段落级 bidi 重排
/// （UAX #9，把多个 run 排成视觉序）是 T-41，不在本层。
fn shaped_atoms(text: &str, em: Length, runs: &[ShapedRun]) -> (Vec<Atom>, Vec<Token>) {
    let mut atoms: Vec<Atom> = Vec::new();
    let mut tokens: Vec<Token> = Vec::new();
    for run in runs {
        for (gi, glyph) in run.glyphs.iter().enumerate() {
            let Some(span) = run.cluster_of(gi) else {
                continue;
            };
            let slice = text.get(span.byte_start..span.byte_end).unwrap_or("");
            if slice.is_empty() {
                continue;
            }
            if slice.chars().all(char::is_whitespace) {
                // 空白不进 token：一个空白字符一根胶（与 cmap 路径同粒度）
                for c in slice.chars() {
                    atoms.push(Atom::Space(c));
                }
                continue;
            }
            let Some(first) = slice.chars().next() else {
                continue;
            };
            if glyph.gid == 0 {
                // `.notdef` = 该字缺字。**D-13：不再跳过**——照 cmap 路径产一个
                // `gid = 0` 的方框 token。步进用 HarfBuzz 给出的 `.notdef` advance
                // （hmtx 里 gid 0 的宽度；思源宋体实测 1em）。个别字体把 `.notdef`
                // 宽度写成 0，那就兜底 1em：0 宽的方框会叠在前一个字上，比留空更糟。
                let adv = if glyph.x_advance.milli() > 0 {
                    glyph.x_advance
                } else {
                    em
                };
                let idx = tokens.len();
                tokens.push(Token {
                    ch: first,
                    gid: 0,
                    adv,
                    size: em,
                    x_offset: glyph.x_offset,
                    y_offset: glyph.y_offset,
                    cluster_start: span.byte_start,
                    cluster_end: span.byte_end,
                });
                atoms.push(Atom::Glyph(idx));
                continue;
            }
            let idx = tokens.len();
            tokens.push(Token {
                ch: first,
                gid: glyph.gid,
                adv: glyph.x_advance,
                size: em,
                x_offset: glyph.x_offset,
                y_offset: glyph.y_offset,
                cluster_start: span.byte_start,
                cluster_end: span.byte_end,
            });
            atoms.push(Atom::Glyph(idx));
        }
    }
    (atoms, tokens)
}

/// 元素流 → KP 项序列。**禁则/中西文间距只在这里实现一次**（两条路径共用）。
///
/// 与 T-22 之前的逐字符实现逐条对齐（那段代码的注释全部保留有效）：
/// - 空白 → 一根 Glue，并把 `prev` 清空（空白两侧不叠中西文间距）；
/// - 跨空白的禁则：看空白两侧的非空白字符，非法则在胶后补零宽 `INF_PENALTY`；
/// - 相邻字形之间：禁则 → `Penalty{width: gap, INF}`，合法 → `Glue{width: gap, …}`；
/// - 段末：零宽胶 + `-INF_PENALTY`（末行据此识别 parfillskip）。
///
/// # 判定单位是**簇**，不是字形、也不是字符（T-23）
///
/// 两条不变量（`tests/cluster_kinsoku.rs` 从公开 API 独立复算）：
///
/// - **KI2（两端）**：簇→簇边界处，前簇的**末**字符不得是行尾禁则（[`Token::last_char`]），
///   后簇的**首**字符（`ch`）不得是行首禁则。用簇首判行尾 = `，` 只要与前字连成一簇
///   就绕过禁则（ADR-0018 第 3 项）。
/// - **KI1（不可分）**：同一簇的多个字形之间**绝不放可断项**。放的是
///   `Penalty{width: ZERO, cost: INF_PENALTY}`——显式"此处禁断"而不是"什么都不放"：
///   今天 `kp::legal_break` 只认 `Penalty`/`Glue`，两个相邻 `Box` 之间本来断不了，
///   但那是 `kp` 的实现细节，把它写进项流才不会在 `kp` 改动时静默开口子。
///   宽度必须是 0：附标的 `adv` 是 0，簇内插一段胶等于把 mark 推离基字。
///
/// 为什么这一条是**真 bug** 而不只是洁癖：阿语的 `لا`（lam-alef）簇在官方用例里是
/// **5 个字形 / 6 个码点**（`tests/cluster_kinsoku.rs` 实测），T-22 的"一字形一 token"
/// 让它在项流里变成 5 个相邻 `Box`。它们之间若放胶，KP 会在簇内部断行——附标被
/// 甩到下一行，而那个附标的 `Token::ch` 是**簇首**（基字），所以行首禁则检查和
/// G6 的 `g.ch` 判定**都看不见**这次违规。
///
/// # 方向（RTL）——**本层今天只对 LTR 正确，明确留给 T-41**
///
/// 本函数按 **token 流序**判定相邻关系。流序 = HarfBuzz 输出序 = **视觉序**：
/// LTR 下视觉序 == 逻辑序，禁则方向天然正确；RTL 下视觉序是逻辑**逆序**，
/// 于是"行首"（视觉左端）对应逻辑末尾，禁则方向要整体反判。要正确反判必须先有
/// **段落方向 + UAX #9 的 run 重排**（今天 `layout/` 里没有，`PageSetup` 也没有
/// 方向字段），那是 T-41。本层不假装做了：`tests/cluster_kinsoku.rs` 的
/// `test_rtl_token_order_is_visual_and_direction_is_t41` 把现状**钉住并标注**，
/// 不允许"看起来支持了 RTL 禁则"这种口径。
fn items_from_atoms(
    atoms: &[Atom],
    mut tokens: Vec<Token>,
    text: &str,
    em: Length,
) -> (Vec<Item>, Vec<Token>) {
    // T-044 接线：连续标点的步进换成挤压宽度（只改 adv，字形/文本层不动）。
    // 必须在产项之前做：`Item::Box` 的宽度与 token 的 adv 是同一条度量（两条断行路径都认它）。
    compress_punctuation_runs(atoms, &mut tokens, em);
    let mut items: Vec<Item> = Vec::with_capacity(atoms.len() * 2 + 2);
    let mut prev: Option<char> = None;
    // 空白前最后一个**产出盒子**的非空白字符：`prev` 遇空白会被清掉（空白两侧不叠
    // 中西文间距），但禁则判定需要跨过空白看到它（见 [`tokenize_items`] 第 4 条）。
    let mut prev_nonspace: Option<char> = None;
    // 上一项是空白胶：下一个产出盒子的字符要补禁则判定。
    let mut after_space = false;
    // 上一个字形的**簇区间**：与当前相同即"同一簇"，簇内禁则不作判定、也不放可断项（KI1）。
    let mut prev_span: Option<(usize, usize)> = None;

    for atom in atoms {
        if let Atom::Space(c) = *atom {
            let (width, stretch, shrink) = space_glue(c, em);
            items.push(Item::Glue {
                width,
                stretch,
                shrink,
            });
            // U+00A0 不换行空格：宽度保留（见 space_width），但此处不得断行。
            // 胶后补一个零宽 INF 惩罚点（与"空白不豁免禁则"同一机制），
            // 使 `kp::legal_break`（胶 + 其后是 Box 才可断）与惩罚值两道判据都拒绝。
            if c == '\u{00A0}' {
                items.push(Item::Penalty {
                    width: Length::ZERO,
                    cost: INF_PENALTY,
                    flagged: false,
                });
            }
            prev = None; // 空白两侧不再叠中西文间距
            prev_span = None;
            after_space = true;
            continue;
        }
        let Atom::Glyph(i) = *atom else {
            continue;
        };
        let Some(tok) = tokens.get(i) else {
            continue;
        };
        let head = tok.ch;
        // 行尾判据看**簇末**，不是簇首（KI2）
        let tail = tok.last_char(text).unwrap_or(tok.ch);
        let span = (tok.cluster_start, tok.cluster_end);
        // `cluster_start == cluster_end` 是构造错误，不能拿它当"同一簇"的证据
        let same_cluster = span.0 < span.1 && prev_span == Some(span);
        if let Some(slice) = text.get(tok.cluster_start..tok.cluster_end) {
            // `ch` 必须是簇首码点：两条 tokenizer 都从同一区间取，这条一旦破了，
            // 行首禁则就判在错的字符上（T-22 起由整形路径承接，容易漏）。
            debug_assert_eq!(
                slice.chars().next(),
                Some(tok.ch),
                "Token::ch 必须是簇首码点（cluster=[{}, {})）",
                tok.cluster_start,
                tok.cluster_end
            );
        }
        if same_cluster {
            // KI1：簇内显式禁断、零宽。禁则判定以**簇**为单位，簇内部不判。
            items.push(Item::Penalty {
                width: Length::ZERO,
                cost: INF_PENALTY,
                flagged: false,
            });
        } else if after_space {
            // 跨过空白看两侧的非空白字符：任一侧是禁则字符 → 这根空白胶后不得断行。
            // 惩罚点宽度 0（空白胶已经供了间距），只负责把断点判死。
            after_space = false;
            if let Some(p) = prev_nonspace {
                if is_tail_forbidden(p) || is_head_forbidden(head) {
                    items.push(Item::Penalty {
                        width: Length::ZERO,
                        cost: INF_PENALTY,
                        flagged: false,
                    });
                }
            }
        } else if let Some(p) = prev {
            let gap = between_gap(p, head, em);
            if is_tail_forbidden(p) || is_head_forbidden(head) {
                // 禁则：此处不得断行——行首禁则不会被顶到行首，行尾禁则不会被留在行尾
                items.push(Item::Penalty {
                    width: gap,
                    cost: INF_PENALTY,
                    flagged: false,
                });
            } else {
                items.push(Item::Glue {
                    width: gap,
                    stretch: Length::from_em_per_mille(em, 500),
                    shrink: Length::ZERO,
                });
            }
        }
        items.push(Item::Box { width: tok.adv });
        prev = Some(tail);
        prev_nonspace = Some(tail);
        prev_span = Some(span);
    }

    // 段末强制断点：末行据此识别（\parfillskip）
    items.push(Item::Glue {
        width: Length::ZERO,
        stretch: Length::ZERO,
        shrink: Length::ZERO,
    });
    items.push(Item::Penalty {
        width: Length::ZERO,
        cost: -INF_PENALTY,
        flagged: false,
    });
    (items, tokens)
}

/// 每个 `Item::Box` 对应的 token 下标（`None` = 非 Box 项）。
///
/// `Box` 与 token 同序是本模块对 layout 的契约（[`tokenize_items`] 第 1 条），
/// 所以按序数 Box 就等价于按序数 token。
fn token_at_item(items: &[Item]) -> Vec<Option<usize>> {
    let mut ti = 0usize;
    items
        .iter()
        .map(|it| match it {
            Item::Box { .. } => {
                let t = ti;
                ti += 1;
                Some(t)
            }
            _ => None,
        })
        .collect()
}

/// 断点 `at` 是否**劈簇**（KI1 的唯一判据）：它前后的两个 `Box` 属于同一个簇。
///
/// 判据只看 `Token` 的簇区间，不看字形顺序——所以对 LTR / RTL 都成立
/// （"簇内相邻"与书写方向无关）。`at` 前后任一侧没有 `Box`（段首/段末）不算劈簇。
fn break_splits_cluster(map: &[Option<usize>], tokens: &[Token], at: usize) -> bool {
    let prev_box = (0..at).rev().find_map(|j| map.get(j).copied().flatten());
    let next_box = (at..map.len()).find_map(|j| map.get(j).copied().flatten());
    let (Some(p), Some(n)) = (prev_box, next_box) else {
        return false;
    };
    let (Some(pt), Some(nt)) = (tokens.get(p), tokens.get(n)) else {
        return false;
    };
    // `cluster_start == cluster_end` 是构造错误，不能当"同一簇"的证据
    pt.cluster_start < pt.cluster_end
        && pt.cluster_start == nt.cluster_start
        && pt.cluster_end == nt.cluster_end
}

/// 找第一个"**劈簇**"的断点（KI1 的判据），返回它的**项下标**。
///
/// `layout/build.rs` 用它做 `debug_assert`：两条断行路径（KP / 兜底）都在那里汇合，
/// 判据放在**产出断点的一侧**才不会在加第三条路径时被绕过。
pub(crate) fn first_intra_cluster_break(
    items: &[Item],
    tokens: &[Token],
    breaks: &[kp::Break],
) -> Option<usize> {
    let map = token_at_item(items);
    breaks
        .iter()
        .map(|b| b.item)
        .find(|&at| break_splits_cluster(&map, tokens, at))
}

/// 去掉会**劈簇**的断点（KI1 的修复器），用于兜底断行路径。
///
/// 为什么需要它：`kp::emergency_breaks` 只看**累计宽度**，在任意项边界切，
/// 包括簇内部的 `Box`（阿语 5 字形的 `لا` 簇、任何基字+附标）。正常 KP 路径由
/// [`items_from_atoms`] 放进项流的 `INF_PENALTY` 兜住，兜底路径不看惩罚值，
/// 所以必须在**产出断点的这一侧**再修一遍。
///
/// 修法只有一种是对的：**删掉**那个断点（= 把两行并成一行），不是往前/往后挪一格。
/// 挪一格会劈开**相邻的另一个**簇或绕过 KI2 的禁则；并行的代价是"这一行超宽"，
/// 而超宽是 `page/` 已经会处理的正常输入（PRD §9.4：绝不丢内容），劈簇不是。
/// 段末强制断点（其后没有 `Box`）永远不会被删。
pub(crate) fn drop_breaks_splitting_clusters(
    items: &[Item],
    tokens: &[Token],
    breaks: Vec<kp::Break>,
) -> Vec<kp::Break> {
    let map = token_at_item(items);
    breaks
        .into_iter()
        .filter(|b| !break_splits_cluster(&map, tokens, b.item))
        .collect()
}

/// 拉丁字符的近似宽度（无真实字体度量时的占位：0.5em/字符）。
///
/// 真实现由 `font` 层提供（M1）。
const LATIN_CHAR_NUM: i32 = 1;
const LATIN_CHAR_DEN: i32 = 2;

/// 把文本切成 Knuth-Plass 能吃的项序列。
///
/// 返回 `(items, char_at)`：`char_at[i]` 是第 `i` 项起始的字符下标。
fn tokenize(text: &str, em: Length, available: Length) -> (Vec<Item>, Vec<usize>) {
    let chars: Vec<char> = text.chars().collect();
    let mut items: Vec<Item> = Vec::new();
    let mut char_at: Vec<usize> = Vec::new();
    let mut i = 0usize;

    // 相邻胶合并（TeX 会丢弃行首胶；这里在建模阶段就并掉，减少退化情况）
    let push = |items: &mut Vec<Item>, char_at: &mut Vec<usize>, it: Item, at: usize| {
        if let Item::Glue {
            width,
            stretch,
            shrink,
        } = it
        {
            if let Some(Item::Glue {
                width: pw,
                stretch: ps,
                shrink: ph,
            }) = items.last_mut()
            {
                *pw += width;
                *ps += stretch;
                *ph += shrink;
                return;
            }
        }
        items.push(it);
        char_at.push(at);
    };

    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            push(
                &mut items,
                &mut char_at,
                Item::Penalty {
                    width: Length::ZERO,
                    cost: INF_PENALTY,
                    flagged: false,
                },
                i,
            );
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            // 整段空白一次并入（相邻胶语义上等价于一根更宽的胶）。
            // 断点合法性看**空白两侧的非空白字符**：行首禁则不能被空白顶到行首，
            // 行尾禁则也不能被空白留在行尾。不合法时在胶后插一个禁止断点的惩罚——
            // 胶的宽度/伸缩量保留，只是此处不得断行。
            let start = i;
            let mut width = Length::ZERO;
            let mut non_breaking = false;
            while i < chars.len() && chars[i].is_whitespace() {
                // T-047：空白按字符分类取宽度（全角空格 1em / 半角 0.25em / 细空格 0.2em）。
                // NBSP 保留宽度但整段胶后不得断行（见 space_width 的表格）。
                width += space_width(chars[i], em);
                non_breaking |= chars[i] == '\u{00A0}';
                i += 1;
            }
            let n = (i - start) as i32;
            let prev = chars[..start]
                .iter()
                .rev()
                .copied()
                .find(|c| !c.is_whitespace());
            let next = chars.get(i).copied();
            push(
                &mut items,
                &mut char_at,
                Item::Glue {
                    width,
                    stretch: Length::from_em_per_mille(em, 500 * n),
                    shrink: Length::from_em_per_mille(em, 100 * n),
                },
                start,
            );
            let breakable = match (prev, next) {
                (Some(p), Some(nx)) => {
                    !non_breaking && !is_head_forbidden(nx) && !is_tail_forbidden(p)
                }
                _ => false,
            };
            if !breakable {
                push(
                    &mut items,
                    &mut char_at,
                    Item::Penalty {
                        width: Length::ZERO,
                        cost: INF_PENALTY,
                        flagged: false,
                    },
                    i,
                );
            }
            continue;
        }
        if is_han(c) || is_fullwidth_punct(c) {
            // 全角标点按挤压规则只占半宽（§6.3）
            let w = if is_fullwidth_punct(c) {
                Length::from_em_per_mille(em, 500)
            } else {
                em
            };
            push(&mut items, &mut char_at, Item::Box { width: w }, i);

            // 与下一字之间：允许断行则以胶（可伸 0.5em 用于两端对齐），禁则则以禁止断点
            let next = chars.get(i + 1).copied();
            let legal = match next {
                None => false,
                Some(n) => !is_head_forbidden(n) && !is_tail_forbidden(c),
            };
            if let Some(n) = next {
                let gap = between_gap(c, n, em);
                if legal {
                    push(
                        &mut items,
                        &mut char_at,
                        Item::Glue {
                            width: gap,
                            stretch: Length::from_em_per_mille(em, 500),
                            shrink: Length::ZERO,
                        },
                        i + 1,
                    );
                } else {
                    push(
                        &mut items,
                        &mut char_at,
                        Item::Penalty {
                            width: gap,
                            cost: INF_PENALTY,
                            flagged: false,
                        },
                        i + 1,
                    );
                }
            }
            i += 1;
            continue;
        }
        // 拉丁词：连续的字母/数字/西文标点视为一个不可断盒子
        let start = i;
        let mut n = 0i32;
        while i < chars.len() {
            let ch = chars[i];
            if ch.is_ascii_alphanumeric()
                || matches!(
                    ch,
                    '-' | '\'' | '’' | '(' | ')' | ',' | '.' | ';' | ':' | '!' | '?' | '"' | '/'
                )
            {
                n += LATIN_CHAR_NUM;
                i += 1;
            } else {
                break;
            }
        }
        if i == start {
            // 其他字符（如 emoji、罕见标点）：当成一个 em 宽的盒子
            push(&mut items, &mut char_at, Item::Box { width: em }, i);
            i += 1;
            continue;
        }
        // 超宽词预切：每块不超过可用宽度，块间放一个低惩罚断点（类似 CSS overflow-wrap）
        let per_char = Length::from_em_per_mille(em, 1000 / LATIN_CHAR_DEN)
            .0
            .max(1) as i64;
        // 预留一个空格的余量，避免"块宽正好等于行宽"时被后续空白顶出边界
        let usable = (available.0 as i64 - em.0 as i64 / 4).max(per_char);
        let max_chars = (usable / per_char).max(1) as usize;
        let len = i - start;
        if len <= max_chars {
            let w = Length::from_em_per_mille(em, n * 1000 / LATIN_CHAR_DEN);
            push(&mut items, &mut char_at, Item::Box { width: w }, start);
        } else {
            let mut off = 0usize;
            while off < len {
                // 禁则：硬切点也不能把行尾禁则留在行尾、或把行首禁则顶到行首。
                // 优先偏离最近的合法切点（切点多在词的内部，偏差 ≤ 几个字符）。
                let ok_cut = |t: usize| -> bool {
                    if t == 0 || t > len - off {
                        return false;
                    }
                    let last = chars[start + off + t - 1];
                    let nxt = chars.get(start + off + t).copied();
                    !is_tail_forbidden(last) && !nxt.map(is_head_forbidden).unwrap_or(false)
                };
                let want = max_chars.min(len - off);
                let take = if ok_cut(want) {
                    want
                } else {
                    // 词内找不到合法切点（极端：整段都是禁则标点）→ 吃掉整词余量。
                    // 词的右边界由 tokenizer 的禁则惩罚把关，不会把行首禁则顶到行首。
                    (1..=len - off)
                        .filter(|t| ok_cut(*t))
                        .min_by_key(|t| (t.abs_diff(want), *t))
                        .unwrap_or(len - off)
                };
                let w = Length(per_char as i32 * take as i32);
                push(
                    &mut items,
                    &mut char_at,
                    Item::Box { width: w },
                    start + off,
                );
                off += take;
                if off < len {
                    push(
                        &mut items,
                        &mut char_at,
                        Item::Penalty {
                            width: Length::ZERO,
                            cost: 100,
                            flagged: false,
                        },
                        start + off,
                    );
                }
            }
        }
    }

    // 结尾强制断点
    push(
        &mut items,
        &mut char_at,
        Item::Glue {
            width: Length::ZERO,
            stretch: Length::ZERO,
            shrink: Length::ZERO,
        },
        chars.len(),
    );
    push(
        &mut items,
        &mut char_at,
        Item::Penalty {
            width: Length::ZERO,
            cost: -INF_PENALTY,
            flagged: false,
        },
        chars.len(),
    );

    (items, char_at)
}

/// 用 Knuth-Plass 断行（替代原贪心实现）。
///
/// `tolerance_permille` 为允许的最大拉伸比（3000 ≈ TeX 宽松档）。
/// 收敛判据（非末行必须填到可用宽度 0.5% 内）在 [`kp::break_items_converged`] 里执行。
pub fn break_paragraph_with_tolerance(
    text: &str,
    available: Length,
    em: Length,
    tolerance_permille: i32,
) -> Vec<LineSpan> {
    let (items, char_at) = tokenize(text, em, available);
    let breaks = kp::break_items_converged(&items, available, tolerance_permille);
    if breaks.is_empty() {
        // 应急断行：单个不可断词宽于整行时，按字符硬切（确定性、不会死循环）
        return emergency_break(text, available, em);
    }
    let mut out = Vec::new();
    let mut from_char = 0usize;
    for (i, b) in breaks.iter().enumerate() {
        let end_char = char_at
            .get(b.item)
            .copied()
            .unwrap_or(char_at.last().copied().unwrap_or(0));
        if end_char <= from_char {
            continue;
        }
        let m = kp::line_metrics(&items, &breaks, i);
        out.push(LineSpan {
            start: from_char,
            end: end_char,
            width: m.natural,
            stretch: m.stretch,
            justified: m.realized,
            badness: b.badness,
        });
        from_char = end_char;
    }
    out
}

/// 在 `start` 之后找一个**合法**切点，最接近 `want`。
///
/// 禁则优先于行宽：先往前收（宁可这一行短），收不进去再往后放（宁可这一行超宽）。
/// 排版史上这是唯一正确的取舍——把「）」顶到行首比让一行超宽难看得多。
fn legal_cut(chars: &[char], start: usize, want: usize) -> usize {
    let n = chars.len();
    let bad = |e: usize| e < n && (is_head_forbidden(chars[e]) || is_tail_forbidden(chars[e - 1]));
    if !bad(want) {
        return want;
    }
    let mut back = want;
    while back > start + 1 && bad(back) {
        back -= 1;
    }
    if !bad(back) {
        return back;
    }
    let mut fwd = want + 1;
    while fwd < n && bad(fwd) {
        fwd += 1;
    }
    fwd // 走到文末（fwd == n）时整段收口，不再受禁则约束
}

/// 应急断行：按字符硬切（只在正常断行完全失败时使用）。
///
/// 硬切同样遵守禁则（见 [`legal_cut`]）；切点若收不进去就往后放，
/// 因此应急行的宽度可能超过版心——那是有意的取舍，不是 bug。
fn emergency_break(text: &str, available: Length, em: Length) -> Vec<LineSpan> {
    let chars: Vec<char> = text.chars().collect();
    let per = em.0.max(1);
    let per_line = (available.0 / per).max(1) as usize;
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let end = legal_cut(&chars, start, (start + per_line).min(chars.len()));
        let w = Length(per * (end - start) as i32);
        out.push(LineSpan {
            start,
            end,
            width: w,
            stretch: Length::ZERO,
            justified: w,
            badness: 10_000,
        });
        start = end;
    }
    out
}

/// 断行（默认宽容度 3.0）。
pub fn break_paragraph(text: &str, available: Length, em: Length) -> Vec<LineSpan> {
    break_paragraph_with_tolerance(text, available, em, 3000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn em10() -> Length {
        Length::from_pt(10)
    }

    #[test]
    fn test_line_kinsoku_head_all_chars() {
        for c in FORBIDDEN_HEAD.chars() {
            assert!(is_head_forbidden(c), "应视为行首禁则: {c}");
        }
        assert!(!is_head_forbidden('中'));
        assert!(!is_head_forbidden('a'));
    }

    #[test]
    fn test_line_kinsoku_tail_all_chars() {
        for c in FORBIDDEN_TAIL.chars() {
            assert!(is_tail_forbidden(c), "应视为行尾禁则: {c}");
        }
        assert!(!is_tail_forbidden('中'));
    }

    #[test]
    fn test_cjk_latin_spacing() {
        let em = em10();
        assert_eq!(
            between_gap('中', 'A', em),
            Length::from_em_per_mille(em, 250)
        );
        assert_eq!(
            between_gap('A', '中', em),
            Length::from_em_per_mille(em, 250)
        );
        assert_eq!(between_gap('中', '文', em), Length::ZERO);
        assert_eq!(between_gap('A', 'B', em), Length::ZERO);
    }

    #[test]
    fn test_punct_compress_consecutive() {
        let em = em10();
        let w = compress_consecutive(em, 4);
        assert_eq!(w[0], Length::from_em_per_mille(em, 500));
        assert_eq!(w[1], Length::from_em_per_mille(em, 250));
        let total: Length = w.iter().copied().fold(Length::ZERO, |a, b| a + b);
        assert!(total <= em, "连续标点总宽不得超过 1em");
    }

    #[test]
    fn test_line_deterministic() {
        let text = "中文排版与 Latin 混排的情形下，断行必须保持确定性，否则跨端一致性无法验证。";
        let a = break_paragraph(text, Length::from_pt(80), em10());
        let b = break_paragraph(text, Length::from_pt(80), em10());
        assert_eq!(a, b);
        assert!(!a.is_empty());
    }

    #[test]
    fn test_line_width_tolerance() {
        let text = "中文排版与 Latin 混排的情形下，断行必须保持确定性，否则跨端一致性无法验证。";
        let avail = Length::from_pt(80);
        let spans = break_paragraph(text, avail, em10());
        assert!(spans.len() >= 2);
        // 契约：**非末行**两端对齐后必须落在版心 0.5% 内（ADR-0012，容差 5‰）。
        // 末行有 \parfillskip，不参与；没有可伸量的行（超长词硬切）物理上填不满，也不参与。
        let mut checked = 0usize;
        for (i, s) in spans.iter().enumerate() {
            if i + 1 == spans.len() || s.stretch == Length::ZERO {
                continue;
            }
            assert!(
                s.justified
                    .within_ratio(avail, kp::LINE_WIDTH_TOL_PER_MILLE),
                "第 {i} 行实现宽度 {:?} 偏离版心 {:?} 超过 0.5%：{:?}",
                s.justified,
                avail,
                s
            );
            checked += 1;
        }
        assert!(checked >= 1, "样张必须至少有一条受行宽契约约束的中间行");
    }

    #[test]
    fn test_line_kinsoku_not_at_line_start() {
        // 构造一个"若贪心断行会把标点顶到行首"的文本
        let text = "这是第一句话的结尾，接下来是第二句话的内容。".repeat(3);
        for width_pt in [24, 30, 36, 42] {
            let spans = break_paragraph(&text, Length::from_pt(width_pt), em10());
            let chars: Vec<char> = text.chars().collect();
            for s in &spans {
                let first = chars[s.start];
                assert!(
                    !is_head_forbidden(first),
                    "行首出现禁则字符 {first:?}（行宽 {width_pt}pt）"
                );
            }
        }
    }

    #[test]
    fn test_line_knuth_plass_beats_greedy() {
        // 构造：贪心会在第一行留一个很松的行，KP 应把它摊平
        let text = "aaaa bb cc dddd ee f gg hhhh ii jj kk lllll m n oo ppp qq r ss ttt";
        let avail = Length::from_pt(60);
        let spans = break_paragraph(text, avail, em10());
        assert!(spans.len() >= 2);
        // 末行受 parfillskip 豁免（badness 记 10000 属预期），只看前面的行
        let worst = spans
            .iter()
            .rev()
            .skip(1)
            .map(|s| s.badness)
            .max()
            .unwrap_or(0);
        // TeX 意义上 badness=200 已相当难看；KP 在可断点充足时应明显更低
        assert!(worst < 2000, "最优断行的最大 badness 过高: {worst}");
        // 内容断言：每行都必须断在**词边界**上（下一个字符必须是空格），行尾也不许挂空格。
        // 期望值来自源文本，不来自 break_paragraph 自己；劈开英文词的 bug 会在这里被抓到。
        let chars: Vec<char> = text.chars().collect();
        for (i, s) in spans.iter().enumerate() {
            if i + 1 == spans.len() {
                break;
            }
            assert_eq!(
                chars.get(s.end).copied(),
                Some(' '),
                "第 {i} 行断点必须落在空格上（不得劈开英文词）"
            );
            assert_ne!(chars[s.end - 1], ' ', "第 {i} 行行尾不得挂空格");
        }
    }

    #[test]
    fn test_line_tokenize_items_boxes_match_tokens_and_kinsoku() {
        // T4：统一 tokenizer 的三条约定（Box↔token 一对一、空白不入 token、禁则在此落地）
        let em = Length::from_pt(10);
        // 字体度量的替身：拉丁 A 宽 0.7em，其余 1em
        let mut measure = |c: char| -> Option<Length> {
            Some(if c == 'A' {
                Length::from_milli(7_000)
            } else {
                em
            })
        };
        let (items, tokens) = tokenize_items("中A，文 x", em, Length::from_pt(40), &mut measure);

        // 1) 每个 token 恰好一个 Box，且顺序一致（layout 靠这条把断点映射回字形）
        let boxes: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, it)| matches!(it, Item::Box { .. }))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(boxes.len(), tokens.len(), "Box 数必须等于 token 数");
        assert_eq!(
            tokens.iter().map(|t| t.ch).collect::<String>(),
            "中A，文x",
            "空白不得成为 token（它只贡献胶）"
        );
        assert_eq!(
            tokens[1].adv,
            Length::from_milli(7_000),
            "步进必须来自 measure"
        );
        assert_eq!(tokens[0].gid, 0, "字形号由调用方回填");

        // 2) 中西文之间插 0.25em 胶（between_gap 落地）
        let between = items[boxes[1] - 1];
        assert!(
            matches!(between, Item::Glue { width, .. } if width == Length::from_milli(2_500)),
            "「中」与「A」之间必须是 0.25em 胶：{between:?}"
        );

        // 3) 行首禁则字符前必须是禁止断点的惩罚（「，」不会被顶到行首）
        let before_comma = items[boxes[2] - 1];
        assert!(
            matches!(before_comma, Item::Penalty { cost, .. } if cost >= INF_PENALTY),
            "「，」之前必须是禁断惩罚点：{before_comma:?}"
        );

        // 4) 行尾禁则字符后必须是禁止断点的惩罚（「（」不会留在行尾）
        let (items2, tokens2) = tokenize_items("中（文", em, Length::from_pt(40), &mut measure);
        assert_eq!(tokens2.len(), 3, "三个可见字");
        let boxes2: Vec<usize> = items2
            .iter()
            .enumerate()
            .filter(|(_, it)| matches!(it, Item::Box { .. }))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(boxes2.len(), 3, "Box 数必须等于 token 数");
        let after_paren = items2[boxes2[1] + 1];
        assert!(
            matches!(after_paren, Item::Penalty { cost, .. } if cost >= INF_PENALTY),
            "「（」之后必须是禁断惩罚点：{after_paren:?}"
        );
        // 段末强制断点：末项是 -INF 惩罚点（末行据此识别 parfillskip）
        assert!(
            matches!(items2.last(), Some(Item::Penalty { cost, .. }) if *cost <= -INF_PENALTY),
            "必须以段末强制断点收尾"
        );
    }

    #[test]
    fn test_line_emergency_break_overlong_word() {
        // 单个超长词必须至少产出一行（不得死循环或返回空）
        let text = "supercalifragilisticexpialidocious";
        let spans = break_paragraph(text, Length::from_pt(10), em10());
        assert!(!spans.is_empty());
        assert_eq!(spans.last().unwrap().end, text.chars().count());
    }

    /// 造一个词的 token 序列：`(簇首字符, 簇区间, adv_milli)`。
    fn toks(text: &str, spec: &[(char, (usize, usize), i32)]) -> Vec<Token> {
        let _ = text;
        spec.iter()
            .map(|&(ch, (s, e), adv)| Token {
                ch,
                gid: 1,
                adv: Length::from_milli(adv),
                size: em10(),
                x_offset: Length::ZERO,
                y_offset: Length::ZERO,
                cluster_start: s,
                cluster_end: e,
            })
            .collect()
    }

    /// KI1 的**修复器**：兜底断行（`kp::emergency_breaks`）会劈簇，修完必须不劈。
    ///
    /// 这条测试里有**负控制**：先证明 `emergency_breaks` 的原始输出**真的会**劈簇
    /// （否则"修完不劈"可能只是因为原始输出根本不劈，测试就成了空转）。
    #[test]
    fn test_line_emergency_break_repair_does_not_split_cluster() {
        // 一个簇覆盖 `中，` 两个码点、两个字形（基字 + 附标/连字部件的形状）
        let text = "中，";
        let tokens = toks(text, &[('中', (0, 6), 10_000), ('中', (0, 6), 10_000)]);
        let atoms = [Atom::Glyph(0), Atom::Glyph(1)];
        let (items, tokens) = items_from_atoms(&atoms, tokens, text, em10());
        assert_eq!(
            items.len(),
            5,
            "项流必须是 Box / 簇内禁断 / Box / 段末胶 / 段末惩罚：{items:?}"
        );

        // 负控制：兜底断行只看累计宽度，1em 行宽下**真的**切在簇内部（item 2）
        let raw = kp::emergency_breaks(&items, Length::from_milli(10_000));
        assert_eq!(
            first_intra_cluster_break(&items, &tokens, &raw),
            Some(2),
            "负控制失败：兜底断行必须能劈簇（item 2 = 簇内第二个字形之前），否则本测试没有证据"
        );

        // 修复后：只剩段末强制断点，簇不再被劈
        let repaired = drop_breaks_splitting_clusters(&items, &tokens, raw);
        assert_eq!(
            repaired.iter().map(|b| b.item).collect::<Vec<_>>(),
            vec![4usize],
            "劈簇的 item 2 必须被删掉，段末断点（item 4）必须保留"
        );
        assert_eq!(
            first_intra_cluster_break(&items, &tokens, &repaired),
            None,
            "修复后不许再有劈簇断点"
        );
    }

    /// 修复器**只删**劈簇的断点，合法的簇间断点一个都不许动。
    #[test]
    fn test_line_emergency_break_repair_keeps_legal_breaks() {
        // 簇 0 = `中`（1 字形）；簇 1 = `中，`（2 字形）
        let text = "中中，";
        let tokens = toks(
            text,
            &[
                ('中', (0, 3), 10_000),
                ('中', (3, 9), 10_000),
                ('中', (3, 9), 10_000),
            ],
        );
        let atoms = [Atom::Glyph(0), Atom::Glyph(1), Atom::Glyph(2)];
        let (items, tokens) = items_from_atoms(&atoms, tokens, text, em10());
        // 项流：簇间胶在两个簇之间（合法断点），簇内禁断在 item 3
        assert!(
            matches!(items[1], Item::Glue { .. }),
            "簇间必须是胶（可断）：{items:?}"
        );
        assert!(
            matches!(items[3], Item::Penalty { width, cost, .. }
                if width == Length::ZERO && cost >= INF_PENALTY),
            "簇内必须是零宽 INF 惩罚点：{items:?}"
        );

        let raw = kp::emergency_breaks(&items, Length::from_milli(10_000));
        assert_eq!(
            raw.iter().map(|b| b.item).collect::<Vec<_>>(),
            vec![2usize, 4, 6],
            "兜底断行在 1em 行宽下的原始输出（item 4 就是簇内那个劈点）"
        );
        let repaired = drop_breaks_splitting_clusters(&items, &tokens, raw);
        assert_eq!(
            repaired.iter().map(|b| b.item).collect::<Vec<_>>(),
            vec![2usize, 6],
            "只许删掉劈簇的 item 4；簇间断点 item 2 与段末 item 6 必须原样保留"
        );
        assert_eq!(first_intra_cluster_break(&items, &tokens, &repaired), None);
    }

    /// 禁则的两端：**行尾看簇末**（不是簇首），行首看簇首。
    ///
    /// 合成用例（真字体造不出来，见 `tests/cluster_kinsoku.rs` 的 `MockShaper` 文档）：
    /// 一个连字式的簇覆盖 `文`+`（`，簇首 `文` 不忌行尾、簇末 `（` 忌行尾。
    #[test]
    fn test_line_items_kinsoku_uses_cluster_both_ends() {
        let text = "文（中";
        let tokens = toks(text, &[('文', (0, 6), 10_000), ('中', (6, 9), 10_000)]);
        let atoms = [Atom::Glyph(0), Atom::Glyph(1)];
        let (items, tokens) = items_from_atoms(&atoms, tokens, text, em10());

        // 判据差异先钉住：按簇首判放行，按簇末判拦住
        assert!(!is_tail_forbidden(tokens[0].ch), "簇首 `文` 不是行尾禁则");
        assert_eq!(
            tokens[0].last_char(text),
            Some('（'),
            "簇末字符必须从簇区间取到"
        );
        assert!(
            is_tail_forbidden('（'),
            "簇末 `（` 是行尾禁则 → 簇后不得断行"
        );
        assert!(
            matches!(items[1], Item::Penalty { cost, .. } if cost >= INF_PENALTY),
            "簇末是行尾禁则 → 项流里必须是 INF 惩罚点：{items:?}"
        );

        // 行首一侧同样按簇首判：`，` 开头的簇之前必须是 INF 惩罚点
        let text2 = "中，文";
        let tokens2 = toks(text2, &[('中', (0, 3), 10_000), ('，', (3, 6), 10_000)]);
        let atoms2 = [Atom::Glyph(0), Atom::Glyph(1)];
        let (items2, _) = items_from_atoms(&atoms2, tokens2, text2, em10());
        assert!(
            matches!(items2[1], Item::Penalty { cost, .. } if cost >= INF_PENALTY),
            "簇首是行首禁则 `，` → 它之前必须是 INF 惩罚点：{items2:?}"
        );
    }
}
