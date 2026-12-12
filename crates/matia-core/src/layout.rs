// SPDX-License-Identifier: Apache-2.0
//! 布局：语义树 → 页面（行 + 字形位置）。
//!
//! 这是"一份文件多种输出"的同源点：PDF/HTML/SVG 都只消费 `LayoutResult`。
//! 本模块禁止 f32/f64 参与长度计算（ADR-0002），仅在接字体度量时用 f32 并立刻量化。
#![deny(missing_docs)]

use crate::doc::Tree;
use crate::geom::Length;
use crate::line::kp::{self, Item};
use crate::line::Token;
use crate::page::Grid;
use skrifa::{FontRef, GlyphId};

/// 页面设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct PageSetup {
    /// 页宽
    pub width: Length,
    /// 页高
    pub height: Length,
    /// 页边距（四边相同，骨架简化）
    pub margin: Length,
    /// 正文字号
    pub body_size: Length,
    /// 标题字号
    pub heading_size: Length,
    /// 行距千分比（1500 = 1.5 倍）
    pub line_height_permille: i32,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self::a4_default()
    }
}

impl PageSetup {
    /// 校验：参数非法时返回 MT-2002/5001，而不是产出空白页。
    pub fn validate(&self) -> crate::error::Result<()> {
        use crate::error::{Code, MatiaError};
        if self.margin.milli().saturating_mul(2) >= self.width.milli() {
            return Err(MatiaError::new(
                Code::LayoutPageTooShort,
                "margin*2 >= width",
            ));
        }
        if self.margin.milli().saturating_mul(2) >= self.height.milli() {
            return Err(MatiaError::new(
                Code::LayoutPageTooShort,
                "margin*2 >= height",
            ));
        }
        if !(100..=10_000).contains(&self.line_height_permille) {
            return Err(MatiaError::new(
                Code::InternalInvariant,
                "line_height_permille 必须在 100..=10000",
            ));
        }
        if self.body_size.milli() <= 0 {
            return Err(MatiaError::new(
                Code::InternalInvariant,
                "body_size 必须 > 0",
            ));
        }
        Ok(())
    }

    /// A4 竖版，25mm 边距，正文 10.5pt，标题 18pt，行距 1.5。
    pub fn a4_default() -> Self {
        Self {
            width: Length::from_mm(210),
            height: Length::from_mm(297),
            margin: Length::from_mm(25),
            body_size: Length::from_milli(10_500),
            heading_size: Length::from_milli(18_000),
            line_height_permille: 1500,
        }
    }
    /// 演示版 16:9 预设（docs/dev/dual-layout.md）
    pub fn slide_16x9() -> Self {
        Self {
            // 13.333×7.5 in = 960×540 pt（精确值，不用 mm 近似）
            width: Length::from_milli(960_000),
            height: Length::from_milli(540_000),
            margin: Length::from_mm(40),
            body_size: Length::from_milli(24_000),
            heading_size: Length::from_milli(40_000),
            line_height_permille: 1400,
        }
    }

    /// 版心宽度
    pub fn content_width(&self) -> Length {
        let w = self.width - self.margin - self.margin;
        if w.milli() < 0 {
            Length::ZERO // 正常路径已被 validate() 拦住
        } else {
            w
        }
    }
    /// 版心高度
    pub fn content_height(&self) -> Length {
        let h = self.height - self.margin - self.margin;
        if h.milli() < 0 {
            Length::ZERO
        } else {
            h
        }
    }
    /// 某一字号的正文行高
    pub fn line_height(&self, size: Length) -> Length {
        Length::from_em_per_mille(size, self.line_height_permille)
    }
}

/// 块类型（决定字号与段后距）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    /// 一级标题
    Heading1,
    /// 正文段落
    Paragraph,
}

/// 一个已定位的字形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphBox {
    /// 字形 ID
    pub gid: GlyphId,
    /// 该字形对应的原始字符（文本层用，避免事后反查 cmap 时撞车）
    pub ch: char,
    /// 相对版心左边缘的 x
    pub x: Length,
    /// 基线 y（距版心顶部向下）
    pub baseline: Length,
    /// 步进
    pub advance: Length,
    /// 字号
    pub size: Length,
}

/// 一行：字形序列（已定位）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// 字形
    pub glyphs: Vec<GlyphBox>,
    /// 基线 y
    pub baseline: Length,
    /// 该行**实现宽度**（两端对齐后含胶的伸缩；末行为自然宽）。
    ///
    /// 它与 `glyphs` 的 x 位置同源（同一个伸缩比、同一个定点口径），
    /// 因此 G6 用它量"行宽误差"，不会被"自己报一个好数字"骗过。
    pub width: Length,
    /// 该行 badness（来自 KP）
    pub badness: i64,
}

/// 文档内**全局稳定**的块标识：书版与演示版同一块同 id（动效按此寻址）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockId(pub u32);

/// 一个块（标题或段落）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// 稳定 id（= 块在文档中的序号，跨版式一致）
    pub id: BlockId,
    /// 跨页片段号（0 起）；同一块被拆到多页时递增，`(id, fragment)` 唯一
    pub fragment: u16,
    /// 类型
    pub kind: BlockKind,
    /// 行
    pub lines: Vec<Line>,
    /// 块在页面内的顶部 y
    pub top: Length,
}

/// 演示版排版：**一块一屏**（`docs/dev/dual-layout.md` §3）。
///
/// 每个块独立排入一屏；块高于版心时按行拆分到连续多屏（唯一例外）。
pub fn layout_slides(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> LayoutResult {
    let mut pages = Vec::with_capacity(blocks.len());
    let mut glyph_count = 0usize;
    let mut offset = 0u32;
    for b in blocks {
        // 逐块单独排版：一个块 = 一个 Page（超高块会自然分成多页）
        // id_offset 保证跨版式同一块同 id（动效按 id 寻址）
        let one = layout_blocks_at(std::slice::from_ref(b), font, setup, offset);
        glyph_count += one.glyph_count;
        offset += one
            .pages
            .iter()
            .map(|p| p.blocks.len() as u32)
            .max()
            .unwrap_or(1);
        pages.extend(one.pages);
    }
    LayoutResult {
        setup: *setup,
        pages,
        glyph_count,
    }
}

/// **坐标契约（docs/dev/coordinate-contract.md）**
///
/// 把排版坐标（版心左上、y 向下）换算成页面坐标（纸张左上、y 向下、单位 pt）。
/// **渲染器只允许通过这里取坐标**，禁止自己写 `h - y`。
pub fn page_point(res: &LayoutResult, x: Length, baseline: Length) -> (f64, f64) {
    let m = res.setup.margin.to_pt_f64();
    (m + x.to_pt_f64(), m + baseline.to_pt_f64())
}

/// 一页。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// 块
    pub blocks: Vec<Block>,
    /// 本页的基线网格：页内所有 `Line::baseline` 都落在它上面（T3）
    pub grid: Grid,
}

/// 布局结果：所有输出的唯一素材（ADR-0011 第 1 层）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutResult {
    /// 页面设置
    pub setup: PageSetup,
    /// 页
    pub pages: Vec<Page>,
    /// 字形总数（用于快速冒烟比较）
    pub glyph_count: usize,
}

/// 纯文本 → 段落序列（`# ` 开头为标题，空行分段）。spike 用入口。
pub fn paragraphs_from_text(text: &str) -> Vec<(BlockKind, String)> {
    let mut out = Vec::new();
    for para in text.split("\n\n") {
        let t = para.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = t.strip_prefix("# ") {
            out.push((BlockKind::Heading1, rest.trim().to_string()));
        } else {
            out.push((BlockKind::Paragraph, t.replace('\n', " ")));
        }
    }
    out
}

/// 从语义树里抽出"段落文本"序列。
fn paragraphs(tree: &Tree) -> Vec<(BlockKind, String)> {
    let mut out = Vec::new();
    for (i, n) in tree.nodes.iter().enumerate() {
        let kind = match n.kind.as_str() {
            "Heading" => BlockKind::Heading1,
            "Paragraph" | "Exercise" | "Text" => BlockKind::Paragraph,
            _ => continue,
        };
        // 直接文本，或聚合子节点的 text（v3 起节点自带 text）
        let mut text = n.text.clone();
        if text.is_empty() {
            for c in &tree.nodes {
                if c.parent == Some(i) && !c.text.is_empty() {
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(&c.text);
                }
            }
        }
        if text.is_empty() {
            continue; // 空节点不入排版（PRD §7.1：空章节不产生空行）
        }
        out.push((kind, text));
    }
    out
}

/// 执行布局。
pub fn layout(tree: &Tree, font: &FontRef<'_>, setup: &PageSetup) -> LayoutResult {
    layout_blocks(&paragraphs(tree), font, setup)
}

/// 直接对"段落序列"布局（typeset 命令走这条）。
pub fn layout_blocks(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
) -> LayoutResult {
    layout_blocks_at(blocks, font, setup, 0)
}

/// 行距（pitch）：`max(line_height_permille × size, ascent + descent)`（STD-T16）。
///
/// 只按行距千分比算会让墨迹互相咬合：思源宋体在 24pt/1.4 倍行距下行距 33.6pt，
/// 而 `hhea` 墨迹高 34.488pt（1151+286 millem）。取较大者，行永远不会比字矮。
pub fn line_pitch(setup: &PageSetup, size: Length, ascent: Length, descent: Length) -> Length {
    let named = setup.line_height(size);
    let ink = ascent + descent;
    if named > ink {
        named
    } else {
        ink
    }
}

/// 首基线：`top + ascent + (pitch − ascent − descent)/2`（行距在基线上下各半份，STD-T17）。
///
/// 基线不再贴在行框底部，行距的一半留在字形上方——否则大字号标题会顶到页边。
pub fn first_baseline(top: Length, pitch: Length, ascent: Length, descent: Length) -> Length {
    let lead = pitch - ascent - descent;
    let lead = if lead.milli() > 0 { lead } else { Length::ZERO };
    top + ascent + Length::from_milli(lead.milli() / 2)
}

/// 网格步长：正文行距与标题行距的最大公约数。
///
/// 这样两种字号都**正好**占整数个网格行（A4：15750 与 27000 → 2250，
/// 正文 7 行、标题 12 行），行距不被量化误差吃掉，基线又严格对齐同一条网格。
fn grid_pitch(body_pitch: Length, heading_pitch: Length) -> Length {
    let (mut x, mut y) = (
        body_pitch.milli().unsigned_abs(),
        heading_pitch.milli().unsigned_abs(),
    );
    while y != 0 {
        let t = x % y;
        x = y;
        y = t;
    }
    Length::from_milli(if x == 0 { 1 } else { x as i32 })
}

/// 带 id 偏移的排版（供 `layout_slides` 逐块调用时保持全局 id 连续）。
pub(crate) fn layout_blocks_at(
    blocks: &[(BlockKind, String)],
    font: &FontRef<'_>,
    setup: &PageSetup,
    id_offset: u32,
) -> LayoutResult {
    if let Err(e) = setup.validate() {
        // 参数非法：返回空结果（调用方应先用 validate() 拦截）
        debug_assert!(false, "PageSetup 非法：{e}");
        return LayoutResult {
            setup: *setup,
            pages: Vec::new(),
            glyph_count: 0,
        };
    }

    // T2：字体行度量（hhea ascent/descent）→ 名义行距与实际行距
    let (ascent_body, descent_body) = crate::outline::vertical_metrics(font, setup.body_size);
    let pitch_body = line_pitch(setup, setup.body_size, ascent_body, descent_body);
    let (ascent_head, descent_head) = crate::outline::vertical_metrics(font, setup.heading_size);
    let pitch_head = line_pitch(setup, setup.heading_size, ascent_head, descent_head);
    // T3：网格 = 基点 + 步长；原点取正文首基线（含行距上半份）
    let origin = first_baseline(Length::ZERO, pitch_body, ascent_body, descent_body);
    let grid = Grid::new(grid_pitch(pitch_body, pitch_head), origin);

    let mut pages: Vec<Page> = Vec::new();
    let mut current = Page {
        blocks: Vec::new(),
        grid,
    };
    let mut cursor_y = Length::ZERO; // 距版心顶部
    let mut glyph_count = 0usize;

    for (block_seq, (kind, text)) in blocks.iter().enumerate() {
        let kind = *kind;
        let block_seq = id_offset + block_seq as u32;
        let text = text.clone();
        let size = match kind {
            BlockKind::Heading1 => setup.heading_size,
            BlockKind::Paragraph => setup.body_size,
        };
        let (ascent, descent) = match kind {
            BlockKind::Heading1 => (ascent_head, descent_head),
            BlockKind::Paragraph => (ascent_body, descent_body),
        };
        let pitch = line_pitch(setup, size, ascent, descent);
        let em = size;

        // 1) 统一 tokenizer（T4）：字形 → Token，禁则/中西文间距在 token 层落地
        let mut measure = |c: char| -> Option<Length> {
            crate::outline::glyph_for(font, c).map(|g| crate::outline::advance(font, g, size))
        };
        let (items, mut tokens) =
            crate::line::tokenize_items(&text, em, setup.content_width(), &mut measure);
        // 字形号由字体层回填（`line/` 不认识字体）
        for t in &mut tokens {
            if let Some(g) = crate::outline::glyph_for(font, t.ch) {
                t.gid = g.to_u32();
            }
        }
        if tokens.is_empty() {
            continue; // 全是缺字/空白：不产出空块（PRD §7.1）
        }

        // 2) 断行（真实度量）。收敛判据：非末行必须填到版心 0.5% 内，
        //    否则换更宽的宽容度重排（ADR-0012）。
        let mut breaks = kp::break_items_converged(&items, setup.content_width(), 3000);
        if breaks.is_empty() {
            // 无可行断点（单个字形比行宽还宽）：按项硬切，绝不丢内容（PRD §9.4）
            breaks = kp::emergency_breaks(&items, setup.content_width());
        }
        if breaks.is_empty() {
            continue;
        }

        // 3) 生成行与字形位置：非末行两端对齐（T1），基线贴网格（T3）
        let mut from_item = 0usize;
        let mut from_token = 0usize;
        let mut block = Block {
            id: BlockId(block_seq),
            fragment: 0,
            kind,
            lines: Vec::new(),
            top: cursor_y,
        };
        // TD-01a：孤寡行阈值。模板规格未定，先写死 2/2——**不改 `PageSetup`**
        //（那是契约文件，`test_contract_page_setup_fields` 钉着字段集）。
        // 见 docs/tech-debt.md 的 TD-01 备注：规格落地后这两个数应来自模板。
        const WIDOW_LINES: usize = 2;
        const ORPHAN_LINES: usize = 2;
        // 每行开排前的读写游标快照：孤寡行要**前移断点**（把行撤到下一页），
        // 而 `from_item` / `from_token` 是一路推进的，撤回时必须能一起退回来，
        // 否则撤回去重排的那几行会取到错的 token（内容错位甚至整段丢失）。
        let mut cursor_at: Vec<(usize, usize)> = Vec::with_capacity(breaks.len());
        // 当前片段的起始行号。断点**只能在本片段内前移**：片段之前的行早就落在
        // 前几页上了，把它们一起回退会重复排版（实测：样张文本层少 107 字、保真 97.8%）。
        let mut frag_start = 0usize;
        let mut bi = 0usize;
        while bi < breaks.len() {
            let b = &breaks[bi];
            if cursor_at.len() == bi {
                cursor_at.push((from_item, from_token));
            }
            // 断在胶上时胶被丢弃（TeX 行为），行首从胶后一项算起
            let line_from = kp::line_start(&items, from_item);
            from_item = b.item;
            // 末行有 \parfillskip：不伸不缩（T1：末行不拉伸）
            let ratio = if bi + 1 == breaks.len() {
                None
            } else {
                Some(b.ratio_permille)
            };
            let (line_width, mut line_glyphs, next_token) = place_line(
                &items,
                &tokens,
                line_from,
                b.item,
                from_token,
                setup.content_width(),
                ratio,
            );
            from_token = next_token;
            if line_glyphs.is_empty() {
                bi += 1; // 原来是 `for`，`continue` 会自动推进；`while` 必须自己推
                continue; // 两个断点之间没有字形：不产出空行
            }

            // **先判后放**：这一行放进来会超出版心时，先换页。
            // 判据用 T2 的"行底"（基线 + descent），不再用行框顶 + 名义行高。
            let page_empty = current.blocks.is_empty() && block.lines.is_empty();
            let baseline = grid.snap_up(first_baseline(cursor_y, pitch, ascent, descent));
            if baseline + descent > setup.content_height() && !page_empty {
                // ---- TD-01a 孤寡行：断点两侧都不许少于阈值 ----
                // `bi` = 本块已排进页面的行数（跨页累计），`breaks.len()` = 本块总行数。
                // 不满足阈值就把断点**前移**：撤回的行重新排到下一页；撤到一行不剩时，
                // 效果就是「整块推下页」——这正是孤行/寡行的标准处置。
                let total = breaks.len();
                if !crate::page::para_split_allowed(total, bi, WIDOW_LINES, ORPHAN_LINES) {
                    let mut at = bi;
                    while at > frag_start
                        && !crate::page::para_split_allowed(total, at, WIDOW_LINES, ORPHAN_LINES)
                    {
                        at -= 1;
                    }
                    for _ in at..bi {
                        if let Some(last) = block.lines.pop() {
                            glyph_count -= last.glyphs.len(); // 这些行稍后在新页重排
                        }
                    }
                    bi = at;
                }
                // 换页时 `continue` 会重新执行本行：而 `from_item` / `from_token`
                // 已在本次迭代里推进过一次，必须回到本次迭代开始时的快照，
                // 否则重排时 `line_from..b.item` 变成空区间，**这一行被静默丢掉**
                // （实测：样张每次换页丢一行，4848 → 4743 字形）。
                if let Some(&(item, token)) = cursor_at.get(bi) {
                    from_item = item;
                    from_token = token;
                }
                let next_fragment = block.fragment + 1;
                if !block.lines.is_empty() {
                    current.blocks.push(block); // 空片段不落到页上
                }
                pages.push(current);
                current = Page {
                    blocks: Vec::new(),
                    grid,
                };
                cursor_y = Length::ZERO;
                block = Block {
                    id: BlockId(block_seq),
                    fragment: next_fragment,
                    kind,
                    lines: Vec::new(),
                    top: Length::ZERO,
                };
                frag_start = bi; // 新片段（含孤寡行前移后的起点）
                                 // 断点可能因孤寡行**前移**（`bi = at`），而 `b` 是在循环顶部按旧 `bi`
                                 // 取的——这里必须回到循环顶部重新取，否则会用「旧断点 + 新游标」拼行，
                                 // 拼出比版心宽一倍的行（实测：833206 毫点 vs 版心 453544 毫点）。
                continue;
            }
            debug_assert!(
                grid.is_on_grid(baseline),
                "基线必须落在网格 origin+k·pitch 上"
            );

            glyph_count += line_glyphs.len();
            for g in &mut line_glyphs {
                g.baseline = baseline;
            }
            block.lines.push(Line {
                glyphs: line_glyphs,
                baseline,
                width: line_width,
                badness: b.badness,
            });
            // 下一行的行顶 = 本行行底（行距的下半份在下次取首基线时补上）
            cursor_y = baseline + descent;
            bi += 1;
        }
        if !block.lines.is_empty() {
            current.blocks.push(block);
            cursor_y += setup.line_height(size); // 段后距
        }
    }

    if !current.blocks.is_empty() || pages.is_empty() {
        pages.push(current);
    }

    LayoutResult {
        setup: *setup,
        pages,
        glyph_count,
    }
}

/// 行内一个可定位单元：字形（按 token 取步进）或间隙（胶/惩罚点的固定宽）。
enum Unit {
    /// 一个 token 下标
    Glyph(usize),
    /// 一段间隙：自然宽 + 可伸 + 可缩
    Gap {
        /// 自然宽
        width: Length,
        /// 可伸量
        stretch: Length,
        /// 可缩量
        shrink: Length,
    },
}

/// 把 `items[from..to]` 摆成一行字形（非末行两端对齐，把行精确撑到版心宽）。
///
/// 返回 `(实现宽度, 字形, 下一个 token 下标)`。宽度与 x 在同一遍里累加出来，
/// 所以"行宽"与"末字右边缘"不可能互相打架。
///
/// 对齐用**累计取整**而不是逐胶取整：第 k 个胶拿到的余量是
/// `⌊S_k·d/S⌋ − ⌊S_{k−1}·d/S⌋`（`S_k` = 前 k 个胶的可伸量累计，`d` = 本行缺口）。
/// 逐胶取整每个胶最多丢 1 毫点，40 个胶就是 40 毫点，末字右边缘永远差一截；
/// 累计取整把这个和**望远镜式**收掉：Σ 余量恰好 == d（末字右边缘 == 版心宽，精确相等）。
fn place_line(
    items: &[Item],
    tokens: &[Token],
    from_item: usize,
    to_item: usize,
    from_token: usize,
    measure_width: Length,
    ratio: Option<i32>,
) -> (Length, Vec<GlyphBox>, usize) {
    // 1) 单元流：Box → 字形（与 token 同序），Glue/Penalty → 间隙
    let mut units: Vec<Unit> = Vec::new();
    let mut ti = from_token;
    if let Some(slice) = items.get(from_item..to_item) {
        for it in slice {
            match *it {
                Item::Box { .. } => {
                    units.push(Unit::Glyph(ti));
                    ti += 1;
                }
                Item::Glue {
                    width,
                    stretch,
                    shrink,
                } => units.push(Unit::Gap {
                    width,
                    stretch,
                    shrink,
                }),
                Item::Penalty { width, .. } => {
                    // 禁则惩罚点会带一段固定宽（中西文间距）；它不可伸不可缩
                    if width.milli() != 0 {
                        units.push(Unit::Gap {
                            width,
                            stretch: Length::ZERO,
                            shrink: Length::ZERO,
                        });
                    }
                }
            }
        }
    }
    // 2) 行尾间隙丢弃（TeX：断点处的胶不占位；行尾空白因此不留空位）
    while matches!(units.last(), Some(Unit::Gap { .. })) {
        units.pop();
    }
    if units.is_empty() {
        return (Length::ZERO, Vec::new(), ti);
    }

    // 3) 自然宽 / 可伸 / 可缩
    let mut natural = Length::ZERO;
    let mut stretch_total = Length::ZERO;
    let mut shrink_total = Length::ZERO;
    for u in &units {
        match *u {
            Unit::Glyph(t) => {
                if let Some(tok) = tokens.get(t) {
                    natural += tok.adv;
                }
            }
            Unit::Gap {
                width,
                stretch,
                shrink,
            } => {
                natural += width;
                stretch_total += stretch;
                shrink_total += shrink;
            }
        }
    }

    // 4) 本行要摊掉的量（T1）：末行 parfillskip（None）不伸不缩；
    //    单字行没有胶 → stretch_total == 0 → 也不拉伸
    let mut extra = Length::ZERO;
    match ratio {
        Some(r) if r > 0 && stretch_total.milli() > 0 => {
            let mut d = measure_width - natural;
            if d.milli() < 0 {
                d = Length::ZERO;
            }
            if d > stretch_total {
                d = stretch_total;
            }
            extra = d;
        }
        Some(r) if r < 0 && shrink_total.milli() > 0 => {
            let mut d = natural - measure_width;
            if d.milli() < 0 {
                d = Length::ZERO;
            }
            if d > shrink_total {
                d = shrink_total;
            }
            extra = Length::ZERO - d;
        }
        _ => {}
    }

    // 5) 定位：累计取整把余量精确摊到每个胶上
    let s_total = stretch_total.milli() as i64;
    let total = extra.milli() as i64;
    let mut acc_weight = 0i64;
    let mut acc_extra = 0i64;
    let mut x = Length::ZERO;
    let mut out: Vec<GlyphBox> = Vec::with_capacity(units.len());
    for u in &units {
        match *u {
            Unit::Glyph(t) => {
                if let Some(tok) = tokens.get(t) {
                    out.push(GlyphBox {
                        gid: GlyphId::new(tok.gid),
                        ch: tok.ch,
                        x,
                        baseline: Length::ZERO, // 由调用方统一赋值
                        advance: tok.adv,
                        size: tok.size,
                    });
                    x += tok.adv;
                }
            }
            Unit::Gap { width, stretch, .. } => {
                let mut w = width.milli() as i64;
                if total != 0 && s_total > 0 && stretch.milli() > 0 {
                    acc_weight += stretch.milli() as i64;
                    let upto = acc_weight.saturating_mul(total) / s_total;
                    w += upto - acc_extra;
                    acc_extra = upto;
                }
                x += Length::from_milli(w as i32);
            }
        }
    }
    (x, out, ti)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_page_point_follows_contract() {
        // 契约：页面坐标 = 边距 + 排版坐标（左上原点、y 向下）
        let res = LayoutResult {
            setup: PageSetup::a4_default(),
            pages: vec![],
            glyph_count: 0,
        };
        let m = res.setup.margin;
        let (x, y) = page_point(&res, Length::ZERO, Length::ZERO);
        assert!((x - m.to_pt_f64()).abs() < 1e-6);
        assert!((y - m.to_pt_f64()).abs() < 1e-6);
        let (x2, y2) = page_point(&res, Length::from_pt(10), Length::from_pt(20));
        assert!((x2 - (m.to_pt_f64() + 10.0)).abs() < 1e-6);
        assert!((y2 - (m.to_pt_f64() + 20.0)).abs() < 1e-6);
    }

    #[test]
    fn test_slide_preset_sizes() {
        // docs/dev/dual-layout.md 表里的五个预设
        let p16x9 = PageSetup::slide_16x9();
        assert!(
            (p16x9.width.to_pt_f64() - 960.0).abs() < 1.0,
            "16:9 宽应≈960pt"
        );
        assert!(
            (p16x9.height.to_pt_f64() - 540.0).abs() < 1.0,
            "16:9 高应≈540pt"
        );
    }

    fn font_bytes() -> Vec<u8> {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/SourceHanSerifSC-Regular.otf"
        );
        std::fs::read(p).unwrap_or_default()
    }

    #[test]
    fn test_slide_one_block_per_page() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return; // 字体未就绪时跳过（bootstrap.sh 会拉）
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let blocks = paragraphs_from_text("# 标题\n\n第一段内容。\n\n第二段内容。");
        let deck = layout_slides(&blocks, &font, &PageSetup::slide_16x9());
        assert_eq!(deck.pages.len(), blocks.len(), "演示版应一块一屏");
        for p in &deck.pages {
            assert_eq!(p.blocks.len(), 1, "每页恰好一个块");
        }
    }

    #[test]
    fn test_dual_layout_block_sequence_identical() {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let blocks = paragraphs_from_text("# 标题\n\n第一段内容。\n\n第二段内容。");
        let deck = layout_slides(&blocks, &font, &PageSetup::slide_16x9());
        let handout = layout_blocks(&blocks, &font, &PageSetup::a4_default());
        // 强断言：块的 id 与字形 ID 序列必须完全一致（不能只比 kind）
        let seq = |r: &LayoutResult| -> Vec<(u32, Vec<u32>)> {
            r.pages
                .iter()
                .flat_map(|p| p.blocks.iter())
                .map(|b| {
                    (
                        b.id.0,
                        b.lines
                            .iter()
                            .flat_map(|l| l.glyphs.iter().map(|g| g.gid.to_u32()))
                            .collect(),
                    )
                })
                .collect()
        };
        assert_eq!(
            seq(&deck),
            seq(&handout),
            "两版块 id 与字形序列必须完全一致"
        );
    }

    /// 排一段固定文本，返回结果（字体缺失时返回 None，CI 无字体时跳过）。
    fn laid_out(text: &str, setup: &PageSetup) -> Option<LayoutResult> {
        let bytes = font_bytes();
        if bytes.is_empty() {
            return None;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        Some(layout_blocks(
            &[(BlockKind::Paragraph, text.to_string())],
            &font,
            setup,
        ))
    }

    #[test]
    fn test_layout_justify_fills_measure() {
        // T1 回归：非末行必须**精确**撑满版心（任何偏差都是"中文右边缘参差"的病根）。
        // 断言是 `==`，不是阈值：逐胶取整会每个胶丢 ≤1 毫点，
        // 40 个胶就能让末字右边缘差 40 毫点（=0.04pt），肉眼可见的参差。
        let setup = PageSetup::a4_default();
        let text = "中文排版的两端对齐必须把整行撑满版心宽度，否则右边缘会参差不齐。\
                    中西文 mixed Latin 混排也要参与对齐。";
        let Some(res) = laid_out(text, &setup) else {
            return;
        };
        let width = setup.content_width();
        let mut checked = 0usize;
        let mut lines = 0usize;
        for page in &res.pages {
            for b in &page.blocks {
                let last_line = b.lines.len().saturating_sub(1);
                for (i, line) in b.lines.iter().enumerate() {
                    lines += 1;
                    if i == last_line {
                        // 末行 parfillskip：不拉伸，右边缘必须**短于**版心（自然宽）
                        let g = line.glyphs.last().expect("行非空");
                        assert_eq!(
                            g.x + g.advance,
                            line.width,
                            "末行宽度应等于自然宽（不伸缩）"
                        );
                        continue;
                    }
                    let g = line.glyphs.last().expect("行非空");
                    assert_eq!(
                        (g.x + g.advance).milli(),
                        width.milli(),
                        "第 {i} 行末字右边缘 {} ≠ 版心宽 {}（两端对齐没把行撑满）",
                        (g.x + g.advance).milli(),
                        width.milli()
                    );
                    assert_eq!(line.width, g.x + g.advance, "行宽必须与末字右边缘同源");
                    checked += 1;
                }
            }
        }
        // 反空转：固定文本必须排出 2 行（1 个满行 + 1 个末行），否则上面的循环没跑
        assert_eq!(lines, 2, "固定文本应排 2 行");
        assert_eq!(checked, 1, "非末行必须恰好 1 行");
        // 首行字数：版心 453.544pt / 10.5pt ≈ 43.2 字，标点与中西文间距占位后为 41 字
        let first = &res.pages[0].blocks[0].lines[0];
        assert_eq!(first.glyphs.len(), 41, "首行字数（固定文本的实测值）");
    }

    #[test]
    fn test_layout_line_height_not_less_than_ink() {
        // T2 回归：行距 = max(名义行距, ascent+descent)。两种情形都要钉住。
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");

        // 情形 1：A4 正文 10.5pt/1.5 → 名义行距 15.75pt > 墨迹 15.089pt → 取名义
        let a4 = PageSetup::a4_default();
        let (a, d) = crate::outline::vertical_metrics(&font, a4.body_size);
        // 思源宋体 hhea：ascender 1151 / descender -286（upem 1000），10.5pt 下即 12086/3003
        assert_eq!((a.milli(), d.milli()), (12_086, 3_003), "hhea 度量量化值");
        let pitch = line_pitch(&a4, a4.body_size, a, d);
        assert_eq!(
            pitch,
            Length::from_milli(15_750),
            "10.5pt/1.5 行距 = 15.75pt"
        );
        assert_eq!(
            pitch,
            a4.line_height(a4.body_size),
            "墨迹更矮时必须用名义行距，不能被压缩"
        );

        // 情形 2：演示版正文 24pt/1.4 → 名义 33.6pt < 墨迹 34.488pt → 取墨迹
        let deck = PageSetup::slide_16x9();
        let (sa, sd) = crate::outline::vertical_metrics(&font, deck.body_size);
        assert_eq!((sa.milli(), sd.milli()), (27_624, 6_864), "24pt 度量");
        let spitch = line_pitch(&deck, deck.body_size, sa, sd);
        assert_eq!(spitch, Length::from_milli(34_488), "行距必须用墨迹高兜底");
        assert_eq!(spitch, sa + sd, "兜底值就是 ascent+descent");
    }

    #[test]
    fn test_layout_first_baseline_includes_leading() {
        // T2 回归：首基线 = 块顶 + ascent + (行距−墨迹高)/2，不是"贴行框底"
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let setup = PageSetup::a4_default();
        let (a, d) = crate::outline::vertical_metrics(&font, setup.body_size);
        let pitch = line_pitch(&setup, setup.body_size, a, d);
        let b0 = first_baseline(Length::ZERO, pitch, a, d);
        // 12086 + (15750−12086−3003)/2 = 12086 + 330 = 12416
        assert_eq!(b0, Length::from_milli(12_416), "首基线含行距上半份");
        assert_eq!(
            b0,
            a + Length::from_milli((pitch - a - d).milli() / 2),
            "公式：基线 = ascent + 行距上半份"
        );
        assert_ne!(
            b0,
            setup.line_height(setup.body_size),
            "旧实现把首基线放在行框底部（= 行距），那样大字号会顶到页边"
        );
        // 行距正好等于墨迹高 → 上半份为 0，基线 = ascent
        assert_eq!(first_baseline(Length::ZERO, a + d, a, d), a);
        // 块顶整体下移 → 首基线同量下移（线性）
        assert_eq!(
            first_baseline(Length::from_pt(100), pitch, a, d),
            Length::from_pt(100) + b0
        );
    }

    #[test]
    fn test_layout_baselines_on_grid() {
        // T3 回归：页内所有基线落在 origin + k·pitch 上；标题占整数个网格行
        let bytes = font_bytes();
        if bytes.is_empty() {
            return;
        }
        let font = skrifa::FontRef::new(&bytes).expect("字体");
        let setup = PageSetup::a4_default();
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/sample/lesson.txt"
        ))
        .unwrap_or_default();
        if text.is_empty() {
            return;
        }
        let blocks = paragraphs_from_text(&text);
        let res = layout_blocks(&blocks, &font, &setup);

        let mut lines = 0usize;
        for page in &res.pages {
            let g = page.grid;
            // gcd(正文行距 15750, 标题行距 27000) = 2250；原点 = 正文首基线 12416
            assert_eq!(
                g.pitch,
                Length::from_milli(2_250),
                "网格步长 = 两行距的 gcd"
            );
            assert_eq!(g.origin, Length::from_milli(12_416), "网格原点 = 首基线");
            for b in &page.blocks {
                for l in &b.lines {
                    assert_eq!(
                        (l.baseline - g.origin).milli() % g.pitch.milli(),
                        0,
                        "块 {} 的基线 {} 不在网格 (origin={}, pitch={}) 上",
                        b.id.0,
                        l.baseline.milli(),
                        g.origin.milli(),
                        g.pitch.milli()
                    );
                    lines += 1;
                }
            }
        }
        assert_eq!(lines, 10, "样张应排出 10 行");
        // 标题占整数个网格行：标题基线 → 下一块首基线的距离是网格步长的整数倍
        let page0 = &res.pages[0];
        let head_base = page0.blocks[0].lines[0].baseline;
        let body_base = page0.blocks[1].lines[0].baseline;
        assert_eq!(
            (body_base - head_base).milli() % page0.grid.pitch.milli(),
            0,
            "标题所占竖向空间必须是整数个网格行"
        );
        // 具体值：标题首基线 = 12416 + 4×2250 = 21416（标题比正文下沉 4 个网格行）
        assert_eq!(head_base, Length::from_milli(21_416), "标题首基线");
    }

    #[test]
    fn test_layout_kinsoku_no_leading_punct() {
        // T4 回归：禁则在 tokenize 层落地后，行首不出现行首禁则字符、
        // 行尾不出现行尾禁则字符（末行豁免：段尾字符无法回避）。
        let setup = PageSetup::a4_default();
        let text =
            "这是第一句话的结尾，接下来是第二句话的内容。还有（括号）与引号「测试」的情形，都要检查。"
                .repeat(3);
        let Some(res) = laid_out(&text, &setup) else {
            return;
        };
        let mut starts: Vec<char> = Vec::new();
        let mut lines = 0usize;
        for page in &res.pages {
            for b in &page.blocks {
                let last_line = b.lines.len().saturating_sub(1);
                for (i, l) in b.lines.iter().enumerate() {
                    let first = l.glyphs.first().map(|g| g.ch).unwrap_or('?');
                    assert!(
                        !crate::line::is_head_forbidden(first),
                        "第 {lines} 行以行首禁则字符 {first:?} 开头"
                    );
                    if i != last_line {
                        let last = l.glyphs.last().map(|g| g.ch).unwrap_or('?');
                        assert!(
                            !crate::line::is_tail_forbidden(last),
                            "第 {lines} 行以行尾禁则字符 {last:?} 结尾"
                        );
                    }
                    starts.push(first);
                    lines += 1;
                }
            }
        }
        // 具体值：这段文本在 A4 上排 4 行，行首依次是 这/要/情/试
        // （若禁则失效，"，" 或 "。" 会跑到行首，序列立刻不同）
        assert_eq!(lines, 4, "固定文本应排 4 行");
        assert_eq!(starts, vec!['这', '要', '情', '试'], "各行首个字形");
    }
}
