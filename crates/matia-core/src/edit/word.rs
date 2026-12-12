// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 双击选词的"可选单元"分类器（编辑层规格 `docs/dev/editing-layer-spec.md` §3.6，任务 T-E4）。
//!
//! # 裁定：中文/日文按"一个字"；拉丁/数字按连续段；标点与空白各自成段（D-20）
//!
//! 三条理由（规格原文，写进代码免得后人又去引分词词典）：
//!
//! 1. UAX #29 的 word boundary 会把**整段连续汉字**当成一个词（`unicode-segmentation`
//!    亦然），双击选中一整段 40 字的中文在编辑器里是**不可用**的行为；
//! 2. 真·词语级需要分词词典（新依赖 + 词表体积 + 歧义规则），`deny.toml` 白名单与
//!    "零配置"宗旨都不接受，本期不做（规格 §6.5 N-2）；
//! 3. 一个字一选与"iOS/Android 中文输入法的默认双击行为"一致（用户预期成本最低）。
//!
//! # 单元规则（规格 §3.6 的机器判据）
//!
//! | 类别 | 单元 |
//! |---|---|
//! | [`WordClass::Han`] / [`WordClass::Kana`] | 恒为**一个字符**（`c.len_utf8()` 字节） |
//! | [`WordClass::LatinDigit`] | 同类连续段；段**内部**允许 `'` 与 `-`（`don't` / `e-mail` 不被切开） |
//! | [`WordClass::Punct`] / [`WordClass::Space`] / [`WordClass::Other`] | 同类连续段 |
//! | 跨类别 | 必断 |
//!
//! `'` / `-` 在 [`word_class`]（无上下文的纯分类）里是 [`WordClass::Punct`]；只有在
//! [`word_span_at`] 里**两侧都是拉丁/数字**时才升级为拉丁段的一部分（见
//! [`effective_class`]）。所以 `-x` 的前导 `-`、`a - b` 两侧带空格的 `-` 都不会
//! 把相邻单元粘起来。
//!
//! # 为什么不用 `unicode-segmentation`
//!
//! 它不是现成依赖（新增依赖违反规格 §3.6 第 2 条的精神），而且即使引入，它给的也是
//! "词"而不是本规格裁定的"字/连续段"——两者语义不同，不能拿库顶替裁决。
//! 因此分类表是**手写区间**：只覆盖中英日排版实际用到的区段，表外字符落
//! [`WordClass::Other`]（截断但不 panic），不假装完整实现 UAX #29。
//!
//! # 已知边界（本轮不做，不是 bug）
//!
//! - 不做**字素簇**切分：`e` + 组合重音（`U+0301`）会被切成两个单元（基字一个、
//!   组合符号一个）。规格只要求"簇内任意字节先吸附到字符边界"，组合符号的归类
//!   属于 `Other`，双击它只选中它自己。真要做需要 UAX #29 的字素簇表（新依赖）。
//! - 中文标点分类是区间近似：`U+3001..U+303F`、`U+FE10..`、`U+FF01..` 等中文/全角
//!   标点区段全覆盖；表外符号落 `Other`（仍可选，只是一个字符一段）。
//!
//! # 纪律
//!
//! 纯函数、整数运算、无 IO、无 UI、无 `unwrap`（H1：core 非测试代码不得 panic）。

use std::ops::Range;

/// 双击单元的分类（规格 §3.6）。
///
/// 它只描述**单字符**的类别；`'` / `-` 在拉丁段内部的升级是 [`word_span_at`] 的
/// 上下文规则，不在本枚举里表达（否则 `word_class('\'')` 就没有确定的答案了）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordClass {
    /// 汉字（含 CJK 部首补充、扩展 A–H、兼容表意文字、`々`/`〇`）。
    ///
    /// 单元恒为一个字符——**不按词**（D-20）。
    Han,
    /// 日文假名（平假名、片假名、半角片假名、假名补充）。
    ///
    /// 单元恒为一个字符。
    Kana,
    /// 拉丁字母 / 数字（含全角字母数字；也覆盖希腊、西里尔等 `is_alphanumeric`
    /// 的非汉字/假名字母，这样 `café` 不会在 `é` 处被切开）。
    ///
    /// 单元为同类连续段，内部允许 `'` / `-`。
    LatinDigit,
    /// 标点（ASCII 标点 + 中文/全角标点 + 通用标点区段）。
    ///
    /// 单元为同类连续段。
    Punct,
    /// 空白（Unicode `White_Space`，含全角空格 `U+3000`）。
    ///
    /// 单元为同类连续段。
    Space,
    /// 其他（符号、Emoji、组合记号、未覆盖区段）。
    ///
    /// 单元为同类连续段；归类是近似的，但不会 panic、不会越界。
    Other,
}

/// **无上下文**的字符分类（规格 §3.6 的分类器）。
///
/// 纯函数：同一字符永远给出同一类别；`'` / `-` 恒为 [`WordClass::Punct`]（它们被
/// 并入拉丁段只在 [`word_span_at`] 里按两侧字符决定）。顺序很重要：汉字/假名必须先
/// 于 `is_alphanumeric` 判定（CJK 表意文字也是 `Alphabetic`），全角空格必须先于
/// 标点判定（它是空白），全角数字必须先于标点（`FF10..=FF19` 是数字）。
pub fn word_class(c: char) -> WordClass {
    if is_han(c) {
        WordClass::Han
    } else if is_kana(c) {
        WordClass::Kana
    } else if c.is_whitespace() {
        WordClass::Space
    } else if c.is_alphanumeric() {
        WordClass::LatinDigit
    } else if is_punct(c) {
        WordClass::Punct
    } else {
        WordClass::Other
    }
}

/// 双击扩展：返回 `byte` 所在"可选单元"的字节区间（规格 §3.6）。
///
/// # 规则
///
/// - 汉字/假名：该字符本身（`char_indices` 的一个单元）；
/// - 其余类别：同类连续段，`LatinDigit` 段内部允许 `'` / `-`；
/// - **簇内任意字节先吸附到字符起点**（与 hit_test 的"簇"同源，规格 §2.3）：传入
///   非 UTF-8 字符边界的字节不会报错，而是落到包含它的那个字符的起点；
/// - `byte == text.len()`：吸附到**最后一个字符**的单元起点（双击在行末/块末时仍能
///   选中最后一个单元，而不是返回 `None`）；
/// - `byte > text.len()` 或空串：`None`（非法输入，不猜）。
///
/// 返回区间两端都是 `text` 的合法 UTF-8 字符边界，且 `start < end`。
pub fn word_span_at(text: &str, byte: usize) -> Option<Range<usize>> {
    if text.is_empty() || byte > text.len() {
        return None;
    }
    // 1) 簇内任意字节 → 字符起点（规格 §3.6 最后一句）。
    let mut at = byte;
    if at == text.len() {
        // 行末/块末：吸附到最后一个字符（而非返回 None）。
        at = previous_char_start(text, at)?.0;
    } else {
        while at > 0 && !text.is_char_boundary(at) {
            at -= 1;
        }
    }
    let ch = text[at..].chars().next()?;
    let class = effective_class(text, at, ch);

    // 2) 汉字/假名：单元恒为一个字符，不做同类合并。
    if matches!(class, WordClass::Han | WordClass::Kana) {
        return Some(at..at + ch.len_utf8());
    }

    // 3) 其余类别：向左、向右扩展到同类连续段。
    let mut start = at;
    while let Some((prev_at, prev_ch)) = previous_char_start(text, start) {
        if joins_unit(text, prev_at, prev_ch, class) {
            start = prev_at;
        } else {
            break;
        }
    }
    let mut end = at + ch.len_utf8();
    while let Some(next_ch) = text[end..].chars().next() {
        if joins_unit(text, end, next_ch, class) {
            end += next_ch.len_utf8();
        } else {
            break;
        }
    }
    Some(start..end)
}

/// `at` 处字符的**上下文分类**：`'` / `-` 两侧都是拉丁/数字时升级为
/// [`WordClass::LatinDigit`]（`don't` / `e-mail` 不被切开），否则保持
/// [`WordClass::Punct`]（`a - b` 的 `-`、`-x` 的前导 `-` 都不并入）。
fn effective_class(text: &str, at: usize, c: char) -> WordClass {
    let base = word_class(c);
    if base == WordClass::Punct && is_latin_joiner(c) && surrounded_by_latin(text, at, c) {
        return WordClass::LatinDigit;
    }
    base
}

/// 相邻字符是否属于 `unit` 类别（用于把连续段从 `at` 处向外扩展）。
///
/// 对拉丁段：普通字母数字直接并入；`'` / `-` 仅当**两侧**都是字母数字时才并入
/// （左右两个方向共用同一个判据，所以左扩时看"分隔符左边"、右扩时看"分隔符右边"）。
fn joins_unit(text: &str, at: usize, c: char, unit: WordClass) -> bool {
    if unit == WordClass::LatinDigit {
        if word_class(c) == WordClass::LatinDigit {
            return true;
        }
        return is_latin_joiner(c) && surrounded_by_latin(text, at, c);
    }
    effective_class(text, at, c) == unit
}

/// `c` 是否是可以连进拉丁段的连接符（规格 §3.6 点名的 `'` 与 `-`）。
fn is_latin_joiner(c: char) -> bool {
    c == '\'' || c == '-'
}

/// `at` 处字符（`c`）左右紧邻的字符是否都为拉丁/数字。
fn surrounded_by_latin(text: &str, at: usize, c: char) -> bool {
    let left = previous_char_start(text, at)
        .map(|(_, prev)| word_class(prev) == WordClass::LatinDigit)
        .unwrap_or(false);
    let right = text
        .get(at + c.len_utf8()..)
        .and_then(|rest| rest.chars().next())
        .map(|next| word_class(next) == WordClass::LatinDigit)
        .unwrap_or(false);
    left && right
}

/// `at` 之前一个字符的 `(起始字节, 字符)`；`at == 0` 返回 `None`。
///
/// `at` 必须是字符边界（调用点保证：起点由 `char_indices`/`is_char_boundary` 得到）。
fn previous_char_start(text: &str, at: usize) -> Option<(usize, char)> {
    text.get(..at)?.char_indices().next_back()
}

/// 汉字区段（CJK 统一表意文字及其扩展/兼容区）。
fn is_han(c: char) -> bool {
    let u = c as u32;
    matches!(
        u,
        0x2E80..=0x2EFF      // CJK 部首补充
        | 0x3005 | 0x3007    // 々（表意重复符）、〇
        | 0x3400..=0x4DBF    // 扩展 A
        | 0x4E00..=0x9FFF    // 基本区
        | 0xF900..=0xFAFF    // 兼容表意文字
        | 0x20000..=0x2A6DF  // 扩展 B
        | 0x2A700..=0x2B73F  // 扩展 C
        | 0x2B740..=0x2B81F  // 扩展 D
        | 0x2B820..=0x2CEAF  // 扩展 E
        | 0x2CEB0..=0x2EBEF  // 扩展 F
        | 0x2F800..=0x2FA1F  // 兼容表意文字补充
        | 0x30000..=0x3134F  // 扩展 G
        | 0x31350..=0x323AF // 扩展 H
    )
}

/// 假名区段。
///
/// `U+30FB`（片假名中点 `・`）在此区间内但它是标点，显式排除；`U+FF9E`/`U+FF9F`
/// 是半角浊音记号（`Lm`），不在 `FF66..=FF9D` 内，落 [`WordClass::Other`]。
fn is_kana(c: char) -> bool {
    let u = c as u32;
    if u == 0x30FB {
        return false;
    }
    matches!(
        u,
        0x3040..=0x309F      // 平假名
        | 0x30A0..=0x30FF    // 片假名
        | 0x31F0..=0x31FF    // 片假名语音扩展
        | 0x1B000..=0x1B16F  // 假名补充 / 小假名扩展
        | 0xFF66..=0xFF9D // 半角片假名
    )
}

/// 标点区段（ASCII 标点 + 中文/全角标点 + 通用标点；近似表，见模块文档）。
fn is_punct(c: char) -> bool {
    if c.is_ascii_punctuation() {
        return true;
    }
    let u = c as u32;
    matches!(
        u,
        0x00A1 | 0x00A7 | 0x00AB | 0x00B6 | 0x00B7 | 0x00BB | 0x00BF // ¡ § « ¶ · » ¿
        | 0x2010..=0x2027  // 连字符/破折号/引号/省略号等
        | 0x2030..=0x205E  // 千分号/角分秒/括号/项目符号等
        | 0x2E00..=0x2E7F  // 补充标点
        | 0x3001..=0x303F  // 中文标点（々/〇 在上面的 Han 分支已被吃掉）
        | 0xFE10..=0xFE19  // 竖排标点
        | 0xFE30..=0xFE6F  // 中日韩兼容形式 / 小写变体
        | 0xFF01..=0xFF0F  // 全角 ! " # $ % & ' ( ) * + , - . /
        | 0xFF1A..=0xFF20  // 全角 : ; < = > ? @
        | 0xFF3B..=0xFF40  // 全角 [ \ ] ^ _ `
        | 0xFF5B..=0xFF65 // 全角 { | } ~ / 等
    )
}
