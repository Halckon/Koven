//! Bounded actual-route diagnosis for the eight remaining original legal
//! Map/source and Rc presence consumers. No per-family source rewrite, native
//! replay, or retirement assertion. The historical physical oracle is reused.
use super::{Counts, SymbolKind, UnitSource, observe};
use crate::ssa::{
    lower_frontend_tests::map_result_tests::loop_owner_tests::unit_identity::{
        declaration_span, function_at, lower,
        source_contract::{SourceScenario, assert_source_product, source_functions},
    },
    model::Program,
    rc_nullable_while_bounded_tests::{
        memory_document::{assert_presence_product, original_memory_source},
        presence_cases,
    },
};
use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind},
};

fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

fn map_literal(test: &str) -> String {
    include_str!("../../lower_frontend_map_continue_source_tests.rs")
        .split_once(test)
        .expect("original exact test")
        .1
        .split_once("check(\n        \"")
        .expect("original raw source literal")
        .1
        .split_once("\",\n")
        .expect("original literal terminator")
        .0
        .replace("\\\"", "\"")
}

fn panic_message(error: Box<dyn Any + Send>) -> String {
    if let Some(text) = error.downcast_ref::<String>() {
        text.clone()
    } else if let Some(text) = error.downcast_ref::<&str>() {
        (*text).to_owned()
    } else {
        "non-string assertion failure".to_owned()
    }
}

fn report_routes(
    case: &str,
    unit: &UnitSource,
    program: &Program,
    functions: &[&str],
    routes: &Counts,
) -> bool {
    let mut refined = true;
    for &name in functions {
        let span = declaration_span(unit, name);
        let actor = function_at(program, span);
        let key = (actor.name.clone(), span.start(), span.end());
        let completed = routes
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
            .collect::<Vec<_>>();
        println!(
            "old-positive-raw {case} {name} source={span:?} actual={key:?} routes={completed:?}"
        );
        match completed.as_slice() {
            ["refine"] => {}
            ["compatibility"] => refined = false,
            _ => panic!("{case}/{name}: no unique recognized actual route: {completed:?}"),
        }
    }
    refined
}

fn report_failed_actual_product(case: &str, unit: &UnitSource, program: &Program) {
    use crate::ssa::model::Origin;

    println!("BEGIN old-positive-raw {case} failed actual SSA/CFG");
    println!("{}", crate::ssa::render::render_program(program));
    println!("actual module/entity/type tables: {:#?}", program.modules);
    for function in program.modules.iter().flat_map(|module| &module.functions) {
        println!(
            "actual function {} origin={:?}",
            function.name, function.origin
        );
        for instruction in &function.instructions {
            if let Origin::Source(span) = instruction.origin {
                println!(
                    "actual instruction {:?} origin={span:?} source={:?}",
                    instruction.id,
                    unit.sources().slice(span)
                );
            }
        }
        for block in &function.blocks {
            if let Some(terminator) = &block.terminator
                && let Origin::Source(span) = terminator.origin
            {
                println!(
                    "actual terminator {:?} origin={span:?} source={:?}",
                    block.id,
                    unit.sources().slice(span)
                );
            }
        }
    }
    println!(
        "actual FE iteration plans: {:#?}",
        unit.ownership().iterations()
    );
    println!("actual FE drop facts: {:#?}", unit.ownership().drops());
    println!("END old-positive-raw {case} failed actual SSA/CFG");
}

fn diagnose(
    case: &str,
    lower_once: impl FnOnce() -> (UnitSource, Program, crate::ssa::model::FunctionId),
    inspect: impl FnOnce(&UnitSource, &mut Program, crate::ssa::model::FunctionId, &Counts) -> bool,
    llvm_on_physical_failure: bool,
    failures: &mut Vec<String>,
) {
    // Catch within the existing observation scope, so its TLS always
    // returns (including partial routes) and the next exact source can run.
    let (lowered, routes) = observe(|| catch_unwind(AssertUnwindSafe(lower_once)));
    let (unit, mut program, entry) = match lowered {
        Ok(actual) => actual,
        Err(error) => {
            let detail = panic_message(error);
            println!(
                "old-positive-raw {case} FAIL admission/lowering/verification: {detail}; partial={routes:?}"
            );
            failures.push(format!("{case}: admission/lowering/verification: {detail}"));
            return;
        }
    };
    match catch_unwind(AssertUnwindSafe(|| {
        inspect(&unit, &mut program, entry, &routes)
    })) {
        Ok(true) => println!(
            "old-positive-raw {case} PASS strict Refine route and original physical contract"
        ),
        Ok(false) => println!(
            "old-positive-raw {case} OBSERVED verified Compatibility and original physical contract"
        ),
        Err(error) => {
            let detail = panic_message(error);
            println!(
                "old-positive-raw {case} FAIL route/original physical oracle: {detail}; completed={routes:?}"
            );
            failures.push(format!("{case}: route/original physical oracle: {detail}"));
            report_failed_actual_product(case, &unit, &program);
            // Map's existing lower helper already verified LLVM; Rc's
            // historical physical oracle can fail before reaching that gate.
            // Verify the same emitted program once, without changing FAIL.
            if llvm_on_physical_failure {
                match crate::llvm::render_verified_program(&program) {
                    Ok(ir) => println!(
                        "old-positive-raw {case} LLVM verified despite physical failure: {} bytes",
                        ir.len()
                    ),
                    Err(error) => {
                        println!("old-positive-raw {case} LLVM FAIL: {error:?}");
                        failures.push(format!("{case}: LLVM: {error:?}"));
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "four exact RAW Map/source Unit route and physical diagnostics"]
fn original_raw_map_continue_source_actual_routes_and_physical_contract() {
    let cases = [
        (
            "NamedAfterUse",
            map_literal("fn map_continue_source_owned_after_use_without_map_now_lowers()"),
            SourceScenario::NamedAfterUse,
            109,
            0x505756d5b18e7774,
        ),
        (
            "NamedLoopExit",
            map_literal("fn map_continue_source_owned_without_after_use_with_map_now_lowers()"),
            SourceScenario::NamedLoopExit,
            220,
            0xf415d263924c04ef,
        ),
        (
            "Temporary",
            map_literal("fn map_continue_source_temporary_with_map_lowers()"),
            SourceScenario::Temporary,
            203,
            0xba973b1075087096,
        ),
        (
            "Providers",
            include_str!(
                "../../../../tests/fixtures/map-conditional-continue-0311/providers-cleanup.ko"
            )
            .to_owned(),
            SourceScenario::Providers,
            2605,
            0x2963adfea219092a,
        ),
    ];
    let mut failures = Vec::new();
    let mut actors = 0;
    for (case, text, scenario, bytes, identity) in cases {
        assert_eq!(text.len(), bytes);
        assert_eq!(fingerprint(&text), identity);
        let functions = source_functions(scenario);
        actors += functions.len();
        diagnose(
            case,
            || lower(&text, functions),
            |unit, program, _, routes| {
                assert_eq!(
                    unit.sources().source_text(unit.parsed().source_id()),
                    Ok(text.as_str())
                );
                let refined = report_routes(case, unit, program, functions, routes);
                assert_source_product(unit, program, scenario, refined);
                refined
            },
            false,
            &mut failures,
        );
    }
    assert_eq!(
        actors, 10,
        "fixed authored Map actor denominator, not pass count"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "four exact original MemoryDocument Rc presence route and physical diagnostics"]
fn original_raw_nullable_presence_actual_routes_and_physical_contract() {
    let identities = [
        ("normal-presence", 654, 0x0f7838f0ff981bf0),
        ("break-presence", 607, 0x4ca30a1ddeb0bf14),
        ("continue-presence", 681, 0xd612961e49612a89),
        ("return-presence", 617, 0xc358c294d1eecd5a),
    ];
    let mut failures = Vec::new();
    for ((case, text, _), (label, bytes, identity)) in presence_cases().into_iter().zip(identities)
    {
        assert_eq!(case, label);
        assert_eq!(text.len(), bytes);
        assert_eq!(fingerprint(text), identity);
        diagnose(
            case,
            || {
                let unit = original_memory_source(case, text);
                let (program, entry) = unit
                    .lower_entry(unit.declaration("entry", SymbolKind::Function))
                    .unwrap_or_else(|error| panic!("{case}: actual ordinary lowering: {error:?}"));
                crate::ssa::verify::verify_program(&program).expect("actual ordinary SSA verifies");
                (unit, program, entry)
            },
            |unit, program, entry, routes| {
                let refined = report_routes(
                    case,
                    unit,
                    program,
                    &["inspect", "readResult", "entry"],
                    routes,
                );
                assert_presence_product(unit, program, entry, case);
                refined
            },
            true,
            &mut failures,
        );
    }
    assert_eq!(presence_cases().len(), 4);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
