// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 文档模型（.mta 语义树 + 版本迁移）。
#![deny(missing_docs)]

pub mod resources;

use crate::error::{Code, MatiaError};
use crate::geom::Length;

/// 块级属性（v4 新增，D-11）：**一段一个字号**的存储通道。
///
/// # 为什么是定长结构而不是 `HashMap`
///
/// 三条硬理由，任何一条都足以否掉 map：
/// 1. **确定性**：`to_canonical` 要求同一棵树两次序列化字节相同（ADR-0002 / PRD §4.4）。
///    哈希表的迭代序不稳，序列化就随进程变；定长字段 + 固定键序没有这个问题。
/// 2. **`Copy`**：排版路径按值传递（`BlockStyle` 逐块带进 pass 1/pass 2），
///    引用一个堆上的 map 会让 `Node` 生命周期渗进 `layout` 的签名。
/// 3. **可穷举**：`== NodeProps::default()` 是"这段没设属性"的唯一判据，
///    `to_canonical` 靠它决定省不省第 6 列（省掉 → v4 默认文档与 v3 逐字节相同）。
///
/// # 语义（全部是"覆盖 `PageSetup`"，`None` = 不覆盖）
///
/// | 字段 | 覆盖什么 | 生效处 |
/// |---|---|---|
/// | [`font_size`](Self::font_size) | `PageSetup::body_size` / `heading_size` | 断行度量、`GlyphBox::size`、行距 |
/// | [`line_height`](Self::line_height) | `PageSetup::line_height_permille` | 行距 → 基线网格 |
/// | [`heading_level`](Self::heading_level) | `BlockKind`（1/2/3 → `Heading1..3`） | 块类型 |
/// | [`space_before`](Self::space_before) / [`space_after`](Self::space_after) | 段前/段后距 | `layout/stack.rs` 游标 |
/// | [`indent_first`](Self::indent_first) | 首行缩进 | **仅存不排**：见字段文档 |
///
/// 越界的值（例如 `font_size <= 0`、`line_height` 不在 100..=10000）在**使用处**按
/// "未设置"处理，不在解析处报错：属性来自作者/第三方工具，一条坏属性不该让整篇文档打不开；
/// 但语法错误仍然报 `MT-1002`（`docs/mta-spec.md` §3 规则 2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct NodeProps {
    /// 字号覆盖（`None` = 用 `PageSetup` 的正文/标题字号）。
    ///
    /// 定点 1/1000pt。`<= 0` 视为未设置（排版按 0 字号会产出零宽行，属坏数据）。
    pub font_size: Option<Length>,
    /// 行距千分比覆盖（1500 = 1.5 倍）；与 `PageSetup::line_height_permille` 同口径。
    ///
    /// 合法区间 100..=10000；越界视为未设置（理由见类型文档）。
    pub line_height: Option<u16>,
    /// 首行缩进。
    ///
    /// **当前只存不排**（v4.0 的已知缺口，不是 bug）：正确实现需要**逐行不同的行宽**
    /// （首行 = 版心 − 缩进），而断行器 `line::kp::break_items_converged` 只吃**一个**
    /// 行宽，`layout/build.rs` 也不做逐行宽。硬塞进去的两种做法都是错的：
    /// 断行后平移首行会右溢出版心；在项流前插胶会被 `kp::line_start` 当行首胶丢掉。
    /// 所以本字段先按 v4 规格存下来（`content.json` ↔ canonical ↔ 属性面板三方通），
    /// 排版落地排在 T-40 竖排同一批（都要动逐行宽）。
    /// `tests/props_channel.rs::test_props_indent_first_is_stored_but_not_yet_laid_out`
    /// 钉住"现在不生效"，实现它时那条测试必须同步改红→改绿。
    pub indent_first: Option<Length>,
    /// 标题层级（1/2/3）→ `BlockKind::Heading1/2/3`。
    ///
    /// `None` 或 `0` 表示"不是标题"；>3 视为未设置（规格只定义 1–3，
    /// 见 `docs/mta-spec.md` §3.1）。这一条解决 S0-21「大纲只有一级」。
    pub heading_level: Option<u8>,
    /// 段前距（`None` = 0）。
    pub space_before: Option<Length>,
    /// 段后距（`None` = 0；v3 的段后距恒为 `PageSetup::line_height(body_size)`）。
    pub space_after: Option<Length>,
}

impl NodeProps {
    /// 是否全为默认（= 这段没设属性，序列化时省掉第 6 列）。
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// 一个文档节点（扁平化存储：父节点用下标表示）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// 节点 ID（`前缀-4位序号`）
    pub id: String,
    /// 节点类型
    pub kind: String,
    /// 父节点下标（根为 None）
    pub parent: Option<usize>,
    /// 是否为未知类型（读旧/新版本时保留原样）
    pub unknown: bool,
    /// 节点文本（v3 起必需；容器节点为空串）
    pub text: String,
    /// 块级属性（v4 新增；v1–v3 的文档读进来一律是 [`NodeProps::default`]）
    pub props: NodeProps,
}

/// 文档树。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    /// 全部节点
    pub nodes: Vec<Node>,
    /// 文档格式版本
    pub format_version: u16,
}

/// 当前引擎支持的最高格式版本。
///
/// **v4（D-11，2026-12-13）**：节点多了 `props`（块级属性）。canonical 的前 5 列**不变**，
/// props 走可选的**第 6 列**（`k=v;k=v`，全默认时整列省略）——于是"没设属性的 v4 文档"
/// 与 v3 文档的 canonical 逐字节相同，旧语料、旧断言、旧渲染产物都不动。
pub const SUPPORTED_FORMAT: u16 = 4;
/// 引擎至少能读的旧版本。
///
/// `is_readable` 的判据是**闭区间** `[MIN_SUPPORTED_FORMAT, SUPPORTED_FORMAT]`，
/// 不是"当前−2"。两句话都成立才算数：规格承诺「至少能读 当前−2」（`docs/mta-spec.md` §2），
/// 而我们**确实**还能读 v1（v1/v2 的节点行都是 4 列，同一个解析分支吃得下），
/// 所以在 v4 之后把 v1 一起拒掉是**能力倒退**、不是契约要求。
pub const MIN_SUPPORTED_FORMAT: u16 = 1;

// ---------------------------------------------------------------- R-38 资源上限
//
// canonical 是**外部输入**（用户文件/第三方工具/插件写出），下列四道上限是
// "防内存放大"的防线，不是排版能力限制。合法语料离每一道都远得很：
// `bench/b1-stress-book` 的 canonical 是 301 153 字节 / 2 364 节点。

/// canonical 解析的**节点数上限**（R-38）：超过即 `MT-1002`。
///
/// 节点数直接决定 `Tree::nodes` 的堆占用（每个 [`Node`] 三个 `String` + props），
/// 没有上限时一份几十 MiB 的文本可以把内存放大到 GB 级。200 000 节点 ≈ 百万字级
/// 书稿的十几倍（b1 压力书只有 2 364 节点），所以它只拦"不像文档的输入"。
pub const MAX_NODES: usize = 200_000;

/// canonical 解析的**行数上限**（R-38）：含版本头与空行，超过即 `MT-1002`。
///
/// 与节点数的分工：空行不产生节点，但同样要被扫一遍；两份上限共同封住
/// "用海量空行/超短行拖垮解析"的路径。
pub const MAX_LINES: usize = 500_000;

/// canonical 解析的**单字段字节上限**（R-38）：id/kind/parent/unknown/text/props
/// 任一列超过即 `MT-1002`。1 MiB ≈ 35 万汉字，单字段超它不像正常文档。
pub const MAX_FIELD_BYTES: usize = 1024 * 1024;

/// canonical **总字节上限**（R-38）：解析前先检查，超过即 `MT-1002`，
/// 不做 UTF-8 校验、不留中间副本。64 MiB 是合法语料（b1 301 KB）的两个数量级以上。
pub const MAX_CANONICAL_BYTES: usize = 64 * 1024 * 1024;

/// props 的 canonical 列编码：`k=v;k=v`，键序固定，全默认返回空串。
///
/// 列里不许出现制表符/换行（它是 TSV 的第 6 列），键名固定 2 字符且只含 `[a-z]`，
/// 值只含 `[-0-9]`，因此**不需要转义**。
fn props_to_column(p: &NodeProps) -> String {
    let mut out = String::new();
    let mut push = |k: &str, v: i64| {
        if !out.is_empty() {
            out.push(';');
        }
        out.push_str(k);
        out.push('=');
        out.push_str(&v.to_string());
    };
    if let Some(v) = p.font_size {
        push("fs", i64::from(v.milli()));
    }
    if let Some(v) = p.line_height {
        push("lh", i64::from(v));
    }
    if let Some(v) = p.indent_first {
        push("in", i64::from(v.milli()));
    }
    if let Some(v) = p.heading_level {
        push("hl", i64::from(v));
    }
    if let Some(v) = p.space_before {
        push("sb", i64::from(v.milli()));
    }
    if let Some(v) = p.space_after {
        push("sa", i64::from(v.milli()));
    }
    out
}

/// [`props_to_column`] 的逆。语法错误一律 `MT-1002`，不猜、不丢。
fn props_from_column(s: &str) -> crate::error::Result<NodeProps> {
    let mut p = NodeProps::default();
    if s.is_empty() {
        return Ok(p);
    }
    for kv in s.split(';') {
        let (k, v) = kv
            .split_once('=')
            .ok_or_else(|| MatiaError::new(Code::DocMalformed, format!("props 段缺 '=': {kv}")))?;
        let n: i64 = v
            .parse()
            .map_err(|_| MatiaError::new(Code::DocMalformed, format!("props 值非法: {kv}")))?;
        match k {
            "fs" => p.font_size = Some(milli_from_i64(n, kv)?),
            "lh" => p.line_height = Some(u16_from_i64(n, kv)?),
            "in" => p.indent_first = Some(milli_from_i64(n, kv)?),
            "hl" => p.heading_level = Some(u8_from_i64(n, kv)?),
            "sb" => p.space_before = Some(milli_from_i64(n, kv)?),
            "sa" => p.space_after = Some(milli_from_i64(n, kv)?),
            other => {
                return Err(MatiaError::new(
                    Code::DocMalformed,
                    format!("props 未知键: {other}（v4 只定义 fs/lh/in/hl/sb/sa）"),
                ))
            }
        }
    }
    Ok(p)
}

fn milli_from_i64(n: i64, ctx: &str) -> crate::error::Result<Length> {
    i32::try_from(n)
        .map(Length::from_milli)
        .map_err(|_| MatiaError::new(Code::DocMalformed, format!("props 值越界: {ctx}")))
}

fn u16_from_i64(n: i64, ctx: &str) -> crate::error::Result<u16> {
    u16::try_from(n)
        .map_err(|_| MatiaError::new(Code::DocMalformed, format!("props 值越界: {ctx}")))
}

fn u8_from_i64(n: i64, ctx: &str) -> crate::error::Result<u8> {
    u8::try_from(n).map_err(|_| MatiaError::new(Code::DocMalformed, format!("props 值越界: {ctx}")))
}

impl Tree {
    /// 序列化为固定字段顺序的文本（键序稳定，ADR-0002 / PRD §4.4）。
    ///
    /// # 第 6 列（v4，D-11）
    ///
    /// 节点**没有**属性时整列省略 —— 这是"v4 默认文档 == v3 文档"的机械保证，
    /// 也是 `tests/props_channel.rs::test_props_default_is_byte_identical_to_v3` 的判据。
    ///
    /// # 版本号
    ///
    /// 正常写 `self.format_version`；但若树里**带属性**而版本号 < 4，会写成 4：
    /// 属性无法用 v3 表达，写 v3 头就是静默丢数据（`docs/mta-spec.md` §3 规则 2 的反面）。
    /// 只升不降，且只由"确实有属性"触发，因此 v1–v3 的文档往返仍逐字节相同。
    pub fn to_canonical(&self) -> String {
        let ver = if self.nodes.iter().any(|n| !n.props.is_default()) {
            SUPPORTED_FORMAT
        } else {
            self.format_version
        };
        let mut s = format!("format_version\t{ver}\n");
        for n in &self.nodes {
            // text 必须转义，否则制表符/换行会破坏列结构（v3）
            let escaped = n
                .text
                .replace('\\', "\\\\")
                .replace('\t', "\\t")
                .replace('\n', "\\n");
            let props = props_to_column(&n.props);
            s.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}",
                n.id,
                n.kind,
                n.parent
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "-".into()),
                if n.unknown { 1 } else { 0 },
                escaped
            ));
            if !props.is_empty() {
                s.push('\t');
                s.push_str(&props);
            }
            s.push('\n');
        }
        s
    }

    /// 从 `to_canonical` 的输出还原。
    ///
    /// 列数规则：v1/v2 = 4 列（无 `text`），v3 = 5 列，v4 = 5 列或 6 列（第 6 列为 props）。
    /// **v3 文档直接读得出来**（`format_version` 保留 3，props 全默认）——这就是
    /// "自动迁移、不报错"的落点：迁移在内存形态上已经发生（`Node.props` 恒存在），
    /// 显式升版由 [`crate::migrate::v3_to_v4`] 负责。
    ///
    /// # 版本门（R-38 修正）
    ///
    /// 只接受 [`is_readable`] 为真的版本，即闭区间
    /// `[MIN_SUPPORTED_FORMAT, SUPPORTED_FORMAT]`。过新 → `MT-1003`（既有行为不变）；
    /// **`format_version 0`** 过去会被接受（`is_readable(0) == false` 却读得进），
    /// 现在同样报 `MT-1003`——版本门与 [`is_readable`] 是**同一个判据**，
    /// 由 `tests/canonical_limits.rs` 逐版本钉住（0 拒、1..=4 过、5 拒）。
    ///
    /// # 资源上限（R-38）
    ///
    /// 解析前检查总字节（[`MAX_CANONICAL_BYTES`]），解析中增量检查行数
    /// （[`MAX_LINES`]）、节点数（[`MAX_NODES`]）、单字段字节（[`MAX_FIELD_BYTES`]）。
    /// 超限一律 `MT-1002`，detail 点名"实际值 超过上限 上限值"（不猜、不截断解析）。
    /// 合法大文档不受影响（判据见 `tests/canonical_limits.rs::test_legal_large_document_still_reads`）。
    pub fn from_canonical(s: &str) -> crate::error::Result<Tree> {
        // R-38：总字节上限在**最前面**——比 UTF-8 校验、比任何分配都早。
        if s.len() > MAX_CANONICAL_BYTES {
            return Err(MatiaError::new(
                Code::DocMalformed,
                format!(
                    "canonical 总字节 {} 超过上限 {MAX_CANONICAL_BYTES}",
                    s.len()
                ),
            ));
        }
        let mut lines = s.lines();
        let head = lines
            .next()
            .ok_or_else(|| MatiaError::new(Code::DocMalformed, "缺少头部"))?;
        let ver: u16 = head
            .strip_prefix("format_version\t")
            .ok_or_else(|| MatiaError::new(Code::DocMalformed, "头部格式错误"))?
            .parse()
            .map_err(|_| MatiaError::new(Code::DocMalformed, "版本号解析失败"))?;
        if ver > SUPPORTED_FORMAT {
            return Err(MatiaError::new(
                Code::DocVersionUnsupported,
                format!("文档格式版本过高：{ver}（本机最高支持 {SUPPORTED_FORMAT}）"),
            ));
        }
        // R-38：版本门与 `is_readable` 一致——低于 MIN 的版本（含历史上的 v0 缺口）
        // 也必须拒绝。`Code::DocVersionUnsupported` 的语义就是"太新，或早于 当前-2"。
        if ver < MIN_SUPPORTED_FORMAT {
            return Err(MatiaError::new(
                Code::DocVersionUnsupported,
                format!("文档格式版本过低：{ver}（本机最低支持 {MIN_SUPPORTED_FORMAT}）"),
            ));
        }
        let mut nodes = Vec::new();
        // 节点 id 的唯一性：`to_canonical` 会原样写出，重复 id 一旦进内存，
        // 编辑层/插件按 id 寻址就会命中"两份不同内容"，且没有稳定判据判断哪份算数。
        // canonical 是外部输入，所以在这里整份拒绝（MT-1002），不静默留第一份。
        // 容量也按 R-38 封顶：`s.len()/32` 在 64 MiB 输入上会预分配约 200 万格，
        // 这里最多按节点上限预分配（超出后正常增长，不影响正确性）。
        let mut seen_ids: std::collections::HashSet<&str> =
            std::collections::HashSet::with_capacity((s.len() / 32).min(MAX_NODES));
        // 行号从 1 起（版本头是第 1 行）；空行也计入行数上限。
        let mut line_no = 1usize;
        for line in lines {
            line_no += 1;
            if line_no > MAX_LINES {
                return Err(MatiaError::new(
                    Code::DocMalformed,
                    format!("canonical 行数 {line_no} 超过上限 {MAX_LINES}"),
                ));
            }
            if line.trim().is_empty() {
                continue;
            }
            // 节点数上限在**分配 Node 之前**检查：detail 的计数是"即将超出的那个数"。
            if nodes.len() >= MAX_NODES {
                return Err(MatiaError::new(
                    Code::DocMalformed,
                    format!("节点数 {} 超过上限 {MAX_NODES}", nodes.len() + 1),
                ));
            }
            // 先数再收集：一行的列数不合法时直接报错，不把（可能是海量制表符的）
            // 行收集成 Vec<&str>——那本身是一次无界放大。
            let ncols = line.split('\t').count();
            if !(4..=6).contains(&ncols) {
                return Err(MatiaError::new(
                    Code::DocMalformed,
                    format!("节点行格式错误: {line}"),
                ));
            }
            let f: Vec<&str> = line.split('\t').collect();
            // R-38：单字段字节上限（id/kind/parent/unknown/text/props 任一列）。
            for (idx, field) in f.iter().enumerate() {
                if field.len() > MAX_FIELD_BYTES {
                    return Err(MatiaError::new(
                        Code::DocMalformed,
                        format!(
                            "第 {line_no} 行第 {} 列字段长度 {} 字节，超过上限 {MAX_FIELD_BYTES}",
                            idx + 1,
                            field.len()
                        ),
                    ));
                }
            }
            let id = f[0];
            if !seen_ids.insert(id) {
                return Err(MatiaError::new(
                    Code::DocMalformed,
                    format!("节点 id 重复: {id}"),
                ));
            }
            // 严格解析：任何字段不合法都必须报错，不得静默丢数据（开发规范 §3）
            let parent = if f[2] == "-" {
                None
            } else {
                Some(f[2].parse::<usize>().map_err(|_| {
                    MatiaError::new(Code::DocMalformed, format!("父节点下标非法: {}", f[2]))
                })?)
            };
            let unknown = match f[3] {
                "0" => false,
                "1" => true,
                other => {
                    return Err(MatiaError::new(
                        Code::DocMalformed,
                        format!("unknown 字段非法: {other}"),
                    ))
                }
            };
            if let Some(p) = parent {
                if p >= nodes.len() {
                    return Err(MatiaError::new(
                        Code::DocMalformed,
                        format!("父节点下标越界: {p}"),
                    ));
                }
            }
            // v2 只有 4 列（无 text）；v3 起 5 列
            let text = if f.len() >= 5 {
                {
                    // 先还原反斜杠本身，再还原 \t/\n，避免把 \\t 误解成制表符
                    let mut out = String::with_capacity(f[4].len());
                    let mut it = f[4].chars();
                    while let Some(c) = it.next() {
                        if c == '\\' {
                            match it.next() {
                                Some('t') => out.push('\t'),
                                Some('n') => out.push('\n'),
                                Some(other) => out.push(other),
                                None => out.push('\\'),
                            }
                        } else {
                            out.push(c);
                        }
                    }
                    out
                }
            } else {
                String::new()
            };
            // 第 6 列是 v4 的 props；出现在 v3 及以下就是自相矛盾的文件，报错而不是猜
            let props = match f.get(5) {
                None => NodeProps::default(),
                Some(col) => {
                    if ver < 4 {
                        return Err(MatiaError::new(
                            Code::DocMalformed,
                            format!("v{ver} 文档不得带 props 列（v4 起才有）: {line}"),
                        ));
                    }
                    props_from_column(col)?
                }
            };
            nodes.push(Node {
                id: id.to_string(),
                kind: f[1].to_string(),
                parent,
                unknown,
                text,
                props,
            });
        }
        Ok(Tree {
            nodes,
            format_version: ver,
        })
    }

    /// 从 canonical **字节流**解析（容器里的 `content.canonical` 就是以 `&[u8]` 拿到的）。
    ///
    /// 与 [`Tree::from_canonical`] 的唯一区别：先做**严格** UTF-8 校验，非法字节返回
    /// `MT-1002`，**不做有损替换**。存在的理由很具体——`doc` 的解析入口只吃 `&str`，
    /// 调用方从容器拿到 `&[u8]` 时就只剩两条路：自己 `String::from_utf8_lossy`
    /// （坏字节静默变 U+FFFD，等于接受一份被改写过的文档）或自己 `unwrap`。这里给出
    /// 第三条：一个不需要 `unwrap`、也不改写内容的入口。
    ///
    /// R-38：总字节上限（[`MAX_CANONICAL_BYTES`]）在 UTF-8 校验**之前**检查，
    /// 免得为一份超大输入白扫一遍字节（上限与 [`Tree::from_canonical`] 同一份判据）。
    pub fn from_canonical_bytes(bytes: &[u8]) -> crate::error::Result<Tree> {
        if bytes.len() > MAX_CANONICAL_BYTES {
            return Err(MatiaError::new(
                Code::DocMalformed,
                format!(
                    "canonical 总字节 {} 超过上限 {MAX_CANONICAL_BYTES}",
                    bytes.len()
                ),
            ));
        }
        let text = core::str::from_utf8(bytes).map_err(|_| {
            MatiaError::new(Code::DocMalformed, "canonical 不是合法的 UTF-8 字节流")
        })?;
        Self::from_canonical(text)
    }
}

/// 版本是否在可读范围内。
///
/// 闭区间 `[MIN_SUPPORTED_FORMAT, SUPPORTED_FORMAT]`（理由见 [`MIN_SUPPORTED_FORMAT`]）。
pub fn is_readable(version: u16) -> bool {
    (MIN_SUPPORTED_FORMAT..=SUPPORTED_FORMAT).contains(&version)
}

/// 本引擎当前能**真正排出来**的特性名（取自 `manifest.json` 的 `features_required`）。
///
/// 与 [`crate::render::Capabilities`] 是两层不同的东西：`Capabilities` 描述「某种输出格式
/// 能承载什么」，本常量描述「这一版引擎做不做得到」。规范 §2 要求：`features_required`
/// 里任一特性读者不支持时**必须拒绝打开，不得静默降级**——判定依据就是这张表。
///
/// # 准入规则（TD-12）
///
/// **每往这里加一项，都必须先有一条测试证明它真的排出来了**（"先测后白名单"）：
/// `table` 就是这么进来的（T-015），R-56① 按同一规则补齐 v1 验收文档已经真实覆盖的
/// 能力——它们此前"能排但不登记"，于是声明了这些特性的文档会被特性门**误拒**
/// （或者反过来：特性门保护不到它们）。逐项依据：
///
/// | 特性 | 语义树载体 | 准入测试（"真的排出来了"） |
/// |---|---|---|
/// | `table` | `Table`/`TableRow`/`TableCell`/`TableCaption` | `tests/table_split.rs::test_table_cell_text_in_pdf_text_layer`（T-015：单元格文本逐字进 PDF 文本层；跨页表头重印与三线表框线由同文件 `test_table_header_repeats_across_pages` / `test_table_three_line_rules_emitted` 钉着） |
/// | `figure` | `Figure`/`FigureCaption` + `resources/**` 位图 | `tests/figure.rs::test_figure_placed_with_image`（T-017：图 + 题注同页、96 dpi 定宽）+ `tests/image_pipeline.rs::test_image_xobject_emitted`（T-075：PDF `/XObject /Image`）+ `crates/matia-cli/tests/e2e_figure.rs::test_build_with_figure_embeds_png_in_pdf`（V-1：`.mta resources/**` 生产接线） |
/// | `footnote` | `FootnoteRef`/`Footnote` | `tests/footnotes.rs::test_footnote_same_page`（T-016：引用与注文同页、每页重编号、注区高度 ≤1/3 版心）+ `tests/note_separator.rs::test_note_separator_geometry`（R-23①：页底分隔线 30% 版心宽、四端真渲染） |
/// | `toc` | `TOC` | `tests/toc.rs::test_toc_entries_match_headings_in_order`（T-019：条目逐条 == 标题、页码两 pass 不动点回填） |
/// | `figure-list` | `FigureList` | `tests/figure_list.rs::test_figure_list_matches_figures_and_pages`（TD-17：条目/页码与正文题注同源） |
/// | `crossref` | `CrossRef` + 自动编号 | `tests/numbering.rs::test_crossref_has_no_dangling_targets`（T-071：编号/引用解析成行内标签；T-072 起编号默认启用） |
/// | `page-number` | `PageNumber` | `tests/toc.rs::test_page_number_label_matches_page`（T-019：节点落成所在页实际标签） |
/// | `header-footer` | `PageItem::Furniture`（章名/书名派生） | `tests/headers_footers.rs::test_header_odd_even_text`（TD-16：奇偶页眉与页脚外侧；同文件 `test_toc_page_has_header_without_footer_number`）+ `crates/matia-cli/tests/e2e_header_footer.rs::test_build_with_headers_renders_furniture_in_pdf`（V-2：`matia build --headers` 进 PDF） |
///
/// 两项**入口条件**（是接线方式，不是能力缺口）：
/// - `figure`：默认 `layout()` 传空资源表；生产路径（CLI/桌面）都先 `decode_resources`
///   再走 [`crate::layout::layout_with_options`]，含图文档因此可见（V-1）。
/// - `header-footer`：默认 `layout()` 不产 Furniture（零行为变化）；由
///   [`crate::layout::layout_with_options`] 的 `furniture` 选项 / CLI `--headers` /
///   桌面 `headers=1` 显式开启（V-2）。默认是否开启是产品决策（R-39），
///   不影响"引擎做得到"这一条。
///
/// **仍不登记（声明即拒，`MT-1005`）**：`math`（公式管线未做，行内 `$…$` 原样排出）、
/// `exercise`（只有 `Exercise` 单节点当段落排，题组/选项/答案语义未做）、
/// `multicolumn`（分栏模型未做）、`comment`（无显式忽略通道）等。
///
/// **名称依据**：`footnote` / `crossref` 取自 `docs/mta-spec.md` §2 的示例清单；
/// `table` / `figure` / `toc` 沿用仓库唯一真实 manifest 生产者
/// （`bench/b1-stress-book/build_book.py`）的既有写法；`figure-list` / `page-number` /
/// `header-footer` 规范未定义，按节点名小写连字符命名（`FigureList` / `PageNumber` /
/// 页眉+页脚一体通道）。
///
/// 顺序即判定顺序：`check_features` 逐项比对，第一个不支持的项决定 `MT-1005` 的 detail。
pub const SUPPORTED_FEATURES: &[&str] = &[
    "table",
    "figure",
    "footnote",
    "toc",
    "figure-list",
    "crossref",
    "page-number",
    "header-footer",
];

/// 检查 `manifest.json` 的 `features_required` 是否全部被本引擎支持。
///
/// 返回 `MT-1005` 表示文档要求了本版本做不到的特性，调用方**必须拒绝打开/导出**。
pub fn check_features(required: &[String]) -> crate::error::Result<()> {
    for name in required {
        if !SUPPORTED_FEATURES.iter().any(|s| s == name) {
            return Err(MatiaError::new(
                Code::DocFeatureUnsupported,
                format!("unsupported feature: {name}"),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Tree {
        Tree {
            format_version: 2,
            nodes: vec![
                Node {
                    id: "doc-0001".into(),
                    kind: "Document".into(),
                    parent: None,
                    unknown: false,
                    text: String::new(),
                    props: NodeProps::default(),
                },
                Node {
                    id: "par-0002".into(),
                    kind: "Paragraph".into(),
                    parent: Some(0),
                    unknown: false,
                    text: String::new(),
                    props: NodeProps::default(),
                },
                Node {
                    id: "weird-0003".into(),
                    kind: "FutureNode".into(),
                    parent: Some(0),
                    unknown: true,
                    text: String::new(),
                    props: NodeProps::default(),
                },
            ],
        }
    }

    #[test]
    fn test_doc_roundtrip() {
        let t = sample();
        let back = Tree::from_canonical(&t.to_canonical()).unwrap();
        assert_eq!(t, back);
    }

    #[test]
    fn test_doc_key_order_stable() {
        let a = sample().to_canonical();
        let b = sample().to_canonical();
        assert_eq!(a, b, "同一文档两次序列化必须字节相同");
        assert!(a.starts_with("format_version\t2\n"));
    }

    #[test]
    fn test_doc_unknown_node_preserved() {
        let t = sample();
        let back = Tree::from_canonical(&t.to_canonical()).unwrap();
        assert!(back
            .nodes
            .iter()
            .any(|n| n.kind == "FutureNode" && n.unknown));
    }

    #[test]
    fn test_doc_rejects_malformed_fields() {
        // 父节点下标非法
        assert!(Tree::from_canonical("format_version\t2\n a-0001\tText\tXX\t0\n").is_err());
        // 父节点下标越界
        assert!(Tree::from_canonical("format_version\t2\n a-0001\tText\t5\t0\n").is_err());
        // unknown 字段非法
        assert!(Tree::from_canonical("format_version\t2\n a-0001\tText\t-\t7\n").is_err());
        // 字段数不对
        assert!(Tree::from_canonical("format_version\t2\n bad line\n").is_err());
    }

    #[test]
    fn test_doc_migration_supported_range() {
        // v4 引擎：可读 v1–v4（PRD 附录B「至少读 当前-2」；v1 仍能读，是超集不是违约）
        assert_eq!(SUPPORTED_FORMAT, 4, "D-11 把格式版本升到 4");
        assert!(is_readable(4));
        assert!(is_readable(3));
        assert!(is_readable(2));
        assert!(is_readable(1), "v1 的节点行是 4 列，同一解析分支吃得下");
        assert!(!is_readable(0), "v0 不存在（版本号从 1 起）");
        assert!(!is_readable(5), "未来版本必须拒绝");
        assert!(Tree::from_canonical("format_version\t9\n").is_err());
    }

    #[test]
    fn test_doc_v2_four_columns_migrates_with_empty_text() {
        // v2 的节点行只有 4 列；v3 引擎必须能读，且 text 为空串
        let v2 = "format_version\t2\na-0001\tText\t-\t0\n";
        let t = Tree::from_canonical(v2).expect("v2 文档必须可读");
        assert_eq!(t.nodes.len(), 1);
        assert_eq!(t.nodes[0].text, "", "v2 无 text 字段，迁移后为空串");
    }

    #[test]
    fn test_doc_features_unsupported_is_refused() {
        // mta-spec §2：文档要求的特性本版本做不到时必须拒绝，不得静默降级。
        // T-015 / R-56①：`table`/`figure`/`footnote`/`toc`/`figure-list`/`crossref`/
        // `page-number`/`header-footer` 都已进支持集（各有准入测试），这里换一个
        // **仍不支持**的特性做同一判据——断言强度不变，只是实例随支持集更新。
        let err = check_features(&["math".to_string()]).unwrap_err();
        assert_eq!(err.code, Code::DocFeatureUnsupported);
        assert!(
            err.to_string().contains("MT-1005"),
            "错误必须带稳定编号：{err}"
        );
        assert!(err.detail.contains("math"), "detail 要指出是哪个特性");
    }

    /// R-56①：`SUPPORTED_FEATURES` 与引擎能力**逐项内容等式**——多一项 = 声明了做不到
    /// 的特性；少一项 = 能排的文档被误拒；改序 = 判定顺序变了（detail 会换名字）。
    /// 因此期望值在测试里**逐字**列出，任何增删改都必须同步改这里并补准入测试。
    #[test]
    fn test_supported_features_match_engine_capabilities() {
        // 每一项的"真的排出来了"准入测试见 `SUPPORTED_FEATURES` 常量文档里的表格
        // （TD-12 的"先测后白名单"规则）。
        let expected = [
            "table",
            "figure",
            "footnote",
            "toc",
            "figure-list",
            "crossref",
            "page-number",
            "header-footer",
        ];
        assert_eq!(
            SUPPORTED_FEATURES, &expected,
            "特性门白名单必须与 v1 真能排出来的能力逐项相等"
        );
        // 每项必须唯一（重复会让"顺序即判定顺序"不可预期）；全部同时声明必须放行。
        let mut all: Vec<String> = Vec::new();
        for feature in expected {
            assert_eq!(
                SUPPORTED_FEATURES
                    .iter()
                    .filter(|name| **name == feature)
                    .count(),
                1,
                "特性名必须唯一：{feature}"
            );
            all.push(feature.to_string());
        }
        assert!(
            check_features(&all).is_ok(),
            "全部已登记特性同时声明必须放行（负控制：不是只有单一项能过）"
        );
    }

    /// R-56① 负控制：**未登记**的特性名仍必须拒绝——登记新特性**不会**把特性门变成
    /// "什么都放行"。错误码 / `MT-1005` 编号 / detail 点名三项都做**内容断言**。
    #[test]
    fn test_features_gate_rejects_unknown_feature() {
        // `math`/`exercise`/`multicolumn` 是规范 §2 示例清单里本版仍做不到的；
        // `image` 不是规范定义的特性名（位图资源能力随 `figure` 登记，语义树里没有
        // 独立的 `Image` 节点）；大小写与层级前缀**不做**模糊匹配
        // （`Table` != `table`；`table.span` 是子特性，见 tests/span_reject.rs）。
        for unknown in [
            "math",
            "exercise",
            "multicolumn",
            "image",
            "Table",
            "table.span",
            "future-feature",
        ] {
            let err = check_features(&[unknown.to_string()])
                .expect_err(&format!("未登记特性必须拒绝：{unknown}"));
            assert_eq!(
                err.code,
                Code::DocFeatureUnsupported,
                "{unknown} 必须报稳定错误码 DocFeatureUnsupported"
            );
            assert!(
                err.to_string().contains("MT-1005"),
                "{unknown} 的错误必须带稳定编号：{err}"
            );
            assert!(
                err.detail.contains(unknown),
                "detail 必须点名未登记的那一项：{err}"
            );
        }
    }

    /// 负控制（TD-12 准入规则）：白名单变长后 `check_features` 仍是**逐项**判定——
    /// 同一份 `features_required` 里混入一个未登记项，必须拒绝，且 detail 指到
    /// **第一个**未登记项（顺序即判定顺序），不是"有支持项就整体放行"。
    #[test]
    fn test_doc_features_table_supported_does_not_blanket_accept() {
        assert!(
            check_features(&["table".to_string()]).is_ok(),
            "table 必须被支持（准入测试见 tests/table_split.rs）"
        );
        let err = check_features(&[
            "table".to_string(),
            "figure".to_string(),
            "math".to_string(),
            "footnote".to_string(),
        ])
        .expect_err("混入不支持特性必须拒绝");
        assert_eq!(err.code, Code::DocFeatureUnsupported);
        assert!(
            err.to_string().contains("MT-1005"),
            "负控制必须报稳定编号：{err}"
        );
        assert!(
            err.detail.contains("math"),
            "detail 必须指出第一个不支持的那一项：{err}"
        );
        assert!(
            !err.detail.contains("footnote"),
            "已登记项不得出现在 detail 里：{err}"
        );
    }

    #[test]
    fn test_doc_features_empty_requirement_always_ok() {
        // 没声明必需特性的文档一律放行（老文档 / 纯段落文档走这条）。
        assert!(check_features(&[]).is_ok());
    }

    #[test]
    fn test_doc_v3_text_roundtrip_with_special_chars() {
        // text 里含制表符/换行/反斜杠时，序列化必须可还原
        let mut t = sample();
        t.format_version = 3;
        t.nodes[1].text = "含\t制表\n换行\\反斜杠".to_string();
        let back = Tree::from_canonical(&t.to_canonical()).expect("往返必须成功");
        assert_eq!(back.nodes[1].text, t.nodes[1].text);
    }

    #[test]
    fn test_doc_v3_still_reads_and_has_default_props() {
        // D-11：v3 文档必须能读，且 props 全默认（内存形态已是 v4，只是版本号记着 3）
        let v3 = "format_version\t3\ndoc-0001\tDocument\t-\t0\t\nh-0002\tHeading\t0\t0\t第一章\n";
        let t = Tree::from_canonical(v3).expect("v3 文档必须可读");
        assert_eq!(
            t.format_version, 3,
            "版本号记录来源版本，由 migrate 显式升 4"
        );
        assert_eq!(t.nodes.len(), 2);
        assert!(
            t.nodes.iter().all(|n| n.props.is_default()),
            "v3 无 props 列 → 全默认"
        );
        // 语义不变：文本逐字节相同
        assert_eq!(t.nodes[1].text, "第一章");
    }

    #[test]
    fn test_doc_v4_props_roundtrip_is_byte_stable() {
        // D-11 验收 4：v4 文档写出再读回，逐字节相同
        let mut t = sample();
        t.format_version = SUPPORTED_FORMAT;
        t.nodes[1].props = NodeProps {
            font_size: Some(Length::from_milli(12_000)),
            line_height: Some(1400),
            indent_first: Some(Length::from_milli(21_000)),
            heading_level: None,
            space_before: Some(Length::from_milli(6_000)),
            space_after: None,
        };
        let a = t.to_canonical();
        let back = Tree::from_canonical(&a).expect("v4 往返必须成功");
        assert_eq!(back, t, "读回的树必须与写出的树逐字段相同");
        let b = back.to_canonical();
        assert_eq!(a, b, "往返必须逐字节相同");
        // 第 6 列的形状被钉住（键序固定、只写设置过的项、`;` 分隔）
        let line = a.lines().nth(2).expect("第 2 个节点行");
        assert!(
            line.ends_with("\tfs=12000;lh=1400;in=21000;sb=6000"),
            "props 列形状固定：{line}"
        );
    }

    #[test]
    fn test_doc_props_column_is_omitted_when_default() {
        // v4 文档全默认属性时**不带第 6 列** —— 这是"v4 默认 == v3 字节"的机械保证
        let mut t = sample();
        t.format_version = SUPPORTED_FORMAT;
        let canon = t.to_canonical();
        for line in canon.lines().skip(1) {
            assert_eq!(
                line.split('\t').count(),
                5,
                "默认属性不得多出第 6 列: {line}"
            );
        }
        assert_eq!(
            canon,
            sample()
                .to_canonical()
                .replace("format_version\t2", "format_version\t4"),
            "v4 默认文档与 v3 文档只差头部版本号"
        );
    }

    #[test]
    fn test_doc_props_in_v3_header_is_rejected() {
        // 自相矛盾的文件（v3 头 + 第 6 列）必须报错，不许猜
        let bad = "format_version\t3\ndoc-0001\tDocument\t-\t0\t\tfs=12000\n";
        let err = Tree::from_canonical(bad).expect_err("v3 不得带 props 列");
        assert_eq!(err.code, Code::DocMalformed);
    }

    #[test]
    fn test_doc_props_malformed_is_rejected() {
        for bad in [
            "format_version\t4\ndoc-0001\tDocument\t-\t0\t\tfs\n", // 缺 '='
            "format_version\t4\ndoc-0001\tDocument\t-\t0\t\tfs=x\n", // 值非整数
            "format_version\t4\ndoc-0001\tDocument\t-\t0\t\tzz=1\n", // 未知键
            "format_version\t4\ndoc-0001\tDocument\t-\t0\t\tfs=99999999999999\n", // i32 越界
            "format_version\t4\ndoc-0001\tDocument\t-\t0\t\tlh=-1\n", // u16 越界
        ] {
            assert!(
                Tree::from_canonical(bad).is_err(),
                "非法 props 必须报错（不得静默丢数据）: {bad}"
            );
        }
    }

    #[test]
    fn test_doc_props_force_version_4_on_write() {
        // 带属性的树写成 v3 头就是丢数据 → to_canonical 只升不降
        let mut t = sample();
        t.format_version = 2;
        t.nodes[1].props.font_size = Some(Length::from_milli(12_000));
        assert!(
            t.to_canonical().starts_with("format_version\t4\n"),
            "带 props 的树必须写成 v4"
        );
        // 没属性的树保留原版本号（v1–v3 往返字节不变）
        assert!(sample().to_canonical().starts_with("format_version\t2\n"));
    }
}
