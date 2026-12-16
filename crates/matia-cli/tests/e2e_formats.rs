// SPDX-License-Identifier: LicenseRef-Proprietary
// Copyright 2026 The Matia Authors. All rights reserved.
//! **R-56② CLI 多格式导出 e2e**：真实 `.mta` → `matia build … --format pdf|svg|html`。
//!
//! 为什么是 e2e：三种格式的 core 通道（`Registry::export`）早已有单测/内容等式测试，
//! 这里钉的是**生产接线**——CLI 有没有解析 `--format`（逗号分隔/重复出现/默认 pdf）、
//! 有没有按约定规则给 `-o` 命名、`--headers` 与多格式是否同时生效、以及未知格式/部分失败
//! 是否**明确非零退出**（不是静默少导一份）。
//!
//! 判据全部是**内容等式**（不数"至少几字节"）：
//! 1. 每个格式的产物 == 独立复算（同一份 canonical + 容器资源经 `layout_with_options`
//!    排版后 `Registry::export(同一格式)`）**逐字节相同**；
//! 2. PDF 含图夹具必须恰有 1 个 `/Subtype /Image`；SVG 含 `<svg`；HTML 含 `<html`；
//! 3. `--headers` + 多格式：PDF 的 9pt 字形轮廓条数 == 复算的 Furniture 字形数，
//!    SVG/HTML 的 `class="furniture"` 分组数 == 复算页数（页眉页脚没被多格式吞掉）；
//! 4. 未知格式：非零退出 + stderr 点名格式 + MT-4001，且**不写任何产物**（排版前拒绝）。
//!
//! 跑：`cargo test -p matia-cli --test e2e_formats`

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use matia_core::doc::resources::decode_resources;
use matia_core::doc::Tree;
use matia_core::geom::Length;
use matia_core::layout::{
    layout_with_options, FurnitureOpts, LayoutOptions, LayoutResult, PageItem, PageSetup,
};
use matia_core::render::registry::{Capabilities, ExportOpts, ExporterId, Registry};
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";
/// 夹具书名（`--headers` 时偶数页页眉）。
const DOC_TITLE: &str = "多格式 e2e 书名";
/// 页眉页脚的 9pt 字号在 PDF 内容流里的 `cm` 缩放（9/1000）。正文 10.5pt → 0.010500，
/// 所以这个子串只会来自 Furniture（内容等式，不是阈值）。
const FURNITURE_GLYPH_MARKER: &[u8] = b"0.009000 0 0 0.009000";
/// SVG/HTML 里页眉页脚分组的固定标记（TD-16 / T-077 的渲染通道）。
const SVG_HTML_FURNITURE_MARKER: &str = "class=\"furniture\"";

/// 8×8 不透明黑 PNG（74 字节；`png` crate 编码的固定夹具，测试里只读不依赖 png crate）。
const DOT_PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 8, 0, 0, 0, 8, 8, 6, 0,
    0, 0, 196, 15, 190, 139, 0, 0, 0, 17, 73, 68, 65, 84, 120, 218, 99, 96, 96, 96, 248, 79, 0,
    143, 4, 5, 0, 130, 72, 63, 193, 149, 116, 84, 103, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96,
    130,
];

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
            "matia-e2e-formats-{tag}-{}-{nanos}",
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

/// 最小 STORE zip 写入器：只为造测试容器，不是生产代码（与既有 e2e 同款）。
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
        out.extend_from_slice(&[0, 0, 0, 0]); // crc（容器层不校验）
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

/// 两段正文（无图、无页眉页脚）：测单/多格式接线最干净的夹具。
fn canonical_plain() -> Vec<u8> {
    "format_version\t3\n\
     doc-0001\tDocument\t-\t0\t\n\
     par-0002\tParagraph\t0\t0\t多格式导出：第一段正文。\n\
     par-0003\tParagraph\t0\t0\t多格式导出：第二段正文。\n"
        .as_bytes()
        .to_vec()
}

/// 带图节点（`Figure.text` = 资源名）+ 题注：钉"三个格式的图数量/内容同源"。
fn canonical_with_figure(resource: &str) -> Vec<u8> {
    format!(
        "format_version\t3\n\
         doc-0001\tDocument\t-\t0\t\n\
         h-0002\tHeading\t0\t0\t第一章\n\
         par-0003\tParagraph\t0\t0\t图的接线验收：图前正文。\n\
         fig-0004\tFigure\t0\t0\t{resource}\n\
         cap-0005\tFigureCaption\t0\t0\t图说明\n\
         par-0006\tParagraph\t0\t0\t图后的正文。\n"
    )
    .into_bytes()
}

/// 2 页夹具（`--headers`：页 1 奇数页页眉=章名、页 2 偶数页页眉=书名，两页都有页码）。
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

fn manifest(title: Option<&str>) -> Vec<u8> {
    match title {
        Some(title) => format!("{{\"title\":\"{title}\",\"format_version\":3}}").into_bytes(),
        None => br#"{"format_version":3}"#.to_vec(),
    }
}

fn container(canonical: &[u8], title: Option<&str>, resources: &[(&str, &[u8])]) -> Vec<u8> {
    let manifest = manifest(title);
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("manifest.json", manifest.as_slice()),
        ("content.canonical", canonical),
    ];
    entries.extend_from_slice(resources);
    store_zip(&entries)
}

fn write_mta(dir: &TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).expect("写测试 .mta");
    path
}

// ───────────────────────────────────────────────────────── 跑 CLI + 独立复算

/// 用 CLI 二进制跑 `matia build`（与用户敲的命令同一入口）。
fn run_build(mta: &Path, out: &Path, extra: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_matia-cli"));
    command
        .arg("build")
        .arg(mta)
        .arg("-o")
        .arg(out)
        .arg("--font")
        .arg(asset(FONT_REL));
    command.args(extra);
    command
        .output()
        .expect("CLI 二进制必须能启动（cargo test 会构建它）")
}

fn stdout_str(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_str(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_success(output: &Output, what: &str) {
    assert!(
        output.status.success(),
        "{what} 必须成功。stderr：\n{}\nstdout：\n{}",
        stderr_str(output),
        stdout_str(output)
    );
}

/// 独立复算的期望：同一 canonical + 容器资源 → `layout_with_options` → 三格式 export。
struct Expected {
    layout: LayoutResult,
    outputs: Vec<(ExporterId, Vec<u8>)>,
}

impl Expected {
    fn bytes(&self, id: ExporterId) -> &[u8] {
        &self
            .outputs
            .iter()
            .find(|(x, _)| *x == id)
            .expect("期望里必须有该格式")
            .1
    }

    /// `(页数, 块数, 字形数)`——与 CLI stdout 统计行逐项相等。
    fn stats(&self) -> (usize, usize, usize) {
        let blocks: usize = self.layout.pages.iter().map(|p| p.blocks.len()).sum();
        (self.layout.pages.len(), blocks, self.layout.glyph_count)
    }
}

fn expected_outputs(
    canonical: &[u8],
    container_bytes: &[u8],
    headers: bool,
    doc_title: Option<&str>,
    stem: &str,
) -> Expected {
    let font_data = font_bytes();
    let font = FontRef::new(&font_data).expect("字体解析");
    let tree = Tree::from_canonical_bytes(canonical).expect("夹具 canonical 必须合法");
    let (resources, issues) = decode_resources(container_bytes);
    assert!(issues.is_empty(), "夹具不应有资源诊断：{issues:?}");
    // CLI 的 `--size` 默认 10.5pt（`a4_default()` 的正文也是 10.5pt，这里显式对齐）。
    let mut setup = PageSetup::a4_default();
    setup.body_size = Length::from_milli((10.5_f64 * 1000.0) as i32);
    let options = LayoutOptions {
        resources: Some(&resources),
        furniture: headers.then_some(FurnitureOpts {
            doc_title,
            enabled: true,
        }),
    };
    let (layout, diagnostics) =
        layout_with_options(&tree, &font, &setup, &options).expect("期望排版必须成功");
    assert!(
        diagnostics.is_empty(),
        "正常夹具不应有布局诊断：{diagnostics:?}"
    );
    let registry = Registry::with_builtin();
    let opts = ExportOpts::new(stem.to_string());
    let mut outputs = Vec::new();
    for id in [ExporterId::Pdf, ExporterId::Svg, ExporterId::Html] {
        let bytes = registry
            .export(id, &layout, &font, &opts, &Capabilities::NONE)
            .unwrap_or_else(|e| panic!("期望导出 {} 必须成功：{e}", id.as_str()));
        outputs.push((id, bytes));
    }
    Expected { layout, outputs }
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

/// `needle` 在字节流里出现次数。
fn count_bytes(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len())
        .filter(|window| *window == needle)
        .count()
}

fn contains_str(hay: &[u8], needle: &str) -> bool {
    String::from_utf8_lossy(hay).contains(needle)
}

/// 多格式 stdout 里该格式那一行（字节数报告是 R-56② 的交付面，测试钉死行格式）。
fn format_row(id: ExporterId, size: usize, path: &Path) -> String {
    format!("  {:<4} {:>10} 字节  {}", id.as_str(), size, path.display())
}

// ───────────────────────────────────────────────────────── 测试

/// 默认（不给 `--format`）= 单格式 PDF；`-o` 是文件路径时**原样写出**；
/// 产物必须与独立复算 `Registry::export(Pdf)` 逐字节相同；
/// stdout 保持既有统计行格式（既有 e2e 解析这一行，行为不变）。
#[test]
fn test_default_format_is_single_pdf() {
    let dir = TempDir::new("default-pdf");
    let canonical = canonical_plain();
    let mta_bytes = container(&canonical, None, &[]);
    let mta = write_mta(&dir, "book.mta", &mta_bytes);
    let out = dir.path().join("book.pdf");

    let output = run_build(&mta, &out, &["--no-headers"]);
    assert_success(&output, "默认 build");
    let stderr = stderr_str(&output);
    assert!(
        !stderr.contains("panicked"),
        "任何输入都不得 panic：\n{stderr}"
    );

    let pdf = std::fs::read(&out).expect("默认格式必须写出 -o 指定的文件");
    assert!(
        pdf.starts_with(b"%PDF"),
        "默认格式必须是 PDF（%PDF 魔数），实际前 4 字节：{:?}",
        &pdf[..4.min(pdf.len())]
    );
    let expected = expected_outputs(&canonical, &mta_bytes, false, None, "book");
    assert_eq!(
        pdf,
        expected.bytes(ExporterId::Pdf),
        "默认 PDF 必须与独立复算 Registry::export(Pdf) 逐字节相同"
    );
    // 既有统计行口径（页/块/字形/字节）保持：既有 e2e 解析这一行，不能改格式。
    let (pages, blocks, glyphs) = expected.stats();
    let stats = format!(
        "（{pages} 页 / {blocks} 块 / {glyphs} 字形 / {} 字节）",
        pdf.len()
    );
    let stdout = stdout_str(&output);
    assert!(
        stdout.contains(&stats),
        "stdout 统计行必须保持既有格式（期望含 {stats:?}）：\n{stdout}"
    );
}

/// `--format svg`（单格式 + `-o` 文件路径）：只写 `-o` 指定的那一个文件，
/// 内容 == 独立复算 `Registry::export(Svg)`，含 `<svg` 根元素，不混入 PDF。
#[test]
fn test_single_format_svg() {
    let dir = TempDir::new("single-svg");
    let canonical = canonical_plain();
    let mta_bytes = container(&canonical, None, &[]);
    let mta = write_mta(&dir, "book.mta", &mta_bytes);
    let out = dir.path().join("graph.svg");

    let output = run_build(&mta, &out, &["--format", "svg", "--no-headers"]);
    assert_success(&output, "--format svg build");
    let svg = std::fs::read(&out).expect("--format svg 必须写出 -o 指定的文件");
    assert!(contains_str(&svg, "<svg"), "SVG 产物必须含 <svg 根元素");
    let expected = expected_outputs(&canonical, &mta_bytes, false, None, "graph");
    assert_eq!(
        svg,
        expected.bytes(ExporterId::Svg),
        "SVG 必须与独立复算 Registry::export(Svg) 逐字节相同"
    );
    // 单格式 + 文件路径：只写这一个文件，不许凭空多出 pdf/html。
    assert!(
        !dir.path().join("graph.pdf").exists() && !dir.path().join("graph.html").exists(),
        "单格式 + 文件路径不得写出其它格式"
    );
}

/// `--format pdf,svg,html`（多格式 + `-o` 目录）：一次排版导出三份，
/// 文件名由**输入 stem** 决定（`book.mta` → `<out>/book.{pdf,svg,html}`），
/// 每份都与独立复算逐字节相同；PDF 恰含 1 个图像 XObject、SVG 含 `<svg`/`<image>`、
/// HTML 含 `<html`，且 stdout 每个格式都报字节数。
#[test]
fn test_multi_format_exports_three_files() {
    let dir = TempDir::new("multi-three");
    let canonical = canonical_with_figure("figs/dot.png");
    let mta_bytes = container(&canonical, None, &[("resources/figs/dot.png", DOT_PNG)]);
    let mta = write_mta(&dir, "book.mta", &mta_bytes);
    let out_dir = dir.path().join("out");

    let output = run_build(
        &mta,
        &out_dir,
        &["--format", "pdf,svg,html", "--no-headers"],
    );
    assert_success(&output, "--format pdf,svg,html build");
    let stderr = stderr_str(&output);
    assert!(
        !stderr.contains("panicked"),
        "任何输入都不得 panic：\n{stderr}"
    );

    // 文件名规则：多格式时 -o 是**目录**，文件名 = 输入 stem + 格式扩展名。
    let pdf_path = out_dir.join("book.pdf");
    let svg_path = out_dir.join("book.svg");
    let html_path = out_dir.join("book.html");
    for path in [&pdf_path, &svg_path, &html_path] {
        assert!(
            path.is_file(),
            "多格式导出必须写出 {}（-o 是目录时按输入 stem 命名）",
            path.display()
        );
    }

    let pdf = std::fs::read(&pdf_path).expect("读 PDF");
    let svg = std::fs::read(&svg_path).expect("读 SVG");
    let html = std::fs::read(&html_path).expect("读 HTML");

    // ① 内容等式：三份都 == 独立复算（同一次 layout → Registry::export(同格式)）。
    let expected = expected_outputs(&canonical, &mta_bytes, false, None, "book");
    assert_eq!(
        pdf,
        expected.bytes(ExporterId::Pdf),
        "多格式的 PDF 必须与独立复算逐字节相同"
    );
    assert_eq!(
        svg,
        expected.bytes(ExporterId::Svg),
        "多格式的 SVG 必须与独立复算逐字节相同"
    );
    assert_eq!(
        html,
        expected.bytes(ExporterId::Html),
        "多格式的 HTML 必须与独立复算逐字节相同"
    );

    // ② 三格式内容一致性：同一张图在三种产物里都出现（数量==1，不是"至少一张"）。
    assert_eq!(
        count_bytes(&pdf, b"/Subtype /Image"),
        1,
        "含图夹具的 PDF 必须恰有 1 个 `/Subtype /Image`"
    );
    assert_eq!(
        count_bytes(&svg, b"<image"),
        1,
        "含图夹具的 SVG 必须恰有 1 个 `<image`"
    );
    assert_eq!(
        count_bytes(&html, b"class=\"image\""),
        1,
        "含图夹具的 HTML 必须恰有 1 个 `<img class=\"image\"`"
    );
    assert!(contains_str(&svg, "<svg"), "SVG 产物必须含 <svg");
    assert!(contains_str(&html, "<html"), "HTML 产物必须含 <html");

    // ③ 报告：每格式一行，含字节数 + 实际路径（内容等式，钉住 R-56② 的报告面）。
    let (pages, blocks, glyphs) = expected.stats();
    let stdout = stdout_str(&output);
    assert!(
        stdout.contains(&format!(
            "已导出 3/3 个格式（{pages} 页 / {blocks} 块 / {glyphs} 字形）："
        )),
        "多格式 stdout 必须报 页/块/字形：\n{stdout}"
    );
    for (id, path, bytes) in [
        (ExporterId::Pdf, &pdf_path, &pdf),
        (ExporterId::Svg, &svg_path, &svg),
        (ExporterId::Html, &html_path, &html),
    ] {
        let row = format_row(id, bytes.len(), path);
        assert!(
            stdout.contains(&row),
            "多格式 stdout 必须报每格式字节数（期望行 {row:?}）：\n{stdout}"
        );
    }
}

/// `--headers` 与多格式**组合生效**：PDF 有 9pt 页眉页脚字形轮廓（条数 == 复算 Furniture
/// 字形数），SVG/HTML 有 `class="furniture"` 分组（每页一组），三份仍与独立复算逐字节相同。
#[test]
fn test_multi_format_with_headers_furniture_in_all_three() {
    let dir = TempDir::new("multi-headers");
    let canonical = canonical_2pages();
    let mta_bytes = container(&canonical, Some(DOC_TITLE), &[]);
    let mta = write_mta(&dir, "book.mta", &mta_bytes);
    let out_dir = dir.path().join("out");

    let output = run_build(&mta, &out_dir, &["--format", "pdf,svg,html", "--headers"]);
    assert_success(&output, "--headers + 多格式 build");

    let pdf = std::fs::read(out_dir.join("book.pdf")).expect("读 PDF");
    let svg = std::fs::read(out_dir.join("book.svg")).expect("读 SVG");
    let html = std::fs::read(out_dir.join("book.html")).expect("读 HTML");

    // 独立复算必须走同一个入口（资源表 + 页眉页脚同时生效）。
    let expected = expected_outputs(&canonical, &mta_bytes, true, Some(DOC_TITLE), "book");
    assert_eq!(expected.layout.pages.len(), 2, "夹具必须恰好排 2 页");
    assert_eq!(
        pdf,
        expected.bytes(ExporterId::Pdf),
        "--headers + 多格式的 PDF 必须与独立复算逐字节相同"
    );
    assert_eq!(
        svg,
        expected.bytes(ExporterId::Svg),
        "--headers + 多格式的 SVG 必须与独立复算逐字节相同"
    );
    assert_eq!(
        html,
        expected.bytes(ExporterId::Html),
        "--headers + 多格式的 HTML 必须与独立复算逐字节相同"
    );

    // PDF：页眉页脚字形轮廓条数 == 复算的 Furniture 字形数（内容等式）。
    let glyphs = furniture_glyph_count(&expected.layout);
    assert_ne!(glyphs, 0, "夹具必须产 Furniture 字形");
    assert_eq!(
        count_bytes(&pdf, FURNITURE_GLYPH_MARKER),
        glyphs,
        "PDF 里 9pt 页眉页脚字形轮廓条数必须等于复算的 Furniture 字形数"
    );
    // SVG / HTML：每页一个 furniture 分组（页眉页脚没被多格式导出吞掉）。
    for (name, bytes) in [("SVG", &svg), ("HTML", &html)] {
        let text = String::from_utf8_lossy(bytes);
        assert!(
            text.contains(SVG_HTML_FURNITURE_MARKER),
            "{name} 必须有页眉页脚分组（--headers 必须与多格式组合生效）"
        );
        assert!(
            text.matches(SVG_HTML_FURNITURE_MARKER).count() >= expected.layout.pages.len(),
            "{name} 每页都要有页眉页脚分组"
        );
    }
}

/// 未知格式：非零退出 + stderr 点名格式 + MT-4001，且在排版前拒绝、不写任何产物。
/// 混入合法格式（`pdf,docx`）也整条命令失败——不许"导一半"。
#[test]
fn test_unknown_format_is_rejected() {
    let dir = TempDir::new("bad-format");
    let canonical = canonical_plain();
    let mta_bytes = container(&canonical, None, &[]);
    let mta = write_mta(&dir, "book.mta", &mta_bytes);

    let single_out = dir.path().join("book.pdf");
    let bad = run_build(&mta, &single_out, &["--format", "docx"]);
    let stderr = stderr_str(&bad);
    assert!(!bad.status.success(), "未知格式必须非零退出");
    assert_eq!(bad.status.code(), Some(2), "未知格式是用法错误（退出码 2）");
    assert!(
        stderr.contains("docx"),
        "错误必须点名未知格式本身：\n{stderr}"
    );
    assert!(
        stderr.contains("MT-4001"),
        "错误必须带 MT 码（MT-4001 导出不支持）：\n{stderr}"
    );
    assert!(
        !single_out.exists(),
        "未知格式必须在排版/导出前拒绝，不得写出 {}",
        single_out.display()
    );

    // 合法 + 未知混写：整条命令失败，不静默导出合法的那些。
    let mixed_out = dir.path().join("mixed");
    let mixed = run_build(&mta, &mixed_out, &["--format", "pdf,docx"]);
    assert!(
        !mixed.status.success(),
        "含未知格式的 --format 列表必须整条失败：\n{}",
        stdout_str(&mixed)
    );
    assert!(
        stderr_str(&mixed).contains("docx"),
        "混写时错误必须点名未知格式：\n{}",
        stderr_str(&mixed)
    );
    assert!(
        !mixed_out.join("book.pdf").exists(),
        "混写时不得先导出合法格式（拒绝要发生在排版/导出前）"
    );
}

/// 不给 `-o`：行为保持现状——用法错误、退出码 2、stderr 提示用法（不破坏既有 e2e 约定）。
#[test]
fn test_build_without_output_keeps_usage_error() {
    let dir = TempDir::new("no-output");
    let canonical = canonical_plain();
    let mta_bytes = container(&canonical, None, &[]);
    let mta = write_mta(&dir, "book.mta", &mta_bytes);

    let output = Command::new(env!("CARGO_BIN_EXE_matia-cli"))
        .arg("build")
        .arg(&mta)
        .output()
        .expect("CLI 二进制必须能启动");
    assert!(!output.status.success(), "缺 -o 必须非零退出");
    assert_eq!(
        output.status.code(),
        Some(2),
        "缺 -o 是用法错误（退出码 2，保持现状）"
    );
    assert!(
        stderr_str(&output).contains("用法"),
        "缺 -o 时 stderr 必须打印用法：\n{}",
        stderr_str(&output)
    );
}

/// 重复 `--format` 与逗号分隔等价：`--format pdf --format svg` 累积成两个格式，
/// 只写这两份（没有 html），内容仍与独立复算逐字节相同。
#[test]
fn test_repeated_format_flags_accumulate() {
    let dir = TempDir::new("repeated-format");
    let canonical = canonical_plain();
    let mta_bytes = container(&canonical, None, &[]);
    let mta = write_mta(&dir, "book.mta", &mta_bytes);
    let out_dir = dir.path().join("out");

    let output = run_build(
        &mta,
        &out_dir,
        &["--format", "pdf", "--format", "svg", "--no-headers"],
    );
    assert_success(&output, "重复 --format build");
    let pdf = std::fs::read(out_dir.join("book.pdf")).expect("读 PDF");
    let svg = std::fs::read(out_dir.join("book.svg")).expect("读 SVG");
    let expected = expected_outputs(&canonical, &mta_bytes, false, None, "book");
    assert_eq!(pdf, expected.bytes(ExporterId::Pdf));
    assert_eq!(svg, expected.bytes(ExporterId::Svg));
    assert!(
        !out_dir.join("book.html").exists(),
        "没请求 html 时不得写出 book.html"
    );
    assert!(
        stdout_str(&output).contains("已导出 2/2 个格式"),
        "重复 --format 必须累积成 2 个格式：\n{}",
        stdout_str(&output)
    );
}

/// 部分格式失败：**不静默、也不放弃其余格式**——成功格式照写并报字节数，
/// 失败格式点名 MT-4001 并让整条命令非零退出（成功/失败清单都要有）。
///
/// 注入方式：把目标文件位置先占成**目录**（`<out>/book.svg/`），写盘必然失败；
/// 这是真实写盘错误路径（不 mock），PDF/HTML 仍必须成功写出且内容正确。
#[test]
fn test_partial_format_failure_reports_and_exits_nonzero() {
    let dir = TempDir::new("partial-fail");
    let canonical = canonical_plain();
    let mta_bytes = container(&canonical, None, &[]);
    let mta = write_mta(&dir, "book.mta", &mta_bytes);
    let out_dir = dir.path().join("out");
    // 占位：让 svg 的写盘目标是一个**目录**（EISDIR）。
    std::fs::create_dir_all(out_dir.join("book.svg")).expect("建占位目录");

    let output = run_build(
        &mta,
        &out_dir,
        &["--format", "pdf,svg,html", "--no-headers"],
    );
    let stdout = stdout_str(&output);
    let stderr = stderr_str(&output);
    assert!(
        !output.status.success(),
        "部分格式失败必须非零退出（不许静默）\nstdout：\n{stdout}"
    );
    assert_eq!(
        output.status.code(),
        Some(1),
        "部分格式失败是本轮导出失败（退出码 1）"
    );
    assert!(
        stdout.contains("失败") && stdout.contains("book.svg"),
        "stdout 必须报告失败清单（点名 svg）：\n{stdout}"
    );
    assert!(
        stderr.contains("MT-4001") && stderr.contains("SVG"),
        "stderr 必须给失败格式的错误码与格式名：\n{stderr}"
    );

    // 成功格式照常写出且内容正确（不因一份失败而丢掉/污染其它格式）。
    let expected = expected_outputs(&canonical, &mta_bytes, false, None, "book");
    let pdf = std::fs::read(out_dir.join("book.pdf")).expect("PDF 仍必须写出");
    let html = std::fs::read(out_dir.join("book.html")).expect("HTML 仍必须写出");
    assert_eq!(pdf, expected.bytes(ExporterId::Pdf));
    assert_eq!(html, expected.bytes(ExporterId::Html));
    assert!(
        out_dir.join("book.svg").is_dir(),
        "失败格式的目标位置保持原样（不写半成品）"
    );
    // 成功/失败都必须报字节数：pdf/html 的行在 stdout 里。
    for (id, path, bytes) in [
        (ExporterId::Pdf, out_dir.join("book.pdf"), &pdf),
        (ExporterId::Html, out_dir.join("book.html"), &html),
    ] {
        let row = format_row(id, bytes.len(), &path);
        assert!(
            stdout.contains(&row),
            "成功格式仍须报字节数（期望行 {row:?}）：\n{stdout}"
        );
    }
}
