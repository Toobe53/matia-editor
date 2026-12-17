// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! Bounded fixed-point vector figure resources. No XML, external links or scripts.

use std::collections::BTreeMap;

use crate::container;
use crate::geom::Length;
use crate::outline::{PathCmd, Point};

use super::{ResourceIssue, RESOURCE_ENTRY_PREFIX};

const MAX_BYTES: usize = 32 * 1024;
const MAX_COMMANDS: usize = 512;
const MAX_RESOURCES: usize = 64;
const MAX_DIMENSION: i32 = 4_000_000;

/// Decoded `resources/*.mvec` figures, keyed by their `Figure.text` resource name.
pub type VectorMap = BTreeMap<String, VectorResource>;

/// A black compound fill path on a fixed-point viewport (milli-pt, y up).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VectorResource {
    pub(crate) width: Length,
    pub(crate) height: Length,
    pub(crate) path: Vec<PathCmd>,
}

/// Decode `.mvec` resources from a `.mta` archive. Malformed resources produce
/// a named issue and are not added to the map. Bare canonical text has no resources.
pub fn decode_vectors(bytes: &[u8]) -> (VectorMap, Vec<ResourceIssue>) {
    let mut vectors = VectorMap::new();
    let mut issues = Vec::new();
    let Ok(archive) = container::MtaArchive::open(bytes) else {
        return (vectors, issues);
    };
    let mut names: Vec<_> = archive
        .entries()
        .into_iter()
        .filter_map(|name| {
            name.strip_prefix(RESOURCE_ENTRY_PREFIX)
                .map(|key| (name, key))
        })
        .filter(|(_, key)| key.ends_with(".mvec"))
        .collect();
    names.sort_unstable();
    for (i, (name, key)) in names.into_iter().enumerate() {
        let vector = (i < MAX_RESOURCES)
            .then(|| container::read_entry_bounded(bytes, name, MAX_BYTES))
            .flatten()
            .as_deref()
            .and_then(decode);
        if let Some(vector) = vector {
            vectors.insert(key.to_owned(), vector);
        } else {
            issues.push(ResourceIssue {
                name: key.to_owned(),
                message: "MT-4001 矢量图：无效或超限的 MATIA-VECTOR-1 资源".to_owned(),
            });
        }
    }
    (vectors, issues)
}

fn decode(bytes: &[u8]) -> Option<VectorResource> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut tokens = text.split_ascii_whitespace();
    if tokens.next()? != "MATIA-VECTOR-1" {
        return None;
    }
    let dimension = |token: &str| {
        token
            .parse::<i32>()
            .ok()
            .filter(|v| (1..=MAX_DIMENSION).contains(v))
    };
    let width = dimension(tokens.next()?)?;
    let height = dimension(tokens.next()?)?;
    let mut path = Vec::new();
    let mut edges = None;
    while let Some(op) = tokens.next() {
        if path.len() == MAX_COMMANDS {
            return None;
        }
        let mut point = || {
            let x = tokens.next()?.parse::<i32>().ok()?;
            let y = tokens.next()?.parse::<i32>().ok()?;
            ((0..=width).contains(&x) && (0..=height).contains(&y)).then_some(Point {
                x: Length::from_milli(x),
                y: Length::from_milli(y),
            })
        };
        let cmd = match (op, edges) {
            ("M", None) => {
                edges = Some(0);
                PathCmd::MoveTo(point()?)
            }
            ("L", Some(n)) => {
                edges = Some(n + 1);
                PathCmd::LineTo(point()?)
            }
            ("Q", Some(n)) => {
                edges = Some(n + 2);
                PathCmd::QuadTo(point()?, point()?)
            }
            ("C", Some(n)) => {
                edges = Some(n + 2);
                PathCmd::CurveTo(point()?, point()?, point()?)
            }
            ("Z", Some(n)) if n >= 2 => {
                edges = None;
                PathCmd::Close
            }
            _ => return None,
        };
        path.push(cmd);
    }
    if path.is_empty() || edges.is_some() {
        return None;
    }
    Some(VectorResource {
        width: Length::from_milli(width),
        height: Length::from_milli(height),
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vector_resource_grammar_requires_bounded_closed_geometry() {
        let v = decode(b"MATIA-VECTOR-1 210 110 M 0 0 L 210 0 Q 210 110 0 110 Z")
            .expect("valid vector");
        assert_eq!((v.width.milli(), v.height.milli()), (210, 110));
        assert_eq!(v.path.len(), 4);
        for invalid in [
            "MATIA-VECTOR-1 -1 110 M 0 0 L 1 0 L 1 1 Z",
            "MATIA-VECTOR-1 210 110 M 0 0 L 211 0 L 1 1 Z",
            "MATIA-VECTOR-1 210 110 M 0 0 L 210 0 L 1 1",
            "MATIA-VECTOR-1 210 110 M 0 0 L 210 0 Z",
            "MATIA-VECTOR-1 210 110 L 0 0 L 210 0 L 1 1 Z",
            "MATIA-VECTOR-1 210 110 M 0 0 L 210 0 L 1 1 Z <script>",
        ] {
            assert!(decode(invalid.as_bytes()).is_none(), "{invalid}");
        }
    }
}
