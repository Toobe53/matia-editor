// SPDX-License-Identifier: LicenseRef-Proprietary
// Copyright 2026 The Matia Authors. All rights reserved.
//! **V-1 图的生产接线 e2e**：真实 `.mta`（含 `resources/**` 图 + `Figure` 节点）
//! → `matia build` → PDF 里真的出现 `/Subtype /Image` 与题注文本。
//!
//! 为什么必须是 e2e（而不是 core 单测）：core 的 `layout_with_resources` 已经有
//! `tests/figure.rs` 钉排版几何；这里钉的是**生产接线**——CLI 打开容器后有没有
//! 把 `resources/**` 解码成资源表、有没有把它传给排版入口、坏资源会不会吞掉整份文档。
//! 反例：任何一环漏接，PDF 都能正常导出（只是图悄悄没了），core 测试全绿。
//!
//! 造容器的纪律：**不引新依赖**（`matia-cli` 没有 `png`/zip writer）。所以这里
//! ① 用 74 字节的固定 PNG 夹具（`png` crate 编码结果，逐字节固定）；
//! ② 用一个最小 STORE zip 写入器（`.mta` 容器层不校验 CRC，见 `container.rs` 头部表）。
//! 期望值一律**独立复算**：同样的 canonical/资源经 core 的 `layout_with_resources`
//! 排一遍，再拿 `<页数>/<块数>/<字形数>` 与 CLI stdout 对照——不是"跑通即过"。

use std::path::{Path, PathBuf};
use std::process::Command;

use matia_core::doc::resources::decode_resources;
use matia_core::doc::Tree;
use matia_core::geom::Length;
use matia_core::layout::{
    layout_with_options, layout_with_resources, FurnitureOpts, LayoutOptions, LayoutResult,
    PageItem, PageSetup,
};
use matia_core::render::registry::{Capabilities, ExportOpts, ExporterId, Registry};
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";
/// 夹具书名（容器 manifest 的 `title`，偶数页页眉；与 [`MANIFEST`] 同源）。
const DOC_TITLE: &str = "figure-wire";
/// 页眉页脚的字号 9pt 在 PDF 内容流里的 `cm` 缩放（9/1000）。正文字号 10.5pt →
/// 0.010500，所以这个子串只会来自 Furniture（内容等式，不是阈值）。
const FURNITURE_GLYPH_MARKER: &[u8] = b"0.009000 0 0 0.009000";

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
            "matia-e2e-figure-{tag}-{}-{nanos}",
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

/// 最小 STORE zip 写入器：只为造测试容器，不是生产代码。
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

const MANIFEST: &[u8] = br#"{"title":"figure-wire","format_version":3}"#;

/// 带图节点的 canonical（`Figure.text` = 资源名，`FigureCaption` 紧跟图）。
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

/// 不带图节点的 canonical（证明"有资源但不引用"的零行为变化）。
fn canonical_plain() -> Vec<u8> {
    "format_version\t3\n\
     doc-0001\tDocument\t-\t0\t\n\
     par-0002\tParagraph\t0\t0\t无图文档：第一段正文。\n\
     par-0003\tParagraph\t0\t0\t无图文档：第二段正文。\n"
        .as_bytes()
        .to_vec()
}

fn container(canonical: &[u8], resources: &[(&str, &[u8])]) -> Vec<u8> {
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("manifest.json", MANIFEST),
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
fn run_build(mta: &Path, pdf: &Path, headers: bool) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_matia-cli"));
    command
        .arg("build")
        .arg(mta)
        .arg("-o")
        .arg(pdf)
        .arg("--font")
        .arg(asset(FONT_REL));
    if headers {
        command.arg("--headers");
    }
    command
        .output()
        .expect("CLI 二进制必须能启动（cargo test 会构建它）")
}

/// 期望值（独立复算）：同样 canonical + 容器资源经 core 排一遍。
///
/// 返回 `(页数, 块数, 字形数, PDF 文本层序列)`；CLI 的 stdout 与 PDF 必须与之相等。
fn expected_layout(canonical: &[u8], container_bytes: &[u8]) -> (usize, usize, usize, String) {
    let font_data = font_bytes();
    let font = FontRef::new(&font_data).expect("字体解析");
    let text = std::str::from_utf8(canonical).expect("canonical 是 UTF-8");
    let tree = Tree::from_canonical(text).expect("canonical 必须可解析");
    let (resources, _issues) = decode_resources(container_bytes);
    // CLI 的 `--size` 默认 10.5pt（`a4_default()` 的正文也是 10.5pt，这里显式对齐）。
    let mut setup = PageSetup::a4_default();
    setup.body_size = Length::from_milli((10.5_f64 * 1000.0) as i32);
    let (res, _diagnostics) =
        layout_with_resources(&tree, &font, &setup, &resources).expect("期望排版必须成功");
    let blocks: usize = res.pages.iter().map(|p| p.blocks.len()).sum();
    let text_layer = matia_core::render::pdf::to_pdf_text(&res);
    (res.pages.len(), blocks, res.glyph_count, text_layer)
}

/// 独立复算：统一入口（资源表 + 页眉页脚同时生效）的排版结果。
fn expected_layout_with_headers(canonical: &[u8], container_bytes: &[u8]) -> LayoutResult {
    let font_data = font_bytes();
    let font = FontRef::new(&font_data).expect("字体解析");
    let text = std::str::from_utf8(canonical).expect("canonical 是 UTF-8");
    let tree = Tree::from_canonical(text).expect("canonical 必须可解析");
    let (resources, _issues) = decode_resources(container_bytes);
    let mut setup = PageSetup::a4_default();
    setup.body_size = Length::from_milli((10.5_f64 * 1000.0) as i32);
    let options = LayoutOptions {
        resources: Some(&resources),
        furniture: Some(FurnitureOpts {
            doc_title: Some(DOC_TITLE),
            enabled: true,
        }),
    };
    let (res, diagnostics) =
        layout_with_options(&tree, &font, &setup, &options).expect("期望排版必须成功");
    assert!(
        diagnostics.is_empty(),
        "正常夹具不应有诊断：{diagnostics:?}"
    );
    res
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

fn stdout_str(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_str(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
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

/// 断言 CLI 打印的统计行与独立复算逐项相等（页/块/字形）。
fn assert_stats_match(stdout: &str, expected: (usize, usize, usize, String)) {
    let (pages, blocks, glyphs, _) = expected;
    let needle = format!("（{pages} 页 / {blocks} 块 / {glyphs} 字形 /");
    assert!(
        stdout.contains(&needle),
        "CLI 统计行必须与独立复算相等（期望含 {needle:?}）：\n{stdout}"
    );
}

// ───────────────────────────────────────────────────────── 测试

/// 正样本：`resources/figs/dot.png` + `Figure` 节点 → PDF 含图 XObject、页数/文本层正确。
#[test]
fn test_build_with_figure_embeds_png_in_pdf() {
    let dir = TempDir::new("good");
    let canonical = canonical_with_figure("figs/dot.png");
    let mta_bytes = container(&canonical, &[("resources/figs/dot.png", DOT_PNG)]);
    let mta = write_mta(&dir, "book.mta", &mta_bytes);
    let pdf_path = dir.path().join("book.pdf");

    let output = run_build(&mta, &pdf_path, false);
    let stdout = stdout_str(&output);
    let stderr = stderr_str(&output);
    assert!(
        output.status.success(),
        "build 必须成功（stderr）：\n{stderr}\nstdout：\n{stdout}"
    );
    assert!(
        !stderr.contains("panicked"),
        "任何输入都不得 panic：\n{stderr}"
    );

    let pdf = std::fs::read(&pdf_path).expect("build 必须写出 PDF");
    // ① 图真的进 PDF 了：**恰好一个**图像 XObject，字典里的宽高 = 夹具像素尺寸
    //    （内容等式，不是"至少一张"的阈值断言）。
    assert_eq!(
        count_bytes(&pdf, b"/Subtype /Image"),
        1,
        "单图文档的 PDF 必须恰好含 1 个 `/Subtype /Image` 图像 XObject"
    );
    assert_eq!(
        count_bytes(&pdf, b"/Width 8 /Height 8"),
        1,
        "PDF 图像 XObject 的宽高必须等于夹具 8×8 像素（内容等式）"
    );
    // ② 页面：PDF 页对象条数 == 独立复算的页数。
    let expected = expected_layout(&canonical, &mta_bytes);
    assert_eq!(
        pdf_page_count(&pdf),
        expected.0,
        "PDF 页对象条数必须等于复算页数"
    );
    assert_eq!(expected.0, 1, "夹具必须恰好排出 1 页（内容等式）");
    // ③ 统计行（页/块/字形）逐项相等 —— CLI 排版结果 == 独立复算结果。
    assert_stats_match(&stdout, expected.clone());
    // ④ 文本层：题注没有被图挤掉（图 + 题注同页），且 PDF 带 ToUnicode CMap。
    let (_, _, _, text_layer) = expected;
    assert!(
        text_layer.contains("图 1-1\u{3000}图说明"),
        "题注文本必须是「图 1-1　图说明」（编号默认启用）：{text_layer:?}"
    );
    assert!(
        text_layer.contains("图的接线验收"),
        "图前正文必须仍在文本层：{text_layer:?}"
    );
    assert_eq!(
        count_bytes(&pdf, b"/ToUnicode"),
        1,
        "单字体文档的 PDF 文本层必须恰好 1 份 /ToUnicode CMap"
    );
}

/// 坏 PNG：跳过 + stderr 点名；文档其余内容照常导出（非阻断、不 panic）。
#[test]
fn test_build_with_bad_png_reports_issue_and_still_exports() {
    let dir = TempDir::new("bad");
    let canonical = canonical_with_figure("figs/bad.png");
    let mta_bytes = container(&canonical, &[("resources/figs/bad.png", b"not a png")]);
    let mta = write_mta(&dir, "book.mta", &mta_bytes);
    let pdf_path = dir.path().join("book.pdf");

    let output = run_build(&mta, &pdf_path, false);
    let stdout = stdout_str(&output);
    let stderr = stderr_str(&output);
    assert!(
        output.status.success(),
        "坏图必须非阻断（文档照常导出）：\n{stderr}"
    );
    assert!(!stderr.contains("panicked"), "坏图不得 panic：\n{stderr}");
    assert!(
        stderr.contains("figs/bad.png") && stderr.contains("MT-4001"),
        "stderr 必须点名坏图与 MT-4001：\n{stderr}"
    );
    let pdf = std::fs::read(&pdf_path).expect("PDF 仍必须写出");
    assert_eq!(
        count_bytes(&pdf, b"/Subtype /Image"),
        0,
        "坏图不得被渲染成图像 XObject"
    );
    // 其余内容照常：统计行 == 独立复算（缺图路径下 core 同判据）。
    let expected = expected_layout(&canonical, &mta_bytes);
    assert_stats_match(&stdout, expected.clone());
    assert!(
        expected.3.contains("图说明"),
        "坏图时题注仍按文本照排：{:?}",
        expected.3
    );
}

/// 缺资源（`Figure.text` 指向不存在的资源名）：非阻断 + 明确诊断，图不产出。
#[test]
fn test_build_with_missing_resource_reports_diagnostic() {
    let dir = TempDir::new("missing");
    let canonical = canonical_with_figure("figs/absent.png");
    // 容器里没有任何 resources/ 条目。
    let mta_bytes = container(&canonical, &[]);
    let mta = write_mta(&dir, "book.mta", &mta_bytes);
    let pdf_path = dir.path().join("book.pdf");

    let output = run_build(&mta, &pdf_path, false);
    let stderr = stderr_str(&output);
    assert!(
        output.status.success(),
        "缺资源不得阻断整份文档：\n{stderr}"
    );
    assert!(
        stderr.contains("figs/absent.png") && stderr.contains("MT-4001"),
        "缺资源必须被点名（MT-4001）：\n{stderr}"
    );
    let pdf = std::fs::read(&pdf_path).expect("PDF 仍必须写出");
    assert_eq!(count_bytes(&pdf, b"/Subtype /Image"), 0, "缺资源不产图");
    assert_stats_match(
        &stdout_str(&output),
        expected_layout(&canonical, &mta_bytes),
    );
}

/// 有 `resources/` 但文档不引用任何图：PDF 与"无资源容器"**逐字节相同**
/// （= 资源解码 + `layout_with_resources` 接线不改无图文档的导出字节）。
#[test]
fn test_unreferenced_resource_does_not_change_pdf_bytes() {
    let dir = TempDir::new("unused");
    let canonical = canonical_plain();
    let with_res = container(&canonical, &[("resources/figs/dot.png", DOT_PNG)]);
    let without_res = container(&canonical, &[]);
    let mta_with = write_mta(&dir, "with-res.mta", &with_res);
    let mta_without = write_mta(&dir, "without-res.mta", &without_res);
    // 输出文件名必须相同（stem 会进 PDF 元数据），所以放进两个子目录。
    let out_a = dir.path().join("a");
    let out_b = dir.path().join("b");
    std::fs::create_dir_all(&out_a).expect("建输出目录");
    std::fs::create_dir_all(&out_b).expect("建输出目录");
    let pdf_a = out_a.join("book.pdf");
    let pdf_b = out_b.join("book.pdf");

    let out_a_run = run_build(&mta_with, &pdf_a, false);
    let out_b_run = run_build(&mta_without, &pdf_b, false);
    assert!(
        out_a_run.status.success() && out_b_run.status.success(),
        "两次 build 都必须成功：\n{}\n{}",
        stderr_str(&out_a_run),
        stderr_str(&out_b_run)
    );
    let bytes_a = std::fs::read(&pdf_a).expect("读 PDF A");
    let bytes_b = std::fs::read(&pdf_b).expect("读 PDF B");
    assert_eq!(
        bytes_a,
        bytes_b,
        "未被引用的 resources/ 条目不得改变无图文档的 PDF 字节（{} vs {} 字节）",
        bytes_a.len(),
        bytes_b.len()
    );
    assert_eq!(
        count_bytes(&bytes_a, b"/Subtype /Image"),
        0,
        "无 Figure 节点时不得出现图像 XObject"
    );
}

/// 旧生产入口（R-39 之前 CLI 默认走的就是这条）的 PDF 字节：
/// `layout_with_resources` → `Registry::export(Pdf)`。
fn expected_old_pdf(canonical: &[u8], container_bytes: &[u8], stem: &str) -> Vec<u8> {
    let font_data = font_bytes();
    let font = FontRef::new(&font_data).expect("字体解析");
    let text = std::str::from_utf8(canonical).expect("canonical 是 UTF-8");
    let tree = Tree::from_canonical(text).expect("canonical 必须可解析");
    let (resources, _issues) = decode_resources(container_bytes);
    let mut setup = PageSetup::a4_default();
    setup.body_size = Length::from_milli((10.5_f64 * 1000.0) as i32);
    let (res, _diagnostics) =
        layout_with_resources(&tree, &font, &setup, &resources).expect("期望排版必须成功");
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

/// **R-39 组合 e2e**：含图 `.mta` + `--headers` 在**同一次** `matia build` 里同时生效——
/// PDF 同时含 `/Subtype /Image` 与 9pt 页眉页脚字形轮廓（条数与独立复算的 Furniture
/// 字形数相等），页数/统计行与 `layout_with_options` 复算逐项相等。
///
/// 零行为变化的一半也在同一测试里：同一容器**不带** `--headers` 时 PDF 与旧生产入口
/// （`layout_with_resources` + `Registry::export(Pdf)`）**逐字节相同**、9pt 字形条数为 0。
#[test]
fn test_build_with_headers_embeds_image_and_furniture_together() {
    let dir = TempDir::new("headers-figure");
    let canonical = canonical_with_figure("figs/dot.png");
    let mta_bytes = container(&canonical, &[("resources/figs/dot.png", DOT_PNG)]);
    let mta = write_mta(&dir, "book.mta", &mta_bytes);
    // 输出文件名必须相同（stem 会进 PDF 元数据），所以放进两个子目录。
    let pdf_with = dir.path().join("with").join("book.pdf");
    let pdf_without = dir.path().join("without").join("book.pdf");
    std::fs::create_dir_all(pdf_with.parent().expect("父目录")).expect("建输出目录");
    std::fs::create_dir_all(pdf_without.parent().expect("父目录")).expect("建输出目录");

    // ① 独立复算：统一入口（资源 + 页眉页脚）——图与 Furniture 必须同页共存。
    let expected = expected_layout_with_headers(&canonical, &mta_bytes);
    let furniture_glyphs = furniture_glyph_count(&expected);
    assert_ne!(
        furniture_glyphs, 0,
        "夹具必须产 Furniture 字形（否则下面的条数等式没有意义）"
    );
    let image_page = expected
        .pages
        .iter()
        .position(|page| {
            page.items
                .iter()
                .any(|item| matches!(item, PageItem::Image(_)))
        })
        .expect("复算必须产 PageItem::Image");
    assert!(
        expected.pages[image_page]
            .items
            .iter()
            .any(|item| matches!(item, PageItem::Furniture(_))),
        "复算里 Image 与 Furniture 必须同一页（R-39 组合语义）"
    );
    let image_total: usize = expected
        .pages
        .iter()
        .flat_map(|page| page.items.iter())
        .filter(|item| matches!(item, PageItem::Image(_)))
        .count();
    assert_eq!(image_total, 1, "单图文档必须恰好产出一张 PageItem::Image");

    // ② 跑 CLI：--headers 与图资源**同一次** build 同时生效。
    let with = run_build(&mta, &pdf_with, true);
    let stdout = stdout_str(&with);
    let stderr = stderr_str(&with);
    assert!(
        with.status.success(),
        "含图 + --headers 的 build 必须成功（stderr）：\n{stderr}\nstdout：\n{stdout}"
    );
    assert!(
        !stderr.contains("panicked"),
        "任何输入都不得 panic：\n{stderr}"
    );
    assert!(
        !stderr.contains("页眉页脚") && !stderr.contains("尚未合并") && !stderr.contains("不生效"),
        "含图 + --headers 不得再报「保图舍页眉页脚」的降级告警：\n{stderr}"
    );
    let pdf = std::fs::read(&pdf_with).expect("build 必须写出 PDF");
    // 图真的还在：恰好一个图像 XObject，宽高 = 夹具像素尺寸（内容等式）。
    assert_eq!(
        count_bytes(&pdf, b"/Subtype /Image"),
        1,
        "含图 + --headers 的 PDF 必须恰好含 1 个 `/Subtype /Image`（图没被页眉页脚挤掉）"
    );
    assert_eq!(
        count_bytes(&pdf, b"/Width 8 /Height 8"),
        1,
        "PDF 图像 XObject 的宽高必须等于夹具 8×8 像素（内容等式）"
    );
    // 页眉页脚真的也在：9pt 字形轮廓条数 == 复算的 Furniture 字形数。
    assert_eq!(
        pdf_page_count(&pdf),
        expected.pages.len(),
        "PDF 页对象条数必须等于复算页数"
    );
    assert_eq!(
        count_bytes(&pdf, FURNITURE_GLYPH_MARKER),
        furniture_glyphs,
        "PDF 里 9pt 页眉页脚字形轮廓条数必须等于复算的 Furniture 字形数"
    );
    // 统计行（页/块/字形）== 统一入口复算（Furniture 不计入 glyph_count）。
    let blocks: usize = expected.pages.iter().map(|page| page.blocks.len()).sum();
    let text_layer = matia_core::render::pdf::to_pdf_text(&expected);
    assert_stats_match(
        &stdout,
        (
            expected.pages.len(),
            blocks,
            expected.glyph_count,
            text_layer,
        ),
    );

    // ③ 零行为变化：不带 --headers 的 PDF 与旧生产入口逐字节相同、无 9pt 字形。
    let without = run_build(&mta, &pdf_without, false);
    assert!(
        without.status.success(),
        "不带 --headers 的 build 必须成功：\n{}",
        stderr_str(&without)
    );
    let plain_pdf = std::fs::read(&pdf_without).expect("不带 --headers 的 build 必须写出 PDF");
    let control = expected_old_pdf(&canonical, &mta_bytes, "book");
    assert_eq!(
        plain_pdf,
        control,
        "不带 --headers 的 PDF 必须与旧生产入口（layout_with_resources + Registry::export）\
         逐字节相同：{} vs {} 字节",
        plain_pdf.len(),
        control.len()
    );
    assert_eq!(
        count_bytes(&plain_pdf, FURNITURE_GLYPH_MARKER),
        0,
        "不带 --headers 时 PDF 不得出现 9pt 页眉页脚字形"
    );
}
