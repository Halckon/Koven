//! 同一项目图在导航、输入恢复与编辑候选中保留直接依赖边界。
use super::*;

const API: &str =
    "package lib\npublic fun lookupPublic(): Int = 1\ninternal fun lookupHidden(): Int = 2";
const APP: &str = "package app\nimport lib.lookupPublic\nfun use(): Int = lookupPublic()";

fn uri(owner: &str) -> Uri {
    format!("untitled:/workspace/{owner}/src/{owner}.ko")
        .parse()
        .unwrap()
}

fn graph(app: &str) -> SourceSetConfig {
    graph_with_library(app, &uri("lib"), API)
}

fn graph_with_library(app: &str, lib_uri: &Uri, library: &str) -> SourceSetConfig {
    let mut projects = Vec::new();
    let mut sources = Vec::new();
    for (owner, deps, text) in [
        ("app", vec!["lib"], app),
        ("lib", vec!["leaf"], library),
        (
            "leaf",
            vec![],
            "package leaf\npublic class Leaf()\npublic fun lookupIndirect(): Int = 3",
        ),
    ] {
        let root = json!({"project": owner, "path":"src"});
        projects.push(json!({
            "name":owner,"manifestUri":format!("file:///workspace/{owner}/project.toml"),
            "roots":[root],"dependencies":deps
        }));
        sources.push(json!({
            "project":owner, "root":root, "logicalPath": format!("{owner}/{owner}.ko"),
            "uri": if owner == "lib" { lib_uri.clone() } else { uri(owner) }, "text":text
        }));
    }
    SourceSetConfig::from_initialization_options(Some(&json!({"koven":{"sourceGraph":{
        "schema":"koven.project.source-graph","version":1,"rootProject":"app","projects":projects,"sources":sources
    }}}))).unwrap().unwrap()
}

#[test]
fn graph_navigation_and_overlay_changes_keep_direct_dependency_identity() {
    let mut session = UnitSession::new(graph(APP)).unwrap();
    let app = uri("app");
    let expected = location(uri("lib").as_str(), API, "lookupPublic", 0);
    let lookup = position(APP, "lookupPublic", 1);
    assert!(codes(&publications(session.publications().unwrap())).is_empty());
    assert_eq!(
        session.definition_locations(&app, lookup).unwrap(),
        std::slice::from_ref(&expected)
    );
    assert!(
        session
            .rename(&app, lookup, "renamed", true)
            .unwrap()
            .is_some()
    );

    for (version, target, expected_code) in [
        (1, "lib.lookupHidden", "L0149"),
        (2, "leaf.lookupIndirect", "L0174"),
    ] {
        let invalid = format!("package app\nimport {target}\nfun use(): Int = 0");
        let update = if version == 1 {
            session.prepare_open(&app, version, invalid.clone())
        } else {
            session.prepare_change(&app, version, invalid.clone())
        }
        .unwrap();
        session.commit(update);
        assert!(codes(&publications(session.publications().unwrap())).contains(&expected_code));
        let at = position(&invalid, target.rsplit('.').next().unwrap(), 0);
        assert!(session.definition_locations(&app, at).unwrap().is_empty());
    }
    let close = session.prepare_close(&app).unwrap();
    session.commit(close);
    assert_eq!(
        session.definition_locations(&app, lookup).unwrap(),
        [expected]
    );
}

#[test]
fn graph_auto_import_completion_filters_cross_project_candidates() {
    let text = "package app\nfun use(): Int = lookup";
    let session = UnitSession::new(graph(text)).unwrap();
    let (snapshot, unit, sid) = session.query_context(&uri("app")).unwrap();
    let labels: Vec<_> = crate::completion::completions_at(snapshot, unit, sid, text.len())
        .into_iter()
        .filter(|item| item.additional_text_edits.is_some())
        .map(|item| item.label)
        .collect();
    assert_eq!(labels, ["lookupPublic"]);
}

#[test]
fn graph_rename_checks_closed_library_against_disk_without_replacing_snapshot() {
    let path = std::env::temp_dir().join(format!("koven-graph-rename-{}.ko", std::process::id()));
    let lib_uri: Uri = format!("file://{}", path.display()).parse().unwrap();
    std::fs::write(&path, API).unwrap();
    let session = UnitSession::new(graph_with_library(APP, &lib_uri, API)).unwrap();
    let app = uri("app");
    let at = position(APP, "lookupPublic", 1);
    assert!(session.rename(&app, at, "newName", true).unwrap().is_some());
    std::fs::write(&path, "// external edit").unwrap();
    assert!(!session.is_closed_document_fresh(&lib_uri));
    assert!(matches!(
        session.rename(&app, at, "newName", true),
        Err(RenameError::StaleClosedFile(_))
    ));
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(
        session.prepare_rename(&app, at),
        Err(RenameError::StaleClosedFile(_))
    ));
    assert_eq!(
        session.definition_locations(&app, at).unwrap(),
        [location(lib_uri.as_str(), API, "lookupPublic", 0)]
    );
}

#[test]
fn graph_repaired_member_queries_only_offer_accessible_signatures() {
    let library = "package lib\npublic class Holder() { public fun shown(): Int = 1\ninternal fun hidden(): Int = 2 }";
    let query = "package app\nimport lib.Holder\nfun use(holder: Holder): Int = holder.";
    let session = UnitSession::new(graph_with_library(query, &uri("lib"), library)).unwrap();
    let (snapshot, unit, sid) = session.query_context(&uri("app")).unwrap();
    let labels: Vec<_> = crate::completion::completions_at(snapshot, unit, sid, query.len())
        .into_iter()
        .map(|i| i.label)
        .collect();
    assert!(labels.iter().any(|label| label == "shown"), "{labels:?}");
    assert!(!labels.iter().any(|label| label == "hidden"), "{labels:?}");
    for (method, accessible) in [("shown", true), ("hidden", false)] {
        let incomplete = format!("{query}{method}(");
        let session =
            UnitSession::new(graph_with_library(&incomplete, &uri("lib"), library)).unwrap();
        let (snapshot, unit, sid) = session.query_context(&uri("app")).unwrap();
        assert_eq!(
            crate::signature_help::signature_help_at(snapshot, unit, sid, incomplete.len())
                .is_some(),
            accessible,
            "{method}"
        );
    }
}

#[test]
fn graph_auto_import_fix_cannot_insert_inaccessible_reference() {
    for (name, importable) in [
        ("lookupPublic", true),
        ("lookupHidden", false),
        ("lookupIndirect", false),
    ] {
        let text = format!("package app\nfun use(): Int = {name}()");
        let session = UnitSession::new(graph(&text)).unwrap();
        let app = uri("app");
        let (snapshot, unit, sid) = session.query_context(&app).unwrap();
        let actions = crate::code_actions::code_actions(
            snapshot,
            unit,
            sid,
            &app,
            None,
            location(app.as_str(), &text, name, 0).range,
            Some(&[lsp_types::CodeActionKind::QUICKFIX]),
            true,
        )
        .unwrap();
        assert_eq!(!actions.is_empty(), importable, "{name}: {actions:?}");
    }
}

#[test]
fn graph_interface_stub_requires_an_expressible_override_signature() {
    let app = "package app\nimport lib.Factory\nclass Impl() : Factory {}";
    for (method, can_implement) in [
        ("public fun get(): Int", true),
        ("public fun get(): Leaf", false),
        ("public fun set(item: Leaf): Int", false),
    ] {
        let library =
            format!("package lib\nimport leaf.Leaf\npublic interface Factory {{ {method} }}");
        let session = UnitSession::new(graph_with_library(app, &uri("lib"), &library)).unwrap();
        let app_uri = uri("app");
        assert!(codes(&publications(session.publications().unwrap())).contains(&"L0101"));
        let (snapshot, unit, sid) = session.query_context(&app_uri).unwrap();
        let actions = crate::code_actions::code_actions(
            snapshot,
            unit,
            sid,
            &app_uri,
            None,
            location(app_uri.as_str(), app, "Impl", 0).range,
            Some(&[lsp_types::CodeActionKind::QUICKFIX]),
            true,
        )
        .unwrap();
        let has_stub = actions.iter().any(|action| matches!(action, lsp_types::CodeActionOrCommand::CodeAction(action) if action.title == "Implement missing interface members"));
        assert_eq!(has_stub, can_implement, "{method}: {actions:?}");
    }
}
