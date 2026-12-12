// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! **空白不得豁免禁则**（`tests/gate_g6_typeset.rs` 文件尾「已知缺口」那条的回归测试）。
//!
//! 机制：空白在 `line::tokenize_items` 里只产出一根 `Glue`，而 `kp::legal_break` 认为
//! 「胶 + 其后是 Box」可断。于是「空白 → 行首禁则字符」这一对原本没有任何 `INF_PENALTY`
//! 把关，`：，。；` 会被顶到行首。半角 `(`/`)` 前带空格在中文文档里很常见（
//! `Rust (engine)`），所以这不是假问题：G6 的 200 段语料第一次跑就红了 2 处
//! （语料随后绕开了这个构造，见 `gate_g6_typeset.rs` 里「必须插在汉字之前」的注记）。
//!
//! 三组断言（缺一组都不成立）：
//! 1. **正例**：带空白的句子/长段 → 任何非段首行都不以禁则字符开头、非段末行都不以
//!    禁则字符结尾。既有字面复现句，也有 A4 满宽的确定性扫描（断点落在空白上是
//!    几何算术的结果，挑一个合适的长度就能撞上，扫描比"挑一个魔法常量"可维护）。
//! 2. **反例（对照）**：**不含空白**的普通中文标点文本 → 逐行签名与修复前**逐字节相同**
//!    （签名在 `CONTROL_GOLDEN` 里，取自 `src/line/mod.rs` 修复前的原样代码）。
//!    空白修复只对空白生效；这里的任何漂移都说明改过头了。
//!
//!    **2026-12-13（T-044 标点挤压接线）重 bless**：#0 的 `》，`、#1 的 `」。` 是连续
//!    标点，被 `compress_consecutive` 压到 0.75em（原 2em），行宽/断点因此变化——
//!    这是**有意的排版行为变更**，不是空白修复改过头：#2 不含连续标点，九档一字未动。
//!    逐条旧→新见 `CONTROL_GOLDEN` 上方的 bless 注记。
//! 3. **边界**：纯空白文本、空白在段首、空白在段尾、空白夹在行尾禁则之后。
//!
//! 另有一条单元级断言守「别把空白胶改成惩罚点」：合法空白处的项序列必须是
//! `Glue → Box`（可断），只有禁则处才是 `Glue → Penalty{INF} → Box`。

use matia_core::geom::Length;
use matia_core::layout::{layout_blocks, BlockKind, LayoutResult, PageSetup};
use matia_core::line::kp::{Item, INF_PENALTY};
use matia_core::line::{is_head_forbidden, is_tail_forbidden, tokenize_items};
use skrifa::FontRef;

/// 任务给的字面最小复现句。
const REPRO: &str = "排版引擎 Rust (engine) 与 Matia ： 的话。";

/// A4 满宽的扫描前缀（`k` 个字 + `REPRO` 的尾巴）：断点几何随 `k` 平移一圈，
/// 必然有某个 `k` 让断点正落在「空白 → `：`」上。
const SWEEP_PREFIX: &str = "排版引擎的断行层要在行末照顾两侧";

/// 反例语料：**不含任何空白**的普通中文（含全角标点、成对括号、中西文混排）。
const CONTROL_TEXTS: [&str; 3] = [
    "排版引擎在行末断行时要照顾两侧，行首不能出现逗号、句号、冒号与分号；行尾不能留下左括号（比如圆括号）或书名号《Matia文档》，也不能留下引号「这样」的左半边。",
    "断行的判据是可测量的：行宽误差、禁则违规数、行数不少于物理下界。三者都达标才算排得对，缺一条都只是「排得出来」。",
    "中文Matia中文：中西文之间应有四分之一字宽的间距，全角标点挤压到半宽，连续标点合计不超过一个字宽。",
];

/// 修复前的逐行签名（**基线**，不是阈值）：把 `src/line/mod.rs` 还原成 HEAD 原样、
/// 其余文件保持不动后跑出来的 `(语料下标, 版心 em 倍数, 签名)`；
/// 签名 = 每行 `字符数/行宽毫点/badness`，行间空格。
/// 修复后在同一棵树上复跑，这九行必须逐字节相同——改它等于宣称断行换了算法（要 ADR-0012）。
///
/// # 2026-12-13 重 bless（T-044 标点挤压接线，有意的排版行为变更）
///
/// `#0` 含 `》，`、`#1` 含 `」。`（闭合类连续标点）→ 被压到 0.75em（未接线前是 2em，
/// 两个全角标点）。所以这两条语料的六档行宽/断点必须变；**#2 不含连续标点，九档一字未动**，
/// 这正是"变化只来自 T-044"的反证。逐档旧→新：
/// - (0,12): `13/126000 … 9/94500/172` → `14/126000 … 7/73500/1562`
/// - (0,20): `22/210000 … 20/210000` → `20/210000 … 22/208835/0`
/// - (0,40): `39/420000 … 41/409681/0` → `37/420000 … 43/417556/0`
/// - (1,12): `8/84000/800` → `8/70875/1808`（末行含 `」。`，窄 1.25em）
/// - (1,20): `18/189000/2` → `18/175875/12`（同上，窄 1.25em）
/// - (1,40): `19/199500/2700` → `19/186375/3209`（同上，窄 1.25em）
///
/// 与 2026-12-12 的 D-04 重 bless 同理：**断行算法没动，动的是标点度量**。
const CONTROL_GOLDEN: [(usize, i32, &str); 9] = [
    (
        0,
        12,
        "11/126000/0 11/126000/1 12/126000/0 12/126000/0 14/126000/0 13/126000/0 7/73500/1562",
    ),
    (0, 20, "19/210000/0 19/210000/0 20/210000/0 22/208835/0"),
    // 2026-12-12 重 bless（D-04 / T-22）：`41/409897/0` → `41/409681/0`，行宽 −216 毫点。
    // 这条语料里有 `《Matia文档》`，`Ma`/`at`/`ti` 三对 kern 生效 → 末行窄 0.216pt。
    // 字符数（41）与 badness（0）都没变：**断行算法没动，动的是字形度量**。
    // 2026-12-13 再 bless（T-044）：语料 #0 的 `》，` 被挤压，重排为两行。
    (0, 40, "37/420000/0 43/417556/0"),
    (
        1,
        12,
        "12/126000/0 12/126000/0 12/126000/0 12/126000/0 8/70875/1808",
    ),
    (1, 20, "19/210000/0 19/210000/0 18/175875/12"),
    (1, 40, "37/420000/0 19/186375/3209"),
    (
        2,
        12,
        "13/126000/0 12/126000/0 12/126000/0 11/126000/0 3/31500/583200",
    ),
    (2, 20, "20/210000/0 19/210000/0 12/126000/409"),
    (2, 40, "39/420000/0 12/126000/17561"),
];

fn font_bytes() -> Vec<u8> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    );
    std::fs::read(p).unwrap_or_else(|e| {
        panic!("需要样张字体 {p}（scripts/bootstrap.sh 或 tools/fetch-fonts.sh 会拉）：{e}")
    })
}

fn font<'a>(bytes: &'a [u8]) -> FontRef<'a> {
    FontRef::new(bytes).expect("字体解析失败")
}

/// A4 默认纸张，但版心宽 = `em_times × 正文字号`（窄版心把断点逼出来）。
fn setup_with_measure(em_times: i32) -> PageSetup {
    let mut setup = PageSetup::a4_default();
    let content = Length::from_milli(setup.body_size.milli() * em_times);
    setup.width = content + setup.margin + setup.margin;
    setup
}

/// 一行：字符序列 + 实现宽度 + badness。
#[derive(Debug)]
struct DumpLine {
    chars: Vec<char>,
    width: Length,
    badness: i64,
}

/// 一段文本排出来的行（跨页片段按块 id 合并成逻辑块）。
fn dump_lines(text: &str, setup: &PageSetup) -> Vec<Vec<DumpLine>> {
    let bytes = font_bytes();
    let f = font(&bytes);
    let res: LayoutResult = layout_blocks(&[(BlockKind::Paragraph, text.to_string())], &f, setup);
    let mut out: Vec<Vec<DumpLine>> = Vec::new();
    let mut ids: Vec<u32> = Vec::new();
    for page in &res.pages {
        for b in &page.blocks {
            if !ids.contains(&b.id.0) {
                ids.push(b.id.0);
                out.push(Vec::new());
            }
            let idx = ids.iter().position(|id| *id == b.id.0).unwrap_or(0);
            for l in &b.lines {
                let chars: Vec<char> = l.glyphs.iter().map(|g| g.ch).collect();
                if chars.is_empty() {
                    continue;
                }
                out[idx].push(DumpLine {
                    chars,
                    width: l.width,
                    badness: l.badness,
                });
            }
        }
    }
    out
}

/// 单块文本的行（通常只有一块）。
fn lines_of(text: &str, setup: &PageSetup) -> Vec<DumpLine> {
    let mut blocks = dump_lines(text, setup);
    assert!(
        blocks.len() <= 1,
        "夹具只放了一段，不该排出 {} 个块：{text:?}",
        blocks.len()
    );
    blocks.pop().unwrap_or_default()
}

/// 逐行签名（反例基线用）：`字符数/行宽毫点/badness`，行间空格。
fn signature(lines: &[DumpLine]) -> String {
    lines
        .iter()
        .map(|l| format!("{}/{}/{}", l.chars.len(), l.width.milli(), l.badness))
        .collect::<Vec<_>>()
        .join(" ")
}

/// 断言：非段首行不以行首禁则开头、非段末行不以行尾禁则结尾。
///
/// 豁免口径与 G6／proptest 一致：段首行与段末行是段落的物理边界，排版没有选择余地。
fn assert_kinsoku(tag: &str, lines: &[DumpLine]) {
    for (i, l) in lines.iter().enumerate() {
        let first = *l.chars.first().expect("行不为空");
        let last = *l.chars.last().expect("行不为空");
        if i > 0 {
            assert!(
                !is_head_forbidden(first),
                "{tag}：第 {i} 行以行首禁则字符 {first:?} 开头（{} 行）：{:?}",
                lines.len(),
                l.chars.iter().collect::<String>()
            );
        }
        if i + 1 < lines.len() {
            assert!(
                !is_tail_forbidden(last),
                "{tag}：第 {i} 行以行尾禁则字符 {last:?} 结尾（{} 行）：{:?}",
                lines.len(),
                l.chars.iter().collect::<String>()
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 1) 正例：带空白的文本不得把禁则字符顶到行首
// ---------------------------------------------------------------------------

#[test]
fn test_kinsoku_whitespace_never_starts_line() {
    // 1a) 字面复现句 × 各档版心（8–20em 扫一圈，绕到让断点落在「 ：」上的那一档）
    //
    // 版心宽到 19em 以上时整句一行排得下（几何事实，与禁则无关），所以"必须断开"
    // 只作为夹具自检按档位计数，核心断言 `assert_kinsoku` 一档不落。
    let mut multiline = 0usize;
    let mut measures = 0usize;
    for em_times in 8..=20 {
        measures += 1;
        let setup = setup_with_measure(em_times);
        let lines = lines_of(REPRO, &setup);
        if lines.len() > 1 {
            multiline += 1;
        }
        assert_kinsoku(&format!("复现句/{em_times}em"), &lines);
    }
    assert!(
        multiline * 2 > measures,
        "8–20em 里必须有多数档位把复现句断开（否则测的不是断点），实际 {multiline}/{measures}"
    );

    // 1b) A4 满宽 + 确定性长度扫描（修复前 k=36 撞出「行首 ：」）
    let setup = PageSetup::a4_default();
    for k in 0..=SWEEP_PREFIX.chars().count() * 4 {
        let mut text: String = SWEEP_PREFIX.chars().cycle().take(k).collect();
        text.push_str(" Matia ： 的话。");
        let lines = lines_of(&text, &setup);
        assert_kinsoku(&format!("A4 扫描 k={k}"), &lines);
    }
}

// ---------------------------------------------------------------------------
// 2) 反例（对照）：不含空白的文本，断行结果必须与修复前逐字节相同
// ---------------------------------------------------------------------------

#[test]
fn test_control_whitespace_free_layout_unchanged() {
    // 判据不变（九档逐字节相等），只是把"第一处不符就 panic"改成"收齐九档再报"：
    // 重 bless 时要一次看全，不要跑九次。诊断输出用 `--nocapture` 才打出来。
    let mut mismatched: Vec<String> = Vec::new();
    for (idx, em_times, golden) in CONTROL_GOLDEN {
        let text = CONTROL_TEXTS[idx];
        assert!(
            !text.chars().any(char::is_whitespace),
            "反例语料 #{idx} 必须不含空白（否则它测的就不是「无空白不受影响」）"
        );
        let setup = setup_with_measure(em_times);
        let lines = lines_of(text, &setup);
        let got = signature(&lines);
        println!("[control-golden] ({idx}, {em_times}, \"{got}\")");
        if got != golden {
            mismatched.push(format!(
                "  ({idx}, {em_times}, \"{got}\")   // 期望 \"{golden}\""
            ));
        }
        // 基线文本本身就是禁则合规的（断点处都有惩罚点），顺手把它也钉住
        assert_kinsoku(&format!("反例 #{idx}/{em_times}em"), &lines);
    }
    assert!(
        mismatched.is_empty(),
        "反例语料断行签名变了（{}/{} 档）。这些语料不含空白，所以变化只可能来自\
         **度量**：D-04（T-22）的 kern（拉丁词）或 T-044 的连续标点挤压（`》，`/`」。`）。\
         逐条核对后按下面这九行重 bless（并在 docs/dev/visual-baseline.md 记账）：\n{}",
        mismatched.len(),
        CONTROL_GOLDEN.len(),
        mismatched.join("\n")
    );
}

// ---------------------------------------------------------------------------
// 3) 边界：空白在段首/段尾、只有空白、空白夹在行尾禁则之后
// ---------------------------------------------------------------------------

#[test]
fn test_kinsoku_whitespace_edge_cases() {
    // 3a) 只有空白：不产出任何字形（不该 panic、也不该造出空行）
    //     注意：`layout_blocks` 会给"没有任何块的文档"留一张空页，这里断言的是**没有字形**。
    let bytes = font_bytes();
    let f = font(&bytes);
    let setup = PageSetup::a4_default();
    for text in ["   ", "\t\t", " \u{3000} ", "        \t   "] {
        let res = layout_blocks(&[(BlockKind::Paragraph, text.to_string())], &f, &setup);
        let blocks: usize = res.pages.iter().map(|p| p.blocks.len()).sum();
        let lines: usize = res
            .pages
            .iter()
            .map(|p| p.blocks.iter().map(|b| b.lines.len()).sum::<usize>())
            .sum();
        assert_eq!(res.glyph_count, 0, "纯空白文本 {text:?} 不该产出字形");
        assert_eq!(blocks, 0, "纯空白文本 {text:?} 不该产出块");
        assert_eq!(lines, 0, "纯空白文本 {text:?} 不该产出行");
    }

    // 3b) 空白在段首：段首的胶不得吞掉首字，且后续行的禁则照旧把关
    let lead = format!("   {REPRO}   ： 中文");
    let lines = lines_of(&lead, &setup_with_measure(9));
    assert!(lines.len() > 1, "9em 版心下必须断开：{:?}", lines.len());
    assert_eq!(
        lines[0].chars.first().copied(),
        Some('排'),
        "段首空白不得吞掉首字"
    );
    assert_kinsoku("空白在段首", &lines);

    // 3c) 空白在段尾：不得因为末尾的胶而多出一行，也不得改变末字
    let line = lines_of("排版引擎 Rust (engine) 与 Matia ： 的话。   ", &setup);
    assert_eq!(line.len(), 1, "短句加尾随空白仍是一行：{:?}", line.len());
    assert_eq!(
        line[0].chars.last().copied(),
        Some('。'),
        "末字不得被空白挤走"
    );
    assert_eq!(
        line[0].chars.len(),
        REPRO.chars().filter(|c| !c.is_whitespace()).count()
    );

    // 3d) 空白夹在行尾禁则之后：「（ 」后面不能断，否则行尾留下左括号
    for em_times in 8..=20 {
        let setup = setup_with_measure(em_times);
        let lines = lines_of(
            "排版引擎的断行层要在行末照顾两侧 中文 （ 括号里的话 ） 结束。",
            &setup,
        );
        assert_kinsoku(&format!("行尾禁则 + 空白/{em_times}em"), &lines);
    }

    // 3e) 空白本身仍然可断：合法空白处的项序列必须是 Glue → Box（不是惩罚点）
    //
    // 判定方式：看**最后一个 Box 之前那一项**（即空白后第一个字的紧邻项）。
    // 不能按"第一个 Glue"找——中文字符之间本来就插着零宽胶。
    let em = Length::from_milli(10_000);
    let avail = Length::from_milli(80_000);
    let mut measure = |_c: char| Some(em);
    let before_last_box = |items: &[Item]| -> Option<Item> {
        let at = items
            .iter()
            .rposition(|it| matches!(it, Item::Box { .. }))?;
        items.get(at.checked_sub(1)?).copied()
    };

    let (legal, _) = tokenize_items("中 文", em, avail, &mut measure);
    assert!(
        matches!(before_last_box(&legal), Some(Item::Glue { .. })),
        "合法空白（`中 文`）后必须紧跟 Box，空白处可断：{:?}",
        before_last_box(&legal)
    );

    // 禁则处才补惩罚点：空白 → 行首禁则
    let (head, _) = tokenize_items("中 ：", em, avail, &mut measure);
    assert!(
        matches!(
            before_last_box(&head),
            Some(Item::Penalty { cost, .. }) if cost >= INF_PENALTY
        ),
        "「空白 → 行首禁则」必须补禁止断点的惩罚：{:?}",
        before_last_box(&head)
    );

    // 空白 ← 行尾禁则（`（` 后面带空格）同样不得断
    let (tail, _) = tokenize_items("中（ 文", em, avail, &mut measure);
    assert!(
        matches!(
            before_last_box(&tail),
            Some(Item::Penalty { cost, .. }) if cost >= INF_PENALTY
        ),
        "「行尾禁则 ← 空白」必须补禁止断点的惩罚：{:?}",
        before_last_box(&tail)
    );
}
