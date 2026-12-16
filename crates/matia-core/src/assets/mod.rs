// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 内测素材库、类型化属性及整数约束校验。

mod codec;
mod json;
mod solve;

use std::{collections::BTreeMap, fmt};

use crate::edit::NodeId;

/// 素材库格式标识。
pub const FORMAT: &str = "matia.asset-library/1";

/// 素材库加载错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetError {
    /// JSON 语法、字段或类型不合法。
    InvalidJson(String),
    /// 不支持的素材库格式。
    UnsupportedFormat(String),
    /// 哈希声明或外部预期哈希不合法。
    InvalidHash,
    /// 素材库声明的哈希与调用方提供的预期值不同。
    HashMismatch,
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(message) => write!(f, "素材库 JSON 无效：{message}"),
            Self::UnsupportedFormat(format) => write!(f, "不支持的素材库格式：{format}"),
            Self::InvalidHash => f.write_str("素材库哈希必须为 sha256: 加 64 位十六进制数字"),
            Self::HashMismatch => f.write_str("素材库声明与预期哈希不一致"),
        }
    }
}

impl std::error::Error for AssetError {}

/// 素材库。格式由 [`FORMAT`] 确定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetLibrary {
    /// 库标识。
    pub id: String,
    /// 显示名称。
    pub name: String,
    /// 库版本。
    pub version: String,
    /// 声明的内容哈希。
    pub hash: String,
    /// 库内素材，保留声明顺序。
    pub items: Vec<AssetItem>,
}

/// 素材类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKind {
    /// 参数化图形。
    Graphic,
    /// 图像。
    Image,
    /// 组合。
    Composite,
}

/// 素材声明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetItem {
    /// 库内唯一标识。
    pub id: String,
    /// 显示名称。
    pub name: String,
    /// 素材类型。
    pub kind: AssetKind,
    /// 图形引用或图像资源引用。
    pub geometry: Geometry,
    /// 素材的属性声明与默认值。
    pub attrs: BTreeMap<String, Attribute>,
    /// 可替换的槽位。
    pub slots: Vec<AssetSlot>,
    /// 素材级约束。
    pub constraints: Vec<Constraint>,
}

/// JSON 声明中的整数值与扩展数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetValue {
    /// 空值。
    Null,
    /// 布尔值。
    Bool(bool),
    /// 有符号整数。
    Integer(i64),
    /// 文本。
    Text(String),
    /// 有序列表。
    List(Vec<AssetValue>),
    /// 按键排序的对象。
    Object(BTreeMap<String, AssetValue>),
}

/// 素材几何引用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Geometry {
    /// 参数化图形。
    Figure {
        /// 图形名。
        figure: String,
        /// 传给图形的参数。
        params: BTreeMap<String, AssetValue>,
    },
    /// 本地图像资源 ID。
    Resource(String),
}

/// 素材属性的类型、单位或枚举选项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttributeType {
    /// 带单位的定点整数。
    Measure(String),
    /// 枚举文本及其选项。
    Enum(Vec<String>),
    /// 整数。
    Number,
    /// 文本。
    Text,
    /// 库内素材引用。
    Ref,
    /// 列表。
    List,
}

/// 类型化属性定义。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributeSpec {
    /// 类型和类型专用元数据。
    pub kind: AttributeType,
    /// 默认值；槽位声明可省略。
    pub value: Option<AssetValue>,
    /// 槽位内容是否必须提供此属性。省略时等同于 `false`。
    pub required: Option<bool>,
}

/// 素材属性或插件自有数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attribute {
    /// 宿主解释的类型化属性。
    Typed(AttributeSpec),
    /// `x-` 键携带的插件自有数据。
    Extension(AssetValue),
}

/// 槽位声明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetSlot {
    /// 素材内唯一标识。
    pub id: String,
    /// 显示名称。
    pub name: String,
    /// 可放入槽位的对象类型。
    pub accepts: Vec<String>,
    /// 槽位内容的属性声明。
    pub attrs: BTreeMap<String, Attribute>,
    /// 槽位级约束。
    pub constraints: Vec<Constraint>,
}

/// 容量上限。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapacityLimit {
    /// 以内容的单位计量的整数。
    Integer(i64),
    /// 当前宿主属性名，在 JSON 中写为 `attrs.<name>`。
    Attribute(String),
}

/// v1 声明式约束。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstraintRule {
    /// 目标须位于容器内，并符合属性条件。
    Inside {
        /// 槽位标识或对象引用。
        target: String,
        /// 容器引用。省略时以当前对象为宿主，`target: "self"` 则使用当前对象的父节点。
        container: Option<String>,
        /// 目标的属性等值条件。
        requires: BTreeMap<String, AssetValue>,
    },
    /// 包围盒不得相交或贴边。
    NotOverlap {
        /// 受检对象引用；`self` 指当前节点。
        subject: String,
        /// 比较对象引用或素材标识。
        others: Vec<String>,
        /// 是否禁止贴边。
        forbid_touch: bool,
        /// 最小包围盒间距，单位毫点。
        min_gap: Option<i64>,
    },
    /// 槽位容量上限。
    Capacity {
        /// 槽位标识。
        slot: String,
        /// 内容的容量属性名。
        attr: String,
        /// 宿主的容量上限。
        max: CapacityLimit,
    },
    /// 两对象锚点间距必须在闭区间内。
    Coupled {
        /// 第一对象引用。
        a: String,
        /// 第二对象引用。
        b: String,
        /// 最小值，单位毫点。
        min: i64,
        /// 最大值，单位毫点。
        max: i64,
    },
    /// 属性数值须在闭区间内。
    Limits {
        /// 属性名。
        attr: String,
        /// 最小值，使用属性单位。
        min: i64,
        /// 最大值，使用属性单位。
        max: i64,
    },
    /// 必须提供指定属性，可选等值条件。
    RequiresAttr {
        /// 属性名。
        attr: String,
        /// 要求的属性值。
        value: Option<AssetValue>,
    },
}

/// 约束及可展示的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Constraint {
    /// 声明式规则。
    pub rule: ConstraintRule,
    /// 可选的行业约束说明。
    pub reason: Option<String>,
}

/// 轴对齐整数包围盒，四个边界均使用毫点（1/1000 pt）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetBounds {
    /// 左边界。
    pub left: i32,
    /// 上边界。
    pub top: i32,
    /// 右边界。
    pub right: i32,
    /// 下边界。
    pub bottom: i32,
}

/// 宿主传入的场景对象快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetNode {
    /// 文档内唯一节点标识。
    pub node: NodeId,
    /// 库内素材标识。可引用库外对象供几何比较。
    pub item: String,
    /// 同页坐标系内的包围盒。
    pub bounds: AssetBounds,
    /// 节点的属性覆盖值。
    pub attrs: BTreeMap<String, Attribute>,
    /// 直属宿主节点。
    pub parent: Option<NodeId>,
    /// 在直属宿主中的槽位。
    pub slot: Option<String>,
}

/// MT-86xx 约束诊断。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConstraintViolation {
    /// 稳定的错误码。
    pub code: &'static str,
    /// 违规节点。
    pub node: NodeId,
    /// 违规节点的包围盒。
    pub bounds: AssetBounds,
    /// 库标识及版本（`id@version`）。
    pub library: String,
    /// 规则所属素材。
    pub item: String,
    /// 触发的约束操作。
    pub op: &'static str,
    /// 中文说明。
    pub message: String,
    /// 建议修复操作。
    pub fix: &'static str,
    /// 涉及的其他对象与包围盒。
    pub related: Option<(NodeId, AssetBounds)>,
    /// 相关槽位。
    pub slot: Option<String>,
}
