// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 预编辑串（IME composing text）的断行：**断行归引擎，绘制归壳**。
//!
//! 规格：`docs/dev/editing-layer-spec.md` §4.5（任务 T-E6，D-07 判据 4）。
//!
//! # 为什么预编辑串要在这里断行
//!
//! egui 只为 `TextEdit` 自己渲染 IME 预编辑串（`egui-0.34.3/src/widgets/text_edit/
//! builder.rs:874`–`:879`）；画布不是 `TextEdit`，所以"预编辑串在版心右边缘怎么换行"
//! 得由我们回答。答案不是新写一套换行算法，而是**复用引擎的**：
//! [`crate::line::break_paragraph`]（`line/mod.rs:1102`）已经带禁则与中西文间距，
//! 预编辑串继承同一套断行结果，编辑体验与提交后的正文一致（否则输入法合成的瞬间
//! 会出现"预编辑串在 A 处断、上屏后在 B 处断"的跳动）。
//!
//! # 首行从光标处开始
//!
//! 预编辑串画在**插入点**上，所以首行可用宽 = 版心宽 − 光标在行内的 x
//! （[`PreeditMetrics::first_available`]）。首行之后的各行从版心左边缘起，
//! 用整版心宽（[`preedit_layout`] 的 `content_width`）。首行可用宽一旦小于整版心宽，
//! 首行必然更短、总行数必然不少于"从行首开始"——这两条单调性由测试钉住
//! （规格 §4.5 的验收）。
//!
//! # 纪律
//!
//! 全整数：断行只在 [`Length`]（1/1000 pt 定点，ADR-0002）上做，本文件没有浮点类型名
//! （编辑层规格 §1.6 的 grep 判据）、没有 `unwrap/expect` 或断言宏（H1）。
//! 预编辑串**从不进入 `Tree`、从不进入 PDF**（只在合成期存在），所以它的字形宽度
//! 与引擎 shaping 的细小差异（<1 px/行，见 §4.5 的"已知偏差"）不影响像素一致性判据。

use std::ops::Range;

use crate::geom::Length;
use crate::line::break_paragraph;

/// 预编辑串的一行（规格 §4.5 的类型定义）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreeditLine {
    /// 本行在**预编辑串**中的字符区间（与 `line::LineSpan` 同口径：字符下标，不含尾）。
    ///
    /// 用字符下标而不是字节：`line::break_paragraph` 的契约就是字符区间
    /// （`line/mod.rs:237`–`:250`），转字节会让"合法边界"这条判据多一次人工验证；
    /// 壳在绘制时按 [`Preedit::text`] 现转字节即可（合成串很短，O(n²) 也无所谓）。
    pub chars: Range<usize>,
    /// 本行**应占**宽度（整数 1/1000 pt）= `LineSpan.justified`（规格 §4.5 的字面要求）。
    ///
    /// 非末行是两端对齐后的实现宽度（≤ 该行可用宽），末行是自然宽度。**不**等于壳侧
    /// egui 自己 shaping 出的像素宽——那个偏差是 §4.5 写明的已知项，不进任何产物。
    pub width: Length,
}

/// 预编辑串：原文 + 引擎断行结果。
///
/// `text` 是 IME 给的**原始**字符串（`egui::ImeEvent::Preedit` 的值，未做任何改写），
/// `lines` 的字符区间按顺序**连续覆盖**它（拼接 == 源串，D-07 判据 4 的内容等式之一）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preedit {
    /// 预编辑串原文（IME `Preedit` 事件的原样字符串）
    pub text: String,
    /// 断行结果（字符区间连续、每行宽 ≤ 对应可用宽）
    pub lines: Vec<PreeditLine>,
}

/// 预编辑串的排版度量（规格 §4.5 的双参数：正文号 + 首行可用宽）。
///
/// 为什么把它们收成一个结构：`em` 与 `first_available` 都是 `Length`，两个裸参数
/// 写反了不会编译错、只会断错行（而且是"看起来差不多"的错）。收成结构后调用点自解释。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreeditMetrics {
    /// 正文字号（`PageSetup::body_size`）：断行的 `em` 参数，决定字符宽与禁则间距。
    pub em: Length,
    /// 首行可用宽（1/1000 pt）= 版心宽 − 光标在行内的 x。
    ///
    /// `<= 0` 或 `> content_width` 时按整版心宽处理（防御退化的光标矩形：宁可按整行
    /// 断，也不产出 0 宽的"每字一行"）。
    pub first_available: Length,
}

impl PreeditMetrics {
    /// 从行首开始（首行也用整版心宽）：D-07 判据 4 的基准形态、以及无光标矩形时的兜底。
    pub fn from_line_start(em: Length, content_width: Length) -> Self {
        Self {
            em,
            first_available: content_width,
        }
    }
}

/// 把预编辑串按版心宽断行（**不新写换行算法**：逐段调 [`break_paragraph`]）。
///
/// 算法（规格 §4.5）：
///
/// 1. 首行从光标处开始 → 按 `metrics.first_available` 断一次，取第一行；
///    若首行可用宽已等于整版心宽（从行首开始），直接按整版心宽断全文，一次搞定；
/// 2. 首行之后剩的文本按整版心宽 `content_width` 继续断；
/// 3. 每行的 `width` 取 `LineSpan.justified`（规格 §4.5 的字面要求）。
///
/// **不变量**（测试 `test_preedit_lines_wrap_at_content_width` 钉住）：
/// - `lines` 的 `chars` 按顺序无间隙覆盖 `0..text.chars().count()`（拼回源串）；
/// - 每行 `width <= 该行可用宽`；
/// - 首行可用宽变小 → 首行更短且总行数不减（单调性）。
///
/// 空串 → 空 `lines`（IME 清空预编辑是合法状态，不伪造一行空行）。
pub fn preedit_layout(text: &str, content_width: Length, metrics: PreeditMetrics) -> Preedit {
    let preedit = Preedit {
        text: text.to_string(),
        lines: Vec::new(),
    };
    if text.is_empty() {
        return preedit;
    }
    let total_chars = text.chars().count();
    // 负宽防御：`PageSetup::content_width` 已把负值折成 0，这里再兜一次（H1：不 panic）。
    let content = if content_width.milli() < 0 {
        Length::ZERO
    } else {
        content_width
    };
    // 退化输入按整版心宽处理（见 `PreeditMetrics::first_available` 的文档）。
    let first_available = if metrics.first_available.milli() <= 0
        || metrics.first_available.milli() > content.milli()
    {
        content
    } else {
        metrics.first_available
    };

    let mut lines = Vec::new();
    if first_available.milli() >= content.milli() {
        // 从行首开始：一次断行覆盖全文（省掉"首行 + 余下"两段拼接带来的边界风险）。
        for span in break_paragraph(text, content, metrics.em) {
            lines.push(PreeditLine {
                chars: span.start..span.end,
                width: span.justified,
            });
        }
        return Preedit {
            text: preedit.text,
            lines,
        };
    }

    // 首行按"光标到版心右边缘"断：`break_paragraph` 会返回全文的断行，只取第一行。
    let first = break_paragraph(text, first_available, metrics.em);
    let first_end = match first.first() {
        Some(span) => span.end.min(total_chars),
        // 理论不可达（空串已在上方返回）；防御：保持"不 panic、不伪造行"（H1）
        None => return preedit,
    };
    if let Some(span) = first.first() {
        lines.push(PreeditLine {
            chars: span.start..first_end,
            width: span.justified,
        });
    }
    if first_end >= total_chars {
        return Preedit {
            text: preedit.text,
            lines,
        };
    }
    // 余下文本按整版心宽继续断，字符区间平移 `first_end`。
    let rest_byte = byte_at_char(text, first_end);
    let rest = text.get(rest_byte..).unwrap_or("");
    for span in break_paragraph(rest, content, metrics.em) {
        lines.push(PreeditLine {
            chars: first_end + span.start..first_end + span.end,
            width: span.justified,
        });
    }
    Preedit {
        text: preedit.text,
        lines,
    }
}

/// 字符下标 → 字节下标（`char_idx >= char_count` 时返回 `text.len()`）。
///
/// `unwrap_or` 而不是 `expect`：越界是调用方的参数错误，这里按"串尾"处置（H1）。
fn byte_at_char(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}
