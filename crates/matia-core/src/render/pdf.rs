use crate::geom::Length;
use crate::layout::LayoutResult;
use crate::outline::to_pdf_ops;
use skrifa::FontRef;

/// **唯一允许做 y 翻转的地方**（PDF 原点在左下，见 docs/dev/coordinate-contract.md）。
fn to_pdf_space(x: f64, y_down: f64, page_height: f64) -> (f32, f32) {
    (x as f32, (page_height - y_down) as f32)
}

/// 把布局结果写成多页 PDF（字形为矢量轮廓，**不嵌入字体**）。
///
/// 说明：这是 spike 版本——好处是自包含、任何阅读器都能开、且与 SVG/HTML 用同一份轮廓；
/// 代价是没有文本层（不可检索/复制）。M1 会用 TrueType 子集嵌入替换（PRD §11.1）。
pub fn layout_to_pdf(res: &LayoutResult, font: &FontRef<'_>) -> Vec<u8> {
    let s = &res.setup;
    let w = s.width.to_pt_f64();
    let h = s.height.to_pt_f64();
    let _ = &s;

    // 每页一段内容流
    let mut streams: Vec<String> = Vec::new();
    for page in &res.pages {
        let mut c = String::new();
        c.push_str("0 0 0 rg\n");
        for block in &page.blocks {
            for line in &block.lines {
                for g in &line.glyphs {
                    let cmds = crate::outline::glyph_path(font, g.gid, g.size);
                    if cmds.is_empty() {
                        continue;
                    }
                    let (x, y) = crate::layout::page_point(res, g.x, line.baseline);
                    let (px, py) = to_pdf_space(x, y, h);
                    to_pdf_ops(
                        &cmds,
                        Length::from_milli((px * 1000.0).round() as i32),
                        Length::from_milli((py * 1000.0).round() as i32),
                        &mut c,
                    );
                    c.push_str("f\n");
                }
            }
        }
        streams.push(c);
    }
    if streams.is_empty() {
        streams.push(String::new());
    }

    let n_pages = streams.len();
    // 对象编号：1 catalog, 2 pages, 3.. pages, then contents
    let page_obj = |i: usize| 3 + i;
    let content_obj = |i: usize| 3 + n_pages + i;

    let mut objs: Vec<String> = Vec::new();
    objs.push("<< /Type /Catalog /Pages 2 0 R >>".to_string());
    let kids: Vec<String> = (0..n_pages)
        .map(|i| format!("{} 0 R", page_obj(i)))
        .collect();
    objs.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        n_pages
    ));
    for i in 0..n_pages {
        objs.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] /Contents {} 0 R >>",
            content_obj(i)
        ));
    }
    for st in &streams {
        objs.push(format!(
            "<< /Length {} >>\nstream\n{}\nendstream",
            st.len(),
            st
        ));
    }

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objs.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in &offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objs.len() + 1,
            xref
        )
        .as_bytes(),
    );
    out
}
