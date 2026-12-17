// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The Matia Authors
//! Real headless CPython, not a simulated hook or an independent Python-side mock host.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use matia_core::container::MtaArchive;
use matia_core::doc::Tree;
use matia_core::mtafile::{passthrough_entries, save_book};
use matia_plugin::{
    HookBudget, HookName, HostGrants, Permission, PermissionSet, PluginError,
    PluginErrorCode as Code, PluginId, TierAPlugin, TierARuntime,
};
use matia_presenter::plugin_api::HostDocument;
use matia_presenter::undo::PatchSource;

const ID: &str = "com.matia.example.heading";
const MANIFEST: &str = include_str!("../../../examples/plugins/heading-prefix/plugin.toml");
const DOC: &str = "format_version\t4\ndoc-0001\tDocument\t-\t0\t\nh-0001\tHeading\t0\t0\t序\npar-0001\tParagraph\t0\t0\t正文\n";
const RW: &[Permission] = &[Permission::DocRead, Permission::DocWrite];
const HOOK: HookName = HookName::OnCommand;

struct Package(PathBuf);
impl Package {
    fn new(manifest: &str, code: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "matia-h8-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("plugin.toml"), manifest).unwrap();
        fs::write(root.join("main.py"), code).unwrap();
        Self(root)
    }
    fn with_body(body: &str) -> Self {
        Self::new(MANIFEST, &format!("def prefix_heading(doc):\n    {body}\n"))
    }
    fn load(&self, permissions: &[Permission]) -> TierAPlugin {
        load(&self.0, ID, permissions).unwrap()
    }
}
impl Drop for Package {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn runtime() -> TierARuntime {
    TierARuntime::new(
        if cfg!(windows) { "python" } else { "python3" },
        Duration::from_secs(3),
    )
}
fn host() -> HostDocument {
    HostDocument::from_canonical(DOC).unwrap()
}
fn load(root: &Path, id: &str, permissions: &[Permission]) -> Result<TierAPlugin, PluginError> {
    runtime().load_trusted(
        root,
        &HostGrants::new(
            PluginId::parse(id).unwrap(),
            PermissionSet::from_permissions(permissions),
        ),
    )
}
fn rejected(plugin: &TierAPlugin, hook: HookName, rt: &TierARuntime) -> PluginError {
    let mut doc = host();
    let error = rt.call(plugin, &mut doc, hook).unwrap_err();
    assert_eq!(doc.canonical(), DOC);
    assert_eq!(doc.plugin_undo_depth(ID), 0);
    error
}

#[test]
fn test_tier_a_example_headless_patch_undo_and_noop() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/heading-prefix");
    let plugin = load(&root, ID, RW).unwrap();
    let mut doc = host();
    let rt = runtime();
    let patch = rt.call(&plugin, &mut doc, HOOK).unwrap().unwrap();
    assert_eq!(patch.source, PatchSource::Plugin(ID.into()));
    assert_eq!(doc.canonical(), DOC.replace("序", "§ 序"));
    assert_eq!(rt.call(&plugin, &mut doc, HOOK).unwrap(), None);
    assert_eq!(doc.plugin_undo_depth(ID), 1);
    assert_eq!(doc.undo_plugin(ID), Some(patch));
    assert_eq!(doc.canonical(), DOC);
}

#[test]
fn test_tier_a_heading_prefix_writes_back_to_beta_demo() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = fs::read(root.join("bench/beta-demo/demo.mta")).unwrap();
    let archive = MtaArchive::open(&source).unwrap();
    let canonical = std::str::from_utf8(archive.canonical().unwrap()).unwrap();
    let title = "\tMatia 内测演示：五域走通\thl=1";
    assert_eq!(canonical.matches(title).count(), 1);
    let mut doc = HostDocument::from_canonical(canonical).unwrap();
    let package = Package::new(
        MANIFEST,
        include_str!("../../../examples/plugins/heading-prefix/main.py"),
    );
    let plugin = package.load(RW);
    let rt = runtime();

    let patch = rt
        .call(&plugin, &mut doc, HOOK)
        .unwrap()
        .expect("the first demo heading should be updated");
    assert_eq!(patch.source, PatchSource::Plugin(ID.into()));
    assert_eq!(patch.edits.len(), 1);
    let prefixed = canonical.replace(title, "\t§ Matia 内测演示：五域走通\thl=1");
    assert_eq!(doc.canonical(), prefixed);
    assert_eq!(rt.call(&plugin, &mut doc, HOOK).unwrap(), None);
    assert_eq!(doc.canonical(), prefixed);
    assert_eq!(doc.plugin_undo_depth(ID), 1);

    let destination = package.0.join("edited-demo.mta");
    let extras = passthrough_entries(&source).unwrap();
    save_book(
        &destination,
        &Tree::from_canonical(&doc.canonical()).unwrap(),
        archive.manifest(),
        &extras,
    )
    .unwrap();
    let saved = fs::read(destination).unwrap();
    let reopened = MtaArchive::open(&saved).unwrap();
    assert_eq!(reopened.canonical(), Some(prefixed.as_bytes()));
    assert_eq!(reopened.manifest(), archive.manifest());
    assert_eq!(passthrough_entries(&saved).unwrap(), extras);

    assert_eq!(doc.undo_plugin(ID), Some(patch));
    assert_eq!(doc.canonical(), canonical);
    assert_eq!(doc.plugin_undo_depth(ID), 0);
}

#[test]
fn test_tier_a_multiple_writes_one_transaction_read_your_writes() {
    let p = Package::with_body(
        "doc.update('h-0001', 'A')\n    doc.update('par-0001', doc.get('h-0001')['text'] + 'B')",
    );
    let mut doc = host();
    let patch = runtime()
        .call(&p.load(RW), &mut doc, HOOK)
        .unwrap()
        .unwrap();
    assert_eq!(patch.edits.len(), 2);
    assert_eq!(
        doc.canonical(),
        DOC.replace('序', "A").replace("正文", "AB")
    );
    assert_eq!(doc.undo_plugin(ID), Some(patch));
    assert_eq!(doc.canonical(), DOC);
    assert_eq!(doc.plugin_undo_depth(ID), 0);
}

#[test]
fn test_tier_a_exact_plugin_id_undo_buckets() {
    let a = Package::with_body("doc.update('h-0001', 'A')");
    let b_id = format!("{ID}2");
    let b = Package::new(
        &MANIFEST.replace(ID, &b_id),
        "def prefix_heading(doc): doc.update('par-0001', 'B')",
    );
    let mut doc = host();
    let rt = runtime();
    let p1 = rt.call(&a.load(RW), &mut doc, HOOK).unwrap();
    let p2 = rt
        .call(&load(&b.0, &b_id, RW).unwrap(), &mut doc, HOOK)
        .unwrap();
    assert_eq!(doc.undo_plugin(ID), p1);
    assert_eq!(doc.canonical(), DOC.replace("正文", "B"));
    assert_eq!(doc.plugin_undo_depth(&b_id), 1);
    assert_eq!(doc.undo_plugin(&b_id), p2);
    assert_eq!(doc.canonical(), DOC);
}

#[test]
fn test_tier_a_grants_bound_to_identity_and_manifest() {
    let p = Package::with_body("pass");
    assert_eq!(
        load(&p.0, "com.other.plugin", RW).err().unwrap().code,
        Code::PermissionDenied
    );
    assert_eq!(
        load(&p.0, ID, &[Permission::Exec]).err().unwrap().code,
        Code::PermissionDenied
    );
}

#[test]
fn test_tier_a_missing_read_or_write_rejected() {
    let p = Package::with_body("doc.get('h-0001')\n    doc.update('h-0001', 'changed')");
    for grant in [&[Permission::DocRead][..], &[Permission::DocWrite][..]] {
        assert_eq!(
            rejected(&p.load(grant), HOOK, &runtime()).code,
            Code::PermissionDenied
        );
    }
}

#[test]
fn test_tier_a_select_requires_read_and_preserves_document_order() {
    let p = Package::with_body(
        "nodes = doc.select(kind=['Paragraph', 'Heading'], limit=1)\n    assert [n['text'] for n in nodes] == ['序']\n    assert doc.select(kind='Figure', limit=1) == []",
    );
    let rt = runtime();
    assert_eq!(
        rejected(&p.load(&[Permission::DocWrite]), HOOK, &rt).code,
        Code::PermissionDenied
    );
    assert_eq!(
        rt.call(&p.load(&[Permission::DocRead]), &mut host(), HOOK)
            .unwrap(),
        None
    );
}

#[test]
fn test_tier_a_undeclared_hook_or_api_denied_and_rolled_back() {
    let p = Package::with_body("doc.update('h-0001', 'draft')\n    doc._call('doc.commit')");
    let plugin = p.load(RW);
    assert_eq!(
        rejected(&plugin, HookName::OnSave, &runtime()).code,
        Code::PermissionDenied
    );
    assert_eq!(
        rejected(&plugin, HOOK, &runtime()).code,
        Code::PermissionDenied
    );
}

#[test]
fn test_tier_a_after_export_readonly_even_with_write_grant() {
    let p = Package::new(
        &MANIFEST.replace("on_command", "after_export"),
        "def prefix_heading(doc): doc.update('h-0001', 'draft')",
    );
    assert_eq!(
        rejected(&p.load(RW), HookName::AfterExport, &runtime()).code,
        Code::ReadOnlyHook
    );
}

#[test]
fn test_tier_a_h4_view_is_detached_data() {
    let p = Package::with_body("r = doc.root()\n    assert r['kind'] == 'Document' and r['parent'] is None\n    h = doc.get('h-0001')\n    assert set(h) == {'id','kind','text','parent','index','unknown','props'}\n    h['text'] = 'local'\n    assert doc.get(h['id'])['text'] == '序'");
    let mut doc = host();
    assert_eq!(
        runtime()
            .call(&p.load(&[Permission::DocRead]), &mut doc, HOOK)
            .unwrap(),
        None
    );
    assert_eq!(doc.canonical(), DOC);
}

#[test]
fn test_tier_a_hard_timeout_discards_transaction() {
    assert_eq!(HookBudget::TIER_A.deadline_ms, 200);
    let p = Package::with_body("doc.update('h-0001', 'draft')\n    while True: pass");
    assert_eq!(
        rejected(&p.load(RW), HOOK, &TierARuntime::default()).code,
        Code::Timeout
    );
}

#[test]
fn test_tier_a_manifest_timeout_caps_host_override() {
    let p = Package::new(
        &format!("{MANIFEST}\n[limits]\ntimeout_ms = 80\n"),
        "import time\ndef prefix_heading(doc): time.sleep(0.3)",
    );
    assert_eq!(rejected(&p.load(RW), HOOK, &runtime()).code, Code::Timeout);
}

#[test]
fn test_tier_a_exception_and_abnormal_exit_leave_host_usable() {
    for failure in ["raise ValueError('secret')", "import os; os._exit(25)"] {
        let p = Package::with_body(&format!("doc.update('h-0001', 'draft')\n    {failure}"));
        assert_eq!(
            rejected(&p.load(RW), HOOK, &runtime()).code,
            Code::WorkerFailed
        );
    }
    let p = Package::with_body("doc.update('h-0001','success')");
    let mut doc = host();
    runtime().call(&p.load(RW), &mut doc, HOOK).unwrap();
    assert_eq!(doc.canonical(), DOC.replace('序', "success"));
}

#[test]
fn test_tier_a_plugin_cannot_return_forged_patch() {
    let p = Package::with_body(
        "doc.update('h-0001','draft')\n    return {'source': 'Human', 'edits': []}",
    );
    assert_eq!(
        rejected(&p.load(RW), HOOK, &runtime()).code,
        Code::WorkerFailed
    );
}

#[test]
fn test_tier_a_completion_followed_by_nonzero_exit_rolls_back() {
    let p = Package::with_body(
        "import atexit, os\n    atexit.register(os._exit, 9)\n    doc.update('h-0001','draft')",
    );
    assert_eq!(
        rejected(&p.load(RW), HOOK, &runtime()).code,
        Code::WorkerFailed
    );
}

#[test]
fn test_tier_a_malformed_and_oversize_worker_output_rolls_back() {
    for data in ["b'not-json\\n'", "b'x' * (1 << 20)"] {
        let p = Package::with_body(&format!("import sys\n    doc.update('h-0001','draft')\n    sys.__stdout__.buffer.write({data})\n    sys.__stdout__.buffer.flush()"));
        assert_eq!(
            rejected(&p.load(RW), HOOK, &runtime()).code,
            Code::WorkerFailed
        );
    }
}

#[test]
fn test_tier_a_entry_traversal_and_cross_module_target_rejected() {
    for manifest in [
        MANIFEST.replace("main.py", "../main.py"),
        MANIFEST.replace("main:prefix", "outside:prefix"),
    ] {
        let p = Package::new(&manifest, "raise AssertionError()");
        assert_eq!(
            load(&p.0, ID, RW).err().unwrap().code,
            Code::ManifestInvalid
        );
    }
}

#[cfg(unix)]
#[test]
fn test_tier_a_symlink_entry_must_stay_inside_package() {
    let outside = Package::with_body("pass");
    let p = Package::new(
        &MANIFEST
            .replace("main.py", "alias.py")
            .replace("main:prefix", "alias:prefix"),
        "",
    );
    std::os::unix::fs::symlink(outside.0.join("main.py"), p.0.join("alias.py")).unwrap();
    assert_eq!(
        load(&p.0, ID, RW).err().unwrap().code,
        Code::ManifestInvalid
    );
}

#[test]
fn test_tier_a_load_takes_source_snapshot_and_calls_are_fresh() {
    let p = Package::new(MANIFEST, "calls = 0\ndef prefix_heading(doc):\n    global calls\n    calls += 1\n    assert calls == 1\n    h = doc.get('h-0001')\n    doc.update(h['id'], h['text'] + '+')");
    let plugin = p.load(RW);
    fs::write(p.0.join("main.py"), "raise AssertionError()").unwrap();
    let mut doc = host();
    for _ in 0..2 {
        runtime().call(&plugin, &mut doc, HOOK).unwrap();
    }
    assert_eq!(doc.canonical(), DOC.replace('序', "序++"));
    assert_eq!(doc.plugin_undo_depth(ID), 2);
}
