// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors

use matia_anim::Timeline;
use matia_core::container::{self, MtaArchive};
use serde_json::Value;
use sha2::{Digest, Sha256};

const DEMO: &str = include_str!("../../../web/player/player.html");

fn embedded_data(html: &str) -> &str {
    html.split_once("<script id=\"animation\" type=\"application/json\">")
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0
        .trim()
}

fn demo() -> Timeline {
    Timeline::from_json(embedded_data(DEMO).as_bytes()).unwrap()
}

fn repack(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let entries: Vec<_> = files
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    container::encode(&entries).unwrap()
}

#[test]
fn offline_demo_has_ten_animated_items_and_one_click() {
    let t = demo();
    assert_eq!(t.sample(0).len(), 10);
    assert!(t.sample(0).iter().all(|s| s.opacity == 0));
    assert_eq!(t.sample(150)[0].opacity, 1000);
    assert_eq!(t.sample(450)[1].opacity, 500);
    assert_eq!(t.sample(650)[2].y.milli(), 7500);
    let end = t.sample(t.duration());
    assert!(end
        .iter()
        .all(|s| s.opacity == 1000 && s.x.milli() == 0 && s.y.milli() == 0));
    let mut p = t.playback();
    assert_eq!(p.click("J"), 1);
    assert_eq!(p.sample(t.duration())[9].opacity, 0);
    assert_eq!(t.sample(t.duration()), end);
}

#[test]
fn roundtrip_verifies_manifest_hashes_layout_and_read_only_contract() {
    let t = demo();
    let bytes = t.to_mdeck().unwrap();
    assert!(MtaArchive::open(&bytes).is_err());
    let restored = Timeline::open_mdeck(&bytes).unwrap();
    assert_eq!(restored.to_mdeck().unwrap(), bytes);
    for ms in [0, 150, 1399, 2567, 3600, u32::MAX] {
        assert_eq!(restored.sample(ms), t.sample(ms));
    }
    let files = container::read_entries(&bytes).unwrap();
    let read = |key: &str| {
        files
            .iter()
            .find(|(name, _)| name == key)
            .unwrap()
            .1
            .as_slice()
    };
    let json = |key: &str| serde_json::from_slice::<Value>(read(key)).unwrap();
    let manifest = json("manifest.json");
    assert_eq!(manifest["entry"], "player.html");
    assert_eq!(manifest["read_only"], true);
    assert_eq!(manifest["hashes"].as_object().unwrap().len(), 7);
    for (name, data) in &files {
        if name != "manifest.json" {
            assert_eq!(
                manifest["hashes"][name],
                format!("sha256:{:x}", Sha256::digest(data))
            );
        }
    }
    assert_eq!(
        json("source.json")["layout_hash"],
        manifest["hashes"]["layout.bin"]
    );
    assert_eq!(json("source.json")["hash"], manifest["hashes"]["anim.json"]);
    assert!(read("fonts/").is_empty());
    let layout = read("layout.bin");
    assert_eq!(&layout[..5], b"MTAR\x01");
    assert_eq!(layout.len(), 13 + 10 * 16);
    assert_eq!(&layout[13..17], &90_000_i32.to_le_bytes());
    let anim = json("anim.json");
    assert_eq!(json("timeline.json"), anim["timeline"]);
    assert_eq!(json("interactions.json"), anim["interactions"]);
    let html = std::str::from_utf8(read("player.html")).unwrap();
    assert_eq!(embedded_data(html).as_bytes(), read("anim.json"));
}

#[test]
fn every_entry_is_required_and_tampering_fails_even_with_valid_zip_crc() {
    let bytes = demo().to_mdeck().unwrap();
    let files = container::read_entries(&bytes).unwrap();
    for i in 0..files.len() {
        let mut changed = files.clone();
        changed[i].1.push(b' ');
        assert!(
            Timeline::open_mdeck(&repack(&changed)).is_err(),
            "changed {}",
            files[i].0
        );
        changed.remove(i);
        assert!(
            Timeline::open_mdeck(&repack(&changed)).is_err(),
            "removed {}",
            files[i].0
        );
    }
    let mut editable = files;
    editable.push(("content.canonical".into(), b"source".to_vec()));
    assert!(Timeline::open_mdeck(&repack(&editable)).is_err());
    assert!(Timeline::open_mdeck(&bytes[..bytes.len() / 2]).is_err());
}

#[test]
fn custom_animation_replaces_entire_demo_in_player() {
    let mut anim: Value = serde_json::from_str(embedded_data(DEMO)).unwrap();
    anim["duration"] = 4000.into();
    anim["interactions"] = Value::Array(Vec::new());
    let t = Timeline::from_json(anim.to_string().as_bytes()).unwrap();
    let bytes = t.to_mdeck().unwrap();
    let html = container::read_entry(&bytes, "player.html").unwrap();
    let data = embedded_data(std::str::from_utf8(&html).unwrap());
    assert_eq!(
        Timeline::from_json(data.as_bytes()).unwrap().duration(),
        4000
    );
    assert_eq!(
        Timeline::open_mdeck(&bytes).unwrap().playback().click("J"),
        0
    );
}
