use super::*;
use crate::plugin_api::{HostDocument, Tier};

const DOC: &str =
    "format_version\t4\ndoc-0001\tDocument\t-\t0\t\npar-0001\tParagraph\t0\t0\thello\n";
const PNG_HEADER: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x03";
const BOUNDS: RectSchema = RectSchema {
    x_milli_pt: 1,
    y_milli_pt: 2,
    width_milli_pt: 300,
    height_milli_pt: 400,
};
const PLUGIN: &str = "test.plugin";

fn host(permissions: &[PluginPermission]) -> CapabilityHost<MockCapabilityRuntime> {
    CapabilityHost::new(
        PLUGIN,
        GrantSet::from_permissions(permissions),
        MockCapabilityRuntime::new(),
    )
}

fn document() -> HostDocument {
    HostDocument::from_canonical(DOC).unwrap()
}

fn read_grant() -> GrantSet {
    GrantSet::from_permissions(&[PluginPermission::DocRead])
}

fn panel() -> PanelRegistration {
    PanelRegistration {
        id: "outline".into(),
        title: "Outline".into(),
        source: None,
        kind: PanelKind::Outline,
    }
}

fn workspace(panels: Vec<String>) -> WorkspaceRegistration {
    WorkspaceRegistration {
        id: "editor".into(),
        label: "Editor".into(),
        panels,
    }
}

fn denied<T: std::fmt::Debug>(result: CapabilityResult<T>) -> PluginApiError {
    let error = result.unwrap_err();
    assert_eq!(error.code_str(), "MT-7003");
    error
}

#[test]
fn doc_get_node_returns_owned_views() {
    let mut doc = document();
    let api = doc.api(PLUGIN, read_grant(), Tier::A);
    let host = host(&[PluginPermission::DocRead]);
    assert_eq!(
        host.doc_get_node(&api, "par-0001").unwrap().unwrap().text,
        "hello"
    );
    assert!(host.doc_get_node(&api, "missing").unwrap().is_none());
}

#[test]
fn doc_walk_can_filter_nodes_on_tier_b() {
    let mut doc = document();
    let api = doc.api(PLUGIN, read_grant(), Tier::B);
    let nodes = host(&[PluginPermission::DocRead])
        .doc_walk(&api, None, Some("Paragraph"), WalkOrder::Pre)
        .unwrap();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].text, "hello");
}

#[test]
fn doc_children_can_filter_kind() {
    let mut doc = document();
    let api = doc.api(PLUGIN, read_grant(), Tier::A);
    let host = host(&[PluginPermission::DocRead]);
    assert_eq!(
        host.doc_children(&api, "doc-0001", Some("Paragraph"))
            .unwrap()[0]
            .text,
        "hello"
    );
    assert!(host
        .doc_children(&api, "doc-0001", Some("Heading"))
        .unwrap()
        .is_empty());
}

#[test]
fn doc_get_text_returns_utf8() {
    let mut doc = document();
    let api = doc.api(PLUGIN, read_grant(), Tier::B);
    let host = host(&[PluginPermission::DocRead]);
    assert_eq!(host.doc_get_text(&api, "par-0001", false).unwrap(), "hello");
    assert_eq!(host.doc_get_text(&api, "doc-0001", true).unwrap(), "hello");
}

#[test]
fn doc_get_props_distinguishes_empty_projection_and_missing_node() {
    let mut doc = document();
    let api = doc.api(PLUGIN, read_grant(), Tier::A);
    let host = host(&[PluginPermission::DocRead]);
    assert_eq!(
        host.doc_get_props(&api, "par-0001").unwrap(),
        Some(BTreeMap::new())
    );
    assert_eq!(host.doc_get_props(&api, "missing").unwrap(), None);
}

#[test]
fn doc_selection_reads_block_level_snapshot() {
    let mut doc = document();
    let grants =
        GrantSet::from_permissions(&[PluginPermission::DocRead, PluginPermission::UiSelection]);
    let mut api = doc.api(PLUGIN, grants, Tier::A);
    let host = host(&[PluginPermission::DocRead]);
    assert!(host.doc_selection(&api).unwrap().is_none());
    api.set_selection(&["par-0001"], "hello").unwrap();
    let selection = host.doc_selection(&api).unwrap().unwrap();
    assert_eq!(selection.node_ids(), ["par-0001"]);
    assert_eq!(selection.text(), "hello");
}

#[test]
fn layout_page_count_uses_mock_backend() {
    assert_eq!(
        host(&[PluginPermission::LayoutRead])
            .layout_page_count()
            .unwrap(),
        1
    );
}

#[test]
fn layout_page_geom_is_zero_based_and_fixed_point() {
    let mut host = host(&[PluginPermission::LayoutRead]);
    assert_eq!(
        host.layout_page_geom(0).unwrap().unwrap().width_milli_pt,
        595_276
    );
    assert!(host.layout_page_geom(1).unwrap().is_none());
}

#[test]
fn export_selects_format_and_returns_mock_bytes() {
    let mut host = host(&[
        PluginPermission::ExportPdf,
        PluginPermission::ExportSvg,
        PluginPermission::ExportHtml,
    ]);
    let options = ExportOptions {
        title: Some("Title".into()),
    };
    for (format, expected) in [
        (ExportFormat::Pdf, "pdf"),
        (ExportFormat::Svg, "svg"),
        (ExportFormat::Html, "html"),
    ] {
        assert_eq!(
            host.export(format, &options).unwrap(),
            format!("MOCK:{expected}:Title").into_bytes()
        );
    }
}

#[test]
fn graphics_figure_create_allocates_distinct_ids() {
    let mut host = host(&[PluginPermission::GraphicsWrite]);
    let first = host.graphics_figure_create("rect", BOUNDS).unwrap();
    let second = host.graphics_figure_create("rect", BOUNDS).unwrap();
    assert_ne!(first, second);
}

#[test]
fn graphics_path_build_checks_command_order() {
    let mut host = host(&[PluginPermission::GraphicsWrite]);
    assert_eq!(
        host.graphics_path_build(&[PathCommand::MoveTo(0, 0), PathCommand::LineTo(1, 1)])
            .unwrap(),
        2
    );
    assert_eq!(
        host.graphics_path_build(&[PathCommand::Close])
            .unwrap_err()
            .code_str(),
        "MT-7010"
    );
}

#[test]
fn graphics_measure_reads_registered_bounds() {
    let mut host = host(&[PluginPermission::GraphicsWrite]);
    let id = host.graphics_figure_create("rect", BOUNDS).unwrap();
    assert_eq!(host.graphics_measure(&id).unwrap(), Some(BOUNDS));
    assert!(host.graphics_measure("missing").unwrap().is_none());
}

#[test]
fn image_decode_returns_resource_and_png_header_metadata() {
    let mut host = host(&[PluginPermission::ImageRead]);
    let image = host.image_decode(PNG_HEADER).unwrap();
    assert!(!image.id.is_empty());
    assert_eq!(
        image.metadata,
        ImageMetadataSchema {
            width: 2,
            height: 3,
            mime: ImageMime::Png
        }
    );
    assert_eq!(
        host.image_decode(b"not a PNG").unwrap_err().code_str(),
        "MT-7010"
    );
}

#[test]
fn image_metadata_looks_up_decoded_resource() {
    let mut host = host(&[PluginPermission::ImageRead]);
    let image = host.image_decode(PNG_HEADER).unwrap();
    assert_eq!(
        host.image_metadata(&image.id).unwrap(),
        Some(image.metadata)
    );
    assert!(host.image_metadata("missing").unwrap().is_none());
}

#[test]
fn image_thumbnail_returns_bounded_mock_reply() {
    let mut host = host(&[PluginPermission::ImageRead]);
    let image = host.image_decode(PNG_HEADER).unwrap();
    assert_eq!(
        host.image_thumbnail(&image.id, 64).unwrap(),
        Some(format!("MOCK-THUMBNAIL:{}:64", image.id).into_bytes())
    );
    assert_eq!(
        host.image_thumbnail(&image.id, 0).unwrap_err().code_str(),
        "MT-7010"
    );
}

#[test]
fn anim_timeline_create_validates_duration() {
    let mut host = host(&[PluginPermission::AnimWrite]);
    assert!(!host.anim_timeline_create("intro", 1000).unwrap().is_empty());
    assert_eq!(
        host.anim_timeline_create("intro", 0)
            .unwrap_err()
            .code_str(),
        "MT-7010"
    );
}

#[test]
fn anim_sample_returns_fixed_point_progress() {
    let mut host = host(&[PluginPermission::AnimWrite]);
    let id = host.anim_timeline_create("intro", 1000).unwrap();
    assert_eq!(
        host.anim_sample(&id, 250).unwrap(),
        Some(AnimationSample {
            at_ms: 250,
            progress_permille: 250
        })
    );
    assert!(host.anim_sample("missing", 0).unwrap().is_none());
}

#[test]
fn ui_panel_register_namespaces_id_without_replacing_duplicate() {
    let mut host = host(&[PluginPermission::UiMenu]);
    let id = host.ui_panel_register(panel()).unwrap();
    assert_eq!(id, "test.plugin.outline");
    let duplicate = PanelRegistration {
        title: "Replacement".into(),
        ..panel()
    };
    assert_eq!(
        host.ui_panel_register(duplicate).unwrap_err().code_str(),
        "MT-7010"
    );
    assert_eq!(host.panels[&id].title, "Outline");
}

#[test]
fn ui_workspace_register_uses_own_panels() {
    let mut host = host(&[PluginPermission::UiMenu, PluginPermission::UiWorkspace]);
    let id = host.ui_panel_register(panel()).unwrap();
    assert_eq!(
        host.ui_workspace_register(workspace(vec![id])).unwrap(),
        "test.plugin.editor"
    );
    assert_eq!(
        host.ui_workspace_register(workspace(vec!["other.outline".into()]))
            .unwrap_err()
            .code_str(),
        "MT-7010"
    );
}

#[test]
fn compute_sum_is_permissionless_and_saturating() {
    let host = host(&[]);
    assert_eq!(host.compute_sum(&[i64::MAX, 1]), i64::MAX);
    assert_eq!(host.compute_sum(&[i64::MAX, 1, -5]), i64::MAX - 4);
}

#[test]
fn doc_rejects_read_when_either_grant_is_absent() {
    let mut doc = document();
    let api = doc.api(PLUGIN, read_grant(), Tier::A);
    let error = denied(host(&[]).doc_get_node(&api, "par-0001"));
    assert!(error.detail.contains("permission=doc.read"));
    let mut doc = document();
    let api = doc.api(PLUGIN, GrantSet::empty(), Tier::A);
    let error = denied(host(&[PluginPermission::DocRead]).doc_get_node(&api, "par-0001"));
    assert!(error.detail.contains("permission=doc.read"));
}

#[test]
fn doc_rejects_another_plugins_document_port() {
    let mut doc = document();
    let api = doc.api("other.plugin", read_grant(), Tier::A);
    let error = denied(host(&[PluginPermission::DocRead]).doc_get_node(&api, "par-0001"));
    assert_eq!(error.detail, "document port belongs to another plugin");
}

#[test]
fn layout_rejects_unrelated_permission() {
    let error = denied(host(&[PluginPermission::DocRead]).layout_page_count());
    assert!(error.detail.contains("permission=layout.read"));
}

#[test]
fn export_rejects_other_formats_grant() {
    let mut host = host(&[PluginPermission::ExportSvg]);
    let pdf_error = denied(host.export(ExportFormat::Pdf, &ExportOptions::default()));
    assert!(pdf_error.detail.contains("permission=export.pdf"));
    let html_error = denied(host.export(ExportFormat::Html, &ExportOptions::default()));
    assert!(html_error.detail.contains("permission=export.html"));
}

#[test]
fn graphics_rejects_missing_write_permission() {
    let mut host = host(&[]);
    denied(host.graphics_figure_create("rect", BOUNDS));
    assert!(host.runtime.figures.is_empty());
}

#[test]
fn image_rejects_missing_read_permission_before_validation() {
    let error = denied(host(&[PluginPermission::ImageWrite]).image_decode(b"bad PNG"));
    assert!(error.detail.contains("permission=image.read"));
}

#[test]
fn anim_rejects_missing_write_permission() {
    let error = denied(host(&[]).anim_sample("timeline-1", 0));
    assert!(error.detail.contains("permission=anim.write"));
}

#[test]
fn ui_rejects_menu_and_workspace_permission_substitution() {
    let panel_error = denied(host(&[PluginPermission::UiWorkspace]).ui_panel_register(panel()));
    assert!(panel_error.detail.contains("permission=ui.menu"));
    let workspace_error =
        denied(host(&[PluginPermission::UiMenu]).ui_workspace_register(workspace(vec![])));
    assert!(workspace_error.detail.contains("permission=ui.workspace"));
}

#[test]
fn ui_panel_rejects_executable_or_url_source() {
    let mut host = host(&[PluginPermission::UiMenu]);
    let panel = PanelRegistration {
        source: Some("https://example.com".into()),
        ..panel()
    };
    assert_eq!(
        host.ui_panel_register(panel).unwrap_err().code_str(),
        "MT-7010"
    );
}

#[test]
fn doc_walk_preserves_tier_b_cumulative_budget() {
    let doc_text = format!(
        "format_version\t4\ndoc-0001\tDocument\t-\t0\t\n{}",
        (1..=128)
            .map(|n| format!("par-{n:04}\tParagraph\t0\t0\tx\n"))
            .collect::<String>()
    );
    let mut doc = HostDocument::from_canonical(&doc_text).unwrap();
    let api = doc.api(PLUGIN, read_grant(), Tier::B);
    let host = host(&[PluginPermission::DocRead]);
    host.doc_get_node(&api, "par-0001").unwrap();
    assert_eq!(
        host.doc_walk(&api, None, Some("Paragraph"), WalkOrder::Pre)
            .unwrap_err()
            .code_str(),
        "MT-7034"
    );
    assert_eq!(
        host.doc_get_text(&api, "doc-0001", true)
            .unwrap_err()
            .code_str(),
        "MT-7034"
    );
}
