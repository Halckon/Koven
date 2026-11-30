//! Ordinary lexical String lifetime on independently consuming Return/exhaustion paths.
use crate::ssa::{
    model::{EntityId, Function, Instruction, Operation, TerminatorKind},
    unit_lower::lower_owned_unit_with_entry,
    unit_lower_test_support::parsed,
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        UnitDropPoint, UnitIterationExitKind, UnitPreflightFacts, UnitValueDeliveryKind,
        check_compilation_unit_ownership, owned_compilation_unit_view,
    },
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

#[test]
fn ordinary_guarded_return_keeps_distinct_early_and_exhaustion_moves() {
    const PROVIDER: &str = "fun view(source: String): borrow String from source = source";
    const APP: &str = r#"
fun sink(own payload: String): Unit {}
fun scan(items: List<Int>, stop: Boolean): Unit {
    val text = "kept".clone()
    for (_ in items) {
        block { borrow val local = view(text); println(local) }
        if (stop) { sink(text); return }
    }
    sink(text)
}
fun entry(): Unit { scan(listOf<Int>(), false); scan(listOf(1, 2), true) }
"#;
    const ENTRY: &str =
        "fun entry(): Unit { scan(listOf<Int>(), false); scan(listOf(1, 2), true) }";
    const NATIVE_ENTRY: &str = r#"
fun entry(): Unit {
    println("zero false")
    scan(listOf<Int>(), false)
    println("zero true")
    scan(listOf<Int>(), true)
    val rounds = listOf(11, 22)
    println("two true")
    scan(rounds, true)
    if (rounds[0] == 11) { println("caller first intact") }
    println("two false")
    scan(rounds, false)
    if (rounds[1] == 22) { println("caller second intact") }
}
"#;
    let (names_env, env) = standard_environments();
    for (rooted, premature, foreign) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (true, false, true),
    ] {
        let mut sources = SourceMap::new();
        let native = rooted && !premature && !foreign;
        let app_text = if premature {
            APP.replace("println(local)", "sink(text); println(local)")
        } else {
            APP.to_string()
        };
        let app_text = if native {
            app_text.replace(ENTRY, NATIVE_ENTRY)
        } else {
            app_text
        };
        let text = if rooted {
            format!("package q\nimport p.view\n{app_text}")
        } else {
            format!("{PROVIDER}\n{app_text}")
        };
        let (source, app) = parsed(&mut sources, "q/app.ko", &text);
        let (library_id, library) =
            parsed(&mut sources, "p/view.ko", &format!("package p\n{PROVIDER}"));
        let (bad, invalid) = parsed(
            &mut sources,
            "r/invalid.ko",
            r#"package r
fun consume(own value: String): Unit {}
fun invalid(): Unit { val value = "foreign".clone(); consume(value); println(value) }
"#,
        );
        let mut inputs = if rooted {
            vec![
                SourceUnitInput::new("root", "p/view.ko", library_id, &library),
                SourceUnitInput::new("root", "q/app.ko", source, &app),
            ]
        } else {
            vec![SourceUnitInput::memory_document(source, &app)]
        };
        if foreign {
            inputs.push(SourceUnitInput::new("root", "r/invalid.ko", bad, &invalid));
        }
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &env)
            .unwrap()
            .validate()
            .unwrap();
        let raw =
            check_compilation_unit_ownership(&sources, &inputs, &names, &env, &typed).unwrap();
        if premature || foreign {
            let (code, origin) = if foreign {
                ("L0131", bad)
            } else {
                ("L0164", source)
            };
            assert!(raw.diagnostics().iter().any(|d| d.code().to_string() == code
                && d.primary_span().source_id() == origin), "{:?}", raw.diagnostics());
            assert!(raw.fresh_list_body_borrows().is_empty());
            assert!(raw.validate().is_err());
            continue;
        }
        let declaration = |name| {
            index
                .declarations()
                .iter()
                .find(|d| d.name() == name)
                .unwrap()
        };
        let scan = declaration("scan");
        let sink = declaration("sink");
        let owned = raw
            .validate()
            .unwrap_or_else(|bad| panic!("{:?}", bad.diagnostics()));
        let checked = owned.ownership();
        let [binding] = checked.borrow_results().bindings() else {
            panic!("one actual fresh binding");
        };
        let plans = checked.fresh_list_body_borrows();
        let plan = plans.get(&binding.binding()).unwrap();
        let (jump, early, tail) = plan
            .fresh_local_borrow_terminal(binding.binding(), binding.initializer(), binding.origin())
            .unwrap();
        let span = |id: lang_frontend::type_checking::UnitExpressionId| {
            assert_eq!(id.source_unit(), scan.source_unit());
            app.ast().expressions().get(id.expression()).unwrap().span()
        };
        assert_eq!(sources.slice(span(jump)), Ok("return"));
        assert_eq!(sources.slice(span(early)), Ok("sink(text)"));
        assert_eq!(sources.slice(span(tail)), Ok("sink(text)"));
        assert!(
            span(early).start() < span(jump).start() && span(jump).start() < span(tail).start()
        );
        assert!(
            plan.exits()
                .iter()
                .any(|exit| exit.kind() == UnitIterationExitKind::Return(jump)
                    && exit.point() == UnitDropPoint::ControlTransfer(jump))
        );
        let owners = [early, tail].map(|sink| {
            let [delivery] = checked
                .value_deliveries()
                .iter()
                .filter(|d| d.call() == sink && d.kind() == UnitValueDeliveryKind::Move)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual Move at {sink:?}");
            };
            let place = delivery.place().unwrap();
            assert!(place.is_root());
            place.root()
        });
        assert_eq!(owners[0], owners[1]);

        let view =
            owned_compilation_unit_view(&sources, &inputs, &names, &env, &typed, &owned).unwrap();
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| {
            lower_owned_unit_with_entry(&view, declaration("entry").id())
        });
        let (program, entry) = lowered.expect("ordinary guarded terminal lowering");
        verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let module = program.module(entry.module()).unwrap();
        let declaration_span = |id| app.ast().items().get(id).unwrap().span();
        let body = module
            .functions
            .iter()
            .find(|f| f.origin.span() == declaration_span(scan.root()))
            .unwrap();
        assert!(routes.contains(&body.name));
        let actual_sinks = [early, tail].map(|site| {
            let [call] = body.instructions.iter().filter(|row| row.origin.span() == span(site)
                && matches!(row.operation, Operation::DirectCall { callee, .. }
                    if module.function(callee).unwrap().origin.span() == declaration_span(sink.root())))
                .collect::<Vec<_>>()[..] else { panic!("one actual sink route"); };
            let Operation::DirectCall { arguments, .. } = &call.operation else { unreachable!() };
            assert!(matches!(arguments.as_slice(), [EntityId::Value(_)]));
            call
        });
        assert!(prove_terminal_lanes(body, &sources, actual_sinks));
        if native {
            use crate::native_tests::boxed_enum_tests::{
                assert_success, run_counted_allocations_in_order,
            };
            // Zero-sized Lists don't allocate, but their original Strings do.
            // Both nonempty scans consume their Strings once, not the caller's List.
            assert_success(
                &run_counted_allocations_in_order(&llvm, &[0, 1, 3, 4, 2]),
                b"zero false\nzero true\ntwo true\nkept\ncaller first intact\ntwo false\nkept\nkept\ncaller second intact\n",
            );
        }
    }
}

fn prove_terminal_lanes(
    function: &Function,
    sources: &SourceMap,
    sinks: [&Instruction; 2],
) -> bool {
    use super::ordinary_fresh_list::{linear, origins};
    use crate::ssa::model::{ComparisonOperator, LoanKind, PlaceAccess};
    use EntityId::{Loan, Place, Value};
    use std::collections::BTreeSet;
    let unique = |wanted: &dyn Fn(&Instruction) -> bool| {
        let [row] = function
            .instructions
            .iter()
            .filter(|row| wanted(row))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual instruction with requested def/use");
        };
        row
    };
    let physical = |entity| {
        let roots = origins(function, entity);
        assert_eq!(roots.len(), 1, "unambiguous physical entity {entity:?}");
        *roots.first().unwrap()
    };
    let conditional = |value| {
        let [block] = function.blocks.iter().filter(|block| {
            matches!(&block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Conditional { condition, .. } if physical(Value(*condition)) == value)
        }).collect::<Vec<_>>()[..] else { panic!("one real conditional consuming {value:?}") };
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &block.terminator.as_ref().unwrap().kind
        else {
            unreachable!()
        };
        (block.id, when_true.target, when_false.target)
    };
    let call = unique(&|row| {
        matches!(row.operation, Operation::BorrowCall { .. })
            && sources.slice(row.origin.span()) == Ok("view(text)")
    });
    let Operation::BorrowCall { source, .. } = call.operation else {
        unreachable!()
    };
    let [result @ Loan(_)] = call.results.as_slice() else {
        unreachable!()
    };
    let root = physical(Loan(source));
    let borrow = unique(&|row| row.results.contains(&root));
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = borrow.operation
    else {
        unreachable!()
    };
    let place = physical(Place(place));
    let place = unique(&|row| row.results.contains(&place));
    let Operation::RootPlace { owner } = place.operation else {
        unreachable!()
    };
    let owner = physical(Value(owner));
    for sink in sinks {
        let Operation::DirectCall { arguments, .. } = &sink.operation else {
            unreachable!()
        };
        assert_eq!(physical(arguments[0]), owner);
    }
    assert!(function.instructions.iter().all(|row| !matches!(row.operation,
        Operation::Drop { owner: dropped } if origins(function, Value(dropped)) == BTreeSet::from([owner]))));
    let print = unique(&|row| {
        matches!(row.operation, Operation::PrintString { .. })
            && sources.slice(row.origin.span()) == Ok("println(local)")
    });
    let length = unique(&|row| matches!(row.operation, Operation::ContainerLength { .. }));
    let Operation::ContainerLength { owner: provider } = length.operation else {
        unreachable!()
    };
    let provider = physical(provider);
    let header = unique(&|row| {
        matches!(row.operation,
        Operation::Compare { operator: ComparisonOperator::LessThan, right, .. }
            if origins(function, Value(right)) == BTreeSet::from([length.results[0]]))
    });
    let (header, body, exhausted) = conditional(header.results[0]);
    let elem = unique(&|row| {
        matches!(row.operation,
        Operation::ContainerElementPlace { owner, .. } if physical(owner) == provider)
    });
    let [Place(elem)] = elem.results.as_slice() else {
        unreachable!()
    };
    let elem = unique(&|row| {
        matches!(row.operation,
        Operation::BorrowBegin { place, kind: LoanKind::Shared } if place == *elem)
    });
    let elem = elem.results[0];
    let guard = unique(&|row| {
        matches!(
            row.operation,
            Operation::Read {
                source: PlaceAccess::Loan(_)
            }
        ) && sources.slice(row.origin.span()) == Ok("stop")
    });
    let (guard, early, back) = conditional(guard.results[0]);
    let mut prefix = linear(function, body, Some(guard));
    prefix.push(guard);
    let instructions = |path: &[_]| {
        path.iter()
            .flat_map(|&id| function.block(id).unwrap().instructions.iter().copied())
            .collect::<Vec<_>>()
    };
    let ends = |id, target| {
        matches!(function.instruction(id).unwrap().operation,
        Operation::BorrowEnd { loan } if physical(Loan(loan)) == target)
    };
    let exact_end = |path: &[_], target| {
        let [only] = path
            .iter()
            .copied()
            .filter(|id| ends(*id, target))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one authentic End for {target:?}");
        };
        path.iter().position(|id| *id == only).unwrap()
    };
    let prefix = instructions(&prefix);
    let print_at = prefix.iter().position(|id| *id == print.id).unwrap();
    assert!(
        print_at < exact_end(&prefix, *result)
            && exact_end(&prefix, *result) < exact_end(&prefix, root)
    );
    let early_path = linear(function, early, None);
    let early = instructions(&early_path);
    let back = instructions(&linear(function, back, Some(header)));
    let exhausted = instructions(&linear(function, exhausted, None));
    let early_sink = early.iter().position(|&id| id == sinks[0].id).unwrap();
    assert!(
        early_sink < exact_end(&early, elem)
            && exact_end(&early, elem) < exact_end(&early, provider)
    );
    assert!(!early.contains(&sinks[1].id) && !early_path.contains(&header));
    assert!(
        !back.iter().any(|id| ends(*id, provider))
            && !back.contains(&sinks[0].id)
            && !back.contains(&sinks[1].id)
    );
    exact_end(&back, elem);
    let tail_sink = exhausted.iter().position(|&id| id == sinks[1].id).unwrap();
    assert!(exact_end(&exhausted, provider) < tail_sink);
    assert!(
        !exhausted.contains(&sinks[0].id)
            && !exhausted.contains(&print.id)
            && !exhausted.iter().any(|id| ends(*id, elem))
    );
    true
}
