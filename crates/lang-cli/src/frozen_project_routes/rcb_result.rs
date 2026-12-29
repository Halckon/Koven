//! Actual same-object public Project evidence for the two approved Result callback cases.
use super::*;
use crate::project_route_observation::{ResultCallbackCase, observe_result_callback_build};
use sha2::{Digest, Sha256};

const MANIFEST_EXACT: &str = "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"result-callback-residual\"\nsource-roots = [\"src\"]\n";

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn unique_span(text: &str, needle: &str) -> (usize, usize) {
    let [(start, _)] = text.match_indices(needle).collect::<Vec<_>>()[..] else {
        panic!("one exact authored source {needle}");
    };
    (start, start + needle.len())
}

fn actor(receipt: &ProjectBuildReceipt, start: usize, end: usize) -> &FunctionReceipt {
    let [row] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            !row.synthetic_origin
                && row.origin.source_id() == receipt.entry_source
                && (row.origin.start(), row.origin.end()) == (start, end)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual source-qualified function {start}..{end}");
    };
    let source = row
        .source
        .as_ref()
        .expect("actual ordinary source identity");
    assert_eq!(source.role, ProjectSourceRole::Ordinary);
    assert_eq!(source.source_unit, receipt.entry_source_unit);
    assert_eq!(source.source_item, source.owner_root);
    assert_eq!(source.owner_span, row.origin);
    assert_eq!(source.lowering_span, row.origin);
    assert!(source.lambda.is_none());
    assert!(matches!(
        source.callable,
        UnitCallableTarget::Declaration(_)
    ));
    row
}

fn direct_edges(
    receipt: &ProjectBuildReceipt,
    caller: &FunctionReceipt,
    target: &FunctionReceipt,
    authored: &[&str],
) {
    let expected = authored
        .iter()
        .map(|s| unique_span(&receipt.entry_source_text, s))
        .collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    let mut instructions = BTreeSet::new();
    assert_eq!(target.incoming.len(), authored.len());
    for edge in &target.incoming {
        assert_eq!(edge.caller, caller.id);
        assert_eq!(edge.role, IncomingRole::DirectCall);
        assert_eq!(edge.origin.source_id(), receipt.entry_source);
        assert!(
            caller.origin.start() <= edge.origin.start()
                && edge.origin.end() <= caller.origin.end()
        );
        assert!(seen.insert((edge.origin.start(), edge.origin.end())));
        assert!(instructions.insert(edge.instruction));
    }
    assert_eq!(seen, expected);
}

struct Expected {
    name: &'static str,
    length: usize,
    source_sha: &'static str,
    output: &'static [u8],
    stdout_sha: &'static str,
    calls: &'static [&'static str],
    make_call: &'static str,
    lambdas: &'static [&'static str],
}

fn verify_original(case: ResultCallbackCase) {
    let Expected {
        name,
        length,
        source_sha,
        output: expected,
        stdout_sha,
        calls,
        make_call,
        lambdas,
    } = match case {
        ResultCallbackCase::Take => Expected {
            name: "rcb02",
            length: 510,
            source_sha: "cdea194ef66ad0c57cf715f2cc1d4d016885e4893572b68741af1efd7b9b32d7",
            output: b"g 7 7\narm\ndrop 7\ntail\ndrop 8\nerr bad\ntail\n",
            stdout_sha: "9afc89f775f85e23b2944638836b7a9b3c3d6ab6196c9c9254d4042f274ce23c",
            calls: &["show(true, 7)", "show(false, 8)"],
            make_call: "make(ok, D(n))",
            lambdas: &["move { d.n }"],
        },
        ResultCallbackCase::Choice => Expected {
            name: "rcb03",
            length: 448,
            source_sha: "9a547b05d3f0563b6c4228b2c37fff2a7a20b4130bbec9a520bdb74eb8ebfc61",
            output: b"drop 2\nchosen 1 1\ntail\ndrop 1\ndrop 1\nchosen 2 2\ntail\ndrop 2\n",
            stdout_sha: "dfa5cf1a9a69619689b3dbc63f137931d60691b88080bc1410ccead784a74b04",
            calls: &["show(true)", "show(false)"],
            make_call: "make(c, D(1), D(2))",
            lambdas: &["move { a.n }", "move { b.n }"],
        },
    };
    let source = case.source();
    assert_eq!(source.len(), length);
    assert_eq!(sha(source.as_bytes()), source_sha);
    assert_eq!(sha(expected), stdout_sha);
    // No package/header rewrite and no extra build: the same exact source,
    // manifest and selector as the original native regression.
    let fixture = FixtureDirectory::create(Case {
        name,
        original: source.as_bytes(),
        expected,
    });
    let source_path = fixture.join("src/main.ko");
    fs::create_dir(source_path.parent().unwrap()).unwrap();
    fs::write(&source_path, source).unwrap();
    let manifest = fixture.join("project.toml");
    fs::write(&manifest, MANIFEST_EXACT).unwrap();
    assert_eq!(fs::read(&source_path).unwrap(), source.as_bytes());
    assert_eq!(fs::read(&manifest).unwrap(), MANIFEST_EXACT.as_bytes());
    let executable = fixture.join("program");
    let args = [
        "--project".into(),
        manifest.as_os_str().to_owned(),
        "--entry".into(),
        "main".into(),
        "-o".into(),
        executable.as_os_str().to_owned(),
    ];
    let (output, observed) = observe_result_callback_build(&args, MessageFormat::Human, case);
    assert_eq!(output.status, 0, "{name} actual build: {:?}", output.stderr);
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    let receipt = observed.expect("actual same-object Project receipt");
    assert_eq!(receipt.manifest, manifest);
    assert_eq!(receipt.executable, executable);
    assert_eq!(receipt.selector, ["main".to_owned()]);
    assert_eq!(receipt.entry_source_text, source);
    let [root] = receipt
        .codegen
        .sources
        .iter()
        .filter(|row| {
            row.source_unit == receipt.entry_source_unit && row.source_id == receipt.entry_source
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual user source registry row");
    };
    assert_eq!(root.root_identity.as_deref(), Some("src"));
    assert_eq!(root.logical_path.as_deref(), Some("main.ko"));
    assert_eq!(root.text, source);
    assert_eq!(receipt.codegen.entry_declaration, receipt.entry_declaration);
    assert_ne!(receipt.object_identity, receipt.published_identity);
    assert!(!receipt.object_bytes.is_empty() && !receipt.published_bytes.is_empty());
    receipt.verify_object_bytes(&receipt.object_bytes).unwrap();
    receipt.verify_executable(&executable).unwrap();
    let launched = Command::new(&executable)
        .current_dir(&fixture.0)
        .output()
        .unwrap();
    receipt.verify_executable(&executable).unwrap();
    assert_eq!(launched.status.code(), Some(0));
    assert_eq!(launched.stdout, expected);
    assert!(launched.stderr.is_empty());

    let actual = reduce(&receipt.codegen, actual_rows(&receipt.codegen)).unwrap();
    for row in &receipt.codegen.functions {
        println!(
            "{name} actual emitted id={:?} origin={:?} synthetic={} route={:?} classified={:?} source={:?} incoming={:?}",
            physical(row),
            row.origin,
            row.synthetic_origin,
            row.route,
            actual.by_id[&physical(row)],
            row.source,
            row.incoming
        );
    }
    println!(
        "{name} admission={:?} actual inventory={:?} object={:?}/{} executable={:?}/{} stdout={} sha={}",
        receipt.admission,
        actual.counts,
        receipt.object_identity,
        receipt.object_bytes.len(),
        receipt.published_identity,
        receipt.published_bytes.len(),
        launched.stdout.len(),
        stdout_sha
    );

    let make_start = unique_span(source, "fun make(").0;
    let show_start = unique_span(source, "fun show(").0;
    let main_start = unique_span(source, "fun main(").0;
    let make = actor(&receipt, make_start, source[..show_start].trim_end().len());
    let show = actor(&receipt, show_start, source[..main_start].trim_end().len());
    let main = actor(&receipt, main_start, source.trim_end().len());
    assert_eq!(main.id, receipt.codegen.entry);
    assert_eq!(
        main.source.as_ref().unwrap().callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    direct_edges(&receipt, main, show, calls);
    direct_edges(&receipt, show, make, &[make_call]);
    let mut identified = BTreeSet::from([main.id, show.id, make.id]);
    assert_eq!(identified.len(), 3);
    for row in [main, show, make] {
        assert_eq!(row.route, ProjectRoute::Refine);
        assert_eq!(actual.by_id[&physical(row)], Route::Refine);
    }
    let maker = make.source.as_ref().unwrap();
    let mut formations = BTreeSet::new();
    for lambda in lambdas {
        let expected = unique_span(source, lambda);
        let [thunk] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                row.source.as_ref().is_some_and(|identity| {
                    identity.source_unit == receipt.entry_source_unit
                        && identity.role == ProjectSourceRole::PlannedThunk
                        && identity.owner_root == maker.owner_root
                        && identity
                            .lambda
                            .is_some_and(|(_, span)| (span.start(), span.end()) == expected)
                })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored lambda {lambda}");
        };
        assert!(identified.insert(thunk.id));
        assert!(!thunk.synthetic_origin);
        let identity = thunk.source.as_ref().unwrap();
        let (expr, span) = identity.lambda.unwrap();
        assert_eq!(expr.source_unit(), receipt.entry_source_unit);
        assert_eq!(span.source_id(), receipt.entry_source);
        assert_eq!(identity.source_item, maker.source_item);
        assert_eq!(identity.source_token, maker.source_token);
        assert_eq!(identity.callable, maker.callable);
        assert_eq!(identity.owner_span, make.origin);
        assert_eq!(identity.lowering_span, span);
        assert_eq!(thunk.origin, span);
        let [formation] = thunk.incoming.as_slice() else {
            panic!("one actual closure formation");
        };
        assert_eq!(formation.caller, make.id);
        assert!(formations.insert((formation.caller, formation.instruction)));
        assert_eq!(formation.role, IncomingRole::ClosureThunk);
        assert_eq!(formation.origin, span);
        assert_eq!(thunk.route, ProjectRoute::Refine);
        assert_eq!(actual.by_id[&physical(thunk)], Route::Refine);
    }
    assert_eq!(formations.len(), lambdas.len());
    let [deinit] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            row.source.as_ref().is_some_and(|identity| {
                identity.source_unit == receipt.entry_source_unit
                    && identity.role == ProjectSourceRole::Deinit
            })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual D deinit");
    };
    assert!(identified.insert(deinit.id));
    let identity = deinit.source.as_ref().unwrap();
    assert_eq!(identity.owner_span.source_id(), receipt.entry_source);
    assert!(identity.owner_span.end() <= make_start);
    // This census includes every actual emitted row, not a guessed total or
    // a claim that the existing Deinit/stdlib routes are already migrated.
    println!(
        "{name} actual deinit route={:?}",
        actual.by_id[&physical(deinit)]
    );
}

#[test]
#[ignore = "RCB02 actual original unnamed Project route and native output"]
fn active_result_lexical_take_actual_project_routes() {
    verify_original(ResultCallbackCase::Take);
}

#[test]
#[ignore = "RCB03 actual original unnamed Project route and native output"]
fn same_layout_result_capture_choice_actual_project_routes() {
    verify_original(ResultCallbackCase::Choice);
}
