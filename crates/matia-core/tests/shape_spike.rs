// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **T-20 spike 验收测试**：HarfBuzz 接入的三件事——编得进、阿语连写对、中文几何等价。
//!
//! # 字体来源与授权（生产要用必须能拿到授权，这里逐项写清）
//!
//! | 用途 | 文件 | 来源 | 许可 |
//! |---|---|---|---|
//! | 阿拉伯文官方用例 | `tests/data/hb-arabic-fallback.ttf`（6332 B） | HarfBuzz 官方测试套件 `test/shape/data/in-house/fonts/df768b9c257e0c9c35786c47cae15c46571d56be.ttf` 原样下载 | **Apache-2.0**（Droid 字体族；字体内部 name 表是 "Droid Arabic Naskh"） |
//! | 中文几何等价 | `assets/fonts/SourceHanSerifSC-Regular.otf` | 仓库内生产字体（`assets/fonts/FONTS.md`） | **OFL-1.1** |
//!
//! 字体文件 `sha256 = 584bce118fc2ad4e15ba4f7ceb36bddcb8b7972c91212dbcf0fb5b1ff11a139f`。
//! 选它而不是系统字体（Geeza Pro / Al Nile）的理由：那几款是 Apple 专有授权，
//! 不能进仓库、更不能进发行版；HarfBuzz 自己的测试字体是 Apache-2.0，可以随仓库走。
//!
//! # 期望值从哪来（不是"跑一遍存下来"）
//!
//! 阿语用例取自 HarfBuzz 官方 `test/shape/data/in-house/tests/arabic-fallback-shaping.tests`
//! 的**第 1 行**（唯一带 `.init/.medi/.fina` 命名的那条）：
//!
//! ```text
//! ../fonts/df768b9c….ttf;;U+0633,U+064F,U+0644,U+064E,U+0651,U+0627,U+0651,U+0650,U+0645,U+062A,U+06CC;
//! [uni06CC.fina=10+1655|uni062A.medi=9+868|uni0645.init=8+1098|uni0650=2@148,0+0|uni0651=2@187,736+0|
//!  uni064E=2@883,1259+0|uni0651=2@922,736+0|uni06440627.fina=2+1470|uni064F=0@629,-10+0|uni0633.init=0+1585]
//! ```
//!
//! 数值（gid / 设计单位 advance / offset）由 HarfBuzz 15.2.0 的 `hb-shape` 独立核对：
//! `hb-shape --font-funcs=ot --no-glyph-names --output-format=json <font> --unicodes=U+0633,…`
//! → `[22,20,8,16,17,14,17,11,15,4]`，与上表的字形**名**一一对应。
//!
//! 簇索引有一处**必须说清**的差异：官方 `.tests` 用 `--unicodes=` 喂码点，cluster 是
//! **码点下标**（10,9,8,2,2,2,2,2,0,0）；本测试用 `&str` 喂文本，cluster 是 **UTF-8 字节**
//! 下标。这 11 个码点全是 2 字节，所以字节簇 = 码点簇 × 2 = `[20,18,16,4,4,4,4,4,0,0]`。
//! 这不是差异，是 HarfBuzz 的既定语义（ADR-0018 第 3 项"cluster 是字节索引"）。

use matia_core::geom::Length;
use matia_core::outline;
use matia_core::shape::hb266_to_milli;
use matia_core::shape::spike::{SpikeError, SpikeFont};
use skrifa::FontRef;

/// HarfBuzz 官方测试字体（Droid Arabic Naskh Regular，Apache-2.0，2064 设计单位/em）。
const ARABIC_FONT: &[u8] = include_bytes!("data/hb-arabic-fallback.ttf");

/// 官方用例的 11 个码点：U+0633 U+064F U+0644 U+064E U+0651 U+0627 U+0651 U+0650 U+0645 U+062A U+06CC。
///
/// 用 `\u{}` 逐码点写死，**不写成字面字符串**：从终端/剪贴板抄进来的阿语文本会被
/// NFC 合并掉一部分 mark（实测：`سُلَّامتی` 只剩 9 个码点），用例就废了。
const ARABIC_CASE: [char; 11] = [
    '\u{0633}', '\u{064F}', '\u{0644}', '\u{064E}', '\u{0651}', '\u{0627}', '\u{0651}', '\u{0650}',
    '\u{0645}', '\u{062A}', '\u{06CC}',
];

/// 官方期望字形名（顺序 = HarfBuzz 输出顺序 = 行内逆序）。
const ARABIC_EXPECTED_NAMES: [&str; 10] = [
    "uni06CC.fina",
    "uni062A.medi",
    "uni0645.init",
    "uni0650",
    "uni0651",
    "uni064E",
    "uni0651",
    "uni06440627.fina",
    "uni064F",
    "uni0633.init",
];

fn han_chars(text: &str) -> Vec<char> {
    text.chars()
        .filter(|c| ('\u{4E00}'..='\u{9FFF}').contains(c))
        .collect()
}

fn source_han_serif() -> Option<Vec<u8>> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    );
    std::fs::read(p).ok()
}

// ---------------------------------------------------------------- Step 4：定点换算

#[test]
fn test_hb266_to_milli_spec_example_and_rounding() {
    // 任务书里的定值：23 → 359（(23×1000+32)/64 = 359.875 → 359）
    assert_eq!(hb266_to_milli(23).milli(), 359);
    // 1/64pt 的整数倍：64 → 1pt
    assert_eq!(hb266_to_milli(64).milli(), 1000);
    assert_eq!(hb266_to_milli(-64).milli(), -1000);
    assert_eq!(hb266_to_milli(0).milli(), 0);
    // 半格进位是"远离零"：±1 个 1/64 = ±15.625 milli → ±16
    assert_eq!(hb266_to_milli(1).milli(), 16);
    assert_eq!(hb266_to_milli(-1).milli(), -16);
    // 1em @10.5pt 的 26.6 值
    assert_eq!(hb266_to_milli(672).milli(), 10_500);
}

#[test]
fn test_hb266_to_milli_saturates_at_i32_edges() {
    // 越界必须饱和，不许回绕（回绕会静默产出一个"看起来合理"的错误长度）
    assert_eq!(hb266_to_milli(i32::MAX).milli(), i32::MAX);
    assert_eq!(hb266_to_milli(i32::MIN).milli(), i32::MIN);
    // 安全区边界的两侧：137_438_953 不饱和、+1 就饱和
    assert_eq!(hb266_to_milli(137_438_953).milli(), 2_147_483_641);
    assert_eq!(hb266_to_milli(137_438_954).milli(), i32::MAX);
    assert_eq!(hb266_to_milli(-137_438_953).milli(), -2_147_483_641);
    assert_eq!(hb266_to_milli(-137_438_954).milli(), i32::MIN);
}

#[test]
fn test_hb266_to_milli_10000_random_vs_float_reference() {
    // 10000 个伪随机 i32（LCG，确定性：没有 rand 依赖，失败可复现）
    let mut state: u64 = 0x0202_6121_21b1_1490; // 固定种子：失败可复现
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 32) as i32
    };

    let mut exact = 0usize;
    let mut worst = 0i64;
    let mut sat = 0usize;
    for _ in 0..10_000 {
        let v = next();
        // 浮点参考实现（只在本测试里用；引擎里一步都不许走浮点）
        let reference = (f64::from(v) * 1000.0 / 64.0).round();
        let clamped = reference.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i64;
        if reference != clamped as f64 {
            sat += 1;
        }
        let got = i64::from(hb266_to_milli(v).milli());
        let diff = (got - clamped).abs();
        if diff == 0 {
            exact += 1;
        }
        worst = worst.max(diff);
        assert!(
            diff <= 1,
            "hb266_to_milli({v}) = {got}，浮点参考 {clamped}，差 {diff} milli（允许 ±1）"
        );
    }
    println!("[hb266_to_milli] 10000 个随机 i32：逐位相等 {exact}/10000，最大偏差 {worst} milli，饱和 {sat} 个");
    assert_eq!(
        worst, 0,
        "整数实现应与浮点参考逐位相等（实测最差偏差 {worst}）"
    );
}

#[test]
fn test_milli_to_hb266_roundtrip_bound_is_8_not_1() {
    // ⚠️ 与 engine-capability-spec §3.3.1 判据 2 的"往返误差 ≤ 1 milli"不符——
    // 那条判据在数学上不可能成立：milli → 26.6 的量化步长是 1000/64 = 15.625 milli，
    // 半格就是 7.8125 milli，往返误差上界是 8 milli。实测最大误差见下面的打印。
    use matia_core::shape::milli_to_hb266;
    let mut worst = 0i64;
    let mut x = -16_000_000i32;
    while x <= 16_000_000 {
        let back = hb266_to_milli(milli_to_hb266(Length::from_milli(x))).milli();
        let diff = (i64::from(back) - i64::from(x)).abs();
        worst = worst.max(diff);
        assert!(
            diff <= 8,
            "往返误差 {diff} milli 超过半格上界 8（x = {x}, 26.6 = {}, 回到 {back}）",
            milli_to_hb266(Length::from_milli(x))
        );
        x += 997; // 用质数步长扫，避免只落在整除点上
    }
    println!("[roundtrip] |x| ≤ 16e6 扫描（步长 997）：最大往返误差 {worst} milli（上界 8）");
    assert!(
        worst > 1,
        "若最大误差 ≤1，说明这条测试没扫到量化半格，判据本身有问题"
    );
}

// ---------------------------------------------------------------- Step 2：阿拉伯文连写

#[test]
fn test_shape_arabic_harfbuzz_official_case() {
    let text: String = ARABIC_CASE.iter().collect();
    assert_eq!(text.chars().count(), 11, "官方用例是 11 个码点");

    let font = SpikeFont::new(ARABIC_FONT.to_vec(), 0).expect("官方测试字体必须能加载");
    assert_eq!(font.units_per_em(), 2048, "Droid Arabic Naskh 的 upem");

    // 字号取 2.048pt 是**故意的**：它让 hb_font_set_scale == upem == 2048，
    // 于是输出的整数数值 == 官方 .tests 文件里的**设计单位**数值，可以逐字比对。
    let size = Length::from_milli(2048);
    let run = font.shape(&text, size, &[]).expect("阿拉伯文必须能整形");

    let gids: Vec<u32> = run.glyphs.iter().map(|g| g.gid).collect();
    let clusters: Vec<u32> = run.glyphs.iter().map(|g| g.cluster).collect();
    let adv: Vec<i32> = run.glyphs.iter().map(|g| g.x_advance.milli()).collect();
    let ox: Vec<i32> = run.glyphs.iter().map(|g| g.x_offset.milli()).collect();
    let oy: Vec<i32> = run.glyphs.iter().map(|g| g.y_offset.milli()).collect();

    println!(
        "[arabic] 码点 {} → 字形 {}",
        text.chars().count(),
        run.glyphs.len()
    );
    for (i, g) in run.glyphs.iter().enumerate() {
        println!(
            "  #{i} gid={} cl={} adv={} off=({},{})   ← 官方名 {}",
            g.gid,
            g.cluster,
            g.x_advance.milli(),
            g.x_offset.milli(),
            g.y_offset.milli(),
            ARABIC_EXPECTED_NAMES[i]
        );
    }

    // ① 连写发生了：11 个码点 → 10 个字形（lam-alef 合成 1 个字形）
    assert_eq!(run.glyphs.len(), 10, "官方期望 10 个字形");
    assert!(
        run.glyphs.len() < text.chars().count(),
        "连写必须让字形数少于字符数：{} vs {}",
        run.glyphs.len(),
        text.chars().count()
    );

    // ② 逐字形与官方期望一致（gid / 簇 / advance / offset 四项全对）
    assert_eq!(gids, vec![22, 20, 8, 16, 17, 14, 17, 11, 15, 4], "gid 序列");
    assert_eq!(
        clusters,
        vec![20, 18, 16, 4, 4, 4, 4, 4, 0, 0],
        "簇 = UTF-8 字节索引（官方码点簇 ×2）"
    );
    assert_eq!(
        adv,
        vec![1655, 868, 1098, 0, 0, 0, 0, 1470, 0, 1585],
        "advance（设计单位 @scale=upem）"
    );
    assert_eq!(ox, vec![0, 0, 0, 148, 187, 883, 922, 0, 629, 0], "x_offset");
    assert_eq!(oy, vec![0, 0, 0, 0, 736, 1259, 736, 0, -10, 0], "y_offset");

    // ③ 形态断言：直接对官方字形名做判断，而不是"反正 gid 对上了"
    let contextual = ARABIC_EXPECTED_NAMES
        .iter()
        .filter(|n| n.ends_with(".init") || n.ends_with(".medi") || n.ends_with(".fina"))
        .count();
    let isolated = ARABIC_EXPECTED_NAMES
        .iter()
        .filter(|n| n.ends_with(".isol"))
        .count();
    assert_eq!(
        contextual, 5,
        "5 个连写形态：init×2（0633/0645）、medi×1（062A）、fina×2（06CC / lam-alef）"
    );
    assert_eq!(isolated, 0, "全连写文本里不该出现 isol 形态");
    // mark 字形必须零步进、只靠 offset 贴到基字上（advance/position 分离的直接证据）
    for (i, name) in ARABIC_EXPECTED_NAMES.iter().enumerate() {
        if name.starts_with("uni0") && name.len() == 7 {
            assert_eq!(adv[i], 0, "mark {name} 的 advance 必须为 0");
        }
    }
}

// ---------------------------------------------------------------- Step 3：中文几何等价

/// 设计单位 → 1/1000pt 的**精确**有理换算（四舍五入远离零）。
///
/// 这是本测试的"真值"，用来判定两条路径谁偏了——不是拿其中一条当参考。
fn exact_milli(design_units: i64, size_milli: i64, upem: i64) -> i64 {
    let n = design_units * size_milli;
    if n >= 0 {
        (n + upem / 2) / upem
    } else {
        (n - upem / 2) / upem
    }
}

/// skrifa 的 `advance_width` 在 `Size::unscaled()` 下返回**设计单位**（整数）。
fn design_advance(font: &FontRef<'_>, c: char) -> i64 {
    use skrifa::instance::{LocationRef, Size};
    use skrifa::MetadataProvider;
    let gid = outline::glyph_for(font, c).expect("cmap 必覆盖常用汉字");
    let gm = font.glyph_metrics(Size::unscaled(), LocationRef::default());
    i64::from(gm.advance_width(gid).unwrap_or(0.0) as i32)
}

#[test]
fn test_shape_chinese_geometry_equals_cmap_path() {
    let Some(bytes) = source_han_serif() else {
        println!(
            "[chinese] 跳过：assets/fonts/SourceHanSerifSC-Regular.otf 不在（bootstrap.sh 会拉）"
        );
        return;
    };
    let lesson = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/sample/lesson.txt"
    ))
    .expect("docs/sample/lesson.txt 必须存在");
    let chars = han_chars(&lesson);
    assert!(
        chars.len() >= 50,
        "样张里至少要有 50 个汉字，实际 {}",
        chars.len()
    );
    let sample: String = chars[..50].iter().collect();
    println!("[chinese] 样张前 50 汉字：{sample}");

    let spike_font = SpikeFont::new(bytes.clone(), 0).expect("思源宋体必须能加载");
    assert_eq!(spike_font.units_per_em(), 1000, "思源宋体的 upem");
    let font_ref = FontRef::new(&bytes).expect("skrifa 也要能读同一份字节");

    // ① 1/8pt 网格上（size_milli 能被 125 整除）：三条路径逐 milli 相等。
    //    10.5pt = 10500 milli = 672/64，是仓库正文默认字号，必须完全一致。
    for size_milli in [10_500, 11_000, 10_000] {
        assert_eq!(size_milli % 125, 0, "该档必须在 1/8pt 网格上");
        let size = Length::from_milli(size_milli);
        let run = spike_font
            .shape(&sample, size, &[])
            .expect("中文必须能整形");
        assert_eq!(
            run.glyphs.len(),
            50,
            "50 个汉字应得 50 个字形（@{size_milli} milli）"
        );
        for (i, c) in chars[..50].iter().enumerate() {
            let cmap_gid = outline::glyph_for(&font_ref, *c)
                .expect("cmap 覆盖")
                .to_u32();
            let hb = &run.glyphs[i];
            assert_eq!(
                hb.gid, cmap_gid,
                "#{i} {c} 的 gid 必须相同（@{size_milli}）"
            );
            let cmap_adv =
                outline::advance(&font_ref, outline::glyph_for(&font_ref, *c).unwrap(), size);
            assert_eq!(
                hb.x_advance,
                cmap_adv,
                "#{i} {c} 的 advance 必须逐 milli 相同（@{size_milli}）：hb {} vs cmap {}",
                hb.x_advance.milli(),
                cmap_adv.milli()
            );
            let exact = exact_milli(design_advance(&font_ref, *c), i64::from(size_milli), 1000);
            assert_eq!(
                i64::from(hb.x_advance.milli()),
                exact,
                "#{i} {c} 的 HB 值必须等于精确值"
            );
        }
        let total: i32 = run.glyphs.iter().map(|g| g.x_advance.milli()).sum();
        println!("[chinese] @{size_milli} milli-pt（1/8pt 网格）：50 字形 gid/advance 全等，行宽 {total} milli-pt");
    }

    // ② 网格**外**尺寸：HarfBuzz 仍等于精确值，**cmap 路径**才是偏的一方。
    //    机制：skrifa 的 `GlyphMetrics::advance_width` 结尾是 `self.fixed_scale.apply(advance)`，
    //    而 `Size::fixed_linear_scale` 注释明写 "FreeType computes a 16.16 scale factor that
    //    converts to 26.6"（skrifa-0.50/src/instance.rs:52-59）——cmap 路径自己就是 26.6 量化。
    //    这不是 HarfBuzz 引入的回归，是既有的精度缺陷；但它意味着 ADR-0018 验收第 2 条
    //    "任意尺寸几何不变"做不到，只能在 1/8pt 网格上成立。
    for size_milli in [12_345, 12_300, 9_900] {
        assert_ne!(size_milli % 125, 0, "该档必须不在 1/8pt 网格上");
        let size = Length::from_milli(size_milli);
        let run = spike_font
            .shape(&sample, size, &[])
            .expect("中文必须能整形");
        let mut worst_cmap = 0i64;
        for (i, c) in chars[..50].iter().enumerate() {
            let hb = i64::from(run.glyphs[i].x_advance.milli());
            let exact = exact_milli(design_advance(&font_ref, *c), i64::from(size_milli), 1000);
            assert_eq!(
                hb, exact,
                "#{i} {c}@{size_milli}：HB 必须等于精确值 {exact}，实际 {hb}"
            );
            let cmap = i64::from(
                outline::advance(&font_ref, outline::glyph_for(&font_ref, *c).unwrap(), size)
                    .milli(),
            );
            worst_cmap = worst_cmap.max((cmap - exact).abs());
        }
        println!("[chinese] @{size_milli} milli-pt（网格外）：HB = 精确值；cmap 路径最大偏 {worst_cmap} milli");
        assert!(
            worst_cmap >= 1,
            "@{size_milli}：cmap 路径在这里也该有 ≥1 milli 的量化偏差，实测 {worst_cmap}——机制说明可能过时了"
        );
        // 偏差是**单边**的：cmap 路径把 ppem 截断到 1/64pt（floor，不是四舍五入），
        // 所以它永远**偏小**，最多小 1/64pt = 15.625 milli。@9.9pt 实测 9（= 9.375 截断）。
        assert!(
            worst_cmap <= 16,
            "1/64pt 截断上界 15.625 milli，实测 {worst_cmap}"
        );
    }

    // ③ 全尺寸扫描：把 cmap 路径的偏差上界钉住（5pt–20pt，步长 0.01pt，单字「中」）
    let mut worst = 0i64;
    let mut worst_at = 0i32;
    let mut off_grid = 0usize;
    let mut overshoot = 0usize;
    let mut size_milli = 5_000i32;
    while size_milli <= 20_000 {
        let size = Length::from_milli(size_milli);
        let hb = i64::from(
            spike_font.shape("中", size, &[]).expect("整形").glyphs[0]
                .x_advance
                .milli(),
        );
        let exact = exact_milli(design_advance(&font_ref, '中'), i64::from(size_milli), 1000);
        assert_eq!(hb, exact, "@{size_milli}：HB 对 1em 字形必须给精确值");
        let cmap = i64::from(outline::advance(&font_ref, glyph_of(&font_ref, '中'), size).milli());
        let d = (cmap - exact).abs();
        if d > 0 {
            off_grid += 1;
        }
        if cmap > exact {
            overshoot += 1;
        }
        if d > worst {
            worst = d;
            worst_at = size_milli;
        }
        size_milli += 10;
    }
    println!(
        "[chinese] 5–20pt 扫描 1501 档：cmap 路径最大偏 {worst} milli（@{worst_at}），{off_grid} 档有偏差，{overshoot} 档偏大"
    );
    assert!(worst <= 16, "1/64pt 截断上界 15.625 milli，实测 {worst}");
    assert_eq!(
        overshoot, 0,
        "偏差必须是单边（cmap 只会偏小）：{overshoot} 档偏大，说明机制说明不对"
    );
}

fn glyph_of(font: &FontRef<'_>, c: char) -> skrifa::GlyphId {
    outline::glyph_for(font, c).expect("cmap 覆盖")
}

#[test]
fn test_shape_latin_kern_differs_from_cmap_path() {
    // 负控制：证明上面那条"中文等价"不是因为整形根本没生效。
    // 思源宋体对拉丁对 (A,V) 有 kern：默认特性下 HarfBuzz 会把 A 的 advance 压掉，
    // 而 cmap 路径（glyph_for + advance）只看字宽，永远给 7539。
    let Some(bytes) = source_han_serif() else {
        println!("[latin] 跳过：思源宋体不在");
        return;
    };
    let font_ref = FontRef::new(&bytes).expect("skrifa");
    let font = SpikeFont::new(bytes.clone(), 0).expect("harfrust");
    let size = Length::from_milli(10_500);

    let cmap_a = outline::advance(&font_ref, outline::glyph_for(&font_ref, 'A').unwrap(), size);
    let kerned = font.shape("AV", size, &[]).expect("拉丁整形");
    let no_kern: harfrust::Feature = "kern=0".parse().expect("feature 语法");
    let unkerned = font.shape("AV", size, &[no_kern]).expect("拉丁整形");

    println!(
        "[latin] A@10.5pt：cmap {} / HB 默认 {} / HB kern=0 {}",
        cmap_a.milli(),
        kerned.glyphs[0].x_advance.milli(),
        unkerned.glyphs[0].x_advance.milli()
    );
    assert_ne!(
        kerned.glyphs[0].x_advance, cmap_a,
        "默认特性下 (A,V) 的 kern 必须生效——否则这条负控制无效"
    );
    assert_eq!(
        unkerned.glyphs[0].x_advance, cmap_a,
        "关掉 kern 后必须回到 cmap 宽度（证明差异确实来自 kern，不是别的东西）"
    );
    assert_eq!(
        font.shape("AV", size, &[]).expect("拉丁整形").glyphs[1].x_advance,
        outline::advance(&font_ref, outline::glyph_for(&font_ref, 'V').unwrap(), size),
        "V 不在 kern 对的首位，宽度不该变"
    );
}

// ---------------------------------------------------------------- 26.6 路线的精度损失

#[test]
fn test_shape_266_route_loses_up_to_8_milli_per_glyph() {
    // 这是 T-20 最该被记住的一条实测：
    //   S = 字号×64（"26.6" 路线）→ HB 先把 du×S/upem 舍入到 1/64pt（半格 7.8125 milli）
    //   S = 字号 milli（本模块的选择）→ 输出直接就是 1/1000pt，零损失
    // 中文抓不到这个坑（CJK advance 恰好整 em、10.5pt 下 672 整除），**西文能抓到**。
    let Some(bytes) = source_han_serif() else {
        println!("[26.6] 跳过：思源宋体不在");
        return;
    };
    let font = SpikeFont::new(bytes.clone(), 0).expect("harfrust");
    let font_ref = FontRef::new(&bytes).expect("skrifa");
    let exact = outline::advance(
        &font_ref,
        outline::glyph_for(&font_ref, 'A').unwrap(),
        Length::from_milli(10_500),
    );

    // A 的设计单位 718；718 × 672 / 1000 = 482.496 → HB 给 482 个 1/64pt
    let route_266 = font
        .shape("A", Length::from_milli(672), &[])
        .expect("26.6 路线整形")
        .glyphs[0]
        .x_advance;
    let converted = hb266_to_milli(route_266.milli());
    let diff = (converted.milli() - exact.milli()).abs();

    println!(
        "[26.6] A@10.5pt：精确 {} / 26.6 路线 {} 个 1/64pt → {} milli（差 {diff}）",
        exact.milli(),
        route_266.milli(),
        converted.milli()
    );
    assert_eq!(route_266.milli(), 482, "HB 在 scale=672 下对 A 的输出");
    assert_eq!(converted.milli(), 7531, "hb266_to_milli(482)");
    assert_eq!(exact.milli(), 7539, "cmap 路径给 7539");
    // 内容等式：差必须恰好是 |7531 − 7539| = 8（= 半格 7.8125 向上取整）。
    // 差变了说明要么 HB 换了舍入方向，要么 cmap 路径换了 ppem 截断方式——两种都要人看一眼。
    assert_eq!(
        diff, 8,
        "26.6 路线对 A@10.5pt 的损失必须恰好 8 milli（实测 {diff}）"
    );
}

#[test]
fn test_shape_rejects_bad_size_and_bad_font() {
    let font = SpikeFont::new(ARABIC_FONT.to_vec(), 0).expect("加载");
    assert_eq!(
        font.shape("ا", Length::ZERO, &[]).err(),
        Some(SpikeError::BadSize),
        "字号为 0 必须报错而不是 panic"
    );
    assert_eq!(
        font.shape("ا", Length::from_milli(-1), &[]).err(),
        Some(SpikeError::BadSize)
    );
    assert_eq!(
        SpikeFont::new(vec![0u8; 8], 0).err(),
        Some(SpikeError::FontUnreadable),
        "坏字体字节必须报错而不是 panic"
    );
}
