//! Actual gate and loan provenance of the existing legal in-loop held sibling.
use super::{
    SymbolKind, UnitSource, observe, original_shadowed_loop, scalar_producers, verify_program,
};
use crate::ssa::{
    borrow_memory_test_support::borrowed_cleanup_carrier::{
        Columns, forward, incoming, parameter, result, transport,
    },
    model::{
        BinaryOperator, CheckedArithmeticOperator, ComparisonOperator, EntityId, Function,
        LoanKind as SsaLoanKind, Module, Operation, Origin, ScalarConstant, TerminatorKind,
    },
    refine::route_gate_trace,
    refine_subset_tests::from_same_producer,
};
use lang_frontend::{
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        LoanKind, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction, UnitIterationExitKind,
        UnitLoanTarget,
    },
    parser::{BinaryOperator as AstBinaryOperator, Expression, Item, NameMarker},
    source::Span,
    type_checking::{BuiltinType, ParameterMode, UnitExpressionId},
};

struct GuardSource {
    inner_name: Span,
    addition: Span,
    input: Span,
    outer_addition: Span,
    outer_input: Span,
    ten: Span,
    condition: Span,
    zero: Span,
    control: Span,
}

#[test]
fn original_held_owner_inside_loop_reports_actual_gate_and_loans() {
    let original = original_shadowed_loop();
    let text = [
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
    .fold(original, |source, (from, to)| {
        assert_eq!(source.matches(from).count(), 1);
        source.replace(from, to)
    });
    assert_eq!(text.strip_prefix("package p\n").unwrap().len(), 333);
    let reversed = text.replace(
        "println(label)\n            println(held)",
        "println(held)\n            println(label)",
    );
    assert_ne!(reversed, text);
    for text in [text, reversed] {
        let calls: Vec<_> = text
            .match_indices("println(held)")
            .map(|(start, _)| start)
            .collect();
        let [inside, after] = calls.as_slice() else {
            panic!("two original held uses")
        };
        for rooted in [false, true] {
            let unit = if rooted {
                UnitSource::analyze_rooted("p/main.ko", &text)
            } else {
                UnitSource::analyze("p/main.ko", &text)
            }
            .expect("original legal held sibling");
            unit.assert_frontend_clean();
            let declaration = unit.declaration("f", SymbolKind::Function);
            let span = unit.declaration_span(declaration);
            assert_eq!(
                unit.sources().source_text(span.source_id()),
                Ok(text.as_str())
            );
            assert_eq!(
                unit.sources().source_name(span.source_id()),
                Ok("p/main.ko")
            );
            let unit_id =
                unit.names().names().index().declarations()[declaration.index()].source_unit();
            let names = unit.names().names().source_units()[unit_id.index()].resolution();
            let held_start = text.find("val held").unwrap() + "val ".len();
            let [symbol] = names
                .symbols()
                .iter()
                .filter(|row| {
                    row.name() == "held"
                        && row.span().source_id() == span.source_id()
                        && row.span().start() == held_start
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique authored held declaration")
            };
            let held = UnitSymbolId::new(unit_id, symbol.id());
            let owned = unit.ownership();
            assert!(owned.formed_owned_locals().contains(&held));
            let ast = unit.parsed().ast();
            let exact = |start, spelling| {
                let [(id, node)] = ast
                    .expressions()
                    .iter()
                    .filter(|(_, node)| {
                        node.span().source_id() == span.source_id()
                            && node.span().start() == start
                            && unit.sources().slice(node.span()) == Ok(spelling)
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("unique actual expression {spelling} at {start}")
                };
                (UnitExpressionId::new(unit_id, id), node.span())
            };
            let inner_start = text.find("val current").unwrap() + "val ".len();
            let [inner_symbol] = names
                .symbols()
                .iter()
                .filter(|row| {
                    row.name() == "current"
                        && row.span().source_id() == span.source_id()
                        && row.span().start() == inner_start
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique authored shadowed current")
            };
            let inner = UnitSymbolId::new(unit_id, inner_symbol.id());
            let scalar_start = text.find("a: Int").unwrap();
            let [scalar] = names
                .symbols()
                .iter()
                .filter(|row| {
                    row.name() == "a"
                        && row.span().source_id() == span.source_id()
                        && row.span().start() == scalar_start
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual authored scalar formal");
            };
            let int = unit.types().types().builtin(BuiltinType::Int).unwrap();
            let scalar_symbol = UnitSymbolId::new(unit_id, scalar.id());
            let signature = unit
                .types()
                .signatures()
                .declaration(declaration)
                .unwrap()
                .callable()
                .unwrap();
            let [formal] = signature.parameters() else {
                panic!("one actual scalar parameter");
            };
            assert_eq!(formal.symbol(), Some(scalar_symbol));
            assert_eq!(formal.mode(), ParameterMode::Borrow);
            assert_eq!(formal.ty(), int);
            assert_eq!(unit.types().symbol_type(scalar_symbol), Some(int));
            assert_eq!(unit.sources().slice(scalar.span()), Ok("a"));
            assert!(signature.receiver().is_none());
            let input_span = |id| {
                let node = ast.expressions().get(id).unwrap();
                assert!(matches!(node.payload(), Expression::Name));
                assert_eq!(unit.sources().slice(node.span()), Ok("a"));
                let [reference] = unit.names().names().references_at(unit_id, node.span()) else {
                    panic!("one actual source-qualified a use");
                };
                assert_eq!(
                    reference.target(),
                    &UnitReferenceTarget::Symbol(scalar_symbol)
                );
                assert_eq!(
                    unit.types()
                        .expression_type(UnitExpressionId::new(unit_id, id)),
                    Some(int)
                );
                node.span()
            };
            let (outer_add, outer_addition) = exact(text.find("a + 1\n").unwrap(), "a + 1");
            let Expression::Binary {
                operator: AstBinaryOperator::Add,
                left: outer_a,
                ..
            } = ast
                .expressions()
                .get(outer_add.expression())
                .unwrap()
                .payload()
            else {
                panic!("actual preceding checked Add");
            };
            let outer_input = input_span(*outer_a);
            let (addition, addition_span) = exact(text.find("a + 10").unwrap(), "a + 10");
            let [initializer] = ast
                .items()
                .iter()
                .filter_map(|(_, row)| match row.payload() {
                    Item::Variable {
                        name: NameMarker::Present(name),
                        initializer,
                        ..
                    } if *name == inner_symbol.span() => Some(*initializer),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual inner initialization")
            };
            assert_eq!(addition.expression(), initializer);
            let Expression::Binary {
                operator: AstBinaryOperator::Add,
                left: authored_a,
                right: ten,
                ..
            } = ast.expressions().get(initializer).unwrap().payload()
            else {
                panic!("actual inner addition")
            };
            let input = input_span(*authored_a);
            assert_eq!(unit.types().expression_type(addition), Some(int));
            let ten = ast.expressions().get(*ten).unwrap().span();
            assert_eq!(unit.sources().slice(ten), Ok("10"));
            let (condition, condition_span) =
                exact(text.find("current > 0").unwrap(), "current > 0");
            let Expression::Binary {
                operator: AstBinaryOperator::Greater,
                left,
                right,
                ..
            } = ast
                .expressions()
                .get(condition.expression())
                .unwrap()
                .payload()
            else {
                panic!("actual authored conditional comparison")
            };
            let left = ast.expressions().get(*left).unwrap().span();
            let zero = ast.expressions().get(*right).unwrap().span();
            assert_eq!(unit.sources().slice(left), Ok("current"));
            assert_eq!(unit.sources().slice(zero), Ok("0"));
            let [current_reference] = unit.names().names().references_at(unit_id, left) else {
                panic!("actual condition operand reference")
            };
            assert_eq!(
                current_reference.target(),
                &UnitReferenceTarget::Symbol(inner)
            );
            assert_eq!(
                unit.types().expression_type(condition),
                unit.types().types().builtin(BuiltinType::Boolean)
            );
            let [control] = ast
                .expressions()
                .iter()
                .filter_map(|(_, row)| match row.payload() {
                    Expression::If {
                        condition: actual,
                        else_branch: None,
                        ..
                    } if *actual == condition.expression() => Some(row.span()),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual authored if without else")
            };
            assert!(control.start() < *inside && *inside < control.end() && control.end() < *after);
            let guard = GuardSource {
                inner_name: inner_symbol.span(),
                addition: addition_span,
                input,
                outer_addition,
                outer_input,
                ten,
                condition: condition_span,
                zero,
                control,
            };
            let (_, literal) = exact(text.find("\"outer\"").unwrap(), "\"outer\"");
            let (provider, provider_span) =
                exact(text.find("arrayOf(\"loop\")").unwrap(), "arrayOf(\"loop\")");
            let [plan] = owned
                .iterations()
                .iter()
                .filter(|row| row.source() == Some(&UnitLoanTarget::Temporary(provider)))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual literal Array source")
            };
            let [exhaustion] = plan
                .exits()
                .iter()
                .filter(|exit| exit.kind() == UnitIterationExitKind::Exhaustion)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual provider exhaustion")
            };
            let actions = exhaustion.actions();
            let statement = plan.descriptor().statement();
            let [finish] = actions
                .iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    (*row == UnitIterationCleanupAction::FinishProvider(statement)).then_some(i)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact provider finish")
            };
            let [end] = actions
                .iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    (*row == UnitIterationCleanupAction::EndSource(statement)).then_some(i)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact provider source end")
            };
            assert!(finish < end);
            let [provider_drop] = owned
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Temporary(provider))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual provider drop")
            };
            assert_eq!(provider_drop.point(), exhaustion.point());
            assert_eq!(provider_drop.value_origin(), provider_span);
            let mut spans = Vec::new();
            let mut loans = Vec::new();
            for start in [*inside, *after] {
                let (call, call_span) = exact(start, "println(held)");
                let (argument, argument_span) = exact(start + "println(".len(), "held");
                let [reference] = unit.names().names().references_at(unit_id, argument_span) else {
                    panic!("one actual held operand")
                };
                assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(held));
                assert!(unit.types().call(call).unwrap().prints_line());
                let [loan] = owned
                    .loans()
                    .iter()
                    .filter(|row| row.call() == call && row.argument() == argument)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual held loan per distinct call")
                };
                assert_eq!(loan.kind(), LoanKind::Shared);
                assert!(
                    matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == held)
                );
                let ends: Vec<_> = owned
                    .direct_call_loan_ends()
                    .iter()
                    .filter(|row| row.loan() == loan)
                    .collect();
                println!(
                    "held-inside-fe rooted={rooted} actual-call={call:?}/{call_span:?} loan={loan:?} ends={ends:?}"
                );
                let [end] = ends.as_slice() else {
                    panic!("exact actual normal child-loan end for each print: {ends:?}");
                };
                assert_eq!(end.point(), UnitDropPoint::CallReturn(call));
                assert_eq!(end.preceding_drops(), 0);
                assert_eq!(end.preceding_call_loan_ends(), 0);
                spans.push(call_span);
                loans.push(loan);
            }
            assert_ne!(loans[0], loans[1]);
            let [drop] = owned
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(held))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual named held retirement")
            };
            let (suffix, _) = exact(*after, "println(held)");
            assert_eq!(drop.point(), UnitDropPoint::CallReturn(suffix));
            println!("held-inside-fe rooted={rooted} provider={plan:?} held-drop={drop:?}");
            let (program, entry) =
                route_gate_trace::observe(&[("p/main.ko", span.start(), span.end())], || {
                    let (lowered, completed) = observe(|| unit.lower_entry(declaration));
                    let (program, entry) = lowered.expect("actual ordinary Refine lowers");
                    verify_program(&program).expect("actual SSA verifies");
                    crate::llvm::render_verified_program(&program).expect("actual LLVM verifies");
                    let function = program
                        .module(entry.module())
                        .unwrap()
                        .function(entry)
                        .unwrap();
                    assert_eq!(function.origin, Origin::Source(span));
                    let key = (function.name.clone(), span.start(), span.end());
                    let routes: Vec<_> = completed
                        .iter()
                        .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                        .collect();
                    let [route] = routes.as_slice() else {
                        panic!("one actual completed authored route {routes:?}")
                    };
                    route_gate_trace::verify(|path, start, end| {
                        assert_eq!((path, start, end), ("p/main.ko", span.start(), span.end()));
                        (span, *route)
                    });
                    route_gate_trace::verify_factory(span, provider_span);
                    assert_eq!(
                        routes,
                        ["refine"],
                        "actual ordinary migration, not forced admission"
                    );
                    (program, entry)
                });
            let module = program.module(entry.module()).unwrap();
            let function = module.function(entry).unwrap();
            verify_held_physical(
                module,
                function,
                literal,
                provider_span,
                spans.try_into().unwrap(),
                exact(text.find("println(label)").unwrap(), "println(label)").1,
                &guard,
            );
        }
    }
}

mod provider_print;

fn verify_held_physical(
    module: &Module,
    function: &Function,
    literal: Span,
    provider: Span,
    calls: [Span; 2],
    provider_output: Span,
    guard: &GuardSource,
) {
    let same = |actual, expected| from_same_producer(function, actual, expected);
    let [formed] = function
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(literal)
                && matches!(&row.operation,Operation::StringLiteral{bytes,..} if bytes==b"outer")
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual held literal producer")
    };
    let [owner @ EntityId::Value(_)] = formed.results.as_slice() else {
        panic!("actual held owner")
    };
    let [array] = function
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(provider)
                && matches!(row.operation, Operation::ContainerConstruct { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual provider construction")
    };
    let [array_owner @ EntityId::Value(_)] = array.results.as_slice() else {
        panic!("actual array owner")
    };
    assert_ne!(owner, array_owner);
    let belongs = |place, root| {
        function.instructions.iter().any(|row|
        matches!(row.operation,Operation::RootPlace{owner} if same(EntityId::Value(owner),root)) &&
        matches!(row.results.as_slice(),[expected @ EntityId::Place(_)] if same(EntityId::Place(place),*expected)))
    };
    let [provider_begin]=function.instructions.iter().filter(|row|
        matches!(row.operation,Operation::BorrowBegin{place,kind:SsaLoanKind::Shared} if belongs(place,*array_owner))
    ).collect::<Vec<_>>()[..] else {panic!("one Shared acquisition of exact provider source")};
    let [provider_loan @ EntityId::Loan(_)] = provider_begin.results.as_slice() else {
        panic!("actual array source loan")
    };
    let [provider_end]=function.instructions.iter().filter(|row|
        matches!(row.operation,Operation::BorrowEnd{loan} if same(EntityId::Loan(loan),*provider_loan))
    ).collect::<Vec<_>>()[..] else {panic!("one exact provider source end")};
    let mut events = Vec::new();
    let mut actual_loans = Vec::new();
    for call in calls {
        let [print] = function
            .instructions
            .iter()
            .filter(|row| {
                row.origin == Origin::Source(call)
                    && matches!(row.operation, Operation::PrintString { .. })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact authored print")
        };
        let Operation::PrintString { value } = print.operation else {
            unreachable!()
        };
        let [begin]=function.instructions.iter().filter(|row|
            matches!(row.operation,Operation::BorrowBegin{place,kind:SsaLoanKind::Shared} if belongs(place,*owner)) &&
            matches!(row.results.as_slice(),[loan @ EntityId::Loan(_)] if same(EntityId::Loan(value),*loan))
        ).collect::<Vec<_>>()[..] else {panic!("one actual Shared loan from held root reaches print")};
        let [loan] = begin.results.as_slice() else {
            panic!("actual held loan result")
        };
        let [end]=function.instructions.iter().filter(|row|
            matches!(row.operation,Operation::BorrowEnd{loan:ended} if same(EntityId::Loan(ended),*loan))
        ).collect::<Vec<_>>()[..] else {panic!("one actual held loan end")};
        actual_loans.push(*loan);
        events.push([begin.id, print.id, end.id]);
    }
    assert_ne!(actual_loans[0], actual_loans[1]);
    assert!(!actual_loans.contains(provider_loan));
    let [drop]=function.instructions.iter().filter(|row|
        matches!(row.operation,Operation::Drop{owner:dropped} if same(EntityId::Value(dropped),*owner))
    ).collect::<Vec<_>>()[..] else {panic!("one actual held owner drop")};
    let [array_drop]=function.instructions.iter().filter(|row|
        matches!(row.operation,Operation::Drop{owner:dropped} if same(EntityId::Value(dropped),*array_owner))
    ).collect::<Vec<_>>()[..] else {panic!("one actual provider retirement")};
    let [length] = function
        .instructions
        .iter()
        .filter(|row| matches!(row.operation, Operation::ContainerLength { owner } if same(owner,*provider_loan)))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual original provider length")
    };
    let [length_value @ EntityId::Value(_)] = length.results.as_slice() else {
        panic!("actual length")
    };
    let [predicate]=function.instructions.iter().filter(|row|
        matches!(row.operation,Operation::Compare{operator:crate::ssa::model::ComparisonOperator::LessThan,right,..} if same(EntityId::Value(right),*length_value))
    ).collect::<Vec<_>>()[..] else {panic!("actual length predicate")};
    let [EntityId::Value(condition)] = predicate.results.as_slice() else {
        panic!("actual condition")
    };
    let TerminatorKind::Conditional {
        condition: actual,
        when_true,
        when_false,
    } = &function
        .block(predicate.block)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap()
        .kind
    else {
        panic!("actual provider branch")
    };
    assert_eq!(actual, condition);
    assert_ne!(when_true.target, when_false.target);

    // The compared cursor and length are distinct actual header columns.
    // The very same cursor is used for the provider's element place, then
    // every normal body edge transports it to the one +1 latch.
    let Operation::Compare {
        left: cursor,
        right: snapshot,
        ..
    } = predicate.operation
    else {
        unreachable!()
    };
    let cursor = EntityId::Value(cursor);
    let snapshot = EntityId::Value(snapshot);
    let header = predicate.block;
    let (cursor_header, cursor_slot) = parameter(function, cursor).expect("real header cursor");
    let (snapshot_header, snapshot_slot) =
        parameter(function, snapshot).expect("real header length");
    assert_eq!((cursor_header, snapshot_header), (header, header));
    assert_ne!(cursor_slot, snapshot_slot);
    assert_eq!(incoming(function, when_true.target), [(header, when_true)]);
    let body = forward(function, when_true, &[cursor]).expect("actual header/body cursor edge");
    let [body_cursor @ EntityId::Value(index)] = body.entities.as_slice() else {
        panic!("one exact body cursor");
    };
    let [element] = function
        .instructions
        .iter()
        .filter(|row| matches!(row.operation, Operation::ContainerElementPlace { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual provider element place");
    };
    assert_eq!(element.block, when_true.target);
    let Operation::ContainerElementPlace {
        owner: source,
        index: actual,
    } = element.operation
    else {
        unreachable!()
    };
    assert!(same(source, *provider_loan));
    assert_eq!(actual, *index);
    let (provider_event, element_end) =
        provider_print::actual_provider_print(function, element, provider_output);

    let predecessors = incoming(function, header);
    let [(preheader, enter)] = predecessors
        .iter()
        .copied()
        .filter(|(block, _)| *block == length.block)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual provider preheader");
    };
    let [(latch, backedge)] = predecessors
        .iter()
        .copied()
        .filter(|(block, _)| *block != preheader)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual provider backedge");
    };
    assert_eq!(enter.arguments[snapshot_slot], *length_value);
    let [source_column] = function
        .block(header)
        .unwrap()
        .parameters
        .iter()
        .copied()
        .filter(|value| matches!(value, EntityId::Loan(_)) && same(*value, *provider_loan))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual transported provider source");
    };
    let (source_header, source_slot) = parameter(function, source_column).unwrap();
    assert_eq!(source_header, header);
    assert!(source_slot != cursor_slot && source_slot != snapshot_slot);
    assert_eq!(enter.arguments[source_slot], *provider_loan);
    assert!(same(backedge.arguments[source_slot], *provider_loan));
    let initial_cursor =
        result(function, enter.arguments[cursor_slot]).expect("actual initial cursor producer");
    assert_eq!(initial_cursor.block, preheader);
    assert_eq!(initial_cursor.origin, length.origin);
    assert_eq!(
        initial_cursor.operation,
        Operation::Constant(ScalarConstant::Integer(0))
    );
    assert!(same(backedge.arguments[snapshot_slot], *length_value));
    let advance =
        result(function, backedge.arguments[cursor_slot]).expect("actual latch cursor producer");
    assert_eq!(advance.block, latch);
    let Operation::Binary {
        operator: BinaryOperator::Add,
        left,
        right,
    } = advance.operation
    else {
        panic!("exact provider cursor increment");
    };
    scalar_producers::verify_provider_step(
        function,
        preheader,
        &length.origin,
        EntityId::Value(right),
    );
    let left = EntityId::Value(left);
    if left != *body_cursor {
        let (block, _) = parameter(function, left).expect("real transported cursor at latch");
        assert!(
            transport(
                function,
                Columns {
                    block,
                    entities: vec![left]
                },
                &body,
                None
            ),
            "all actual incoming normal cursor columns must come from this body cursor"
        );
    }

    let [inner] = function
        .debug_locals
        .iter()
        .filter(|local| local.origin == Origin::Source(guard.inner_name))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored inner debug local")
    };
    assert_eq!(inner.name, "current");
    // Refine records the actual declaration span and emitted slot, not the Compatibility symbol field.
    println!("held-inside-refine actual inner debug={inner:?}");
    assert!(inner.arg_index.is_none() && inner.symbol.is_none());
    let [add] = function
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(guard.addition)
                && matches!(
                    row.operation,
                    Operation::CheckedArithmetic {
                        operator: CheckedArithmeticOperator::Add,
                        ..
                    }
                )
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual inner checked Add")
    };
    let Operation::CheckedArithmetic { left, right, .. } = add.operation else {
        unreachable!()
    };
    let input = scalar_producers::shared_int_input(module, function);
    // Compatibility can reuse the earlier authenticated read of the same a.
    // Establish that prior read from its actual authored Add, not from type
    // or debug metadata, before admitting it to the inner Add proof.
    let [outer_add] = function
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(guard.outer_addition)
                && matches!(
                    row.operation,
                    Operation::CheckedArithmetic {
                        operator: CheckedArithmeticOperator::Add,
                        ..
                    }
                )
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual preceding checked Add");
    };
    let Operation::CheckedArithmetic {
        left: previous_left,
        ..
    } = outer_add.operation
    else {
        unreachable!()
    };
    let previous = scalar_producers::exact_input_read(
        function,
        EntityId::Value(previous_left),
        input,
        guard.outer_input,
        &[],
    );
    let read = scalar_producers::exact_input_read(
        function,
        EntityId::Value(left),
        input,
        guard.input,
        &[previous],
    );

    let [ten] = function
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(guard.ten)
                && row.operation == Operation::Constant(ScalarConstant::Integer(10))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual authored ten")
    };
    let [ten_value @ EntityId::Value(_)] = ten.results.as_slice() else {
        panic!("actual ten value")
    };
    assert!(same(EntityId::Value(right), *ten_value));
    let [sum @ EntityId::Value(_), EntityId::Value(failure)] = add.results.as_slice() else {
        panic!("actual checked sum and failure");
    };
    assert!(!same(read, *sum) && !same(*ten_value, *sum));
    let TerminatorKind::Conditional {
        condition: failure_flag,
        when_true: overflow,
        when_false: success,
    } = &function
        .block(add.block)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap()
        .kind
    else {
        panic!("actual inner checked Add overflow split");
    };
    assert_eq!(failure_flag, failure);
    assert_ne!(overflow.target, success.target);
    assert_eq!(
        function
            .block(overflow.target)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind,
        TerminatorKind::Abort
    );
    assert_eq!(incoming(function, success.target), [(add.block, success)]);
    assert!(same(inner.entity, *sum) && !same(inner.entity, outer_add.results[0]));
    assert_eq!(inner.updates.len(), 1);
    assert_eq!(inner.updates[0].origin, Origin::Source(guard.inner_name));
    assert!(same(inner.updates[0].entity, *sum));
    let [compare] = function
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(guard.condition)
                && matches!(
                    row.operation,
                    Operation::Compare {
                        operator: ComparisonOperator::GreaterThan,
                        ..
                    }
                )
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual authored guard comparison")
    };
    let Operation::Compare { left, right, .. } = compare.operation else {
        unreachable!()
    };
    let [zero] = function
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(guard.zero)
                && row.operation == Operation::Constant(ScalarConstant::Integer(0))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual authored zero")
    };
    let [zero_value @ EntityId::Value(_)] = zero.results.as_slice() else {
        panic!("actual zero value")
    };
    assert!(same(EntityId::Value(left), *sum));
    assert!(same(EntityId::Value(right), *zero_value));
    let [EntityId::Value(guard_condition)] = compare.results.as_slice() else {
        panic!("actual guard predicate")
    };
    assert_ne!(guard_condition, failure);
    let guard_term = function
        .block(compare.block)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap();
    assert_eq!(guard_term.origin, Origin::Source(guard.control));
    assert!(
        matches!(&guard_term.kind,TerminatorKind::Conditional{condition,when_true,when_false} if condition==guard_condition && when_true.target!=when_false.target)
    );
    let tracked = [
        events[0][0],
        events[0][1],
        events[0][2],
        events[1][0],
        events[1][1],
        events[1][2],
        provider_end.id,
        array_drop.id,
        drop.id,
        provider_event,
        element_end,
    ];
    let walk = |mut current, selected: Option<bool>| {
        let mut seen = std::collections::BTreeSet::new();
        let mut actual = vec![];
        let mut reached_guard = false;
        let mut reached_inner_add = false;
        let mut took_backedge = false;
        loop {
            if selected.is_some() && current == predicate.block {
                break;
            }
            assert!(
                seen.insert(current),
                "unexpected cycle on original provider path"
            );
            let block = function.block(current).unwrap();
            actual.extend(
                block
                    .instructions
                    .iter()
                    .copied()
                    .filter(|id| tracked.contains(id)),
            );
            match &block.terminator.as_ref().unwrap().kind {
                TerminatorKind::Branch(edge) => {
                    if selected.is_some() && edge.target == header {
                        assert_eq!(current, latch);
                        assert_eq!(edge, backedge);
                        assert!(block.instructions.contains(&advance.id));
                        assert!(!took_backedge);
                        took_backedge = true;
                    }
                    current = edge.target;
                }
                TerminatorKind::Conditional {
                    condition,
                    when_true,
                    when_false,
                } => {
                    if current == compare.block {
                        assert_eq!(condition, guard_condition);
                        assert!(!reached_guard);
                        assert!(
                            reached_inner_add,
                            "actual guard only after inner Add normal edge"
                        );
                        reached_guard = true;
                        current = if selected.expect("actual guard is inside the provider body") {
                            when_true.target
                        } else {
                            when_false.target
                        };
                        continue;
                    }
                    if current == add.block {
                        assert!(selected.is_some() && !reached_inner_add);
                        assert_eq!(condition, failure);
                        assert_eq!(when_true, overflow);
                        assert_eq!(when_false, success);
                        reached_inner_add = true;
                    }
                    assert!(block.instructions.iter().any(|id| {
                        let inst=function.instruction(*id).unwrap();
                        matches!(inst.operation,Operation::CheckedArithmetic{..}) &&
                        matches!(inst.results.as_slice(),[_,EntityId::Value(failure)] if failure==condition)
                    }));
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
                    current = when_false.target;
                }
                TerminatorKind::Return { .. } if selected.is_none() => break,
                other => panic!("unexpected original path {other:?}"),
            }
        }
        assert_eq!(reached_guard, selected.is_some());
        assert_eq!(reached_inner_add, selected.is_some());
        assert_eq!(took_backedge, selected.is_some());
        actual
    };
    let body = walk(when_true.target, Some(true));
    let skipped = walk(when_true.target, Some(false));
    let suffix = walk(when_false.target, None);
    println!(
        "held-inside-physical actual-loans={actual_loans:?} body-true={body:?} body-false={skipped:?} suffix={suffix:?}"
    );
    let mut expected_body = Vec::new();
    if provider_output.start() < calls[0].start() {
        expected_body.push(provider_event);
        expected_body.extend(events[0]);
    } else {
        expected_body.extend(events[0]);
        expected_body.push(provider_event);
    }
    expected_body.push(element_end);
    assert_eq!(body, expected_body);
    assert_eq!(skipped, [element_end]);
    assert_eq!(
        suffix,
        [
            provider_end.id,
            array_drop.id,
            events[1][0],
            events[1][1],
            events[1][2],
            drop.id
        ]
    );
}
