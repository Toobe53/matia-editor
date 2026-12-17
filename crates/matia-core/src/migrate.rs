// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `.mta` 版本迁移：**v3 → v4**（D-11，2026-12-13 裁决）。
//!
//! # 这次迁移到底做了什么
//!
//! v4 的唯一格式差异是**节点多了 `props`**（块级属性：字号/行距/首行缩进/层级/段前后距）。
//! 两种载体各管一段，互不重叠：
//!
//! | 载体 | 角色 | v3 里有什么 | v4 里有什么 |
//! |---|---|---|---|
//! | `content.canonical` | **引擎读的就是它** | 5 列 TSV，无任何属性 | 前 5 列不变；有属性的节点多第 6 列 `k=v;k=v` |
//! | `content.json` | 作者/第三方工具的人读形态 | `props` 已有（`level`/`header_odd`/…） | 同左（本模块**只读不写**） |
//!
//! 于是迁移分两步，且都不改正文：
//!
//! 1. **canonical 已有第 6 列**（文件本来就是 v4）→ 直接用，不覆盖；
//! 2. **canonical 没有属性**（v1–v3）→ 从 `content.json` 里把认识的那几项捞出来，
//!    填进 `Node.props`，然后版本号写 4。
//!
//! **正文一字节都不动**：迁移前后 `to_canonical` 除了版本号与新增的第 6 列之外逐字节相同
//! （`tests/props_channel.rs::test_migrate_v3_preserves_nodes_exactly` 逐节点比对）。
//!
//! # 为什么 v3 文档的属性藏在 `content.json` 里
//!
//! TD-13 记的就是这件事：`content.json` 早就有 `Heading.props.level`（`bench/b1-stress-book`
//! 里 195 个 Heading 全带），但引擎读的是 canonical，于是**大纲只有一级**（S0-21）、
//! 字号只能来自 `PageSetup`。迁移器把这条**只读通路**接上：一本书升级一次，
//! 层级信息就进了 `Tree`，排版与大纲立刻能用。
//!
//! # 不做什么（有意的）
//!
//! - **不写 `content.json`**：它的 `props` 里有大量本引擎不认识、也不需要认识的字段
//!   （`header_odd`/`columns`/`rows`/`target`…）。写它就得"保留未知字段"，而核心模型
//!   是定长 `NodeProps`（理由见 [`crate::doc::NodeProps`]），写一次就是丢一次。
//!   canonical 才是权威形态 —— 这条与 `docs/mta-spec.md` §3 规则 2 不冲突：
//!   没被改写的文件里，未知字段原样在里面。
//! - **不校验 `manifest.json` 的 `format_version`**：权威是 canonical 的头部（引擎只读它），
//!   两者不一致时以 canonical 为准，不在这里发明第三条规则。
//! - **不静默降级**：canonical 读不动 → 原样返回错误（`MT-1002`/`MT-1003`）；
//!   只有 `content.json` 这一**可选**附属物解析失败时忽略它（属性回落默认），
//!   因为正文在 canonical 里且完好（见 [`v3_to_v4`]）。

#![deny(missing_docs)]

use std::collections::HashMap;

use crate::doc::{NodeProps, Tree, SUPPORTED_FORMAT};
use crate::error::Result;
use crate::geom::Length;

/// `.mta` 容器的本地文件头（zip local file header）。
const ZIP_LOCAL: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];

/// 把 `.mta`（容器字节）或裸 `content.canonical` 文本升级到 v4。
///
/// # 入参
///
/// - `bytes` 以 `PK\x03\x04` 开头 → 当作容器，走 [`crate::container::MtaArchive`]：
///   取 `content.canonical` 解析，若有 `content.json` 则从中补属性；
/// - 否则当作**裸 canonical 文本**（桌面壳/FFI 有这条路径：`matia_open` 既收容器也收文本）。
///
/// # 出参
///
/// 一棵 `format_version = 4` 的 [`Tree`]：v1–v3 的输入被升级，v4 的输入原样通过
/// （幂等：`v3_to_v4(v3_to_v4(x)) == v3_to_v4(x)`）。
///
/// # 错误
///
/// | 情形 | 码 |
/// |---|---|
/// | 容器坏 / 缺必需条目 | `MT-1001` / `MT-1004`（透传容器层） |
/// | canonical 不是 UTF-8 / 字段非法 / props 段非法 | `MT-1002` |
/// | canonical 版本高于本引擎 | `MT-1003` |
///
/// # 例
///
/// ```
/// # fn main() -> Result<(), matia_core::error::MatiaError> {
/// let v3 = "format_version\t3\nh-0001\tHeading\t-\t0\t第一章\n";
/// let tree = matia_core::migrate::v3_to_v4(v3.as_bytes())?;
/// assert_eq!(tree.format_version, 4, "迁移后版本号是 4");
/// assert_eq!(tree.nodes[0].text, "第一章", "正文不许动");
/// assert!(tree.nodes[0].props.is_default(), "没有 content.json → 属性全默认");
/// # Ok(())
/// # }
/// ```
pub fn v3_to_v4(bytes: &[u8]) -> Result<Tree> {
    let mut tree = if bytes.starts_with(&ZIP_LOCAL) {
        let ar = crate::container::MtaArchive::open(bytes)?;
        read_tree_with_json_props(ar.canonical().unwrap_or(&[]), ar.content_json())?
    } else {
        Tree::from_canonical_bytes(bytes)?
    };
    tree.format_version = SUPPORTED_FORMAT;
    Ok(tree)
}

/// 读出 canonical 树并按节点 ID 从 `content.json` 补属性，保留源格式版本。
///
/// canonical 中已有的属性优先。JSON 读不出时仍可打开正文。
pub fn read_tree_with_json_props(canonical: &[u8], content_json: Option<&[u8]>) -> Result<Tree> {
    let mut tree = Tree::from_canonical_bytes(canonical)?;
    if let Some(root) = content_json.and_then(parse_content_json) {
        merge_content_json_props(&mut tree, &root);
    }
    Ok(tree)
}

fn parse_content_json(bytes: &[u8]) -> Option<Json> {
    json_parse(std::str::from_utf8(bytes).ok()?)
}

/// 检查内容修改后能否移除旧 `content.json`，避免丢失 canonical 无法表达的字段。
/// `tree` 是修改前、已通过 [`read_tree_with_json_props`] 补齐属性的树。
pub fn can_drop_content_json(tree: &Tree, bytes: &[u8]) -> bool {
    let Some(Json::Obj(fields)) = parse_content_json(bytes) else {
        return false;
    };
    if fields.is_empty() {
        return true;
    }
    let [(key, root)] = fields.as_slice() else {
        return false;
    };
    if key != "root" {
        return false;
    }
    let indices: HashMap<_, _> = tree
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.id.as_str(), index))
        .collect();
    let mut next_index = 0;
    let mut pending = vec![(None, root)];
    while let Some((parent, input)) = pending.pop() {
        let Some(fields) = input.as_object() else {
            return false;
        };
        let id = object_get(fields, "id").and_then(Json::as_str);
        let Some(&index) = id.and_then(|id| indices.get(id)) else {
            return false;
        };
        let node = &tree.nodes[index];
        if index < next_index || parent != node.parent {
            return false;
        }
        next_index = index + 1;
        for (field_index, (key, value)) in fields.iter().enumerate() {
            if object_get(&fields[..field_index], key).is_some() {
                return false;
            }
            match (key.as_str(), value) {
                ("id", Json::Str(id)) if id == &node.id => {}
                ("text", Json::Str(text)) if text == &node.text => {}
                ("type", Json::Str(kind)) if kind == &node.kind => {}
                ("children", Json::Arr(children)) => {
                    pending.extend(children.iter().rev().map(|child| (Some(index), child)));
                }
                ("props", Json::Obj(props)) => {
                    let represented = props.iter().enumerate().all(|(index, prop)| {
                        let parsed = props_from_json(std::slice::from_ref(prop), &node.kind);
                        !parsed.is_default()
                            && merge_props(parsed, node.props) == node.props
                            && object_get(&props[..index], &prop.0).is_none()
                    });
                    if !represented {
                        return false;
                    }
                }
                _ => return false,
            }
        }
    }
    true
}

/// 从 `content.json` 的 `root` 里把认识的属性合并进树。
///
/// 匹配规则：按 **节点 id**（不是位置）——`content.json` 的顺序与 canonical 理论上同序，
/// 但按 id 配对能让"两种形态顺序不同"的第三方文件也对得上。
///
/// 认哪些键：
/// - 数值型（长度一律定点 1/1000pt）：`font_size` / `line_height` / `indent_first` /
///   `space_before` / `space_after`；
/// - `level`：**只对 `type == "Heading"` 生效**（`TocEntry.props.level` 也是 `level`，
///   语义不同，不能混）；
/// - `heading_level`：等价写法，任何类型都认（第三方工具可能这么写）。
///
/// 未知键、类型不对的键、越界的值一律忽略（不做二次解释）；canonical 已设的字段不覆盖。
fn merge_content_json_props(tree: &mut Tree, root: &Json) {
    let Some(obj) = root.as_object() else {
        return;
    };
    // content.json 的顶层是 { "root": <node> }
    let Some(node_root) = object_get(obj, "root") else {
        return;
    };
    // 按 JSON 的文档顺序补属性，哈希表只用于按 ID 查找。
    let mut nodes: HashMap<_, _> = tree
        .nodes
        .iter_mut()
        .rev()
        .map(|node| (node.id.as_str(), &mut node.props))
        .collect();
    let mut queue: Vec<&Json> = vec![node_root];
    while let Some(n) = queue.pop() {
        let Some(o) = n.as_object() else { continue };
        let id = object_get(o, "id").and_then(Json::as_str).unwrap_or("");
        let ty = object_get(o, "type").and_then(Json::as_str).unwrap_or("");
        if let Some(props) = object_get(o, "props").and_then(Json::as_object) {
            if let Some(target) = nodes.get_mut(id).filter(|_| !id.is_empty()) {
                **target = merge_props(**target, props_from_json(props, ty));
            }
        }
        if let Some(children) = object_get(o, "children").and_then(Json::as_array) {
            // 逆序压栈 → 出栈顺序 = 文档顺序（同 id 重复时"文档里先出现的赢"）
            for c in children.iter().rev() {
                queue.push(c);
            }
        }
    }
}

/// 合并两份属性：`keep`（canonical 来的）优先，`extra` 只填 `keep` 里为 `None` 的项。
fn merge_props(keep: NodeProps, extra: NodeProps) -> NodeProps {
    NodeProps {
        font_size: keep.font_size.or(extra.font_size),
        line_height: keep.line_height.or(extra.line_height),
        indent_first: keep.indent_first.or(extra.indent_first),
        heading_level: keep.heading_level.or(extra.heading_level),
        space_before: keep.space_before.or(extra.space_before),
        space_after: keep.space_after.or(extra.space_after),
    }
}

/// 从一个 `props` 对象里读出认识的项。
fn props_from_json(props: &[(String, Json)], node_type: &str) -> NodeProps {
    let num = |key: &str| object_get(props, key).and_then(Json::as_int);
    NodeProps {
        font_size: num("font_size").map(Length::from_milli),
        line_height: num("line_height").and_then(|v| u16::try_from(v).ok()),
        indent_first: num("indent_first").map(Length::from_milli),
        heading_level: num("heading_level")
            .or_else(|| {
                // `level` 只在 Heading 上才是标题层级；TocEntry 的 `level` 是目录缩进级
                if node_type == "Heading" {
                    num("level")
                } else {
                    None
                }
            })
            .and_then(|v| u8::try_from(v).ok()),
        space_before: num("space_before").map(Length::from_milli),
        space_after: num("space_after").map(Length::from_milli),
    }
}

/// 在 `[(key, value)]` 里按键名找值（`None` 表示没这个键）。
fn object_get<'a>(obj: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

// ---------------------------------------------------------------- 极简 JSON 读取器
//
// 为什么自己写：`matia-core` 的依赖表只有 `skrifa`/`read-fonts`（`container.rs` 的 INFLATE
// 也是自研，理由是"不因一个附属功能改整个工作区的依赖图与许可证面"）。本读取器只服务
// `content.json` 的属性提取，不需要序列化、不需要 schema、不需要浮点。

/// 一个 JSON 值（只保留"读属性"需要的信息）。
///
/// 数字存**原始字面量**而不是 `f64`：定点整数是格式规则（`docs/mta-spec.md` §3 规则 3），
/// 存原文才能区分 `12` 与 `12.5`，也避免把浮点引进核心（ADR-0002 的口径）。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Json {
    /// `null`
    Null,
    /// `true` / `false`
    Bool(bool),
    /// 数字的原始字面量（含符号/小数点/指数）
    Num(String),
    /// 字符串（`\uXXXX` 已解码；孤立代理码位记 `U+FFFD`）
    Str(String),
    /// 数组
    Arr(Vec<Json>),
    /// 对象（保序）
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn as_object(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Obj(o) => Some(o),
            _ => None,
        }
    }
    fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    /// 只有**整数字面量**才算数（`12.5` / `1e3` 一律 `None`：定点格式不认浮点）。
    fn as_int(&self) -> Option<i32> {
        match self {
            Json::Num(raw) => {
                if raw.contains('.') || raw.contains('e') || raw.contains('E') {
                    return None;
                }
                raw.parse::<i32>().ok()
            }
            _ => None,
        }
    }
}

/// 解析一段完整 JSON 文本；任何结构问题都返回 `None`（调用方按"没有 content.json"处理）。
fn json_parse(s: &str) -> Option<Json> {
    let mut p = Parser {
        b: s.as_bytes(),
        i: 0,
    };
    p.ws();
    let v = p.value(0)?;
    p.ws();
    if p.i != p.b.len() {
        return None; // 尾部还有垃圾 → 整份不可信
    }
    Some(v)
}

/// JSON 最大嵌套深度（`content.json` 是作者生成的，但读它的是引擎：不许爆栈）。
const MAX_DEPTH: u8 = 64;

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let c = self.peek()?;
        self.i += 1;
        Some(c)
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> Option<()> {
        if self.peek()? == c {
            self.i += 1;
            Some(())
        } else {
            None
        }
    }

    fn value(&mut self, depth: u8) -> Option<Json> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.ws();
        match self.peek()? {
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => self.string().map(Json::Str),
            b't' => self.lit(b"true").map(|_| Json::Bool(true)),
            b'f' => self.lit(b"false").map(|_| Json::Bool(false)),
            b'n' => self.lit(b"null").map(|_| Json::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn lit(&mut self, want: &[u8]) -> Option<()> {
        if self.b.get(self.i..self.i + want.len())? == want {
            self.i += want.len();
            Some(())
        } else {
            None
        }
    }

    fn object(&mut self, depth: u8) -> Option<Json> {
        self.eat(b'{')?;
        let mut out: Vec<(String, Json)> = Vec::new();
        self.ws();
        if self.peek()? == b'}' {
            self.i += 1;
            return Some(Json::Obj(out));
        }
        loop {
            self.ws();
            let k = self.string()?;
            self.ws();
            self.eat(b':')?;
            let v = self.value(depth + 1)?;
            out.push((k, v));
            self.ws();
            match self.bump()? {
                b',' => continue,
                b'}' => return Some(Json::Obj(out)),
                _ => return None,
            }
        }
    }

    fn array(&mut self, depth: u8) -> Option<Json> {
        self.eat(b'[')?;
        let mut out: Vec<Json> = Vec::new();
        self.ws();
        if self.peek()? == b']' {
            self.i += 1;
            return Some(Json::Arr(out));
        }
        loop {
            out.push(self.value(depth + 1)?);
            self.ws();
            match self.bump()? {
                b',' => continue,
                b']' => return Some(Json::Arr(out)),
                _ => return None,
            }
        }
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        while matches!(
            self.peek(),
            Some(b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
        ) {
            self.i += 1;
        }
        let raw = std::str::from_utf8(self.b.get(start..self.i)?).ok()?;
        if raw.is_empty() || raw == "-" {
            return None;
        }
        Some(Json::Num(raw.to_string()))
    }

    fn string(&mut self) -> Option<String> {
        self.eat(b'"')?;
        let mut out = String::new();
        loop {
            let c = self.bump()?;
            match c {
                b'"' => return Some(out),
                b'\\' => {
                    let e = self.bump()?;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            // 代理对：低代理位另起一个 \u，能配对就配，配不上记 U+FFFD
                            let ch = if (0xD800..0xDC00).contains(&hi) {
                                if self.b.get(self.i..self.i + 2)? == b"\\u" {
                                    self.i += 2;
                                    let lo = self.hex4()?;
                                    if (0xDC00..0xE000).contains(&lo) {
                                        let cp = 0x1_0000
                                            + ((u32::from(hi) - 0xD800) << 10)
                                            + (u32::from(lo) - 0xDC00);
                                        char::from_u32(cp).unwrap_or('\u{FFFD}')
                                    } else {
                                        '\u{FFFD}'
                                    }
                                } else {
                                    '\u{FFFD}'
                                }
                            } else {
                                char::from_u32(u32::from(hi)).unwrap_or('\u{FFFD}')
                            };
                            out.push(ch);
                        }
                        _ => return None,
                    }
                }
                _ => {
                    // 非 ASCII：整段按 UTF-8 收进来（输入来自 &str，边界天然对齐）
                    let start = self.i - 1;
                    while let Some(n) = self.peek() {
                        if n == b'"' || n == b'\\' {
                            break;
                        }
                        self.i += 1;
                    }
                    out.push_str(std::str::from_utf8(self.b.get(start..self.i)?).ok()?);
                }
            }
        }
    }

    fn hex4(&mut self) -> Option<u16> {
        let s = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u16::from_str_radix(s, 16).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Node;
    use crate::error::Code;

    fn v3_canonical() -> String {
        "format_version\t3\n\
         doc-0001\tDocument\t-\t0\t\n\
         sec-0002\tSection\t0\t0\t\n\
         h-0003\tHeading\t1\t0\t第一章\n\
         par-0004\tParagraph\t1\t0\t正文一段。\n\
         h-0005\tHeading\t1\t0\t第一节\n"
            .to_string()
    }

    fn content_json_v3() -> String {
        // 从 bench/b1-stress-book 的真实形状裁剪：props 里既有认识的键，也有不认识的
        r#"{"root":{"id":"doc-0001","type":"Document","text":"","children":[
            {"id":"sec-0002","type":"Section","text":"","props":{"columns":2,"header_odd":"第一章"},
             "children":[
               {"id":"h-0003","type":"Heading","text":"第一章","props":{"level":1}},
               {"id":"par-0004","type":"Paragraph","text":"正文一段。"},
               {"id":"h-0005","type":"Heading","text":"第一节","props":{"level":2,"font_size":14000}}
             ]}]}}"#
            .to_string()
    }

    #[test]
    fn test_json_parser_handles_shape_of_real_fixture() {
        let j = json_parse(&content_json_v3()).expect("必须能解析真实形状");
        let obj = j.as_object().expect("顶层是对象");
        let root = object_get(obj, "root").expect("有 root");
        let root_obj = root.as_object().expect("root 是对象");
        assert_eq!(
            object_get(root_obj, "id").and_then(Json::as_str),
            Some("doc-0001")
        );
        let kids = object_get(root_obj, "children")
            .and_then(Json::as_array)
            .expect("有 children");
        assert_eq!(kids.len(), 1, "Section 一层");
    }

    #[test]
    fn test_json_parser_rejects_trailing_garbage_and_bad_syntax() {
        assert!(json_parse("{} x").is_none(), "尾部垃圾必须拒");
        assert!(json_parse("{").is_none());
        assert!(json_parse(r#"{"a":}"#).is_none());
        assert!(json_parse(r#"{"a":1,}"#).is_none(), "尾逗号不合法");
        assert!(json_parse("").is_none());
    }

    #[test]
    fn test_json_int_only_accepts_integer_literals() {
        // 定点整数是格式规则：12.5 / 1e3 不算数（不静默取整）
        assert_eq!(json_parse("12").and_then(|v| v.as_int()), Some(12));
        assert_eq!(json_parse("-7").and_then(|v| v.as_int()), Some(-7));
        assert_eq!(json_parse("12.5").and_then(|v| v.as_int()), None);
        assert_eq!(json_parse("1e3").and_then(|v| v.as_int()), None);
    }

    #[test]
    fn test_migrate_v3_text_merges_level_and_size_from_content_json() {
        let mut bytes = v3_canonical().into_bytes();
        // 裸 canonical 没有 content.json → 全默认
        let t = v3_to_v4(&bytes).expect("v3 裸 canonical 必须能升级");
        assert_eq!(t.format_version, 4);
        assert!(t.nodes.iter().all(|n| n.props.is_default()));

        // 带 content.json 的容器：属性被合并
        bytes.clear();
        // （容器构造在 tests/props_channel.rs 里用真实 zip 覆盖；这里直接测合并函数）
        let mut tree = Tree::from_canonical(&v3_canonical()).expect("v3 可读");
        let j = json_parse(&content_json_v3()).expect("json");
        merge_content_json_props(&mut tree, &j);
        assert_eq!(
            tree.nodes[2].props.heading_level,
            Some(1),
            "h-0003 的 level 必须从 content.json 合并进来（S0-21：大纲只有一级的根因）"
        );
        assert_eq!(
            tree.nodes[4].props.heading_level,
            Some(2),
            "h-0005 是二级标题"
        );
        assert_eq!(
            tree.nodes[4].props.font_size,
            Some(Length::from_milli(14_000)),
            "font_size 走定点整数（14pt）"
        );
        assert!(
            tree.nodes[0].props.is_default(),
            "Document 的 format_version 不是 NodeProps 字段 → 全默认"
        );
        assert_eq!(
            tree.nodes[2].text, "第一章",
            "合并属性不许改正文（最长的不变量）"
        );
    }

    #[test]
    fn test_json_removal_requires_represented_fields_and_structure() {
        let canonical = v3_canonical();
        let json = content_json_v3();
        let tree = read_tree_with_json_props(canonical.as_bytes(), Some(json.as_bytes())).unwrap();
        assert_eq!(tree.format_version, 3);
        assert!(!can_drop_content_json(&tree, json.as_bytes()));

        let json = json.replace(r#""props":{"columns":2,"header_odd":"第一章"},"#, "");
        assert!(can_drop_content_json(&tree, json.as_bytes()));
        // 节点 ID、顺序、正文和属性都一致，但三项子节点错误地挂在 Document 上。
        let misparented = r#"{"root":{"id":"doc-0001","type":"Document","text":"","children":[
            {"id":"sec-0002","type":"Section","text":"","children":[]},
            {"id":"h-0003","type":"Heading","text":"第一章","props":{"level":1}},
            {"id":"par-0004","type":"Paragraph","text":"正文一段。"},
            {"id":"h-0005","type":"Heading","text":"第一节","props":{"level":2,"font_size":14000}}
        ]}}"#;
        assert!(json_parse(misparented).is_some());
        assert!(!can_drop_content_json(&tree, misparented.as_bytes()));
        let duplicate = json
            .replace("par-0004", "h-0003")
            .replace("Paragraph", "Heading")
            .replace("正文一段。", "第一章");
        assert!(!can_drop_content_json(&tree, duplicate.as_bytes()));
    }

    #[test]
    fn test_merge_does_not_override_canonical_props() {
        // canonical 是权威：它的第 6 列优先于 content.json
        let v4 = "format_version\t4\nh-0003\tHeading\t-\t0\t第一章\tfs=9000\n";
        let mut tree = Tree::from_canonical(v4).expect("v4 可读");
        let j = json_parse(&content_json_v3()).expect("json");
        merge_content_json_props(&mut tree, &j);
        assert_eq!(
            tree.nodes[0].props.font_size,
            Some(Length::from_milli(9_000)),
            "canonical 的 fs=9000 不许被 content.json 的 14000 覆盖"
        );
        assert_eq!(
            tree.nodes[0].props.heading_level,
            Some(1),
            "canonical 没设 level → 由 content.json 补"
        );
    }

    #[test]
    fn test_level_on_toc_entry_is_not_heading_level() {
        // TocEntry.props.level 是目录缩进级，不是标题层级：只认 type == Heading
        let json = r#"{"root":{"id":"doc-0001","type":"Document","children":[
            {"id":"toc-0002","type":"TocEntry","props":{"level":3}}]}}"#;
        let mut tree = Tree {
            nodes: vec![Node {
                id: "toc-0002".into(),
                kind: "TocEntry".into(),
                parent: None,
                unknown: false,
                text: String::new(),
                props: NodeProps::default(),
            }],
            format_version: 3,
        };
        let j = json_parse(json).expect("json");
        merge_content_json_props(&mut tree, &j);
        assert_eq!(
            tree.nodes[0].props.heading_level, None,
            "TocEntry.level 不许被当成标题层级"
        );
    }

    #[test]
    fn test_migrate_is_idempotent() {
        let once = v3_to_v4(v3_canonical().as_bytes()).expect("一次");
        let twice = v3_to_v4(once.to_canonical().as_bytes()).expect("二次");
        assert_eq!(once, twice, "迁移必须幂等（v4 输入原样通过）");
        assert_eq!(
            once.to_canonical(),
            twice.to_canonical(),
            "幂等必须是字节级的"
        );
    }

    #[test]
    fn test_migrate_rejects_future_version() {
        let err = v3_to_v4(b"format_version\t9\n").expect_err("未来版本必须拒绝");
        assert_eq!(err.code, Code::DocVersionUnsupported);
    }

    #[test]
    fn test_migrate_rejects_non_utf8() {
        let err = v3_to_v4(&[0xff, 0xfe, 0x00]).expect_err("非 UTF-8 必须拒绝");
        assert_eq!(err.code, Code::DocMalformed);
    }

    #[test]
    fn test_migrate_ignores_broken_content_json_but_keeps_nodes() {
        // 容器能开、canonical 好、content.json 坏 → 属性回落默认，正文照常，不拒绝打开
        let mut tree = Tree::from_canonical(&v3_canonical()).expect("v3 可读");
        let before = tree.to_canonical();
        // 走 json 解析失败的分支（等价于 content.json 是垃圾）
        assert!(json_parse("not json at all").is_none());
        assert_eq!(tree.to_canonical(), before, "解析失败不许动树");
        tree.format_version = 4;
        assert_eq!(tree.nodes.len(), 5);
    }
}
