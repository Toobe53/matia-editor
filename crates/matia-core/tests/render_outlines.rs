// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! T-005 印刷级 PDF 的验收：`/TrimBox` + `/Outlines` 书签树（B-09 / TD-19 / C-08b）。
//!
//! 四条判据（`docs/verify/render.verify.md` 的 M1-6 三条 + 工作拆分 T-005 的裁切框）：
//!
//! 1. **条目数 == 标题数**：沿 `/First`/`/Next` 遍历整棵树数出来的条目数必须 ==
//!    文档里标题块数（期望值来自测试构造的源语料，不是从 PDF 字节里反推）；
//! 2. **深度 == 层级**：`Heading1/2/3` → 父链长度 0/1/2，父子归属 == 文档顺序里
//!    最近的上一级标题；层级跳级（1→3）时挂到最近的更小层级下或根；
//! 3. **可点且标题正确**：每条 `/Dest` 的页对象号 == 该标题所在页的页对象；
//!    `/Title` 解码后逐条等于源标题；含非 ASCII 时必须 UTF-16BE + BOM `FEFF`；
//! 4. **裁切框**：每个页对象恰好 1 个 `/TrimBox`，值 == `PageSetup` 的宽高（pt）。
//!
//! **只断言真实 PDF 字节**：本文件自带一个按 `xref` 解析对象表的极简读器
//! （`render/registry.rs` 的旧教训：只数结构体数组的"书签断言"与产物无关）。
//! 读器按 xref 偏移切对象，不靠全文搜 `N 0 obj` —— 内容流是 Deflate 二进制，
//! 全文搜会把流里恰好出现的 `obj`/`endobj` 字节当成对象边界。
//!
//! 期望值全部来自**测试自己构造的源文本**或**排版结果 `LayoutResult`**：
//! - 标题文本 == 源语料里的标题字符串（本文件的语料刻意不含空白、不含 `fi`/`fl`
//!   连字，见实现侧"从字形反推标题"的两条已知限制）；
//! - 所在页 == 排版结果里该标题块首次出现的页下标。
//!
//! ## 负控制（判据"能红"才有效）
//!
//! - 条目数：把同一份语料的所有标题换成 `Paragraph` 后导出，必须**没有**
//!   `/Outlines`、没有 `/PageMode`（"空壳字典"不算通过）；
//! - 嵌套：把第二章从 `Heading1` 降成 `Heading2` 后，它的书签必须挂到第一章下
//!   （最近的上一级），树的最大深度不变；
//! - `/Dest`：语料跨 ≥2 页，且断言"至少落在 2 个不同页对象"——若实现恒指第 1 页，
//!   逐条页对象相等会红。

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::{BTreeMap, BTreeSet};

use matia_core::geom::Length;
use matia_core::layout::{layout_blocks, BlockKind, LayoutResult, PageSetup};
use skrifa::FontRef;

// ---------------------------------------------------------------------------
// 夹具
// ---------------------------------------------------------------------------

fn font_bytes() -> Vec<u8> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
    );
    std::fs::read(p).expect("样张字体缺失：先跑 scripts/bootstrap.sh")
}

/// 真实排版 + 真实导出。返回排版结果（期望值的来源之一）与 PDF 字节。
fn render(blocks: &[(BlockKind, String)], setup: &PageSetup) -> (LayoutResult, Vec<u8>) {
    let bytes = font_bytes();
    let font = FontRef::new(&bytes).expect("字体解析");
    let res = layout_blocks(blocks, &font, setup);
    let pdf = matia_core::render::pdf::layout_to_pdf(&res, &font);
    (res, pdf)
}

/// 标题块构造：`level` 1/2/3 → `Heading1/2/3`。
fn heading(level: u8, text: &str) -> (BlockKind, String) {
    let kind = match level {
        1 => BlockKind::Heading1,
        2 => BlockKind::Heading2,
        3 => BlockKind::Heading3,
        other => panic!("标题层级只有 1..=3，得到 {other}"),
    };
    (kind, text.to_string())
}

fn para(text: &str) -> (BlockKind, String) {
    (BlockKind::Paragraph, text.to_string())
}

/// 撑开页面用的正文填充（纯中文：每字一个簇，不影响标题文本重建）。
fn filler() -> String {
    "正文填充内容用于撑开页面。".repeat(8)
}

/// 跨页语料的页面设置：90mm 高 → 版心 40mm，标题+正文很快就会翻页。
///
/// 不用 A4 是因为 Dest 判据要求"页数 ≥ 2"；把页高改小是**排版输入**的一部分，
/// 不是放宽断言（`/TrimBox` 测试反过来会钉住"尺寸变了框要跟着变"）。
fn short_page_setup() -> PageSetup {
    let mut setup = PageSetup::a4_default();
    setup.height = Length::from_mm(90);
    setup
}

/// 层级 1/2/3 各 ≥2 个的合成语料（嵌套判据要求）。
fn nesting_corpus() -> Vec<(BlockKind, String)> {
    vec![
        heading(1, "第一章总论"),
        heading(2, "第一节概述"),
        heading(3, "第一小节细节"),
        heading(3, "第二小节细节"),
        heading(2, "第二节方法"),
        heading(3, "第三小节细节"),
        heading(1, "第二章应用"),
        heading(2, "第三节案例"),
        heading(3, "第四小节细节"),
        para("正文段落，用来让标题之间有正文。"),
    ]
}

/// 跨页语料：三级标题各一个 + 一段 ASCII 标题（验 `(...)` 字面串形态）。
fn dest_corpus() -> Vec<(BlockKind, String)> {
    vec![
        heading(1, "第一章总论"),
        para(&filler()),
        heading(2, "第一节概述"),
        para(&filler()),
        heading(3, "Preface"),
        para(&filler()),
    ]
}

/// 从源语料里按文档顺序取标题文本（**含排版期标题编号**，T-072 / D-21）。
///
/// `layout_blocks` 默认给标题加 `编号 + 全角空格 U+3000`（`1` / `1.1` / `1.1.1`），
/// 书签 `/Title` 来自块文本（T-073），所以期望值必须自己按同一编号规则独立复算：
/// 层级计数、更深层归零——与 `layout::numbering` 的标题分支同一套规格。
fn source_headings(blocks: &[(BlockKind, String)]) -> Vec<String> {
    let mut counts = [0u32; 3];
    blocks
        .iter()
        .filter_map(|(kind, text)| {
            let level = kind.heading_level()?;
            let slot = usize::from(level - 1);
            if let Some(counter) = counts.get_mut(slot) {
                *counter = counter.saturating_add(1);
            }
            for deeper in counts.iter_mut().skip(slot.saturating_add(1)) {
                *deeper = 0;
            }
            let end = slot.saturating_add(1).min(counts.len());
            let label = counts[..end]
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(".");
            Some(format!("{label}\u{3000}{text}"))
        })
        .collect()
}

/// 从源语料里按文档顺序取标题层级。
fn source_levels(blocks: &[(BlockKind, String)]) -> Vec<u8> {
    blocks
        .iter()
        .filter_map(|(kind, _)| kind.heading_level())
        .collect()
}

// ---------------------------------------------------------------------------
// 极简 PDF 读器：xref → 对象表 → 书签树 / 页对象
// ---------------------------------------------------------------------------

fn find_last(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if hay.len() < needle.len() {
        return None;
    }
    (0..=hay.len() - needle.len())
        .rev()
        .find(|&i| hay[i..i + needle.len()] == *needle)
}

fn find_from(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if hay.len() < needle.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| hay[i..i + needle.len()] == *needle)
}

fn skip_spaces(bytes: &[u8], mut i: usize) -> usize {
    while matches!(bytes.get(i), Some(b' ' | b'\n' | b'\r' | b'\t')) {
        i += 1;
    }
    i
}

fn parse_digits(bytes: &[u8], mut i: usize) -> (usize, usize) {
    let mut value = 0usize;
    let mut any = false;
    while let Some(&c) = bytes.get(i) {
        if !c.is_ascii_digit() {
            break;
        }
        value = value * 10 + usize::from(c - b'0');
        i += 1;
        any = true;
    }
    assert!(any, "这里必须是一个十进制数");
    (value, i)
}

/// 按 `startxref` 找到的备份 xref 表，把每个对象正文切出来（对象号 → 正文）。
fn pdf_objects(pdf: &[u8]) -> BTreeMap<u32, String> {
    let sx = find_last(pdf, b"startxref").expect("PDF 必须有 startxref");
    let (xref_off, _) = parse_digits(pdf, skip_spaces(pdf, sx + b"startxref".len()));
    assert!(
        xref_off > 0 && xref_off < pdf.len(),
        "startxref 偏移必须落在文件内"
    );
    let mut p = xref_off;
    assert_eq!(&pdf[p..p + 5], b"xref\n", "startxref 必须指向 xref 表");
    p += 5;
    let (first_no, q) = parse_digits(pdf, p);
    assert_eq!(first_no, 0, "xref 子段必须从 0 开始");
    let (count, q) = parse_digits(pdf, skip_spaces(pdf, q));
    p = q;
    assert_eq!(pdf.get(p), Some(&b'\n'), "xref 头部必须以换行结束");
    p += 1;
    let mut objs = BTreeMap::new();
    // 每条 xref 记录固定 20 字节：`%010d %05d n \n`（见 pdf.rs::ObjTable::finish）。
    for k in 1..count {
        // 第 k 个对象的 xref 记录在 entries 区第 k 条（第 0 条是空闲链表头）。
        let (obj_off, _) = parse_digits(pdf, p + k * 20);
        let (num, q) = parse_digits(pdf, obj_off);
        assert_eq!(num, k, "xref 第 {k} 项必须指向对象 {k}");
        let mut q = skip_spaces(pdf, q);
        assert_eq!(&pdf[q..q + 5], b"0 obj", "对象头必须是 `N 0 obj`");
        q += 5;
        assert_eq!(pdf.get(q), Some(&b'\n'), "对象头必须以换行结束");
        let body_start = q + 1;
        let body_end = find_from(pdf, b"\nendobj", body_start).expect("对象必须以 endobj 结束");
        let body = String::from_utf8_lossy(&pdf[body_start..body_end]).into_owned();
        objs.insert(k as u32, body);
    }
    objs
}

/// 页对象（按对象号升序 == 页序；`ObjTable::obj` 的追加顺序就是排版页序）。
fn page_objects(objs: &BTreeMap<u32, String>) -> Vec<(u32, String)> {
    objs.iter()
        .filter(|(_, body)| body.contains("/Type /Page "))
        .map(|(&no, body)| (no, body.clone()))
        .collect()
}

/// 从字典正文里取 `/Key <n> 0 R` 的 n。
fn ref_of(body: &str, key: &str) -> Option<u32> {
    let pat = format!("/{key} ");
    let i = body.find(&pat)?;
    let rest = body.get(i + pat.len()..)?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// 从字典正文里取 `/Count <整数>`（PDF 允许负数表示折叠）。
fn count_of(body: &str) -> Option<i64> {
    let i = body.find("/Count ")?;
    let rest = body.get(i + "/Count ".len()..)?;
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits.parse().ok()
}

/// 从字典正文里取 `/Dest [<page> 0 R ...]` 的页对象号。
fn dest_page_of(body: &str) -> Option<u32> {
    let i = body.find("/Dest [")?;
    let rest = body.get(i + "/Dest [".len()..)?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// 取 `/Title` 的**原始 PDF 字符串**（`(...)` 与 `<...>` 原样返回，供编码形态断言）。
fn raw_title(body: &str) -> Option<&str> {
    let i = body.find("/Title ")?;
    let rest = body.get(i + "/Title ".len()..)?;
    match rest.chars().next()? {
        '(' => {
            let mut depth = 0usize;
            let mut escaped = false;
            for (j, c) in rest.char_indices() {
                if escaped {
                    escaped = false;
                    continue;
                }
                match c {
                    '\\' => escaped = true,
                    '(' => depth += 1,
                    ')' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            return rest.get(..=j);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        '<' => {
            let end = rest.find('>')?;
            rest.get(..=end)
        }
        _ => None,
    }
}

/// 解码 PDF 字符串：ASCII 字面串 `(...)` 或 UTF-16BE 十六进制串 `<FEFF....>`。
fn decode_pdf_string(raw: &str) -> String {
    if let Some(hex) = raw.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        let mut units: Vec<u16> = Vec::new();
        for chunk in hex.as_bytes().chunks(4) {
            let part = std::str::from_utf8(chunk).expect("hex 串必须是 ASCII");
            units.push(u16::from_str_radix(part, 16).expect("4 位十六进制"));
        }
        // UTF-16BE 字符串以 BOM FEFF 开头（PDF 32000-1 §7.9.2.2）。
        if units.first() == Some(&0xFEFF) {
            units.remove(0);
        }
        return String::from_utf16_lossy(&units);
    }
    let inner = raw
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .expect("PDF 字符串只有 (...) 与 <...> 两种形态");
    let mut out = String::new();
    let mut it = inner.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            if let Some(next) = it.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// 一个解析出来的书签。
struct Bookmark {
    /// 对象号（`/Parent` 链寻址用）
    no: u32,
    /// 解码后的标题
    title: String,
    /// `/Title` 的原始 PDF 串（断言 UTF-16BE / 字面串形态）
    raw_title: String,
    /// `/Dest` 指向的页对象号
    page: u32,
    /// 父链深度（顶层 == 0）
    depth: usize,
    /// `/Parent` 指向的对象号（顶层条目的父 == `/Outlines` 根）
    parent: u32,
    /// `/Count`（无后代时 PDF 里不写 → `None`）
    count: Option<i64>,
}

/// 解析后的整棵书签树。
struct Outline {
    /// 深度优先、文档顺序的条目
    items: Vec<Bookmark>,
    /// `/Outlines` 根对象号
    root_no: u32,
    /// 根 `/Count`
    root_count: i64,
}

impl Outline {
    fn parse(pdf: &[u8]) -> Self {
        let objs = pdf_objects(pdf);
        let root_no = objs
            .values()
            .find(|body| body.contains("/Type /Catalog"))
            .and_then(|body| ref_of(body, "Outlines"))
            .expect("有标题时 /Catalog 必须挂 /Outlines");
        let root = objs.get(&root_no).expect("/Outlines 根对象必须存在");
        assert!(
            root.contains("/Type /Outlines"),
            "/Outlines 根必须是 /Type /Outlines 字典：{root}"
        );
        let first = ref_of(root, "First").expect("有标题时根必须有 /First");
        let mut items = Vec::new();
        Self::walk(&objs, first, 0, &mut items);
        let root_count = count_of(root).expect("/Outlines 根必须有 /Count");
        assert_eq!(
            count_of(root).map(i64::abs),
            Some(items.len() as i64),
            "根 /Count 的绝对值必须等于遍历出的条目数（全展开时为正的总数）"
        );
        Outline {
            items,
            root_no,
            root_count,
        }
    }

    fn walk(objs: &BTreeMap<u32, String>, first: u32, depth: usize, out: &mut Vec<Bookmark>) {
        let mut cur = Some(first);
        while let Some(no) = cur {
            let body = objs.get(&no).expect("书签对象必须存在");
            let parent = ref_of(body, "Parent").expect("书签必须有 /Parent");
            let raw = raw_title(body).expect("书签必须有 /Title");
            let page = dest_page_of(body).expect("书签必须有 /Dest 页引用");
            out.push(Bookmark {
                no,
                title: decode_pdf_string(raw),
                raw_title: raw.to_string(),
                page,
                depth,
                parent,
                count: count_of(body),
            });
            if let Some(child) = ref_of(body, "First") {
                Self::walk(objs, child, depth + 1, out);
            }
            cur = ref_of(body, "Next");
        }
    }

    /// 某个条目在**文档顺序**里最近一个层级更小的祖先（顶层返回 `None`）。
    ///
    /// 直接从 PDF 的 `/Parent` 链走，不读本测试的期望值——这才是"父子归属正确"。
    fn parent_of(&self, item: &Bookmark) -> Option<&Bookmark> {
        if item.parent == self.root_no {
            return None;
        }
        self.items.iter().find(|b| b.no == item.parent)
    }

    /// 父链长度（顶层 0）。
    fn chain_len(&self, item: &Bookmark) -> usize {
        let mut len = 0;
        let mut cur = item;
        // 最多走树深（条目数）步：防 /Parent 成环时死循环。
        for _ in 0..=self.items.len() {
            match self.parent_of(cur) {
                Some(p) => {
                    len += 1;
                    cur = p;
                }
                None => return len,
            }
        }
        panic!("书签 /Parent 链成环");
    }
}

// ---------------------------------------------------------------------------
// 判据 1：条目数 == 标题数（+ 内容等式 + 负控制）
// ---------------------------------------------------------------------------

#[test]
fn test_pdf_outlines_count_matches_headings() {
    let blocks = nesting_corpus();
    let want_titles = source_headings(&blocks);
    assert!(
        want_titles.len() >= 5,
        "语料必须有多级标题才能验条目数（得到 {}）",
        want_titles.len()
    );

    let (_res, pdf) = render(&blocks, &PageSetup::a4_default());
    let outline = Outline::parse(&pdf);

    // 条目数：遍历 `/First`→`/Next` 数出来的，不是数结构体数组。
    assert_eq!(
        outline.items.len(),
        want_titles.len(),
        "书签条目数必须等于 Heading 块数（{} vs {}）",
        outline.items.len(),
        want_titles.len()
    );
    // 内容等式：标题逐条相等且顺序一致（只数数量挡不住"张冠李戴"）。
    let got_titles: Vec<String> = outline.items.iter().map(|b| b.title.clone()).collect();
    assert_eq!(
        got_titles, want_titles,
        "书签标题必须逐条等于源标题（顺序一致）"
    );
    // 根 /Count 与遍历结果一致（全展开 → 正数，等于所有层级的可见条目总数）。
    assert_eq!(
        outline.root_count,
        outline.items.len() as i64,
        "根 /Count 必须等于全部条目数（PDF 32000-1 表 152：所有层级可见项总数）"
    );

    // `/Count` 一致性：全展开时每个有后代的条目 /Count == 它的全部后代数。
    for (i, item) in outline.items.iter().enumerate() {
        let want = outline.items[i + 1..]
            .iter()
            .take_while(|b| b.depth > item.depth)
            .count();
        if want == 0 {
            assert!(
                item.count.is_none(),
                "第 {i} 条（{}）没有后代时不得写 /Count",
                item.title
            );
        } else {
            assert_eq!(
                item.count,
                Some(want as i64),
                "第 {i} 条（{}）的 /Count 必须等于其后代数",
                item.title
            );
        }
    }

    // `/Catalog` 必须打开书签面板（否则"有书签"用户也看不到）。
    let text = String::from_utf8_lossy(&pdf);
    assert!(
        text.contains("/PageMode /UseOutlines"),
        "有标题时 /Catalog 必须带 /PageMode /UseOutlines"
    );

    // ---- 负控制：全部标题降为 Paragraph → 不得留空壳 ----
    let no_headings: Vec<(BlockKind, String)> =
        blocks.iter().map(|(_, text)| para(text.as_str())).collect();
    let (_res, pdf) = render(&no_headings, &PageSetup::a4_default());
    let text = String::from_utf8_lossy(&pdf);
    assert!(
        !text.contains("/Outlines"),
        "没有标题时不得写 /Outlines（空壳字典不算通过）"
    );
    assert!(
        !text.contains("/PageMode"),
        "没有标题时不得写 /PageMode（书签面板没有内容可开）"
    );
}

// ---------------------------------------------------------------------------
// 判据 2：树深度 == 标题层级（+ 父子归属 + 负控制）
// ---------------------------------------------------------------------------

#[test]
fn test_pdf_outlines_nesting_matches_heading_levels() {
    let blocks = nesting_corpus();
    let levels = source_levels(&blocks);
    assert!(levels.len() >= 6, "语料必须覆盖多层标题");
    assert!(
        levels.iter().filter(|&&l| l == 1).count() >= 2
            && levels.iter().filter(|&&l| l == 2).count() >= 2
            && levels.iter().filter(|&&l| l == 3).count() >= 2,
        "1/2/3 级标题各至少 2 个才能验父子归属（levels={levels:?}）"
    );

    let (_res, pdf) = render(&blocks, &PageSetup::a4_default());
    let outline = Outline::parse(&pdf);

    // 深度序列 == level-1（逐条相等，不是"最大值对"）。
    let got_depths: Vec<usize> = outline.items.iter().map(|b| b.depth).collect();
    let want_depths: Vec<usize> = levels.iter().map(|&l| usize::from(l) - 1).collect();
    assert_eq!(
        got_depths, want_depths,
        "书签深度序列必须逐条 == 源标题的 level-1"
    );

    // 父链长度 == level-1。
    for (i, item) in outline.items.iter().enumerate() {
        assert_eq!(
            outline.chain_len(item),
            usize::from(levels[i]) - 1,
            "第 {i} 条（{}）的 /Parent 链长度必须 == level-1",
            item.title
        );
    }

    // 父子归属 == 文档顺序里最近的上一级标题（章→节→小节）。
    let mut stack: Vec<(u8, String)> = Vec::new();
    for (i, item) in outline.items.iter().enumerate() {
        let level = levels[i];
        while stack.last().is_some_and(|(l, _)| *l >= level) {
            stack.pop();
        }
        let want_parent = stack.last().map(|(_, title)| title.clone());
        let got_parent = outline.parent_of(item).map(|b| b.title.clone());
        assert_eq!(
            got_parent, want_parent,
            "第 {i} 条（{}）的父必须是文档顺序里最近的上一级标题",
            item.title
        );
        stack.push((level, item.title.clone()));
    }

    // 最大深度 == 最大层级 - 1。
    let max_level = levels.iter().copied().max().expect("语料必须有标题");
    let max_depth = outline
        .items
        .iter()
        .map(|b| b.depth)
        .max()
        .expect("必须有条目");
    assert_eq!(
        max_depth,
        usize::from(max_level) - 1,
        "树的最大深度必须 == 最大标题层级 - 1"
    );

    // ---- 负控制：第二章从一级降为二级 → 必须挂到第一章下，整体最大深度不变 ----
    let demoted: Vec<(BlockKind, String)> = blocks
        .iter()
        .map(|(kind, text)| {
            if text == "第二章应用" {
                heading(2, text)
            } else {
                (*kind, text.clone())
            }
        })
        .collect();
    let (_res, pdf) = render(&demoted, &PageSetup::a4_default());
    let outline = Outline::parse(&pdf);
    // T-072 起标题带编号：降级后第二章变成 `1.3　第二章应用`（层级计数变了），
    // 所以按"以原标题结尾"找，不写死编号字面量。
    let demoted_item = outline
        .items
        .iter()
        .find(|b| b.title.ends_with("第二章应用"))
        .expect("降级后的标题仍必须是书签");
    assert_eq!(
        demoted_item.depth, 1,
        "降为 Heading2 的章必须挂到上一章下（深度 1）"
    );
    let parent = outline.parent_of(demoted_item).expect("降级后的章必须有父");
    assert!(
        parent.title.ends_with("第一章总论"),
        "降级后的章必须挂到文档顺序里最近的上一级标题（第一章）下（实得 {}）",
        parent.title
    );
    let max_depth_after = outline
        .items
        .iter()
        .map(|b| b.depth)
        .max()
        .expect("必须有条目");
    assert_eq!(
        max_depth_after,
        usize::from(max_level) - 1,
        "只降级一个章标题不得改变整棵树的深度"
    );
}

// ---------------------------------------------------------------------------
// 判据 3：/Dest 指对页 + /Title 逐条正确（+ UTF-16BE 形态 + 负控制）
// ---------------------------------------------------------------------------

#[test]
fn test_pdf_outlines_dest_and_title_match_heading() {
    let setup = short_page_setup();
    let blocks = dest_corpus();
    let want_titles = source_headings(&blocks);
    let (res, pdf) = render(&blocks, &setup);

    assert!(
        res.pages.len() >= 2,
        "语料必须排出 ≥2 页才能验『/Dest 指对页』（得到 {} 页）",
        res.pages.len()
    );

    let objs = pdf_objects(&pdf);
    let pages = page_objects(&objs);
    assert_eq!(pages.len(), res.pages.len(), "PDF 页对象数必须等于排版页数");

    let outline = Outline::parse(&pdf);
    assert_eq!(
        outline.items.len(),
        want_titles.len(),
        "书签条目数必须等于 Heading 块数"
    );

    // 期望页号：来自**排版结果**（标题块首次出现的页下标）。
    let mut want_pages: Vec<usize> = Vec::new();
    for (page_idx, page) in res.pages.iter().enumerate() {
        let mut heading_count = 0usize;
        for block in &page.blocks {
            if block.kind.heading_level().is_some() {
                heading_count += 1;
            }
        }
        want_pages.extend(std::iter::repeat_n(page_idx, heading_count));
    }
    assert_eq!(
        want_pages.len(),
        want_titles.len(),
        "排版结果里的标题块数必须与源语料一致"
    );

    // 逐条：/Dest 的页对象号 == 该标题所在页的页对象号（不是"有 /Dest"就算）。
    for (i, item) in outline.items.iter().enumerate() {
        let want_page_obj = pages[want_pages[i]].0;
        assert_eq!(
            item.page, want_page_obj,
            "第 {i} 条（{}）的 /Dest 必须指向它所在页的对象 {want_page_obj}（实际 {}）",
            item.title, item.page
        );
    }

    // 负控制的"能点"半边：标题确实跨页，否则"恒指第 1 页"这条断言验不出来。
    let distinct_pages: BTreeSet<u32> = outline.items.iter().map(|b| b.page).collect();
    assert!(
        distinct_pages.len() >= 2,
        "语料的标题必须落在 ≥2 个不同页对象上，否则验不出『点错页』"
    );

    // /Title 逐条相等（0 处差异，不是 contains）+ 编码形态。
    let got_titles: Vec<String> = outline.items.iter().map(|b| b.title.clone()).collect();
    assert_eq!(
        got_titles, want_titles,
        "书签 /Title 解码后必须逐条等于源标题"
    );
    for (i, item) in outline.items.iter().enumerate() {
        if want_titles[i].is_ascii() {
            assert!(
                item.raw_title.starts_with('(') && item.raw_title.ends_with(')'),
                "纯 ASCII 标题 {} 必须写成字面串 (...)，实际 {}",
                want_titles[i],
                item.raw_title
            );
        } else {
            assert!(
                item.raw_title.starts_with("<FEFF"),
                "非 ASCII 标题 {} 必须是 UTF-16BE + BOM <FEFF...>，实际 {}",
                want_titles[i],
                item.raw_title
            );
            // 逐字符可解码（BOM 之后是合法 UTF-16）。
            assert_eq!(
                item.title, want_titles[i],
                "UTF-16BE 解码结果必须等于源标题"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 判据 4：每页恰好一个 /TrimBox，值 == 页面尺寸
// ---------------------------------------------------------------------------

#[test]
fn test_pdf_page_has_trimbox() {
    let blocks = vec![heading(1, "第一章总论"), para("页面几何与裁切框测试。")];
    let (res, pdf) = render(&blocks, &PageSetup::a4_default());
    let w = res.setup.width.to_pt_f64();
    let h = res.setup.height.to_pt_f64();
    let want = format!("/TrimBox [0 0 {w:.3} {h:.3}]");

    let objs = pdf_objects(&pdf);
    let pages = page_objects(&objs);
    assert_eq!(pages.len(), res.pages.len(), "PDF 页对象数必须等于排版页数");
    for (no, body) in &pages {
        assert_eq!(
            body.matches("/TrimBox").count(),
            1,
            "页对象 {no} 必须恰好 1 个 /TrimBox"
        );
        assert!(
            body.contains(&want),
            "页对象 {no} 的 /TrimBox 必须等于页面尺寸（{want}）"
        );
    }
    // 全文计数 == 页数（不是"至少一个"）。
    let text = String::from_utf8_lossy(&pdf);
    assert_eq!(
        text.matches("/TrimBox").count(),
        res.pages.len(),
        "每页 1 个 /TrimBox：全文出现次数必须等于页数"
    );

    // 负控制：换一个非 A4 页面尺寸 → TrimBox 必须跟着变（不是写死的常量）。
    let mut setup = PageSetup::a4_default();
    setup.width = Length::from_mm(180);
    setup.height = Length::from_mm(240);
    let (res2, pdf2) = render(&blocks, &setup);
    let w2 = res2.setup.width.to_pt_f64();
    let h2 = res2.setup.height.to_pt_f64();
    let text2 = String::from_utf8_lossy(&pdf2);
    assert!(
        text2.contains(&format!("/TrimBox [0 0 {w2:.3} {h2:.3}]")),
        "180x240mm 页面的 /TrimBox 必须等于 {w2:.3}x{h2:.3}pt"
    );
    assert!(
        !text2.contains(&want),
        "页面尺寸变了 /TrimBox 不得还是 A4 的值（{want}）"
    );
}
