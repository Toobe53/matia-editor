// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 无头自检（`--smoke-test`）：**没人在旁边看窗口时，也能判定"这一步真的成了"**。
//!
//! 四条断言，每条对应任务里的一句验收：
//!
//! | 断言 | 对应验收 | 失败说明什么 |
//! |---|---|---|
//! | `pages > 0 && glyphs > 0` | Step 2「真排版」 | 引擎没排出东西（MT-2002/3001） |
//! | 画布 `ink_pixels(16) > 0` 且比例 > 0.1% | Step 2「画布纹理非全白」 | 光栅化没落墨 = 黑屏模式 |
//! | PNG 非白像素比例 > 0.5% + 五区域都画到 | Step 1/3「窗口真的画了东西」 | UI 没起来或全是白板 |
//! | 状态栏含页数与字形数 | Step 3「R5 数据来自 LayoutResult」 | 状态栏在瞎写 |
//! | 导出 PDF 存在 + `pdfinfo` 页数 == 打开时页数 | Step 4「导出闭环」 | 导出丢页或没写盘 |
//!
//! 断言失败不 panic，全部收进 `Vec<String>` 一起打印 —— 一次运行看到所有问题，
//! 而不是修一个红再跑一次。

use std::path::{Path, PathBuf};

use crate::app::MatiaApp;
use crate::headless::FramePainter;
use crate::pngout::Rgba;

/// 冒烟参数。
pub(crate) struct SmokeOpts {
    /// 文档路径
    pub(crate) doc: String,
    /// 字体路径（`None` = 默认衬线）
    pub(crate) font: Option<String>,
    /// 截图输出 PNG
    pub(crate) screenshot: PathBuf,
    /// 导出 PDF 到哪（`None` = 不测导出）
    pub(crate) export: Option<PathBuf>,
    /// 无头 UI 画布宽（px）
    pub(crate) width: u32,
    /// 无头 UI 画布高（px）
    pub(crate) height: u32,
}

/// 跑一遍自检。返回所有失败项（空 = 通过）。
pub(crate) fn run(opts: &SmokeOpts) -> Vec<String> {
    let mut fails: Vec<String> = Vec::new();
    println!("== Matia 桌面壳 无头自检 ==");

    // ---------- ① 打开 + 排版 ----------
    let engine = match crate::open_document(&opts.doc, opts.font.as_deref()) {
        Ok(e) => e,
        Err(e) => {
            println!("❌ 打开失败：{e}");
            return vec![format!("打开失败：{e}")];
        }
    };
    let pages = engine.res().pages.len();
    let glyphs = engine.res().glyph_count;
    println!("doc     : {} （{}）", opts.doc, engine.doc().title);
    println!("pages    : {pages}");
    println!("glyphs   : {glyphs}");
    println!("layout   : {} ms（{} 页）", engine.layout_ms(), pages);
    check(
        &mut fails,
        pages > 0,
        format!("排版页数为 0（{pages}）—— 打开成功但没排出内容"),
    );
    check(
        &mut fails,
        glyphs > 0,
        format!("字形数为 0（{glyphs}）—— 排出来的是白纸"),
    );

    // ---------- ② 画布光栅化（引擎侧） ----------
    let (tw, th) = (1024u32, 1448u32);
    match engine.rasterize(0, tw, th) {
        Ok(img) => {
            let ink = img.ink_pixels(16);
            let ratio = if img.gray.is_empty() {
                0.0
            } else {
                ink as f64 / img.gray.len() as f64
            };
            println!(
                "raster   : {tw}x{th} ink(>16)={ink} （{:.2}% 画布）",
                ratio * 100.0
            );
            check(
                &mut fails,
                ink > 0,
                "画布一个墨像素都没有 —— 光栅化没落墨（黑屏模式）".to_string(),
            );
            check(
                &mut fails,
                ratio > 0.001,
                format!("墨像素比例 {:.4}% 低于 0.1%，版面基本是空白", ratio * 100.0),
            );
        }
        Err(e) => {
            fails.push(format!("光栅化失败：{e}"));
            println!("❌ 光栅化失败：{e}");
        }
    }

    // ---------- ③ 无头 UI（同一份 ui() 代码） ----------
    let mut app = MatiaApp::new(engine, opts.font.clone().unwrap_or_default());
    let ctx = eframe::egui::Context::default();
    MatiaApp::install_context(&ctx, app.engine().font_bytes());
    let mut painter = FramePainter::new();
    let mut frame: Option<Rgba> = None;
    for _ in 0..3 {
        let input = raw_input(opts.width, opts.height);
        let mut out = ctx.run_ui(input, |ui| app.draw(ui));
        frame = Some(painter.paint(&ctx, &mut out, opts.width, opts.height));
    }
    let regions = app.regions_drawn();
    let status = app.status_text();
    println!(
        "ui       : {}x{} 帧 {} 张纹理 {} 张",
        opts.width,
        opts.height,
        painter.frames(),
        painter.texture_count()
    );
    println!("status   : {status}");
    println!(
        "regions  : R1={} R2={} R3={} R4={} R5={}",
        yn(regions[0]),
        yn(regions[1]),
        yn(regions[2]),
        yn(regions[3]),
        yn(regions[4])
    );
    check(
        &mut fails,
        regions.iter().all(|b| *b),
        format!("五个区域没都画到：{regions:?}"),
    );

    // UI 侧画布（R3 贴上去的那张纹理）也必须落墨：与引擎侧分别采集，互为对照
    let ui_ink = app.last_ink();
    println!("ui ink   : {ui_ink}（R3 画布纹理，ink>16）");
    check(
        &mut fails,
        ui_ink > 0,
        "R3 画布纹理一个墨像素都没有（贴上去的是白纸）".to_string(),
    );

    // 状态栏必须含页数与字形数（Step 3 的验收判据）
    let want_pages = format!("{pages}");
    let want_glyphs = format!("{glyphs}");
    check(
        &mut fails,
        status.contains(&want_pages),
        format!("状态栏文本里没有页数 {want_pages}：{status}"),
    );
    check(
        &mut fails,
        status.contains(&want_glyphs),
        format!("状态栏文本里没有字形数 {want_glyphs}：{status}"),
    );

    // ---------- ④ 截图落盘 ----------
    match frame {
        Some(img) => {
            let ratio = img.non_white_ratio();
            println!(
                "png      : {:?} 非白 {:.2}%（{} 像素）",
                opts.screenshot,
                ratio * 100.0,
                img.non_white_pixels()
            );
            match img.save_png(&opts.screenshot) {
                Ok(()) => {}
                Err(e) => {
                    fails.push(format!("写 PNG 失败：{e}"));
                    println!("❌ 写 PNG 失败：{e}");
                }
            }
            check(
                &mut fails,
                ratio > 0.005,
                format!(
                    "截图非白比例 {:.4}% 低于 0.5%，UI 基本是白板",
                    ratio * 100.0
                ),
            );
            check(
                &mut fails,
                painter.texture_count() >= 2,
                format!(
                    "纹理只有 {} 张（应至少 2 张：字形图集 + 画布）",
                    painter.texture_count()
                ),
            );
        }
        None => fails.push("没有画出任何一帧".to_string()),
    }

    // ---------- ⑤ 导出 ----------
    if let Some(path) = &opts.export {
        match app.export_to(path) {
            Ok(_) => {
                let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                check(&mut fails, path.exists(), format!("导出后 {path:?} 不存在"));
                check(&mut fails, size > 0, format!("{path:?} 是 0 字节"));
                let got = pdf_pages(path);
                match got {
                    Ok((n, how)) => {
                        println!("export   : {path:?} {size} B，{how} 页数 = {n}（期望 {pages}）");
                        check(
                            &mut fails,
                            n == pages,
                            format!("导出页数 {n} != 打开时页数 {pages}"),
                        );
                    }
                    Err(e) => {
                        fails.push(format!("读 PDF 页数失败：{e}"));
                        println!("❌ 读 PDF 页数失败：{e}");
                    }
                }
            }
            Err(e) => {
                fails.push(format!("导出失败：{e}"));
                println!("❌ 导出失败：{e}");
            }
        }
    }

    if fails.is_empty() {
        println!("SMOKE PASS");
    } else {
        println!("SMOKE FAIL（{} 项）", fails.len());
        for f in &fails {
            println!("  ❌ {f}");
        }
    }
    fails
}

/// 一帧无头输入（固定尺寸、无事件）。
fn raw_input(width: u32, height: u32) -> eframe::egui::RawInput {
    eframe::egui::RawInput {
        screen_rect: Some(eframe::egui::Rect::from_min_size(
            eframe::egui::Pos2::ZERO,
            eframe::egui::vec2(width as f32, height as f32),
        )),
        max_texture_side: Some(8192),
        ..Default::default()
    }
}

fn check(fails: &mut Vec<String>, ok: bool, msg: String) {
    if !ok {
        fails.push(msg);
    }
}

fn yn(b: bool) -> &'static str {
    if b {
        "ok"
    } else {
        "MISS"
    }
}

/// PDF 页数：优先 `pdfinfo`（任务指定的判据），没有就退回按 `/Type /Page` 数。
fn pdf_pages(path: &Path) -> Result<(usize, &'static str), String> {
    if let Ok(out) = std::process::Command::new("pdfinfo").arg(path).output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if let Some(rest) = line.strip_prefix("Pages:") {
                    if let Ok(n) = rest.trim().parse::<usize>() {
                        return Ok((n, "pdfinfo"));
                    }
                }
            }
        }
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{e}"))?;
    Ok((count_page_objects(&bytes), "/Type /Page"))
}

/// 数 `/Type /Page`（排除 `/Type /Pages`）。
fn count_page_objects(pdf: &[u8]) -> usize {
    const NEEDLE: &[u8] = b"/Type /Page";
    let mut count = 0usize;
    let mut i = 0usize;
    while let Some(pos) = find(&pdf[i..], NEEDLE) {
        let at = i + pos + NEEDLE.len();
        if pdf.get(at).copied() != Some(b's') {
            count += 1;
        }
        i = at;
    }
    count
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_count_page_objects_ignores_pages_tree() {
        // `/Type /Pages`（页树）不能算成页
        let pdf = b"%PDF-1.7\n1 0 obj\n<< /Type /Pages /Count 2 >>\nendobj\n\
2 0 obj\n<< /Type /Page /Parent 1 0 R >>\nendobj\n\
3 0 obj\n<< /Type /Page /Parent 1 0 R >>\nendobj\n";
        assert_eq!(count_page_objects(pdf), 2, "两页应为 2，页树不算");
        assert_eq!(count_page_objects(b"nothing here"), 0);
        assert_eq!(count_page_objects(b""), 0);
    }

    #[test]
    fn test_raw_input_has_the_requested_screen_rect() {
        // 无头输入必须显式给尺寸，否则 egui 用默认的超大区域
        let input = raw_input(800, 600);
        let rect = input.screen_rect.expect("screen_rect 必须给");
        assert_eq!(rect.width(), 800.0);
        assert_eq!(rect.height(), 600.0);
        assert!(input.events.is_empty());
    }
}
