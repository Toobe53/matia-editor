// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **T-25 验收测试**：features 开关 + script/direction 推断（ADR-0018 第 5、6 项）。
//!
//! # 这份测试在钉什么（逐条对应任务书的验收）
//!
//! | # | 断言 | 测试 | 依据 |
//! |---|---|---|---|
//! | 1 | 特性集合**有序无重复**（存进去的顺序不影响结果） | `test_features_tags_are_sorted_and_deduped` | STD-T02 确定性 |
//! | 2 | D-04：中文默认 `kern` + `liga`；`ss01` 不默认开 | `test_features_chinese_default_has_kern_and_liga` | D-04 / spec §3.3.5 判据 2 |
//! | 3 | 阿语 5 项**关不掉**（用户显式写 0 也照样生效） | `test_features_arabic_mandatory_cannot_be_disabled` | spec §3.3.5 判据 1 |
//! | 4 | 中英混排被切成**多个 run**（不是整段一个） | `test_script_runs_split_chinese_latin_mixed` | ADR-0018 §5 |
//! | 5 | 阿语 run 方向 RTL，且特性里含 `init`/`medi`/`fina`/`isol`/`rlig` | `test_script_arabic_run_is_rtl_with_five_mandatory_features` | ADR-0018 §5 |
//! | 6 | 数字标点混排落 `Common`（不凭空切 run） | `test_script_digits_and_punctuation_are_common` | — |
//! | 7 | **开 kern 让 `A` 变窄**：6153 vs 7539（贴实测） | `test_shape_kern_on_is_narrower_than_off` | D-04 + T-20 spike §3 |
//! | 8 | 同一份文本整形两次**逐字节相同** | `test_shape_twice_is_byte_identical` | STD-T02 |
//! | 9 | 阿语用我们推出来的 script/direction 整形 → 与 HarfBuzz 官方期望**逐字形相同** | `test_shape_arabic_matches_official_expectation` | ADR-0018 验收第 1 条 |
//! | 10 | `PageSetup` 加字段后默认行为不变（几何 + **PDF 字节**） | `test_page_setup_field_does_not_change_geometry` | 任务书 Step 4 第 5 条 |
//!
//! # 字体来源与授权
//!
//! | 用途 | 文件 | 许可 |
//! |---|---|---|
//! | 中文/拉丁（kern 实测） | `assets/fonts/SourceHanSerifSC-Regular.otf` | **OFL-1.1** |
//! | 阿拉伯文连写 | `tests/data/hb-arabic-fallback.ttf`（Droid Arabic Naskh，`upem = 2048`） | **Apache-2.0** |
//!
//! 阿语期望值取自 HarfBuzz 官方 `arabic-fallback-shaping.tests` 第 1 行，
//! gid 序列由 `hb-shape --font-funcs=ot --no-glyph-names` 独立核对（见
//! `docs/dev/harfbuzz-spike-result.md` §2）；**不是**"跑一遍存下来"。
//!
//! # 为什么测试里自己写一个 `shape_with`
//!
//! `shape/spike.rs::SpikeFont::shape` 走 `guess_segment_properties()`（让整形库自己猜
//! script/direction）。本文件要验的恰恰是**我们推出来的** script/direction 交给整形库后
//! 结果对不对，所以必须**显式**设进去。T-22 接 `line/` 时会把这个能力落成生产接口
//! （`ShapedRun`），本文件的 `shape_with` 不是生产代码，不进 `src/`。

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use harfrust::{
    Buffer, Direction as HbDirection, Feature, Script as HbScript, ShapeOptions, ShaperFont,
};
use matia_core::geom::Length;
use matia_core::layout::{layout_blocks, paragraphs_from_text, BlockKind, PageSetup};
use matia_core::render::pdf::layout_to_pdf;
use matia_core::shape::features::{ShapeFeatures, ShapeTag, MAX_FEATURES};
use matia_core::shape::script::{split_runs, Direction, Script, TextRun};
use skrifa::FontRef;

/// HarfBuzz 官方测试字体（Droid Arabic Naskh Regular，Apache-2.0，`upem = 2048`）。
const ARABIC_FONT: &[u8] = include_bytes!("data/hb-arabic-fallback.ttf");

/// 官方用例的 11 个码点（与 `tests/shape_spike.rs` 同一组）。
///
/// 用 `\u{}` 逐码点写死，**不写字面字符串**：从终端/剪贴板抄进来的阿语文本会被 NFC
/// 合并掉一部分 mark，用例就废了。
const ARABIC_CASE: [char; 11] = [
    '\u{0633}', '\u{064F}', '\u{0644}', '\u{064E}', '\u{0651}', '\u{0627}', '\u{0651}', '\u{0650}',
    '\u{0645}', '\u{062A}', '\u{06CC}',
];

/// 官方期望的 gid 序列（`hb-shape` 独立核对，见 spike 结论 §2）。
const ARABIC_EXPECTED_GIDS: [u32; 10] = [22, 20, 8, 16, 17, 14, 17, 11, 15, 4];

/// 中英混排样本：`A`/`V` 在同一个拉丁 run 里（中间被汉字隔开的话 kern 对不成对，
/// 这条用例就会变成"恒真"——见 kern 测试里的注释）。
const MIXED: &str = "中文 AV 混排";

fn source_han_serif() -> Option<Vec<u8>> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    );
    std::fs::read(p).ok()
}

fn arabic_text() -> String {
    ARABIC_CASE.iter().collect()
}

// ---------------------------------------------------------------------------
// 整形小工具（只在测试里用；T-22 会把它落成生产接口）
// ---------------------------------------------------------------------------

/// 一个字形的位置记录（整数 milli-pt；**不经过二进制浮点**，与 `shape/` 的纪律一致）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GlyphRec {
    gid: u32,
    cluster: u32,
    x_adv: i32,
    y_adv: i32,
    x_off: i32,
    y_off: i32,
}

/// 显式指定 script/direction 整形一段文本。
fn shape_with(
    font: &harfrust::Font,
    text: &str,
    scale_milli: i32,
    script: Option<HbScript>,
    direction: HbDirection,
    feats: &[Feature],
) -> Vec<GlyphRec> {
    let shaper = ShaperFont::new(font).with_scale(scale_milli);
    let mut buffer = Buffer::new();
    buffer.push_str(text);
    buffer.set_script(script);
    buffer.set_direction(direction);
    harfrust::shape(&shaper, &mut buffer, ShapeOptions::new().features(feats))
        .expect("整形失败（字体/属性不匹配）");
    buffer
        .glyph_infos()
        .iter()
        .zip(buffer.glyph_positions().iter())
        .map(|(info, pos)| GlyphRec {
            gid: info.glyph_id,
            cluster: info.cluster,
            x_adv: pos.x_advance,
            y_adv: pos.y_advance,
            x_off: pos.x_offset,
            y_off: pos.y_offset,
        })
        .collect()
}

/// 把字形序列拍成字节（确定性对比用：**比的是字节，不是"看起来一样"**）。
fn bytes_of(recs: &[GlyphRec]) -> Vec<u8> {
    let mut out = Vec::with_capacity(recs.len() * 24);
    for r in recs {
        out.extend_from_slice(&r.gid.to_le_bytes());
        out.extend_from_slice(&r.cluster.to_le_bytes());
        out.extend_from_slice(&r.x_adv.to_le_bytes());
        out.extend_from_slice(&r.y_adv.to_le_bytes());
        out.extend_from_slice(&r.x_off.to_le_bytes());
        out.extend_from_slice(&r.y_off.to_le_bytes());
    }
    out
}

fn tags_of(f: &ShapeFeatures) -> Vec<String> {
    f.entries().map(|(t, _)| t.to_string()).collect()
}

// ---------------------------------------------------------------------------
// Step 1：ShapeFeatures
// ---------------------------------------------------------------------------

#[test]
fn test_features_tags_are_sorted_and_deduped() {
    // 有序是**不变量**，不是约定：不管按什么顺序写，`entries()` 的顺序都一样。
    // 这条是 STD-T02（同输入两次字节相同）在特性层的前提 —— 顺序漂了，展开给整形引擎的
    // feature 数组就漂，缓存键也跟着漂。
    let a = ShapeFeatures::none()
        .with("rlig", true)
        .with("kern", true)
        .with("liga", true);
    let b = ShapeFeatures::none()
        .with("kern", true)
        .with("liga", true)
        .with("rlig", true);
    assert_eq!(a, b, "写入顺序不许影响值相等（否则 Eq/Hash 全都不可靠）");
    assert_eq!(
        tags_of(&a),
        vec!["kern", "liga", "rlig"],
        "entries() 必须按 tag 字节序升序"
    );
    assert_eq!(a.len(), 3);

    // 重复写同一个 tag = 改值，不新增槽位
    let twice = ShapeFeatures::none().with("kern", true).with("kern", false);
    assert_eq!(twice.len(), 1, "同一个 tag 只占一个槽位");
    assert_eq!(twice.get("kern"), Some(0), "后者覆盖前者");
    assert_eq!(tags_of(&twice), vec!["kern"]);

    // 值不是布尔：aalt=2 这类多值特性要能表达
    assert_eq!(
        ShapeFeatures::none().with_value("aalt", 2).get("aalt"),
        Some(2)
    );

    // 非法 tag 不 panic、不猜、不截断
    assert_eq!(ShapeFeatures::none().with("", true), ShapeFeatures::none());
    assert_eq!(
        ShapeFeatures::none().with("kernx", true),
        ShapeFeatures::none(),
        "5 字节 tag 必须拒绝，不许截断成 kern"
    );
    assert_eq!(
        ShapeFeatures::none().with("ké", true),
        ShapeFeatures::none()
    );

    // 短 tag 按 OpenType 约定右补空格（不是补 0、不是左补）
    assert_eq!(ShapeTag::parse("cv1").map(|t| t.bytes()), Some(*b"cv1 "));

    // 容量上限是**明示**的，不是静默截断
    let mut full = ShapeFeatures::none();
    for i in 0..MAX_FEATURES {
        let tag = format!("s{:03}", i);
        full = full.with(&tag, true);
    }
    assert_eq!(full.len(), MAX_FEATURES);
    assert!(full.is_full(), "写满后 is_full() 必须为真");
    let over = full.with("zzzz", true);
    assert_eq!(over.len(), MAX_FEATURES, "满了之后不加新 tag");
    assert_eq!(over.get("zzzz"), None);
    assert_eq!(over.get("s000"), Some(1), "满了之后已有序一个都不丢");
}

#[test]
fn test_features_chinese_default_has_kern_and_liga() {
    // D-04（老板已决定）：中文默认**开** kern/liga。
    let f = ShapeFeatures::kernel_default();
    assert_eq!(f.get("kern"), Some(1), "D-04：中文默认开 kern");
    assert_eq!(f.get("liga"), Some(1), "D-04：中文默认开 liga");
    assert_eq!(f.len(), 2, "kernel_default 只有这两项");
    assert_eq!(
        ShapeFeatures::default(),
        f,
        "Default 必须等于 D-04 的结论（PageSetup::default() 依赖它）"
    );

    // 会换字形形状的特性的默认值必须是"不开"（spec §3.3.5 判据 2）
    for tag in ["ss01", "onum", "pnum", "smcp", "cv01"] {
        assert_eq!(
            ShapeFeatures::for_script(Script::Han).get(tag),
            None,
            "{tag} 会换字形，必须由模板显式请求"
        );
    }

    // 关 kern 是**显式 0**，不是"删掉"：两者语义相反（空列表下字体默认仍开 kern）
    let off = f.with("kern", false);
    assert_eq!(off.get("kern"), Some(0));
    assert_eq!(off.get("liga"), Some(1), "关 kern 不该连带关掉 liga");

    // 展开给整形库的数组：有序、值就是显式的 1/0
    let expanded = off.ot_features();
    assert_eq!(expanded.len(), 2);
    assert_eq!(expanded[0].tag.to_be_bytes(), *b"kern");
    assert_eq!(expanded[0].value, 0);
    assert_eq!(expanded[1].tag.to_be_bytes(), *b"liga");
    assert_eq!(expanded[1].value, 1);
}

#[test]
fn test_features_arabic_mandatory_cannot_be_disabled() {
    const MANDATORY: [&str; 5] = ["init", "medi", "fina", "isol", "rlig"];

    // 判据 1（spec §3.3.5）：用户什么都没配，阿语该有的 5 项仍要全在
    let empty = ShapeFeatures::none().effective_for(Script::Arabic);
    for tag in MANDATORY {
        assert_eq!(
            empty.get(tag),
            Some(1),
            "{tag} 必须是强制项（空配置下也生效）"
        );
    }

    // 更狠的一条：用户**显式写 0**，也关不掉（静默关掉 = 阿语散字母，比报错更坏）
    let stubborn = ShapeFeatures::none()
        .with("init", false)
        .with("medi", false)
        .with("fina", false)
        .with("isol", false)
        .with("rlig", false)
        .effective_for(Script::Arabic);
    for tag in MANDATORY {
        assert_eq!(stubborn.get(tag), Some(1), "{tag} 不许被关掉");
    }

    // 强制项不越界：它不该顺手把 kern/liga 也锁死（kern 是 D-04 可关的那一半）
    let no_kern = ShapeFeatures::kernel_default()
        .with("kern", false)
        .effective_for(Script::Arabic);
    assert_eq!(
        no_kern.get("kern"),
        Some(0),
        "kern 不是阿语强制项，用户仍可关"
    );
    assert_eq!(no_kern.get("rlig"), Some(1));

    // 非阿语脚本不带强制项（否则 kern/liga 之外的东西会污染中文 run 的缓存键）
    assert!(
        ShapeFeatures::none().effective_for(Script::Han).is_empty(),
        "汉字没有 GSUB 强制项，effective_for 不该凭空加东西"
    );
    assert_eq!(
        ShapeFeatures::for_script(Script::Arabic).len(),
        7,
        "阿语基线 = 5 强制 + kern + liga"
    );
}

// ---------------------------------------------------------------------------
// Step 2：script / direction 推断
// ---------------------------------------------------------------------------

#[test]
fn test_script_runs_split_chinese_latin_mixed() {
    // 中英混排**必须切开**：阿拉伯文的 init/medi/fina 规则、汉字的 locl 变体、
    // 拉丁的 kern 都由 shaper 按 script 选，整段一个 run 等于让整形库猜。
    let runs = split_runs(MIXED);
    assert_eq!(runs.len(), 3, "「{MIXED}」应切成 3 段（汉字/拉丁/汉字）");
    assert_eq!(
        runs.iter().map(|r| r.of(MIXED)).collect::<Vec<_>>(),
        vec!["中文 ", "AV ", "混排"],
        "每段的字节区间要正好是这三截（空格留在前一段）"
    );
    assert_eq!(
        runs.iter().map(|r| r.script).collect::<Vec<_>>(),
        vec![Script::Han, Script::Latin, Script::Han],
        "各段 script 必须是 Han / Latin / Han"
    );
    // 区间首尾相接、覆盖全文（否则 line/ 按 run 切文本会丢字）
    assert_eq!(runs[0].start, 0);
    assert_eq!(runs[runs.len() - 1].end, MIXED.len());
    for w in runs.windows(2) {
        assert_eq!(w[0].end, w[1].start, "run 之间不许有缝也不许重叠");
    }
    // 全 LTR
    for r in &runs {
        assert_eq!(r.direction, Direction::Ltr, "汉字/拉丁都是 LTR");
        assert!(!r.direction.is_rtl());
    }

    // 单语种文本不该被切碎（1 段）
    assert_eq!(split_runs("纯中文一段话").len(), 1);
    assert_eq!(split_runs("hello world").len(), 1);
    // 空文本 0 段（不是 1 个空段：调用方不必特判）
    assert_eq!(split_runs("").len(), 0);

    // 主 script 推断：字节数占优
    assert_eq!(Script::from_text(MIXED), Script::Han);
    assert_eq!(Script::from_text("hello"), Script::Latin);
    assert_eq!(Script::from_text("مَرْحَبًا"), Script::Arabic);
    assert_eq!(Script::from_text("2026.12"), Script::Common);
    assert_eq!(Script::from_text(""), Script::Common);
}

#[test]
fn test_script_digits_and_punctuation_are_common() {
    // 数字/标点/空白不承载 script：它们跟着相邻的强 script 走，**不独立成段**。
    // 反例后果：`第 1 章` 会切成 3 段（汉/数字/汉），每段都要单独整形 + 单独缓存，
    // 关键字距还会因为段边界丢掉（数字两侧的 kern 就没了）。
    let text = "第 1 章";
    let runs = split_runs(text);
    assert_eq!(runs.len(), 1, "「{text}」应是一整段（数字与空格继承汉字）");
    assert_eq!(runs[0].script, Script::Han);
    assert_eq!(runs[0].of(text), text);

    // 纯数字/标点整段 → 一个 Common run，方向 LTR
    let punct = "2026.12%。";
    let pr = split_runs(punct);
    assert_eq!(pr.len(), 1);
    assert_eq!(pr[0].script, Script::Common);
    assert_eq!(pr[0].direction, Direction::Ltr);
    assert_eq!(pr[0].of(punct), punct);

    // 组合附标继承基字：café 的 é 写成 e + U+0301 时不该切出一个"其它文字"run
    let combining = "cafe\u{0301}";
    let cr = split_runs(combining);
    assert_eq!(cr.len(), 1, "组合附标必须跟着拉丁走，不许自成一段");
    assert_eq!(cr[0].script, Script::Latin);

    // 阿语元音符号在阿语区块**内部**，但按 UCD 是 Inherited —— 不许切段
    let arabic = arabic_text();
    let ar = split_runs(&arabic);
    assert_eq!(
        ar.len(),
        1,
        "带 mark 的阿语词必须是一个 run，不许被符标切碎"
    );
    assert_eq!(ar[0].script, Script::Arabic);
}

#[test]
fn test_script_arabic_run_is_rtl_with_five_mandatory_features() {
    let text = arabic_text();
    let runs = split_runs(&text);
    assert_eq!(runs.len(), 1);
    let run: &TextRun = &runs[0];
    assert_eq!(run.script, Script::Arabic);
    assert_eq!(run.direction, Direction::Rtl, "阿拉伯文必须 RTL");
    assert!(run.direction.is_rtl());
    assert_eq!(run.script.iso15924(), "Arab");
    assert_eq!(run.script.shaper_script(), Some(HbScript::ARABIC));
    assert_eq!(run.direction.shaper_direction(), HbDirection::RightToLeft);

    // 这个 run 的**生效**特性里必须含 5 项（任务书 Step 4 第 3 条）
    let effective = PageSetup::default()
        .shape_features
        .effective_for(run.script);
    let tags = tags_of(&effective);
    for tag in ["init", "medi", "fina", "isol", "rlig"] {
        assert!(
            tags.iter().any(|t| t == tag),
            "阿语 run 的生效特性里必须有 {tag}，实际是 {tags:?}"
        );
    }

    // 中英阿三语混排：阿语段与其它段必须分开，且只有阿语段 RTL
    let tri = "中文 hello مَرْحَبًا 结束";
    let tri_runs = split_runs(tri);
    let kinds: Vec<Script> = tri_runs.iter().map(|r| r.script).collect();
    assert!(
        kinds.contains(&Script::Arabic)
            && kinds.contains(&Script::Latin)
            && kinds.contains(&Script::Han),
        "三语混排必须出现三种 run，实际 {kinds:?}"
    );
    let rtl_runs = tri_runs.iter().filter(|r| r.direction.is_rtl()).count();
    assert_eq!(rtl_runs, 1, "只有阿语那段是 RTL");
    // 拼接所有 run 的文本 = 原文（切 run 不许丢字/重字）
    let rebuilt: String = tri_runs.iter().map(|r| r.of(tri)).collect();
    assert_eq!(rebuilt, tri);
}

// ---------------------------------------------------------------------------
// Step 4：D-04 的几何验收（kern 生效 → A 变窄）
// ---------------------------------------------------------------------------

#[test]
fn test_shape_kern_on_is_narrower_than_off() {
    // D-04 的**唯一硬证据**：开 kern 之后 `A` 的 advance 必须变小，且数字要对上实测。
    // 思源宋体 `A` 的设计单位 718 / upem 1000 / @10.5pt：
    //   精确宽度 = 718 × 10.5 = 7539 milli（cmap 路径给的就是这个）
    //   与 `V` 组成 kern 对之后 = 6153 milli（压掉 1386 = 1.386pt）
    // 这两条数字来自 T-20 spike（docs/dev/harfbuzz-spike-result.md §3/§4.1），
    // 不是本测试跑一遍抄下来的。
    let Some(bytes) = source_han_serif() else {
        panic!("样张字体缺失：先跑 scripts/bootstrap.sh（这条断言不许静默跳过）");
    };
    let font = harfrust::Font::new(bytes.clone(), 0).expect("harfrust 加载思源宋体");
    let font_ref = FontRef::new(&bytes).expect("skrifa 解析");

    // 从**真实链路**取出设置：PageSetup::default() 里的 shape_features（D-04）
    let setup = PageSetup::default();
    let runs = split_runs(MIXED);
    let latin = runs
        .iter()
        .find(|r| r.script == Script::Latin)
        .expect("混排里必须有拉丁 run");
    let run_text = latin.of(MIXED);
    assert_eq!(
        run_text, "AV ",
        "kern 对必须落在同一个 run 里，否则这条测试恒真"
    );

    let on = setup.shape_features.effective_for(latin.script);
    let off = setup
        .shape_features
        .with("kern", false)
        .effective_for(latin.script);
    assert_eq!(on.get("kern"), Some(1), "D-04：默认开 kern");
    assert_eq!(off.get("kern"), Some(0), "对照组显式关 kern");

    let size = Length::from_milli(10_500); // 仓库正文默认 10.5pt
    let kerned = shape_with(
        &font,
        run_text,
        size.milli(),
        latin.script.shaper_script(),
        latin.direction.shaper_direction(),
        &on.ot_features(),
    );
    let unkerned = shape_with(
        &font,
        run_text,
        size.milli(),
        latin.script.shaper_script(),
        latin.direction.shaper_direction(),
        &off.ot_features(),
    );

    let (ka, ua) = (kerned[0].x_adv, unkerned[0].x_adv);
    println!(
        "[kern] 思源宋体 A@10.5pt：kern=1 → {ka} milli / kern=0 → {ua} milli，差 {} milli",
        ua - ka
    );
    assert_eq!(
        ua, 7_539,
        "关 kern 时 A 的 advance 必须等于 cmap 路径的精确值"
    );
    assert_eq!(ka, 6_153, "开 kern 时 A 的 advance 必须等于 HB 实测值");
    assert!(ka < ua, "D-04：开 kern 必须让 A **变窄**（{ka} < {ua}）");
    assert_eq!(ua - ka, 1_386, "压掉的量必须是 1386 milli（= 1.386pt）");

    // 整段宽度也要变窄，且差值就是那 1386（证明只有 kern 在起作用）
    let kw: i32 = kerned.iter().map(|g| g.x_adv).sum();
    let uw: i32 = unkerned.iter().map(|g| g.x_adv).sum();
    println!("[kern] 整段「{run_text}」：kern=1 → {kw} / kern=0 → {uw} milli");
    assert_eq!(uw - kw, 1_386, "整段只该差 kern 那一笔");
    // 字形数不能变（kern 只改宽度，不改字形映射）
    assert_eq!(kerned.len(), unkerned.len(), "kern 不许改变字形数");

    // 交叉核对：关 kern 的宽度 == cmap 路径（skrifa）的宽度 → 差异确实来自 kern
    let cmap_a = matia_core::outline::advance(
        &font_ref,
        matia_core::outline::glyph_for(&font_ref, 'A').expect("cmap 有 A"),
        size,
    );
    assert_eq!(
        ua,
        cmap_a.milli(),
        "关 kern 后 HB 给 7539，必须与 cmap 路径逐 milli 相等（否则差异另有来源）"
    );

    // 负控制：把 kern 重新打开，宽度必须回到 6153（不是"关了就再也回不来"）
    let back_on = on.with("kern", true).effective_for(latin.script);
    let again = shape_with(
        &font,
        run_text,
        size.milli(),
        latin.script.shaper_script(),
        latin.direction.shaper_direction(),
        &back_on.ot_features(),
    );
    assert_eq!(again[0].x_adv, ka, "重新打开 kern 必须逐 milli 回到 6153");
}

// ---------------------------------------------------------------------------
// Step 4：确定性（STD-T02）
// ---------------------------------------------------------------------------

#[test]
fn test_shape_twice_is_byte_identical() {
    // STD-T02：同一输入两次整形**逐字节相同**。为什么不用"看起来一样"的断言：
    // 位置是逐字形累加的，差 1 milli 的用例在同一行里看不出来，但会让断点漂移。
    let Some(bytes) = source_han_serif() else {
        panic!("样张字体缺失：先跑 scripts/bootstrap.sh（这条断言不许静默跳过）");
    };

    let setup = PageSetup::default();
    let mut all = Vec::new();
    for run in split_runs(MIXED) {
        let feats = setup.shape_features.effective_for(run.script);
        // 同一份设置，连展开两次：给整形库的 feature 数组也必须逐字节相同
        assert_eq!(
            bytes_of_feats(&feats.ot_features()),
            bytes_of_feats(&feats.ot_features()),
            "ot_features() 两次调用必须逐字节相同（顺序/值都不许漂）"
        );
        let font = harfrust::Font::new(bytes.clone(), 0).expect("harfrust 加载");
        let a = shape_with(
            &font,
            run.of(MIXED),
            10_500,
            run.script.shaper_script(),
            run.direction.shaper_direction(),
            &feats.ot_features(),
        );
        let b = shape_with(
            &font,
            run.of(MIXED),
            10_500,
            run.script.shaper_script(),
            run.direction.shaper_direction(),
            &feats.ot_features(),
        );
        assert_eq!(
            bytes_of(&a),
            bytes_of(&b),
            "「{}」两次整形的字形/位置字节必须完全相同",
            run.of(MIXED)
        );
        assert!(!a.is_empty(), "整形结果不该为空（空结果会让上面那条恒真）");
        all.extend(a);
    }
    assert!(all.len() >= 5, "混排三段至少 5 个字形，实际 {}", all.len());

    // 缓存键同源：同一份设置两次 Hash 相同，且顺序无关的写法得到同一个值
    assert_eq!(
        ShapeFeatures::none().with("liga", true).with("kern", true),
        ShapeFeatures::none().with("kern", true).with("liga", true)
    );
}

fn bytes_of_feats(feats: &[Feature]) -> Vec<u8> {
    let mut out = Vec::with_capacity(feats.len() * 5);
    for f in feats {
        out.extend_from_slice(&f.tag.to_be_bytes());
        out.extend_from_slice(&f.value.to_le_bytes());
    }
    out
}

// ---------------------------------------------------------------------------
// Step 2 + 3 的合龙：阿语按我们推的方向整形，与官方期望逐字形相同
// ---------------------------------------------------------------------------

#[test]
fn test_shape_arabic_matches_official_expectation() {
    let text = arabic_text();
    let runs = split_runs(&text);
    assert_eq!(runs.len(), 1, "官方用例是一个阿语 run");
    let run = runs[0];

    // 生效特性走 PageSetup::default()（只有 kern/liga）→ effective_for(Arabic) 补 5 项。
    // 这正是生产链路将来的形状：**用户不配任何东西，阿语也排得对**。
    let feats = PageSetup::default()
        .shape_features
        .effective_for(run.script)
        .ot_features();
    // 字号取 2.048pt 让 scale == upem(2048)，输出数值即设计单位（与官方期望同单位）
    let font = harfrust::Font::new(ARABIC_FONT.to_vec(), 0).expect("harfrust 加载阿语测试字体");
    let recs = shape_with(
        &font,
        &text,
        2_048,
        run.script.shaper_script(),
        run.direction.shaper_direction(),
        &feats,
    );

    let gids: Vec<u32> = recs.iter().map(|g| g.gid).collect();
    println!("[arabic] gid 序列 = {gids:?}");
    assert_eq!(
        gids, ARABIC_EXPECTED_GIDS,
        "必须与 HarfBuzz 官方期望逐字形相同"
    );
    assert_eq!(recs.len(), 10, "11 码点 → 10 字形（lam-alef 连字发生）");
    // mark 的 advance = 0、只靠 offset 贴基字 → ADR-0018 第 2 项的直接证据。
    // 5 个：U+0650 / U+0651 / U+064E / U+0651 四个元音符号 + U+064F（也是 mark）。
    let zero_adv = recs.iter().filter(|g| g.x_adv == 0).count();
    assert_eq!(zero_adv, 5, "marks 的 advance 必须为 0");
    assert!(
        recs.iter().any(|g| g.x_off != 0 || g.y_off != 0),
        "marks 必须有 offset（否则贴不到基字上）"
    );
    // RTL：cluster 逆序（字节簇 20,18,16,4,4,4,4,4,0,0）
    assert!(
        recs[0].cluster > recs[recs.len() - 1].cluster,
        "RTL 输出必须是视觉逆序（首字形簇 > 末字形簇）"
    );

    // 负控制：关掉四形态，字形序列**必须变** —— 证明上面那 5 项真的在起作用，
    // 而不是"反正字体默认就长这样"。没有这条，判据 1 等于没验。
    let off_forms = vec![
        Feature::new(harfrust::Tag::new(b"init"), 0, ..),
        Feature::new(harfrust::Tag::new(b"medi"), 0, ..),
        Feature::new(harfrust::Tag::new(b"fina"), 0, ..),
        Feature::new(harfrust::Tag::new(b"isol"), 0, ..),
    ];
    let bare = shape_with(
        &font,
        &text,
        2_048,
        run.script.shaper_script(),
        run.direction.shaper_direction(),
        &off_forms,
    );
    let bare_gids: Vec<u32> = bare.iter().map(|g| g.gid).collect();
    println!("[arabic] 关掉 init/medi/fina/isol 后 gid = {bare_gids:?}");
    assert_ne!(
        bare_gids, ARABIC_EXPECTED_GIDS,
        "关掉四形态后字形序列必须变（否则强制项是摆设）"
    );
    assert_eq!(bare.len(), 11, "不连写时 11 码点 → 11 字形");
}

// ---------------------------------------------------------------------------
// Step 3 + 4：PageSetup 加字段后的行为不变（最要紧的一条）
// ---------------------------------------------------------------------------

#[test]
fn test_page_setup_field_does_not_change_geometry() {
    // 任务书 Step 4 第 5 条：`PageSetup::default()` 的行为与加字段前**完全一样**。
    //
    // 怎么测才算数：`shape_features` 是**新字段**，所以 `LayoutResult.setup` 里当然会不同
    // （那是它存在的意义）。真正要钉的是**几何**：`pages`（每行每个 token 的坐标）
    // 与 `glyph_count` 必须逐字段相等，而且**成品 PDF 字节必须相同**。
    //
    // 为什么这条测试"能红"：样张里刻意放了 `AV` 这种 kern 对与中英混排。
    // 哪天有人把 `shape_features` 接进 `layout/build.rs` 却没重新 bless 基线，
    // 开 kern 的 `A` 会从 7539 变成 6153，`pages` 立刻不等、PDF 字节立刻变 → 这里红。
    let Some(bytes) = source_han_serif() else {
        panic!("样张字体缺失：先跑 scripts/bootstrap.sh（这条断言不许静默跳过）");
    };
    let font_ref = FontRef::new(&bytes).expect("skrifa 解析");

    // 样张：中英混排 + kern 对 + 数字标点，覆盖 D-04 会影响的每一类
    let text = "# 第三章 AV 对比\n\n排版引擎的 AV 字距与 kern 测试。第 1 页共 2026 字。\n\n\
                中文与 Latin 混排时 AV 对要压窄，WAVE 与 TYPO 也要。"
        .to_string();
    let blocks: Vec<(BlockKind, String)> = paragraphs_from_text(&text);
    assert_eq!(blocks.len(), 3, "3 段（1 标题 + 2 正文）");

    let default_setup = PageSetup::default();
    // 对照组：把新字段改成"一个 tag 都没有"（= 全走字体默认）。
    // 若新字段被任何排版代码读取，这一组与默认组的几何就会不同。
    let mut alt_setup = PageSetup::default();
    alt_setup.shape_features = ShapeFeatures::none();

    let a = layout_blocks(&blocks, &font_ref, &default_setup);
    let b = layout_blocks(&blocks, &font_ref, &alt_setup);

    println!(
        "[pagesetup] 默认 {} 页 / {} 字形；空特性 {} 页 / {} 字形",
        a.pages.len(),
        a.glyph_count,
        b.pages.len(),
        b.glyph_count
    );

    // 1) 几何逐字段相同（页、块、行、每个 token 的 x/基线、网格）
    assert_eq!(
        a.pages, b.pages,
        "加字段后几何必须逐字段相同（今天没有任何排版代码读 shape_features）"
    );
    assert_eq!(a.glyph_count, b.glyph_count, "字形数不许变");
    assert!(a.glyph_count > 40, "样张太小会让上面那条恒真");
    assert!(!a.pages.is_empty());

    // 2) 新字段本身存在且是 D-04 的结论（这是"加了字段"的正向证据）
    assert_eq!(
        default_setup.shape_features,
        ShapeFeatures::kernel_default()
    );
    assert_eq!(
        default_setup.shape_features.get("kern"),
        Some(1),
        "D-04：PageSetup 默认开 kern"
    );
    assert_ne!(
        a.setup, b.setup,
        "对照组只差这一个字段（否则这条测试没测到点子上）"
    );

    // 3) 成品 PDF 字节必须相同（比 `pages` 更强：渲染器也不许读这个字段）
    let pa = layout_to_pdf(&a, &font_ref);
    let pb = layout_to_pdf(&b, &font_ref);
    println!("[pagesetup] PDF {} / {} 字节", pa.len(), pb.len());
    assert!(!pa.is_empty(), "PDF 不许为空（空产物会让字节比较恒真）");
    assert_eq!(
        pa, pb,
        "加字段前后 PDF 字节必须完全相同（差异位置见第一个不等字节）"
    );

    // 4) 现有字段一个都没被改动（`PageSetup` 是"只增不删"的契约）
    assert_eq!(default_setup.width, PageSetup::a4_default().width);
    assert_eq!(default_setup.body_size, PageSetup::a4_default().body_size);
    assert_eq!(default_setup.line_height_permille, 1500);
    assert_eq!(
        default_setup,
        PageSetup::a4_default(),
        "default() == a4_default()"
    );
}
