// SPDX-License-Identifier: LicenseRef-Proprietary
// Copyright 2026 The Matia Authors. All rights reserved.
//! **H-11 三态导出 e2e**：同一份 `.mta` → PDF 文稿 + 演示 `player.html` + 交互 `interactions.json`。
//!
//! 钉的是生产接线与**内容同源**：
//! 1. `--format pdf,player,interactions` 一次排版产出三份非空文件（`<stem>.pdf` /
//!    `<stem>.player.html` / `<stem>.interactions.json`）；
//! 2. 演示播放页 == 内核 HTML 投影（逐字符保留 `<head>` 前缀与 `<body>` 全内容）+ 注入的
//!    单页播放器外壳（CSS/JS/按钮），完全离线（无外链脚本/样式）；
//! 3. 交互定义 == 最小 `matia.interactions/1` JSON（title/pages/blocks 来自同一次排版）；
//! 4. 单格式 `-o` 文件路径规则与未知格式排版前拒绝（含新格式名的未知列表）。
//!
//! 跑：`cargo test -p matia-cli --test e2e_tristate`

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use matia_core::doc::resources::decode_resources;
use matia_core::doc::Tree;
use matia_core::geom::Length;
use matia_core::layout::{
    layout_with_options, FurnitureOpts, LayoutOptions, LayoutResult, PageSetup,
};
use matia_core::render::registry::{Capabilities, ExportOpts, ExporterId, Registry};
use skrifa::FontRef;

const FONT_REL: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";
const DOC_TITLE: &str = "三态导出 e2e 书名";

fn asset(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn font_bytes() -> Vec<u8> {
    std::fs::read(asset(FONT_REL)).expect("字体缺失：先跑 scripts/bootstrap.sh")
}

/// 唯一临时目录（进程号 + 纳秒；Drop 时清理自己的产物）。
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "matia-e2e-tristate-{tag}-{}-{nanos}",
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

/// 最小 STORE zip 写入器：只为造测试容器，不是生产代码（与 `e2e_formats` 同款）。
fn store_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let name_len = name.len() as u16;
        let size = data.len() as u32;
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&[0, 0]);
        central.extend_from_slice(&[0, 0]);
        central.extend_from_slice(&[0, 0, 0, 0]);
        central.extend_from_slice(&[0, 0, 0, 0]);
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
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

/// 两段正文（无图、无页眉页脚）。
fn canonical_plain() -> Vec<u8> {
    "format_version\t3\n\
     doc-0001\tDocument\t-\t0\t\n\
     par-0002\tParagraph\t0\t0\t三态导出：第一段正文。\n\
     par-0003\tParagraph\t0\t0\t三态导出：第二段正文。\n"
        .as_bytes()
        .to_vec()
}

fn container_with_title(canonical: &[u8], title: &str) -> Vec<u8> {
    let manifest = format!("{{\"title\":\"{title}\",\"format_version\":3}}").into_bytes();
    store_zip(&[
        ("manifest.json", manifest.as_slice()),
        ("content.canonical", canonical),
    ])
}

fn write_mta(dir: &TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).expect("写测试 .mta");
    path
}

// ───────────────────────────────────────────────────────── 跑 CLI + 独立复算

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

/// 独立复算的期望：同一 canonical + 容器资源 → `layout_with_options` → HTML 投影。
fn expected(canonical: &[u8], container_bytes: &[u8], stem: &str) -> (LayoutResult, String) {
    let font_data = font_bytes();
    let font = FontRef::new(&font_data).expect("字体解析");
    let tree = Tree::from_canonical_bytes(canonical).expect("夹具 canonical 必须合法");
    let (resources, issues) = decode_resources(container_bytes);
    assert!(issues.is_empty(), "夹具不应有资源诊断：{issues:?}");
    let mut setup = PageSetup::a4_default();
    setup.body_size = Length::from_milli((10.5_f64 * 1000.0) as i32);
    let options = LayoutOptions {
        resources: Some(&resources),
        furniture: Some(FurnitureOpts {
            doc_title: Some(DOC_TITLE),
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
    let html = registry
        .export(ExporterId::Html, &layout, &font, &opts, &Capabilities::NONE)
        .expect("期望 HTML 导出必须成功");
    let html = String::from_utf8(html).expect("内核 HTML 是 UTF-8");
    (layout, html)
}

fn read_text(path: &Path) -> String {
    String::from_utf8(std::fs::read(path).expect("产物必须存在")).expect("产物是 UTF-8")
}

// ───────────────────────────────────────────────────────── 测试

/// 一次排版 → 三份非空产物：PDF 文稿 / 演示 `player.html` / 交互 `interactions.json`。
#[test]
fn exports_pdf_player_interactions_from_one_mta() {
    let tmp = TempDir::new("three");
    let canonical = canonical_plain();
    let mta_bytes = container_with_title(&canonical, DOC_TITLE);
    let mta = write_mta(&tmp, "book.mta", &mta_bytes);
    let out_dir = tmp.path().join("out");
    std::fs::create_dir_all(&out_dir).expect("建输出目录");

    let output = run_build(&mta, &out_dir, &["--format", "pdf,player,interactions"]);
    assert_success(&output, "--format pdf,player,interactions");

    let pdf_path = out_dir.join("book.pdf");
    let player_path = out_dir.join("book.player.html");
    let interactions_path = out_dir.join("book.interactions.json");
    let pdf = std::fs::read(&pdf_path).expect("PDF 产物必须写出");
    let player = read_text(&player_path);
    let interactions = read_text(&interactions_path);
    assert!(!pdf.is_empty(), "PDF 产物必须非空");
    assert!(!player.is_empty(), "player.html 必须非空");
    assert!(!interactions.is_empty(), "interactions.json 必须非空");
    assert!(pdf.starts_with(b"%PDF-"), "PDF 必须以 %PDF- 开头");
    assert!(player.contains("<title>book</title>"));

    // 独立复算：同一次排版的内核 HTML 投影。
    let (layout, kernel_html) = expected(&canonical, &mta_bytes, "book");
    let pages = layout.pages.len();
    let blocks: usize = layout.pages.iter().map(|p| p.blocks.len()).sum();

    // 内容同源：`<head>` 前缀原样保留；`<body>` 里的 slide/字形/块一字不动。
    let head_end = kernel_html
        .find("</head>")
        .expect("内核 HTML 必须有 </head>");
    assert!(
        player.starts_with(&kernel_html[..head_end]),
        "player.html 必须原样保留内核 HTML 的 <head> 前缀"
    );
    let body_start = kernel_html.find("<body>").expect("内核 HTML 必须有 <body>") + "<body>".len();
    let body_end = kernel_html
        .rfind("</body>")
        .expect("内核 HTML 必须有 </body>");
    assert!(
        player.contains(&kernel_html[body_start..body_end]),
        "player.html 必须逐字符保留内核 HTML 的 <body> 内容（不重排/不改字形）"
    );
    // 播放器外壳：单页切换 CSS、导航按钮、脚本、进度（页数来自同一次排版）。
    assert!(
        player.contains("id=\"matia-player-style\""),
        "必须注入播放器样式"
    );
    assert!(
        player.contains("id=\"matia-player-script\""),
        "必须注入播放器脚本"
    );
    assert!(player.contains("data-action=\"prev\""), "必须有上一页按钮");
    assert!(player.contains("data-action=\"next\""), "必须有下一页按钮");
    let progress = format!("<span class=\"matia-progress\" data-progress>1 / {pages}</span>");
    assert!(
        player.contains(&progress),
        "进度条必须显示 1 / {pages}，实际 player 片段：{}",
        &player[player.len().saturating_sub(400)..]
    );
    // 离线：不引外部脚本/样式（SVG 的 xmlns 不算请求）。
    assert!(
        !player.contains("<script src="),
        "player.html 不得引用外部脚本"
    );
    assert!(!player.contains("<link "), "player.html 不得引用外部样式表");
    assert!(
        !player.contains("@import"),
        "player.html 不得 @import 外部资源"
    );

    // 交互定义：最小 schema，统计量来自同一次排版。
    let expected_json = format!(
        "{{\n  \"format\": \"matia.interactions/1\",\n  \"title\": \"{DOC_TITLE}\",\n  \"page_count\": {pages},\n  \"block_count\": {blocks},\n  \"interactions\": []\n}}\n"
    );
    assert_eq!(
        interactions, expected_json,
        "interactions.json 必须是最小 schema 且统计量与排版一致"
    );

    // 多格式清单点名两种新格式。
    let stdout = stdout_str(&output);
    assert!(
        stdout.contains("player") && stdout.contains("interactions"),
        "多格式清单必须报告 player/interactions 两项：\n{stdout}"
    );
}

/// 同一份 demo 的独立交互导出与离线包使用同一组已校验动作。
#[test]
fn exports_the_beta_demo_interactions_from_its_timeline() {
    use matia_kernel::{anim::Timeline, container};

    let tmp = TempDir::new("beta-demo");
    let mta = asset("bench/beta-demo/demo.mta");
    let doc = std::fs::read(&mta).expect("读取仓库中的 demo");
    let source = container::read_entry(&doc, "anim/source.json").expect("demo 有动画源");
    let deck = Timeline::from_json(&source)
        .expect("demo 时间轴通过校验")
        .to_mdeck()
        .expect("生成同源演示包");
    let deck_items = container::read_entry(&deck, "interactions.json").expect("演示包含交互定义");
    let deck_items = std::str::from_utf8(&deck_items).expect("交互定义为 UTF-8");
    assert_eq!(
        deck_items,
        r#"[{"id":"mute","trigger":{"type":"click","target":"J"},"action":{"type":"hide","target":"J"}}]"#
    );

    let out = tmp.path().join("demo.interactions.json");
    assert_success(
        &run_build(&mta, &out, &["--format", "interactions"]),
        "demo 交互导出",
    );
    assert_eq!(
        read_text(&out),
        format!("{{\n  \"format\": \"matia.interactions/1\",\n  \"title\": \"Matia 内测演示：五域走通\",\n  \"page_count\": 2,\n  \"block_count\": 9,\n  \"interactions\": {deck_items}\n}}\n")
    );
}

#[test]
fn damaged_animation_fails_interactions_export_and_still_exports_pdf() {
    let tmp = TempDir::new("damaged-animation");
    let source = b"invalid animation payload";
    let mut doc = matia_kernel::container::encode(&[
        ("manifest.json", br#"{"format_version":3}"#),
        ("content.canonical", &canonical_plain()),
        ("anim/source.json", source),
    ])
    .expect("构造带 CRC 的文档");
    let offset = doc
        .windows(source.len())
        .position(|window| window == source)
        .expect("找到动画条目的 STORE 数据");
    doc[offset] ^= 1;
    let mta = write_mta(&tmp, "book.mta", &doc);
    let out = tmp.path().join("out");
    let output = run_build(&mta, &out, &["--format", "interactions,pdf"]);
    assert!(!output.status.success());
    let stderr = stderr_str(&output);
    assert!(stderr.contains("anim/source.json") && stderr.contains("CRC"));
    assert!(!out.join("book.interactions.json").exists());
    assert!(std::fs::read(out.join("book.pdf"))
        .unwrap()
        .starts_with(b"%PDF-"));
}

#[test]
fn invalid_animation_json_fails_interactions_export() {
    let tmp = TempDir::new("invalid-animation-json");
    let mta = write_mta(
        &tmp,
        "book.mta",
        &store_zip(&[
            ("manifest.json", br#"{"format_version":3}"#),
            ("content.canonical", &canonical_plain()),
            ("anim/source.json", b"{}"),
        ]),
    );
    let out = tmp.path().join("book.interactions.json");
    let output = run_build(&mta, &out, &["--format", "interactions"]);
    assert!(!output.status.success());
    let stderr = stderr_str(&output);
    assert!(stderr.contains("anim/source.json") && stderr.contains("invalid animation JSON"));
    assert!(!out.exists());
}

/// 单格式 `-o` 仍是文件路径（原样写出），`-o` 已存在目录时写 `<目录>/<stem>.<ext>`。
#[test]
fn single_format_player_and_interactions_honor_output_path_rules() {
    let tmp = TempDir::new("single");
    let canonical = canonical_plain();
    let mta_bytes = container_with_title(&canonical, DOC_TITLE);
    let mta = write_mta(&tmp, "book.mta", &mta_bytes);

    let player_out = tmp.path().join("演示播放器.html");
    let output = run_build(&mta, &player_out, &["--format", "player"]);
    assert_success(&output, "--format player（文件路径）");
    let player = read_text(&player_out);
    assert!(
        player.contains("id=\"matia-player-script\""),
        "必须写出播放器脚本"
    );

    let json_out = tmp.path().join("inter.json");
    let output = run_build(&mta, &json_out, &["--format", "interactions"]);
    assert_success(&output, "--format interactions（文件路径）");
    let json = read_text(&json_out);
    assert!(json.contains("\"format\": \"matia.interactions/1\""));

    let dir = tmp.path().join("as-dir");
    std::fs::create_dir_all(&dir).expect("建目录");
    let output = run_build(&mta, &dir, &["--format=interactions"]);
    assert_success(&output, "--format=interactions（目录）");
    assert!(
        dir.join("book.interactions.json").is_file(),
        "单格式 + 已存在目录 → <目录>/<stem>.interactions.json"
    );
    assert!(!dir.join("book.json").exists(), "不得猜别的文件名");

    // 单格式 stdout 仍走既有单行格式（页/块/字形/字节）。
    let stdout = stdout_str(&output);
    assert!(
        stdout.contains("已导出 ") && stdout.contains(" 页 / ") && stdout.contains(" 字形 / "),
        "单格式 stdout 报告格式不得改变：\n{stdout}"
    );
}

/// 含新格式名的未知 `--format` 列表：排版前整条失败，不写任何产物。
#[test]
fn unknown_format_with_tristate_formats_rejected_before_output() {
    let tmp = TempDir::new("bad");
    let mta = write_mta(
        &tmp,
        "book.mta",
        &container_with_title(&canonical_plain(), DOC_TITLE),
    );
    let out_dir = tmp.path().join("out");
    std::fs::create_dir_all(&out_dir).expect("建目录");
    let output = run_build(&mta, &out_dir, &["--format", "player,docx"]);
    assert!(
        !output.status.success(),
        "含未知格式的 --format 列表必须整条失败：\n{}",
        stdout_str(&output)
    );
    let stderr = stderr_str(&output);
    assert!(stderr.contains("MT-4001"), "必须带 MT-4001：\n{stderr}");
    assert!(stderr.contains("docx"), "必须点名未知格式：\n{stderr}");
    assert_eq!(
        std::fs::read_dir(&out_dir).expect("读目录").count(),
        0,
        "排版前拒绝时不得留下半成品产物"
    );
}
