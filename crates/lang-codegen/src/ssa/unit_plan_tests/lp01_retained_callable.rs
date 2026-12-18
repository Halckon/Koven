//! Check the real scoped mixed lowering and reject a same-typed wrong root.
use super::*;
use crate::ssa::{
    lowering_support::callable_instances::CallableKey,
    unit_plan::{MAX_UNIT_GENERIC_INSTANCES, plan_unit_instances_from_facts},
};
use lang_frontend::{
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, OwnershipDeferredReason,
        UnitCallableOrigin, UnitClosureCaptureSource, prepare_mixed_loop_cleanup,
    },
    parser::Expression,
    type_checking::{ParameterMode, UnitExpressionId, complete_compilation_unit_types},
};

// Exact same-generation observer source; the paired fixture changes only the argument root.
const CURRENT: &str = r#"class Guard(val label: String) { deinit() { println(this.label) } }
fun sink(own incoming: Guard): Unit { println("transfer") }
fun show(item: Guard): Unit { println("callback"); println(item.label) }
fun once(action: () -> Unit): Unit { val used = action() }
fun work(outside: Guard): Unit {
    var i = 0
    var take = false
    while (i < 4) {
        val item = Guard("drop ${i}")
        if (take) { sink(item) } else { once({ show(item) }) }
        take = !take
        i = i + 1
        if (i == 3) { println("jump"); continue }
        println("fallthrough")
    }
    println("done")
}
fun main(): Unit {
    val outside = Guard("outside")
    work(outside)
}
"#;

#[test]
fn lp01_retained_callback_lowers_only_at_its_sealed_mixed_entry() {
    let wrong_root = CURRENT.replace("once({ show(item) })", "once({ show(outside) })");
    for (text, capture_name) in [(CURRENT, "item"), (wrong_root.as_str(), "outside")] {
        let mut sources = SourceMap::new();
        let (source, parsed) = parsed(&mut sources, "lp01.ko", text);
        let inputs = [SourceUnitInput::new("root", "lp01.ko", source, &parsed)];
        let (name_env, type_env) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
            .unwrap()
            .validate()
            .unwrap();
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &type_env).unwrap();
        let receipt = complete_compilation_unit_types(&sources, &inputs, &names, &type_env, &raw)
            .unwrap()
            .to_owned_receipt();
        let typed = raw.validate().unwrap();
        let (owned, mixed) =
            prepare_mixed_loop_cleanup(&sources, &inputs, &names, &type_env, &typed, &receipt)
                .unwrap();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(
            owned
                .deferred()
                .iter()
                .any(|fact| { fact.reason() == OwnershipDeferredReason::ResourceLifetime })
        );
        assert_eq!(mixed.is_some(), capture_name == "item");

        let once = declaration(&names, "once");
        let work = declaration(&names, "work");
        let main = declaration(&names, "main");
        let mut calls = typed
            .types()
            .calls()
            .iter()
            .filter(|call| call.target() == UnitCallTarget::Declaration(once));
        let call = calls.next().expect("the real retained-arm call");
        assert!(calls.next().is_none());
        let [mapping] = call.arguments() else {
            panic!("one mapped Borrow argument");
        };
        assert_eq!(mapping.parameter_index(), 0);
        assert_eq!(mapping.argument_index(), 0);
        assert_eq!(mapping.mode(), ParameterMode::Borrow);
        assert!(!mapping.crosses_thread());
        assert!(call.receiver().is_none());
        let call = call.expression();
        let call_node = parsed.ast().expressions().get(call.expression()).unwrap();
        let Expression::Call { arguments, .. } = call_node.payload() else {
            panic!("the typed site must be an authored call");
        };
        let [argument] = arguments.as_slice() else {
            panic!("one authored argument");
        };
        let formation = UnitExpressionId::new(call.source_unit(), argument.value);
        assert!(matches!(
            parsed
                .ast()
                .expressions()
                .get(argument.value)
                .unwrap()
                .payload(),
            Expression::Lambda { .. }
        ));
        assert!(owned.call_site_was_entered(call));
        assert!(owned.call_argument_completed(formation));
        assert_eq!(owned.call_may_dispatch(call), Some(true));
        assert!(owned.lambda_was_entered(formation));
        assert_eq!(
            owned.callable_origin(formation).map(|raw| raw.origin()),
            Some(UnitCallableOrigin::Lambda(formation))
        );
        let mut captures = owned.captures_of(formation);
        let capture = captures.next().expect("the actual capture");
        assert!(captures.next().is_none());
        assert_eq!(capture.mode(), ClosureCaptureMode::Shared);
        assert_eq!(capture.effect(), ClosureCaptureEffect::Borrow);
        assert_eq!(capture.borrow_kind(), Some(LoanKind::Shared));
        let UnitClosureCaptureSource::Symbol(root) = capture.source() else {
            panic!("capture must be an actual source symbol");
        };
        assert_eq!(root.source_unit(), call.source_unit());
        let row = &names.names().source_units()[root.source_unit().index()]
            .resolution()
            .symbols()[root.symbol().index()];
        assert_eq!(row.name(), capture_name);

        // This is the same instance worklist used after mixed-loop intake, not
        // a lowering entry. Neither remove the marker nor supply a fake receipt.
        let plan = plan_unit_instances_from_facts(
            &[&parsed],
            &names,
            typed.types(),
            &owned,
            main,
            MAX_UNIT_GENERIC_INSTANCES,
        )
        .unwrap_or_else(|error| panic!("ordinary planning failed for {capture_name}: {error:?}"));
        let token = |declaration| {
            let mut matching = plan.iter().filter(|instance| {
                instance.key().target() == UnitCallableTarget::Declaration(declaration)
            });
            let instance = matching.next().expect("reachable source instance");
            assert!(matching.next().is_none());
            assert!(!instance.key().is_specialized());
            instance.source_token()
        };
        let caller = token(work);
        let consumer = token(once);
        let routes = plan.callable_plan();
        assert_eq!(
            routes.checked_registered_direct_source(work, caller, call, once),
            Some(consumer)
        );
        assert_eq!(
            routes.checked_registered_direct_source(main, token(main), call, once),
            None
        );
        let callable = routes
            .borrowed_argument(caller, formation)
            .expect("Borrow receives a view of the real lambda");
        assert_eq!(
            routes.callable(callable),
            Some(&CallableKey::Lambda {
                owner: caller,
                expression: formation
            })
        );
        assert_eq!(routes.borrowed_argument(consumer, formation), None);
        assert_eq!(routes.runtime_callback(caller, call), None);
        assert!(!owned.deferred().is_empty(), "planning is not admission");
        if let Some(proof) = &mixed {
            let lower = |entry| {
                crate::ssa::unit_lower::lower_prepared_mixed_loop_unit(
                    (&sources, &inputs),
                    &names,
                    &typed,
                    &owned,
                    &receipt,
                    proof,
                    entry,
                )
            };
            assert!(lower(once).is_err(), "entry must reach the actual loop");
            lower(main).expect("retained callback must lower on its original owner slot");
        }
    }
}

/// The original checked List provider stays absent from ordinary Unit facts;
/// only the exact companion body can consume it and finish mixed lowering.
/// The separate Project CLI test covers execution and same-source refusal.
#[test]
fn split_source_fold_companion_iteration_observation() {
    use lang_frontend::type_checking::SequentialContainerKind;

    let loop_text = include_str!(
        "../../../../lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/owner_transport/tests/lp01_retained_callback/same_generation.ko"
    )
    .replace("fun main(): Unit", "fun runLp(): Unit");
    let fold = r#"import koven.algorithms.fold
fun runFold(): Unit {
    var trace = 0
    val r = listOf(1, 2, 3).fold(0) { acc, x -> trace = trace * 10 + x; acc - x }
    println("${r} ${trace}")
}
fun main(): Unit {
    runLp()
    runFold()
}
"#;
    let transforms = include_str!("../../../../lang-std/koven/algorithms/transforms.ko");
    let ranges = include_str!("../../../../lang-std/koven/algorithms/ranges.ko");
    let mut sources = SourceMap::new();
    let (range_source, range_file) = parsed(&mut sources, "ranges.ko", ranges);
    let (fold_source, fold_file) = parsed(&mut sources, "transforms.ko", transforms);
    let (lp_source, lp_file) = parsed(&mut sources, "a_loop.ko", &loop_text);
    let (entry_source, entry_file) = parsed(&mut sources, "z_callback.ko", fold);
    let inputs = [
        SourceUnitInput::new(
            "std",
            "koven/algorithms/ranges.ko",
            range_source,
            &range_file,
        ),
        SourceUnitInput::new(
            "std",
            "koven/algorithms/transforms.ko",
            fold_source,
            &fold_file,
        ),
        SourceUnitInput::new("root", "a_loop.ko", lp_source, &lp_file),
        SourceUnitInput::new("root", "z_callback.ko", entry_source, &entry_file),
    ];
    let (env, mut types) = standard_environments();
    types
        .authorize_range_source(&sources, range_source)
        .unwrap();
    for source in [range_source, fold_source] {
        types
            .authorize_range_extension_source(&sources, source)
            .unwrap();
    }
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
        .unwrap()
        .validate()
        .unwrap();
    let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    let receipt = complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw)
        .unwrap()
        .to_owned_receipt();
    let typed = raw.validate().unwrap();
    let (owned, proof) =
        prepare_mixed_loop_cleanup(&sources, &inputs, &names, &types, &typed, &receipt).unwrap();
    let proof = proof.expect("original retained callback proof");
    let start = transforms.find("foldElements(source: List<T>").unwrap();
    let start =
        start + transforms[start..].find("element in source").unwrap() + "element in ".len();
    let span = fold_file
        .ast()
        .expressions()
        .iter()
        .find_map(|(_, node)| {
            let span = node.span();
            (span.start() as usize == start && sources.slice(span) == Ok("source")).then_some(span)
        })
        .expect("authored List Fold provider operand");
    let provider = typed
        .types()
        .sequential_iterations()
        .iter()
        .find(|row| {
            matches!(
                row.provider(),
                lang_frontend::type_checking::IterationProvider::Sequential(
                    SequentialContainerKind::List
                )
            ) && names.names().index().source_units()[row.source().source_unit().index()]
                .source_id()
                == fold_source
                && fold_file
                    .ast()
                    .expressions()
                    .get(row.source().expression())
                    .is_ok_and(|node| node.span() == span)
        })
        .expect("exact typed List Fold provider");
    assert!(
        owned.iteration(provider.statement()).is_none(),
        "ordinary view publishes no row for the provider"
    );
    let result = crate::ssa::unit_lower::lower_prepared_mixed_loop_unit(
        (&sources, &inputs),
        &names,
        &typed,
        &owned,
        &receipt,
        &proof,
        declaration(&names, "main"),
    );
    assert!(
        result.is_ok(),
        "the exact ordinary companion must use only its local Fold receipt: {:?}",
        result.err()
    );
}
