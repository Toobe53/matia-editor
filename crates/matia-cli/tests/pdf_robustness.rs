// SPDX-License-Identifier: LicenseRef-Proprietary
// Copyright 2026 The Matia Authors. All rights reserved.
//! PDF 导出的稳健性：确定性 + ASCII 安全（ADR-0002 / ADR-0011）。

#[path = "../src/pdfwrite.rs"]
mod pdfwrite;

#[test]
fn test_pdf_output_is_deterministic() {
    let a = pdfwrite::one_page_pdf("标题 Title", &["第一行", "second line"]);
    let b = pdfwrite::one_page_pdf("标题 Title", &["第一行", "second line"]);
    assert_eq!(
        a, b,
        "同一输入两次导出必须字节相同（不得写入时间戳/随机 ID）"
    );
}

#[test]
fn test_pdf_is_ascii_only() {
    let pdf = pdfwrite::one_page_pdf("压力书（骨架样本）", &["中文正文", "Latin body"]);
    assert!(
        pdf.iter().all(|b| *b < 0x80),
        "PDF 字节必须全为 ASCII，否则 Helvetica 字符串非法"
    );
    let text = String::from_utf8(pdf).expect("全 ASCII 必然是合法 UTF-8");
    assert!(text.starts_with("%PDF-1.4"));
    assert!(text.trim_end().ends_with("%%EOF"));
}

#[test]
fn test_pdf_escapes_parens_and_backslash() {
    let pdf = pdfwrite::one_page_pdf(r"a(b)c\d", &["x(y"]);
    let text = String::from_utf8(pdf).unwrap();
    assert!(text.contains(r"a\(b\)c\\d"), "括号与反斜杠必须转义");
}
