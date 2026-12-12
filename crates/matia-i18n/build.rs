//! 构建期把 `i18n/*.toml` 编译成 `ENTRIES`，并在这里**拦下缺键**。
//!
//! 为什么放在构建期（STD-P13 / 开发规范 §11）：`lib.rs` 首行承诺「缺键在构建期暴露，
//! 不在运行期回退」。运行期 `t()` 的 `unwrap_or(key)` 只是兜底显示，不是验收手段——
//! 真正的门在这一步：任一语言缺任一必需键，构建脚本 panic，`cargo build` 直接失败。
//!
//! 只依赖 std（不引第三方 TOML 解析器，`deny.toml` 与「i18n 是叶子 crate」都要求）。
//! 接受的格式是 TOML 的一个严格子集，且它本身也是合法 TOML：
//!
//! ```toml
//! # 注释
//! "file.cmd00.title" = "文件命令 00"
//! ```
//!
//! 校验项（任一不满足 → 编译失败）：
//! 1. 五份表都存在、都可解析；
//! 2. 同一份表内键不重复；
//! 3. 必需键（230 命令标题 + 14 错误码 + 5 错误分类 + 8 壳文案）在**每一种**语言里都有；
//! 4. 每种语言的值去空白后非空；
//! 5. 五份表的键集合完全相等（多出来的键也必须五份都写，不许只在一种语言里加）。

use std::collections::BTreeMap;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::{env, fs};

/// 语言表文件名，顺序 = `matia_i18n::ALL` 的顺序（生成到 `TEXT_LANG_ORDER`）。
const LANGS: [&str; 5] = ["zh-Hans", "en", "ja", "ko", "ar"];

/// 命令分组与条数。
///
/// **必须与 `crates/matia-presenter/src/commands.rs` 的 `GROUPS` 逐项相同**。
/// 构建脚本不能依赖 presenter（那会让叶子 crate 反向依赖功能层），所以这里是一份
/// 受测试约束的副本：`test_i18n_covers_all_command_title_keys` 断言
/// `REQUIRED_GROUPS == matia_presenter::commands::GROUPS`，漂移当场变红。
const GROUPS: &[(&str, usize)] = &[
    ("file", 18),
    ("edit", 16),
    ("text", 18),
    ("para", 18),
    ("insert", 26),
    ("table", 24),
    ("exercise", 22),
    ("graphics", 26),
    ("style", 14),
    ("view", 14),
    ("window", 8),
    ("ai", 6),
    ("version", 8),
    ("help", 12),
];

/// 14 个错误码（编号一旦发布不得复用：`crates/matia-core/src/error.rs`）。
const ERROR_CODES: [&str; 14] = [
    "MT-1001", "MT-1002", "MT-1003", "MT-1004", "MT-1005", "MT-2001", "MT-2002", "MT-2003",
    "MT-3001", "MT-3002", "MT-3003", "MT-4001", "MT-4002", "MT-5001",
];

/// 5 个错误分类键的后缀（`matia-core` 的 `Code::category_key()` 返回值）。
const ERROR_CATEGORIES: [&str; 5] = ["doc", "layout", "font", "export", "internal"];

/// M0 已有的 8 条壳层键（值有测试钉住，不许删）。
const SHELL_KEYS: [&str; 8] = [
    "file.new",
    "file.open",
    "file.save",
    "file.export.pdf",
    "text.bold",
    "view.command_palette",
    "ai.check_compliance",
    "err.font_missing",
];

fn fail(msg: impl Display) -> ! {
    // 构建脚本的 panic 就是「编译失败」，这是本文件唯一的存在理由。
    panic!("matia-i18n 文案表校验失败：{msg}");
}

/// 必需键的规范顺序：命令标题（按分组、按序号）→ 错误码 → 错误分类 → 壳文案。
fn required_keys() -> Vec<String> {
    let mut out = Vec::new();
    for (group, n) in GROUPS {
        for i in 0..*n {
            out.push(format!("{group}.cmd{i:02}.title"));
        }
    }
    for code in ERROR_CODES {
        out.push(format!("error.{code}"));
    }
    for cat in ERROR_CATEGORIES {
        out.push(format!("error.cat.{cat}"));
    }
    for key in SHELL_KEYS {
        out.push(key.to_string());
    }
    out
}

/// 解析一行 `"key" = "value"`。
fn parse_line(line: &str) -> Result<(String, String), String> {
    let mut it = line.char_indices();
    match it.next() {
        Some((_, '"')) => {}
        _ => return Err("键必须用双引号包起来".to_string()),
    }
    let key_start = 1;
    let mut key_end = None;
    for (idx, ch) in it.by_ref() {
        match ch {
            '"' => {
                key_end = Some(idx);
                break;
            }
            '\\' => return Err("键里不允许转义".to_string()),
            _ => {}
        }
    }
    let key_end = key_end.ok_or_else(|| "键缺少收尾的双引号".to_string())?;
    let key = line[key_start..key_end].to_string();

    let rest = line[key_end + 1..].trim_start();
    let rest = rest
        .strip_prefix('=')
        .ok_or_else(|| "键后面必须是 '='".to_string())?
        .trim_start();
    if !rest.starts_with('"') {
        return Err("值必须用双引号包起来".to_string());
    }

    let body = &rest[1..];
    let mut val = String::new();
    let mut chars = body.chars();
    loop {
        match chars.next() {
            None => return Err("值缺少收尾的双引号".to_string()),
            Some('"') => break,
            Some('\\') => match chars.next() {
                Some('\\') => val.push('\\'),
                Some('"') => val.push('"'),
                Some('n') => val.push('\n'),
                Some('t') => val.push('\t'),
                Some(c) => return Err(format!("不支持的转义 \\{c}")),
                None => return Err("转义不完整".to_string()),
            },
            Some(c) => val.push(c),
        }
    }
    let tail = chars.as_str().trim();
    if !tail.is_empty() {
        return Err(format!(
            "值后面还有多余内容：{tail:?}（行内注释请单独占一行）"
        ));
    }
    if key.is_empty() {
        return Err("键不能为空".to_string());
    }
    Ok((key, val))
}

/// 解析一整份语言表。
fn parse_table(path: &Path) -> BTreeMap<String, String> {
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => fail(format!("读不到 {}：{e}", path.display())),
    };
    let mut map = BTreeMap::new();
    for (lineno, raw) in src.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match parse_line(line) {
            Ok((key, val)) => {
                if map.insert(key.clone(), val).is_some() {
                    fail(format!("{}:{} 键重复：{key}", path.display(), lineno + 1));
                }
            }
            Err(e) => fail(format!("{}:{} {e}", path.display(), lineno + 1)),
        }
    }
    map
}

/// Rust 字符串字面量转义（只处理解析器会产生的那几种）。
fn escape(src: &str) -> String {
    let mut out = String::with_capacity(src.len() + 2);
    for ch in src.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}

fn main() {
    let manifest = match env::var("CARGO_MANIFEST_DIR") {
        Ok(p) => PathBuf::from(p),
        Err(e) => fail(format!("没有 CARGO_MANIFEST_DIR：{e}")),
    };
    let dir = manifest.join("i18n");
    println!("cargo:rerun-if-changed={}", dir.display());
    println!("cargo:rerun-if-changed=build.rs");

    // 1. 五份表都在。
    let mut tables: Vec<BTreeMap<String, String>> = Vec::with_capacity(LANGS.len());
    for lang in LANGS {
        let path = dir.join(format!("{lang}.toml"));
        println!("cargo:rerun-if-changed={}", path.display());
        if !path.is_file() {
            fail(format!("缺少语言表：{}", path.display()));
        }
        tables.push(parse_table(&path));
    }

    // 2. 必需键 × 每种语言：存在且非空。先把所有问题收齐再报，省得一个个撞。
    let required = required_keys();
    let mut problems: Vec<String> = Vec::new();
    for (i, lang) in LANGS.iter().enumerate() {
        let mut missing = Vec::new();
        let mut empty = Vec::new();
        for key in &required {
            match tables[i].get(key) {
                None => missing.push(key.as_str()),
                Some(v) if v.trim().is_empty() => empty.push(key.as_str()),
                Some(_) => {}
            }
        }
        if !missing.is_empty() {
            problems.push(format!(
                "{lang}.toml 缺 {} 个必需键：{}",
                missing.len(),
                missing.join(", ")
            ));
        }
        if !empty.is_empty() {
            problems.push(format!(
                "{lang}.toml 有 {} 个空译文：{}",
                empty.len(),
                empty.join(", ")
            ));
        }
    }

    // 3. 五份表的键集合必须完全相等：多出来的键也必须五份都写。
    let mut union: Vec<&String> = tables.iter().flat_map(|t| t.keys()).collect();
    union.sort_unstable();
    union.dedup();
    for key in &union {
        let missing: Vec<&str> = LANGS
            .iter()
            .enumerate()
            .filter(|(i, _)| !tables[*i].contains_key(key.as_str()))
            .map(|(_, l)| *l)
            .collect();
        if !missing.is_empty() {
            problems.push(format!(
                "键 {key} 只在部分语言里存在，缺：{}",
                missing.join(", ")
            ));
        }
    }

    if !problems.is_empty() {
        let msg = format!(
            "{} 个问题（缺键必须在构建期暴露，不许运行期回退）：\n  - {}",
            problems.len(),
            problems.join("\n  - ")
        );
        fail(msg);
    }

    // 计数护栏：必需集的形状必须正好是 230 命令标题 + 14 错误码（生成前先卡住）。
    let titles = required.iter().filter(|k| k.ends_with(".title")).count();
    let codes = required
        .iter()
        .filter(|k| k.starts_with("error.MT-"))
        .count();
    if titles != 230 || codes != ERROR_CODES.len() {
        fail(format!(
            "计数护栏未过：命令标题 {titles} 条（应 230）、错误码 {codes} 条（应 14）"
        ));
    }

    // 4. 生成 ENTRIES。顺序 = 必需键顺序（确定性），追加键按字典序排在后面。
    let mut ordered: Vec<&String> = required.iter().collect();
    for key in &union {
        if !required.iter().any(|r| r == key.as_str()) {
            ordered.push(key);
        }
    }
    let mut out = String::new();
    out.push_str("// @generated by crates/matia-i18n/build.rs from i18n/*.toml —— 不要手改。\n");
    out.push_str(&format!(
        "// 键数：{}（所有语言相同，已在构建期校验）。\n\n",
        ordered.len()
    ));
    out.push_str("/// 文案条数（五份语言表共有）。\n");
    out.push_str(&format!(
        "pub const KEY_COUNT: usize = {};\n\n",
        ordered.len()
    ));
    out.push_str("/// 语言表文件的顺序，与 [`ALL`] 一致。\n");
    out.push_str("pub const TEXT_LANG_ORDER: [&str; 5] = [");
    out.push_str(&LANGS.map(|l| format!("\"{l}\"")).join(", "));
    out.push_str("];\n\n");
    out.push_str("/// 必需的命令分组与条数，副本自 `matia_presenter::commands::GROUPS`。\n");
    out.push_str("///\n/// 测试用它和 presenter 的常量逐项比对，防止两处漂移。\n");
    out.push_str("pub const REQUIRED_GROUPS: &[(&str, usize)] = &[");
    out.push_str(
        &GROUPS
            .iter()
            .map(|(g, n)| format!("(\"{g}\", {n})"))
            .collect::<Vec<_>>()
            .join(", "),
    );
    out.push_str("];\n\n");
    out.push_str("/// 14 个错误码（`error.MT-xxxx` 的编号部分）。\n");
    // 长度用 `ERROR_CODES.len()` 而不是字面量：写死数字会让「加一个错误码」
    // 变成两处同步（这里 + `src/lib.rs` 的 want_codes），必然漂移一次。
    out.push_str(&format!(
        "pub const ERROR_CODES: [&str; {}] = [",
        ERROR_CODES.len()
    ));
    out.push_str(&ERROR_CODES.map(|c| format!("\"{c}\"")).join(", "));
    out.push_str("];\n\n");
    out.push_str("/// 文案表（键 + 五语言，顺序与 [`ALL`] 一致）。\n");
    out.push_str("pub const ENTRIES: &[Entry] = &[\n");
    for key in &ordered {
        out.push_str("    Entry {\n");
        out.push_str(&format!("        key: \"{}\",\n", escape(key)));
        let mut text = Vec::with_capacity(LANGS.len());
        for (i, _) in LANGS.iter().enumerate() {
            text.push(format!("\"{}\"", escape(&tables[i][key.as_str()])));
        }
        out.push_str(&format!("        text: [{}],\n", text.join(", ")));
        out.push_str("    },\n");
    }
    out.push_str("];\n");

    let out_dir = match env::var("OUT_DIR") {
        Ok(p) => PathBuf::from(p),
        Err(e) => fail(format!("没有 OUT_DIR：{e}")),
    };
    let dest = out_dir.join("entries.rs");
    if let Err(e) = fs::write(&dest, out) {
        fail(format!("写不到 {}：{e}", dest.display()));
    }
}
