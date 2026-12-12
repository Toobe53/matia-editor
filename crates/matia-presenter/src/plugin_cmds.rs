//! 插件动态命令表（T-064）：与内置 230 条 `registry()` **并列、不混**。
//!
//! 规则（`plugin-spec.md` §8.1 / §8.5、`work-split.md` 的 T-064 行）：
//!
//! - 命令 ID 一律 `plugin.<plugin_id>.<name>`，形状
//!   `^plugin\.[a-z][a-z0-9_]{1,31}\.[a-z][a-z0-9_.-]{0,47}$`；
//! - **永不进入**内置 [`crate::commands::registry()`]：内置表是三端一致性的锚
//!   （`COMMAND_COUNT == 230`），插件命令是运行期数据；
//! - 标题按 locale 回落：`locale → 语言主标签 → en → "*" → id`；
//! - `when` **只允许声明式谓词**（无 `eval`）：本模块给最小文法与解析器，
//!   不做求值——求值是宿主接线后的事。
use std::collections::BTreeMap;
use std::fmt;

use crate::plugin_desc::{PluginCommandDecl, PluginDescError};

/// `when` 谓词的最大长度（字节）。声明式条件是一行小表达式；超长直接拒绝，
/// 避免病态输入把解析器拖进深递归（**不 panic**，不栈溢出）。
pub const MAX_WHEN_LEN: usize = 1024;
/// `when` 谓词的最大嵌套深度（`not` / 括号）。超过即拒绝。
pub const MAX_WHEN_DEPTH: usize = 16;

/// 声明式谓词的比较运算符。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhenCompareOp {
    /// `==`
    Eq,
    /// `!=`
    NotEq,
}

/// 声明式谓词的右值：只允许**字面量**，不允许表达式/函数调用结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhenValue {
    /// 字符串字面量（`"Exercise"`）
    Str(String),
    /// 十进制整数字面量（`3` / `-1`）；数值不走浮点（ADR-0002 的精神）
    Int(i64),
    /// 布尔字面量（`true` / `false`）
    Bool(bool),
}

/// 声明式谓词 AST（**数据，不是代码**；本模块只解析，不求值）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhenExpr {
    /// 裸路径：`has_selection` / `selection`（真值判定）
    Path(String),
    /// 一元判定调用：`doc.has_kind("Table")`
    Call {
        /// 谓词路径（如 `doc.has_kind`）
        path: String,
        /// 字符串参数（规格里的例子都只带一个字符串参数）
        arg: String,
    },
    /// 比较：`selection.kind == "Exercise"` / `export.format != "pdf"`
    Compare {
        /// 左值路径
        path: String,
        /// 运算符
        op: WhenCompareOp,
        /// 右值字面量
        value: WhenValue,
    },
    /// `not <expr>`
    Not(Box<WhenExpr>),
    /// `<lhs> and <rhs>`
    And(Box<WhenExpr>, Box<WhenExpr>),
    /// `<lhs> or <rhs>`
    Or(Box<WhenExpr>, Box<WhenExpr>),
}

/// `when` 解析失败的原因（带原文字节偏移，供清单报错定位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhenErrorKind {
    /// 输入为空（或只有空白）
    Empty,
    /// 还缺 token 输入就结束了
    UnexpectedEnd,
    /// 出现了文法之外的字符
    UnexpectedChar,
    /// 字符串字面量没有闭合
    UnterminatedString,
    /// 字符串字面量里用了不支持的转义
    UnsupportedEscape,
    /// 整数字面量非法/越界
    BadNumber,
    /// 出现了文法不允许的 token（如裸字符串、`true` 当根表达式、尾部多余内容）
    UnexpectedToken,
    /// 嵌套超过 [`MAX_WHEN_DEPTH`]
    TooDeep,
    /// 超过 [`MAX_WHEN_LEN`] 字节
    TooLong,
}

/// `when` 谓词解析错误：原因 + 原文字节偏移（**不 panic**）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WhenError {
    /// 失败原因
    pub kind: WhenErrorKind,
    /// 在原字符串里的字节偏移（`text.len()` 表示"到结尾都缺 token"）
    pub offset: usize,
}

impl fmt::Display for WhenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "when 谓词解析失败：{:?}（偏移 {}）",
            self.kind, self.offset
        )
    }
}

impl std::error::Error for WhenError {}

/// 命令表错误：描述符形状 / `when` 语法 / 重复注册。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginCommandError {
    /// 描述符形状不合法（plugin_id / 命令名 / 完整 ID）
    Decl(PluginDescError),
    /// `when` 谓词语法不合法
    When(WhenError),
    /// 同一个命令 ID 重复注册
    DuplicateId {
        /// 冲突的命令 ID
        id: String,
    },
}

impl fmt::Display for PluginCommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PluginCommandError::Decl(error) => write!(f, "{error}"),
            PluginCommandError::When(error) => write!(f, "{error}"),
            PluginCommandError::DuplicateId { id } => {
                write!(f, "插件命令 ID `{id}` 重复注册（同一插件内 name 必须唯一）")
            }
        }
    }
}

impl std::error::Error for PluginCommandError {}

impl From<PluginDescError> for PluginCommandError {
    fn from(error: PluginDescError) -> Self {
        PluginCommandError::Decl(error)
    }
}

impl From<WhenError> for PluginCommandError {
    fn from(error: WhenError) -> Self {
        PluginCommandError::When(error)
    }
}

/// 一条**已注册**的插件命令（数据形状与 `plugin-spec.md` §8.1 的 `PluginCommand` 对齐）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCommand {
    /// 完整命令 ID（`plugin.<plugin_id>.<name>`）
    pub id: String,
    /// 归属插件 id
    pub plugin_id: String,
    /// 标题：locale → 文案（`"*"` 为回落）
    pub title: BTreeMap<String, String>,
    /// 归到内置分组或 `None` = 自己的子菜单
    pub group: Option<String>,
    /// 图标名
    pub icon: Option<String>,
    /// 快捷键
    pub shortcut: Option<String>,
    /// 可用性条件的**原文**（注册时已按声明式文法校验过）
    pub when: Option<String>,
}

impl PluginCommand {
    /// 按 locale 回落取标题：`locale → 语言主标签 → en → "*" → id`（§8.1）。
    ///
    /// 永不落空：最后一级回落到命令 ID，保证 UI 永远有可显示文本。
    pub fn title_for(&self, locale: &str) -> &str {
        if let Some(text) = self.title.get(locale) {
            return text;
        }
        let primary = locale.split(['-', '_']).next().unwrap_or(locale);
        if primary != locale {
            if let Some(text) = self.title.get(primary) {
                return text;
            }
        }
        if let Some(text) = self.title.get("en") {
            return text;
        }
        if let Some(text) = self.title.get("*") {
            return text;
        }
        &self.id
    }
}

/// 插件命令表：与内置 [`crate::commands::registry()`] 并列，**永不混入**其中。
///
/// 注册是显式的（插件加载/启用时由宿主调用）；禁用/卸载时调用
/// [`PluginCommandTable::remove_plugin`] 把该插件的命令整批摘掉。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PluginCommandTable {
    commands: Vec<PluginCommand>,
}

impl PluginCommandTable {
    /// 空表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 注册一条命令（校验 ID 形状与 `when` 语法；重复 ID 拒绝）。
    ///
    /// 失败时表**不变**（先构造再落表）。
    pub fn register(&mut self, decl: &PluginCommandDecl) -> Result<(), PluginCommandError> {
        let command = build_command(decl)?;
        if self.get(&command.id).is_some() {
            return Err(PluginCommandError::DuplicateId { id: command.id });
        }
        self.commands.push(command);
        Ok(())
    }

    /// 批量注册（清单级入口）：要么全部成功，要么表**不变**。
    pub fn register_all(&mut self, decls: &[PluginCommandDecl]) -> Result<(), PluginCommandError> {
        let mut staged = Vec::with_capacity(decls.len());
        for decl in decls {
            let command = build_command(decl)?;
            let duplicate_in_table = self.get(&command.id).is_some();
            let duplicate_in_batch = staged
                .iter()
                .any(|known: &PluginCommand| known.id == command.id);
            if duplicate_in_table || duplicate_in_batch {
                return Err(PluginCommandError::DuplicateId { id: command.id });
            }
            staged.push(command);
        }
        self.commands.extend(staged);
        Ok(())
    }

    /// 按 ID 查询。
    pub fn get(&self, id: &str) -> Option<&PluginCommand> {
        self.commands.iter().find(|command| command.id == id)
    }

    /// 枚举全部插件命令（注册顺序；供命令面板/菜单渲染）。
    pub fn commands(&self) -> &[PluginCommand] {
        &self.commands
    }

    /// 命令条数。
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    /// 表是否为空。
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// 按 locale 回落取某条命令的标题；命令不存在返回 `None`。
    pub fn titles(&self, id: &str, locale: &str) -> Option<&str> {
        self.get(id).map(|command| command.title_for(locale))
    }

    /// 摘掉某个插件的全部命令（禁用/卸载插件，§8.1）：返回摘掉的条数。
    pub fn remove_plugin(&mut self, plugin_id: &str) -> usize {
        let before = self.commands.len();
        self.commands
            .retain(|command| command.plugin_id != plugin_id);
        before - self.commands.len()
    }
}

/// 由清单声明构造命令：校验 ID 形状与 `when` 语法。
fn build_command(decl: &PluginCommandDecl) -> Result<PluginCommand, PluginCommandError> {
    let id = decl.command_id()?;
    if let Some(when) = &decl.when {
        parse_when(when)?;
    }
    Ok(PluginCommand {
        id,
        plugin_id: decl.plugin_id.clone(),
        title: decl.title.clone(),
        group: decl.group.clone(),
        icon: decl.icon.clone(),
        shortcut: decl.shortcut.clone(),
        when: decl.when.clone(),
    })
}

// ---------------------------------------------------------------- when 解析器
//
// 最小声明式文法（`plugin-spec.md` §8.1；**无 eval**）：
//
//   predicate := or
//   or        := and ("or" and)*
//   and       := unary ("and" unary)*
//   unary     := "not" unary | primary
//   primary   := "(" predicate ")"
//              | path "(" string ")"          // doc.has_kind("Table")
//              | path ("==" | "!=") value     // selection.kind == "Exercise"
//              | path                         // has_selection
//   value     := string | int | "true" | "false"
//   path      := [a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)*
//   string    := "..."（只支持 \" \\ \n \t 转义）
//   int       := -?[0-9]+

/// 解析 `when` 谓词（只解析、不求值；非法返回 [`WhenError`]，**不 panic**）。
pub fn parse_when(text: &str) -> Result<WhenExpr, WhenError> {
    if text.len() > MAX_WHEN_LEN {
        return Err(WhenError {
            kind: WhenErrorKind::TooLong,
            offset: MAX_WHEN_LEN,
        });
    }
    let mut parser = WhenParser {
        text,
        bytes: text.as_bytes(),
        pos: 0,
    };
    parser.skip_ws();
    if parser.pos >= parser.bytes.len() {
        return Err(parser.error(WhenErrorKind::Empty));
    }
    let expr = parser.parse_or(0)?;
    parser.skip_ws();
    if parser.pos < parser.bytes.len() {
        return Err(parser.error(WhenErrorKind::UnexpectedToken));
    }
    Ok(expr)
}

struct WhenParser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> WhenParser<'a> {
    fn error(&self, kind: WhenErrorKind) -> WhenError {
        WhenError {
            kind,
            offset: self.pos,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn parse_or(&mut self, depth: usize) -> Result<WhenExpr, WhenError> {
        self.check_depth(depth)?;
        let mut lhs = self.parse_and(depth)?;
        loop {
            self.skip_ws();
            if !self.eat_keyword("or") {
                return Ok(lhs);
            }
            let rhs = self.parse_and(depth + 1)?;
            lhs = WhenExpr::Or(Box::new(lhs), Box::new(rhs));
        }
    }

    fn parse_and(&mut self, depth: usize) -> Result<WhenExpr, WhenError> {
        self.check_depth(depth)?;
        let mut lhs = self.parse_unary(depth)?;
        loop {
            self.skip_ws();
            if !self.eat_keyword("and") {
                return Ok(lhs);
            }
            let rhs = self.parse_unary(depth + 1)?;
            lhs = WhenExpr::And(Box::new(lhs), Box::new(rhs));
        }
    }

    fn parse_unary(&mut self, depth: usize) -> Result<WhenExpr, WhenError> {
        self.check_depth(depth)?;
        self.skip_ws();
        if self.eat_keyword("not") {
            let inner = self.parse_unary(depth + 1)?;
            return Ok(WhenExpr::Not(Box::new(inner)));
        }
        self.parse_primary(depth)
    }

    fn parse_primary(&mut self, depth: usize) -> Result<WhenExpr, WhenError> {
        self.check_depth(depth)?;
        self.skip_ws();
        match self.bytes.get(self.pos).copied() {
            None => Err(self.error(WhenErrorKind::UnexpectedEnd)),
            Some(b'(') => {
                self.pos += 1;
                let inner = self.parse_or(depth + 1)?;
                self.skip_ws();
                match self.bytes.get(self.pos) {
                    Some(b')') => {
                        self.pos += 1;
                        Ok(inner)
                    }
                    Some(_) => Err(self.error(WhenErrorKind::UnexpectedToken)),
                    None => Err(self.error(WhenErrorKind::UnexpectedEnd)),
                }
            }
            Some(byte) if is_path_start(byte) => {
                let path = self.parse_path()?;
                self.skip_ws();
                if self.bytes.get(self.pos) == Some(&b'(') {
                    return self.parse_call(path);
                }
                if self.starts_with(b"==") || self.starts_with(b"!=") {
                    return self.parse_compare(path);
                }
                Ok(WhenExpr::Path(path))
            }
            Some(_) => Err(self.error(WhenErrorKind::UnexpectedChar)),
        }
    }

    fn parse_call(&mut self, path: String) -> Result<WhenExpr, WhenError> {
        self.pos += 1; // '('
        self.skip_ws();
        let arg = self.parse_string()?;
        self.skip_ws();
        match self.bytes.get(self.pos) {
            Some(b')') => {
                self.pos += 1;
                Ok(WhenExpr::Call { path, arg })
            }
            Some(_) => Err(self.error(WhenErrorKind::UnexpectedToken)),
            None => Err(self.error(WhenErrorKind::UnexpectedEnd)),
        }
    }

    fn parse_compare(&mut self, path: String) -> Result<WhenExpr, WhenError> {
        let op = if self.starts_with(b"==") {
            self.pos += 2;
            WhenCompareOp::Eq
        } else {
            self.pos += 2;
            WhenCompareOp::NotEq
        };
        self.skip_ws();
        let value = self.parse_value()?;
        Ok(WhenExpr::Compare { path, op, value })
    }

    fn parse_value(&mut self) -> Result<WhenValue, WhenError> {
        match self.bytes.get(self.pos).copied() {
            None => Err(self.error(WhenErrorKind::UnexpectedEnd)),
            Some(b'"') => Ok(WhenValue::Str(self.parse_string()?)),
            Some(byte) if byte == b'-' || byte.is_ascii_digit() => self.parse_int(),
            Some(_) => {
                if self.eat_keyword("true") {
                    Ok(WhenValue::Bool(true))
                } else if self.eat_keyword("false") {
                    Ok(WhenValue::Bool(false))
                } else {
                    Err(self.error(WhenErrorKind::UnexpectedToken))
                }
            }
        }
    }

    fn parse_path(&mut self) -> Result<String, WhenError> {
        let start = self.pos;
        while self.pos < self.bytes.len() {
            if is_path_byte(self.bytes[self.pos]) {
                self.pos += 1;
                continue;
            }
            if self.bytes[self.pos] == b'.' {
                self.pos += 1;
                match self.bytes.get(self.pos) {
                    Some(byte) if byte.is_ascii_lowercase() => {
                        self.pos += 1;
                    }
                    Some(_) => return Err(self.error(WhenErrorKind::UnexpectedChar)),
                    None => return Err(self.error(WhenErrorKind::UnexpectedEnd)),
                }
                continue;
            }
            break;
        }
        Ok(self.text[start..self.pos].to_string())
    }

    fn parse_string(&mut self) -> Result<String, WhenError> {
        match self.bytes.get(self.pos) {
            Some(b'"') => self.pos += 1,
            Some(_) => return Err(self.error(WhenErrorKind::UnexpectedToken)),
            None => return Err(self.error(WhenErrorKind::UnexpectedEnd)),
        }
        let mut out = String::new();
        loop {
            match self.bytes.get(self.pos).copied() {
                None => return Err(self.error(WhenErrorKind::UnterminatedString)),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    let escape_offset = self.pos;
                    self.pos += 1;
                    match self.bytes.get(self.pos).copied() {
                        Some(b'"') => out.push('"'),
                        Some(b'\\') => out.push('\\'),
                        Some(b'n') => out.push('\n'),
                        Some(b't') => out.push('\t'),
                        Some(_) => {
                            self.pos = escape_offset;
                            return Err(self.error(WhenErrorKind::UnsupportedEscape));
                        }
                        None => {
                            self.pos = escape_offset;
                            return Err(self.error(WhenErrorKind::UnterminatedString));
                        }
                    }
                    self.pos += 1;
                }
                Some(byte) if byte.is_ascii() && byte >= 0x20 => {
                    out.push(char::from(byte));
                    self.pos += 1;
                }
                Some(_) => {
                    // 非 ASCII 文案允许：按 UTF-8 逐字符推进。
                    let rest = &self.text[self.pos..];
                    let Some(ch) = rest.chars().next() else {
                        return Err(self.error(WhenErrorKind::UnterminatedString));
                    };
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    fn parse_int(&mut self) -> Result<WhenValue, WhenError> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == digits_start {
            return Err(self.error(WhenErrorKind::BadNumber));
        }
        self.text[start..self.pos]
            .parse::<i64>()
            .map(WhenValue::Int)
            .map_err(|_| WhenError {
                kind: WhenErrorKind::BadNumber,
                offset: start,
            })
    }

    fn eat_keyword(&mut self, keyword: &str) -> bool {
        if !self.starts_with(keyword.as_bytes()) {
            return false;
        }
        let next = self.pos + keyword.len();
        if let Some(byte) = self.bytes.get(next) {
            if is_path_byte(*byte) || *byte == b'.' {
                return false;
            }
        }
        self.pos = next;
        true
    }

    fn starts_with(&self, token: &[u8]) -> bool {
        self.bytes[self.pos..].starts_with(token)
    }

    fn check_depth(&self, depth: usize) -> Result<(), WhenError> {
        if depth > MAX_WHEN_DEPTH {
            Err(self.error(WhenErrorKind::TooDeep))
        } else {
            Ok(())
        }
    }
}

fn is_path_start(byte: u8) -> bool {
    byte.is_ascii_lowercase()
}

fn is_path_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
}
