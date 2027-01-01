//! Actual borrowed Result String payload and distinct nested cleanup.
use crate::ssa::{
    borrow_memory_test_support::borrowed_cleanup_carrier::{incoming, result},
    model::{
        BlockId, ComparisonOperator, EntityId, Function, Instruction, InstructionId, LoanKind,
        Operation, ScalarConstant, TerminatorKind,
    },
    refine_subset_tests::from_same_producer,
};
use lang_frontend::{
    analysis::UnitNameSnapshot,
    name_resolution::{SymbolKind, UnitReferenceTarget},
    parser::Expression,
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypes, ParameterMode, UnitAggregateProjectionReceiver,
        UnitExpressionId, UnitTypeKind,
    },
};
use std::collections::BTreeSet;

pub(super) fn assert_boolean_argument(
    caller: &Function,
    producer: &Instruction,
    source: Span,
    expected: bool,
) {
    let Operation::DirectCall { arguments, .. } = &producer.operation else {
        panic!("actual producer call");
    };
    let [argument] = arguments.as_slice() else {
        panic!("one actual Boolean argument")
    };
    let same = |actual, expected| from_same_producer(caller, actual, expected);
    let constants: Vec<_> = caller
        .instructions
        .iter()
        .filter(|row| {
            row.operation == Operation::Constant(ScalarConstant::Boolean(expected))
                && row.origin.span() == source
        })
        .collect();
    let [constant] = constants.as_slice() else {
        panic!("one constant for authored Boolean {expected} at {source:?}");
    };
    let [value @ EntityId::Value(_)] = constant.results.as_slice() else {
        panic!("actual Boolean value");
    };
    match *argument {
        EntityId::Value(_) => assert!(same(*argument, *value), "exact authored Boolean operand"),
        EntityId::Loan(_) => {
            let loans: Vec<_> = caller
                .instructions
                .iter()
                .filter_map(|row| {
                    let Operation::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    } = row.operation
                    else {
                        return None;
                    };
                    let [loan @ EntityId::Loan(_)] = row.results.as_slice() else {
                        return None;
                    };
                    same(*argument, *loan).then_some(place)
                })
                .collect();
            let [place] = loans.as_slice() else {
                panic!("one actual Boolean loan")
            };
            let roots: Vec<_> = caller
                .instructions
                .iter()
                .filter_map(|row| {
                    let Operation::RootPlace { owner } = row.operation else {
                        return None;
                    };
                    let [root @ EntityId::Place(_)] = row.results.as_slice() else {
                        return None;
                    };
                    same(EntityId::Place(*place), *root).then_some(owner)
                })
                .collect();
            let [owner] = roots.as_slice() else {
                panic!("one actual Boolean loan root")
            };
            assert!(
                same(EntityId::Value(*owner), *value),
                "exact authored borrowed Boolean operand"
            );
        }
        other => panic!("unexpected actual Boolean operand {other:?}"),
    }
    println!("tm02-boolean-operand\t{source:?}\t{expected}\t{argument:?}");
}

fn assert_selected_arm(
    function: &Function,
    start: BlockId,
    stages: &[InstructionId],
    selected: bool,
) {
    // Both selected and opposite arms are acyclic in these exact fixtures.
    // Track each path independently, including reconvergence, so an early
    // cleanup, skipped print or alternate exit cannot satisfy a mere count.
    let mut pending = vec![(start, 0, BTreeSet::new())];
    let mut terminals = 0;
    while let Some((current, mut next, mut path)) = pending.pop() {
        assert!(
            path.insert(current),
            "unexpected cycle in authored Result arm"
        );
        let block = function.block(current).unwrap();
        for id in &block.instructions {
            if stages.contains(id) {
                assert!(
                    selected,
                    "opposite discriminant edge reaches selected payload stage"
                );
                assert_eq!(
                    stages.get(next),
                    Some(id),
                    "actual payload stages out of order"
                );
                next += 1;
            }
        }
        let term = &block.terminator.as_ref().unwrap().kind;
        match term {
            TerminatorKind::Branch(_) | TerminatorKind::Conditional { .. } => {
                for target in term.targets() {
                    pending.push((target, next, path.clone()));
                }
            }
            TerminatorKind::Return { .. } => {
                assert_eq!(
                    next,
                    if selected { stages.len() } else { 0 },
                    "actual normal arm cleanup"
                );
                terminals += 1;
            }
            TerminatorKind::Abort | TerminatorKind::Unreachable if !selected => {
                assert_eq!(next, 0, "selected payload stage on opposite abort edge");
                terminals += 1;
            }
            other => panic!("unexpected authored arm exit {other:?}"),
        }
    }
    assert!(terminals > 0, "actual arm reaches a terminal");
}

fn assert_tagged_guard(
    consumer: &Function,
    imported: EntityId,
    payload_row: &Instruction,
    variant: usize,
    stages: &[InstructionId],
) {
    let same = |actual, expected| from_same_producer(consumer, actual, expected);
    let Operation::SharedTaggedPayloadLoan {
        base,
        variant: actual,
    } = payload_row.operation
    else {
        panic!("actual tagged loan");
    };
    assert_eq!(actual, variant);
    let preds = incoming(consumer, payload_row.block);
    let [(guard, _)] = preds.as_slice() else {
        panic!("one actual discriminant predecessor")
    };
    let guard = consumer.block(*guard).unwrap();
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &guard.terminator.as_ref().unwrap().kind
    else {
        panic!("actual positive discriminant branch")
    };
    assert_eq!(when_true.target, payload_row.block);
    assert_ne!(when_false.target, payload_row.block);
    let parameters = &consumer.block(payload_row.block).unwrap().parameters;
    let index = parameters
        .iter()
        .position(|id| *id == EntityId::Loan(base))
        .expect("actual selected payload source parameter");
    let EntityId::Loan(guard_source) = when_true.arguments[index] else {
        panic!("actual positive-edge source loan");
    };
    assert!(same(EntityId::Loan(guard_source), imported));
    let compare = result(consumer, EntityId::Value(*condition)).expect("actual tag predicate");
    assert_eq!(compare.block, guard.id);
    let Operation::Compare {
        operator: ComparisonOperator::Equal,
        left,
        right,
    } = compare.operation
    else {
        panic!("actual positive tag comparison");
    };
    let tag_pair = |tag, constant| {
        let tag = result(consumer, EntityId::Value(tag)).expect("actual guard operand");
        let constant = result(consumer, EntityId::Value(constant)).expect("actual guard operand");
        tag.block == guard.id
            && constant.block == guard.id
            && tag.operation
                == Operation::BorrowedTaggedDiscriminant {
                    source: guard_source,
                }
            && constant.operation
                == Operation::Constant(ScalarConstant::Integer(i128::try_from(variant).unwrap()))
    };
    assert!(
        tag_pair(left, right) || tag_pair(right, left),
        "actual authored Result variant polarity"
    );
    assert_eq!(
        compare.origin.span().source_id(),
        consumer.origin.span().source_id()
    );
    assert_selected_arm(consumer, when_true.target, stages, true);
    assert_selected_arm(consumer, when_false.target, stages, false);
}

/// Refine gives the lent field loan the enclosing call's origin (the loan
/// lives through that call), not the operand's narrower source span. Bind that
/// origin back to the exact parsed argument and its checked payload identity.
fn assert_authored_payload_operand(
    unit: &UnitNameSnapshot,
    typed: &CompilationUnitTypes,
    consumer_span: Span,
    call_span: Span,
    variant: usize,
) {
    let sources = unit.sources();
    let names = unit.validated_names().unwrap();
    let names_index = names.names();
    let parsed = unit
        .parsed_files()
        .iter()
        .find(|parsed| parsed.source_id() == consumer_span.source_id())
        .unwrap();
    let source_unit = names_index
        .index()
        .source_units()
        .iter()
        .find(|row| row.source_id() == parsed.source_id())
        .unwrap()
        .id();
    let ast = parsed.ast().expressions();
    let contains = |outer: Span, inner: Span| {
        outer.source_id() == inner.source_id()
            && outer.start() <= inner.start()
            && inner.end() <= outer.end()
    };
    assert!(contains(consumer_span, call_span));
    let [(call, node)] = ast
        .iter()
        .filter(|(_, node)| node.span() == call_span)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual authored payload print Call")
    };
    let Expression::Call {
        callee, arguments, ..
    } = node.payload()
    else {
        panic!("actual enclosing print Call")
    };
    let callee = ast.get(*callee).unwrap();
    assert!(matches!(callee.payload(), Expression::Name));
    assert_eq!(sources.slice(callee.span()), Ok("println"));
    let [argument] = arguments.as_slice() else {
        panic!("one actual print operand")
    };
    assert!(argument.mode_marker.is_none() && argument.named_prefix.is_none());
    let member = ast.get(argument.value).unwrap();
    let Expression::Member {
        receiver,
        name_span,
        safe: false,
        ..
    } = member.payload()
    else {
        panic!("actual printed member operand")
    };
    let receiver_node = ast.get(*receiver).unwrap();
    assert!(matches!(receiver_node.payload(), Expression::Name));
    assert_eq!(sources.slice(receiver_node.span()), Ok("x"));
    let (field_name, case_name, spelling) = if variant == 0 {
        ("success", "Ok", "x.success")
    } else {
        ("error", "Err", "x.error")
    };
    assert!(contains(call_span, member.span()));
    assert!(contains(member.span(), receiver_node.span()));
    assert!(contains(member.span(), *name_span));
    assert_eq!(sources.slice(member.span()), Ok(spelling));
    assert_eq!(sources.slice(*name_span), Ok(field_name));
    let ids = |expression| UnitExpressionId::new(source_unit, expression);
    let descriptor = typed.call(ids(call)).expect("actual checked print call");
    assert!(descriptor.prints_line() && descriptor.receiver().is_none());
    let [mapping] = descriptor.arguments() else {
        panic!("one checked print argument mapping")
    };
    let string = typed.types().builtin(BuiltinType::String).unwrap();
    assert_eq!(mapping.argument_index(), 0);
    assert_eq!(mapping.parameter_index(), 0);
    assert_eq!(mapping.mode(), ParameterMode::Borrow);
    assert_eq!(mapping.parameter_type(), string);
    let projection = typed
        .aggregate_projection(ids(argument.value))
        .expect("actual checked printed projection");
    assert_eq!(projection.expression(), ids(argument.value));
    assert_eq!(
        projection.receiver(),
        UnitAggregateProjectionReceiver::Expression(ids(*receiver))
    );
    assert_eq!(projection.ty(), string);
    let [reference] = names_index.references_at(source_unit, receiver_node.span()) else {
        panic!("one actual receiver lexical binding")
    };
    let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
        panic!("actual borrowed parameter symbol")
    };
    assert_eq!(symbol.source_unit(), source_unit);
    let binding = &names_index.source_units()[source_unit.index()]
        .resolution()
        .symbols()[symbol.symbol().index()];
    assert_eq!(binding.id(), symbol.symbol());
    assert_eq!(binding.kind(), SymbolKind::ValueParameter);
    assert!(contains(consumer_span, binding.span()));
    assert_eq!(sources.slice(binding.span()), Ok("x"));

    let Some(UnitTypeKind::EnumCase { root, case }) = typed
        .types()
        .get(typed.expression_type(ids(*receiver)).unwrap())
    else {
        panic!("actual narrowed Result receiver")
    };
    assert_eq!(typed.symbol_type(*symbol), Some(*root));
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(*root)
    else {
        panic!("trusted Result carrier")
    };
    assert_eq!(Some(*declaration), names.builtin_result_declaration());
    assert_eq!(arguments.len(), 2);
    assert_eq!(arguments[variant], string);
    let nominal = typed
        .signatures()
        .declaration(*declaration)
        .unwrap()
        .nominal()
        .unwrap();
    let [ok, err] = nominal.enum_cases() else {
        panic!("exact two trusted Result cases")
    };
    let selected = [ok, err][variant];
    assert_eq!(selected.name(), case_name);
    assert_eq!(selected.type_symbol(), *case);
    let [field] = selected.payloads() else {
        panic!("exact trusted Result payload")
    };
    assert_eq!(field.symbol(), projection.field());
}

pub(super) fn assert_string_payload_cleanup(
    consumer: &Function,
    unit: &UnitNameSnapshot,
    typed: &CompilationUnitTypes,
    variant: usize,
) {
    let parameters = &consumer
        .block(consumer.entry_block().unwrap())
        .unwrap()
        .parameters;
    let [EntityId::Loan(imported)] = parameters.as_slice() else {
        panic!("actual borrowed Result parameter");
    };
    let same = |actual, expected| from_same_producer(consumer, actual, expected);
    let payloads: Vec<_> = consumer
        .instructions
        .iter()
        .filter_map(|row| {
            let Operation::SharedTaggedPayloadLoan {
                base,
                variant: actual,
            } = row.operation
            else {
                return None;
            };
            if actual != variant || !same(EntityId::Loan(base), EntityId::Loan(*imported)) {
                return None;
            }
            let [EntityId::Loan(payload)] = row.results.as_slice() else {
                panic!("actual tagged payload loan");
            };
            Some((row, *payload))
        })
        .collect();
    let mut printed_children = Vec::new();
    for (payload_row, payload) in payloads {
        for field in &consumer.instructions {
            let Operation::SharedFieldLoan { base, field: 0 } = field.operation else {
                continue;
            };
            if !same(EntityId::Loan(base), EntityId::Loan(payload)) {
                continue;
            }
            let [EntityId::Loan(child)] = field.results.as_slice() else {
                panic!("actual String field loan");
            };
            for output in &consumer.instructions {
                let Operation::PrintString { value } = output.operation else {
                    continue;
                };
                if same(EntityId::Loan(value), EntityId::Loan(*child)) {
                    printed_children.push((payload_row, payload, field, *child, output));
                }
            }
        }
    }
    let [(payload_row, payload, field, child, output)] = printed_children.as_slice() else {
        panic!(
            "expected one printed actual String payload for variant {variant}, function {:?}; found {}",
            consumer.origin,
            printed_children.len()
        );
    };
    let spelling = if variant == 0 { "x.success" } else { "x.error" };
    assert_eq!(field.origin.span(), output.origin.span());
    assert_authored_payload_operand(
        unit,
        typed,
        consumer.origin.span(),
        field.origin.span(),
        variant,
    );
    let end = |loan| {
        let rows: Vec<_> = consumer
            .instructions
            .iter()
            .filter(|row| {
                matches!(row.operation, Operation::BorrowEnd { loan: actual }
                if same(EntityId::Loan(actual), EntityId::Loan(loan)))
            })
            .collect();
        let [row] = rows.as_slice() else {
            panic!(
                "expected one physical end for actual loan {loan:?}; found {}",
                rows.len()
            );
        };
        *row
    };
    let child_end = end(*child);
    let payload_end = end(*payload);
    assert_tagged_guard(
        consumer,
        EntityId::Loan(*imported),
        payload_row,
        variant,
        &[
            payload_row.id,
            field.id,
            output.id,
            child_end.id,
            payload_end.id,
        ],
    );
    assert!(
        !consumer
            .instructions
            .iter()
             .any(|row| matches!(row.operation, Operation::BorrowEnd { loan } if same(EntityId::Loan(loan), EntityId::Loan(*imported))))
    );
    println!(
        "tm02-payload-receipt\t{}\tvariant={variant}\t{spelling}\tchild-end=1\tpayload-end=1",
        consumer.name
    );
}
