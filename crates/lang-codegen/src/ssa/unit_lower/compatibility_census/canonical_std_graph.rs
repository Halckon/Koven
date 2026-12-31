//! Test-only canonical standard-source graph for the previously unobserved originals.
//! This mirrors the non-colliding CLI source graph, not a public driver entry or a
//! new Project bridge. No native execution, forced route or new observer.
mod mbc01_map_receiver;
mod net_guard_gate;
mod p0_conditional_ordinary;
mod r01_same_root_residual;
mod rcb_generic_own;
#[cfg(feature = "loan-observation-test-support")]
mod row03_private_generation;
mod v1_constructor_chain;
use super::{Counts, generated_routes, observe};
use crate::{
    llvm::{entry::NativeEntryPlan, render_verified_program_with_entry_plan},
    native::{
        NativeObjectError, ResourceEntry, const_owned_unit_process_program,
        owned_unit_process_program, prepared_resource_unit_program,
    },
    ssa::{
        model::{Function, Operation, Program},
        verify::verify_program,
    },
};
use lang_frontend::{
    analysis::{
        DISPLAY_PATH, UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names,
        append_builtin_display,
    },
    name_resolution::{NameEnvironment, SymbolKind},
    ownership_checking::{
        check_compilation_unit_constant_ownership, const_owned_compilation_unit_view,
        owned_compilation_unit_view,
    },
    source::{SourceId, SourceMap},
    type_checking::{
        TypeEnvironment, check_compilation_unit_types, complete_compilation_unit_types,
        standard_environments,
    },
};
use std::collections::{BTreeMap, BTreeSet, HashSet};

mod r03_driver_physical;
mod r03_r04_drivers;
mod r04_driver_physical;
mod rcb_result_choice;
mod text_forward_gate;
mod trim_gate;
#[cfg(feature = "loan-observation-test-support")]
mod v1_result_join;
#[cfg(feature = "loan-observation-test-support")]
mod v1_string_terminal;
#[cfg(feature = "loan-observation-test-support")]
mod v1_terminal_loop_when;

// Original cases which had no route in the single-document census. Public CLI
// correctness has a separate oracle; these are only source-graph observations.
const LEGAL: [&str; 31] = [
    "probes/p16_result_q.ko",
    "probes/p16b_result_string.ko",
    "probes/p27_thread.ko",
    "probes/p37_is_generic_case.ko",
    "probes/s01_result_builtin.ko",
    "probes/s02_pair_builtin.ko",
    "probes/s03_to_pair.ko",
    "probes/y01_import_take_for_sum.ko",
    "probes/y03_method_take_for.ko",
    "probes/y04_take_for_println.ko",
    "probes/y05_take_borrow_val_call.ko",
    "probes/y06_take_borrow_val_for.ko",
    "probes/z06_text_lines_split.ko",
    "probes/z07_io_path_join.ko",
    "probes/z10_main_result_ok.ko",
    "probes/z12_stderr_write.ko",
    "probes/z13_math_basics.ko",
    "probes/z31_text_search_trim.ko",
    "probes/z32_build_string.ko",
    "probes/z41_std_error_display.ko",
    "probes/z42_net_listener_loopback.ko",
    "probes/z43_when_resource_custody.ko",
    "probes/z44_net_borrowed_addr_before_close.ko",
    "programs/config_parse/main.ko",
    "programs/enum_resource_custody/main.ko",
    "programs/expr_eval/main.ko",
    "programs/net_listener_lifecycle/main.ko",
    "programs/text_log_summary/main.ko",
    "programs/text_pipeline_v2/main.ko",
    "programs/varint_codec/main.ko",
    "programs/worker_pipeline/main.ko",
];
const NEGATIVE: &str = "probes/z05_neg_redeclare_result.ko";
macro_rules! asset {
    ($p:literal) => {
        (
            $p,
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../lang-std/", $p)),
        )
    };
}
// The current CLI appends Display after text, followed by the remaining
// canonical assets. Include exactly the real shared files, not fixture copies.
const STANDARD: [(&str, &str); 19] = [
    asset!("koven/algorithms/ranges.ko"),
    asset!("koven/core/result.ko"),
    asset!("koven/text/text.ko"),
    asset!("koven/core/display.ko"),
    asset!("koven/io/path.ko"),
    asset!("koven/core/pair.ko"),
    asset!("koven/io/stdout.ko"),
    asset!("koven/io/stderr.ko"),
    asset!("koven/math/math.ko"),
    asset!("koven/concurrent/concurrent.ko"),
    asset!("koven/io/file.ko"),
    asset!("koven/net/net.ko"),
    asset!("koven/system/system.ko"),
    asset!("koven/algorithms/transforms.ko"),
    asset!("koven/algorithms/iteration.ko"),
    asset!("koven/time/time.ko"),
    asset!("koven/builtin/members.ko"),
    asset!("koven/math/big.ko"),
    asset!("koven/system/environment.ko"),
];
// 按需源：只在用户源引用时加载，include_big 为假时两者都不登记。
const ON_DEMAND: [&str; 2] = ["koven/math/big.ko", "koven/system/environment.ko"];

pub(in crate::ssa) fn register_standard(
    sources: &mut SourceMap,
    descriptors: &mut Vec<UnitSourceDescriptor>,
    names: &mut NameEnvironment,
    types: &mut TypeEnvironment,
) {
    assert_eq!(descriptors.len(), 1);
    register_standard_roster(sources, descriptors, names, types, true);
}

// The original CF-X03 input has exactly two real user roots and does not
// import arbitrary-precision numbers. Reuse the canonical actual source
// registration and grants, with exactly the 17 ordinary standard inputs.
pub(in crate::ssa) fn register_standard_for_factory_pair(
    sources: &mut SourceMap,
    descriptors: &mut Vec<UnitSourceDescriptor>,
    names: &mut NameEnvironment,
    types: &mut TypeEnvironment,
) {
    assert_eq!(descriptors.len(), 2);
    register_standard_roster(sources, descriptors, names, types, false);
}

fn register_standard_roster(
    sources: &mut SourceMap,
    descriptors: &mut Vec<UnitSourceDescriptor>,
    names: &mut NameEnvironment,
    types: &mut TypeEnvironment,
    include_big: bool,
) {
    let user_count = descriptors.len();
    for user in descriptors.iter() {
        assert_ne!(user.root_identity(), Some("koven-std"));
        assert!(
            !STANDARD
                .iter()
                .any(|(path, _)| user.logical_path() == Some(*path))
        );
    }
    for (ordinal, (path, text)) in STANDARD
        .into_iter()
        .filter(|(path, _)| include_big || !ON_DEMAND.contains(path))
        .enumerate()
    {
        let id = if path == DISPLAY_PATH {
            // The same frontend helper provides the canonical embedded identity.
            append_builtin_display(sources, descriptors, names, "koven-std").unwrap();
            descriptors.last().unwrap().source_id()
        } else {
            let id = sources
                .add_source(format!("koven-std/{path}"), text)
                .unwrap();
            // Mirror only the current CLI host grants for these known canonical assets.
            match path {
                "koven/algorithms/ranges.ko" => {
                    types.authorize_range_source(sources, id).unwrap();
                    types.authorize_range_extension_source(sources, id).unwrap();
                }
                "koven/core/result.ko" => names.authorize_builtin_source(sources, id).unwrap(),
                "koven/text/text.ko" | "koven/builtin/members.ko" => {
                    types.authorize_text_source(sources, id).unwrap();
                }
                "koven/io/path.ko" => {
                    names.authorize_path_text_source(sources, id).unwrap();
                    types.authorize_text_source(sources, id).unwrap();
                }
                "koven/core/pair.ko" => names.authorize_pair_source(sources, id).unwrap(),
                "koven/io/stdout.ko" => {
                    names.authorize_stdout_source(sources, id).unwrap();
                    types.authorize_stdout_source(sources, id).unwrap();
                }
                "koven/io/stderr.ko" => {
                    names.authorize_stderr_source(sources, id).unwrap();
                    types.authorize_stderr_source(sources, id).unwrap();
                }
                "koven/math/math.ko" => {
                    types.authorize_math_source(sources, id).unwrap();
                    types.authorize_range_extension_source(sources, id).unwrap();
                }
                "koven/concurrent/concurrent.ko" => {
                    names.authorize_concurrent_source(sources, id).unwrap();
                    types.authorize_concurrent_source(sources, id).unwrap();
                }
                "koven/io/file.ko" => {
                    types.authorize_text_source(sources, id).unwrap();
                    types.authorize_file_source(sources, id).unwrap();
                    names.authorize_file_handle_source(sources, id).unwrap();
                }
                "koven/net/net.ko" => {
                    names.authorize_net_source(sources, id).unwrap();
                    types.authorize_net_source(sources, id).unwrap();
                    types.authorize_text_source(sources, id).unwrap();
                }
                "koven/system/system.ko" => types.authorize_system_source(sources, id).unwrap(),
                "koven/algorithms/transforms.ko" | "koven/algorithms/iteration.ko" => {
                    types.authorize_range_extension_source(sources, id).unwrap();
                }
                "koven/time/time.ko" => {
                    types.authorize_time_source(sources, id).unwrap();
                    types.authorize_range_extension_source(sources, id).unwrap();
                }
                "koven/math/big.ko" => types.authorize_big_number_source(sources, id).unwrap(),
                "koven/system/environment.ko" => {
                    types.authorize_text_source(sources, id).unwrap();
                    types.authorize_environment_source(sources, id).unwrap();
                }
                _ => panic!("unexpected canonical standard asset {path}"),
            }
            descriptors.push(UnitSourceDescriptor::new("koven-std", path, id));
            id
        };
        let descriptor = &descriptors[ordinal + user_count];
        assert_eq!(descriptor.source_id(), id);
        assert_eq!(descriptor.root_identity(), Some("koven-std"));
        assert_eq!(descriptor.logical_path(), Some(path));
        assert_eq!(sources.source_text(id), Ok(text));
    }
    assert_eq!(
        descriptors.len(),
        STANDARD.len() + user_count - 2 * usize::from(!include_big)
    );
    assert_eq!(
        descriptors
            .iter()
            .map(UnitSourceDescriptor::source_id)
            .collect::<HashSet<_>>()
            .len(),
        descriptors.len()
    );
}

// A stable non-cryptographic content fingerprint, independently recomputed
// from registered bytes. The actual text equality checks are authoritative.
pub(super) fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}

#[test]
#[ignore = "selected original canonical std-graph route census (SSA and LLVM only)"]
fn census_unobserved_originals_canonical_std_graph() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    assert_eq!(LEGAL.iter().collect::<BTreeSet<_>>().len(), LEGAL.len());
    assert!(!LEGAL.contains(&NEGATIVE));
    let mut totals = BTreeMap::new();
    let mut outcomes = BTreeMap::new();
    for relative in LEGAL.into_iter().chain([NEGATIVE]) {
        let file = corpus.join(relative);
        let original = std::fs::read_to_string(&file).unwrap();
        let single_path = file.file_name().unwrap().to_str().unwrap();
        let project = format!("package app\n{original}");
        for (layout, root, path, text) in [
            (
                "single-like graph",
                "single",
                single_path,
                original.as_str(),
            ),
            (
                "Project-like source/graph",
                "src",
                "app/main.ko",
                project.as_str(),
            ),
        ] {
            let result = observe_case(
                relative,
                layout,
                root,
                path,
                text,
                ObserveOptions {
                    negative: relative == NEGATIVE,
                    require_net_guards: false,
                    strict_text_forwarding: false,
                },
            );
            *totals.entry((layout, result)).or_insert(0) += 1;
            assert!(
                outcomes.insert((layout, relative), result).is_none(),
                "duplicate canonical graph case {layout} {relative}"
            );
        }
    }
    println!("canonical-graph totals={totals:?}");
    // Retain the complete census and all phase-specific case logs even when
    // a legal case failed. Counting observations alone is not acceptance.
    let failures = outcomes
        .iter()
        .filter_map(|(&(layout, relative), &actual)| {
            let expected = if relative == NEGATIVE {
                "negative-confirmed"
            } else {
                "ssa-llvm-verified"
            };
            (actual != expected).then_some((layout, relative, actual, expected))
        })
        .collect::<Vec<_>>();
    assert!(
        failures.is_empty(),
        "canonical graph failures (layout, case, actual phase, expected): {failures:#?}"
    );
    assert_eq!(outcomes.len(), 64);
    assert_eq!(totals.values().sum::<usize>(), 64);
    assert_eq!(
        totals.get(&("single-like graph", "ssa-llvm-verified")),
        Some(&LEGAL.len())
    );
    assert_eq!(
        totals.get(&("Project-like source/graph", "ssa-llvm-verified")),
        Some(&LEGAL.len())
    );
    assert_eq!(
        totals.get(&("single-like graph", "negative-confirmed")),
        Some(&1)
    );
    assert_eq!(
        totals.get(&("Project-like source/graph", "negative-confirmed")),
        Some(&1)
    );
}

struct ObserveOptions {
    negative: bool,
    require_net_guards: bool,
    strict_text_forwarding: bool,
}

fn observe_case(
    relative: &str,
    layout: &str,
    root: &str,
    path: &str,
    text: &str,
    options: ObserveOptions,
) -> &'static str {
    let ObserveOptions {
        negative,
        require_net_guards,
        strict_text_forwarding,
    } = options;
    let mut sources = SourceMap::new();
    let user = sources.add_source(path, text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root, path, user)];
    let (mut names, mut types) = standard_environments();
    register_standard(&mut sources, &mut descriptors, &mut names, &mut types);
    assert_eq!(sources.source_text(user), Ok(text));
    let registry: Vec<_> = descriptors
        .iter()
        .map(|d| (d.source_id(), d.logical_path().unwrap().to_owned()))
        .collect();
    for (ordinal, d) in descriptors.iter().enumerate() {
        let actual = sources.source_text(d.source_id()).unwrap();
        println!(
            "graph-source\t{relative}\t{layout}\t{ordinal}\t{:?}\t{:?}\t{:?}\t{}\tfnv1a64={:016x}",
            d.source_id(),
            d.root_identity(),
            d.logical_path(),
            actual.len(),
            fingerprint(actual)
        );
    }
    let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
    if !snapshot.names().diagnostics().is_empty() {
        let diagnostics = snapshot.names().diagnostics();
        println!("graph-case\t{relative}\t{layout}\tnames-rejected\t{diagnostics:?}");
        if negative {
            assert!(diagnostics.iter().any(|d| {
                d.code().to_string() == "L0150" && d.primary_span().source_id() == user
            }));
            return "negative-confirmed";
        }
        return "names-rejected";
    }
    assert!(
        !negative,
        "builtin Result redeclaration must reject before lowering"
    );
    let sources = snapshot.sources();
    let names = snapshot.validated_names().unwrap();
    let inputs = snapshot.inputs();
    let raw = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
    if !raw.diagnostics().is_empty() {
        println!(
            "graph-case\t{relative}\t{layout}\ttypes-rejected\t{:?}",
            raw.diagnostics()
        );
        return "types-rejected";
    }
    if let Err(error) = complete_compilation_unit_types(sources, &inputs, names, &types, &raw) {
        println!("graph-case\t{relative}\t{layout}\tfinal-type-rejected\t{error:?}");
        return "final-type-rejected";
    }
    let entries: Vec<_> = names
        .names()
        .index()
        .declarations()
        .iter()
        .filter(|d| {
            d.name() == "main"
                && d.kind() == SymbolKind::Function
                && d.name_span().source_id() == user
        })
        .collect();
    let [entry] = entries.as_slice() else {
        println!("graph-case\t{relative}\t{layout}\tno-unique-user-main");
        return "no-unique-user-main";
    };
    let entry = entry.id();
    let admission = analyze_basic_unit_ownership(sources, &inputs, names, &types, raw)
        .unwrap()
        .into_result();
    let (admission_kind, lowered, completed, generated): (
        _,
        Result<(Program, NativeEntryPlan), NativeObjectError>,
        _,
        _,
    ) = match admission {
        Ok((typed, owned)) => {
            if !owned.diagnostics().is_empty() {
                println!(
                    "graph-case\t{relative}\t{layout}\townership-rejected\t{:?}",
                    owned.diagnostics()
                );
                return "ownership-rejected";
            }
            match owned.validate() {
                Ok(owned) => {
                    let view = owned_compilation_unit_view(
                        sources, &inputs, names, &types, &typed, &owned,
                    )
                    .unwrap();
                    let ((result, completed), generated) = generated_routes::observe(|| {
                        observe(|| owned_unit_process_program(&view, entry.into()))
                    });
                    ("basic", result, completed, generated)
                }
                Err(owned) => {
                    println!(
                        "graph-admission\t{relative}\t{layout}\tprepared-requested\t{:?}",
                        owned.deferred()
                    );
                    let ((result, completed), generated) = generated_routes::observe(|| {
                        observe(|| {
                            prepared_resource_unit_program(
                                sources,
                                &inputs,
                                names,
                                &types,
                                &typed,
                                &owned,
                                ResourceEntry::Process(entry.into()),
                            )
                        })
                    });
                    ("prepared-resource", result, completed, generated)
                }
            }
        }
        Err(typed) => {
            let Ok(typed) = typed.validate_constants() else {
                println!("graph-case\t{relative}\t{layout}\tconstant-admission-rejected");
                return "constant-admission-rejected";
            };
            let owned =
                check_compilation_unit_constant_ownership(sources, &inputs, names, &types, &typed)
                    .unwrap();
            if !owned.ownership().diagnostics().is_empty() {
                println!(
                    "graph-case\t{relative}\t{layout}\tconstant-ownership-rejected\t{:?}",
                    owned.ownership().diagnostics()
                );
                return "constant-ownership-rejected";
            }
            let owned = match owned.validate() {
                Ok(owned) => owned,
                Err(owned) => {
                    println!(
                        "graph-case\t{relative}\t{layout}\tconstant-ownership-deferred\t{:?}",
                        owned.ownership().deferred()
                    );
                    return "constant-ownership-deferred";
                }
            };
            let view =
                const_owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned)
                    .unwrap();
            let ((result, completed), generated) = generated_routes::observe(|| {
                observe(|| const_owned_unit_process_program(&view, entry.into()))
            });
            ("constant", result, completed, generated)
        }
    };
    let (program, plan) = match lowered {
        Ok(result) => result,
        Err(error) => {
            println!(
                "graph-case\t{relative}\t{layout}\t{admission_kind}\tlowering-rejected\t{error:?}\tpartial={completed:?}"
            );
            return "lowering-rejected";
        }
    };
    if let Err(error) = verify_program(&program) {
        println!(
            "graph-case\t{relative}\t{layout}\t{admission_kind}\tssa-invalid\t{error:?}\tpartial={completed:?}"
        );
        return "ssa-invalid";
    }
    if let Err(error) = render_verified_program_with_entry_plan(&program, plan) {
        println!(
            "graph-case\t{relative}\t{layout}\t{admission_kind}\tllvm-rejected\t{error:?}\tpartial={completed:?}"
        );
        return "llvm-rejected";
    }
    let function = program
        .module(plan.function().module())
        .unwrap()
        .function(plan.function())
        .unwrap();
    assert_eq!(function.origin.span().source_id(), user);
    report_routes(
        relative,
        layout,
        &program,
        &registry,
        &completed,
        snapshot.parsed_files(),
        &generated,
    );
    crate::ssa::refine::route_gate_trace::verify(|asset, start, end| {
        let [(source, _)] = registry
            .iter()
            .filter(|(_, path)| path == asset)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual canonical source {asset}");
        };
        let [function] = program
            .modules
            .iter()
            .flat_map(|module| &module.functions)
            .filter(|f| {
                let span = f.origin.span();
                span.source_id() == *source && span.start() == start && span.end() == end
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual canonical callable {asset}:{start}..{end}");
        };
        let span = function.origin.span();
        let identity = key(function);
        assert_eq!(
            program
                .modules
                .iter()
                .flat_map(|module| &module.functions)
                .filter(|f| key(f) == identity)
                .count(),
            1
        );
        let routes: Vec<_> = completed
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&identity).then_some(route))
            .collect();
        let [route] = routes.as_slice() else {
            panic!("one actual completed ordinary route for {identity:?}");
        };
        (span, *route)
    });
    if require_net_guards {
        net_guard_gate::assert_net_guard_routes(sources, &program, &registry, &completed);
    }
    if strict_text_forwarding {
        let text_id = registry
            .iter()
            .find(|(_, path)| path == "koven/text/text.ko")
            .unwrap()
            .0;
        let file = snapshot
            .parsed_files()
            .iter()
            .find(|file| file.source_id() == text_id)
            .unwrap();
        let span = |name| {
            let [declaration] = names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|d| {
                    d.kind() == SymbolKind::Function
                        && d.name() == name
                        && d.name_span().source_id() == text_id
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact canonical declaration {name}");
            };
            assert!(file.roots().contains(&declaration.root()));
            file.ast().items().get(declaration.root()).unwrap().span()
        };
        assert_text_forwarders(
            &program,
            &completed,
            sources,
            span("textIndexOf"),
            span("indexOfBytes"),
            span("contains"),
        );
    }
    println!("graph-case\t{relative}\t{layout}\t{admission_kind}\tssa-llvm-verified");
    "ssa-llvm-verified"
}

fn key(f: &Function) -> (String, usize, usize) {
    let span = f.origin.span();
    (f.name.clone(), span.start(), span.end())
}

fn report_routes(
    relative: &str,
    layout: &str,
    program: &Program,
    registry: &[(SourceId, String)],
    completed: &Counts,
    parsed: &[lang_frontend::parser::ParsedFile],
    generated: &[generated_routes::Completed],
) {
    let functions: Vec<_> = program.modules.iter().flat_map(|m| &m.functions).collect();
    let mut actual_counts = BTreeMap::new();
    for f in &functions {
        *actual_counts.entry(key(f)).or_insert(0) += 1;
    }
    let thunks: BTreeSet<_> = functions
        .iter()
        .flat_map(|f| &f.instructions)
        .filter_map(|i| match &i.operation {
            Operation::ClosureConstruct { thunk, .. } => Some(*thunk),
            _ => None,
        })
        .collect();
    let mut summary = BTreeMap::new();
    let mut unclassified_ids = BTreeSet::new();
    for f in functions {
        let identity = key(f);
        let matches: Vec<_> = completed
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&identity).then_some(route))
            .collect();
        // The existing observer has no source-id component. Never assign a route
        // from a name/span collision or multiple records; preserve the unknown.
        let route = match (actual_counts.get(&identity), matches.as_slice()) {
            (Some(1), [route]) => *route,
            _ => "unclassified",
        };
        if route == "unclassified" {
            assert!(unclassified_ids.insert(f.id()));
        }
        let id = f.origin.span().source_id();
        let source = registry
            .iter()
            .position(|(registered, _)| *registered == id);
        let partition = match source {
            Some(0) => "user",
            Some(_) => "standard",
            None => "unknown-source",
        };
        let asset = source.map(|i| registry[i].1.as_str());
        let thunk = thunks.contains(&f.id());
        *summary.entry((partition, route)).or_insert(0) += 1;
        println!(
            "graph-instance\t{relative}\t{layout}\t{partition}\t{asset:?}\t{route}\t{:?}\t{}\t{:?}\tactual-thunk-target={thunk}",
            f.id(),
            f.name,
            f.origin
        );
    }
    println!("graph-route-summary\t{relative}\t{layout}\t{summary:?}");
    super::instance_links::report(
        relative,
        layout,
        program,
        parsed,
        &unclassified_ids,
        generated,
    );
}

// This single targeted selector retains the originals and full canonical
// graph. It does not pretend to execute native programs or a CLI Project.
#[test]
fn canonical_text_forwarders_reborrow_exact_incoming_loans_and_refine() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    for relative in [
        "probes/z31_text_search_trim.ko",
        "programs/text_pipeline_v2/main.ko",
    ] {
        let file = corpus.join(relative);
        let original = std::fs::read_to_string(&file).unwrap();
        let single_path = file.file_name().unwrap().to_str().unwrap();
        let project = format!("package app\n{original}");
        for (layout, root, path, text) in [
            (
                "single-like graph",
                "single",
                single_path,
                original.as_str(),
            ),
            (
                "Project-like source/graph",
                "src",
                "app/main.ko",
                project.as_str(),
            ),
        ] {
            assert_eq!(
                observe_case(
                    relative,
                    layout,
                    root,
                    path,
                    text,
                    ObserveOptions {
                        negative: false,
                        require_net_guards: false,
                        strict_text_forwarding: true,
                    },
                ),
                "ssa-llvm-verified"
            );
        }
    }

    // Each source use has its own checked Shared call-loan fact; both may
    // forward the same incoming Shared loan without starting or ending it.
    let other = r#"fun worker(a: String, b: String): Int = 1
fun forward(a: String, b: String): Int = worker(a, a)
fun main(): Unit { if (forward("a", "b") == 1) { println("other") } }
"#;
    for analyze in [
        super::UnitSource::analyze,
        super::UnitSource::analyze_rooted,
    ] {
        let unit = analyze("ordinary_other.ko", other).unwrap();
        unit.assert_frontend_clean();
        let main = unit.declaration("main", SymbolKind::Function);
        let forward = unit.declaration("forward", SymbolKind::Function);
        let (lowered, routes) = observe(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let origin = crate::ssa::model::Origin::Source(unit.declaration_span(forward));
        let module = program.module(entry.module()).unwrap();
        let [function] = module
            .functions
            .iter()
            .filter(|f| f.origin == origin)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one ordinary neighbor");
        };
        let key = key(function);
        let actual: Vec<_> = routes
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
            .collect();
        assert_eq!(actual, ["refine"]);
        let worker_span = unit.declaration_span(unit.declaration("worker", SymbolKind::Function));
        let [worker] = module
            .functions
            .iter()
            .filter(|f| f.origin == crate::ssa::model::Origin::Source(worker_span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact ordinary worker");
        };
        assert_same_root_forwarding(module, function, worker, other);
    }
}

fn assert_same_root_forwarding(
    module: &crate::ssa::model::Module,
    f: &Function,
    worker: &Function,
    source: &str,
) {
    use crate::ssa::model::{EntityId, EntityType, LoanKind, SsaTypeKind, TerminatorKind};
    let [block] = f.blocks.as_slice() else {
        panic!("ordinary forwarding is straight-line");
    };
    let [EntityId::Loan(a), EntityId::Loan(b)] = block.parameters.as_slice() else {
        panic!("two actual Shared formals");
    };
    assert_ne!(a, b);
    for formal in &block.parameters {
        assert!(matches!(f.entity(*formal).unwrap().ty,
            EntityType::Loan { kind: LoanKind::Shared, target }
                if module.type_kind(target) == Some(&SsaTypeKind::StringOwner)));
    }
    let [call] = f
        .instructions
        .iter()
        .filter(|row| matches!(row.operation, Operation::DirectCall { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact single actual direct call");
    };
    let Operation::DirectCall {
        callee,
        receiver: None,
        arguments,
        ..
    } = &call.operation
    else {
        panic!("no receiver");
    };
    assert_eq!(*callee, worker.id());
    assert_eq!(
        arguments.as_slice(),
        [EntityId::Loan(*a), EntityId::Loan(*a)]
    );
    let call_span = call.origin.span();
    assert_eq!(call_span.source_id(), f.origin.span().source_id());
    assert_eq!(
        source.get(call_span.start()..call_span.end()),
        Some("worker(a, a)")
    );
    let [EntityId::Value(result)] = call.results.as_slice() else {
        panic!("actual scalar result");
    };
    assert!(!f.instructions.iter().any(|row| matches!(
        row.operation,
        Operation::BorrowBegin { .. }
            | Operation::SharedReborrow { .. }
            | Operation::BorrowEnd { .. }
            | Operation::Drop { .. }
            | Operation::StringClone { .. }
    )));
    let TerminatorKind::Return { values } = &block.terminator.as_ref().unwrap().kind else {
        panic!("actual return");
    };
    assert_eq!(values.as_slice(), [*result]);
}

fn assert_text_forwarders(
    program: &Program,
    routes: &Counts,
    sources: &SourceMap,
    worker_span: lang_frontend::source::Span,
    index_span: lang_frontend::source::Span,
    contains_span: lang_frontend::source::Span,
) {
    use crate::ssa::model::{
        ComparisonOperator, EntityId, EntityType, LoanKind, Origin, SsaTypeKind, TerminatorKind,
    };
    let [module] = program.modules.as_slice() else {
        panic!("one verified module");
    };
    let emitted = |span| {
        let [function] = module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact canonical source instance {span:?}");
        };
        let identity = key(function);
        let completed: Vec<_> = routes
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&identity).then_some(route))
            .collect();
        assert_eq!(completed, ["refine"], "{identity:?}");
        function
    };
    let worker = emitted(worker_span);
    for (span, compared) in [(index_span, false), (contains_span, true)] {
        let f = emitted(span);
        let [block] = f.blocks.as_slice() else {
            panic!("ordinary forwarding expression is straight-line");
        };
        let [EntityId::Loan(a), EntityId::Loan(b)] = block.parameters.as_slice() else {
            panic!("two actual Shared ABI inputs including the synthetic receiver");
        };
        assert_ne!(a, b);
        for formal in &block.parameters {
            assert!(matches!(f.entity(*formal).unwrap().ty,
                EntityType::Loan { kind: LoanKind::Shared, target }
                    if module.type_kind(target) == Some(&SsaTypeKind::StringOwner)));
        }
        let [call] = f
            .instructions
            .iter()
            .filter(|row| {
                matches!(row.operation,
            Operation::DirectCall { callee, .. } if callee == worker.id())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact direct call to same canonical helper");
        };
        assert_eq!(
            sources.slice(call.origin.span()),
            Ok("textIndexOf(this, needle)")
        );
        let Operation::DirectCall {
            receiver: None,
            arguments,
            ..
        } = &call.operation
        else {
            panic!("no nominal receiver or extra implicit call argument");
        };
        let [EntityId::Loan(first), EntityId::Loan(second)] = arguments.as_slice() else {
            panic!("two actual loan operands at the call");
        };
        let [EntityId::Value(value)] = call.results.as_slice() else {
            panic!("forwarded copyable scalar");
        };
        assert_ne!(first, second);
        let position = |id| {
            block
                .instructions
                .iter()
                .position(|row| *row == id)
                .unwrap()
        };
        // The ordinary MoveOnly Shared formal argument path lends its existing
        // entry loan directly. The checked FE call facts are not a separate
        // physical child lifetime: the call must not introduce or end loans.
        println!(
            "canonical-text-forward-actual span={span:?} entry={:?} call={:?} instructions={:?}",
            block.parameters, arguments, f.instructions
        );
        assert_eq!(
            [first, second],
            [a, b],
            "exact incoming loan identity and order"
        );
        assert!(!f.instructions.iter().any(|row| matches!(
            row.operation,
            Operation::BorrowBegin { .. }
                | Operation::SharedReborrow { .. }
                | Operation::BorrowEnd { .. }
                | Operation::Drop { .. }
                | Operation::StringClone { .. }
        )));
        let TerminatorKind::Return { values } = &block.terminator.as_ref().unwrap().kind else {
            panic!("ordinary scalar result");
        };
        if compared {
            let [compare] = f.instructions.iter().filter(|row| matches!(row.operation,
                Operation::Compare { operator: ComparisonOperator::NotEqual, left, .. } if left == *value))
                .collect::<Vec<_>>()[..] else {
                panic!("actual returned scalar is compared");
            };
            let [EntityId::Value(condition)] = compare.results.as_slice() else {
                panic!("actual Boolean comparison result");
            };
            assert_eq!(values.as_slice(), [*condition]);
            assert!(position(compare.id) > position(call.id));
            assert_eq!(
                sources.slice(compare.origin.span()),
                Ok("textIndexOf(this, needle) != -1")
            );
        } else {
            assert_eq!(values.as_slice(), [*value]);
        }
    }
}

mod discard_result;

mod br04_nested_projection;

mod brx02_plain_alias;
mod brx03a_initializer;
