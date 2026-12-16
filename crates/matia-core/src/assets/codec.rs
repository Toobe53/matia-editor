// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors

use std::collections::{BTreeMap, BTreeSet};

use super::{
    json, AssetError, AssetItem, AssetKind, AssetLibrary, AssetSlot, AssetValue as Value,
    Attribute, AttributeSpec, AttributeType, CapacityLimit, Constraint, ConstraintRule, Geometry,
    FORMAT,
};

type Fields = BTreeMap<String, Value>;
type Result<T> = std::result::Result<T, AssetError>;

impl AssetLibrary {
    /// 加载 v1 JSON，并在提供预期哈希时核对库中声明的值。
    ///
    /// 内容摘要的计算由调用方负责。此入口校验 SHA-256 文本格式并比较声明与预期值。
    pub fn from_json(input: &str, expected_hash: Option<&str>) -> Result<Self> {
        let mut root = object(json::parse(input)?)?;
        let format = take(&mut root, "format", text)?;
        if format != FORMAT {
            return Err(AssetError::UnsupportedFormat(format));
        }
        let hash = take(&mut root, "hash", text)?;
        if !valid_hash(&hash) || expected_hash.is_some_and(|hash| !valid_hash(hash)) {
            return Err(AssetError::InvalidHash);
        }
        if expected_hash.is_some_and(|expected| !hash.eq_ignore_ascii_case(expected)) {
            return Err(AssetError::HashMismatch);
        }
        let library = Self {
            id: take(&mut root, "id", identifier)?,
            name: take(&mut root, "name", text)?,
            version: take(&mut root, "version", identifier)?,
            hash,
            items: take(&mut root, "items", |v| array(v, item))?,
        };
        unique(library.items.iter().map(|item| item.id.as_str()))?;
        Ok(library)
    }

    /// 输出紧凑的 v1 JSON，属性键按字典序，列表保留声明顺序。
    pub fn to_json(&self) -> String {
        json::encode(&fields([
            ("format", string(FORMAT)),
            ("id", string(&self.id)),
            ("name", string(&self.name)),
            ("version", string(&self.version)),
            ("hash", string(&self.hash)),
            ("items", list(&self.items, encode_item)),
        ]))
    }
}

fn valid_hash(hash: &str) -> bool {
    hash.strip_prefix("sha256:")
        .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn invalid(message: impl Into<String>) -> AssetError {
    AssetError::InvalidJson(message.into())
}

fn unique<'a>(ids: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(invalid(format!("重复标识 {id}")));
        }
    }
    Ok(())
}

fn identifier(value: Value) -> Result<String> {
    let value = text(value)?;
    if !value.is_empty()
        && value
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || b"_.+-".contains(&ch))
    {
        Ok(value)
    } else {
        Err(invalid("标识字段只能含字母、数字及 _.+-"))
    }
}

fn is_attr_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn attr_key(value: Value) -> Result<String> {
    let key = text(value)?;
    if is_attr_key(&key) {
        Ok(key)
    } else {
        Err(invalid("属性名须匹配 [a-z][a-z0-9_]*"))
    }
}

fn text(value: Value) -> Result<String> {
    if let Value::Text(value) = value {
        Ok(value)
    } else {
        Err(invalid("需要字符串"))
    }
}

fn integer(value: Value) -> Result<i64> {
    if let Value::Integer(value) = value {
        Ok(value)
    } else {
        Err(invalid("需要整数"))
    }
}

fn object(value: Value) -> Result<Fields> {
    if let Value::Object(value) = value {
        Ok(value)
    } else {
        Err(invalid("需要对象"))
    }
}

fn boolean(value: Value) -> Result<bool> {
    if let Value::Bool(value) = value {
        Ok(value)
    } else {
        Err(invalid("需要布尔值"))
    }
}

fn array<T>(value: Value, convert: impl Fn(Value) -> Result<T>) -> Result<Vec<T>> {
    if let Value::List(value) = value {
        value.into_iter().map(convert).collect()
    } else {
        Err(invalid("需要数组"))
    }
}

fn take<T>(fields: &mut Fields, key: &str, convert: impl FnOnce(Value) -> Result<T>) -> Result<T> {
    optional(fields, key, convert)?.ok_or_else(|| invalid(format!("缺少字段 {key}")))
}

fn optional<T>(
    fields: &mut Fields,
    key: &str,
    convert: impl FnOnce(Value) -> Result<T>,
) -> Result<Option<T>> {
    fields.remove(key).map(convert).transpose()
}

fn or_default<T: Default>(
    fields: &mut Fields,
    key: &str,
    convert: impl FnOnce(Value) -> Result<T>,
) -> Result<T> {
    fields.remove(key).map_or_else(|| Ok(T::default()), convert)
}

fn item(value: Value) -> Result<AssetItem> {
    let mut fields = object(value)?;
    let slots: Vec<AssetSlot> = or_default(&mut fields, "slots", |v| array(v, slot))?;
    unique(slots.iter().map(|slot| slot.id.as_str()))?;
    Ok(AssetItem {
        id: take(&mut fields, "id", identifier)?,
        name: take(&mut fields, "name", text)?,
        kind: match take(&mut fields, "kind", text)?.as_str() {
            "graphic" => AssetKind::Graphic,
            "image" => AssetKind::Image,
            "composite" => AssetKind::Composite,
            _ => return Err(invalid("未知素材种类")),
        },
        geometry: take(&mut fields, "geometry", geometry)?,
        attrs: or_default(&mut fields, "attrs", attrs)?,
        slots,
        constraints: or_default(&mut fields, "constraints", |v| array(v, constraint))?,
    })
}

fn geometry(value: Value) -> Result<Geometry> {
    if matches!(&value, Value::Text(_)) {
        return identifier(value).map(Geometry::Resource);
    }
    let mut fields = object(value)?;
    match optional(&mut fields, "figure", identifier)? {
        Some(figure) => Ok(Geometry::Figure {
            figure,
            params: or_default(&mut fields, "params", object)?,
        }),
        None => take(&mut fields, "resource", identifier).map(Geometry::Resource),
    }
}

fn slot(value: Value) -> Result<AssetSlot> {
    let mut fields = object(value)?;
    Ok(AssetSlot {
        id: take(&mut fields, "id", identifier)?,
        name: or_default(&mut fields, "name", text)?,
        accepts: or_default(&mut fields, "accepts", |v| array(v, identifier))?,
        attrs: or_default(&mut fields, "attrs", attrs)?,
        constraints: or_default(&mut fields, "constraints", |v| array(v, constraint))?,
    })
}

fn attrs(value: Value) -> Result<BTreeMap<String, Attribute>> {
    object(value)?
        .into_iter()
        .map(|(key, value)| {
            let attr = if key.starts_with("x-") {
                Attribute::Extension(value)
            } else {
                if !is_attr_key(&key) {
                    return Err(invalid(format!("无效的属性名 {key}")));
                }
                Attribute::Typed(attribute(value)?)
            };
            Ok((key, attr))
        })
        .collect()
}

fn attribute(value: Value) -> Result<AttributeSpec> {
    let mut fields = object(value)?;
    let kind = match take(&mut fields, "type", text)?.as_str() {
        "measure" => {
            let unit = take(&mut fields, "unit", text)?;
            if unit.trim().is_empty() {
                return Err(invalid("量的单位不能为空"));
            }
            AttributeType::Measure(unit)
        }
        "enum" => AttributeType::Enum(take(&mut fields, "values", |v| array(v, text))?),
        "number" => AttributeType::Number,
        "text" => AttributeType::Text,
        "ref" => AttributeType::Ref,
        "list" => AttributeType::List,
        _ => return Err(invalid("未知属性类型")),
    };
    let value = fields.remove("value");
    if let Some(value) = &value {
        let valid = match (&kind, value) {
            (AttributeType::Measure(_) | AttributeType::Number, Value::Integer(_))
            | (AttributeType::Text, Value::Text(_))
            | (AttributeType::List, Value::List(_)) => true,
            (AttributeType::Ref, Value::Text(id)) => identifier(string(id)).is_ok(),
            (AttributeType::Enum(values), Value::Text(value)) => values.contains(value),
            _ => false,
        };
        if !valid {
            return Err(invalid("属性值与声明类型不符"));
        }
    }
    Ok(AttributeSpec {
        kind,
        value,
        required: optional(&mut fields, "required", boolean)?,
    })
}

fn nonnegative(value: Value) -> Result<i64> {
    let value = integer(value)?;
    if value >= 0 {
        Ok(value)
    } else {
        Err(invalid("距离或容量上限须为非负整数"))
    }
}

fn capacity_limit(value: Value) -> Result<CapacityLimit> {
    match value {
        Value::Text(reference) => {
            let attr = reference
                .strip_prefix("attrs.")
                .filter(|key| is_attr_key(key));
            attr.map(|key| CapacityLimit::Attribute(key.to_owned()))
                .ok_or_else(|| invalid("max 引用须为 attrs.<name>"))
        }
        value => nonnegative(value).map(CapacityLimit::Integer),
    }
}

fn range(fields: &mut Fields, convert: fn(Value) -> Result<i64>) -> Result<(i64, i64)> {
    let min = take(fields, "min", convert)?;
    let max = take(fields, "max", convert)?;
    if min <= max {
        Ok((min, max))
    } else {
        Err(invalid("min 大于 max"))
    }
}

fn constraint(value: Value) -> Result<Constraint> {
    let mut fields = object(value)?;
    let op = take(&mut fields, "op", text)?;
    let rule = match op.as_str() {
        "inside" => ConstraintRule::Inside {
            target: take(&mut fields, "target", identifier)?,
            container: optional(&mut fields, "container", identifier)?,
            requires: or_default(&mut fields, "requires", |value| {
                let requires = object(value)?;
                if requires.keys().all(|key| is_attr_key(key))
                    && requires.values().all(constraint_literal)
                {
                    Ok(requires)
                } else {
                    Err(invalid("requires 需要属性名与字面量"))
                }
            })?,
        },
        "not_overlap" | "not_overlap_touch" => ConstraintRule::NotOverlap {
            subject: take(&mut fields, "self", identifier)?,
            others: take(&mut fields, "others", |v| array(v, identifier))?,
            forbid_touch: op == "not_overlap_touch",
            min_gap: optional(&mut fields, "min_gap", nonnegative)?,
        },
        "capacity" => ConstraintRule::Capacity {
            slot: take(&mut fields, "slot", identifier)?,
            attr: take(&mut fields, "attr", attr_key)?,
            max: take(&mut fields, "max", capacity_limit)?,
        },
        "coupled" => {
            let (min, max) = range(&mut fields, nonnegative)?;
            ConstraintRule::Coupled {
                a: take(&mut fields, "a", identifier)?,
                b: take(&mut fields, "b", identifier)?,
                min,
                max,
            }
        }
        "limits" => {
            let (min, max) = range(&mut fields, integer)?;
            ConstraintRule::Limits {
                attr: take(&mut fields, "attr", attr_key)?,
                min,
                max,
            }
        }
        "requires_attr" => {
            let value = fields.remove("value");
            if value
                .as_ref()
                .is_some_and(|value| !constraint_literal(value))
            {
                return Err(invalid("value 需要属性字面量"));
            }
            ConstraintRule::RequiresAttr {
                attr: take(&mut fields, "attr", attr_key)?,
                value,
            }
        }
        _ => return Err(invalid(format!("未知约束操作 {op}"))),
    };
    let reason = optional(&mut fields, "reason", text)?;
    if !fields.is_empty() || reason.as_ref().is_some_and(|value| !local_literal(value)) {
        return Err(invalid(format!("约束 {op} 含未定义字段或 URL")));
    }
    Ok(Constraint { rule, reason })
}

fn local_literal(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    !text.contains("://")
        && !["javascript:", "data:", "mailto:", "file:"]
            .iter()
            .any(|prefix| text.starts_with(prefix))
}

fn constraint_literal(value: &Value) -> bool {
    match value {
        Value::Text(text) => local_literal(text),
        Value::Integer(_) | Value::Bool(_) | Value::Null => true,
        Value::List(values) => values.iter().all(constraint_literal),
        Value::Object(_) => false,
    }
}

fn string(value: &str) -> Value {
    Value::Text(value.to_owned())
}
fn list<T>(values: &[T], encode: impl Fn(&T) -> Value) -> Value {
    Value::List(values.iter().map(encode).collect())
}
fn fields<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Object(entries.map(|(key, value)| (key.to_owned(), value)).into())
}
fn insert_optional<T>(
    fields: &mut Fields,
    key: &str,
    value: Option<T>,
    encode: impl FnOnce(T) -> Value,
) {
    if let Some(value) = value {
        fields.insert(key.to_owned(), encode(value));
    }
}

fn encode_item(item: &AssetItem) -> Value {
    let kind = match item.kind {
        AssetKind::Graphic => "graphic",
        AssetKind::Image => "image",
        AssetKind::Composite => "composite",
    };
    let geometry = match &item.geometry {
        Geometry::Figure { figure, params } => fields([
            ("figure", string(figure)),
            ("params", Value::Object(params.clone())),
        ]),
        Geometry::Resource(id) => string(id),
    };
    fields([
        ("id", string(&item.id)),
        ("name", string(&item.name)),
        ("kind", string(kind)),
        ("geometry", geometry),
        ("attrs", encode_attrs(&item.attrs)),
        ("slots", list(&item.slots, encode_slot)),
        ("constraints", list(&item.constraints, encode_constraint)),
    ])
}

fn encode_slot(slot: &AssetSlot) -> Value {
    fields([
        ("id", string(&slot.id)),
        ("name", string(&slot.name)),
        ("accepts", list(&slot.accepts, |value| string(value))),
        ("attrs", encode_attrs(&slot.attrs)),
        ("constraints", list(&slot.constraints, encode_constraint)),
    ])
}

fn encode_attrs(attrs: &BTreeMap<String, Attribute>) -> Value {
    Value::Object(
        attrs
            .iter()
            .map(|(key, attr)| {
                (
                    key.clone(),
                    match attr {
                        Attribute::Extension(value) => value.clone(),
                        Attribute::Typed(spec) => encode_attribute(spec),
                    },
                )
            })
            .collect(),
    )
}

fn encode_attribute(attr: &AttributeSpec) -> Value {
    let mut fields = Fields::new();
    let kind = match &attr.kind {
        AttributeType::Measure(unit) => {
            fields.insert("unit".into(), string(unit));
            "measure"
        }
        AttributeType::Enum(values) => {
            fields.insert("values".into(), list(values, |value| string(value)));
            "enum"
        }
        AttributeType::Number => "number",
        AttributeType::Text => "text",
        AttributeType::Ref => "ref",
        AttributeType::List => "list",
    };
    fields.insert("type".into(), string(kind));
    insert_optional(&mut fields, "value", attr.value.as_ref(), Clone::clone);
    insert_optional(&mut fields, "required", attr.required, Value::Bool);
    Value::Object(fields)
}

fn encode_constraint(constraint: &Constraint) -> Value {
    let mut fields = Fields::new();
    match &constraint.rule {
        ConstraintRule::Inside {
            target,
            container,
            requires,
        } => {
            fields.insert("target".into(), string(target));
            insert_optional(&mut fields, "container", container.as_deref(), string);
            fields.insert("requires".into(), Value::Object(requires.clone()));
        }
        ConstraintRule::NotOverlap {
            subject,
            others,
            min_gap,
            ..
        } => {
            fields.insert("self".into(), string(subject));
            fields.insert("others".into(), list(others, |value| string(value)));
            insert_optional(&mut fields, "min_gap", *min_gap, Value::Integer);
        }
        ConstraintRule::Capacity { slot, attr, max } => {
            fields.insert("slot".into(), string(slot));
            fields.insert("attr".into(), string(attr));
            fields.insert(
                "max".into(),
                match max {
                    CapacityLimit::Integer(value) => Value::Integer(*value),
                    CapacityLimit::Attribute(name) => Value::Text(format!("attrs.{name}")),
                },
            );
        }
        ConstraintRule::Coupled { a, b, min, max } => {
            fields.insert("a".into(), string(a));
            fields.insert("b".into(), string(b));
            fields.insert("min".into(), Value::Integer(*min));
            fields.insert("max".into(), Value::Integer(*max));
        }
        ConstraintRule::Limits { attr, min, max } => {
            fields.insert("attr".into(), string(attr));
            fields.insert("min".into(), Value::Integer(*min));
            fields.insert("max".into(), Value::Integer(*max));
        }
        ConstraintRule::RequiresAttr { attr, value } => {
            fields.insert("attr".into(), string(attr));
            insert_optional(&mut fields, "value", value.as_ref(), Clone::clone);
        }
    }
    fields.insert("op".into(), string(constraint.rule.op()));
    insert_optional(&mut fields, "reason", constraint.reason.as_deref(), string);
    Value::Object(fields)
}
