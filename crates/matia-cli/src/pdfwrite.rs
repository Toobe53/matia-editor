// SPDX-License-Identifier: LicenseRef-Proprietary
// Copyright 2026 The Matia Authors. All rights reserved.
//! 最小 PDF 写出器（骨架：只写一页 ASCII 文本，用于打通导出链路）。
#![allow(dead_code)]

/// 生成一个合法的单页 PDF。
pub fn one_page_pdf(title: &str, body: &[&str]) -> Vec<u8> {
    let mut content = String::from("BT /F1 18 Tf 72 770 Td (");
    content.push_str(&escape(title));
    content.push_str(") Tj ET\n");
    let mut y = 740;
    for line in body {
        content.push_str(&format!("BT /F1 11 Tf 72 {y} Td ("));
        content.push_str(&escape(line));
        content.push_str(") Tj ET\n");
        y -= 18;
    }

    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        format!("<< /Length {} >>\nstream\n{}\nendstream", content.len(), content),
    ];

    // 不写 /CreationDate 与 /ID：否则每次导出字节都不同，破坏确定性
    // （ADR-0002 / ADR-0011 的第 1 层"逐字节比较"）。
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).as_bytes());
        let _ = i;
    }
    let xref_off = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objs.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in &offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objs.len() + 1,
            xref_off
        )
        .as_bytes(),
    );
    out
}

/// 只保留可打印 ASCII：非 ASCII 与不可见字符替换为 `?`。
///
/// 原因：`/BaseFont /Helvetica` 只支持 ASCII 编码；把 UTF-8 字节直接塞进 PDF
/// 字符串会产出非法文件（部分阅读器画成乱码或直接拒开）。
pub fn sanitize_ascii(s: &str) -> String {
    s.chars()
        .map(|c| if (' '..='~').contains(&c) { c } else { '?' })
        .collect()
}

fn escape(s: &str) -> String {
    sanitize_ascii(s)
        .replace('\\', r"\\")
        .replace('(', r"\(")
        .replace(')', r"\)")
}
