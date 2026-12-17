// SPDX-License-Identifier: LicenseRef-Proprietary
// Copyright 2026 The Matia Authors. All rights reserved.
//! Matia 命令行（M1 的验收工具）。
//!
//! 子命令：`build` / `dump-doc` / `verify` / `bench-check` / `gates` / `plugin`

#![deny(unsafe_code)] // 开发规范 §8：默认禁止 unsafe（FFI 层除外）
mod zipread;

use matia_kernel::facade::LayoutEngine as _;
use std::process::ExitCode;

const BUILD_USAGE: &str = "matia build <book.mta> -o <out> [--format pdf|svg|html|player|interactions|逗号分隔] [--font <otf>] [--size 10.5] [--no-headers | --headers]";
const BUILD_HEADERS_HELP: &str =
    "默认开启页眉页脚。--no-headers 关闭，--headers 显式开启（兼容旧命令）。";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("build") => cmd_build(&args[1..]),
        Some("dump-doc") => cmd_dump_doc(&args[1..]),
        Some("save") => cmd_save(&args[1..]),
        Some("verify") => cmd_verify(&args[1..]),
        Some("bench-check") => cmd_bench_check(&args[1..]),
        Some("lines") => cmd_lines(&args[1..]),
        Some("typeset") => cmd_typeset(&args[1..]),
        Some("bench") => cmd_bench(&args[1..]),
        Some("gates") => cmd_gates(),
        Some("plugin") => cmd_plugin(&args[1..]),
        Some("--help") | Some("-h") | None => {
            print_help();
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("未知子命令：{other}");
            print_help();
            ExitCode::from(2)
        }
    }
}

fn print_help() {
    println!("Matia CLI (骨架版)\n");
    println!("用法：");
    println!("  {BUILD_USAGE}");
    println!(
        "     导出（默认 pdf；多格式时 -o 是目录，文件名 <输入stem>.<ext>；\
player=演示播放页 player.html，interactions=交互定义 interactions.json）"
    );
    println!("     {BUILD_HEADERS_HELP}");
    println!("  matia dump-doc <book.mta> -o <out.txt>    导出规范化文档（供三端比对/合规检查）");
    println!(
        "  matia save <book.mta> [-o <out.mta>]     写回 .mta（省略 -o = 原地保存，原子替换）"
    );
    println!("  matia verify <doc.canonical|doc.mta> --check all|rules [--strict]  合规检查");
    println!("  matia bench-check [measurements.env]      性能绝对阈值门（G8）");
    println!("  matia lines <text.txt> --width <pt> --em <pt>  查看断行结果（KP）");
    println!("  matia typeset <text.txt> --font <otf> [--outdir out]  一次排版 → PDF + HTML + SVG");
    println!("  matia bench --font <otf> [--size N] [--rounds N]  性能预算实测（G8）");
    println!("  matia gates                               打印 8 道质量门命令");
    println!("  matia plugin install|list|remove [--dir <root>]  插件安装/列表/移除（默认 ~/.local/share/matia/plugins）");
}

fn cmd_build(args: &[String]) -> ExitCode {
    if args == ["--help"] || args == ["-h"] {
        println!("用法：{BUILD_USAGE}\n  {BUILD_HEADERS_HELP}");
        return ExitCode::SUCCESS;
    }
    let mut input = None;
    let mut output = None;
    let mut font_path = None;
    let mut size_pt = 10.5f64;
    let mut headers = true;
    // R-56②：导出格式。默认（一个都不给）→ pdf，与原行为一致；逗号分隔与重复出现都支持。
    let mut raw_formats: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                output = args.get(i + 1).map(String::as_str);
                i += 2;
            }
            "--font" => {
                font_path = args.get(i + 1).cloned();
                i += 2;
            }
            "--size" => {
                size_pt = args
                    .get(i + 1)
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(size_pt);
                i += 2;
            }
            "--headers" | "--no-headers" => {
                headers = args[i] == "--headers";
                i += 1;
            }
            "--format" => {
                match args.get(i + 1) {
                    Some(value) => raw_formats.push(value.clone()),
                    None => {
                        eprintln!(
                            "MT-4001 --format 缺少格式值（支持 pdf/svg/html/player/interactions，可逗号分隔或重复 --format）"
                        );
                        return ExitCode::from(2);
                    }
                }
                i += 2;
            }
            other => {
                // 兼容 `--format=pdf,svg` 写法（与 `--format pdf,svg` 等价）。
                if let Some(value) = other.strip_prefix("--format=") {
                    raw_formats.push(value.to_string());
                } else {
                    input.get_or_insert(other);
                }
                i += 1;
            }
        }
    }
    let (Some(input), Some(output)) = (input, output) else {
        eprintln!("用法：{BUILD_USAGE}\n  {BUILD_HEADERS_HELP}");
        eprintln!(
            "  -o 单格式时是输出文件路径（指向已存在目录则写 <目录>/<输入stem>.<ext>）；多格式时必须是输出目录"
        );
        return ExitCode::from(2);
    };
    // 未知格式必须在读容器/排版**之前**拒绝（不留半成品输出），错误点名格式本身。
    let formats = match parse_export_formats(&raw_formats) {
        Ok(v) => v,
        Err(message) => {
            eprintln!("MT-4001 {message}");
            return ExitCode::from(2);
        }
    };
    let multi_format = formats.len() > 1;
    let output_path = std::path::Path::new(output);
    // 多格式的 -o 是**目录**；已存在同名文件时明确拒绝，别把它当目录用（否则写盘报错难懂）。
    if multi_format && output_path.exists() && !output_path.is_dir() {
        eprintln!("MT-4001 多格式导出时 -o 必须是目录：{output} 已存在且不是目录");
        return ExitCode::from(2);
    }
    let bytes = match std::fs::read(input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("MT-1002 无法读取 {input}：{e}");
            return ExitCode::FAILURE;
        }
    };
    if bytes.len() < 4 || &bytes[0..4] != b"PK\x03\x04" {
        eprintln!("MT-1001 不是有效的 .mta（zip）容器");
        return ExitCode::FAILURE;
    }
    let manifest = zipread::read_entry(&bytes, "manifest.json").unwrap_or_default();
    // V-2：manifest 的**真实**书名给页眉页脚用（偶数页页眉）；缺 title 时保持 `None`
    // ——规格要求"无标题 → 偶数页不印页眉"，不能拿占位名冒充标题。
    let doc_title = extract_json_str(&manifest, "\"title\"");
    let title = doc_title
        .clone()
        .unwrap_or_else(|| "Matia 文档（未命名）".into());

    // TD-12 / mta-spec §2：`features_required` 里任一特性本引擎做不到时**必须拒绝打开**，
    // 不得静默降级。这条此前全仓没人读，于是表格/图/公式/目录/分栏被无声丢弃。
    // 注意与 `render::Capabilities` 分层：那边说「输出格式能承载什么」，这里说
    // 「这份文档要求的东西这一版引擎做不做得到」。
    let required = extract_json_str_array(&manifest, "\"features_required\"");
    if let Err(e) = matia_kernel::doc::check_features(&required) {
        eprintln!("{e}");
        let supported = matia_kernel::doc::SUPPORTED_FEATURES;
        if supported.is_empty() {
            eprintln!("本版本支持的特性：（暂无）——只有段落/标题能真正排出来");
        } else {
            eprintln!("本版本支持的特性：{}", supported.join("、"));
        }
        eprintln!("这是规范要求的行为：拒绝打开，而不是丢掉排不出来的内容。");
        return ExitCode::FAILURE;
    }
    // ---------- 真实排版主路径（A-10）：语义树 → layout → 导出器注册表 ----------
    let canonical = match zipread::read_entry(&bytes, "content.canonical") {
        Ok(c) => c,
        Err(e) => {
            eprintln!("MT-1001 无法读取 content.canonical：{e}");
            return ExitCode::FAILURE;
        }
    };
    // R-38：canonical 是外部输入，必须走**严格字节入口**——非法 UTF-8 → MT-1002，
    // 不做 `from_utf8_lossy` 的有损替换（坏字节静默变 U+FFFD = 接受一份被改写过的文档）。
    let tree = match matia_kernel::doc::Tree::from_canonical_bytes(&canonical) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            eprintln!("  content.canonical 必须是合法的 UTF-8 canonical 文本（非法字节一律拒绝）");
            return ExitCode::FAILURE;
        }
    };

    // V-1 图的生产接线：容器里的 `resources/**` → 解码后的资源表 → 排版入口。
    // 坏图/超限只跳过并打诊断，不阻断整份文档（`--strict` 级的用户显式要求才该阻断；
    // v1 的 `build` 没有这个开关，默认非阻断）。无 `resources/` 条目 → 空表 + 空诊断，
    // 后面的统一入口（`LayoutOptions.resources`）与旧 `layout()` 结果逐字段相同。
    let (resources, resource_issues) = matia_kernel::doc::resources::decode_resources(&bytes);
    let (vectors, vector_issues) = matia_kernel::doc::resources::decode_vectors(&bytes);
    for issue in &resource_issues {
        eprintln!("警告：图像资源已跳过 {issue}");
    }
    for issue in &vector_issues {
        eprintln!("警告：矢量资源已跳过 {issue}");
    }

    let font_path = font_path.unwrap_or_else(|| "assets/fonts/SourceHanSerifSC-Regular.otf".into());
    let font_bytes = match std::fs::read(&font_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("MT-3001 读不到字体 {font_path}：{e}");
            eprintln!("  用 --font <otf> 指定；默认路径相对当前目录（仓根 assets/fonts/）");
            return ExitCode::FAILURE;
        }
    };
    let font = match skrifa::FontRef::new(&font_bytes) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("MT-3001 字体解析失败：{e}");
            return ExitCode::FAILURE;
        }
    };

    let mut setup = matia_kernel::layout::PageSetup::a4_default();
    setup.body_size = matia_kernel::geom::Length::from_milli((size_pt * 1000.0) as i32);
    // ---------- 排版入口（R-39 统一入口）----------
    // 默认同时传入图资源表和页眉页脚（D5）。`--no-headers` 时只传资源表。
    // 页眉页脚进 PDF/SVG/HTML 的同一份 `Page.items`；导出哪些格式由 `--format` 决定（R-56②）。
    let layout_options = matia_kernel::layout::LayoutOptions {
        resources: Some(&resources),
        furniture: headers.then_some(matia_kernel::layout::FurnitureOpts {
            doc_title: doc_title.as_deref(),
            enabled: true,
        }),
    };
    let (res, layout_diagnostics) = match matia_kernel::layout::layout_with_vectors(
        &tree,
        &font,
        &setup,
        &layout_options,
        &vectors,
    ) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("MT-2002 排版失败：{e}");
            return ExitCode::FAILURE;
        }
    };
    for diagnostic in &layout_diagnostics {
        eprintln!(
            "警告：{} {}",
            diagnostic.code(),
            layout_diagnostic_text(diagnostic)
        );
    }
    if res.pages.is_empty() {
        eprintln!("MT-2002 排版结果为空：文档没有任何可排入页面的内容");
        return ExitCode::FAILURE;
    }

    // ---------- R-56② 输出路径规则（与 --help / 用法文案一致）----------
    //   · 单格式 + `-o` 是文件路径（默认）→ 原样写到该文件（不猜扩展名；既有行为不变）；
    //   · 单格式 + `-o` 是**已存在的目录** → `<目录>/<输入 stem>.<ext>`；
    //   · 多格式 → `-o` **必须是目录**（不存在则创建），每个格式写 `<目录>/<输入 stem>.<ext>`。
    // 输入 stem 取自输入 `.mta` 的文件名（`book.mta` → `book`），不是输出路径。
    let input_stem = std::path::Path::new(input)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "doc".into());
    let output_as_dir = multi_format || output_path.is_dir();
    let stem = if output_as_dir {
        input_stem.clone()
    } else {
        output_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "doc".into())
    };
    let jobs: Vec<(CliExportFormat, std::path::PathBuf)> = formats
        .iter()
        .map(|id| {
            let path = if output_as_dir {
                output_path.join(format!("{stem}.{}", id.file_ext()))
            } else {
                std::path::PathBuf::from(output)
            };
            (*id, path)
        })
        .collect();

    // 每个格式都走**唯一入口** `Registry::export`（与桌面/验收同一条路径，R-56② 要求）。
    let registry = matia_kernel::render::registry::Registry::with_builtin();
    let need = matia_kernel::render::registry::Capabilities {
        tables: false,
        columns: false,
        math: false,
        floats: false,
        text_layer: false,
        animation: false,
    };
    // 成功/失败分两张清单收集：多格式时**部分失败不静默、也不放弃其余格式**——
    // 先导完所有能导的，再统一报清单并非零退出。
    let mut exported: Vec<(CliExportFormat, std::path::PathBuf, usize)> = Vec::new();
    let mut failed: Vec<(CliExportFormat, std::path::PathBuf, String)> = Vec::new();
    let page_count = res.pages.len();
    let blocks: usize = res.pages.iter().map(|p| p.blocks.len()).sum();
    for (id, path) in &jobs {
        let opts = matia_kernel::render::registry::ExportOpts::new(stem.clone());
        let result = match id {
            CliExportFormat::Kernel(kernel_id) => registry
                .export(*kernel_id, &res, &font, &opts, &need)
                .map_err(|e| e.to_string()),
            // 演示播放页：复用内核 HTML 投影（同一次排版），再包一层单页播放器外壳。
            CliExportFormat::Player => registry
                .export(
                    matia_kernel::render::registry::ExporterId::Html,
                    &res,
                    &font,
                    &opts,
                    &need,
                )
                .map(|html| player_html(&String::from_utf8_lossy(&html), page_count).into_bytes())
                .map_err(|e| e.to_string()),
            // 交互定义：有时间轴时复用 anim 域已校验的声明；无时间轴旧文档保持空数组。
            CliExportFormat::Interactions => animation_interactions(&bytes)
                .map(|items| interactions_json(&title, page_count, blocks, &items).into_bytes()),
        };
        match result {
            Ok(data) => {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                match std::fs::write(path, &data) {
                    Ok(()) => exported.push((*id, path.clone(), data.len())),
                    Err(e) => failed.push((*id, path.clone(), format!("MT-4001 写出失败：{e}"))),
                }
            }
            Err(message) => failed.push((*id, path.clone(), message)),
        }
    }

    // 单格式：stdout 与改前**逐字节相同**（既有 e2e 用这一行取 页/块/字形；不破坏既有断言）。
    if !multi_format {
        if let Some((_, _, message)) = failed.first() {
            eprintln!("MT-4001 导出 {} 失败：{message}", formats[0].label());
            return ExitCode::FAILURE;
        }
        if let Some((_, path, size)) = exported.first() {
            println!(
                "已导出 {}（{} 页 / {} 块 / {} 字形 / {} 字节）",
                path.display(),
                res.pages.len(),
                blocks,
                res.glyph_count,
                size
            );
            println!("  title: {title}");
            return ExitCode::SUCCESS;
        }
        eprintln!("MT-4001 没有导出任何格式（内部状态异常）");
        return ExitCode::FAILURE;
    }

    // 多格式：一次排版 → N 份导出；报告是**清单**（每格式字节数 + 失败项点名）。
    println!(
        "已导出 {}/{} 个格式（{} 页 / {} 块 / {} 字形）：",
        exported.len(),
        jobs.len(),
        res.pages.len(),
        blocks,
        res.glyph_count
    );
    for (id, path, size) in &exported {
        println!("  {:<4} {:>10} 字节  {}", id.as_str(), size, path.display());
    }
    for (id, path, _) in &failed {
        println!(
            "  {:<4} {:>10}      {}",
            id.as_str(),
            "失败",
            path.display()
        );
    }
    println!("  title: {title}");
    if !failed.is_empty() {
        for (id, _, message) in &failed {
            eprintln!("MT-4001 导出 {} 失败：{message}", id.label());
        }
        let names: Vec<&str> = failed.iter().map(|(id, _, _)| id.label()).collect();
        eprintln!(
            "MT-4001 多格式导出失败 {}/{}：{} 个成功，{}（见上方明细）",
            failed.len(),
            jobs.len(),
            exported.len(),
            names.join("、")
        );
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// CLI 级导出格式：内核三投影（pdf/svg/html）+ 三态导出（H-11）的两个衍生产物。
///
/// `Player` 复用内核 HTML 投影（同一次排版），再包一层单页播放器外壳；
/// `Interactions` 输出声明式交互定义与排版统计。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CliExportFormat {
    /// 内核 `Registry` 支持的格式（pdf/svg/html）
    Kernel(matia_kernel::render::registry::ExporterId),
    /// 演示播放页（`<stem>.player.html`）
    Player,
    /// 交互定义（`<stem>.interactions.json`）
    Interactions,
}

impl CliExportFormat {
    /// 从 `--format` 短名解析（内核短名 + `player` / `interactions`）。
    fn parse(item: &str) -> Option<Self> {
        use matia_kernel::render::registry::ExporterId;
        match item {
            "pdf" => Some(Self::Kernel(ExporterId::Pdf)),
            "svg" => Some(Self::Kernel(ExporterId::Svg)),
            "html" => Some(Self::Kernel(ExporterId::Html)),
            "player" => Some(Self::Player),
            "interactions" => Some(Self::Interactions),
            _ => None,
        }
    }

    /// 命令行/清单里的短名。
    fn as_str(self) -> &'static str {
        match self {
            Self::Kernel(id) => id.as_str(),
            Self::Player => "player",
            Self::Interactions => "interactions",
        }
    }

    /// 多格式导出时的扩展名（写 `<输入stem>.<ext>`）。
    fn file_ext(self) -> &'static str {
        match self {
            Self::Kernel(id) => id.as_str(),
            Self::Player => "player.html",
            Self::Interactions => "interactions.json",
        }
    }

    /// 人话名（错误/清单里用）。
    fn label(self) -> &'static str {
        match self {
            Self::Kernel(id) => exporter_label(id),
            Self::Player => "演示",
            Self::Interactions => "交互",
        }
    }
}

/// 解析 `--format` 的原始值：逗号分隔与重复出现都支持，按**首次出现顺序**去重。
///
/// 返回 `Err(人话)` 表示格式缺失/未知——调用方负责加 `MT-4001` 前缀并非零退出。
/// 一个 `--format` 都不给 → 默认 `[pdf]`（与 R-56② 之前的行为一致）。
fn parse_export_formats(raw: &[String]) -> Result<Vec<CliExportFormat>, String> {
    let mut out: Vec<CliExportFormat> = Vec::new();
    for spec in raw {
        for item in spec.split(',') {
            let item = item.trim();
            if item.is_empty() {
                return Err(format!("--format 含空格式（原始值：{spec:?}）"));
            }
            match CliExportFormat::parse(item) {
                Some(id) => {
                    if !out.contains(&id) {
                        out.push(id);
                    }
                }
                None => {
                    return Err(format!(
                        "未知导出格式：{item:?}（--format 支持 pdf/svg/html/player/interactions，可逗号分隔或重复 --format）"
                    ));
                }
            }
        }
    }
    if out.is_empty() {
        out.push(CliExportFormat::Kernel(
            matia_kernel::render::registry::ExporterId::Pdf,
        ));
    }
    Ok(out)
}

/// 内核导出格式的人话名（错误/清单里用；小写短名用于文件名，见 `ExporterId::as_str`）。
fn exporter_label(id: matia_kernel::render::registry::ExporterId) -> &'static str {
    use matia_kernel::render::registry::ExporterId;
    match id {
        ExporterId::Pdf => "PDF",
        ExporterId::Svg => "SVG",
        ExporterId::Html => "HTML",
        _ => "未知格式",
    }
}

/// 演示播放器的样式（注入 kernel HTML 的 `</head>` 之前）。
///
/// 只做**单页切换**（`.slide` 默认隐藏、当前页 `.is-active` 显示），不动 kernel 的行内
/// 字形/图像/矢量与 `.block` 的入场动画；播放器自身完全内联，无外部请求。
const PLAYER_CSS: &str = "<style id=\"matia-player-style\">\
.deck{display:block;padding:0;gap:0}\
.slide{display:none;margin:24px auto}\
.slide.is-active{display:block}\
.matia-player{position:fixed;left:50%;bottom:16px;transform:translateX(-50%);display:flex;align-items:center;gap:14px;padding:8px 14px;border-radius:999px;background:rgba(20,20,20,.82);color:#fff;font:14px/1 system-ui,-apple-system,\"PingFang SC\",sans-serif;box-shadow:0 4px 16px rgba(0,0,0,.35);z-index:10}\
.matia-player button{appearance:none;border:0;border-radius:999px;width:34px;height:34px;cursor:pointer;font-size:17px;line-height:1;background:#fff;color:#222}\
.matia-player button:disabled{opacity:.35;cursor:default}\
.matia-player .matia-progress{min-width:56px;text-align:center;font-variant-numeric:tabular-nums}\
@media print{.slide{display:block!important;margin:0}.matia-player{display:none}}\
</style>";

/// 演示播放器的脚本（注入 kernel HTML 的 `</body>` 之前）。
///
/// 键盘 ← → ↑ ↓ PageUp/PageDown Space Home End、点击左右半屏、按钮、`#page=N`；
/// 只操作可见页（改 class 与进度文案），不重新排版、不执行任何文档内脚本。
const PLAYER_JS: &str = "(function(){\
var slides=Array.prototype.slice.call(document.querySelectorAll('.slide'));\
if(!slides.length){return;}\
var index=0;\
var progress=document.querySelector('[data-progress]');\
var prevBtn=document.querySelector('[data-action=\"prev\"]');\
var nextBtn=document.querySelector('[data-action=\"next\"]');\
function render(){\
slides.forEach(function(slide,k){slide.classList.toggle('is-active',k===index);});\
if(progress){progress.textContent=(index+1)+' / '+slides.length;}\
if(prevBtn){prevBtn.disabled=index===0;}\
if(nextBtn){nextBtn.disabled=index===slides.length-1;}\
}\
function show(n){\
index=Math.max(0,Math.min(slides.length-1,n));\
render();\
try{history.replaceState(null,'','#page='+(index+1));}catch(e){}\
}\
function next(){show(index+1);}\
function prev(){show(index-1);}\
document.addEventListener('keydown',function(e){\
if(e.key==='ArrowRight'||e.key==='ArrowDown'||e.key==='PageDown'||e.key===' '){e.preventDefault();next();}\
else if(e.key==='ArrowLeft'||e.key==='ArrowUp'||e.key==='PageUp'){e.preventDefault();prev();}\
else if(e.key==='Home'){e.preventDefault();show(0);}\
else if(e.key==='End'){e.preventDefault();show(slides.length-1);}\
});\
document.addEventListener('click',function(e){\
var t=e.target;\
if(!t||!t.closest){return;}\
var b=t.closest('[data-action]');\
if(b){var a=b.getAttribute('data-action');if(a==='next'){next();}else if(a==='prev'){prev();}return;}\
if(t.closest('.matia-player')){return;}\
if(e.clientX>window.innerWidth/2){next();}else{prev();}\
});\
var m=/[#&]page=(\\d+)/.exec(window.location.hash);\
show(m?parseInt(m[1],10)-1:0);\
window.addEventListener('hashchange',function(){var h=/[#&]page=(\\d+)/.exec(window.location.hash);if(h){show(parseInt(h[1],10)-1);}});\
window.MatiaPlayer={show:show,next:next,prev:prev,count:slides.length};\
})();";

/// 把内核导出的单文件 HTML 投影包成**单页演示播放器**（H-11 的演示产物）。
///
/// 不重排、不复制渲染逻辑：直接复用 kernel `Registry` 的 HTML 输出（字形/图像/矢量
/// 都在同一份内联里），只注入单页切换的 CSS/JS 与导航按钮；内容完全内联、无外部请求。
fn player_html(html: &str, page_count: usize) -> String {
    let with_css = match html.find("</head>") {
        Some(pos) => format!("{}{}{}", &html[..pos], PLAYER_CSS, &html[pos..]),
        None => format!("{PLAYER_CSS}{html}"),
    };
    let nav = format!(
        "<div class=\"matia-player\" role=\"navigation\" aria-label=\"演示播放器\">\
<button type=\"button\" data-action=\"prev\" aria-label=\"上一页\">‹</button>\
<span class=\"matia-progress\" data-progress>1 / {page_count}</span>\
<button type=\"button\" data-action=\"next\" aria-label=\"下一页\">›</button>\
</div>\n<script id=\"matia-player-script\">{PLAYER_JS}</script>\n"
    );
    match with_css.rfind("</body>") {
        Some(pos) => format!("{}{}{}", &with_css[..pos], nav, &with_css[pos..]),
        None => format!("{with_css}{nav}"),
    }
}

/// JSON 字符串转义（标题可含 `"`/`\`/控制字符；不引入 serde 依赖）。
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn animation_interactions(document: &[u8]) -> Result<String, String> {
    const SOURCE: &str = "anim/source.json";
    let Some(source) = matia_kernel::container::read_optional_entry(document, SOURCE)
        .map_err(|e| format!("无法读取 {SOURCE}：{e}"))?
    else {
        return Ok("[]".into());
    };
    matia_kernel::anim::Timeline::from_json(&source)
        .and_then(|timeline| timeline.interactions_json())
        .map_err(|e| format!("{SOURCE}：{e}"))
}

/// 交互定义（H-11 的交互产物）。`items` 来自同一 `.mta` 的已校验动画时间轴。
fn interactions_json(title: &str, page_count: usize, block_count: usize, items: &str) -> String {
    format!(
        "{{\n  \"format\": \"matia.interactions/1\",\n  \"title\": \"{}\",\n  \"page_count\": {},\n  \"block_count\": {},\n  \"interactions\": {}\n}}\n",
        json_escape(title),
        page_count,
        block_count,
        items
    )
}

/// 排版诊断 → 一句人话（stderr 提示用；不改变退出码，诊断不是失败）。
///
/// 编号/图排版都是**派生量**：缺图、图超高、悬空引用时内容照排，只在这里点名，
/// 不让用户拿到一份"图悄悄没了"的 PDF 却毫无提示。
fn layout_diagnostic_text(diagnostic: &matia_kernel::layout::LayoutDiagnostic) -> String {
    use matia_kernel::layout::LayoutDiagnostic as D;
    match diagnostic {
        D::DanglingCrossRef { node, target } => {
            format!("节点 {node} 的交叉引用目标 {target} 不存在（原文保留）")
        }
        D::DuplicateCrossRefTarget { node, target } => {
            format!("节点 {node} 的交叉引用目标 {target} 重复（取文档顺序第一个）")
        }
        D::FigureMissingResource { node, resource } => {
            format!("节点 {node} 的图资源 {resource} 缺失（图未排入，题注照排）")
        }
        D::FigureTooLarge {
            node,
            image_height,
            limit,
        } => format!(
            "节点 {node} 的图高 {:.2}pt 超过浮动体上限 {:.2}pt（图拒放，题注照排）",
            image_height.to_pt_f64(),
            limit.to_pt_f64()
        ),
        // V-6/R-48（跨 owner 最小 arm，2026-12-13 tbugcap 加；与 tsave 协调过位置）：
        // 布局不支持节点类型时**必须点名**（类型 + 数量），不许静默少排。
        D::UnsupportedNode { kind, count } => {
            format!("{count} 个 {kind} 节点不支持排版（内容未排入，原文保留）")
        }
    }
}

fn cmd_dump_doc(args: &[String]) -> ExitCode {
    let (input, output) = match parse_io(args) {
        Some(v) => v,
        None => {
            eprintln!("用法：matia dump-doc <book.mta> -o <out.txt>");
            return ExitCode::from(2);
        }
    };
    let bytes = match std::fs::read(&input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("MT-1002 无法读取 {input}：{e}");
            return ExitCode::FAILURE;
        }
    };
    let content = match zipread::read_entry(&bytes, "content.canonical") {
        Ok(c) => c,
        Err(e) => {
            eprintln!("MT-1001 无法读取 content.canonical：{e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = std::fs::write(&output, &content) {
        eprintln!("写出失败：{e}");
        return ExitCode::FAILURE;
    }
    println!("已导出规范化文档 {output}（{} 字节）", content.len());
    ExitCode::SUCCESS
}

/// `matia save <in.mta> [-o <out.mta>]`：读入 → 语义树 + manifest + 附属条目透传 → 原子写回。
///
/// 省略 `-o` = **原地保存**（同目录临时文件 → rename，原文件要么完整、要么被整体替换）。
/// 保存闭环的实现在 core（`matia_kernel::mtafile::save_book`），CLI 只做参数/报告：
/// 容器解码、manifest 与 `resources/**` 的逐字节透传、原子写盘都是同一份代码。
fn cmd_save(args: &[String]) -> ExitCode {
    let mut input = None;
    let mut output = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                output = args.get(i + 1).cloned();
                if output.is_none() {
                    eprintln!("用法：matia save <book.mta> [-o <out.mta>]");
                    return ExitCode::from(2);
                }
                i += 2;
            }
            other => {
                if input.is_none() {
                    input = Some(other.to_string());
                }
                i += 1;
            }
        }
    }
    let Some(input) = input else {
        eprintln!("用法：matia save <book.mta> [-o <out.mta>]");
        return ExitCode::from(2);
    };
    // 省略 -o = 原地保存（同一路径：core 用同目录临时文件 + rename 原子替换）。
    let output = output.unwrap_or_else(|| input.clone());

    let bytes = match std::fs::read(&input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("MT-1002 无法读取 {input}：{e}");
            return ExitCode::FAILURE;
        }
    };
    let archive = match matia_kernel::container::MtaArchive::open(&bytes) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let Some(manifest) = archive.manifest() else {
        eprintln!("MT-1004 容器缺少 manifest.json，无法保存（拒绝生成假 manifest）");
        return ExitCode::FAILURE;
    };
    let Some(canonical) = archive.canonical() else {
        eprintln!("MT-1004 容器缺少 content.canonical，无法保存");
        return ExitCode::FAILURE;
    };
    let tree = match matia_kernel::doc::Tree::from_canonical_bytes(canonical) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    // 附属条目（content.json / resources/** / meta/** / 未知条目）逐字节透传：
    // 保存不得把"打开时不存在于内存"的条目悄悄丢掉。
    let extras = match matia_kernel::mtafile::passthrough_entries(&bytes) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    match matia_kernel::mtafile::save_book(
        std::path::Path::new(&output),
        &tree,
        Some(manifest),
        &extras,
    ) {
        Ok(report) => {
            for diagnostic in &report.diagnostics {
                eprintln!("警告：{diagnostic}");
            }
            println!(
                "已保存 {output}（{} 条 / {} 字节）",
                report.entries, report.bytes
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_verify(args: &[String]) -> ExitCode {
    let mut file = None;
    let mut check = "all".to_string();
    let mut strict = false;
    let mut heading_size: Option<f64> = None;
    let mut tpl_heading_size: Option<f64> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--check" => {
                if i + 1 < args.len() {
                    check = args[i + 1].clone();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--strict" => {
                strict = true;
                i += 1;
            }
            "--heading-size" => {
                heading_size = args.get(i + 1).and_then(|v| v.parse().ok());
                i += 2;
            }
            "--template-heading-size" => {
                tpl_heading_size = args.get(i + 1).and_then(|v| v.parse().ok());
                i += 2;
            }
            other => {
                file.get_or_insert_with(|| other.to_string());
                i += 1;
            }
        }
    }
    let Some(file) = file else {
        eprintln!("用法：matia verify <doc.canonical> --check all");
        return ExitCode::from(2);
    };
    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("MT-1001 读不到 {file}：{e}");
            return ExitCode::FAILURE;
        }
    };
    let is_container = bytes.len() >= 4 && &bytes[0..4] == b"PK\x03\x04";

    // `--strict`：mta-spec §2 的字面要求「不支持的特性必须拒绝打开」。
    // 判定需要 `manifest.json`，而 canonical 里没有这个文件，所以 --strict 只接 .mta。
    if strict {
        if !is_container {
            eprintln!(
                "MT-1005 无法判定：--strict 需要 .mta 容器（manifest.json 不在 canonical 里）"
            );
            return ExitCode::from(2);
        }
        let manifest = zipread::read_entry(&bytes, "manifest.json").unwrap_or_default();
        let required = extract_json_str_array(&manifest, "\"features_required\"");
        if let Err(e) = matia_kernel::doc::check_features(&required) {
            eprintln!("{e}");
            eprintln!("（--strict：读取器打开文档时必须执行本检查，mta-spec §2）");
            return ExitCode::FAILURE;
        }
    }

    // R-38：canonical 的字节入口必须**严格** UTF-8——坏字节报 MT-1002，不做有损替换。
    let canonical = if is_container {
        match zipread::read_entry(&bytes, "content.canonical") {
            Ok(c) => c,
            Err(e) => {
                eprintln!("MT-1001 无法读取 content.canonical：{e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        bytes.clone()
    };
    if let Err(e) = matia_kernel::doc::Tree::from_canonical_bytes(&canonical) {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }
    // 先过真实解析器（严格入口已验证 UTF-8）：曾经这里手写 lines().split('\t')，
    // 坏文档也能"校验通过"。canonical / .mta 两条入口在这里统一成文本。
    let Ok(text) = String::from_utf8(canonical) else {
        eprintln!("MT-1002 canonical 不是合法的 UTF-8 字节流");
        return ExitCode::FAILURE;
    };

    if check == "rules" {
        return cmd_verify_rules(&text, heading_size, tpl_heading_size);
    }

    let mut failures = 0usize;
    let mut total = 0usize;

    // 检查 1：文档必须含根节点
    total += 1;
    let has_root = text.lines().any(|l| l.contains("\tDocument\t-\t"));
    report(has_root, "doc.root", "文档缺少 Document 根节点");
    if !has_root {
        failures += 1;
    }

    // 检查 2：节点 ID 不得重复
    total += 1;
    let mut ids: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with("format_version"))
        .filter_map(|l| l.split('\t').next())
        .collect();
    let n = ids.len();
    ids.sort_unstable();
    ids.dedup();
    let unique_ok = ids.len() == n;
    report(unique_ok, "doc.unique_id", "节点 ID 重复");
    if !unique_ok {
        failures += 1;
    }

    // 检查 3：格式版本在可读范围
    total += 1;
    let ver_ok = text
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("format_version\t"))
        .and_then(|v| v.parse::<u16>().ok())
        .map(matia_kernel::doc::is_readable)
        .unwrap_or(false);
    report(ver_ok, "doc.format_version", "格式版本不可读");
    if !ver_ok {
        failures += 1;
    }

    // 检查 4：文档必须至少有一个标题节点（否则"标题样式"规则无从谈起）
    total += 1;
    let heading_count = text.lines().filter(|l| l.contains("\tHeading\t")).count();
    let heading_ok = heading_count > 0;
    report(
        heading_ok,
        "heading.present",
        "文档没有任何 Heading 节点（无法校验章标题样式）",
    );
    if !heading_ok {
        failures += 1;
    }

    println!(
        "\n检查方式：{check}　共 {total} 项，通过 {} 项，未通过 {failures} 项",
        total - failures
    );
    if failures > 0 {
        println!("结论：**未通过**（按 PRD §3.1，未通过不允许导出）");
        ExitCode::FAILURE
    } else {
        println!("结论：通过");
        ExitCode::SUCCESS
    }
}

/// `matia verify <doc> --check rules`：跑规则库（TD-02 接线）。
///
/// 规则库的输入都从**语义树本身**推导，不新造文本语法：
/// - 标题样式：字号在排版层而不在语义树，故由调用方给 `--heading-size` 与
///   `--template-heading-size`；两者缺一就**跳过并说明**，不假装通过。
/// - 引用顺序：取 id 前缀 `ref-` 的节点，按文档顺序抽序号（规范 §3 的 id 约定）。
fn cmd_verify_rules(
    text: &str,
    heading_size: Option<f64>,
    tpl_heading_size: Option<f64>,
) -> ExitCode {
    use matia_kernel::verify::{
        citation_ids_from_node_ids, rule_heading_style, rule_ref_order, Severity, Violation,
    };

    let mut ids: Vec<&str> = Vec::new();
    let mut headings = 0usize;
    for line in text.lines() {
        if line.starts_with("format_version") {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 5 {
            continue;
        }
        if f[1] == "Heading" {
            headings += 1;
        }
        ids.push(f[0]);
    }

    let mut violations: Vec<Violation> = Vec::new();
    let mut total = 0usize;

    // 前置条件：没有标题，标题样式规则无从谈起（对应 --check all 的 heading.present）
    total += 1;
    if headings == 0 {
        violations.push(Violation {
            rule: "heading.present",
            severity: Severity::Error,
            detail: "文档没有任何 Heading 节点（标题样式规则无从校验）".into(),
        });
        report(false, "heading.present", "文档没有任何 Heading 节点");
    }

    // 规则 1：标题字号
    total += 1;
    match (heading_size, tpl_heading_size) {
        (Some(actual), Some(expected)) => {
            let a = matia_kernel::geom::Length::from_milli((actual * 1000.0) as i32);
            let e = matia_kernel::geom::Length::from_milli((expected * 1000.0) as i32);
            match rule_heading_style(a, e) {
                None => report(true, "heading.font", ""),
                Some(v) => {
                    report(false, v.rule, &v.detail);
                    violations.push(v);
                }
            }
        }
        _ => println!(
            "  ⏭ heading.font：跳过（字号在排版层，语义树不带；给 --heading-size 与 --template-heading-size 才会判定）"
        ),
    }

    // 规则 2：引用顺序
    total += 1;
    let cites = citation_ids_from_node_ids(&ids);
    match rule_ref_order(&cites) {
        None => {
            println!("  ✅ ref.order（引用 {} 处）", cites.len());
        }
        Some(v) => {
            report(false, v.rule, &v.detail);
            violations.push(v);
        }
    }

    println!(
        "\n检查方式：rules　共 {total} 项，通过 {} 项，未通过 {} 项",
        total - violations.len(),
        violations.len()
    );
    if violations.is_empty() {
        println!("结论：通过");
        ExitCode::SUCCESS
    } else {
        println!("结论：**未通过**（按 PRD §3.1，未通过不允许导出）");
        ExitCode::FAILURE
    }
}

fn report(ok: bool, rule: &str, msg: &str) {
    if ok {
        println!("  ✅ {rule}");
    } else {
        println!("  ❌ {rule}：{msg}");
    }
}

fn cmd_bench_check(args: &[String]) -> ExitCode {
    // 阈值来自 PRD §23.1 / 开发文档 §12.2（绝对阈值，ADR-0027/ED27）
    let thresholds: &[(&str, f64, &str)] = &[
        ("layout_b1_ms", 3000.0, "B1 全量排版 ≤ 3.0s"),
        ("line_1000_ms", 1000.0, "单段 1000 字断行 ≤ 1ms"),
        ("export_pdf_ms", 10000.0, "100 页 PDF 导出 ≤ 10s"),
        ("mem_peak_mb", 800.0, "常驻内存 ≤ 800MB"),
    ];
    let file = args
        .first()
        .cloned()
        .unwrap_or_else(|| "out/bench.env".to_string());
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("读不到测量文件 {file}：{e}");
            eprintln!("格式：每行 key=value，例如 layout_b1_ms=1820");
            return ExitCode::from(2);
        }
    };
    let mut got: std::collections::BTreeMap<String, f64> = Default::default();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            if let Ok(f) = v.trim().parse::<f64>() {
                got.insert(k.trim().to_string(), f);
            }
        }
    }
    let mut failed = 0usize;
    for (key, limit, desc) in thresholds {
        match got.get(*key) {
            Some(v) if *v <= *limit => println!("  ✅ {desc}（实测 {v}）"),
            Some(v) => {
                println!("  ❌ {desc}（实测 {v} > {limit}）");
                failed += 1;
            }
            None => {
                println!("  ⚠ 缺少测量项 {key}");
                failed += 1;
            }
        }
    }
    if failed > 0 {
        println!("\nG8 未通过：{failed} 项超阈值");
        ExitCode::FAILURE
    } else {
        println!("\nG8 通过");
        ExitCode::SUCCESS
    }
}

fn cmd_lines(args: &[String]) -> ExitCode {
    let mut file = None;
    let mut width = 80.0f64;
    let mut em = 10.0f64;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--width" => {
                width = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(80.0);
                i += 2;
            }
            "--em" => {
                em = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(10.0);
                i += 2;
            }
            other => {
                file.get_or_insert_with(|| other.to_string());
                i += 1;
            }
        }
    }
    let Some(file) = file else {
        eprintln!("用法：matia lines <text.txt> [--width 80] [--em 10]");
        return ExitCode::from(2);
    };
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("MT-1002 无法读取 {file}：{e}");
            return ExitCode::FAILURE;
        }
    };
    let width_len = matia_kernel::geom::Length::from_milli((width * 1000.0) as i32);
    let em_len = matia_kernel::geom::Length::from_milli((em * 1000.0) as i32);
    let spans = matia_kernel::line::break_paragraph(&text, width_len, em_len);
    let chars: Vec<char> = text.chars().collect();
    println!(
        "断行结果：{} 行（行宽 {}pt，字号 {}pt）",
        spans.len(),
        width,
        em
    );
    let mut worst = 0i64;
    for (n, s) in spans.iter().enumerate() {
        let line: String = chars[s.start..s.end].iter().collect();
        let line = line.trim_end();
        worst = worst.max(s.badness);
        println!(
            "{:>3} |{:>7.2}pt b={:<5}| {}",
            n + 1,
            s.width.to_pt_f64(),
            s.badness,
            line
        );
    }
    println!("最大 badness = {worst}（0 最好；>200 已偏松，>1000 很难看）");
    ExitCode::SUCCESS
}

/// 排版门面的最小实现（§32 R2：默认实现即真实语义，这里只需一个零字段载体）。
struct FlowEngine;

impl matia_kernel::facade::LayoutEngine for FlowEngine {}

/// 一次排版，三种输出（验证"一份文件多形态"的核心命令）。
fn cmd_typeset(args: &[String]) -> ExitCode {
    let mut input = None;
    let mut font_path = None;
    let mut outdir = "out".to_string();
    let mut size_pt = 10.5f64;
    let mut deck = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--font" => {
                font_path = args.get(i + 1).cloned();
                i += 2;
            }
            "--outdir" => {
                outdir = args.get(i + 1).cloned().unwrap_or(outdir);
                i += 2;
            }
            "--size" => {
                size_pt = args
                    .get(i + 1)
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(size_pt);
                i += 2;
            }
            "--deck" => {
                deck = true;
                i += 1;
            }
            other => {
                input.get_or_insert_with(|| other.to_string());
                i += 1;
            }
        }
    }
    let (Some(input), Some(font_path)) = (input, font_path) else {
        eprintln!(
            "用法：matia typeset <text.txt> --font <otf> [--outdir out] [--size 10.5] [--deck]"
        );
        return ExitCode::from(2);
    };
    let text = match std::fs::read_to_string(&input) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("MT-1002 读不到 {input}：{e}");
            return ExitCode::FAILURE;
        }
    };
    let font_bytes = match std::fs::read(&font_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("MT-3001 读不到字体 {font_path}：{e}");
            return ExitCode::FAILURE;
        }
    };
    let font = match skrifa::FontRef::new(&font_bytes) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("MT-3001 字体解析失败：{e}");
            return ExitCode::FAILURE;
        }
    };

    // 演示版：16:9 一块一屏；讲义版：A4 连续排
    let mut setup = if deck {
        matia_kernel::layout::PageSetup::slide_16x9()
    } else {
        matia_kernel::layout::PageSetup::a4_default()
    };
    if !deck {
        setup.body_size = matia_kernel::geom::Length::from_milli((size_pt * 1000.0) as i32);
    }
    let blocks = matia_kernel::layout::paragraphs_from_text(&text);
    let res = if deck {
        matia_kernel::layout::layout_slides(&blocks, &font, &setup)
    } else {
        // TD-23：版心高度放不下一行时核心返回 MT-2002；这里必须把它打出来并 exit 1，
        // 否则 `layout_blocks` 会退回空结果，CLI 静默产出空文档、退出码仍是 0。
        // 走门面 `LayoutEngine::layout_flow`（公开面已有，返回 Result）。
        match FlowEngine.layout_flow(&blocks, &font, &setup) {
            Ok(res) => res,
            Err(e) => {
                eprintln!("排版失败：{e}");
                return ExitCode::FAILURE;
            }
        }
    };

    std::fs::create_dir_all(&outdir).ok();
    let stem = std::path::Path::new(&input)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "doc".into());

    // 统一走导出器注册表（开发文档 §22：唯一扩展点）
    let registry = matia_kernel::render::registry::Registry::with_builtin();
    let opts = matia_kernel::render::registry::ExportOpts::new(stem.clone());
    let need = matia_kernel::render::registry::Capabilities {
        tables: false,
        columns: false,
        math: false,
        floats: false,
        text_layer: false,
        animation: false,
    };
    let export = |id| -> Vec<u8> {
        registry
            .export(id, &res, &font, &opts, &need)
            .unwrap_or_else(|e| {
                eprintln!("导出 {} 失败：{e}", id.as_str());
                Vec::new()
            })
    };
    let pdf = export(matia_kernel::render::registry::ExporterId::Pdf);
    let html = export(matia_kernel::render::registry::ExporterId::Html);
    let svg = export(matia_kernel::render::registry::ExporterId::Svg);

    let p_pdf = format!("{outdir}/{stem}.pdf");
    let p_html = format!("{outdir}/{stem}.html");
    let p_svg = format!("{outdir}/{stem}.svg");
    let outs: [(&String, &[u8]); 3] = [
        (&p_pdf, pdf.as_slice()),
        (&p_html, html.as_slice()),
        (&p_svg, svg.as_slice()),
    ];
    for (path, data) in outs {
        if let Err(e) = std::fs::write(path, data) {
            eprintln!("写出 {path} 失败：{e}");
            return ExitCode::FAILURE;
        }
    }

    let blocks_n: usize = res.pages.iter().map(|p| p.blocks.len()).sum();
    println!(
        "排版完成：{} 页 / {} 块 / {} 个字形",
        res.pages.len(),
        blocks_n,
        res.glyph_count
    );
    println!("  {p_pdf:<28} {:>9} 字节", pdf.len());
    println!("  {p_html:<28} {:>9} 字节", html.len());
    println!("  {p_svg:<28} {:>9} 字节", svg.len());
    println!("\n三份输出来自**同一次 layout**（同一字形位置），可直接对比。");
    ExitCode::SUCCESS
}

/// 性能预算实测（开发文档 §29：预算必须有测点，否则形同虚设）。
///
/// T-032 起输出**两个不同口径**（不许混成一个数）：
///   · `page-layout`：仅排版（`layout_blocks`）的中位 ms/页；
///   · `export-pdf`：排版 + PDF 导出（`Registry::export(Pdf)`）的中位 ms/页。
/// 两者用同一批 blocks / 同一字体，差别只在"要不要把 PDF 序列化出来"。
/// 页数是**排版结果**（不是切出来的），与 `docs/dev/perf-measurement.md` §2.3 的密度口径同源。
fn cmd_bench(args: &[String]) -> ExitCode {
    let mut font_path = None;
    let mut size = 40usize; // 每次测量的块数（≈页数）
    let mut rounds = 5usize;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--font" => {
                font_path = args.get(i + 1).cloned();
                i += 2;
            }
            "--size" => {
                size = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(size);
                i += 2;
            }
            "--rounds" => {
                rounds = args
                    .get(i + 1)
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(rounds);
                i += 2;
            }
            _ => i += 1,
        }
    }
    let Some(fp) = font_path else {
        eprintln!("用法：matia bench --font <otf> [--size 40] [--rounds 5]");
        return ExitCode::from(2);
    };
    let bytes = match std::fs::read(&fp) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("MT-3001 读不到字体：{e}");
            return ExitCode::FAILURE;
        }
    };
    let font = match skrifa::FontRef::new(&bytes) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("MT-3001 字体解析失败：{e}");
            return ExitCode::FAILURE;
        }
    };
    let setup = matia_kernel::layout::PageSetup::a4_default();
    // 构造 size 个段落，模拟 100 页量级
    let para = "二次函数的图像是一条抛物线，顶点决定最值，对称轴决定单调性。这一段用于性能测量，长度接近真实正文。";
    let blocks: Vec<(matia_kernel::layout::BlockKind, String)> = (0..size)
        .map(|k| {
            if k % 10 == 0 {
                (
                    matia_kernel::layout::BlockKind::Heading1,
                    format!("第 {} 节 标题", k / 10 + 1),
                )
            } else {
                (matia_kernel::layout::BlockKind::Paragraph, para.to_string())
            }
        })
        .collect();

    // T-032 双口径：每轮先量"仅排版"，紧接着量"排版 + PDF 导出"。
    // 导出走与 `matia build` 相同的唯一入口 `Registry::export`，能力需求全 false
    //（bench 语料只有正文块，没有表格/公式/浮动体/动效，不会因能力不足被拒）。
    let registry = matia_kernel::render::registry::Registry::with_builtin();
    let export_opts = matia_kernel::render::registry::ExportOpts::new("bench");
    let export_need = matia_kernel::render::registry::Capabilities {
        tables: false,
        columns: false,
        math: false,
        floats: false,
        text_layer: false,
        animation: false,
    };
    let mut layout_samples = Vec::with_capacity(rounds);
    let mut export_samples = Vec::with_capacity(rounds);
    for _ in 0..rounds {
        let t = std::time::Instant::now();
        let res = matia_kernel::layout::layout_blocks(&blocks, &font, &setup);
        let layout_us = t.elapsed().as_micros() as u64;

        let t = std::time::Instant::now();
        let pdf = match registry.export(
            matia_kernel::render::registry::ExporterId::Pdf,
            &res,
            &font,
            &export_opts,
            &export_need,
        ) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("MT-4001 导出 PDF 失败：{e}");
                return ExitCode::FAILURE;
            }
        };
        let export_us = t.elapsed().as_micros() as u64;

        layout_samples.push((layout_us, res.glyph_count, res.pages.len()));
        export_samples.push((layout_us + export_us, pdf.len()));
    }
    // 两个口径各自取中位数：合成同一个排序键会让"导出慢的一轮"顶掉"排版快的一轮"，
    // 两个数字就不再是同一件事的中位。
    layout_samples.sort_by_key(|s| s.0);
    export_samples.sort_by_key(|s| s.0);
    let median_us = layout_samples[layout_samples.len() / 2].0;
    let (_, glyphs, pages) = layout_samples[layout_samples.len() / 2];
    let total_ms = median_us / 1000;

    // 按页数线性外推到 100 页，与本预算 B1_100P_TOTAL 比较
    let per_page_ms = total_ms as f64 / pages.max(1) as f64;
    let proj_100p = (per_page_ms * 100.0) as u64;

    // export-pdf = 排版 + PDF 导出。EXPORT_PDF 是"100 页 PDF 导出 ≤ 10s"的整份预算
    //（见 cmd_bench_check 的 export_pdf_ms 阈值），所以同样按页数线性外推到 100 页再比。
    let (export_us, pdf_bytes) = export_samples[export_samples.len() / 2];
    let export_total_ms = export_us / 1000;
    let export_per_page_ms = export_total_ms as f64 / pages.max(1) as f64;
    let export_100p = (export_per_page_ms * 100.0) as u64;

    use matia_kernel::budget::{check, BudgetVerdict, B1_100P_TOTAL, EXPORT_PDF, PAGE_LAYOUT};
    let page_ms = per_page_ms.round() as u64;
    let export_page_ms = export_per_page_ms.round() as u64;
    println!("测量：{pages} 页 / {glyphs} 字形 / 中位耗时 {total_ms} ms（{rounds} 轮）");
    println!(
        "  page-layout        实测 {page_ms} ms / 上限 {} ms  {}",
        PAGE_LAYOUT.limit_ms,
        if check(PAGE_LAYOUT, page_ms) == BudgetVerdict::Pass {
            "✅"
        } else {
            "❌ 超预算"
        }
    );
    println!(
        "  b1-100p-total      外推 {proj_100p} ms / 上限 {} ms  {}",
        B1_100P_TOTAL.limit_ms,
        if check(B1_100P_TOTAL, proj_100p) == BudgetVerdict::Pass {
            "✅"
        } else {
            "❌ 超预算"
        }
    );
    println!(
        "  export-pdf         实测 {export_page_ms} ms/页（排版+导出 {export_total_ms} ms，PDF {pdf_bytes} 字节）\
         / 100 页外推 {export_100p} ms / 上限 {} ms  {}",
        EXPORT_PDF.limit_ms,
        if check(EXPORT_PDF, export_100p) == BudgetVerdict::Pass {
            "✅"
        } else {
            "❌ 超预算"
        }
    );

    if check(PAGE_LAYOUT, page_ms) == BudgetVerdict::Exceeded
        || check(B1_100P_TOTAL, proj_100p) == BudgetVerdict::Exceeded
        || check(EXPORT_PDF, export_100p) == BudgetVerdict::Exceeded
    {
        eprintln!("\n超预算属于 bug（开发文档 §29）：不得改阈值了事。");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn cmd_gates() -> ExitCode {
    println!("G1 fmt        cargo fmt --all --check");
    println!("G2 clippy     cargo clippy --workspace --all-targets -- -D warnings");
    println!(
        "G2b 静态规则  bash tools/check-code-rules.sh（禁 f64/禁 unwrap/禁 unsafe/禁裸 leak）"
    );
    println!("G3 deny       cargo deny check licenses advisories bans");
    println!("G4 test       cargo test --workspace --all-features");
    println!("G5 verify     ./tools/check-verify-list.sh");
    println!("G6 diff       ./tools/diff-xelatex.sh bench/oracle/plain-latin.tex out/b1.pdf");
    println!("G7 baseline   ./tools/check-baseline.sh");
    println!("G8 perf       cargo run -p matia-cli -- bench-check out/bench.env");
    ExitCode::SUCCESS
}

// ─────────────────────────────────────────────────────────────────────────────
// plugin 子命令（T-30 插件安装 v1：PluginStore 的 CLI 壳）
//
// 职责边界：只做参数解析 / 人类可读输出 / 进程退出码；校验、安全拷贝、原子安装、
// 索引、升级/移除全部在 `matia_plugin::PluginStore` 里（同一套规则给未来的 GUI/FFI 用）。
// 默认仓库根 `~/.local/share/matia/plugins`；`HOME` 缺失时报错要求显式 `--dir`。
// ─────────────────────────────────────────────────────────────────────────────

/// 默认插件仓库根：`~/.local/share/matia/plugins`（`HOME` 缺失 → 错误提示）。
fn default_plugin_dir() -> Result<std::path::PathBuf, String> {
    match std::env::var_os("HOME") {
        Some(home) if !home.is_empty() => Ok(std::path::PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("matia")
            .join("plugins")),
        _ => Err(
            "无法确定默认插件仓库目录：环境变量 HOME 未设置（可用 `--dir <root>` 指定）"
                .to_string(),
        ),
    }
}

/// `matia plugin` 的用法（stderr；退出码 2）。
fn print_plugin_help() {
    eprintln!("用法：");
    eprintln!(
        "  matia plugin install <source-dir> [--dir <root>]   安装插件包目录（内含 plugin.toml）"
    );
    eprintln!("  matia plugin list [--dir <root>]                   列出已安装插件（每行 id version name dir）");
    eprintln!("  matia plugin remove <id> [--dir <root>]            移除插件（该 id 的所有版本）");
    eprintln!("  --dir 缺省 = ~/.local/share/matia/plugins（也可用 HOME 推导）");
}

/// `plugin` 子命令分发：未知/缺失子命令打印用法并 exit 2。
fn cmd_plugin(args: &[String]) -> ExitCode {
    match args.first().map(|s| s.as_str()) {
        Some("install") => cmd_plugin_install(&args[1..]),
        Some("list") => cmd_plugin_list(&args[1..]),
        Some("remove") => cmd_plugin_remove(&args[1..]),
        Some("--help") | Some("-h") => {
            print_plugin_help();
            ExitCode::SUCCESS
        }
        None => {
            eprintln!("matia plugin：缺少子命令");
            print_plugin_help();
            ExitCode::from(2)
        }
        Some(other) => {
            eprintln!("未知 plugin 子命令：{other}");
            print_plugin_help();
            ExitCode::from(2)
        }
    }
}

/// 解析 `plugin` 子命令的参数：位置参数 + `--dir <root>`（缺省走 [`default_plugin_dir`]）。
///
/// 这里只收 `--dir`：v1 没有别的开关，未知选项直接当用法错误（exit 2），
/// 免得把拼错的选项悄悄当源目录（"装了个叫 `--dri` 的目录"）。
fn parse_plugin_args(args: &[String]) -> Result<(std::path::PathBuf, Vec<String>), String> {
    let mut root: Option<std::path::PathBuf> = None;
    let mut positionals: Vec<String> = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--dir" => {
                let Some(value) = args.get(index + 1) else {
                    return Err("--dir 缺少目录参数".to_string());
                };
                root = Some(std::path::PathBuf::from(value));
                index += 2;
            }
            other if other.starts_with('-') => return Err(format!("未知选项：{other}")),
            other => {
                positionals.push(other.to_string());
                index += 1;
            }
        }
    }
    let root = match root {
        Some(root) => root,
        None => default_plugin_dir()?,
    };
    Ok((root, positionals))
}

/// 插件操作失败：错误码 + detail 打到 stderr，退出码 1。
fn report_plugin_error(action: &str, error: &matia_plugin::PluginError) -> ExitCode {
    eprintln!("{action}失败（{}）：{}", error.code, error.detail);
    ExitCode::FAILURE
}

/// `matia plugin install <source-dir> [--dir <root>]`
fn cmd_plugin_install(args: &[String]) -> ExitCode {
    let (root, positionals) = match parse_plugin_args(args) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{message}");
            print_plugin_help();
            return ExitCode::from(2);
        }
    };
    let [source] = positionals.as_slice() else {
        eprintln!("用法：matia plugin install <source-dir> [--dir <root>]");
        return ExitCode::from(2);
    };
    let store = matia_plugin::PluginStore::new(&root);
    match store.install(std::path::Path::new(source)) {
        Ok(installed) => {
            println!("已安装插件 {} {}", installed.id, installed.version);
            println!("  名称：{}", installed.name);
            println!("  目录：{}", installed.dir.display());
            println!("  仓库：{}", root.display());
            ExitCode::SUCCESS
        }
        Err(error) => report_plugin_error("安装插件", &error),
    }
}

/// `matia plugin list [--dir <root>]`（每行 `id version name dir`，按 id 排序）
fn cmd_plugin_list(args: &[String]) -> ExitCode {
    let (root, positionals) = match parse_plugin_args(args) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{message}");
            print_plugin_help();
            return ExitCode::from(2);
        }
    };
    if !positionals.is_empty() {
        eprintln!("用法：matia plugin list [--dir <root>]");
        return ExitCode::from(2);
    }
    let store = matia_plugin::PluginStore::new(&root);
    match store.list() {
        Ok(plugins) => {
            if plugins.is_empty() {
                println!("（仓库 {} 里没有已安装的插件）", root.display());
                return ExitCode::SUCCESS;
            }
            for plugin in plugins {
                println!(
                    "{} {} {} {}",
                    plugin.id,
                    plugin.version,
                    plugin.name,
                    plugin.dir.display()
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => report_plugin_error("列出插件", &error),
    }
}

/// `matia plugin remove <id> [--dir <root>]`
fn cmd_plugin_remove(args: &[String]) -> ExitCode {
    let (root, positionals) = match parse_plugin_args(args) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{message}");
            print_plugin_help();
            return ExitCode::from(2);
        }
    };
    let [id] = positionals.as_slice() else {
        eprintln!("用法：matia plugin remove <id> [--dir <root>]");
        return ExitCode::from(2);
    };
    let store = matia_plugin::PluginStore::new(&root);
    match store.remove(id) {
        Ok(()) => {
            println!("已移除插件 {id}（仓库 {}）", root.display());
            ExitCode::SUCCESS
        }
        Err(error) => report_plugin_error("移除插件", &error),
    }
}

fn parse_io(args: &[String]) -> Option<(String, String)> {
    let mut input = None;
    let mut output = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                output = args.get(i + 1).cloned();
                i += 2;
            }
            other => {
                if input.is_none() {
                    input = Some(other.to_string());
                }
                i += 1;
            }
        }
    }
    Some((input?, output?))
}

/// 从 `manifest.json` 里取出一个**字符串数组**（只处理 `[ "a", "b" ]` 这种平铺形式；
/// 规范里 `features_required` 就是这个形状，够用即可，不引 JSON 依赖）。
fn extract_json_str_array(json: &[u8], key: &str) -> Vec<String> {
    let Ok(s) = std::str::from_utf8(json) else {
        return Vec::new();
    };
    let Some(idx) = s.find(key) else {
        return Vec::new();
    };
    let rest = &s[idx + key.len()..];
    let Some(open) = rest.find('[') else {
        return Vec::new();
    };
    let Some(close) = rest[open..].find(']') else {
        return Vec::new();
    };
    rest[open + 1..open + close]
        .split(',')
        .filter_map(|item| {
            let item = item.trim();
            Some(item.strip_prefix('"')?.strip_suffix('"')?.to_string())
        })
        .collect()
}

fn extract_json_str(json: &[u8], key: &str) -> Option<String> {
    let s = std::str::from_utf8(json).ok()?;
    let idx = s.find(key)?;
    let rest = &s[idx + key.len()..];
    let start = rest.find('"')? + 1;
    let rest = &rest[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}
