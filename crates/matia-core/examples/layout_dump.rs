// SPDX-License-Identifier: Apache-2.0
use matia_core::layout::{layout_blocks, paragraphs_from_text, PageSetup};
use skrifa::FontRef;

fn main() {
    let text = std::fs::read_to_string("/tmp/lesson.txt").unwrap();
    let bytes = std::fs::read("assets/fonts/SourceHanSerifSC-Regular.otf").unwrap();
    let font = FontRef::new(&bytes).unwrap();
    let setup = PageSetup::a4_default();
    let blocks = paragraphs_from_text(&text);
    println!(
        "段落数: {}  版心宽: {:.2}pt",
        blocks.len(),
        setup.content_width().to_pt_f64()
    );
    for (k, t) in &blocks {
        let chars = t.chars().count();
        println!("  {:?}  {} 字  {:?}", k, chars, &t[..t.len().min(24)]);
    }
    let res = layout_blocks(&blocks, &font, &setup);
    println!("\n页数: {}  字形: {}", res.pages.len(), res.glyph_count);
    for (pi, p) in res.pages.iter().enumerate() {
        for (bi, b) in p.blocks.iter().enumerate() {
            println!(
                "  p{pi} b{bi} {:?} 行数={} top={:.1}pt",
                b.kind,
                b.lines.len(),
                b.top.to_pt_f64()
            );
            for (li, l) in b.lines.iter().enumerate().take(3) {
                let w: i64 = l.glyphs.iter().map(|g| g.advance.0 as i64).sum();
                println!(
                    "     行{li}: {} 字 宽 {:.1}pt badness={}",
                    l.glyphs.len(),
                    w as f64 / 1000.0,
                    l.badness
                );
            }
        }
    }
}
