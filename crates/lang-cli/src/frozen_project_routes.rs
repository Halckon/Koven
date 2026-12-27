//! Opt-in observation of one actual Project build plus one execution of its
//! published executable. Never reconstruct a route from a second lowering.
use crate::{
    MessageFormat,
    project_route_observation::{ProjectAdmission, ProjectBuildReceipt, observe_build},
};
use lang_codegen::project_route_observation::{
    FunctionReceipt, IncomingRole, ProjectObjectReceipt, ProjectRoute, ProjectSourceRole,
    SourceEvidence,
};
use lang_frontend::type_checking::UnitCallableTarget;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ffi::OsString,
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

// Exact conformance runner PROJECT_TOML_BYTES / PROJECT_PACKAGE_HEADER;
// declared catalogue hashes are checked by the existing Python oracle tooling.
// This test compares actual bytes, not a purported SHA-256 implementation.
const MANIFEST: &[u8] = b"schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"probe\"\nsource-roots = [\"src\"]\n";
const HEADER: &[u8] = b"package app\n";
const USER_PATH: &str = "src/app/main.ko";
const ENTRY: &str = "app.main";
const EXPECTATIONS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../conformance/expectations.json"
));

#[derive(Clone, Copy)]
struct Case<'a> {
    name: &'static str,
    original: &'a [u8],
    expected: &'a [u8],
}

macro_rules! case {
    ($name:literal) => {
        Case {
            name: $name,
            original: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../conformance/programs/",
                $name,
                "/main.ko"
            )),
            expected: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../conformance/programs/",
                $name,
                "/expected.txt"
            )),
        }
    };
}

const QUERY: Case<'static> = case!("query_pipeline");
const ENUM: Case<'static> = case!("enum_resource_custody");
const REMAINING: [Case<'static>; 11] = [
    case!("config_parse"),
    case!("dag_refcount"),
    case!("expr_eval"),
    case!("linked_stack"),
    case!("net_listener_lifecycle"),
    case!("raii_state_machine"),
    case!("text_log_summary"),
    case!("text_pipeline_v2"),
    case!("varint_codec"),
    case!("word_count"),
    case!("worker_pipeline"),
];

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);
struct FixtureDirectory(PathBuf);
impl FixtureDirectory {
    fn create(case: Case<'_>) -> Self {
        let path = std::env::temp_dir().join(format!(
            "koven-frozen-project-{}-{}-{}",
            case.name,
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("private fixture directory");
        Self(path)
    }
    fn join(&self, relative: &str) -> PathBuf {
        self.0.join(relative)
    }
}
impl Drop for FixtureDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove only the owned fixture directory");
    }
}

fn assert_catalogue(case: Case<'_>) {
    let oracle: serde_json::Value = serde_json::from_str(EXPECTATIONS).unwrap();
    let programs = oracle["programs"].as_object().unwrap();
    let expected_names = [QUERY, ENUM]
        .into_iter()
        .chain(REMAINING)
        .map(|row| row.name)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        programs.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        expected_names,
        "exact thirteen frozen acceptance programs"
    );
    let record = &programs[case.name];
    assert_eq!(record["kind"].as_str(), Some("run_ok"));
    assert_eq!(
        record["source_bytes"].as_u64(),
        Some(case.original.len() as u64)
    );
    assert_eq!(
        record["expected_file"].as_str(),
        Some(format!("programs/{}/expected.txt", case.name).as_str())
    );
    assert_eq!(
        record["expected_bytes"].as_u64(),
        Some(case.expected.len() as u64)
    );
    println!(
        "frozen-project-input {} source-bytes={} expected-bytes={} catalogue-source-sha256={} catalogue-output-sha256={}",
        case.name,
        case.original.len(),
        case.expected.len(),
        record["source_sha256"],
        record["expected_sha256"]
    );
}

type PhysicalId = (usize, usize);
fn physical(row: &FunctionReceipt) -> PhysicalId {
    (row.id.module, row.id.function)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Route {
    Refine,
    Compatibility,
    LegacyNoRefineEntry,
    Unclassified,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Inventory {
    by_id: BTreeMap<PhysicalId, Route>,
    counts: BTreeMap<Route, usize>,
}

fn generated(source: &SourceEvidence) -> bool {
    matches!(
        &source.role,
        ProjectSourceRole::PlannedThunk
            | ProjectSourceRole::DirectBorrowedWorker
            | ProjectSourceRole::DirectBorrowedInitializer
            | ProjectSourceRole::DirectBorrowedThunk
    )
}

// Source evidence accompanies the *same* final physical row, never a guess
// from a function name, source role or subsequent execution.
fn reduce<'a>(
    receipt: &ProjectObjectReceipt,
    rows: impl IntoIterator<
        Item = (
            &'a FunctionReceipt,
            &'a ProjectRoute,
            Option<&'a SourceEvidence>,
        ),
    >,
) -> Result<Inventory, String> {
    let mut inventory = Inventory::default();
    let cross_origins = cross_origin::CrossOrigins::new(receipt);
    let mut registry = BTreeMap::new();
    let mut source_ids = HashMap::new();
    for source in &receipt.sources {
        if registry.insert(source.source_unit, source).is_some()
            || source_ids.insert(source.source_id, source).is_some()
        {
            return Err("duplicate actual source registry identity".into());
        }
    }
    let real = receipt
        .functions
        .iter()
        .map(physical)
        .collect::<BTreeSet<_>>();
    if real.len() != receipt.functions.len() || real.is_empty() {
        return Err("empty or duplicate actual final function inventory".into());
    }
    for (row, route, evidence) in rows {
        let physical = physical(row);
        let mut incoming_keys = BTreeSet::new();
        for edge in &row.incoming {
            let caller = (edge.caller.module, edge.caller.function);
            let valid_source = source_ids
                .get(&edge.origin.source_id())
                .is_some_and(|source| {
                    edge.origin.start() <= edge.origin.end()
                        && edge.origin.end() <= source.text.len()
                });
            if !real.contains(&caller)
                || !valid_source
                || !incoming_keys.insert((caller, edge.instruction, edge.block, edge.role))
            {
                return Err(format!(
                    "invalid actual incoming association for {physical:?}: {edge:?}"
                ));
            }
        }
        let classified = if let Some(evidence) = evidence {
            let source = registry
                .get(&evidence.source_unit)
                .ok_or_else(|| format!("missing real source for {physical:?}"))?;
            let within_source = |span: lang_frontend::source::Span| {
                span.source_id() == source.source_id
                    && span.start() <= span.end()
                    && span.end() <= source.text.len()
            };
            if evidence.source_item.source_unit() != evidence.source_unit
                || evidence.owner_root.source_unit() != evidence.source_unit
                || !within_source(evidence.lowering_span)
                || !within_source(evidence.owner_span)
                || (!row.synthetic_origin
                    && !within_source(row.origin)
                    && !cross_origins.authenticates(row, evidence, &source_ids))
                || evidence.lambda.as_ref().is_some_and(|(lambda, span)| {
                    lambda.source_unit() != evidence.source_unit || !within_source(*span)
                })
            {
                return Err(format!(
                    "invalid source evidence for {physical:?}: {evidence:?}"
                ));
            }
            if generated(evidence) && row.incoming.is_empty() {
                // A generated emitter without an actual incoming target
                // association is not independently attributed.
                Route::Unclassified
            } else {
                match route {
                    ProjectRoute::Refine => Route::Refine,
                    ProjectRoute::Compatibility => Route::Compatibility,
                    ProjectRoute::LegacyNoRefineEntry => Route::LegacyNoRefineEntry,
                    ProjectRoute::Unclassified => Route::Unclassified,
                }
            }
        } else {
            // Missing event evidence cannot establish Refine, even if the
            // function is known to be generated or a name looks familiar.
            Route::Unclassified
        };
        if inventory.by_id.insert(physical, classified).is_some() {
            return Err(format!("duplicate physical function receipt {physical:?}"));
        }
        *inventory.counts.entry(classified).or_default() += 1;
    }
    if inventory.by_id.keys().copied().collect::<BTreeSet<_>>() != real {
        return Err("incomplete or duplicate final function inventory".into());
    }
    Ok(inventory)
}

fn actual_rows(
    receipt: &ProjectObjectReceipt,
) -> impl Iterator<Item = (&FunctionReceipt, &ProjectRoute, Option<&SourceEvidence>)> {
    receipt
        .functions
        .iter()
        .map(|row| (row, &row.route, row.source.as_ref()))
}

fn assert_actual_entry(
    receipt: &crate::project_route_observation::ProjectBuildReceipt,
    source: &[u8],
) {
    let codegen = &receipt.codegen;
    assert_eq!(codegen.entry_declaration, receipt.entry_declaration);
    let [user] = codegen
        .sources
        .iter()
        .filter(|row| row.source_unit == receipt.entry_source_unit)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual Project user source");
    };
    assert_eq!(user.source_id, receipt.entry_source);
    assert_eq!(user.root_identity.as_deref(), Some("src"));
    assert_eq!(user.logical_path.as_deref(), Some("app/main.ko"));
    assert_eq!(user.text.as_bytes(), source);
    assert_eq!(receipt.entry_source_text.as_bytes(), source);
    let [entry] = codegen
        .functions
        .iter()
        .filter(|row| physical(row) == (codegen.entry.module, codegen.entry.function))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual program entry identity");
    };
    if let Some(evidence) = &entry.source {
        assert_eq!(evidence.source_unit, receipt.entry_source_unit);
        assert_eq!(
            evidence.callable,
            UnitCallableTarget::Declaration(receipt.entry_declaration)
        );
    }
    assert!(!entry.synthetic_origin);
    assert_eq!(entry.origin.source_id(), receipt.entry_source);
}

fn observe_actual_case(case: Case<'_>, log_prefix: &str) -> (ProjectBuildReceipt, Inventory) {
    assert_eq!(MANIFEST.len(), 109);
    assert_eq!(HEADER.len(), 12);
    let directory = FixtureDirectory::create(case);
    let manifest = directory.join("project.toml");
    let path = directory.join(USER_PATH);
    let executable = directory.join("program");
    let source = [HEADER, case.original].concat();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&manifest, MANIFEST).unwrap();
    fs::write(&path, &source).unwrap();
    assert_eq!(fs::read(&manifest).unwrap(), MANIFEST);
    assert_eq!(fs::read(&path).unwrap(), source);

    let arguments = [
        OsString::from("--project"),
        manifest.as_os_str().to_owned(),
        OsString::from("--entry"),
        OsString::from(ENTRY),
        OsString::from("-o"),
        executable.as_os_str().to_owned(),
    ];
    let (output, receipt) = observe_build(&arguments, MessageFormat::Human);
    assert_eq!(
        output.status, 0,
        "actual build {}: {:?}",
        case.name, output.stderr
    );
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    let receipt = receipt.expect("actual one-build observation and link/publish receipt");
    assert_eq!(receipt.manifest, manifest);
    assert_eq!(receipt.selector, ["app".to_owned(), "main".to_owned()]);
    assert_eq!(receipt.executable, executable);
    assert!(!receipt.object_bytes.is_empty());
    assert!(!receipt.published_bytes.is_empty());
    assert_ne!(receipt.object_identity, receipt.published_identity);
    assert_eq!(receipt.codegen.object_bytes, receipt.object_bytes);
    receipt.verify_object_bytes(&receipt.object_bytes).unwrap();
    assert_actual_entry(&receipt, &source);

    let actual = reduce(&receipt.codegen, actual_rows(&receipt.codegen)).unwrap_or_else(|error| {
        // Preserve the actual failing observer input, without re-lowering
        // the Project or changing any reduction/route decision.
        for input in &receipt.codegen.sources {
            eprintln!(
                "failed-reducer-source unit={:?} id={:?} bytes={}",
                input.source_unit,
                input.source_id,
                input.text.len()
            );
        }
        for row in &receipt.codegen.functions {
            eprintln!("failed-reducer-row {row:?}");
        }
        panic!("{error}");
    });
    for row in &receipt.codegen.functions {
        println!(
            "{log_prefix}-function {} id={:?} name={} origin={:?} synthetic={} observed={:?} classified={:?} source={:?} incoming={:?}",
            case.name,
            physical(row),
            row.name,
            row.origin,
            row.synthetic_origin,
            row.route,
            actual.by_id[&physical(row)],
            row.source,
            row.incoming
        );
    }
    println!(
        "{log_prefix}-inventory {} admission={:?} {:?}",
        case.name, receipt.admission, actual.counts
    );

    // Deliberately wrong receipt/object input, no additional compilation.
    let mut wrong = receipt.object_bytes.clone();
    wrong[0] ^= 1;
    assert!(receipt.verify_object_bytes(&wrong).is_err());
    let copied = directory.join("not-the-published-program");
    fs::write(&copied, &receipt.published_bytes).unwrap();
    assert!(receipt.verify_executable(&copied).is_err());
    receipt.verify_executable(&executable).unwrap();
    let launched = Command::new(&executable)
        .current_dir(&directory.0)
        .output()
        .expect("run the one actually published executable");
    receipt.verify_executable(&executable).unwrap();
    assert_eq!(launched.status.code(), Some(0), "{launched:?}");
    assert!(launched.stderr.is_empty(), "{launched:?}");
    assert_eq!(launched.stdout, case.expected);
    println!(
        "{log_prefix}-same-object {} entry=app.main object-path={:?} object-id={:?} object-bytes={} executable-id={:?} executable-bytes={} stdout-bytes={} exit=0 exact-bytes=true",
        case.name,
        receipt.codegen.object_path,
        receipt.object_identity,
        receipt.object_bytes.len(),
        receipt.published_identity,
        receipt.published_bytes.len(),
        launched.stdout.len()
    );
    (receipt, actual)
}

fn observe_case(case: Case<'_>, generated_control: bool) -> Result<(), String> {
    assert_catalogue(case);
    let (receipt, actual) = observe_actual_case(case, "frozen-project");
    if generated_control {
        let Some(row) = receipt.codegen.functions.iter().find(|row| {
            row.source.as_ref().is_some_and(|source| {
                source.source_unit == receipt.entry_source_unit && generated(source)
            }) && actual.by_id[&physical(row)] == Route::Refine
        }) else {
            return Err(format!(
                "query pipeline has no authenticated generated Refine identity from its actual user source: {:?}",
                actual.counts
            ));
        };

        let id = physical(row);
        let missing = reduce(
            &receipt.codegen,
            actual_rows(&receipt.codegen).map(|(row, route, evidence)| {
                (
                    row,
                    route,
                    if physical(row) == id { None } else { evidence },
                )
            }),
        )
        .unwrap();
        assert_eq!(missing.by_id[&id], Route::Unclassified);
        assert_eq!(missing.by_id.len(), actual.by_id.len());
        assert_eq!(
            missing
                .counts
                .get(&Route::Unclassified)
                .copied()
                .unwrap_or(0),
            actual
                .counts
                .get(&Route::Unclassified)
                .copied()
                .unwrap_or(0)
                + 1
        );
        assert_eq!(
            missing.counts.get(&Route::Refine).copied().unwrap_or(0) + 1,
            actual.counts[&Route::Refine]
        );

        let mut no_incoming = (*row).clone();
        no_incoming.incoming.clear();
        let missing_link = reduce(
            &receipt.codegen,
            actual_rows(&receipt.codegen).map(|(row, route, evidence)| {
                (
                    if physical(row) == id {
                        &no_incoming
                    } else {
                        row
                    },
                    route,
                    evidence,
                )
            }),
        )
        .unwrap();
        assert_eq!(
            missing_link, missing,
            "unlinked generated evidence is also unclassified"
        );

        // Synthetic malformed receipt controls: the classified actual row
        // has an authenticated incoming edge, so duplicate or nonexistent
        // caller identities must be rejected, not silently reclassified.
        let mut duplicate_incoming = (*row).clone();
        duplicate_incoming.incoming.push(row.incoming[0].clone());
        let mut nonreal_caller = (*row).clone();
        nonreal_caller.incoming[0].caller.module = usize::MAX;
        nonreal_caller.incoming[0].caller.function = usize::MAX;
        assert!(!actual.by_id.contains_key(&(usize::MAX, usize::MAX)));
        for malformed in [&duplicate_incoming, &nonreal_caller] {
            assert!(
                reduce(
                    &receipt.codegen,
                    actual_rows(&receipt.codegen).map(|(row, route, evidence)| {
                        (
                            if physical(row) == id { malformed } else { row },
                            route,
                            evidence,
                        )
                    }),
                )
                .is_err(),
                "synthetic malformed incoming receipt must be rejected"
            );
        }

        // Synthetic reducer fault injection only: no claim that this real
        // function actually took Compatibility. Do not filter that route.
        let compatibility = ProjectRoute::Compatibility;
        let changed = reduce(
            &receipt.codegen,
            actual_rows(&receipt.codegen).map(|(row, route, evidence)| {
                (
                    row,
                    if physical(row) == id {
                        &compatibility
                    } else {
                        route
                    },
                    evidence,
                )
            }),
        )
        .unwrap();
        assert_eq!(changed.by_id[&id], Route::Compatibility);
        assert_eq!(
            changed
                .counts
                .get(&Route::Compatibility)
                .copied()
                .unwrap_or(0),
            actual
                .counts
                .get(&Route::Compatibility)
                .copied()
                .unwrap_or(0)
                + 1
        );
        assert_eq!(changed.by_id.len(), actual.by_id.len());
        assert_eq!(
            changed.counts.get(&Route::Refine).copied().unwrap_or(0) + 1,
            actual.counts[&Route::Refine]
        );
        println!(
            "frozen-project-reducer-negative {} generated-id={id:?} omitted=unclassified synthetic-malformed-incoming=rejected synthetic-route=compatibility",
            case.name
        );
        assert!(
            reduce(
                &receipt.codegen,
                actual_rows(&receipt.codegen).filter(|(row, _, _)| physical(row) != id)
            )
            .is_err()
        );
        assert!(
            reduce(
                &receipt.codegen,
                actual_rows(&receipt.codegen).chain(std::iter::once((
                    row,
                    &row.route,
                    row.source.as_ref()
                )))
            )
            .is_err(),
            "duplicate actual physical function must be rejected"
        );
    }

    if case.name == ENUM.name && !matches!(receipt.admission, ProjectAdmission::PreparedResource) {
        return Err(format!(
            "enum resource bridge did not exercise actual prepared-resource intake: {:?}",
            receipt.admission
        ));
    }
    if actual.by_id.values().all(|route| *route == Route::Refine) {
        Ok(())
    } else {
        Err(format!(
            "actual Project same-object route closure incomplete for {}: {:?}",
            case.name, actual.counts
        ))
    }
}

#[test]
#[ignore = "opt-in actual Project same-object route evidence (query pipeline)"]
fn frozen_project_query_pipeline() {
    observe_case(QUERY, true).unwrap();
}

#[test]
#[ignore = "opt-in actual Project same-object route evidence (prepared enum resource)"]
fn frozen_project_enum_resource_custody() {
    observe_case(ENUM, false).unwrap();
}

#[test]
#[ignore = "run only after both initial Project same-object bridge controls"]
fn frozen_project_remaining_eleven() {
    let mut incomplete = Vec::new();
    for case in REMAINING {
        if let Err(error) = observe_case(case, false) {
            incomplete.push(error);
        }
    }
    assert!(
        incomplete.is_empty(),
        "actual Project route gaps: {incomplete:#?}"
    );
}

// Separate from the frozen thirteen. The old legal held-inside control
// migrated only after its checked child-loan and physical gate passed.
#[test]
#[ignore = "opt-in original held owner Project same-object Refine observation"]
fn original_held_owner_inside_loop_is_refine() {
    observe_held_owner_inside_loop(false);
}

// The reverse order must retain the same actual provider and held loans.
// This separate Project test checks exact native output and emitted routes.
#[test]
#[ignore = "opt-in actual reversed-held-order Project Refine observation"]
fn original_held_owner_reversed_print_order_is_refine() {
    observe_held_owner_inside_loop(true);
}

fn observe_held_owner_inside_loop(reversed: bool) {
    const OLD_ROUTING: &str =
        include_str!("../../lang-codegen/src/ssa/refine_subset_tests/routing.rs");
    let body = OLD_ROUTING
        .split_once("fn ordinary_shadowed_var_reassignment_updates_outer_debug_local() {")
        .unwrap()
        .1
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let original = [
        (
            "var current = a + 1",
            "val held = \"outer\"\n    var current = a + 1",
        ),
        ("current = a + 2\n", "println(held)\n    current = a + 2\n"),
        (
            "println(label)",
            "println(label)\n            println(held)",
        ),
    ]
    .into_iter()
    .fold(body.to_owned(), |source, (from, to)| {
        assert_eq!(source.matches(from).count(), 1);
        source.replace(from, to)
    });
    // Previously this exact control verified ordinary SSA fallback, but did
    // not execute its native output. Derive the expected output independently:
    // one loop iteration prints label and held, then held and f(32)=34.
    // The normal Project header is the only packaging difference.
    // Raw SHA256 1ad82d6b3438f313e4668c8111f08c8a68d6cfebf30daf008c4e0939612904e1.
    // Packaged SHA256 b9842b3d33a48ec31967c3a63d9b038d8b812e9534dd657541179dc43bbc4fe8.
    assert_eq!(original.len(), 333);
    let (name, original, expected, expected_route, expected_classification) = if reversed {
        // Exactly held_inside_gate.rs's previously verified legal fallback.
        // Reversed SHA256 0be2066c6cba68e73e04f78d854982cc17b1ecf5b38caa1029b91868d08f40d6.
        // Reversed packaged SHA256 f09b414f94e8cfda6b2325538074b0422d896bd0b723b1e3a88e4b232ef19a24.
        let from = "println(label)\n            println(held)";
        let to = "println(held)\n            println(label)";
        assert_eq!(original.matches(from).count(), 1);
        let changed = original.replace(from, to);
        assert_ne!(changed, original);
        assert_eq!(changed.len(), original.len());
        // f(32) reaches the body once, printing outer then loop in the
        // reversed order; suffix prints outer then 34 unchanged.
        (
            "held-owner-reversed-print-order",
            changed,
            b"outer\nloop\nouter\n34\n".as_slice(),
            ProjectRoute::Refine,
            Route::Refine,
        )
    } else {
        (
            "held-owner-inside-loop",
            original,
            b"loop\nouter\nouter\n34\n".as_slice(),
            ProjectRoute::Refine,
            Route::Refine,
        )
    };
    let (receipt, actual) = observe_actual_case(
        Case {
            name,
            original: original.as_bytes(),
            expected,
        },
        if reversed {
            "original-reversed-held-refine"
        } else {
            "original-held-refine"
        },
    );
    assert_eq!(receipt.entry_source_text.len(), 345);
    let source = &receipt.entry_source_text;
    assert_eq!(&source[12..31], "fun f(a: Int): Int ");
    assert_eq!(&source[299..301], "}\n");
    assert_eq!(&source[301..319], "fun main(): Unit {");

    // Match the actual final authored row, then authenticate ordinary
    // source-plan identity and its actual direct incoming call from app.main.
    // No function-name or missing-Refine inference is used.
    let [worker] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            !row.synthetic_origin
                && row.origin.source_id() == receipt.entry_source
                && row.origin.start() == 12
                && row.origin.end() == 300
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("detector incomplete: no unique emitted original f at authored span 12..300");
    };
    let evidence = worker
        .source
        .as_ref()
        .expect("detector incomplete: missing actual f source-plan evidence");
    assert_eq!(evidence.source_unit, receipt.entry_source_unit);
    assert_eq!(evidence.source_item, evidence.owner_root);
    assert_eq!(evidence.owner_span, worker.origin);
    assert_eq!(evidence.lowering_span, worker.origin);
    assert_eq!(evidence.role, ProjectSourceRole::Ordinary);
    assert!(evidence.lambda.is_none());
    assert!(evidence.type_arguments.is_empty());
    assert!(evidence.static_self.is_none());
    assert!(evidence.callable_arguments.is_empty());
    assert!(matches!(
        evidence.callable,
        UnitCallableTarget::Declaration(declaration) if declaration != receipt.entry_declaration
    ));
    let [incoming] = worker.incoming.as_slice() else {
        panic!("detector incomplete: expected one verified incoming call to original f");
    };
    assert_eq!(incoming.caller, receipt.codegen.entry);
    assert_eq!(incoming.role, IncomingRole::DirectCall);
    assert_eq!(incoming.origin.source_id(), receipt.entry_source);
    let call_start = source.find("f(32)").unwrap();
    assert_eq!(
        (incoming.origin.start(), incoming.origin.end()),
        (call_start, call_start + "f(32)".len())
    );

    let route = actual.by_id[&physical(worker)];
    println!(
        "held-owner-authenticated-f {name} id={:?} source={:?} observed={:?} classified={route:?}",
        physical(worker),
        evidence,
        worker.route
    );
    assert_eq!(
        (worker.route, route),
        (expected_route, expected_classification),
        "actual independently authenticated worker route"
    );
    let [main] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| row.id == receipt.codegen.entry)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one real app.main entry");
    };
    assert_eq!(main.origin.source_id(), receipt.entry_source);
    assert_eq!((main.origin.start(), main.origin.end()), (301, 345));
    let entry = main
        .source
        .as_ref()
        .expect("actual main source-plan evidence");
    assert_eq!(entry.source_unit, receipt.entry_source_unit);
    assert_eq!(
        entry.callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    assert_eq!(entry.role, ProjectSourceRole::Ordinary);
    assert_eq!(main.route, ProjectRoute::Refine);
    assert_eq!(actual.by_id[&physical(main)], Route::Refine);
    // The original and reversed controls each have their own actual complete
    // inventory; no remaining or unknown route is treated as Refine.
    assert!(
        actual.by_id.iter().all(|(id, route)| {
            *route
                == if *id == physical(worker) {
                    expected_classification
                } else {
                    Route::Refine
                }
        }),
        "held-owner Project route inventory incomplete: {:?}",
        actual.counts
    );
}

// Independent denominator: the old legal imported Borrow Compatibility
// control now has strict ordinary SSA/LLVM/physical acceptance. Authenticate
// its original source and actual Project Refine route, not a second lower.
#[test]
#[ignore = "opt-in actual imported-Borrow selector Project same-object Refine observation"]
fn original_imported_borrow_constructor_selector_is_refine() {
    const OLD_CONSTRUCTOR: &str =
        include_str!("../../lang-codegen/src/ssa/refine_subset_tests/temporary_sequential_for.rs");
    const OLD_CONTROL: &str = include_str!(
        "../../lang-codegen/src/ssa/refine_subset_tests/temporary_sequential_for/mixed_constructor_loop.rs"
    );
    let original = OLD_CONSTRUCTOR
        .split_once("const TERMINATING_CONSTRUCTOR_PREFIX: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let old_test = OLD_CONTROL
        .split_once("fn borrowed_boolean_selector_ends_its_actual_root_loan_before_either_constructor_arm()")
        .unwrap()
        .1
        .split_once("fn check_constructor(")
        .unwrap()
        .0;
    // Pin the old control, not the positive own-parameter variant.
    assert!(old_test.contains("imported Borrow stays Compatibility"));
    assert!(old_test.contains("fun select(flag: Boolean): Boolean"));
    assert_eq!(original.matches("while (true) { return }").count(), 2);
    assert_eq!(original.matches("if (flag)").count(), 1);
    let computed = original
        .replacen("while (true) { return }", "loop { return }", 1)
        .replacen("while (true) { return }", "loop { break }", 1)
        .replace("if (flag)", "if (select(flag))");
    let original = format!(
        r#"{computed}
fun select(flag: Boolean): Boolean {{ println("selector"); return flag }}
"#
    );
    // The 454-byte old ordinary control is unchanged. Add only a real main to
    // exercise true/false and the common Project packaging header.
    // Original SHA256 35552e427e2f84a1772900c31c7a2242a4c00fea6accd71beb885df5ae80dd94.
    // Packaged SHA256 810744998bec167abf9b9eaf5ee0dc68117d9f587028dea7a75b947dc18c3cf9.
    assert_eq!(original.len(), 454);
    let source = format!("{original}\nfun main(): Unit {{ f(true); f(false) }}");
    // In both runs firstArgument precedes select; the true arm returns early
    // and the false arm constructs and disposes the ordinary class. No
    // allocation counts are inferred from this stdout.
    // Expected SHA256 c938d5308634d12ee40242b3c71e6e07d8e2b98a636dba61a409cd790a04bb9e.
    let (receipt, actual) = observe_actual_case(
        Case {
            name: "imported-borrow-constructor-selector",
            original: source.as_bytes(),
            expected: b"first argument\nselector\nfirst argument\nselector\n",
        },
        "original-imported-selector",
    );
    assert_eq!(receipt.entry_source_text.len(), 505);

    let source = &receipt.entry_source_text;
    let declaration = |start: usize, end: usize, authored: &str| {
        assert_eq!(&source[start..start + authored.len()], authored);
        assert_eq!(&source[end - 1..end], "}");
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                !row.synthetic_origin
                    && row.origin.source_id() == receipt.entry_source
                    && row.origin.start() == start
                    && row.origin.end() == end
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("detector incomplete: missing unique authored row at {start}..{end}");
        };
        let evidence = row
            .source
            .as_ref()
            .expect("detector incomplete: missing actual source-plan evidence");
        assert_eq!(evidence.source_unit, receipt.entry_source_unit);
        assert_eq!(evidence.source_item, evidence.owner_root);
        assert_eq!(evidence.owner_span, row.origin);
        assert_eq!(evidence.lowering_span, row.origin);
        assert_eq!(evidence.role, ProjectSourceRole::Ordinary);
        assert!(evidence.lambda.is_none());
        assert!(evidence.type_arguments.is_empty());
        assert!(evidence.static_self.is_none());
        assert!(evidence.callable_arguments.is_empty());
        assert!(matches!(
            evidence.callable,
            UnitCallableTarget::Declaration(_)
        ));
        row
    };
    let prefix = declaration(74, 138, "fun firstArgument()");
    let worker = declaration(147, 388, "fun f(flag: Boolean)");
    let selector = declaration(394, 465, "fun select(flag: Boolean)");
    let main = declaration(467, 505, "fun main(): Unit");
    assert_eq!(main.id, receipt.codegen.entry);
    assert_eq!(
        [prefix, worker, selector, main]
            .into_iter()
            .map(|row| row.source.as_ref().unwrap().callable)
            .collect::<BTreeSet<_>>()
            .len(),
        4,
        "distinct actual authored declaration identities"
    );
    assert_eq!(
        main.source.as_ref().unwrap().callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    let check_calls = |callee: &FunctionReceipt, caller: &FunctionReceipt, calls: &[&str]| {
        let expected = calls
            .iter()
            .map(|&call| {
                assert_eq!(source.matches(call).count(), 1);
                let start = source.find(call).unwrap();
                (start, start + call.len())
            })
            .collect::<BTreeSet<_>>();
        let incoming = callee
            .incoming
            .iter()
            .map(|edge| {
                assert_eq!(edge.caller, caller.id);
                assert_eq!(edge.role, IncomingRole::DirectCall);
                assert_eq!(edge.origin.source_id(), receipt.entry_source);
                (edge.origin.start(), edge.origin.end())
            })
            .collect::<BTreeSet<_>>();
        assert_eq!(callee.incoming.len(), expected.len());
        assert_eq!(incoming, expected);
    };
    // "firstArgument()" also occurs in its declaration; pin the actual
    // constructor call site separately, using its surrounding source.
    assert_eq!(&source[207..222], "firstArgument()");
    let [prefix_call] = prefix.incoming.as_slice() else {
        panic!("detector incomplete: missing unique prefix call");
    };
    assert_eq!(prefix_call.caller, worker.id);
    assert_eq!(prefix_call.role, IncomingRole::DirectCall);
    assert_eq!(prefix_call.origin.source_id(), receipt.entry_source);
    assert_eq!(
        (prefix_call.origin.start(), prefix_call.origin.end()),
        (207, 222)
    );
    check_calls(selector, worker, &["select(flag)"]);
    check_calls(worker, main, &["f(true)", "f(false)"]);

    println!(
        "original-imported-selector-authenticated worker={:?} observed={:?} classified={:?} main={:?} main-route={:?}",
        physical(worker),
        worker.route,
        actual.by_id[&physical(worker)],
        physical(main),
        main.route
    );
    for authored in [prefix, worker, selector, main] {
        assert_eq!(authored.route, ProjectRoute::Refine);
        assert_eq!(actual.by_id[&physical(authored)], Route::Refine);
    }
    // No omitted helper, unclassified generated emitter or remaining fallback.
    assert!(
        actual.by_id.values().all(|route| *route == Route::Refine),
        "original imported selector Project route incomplete: {:?}",
        actual.counts
    );
}

#[path = "frozen_project_routes/generated_initializer.rs"]
mod generated_initializer;

#[path = "frozen_project_routes/direct_factory.rs"]
mod direct_factory;

#[path = "frozen_project_routes/cross_origin.rs"]
mod cross_origin;
