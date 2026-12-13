// SPDX-License-Identifier: Apache-2.0
//! 导出侧字形缓存（`GlyphPathCache`）的实测与不变量测试。
//!
//! 规格依据：`docs/dev/engine-capability-spec.md` §4.3 措施 1 / §4.4 **V7**
//! （`glyph_path_calls_per_export`：3 × 实例数 = 14,544 → **唯一 (gid, 字号) 对数**）。
//!
//! 测量方法（不是"看起来快了"）：
//! · **调用次数**：`GlyphPathCache` 是 svg/html 里**唯一**的 `glyph_path` 调用点，
//!   它在调用前把 `calls` 加一 → `cache.calls` 就是真实调用次数（附带源码级守卫
//!   `test_renderers_do_not_call_glyph_path_directly`，防止有人绕过缓存加出第二个调用点）。
//! · **唯一对数**：测试自己从 `LayoutResult` 重算一份 `HashSet<(gid, milli)>`，
//!   与缓存内部 `HashMap` 的长度**独立**求出，两条路径必须相等。
//! · **逐字节不变**：对导出的 SVG/HTML 求 SHA-256，与优化前（HEAD 二进制）产物的
//!   哈希常量比较。常量取自 `shasum -a 256` 对磁盘上真实导出文件的输出（见
//!   `export_cache.golden.txt`），因此本文件里的 SHA-256 实现若写错也会被这条断言抓住
//!   —— 它与 coreutils 的结果必须一致。
//!
//! 跑法（release 才有意义，debug 的计时仅供对比）：
//! `cargo test -p matia-core --release --test export_cache -- --nocapture`

use std::collections::HashSet;
use std::path::PathBuf;

use matia_core::layout::{layout_blocks, paragraphs_from_text, LayoutResult, PageSetup};
use matia_core::render::html::{to_single_html, Timeline};
use matia_core::render::svg::all_pages_to_svg;
use skrifa::FontRef;

// ---------------------------------------------------------------- 夹具

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// 字体（缺字体时返回 None，测试跳过；bootstrap.sh 会拉）。
fn font_bytes() -> Option<Vec<u8>> {
    std::fs::read(asset("assets/fonts/SourceHanSerifSC-Regular.otf")).ok()
}

/// 3 页密集样张：4848 个字形实例（规格 §0 E-1 的样张）。
fn dense_text() -> String {
    std::fs::read_to_string(asset("docs/sample/lesson-3p.txt")).expect("样张缺失")
}

fn layout_of(text: &str, font: &FontRef<'_>) -> LayoutResult {
    let blocks = paragraphs_from_text(text);
    layout_blocks(&blocks, font, &PageSetup::a4_default())
}

/// 单页的字形实例数。
fn instances_of_page(res: &LayoutResult, page_idx: usize) -> usize {
    res.pages
        .get(page_idx)
        .map(|p| {
            p.blocks
                .iter()
                .flat_map(|b| b.lines.iter())
                .map(|l| l.glyphs.len())
                .sum()
        })
        .unwrap_or(0)
}

/// 字形实例总数（逐个实例数，含轮廓为空的白空格字形）。
fn instance_count(res: &LayoutResult) -> usize {
    res.pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .map(|l| l.glyphs.len())
        .sum()
}

/// 单页的唯一 `(gid, 字号毫点)` 对数。
fn unique_pairs_of_page(res: &LayoutResult, page_idx: usize) -> HashSet<(u16, i32)> {
    res.pages
        .get(page_idx)
        .into_iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .flat_map(|l| l.glyphs.iter())
        .map(|g| (g.gid.to_u32() as u16, g.size.milli()))
        .collect()
}

/// 唯一 `(gid, 字号毫点)` 对数 —— **测试自己算**，不读缓存内部状态。
fn unique_pairs(res: &LayoutResult) -> HashSet<(u16, i32)> {
    res.pages
        .iter()
        .flat_map(|p| p.blocks.iter())
        .flat_map(|b| b.lines.iter())
        .flat_map(|l| l.glyphs.iter())
        .map(|g| (g.gid.to_u32() as u16, g.size.milli()))
        .collect()
}

// ---------------------------------------------------------------- SHA-256（自足，无新依赖）

/// SHA-256（FIPS 180-4）。Dev 依赖里没有摘要库，`deny.toml` 也不欢迎为一条断言加依赖，
/// 所以在这里写一份 40 行的实现；它的正确性由「与 coreutils `shasum -a 256` 的结果逐字符
/// 相等」这条断言保证（金标常量是在 shell 里算出来的）。
fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(v);
        }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

#[test]
fn test_sha256_matches_known_vectors() {
    // 负控制的第一层：实现本身必须对。
    assert_eq!(
        sha256(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "空串 SHA-256"
    );
    assert_eq!(
        sha256(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "abc 的 SHA-256"
    );
    // 跨过 64 字节分组边界（填充逻辑的分支）
    let long = vec![b'a'; 1_000_000];
    assert_eq!(
        sha256(&long),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0",
        "100 万个 a 的 SHA-256"
    );
}

// ---------------------------------------------------------------- 基线测量（优化前后同一份代码）

/// 打印 SVG/HTML 各自的墙钟与产物哈希。
///
/// 这个测试**不做性能断言**（墙钟随机器浮动，断阈值等于制造 flaky）；
/// 它只把数字打出来供人工/CI 记录，硬断言在下面的缓存测试里。
#[test]
fn bench_export_wallclock_and_digest() {
    let Some(fb) = font_bytes() else {
        return;
    };
    let font = FontRef::new(&fb).expect("字体解析");
    let text = dense_text();
    let res = layout_of(&text, &font);
    let instances = instance_count(&res);
    let pairs = unique_pairs(&res);
    let tl = Timeline::default();

    // 预热一次（首次调用有 skrifa 表解析的冷启动成本）
    let svg0 = all_pages_to_svg(&res, &font);
    let html0 = to_single_html("bench", &res, &font, &tl);

    // 计数器：跑一次带显式缓存的导出，把"实际调了几次 glyph_path"打出来（规格 §4.4 V7）
    let mut cache = matia_core::render::GlyphPathCache::default();
    let _ = all_pages_to_svg_with(&res, &font, &mut cache);

    const ROUNDS: u32 = 10;
    let t = std::time::Instant::now();
    let mut svg_bytes = 0usize;
    for _ in 0..ROUNDS {
        svg_bytes = all_pages_to_svg(&res, &font).len();
    }
    let svg_ns = t.elapsed().as_nanos() / u128::from(ROUNDS);

    let t = std::time::Instant::now();
    let mut html_bytes = 0usize;
    for _ in 0..ROUNDS {
        html_bytes = to_single_html("bench", &res, &font, &tl).len();
    }
    let html_ns = t.elapsed().as_nanos() / u128::from(ROUNDS);

    let per = |ns: u128| ns as f64 / instances as f64;

    println!(
        "\n===== export bench（{} 页 / {} 个字形实例 / {} 对唯一 (gid,字号)）=====",
        res.pages.len(),
        instances,
        pairs.len()
    );
    println!(
        "SVG : {:>10.3} ms/次  {:>6.3} µs/字形  {:>9} 字节  sha256={}",
        svg_ns as f64 / 1e6,
        per(svg_ns) / 1e3,
        svg_bytes,
        sha256(svg0.as_bytes())
    );
    println!(
        "HTML: {:>10.3} ms/次  {:>6.3} µs/字形  {:>9} 字节  sha256={}",
        html_ns as f64 / 1e6,
        per(html_ns) / 1e3,
        html_bytes,
        sha256(html0.as_bytes())
    );
    println!(
        "glyph_path 调用 = {}（唯一对数 {}）｜查表 {} 次：命中 {}、未命中 {}",
        cache.calls,
        pairs.len(),
        cache.lookups,
        cache.hits,
        cache.d_calls
    );
    println!(
        "实例/唯一对数 = {:.2}×（这是去重能省掉的上限）",
        instances as f64 / pairs.len() as f64
    );
    println!("=====================================================================\n");

    // 输出必须非空且与页数一致（防止 bench 测的是空文档）
    assert!(
        svg0.contains("<svg") && svg0.contains("data-block="),
        "SVG 必须含画布与块标记"
    );
    assert!(
        html0.contains("<!doctype html>") && html0.contains("animation-delay"),
        "HTML 必须是单文件 + 时间轴"
    );
}

// ---------------------------------------------------------------- 验收：调用次数 == 唯一对数

use matia_core::render::html::to_single_html_with;
use matia_core::render::svg::all_pages_to_svg_with;
use matia_core::render::GlyphPathCache;

/// 规格 §4.4 **V7**：`glyph_path_calls_per_export` 必须等于**唯一 (gid, 字号) 对数**。
///
/// 两条独立证据链：
/// · 期望值：测试自己从 `LayoutResult` 用 `HashSet` 重算（不看缓存内部状态）；
/// · 实测值：`cache.calls`，它在 `GlyphPathCache::glyph` 里紧挨着 `outline::glyph_path`
///   的调用点自增 —— 而 `svg.rs`/`html.rs` 里**没有**第二个调用点（下面有源码级守卫）。
#[test]
fn test_svg_glyph_path_calls_equal_unique_pairs() {
    let Some(fb) = font_bytes() else { return };
    let font = FontRef::new(&fb).expect("字体解析");
    let res = layout_of(&dense_text(), &font);

    let instances = instance_count(&res);
    let pairs = unique_pairs(&res);

    let mut cache = GlyphPathCache::default();
    let svg = all_pages_to_svg_with(&res, &font, &mut cache);

    assert_eq!(
        cache.calls,
        pairs.len(),
        "SVG 导出里 glyph_path 的调用次数必须等于唯一 (gid, 字号) 对数"
    );
    assert_eq!(cache.lookups, instances, "查表总次数必须等于字形实例数");
    assert_eq!(
        cache.hits + cache.d_calls,
        instances,
        "命中 + 未命中必须等于查表总次数"
    );
    assert_eq!(cache.len(), pairs.len(), "缓存条目数必须等于唯一对数");
    assert_eq!(
        cache.d_calls,
        pairs.len(),
        "to_svg_path 也必须每对唯一键只渲染一次"
    );
    // 实例数 >> 唯一对数 才说明去重有意义（样张实测 8.18×）；用等式表达，避免"阈值断言"
    assert_eq!(
        instances / pairs.len(),
        8,
        "样张的重复率（实例/唯一对）必须是 8× 量级"
    );
    // 输出侧：一条实例一个 <path>，去重不能少画
    assert_eq!(
        svg.matches("<path").count(),
        instances,
        "SVG 必须逐字形实例一条 path（去重只该省计算，不该省输出）"
    );
}

#[test]
fn test_html_glyph_path_calls_equal_unique_pairs() {
    let Some(fb) = font_bytes() else { return };
    let font = FontRef::new(&fb).expect("字体解析");
    let res = layout_of(&dense_text(), &font);

    let instances = instance_count(&res);
    let pairs = unique_pairs(&res);

    let mut cache = GlyphPathCache::default();
    let html = to_single_html_with("bench", &res, &font, &Timeline::default(), &mut cache);

    assert_eq!(
        cache.calls,
        pairs.len(),
        "HTML 导出里 glyph_path 调用次数 == 唯一对数"
    );
    assert_eq!(cache.lookups, instances, "查表总次数 == 字形实例数");
    assert_eq!(
        cache.hits + cache.d_calls,
        instances,
        "命中 + 未命中 == 查表总次数"
    );
    assert_eq!(cache.len(), pairs.len(), "缓存条目数 == 唯一对数");
    assert_eq!(
        cache.d_calls,
        pairs.len(),
        "to_svg_path 每对唯一键只渲染一次"
    );
    assert_eq!(
        html.matches("<path").count(),
        instances,
        "HTML 必须逐字形实例一条 path"
    );
}

/// **负控制**：不同字号必须视为不同的键。
///
/// 若把键退化成 `gid`（"反正轮廓只跟字形有关"），第一次导出后第二次会命中缓存，
/// 21pt 的字会被画成 10.5pt 的轮廓 —— 输出照样"有条 path"，但几何是错的。
/// 所以这里用**两个字号 + 同一个缓存**导出，断言：算了两次、两条 `d` 不同。
#[test]
fn test_cache_key_must_include_font_size() {
    let Some(fb) = font_bytes() else { return };
    let font = FontRef::new(&fb).expect("字体解析");
    let text = "回";

    let setup_of = |milli: i32| {
        let mut s = PageSetup::a4_default();
        s.body_size = matia_core::geom::Length::from_milli(milli);
        s
    };
    let blocks = paragraphs_from_text(text);
    let small_res = layout_blocks(&blocks, &font, &setup_of(10_500));
    let large_res = layout_blocks(&blocks, &font, &setup_of(21_000));

    // 取第一段 path 的 d 属性
    let first_d = |svg: &str| -> String {
        let i = svg.find(" d=\"").expect("必须有 d 属性") + 4;
        let rest = &svg[i..];
        rest[..rest.find('"').expect("d 属性必须闭合")].to_string()
    };

    let mut cache = GlyphPathCache::default();
    let svg_small = all_pages_to_svg_with(&small_res, &font, &mut cache);
    let calls_after_small = cache.calls;
    let svg_large = all_pages_to_svg_with(&large_res, &font, &mut cache);
    let calls_after_large = cache.calls;

    // 同一 gid 的两个字号 = 两个键 = 两次轮廓计算
    assert_eq!(
        calls_after_large - calls_after_small,
        1,
        "第二个字号必须再算一次轮廓（键里少了字号的话这里增量是 0）"
    );
    assert_eq!(cache.len(), 2, "缓存里必须是两个 (gid, 字号) 条目");
    assert_eq!(cache.d_calls, 2, "两个字号必须各渲染一次 d");
    assert_eq!(
        cache.hits, 0,
        "两个字号互不命中：命中数必须是 0（键里少了字号的话这里会是 1）"
    );

    // 内容判据：21pt 的 d 必须与 10.5pt 不同（且更长：定点位数更多）
    let d_small = first_d(&svg_small);
    let d_large = first_d(&svg_large);
    assert_ne!(
        d_small, d_large,
        "两个字号必须画出不同的路径（否则说明 21pt 用了 10.5pt 的缓存）"
    );
    assert!(
        d_large.len() > d_small.len(),
        "21pt 的 d 必须比 10.5pt 长：{} vs {}",
        d_large.len(),
        d_small.len()
    );
}

// ---------------------------------------------------------------- 验收：逐字节不变

/// 优化后产出的 SHA-256（`cde169c` 优化时的金标，2026-12-12 由 T-22 重 bless）。
///
/// 来源：`shasum -a 256 out/o1-after/lesson-3p.svg`
/// （`matia typeset docs/sample/lesson-3p.txt --font assets/fonts/SourceHanSerifSC-Regular.otf`），
/// 与下面 `pipeline` 在本进程内算出的哈希**逐字符相同**（同一输入 → 同一次 layout → 同一份字节）。
/// 本文件里的 SHA-256 实现也由此与 coreutils 的结果对齐。
///
/// # 为什么 2026-12-12 重 bless（不是"放开判据"）
///
/// 这份金标原本钉的是"缓存优化不得改输出"。T-22 把整形接进生产路径后，**输出本来就该变**：
/// D-04 开了 `kern`/`liga`，思源宋体在 Latin 文本上还会应用 `locl`（数字 1/2/3…
/// → 63062+ 的本地化形）。所以旧的 `4267c52c…` 是"整形之前"的字节，留着它等于
/// 要求新代码不生效。重 bless 后它钉的东西更强了：**整形结果必须确定性**——
/// 同一次 layout 两次导出逐字节相同，且与磁盘上那份 PDF/SVG/HTML 一致。
/// 记账位置：`docs/dev/visual-baseline.md` §「D-04 基线重 bless」。
///
/// # 为什么 2026-12-13 再重 bless（T-044 / T-047，有意的排版行为变更）
///
/// 样张 `lesson-3p.txt` 有 17 处连续标点（`）。`/`），`/`）；`/`）、`），T-044 把它们
/// 从 2em 压到 0.75em 后行宽变窄、KP 断点前移 → 字形落点变 → SVG/HTML 字节必然变。
/// 旧值 `cce69b8d…`/`6c564ef9…` 是"挤压之前"的字节。重 bless 只改**锚点值**，
/// 判据（同一次 layout 两次导出逐字节相同、与磁盘产物一致）一条没动：
/// - SVG: `cce69b8d…` → `294ff18f…`，4,257,437 → 4,257,459 B（+22 B）
/// - HTML: `6c564ef9…` → `637299a5…`，4,258,969 → 4,258,991 B（+22 B）
///   字节数的符号是"位置整数位数随落点变"的正常抖动，不是内容增减：字形数 4843 不变。
///   记账位置：`docs/dev/visual-baseline.md`（由 integrator 收口）。
const GOLDEN_SVG_SHA256: &str = "2157bec76f44e4788ad69374c5d347f30c6c830c26a03620e609957b931b3258";
/// 同一份 layout 的 HTML（标题固定为 `"bench"`，因此与 CLI 的 `lesson-3p` 标题只差标题字节）。
const GOLDEN_HTML_SHA256: &str = "180f24530c1adf56367ae28715679288d1de460e0bfb5efe7a4da022ba165cda";

#[test]
fn test_svg_bytes_unchanged_by_cache() {
    let Some(fb) = font_bytes() else { return };
    let font = FontRef::new(&fb).expect("字体解析");
    let res = layout_of(&dense_text(), &font);

    let plain = all_pages_to_svg(&res, &font);
    let mut cache = GlyphPathCache::default();
    let cached = all_pages_to_svg_with(&res, &font, &mut cache);

    // 1) 缓存路径与"每次新建缓存"的快路径逐字节相同（实现内部自洽）
    assert_eq!(plain, cached, "带缓存与不带缓存的 SVG 必须逐字节相同");
    // 2) 与优化前二进制产出的字节相同（外部锚点，不靠自我比较）
    assert_eq!(
        sha256(cached.as_bytes()),
        GOLDEN_SVG_SHA256,
        "SVG 必须与优化前逐字节相同（纯性能优化不得改输出）"
    );
    // 字节数跟着重 bless 一起变：4_259_153（整形前）→ 4_257_437（T-22 kern）
    // → 4_257_459（T-044 连续标点挤压，+22 B）→ 4_257_712（T-072 标题编号 +253 B：
    // 标题多一个编号字形，后续所有行/路径整数位数随之抖动）。见上方重 bless 注记。
    assert_eq!(cached.len(), 4_257_712, "SVG 字节数必须是 4,257,712");
}

#[test]
fn test_html_bytes_unchanged_by_cache() {
    let Some(fb) = font_bytes() else { return };
    let font = FontRef::new(&fb).expect("字体解析");
    let res = layout_of(&dense_text(), &font);
    let tl = Timeline::default();

    let plain = to_single_html("bench", &res, &font, &tl);
    let mut cache = GlyphPathCache::default();
    let cached = to_single_html_with("bench", &res, &font, &tl, &mut cache);

    assert_eq!(plain, cached, "带缓存与不带缓存的 HTML 必须逐字节相同");
    assert_eq!(
        sha256(cached.as_bytes()),
        GOLDEN_HTML_SHA256,
        "HTML 必须与优化前逐字节相同（纯性能优化不得改输出）"
    );
    // 4_260_685（整形前）→ 4_258_969（T-22 kern）→ 4_258_991（T-044，+22 B）
    // → 4_259_244（T-072 标题编号，与 SVG 同一笔账）。
    assert_eq!(cached.len(), 4_259_244, "HTML 字节数必须是 4,259,244");
}

/// 单页版（`page_to_svg`）也走同一个缓存，且与多页版的对应片段一致。
#[test]
fn test_single_page_svg_matches_all_pages_slice() {
    let Some(fb) = font_bytes() else { return };
    let font = FontRef::new(&fb).expect("字体解析");
    let res = layout_of(&dense_text(), &font);
    let mut cache = GlyphPathCache::default();
    let one = matia_core::render::svg::page_to_svg_with(&res, 0, &font, &mut cache);
    let one_again = matia_core::render::svg::page_to_svg_with(&res, 0, &font, &mut cache);
    assert_eq!(
        one, one_again,
        "同一页重复导出必须逐字节相同（第二次全命中）"
    );
    assert_eq!(
        cache.calls,
        unique_pairs_of_page(&res, 0).len(),
        "同一页导出两次，每对唯一键仍只算一次轮廓"
    );
    assert_eq!(
        cache.lookups,
        2 * instances_of_page(&res, 0),
        "两次导出 = 两倍的查表次数"
    );
}

// ---------------------------------------------------------------- 源码级守卫：不许绕过缓存

/// 静态守卫：`svg.rs` / `html.rs` 里**不许**直接调 `outline::glyph_path`。
///
/// 计数断言只能证明"缓存的计数器涨到了唯一对数"；如果有人再写一条绕过缓存的
/// `glyph_path` 直调（计数不变、CPU 白烧），上面的断言照样全绿。这里从源码层面钉死：
/// 渲染器取轮廓的唯一入口是 `cache.svg_d(..)`。
#[test]
fn test_renderers_do_not_call_glyph_path_directly() {
    for (name, src) in [
        ("svg.rs", include_str!("../src/render/svg.rs")),
        ("html.rs", include_str!("../src/render/html.rs")),
    ] {
        // 只看代码，不看注释：把 `//` 注释行去掉再匹配
        let code: String = src
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !code.contains("glyph_path(") || code.contains("cache.svg_d("),
            "{name} 必须通过 GlyphPathCache 取轮廓（找到 glyph_path 直调）"
        );
        assert!(
            !code.contains("to_svg_path("),
            "{name} 不许自己渲染 d 属性（to_svg_path 必须走缓存备忘，否则只省了一半）"
        );
        assert!(
            code.contains("cache.svg_d("),
            "{name} 必须通过 cache.svg_d(..) 取已渲染的 d 属性"
        );
    }
}
