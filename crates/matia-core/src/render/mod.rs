// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 导出层（PDF / SVG / tex）—— 骨架：先落"导出计划"，真实写文件在 M1。
#![deny(missing_docs)]

pub mod html;
/// 多页 PDF 写出（字形轮廓）。
pub mod pdf;
/// PDF 文本层（不可见 Type3 + ToUnicode）。
pub mod pdf_text;
/// 导出器注册表（唯一扩展点）。
pub mod registry;
pub mod svg;

use crate::geom::Length;

/// 导出计划（对一次导出所需能力的声明）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfPlan {
    /// 是否写 ToUnicode（决定文本能否检索/复制）
    pub text_layer: bool,
    /// 书签（层级, 标题）
    pub bookmarks: Vec<(u8, String)>,
    /// 需要嵌入的字体数
    pub embedded_fonts: usize,
    /// 出血
    pub bleed: Length,
    /// 是否需要出血/裁切框
    pub trim_box: bool,
}

/// 依据文档结构生成导出计划。
pub fn plan_pdf(headings: &[(u8, String)], fonts: usize) -> PdfPlan {
    PdfPlan {
        text_layer: true,
        bookmarks: headings.to_vec(),
        embedded_fonts: fonts,
        bleed: Length::from_mm(3),
        trim_box: true,
    }
}

/// 导出前自检：不合格则拒绝导出（PRD §11.1）。
pub fn validate_plan(p: &PdfPlan) -> Result<(), String> {
    if !p.text_layer {
        return Err("PDF 必须写文本层（否则无法检索/复制）".into());
    }
    if p.embedded_fonts == 0 {
        return Err("PDF 必须嵌入字体（否则换机器会缺字）".into());
    }
    if p.trim_box && p.bleed == Length::ZERO {
        return Err("启用裁切框时必须有出血".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_pdf_text_searchable() {
        let p = plan_pdf(&[(1, "第一章".into())], 2);
        assert!(p.text_layer);
        assert!(validate_plan(&p).is_ok());
    }

    #[test]
    fn test_render_bookmarks_plan() {
        let p = plan_pdf(&[(1, "章一".into()), (2, "节一".into())], 1);
        assert_eq!(p.bookmarks.len(), 2);
        assert_eq!(p.bookmarks[1].0, 2);
    }

    #[test]
    fn test_render_font_embed_required() {
        let mut p = plan_pdf(&[], 0);
        assert!(validate_plan(&p).is_err());
        p.embedded_fonts = 1;
        assert!(validate_plan(&p).is_ok());
    }

    #[test]
    fn test_render_bleed_box() {
        let p = plan_pdf(&[(1, "x".into())], 1);
        assert_eq!(p.bleed, Length::from_mm(3));
        assert!(p.trim_box);
    }
}
