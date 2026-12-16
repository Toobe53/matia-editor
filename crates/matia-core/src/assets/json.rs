// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors

use super::{AssetError, AssetValue as Value};
use std::{collections::BTreeMap, fmt::Write};

pub(crate) fn parse(text: &str) -> Result<Value, AssetError> {
    let mut parser = Parser { rest: text };
    let result = parser.value(0)?;
    parser.whitespace();
    if !parser.rest.is_empty() {
        return Err(error("根值后有多余内容"));
    }
    Ok(result)
}

fn error(message: &str) -> AssetError {
    AssetError::InvalidJson(message.into())
}

struct Parser<'a> {
    rest: &'a str,
}

impl Parser<'_> {
    fn whitespace(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n']);
    }

    fn eat(&mut self, token: &str) -> bool {
        if let Some(rest) = self.rest.strip_prefix(token) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.rest.chars().next()?;
        self.rest = &self.rest[ch.len_utf8()..];
        Some(ch)
    }

    fn value(&mut self, depth: u8) -> Result<Value, AssetError> {
        if depth >= 64 {
            return Err(error("JSON 嵌套过深"));
        }
        self.whitespace();
        match self.rest.as_bytes().first() {
            Some(b'{') => self.object(depth + 1),
            Some(b'[') => self.array(depth + 1),
            Some(b'"') => self.string().map(Value::Text),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b't') if self.eat("true") => Ok(Value::Bool(true)),
            Some(b'f') if self.eat("false") => Ok(Value::Bool(false)),
            Some(b'n') if self.eat("null") => Ok(Value::Null),
            _ => Err(error("需要合法的 JSON 值")),
        }
    }

    fn object(&mut self, depth: u8) -> Result<Value, AssetError> {
        self.eat("{");
        self.whitespace();
        let mut object = BTreeMap::new();
        if !self.eat("}") {
            loop {
                let key = self.string()?;
                self.whitespace();
                if !self.eat(":") {
                    return Err(error("对象属性缺少冒号"));
                }
                if object.insert(key, self.value(depth)?).is_some() {
                    return Err(error("对象属性重复"));
                }
                if !self.more("}")? {
                    break;
                }
            }
        }
        Ok(Value::Object(object))
    }

    fn array(&mut self, depth: u8) -> Result<Value, AssetError> {
        self.eat("[");
        self.whitespace();
        let mut array = Vec::new();
        if !self.eat("]") {
            loop {
                array.push(self.value(depth)?);
                if !self.more("]")? {
                    break;
                }
            }
        }
        Ok(Value::List(array))
    }

    fn more(&mut self, end: &str) -> Result<bool, AssetError> {
        self.whitespace();
        if self.eat(end) {
            return Ok(false);
        }
        if !self.eat(",") {
            return Err(error("缺少逗号或结束符"));
        }
        self.whitespace();
        Ok(true)
    }

    fn number(&mut self) -> Result<Value, AssetError> {
        let start = self.rest;
        self.eat("-");
        let digits = self.rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || (digits > 1 && self.rest.starts_with('0')) {
            return Err(error("整数格式无效"));
        }
        self.rest = &self.rest[digits..];
        if self.rest.starts_with(['.', 'e', 'E']) {
            return Err(error("数值必须为整数"));
        }
        start[..start.len() - self.rest.len()]
            .parse()
            .map(Value::Integer)
            .map_err(|_| error("整数超出范围"))
    }

    fn string(&mut self) -> Result<String, AssetError> {
        if !self.eat("\"") {
            return Err(error("需要 JSON 字符串"));
        }
        let mut out = String::new();
        while let Some(ch) = self.next() {
            match ch {
                '"' => return Ok(out),
                '\\' => out.push(self.escape()?),
                '\0'..='\u{1f}' => return Err(error("字符串包含未转义控制字符")),
                _ => out.push(ch),
            }
        }
        Err(error("字符串未闭合"))
    }

    fn hex(&mut self) -> Result<u32, AssetError> {
        let mut code = 0;
        for _ in 0..4 {
            let digit = self.next().and_then(|ch| ch.to_digit(16));
            code = code * 16 + digit.ok_or_else(|| error("无效的 Unicode 转义"))?;
        }
        Ok(code)
    }

    fn escape(&mut self) -> Result<char, AssetError> {
        match self.next() {
            Some(ch @ ('"' | '\\' | '/')) => Ok(ch),
            Some('b') => Ok('\u{8}'),
            Some('f') => Ok('\u{c}'),
            Some('n') => Ok('\n'),
            Some('r') => Ok('\r'),
            Some('t') => Ok('\t'),
            Some('u') => {
                let mut code = self.hex()?;
                if (0xd800..=0xdbff).contains(&code) {
                    if !self.eat("\\u") {
                        return Err(error("缺少低位代理码"));
                    }
                    let low = self.hex()?;
                    if !(0xdc00..=0xdfff).contains(&low) {
                        return Err(error("低位代理码无效"));
                    }
                    code = 0x10000 + (code - 0xd800) * 1024 + low - 0xdc00;
                }
                char::from_u32(code).ok_or_else(|| error("无效的 Unicode 转义"))
            }
            _ => Err(error("无效的字符转义")),
        }
    }
}

pub(crate) fn encode(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value);
    out
}

fn write_value(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Value::Integer(value) => {
            let _ = write!(out, "{value}");
        }
        Value::Text(text) => write_string(out, text),
        Value::List(values) => {
            out.push('[');
            for (i, value) in values.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(out, value);
            }
            out.push(']');
        }
        Value::Object(fields) => {
            out.push('{');
            for (i, (key, value)) in fields.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(out, key);
                out.push(':');
                write_value(out, value);
            }
            out.push('}');
        }
    }
}

fn write_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\0'..='\u{1f}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(ch));
            }
            _ => out.push(ch),
        }
    }
    out.push('"');
}
