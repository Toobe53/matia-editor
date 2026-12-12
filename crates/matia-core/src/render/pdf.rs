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
    use crate::render::pdf_text::TextLayer;
    use std::fmt::Write as _;

    let s = &res.setup;
    let w = s.width.to_pt_f64();
    let h = s.height.to_pt_f64();

    // ---- 2) 登记文本层字形（Type3 字符码 → Unicode/宽度）----
    let mut text = TextLayer::new();
    for page in &res.pages {
        for block in &page.blocks {
            for line in &block.lines {
                for g in &line.glyphs {
                    // em 千分值：advance(pt-milli) / size(pt-milli) * 1000
                    let em_w = if g.size.milli() > 0 {
                        (g.advance.milli() as i64 * 1000 / g.size.milli() as i64) as i32
                    } else {
                        1000
                    };
                    text.intern(g.gid.to_u32() as u16, Length::from_milli(em_w), g.ch);
                }
            }
        }
    }

    // ---- 2) 每页内容流：不可见文本层 + 可见轮廓 ----
    let mut streams: Vec<String> = Vec::new();
    for page in &res.pages {
        let mut c = String::new();
        // 不可见文本（Tr 3）。
        // 写法要点（踩过的坑）：
        // - Type3 的 /Widths 单位是 1/1000 em，FontMatrix 0.001 → 用 Tf=字号即可正确排字；
        // - **整行一个 Tj**，不要逐字 Tm（逐字 Tm 会让 pdftotext 按列序读，行序全乱）；
        // - 行内微调走 TJ 的数字位移（1/1000 em）。
        for block in &page.blocks {
            for line in &block.lines {
                if line.glyphs.is_empty() {
                    continue;
                }
                let sz = line.glyphs[0].size.to_pt_f64();
                let (x0, y0) = crate::layout::page_point(res, line.glyphs[0].x, line.baseline);
                let (_, py) = to_pdf_space(x0, y0, h);
                let _ = writeln!(
                    c,
                    "BT\n3 Tr\n0 0 0 rg\n1 0 0 1 {x0:.3} {py:.3} Tm"
                );
                // 字形可能分布在多个 Type3 仓（每仓最多 255 码位）：
                // 遇到换仓就断开 TJ，切字体后重新定位，绝不混码。
                let mut cur_bank: Option<u8> = None;
                let mut arr = String::new();
                let flush = |c: &mut String, arr: &mut String| {
                    if !arr.is_empty() {
                        let _ = writeln!(c, "[{arr}] TJ");
                        arr.clear();
                    }
                };
                for (i, g) in line.glyphs.iter().enumerate() {
                    let em_w = if g.size.milli() > 0 {
                        (g.advance.milli() as i64 * 1000 / g.size.milli() as i64) as i32
                    } else {
                        1000
                    };
                    let (bank, code) =
                        text.intern(g.gid.to_u32() as u16, Length::from_milli(em_w), g.ch);
                    if cur_bank != Some(bank) {
                        flush(&mut c, &mut arr);
                        let _ = writeln!(c, "0 Tr\n/F{bank} {sz:.4} Tf\n3 Tr");
                        // 换仓后重新定位到本字形
                        let (gx, gy) = crate::layout::page_point(res, g.x, line.baseline);
                        let (_, gpy) = to_pdf_space(gx, gy, h);
                        let _ = writeln!(c, "1 0 0 1 {gx:.3} {gpy:.3} Tm");
                        cur_bank = Some(bank);
                    } else if i > 0 {
                        let prev = &line.glyphs[i - 1];
                        let want = prev.advance.milli() as f64;
                        let got = (g.x - prev.x).milli() as f64;
                        let k = ((want - got) * 1000.0 / sz / 1000.0).round() as i64;
                        if k != 0 {
                            let _ = write!(arr, "{k} ");
                        }
                    }
                    let _ = write!(arr, "<{code:02X}>");
                }
                flush(&mut c, &mut arr);
                c.push_str("ET\n");
            }
        }

        // 可见轮廓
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

    let n = streams.len();
    // 对象编号：1 catalog, 2 pages, 3..3+n-1 pages, 3+n..3+2n-1 contents,
    // 之后：字体、N 个 CharProc、ToUnicode
    let page_obj = |i: usize| 3 + i;
    let content_obj = |i: usize| 3 + n + i;
    let font_obj = 3 + 2 * n;
    let charproc_base = font_obj + 1;
    let cmap_obj = charproc_base + text.glyphs().len();

    let mut objs: Vec<String> = Vec::new();
    objs.push("<< /Type /Catalog /Pages 2 0 R >>".to_string());
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", page_obj(i))).collect();
    objs.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        n
    ));
    for i in 0..n {
        objs.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.3} {h:.3}] \
/Resources << /Font << /F1 {font_obj} 0 R >> >> /Contents {} 0 R >>",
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

    // Type3 字体：每个仓一套（字体 + CharProc 组 + ToUnicode）
    let banks = text.bank_count().max(1) as usize;
    let font_base = 3 + 2 * n;                       // 第一个字体对象号
    // 每仓占用：1(字体) + charprocs + 1(ToUnicode)
    let mut bank_first_obj = Vec::with_capacity(banks);
    let mut cursor = font_base;
    for _ in 0..banks {
        bank_first_obj.push(cursor);
        // 具体条数下面按实际字形数修正
        cursor += 1 + 1 + 1; // 占位，真实分配在下面重算
    }
    // 重算真实对象号：先求每仓字形数
    let per_bank: Vec<usize> = (0..banks).map(|b| text.bank_glyphs(b as u8).len()).collect();
    let mut bank_objs = Vec::with_capacity(banks);
    let mut obj = 3 + 2 * n;
    for cnt in &per_bank {
        let font_obj = obj;
        let proc_base = font_obj + 1;
        let cmap_obj = proc_base + cnt;
        bank_objs.push((font_obj, proc_base, cmap_obj));
        obj = cmap_obj + 1;
    }
    let _ = bank_first_obj;

    // 页面 Resources 需要引用全部字体
    let font_res: String = (0..banks)
        .map(|b| format!("/F{b} {} 0 R ", bank_objs[b].0))
        .collect();

    let mut objs: Vec<String> = Vec::new();
    objs.push("<< /Type /Catalog /Pages 2 0 R >>".to_string());
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", page_obj(i))).collect();
    objs.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        n
    ));
    for i in 0..n {
        objs.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.3} {h:.3}] \
/Resources << /Font << {font_res}>> >> /Contents {} 0 R >>",
            content_obj(i)
        ));
    }
    for st in &streams {
        objs.push(format!("<< /Length {} >>\nstream\n{}\nendstream", st.len(), st));
    }

    for b in 0..banks {
        let (font_obj, proc_base, cmap_obj) = bank_objs[b];
        let (first, last, widths) = text.widths_array(b as u8);
        let wstr: Vec<String> = widths.iter().map(|v| v.to_string()).collect();
        let procs = text.char_procs(b as u8);
        let mut charprocs = String::new();
        let mut encoding = String::new();
        for (i, (code, _)) in procs.iter().enumerate() {
            let _ = write!(charprocs, "/c{code:02X} {} 0 R ", proc_base + i);
            let _ = write!(encoding, "{code} /c{code:02X} ");
        }
        let _ = font_obj;
        objs.push(format!(
            "<< /Type /Font /Subtype /Type3 /Name /F{b} /FontBBox [0 0 1000 1000] \
/FontMatrix [0.001 0 0 0.001 0 0] /CharProcs << {charprocs}>> \
/Encoding << /Type /Encoding /Differences [{first} {encoding}] >> \
/FirstChar {first} /LastChar {last} /Widths [{}] /Resources << >> \
/ToUnicode {cmap_obj} 0 R >>",
            wstr.join(" ")
        ));
        for (_, body) in procs {
            objs.push(format!("<< /Length {} >>\nstream\n{}\nendstream", body.len(), body));
        }
        let cmap = text.to_unicode_cmap(b as u8);
        objs.push(format!("<< /Length {} >>\nstream\n{}\nendstream", cmap.len(), cmap));
    }

    // ---- 3) 组装 ----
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
