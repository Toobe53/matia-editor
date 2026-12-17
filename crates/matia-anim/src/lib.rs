// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 单页动画发布子集（`matia.anim/1`, `beta-1`）。时间以整数毫秒计，
//! [`Timeline`] 不读取系统时钟，也不修改排版几何。点击状态只存在于 [`Playback`]。

mod deck;
mod model;

use std::collections::{BTreeMap, BTreeSet};

use matia_core::geom::Length;
use model::{Animation, Easing, Item, Keyframe, Object, Props};

/// 拒绝原因只报告结构位置，不向日志回显文档内容。
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AnimError {
    #[error("invalid animation JSON at {line}:{column}")]
    Json { line: usize, column: usize },
    #[error("unsupported animation version or profile")]
    Version,
    #[error("invalid page or scene")]
    Scene,
    #[error("invalid or duplicate item at index {0}")]
    Item(usize),
    #[error("missing target, duplicate track or empty keyframes at track {0}")]
    Track(usize),
    #[error("invalid keyframe {frame} in track {track}")]
    Keyframe { track: usize, frame: usize },
    #[error("invalid interaction at index {0}")]
    Interaction(usize),
    #[error("invalid or inconsistent beta-1 deck")]
    Deck,
}

/// 一个图元在给定时刻相对于布局原点的位移和最终不透明度（千分比）。
#[derive(Debug, PartialEq, Eq)]
pub struct Sample<'a> {
    pub target: &'a str,
    pub x: Length,
    pub y: Length,
    pub opacity: u16,
}

/// 已校验、不可变的时间轴，轨道按图元绘制顺序索引。
pub struct Timeline {
    animation: Animation,
    tracks: Vec<Option<usize>>,
    // 与 interactions 等长，避免点击时按名称重复查找动作目标。
    action_targets: Vec<usize>,
}

/// 单次播放的显隐覆盖。重播时从 [`Timeline::playback`] 取得新状态。
pub struct Playback<'a> {
    timeline: &'a Timeline,
    hidden: Vec<bool>,
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

impl Animation {
    fn items(&self) -> &[Object<Item>] {
        &self.scenes[0].layers[0].items
    }
}

impl Timeline {
    /// 解析并校验 beta-1 `anim.json`，包括 ID 引用、关键帧顺序与数值范围。
    pub fn from_json(bytes: &[u8]) -> Result<Self, AnimError> {
        let Object(animation): Object<Animation> =
            serde_json::from_slice(bytes).map_err(|e| AnimError::Json {
                line: e.line(),
                column: e.column(),
            })?;
        if animation.format != "matia.anim/1" || animation.profile != "beta-1" {
            return Err(AnimError::Version);
        }
        let scene = &animation.scenes[0];
        if animation.page_size.w <= 0
            || animation.page_size.h <= 0
            || scene.page != 0
            || !valid_id(&scene.id)
            || !valid_id(&scene.layers[0].id)
            || animation.items().is_empty()
        {
            return Err(AnimError::Scene);
        }
        let mut items = BTreeMap::new();
        for (i, item) in animation.items().iter().enumerate() {
            if !valid_id(&item.id)
                || items.insert(&item.id, i).is_some()
                || item.kind != "vector"
                || item.rect.w <= 0
                || item.rect.h <= 0
                || item.fill.len() != 7
                || !item.fill.starts_with('#')
                || !item.fill.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
            {
                return Err(AnimError::Item(i));
            }
        }
        let mut tracks = vec![None; items.len()];
        for (i, track) in animation.timeline.iter().enumerate() {
            let &index = items.get(&track.target).ok_or(AnimError::Track(i))?;
            if track.keyframes.is_empty() || tracks[index].replace(i).is_some() {
                return Err(AnimError::Track(i));
            }
            let mut last = None;
            for (j, key) in track.keyframes.iter().enumerate() {
                let Props { x, y, opacity } = *key.props;
                if key.t > animation.duration
                    || last.is_some_and(|t| key.t <= t)
                    || (x.is_none() && y.is_none() && opacity.is_none())
                    || opacity.is_some_and(|v| !(0..=1000).contains(&v))
                {
                    return Err(AnimError::Keyframe { track: i, frame: j });
                }
                last = Some(key.t);
            }
        }
        let mut ids = BTreeSet::new();
        let mut action_targets = Vec::new();
        for (i, interaction) in animation.interactions.iter().enumerate() {
            let trigger = &interaction.trigger;
            let action = &interaction.action;
            if !valid_id(&interaction.id)
                || !ids.insert(&interaction.id)
                || trigger.r#type != "click"
                || !items.contains_key(&trigger.target)
                || !matches!(action.r#type.as_str(), "show" | "hide")
            {
                return Err(AnimError::Interaction(i));
            }
            action_targets.push(*items.get(&action.target).ok_or(AnimError::Interaction(i))?);
        }
        Ok(Self {
            animation,
            tracks,
            action_targets,
        })
    }

    /// 末帧所在的时间轴上界，单位为毫秒。
    pub fn duration(&self) -> u32 {
        self.animation.duration
    }

    /// 返回已经校验的文档交互数组 JSON，供独立交互导出复用。
    pub fn interactions_json(&self) -> Result<String, AnimError> {
        serde_json::to_string(&self.animation.interactions).map_err(|_| AnimError::Deck)
    }

    /// 按布局绘制顺序采样，不使用任何点击历史。越界时间保持终态。
    pub fn sample(&self, t: u32) -> Vec<Sample<'_>> {
        self.sample_with(t, |_, item| item.hidden)
    }

    /// 开始独立播放，不共享其他播放实例的交互状态。
    pub fn playback(&self) -> Playback<'_> {
        Playback {
            timeline: self,
            hidden: self.animation.items().iter().map(|i| i.hidden).collect(),
        }
    }

    fn sample_with(&self, t: u32, hidden: impl Fn(usize, &Item) -> bool) -> Vec<Sample<'_>> {
        self.animation
            .items()
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let frames = self.tracks[i]
                    .map_or(&[][..], |n| self.animation.timeline[n].keyframes.as_slice());
                let [x, y, opacity] = interpolate(frames, t);
                Sample {
                    target: &item.id,
                    x: Length::from_milli(x),
                    y: Length::from_milli(y),
                    opacity: if hidden(i, item) { 0 } else { opacity as u16 },
                }
            })
            .collect()
    }
}

impl Playback<'_> {
    /// 宿主完成命中测试后调用。按声明顺序执行，返回匹配的交互数。
    pub fn click(&mut self, target: &str) -> usize {
        let mut count = 0;
        for (interaction, &index) in self
            .timeline
            .animation
            .interactions
            .iter()
            .zip(&self.timeline.action_targets)
        {
            if interaction.trigger.target == target {
                self.hidden[index] = interaction.action.r#type == "hide";
                count += 1;
            }
        }
        count
    }

    /// 使用当前点击状态采样。跳转时间不会重置显隐。
    pub fn sample(&self, t: u32) -> Vec<Sample<'_>> {
        self.timeline.sample_with(t, |i, _| self.hidden[i])
    }
}

impl Props {
    fn values(self) -> [i32; 3] {
        [
            self.x.unwrap_or_default(),
            self.y.unwrap_or_default(),
            self.opacity.unwrap_or(1000),
        ]
    }
}

fn interpolate(frames: &[Object<Keyframe>], t: u32) -> [i32; 3] {
    let (left, right) = frames.split_at(frames.partition_point(|key| key.t <= t));
    let (a, b) = match (left.last(), right.first()) {
        (None, None) => return Props::default().values(),
        (Some(key), None) | (None, Some(key)) => return key.props.values(),
        (Some(a), Some(b)) => (a, b),
    };
    let n = i128::from(t - a.t);
    let d = i128::from(b.t - a.t);
    let (p, q) = match a.easing {
        Easing::Linear => (n, d),
        Easing::StepEnd => return a.props.values(),
        Easing::EaseIn => (n.pow(3), d.pow(3)),
        Easing::EaseOut => (d.pow(3) - (d - n).pow(3), d.pow(3)),
        Easing::EaseInOut if n * 2 < d => (4 * n.pow(3), d.pow(3)),
        Easing::EaseInOut => (d.pow(3) - 4 * (d - n).pow(3), d.pow(3)),
    };
    let start = a.props.values();
    let end = b.props.values();
    // 0 <= p <= q <= (2^32-1)^3. A weighted sum fits i128 even for i32::MIN;
    // forming (end-start)*p instead could require an extra bit.
    std::array::from_fn(|i| {
        let sum = i128::from(start[i]) * (q - p) + i128::from(end[i]) * p;
        ((sum + sum.signum() * (q / 2)) / q) as i32
    })
}
