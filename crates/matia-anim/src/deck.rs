// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 从同一已验证时间轴生成所有派生条目。读取时重新生成以校验清单和离线页。

use std::collections::BTreeMap;

use matia_core::container;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::{AnimError, Timeline};

const PLAYER: &str = include_str!("../../../web/player/player.html");
const DATA: &str = "<script id=\"animation\" type=\"application/json\">";
const END: &str = "</script>";

fn hash(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

fn json_bytes(value: &impl serde::Serialize) -> Result<Vec<u8>, AnimError> {
    serde_json::to_vec(value).map_err(|_| AnimError::Deck)
}

fn player(animation: &[u8]) -> Result<Vec<u8>, AnimError> {
    let (before, rest) = PLAYER.split_once(DATA).ok_or(AnimError::Deck)?;
    let (_, after) = rest.split_once(END).ok_or(AnimError::Deck)?;
    // 当前字段都已限制字符集。即使将来加了自由文本，也不允许结束内联 JSON 元素。
    let text = std::str::from_utf8(animation)
        .map_err(|_| AnimError::Deck)?
        .replace('<', "\\u003c");
    Ok(format!("{before}{DATA}\n{text}\n{END}{after}").into_bytes())
}

impl Timeline {
    // beta-1 仅含预定位的矩形。颜色、ID 按绘制顺序取自 anim.json。
    fn layout_bytes(&self) -> Vec<u8> {
        let mut bytes = b"MTAR\x01".to_vec();
        let size = &self.animation.page_size;
        bytes.extend(size.w.to_le_bytes());
        bytes.extend(size.h.to_le_bytes());
        for item in self.animation.items() {
            let rect = &item.rect;
            for value in [rect.x, rect.y, rect.w, rect.h] {
                bytes.extend(value.to_le_bytes());
            }
        }
        bytes
    }

    fn deck_entries(&self) -> Result<BTreeMap<&'static str, Vec<u8>>, AnimError> {
        let anim = json_bytes(&self.animation)?;
        let html = player(&anim)?;
        let layout = self.layout_bytes();
        let source = json!({
            "format": "matia.anim/1", "profile":"beta-1",
            "source":"anim.json", "hash":hash(&anim), "layout_hash":hash(&layout)
        });
        let mut entries = BTreeMap::from([
            ("anim.json", anim),
            ("fonts/", Vec::new()),
            (
                "interactions.json",
                json_bytes(&self.animation.interactions)?,
            ),
            ("layout.bin", layout),
            ("player.html", html),
            ("source.json", json_bytes(&source)?),
            ("timeline.json", json_bytes(&self.animation.timeline)?),
        ]);
        let hashes: BTreeMap<_, _> = entries
            .iter()
            .map(|(name, data)| (*name, hash(data)))
            .collect();
        let manifest = json!({
            "format":"matia.mdeck/1", "profile":"beta-1", "entry":"player.html",
            "read_only":true, "hashes":hashes
        });
        entries.insert("manifest.json", json_bytes(&manifest)?);
        Ok(entries)
    }

    /// 将单页矢量样例发布为确定性的只读 STORE ZIP，不含 `.mta` 可编辑源。
    pub fn to_mdeck(&self) -> Result<Vec<u8>, AnimError> {
        let entries = self.deck_entries()?;
        let borrowed: Vec<_> = entries
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect();
        container::encode(&borrowed).map_err(|_| AnimError::Deck)
    }

    /// 验证本版本发布的包，返回只读时间轴。清单、所有派生数据与内置播放器必须逐字节一致。
    /// 校验能发现损坏，不能认证外部来源的发布者身份。
    pub fn open_mdeck(bytes: &[u8]) -> Result<Self, AnimError> {
        let files = container::read_entries(bytes).ok_or(AnimError::Deck)?;
        let (_, anim) = files
            .iter()
            .find(|(name, _)| name == "anim.json")
            .ok_or(AnimError::Deck)?;
        let timeline = Self::from_json(anim)?;
        let mut expected = timeline.deck_entries()?;
        for (name, data) in files {
            if expected.remove(name.as_str()).as_ref() != Some(&data) {
                return Err(AnimError::Deck);
            }
        }
        if !expected.is_empty() {
            return Err(AnimError::Deck);
        }
        Ok(timeline)
    }
}
