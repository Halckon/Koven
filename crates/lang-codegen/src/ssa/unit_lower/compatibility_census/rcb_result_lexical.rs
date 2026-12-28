//! RCB-02: independently observe the original lexical Result closure payload.
//! Opt-in until the exact prepared Unit and emitted Refine route pass.
use super::{SymbolKind, observe};
use crate::ssa::{
    borrow_memory_test_support::borrowed_cleanup_carrier::{incoming, parameter},
    model::{
        ClosureCaptureMode, ComparisonOperator, EntityId, EntityType, Function, Instruction,
        LoanKind, Module, Operation, Origin, ScalarConstant, TerminatorKind,
    },
    refine_subset_tests::from_same_producer,
};
use lang_frontend::{
    analysis::{
        UnitSourceDescriptor, analyze_final_basic_unit_ownership, analyze_unit_names,
        append_builtin_display,
    },
    ownership_checking::prepared_resource_refine_view,
    source::SourceMap,
    type_checking::{
        UnitItemId, check_compilation_unit_types, complete_compilation_unit_types,
        standard_environments,
    },
};

const CLI: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/tests/native_cli/result_function_payload/residual.rs"
));

#[test]
#[ignore = "RCB-02 actual prepared Unit route and physical ownership gate"]
fn original_lexical_result_callable_observes_actual_refine_and_retirement() {
    let text = CLI
        .split_once("const TAKE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(text.len(), 510);
    let mut unresolved = Vec::new();
    for root in ["single", "src"] {
        let mut sources = SourceMap::new();
        let source = sources.add_source("main.ko", text).unwrap();
        let result = sources
            .add_source(
                "koven-std/koven/core/result.ko",
                include_str!("../../../../../lang-std/koven/core/result.ko"),
            )
            .unwrap();
        let mut descriptors = vec![
            UnitSourceDescriptor::new(root, "main.ko", source),
            UnitSourceDescriptor::new("koven-std", "koven/core/result.ko", result),
        ];
        let (mut names, environment) = standard_environments();
        names.authorize_builtin_source(&sources, result).unwrap();
        append_builtin_display(&mut sources, &mut descriptors, &mut names, "koven-std").unwrap();
        let unit = analyze_unit_names(sources, descriptors, names).unwrap();
        let names = unit
            .validated_names()
            .expect("strict original source names");
        let sources = unit.sources();
        let inputs = unit.inputs();
        let parsed = unit
            .parsed_files()
            .iter()
            .find(|row| row.source_id() == source)
            .unwrap();
        let declared = |name| {
            let [row] = names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|row| {
                    row.kind() == SymbolKind::Function
                        && row.name() == name
                        && row.name_span().source_id() == source
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique authored function {name}");
            };
            let span = parsed.ast().items().get(row.root()).unwrap().span();
            assert_eq!(span.source_id(), source);
            (
                row.id(),
                span,
                UnitItemId::new(row.source_unit(), row.root()),
            )
        };
        let (main, main_span, _) = declared("main");
        let (_, show_span, show_item) = declared("show");
        let (_, make_span, _) = declared("make");
        let typed = check_compilation_unit_types(sources, &inputs, names, &environment).unwrap();
        let final_types =
            complete_compilation_unit_types(sources, &inputs, names, &environment, &typed)
                .expect("strict original source types")
                .to_owned_receipt();
        let (checked, special) = analyze_final_basic_unit_ownership(
            sources,
            &inputs,
            names,
            &environment,
            typed,
            &final_types,
        )
        .unwrap();
        assert!(
            special.is_none(),
            "ordinary final Unit, not special admission"
        );
        let (typed, owned) = checked.into_result().expect("actual ownership result");
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let view =
            prepared_resource_refine_view(sources, &inputs, names, &environment, &typed, &owned)
                .unwrap()
                .expect("not admitted without the sealed prepared Unit receipt");
        let receipt = view.when_resource().expect("actual lexical Result receipt");
        assert_eq!(receipt.callable(), show_item);
        assert_eq!(receipt.consumed_entry(), 0);
        assert_eq!(receipt.retained_entry(), 1);
        assert!(view.callers().is_empty());
        let take_span = parsed
            .ast()
            .expressions()
            .get(receipt.payload().expression())
            .unwrap()
            .span();
        assert_eq!(sources.slice(take_span), Ok("m.success"));
        let (lowered, routes) = observe(|| {
            crate::native::prepared_resource_unit_program(
                sources,
                &inputs,
                names,
                &environment,
                &typed,
                &owned,
                main.into(),
            )
        });
        println!("RCB02 {root} actual routes={routes:?}");
        let (program, plan) = match lowered {
            Ok(value) => value,
            Err(error) => {
                println!(
                    "RCB02 {root} first lowering failure={error:?} source={:?}",
                    error.span().map(|span| sources.slice(span))
                );
                unresolved.push(root);
                continue;
            }
        };
        crate::ssa::verify::verify_program(&program).expect("actual emitted SSA verifies");
        let entry = plan.function();
        let _llvm = crate::llvm::render_verified_program_with_entry(&program, entry)
            .expect("actual emitted LLVM");
        let module = program.module(entry.module()).unwrap();
        assert_eq!(
            module.function(entry).unwrap().origin,
            Origin::Source(main_span)
        );
        let function = |span| {
            let [body] = module
                .functions
                .iter()
                .filter(|body| body.origin == Origin::Source(span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique actual instance {span:?}");
            };
            body
        };
        let show = function(show_span);
        let key = (show.name.clone(), show_span.start(), show_span.end());
        assert_eq!(
            routes
                .iter()
                .filter_map(|(&route, instances)| instances.contains(&key).then_some(route))
                .collect::<Vec<_>>(),
            ["refine"],
            "the actual receipt consumer must use Refine"
        );
        physical(module, show, function(make_span), take_span, sources);
    }
    assert!(
        unresolved.is_empty(),
        "actual unresolved layouts: {unresolved:?}"
    );
}

fn physical(
    module: &Module,
    show: &Function,
    make: &Function,
    take_span: lang_frontend::source::Span,
    sources: &SourceMap,
) {
    let rows = &show.instructions;
    let [maker] = rows
        .iter()
        .filter(|row| {
            matches!(row.operation, Operation::DirectCall { callee, .. } if callee == make.id())
                && sources.slice(row.origin.span()) == Ok("make(ok, D(n))")
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual original Result producer");
    };
    let [subject @ EntityId::Value(_)] = maker.results.as_slice() else {
        panic!("one concrete Result owner");
    };
    let [take] = rows
        .iter()
        .filter(|row| matches!(row.operation, Operation::TaggedTake { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual active payload take");
    };
    let Operation::TaggedTake { owner, variant } = take.operation else {
        unreachable!()
    };
    assert_eq!(take.origin, Origin::Source(take_span));
    // The actual built-in Result definition has Ok as its first case.
    assert_eq!(variant, 0);
    let same = |actual, expected| from_same_producer(show, actual, expected);
    assert!(same(EntityId::Value(owner), *subject));
    // Verify the actual defensive tag recheck, not just a same-shaped payload.
    // In particular a false edge must never enter the active take block.
    let tests = incoming(show, take.block);
    let [(test_block, _)] = tests.as_slice() else {
        panic!("one exact active-tag predecessor");
    };
    let test_block = show.block(*test_block).unwrap();
    let term = test_block.terminator.as_ref().unwrap();
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        panic!("active payload tag branch");
    };
    assert_eq!(term.origin, Origin::Source(take_span));
    assert_eq!(when_true.target, take.block);
    assert_ne!(when_false.target, take.block);
    let [compare] = rows
        .iter()
        .filter(|row| {
            row.results.as_slice() == [EntityId::Value(*condition)] && row.block == test_block.id
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual comparison producer");
    };
    let Operation::Compare {
        operator: ComparisonOperator::Equal,
        left,
        right,
    } = compare.operation
    else {
        panic!("positive tag comparison");
    };
    let [tag] = rows.iter().filter(|row| {
        row.results.as_slice().first().is_some_and(|&id| same(EntityId::Value(left), id))
            && matches!(row.operation, Operation::TaggedDiscriminant { owner } if same(EntityId::Value(owner), *subject))
    }).collect::<Vec<_>>()[..] else { panic!("exact original Result discriminant"); };
    assert!(tag.origin.span().source_id() == take_span.source_id());
    let [value] = rows
        .iter()
        .filter(|row| {
            row.results
                .as_slice()
                .first()
                .is_some_and(|&id| same(EntityId::Value(right), id))
                && matches!(
                    row.operation,
                    Operation::Constant(ScalarConstant::Integer(0))
                )
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact built-in Ok variant");
    };
    assert!(value.origin.span().source_id() == take_span.source_id());
    assert!(matches!(
        show.block(when_false.target)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind,
        TerminatorKind::Abort
    ));
    let [aggregate @ EntityId::Value(_)] = take.results.as_slice() else {
        panic!("actual taken variant aggregate");
    };
    let [explode] = rows.iter().filter(|row| {
        matches!(row.operation, Operation::AggregateExplode { aggregate: input } if same(EntityId::Value(input), *aggregate))
    }).collect::<Vec<_>>()[..] else { panic!("actual single-field Ok payload explode"); };
    assert_eq!(explode.origin, Origin::Source(take_span));
    assert_eq!(explode.block, take.block);
    let [holder @ EntityId::Value(_)] = explode.results.as_slice() else {
        panic!("actual taken callable field");
    };
    let EntityType::Value(holder_ty) = show.entity(*holder).unwrap().ty else {
        unreachable!()
    };
    let (_, capture_types) = module
        .concrete_closure(holder_ty)
        .expect("concrete closure payload");
    assert!(matches!(capture_types, [capture] if capture.mode == ClosureCaptureMode::Owned));
    let calls = rows
        .iter()
        .filter(|row| matches!(row.operation, Operation::CallableInvoke { .. }))
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 2);
    let [drop] = rows.iter().filter(|row| matches!(row.operation, Operation::Drop { owner } if same(EntityId::Value(owner), *holder)))
        .collect::<Vec<_>>()[..] else { panic!("one actual lexical holder Drop"); };
    let [first, second] = calls.as_slice() else {
        unreachable!()
    };
    assert_ne!(first.origin.span(), second.origin.span());
    assert!(first.origin.span().start() < second.origin.span().start());

    let output = |source| {
        let [row] = rows
            .iter()
            .filter(|row| {
                matches!(row.operation, Operation::PrintString { .. })
                    && sources.slice(row.origin.span()) == Ok(source)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual consumed arm output {source}");
        };
        assert_eq!(row.block, take.block);
        row
    };
    let call_output = output(r#"println("g ${g()} ${g()}")"#);
    let arm_output = output(r#"println("arm")"#);
    let block = show.block(take.block).unwrap();
    let pos = |id| {
        block
            .instructions
            .iter()
            .position(|&row| row == id)
            .unwrap()
    };
    assert_eq!(first.block, take.block);
    assert_eq!(second.block, take.block);
    assert_eq!(drop.block, take.block);
    assert!(
        pos(first.id) < pos(second.id)
            && pos(second.id) < pos(call_output.id)
            && pos(call_output.id) < pos(arm_output.id)
            && pos(arm_output.id) < pos(drop.id)
    );
    for call in calls {
        let Operation::CallableInvoke {
            callable,
            ref arguments,
        } = call.operation
        else {
            unreachable!()
        };
        assert!(arguments.is_empty() && same(EntityId::Value(callable), *holder));
        assert_eq!(sources.slice(call.origin.span()), Ok("g()"));
        let block = show.block(call.block).unwrap();
        assert_eq!(call.block, take.block);
        let pos = |id| {
            block
                .instructions
                .iter()
                .position(|row| *row == id)
                .unwrap()
        };
        assert!(
            pos(take.id) < pos(explode.id)
                && pos(explode.id) < pos(call.id)
                && pos(call.id) < pos(drop.id)
        );
    }
    let [wrapped] = rows.iter().filter(|row| matches!(row.operation, Operation::NullableWrap { owner, .. } if same(EntityId::Value(owner), *subject))).collect::<Vec<_>>()[..]
        else { panic!("one actual retained subject transport"); };
    let Operation::NullableWrap { nullable, .. } = wrapped.operation else {
        unreachable!()
    };
    let [present] = wrapped.results.as_slice() else {
        panic!("retained carrier");
    };
    let [null] = rows.iter().filter(|row| matches!(row.operation, Operation::NullableNull { nullable: ty } if ty == nullable)).collect::<Vec<_>>()[..]
        else { panic!("one actual consumed subject transport"); };
    let [absent] = null.results.as_slice() else {
        panic!("consumed carrier");
    };
    let [exit] = rows.iter().filter(|row| matches!(row.operation, Operation::Drop { owner } if show.entity(EntityId::Value(owner)).unwrap().ty == crate::ssa::model::EntityType::Value(nullable))).collect::<Vec<_>>()[..]
        else { panic!("one eventual carrier retirement"); };
    let Operation::Drop { owner } = exit.operation else {
        unreachable!()
    };
    let (join, column) = parameter(show, EntityId::Value(owner)).expect("actual carrier phi");
    let predecessors = incoming(show, join);
    assert_eq!(predecessors.len(), 2);
    let [(from_null, _)] = predecessors
        .iter()
        .filter(|(_, edge)| same(edge.arguments[column], *absent))
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual null predecessor");
    };
    let [(from_wrap, _)] = predecessors
        .iter()
        .filter(|(_, edge)| same(edge.arguments[column], *present))
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual retained predecessor");
    };
    assert_eq!(*from_null, null.block);
    assert_eq!(*from_wrap, wrapped.block);
    assert_eq!(drop.block, null.block);
    assert_ne!(wrapped.block, drop.block);
    assert_ne!(exit.block, drop.block);
    assert_retained_output(show, *subject, wrapped, exit, sources);
    assert!(!rows.iter().any(|row| matches!(row.operation, Operation::Drop { owner } if same(EntityId::Value(owner), *subject))));
}

// This authenticates the retained arm's real projection, append operand,
// end, and output before transport, rather than inferring it from status.
fn assert_retained_output(
    show: &Function,
    subject: EntityId,
    wrapped: &Instruction,
    exit: &Instruction,
    sources: &SourceMap,
) {
    let rows = &show.instructions;
    let same = |actual, expected| from_same_producer(show, actual, expected);
    let [payload] = rows.iter().filter(|row| {
        matches!(row.operation, Operation::TaggedPayloadPlace { owner, variant:1 } if same(EntityId::Value(owner), subject))
            && sources.slice(row.origin.span()) == Ok("m.error")
    }).collect::<Vec<_>>()[..] else { panic!("exact retained Err payload place"); };
    let [base @ EntityId::Place(_)] = payload.results.as_slice() else {
        panic!("actual Err base place");
    };
    let [field] = rows.iter().filter(|row| {
        matches!(row.operation, Operation::FieldPlace { base: actual, field:0 } if same(EntityId::Place(actual), *base))
            && row.origin == payload.origin
    }).collect::<Vec<_>>()[..] else { panic!("actual error String field"); };
    let [place @ EntityId::Place(_)] = field.results.as_slice() else {
        panic!("actual String place");
    };
    let [borrow] = rows.iter().filter(|row| {
        matches!(row.operation,Operation::BorrowBegin{place:actual,kind:LoanKind::Shared} if same(EntityId::Place(actual),*place))
            && row.origin == payload.origin
    }).collect::<Vec<_>>()[..] else { panic!("exact field loan"); };
    let [fragment @ EntityId::Loan(_)] = borrow.results.as_slice() else {
        panic!("actual field loan");
    };
    let [append] = rows.iter().filter(|row| matches!(row.operation,Operation::StringAppend {fragment:actual,..} if same(actual,*fragment)))
        .collect::<Vec<_>>()[..] else { panic!("actual error interpolation operand"); };
    let [accumulator @ EntityId::Value(_)] = append.results.as_slice() else {
        panic!("actual interpolation accumulator");
    };
    let [end] = rows.iter().filter(|row| matches!(row.operation,Operation::BorrowEnd{loan} if same(EntityId::Loan(loan),*fragment)))
        .collect::<Vec<_>>()[..] else { panic!("one actual error field loan end"); };
    let [output] = rows
        .iter()
        .filter(|row| {
            matches!(row.operation, Operation::PrintString { .. })
                && sources.slice(row.origin.span()) == Ok(r#"println("err ${m.error}")"#)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual retained arm print");
    };
    let Operation::PrintString { value } = output.operation else {
        unreachable!()
    };
    let [output_loan] = rows
        .iter()
        .filter(|row| {
            matches!(
                row.operation,
                Operation::BorrowBegin {
                    kind: LoanKind::Shared,
                    ..
                }
            ) && row
                .results
                .as_slice()
                .first()
                .is_some_and(|&id| same(EntityId::Loan(value), id))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("print uses actual shared loan");
    };
    let Operation::BorrowBegin {
        place: output_place,
        ..
    } = output_loan.operation
    else {
        unreachable!()
    };
    let [output_root] = rows.iter().filter(|row| {
        matches!(row.operation, Operation::RootPlace { owner } if same(EntityId::Value(owner),*accumulator))
            && row.results.as_slice().first().is_some_and(|&id| same(EntityId::Place(output_place),id))
    }).collect::<Vec<_>>()[..] else { panic!("output uses exact interpolated owner"); };
    let block = show.block(wrapped.block).unwrap();
    let positions = [
        payload,
        field,
        borrow,
        append,
        end,
        output_root,
        output_loan,
        output,
        wrapped,
    ]
    .map(|row| {
        assert_eq!(row.block, wrapped.block);
        block
            .instructions
            .iter()
            .position(|&id| id == row.id)
            .unwrap()
    });
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
    let [tail] = rows
        .iter()
        .filter(|row| {
            matches!(row.operation, Operation::PrintString { .. })
                && sources.slice(row.origin.span()) == Ok(r#"println("tail")"#)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual common tail print");
    };
    assert_eq!(tail.block, exit.block);
    let block = show.block(exit.block).unwrap();
    let position = |id| {
        block
            .instructions
            .iter()
            .position(|&row| row == id)
            .unwrap()
    };
    assert!(position(tail.id) < position(exit.id));
}
