// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 图形节点的最小数据模型。

use crate::path::Path;

/// 图形节点标识（文档内稳定编号）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u64);

/// 图形节点：编号 + 一条矢量路径。
///
/// 当前仅为最小骨架，尚未包含参数化图形参数、变换、样式或约束。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicNode {
    /// 文档内唯一标识。
    pub id: NodeId,
    /// 节点几何路径。
    pub path: Path,
}

impl GraphicNode {
    /// 用编号与路径构造节点。
    pub fn new(id: NodeId, path: Path) -> Self {
        Self { id, path }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::{PathSegment, Point};
    use matia_core::geom::Length;

    #[test]
    fn node_holds_id_and_path() {
        let path = Path::from_path_cmds(&[matia_core::outline::PathCmd::MoveTo(
            matia_core::outline::Point {
                x: Length::from_pt(1),
                y: Length::from_milli(500),
            },
        )])
        .unwrap_or_default();
        let node = GraphicNode::new(NodeId(7), path.clone());

        assert_eq!(node.id, NodeId(7));
        assert_eq!(node.path, path);
        assert_eq!(
            node.path.segments.as_slice(),
            &[PathSegment::MoveTo(Point {
                x: Length::from_milli(1_000),
                y: Length::from_milli(500),
            })]
        );
    }
}
