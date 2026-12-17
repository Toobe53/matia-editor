use std::{collections::BTreeSet, sync::Arc};

use matia_kernel::container::MtaArchive;
use matia_kernel::doc::resources::RESOURCE_ENTRY_PREFIX;
use matia_kernel::document::DocumentSource;
use serde_json::json;

use crate::{MT_INTERNAL, MT_INVALID};

const IMAGE_ERROR: i32 = 4001;
const PREVIEW_EDGE: u32 = 512;

pub(super) struct ImageAssets {
    names: Vec<String>,
    listing: Arc<[u8]>,
    preview: Option<(u64, Arc<[u8]>)>,
}

impl ImageAssets {
    pub(super) fn read(source: &DocumentSource) -> Result<Self, i32> {
        let archive = MtaArchive::open(source.bytes()).ok();
        let names_in_archive: BTreeSet<&str> = archive
            .as_ref()
            .into_iter()
            .flat_map(MtaArchive::entries)
            .filter_map(|name| name.strip_prefix(RESOURCE_ENTRY_PREFIX))
            .filter(|name| !name.is_empty() && !name.ends_with('/'))
            .collect();
        let names: Vec<String> = names_in_archive
            .iter()
            .filter(|name| name.to_ascii_lowercase().ends_with(".png"))
            .map(|name| (*name).to_owned())
            .collect();
        let missing: BTreeSet<&str> = source
            .tree()
            .nodes
            .iter()
            .filter(|node| node.kind == "Figure" && !node.unknown)
            .map(|node| node.text.trim())
            .filter(|name| !names_in_archive.contains(name))
            .collect();
        let entries: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                json!({"id": index + 1, "name": name, "diagnostic": null})
            })
            .chain(missing.into_iter().map(|name| {
                json!({"id": null, "name": name, "diagnostic": "MT-4001 图像：文档引用的素材缺失"})
            }))
            .collect();
        Ok(Self {
            names,
            listing: serde_json::to_vec(&entries)
                .map_err(|_| MT_INTERNAL)?
                .into(),
            preview: None,
        })
    }

    pub(super) fn listing(&self) -> Arc<[u8]> {
        Arc::clone(&self.listing)
    }

    pub(super) fn preview(&mut self, source: &DocumentSource, id: u64) -> Result<Arc<[u8]>, i32> {
        if self.preview.as_ref().map(|(cached, _)| *cached) != Some(id) {
            let index = id
                .checked_sub(1)
                .and_then(|index| usize::try_from(index).ok())
                .ok_or(MT_INVALID)?;
            let name = self.names.get(index).ok_or(MT_INVALID)?;
            self.preview = Some((id, read_preview(source, name)?.into()));
        }
        self.preview
            .as_ref()
            .map(|(_, png)| Arc::clone(png))
            .ok_or(MT_INTERNAL)
    }
}

fn read_preview(source: &DocumentSource, name: &str) -> Result<Vec<u8>, i32> {
    use matia_kernel::image::{decode_png, MAX_PNG_BYTES};

    let entry = format!("{RESOURCE_ENTRY_PREFIX}{name}");
    let bytes = matia_kernel::container::read_entry_bounded(source.bytes(), &entry, MAX_PNG_BYTES)
        .ok_or(IMAGE_ERROR)?;
    let image = decode_png(&bytes).map_err(|_| IMAGE_ERROR)?;
    let longest = image.width().max(image.height());
    let png = if longest > PREVIEW_EDGE {
        let width = (image.width() * PREVIEW_EDGE / longest).max(1);
        let height = (image.height() * PREVIEW_EDGE / longest).max(1);
        image
            .resize(width, height)
            .and_then(|resized| resized.view().encode_png())
    } else {
        image.view().encode_png()
    };
    png.map_err(|_| IMAGE_ERROR)
}
