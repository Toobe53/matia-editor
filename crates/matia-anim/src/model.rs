// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! `matia.anim/1` beta-1 wire types. Only validated timelines cross the crate boundary.

use serde::{Deserialize, Deserializer, Serialize};

// Serde's derived named structs also accept positional arrays. The wire schema
// requires JSON objects, so ask for a map before delegating to the struct.
#[derive(Serialize)]
#[serde(transparent)]
pub(crate) struct Object<T>(pub T);

impl<T> std::ops::Deref for Object<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Map<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Map<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                m: M,
            ) -> Result<Self::Value, M::Error> {
                T::deserialize(serde::de::value::MapAccessDeserializer::new(m)).map(Object)
            }
        }
        d.deserialize_map(Map(std::marker::PhantomData))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Animation {
    pub format: String,
    pub profile: String,
    pub duration: u32,
    pub page_size: Object<Size>,
    pub scenes: [Object<Scene>; 1],
    pub timeline: Vec<Object<Track>>,
    pub interactions: Vec<Object<Interaction>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Size {
    pub w: i32,
    pub h: i32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Scene {
    pub id: String,
    pub page: u32,
    pub layers: [Object<Layer>; 1],
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layer {
    pub id: String,
    pub items: Vec<Object<Item>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Item {
    pub id: String,
    pub kind: String,
    pub rect: Object<Rect>,
    pub fill: String,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Track {
    pub target: String,
    pub keyframes: Vec<Object<Keyframe>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Keyframe {
    pub t: u32,
    pub props: Object<Props>,
    #[serde(default, deserialize_with = "easing_name")]
    pub easing: Easing,
}

fn easing_name<'de, D: Deserializer<'de>>(d: D) -> Result<Easing, D::Error> {
    let name = String::deserialize(d)?;
    Easing::deserialize(serde::de::value::StringDeserializer::new(name))
}

// Missing properties have defaults, explicit JSON nulls are not integers.
fn integer<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i32>, D::Error> {
    i32::deserialize(d).map(Some)
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Props {
    #[serde(
        default,
        deserialize_with = "integer",
        skip_serializing_if = "Option::is_none"
    )]
    pub x: Option<i32>,
    #[serde(
        default,
        deserialize_with = "integer",
        skip_serializing_if = "Option::is_none"
    )]
    pub y: Option<i32>,
    #[serde(
        default,
        deserialize_with = "integer",
        skip_serializing_if = "Option::is_none"
    )]
    pub opacity: Option<i32>,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Easing {
    #[default]
    Linear,
    StepEnd,
    EaseIn,
    EaseOut,
    EaseInOut,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Interaction {
    pub id: String,
    pub trigger: Object<Trigger>,
    pub action: Object<Action>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Trigger {
    pub r#type: String,
    pub target: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Action {
    pub r#type: String,
    pub target: String,
}
