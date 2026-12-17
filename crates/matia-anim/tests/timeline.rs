// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors

use matia_anim::{AnimError, Timeline};
use serde_json::{json, Value};

fn data() -> Value {
    json!({
        "format":"matia.anim/1", "profile":"beta-1", "duration":1200,
        "page_size":{"w":96000,"h":54000},
        "scenes":[{"id":"page", "page":0, "layers":[{"id":"layer", "items":[
            {"id":"a", "kind":"vector", "fill":"#0Ab1c2", "rect":{"x":0,"y":100,"w":500,"h":600}},
            {"id":"b", "kind":"vector", "fill":"#112233", "rect":{"x":400,"y":0,"w":10,"h":10}, "hidden":true}
        ]}]}],
        "timeline":[{"target":"a","keyframes":[
            {"t":100,"props":{"x":-600,"y":500,"opacity":0}},
            {"t":1100,"props":{"x":400,"y":-500,"opacity":1000}}
        ]}],
        "interactions":[{"id":"open", "trigger":{"type":"click","target":"a"}, "action":{"type":"show","target":"b"}}]
    })
}

fn parse(data: &Value) -> Result<Timeline, AnimError> {
    Timeline::from_json(&serde_json::to_vec(data).unwrap())
}

fn reject(path: &str, value: Value) {
    let mut v = data();
    *v.pointer_mut(path).unwrap() = value;
    assert!(parse(&v).is_err(), "accepted {path}");
}

fn sample(timeline: &Timeline, t: u32) -> (i32, i32, u16) {
    let s = &timeline.sample(t)[0];
    (s.x.milli(), s.y.milli(), s.opacity)
}

#[test]
fn clamps_outside_track_and_holds_exact_keyframes() {
    let timeline = parse(&data()).unwrap();
    assert_eq!(timeline.duration(), 1200);
    for t in [0, 99, 100] {
        assert_eq!(sample(&timeline, t), (-600, 500, 0));
    }
    for t in [1100, 1150, 1200, u32::MAX] {
        assert_eq!(sample(&timeline, t), (400, -500, 1000));
    }
}

#[test]
fn zero_duration_and_single_keyframe_use_snapshot_defaults() {
    let mut v = data();
    v["duration"] = json!(0);
    v["timeline"][0]["keyframes"] = json!([{"t":0,"props":{"x":123}}]);
    let timeline = parse(&v).unwrap();
    assert_eq!(sample(&timeline, u32::MAX), (123, 0, 1000));
    v["timeline"] = json!([]);
    assert_eq!(sample(&parse(&v).unwrap(), 0), (0, 0, 1000));
}

#[test]
fn seeks_are_deterministic_and_ignore_sampling_order() {
    let t = parse(&data()).unwrap();
    let forward: Vec<_> = (0..=1200).map(|ms| t.sample(ms)).collect();
    for ms in (0..=1200).rev() {
        assert_eq!(t.sample(ms), forward[ms as usize]);
    }
    assert_eq!(sample(&t, 600), (-100, 0, 500));
}

#[test]
fn cubic_curves_match_exact_rational_values() {
    for (name, expected) in [
        ("linear", [250, 500, 750]),
        ("ease_in", [16, 125, 422]),
        ("ease_out", [578, 875, 984]),
        ("ease_in_out", [63, 500, 938]),
        ("step_end", [0, 0, 0]),
    ] {
        let mut v = data();
        v["timeline"][0]["keyframes"][0]["easing"] = json!(name);
        let timeline = parse(&v).unwrap();
        assert_eq!(
            [350, 600, 850].map(|t| sample(&timeline, t).2),
            expected,
            "{name}"
        );
        assert_eq!(sample(&timeline, 1100).2, 1000);
    }
}

#[test]
fn intermediate_key_changes_easing_and_resets_omitted_props() {
    let mut v = data();
    v["timeline"][0]["keyframes"] = json!([
        {"t":0,"props":{"x":600,"opacity":0},"easing":"step_end"},
        {"t":500,"props":{"y":500}},
        {"t":1000,"props":{"y":1000}}
    ]);
    let t = parse(&v).unwrap();
    assert_eq!(sample(&t, 499), (600, 0, 0));
    assert_eq!(sample(&t, 500), (0, 500, 1000));
    assert_eq!(sample(&t, 750), (0, 750, 1000));
}

#[test]
fn rounds_final_signed_value_half_away_from_zero() {
    let mut v = data();
    v["timeline"][0]["keyframes"] = json!([
        {"t":0,"props":{"x":1,"y":-1}}, {"t":2,"props":{"x":0,"y":0}}
    ]);
    assert_eq!(sample(&parse(&v).unwrap(), 1), (1, -1, 1000));
}

#[test]
fn cubic_over_full_integer_range_does_not_overflow() {
    for curve in ["ease_in", "ease_out", "ease_in_out"] {
        let mut v = data();
        v["duration"] = json!(u32::MAX);
        v["timeline"][0]["keyframes"] = json!([
            {"t":0,"props":{"x":i32::MIN,"y":i32::MAX}, "easing":curve},
            {"t":u32::MAX,"props":{"x":i32::MAX,"y":i32::MIN}}
        ]);
        let t = parse(&v).unwrap();
        assert_eq!(sample(&t, 0), (i32::MIN, i32::MAX, 1000));
        assert_eq!(sample(&t, u32::MAX), (i32::MAX, i32::MIN, 1000));
        for ms in [1, 2_147_483_647, 2_147_483_648, u32::MAX - 1] {
            let (x, y, _) = sample(&t, ms);
            assert_eq!(i64::from(x) + i64::from(y), -1);
        }
    }
}

#[test]
fn click_state_is_local_and_survives_seek() {
    let t = parse(&data()).unwrap();
    let mut p = t.playback();
    assert_eq!(p.click("missing"), 0);
    assert_eq!(p.sample(600)[1].opacity, 0);
    assert_eq!(p.click("a"), 1);
    assert_eq!(p.sample(1000)[1].opacity, 1000);
    assert_eq!(p.click("a"), 1);
    assert_eq!(p.sample(0)[1].opacity, 1000);
    assert_eq!(t.sample(600)[1].opacity, 0);
    assert_eq!(t.playback().sample(600)[1].opacity, 0);
}

#[test]
fn last_matching_action_wins_in_document_order() {
    let mut v = data();
    v["interactions"].as_array_mut().unwrap().push(json!({"id":"close","trigger":{"type":"click","target":"a"},"action":{"type":"hide","target":"b"}}));
    let t = parse(&v).unwrap();
    let mut p = t.playback();
    assert_eq!(p.click("a"), 2);
    assert_eq!(p.sample(900)[1].opacity, 0);
}

#[test]
fn tracks_are_indexed_by_id_not_array_position() {
    let mut v = data();
    v["timeline"][0]["target"] = json!("b");
    let t = parse(&v).unwrap();
    let mut p = t.playback();
    assert_eq!(p.click("a"), 1);
    let s = p.sample(600);
    assert_eq!((s[0].target, s[0].opacity), ("a", 1000));
    assert_eq!((s[1].target, s[1].opacity), ("b", 500));
}

#[test]
fn rejects_duplicate_item_track_and_interaction_ids() {
    reject("/scenes/0/layers/0/items/1/id", json!("a"));
    for key in ["timeline", "interactions"] {
        let mut v = data();
        v[key] = json!([v[key][0], v[key][0]]);
        assert!(parse(&v).is_err());
    }
}

#[test]
fn rejects_empty_frames_unordered_times_and_out_of_range_ticks() {
    let mut v = data();
    v["timeline"][0]["keyframes"] = json!([]);
    assert_eq!(parse(&v).err(), Some(AnimError::Track(0)));
    for t in [
        json!(99),
        json!(100),
        json!(1201),
        json!(-1),
        json!(4294967296_u64),
    ] {
        reject("/timeline/0/keyframes/1/t", t);
    }
}

#[test]
fn rejects_bad_geometry_empty_props_and_numeric_coercions() {
    let mut v = data();
    v["page_size"]["h"] = json!(0);
    assert_eq!(parse(&v).err(), Some(AnimError::Scene));
    reject("/scenes/0/layers/0/items/0/fill", json!("#11ff∑"));
    reject("/scenes/0/layers/0/items/0/rect/w", json!(-1));
    reject("/scenes/0/layers/0/items/0/id", json!("</script>"));
    for props in [
        json!({}),
        json!({"x":null}),
        json!({"x":"1"}),
        json!({"opacity":-1}),
        json!({"opacity":1001}),
        json!({"x":2147483648_i64}),
        json!({"rotate":20}),
    ] {
        reject("/timeline/0/keyframes/0/props", props);
    }
}

#[test]
fn rejects_unknown_versions_and_non_declarative_content() {
    for (path, s) in [
        ("/format", "matia.anim/2"),
        ("/profile", "beta-2"),
        ("/timeline/0/target", "unknown"),
        ("/interactions/0/trigger/target", "unknown"),
        ("/interactions/0/action/target", "unknown"),
        ("/interactions/0/trigger/type", "timer"),
        ("/interactions/0/action/type", "script"),
    ] {
        reject(path, json!(s));
    }
    let mut v = data();
    v["timeline"][0]["keyframes"][0]["easing"] = json!("unknown");
    assert!(parse(&v).is_err());
    let mut v = data();
    v["interactions"][0]["action"]["script"] = json!("alert()");
    assert!(parse(&v).is_err());
}

#[test]
fn requires_json_objects_not_positional_arrays() {
    reject("/page_size", json!([96000, 54000]));
    reject("/timeline/0/keyframes/0/props", json!([0, 0, 1000]));
    reject("/interactions/0/trigger", json!(["click", "a"]));
    let mut v = data();
    v["timeline"][0]["keyframes"][0]["easing"] = json!({"linear":null});
    assert!(parse(&v).is_err());
}

#[test]
fn rejects_duplicate_keys_malformed_json_and_noninteger_notation() {
    let text = data().to_string();
    for bad in [
        "{".to_owned(),
        text.replace("\"duration\":1200", "\"duration\":100,\"duration\":1200"),
        text.replace(":1200", ":1200.0"),
        text.replace(":1200", ":12e2"),
    ] {
        assert!(matches!(
            Timeline::from_json(bad.as_bytes()),
            Err(AnimError::Json { .. })
        ));
    }
}
