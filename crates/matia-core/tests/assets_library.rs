// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors

use matia_core::assets::{
    AssetBounds, AssetError, AssetLibrary, AssetNode, AssetValue, Attribute, AttributeSpec,
    AttributeType,
};
use matia_core::edit::NodeId;

const VALID: &str = include_str!("../../../examples/assets/asset_library.json");
const INVALID: &str = include_str!("../../../examples/assets/invalid_asset_library.json");
const HASH: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn library() -> AssetLibrary {
    AssetLibrary::from_json(VALID, Some(HASH)).expect("素材库样例合法")
}

fn node(id: &str, item: &str, [left, top, right, bottom]: [i32; 4]) -> AssetNode {
    AssetNode {
        node: NodeId(id.into()),
        item: item.into(),
        bounds: AssetBounds {
            left,
            top,
            right,
            bottom,
        },
        attrs: Default::default(),
        parent: None,
        slot: None,
    }
}

fn scene() -> Vec<AssetNode> {
    let mut water = node("water-1", "water", [60, 60, 97, 99]);
    water.parent = Some(NodeId("cup-1".into()));
    water.slot = Some("content".into());
    vec![
        node("cup-1", "beaker", [0, 0, 99, 99]),
        water,
        node("stand-1", "stand", [100, 0, 130, 99]),
    ]
}

fn set(node: &mut AssetNode, key: &str, kind: AttributeType, value: AssetValue) {
    node.attrs.insert(
        key.into(),
        Attribute::Typed(AttributeSpec {
            kind,
            value: Some(value),
            required: None,
        }),
    );
}

fn load_rule(rule: &str, idx: usize) -> AssetLibrary {
    let mut library = library();
    let document = format!(
        r#"{{"format":"matia.asset-library/1","id":"rule","name":"测试","version":"1.0.0","hash":"{HASH}","items":[{{"id":"rule","name":"规则","kind":"image","geometry":"sample","constraints":[{rule}]}}]}}"#
    );
    let mut parsed = AssetLibrary::from_json(&document, None).expect("规则合法");
    library.items[idx]
        .constraints
        .append(&mut parsed.items[0].constraints);
    library
}

#[test]
fn test_assets_accepts_sample_at_closed_boundaries() {
    assert_eq!(library().check(&scene()), vec![]);
}

#[test]
fn test_assets_inside_rejects_geometry_and_locates_slot() {
    let mut nodes = scene();
    nodes[1].bounds.bottom += 1;
    let diagnostics = library().check(&nodes);
    assert_eq!(diagnostics.len(), 1);
    let d = &diagnostics[0];
    assert_eq!(d.code, "MT-8601");
    assert_eq!(d.node, NodeId("cup-1".into()));
    assert_eq!(d.related, Some((NodeId("water-1".into()), nodes[1].bounds)));
    assert_eq!(d.library, "matia.example.assets@0.1.0");
    assert_eq!(d.item, "beaker");
    assert_eq!(d.op, "inside");
    assert_eq!(d.slot.as_deref(), Some("content"));
    assert!(d.message.contains("water-1"));
    assert!(!d.fix.is_empty());
}

#[test]
fn test_assets_inside_rejects_wrong_phase() {
    let mut nodes = scene();
    set(
        &mut nodes[1],
        "phase",
        AttributeType::Enum(vec!["solid".into()]),
        AssetValue::Text("solid".into()),
    );
    assert_eq!(
        library()
            .check(&nodes)
            .iter()
            .map(|d| d.code)
            .collect::<Vec<_>>(),
        ["MT-8601"]
    );
}

#[test]
fn test_assets_inside_accepts_nested_containment() {
    let library = load_rule(r#"{"op":"inside","target":"self","container":"cup-1"}"#, 1);
    let mut nodes = scene();
    nodes[1].parent = Some(NodeId("nested".into()));
    let mut nested = node("nested", "group", [50, 50, 99, 99]);
    nested.parent = Some(NodeId("cup-1".into()));
    nodes.push(nested);
    assert!(library.check(&nodes).is_empty());
    nodes[1].bounds.bottom = 100;
    assert_eq!(library.check(&nodes)[0].code, "MT-8601");
}

#[test]
fn test_assets_distinguishes_overlap_from_touch() {
    let mut nodes = scene();
    nodes[2].bounds.left = 99;
    let strict = library().check(&nodes);
    assert!(strict
        .iter()
        .any(|d| d.code == "MT-8610" && d.op == "not_overlap_touch"));
    let mut permissive = library();
    if let matia_core::assets::ConstraintRule::NotOverlap { forbid_touch, .. } =
        &mut permissive.items[0].constraints[0].rule
    {
        *forbid_touch = false;
    } else {
        panic!("样例首个约束应该是穿模约束");
    }
    assert!(!permissive.check(&nodes).iter().any(|d| d.node.0 == "cup-1"));
    nodes[2].bounds.left = 98;
    assert!(permissive
        .check(&nodes)
        .iter()
        .any(|d| d.node.0 == "cup-1" && d.code == "MT-8610" && d.op == "not_overlap"));
}

#[test]
fn test_assets_checks_min_gap_at_integer_boundary() {
    let mut nodes = scene();
    nodes[1].bounds.right = 98;
    let diagnostics = library().check(&nodes);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].op, "not_overlap");
    assert_eq!(diagnostics[0].code, "MT-8610");
}

#[test]
fn test_assets_capacity_sums_contents_and_converts_units() {
    let mut nodes = scene();
    let mut second = nodes[1].clone();
    second.node.0 = "water-2".into();
    set(
        &mut second,
        "volume",
        AttributeType::Measure("ml".into()),
        AssetValue::Integer(150),
    );
    nodes.push(second);
    assert!(library().check(&nodes).is_empty());
    set(
        &mut nodes[3],
        "volume",
        AttributeType::Measure("μl".into()),
        AssetValue::Integer(150_001),
    );
    let diagnostics = library().check(&nodes);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "MT-8620");
    assert_eq!(diagnostics[0].slot.as_deref(), Some("content"));
    set(
        &mut nodes[3],
        "volume",
        AttributeType::Measure("mm".into()),
        AssetValue::Integer(1),
    );
    assert_eq!(library().check(&nodes)[0].code, "MT-8620");
}

#[test]
fn test_assets_coupled_distance_uses_closed_interval() {
    let mut nodes = scene();
    nodes[2].bounds = AssetBounds {
        left: 120,
        top: 90,
        right: 130,
        bottom: 99,
    };
    assert!(library().check(&nodes).is_empty());
    nodes[2].bounds.top = 91;
    let diagnostics = library().check(&nodes);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "MT-8630");
    nodes[2].bounds.left = i32::MAX - 1;
    nodes[2].bounds.right = i32::MAX;
    nodes[0].bounds.left = i32::MIN;
    assert_eq!(library().check(&nodes)[0].code, "MT-8630");
}

#[test]
fn test_assets_limits_and_required_value() {
    let mut nodes = scene();
    set(
        &mut nodes[0],
        "capacity",
        AttributeType::Measure("ml".into()),
        AssetValue::Integer(500),
    );
    assert!(library().check(&nodes).is_empty());
    set(
        &mut nodes[0],
        "capacity",
        AttributeType::Measure("ml".into()),
        AssetValue::Integer(501),
    );
    set(
        &mut nodes[0],
        "material",
        AttributeType::Enum(vec!["plastic".into()]),
        AssetValue::Text("plastic".into()),
    );
    let diagnostics = library().check(&nodes);
    assert_eq!(
        diagnostics.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["MT-8640", "MT-8602"]
    );
    let library = load_rule(r#"{"op":"requires_attr","attr":"unknown"}"#, 1);
    assert!(library
        .check(&scene())
        .iter()
        .any(|d| d.code == "MT-8602" && d.node.0 == "water-1"));
}

#[test]
fn test_assets_diagnostics_are_stable_after_shuffling() {
    let library = library();
    let mut nodes = scene();
    nodes[2].bounds.left = 90;
    let first = library.check(&nodes);
    assert!(!first.is_empty());
    nodes.reverse();
    assert_eq!(first, library.check(&nodes));
}

#[test]
fn test_assets_roundtrip_preserves_typed_values_and_extensions() {
    let library = library();
    let serialized = library.to_json();
    let decoded = AssetLibrary::from_json(&serialized, Some(HASH)).expect("往返成功");
    assert_eq!(decoded, library);
    assert_eq!(decoded.to_json(), serialized);
    assert!(
        matches!(&decoded.items[0].attrs["x-display"], Attribute::Extension(AssetValue::Object(fields)) if fields["label"] == AssetValue::Text("器皿 🧪".into()))
    );
    assert!(matches!(
        &decoded.items[0].slots[0].attrs["phase"],
        Attribute::Typed(AttributeSpec {
            required: Some(true),
            ..
        })
    ));
    let escaped = serialized.replace('🧪', r"\uD83E\uDDEA");
    assert_eq!(
        AssetLibrary::from_json(&escaped, None).expect("代理对合法"),
        library
    );
}

#[test]
fn test_assets_rejects_unknown_version_and_wrong_hash() {
    let future = VALID.replace("matia.asset-library/1", "matia.asset-library/2");
    assert_eq!(
        AssetLibrary::from_json(&future, None),
        Err(AssetError::UnsupportedFormat(
            "matia.asset-library/2".into()
        ))
    );
    assert_eq!(
        AssetLibrary::from_json(&VALID.replace(HASH, "sha256:no"), None),
        Err(AssetError::InvalidHash)
    );
    let other = format!("sha256:{}", "a".repeat(64));
    assert_eq!(
        AssetLibrary::from_json(VALID, Some(&other)),
        Err(AssetError::HashMismatch)
    );
}

#[test]
fn test_assets_rejects_untrusted_constraint_shapes_and_invalid_integers() {
    assert!(matches!(
        AssetLibrary::from_json(INVALID, None),
        Err(AssetError::InvalidJson(_))
    ));
    for input in [
        VALID.replace("100000", "100000.0"),
        VALID.replace("100000", "100e3"),
        VALID.replace("100000", "0100000"),
        VALID.replace("100000", "9223372036854775808"),
        VALID.replace("attrs.capacity", "attrs.capacity + 1"),
        VALID.replace("\"reason\": \"烧杯应与支座分开\"", "\"expr\": \"eval()\""),
        VALID.replace(
            "\"others\": [\"stand\"]",
            "\"others\": [\"https://example.invalid\"]",
        ),
        VALID.replace("\"type\": \"measure\"", "\"type\": \"unknown\""),
        VALID.replace("\"id\": \"stand\"", "\"id\": \"beaker\""),
        VALID.replace("\"id\": \"stand\"", "\"id\": \"stand\", \"id\": \"stand\""),
        VALID.replace(
            "\"layers\": [1, 2]",
            &format!("\"layers\": {}0{}", "[".repeat(65), "]".repeat(65)),
        ),
    ] {
        assert!(
            matches!(
                AssetLibrary::from_json(&input, None),
                Err(AssetError::InvalidJson(_))
            ),
            "{input}"
        );
    }
}
