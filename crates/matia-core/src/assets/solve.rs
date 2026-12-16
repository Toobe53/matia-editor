// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors

use std::collections::BTreeMap;

use super::{
    AssetBounds, AssetItem, AssetKind, AssetLibrary, AssetNode, AssetValue, Attribute,
    AttributeSpec, AttributeType, CapacityLimit, Constraint, ConstraintRule, ConstraintViolation,
};

impl AssetLibrary {
    /// 校验单页节点快照。节点 ID 须唯一，输出按规则所属节点 ID、声明顺序及关联节点 ID 排序。
    ///
    /// 几何采用同页轴对齐包围盒。`min_gap` 使用盒间欧氏距离，`coupled` 使用左上锚点
    /// 的欧氏距离，比较距离平方以保持整数精度。槽位容量合计直属内容，支持 `ml`、`µl`、
    /// `μl` 和 `ul` 换算。裸整数容量采用内容的计量单位，此时所有内容须使用同一单位。
    pub fn check(&self, nodes: &[AssetNode]) -> Vec<ConstraintViolation> {
        let scene = Scene {
            nodes: nodes
                .iter()
                .map(|node| (node.node.0.as_str(), node))
                .collect(),
            items: self
                .items
                .iter()
                .map(|item| (item.id.as_str(), item))
                .collect(),
        };
        let library = format!("{}@{}", self.id, self.version);
        let mut diagnostics = Vec::new();
        for owner in scene.nodes.values().copied() {
            let Some(item) = scene.items.get(owner.item.as_str()) else {
                continue;
            };
            let rules = item
                .constraints
                .iter()
                .chain(item.slots.iter().flat_map(|slot| &slot.constraints));
            for rule in rules {
                scene.check(&library, owner, rule, &mut diagnostics);
            }
        }
        diagnostics
    }
}

struct Scene<'a> {
    nodes: BTreeMap<&'a str, &'a AssetNode>,
    items: BTreeMap<&'a str, &'a AssetItem>,
}

impl<'a> Scene<'a> {
    fn attr(&self, node: &'a AssetNode, name: &str) -> Option<&'a AttributeSpec> {
        let attr = node
            .attrs
            .get(name)
            .or_else(|| self.items.get(node.item.as_str())?.attrs.get(name))?;
        match attr {
            Attribute::Typed(spec) if spec.value.is_some() => Some(spec),
            _ => None,
        }
    }

    fn value(&self, node: &'a AssetNode, name: &str) -> Option<&'a AssetValue> {
        self.attr(node, name)?.value.as_ref()
    }

    fn resolve(&self, owner: &'a AssetNode, name: &str) -> Option<&'a AssetNode> {
        if name == "self" {
            return Some(owner);
        }
        if let Some(node) = self.nodes.get(name) {
            return Some(node);
        }
        let mut matches = self
            .nodes
            .values()
            .copied()
            .filter(|node| node.item == name);
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    }

    fn contents<'b>(
        &'b self,
        owner: &'a AssetNode,
        slot: &'b str,
    ) -> impl Iterator<Item = &'a AssetNode> + 'b {
        self.nodes.values().copied().filter(move |child| {
            child.parent.as_ref() == Some(&owner.node) && child.slot.as_deref() == Some(slot)
        })
    }

    fn check(
        &self,
        library: &str,
        owner: &'a AssetNode,
        constraint: &Constraint,
        out: &mut Vec<ConstraintViolation>,
    ) {
        let emit = |out: &mut Vec<ConstraintViolation>,
                    node: &AssetNode,
                    message: String,
                    related: Option<&AssetNode>,
                    slot: Option<&str>| {
            let rule = &constraint.rule;
            let (code, fix) = rule.diagnostic();
            let message = match &constraint.reason {
                Some(reason) => format!("{message}（{reason}）"),
                None => message,
            };
            out.push(ConstraintViolation {
                code,
                node: node.node.clone(),
                bounds: node.bounds,
                library: library.to_owned(),
                item: owner.item.clone(),
                op: rule.op(),
                message,
                fix,
                related: related.map(|node| (node.node.clone(), node.bounds)),
                slot: slot.map(str::to_owned),
            });
        };
        match &constraint.rule {
            ConstraintRule::Inside {
                target,
                container,
                requires,
            } => {
                let host = if let Some(reference) = container {
                    self.resolve(owner, reference)
                } else if target == "self" {
                    owner
                        .parent
                        .as_ref()
                        .and_then(|id| self.nodes.get(id.0.as_str()).copied())
                } else {
                    Some(owner)
                };
                let Some(host) = host else {
                    emit(out, owner, "找不到包含约束的宿主".into(), None, None);
                    return;
                };
                let slot = (target != "self")
                    .then(|| {
                        self.items
                            .get(host.item.as_str())
                            .and_then(|item| item.slots.iter().find(|slot| slot.id == *target))
                    })
                    .flatten();
                let valid = |node: &'a AssetNode| {
                    host.node != node.node
                        && host.bounds.contains(node.bounds)
                        && requires
                            .iter()
                            .all(|(key, expected)| self.value(node, key) == Some(expected))
                };
                if let Some(slot) = slot {
                    for child in self.contents(host, target) {
                        if !valid(child)
                            || (!slot.accepts.is_empty()
                                && !slot.accepts.iter().any(|kind| kind == self.kind(child)))
                            || !slot
                                .attrs
                                .iter()
                                .all(|(name, attr)| self.valid_slot_attr(child, name, attr))
                        {
                            emit(
                                out,
                                owner,
                                format!("节点 {} 超出容器或槽位属性不符", child.node.0),
                                Some(child),
                                Some(target),
                            );
                        }
                    }
                } else if let Some(child) = self.resolve(owner, target) {
                    if !valid(child) {
                        let related = if child.node == owner.node {
                            host
                        } else {
                            child
                        };
                        emit(
                            out,
                            owner,
                            format!(
                                "节点 {} 不在节点 {} 内或属性不符",
                                child.node.0, host.node.0
                            ),
                            Some(related),
                            None,
                        );
                    }
                } else {
                    emit(
                        out,
                        owner,
                        format!("找不到包含约束的目标 {target}"),
                        None,
                        None,
                    );
                }
            }
            ConstraintRule::NotOverlap {
                subject,
                others,
                forbid_touch,
                min_gap,
            } => {
                let Some(subject) = self.resolve(owner, subject) else {
                    emit(
                        out,
                        owner,
                        format!("找不到穿模约束的对象 {subject}"),
                        None,
                        None,
                    );
                    return;
                };
                for other in self.nodes.values().copied() {
                    if subject.node != other.node
                        && others
                            .iter()
                            .any(|id| *id == other.item || *id == other.node.0)
                        && subject.bounds.conflicts(
                            other.bounds,
                            *forbid_touch,
                            min_gap.map_or(0, |gap| gap),
                        )
                    {
                        emit(
                            out,
                            subject,
                            format!(
                                "节点 {} 与节点 {} 的包围盒相交、贴边或间距不足",
                                subject.node.0, other.node.0
                            ),
                            Some(other),
                            None,
                        );
                    }
                }
            }
            ConstraintRule::Capacity { slot, attr, max } => {
                if !self.capacity_ok(owner, slot, attr, max) {
                    emit(
                        out,
                        owner,
                        format!("槽位 {slot} 的容量属性 {attr} 超限、缺失或单位不符"),
                        None,
                        Some(slot),
                    );
                }
            }
            ConstraintRule::Coupled { a, b, min, max } => {
                let left = self.resolve(owner, a);
                let right = self.resolve(owner, b);
                match (left, right) {
                    (Some(left), Some(right))
                        if left.bounds.valid()
                            && right.bounds.valid()
                            && (square(*min)..=square(*max))
                                .contains(&left.bounds.anchor_distance(right.bounds)) => {}
                    _ => emit(
                        out,
                        owner,
                        format!("对象 {a} 与 {b} 缺失或间距不在允许范围"),
                        right,
                        None,
                    ),
                }
            }
            ConstraintRule::Limits { attr, min, max } => {
                if !matches!(self.value(owner, attr), Some(AssetValue::Integer(value)) if (*min..=*max).contains(value))
                {
                    emit(
                        out,
                        owner,
                        format!("属性 {attr} 缺失或超出范围 [{min},{max}]"),
                        None,
                        None,
                    );
                }
            }
            ConstraintRule::RequiresAttr { attr, value } => {
                if !self
                    .value(owner, attr)
                    .is_some_and(|actual| value.as_ref().is_none_or(|expected| expected == actual))
                {
                    emit(
                        out,
                        owner,
                        format!("属性 {attr} 缺失或取值不符"),
                        None,
                        None,
                    );
                }
            }
        }
    }

    fn kind(&self, node: &'a AssetNode) -> &'a str {
        match self.items.get(node.item.as_str()).map(|item| item.kind) {
            Some(AssetKind::Graphic) => "graphic",
            Some(AssetKind::Image) => "image",
            Some(AssetKind::Composite) => "composite",
            None => &node.item,
        }
    }

    fn valid_slot_attr(&self, child: &'a AssetNode, name: &str, attr: &Attribute) -> bool {
        let Attribute::Typed(spec) = attr else {
            return true;
        };
        let Some(actual) = self.attr(child, name) else {
            return spec.required != Some(true);
        };
        match (&spec.kind, &actual.kind) {
            (AttributeType::Enum(allowed), AttributeType::Enum(_)) => {
                matches!(&actual.value, Some(AssetValue::Text(value)) if allowed.contains(value))
            }
            _ => spec.kind == actual.kind,
        }
    }

    fn capacity_ok(
        &self,
        owner: &'a AssetNode,
        slot: &str,
        attr: &str,
        max: &CapacityLimit,
    ) -> bool {
        let mut total = 0_i128;
        let literal = matches!(max, CapacityLimit::Integer(_));
        let (mut max, mut unit) = match max {
            CapacityLimit::Integer(value) => (i128::from(*value), None),
            CapacityLimit::Attribute(name) => {
                let Some((max, unit)) = self.attr(owner, name).and_then(Quantity::read) else {
                    return false;
                };
                (max, Some(unit))
            }
        };
        for child in self.contents(owner, slot) {
            let Some((amount, child_unit)) = self.attr(child, attr).and_then(Quantity::read) else {
                return false;
            };
            let current = match unit {
                Some(unit) => unit,
                None => {
                    max *= child_unit.scale();
                    unit = Some(child_unit);
                    child_unit
                }
            };
            if !child_unit.compatible(current) || (literal && child_unit.scale() != current.scale())
            {
                return false;
            }
            total += amount;
            if total > max {
                return false;
            }
        }
        total <= max
    }
}

#[derive(Clone, Copy)]
enum Quantity<'a> {
    Number,
    Millilitre,
    Microlitre,
    Other(&'a str),
}

impl<'a> Quantity<'a> {
    fn read(attr: &'a AttributeSpec) -> Option<(i128, Self)> {
        let Some(AssetValue::Integer(value)) = attr.value else {
            return None;
        };
        if value < 0 {
            return None;
        }
        let unit = match &attr.kind {
            AttributeType::Number => Self::Number,
            AttributeType::Measure(unit) => match unit.as_str() {
                "ml" => Self::Millilitre,
                "µl" | "μl" | "ul" => Self::Microlitre,
                unit => Self::Other(unit),
            },
            _ => return None,
        };
        Some((i128::from(value) * unit.scale(), unit))
    }

    fn scale(self) -> i128 {
        match self {
            Self::Millilitre => 1000,
            _ => 1,
        }
    }

    fn compatible(self, other: Self) -> bool {
        match (self, other) {
            (Self::Number, Self::Number) => true,
            (Self::Millilitre | Self::Microlitre, Self::Millilitre | Self::Microlitre) => true,
            (Self::Other(a), Self::Other(b)) => a == b,
            _ => false,
        }
    }
}

impl ConstraintRule {
    pub(crate) fn op(&self) -> &'static str {
        match self {
            Self::Inside { .. } => "inside",
            Self::NotOverlap {
                forbid_touch: false,
                ..
            } => "not_overlap",
            Self::NotOverlap {
                forbid_touch: true, ..
            } => "not_overlap_touch",
            Self::Capacity { .. } => "capacity",
            Self::Coupled { .. } => "coupled",
            Self::Limits { .. } => "limits",
            Self::RequiresAttr { .. } => "requires_attr",
        }
    }

    fn diagnostic(&self) -> (&'static str, &'static str) {
        match self {
            Self::Inside { .. } => ("MT-8601", "将对象放入容器内并核对槽位属性"),
            Self::NotOverlap { .. } => ("MT-8610", "移动对象以满足间距"),
            Self::Capacity { .. } => ("MT-8620", "核对容量单位，减少内容或增大容量"),
            Self::Coupled { .. } => ("MT-8630", "确认对象存在并调整间距"),
            Self::Limits { .. } => ("MT-8640", "将属性设为允许范围内的值"),
            Self::RequiresAttr { .. } => ("MT-8602", "补齐属性或修改取值"),
        }
    }
}

impl AssetBounds {
    fn valid(self) -> bool {
        self.left <= self.right && self.top <= self.bottom
    }

    fn contains(self, other: Self) -> bool {
        self.valid()
            && other.valid()
            && self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }

    fn conflicts(self, other: Self, forbid_touch: bool, min_gap: i64) -> bool {
        if !self.valid() || !other.valid() {
            return true;
        }
        let dx = i64::from(self.left.max(other.left)) - i64::from(self.right.min(other.right));
        let dy = i64::from(self.top.max(other.top)) - i64::from(self.bottom.min(other.bottom));
        (dx < 0 && dy < 0)
            || (forbid_touch && dx <= 0 && dy <= 0)
            || square(dx.max(0)) + square(dy.max(0)) < square(min_gap)
    }

    fn anchor_distance(self, other: Self) -> i128 {
        square(i64::from(self.left) - i64::from(other.left))
            + square(i64::from(self.top) - i64::from(other.top))
    }
}

fn square(value: i64) -> i128 {
    let value = i128::from(value);
    value * value
}
