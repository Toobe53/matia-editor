// SPDX-License-Identifier: Apache-2.0
//! spike S1：用 skrifa 读出真实字形度量，并与"单位换算"交叉验证。
//!
//! 用法：
//!   cargo run -p matia-core --example font_probe -- <字体路径> [字体索引] [字号pt]
//!
//! 判定（docs/spike/pre-spike-plan.md 的 S1）：advance 换算到 1/1000pt 后，
//! 与 fonttools 独立算出的值误差 ≤ 1/1000pt。

use matia_core::geom::Length;
use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, MetadataProvider};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).cloned().unwrap_or_else(|| {
        eprintln!("用法：font_probe <字体路径> [索引] [字号pt]");
        std::process::exit(2);
    });
    let index: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let size_pt: i32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10);

    let bytes = std::fs::read(&path).expect("读字体失败");
    let font = FontRef::from_index(&bytes, index).expect("解析字体失败");

    let m = font.metrics(Size::unscaled(), LocationRef::default());
    let upem = m.units_per_em as i64;
    let charmap = font.charmap();

    println!("字体: {path}  索引: {index}  units_per_em: {upem}  字号: {size_pt}pt");
    println!(
        "{:<6} {:<8} {:<10} {:<12} {:<10}",
        "字符", "码点", "glyph_id", "单位宽", "1/1000pt"
    );

    let samples = ['永', '中', '文', 'A', '0', '，'];
    for c in samples {
        let gid = match charmap.map(c) {
            Some(g) => g,
            None => {
                println!("{c:<6} U+{:04X}   (无此字形)", c as u32);
                continue;
            }
        };
        // 未缩放的 advance（字体单位）
        let metrics = font.glyph_metrics(Size::unscaled(), LocationRef::default());
        let adv_units = metrics.advance_width(gid).unwrap_or(0.0);

        // 字体单位 → 1/1000pt：units × 1000 × size_pt / upem
        let milli = (adv_units as f64 * 1000.0 * size_pt as f64 / upem as f64).round() as i32;
        let len = Length::from_milli(milli);

        println!(
            "{:<6} U+{:04X}  {:<10} {:<12} {:<10}",
            c,
            c as u32,
            format!("{}", gid.to_u32()),
            format!("{adv_units:.1}"),
            milli
        );
        // 与 Length 的换算一致性（不引入浮点损失）
        debug_assert_eq!(len.0, milli);
    }

    // 验证 Length 的 em 换算：0.25em 在 size_pt 下应等于 advance 的 1/4
    let em = Length::from_pt(size_pt);
    let quarter = Length::from_em_per_mille(em, 250);
    println!(
        "\nem({size_pt}pt) = {} (1/1000pt)，0.25em = {}",
        em.0, quarter.0
    );
}
