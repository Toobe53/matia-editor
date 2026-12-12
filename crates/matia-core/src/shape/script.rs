// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 文本 run 的 **script / direction 推断**（T-25；ADR-0018 第 5 项的前置）。
//!
//! 整形引擎要求每次调用只给**一段同一书写系统、同一方向**的文本：它按 script 选 OpenType
//! shaper（阿拉伯文的 init/medi/fina 连写规则只在 `arab` shaper 里），按 direction 决定
//! 输出顺序（RTL 的 `cluster` 是逆序的）。所以"把一段混排文本交给整形引擎"之前，
//! 必须先切成 run —— 这就是本模块唯一的职责。
//!
//! # 1. 为什么自己写，不引 `unicode-bidi`
//!
//! | 需要 | `unicode-bidi` 给 | 本模块给 |
//! |---|---|---|
//! | 一段文本按 script 切 run | 不直接给（它做的是 bidi **重排**） | [`split_runs`] |
//! | 每个 run 的**基础方向** | 给（UBA 的段落级 P2/P3） | 按 script 判定（见下） |
//! | 行内 LTR/RTL **混排重排**（UBA 的 L1/L2） | 给 | **不做**（那是 `line/`/`render/` 的事） |
//!
//! UBA（Unicode 双向算法）做的是"给一串已经是字形的对象定视觉顺序"，要在**断行之后**做；
//! 而断行要吃掉形后的 advance。二者顺序相反：先有 run/direction 才能整形，整形完才能断行。
//! 所以这里做的是 UAX #24（script run）的最小实现，**不是** UBA 的替代品。
//!
//! 真要做行内混排重排时再引 `unicode-bidi`，届时它消费的是本模块产出的 run 序列，
//! 两层不冲突（本模块的 `start`/`end` 是字节区间，正好是它的输入单位）。
//!
//! # 2. 为什么是**字节**下标，不是字符下标
//!
//! ADR-0018 第 3 项已定：整形引擎的 `cluster` 是 **UTF-8 字节**索引。本模块的
//! [`TextRun::start`]/[`TextRun::end`] 因此也用字节 —— 两者同一坐标系，`line/` 拿
//! `&text[run.start..run.end]` 直接切，不需要任何换算，也就没有"换了坐标系忘改一处"的
//! 经典缺陷（T-23 的禁则映射依赖的就是这个）。
//!
//! # 3. 一个 run 是怎么长出来的（[`split_runs`] 的全部规则）
//!
//! 1. 逐码点分类（[`Script::of_char`]）：空白/数字/标点/组合附标 = [`Script::Common`]；
//! 2. `Common` 字符**不独立成段**，它归属相邻的强 script —— 段首的 `Common` 归后面的强
//!    script，段中/段尾的 `Common` 归前面的强 script（这就是 `中文 AV 混排` 切出
//!    `["中文 ", "AV ", "混排"]` 而不是 5 段的原因）；
//! 3. 强 script 变化处切一刀，**切点在变化字符自己身上**（空格不进下一段）；
//! 4. 整段都是 `Common`（`"2026 年"`去掉汉字这种）→ 一个 `Common` run，方向 LTR；
//! 5. 空文本 → 0 个 run（不是 1 个空 run：调用方不必特判"空 run 要不要整形"）。
//!
//! 覆盖范围（诚实清单）：Latin / Han / Arabic / Hebrew 逐个识别，其余文字落
//! [`Script::Other`]（不猜，交给整形库自己 guess）。**已知边界**：希伯来之外的 RTL 文字
//! （叙利亚文 Thaana 等）落在 `Other` 里会被当成 LTR —— 这条在 [`Script::direction`]
//! 的文档里注明，接入 UBA 时按 UAX #24 的完整表替换 [`Script::of_char`] 即可，
//! 上层（`features` / `line/`）不用改。
//!
//! # 4. 定点纪律（R1）
//!
//! 本文件不出现二进制浮点：分类是整数区间比较，方向是枚举，run 边界是 `usize` 字节下标。
//! 这不只是为了过 R1 —— script 推断一旦掺进浮点，同一段文本在不同端就可能切出不同 run，
//! 而 run 边界变了，整形结果、缓存键、断点全都跟着变（ADR-0002 的同输入同输出直接失守）。

use harfrust::Direction as ShaperDirection;

/// 书写系统（ISO 15924 的**最小子集**）。
///
/// 不是完备表：完备表在 `unicode-properties`/ICU 里，本项目只需要"会影响整形结果"的
/// 那几个区分。`#[non_exhaustive]` 是为了以后加变体不算破坏性变更。
///
/// # Examples
///
/// ```
/// use matia_core::shape::script::Script;
///
/// assert_eq!(Script::of_char('A'), Script::Latin);
/// assert_eq!(Script::of_char('中'), Script::Han);
/// assert_eq!(Script::of_char('\u{0633}'), Script::Arabic);
/// assert_eq!(Script::of_char('7'), Script::Common);
/// assert_eq!(Script::of_char('。'), Script::Common);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Script {
    /// 拉丁（`A-Z` / `a-z` / 拉丁扩展 / 全角拉丁 / `ff` `fi` 连字呈现形）
    Latin,
    /// 汉字（URO / 扩展 A / 兼容汉字 / 扩展 B 起）
    Han,
    /// 阿拉伯文（含补充、扩展 A、两个呈现形区）
    Arabic,
    /// 希伯来文（RTL 的第二个代表：避免"RTL 只有阿语"这种只在一种文字上验过的结论）
    Hebrew,
    /// 没有自成 script 的字符：空白、数字、标点、符号、组合附标（Unicode 的 Common/Inherited）
    Common,
    /// 本模块不逐个识别的其它文字（西里尔 / 希腊 / 泰 / 天城 / 假名…）
    Other,
}

impl Script {
    /// 单个码点的 script 归属。
    ///
    /// 判定顺序是**先 Common 后强 script**：阿拉伯文的元音符号（`U+064B..=U+065F`）落在
    /// 阿拉伯文区块内部，但它们按 UCD 是 Inherited（随基字），必须当 `Common` 继承，
    /// 否则一个附标就能凭空切出一个 run。
    #[must_use]
    pub fn of_char(c: char) -> Script {
        let cp = c as u32;
        if is_common(cp) {
            return Script::Common;
        }
        if is_han(cp) {
            return Script::Han;
        }
        if is_arabic(cp) {
            return Script::Arabic;
        }
        if is_hebrew(cp) {
            return Script::Hebrew;
        }
        if is_latin(cp) {
            return Script::Latin;
        }
        Script::Other
    }

    /// 整段文本的**主** script：按字节数占优的强 script，平手取 [`Script::of_char`] 分类表里靠前的。
    ///
    /// 用途是段落级决策（"这段该用哪套默认特性"），**不是**切 run —— 切 run 一律走
    /// [`split_runs`]。没有强字符时返回 [`Script::Common`]。
    ///
    /// # Examples
    ///
    /// ```
    /// use matia_core::shape::script::Script;
    ///
    /// assert_eq!(Script::from_text("中文字"), Script::Han);
    /// assert_eq!(Script::from_text("hello"), Script::Latin);
    /// assert_eq!(Script::from_text("12.3%。"), Script::Common);
    /// assert_eq!(Script::from_text(""), Script::Common);
    /// ```
    #[must_use]
    pub fn from_text(text: &str) -> Script {
        // 固定顺序的候选表：遍历顺序决定平手时的胜者，因此**可复现**。
        const ORDER: [Script; 5] = [
            Script::Latin,
            Script::Han,
            Script::Arabic,
            Script::Hebrew,
            Script::Other,
        ];
        let mut counts = [0usize; 5];
        for ch in text.chars() {
            let s = Script::of_char(ch);
            if s == Script::Common {
                continue;
            }
            if let Some(i) = ORDER.iter().position(|k| *k == s) {
                counts[i] += ch.len_utf8();
            }
        }
        let mut best = Script::Common;
        let mut best_n = 0usize;
        for (i, kind) in ORDER.iter().enumerate() {
            if counts[i] > best_n {
                best_n = counts[i];
                best = *kind;
            }
        }
        best
    }

    /// 该 script 的**基础**书写方向。
    ///
    /// 注意这是"基础方向"，不是 UBA 的行内解析结果：一段阿语夹几个西文数字，
    /// 基础方向仍是 RTL。按需破例是 UBA（`unicode-bidi`）的职责，不在本模块。
    ///
    /// **已知边界**：`Other` 里混着 RTL 文字（叙利亚文、Thaana、N'Ko…），一律按 LTR 处理；
    /// 要正确处理就得引入完整 script 表 + UBA，属于后续任务。
    #[must_use]
    pub fn direction(self) -> Direction {
        match self {
            Script::Arabic | Script::Hebrew => Direction::Rtl,
            _ => Direction::Ltr,
        }
    }

    /// 映射到整形库的 script 值。`Other` 返回 `None`：不猜，让整形库自己按文本判定。
    #[must_use]
    pub fn shaper_script(self) -> Option<harfrust::Script> {
        match self {
            Script::Latin => Some(harfrust::Script::LATIN),
            Script::Han => Some(harfrust::Script::HAN),
            Script::Arabic => Some(harfrust::Script::ARABIC),
            Script::Hebrew => Some(harfrust::Script::HEBREW),
            Script::Common => Some(harfrust::Script::COMMON),
            Script::Other => None,
        }
    }

    /// ISO 15924 的 4 字母码（`Common` 用 Unicode 的 `Zyyy`，`Other` 用 `Zzzz`）。
    ///
    /// 缓存键（T-24）要用它：script 是整形结果的输入之一，键里必须是**稳定字符串**
    /// 而不是 `enum` 的判别值（判别值是编译器内部细节，重排变体会让旧键全部失效）。
    #[must_use]
    pub fn iso15924(self) -> &'static str {
        match self {
            Script::Latin => "Latn",
            Script::Han => "Hani",
            Script::Arabic => "Arab",
            Script::Hebrew => "Hebr",
            Script::Common => "Zyyy",
            Script::Other => "Zzzz",
        }
    }
}

/// 横排书写方向（竖排不在本模块：`vert/vrt2` 是字体特性，不是文本方向推断）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// 从左到右
    Ltr,
    /// 从右到左
    Rtl,
}

impl Direction {
    /// 是否 RTL。
    #[must_use]
    pub fn is_rtl(self) -> bool {
        matches!(self, Direction::Rtl)
    }

    /// 映射到整形库的方向值。
    #[must_use]
    pub fn shaper_direction(self) -> ShaperDirection {
        match self {
            Direction::Ltr => ShaperDirection::LeftToRight,
            Direction::Rtl => ShaperDirection::RightToLeft,
        }
    }
}

/// 一个 script run：**同一书写系统、同一方向**的一段连续字节区间。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextRun {
    /// 起点（UTF-8 字节下标，含）
    pub start: usize,
    /// 终点（UTF-8 字节下标，不含）
    pub end: usize,
    /// 该 run 的书写系统
    pub script: Script,
    /// 该 run 的书写方向（由 [`Script::direction`] 推出）
    pub direction: Direction,
}

impl TextRun {
    /// 构造一个 run（方向由 script 推出，不单独传：两者不一致必然是 bug）。
    #[must_use]
    pub fn new(start: usize, end: usize, script: Script) -> Self {
        TextRun {
            start,
            end,
            script,
            direction: script.direction(),
        }
    }

    /// 从源文本切出本 run 的字节区间。越界返回空串，**不 panic**（H1）。
    ///
    /// # Examples
    ///
    /// ```
    /// use matia_core::shape::script::split_runs;
    ///
    /// let text = "中文 AV 混排";
    /// let runs = split_runs(text);
    /// assert_eq!(runs[1].of(text), "AV ");
    /// ```
    #[must_use]
    pub fn of<'a>(&self, text: &'a str) -> &'a str {
        text.get(self.start..self.end).unwrap_or("")
    }
}

/// 把一段文本切成 script run（见模块文档 §3 的规则，逐条对上）。
///
/// 返回的区间**首尾相接、覆盖全文**（`runs[0].start == 0`、`runs[i].end == runs[i+1].start`、
/// `runs[last].end == text.len()`），空文本返回空 `Vec`。
///
/// # Examples
///
/// ```
/// use matia_core::shape::script::{split_runs, Direction, Script};
///
/// let text = "中文 AV 混排";
/// let runs = split_runs(text);
/// assert_eq!(runs.len(), 3);
/// assert_eq!(runs[0].script, Script::Han);
/// assert_eq!(runs[1].script, Script::Latin);
/// assert_eq!(runs[2].script, Script::Han);
/// assert_eq!(runs[0].direction, Direction::Ltr);
/// ```
#[must_use]
pub fn split_runs(text: &str) -> Vec<TextRun> {
    let mut runs: Vec<TextRun> = Vec::new();
    let mut start = 0usize;
    // None = 还没遇到强 script（此前全是 Common，归属待定）
    let mut kind: Option<Script> = None;
    for (idx, ch) in text.char_indices() {
        let s = Script::of_char(ch);
        if s == Script::Common {
            continue;
        }
        match kind {
            None => kind = Some(s),
            Some(cur) if cur != s => {
                // 切点在变化字符自己身上：它属于**下一**段，前面的空格留在当前段
                runs.push(TextRun::new(start, idx, cur));
                start = idx;
                kind = Some(s);
            }
            Some(_) => {}
        }
    }
    match kind {
        Some(cur) => runs.push(TextRun::new(start, text.len(), cur)),
        None if !text.is_empty() => {
            // 整段无强字符（纯数字/标点）：一个 Common run，LTR
            runs.push(TextRun::new(0, text.len(), Script::Common));
        }
        None => {}
    }
    runs
}

// ------------------------------------------------------------------ 分类表（整数区间）

/// ASCII 字母以外的一切 ASCII 都是 Common（空白/控制/数字/标点）。
const fn is_ascii_common(cp: u32) -> bool {
    let upper = cp >= 0x41 && cp <= 0x5A;
    let lower = cp >= 0x61 && cp <= 0x7A;
    !(upper || lower)
}

/// Common / Inherited：不承载 script 的字符，按相邻强 script 继承。
#[allow(clippy::manual_range_contains)]
fn is_common(cp: u32) -> bool {
    if cp < 0x80 {
        return is_ascii_common(cp);
    }
    (0x0080..=0x00BF).contains(&cp)          // C1 控制 + 拉丁补充的符号/标点
        || cp == 0x00D7                       // ×（Sm，不是拉丁字母）
        || cp == 0x00F7                       // ÷（Sm）
        || (0x02B0..=0x02FF).contains(&cp)    // 修饰字母/间隔符（^ ` ~ ¨ 等）
        || (0x0300..=0x036F).contains(&cp)    // 组合附加符号（café 的 ́ 走这里 → 继承拉丁）
        || (0x0483..=0x0489).contains(&cp)
        || (0x0610..=0x061A).contains(&cp)    // 阿语附标（Inherited）
        || (0x064B..=0x065F).contains(&cp)    // 阿语元音符号（Inherited）
        || cp == 0x0670
        || (0x06D6..=0x06ED).contains(&cp)    // 阿语附标/小标
        || (0x2000..=0x206F).contains(&cp)    // 常用标点（含 U+200B..U+200F、U+2028/U+2029）
        || (0x20A0..=0x20CF).contains(&cp)    // 货币符号（¥ € 等）
        || (0x2100..=0x214F).contains(&cp)    // 类字母符号（№ ™ ℃）
        || (0x2190..=0x22FF).contains(&cp)    // 箭头 / 数学运算符
        || (0x2460..=0x24FF).contains(&cp)    // 带圈数字
        || (0x2500..=0x257F).contains(&cp)    // 制表符
        || (0x25A0..=0x25FF).contains(&cp)    // 几何图形
        || (0x2600..=0x27BF).contains(&cp)    // 杂项符号 / 装饰符号
        || (0x2B00..=0x2BFF).contains(&cp)
        || (0x2E00..=0x2E7F).contains(&cp)    // 补充标点
        || (0x3000..=0x303F).contains(&cp)    // CJK 标点（、。《》「」）
        || (0xFE00..=0xFE0F).contains(&cp)    // 变体选择符
        || (0xFE20..=0xFE2F).contains(&cp)    // 组合用半形标记
        || (0xFE30..=0xFE4F).contains(&cp)    // CJK 兼容形（竖排标点）
        || (0xFF00..=0xFF20).contains(&cp)    // 全角符号 + 全角数字（FF21 起才是字母）
        || (0xFF3B..=0xFF40).contains(&cp)
        || (0xFF5B..=0xFF65).contains(&cp)
        || (0xFFE0..=0xFFEE).contains(&cp)
        || (0x1F000..=0x1FAFF).contains(&cp) // emoji / 图形符号（跟着相邻文字走，不另起 run）
}

fn is_han(cp: u32) -> bool {
    (0x3400..=0x4DBF).contains(&cp)          // 扩展 A
        || (0x4E00..=0x9FFF).contains(&cp)   // URO
        || (0xF900..=0xFAFF).contains(&cp)   // 兼容汉字
        || (0x20000..=0x2EBEF).contains(&cp) // 扩展 B..F
        || (0x30000..=0x323AF).contains(&cp) // 扩展 G/H
}

fn is_arabic(cp: u32) -> bool {
    (0x0600..=0x06FF).contains(&cp)          // Arabic
        || (0x0750..=0x077F).contains(&cp)   // Arabic Supplement
        || (0x08A0..=0x08FF).contains(&cp)   // Arabic Extended-A
        || (0xFB50..=0xFDFF).contains(&cp)   // 呈现形 A
        || (0xFE70..=0xFEFF).contains(&cp) // 呈现形 B
}

fn is_hebrew(cp: u32) -> bool {
    (0x0590..=0x05FF).contains(&cp) || (0xFB1D..=0xFB4F).contains(&cp)
}

fn is_latin(cp: u32) -> bool {
    (0x0041..=0x005A).contains(&cp)          // ASCII A-Z
        || (0x0061..=0x007A).contains(&cp)   // ASCII a-z
        || (0x00C0..=0x00D6).contains(&cp)   // À..Ö（× 已在 Common 截住）
        || (0x00D8..=0x00F6).contains(&cp)   // Ø..ö（÷ 已在 Common 截住）
        || (0x00F8..=0x02AF).contains(&cp)   // ø..IPA 扩展
        || (0x1D00..=0x1D7F).contains(&cp)   // 音标扩展
        || (0x1E00..=0x1EFF).contains(&cp)   // 拉丁扩展附加
        || (0x2C60..=0x2C7F).contains(&cp)   // 拉丁扩展 C
        || (0xA720..=0xA7FF).contains(&cp)   // 拉丁扩展 D
        || (0xFB00..=0xFB06).contains(&cp)   // ff / fi / fl 连字呈现形
        || (0xFF21..=0xFF3A).contains(&cp)   // 全角 A-Z
        || (0xFF41..=0xFF5A).contains(&cp) // 全角 a-z
}
