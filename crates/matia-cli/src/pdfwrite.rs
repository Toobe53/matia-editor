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

fn escape(s: &str) -> String {
    s.replace('\\', r"\\")
        .replace('(', r"\(")
        .replace(')', r"\)")
}
