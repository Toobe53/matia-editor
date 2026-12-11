// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 文档模型（.mta 语义树 + 版本迁移）。
#![deny(missing_docs)]

/// 一个文档节点（扁平化存储：父节点用下标表示）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// 节点 ID（`前缀-4位序号`）
    pub id: String,
    /// 节点类型
    pub kind: String,
    /// 父节点下标（根为 None）
    pub parent: Option<usize>,
    /// 是否为未知类型（读旧/新版本时保留原样）
    pub unknown: bool,
}

/// 文档树。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    /// 全部节点
    pub nodes: Vec<Node>,
    /// 文档格式版本
    pub format_version: u16,
}

/// 当前引擎支持的最高格式版本。
pub const SUPPORTED_FORMAT: u16 = 2;
/// 引擎至少能读的旧版本。
pub const MIN_SUPPORTED_FORMAT: u16 = 0;

impl Tree {
    /// 序列化为固定字段顺序的文本（键序稳定，ADR-0002 / PRD §4.4）。
    pub fn to_canonical(&self) -> String {
        let mut s = format!("format_version\t{}\n", self.format_version);
        for n in &self.nodes {
            s.push_str(&format!(
                "{}\t{}\t{}\t{}\n",
                n.id,
                n.kind,
                n.parent
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "-".into()),
                if n.unknown { 1 } else { 0 }
            ));
        }
        s
    }

    /// 从 `to_canonical` 的输出还原。
    pub fn from_canonical(s: &str) -> Result<Tree, String> {
        let mut lines = s.lines();
        let head = lines.next().ok_or("缺少头部")?;
        let ver: u16 = head
            .strip_prefix("format_version\t")
            .ok_or("头部格式错误")?
            .parse()
            .map_err(|_| "版本号解析失败")?;
        if ver > SUPPORTED_FORMAT {
            return Err(format!("文档格式版本过高：{ver}"));
        }
        let mut nodes = Vec::new();
        for line in lines {
            if line.trim().is_empty() {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() != 4 {
                return Err(format!("节点行格式错误: {line}"));
            }
            // 严格解析：任何字段不合法都必须报错，不得静默丢数据（开发规范 §3）
            let parent = if f[2] == "-" {
                None
            } else {
                Some(
                    f[2].parse::<usize>()
                        .map_err(|_| format!("父节点下标非法: {}", f[2]))?,
                )
            };
            let unknown = match f[3] {
                "0" => false,
                "1" => true,
                other => return Err(format!("unknown 字段非法: {other}")),
            };
            if let Some(p) = parent {
                if p >= nodes.len() {
                    return Err(format!("父节点下标越界: {p}"));
                }
            }
            nodes.push(Node {
                id: f[0].to_string(),
                kind: f[1].to_string(),
                parent,
                unknown,
            });
        }
        Ok(Tree {
            nodes,
            format_version: ver,
        })
    }
}

/// 版本是否在可读范围内（至少 `当前 - 2`）。
pub fn is_readable(version: u16) -> bool {
    version <= SUPPORTED_FORMAT && version + 2 >= SUPPORTED_FORMAT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Tree {
        Tree {
            format_version: 2,
            nodes: vec![
                Node {
                    id: "doc-0001".into(),
                    kind: "Document".into(),
                    parent: None,
                    unknown: false,
                },
                Node {
                    id: "par-0002".into(),
                    kind: "Paragraph".into(),
                    parent: Some(0),
                    unknown: false,
                },
                Node {
                    id: "weird-0003".into(),
                    kind: "FutureNode".into(),
                    parent: Some(0),
                    unknown: true,
                },
            ],
        }
    }

    #[test]
    fn test_doc_roundtrip() {
        let t = sample();
        let back = Tree::from_canonical(&t.to_canonical()).unwrap();
        assert_eq!(t, back);
    }

    #[test]
    fn test_doc_key_order_stable() {
        let a = sample().to_canonical();
        let b = sample().to_canonical();
        assert_eq!(a, b, "同一文档两次序列化必须字节相同");
        assert!(a.starts_with("format_version\t2\n"));
    }

    #[test]
    fn test_doc_unknown_node_preserved() {
        let t = sample();
        let back = Tree::from_canonical(&t.to_canonical()).unwrap();
        assert!(back
            .nodes
            .iter()
            .any(|n| n.kind == "FutureNode" && n.unknown));
    }

    #[test]
    fn test_doc_rejects_malformed_fields() {
        // 父节点下标非法
        assert!(Tree::from_canonical("format_version\t2\n a-0001\tText\tXX\t0\n").is_err());
        // 父节点下标越界
        assert!(Tree::from_canonical("format_version\t2\n a-0001\tText\t5\t0\n").is_err());
        // unknown 字段非法
        assert!(Tree::from_canonical("format_version\t2\n a-0001\tText\t-\t7\n").is_err());
        // 字段数不对
        assert!(Tree::from_canonical("format_version\t2\n bad line\n").is_err());
    }

    #[test]
    fn test_doc_migration_supported_range() {
        assert!(is_readable(2));
        assert!(is_readable(1));
        assert!(is_readable(0));
        assert!(!is_readable(3));
        assert!(Tree::from_canonical("format_version\t9\n").is_err());
    }
}
