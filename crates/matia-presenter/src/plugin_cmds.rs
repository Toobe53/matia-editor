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
//!   以及配套的**纯函数求值器**（[`eval_when`] / [`when_visible`]，R-28③）；
//!   求值上下文由宿主（桌面壳）每帧构造后传入，本模块不访问文档、不做 IO。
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
    /// 命令级 `when` 的求值入口（R-28 收口，plugin-ui-extension §4.3 括号语义）。
    ///
    /// 复用唯一实现 [`when_visible`]（= [`parse_when`] + [`eval_when`]，没有第二套解析/
    /// 求值）：`when` 为 `None` → 恒 `true`（负控制）；求值上下文由宿主构造后传入，
    /// 本方法不访问文档、不做 IO、不执行代码。
    ///
    /// 命令菜单项/工具栏按钮各有自己的 `when`；这里是**命令自身**的可用性
    /// （`plugin-spec.md` §8.1），命令面板候选按它过滤（§4.3：不满足 → **隐藏**）。
    pub fn when_satisfied(&self, ctx: &WhenContext<'_>) -> bool {
        when_visible(self.when.as_deref(), ctx)
    }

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

    /// 按当前上下文过滤命令表（R-28 收口）：只返回 `when` 求值为 `true` 的命令，
    /// 顺序不变（= 注册顺序）。
    ///
    /// 语义（plugin-ui-extension §4.3）：命令级 `when=false` **隐藏**（不出现在返回值里，
    /// 因此命令面板/快捷键都不可达），而不是灰显。无 `when` 的命令**恒在**（负控制）。
    /// 每条命令走 [`PluginCommand::when_satisfied`]（同一个 [`when_visible`] 实现）；
    /// 上下文由宿主构造——菜单、工具栏、命令面板必须传**同一份** [`WhenContext`]，
    /// 否则同一条 `when` 在不同 UI 落点会得到不同结果。
    pub fn visible_commands(&self, ctx: &WhenContext<'_>) -> Vec<&PluginCommand> {
        self.commands
            .iter()
            .filter(|command| command.when_satisfied(ctx))
            .collect()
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

// ---------------------------------------------------------------- when 求值 (R-28③)
//
// 规格：`plugin-ui-extension.md` §2.2（v1 只允许 3 种单谓词）与 §4.3（可见性）。
//
// 求值是**纯函数**：不 eval 代码、不访问文档、不做 IO；真值来源（当前选中的节点类型 /
// 文档里存在的类型 / 当前导出格式）由宿主每帧构造进 [`WhenContext`]。UI 校验器
// （[`crate::ui_desc::parse_ui_when`]）在**解析期**就把 AST 收窄到这 3 种形态，所以本
// 求值器只认这 3 种形态；其它形态（`and`/`or`/`not`/裸路径/`!=`）没有对应的宿主真值
// 来源，按 §2.2 末尾「求值失败按 false 处理」返回 `false`——不 panic、不猜。

/// `selection.kind == "<Kind>"` 的左值路径（§2.2 第 1 行）。
const WHEN_PATH_SELECTION_KIND: &str = "selection.kind";
/// `doc.has_kind("<Kind>")` 的谓词路径（§2.2 第 2 行）。
const WHEN_PATH_DOC_HAS_KIND: &str = "doc.has_kind";
/// `export.format == "<format>"` 的左值路径（§2.2 第 3 行）。
const WHEN_PATH_EXPORT_FORMAT: &str = "export.format";

/// `when` 求值上下文：**宿主提供的纯数据**（求值器因此保持纯函数、不碰文档/不做 IO）。
///
/// 每个字段是 §2.2 一种单谓词的"真值来源"；取不到时是 `None`/空切片，对应谓词求值为
/// `false`（§2.2："求值失败（例如当前没有导出任务）按 false 处理，不 panic、不报错"）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WhenContext<'a> {
    /// 当前选区（或光标所在块）的节点类型（`selection.kind == "…"` 的真值来源）。
    ///
    /// `None` = 没有选区/没有编辑层/光标不在任何块上 → 该谓词为 `false`。
    pub selection_kind: Option<&'a str>,
    /// 文档里**存在**的节点类型（`doc.has_kind("…")` 的真值来源）。
    ///
    /// 无序、允许重复（求值只做"包含"查询）；空切片 = 文档里没有任何类型 → `false`。
    pub doc_kinds: &'a [&'a str],
    /// 当前导出目标格式（`export.format == "…"` 的真值来源），如 `"pdf"`。
    ///
    /// `None` = 当前没有导出目标 → 该谓词为 `false`。
    pub export_format: Option<&'a str>,
}

/// 求值一个**已解析**的 `when` 谓词（§2.2 的 3 种单谓词）：
///
/// | AST | 为 `true` 的条件 |
/// |---|---|
/// | `selection.kind == "<Kind>"` | [`WhenContext::selection_kind`] `== Some("<Kind>")` |
/// | `doc.has_kind("<Kind>")` | [`WhenContext::doc_kinds`] 包含 `"<Kind>"` |
/// | `export.format == "<format>"` | [`WhenContext::export_format`] `== Some("<format>")` |
///
/// 其余 AST 形态（`and`/`or`/`not`/裸路径/`!=`/整数或布尔右值）在 UI 校验期已被
/// [`crate::ui_desc::parse_ui_when`] 拒掉；万一从别处进来（例如命令表的宽文法），本函数
/// 按 §2.2「求值失败按 false 处理」返回 `false`。**不 panic、无分配、无代码执行。**
pub fn eval_when(expr: &WhenExpr, ctx: &WhenContext<'_>) -> bool {
    match expr {
        WhenExpr::Call { path, arg } if path == WHEN_PATH_DOC_HAS_KIND => {
            ctx.doc_kinds.contains(&arg.as_str())
        }
        WhenExpr::Compare {
            path,
            op: WhenCompareOp::Eq,
            value: WhenValue::Str(want),
        } => match path.as_str() {
            WHEN_PATH_SELECTION_KIND => ctx.selection_kind == Some(want.as_str()),
            WHEN_PATH_EXPORT_FORMAT => ctx.export_format == Some(want.as_str()),
            _ => false,
        },
        _ => false,
    }
}

/// 菜单/工具栏过滤入口：`when` **原文** → 是否可见/可用（§2.2 + §4.3）。
///
/// - `None`（描述符里没有 `when` 字段）→ **永远 `true`**（无条件 = 恒可见）；
/// - 空串/全空白 → 同 `None`（纵深防御：UI 校验器本就会拒空串条目、命令表解析器也会把
///   空串判 `Empty`；这里不 panic、不报错，按"没有条件"处理）；
/// - 解析失败 → `false`（纵深防御：坏数据不该 panic，也不该把条目当"恒可见"放出去）；
/// - 解析成功 → [`eval_when`]。
///
/// 解析器与求值器都是本模块的**同一实现**（无第二套）：UI 校验器在加载期用
/// [`parse_ui_when`](crate::ui_desc::parse_ui_when) 验过语法，运行期再做一次
/// [`parse_when`] 属于小表达式（UI 上限 256 字节 / 解析器上限 1024 字节）的廉价
/// 纵深防御，不在求值器里缓存 AST。
pub fn when_visible(when: Option<&str>, ctx: &WhenContext<'_>) -> bool {
    let Some(text) = when else {
        return true;
    };
    if text.trim().is_empty() {
        return true;
    }
    match parse_when(text) {
        Ok(expr) => eval_when(&expr, ctx),
        Err(_) => false,
    }
}
