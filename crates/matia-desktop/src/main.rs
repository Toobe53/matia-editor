// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! Matia 桌面壳（T-024 v0）：**打开文档 → 看到排版结果 → 导出 PDF**。
//!
//! 全部入口：
//!
//! ```text
//! cargo run -p matia-desktop                                   # 真窗口
//! cargo run -p matia-desktop -- --open bench/a10-minimal/book.mta
//! cargo run -p matia-desktop -- --smoke-test                   # 无头自检（exit 0/1）
//! cargo run -p matia-desktop -- --smoke-test --export /tmp/x.pdf
//! cargo run -p matia-desktop -- --smoke-test --window           # 再加一次真窗口截图
//! ```
//!
//! # 为什么 `--smoke-test` 默认**不开窗**
//!
//! 开窗要真实的图形上下文；CI/SSH/无头环境里起不来，于是自检会挂在一个与产品无关的
//! 地方。所以默认路径是「同一份 `ui()` 代码 + CPU 光栅化 → PNG」（`headless.rs`），
//! 需要真窗口时显式 `--window`。两条路径的产物都是 PNG，肉眼可复核。
#![deny(unsafe_code)]
// 二进制 crate 没有 lib.rs，`#![deny(missing_docs)]` 会逼着给 main 写文档——这里只文档化
// 公开面（本 crate 的公开面就是命令行）。

mod app;
mod edit_view;
mod editor;
mod engine;
mod headless;
mod mtafile;
mod palette;
mod plugins;
mod pngout;
mod smoke;
mod ui_theme;

use std::path::PathBuf;
use std::process::ExitCode;

use engine::ShellEngine;

/// 默认文档（2 页、真 PDF 已知可排的 A-10 样张）
const DEFAULT_DOC: &str = "bench/a10-minimal/book.mta";
/// 默认字体（仓根 assets/fonts/，bootstrap.sh 会拉）
const DEFAULT_FONT: &str = "assets/fonts/SourceHanSerifSC-Regular.otf";
/// 默认截图路径
const DEFAULT_SHOT: &str = "out/i1/smoke.png";

/// 打开文档并建引擎（壳里**唯一**的 IO 入口）。
///
/// 顺序 = `product-boundary.md` §2.4 的 ②③④⑥：
/// 容器 → 特性门（MT-1005）→ 解码（MT-1002/1003）→ 校验 + 排版（MT-2002/3001）。
pub(crate) fn open_document(doc_path: &str, font: Option<&str>) -> Result<ShellEngine, String> {
    let doc = mtafile::open(doc_path)?;
    let font_path = font.unwrap_or(DEFAULT_FONT);
    let font_bytes = std::fs::read(font_path).map_err(|e| {
        format!("MT-3001 读不到字体 {font_path}：{e}\n  用 --font <otf> 指定；默认 {DEFAULT_FONT}")
    })?;
    ShellEngine::new(doc, font_bytes, font_path.to_string())
}

fn main() -> ExitCode {
    let args = match Args::parse(std::env::args().skip(1).collect()) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            eprintln!("{}", usage());
            return ExitCode::from(2);
        }
    };
    if args.help {
        println!("{}", usage());
        return ExitCode::SUCCESS;
    }
    if args.smoke_test {
        let opts = smoke::SmokeOpts {
            doc: args.doc.clone(),
            font: args.font.clone(),
            screenshot: args.screenshot.clone(),
            export: args.export.clone(),
            width: args.width,
            height: args.height,
        };
        // `--smoke-test --window`：先真开一次窗（截图证明"能起窗口"），再走无头断言。
        if args.window {
            let mut shot = args.screenshot.clone();
            shot.set_file_name("smoke-window.png");
            match run_window(
                &args.doc,
                args.font.as_deref(),
                Some((shot.clone(), args.window_ms)),
            ) {
                Ok(()) => println!("window   : 已起窗口并截图 {shot:?}"),
                Err(e) => println!("window   : 起窗口失败（不影响无头自检）：{e}"),
            }
        }
        let fails = smoke::run(&opts);
        return if fails.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    // 默认就是产品形态：开窗
    let shot = if args.window_shot {
        Some((args.screenshot.clone(), args.window_ms))
    } else {
        None
    };
    match run_window(&args.doc, args.font.as_deref(), shot) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("起窗口失败：{e}");
            ExitCode::FAILURE
        }
    }
}

/// 起一个真窗口。`shot = Some((路径, 最长停留毫秒))` 时截图后自动关窗。
fn run_window(doc: &str, font: Option<&str>, shot: Option<(PathBuf, u64)>) -> Result<(), String> {
    let engine = open_document(doc, font)?;
    let font_bytes = engine.font_bytes().to_vec();
    let font_path = engine.font_path().to_string();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([720.0, 480.0])
            .with_title(app::APP_TITLE),
        ..Default::default()
    };
    eframe::run_native(
        app::APP_TITLE,
        options,
        Box::new(move |cc| {
            app::MatiaApp::install_context(&cc.egui_ctx, &font_bytes);
            let mut app = app::MatiaApp::new(engine, font_path);
            if let Some((path, hold_ms)) = shot {
                app.request_window_screenshot(path, hold_ms);
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| format!("{e}"))
}

fn usage() -> String {
    format!(
        "Matia 桌面壳\n\
         \n\
         用法：\n  \
         cargo run -p matia-desktop [-- 选项]\n\
         \n\
         选项：\n  \
         --open <文档>        打开的 .mta（默认 {DEFAULT_DOC}）\n  \
         --font <otf>         字体（默认 {DEFAULT_FONT}）\n  \
         --smoke-test         无头自检：断言 + 截图 + （可选）导出，exit 0/1\n  \
         --window             与 --smoke-test 同用时，额外真开一次窗并截图\n  \
         --window-ms <n>      窗口最长停留毫秒（默认 1500）\n  \
         --screenshot <png>   截图路径（默认 {DEFAULT_SHOT}）\n  \
         --export <pdf>       导出 PDF 并校验页数\n  \
         --width <px>         无头画布宽（默认 1280）\n  \
         --height <px>        无头画布高（默认 800）\n  \
         --shot               普通模式下也截图后自动关窗\n  \
         -h, --help           本帮助"
    )
}

/// 取 `argv[i + 1]` 作为上一个选项的值。
fn value_at(argv: &[String], i: usize, name: &str) -> Result<String, String> {
    argv.get(i + 1)
        .cloned()
        .ok_or_else(|| format!("{name} 缺少参数值"))
}

/// 命令行参数。
#[derive(Debug)]
struct Args {
    doc: String,
    font: Option<String>,
    smoke_test: bool,
    window: bool,
    window_shot: bool,
    window_ms: u64,
    screenshot: PathBuf,
    export: Option<PathBuf>,
    width: u32,
    height: u32,
    help: bool,
}

impl Args {
    fn parse(argv: Vec<String>) -> Result<Self, String> {
        let mut args = Self {
            doc: DEFAULT_DOC.to_string(),
            font: None,
            smoke_test: false,
            window: false,
            window_shot: false,
            window_ms: 1500,
            screenshot: PathBuf::from(DEFAULT_SHOT),
            export: None,
            width: 1280,
            height: 800,
            help: false,
        };
        let mut i = 0;
        while i < argv.len() {
            let a = argv.get(i).map(String::as_str).unwrap_or("");
            match a {
                "--open" => {
                    args.doc = value_at(&argv, i, "--open")?;
                    i += 2;
                }
                "--font" => {
                    args.font = Some(value_at(&argv, i, "--font")?);
                    i += 2;
                }
                "--screenshot" => {
                    args.screenshot = PathBuf::from(value_at(&argv, i, "--screenshot")?);
                    i += 2;
                }
                "--export" => {
                    args.export = Some(PathBuf::from(value_at(&argv, i, "--export")?));
                    i += 2;
                }
                "--window-ms" => {
                    let v = value_at(&argv, i, "--window-ms")?;
                    args.window_ms = v
                        .parse()
                        .map_err(|_| format!("--window-ms 不是数字：{v}"))?;
                    i += 2;
                }
                "--width" => {
                    let v = value_at(&argv, i, "--width")?;
                    args.width = v.parse().map_err(|_| format!("--width 不是数字：{v}"))?;
                    i += 2;
                }
                "--height" => {
                    let v = value_at(&argv, i, "--height")?;
                    args.height = v.parse().map_err(|_| format!("--height 不是数字：{v}"))?;
                    i += 2;
                }
                "--smoke-test" => {
                    args.smoke_test = true;
                    i += 1;
                }
                "--window" => {
                    args.window = true;
                    i += 1;
                }
                "--shot" => {
                    args.window_shot = true;
                    i += 1;
                }
                "-h" | "--help" => {
                    args.help = true;
                    i += 1;
                }
                other => {
                    if other.starts_with("--") {
                        return Err(format!("未知选项：{other}"));
                    }
                    // 位置参数 = 文档路径
                    args.doc = other.to_string();
                    i += 1;
                }
            }
        }
        if args.width == 0 || args.height == 0 {
            return Err("--width/--height 必须大于 0".to_string());
        }
        Ok(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_args_defaults_and_overrides() {
        let a = Args::parse(vec![]).expect("空参数必须合法");
        assert_eq!(a.doc, DEFAULT_DOC);
        assert_eq!(a.width, 1280);
        assert!(a.font.is_none());
        assert!(!a.smoke_test);

        let a = Args::parse(vec![
            "--smoke-test".into(),
            "--open".into(),
            "bench/x.mta".into(),
            "--export".into(),
            "/tmp/x.pdf".into(),
            "--width".into(),
            "640".into(),
        ])
        .expect("参数解析");
        assert!(a.smoke_test);
        assert_eq!(a.doc, "bench/x.mta");
        assert_eq!(a.export, Some(PathBuf::from("/tmp/x.pdf")));
        assert_eq!(a.width, 640);
        assert_eq!(a.height, 800, "未指定的维度保持默认");
    }

    #[test]
    fn test_args_positional_path_and_errors() {
        // 位置参数当文档路径
        let a = Args::parse(vec!["/tmp/doc.mta".into()]).expect("位置参数");
        assert_eq!(a.doc, "/tmp/doc.mta");
        // 未知选项必须报错，不能静默忽略（否则打错字会以为生效了）
        let err = Args::parse(vec!["--nope".into()]).expect_err("未知选项必须失败");
        assert!(err.contains("--nope"), "错误信息必须点名选项：{err}");
        // 缺值
        let err = Args::parse(vec!["--export".into()]).expect_err("缺值必须失败");
        assert!(err.contains("--export"), "{err}");
        // 非数字
        let err = Args::parse(vec!["--width".into(), "abc".into()]).expect_err("非数字必须失败");
        assert!(err.contains("abc"), "{err}");
        // 0 尺寸
        assert!(
            Args::parse(vec!["--height".into(), "0".into()]).is_err(),
            "0 高必须拒绝（光栅化会报 MT-5001）"
        );
    }

    #[test]
    fn test_usage_names_every_supported_flag() {
        let u = usage();
        for flag in [
            "--open",
            "--font",
            "--smoke-test",
            "--window",
            "--window-ms",
            "--screenshot",
            "--export",
            "--width",
            "--height",
            "--shot",
            "--help",
        ] {
            assert!(u.contains(flag), "帮助里漏了 {flag}");
        }
    }
}
