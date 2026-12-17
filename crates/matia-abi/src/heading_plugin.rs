// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use matia_kernel::doc::Tree;
use matia_kernel::plugin::{
    HookBudget, HookName, HostGrants, Permission, PermissionSet, PluginErrorCode, PluginId,
    TierAPlugin, TierARuntime,
};
use matia_presenter::plugin_api::HostDocument;
use matia_presenter::undo::{apply_patch, Direction};

use crate::MT_INVALID;

pub(super) const ID: &str = "com.matia.example.heading";
pub(super) const PERMISSION_DENIED: i32 = PluginErrorCode::PermissionDenied as i32;
pub(super) const PREFIX: &[u8] = b"plugin.com.matia.example.heading.prefix_heading";
pub(super) const UNDO: &[u8] = b"plugin.com.matia.example.heading.undo_prefix_heading";
const MANIFEST: &str = include_str!("../../../examples/plugins/heading-prefix/plugin.toml");
const SOURCE: &str = include_str!("../../../examples/plugins/heading-prefix/main.py");

#[derive(Default)]
pub(super) struct HeadingPlugin {
    enabled: Option<Arc<TierAPlugin>>,
    // The sample has one reversible step. Keep its result separate from the
    // original tree and the independent plain-paragraph editor and undo stack.
    edited_tree: Option<Arc<Tree>>,
}

impl HeadingPlugin {
    pub(super) fn set_enabled(&mut self, enabled: u32) -> Result<(), i32> {
        match enabled {
            0 => self.enabled = None,
            1 if self.enabled.is_none() => {
                self.enabled = Some(Arc::new(load(SOURCE)?));
            }
            1 => {}
            _ => return Err(MT_INVALID),
        }
        Ok(())
    }

    pub(super) fn tree(&self, original: &Arc<Tree>) -> Arc<Tree> {
        Arc::clone(self.edited_tree.as_ref().unwrap_or(original))
    }

    pub(super) fn has_edit(&self) -> bool {
        self.edited_tree.is_some()
    }

    pub(super) fn authorized(&self) -> Result<Arc<TierAPlugin>, i32> {
        self.enabled.as_ref().cloned().ok_or(PERMISSION_DENIED)
    }

    pub(super) fn apply_prefix(&mut self, edited: Arc<Tree>) {
        self.edited_tree = Some(edited);
    }

    pub(super) fn undo(&mut self) -> bool {
        self.edited_tree.take().is_some()
    }

    pub(super) fn invoke(
        &mut self,
        command: &[u8],
        current: &Tree,
        original: &Tree,
    ) -> Result<bool, i32> {
        let plugin = self.authorized()?;
        match command {
            PREFIX => {
                let Some(edited) = run_prefix(&plugin, current, original)? else {
                    return Ok(false);
                };
                self.apply_prefix(edited);
                Ok(true)
            }
            UNDO => Ok(self.undo()),
            _ => Err(MT_INVALID),
        }
    }
}

pub(super) fn run_prefix(
    plugin: &TierAPlugin,
    current: &Tree,
    original: &Tree,
) -> Result<Option<Arc<Tree>>, i32> {
    let app_executable = std::env::current_exe().ok();
    let python = app_executable
        .as_deref()
        .and_then(bundled_python)
        .or_else(python_on_path)
        .ok_or(PluginErrorCode::WorkerFailed as i32)?;
    let runtime = TierARuntime::new(
        python,
        Duration::from_millis(HookBudget::TIER_A.deadline_ms.into()),
    );
    prefix_heading(&runtime, plugin, current, original).map(|edit| edit.map(Arc::new))
}

fn load(source: &'static str) -> Result<TierAPlugin, i32> {
    let id = PluginId::parse(ID).map_err(|e| i32::from(e.code.number()))?;
    let grants = HostGrants::new(
        id,
        PermissionSet::from_permissions(&[Permission::DocRead, Permission::DocWrite]),
    );
    TierARuntime::default()
        .load_embedded(MANIFEST, source, &grants)
        .map_err(|e| i32::from(e.code.number()))
}

fn bundled_python(app_executable: &Path) -> Option<PathBuf> {
    let executable_dir = app_executable.parent()?;
    let runtime = if cfg!(target_os = "macos") {
        let contents = executable_dir.parent()?;
        if executable_dir.file_name()? != "MacOS" || contents.file_name()? != "Contents" {
            return None;
        }
        contents
            .canonicalize()
            .ok()?
            .join("Resources/runtime/python")
    } else if cfg!(windows) {
        executable_dir.canonicalize().ok()?.join("runtime/python")
    } else {
        return None;
    };

    // Anchor discovery to the application, independent of the document and cwd.
    let candidate = runtime.join(if cfg!(windows) {
        "python.exe"
    } else {
        "bin/python3"
    });
    let resolved = candidate.canonicalize().ok()?;
    // A distribution can alias python3 within its own tree. Keep the launch
    // path so CPython discovers its adjacent standard library.
    (resolved.starts_with(&runtime) && resolved.is_file()).then_some(candidate)
}

fn python_on_path() -> Option<PathBuf> {
    let executable = if cfg!(windows) {
        "python.exe"
    } else {
        "python3"
    };
    let path = std::env::var_os("PATH")?;
    // Resolve to an absolute path first, so Windows never searches the document's
    // current directory implicitly. The app inherits its trusted PATH from the host.
    std::env::split_paths(&path)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(executable))
        .find(|path| path.is_file())
}

fn prefix_heading(
    runtime: &TierARuntime,
    plugin: &TierAPlugin,
    current: &Tree,
    original: &Tree,
) -> Result<Option<Tree>, i32> {
    let mut host = HostDocument::from_canonical(&current.to_canonical())
        .map_err(|_| PluginErrorCode::InvalidReference as i32)?;
    let Some(patch) = runtime
        .call(plugin, &mut host, HookName::OnCommand)
        .map_err(|e| i32::from(e.code.number()))?
    else {
        return Ok(None);
    };

    // The ABI keeps human edits as a separate overlay. Only accept the sample's
    // single heading text edit against a node shared with the original tree.
    let rejected = PluginErrorCode::TransactionRejected as i32;
    let [edit] = patch.edits.as_slice() else {
        return Err(rejected);
    };
    let before = edit.before.as_ref().ok_or(rejected)?;
    let after = edit.after.as_ref().ok_or(rejected)?;
    let mut expected = before.clone();
    expected.text.clone_from(&after.text);
    if before.kind != "Heading"
        || original.nodes.get(edit.index) != Some(before)
        || *after != expected
    {
        return Err(rejected);
    }
    Ok(Some(apply_patch(original, &patch, Direction::Redo)))
}

#[cfg(all(
    test,
    any(
        target_os = "macos",
        all(target_os = "linux", not(target_env = "ohos")),
        windows
    )
))]
mod tests {
    use super::*;
    use crate::{parse_document, State};

    #[test]
    #[cfg(any(target_os = "macos", windows))]
    fn bundled_python_uses_the_application_layout() {
        let root = crate::tests::test_dir("bundled-python");
        let (app, python) = if cfg!(windows) {
            (
                root.join("matia.exe"),
                root.join("runtime/python/python.exe"),
            )
        } else {
            (
                root.join("Matia.app/Contents/MacOS/matia-bin"),
                root.join("Matia.app/Contents/Resources/runtime/python/bin/python3"),
            )
        };
        std::fs::create_dir_all(app.parent().unwrap()).unwrap();
        assert_eq!(bundled_python(&app), None);
        std::fs::create_dir_all(python.parent().unwrap()).unwrap();
        std::fs::write(&python, []).unwrap();
        assert_eq!(
            bundled_python(&app).unwrap().canonicalize().unwrap(),
            python.canonicalize().unwrap()
        );
        #[cfg(target_os = "macos")]
        {
            let outside = root.join("python3");
            std::fs::write(&outside, []).unwrap();
            std::fs::remove_file(&python).unwrap();
            std::os::unix::fs::symlink(outside, &python).unwrap();
            assert_eq!(bundled_python(&app), None);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn worker_failure_preserves_live_document_and_snapshot() {
        let demo = include_bytes!("../../../bench/beta-demo/demo.mta");
        let mut state = State::new(
            Arc::from(demo.as_slice()),
            parse_document(demo).unwrap(),
            Arc::from([]),
        );
        state.editor.insert("保留编辑");
        let before = state.snapshot().unwrap();
        state.heading_plugin.enabled = Some(Arc::new(
            load(
                "def prefix_heading(doc):\n    heading = doc.select(kind='Heading', limit=1)[0]\n    doc.update(heading['id'], 'temporary')\n    raise ValueError()\n",
            )
            .unwrap(),
        ));

        assert_eq!(
            state.invoke_heading_plugin(PREFIX),
            Err(PluginErrorCode::WorkerFailed as i32)
        );
        assert!(!state.heading_plugin.has_edit());
        assert!(Arc::ptr_eq(&before, &state.snapshot().unwrap()));
        assert_eq!(state.encode_document().unwrap(), before);

        state.heading_plugin.enabled = Some(Arc::new(load(SOURCE).unwrap()));
        assert_eq!(state.invoke_heading_plugin(PREFIX), Ok(()));
        assert_ne!(state.snapshot().unwrap(), before);
    }
}
