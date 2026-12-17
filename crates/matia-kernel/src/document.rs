// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! 打开的文档来源与组装后的正文快照，供保存、排版和导出共享。

use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use matia_core::error::Code;

use crate::anim::Timeline;
use crate::container::{self, MtaArchive, CANONICAL_ENTRY, CONTENT_JSON_ENTRY, MANIFEST_ENTRY};
use crate::doc::{check_features, Node, Tree, SUPPORTED_FORMAT};
use crate::mtafile;

/// 打开时的原始字节、解析树和附件。
pub struct DocumentSource {
    bytes: Arc<[u8]>,
    tree: Arc<Tree>,
    animation: OnceLock<Option<(Arc<[u8]>, Timeline)>>,
}

impl DocumentSource {
    /// 打开空文档、裸 canonical 或 `.mta` 容器，返回稳定的文档错误码。
    pub fn open(bytes: Arc<[u8]>) -> Result<Self, Code> {
        let tree = if bytes.is_empty() {
            Tree {
                nodes: Vec::new(),
                format_version: SUPPORTED_FORMAT,
            }
        } else if bytes.starts_with(b"PK\x03\x04") {
            let archive = MtaArchive::open(&bytes).map_err(|e| e.code)?;
            let required =
                json_string_array(archive.manifest().unwrap_or_default(), "features_required");
            check_features(&required).map_err(|e| e.code)?;
            let canonical = archive.canonical().ok_or(Code::DocContainerBroken)?;
            mtafile::read_tree_with_json_props(canonical, archive.content_json())
                .map_err(|e| e.code)?
        } else {
            Tree::from_canonical_bytes(&bytes).map_err(|e| e.code)?
        };
        Ok(Self {
            bytes,
            tree: Arc::new(tree),
            animation: OnceLock::new(),
        })
    }

    /// 打开时传入的字节，也是排版资源和演示附件的来源。
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// 打开时解析的原始语义树。
    pub fn tree(&self) -> &Arc<Tree> {
        &self.tree
    }

    /// 按文档顺序列出可独立编辑的普通叶子段落下标。
    pub fn editable_paragraphs(&self) -> Vec<usize> {
        let parents: HashSet<_> = self
            .tree
            .nodes
            .iter()
            .filter_map(|node| node.parent)
            .collect();
        self.tree
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, node)| {
                (node.kind == "Paragraph"
                    && !node.unknown
                    && !parents.contains(&i)
                    && node.parent.is_none_or(|parent| {
                        self.tree.nodes.get(parent).is_some_and(|parent| {
                            !parent.unknown
                                && matches!(parent.kind.as_str(), "Document" | "Section")
                        })
                    }))
                .then_some(i)
            })
            .collect()
    }

    /// 校验并缓存 beta-1 动画附件，缺失或无效时返回 `None`。
    pub fn animation(&self) -> Option<&(Arc<[u8]>, Timeline)> {
        self.animation
            .get_or_init(|| {
                let bytes = container::read_entry(&self.bytes, "anim/source.json")?;
                let timeline = Timeline::from_json(&bytes).ok()?;
                Some((bytes.into(), timeline))
            })
            .as_ref()
    }

    /// 将独立的正文与插件改动叠加到同一快照。
    ///
    /// 段落索引来自 `editable_paragraphs`，插件树须保留原段落的位置与 ID。
    pub fn snapshot(
        self: &Arc<Self>,
        edit_paragraph: Option<usize>,
        text: &str,
        tree: Arc<Tree>,
    ) -> Result<DocumentSnapshot, Code> {
        let changes = edit_paragraph.into_iter().map(|i| (i, text));
        let new_paragraph = if edit_paragraph.is_none() { text } else { "" };
        self.snapshot_with_paragraphs(changes, new_paragraph, tree)
    }

    /// 组装所有可编辑段落与插件改动。插件树须保留这些段落的位置和 ID。
    /// 没有原有可编辑段落时，`new_paragraph` 非空则追加一段。
    pub fn snapshot_with_paragraphs<'a>(
        self: &Arc<Self>,
        paragraphs: impl IntoIterator<Item = (usize, &'a str)>,
        new_paragraph: &str,
        mut tree: Arc<Tree>,
    ) -> Result<DocumentSnapshot, Code> {
        let mut changed = !new_paragraph.is_empty() || !Arc::ptr_eq(&tree, &self.tree);
        for (i, text) in paragraphs {
            let original = self.tree.nodes.get(i).ok_or(Code::DocMalformed)?;
            let candidate = tree.nodes.get(i).ok_or(Code::DocMalformed)?;
            if original.kind != "Paragraph"
                || original.id != candidate.id
                || candidate.kind != original.kind
            {
                return Err(Code::DocMalformed);
            }
            if original.text != text {
                Arc::make_mut(&mut tree).nodes[i].text = text.to_owned();
                changed = true;
            }
        }
        if changed {
            let version = if tree.format_version < SUPPORTED_FORMAT
                && tree.nodes.iter().any(|node| !node.props.is_default())
            {
                SUPPORTED_FORMAT
            } else {
                tree.format_version.max(3)
            };
            if tree.format_version != version {
                Arc::make_mut(&mut tree).format_version = version;
            }
        }
        if !new_paragraph.is_empty() {
            let current = Arc::make_mut(&mut tree);
            let ids: HashSet<_> = current.nodes.iter().map(|node| node.id.as_str()).collect();
            let id = (1..)
                .map(|seq| format!("par-{seq:04}"))
                .find(|id| !ids.contains(id.as_str()))
                .unwrap_or_default();
            let parent = current
                .nodes
                .iter()
                .position(|node| node.kind == "Document" && !node.unknown);
            current.nodes.push(Node {
                id,
                kind: "Paragraph".into(),
                parent,
                unknown: false,
                text: new_paragraph.to_owned(),
                props: Default::default(),
            });
        }
        Ok(DocumentSnapshot {
            source: Arc::clone(self),
            tree,
            changed,
        })
    }
}

/// 提交时的正文与原始附件，可在后台使用。
pub struct DocumentSnapshot {
    source: Arc<DocumentSource>,
    tree: Arc<Tree>,
    changed: bool,
}

impl DocumentSnapshot {
    /// 组装后的当前语义树。
    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    /// 附件随打开时的文档来源保留。
    pub fn source(&self) -> &DocumentSource {
        &self.source
    }

    /// 编码当前 `.mta`，保留可透传附件和 manifest 字段并刷新校验和。
    pub fn encode(&self) -> Result<Arc<[u8]>, Code> {
        let doc = &self.source.bytes;
        let original_tree = &self.source.tree;
        let tree = &self.tree;
        let container = doc.starts_with(b"PK\x03\x04");
        if container && !self.changed {
            return Ok(Arc::clone(doc));
        }
        let canonical = if !self.changed && !doc.is_empty() {
            doc.to_vec()
        } else {
            tree.to_canonical().into_bytes()
        };
        if Tree::from_canonical_bytes(&canonical).map_err(|e| e.code)? != **tree {
            return Err(Code::DocMalformed);
        }

        let mut extras = Vec::new();
        let manifest = if container {
            let archive = MtaArchive::open(doc).map_err(|e| e.code)?;
            if let Some(json) = archive.content_json() {
                if !mtafile::can_drop_content_json(original_tree, json) {
                    return Err(Code::DocMalformed);
                }
            }
            extras = mtafile::passthrough_entries(doc).map_err(|e| e.code)?;
            extras.retain(|(name, _)| name != CONTENT_JSON_ENTRY);
            let original = archive.manifest().ok_or(Code::DocContainerBroken)?;
            if tree.format_version != original_tree.format_version {
                let mut manifest: serde_json::Value =
                    serde_json::from_slice(original).map_err(|_| Code::DocContainerBroken)?;
                let fields = manifest.as_object_mut().ok_or(Code::DocContainerBroken)?;
                fields.insert("format_version".into(), tree.format_version.into());
                serde_json::to_vec(&manifest).map_err(|_| Code::DocContainerBroken)?
            } else {
                original.to_vec()
            }
        } else {
            format!(r#"{{"format_version":{}}}"#, tree.format_version).into_bytes()
        };
        let mut entries = vec![
            (MANIFEST_ENTRY, manifest.as_slice()),
            (CANONICAL_ENTRY, canonical.as_slice()),
        ];
        entries.extend(
            extras
                .iter()
                .map(|(name, data)| (name.as_str(), data.as_slice())),
        );
        container::encode_with_refreshed_checksums(&entries)
            .map(Arc::from)
            .map_err(|e| e.code)
    }
}

// Preserve the existing features_required parser for older manifests.
fn json_string_array(json: &[u8], key: &str) -> Vec<String> {
    let text = String::from_utf8_lossy(json);
    let needle = format!("\"{key}\"");
    let Some(k) = text.find(&needle) else {
        return Vec::new();
    };
    let rest = &text[k + needle.len()..];
    let Some(open) = rest.find('[') else {
        return Vec::new();
    };
    let Some(close) = rest[open..].find(']') else {
        return Vec::new();
    };
    let body = &rest[open + 1..open + close];
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    for c in body.chars() {
        if in_str {
            if c == '"' {
                in_str = false;
                out.push(std::mem::take(&mut cur));
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_str = true;
        }
    }
    out
}
