use super::SourceSetConfig;
use serde_json::{Value, json};

fn project(name: &str, deps: &[&str]) -> Value {
    json!({
        "name": name, "manifestUri": format!("file:///missing/{name}/project.toml"),
        "roots": [{"project": name, "path": "src"}], "dependencies": deps
    })
}

fn source(name: &str) -> Value {
    json!({
        "project": name, "root": {"project": name, "path": "src"}, "logicalPath": "Main.ko",
        "uri": format!("file:///missing/{name}/src/Main.ko"), "text": name
    })
}

fn graph() -> Value {
    json!({
        "schema": "koven.project.source-graph", "version": 1, "rootProject": "app",
        "projects": [project("leaf", &[]), project("left", &["leaf"]),
            project("right", &["leaf"]), project("app", &["left", "right"])],
        "sources": [source("right"), source("app"), source("leaf"), source("left")]
    })
}

fn options(graph: Value) -> Value {
    json!({"koven": {"sourceGraph": graph}})
}

#[test]
fn source_graph_diamond_preserves_direct_edges_and_project_local_source_keys() {
    let config = SourceSetConfig::from_initialization_options(Some(&options(graph())))
        .expect("valid CLI wire")
        .expect("graph session");
    assert!(config.is_graph());
    let files = config.sources();
    assert_eq!(
        files.iter().map(|s| s.text()).collect::<Vec<_>>(),
        ["app", "leaf", "left", "right"]
    );
    for file in files {
        assert_eq!((file.root(), file.logical_path()), ("src", "Main.ko"));
        let (owner, deps) = config
            .project_for_uri(file.uri().as_str())
            .expect("owned source");
        assert_eq!(owner, file.text());
        if owner == "app" {
            assert_eq!(
                deps.iter().map(String::as_str).collect::<Vec<_>>(),
                ["left", "right"]
            );
        }
    }
    assert!(config.project_for_uri("file:///unknown.ko").is_none());
}

#[test]
fn source_graph_requires_exact_project_closure_and_consistent_identities() {
    for (pointer, invalid) in [
        ("/schema", json!("koven.lsp.source-set")),
        ("/version", json!(2)),
        ("/rootProject", json!("missing")),
        ("/projects/3/dependencies", json!(["left"])),
        ("/projects/3/dependencies", json!(["left", "right", "left"])),
        ("/projects/1/dependencies", json!(["missing"])),
        ("/projects/0/dependencies", json!(["app"])),
        (
            "/projects/1/manifestUri",
            json!("file:///missing/leaf/project.toml"),
        ),
        ("/projects/1/manifestUri", json!("project.toml")),
        ("/projects/3/roots", json!([])),
        ("/projects/3/roots/0/project", json!("left")),
        (
            "/projects/3/roots",
            json!([{"project":"app","path":"src"},{"project":"app","path":"src"}]),
        ),
        ("/projects/3/roots/0/path", json!("../app")),
        ("/sources/0/root/path", json!("unknown")),
        ("/sources/0/project", json!("app")),
        ("/sources/0/root/project", json!("app")),
        ("/sources/0/uri", json!("file:///missing/app/src/Main.ko")),
        ("/sources/0/uri", json!("relative.ko")),
        ("/sources/0/logicalPath", json!("../Main.ko")),
        ("/sources/0/text", Value::Null),
    ] {
        let mut wire = graph();
        *wire.pointer_mut(pointer).expect("fixture field") = invalid;
        let result = SourceSetConfig::from_initialization_options(Some(&options(wire)));
        assert!(result.is_err(), "accepted invalid {pointer}");
    }
    for pointer in [
        "",
        "/projects/0",
        "/projects/0/roots/0",
        "/sources/0",
        "/sources/0/root",
    ] {
        let mut wire = graph();
        wire.pointer_mut(pointer).expect("fixture object")["extra"] = Value::Null;
        assert!(
            SourceSetConfig::from_initialization_options(Some(&options(wire))).is_err(),
            "accepted unknown field at {pointer}"
        );
    }
}

#[test]
fn source_graph_rejects_duplicate_logical_identities_even_with_distinct_uris() {
    let mut wire = graph();
    let mut app_source = source("app");
    app_source["uri"] = json!("file:///elsewhere/Main.ko");
    wire["sources"].as_array_mut().unwrap().push(app_source);
    let err = SourceSetConfig::from_initialization_options(Some(&options(wire))).unwrap_err();
    assert!(err.to_string().contains("duplicates source key"), "{err}");

    let mut wire = graph();
    let mut app_project = project("app", &[]);
    app_project["manifestUri"] = json!("file:///elsewhere/project.toml");
    wire["projects"].as_array_mut().unwrap().push(app_project);
    let err = SourceSetConfig::from_initialization_options(Some(&options(wire))).unwrap_err();
    assert!(err.to_string().contains("duplicates project"), "{err}");
}

#[test]
fn source_graph_empty_sources_retain_graph_mode_and_conflicting_inputs_fail() {
    let mut wire = graph();
    wire["sources"] = json!([]);
    let graph_only = options(wire.clone());
    assert!(
        SourceSetConfig::from_initialization_options(Some(&graph_only))
            .expect("declared roots can have no source files")
            .expect("explicit graph mode")
            .is_graph()
    );
    let ambiguous = json!({"koven":{"sourceGraph": wire, "sourceSet": {
        "schema":"koven.lsp.source-set", "version":1, "roots":["src"], "sources":[]
    }}});
    assert!(SourceSetConfig::from_initialization_options(Some(&ambiguous)).is_err());
}
