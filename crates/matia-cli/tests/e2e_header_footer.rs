// SPDX-License-Identifier: LicenseRef-Proprietary
// Copyright 2026 The Matia Authors. All rights reserved.
//! **V-2 页眉页脚的生产接线 e2e**：真实 `.mta` → `matia build [--no-headers | --headers]` → PDF。
//!
//! 为什么必须是 e2e（而不是 core 单测）：core 的 `layout_with_furniture` 已有
//! `tests/headers_footers.rs` 钉排版几何与四端渲染；这里钉的是**生产接线**——
//! CLI 有没有解析 `--headers`、有没有从 manifest 取书名、有没有把页面交给
//! `layout_with_furniture`，以及 `--no-headers` 是否恢复旧入口的导出字节。
//! 反例：漏接入口时 PDF 仍能正常导出（只是没有页眉页脚），core 测试全绿。
//!
//! 判据全部是**内容等式**（不依赖 `pdftotext`；页眉页脚按规格是字形轮廓、不进文本层）：
//!
//! 1. 页眉页脚在 PDF 里 = 9pt 字形轮廓（`0.009000 0 0 0.009000` 这个 `cm` 缩放）。
//!    独立复算 `layout_with_furniture` 的 Furniture 字形数，与 PDF 里的 `cm` 条数**相等**；
//! 2. 页数/块数/字形数与 CLI stdout 统计行逐项相等（CLI 结果 == core 复算）；
//! 3. `--no-headers`：PDF 与"旧生产入口"（`layout_with_resources` + `Registry::export`）
//!    **逐字节相同**，且 PDF 里 9pt 字形条数为 0（没有混进页眉页脚）；
//! 4. 非法 UTF-8 canonical：`build` / `verify` 都必须非零退出 + stderr 含 MT-1002
//!    （R-38：严格字节入口，不做有损替换），且不写出 PDF。
//!
//! 跑：`cargo test -p matia-cli --test e2e_header_footer`

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use matia_core::doc::resources::decode_resources;
use matia_core::doc::Tree;
use matia_core::geom::Length;
use matia_core::layout::{
    layout_with_furniture, layout_with_resources, FurnitureOpts, LayoutDiagnostic, LayoutResult,
    PageItem, PageSetup,
};
use matia_core::render::registry::{Capabilities, ExportOpts, ExporterId, Registry};
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";
/// 夹具书名（容器 manifest 的 `title`，偶数页页眉）。
const DOC_TITLE: &str = "页眉页脚 e2e 书名";
/// 页眉页脚的字号 9pt 在 PDF 内容流里的 `cm` 缩放（9/1000）。
/// 正文字号 10.5pt → 0.010500，所以这个子串只会来自 Furniture（内容等式，不是阈值）。
const FURNITURE_GLYPH_MARKER: &[u8] = b"0.009000 0 0 0.009000";

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn font_bytes() -> Vec<u8> {
    std::fs::read(asset(FONT_REL)).expect("字体缺失：先跑 scripts/bootstrap.sh")
}

/// 唯一临时目录（进程号 + 纳秒；Drop 时清理自己的产物，不碰别人的目录）。
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "matia-e2e-headers-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        TempDir(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ───────────────────────────────────────────────────────── 造 `.mta`（STORE zip）

/// 最小 STORE zip 写入器：只为造测试容器，不是生产代码（与 `e2e_figure.rs` 同款）。
fn store_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let name_len = name.len() as u16;
        let size = data.len() as u32;
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&[0, 0]); // flags
        out.extend_from_slice(&[0, 0]); // method = STORE
        out.extend_from_slice(&[0, 0, 0, 0]); // time + date
        out.extend_from_slice(&[0, 0, 0, 0]); // crc（容器层不校验非 0 crc 的写入）
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&[0, 0]); // extra len
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&[0, 0]); // flags
        central.extend_from_slice(&[0, 0]); // method
        central.extend_from_slice(&[0, 0, 0, 0]); // time + date
        central.extend_from_slice(&[0, 0, 0, 0]); // crc
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&[0, 0]); // extra len
        central.extend_from_slice(&[0, 0]); // comment len
        central.extend_from_slice(&[0, 0]); // disk start
        central.extend_from_slice(&[0, 0]); // internal attrs
        central.extend_from_slice(&[0, 0, 0, 0]); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let central_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&[0, 0]); // this disk
    out.extend_from_slice(&[0, 0]); // central disk
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&[0, 0]); // comment len
    out
}

/// manifest（`title` 缺省时整行不出现 —— 页眉页脚据此判定"没有书名"）。
fn manifest(title: Option<&str>) -> Vec<u8> {
    match title {
        Some(title) => format!("{{\"title\":\"{title}\",\"format_version\":3}}").into_bytes(),
        None => br#"{"format_version":3}"#.to_vec(),
    }
}

/// 2 页夹具：`第一章` 标题 + 30 个单行段落（每段行高 + 段后距约 31.5pt）。
///
/// 页 1（1-based 奇数页）页眉 = 章名、页 2（偶数页）页眉 = 书名，两页都有页脚页码。
fn canonical_2pages() -> Vec<u8> {
    let mut text = String::from("format_version\t3\n");
    text.push_str("doc-0001\tDocument\t-\t0\t\n");
    text.push_str("h-0002\tHeading\t0\t0\t第一章\n");
    for i in 3..=32u32 {
        text.push_str(&format!(
            "par-{i:04}\tParagraph\t0\t0\t第{i:02}段填充文字用于控制分页并保持版面稳定可复现\n"
        ));
    }
    text.into_bytes()
}

fn container(canonical: &[u8], title: Option<&str>) -> Vec<u8> {
    let manifest = manifest(title);
    let entries: [(&str, &[u8]); 2] = [
        ("manifest.json", manifest.as_slice()),
        ("content.canonical", canonical),
    ];
    store_zip(&entries)
}

fn write_file(dir: &TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).expect("写测试文件");
    path
}

// ───────────────────────────────────────────────────────── 跑 CLI + 独立复算

/// 用 CLI 二进制跑 `matia build`（与用户敲的命令同一入口）。
fn run_build(mta: &Path, pdf: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_matia-cli"))
        .arg("build")
        .arg(mta)
        .arg("-o")
        .arg(pdf)
        .arg("--font")
        .arg(asset(FONT_REL))
        .args(extra)
        .output()
        .expect("CLI 二进制必须能启动（cargo test 会构建它）")
}

/// 用 CLI 二进制跑 `matia verify <doc> --check all`（验证严格 canonical 入口）。
fn run_verify(doc: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_matia-cli"))
        .arg("verify")
        .arg(doc)
        .arg("--check")
        .arg("all")
        .output()
        .expect("CLI 二进制必须能启动")
}

fn stdout_str(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_str(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn setup_default() -> PageSetup {
    // CLI 的 `--size` 默认 10.5pt（`a4_default()` 的正文也是 10.5pt，这里显式对齐）。
    let mut setup = PageSetup::a4_default();
    setup.body_size = Length::from_milli((10.5_f64 * 1000.0) as i32);
    setup
}

fn parse(canonical: &[u8]) -> Tree {
    Tree::from_canonical_bytes(canonical).expect("夹具 canonical 必须合法")
}

/// 独立复算：关闭页眉页脚的入口（`layout_with_resources`）。
fn expected_plain(tree: &Tree, container_bytes: &[u8]) -> LayoutResult {
    let font_data = font_bytes();
    let font = FontRef::new(&font_data).expect("字体解析");
    let (resources, _issues) = decode_resources(container_bytes);
    let (res, _diagnostics) =
        layout_with_resources(tree, &font, &setup_default(), &resources).expect("期望排版必须成功");
    res
}

/// 独立复算：页眉页脚入口（`layout_with_furniture`）。
fn expected_furniture(tree: &Tree, title: Option<&str>) -> (LayoutResult, Vec<LayoutDiagnostic>) {
    let font_data = font_bytes();
    let font = FontRef::new(&font_data).expect("字体解析");
    let opts = FurnitureOpts {
        doc_title: title,
        enabled: true,
    };
    layout_with_furniture(tree, &font, &setup_default(), &opts)
}

/// 旧生产入口的 PDF 字节（V-2 之前 CLI 走的就是这条）：
/// `layout_with_resources` → `Registry::export(Pdf)`。
fn expected_old_pdf(tree: &Tree, container_bytes: &[u8], stem: &str) -> Vec<u8> {
    let font_data = font_bytes();
    let font = FontRef::new(&font_data).expect("字体解析");
    let res = expected_plain(tree, container_bytes);
    Registry::with_builtin()
        .export(
            ExporterId::Pdf,
            &res,
            &font,
            &ExportOpts::new(stem),
            &Capabilities::NONE,
        )
        .expect("旧入口导出 PDF 必须成功")
}

/// PDF 里的页对象条数（页字典固定写法 `/Type /Page /Parent`；`/Pages` 不会误命中）。
fn pdf_page_count(pdf: &[u8]) -> usize {
    const NEEDLE: &[u8] = b"/Type /Page /Parent";
    pdf.windows(NEEDLE.len())
        .filter(|window| *window == NEEDLE)
        .count()
}

/// `needle` 在字节流里出现次数。
fn count_bytes(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len())
        .filter(|window| *window == needle)
        .count()
}

/// Furniture 块里的字形总数（= PDF 里 9pt `cm` 轮廓的期望条数）。
fn furniture_glyph_count(res: &LayoutResult) -> usize {
    res.pages
        .iter()
        .flat_map(|page| page.items.iter())
        .filter_map(|item| match item {
            PageItem::Furniture(block) => Some(block),
            _ => None,
        })
        .flat_map(|block| block.lines.iter())
        .map(|line| line.glyphs.len())
        .sum()
}

/// 一页里所有 Furniture 块的文本（页眉/页脚各一块，按 items 顺序）。
fn furniture_texts(page: &matia_core::layout::Page) -> Vec<&str> {
    page.items
        .iter()
        .filter_map(|item| match item {
            PageItem::Furniture(block) => Some(block.text.as_str()),
            _ => None,
        })
        .collect()
}

/// CLI stdout 的统计行必须与独立复算逐项相等（页/块/字形）。
fn assert_stats_match(stdout: &str, res: &LayoutResult) {
    let blocks: usize = res.pages.iter().map(|page| page.blocks.len()).sum();
    let needle = format!(
        "（{} 页 / {} 块 / {} 字形 /",
        res.pages.len(),
        blocks,
        res.glyph_count
    );
    assert!(
        stdout.contains(&needle),
        "CLI 统计行必须与独立复算相等（期望含 {needle:?}）：\n{stdout}"
    );
}

// ───────────────────────────────────────────────────────── 测试

/// 带 `--headers`：PDF 里页眉页脚**字形轮廓**出现，条数与复算的 Furniture 字形数相等；
/// 统计行与页数与 `layout_with_furniture` 复算逐项相等；夹具的奇偶页文本符合规格。
#[test]
fn test_build_with_headers_renders_furniture_in_pdf() {
    let dir = TempDir::new("headers");
    let canonical = canonical_2pages();
    let mta_bytes = container(&canonical, Some(DOC_TITLE));
    let mta = write_file(&dir, "book.mta", &mta_bytes);
    let pdf_path = dir.path().join("book.pdf");

    let output = run_build(&mta, &pdf_path, &["--headers"]);
    let stdout = stdout_str(&output);
    let stderr = stderr_str(&output);
    assert!(
        output.status.success(),
        "build --headers 必须成功（stderr）：\n{stderr}\nstdout：\n{stdout}"
    );
    assert!(
        !stderr.contains("panicked"),
        "任何输入都不得 panic：\n{stderr}"
    );

    let tree = parse(&canonical);
    let (expected, diagnostics) = expected_furniture(&tree, Some(DOC_TITLE));
    assert!(
        diagnostics.is_empty(),
        "夹具不应有布局诊断（否则测的不是页眉页脚路径）：{diagnostics:?}"
    );
    // 夹具内容等式：恰好 2 页，页 1 页眉 == 章名、页 2 页眉 == 书名，两页都有页脚页码。
    assert_eq!(expected.pages.len(), 2, "夹具必须恰好排 2 页");
    let page1 = furniture_texts(&expected.pages[0]);
    let page2 = furniture_texts(&expected.pages[1]);
    assert!(
        page1.contains(&"第一章"),
        "奇数页页眉必须是当前章名：{page1:?}"
    );
    assert!(page1.contains(&"1"), "页 1 页脚必须是页码 1：{page1:?}");
    assert!(
        page2.contains(&DOC_TITLE),
        "偶数页页眉必须是 manifest 书名：{page2:?}"
    );
    assert!(page2.contains(&"2"), "页 2 页脚必须是页码 2：{page2:?}");

    // ① CLI 统计行（页/块/字形）== 独立复算，且页数 > 0。
    assert_stats_match(&stdout, &expected);

    // ② PDF 页数 == 复算页数。
    let pdf = std::fs::read(&pdf_path).expect("build 必须写出 PDF");
    assert_eq!(
        pdf_page_count(&pdf),
        expected.pages.len(),
        "PDF 页对象条数必须等于复算页数"
    );

    // ③ 页眉页脚真的画进了 PDF：9pt 字形轮廓条数 == Furniture 字形数（内容等式）。
    let expected_glyphs = furniture_glyph_count(&expected);
    assert_ne!(
        expected_glyphs, 0,
        "夹具必须产 Furniture 字形（否则下面的条数等式没有意义）"
    );
    assert_eq!(
        count_bytes(&pdf, FURNITURE_GLYPH_MARKER),
        expected_glyphs,
        "PDF 里 9pt 页眉页脚字形轮廓条数必须等于复算的 Furniture 字形数"
    );
}

/// D5：默认导出与兼容开关 `--headers` 的 PDF 逐字节相等，并输出复算所得的页眉页脚字形。
#[test]
fn test_build_renders_headers_by_default() {
    let dir = TempDir::new("headers-default");
    let canonical = canonical_2pages();
    let mta = write_file(&dir, "book.mta", &container(&canonical, Some(DOC_TITLE)));
    let pdf_path = dir.path().join("book.pdf");
    let output = run_build(&mta, &pdf_path, &[]);
    assert!(output.status.success(), "{}", stderr_str(&output));
    let default_pdf = std::fs::read(&pdf_path).expect("默认 build 必须写出 PDF");
    let (expected, _) = expected_furniture(&parse(&canonical), Some(DOC_TITLE));
    let glyphs = furniture_glyph_count(&expected);
    assert_ne!(glyphs, 0, "夹具必须产 Furniture 字形");
    assert_eq!(count_bytes(&default_pdf, FURNITURE_GLYPH_MARKER), glyphs);

    let explicit = run_build(&mta, &pdf_path, &["--no-headers", "--headers"]);
    assert!(explicit.status.success(), "{}", stderr_str(&explicit));
    assert_eq!(
        std::fs::read(&pdf_path).expect("显式开启必须写出 PDF"),
        default_pdf,
        "--headers 必须能重新显式开启，并与默认导出逐字节相同"
    );
}

/// `--no-headers`：PDF 与**旧生产入口**逐字节相同，且不含页眉页脚字形；
/// 页数不变（页眉页脚不占版心高）。
#[test]
fn test_build_without_headers_is_byte_identical_to_old_entry() {
    let dir = TempDir::new("plain");
    let canonical = canonical_2pages();
    let mta_bytes = container(&canonical, Some(DOC_TITLE));
    let mta = write_file(&dir, "book.mta", &mta_bytes);
    let pdf_plain = dir.path().join("plain").join("book.pdf");
    let pdf_headers = dir.path().join("headers").join("book.pdf");
    std::fs::create_dir_all(pdf_plain.parent().expect("父目录")).expect("建输出目录");
    std::fs::create_dir_all(pdf_headers.parent().expect("父目录")).expect("建输出目录");

    let plain = run_build(&mta, &pdf_plain, &["--no-headers"]);
    assert!(
        plain.status.success(),
        "build --no-headers 必须成功：\n{}",
        stderr_str(&plain)
    );
    let headers = run_build(&mta, &pdf_headers, &[]);
    assert!(headers.status.success(), "{}", stderr_str(&headers));

    let bytes = std::fs::read(&pdf_plain).expect("读 PDF");
    let tree = parse(&canonical);
    let control = expected_old_pdf(&tree, &mta_bytes, "book");
    assert_eq!(
        bytes,
        control,
        "--no-headers 的 PDF 必须与旧生产入口（layout_with_resources + Registry::export）\
         逐字节相同：{} vs {} 字节",
        bytes.len(),
        control.len()
    );
    assert_eq!(
        count_bytes(&bytes, FURNITURE_GLYPH_MARKER),
        0,
        "--no-headers 时 PDF 不得出现 9pt 页眉页脚字形"
    );

    // 页数不变：页眉页脚不占版心高（core 不变量在生产入口上复验）。
    let with_headers = std::fs::read(&pdf_headers).expect("读带页眉页脚的 PDF");
    assert_eq!(
        pdf_page_count(&bytes),
        pdf_page_count(&with_headers),
        "默认开启和 --no-headers 的 PDF 页数必须相同"
    );
    // 统计行（页/块/字形）也必须相同：页眉页脚只加 Page.items，不动正文/分页。
    let plain_stats = stats_counts(&stdout_str(&plain));
    let headers_stats = stats_counts(&stdout_str(&headers));
    assert_eq!(
        plain_stats, headers_stats,
        "默认开启和 --no-headers 的页/块/字形统计必须相同"
    );
}

/// 从 stdout 的统计行取 `(页, 块, 字形)`（`已导出 ...（N 页 / M 块 / G 字形 / B 字节）`）。
fn stats_counts(stdout: &str) -> (usize, usize, usize) {
    let line = stdout
        .lines()
        .find(|line| line.contains("页 /") && line.contains("字形 /"))
        .expect("CLI 必须打印统计行");
    let inside = line.split('（').nth(1).expect("统计行必须带全角括号");
    let numbers: Vec<usize> = inside
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse().ok())
        .collect();
    assert!(numbers.len() >= 3, "统计行必须含 页/块/字形 三个数：{line}");
    (numbers[0], numbers[1], numbers[2])
}

/// manifest 没有 `title`：偶数页**不印**页眉（`doc_title = None`），页脚页码照印。
#[test]
fn test_build_with_headers_without_manifest_title_omits_even_header() {
    let dir = TempDir::new("untitled");
    let canonical = canonical_2pages();
    let mta_bytes = container(&canonical, None);
    let mta = write_file(&dir, "book.mta", &mta_bytes);
    let pdf_path = dir.path().join("book.pdf");

    let output = run_build(&mta, &pdf_path, &["--headers"]);
    assert!(
        output.status.success(),
        "无 title 的文档 --headers 仍须成功：\n{}",
        stderr_str(&output)
    );
    let tree = parse(&canonical);
    let (expected, _diagnostics) = expected_furniture(&tree, None);
    assert_eq!(expected.pages.len(), 2, "夹具必须恰好排 2 页");
    let page2 = furniture_texts(&expected.pages[1]);
    assert_eq!(
        page2,
        vec!["2"],
        "无书名时偶数页只该有页脚页码，不得印页眉：{page2:?}"
    );
    assert_stats_match(&stdout_str(&output), &expected);
    let pdf = std::fs::read(&pdf_path).expect("PDF 仍必须写出");
    assert_eq!(
        count_bytes(&pdf, FURNITURE_GLYPH_MARKER),
        furniture_glyph_count(&expected),
        "无书名时 PDF 的页眉页脚字形条数必须等于复算（只剩页脚页码）"
    );
}

/// R-38：非法 UTF-8 canonical → `build` 非零退出 + stderr 含 MT-1002，不写出 PDF；
/// `verify` 同样拒绝（裸 canonical 文件入口）。不允许 `from_utf8_lossy` 静默替换。
#[test]
fn test_invalid_utf8_canonical_is_rejected_with_mt1002() {
    let dir = TempDir::new("badutf8");
    let mut canonical = canonical_2pages();
    canonical.extend_from_slice(b"\xff\xfe"); // 非法 UTF-8 字节追加到末尾
    let mta_bytes = container(&canonical, Some(DOC_TITLE));
    let mta = write_file(&dir, "book.mta", &mta_bytes);
    let pdf_path = dir.path().join("book.pdf");

    let build = run_build(&mta, &pdf_path, &[]);
    let stderr = stderr_str(&build);
    assert!(
        !build.status.success(),
        "非法 UTF-8 canonical 的 build 必须失败，stdout：\n{}",
        stdout_str(&build)
    );
    assert!(
        stderr.contains("MT-1002"),
        "build 的 stderr 必须含 MT-1002：\n{stderr}"
    );
    assert!(
        !pdf_path.exists(),
        "拒绝打开时不得写出 PDF（{}）",
        pdf_path.display()
    );

    // 裸 canonical 文件入口（verify 的另一条分支）也必须严格。
    let bare = write_file(&dir, "bad.canonical", &canonical);
    let verify = run_verify(&bare);
    assert!(
        !verify.status.success(),
        "非法 UTF-8 canonical 的 verify 必须失败"
    );
    assert!(
        stderr_str(&verify).contains("MT-1002"),
        "verify 的 stderr 必须含 MT-1002：\n{}",
        stderr_str(&verify)
    );

    // 容器入口的 verify 同样严格。
    let verify_mta = run_verify(&mta);
    assert!(
        !verify_mta.status.success(),
        "非法 UTF-8 容器的 verify 必须失败"
    );
    assert!(
        stderr_str(&verify_mta).contains("MT-1002"),
        "容器入口的 stderr 必须含 MT-1002：\n{}",
        stderr_str(&verify_mta)
    );
}
