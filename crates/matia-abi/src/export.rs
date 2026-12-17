// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use matia_core::error::Code;
use matia_kernel::doc::resources::{decode_resources, decode_vectors};
use matia_kernel::document::{DocumentSnapshot, DocumentSource};
use matia_kernel::layout::{
    layout_with_vectors, LayoutDiagnostic, LayoutOptions, LayoutResult, PageSetup,
};
use matia_kernel::render::registry::{Capabilities, ExportOpts, ExporterId, Registry};

use crate::task::Effect;
use crate::{
    lookup_handle, record_error, record_error_locked, MT_INTERNAL, MT_INVALID, MT_NO_FONT,
};

pub(super) enum ExportFormat {
    Pdf,
    Svg,
    Html,
    Mdeck,
}

impl ExportFormat {
    fn layout_exporter(&self) -> Option<ExporterId> {
        match self {
            Self::Pdf => Some(ExporterId::Pdf),
            Self::Svg => Some(ExporterId::Svg),
            Self::Html => Some(ExporterId::Html),
            Self::Mdeck => None,
        }
    }
}

enum Input {
    Layout {
        id: ExporterId,
        snapshot: DocumentSnapshot,
        font: Arc<[u8]>,
        setup: PageSetup,
    },
    Deck(Arc<DocumentSource>),
}

pub(super) fn layout_document(
    snapshot: &DocumentSnapshot,
    font: &skrifa::FontRef<'_>,
    setup: &PageSetup,
) -> Result<(LayoutResult, Vec<LayoutDiagnostic>), i32> {
    let source = snapshot.source().bytes();
    let (resources, _) = decode_resources(source);
    let (vectors, _) = decode_vectors(source);
    layout_with_vectors(
        snapshot.tree(),
        font,
        setup,
        &LayoutOptions {
            resources: Some(&resources),
            furniture: None,
        },
        &vectors,
    )
    .map_err(|e| i32::from(e.code.number()))
}

struct Task {
    path: PathBuf,
    input: Input,
}

impl Task {
    fn run(self) -> Result<(), i32> {
        let bytes = match self.input {
            Input::Layout {
                id,
                snapshot,
                font,
                setup,
            } => {
                let font = skrifa::FontRef::new(&font).map_err(|_| MT_NO_FONT)?;
                let (layout, diagnostics) = layout_document(&snapshot, &font, &setup)?;
                for diagnostic in diagnostics {
                    match diagnostic {
                        LayoutDiagnostic::FigureMissingResource { .. }
                        | LayoutDiagnostic::UnsupportedNode { .. } => {
                            return Err(Code::ExportUnsupported as i32)
                        }
                        LayoutDiagnostic::FigureTooLarge { .. } => {
                            return Err(Code::LayoutBlockOverflow as i32)
                        }
                        _ => {}
                    }
                }
                if layout.pages.is_empty() {
                    return Err(Code::LayoutPageTooShort as i32);
                }
                let title = self
                    .path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Matia 文档");
                Registry::with_builtin()
                    .export(
                        id,
                        &layout,
                        &font,
                        &ExportOpts::new(title),
                        &Capabilities::NONE,
                    )
                    .map_err(|e| i32::from(e.code.number()))?
            }
            Input::Deck(source) => source
                .animation()
                .ok_or(MT_INVALID)?
                .1
                .to_mdeck()
                .map_err(|_| Code::ExportUnsupported as i32)?,
        };
        write_output(&self.path, &bytes).map_err(|_| Code::ExportWriteFailed as i32)
    }
}

fn write_output(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let (temp, mut file) = loop {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temp = path.with_file_name(format!(
            ".matia-export-{}-{sequence}.tmp",
            std::process::id()
        ));
        if temp == path {
            continue;
        }
        match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => break (temp, file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let written = file.write_all(bytes);
    drop(file);
    let result = written.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub(super) unsafe fn submit(kernel: u64, path: *const u8, len: usize, format: ExportFormat) -> u64 {
    let Some(ptr) = lookup_handle(kernel) else {
        record_error(0, MT_INVALID);
        return 0;
    };
    // SAFETY: The caller keeps the registered kernel alive for this call.
    let Ok(mut st) = (unsafe { &*ptr }).state.lock() else {
        record_error(0, MT_INTERNAL);
        return 0;
    };
    let result = (|| {
        if path.is_null() || len == 0 || len > isize::MAX as usize {
            return Err(MT_INVALID);
        }
        // SAFETY: Length is in range and the caller supplies readable path bytes.
        let text = std::str::from_utf8(unsafe { std::slice::from_raw_parts(path, len) })
            .map_err(|_| MT_INVALID)?;
        let path = Path::new(text);
        if text.contains('\0') || path.file_name().is_none() {
            return Err(MT_INVALID);
        }
        let path = std::path::absolute(path).map_err(|_| Code::ExportWriteFailed as i32)?;
        let input = match format.layout_exporter() {
            Some(id) => {
                if st.font.is_empty() {
                    return Err(MT_NO_FONT);
                }
                Input::Layout {
                    id,
                    snapshot: st.current_document()?,
                    font: Arc::clone(&st.font),
                    setup: st.setup,
                }
            }
            None => Input::Deck(Arc::clone(&st.source)),
        };
        st.tasks
            .submit(move || Task { path, input }.run().map(|()| Effect::Export))
    })();
    match result {
        Ok(id) => id,
        Err(mt) => {
            record_error_locked(&mut st, mt);
            0
        }
    }
}
