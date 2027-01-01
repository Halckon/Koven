//! Observe the actual worker route beside the shared native fixture.
use super::{SymbolKind, UnitSource, observe};

mod tm03;
use crate::ssa::model::{Operation, Origin};

#[path = "../../../../../lang-cli/tests/fixtures/factory_array_formal_return.rs"]
mod fixture;

#[test]
fn factory_int_array_element_and_formal_return_routes() {
    for (operand, text) in fixture::cases() {
        for rooted in [true, false] {
            let layout = if rooted { "rooted" } else { "memory" };
            let unit = if rooted {
                UnitSource::analyze_rooted("factory-array-return.ko", &text)
            } else {
                UnitSource::analyze("factory-array-return.ko", &text)
            }
            .expect("the exact native fixture is legal in ordinary Unit");
            unit.assert_frontend_clean();
            let declaration = |name| unit.declaration(name, SymbolKind::Function);
            let main = declaration("main");
            let (lowered, routes) = observe(|| unit.lower_entry(main));
            let (program, entry) = lowered.expect("ordinary Unit lowering emits");
            crate::ssa::verify::verify_program(&program).expect("the actual program verifies");

            let module = program.module(entry.module()).unwrap();
            let main_body = module.function(entry).unwrap();
            assert_eq!(
                main_body.origin,
                Origin::Source(unit.declaration_span(main))
            );
            let emitted = |name| {
                let origin = Origin::Source(unit.declaration_span(declaration(name)));
                let [function] = module
                    .functions
                    .iter()
                    .filter(|function| function.origin == origin)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("exactly one authored instance for {name}");
                };
                function
            };
            let worker = emitted("f");
            let factory = emitted("make");
            assert_eq!(
                main_body
                    .instructions
                    .iter()
                    .filter(|call| {
                        matches!(call.operation, Operation::DirectCall { callee, .. }
                            if callee == worker.id())
                    })
                    .count(),
                3,
                "real driver invokes the same worker for three modes (native output distinguishes the edges)"
            );
            assert_eq!(
                worker
                    .instructions
                    .iter()
                    .filter(|call| {
                        matches!(call.operation, Operation::DirectCall { callee, .. }
                            if callee == factory.id())
                    })
                    .count(),
                1,
                "real worker dispatches the same source-identified factory once"
            );
            let span = worker.origin.span();
            let key = (worker.name.clone(), span.start(), span.end());
            let completed = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            let [route] = completed.as_slice() else {
                panic!("{layout} {operand}: exactly one completed worker route: {completed:?}");
            };
            assert_eq!(
                *route, "refine",
                "{layout} {operand}: the actual factory Array worker must use Refine"
            );
            println!(
                "factory-array-return\t{layout}\t{operand}\t{route}\t{}\t{}\t{}",
                worker.name,
                span.start(),
                span.end()
            );
        }
    }
}

// Original negative of grouped_scalar_array_factory_ends_the_same_real_loans_before_the_provider.
// Keep that old ordinary-route assertion untouched and independently record the
// actual worker route and exact temporary provider cleanup in both layouts.
#[test]
fn original_grouped_computed_scalar_factory_reports_actual_route_and_cleanup() {
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::{incoming, parameter, result},
        model::{EntityId, LoanKind},
    };
    use lang_frontend::ownership_checking::{
        UnitDropTarget, UnitIterationCleanupAction, UnitIterationExitKind,
        UnitIterationSourceAccess, UnitLoanTarget,
    };
    use std::collections::BTreeSet;

    let old = include_str!("../../refine_subset_tests/temporary_sequential_for.rs");
    let fixture = old
        .split_once("const SCALAR_ARRAY_FACTORY_SOURCE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let grouped = fixture
        .replace("in make(0)", "in make((0))")
        .replace("in pick(7, true)", "in pick((7), ((true)))");
    assert_eq!(grouped.matches("in make((0))").count(), 1);
    let computed = grouped.replace("in make((0))", "in make((0 + 0))");
    assert_ne!(computed, grouped);
    let text = format!("package p\n{computed}");
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("p/main.ko", &text)
        } else {
            UnitSource::analyze("p/main.ko", &text)
        }
        .expect("original ordinary negative is legal");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(text.as_str())
        );
        let worker = unit.declaration("f", SymbolKind::Function);
        let factory = unit.declaration("make", SymbolKind::Function);
        let owned = unit.ownership();
        let span_of = |id: lang_frontend::type_checking::UnitExpressionId| {
            unit.parsed()
                .ast()
                .expressions()
                .get(id.expression())
                .unwrap()
                .span()
        };
        let [plan] = owned
            .iterations()
            .iter()
            .filter(|plan| {
                unit.sources().slice(span_of(plan.descriptor().source())) == Ok("make((0 + 0))")
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one authored computed factory provider")
        };
        let source = plan.descriptor().source();
        let source_span = span_of(source);
        let call = unit
            .types()
            .call(source)
            .expect("authored computed factory call");
        assert_eq!(
            call.target(),
            lang_frontend::type_checking::UnitCallTarget::Declaration(factory)
        );
        let [formal] = call.arguments() else {
            panic!("one typed factory formal")
        };
        assert_eq!(
            formal.mode(),
            lang_frontend::type_checking::ParameterMode::Borrow
        );
        let lang_frontend::parser::Expression::Call { arguments, .. } = unit
            .parsed()
            .ast()
            .expressions()
            .get(source.expression())
            .unwrap()
            .payload()
        else {
            panic!("actual authored call")
        };
        let [authored_argument] = arguments.as_slice() else {
            panic!("one authored argument")
        };
        assert_eq!(
            unit.sources().slice(
                unit.parsed()
                    .ast()
                    .expressions()
                    .get(authored_argument.value)
                    .unwrap()
                    .span()
            ),
            Ok("(0 + 0)")
        );
        let argument = lang_frontend::type_checking::UnitExpressionId::new(
            source.source_unit(),
            authored_argument.value,
        );
        let [receipt_loan] = owned
            .loans()
            .iter()
            .filter(|loan| loan.call() == source)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual original computed argument loan")
        };
        assert_eq!(receipt_loan.argument(), argument);
        assert_eq!(receipt_loan.target(), &UnitLoanTarget::Temporary(argument));
        assert_eq!(
            receipt_loan.kind(),
            lang_frontend::ownership_checking::LoanKind::Shared
        );
        assert_eq!(receipt_loan.begin_span(), span_of(argument));
        assert_eq!(receipt_loan.end_span(), source_span);
        let [receipt] = owned
            .direct_call_loan_ends()
            .iter()
            .filter(|row| row.loan().call() == source)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual normal receipt, not a fabricated inner-node loan")
        };
        assert_eq!(receipt.loan(), receipt_loan);
        assert_eq!(
            receipt.point(),
            lang_frontend::ownership_checking::UnitDropPoint::CallReturn(source)
        );
        assert_eq!(receipt.preceding_drops(), 0);
        assert_eq!(receipt.preceding_call_loan_ends(), 0);
        assert_eq!(plan.source_access(), UnitIterationSourceAccess::Temporary);
        assert_eq!(plan.source(), Some(&UnitLoanTarget::Temporary(source)));
        let statement = plan.descriptor().statement();
        let [exit] = plan
            .exits()
            .iter()
            .filter(|exit| exit.kind() == UnitIterationExitKind::Exhaustion)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual provider exhaustion")
        };
        let actions = exit.actions();
        let [finish] = actions
            .iter()
            .enumerate()
            .filter_map(|(i, action)| {
                (*action == UnitIterationCleanupAction::FinishProvider(statement)).then_some(i)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual finish")
        };
        let [end] = actions
            .iter()
            .enumerate()
            .filter_map(|(i, action)| {
                (*action == UnitIterationCleanupAction::EndSource(statement)).then_some(i)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual source end")
        };
        assert!(finish < end);
        let [drop] = owned
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Temporary(source))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one hidden owner drop")
        };
        assert_eq!(drop.point(), exit.point());
        assert_eq!(drop.value_origin(), source_span);
        println!(
            "computed-factory rooted={rooted} authored-source={source:?}/{source_span:?} exhaustion={exit:?} owner-drop={drop:?}"
        );

        let worker_span = unit.declaration_span(worker);
        let (program, entry, routes) = crate::ssa::refine::route_gate_trace::observe_refine(
            &[("p/main.ko", worker_span.start(), worker_span.end())],
            || {
                let (lowered, routes) = observe(|| unit.lower_entry(worker));
                let (program, entry) = lowered.expect("valid ordinary Refine control");
                crate::ssa::verify::verify_program(&program).unwrap();
                crate::llvm::render_verified_program(&program).unwrap();
                let function = program
                    .module(entry.module())
                    .unwrap()
                    .function(entry)
                    .unwrap();
                assert_eq!(function.origin, Origin::Source(worker_span));
                let key = (
                    function.name.clone(),
                    worker_span.start(),
                    worker_span.end(),
                );
                let observed: Vec<_> = routes
                    .iter()
                    .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                    .collect();
                let [route] = observed.as_slice() else {
                    panic!("one actual ordinary route")
                };
                crate::ssa::refine::route_gate_trace::verify(|path, start, end| {
                    assert_eq!(
                        (path, start, end),
                        ("p/main.ko", worker_span.start(), worker_span.end())
                    );
                    (worker_span, *route)
                });
                crate::ssa::refine::route_gate_trace::verify_factory(worker_span, source_span);
                (program, entry, routes)
            },
        );
        let module = program.module(entry.module()).unwrap();
        let function = module.function(entry).unwrap();
        assert_eq!(
            function.origin,
            Origin::Source(unit.declaration_span(worker))
        );
        let span = unit.declaration_span(worker);
        let key = (function.name.clone(), span.start(), span.end());
        let observed: Vec<_> = routes
            .iter()
            .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
            .collect();
        assert_eq!(
            observed,
            ["refine"],
            "original grouped computed factory must actually refine"
        );
        println!("computed-factory rooted={rooted} actual-route={observed:?} entry={entry:?}");
        let factory_origin = Origin::Source(unit.declaration_span(factory));
        let [callee] = module
            .functions
            .iter()
            .filter(|f| f.origin == factory_origin)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one source-identified factory")
        };
        let [call] = function.instructions.iter().filter(|inst|
            matches!(inst.operation, Operation::DirectCall { callee: id, .. } if id == callee.id()))
            .collect::<Vec<_>>()[..] else { panic!("one actual factory evaluation") };
        assert_eq!(call.origin, Origin::Source(source_span));
        let Operation::DirectCall { arguments, .. } = &call.operation else {
            unreachable!()
        };
        let [argument @ EntityId::Loan(argument_loan)] = arguments.as_slice() else {
            panic!("actual Shared scalar argument")
        };
        let [EntityId::Value(owner)] = call.results.as_slice() else {
            panic!("actual owned Array result")
        };
        let begin = result(function, *argument).expect("actual scalar loan creation");
        assert!(matches!(
            begin.operation,
            Operation::BorrowBegin {
                kind: LoanKind::Shared,
                ..
            }
        ));
        let [owner_place] = function.instructions.iter().filter(|inst|
            matches!(inst.operation, Operation::RootPlace { owner: actual } if actual == *owner))
            .collect::<Vec<_>>()[..] else { panic!("one actual provider owner place") };
        let [EntityId::Place(place)] = owner_place.results.as_slice() else {
            panic!("actual provider place")
        };
        let [provider_begin] = function.instructions.iter().filter(|inst|
            matches!(inst.operation, Operation::BorrowBegin { place: actual, kind: LoanKind::Shared } if actual == *place))
            .collect::<Vec<_>>()[..] else { panic!("one actual provider Shared borrow") };
        let [provider_loan @ EntityId::Loan(_)] = provider_begin.results.as_slice() else {
            panic!("actual provider loan")
        };

        // Resolve actual transport columns, not type equality or reused numeric IDs.
        let from_producer = |actual, expected| {
            let mut pending = vec![actual];
            let mut visited = BTreeSet::new();
            let mut roots = BTreeSet::new();
            while let Some(entity) = pending.pop() {
                if !visited.insert(entity) {
                    continue;
                }
                if let Some((block, slot)) = parameter(function, entity)
                    && Some(block) != function.entry_block()
                {
                    let edges = incoming(function, block);
                    assert!(!edges.is_empty());
                    for (_, edge) in edges {
                        let input = edge.arguments[slot];
                        assert_eq!(
                            function.entity(input).unwrap().ty,
                            function.entity(entity).unwrap().ty
                        );
                        pending.push(input);
                    }
                } else {
                    roots.insert(entity);
                }
            }
            roots == BTreeSet::from([expected])
        };
        let Operation::BorrowBegin {
            place: argument_place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            panic!("the exact call argument starts a Shared loan")
        };
        let scalar_place = result(function, EntityId::Place(argument_place))
            .expect("actual scalar argument place");
        let Operation::RootPlace {
            owner: computed_owner,
        } = scalar_place.operation
        else {
            panic!("the actual scalar argument must borrow a rooted value")
        };
        let ast = unit.parsed().ast().expressions();
        let group_span = ast.get(authored_argument.value).unwrap().span();
        let [(binary_span, left_span, operator_span, right_span)] = ast
            .iter()
            .filter_map(|(_, node)| {
                let lang_frontend::parser::Expression::Binary {
                    left,
                    operator: lang_frontend::parser::BinaryOperator::Add,
                    operator_span,
                    right,
                } = node.payload()
                else {
                    return None;
                };
                let span = node.span();
                (span.source_id() == group_span.source_id()
                    && span.start() >= group_span.start()
                    && span.end() <= group_span.end()
                    && unit.sources().slice(span) == Ok("0 + 0"))
                .then(|| {
                    (
                        span,
                        ast.get(*left).unwrap().span(),
                        *operator_span,
                        ast.get(*right).unwrap().span(),
                    )
                })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one authored grouped addition")
        };
        assert_ne!(left_span, right_span);
        assert_eq!(unit.sources().slice(left_span), Ok("0"));
        assert_eq!(unit.sources().slice(right_span), Ok("0"));
        assert_eq!(unit.sources().slice(operator_span), Ok("+"));
        assert_eq!(operator_span.source_id(), binary_span.source_id());
        assert!(
            left_span.end() <= operator_span.start() && operator_span.end() <= right_span.start()
        );
        println!(
            "computed-factory rooted={rooted} scalar-place={scalar_place:?} actual-root={computed_owner:?} instructions={:?} blocks={:?}",
            function.instructions, function.blocks
        );
        // The actual computed argument must trace to this exact source-produced
        // sum, not to a same-typed zero from another source or the loop cursor.
        use crate::ssa::model::{
            CheckedArithmeticOperator, ComparisonOperator, ScalarConstant, TerminatorKind,
        };
        let [sum] = function
            .instructions
            .iter()
            .filter(|inst| {
                inst.origin == Origin::Source(binary_span)
                    && matches!(
                        inst.operation,
                        Operation::CheckedArithmetic {
                            operator: CheckedArithmeticOperator::Add,
                            ..
                        } | Operation::Constant(ScalarConstant::Integer(0))
                    )
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one source-authenticated actual grouped sum")
        };
        match sum.operation {
            Operation::CheckedArithmetic {
                operator: CheckedArithmeticOperator::Add,
                left,
                right,
            } => {
                for (operand, authored) in [(left, left_span), (right, right_span)] {
                    let constant =
                        result(function, EntityId::Value(operand)).expect("actual Add operand");
                    assert_eq!(constant.origin, Origin::Source(authored));
                    assert_eq!(
                        constant.operation,
                        Operation::Constant(ScalarConstant::Integer(0))
                    );
                }
                let [sum_value @ EntityId::Value(_), EntityId::Value(failed)] =
                    sum.results.as_slice()
                else {
                    panic!("checked Add carries value and failure")
                };
                assert!(from_producer(EntityId::Value(computed_owner), *sum_value));
                let term = function
                    .block(sum.block)
                    .unwrap()
                    .terminator
                    .as_ref()
                    .unwrap();
                let TerminatorKind::Conditional {
                    condition,
                    when_true,
                    when_false,
                } = &term.kind
                else {
                    panic!("checked Add uses actual failure branch")
                };
                assert_eq!(*condition, *failed);
                assert!(matches!(
                    function
                        .block(when_true.target)
                        .unwrap()
                        .terminator
                        .as_ref()
                        .unwrap()
                        .kind,
                    TerminatorKind::Abort
                ));
                assert_ne!(when_true.target, when_false.target);
            }
            Operation::Constant(ScalarConstant::Integer(0)) => {
                // If already folded, exact two authored zeros plus the actual
                // constant at the binary source origin alone prove equivalence.
                let [sum_value @ EntityId::Value(_)] = sum.results.as_slice() else {
                    panic!("folded computed value")
                };
                assert!(from_producer(EntityId::Value(computed_owner), *sum_value));
            }
            _ => unreachable!(),
        }
        let [scalar_end] = function.instructions.iter().filter(|inst|
            matches!(inst.operation, Operation::BorrowEnd { loan } if from_producer(EntityId::Loan(loan), EntityId::Loan(*argument_loan))))
            .collect::<Vec<_>>()[..] else { panic!("one exact scalar argument end") };
        let [provider_end] = function.instructions.iter().filter(|inst|
            matches!(inst.operation, Operation::BorrowEnd { loan } if from_producer(EntityId::Loan(loan), *provider_loan)))
            .collect::<Vec<_>>()[..] else { panic!("one exact provider source end") };
        let [owner_drop] = function.instructions.iter().filter(|inst|
            matches!(inst.operation, Operation::Drop { owner: actual } if from_producer(EntityId::Value(actual), EntityId::Value(*owner))))
            .collect::<Vec<_>>()[..] else { panic!("one exact provider owner Drop") };
        // The provider implementation emits the actual length and index<length
        // condition. Authenticate its false (exhaustion) successor and prove
        // that the exact identified source end and owner Drop are on that path.
        let [length] = function.instructions.iter().filter(|inst|
            matches!(inst.operation, Operation::ContainerLength { owner } if from_producer(owner, *provider_loan)))
            .collect::<Vec<_>>()[..]
        else { panic!("one actual provider length") };
        let [length_value @ EntityId::Value(_)] = length.results.as_slice() else {
            panic!("actual provider length result")
        };
        let [has_next] = function.instructions.iter().filter(|inst|
            matches!(inst.operation, Operation::Compare { operator: ComparisonOperator::LessThan, right, .. }
                if from_producer(EntityId::Value(right), *length_value)))
            .collect::<Vec<_>>()[..]
        else { panic!("one actual provider cursor/length condition") };
        let [EntityId::Value(condition_value)] = has_next.results.as_slice() else {
            panic!("actual provider condition")
        };
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &function
            .block(has_next.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        else {
            panic!("actual provider branches")
        };
        assert_eq!(*condition, *condition_value);
        let mut exhausted = when_false.target;
        let mut seen = BTreeSet::new();
        while exhausted != provider_end.block {
            assert!(seen.insert(exhausted), "exhaustion path must not cycle");
            let TerminatorKind::Branch(edge) = &function
                .block(exhausted)
                .unwrap()
                .terminator
                .as_ref()
                .unwrap()
                .kind
            else {
                panic!("actual false provider edge must reach cleanup")
            };
            exhausted = edge.target;
        }
        assert_ne!(when_true.target, provider_end.block);
        assert_eq!(owner_drop.block, provider_end.block);
        println!(
            "computed-factory rooted={rooted} physical-exhaustion={exhausted:?} typed-exhaustion={:?}",
            exit.point()
        );
        let before = |a: &crate::ssa::model::Instruction, b: &crate::ssa::model::Instruction| {
            assert_eq!(
                a.block, b.block,
                "actual ordered operations share their block"
            );
            let block = function.block(a.block).unwrap();
            let index = |id| {
                block
                    .instructions
                    .iter()
                    .position(|&actual| actual == id)
                    .unwrap()
            };
            assert!(index(a.id) < index(b.id));
        };
        before(begin, call);
        before(call, scalar_end);
        before(scalar_end, owner_place);
        before(owner_place, provider_begin);
        before(provider_end, owner_drop);
        println!(
            "computed-factory rooted={rooted} actual-route={observed:?} entry={entry:?} scalar-end={:?} provider-end={:?} owner-drop={:?}",
            scalar_end.id, provider_end.id, owner_drop.id
        );
    }
}
