// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! v1 验收辅助工具：`.mta` → PDF / SVG / HTML **三格式**导出 + 结构化统计。
//!
//! 为什么单独写一个（而不是直接用 `matia build`）：v1 的 CLI `build` 子命令只导出 PDF
//! （A-10 主路径）。验收文档要证明"同一份含表/图/页眉页脚的文档三格式都排得出来"，
//! 而契约里 SVG/HTML 两个通道只能从 core 的 `Registry` 走。本工具**完全复用 CLI 的入口**
//! （`MtaArchive::open` → `Tree::from_canonical_bytes` → `decode_resources` →
//! `layout_with_options` → `Registry::export`），只是把三格式一次导出并打印统计。
//! 它不修改任何仓库代码、不新增生产 API；CLI 补上三格式接线后本工具即可删除。

use std::path::PathBuf;
use std::time::Instant;

use matia_core::container::MtaArchive;
use matia_core::doc::resources::decode_resources;
use matia_core::doc::Tree;
use matia_core::layout::{
    layout_with_options, FurnitureOpts, LayoutDiagnostic, LayoutOptions, PageItem, PageSetup,
};
use matia_core::render::registry::{Capabilities, ExportOpts, ExporterId, Registry};
use skrifa::FontRef;

fn fail(msg: &str) -> ! {
    eprintln!("export3: {msg}");
    std::process::exit(2);
}

/// 从 manifest.json 里取 `title`（与 `matia-cli` 的 `extract_json_str` 同口径的极简版：
/// 只认字符串值，够本验收用；取不到 = 没有书名）。
fn manifest_title(manifest: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(manifest).ok()?;
    let key = "\"title\"";
    let start = text.find(key)? + key.len();
    let rest = text.get(start..)?;
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                other => out.push(other),
            },
            other => out.push(other),
        }
    }
    None
}

fn diagnostic_label(d: &LayoutDiagnostic) -> String {
    // 与 CLI 同口径：错误码 + 人话（种类按诊断本身的 Debug 名，足够验收定位）
    format!("{} {:?}", d.code(), d)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut input: Option<PathBuf> = None;
    let mut outdir = PathBuf::from(".");
    let mut font_path = PathBuf::from("assets/fonts/SourceHanSerifSC-Regular.otf");
    let mut headers = false;
    let mut json = false;
    let mut stem: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--outdir" => {
                outdir = PathBuf::from(args.get(i + 1).cloned().unwrap_or_default());
                i += 2;
            }
            "--font" => {
                font_path = PathBuf::from(args.get(i + 1).cloned().unwrap_or_default());
                i += 2;
            }
            "--stem" => {
                stem = args.get(i + 1).cloned();
                i += 2;
            }
            "--headers" => {
                headers = true;
                i += 1;
            }
            "--json" => {
                json = true;
                i += 1;
            }
            other => {
                if input.is_none() {
                    input = Some(PathBuf::from(other));
                }
                i += 1;
            }
        }
    }
    let Some(input) = input else {
        fail("用法：matia-export3 <book.mta> --outdir <dir> --font <otf> [--headers] [--json]");
    };
    let bytes = std::fs::read(&input).unwrap_or_else(|e| fail(&format!("读不到 {input:?}: {e}")));
    let archive = MtaArchive::open(&bytes).unwrap_or_else(|e| fail(&format!("容器打开失败：{e}")));
    let manifest = archive.manifest().unwrap_or_default();
    let canonical = archive.canonical().unwrap_or_default();
    let tree = Tree::from_canonical_bytes(canonical)
        .unwrap_or_else(|e| fail(&format!("canonical 解析失败：{e}")));
    let (resources, issues) = decode_resources(&bytes);
    if !issues.is_empty() {
        for issue in &issues {
            eprintln!("export3: 图像资源警告：{issue}");
        }
    }
    let font_bytes = std::fs::read(&font_path)
        .unwrap_or_else(|e| fail(&format!("读不到字体 {font_path:?}：{e}")));
    let font = FontRef::new(&font_bytes).unwrap_or_else(|e| fail(&format!("字体解析失败：{e}")));
    let doc_title = manifest_title(manifest);

    let setup = PageSetup::a4_default();
    let options = LayoutOptions {
        resources: Some(&resources),
        furniture: headers.then_some(FurnitureOpts {
            doc_title: doc_title.as_deref(),
            enabled: true,
        }),
    };
    let t0 = Instant::now();
    let (res, diagnostics) = layout_with_options(&tree, &font, &setup, &options)
        .unwrap_or_else(|e| fail(&format!("排版失败：{e}")));
    let layout_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let stem = stem.unwrap_or_else(|| {
        input
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "book".into())
    });
    let registry = Registry::with_builtin();
    let opts = ExportOpts::new(stem.clone());
    let need = Capabilities {
        tables: false,
        columns: false,
        math: false,
        floats: false,
        text_layer: false,
        animation: false,
    };
    std::fs::create_dir_all(&outdir)
        .unwrap_or_else(|e| fail(&format!("建目录 {outdir:?} 失败：{e}")));

    let mut sizes = Vec::new();
    let mut export_ms = Vec::new();
    for (id, ext) in [
        (ExporterId::Pdf, "pdf"),
        (ExporterId::Svg, "svg"),
        (ExporterId::Html, "html"),
    ] {
        let t = Instant::now();
        let bytes = registry
            .export(id, &res, &font, &opts, &need)
            .unwrap_or_else(|e| fail(&format!("导出 {} 失败：{e}", id.as_str())));
        export_ms.push((id.as_str().to_string(), t.elapsed().as_secs_f64() * 1000.0));
        let path = outdir.join(format!("{stem}.{ext}"));
        std::fs::write(&path, &bytes).unwrap_or_else(|e| fail(&format!("写出 {path:?} 失败：{e}")));
        sizes.push((ext.to_string(), bytes.len()));
    }

    let page_count = res.pages.len();
    let images: usize = res
        .pages
        .iter()
        .flat_map(|p| p.items.iter())
        .filter(|i| matches!(i, PageItem::Image(_)))
        .count();
    let furniture: usize = res
        .pages
        .iter()
        .flat_map(|p| p.items.iter())
        .filter(|i| matches!(i, PageItem::Furniture(_)))
        .count();
    let blocks: usize = res.pages.iter().map(|p| p.blocks.len()).sum();

    if json {
        let diag_json: Vec<String> = diagnostics
            .iter()
            .map(|d| format!("\"{}\"", diagnostic_label(d).replace('"', "'")))
            .collect();
        let sizes_json: Vec<String> = sizes
            .iter()
            .map(|(ext, n)| format!("\"{ext}\":{n}"))
            .collect();
        let export_json: Vec<String> = export_ms
            .iter()
            .map(|(id, ms)| format!("\"export_{id}_ms\":{ms:.3}"))
            .collect();
        println!(
            "{{\"pages\":{page_count},\"blocks\":{blocks},\"glyphs\":{},\"images\":{images},\
             \"furniture\":{furniture},\"layout_ms\":{layout_ms:.3},{},\
             \"bytes\":{{{}}},\"diagnostics\":[{}]}}",
            res.glyph_count,
            export_json.join(","),
            sizes_json.join(","),
            diag_json.join(",")
        );
    } else {
        println!(
            "export3: {} 页 / {} 块 / {} 字形 / 图 {} / 页眉页脚 {}",
            page_count, blocks, res.glyph_count, images, furniture
        );
        for (ext, n) in &sizes {
            println!("  {ext:<5} {n:>9} 字节");
        }
        println!("  排版 {layout_ms:.1} ms");
        for (id, ms) in &export_ms {
            println!("  export-{id} {ms:.1} ms");
        }
        for d in &diagnostics {
            println!("  诊断 {}", diagnostic_label(d));
        }
    }
    if !diagnostics.is_empty() {
        // 诊断非空 = 有内容没排进去（MT-2005）/ 悬空引用（MT-2001）/ 缺图（MT-4001）：
        // 验收文档必须零诊断，否则"三格式成功"不成立。
        std::process::exit(1);
    }
}
