//! SPEC-1498 LevelDB original current receiver Map field result.
use super::{
    canonical_std_graph::{fingerprint, register_standard},
    observe,
};
use crate::{
    llvm::render_verified_program_with_entry_plan,
    native::{NativeObjectErrorKind, owned_unit_process_program},
    ssa::{
        model::{
            EntityId, EntityType, Function, Instruction, InstructionId, LoanId, LoanKind,
            Operation, Origin, PlaceAccess, TerminatorKind,
        },
        refine::route_gate_trace::map_boundary,
        verify::verify_program,
    },
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    name_resolution::SymbolKind,
    ownership_checking::{BorrowBindingStorage, UnitLoanTarget, owned_compilation_unit_view},
    parser::{Expression, Item, NameMarker},
    source::{SourceMap, Span},
    type_checking::{
        BuiltinType, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitTypeKind,
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};

const RAW: &str = include_str!("v1_leveldb_this_map/direct.ko.in");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Case {
    Original,
    Renamed,
    MutableField,
    Inout,
    Conditional,
    Grouped,
}

#[test]
fn v1_leveldb_this_map_lexical_binding_strict_original() {
    assert_eq!(RAW.len(), 301);
    assert_eq!(fingerprint(RAW), 0x36fb3c79517133f0);
    inspect_cases([
        (Case::Original, RAW.to_owned()),
        (
            Case::Renamed,
            RAW.replace("latest", "table")
                .replace("emit", "write")
                .replace("value", "borrowed"),
        ),
    ]);
}

#[test]
fn v1_leveldb_this_map_lexical_binding_keeps_adjacent_guards() {
    // SPEC-1563 can admit these through the ordinary field-place route.
    // Preserve the authored controls; a former narrow rejection is not a
    // current language rejection. Authenticate the actual route and product.
    inspect_cases([
        (Case::MutableField, RAW.replace("val latest", "var latest")),
        (
            Case::Inout,
            RAW.replace("fun emit()", "inout fun emit()")
                .replace("val state = Replay", "var state = Replay"),
        ),
    ]);
}

#[test]
fn v1_leveldb_this_map_lexical_binding_earlier_shape_controls() {
    inspect_cases([
        (
            Case::Conditional,
            RAW.replace("fun emit()", "fun emit(flag: Boolean)")
                .replace("state.emit()", "state.emit(true)")
                .replace(
                    "        borrow val value",
                    "        if (flag) {\n        borrow val value",
                )
                .replace(
                    "        println(value)",
                    "        println(value)\n        }",
                ),
        ),
        (
            Case::Grouped,
            RAW.replace("this.latest.requireValue", "(this.latest).requireValue"),
        ),
    ]);
}

fn inspect_cases(cases: [(Case, String); 2]) {
    let mut failures = Vec::new();
    for (case, raw) in cases {
        let packaged = format!("package app\n{raw}");
        if case == Case::Original {
            assert_eq!(packaged.len(), 313);
            assert_eq!(fingerprint(&packaged), 0xa20ef177a1362ba1);
        }
        for (root, path, text) in [
            ("single", "main.ko", raw.as_str()),
            ("src", "app/Main.ko", packaged.as_str()),
        ] {
            println!(
                "Row13 {case:?} {root}: authored bytes={} fnv={:#x}",
                text.len(),
                fingerprint(text)
            );
            // Observe all authored cases/layouts even if one fails. No failed
            // assertion is converted into a successful selector.
            if std::panic::catch_unwind(|| inspect(case, root, path, text)).is_err() {
                failures.push((case, root));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "Row13 unresolved/invalid: {failures:?}"
    );
}

fn inspect(case: Case, root: &str, path: &str, text: &str) {
    let mut sources = SourceMap::new();
    let source = sources.add_source(path, text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root, path, source)];
    let (mut names, mut env) = standard_environments();
    register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
    let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
    let names = snapshot.validated_names().expect("actual names");
    let sources = snapshot.sources();
    assert_eq!(sources.source_text(source), Ok(text));
    let inputs = snapshot.inputs();
    let [input] = inputs
        .iter()
        .filter(|r| r.source_id() == source)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored source");
    };
    let ast = input.parsed().ast();
    let raw_types = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
    assert!(
        raw_types.diagnostics().is_empty(),
        "{text}: {:?}",
        raw_types.diagnostics()
    );
    complete_compilation_unit_types(sources, &inputs, names, &env, &raw_types).unwrap();
    let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &env, raw_types)
        .unwrap()
        .into_result()
        .expect("ordinary ownership");
    assert!(
        owned.diagnostics().is_empty() && owned.deferred().is_empty(),
        "{text}: {:?} {:?}",
        owned.diagnostics(),
        owned.deferred()
    );
    let owned = owned.validate().unwrap();
    let view = owned_compilation_unit_view(sources, &inputs, names, &env, &typed, &owned).unwrap();
    let typed = view.types();
    let owned = view.ownership();
    let [main] = names
        .names()
        .index()
        .declarations()
        .iter()
        .filter(|row| {
            row.name_span().source_id() == source
                && row.name() == "main"
                && row.kind() == SymbolKind::Function
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored main");
    };
    let unit = main.source_unit();
    let [map] = typed
        .map_require_values()
        .iter()
        .filter(|row| row.expression().source_unit() == unit)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual authored map intrinsic");
    };
    let call = map.expression();
    let receiver = map.receiver();
    let key = map.key();
    let string = typed
        .types()
        .builtin(BuiltinType::String)
        .expect("actual String");
    assert_eq!(map.key_type(), string);
    assert_eq!(map.value_type(), string);
    assert_eq!(typed.expression_type(call), Some(string));
    assert_eq!(typed.expression_type(key), Some(string));
    let map_type = typed
        .expression_type(receiver)
        .expect("actual receiver type");
    assert!(matches!(typed.types().get(map_type),
        Some(UnitTypeKind::Intrinsic { constructor: lang_frontend::type_checking::IntrinsicTypeConstructor::MutableMap, arguments })
            if arguments.as_slice() == [string, string]));
    let span = |id: lang_frontend::type_checking::UnitExpressionId| {
        assert_eq!(id.source_unit(), unit);
        ast.expressions().get(id.expression()).unwrap().span()
    };
    let [binding] = owned
        .borrow_results()
        .bindings()
        .iter()
        .filter(|row| row.initializer() == call)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual result binding");
    };
    println!(
        "Row13 {case:?} {root}: map={map:?} binding={binding:?} loans={:?}",
        owned
            .loans()
            .iter()
            .filter(|row| row.call() == call)
            .collect::<Vec<_>>()
    );
    // Reauthenticate the source even when the ordinary route replaces
    // the former narrow special case. Grouping may wrap the projection;
    // the descriptor and loan continue to name the actual operand.
    assert_eq!(binding.storage(), BorrowBindingStorage::BorrowedStorage);
    assert_eq!(binding.source_loan().unwrap().call(), call);
    assert_eq!(binding.source_loan().unwrap().argument(), receiver);
    let mut projection_id = receiver;
    while let Expression::Group { expression } = ast
        .expressions()
        .get(projection_id.expression())
        .unwrap()
        .payload()
    {
        projection_id = lang_frontend::type_checking::UnitExpressionId::new(unit, *expression);
    }
    let projection = typed.aggregate_projection(projection_id).unwrap();
    assert_eq!(projection.expression(), projection_id);
    assert_eq!(projection.kind(), UnitAggregateProjectionKind::Field);
    assert_eq!(projection.ty(), map_type);
    let [owner] = names
        .names()
        .index()
        .declarations()
        .iter()
        .filter(|row| {
            row.name() == "Replay"
                && row.name_span().source_id() == source
                && row.kind() == SymbolKind::Classifier
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual lexical receiver class")
    };
    match projection.receiver() {
        UnitAggregateProjectionReceiver::This(declaration) => assert_eq!(declaration, owner.id()),
        UnitAggregateProjectionReceiver::Expression(actual) => {
            assert_eq!(actual.source_unit(), unit);
            assert!(matches!(
                ast.expressions()
                    .get(actual.expression())
                    .unwrap()
                    .payload(),
                Expression::This
            ));
            let ty = typed.expression_type(actual).unwrap();
            assert!(matches!(typed.types().get(ty),
                Some(UnitTypeKind::Nominal { declaration, arguments }) if *declaration == owner.id() && arguments.is_empty()));
        }
    }
    let nominal = typed
        .signatures()
        .declaration(owner.id())
        .unwrap()
        .nominal()
        .unwrap();
    let [field] = nominal.fields() else {
        panic!("one actual Map field")
    };
    assert_eq!(field.symbol(), projection.field());
    assert_eq!(field.ty(), map_type);
    assert!(
        matches!(binding.origin(), UnitLoanTarget::Place(place) if place.root()==projection.field() && place.is_root())
    );
    let [receiver_loan, key_loan] = [receiver, key].map(|argument| {
        let [row] = owned
            .loans()
            .iter()
            .filter(|row| row.call() == call && row.argument() == argument)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact Shared source for {argument:?}")
        };
        assert_eq!(
            row.kind(),
            lang_frontend::ownership_checking::LoanKind::Shared
        );
        assert_eq!(row.begin_span(), span(argument));
        assert_eq!(row.end_span(), span(call));
        row
    });
    assert_eq!(receiver_loan.target(), binding.origin());
    assert_eq!(key_loan.target(), &UnitLoanTarget::Temporary(key));
    assert_eq!(
        owned
            .loans()
            .iter()
            .filter(|row| row.call() == call)
            .count(),
        2
    );
    assert_eq!(
        owned
            .borrow_results()
            .ends()
            .iter()
            .filter(|r| r.binding() == binding.binding())
            .count(),
        1
    );
    let [method_span] = ast
        .items()
        .iter()
        .filter_map(|(_, item)| match item.payload() {
            Item::Function {
                name: NameMarker::Present(name),
                ..
            } if matches!(sources.slice(*name), Ok("emit" | "write")) => Some(item.span()),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored receiver method")
    };
    for id in [call, receiver, key, projection_id] {
        let actual = span(id);
        assert_eq!(actual.source_id(), source);
        assert!(method_span.start() <= actual.start() && actual.end() <= method_span.end());
    }
    let ((lowered, routes), events) = map_boundary::observe(source, call, key, || {
        observe(|| owned_unit_process_program(&view, main.id().into()))
    });
    println!("Row13 {case:?} {root}: events={events:?} routes={routes:?}");
    let admitted = events
        .iter()
        .filter(|event| {
            matches!(
                event.stage,
                "subset-field-map-binding" | "subset-direct-this-map-binding"
            ) && event.expression == call
                && event.accepted == Some(true)
        })
        .collect::<Vec<_>>();
    // An actual ordinary gate supersedes the old fallback. Do not
    // require the short-circuited old gate to have been visited. If an
    // adjacent case does visit that narrow fallback, its original guard
    // must still reject it; only the independently observed ordinary
    // field admission can authorize that positive.
    if !matches!(case, Case::Original | Case::Renamed) {
        assert!(
            events
                .iter()
                .all(|event| event.stage != "subset-direct-this-map-binding"
                    || event.expression != call
                    || event.accepted == Some(false)),
            "old narrow guard must stay excluded: {events:?}"
        );
    }
    match lowered {
        Ok((program, plan)) => {
            assert_eq!(
                admitted.len(),
                1,
                "one actual successful field admission: {events:?}"
            );
            verify_program(&program).expect("actual ordinary SSA");
            render_verified_program_with_entry_plan(&program, plan).expect("actual LLVM");
            let [method] = program
                .modules
                .iter()
                .flat_map(|m| &m.functions)
                .filter(|f| f.origin == Origin::Source(method_span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact emitted receiver method")
            };
            let origin = (method.name.clone(), method_span.start(), method_span.end());
            assert!(
                routes.get("refine").is_some_and(|r| r.contains(&origin)),
                "{routes:?}"
            );
            assert!(
                routes
                    .iter()
                    .all(|(&label, rows)| label == "refine" || !rows.contains(&origin))
            );
            let flag_span = (case == Case::Conditional).then(|| {
                let [flag_span] = ast
                    .expressions()
                    .iter()
                    .filter_map(|(_, node)| {
                        (matches!(node.payload(), Expression::Name)
                            && sources.slice(node.span()) == Ok("flag")
                            && method_span.start() <= node.span().start()
                            && node.span().end() <= method_span.end())
                        .then_some(node.span())
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual flag use")
                };
                flag_span
            });
            physical(
                method,
                span(call),
                span(receiver),
                span(key),
                case,
                flag_span,
            );
            println!(
                "Row13 {case:?} {root}: STRICT verified Refine + physical; native not executed"
            );
        }
        Err(error) => {
            println!("Row13 {case:?} {root}: failed lowering {error:?}");
            assert_eq!(
                error.kind(),
                NativeObjectErrorKind::UnsupportedSource,
                "{error:?}"
            );
            assert_eq!(
                error.to_string(),
                "native object UnsupportedSource: frontend lowering failed with UnsupportedNode"
            );
            assert!(error.diagnostic().is_none());
            let failure = error.span().expect("source-qualified unsupported shape");
            assert_eq!(failure.source_id(), source);
            // Preserve the exact observation and do not make a former
            // fallback boundary into a passing current support assertion.
            panic!("Row13 {case:?} {root}: OBSERVED_UNSUPPORTED at {failure:?}; not verified");
        }
    }
}

fn physical(
    method: &Function,
    call: Span,
    receiver: Span,
    key: Span,
    case: Case,
    flag_span: Option<Span>,
) {
    let entry = method.block(method.entry_block().expect("entry")).unwrap();
    let EntityId::Loan(incoming) = entry.parameters[0] else {
        panic!("incoming receiver loan");
    };
    let expected_kind = if case == Case::Inout {
        LoanKind::Exclusive
    } else {
        LoanKind::Shared
    };
    assert!(matches!(
        method.entity(EntityId::Loan(incoming)).unwrap().ty,
        EntityType::Loan { kind, .. } if kind == expected_kind
    ));
    let true_path;
    let aliases;
    let rows = if case == Case::Conditional {
        let [_, flag] = entry.parameters.as_slice() else {
            panic!("incoming receiver and Boolean flag")
        };
        let flag_span = flag_span.expect("actual authored conditional flag");
        let (yes, yes_aliases, yes_read) = conditional_path(method, *flag, flag_span, true);
        let (no, _, no_read) = conditional_path(method, *flag, flag_span, false);
        assert_eq!(yes_read, no_read, "both paths evaluate the same condition");
        // The false edge has no authored body. The only possible instruction
        // on its whole path is the exact flag read used by the branch (or
        // nothing when the parameter is already a Value). Jumps/Unit return
        // are checked separately by conditional_path. Fail closed on any
        // other instruction, even apparently pure or unrelated operations.
        assert_eq!(
            no.iter().map(|row| row.id).collect::<Vec<_>>(),
            no_read.into_iter().collect::<Vec<_>>(),
            "false path may only read its actual flag: {no:?}"
        );
        assert_eq!(
            method
                .instructions
                .iter()
                .filter(|row| matches!(row.operation, Operation::MapRequireValue { .. }))
                .count(),
            1
        );
        true_path = yes;
        aliases = yes_aliases;
        true_path.as_slice()
    } else {
        assert_eq!(method.blocks.len(), 1, "straight lexical receiver body");
        assert_eq!(entry.parameters.as_slice(), [EntityId::Loan(incoming)]);
        true_path = method.instructions.iter().collect();
        aliases = std::collections::BTreeMap::new();
        true_path.as_slice()
    };
    let incoming_alias =
        |loan| canonical(&aliases, EntityId::Loan(loan)) == EntityId::Loan(incoming);
    let producer = |id| {
        let [(n, row)] = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.results.as_slice() == [id])
            .collect::<Vec<_>>()[..]
        else {
            panic!("one physical producer {id:?}");
        };
        (n, row)
    };
    let end = |loan: LoanId| {
        let [(n, _)] = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.operation == Operation::BorrowEnd { loan })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one physical end {loan:?}");
        };
        n
    };
    let [(lookup_at, lookup)] = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| matches!(r.operation, Operation::MapRequireValue { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one physical map lookup");
    };
    let Operation::MapRequireValue {
        source: source_loan,
        key: EntityId::Loan(key_loan),
    } = lookup.operation
    else {
        panic!("exact lookup loan operands");
    };
    let [EntityId::Loan(result)] = lookup.results.as_slice() else {
        panic!("actual map result loan");
    };
    assert!(
        matches!(lookup.origin, Origin::Source(s) if s.source_id()==call.source_id() && s.start()<=call.start() && s.end()>=call.end())
    );
    let (source_at, source) = producer(EntityId::Loan(source_loan));
    assert!(
        matches!(source.operation, Operation::SharedHeapFieldLoan { base, field: 0 }
        if incoming_alias(base))
    );

    assert_eq!(source.origin, Origin::Source(receiver));
    let (key_at, key_row) = producer(EntityId::Loan(key_loan));
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = key_row.operation
    else {
        panic!("key loan");
    };
    let (place_at, place_row) = producer(EntityId::Place(place));
    let Operation::RootPlace { owner } = place_row.operation else {
        panic!("key owner");
    };
    let (literal_at, literal) = producer(EntityId::Value(owner));
    assert!(matches!(&literal.operation, Operation::StringLiteral{bytes,..} if bytes == b"a"));
    assert_eq!(literal.origin, Origin::Source(key));
    assert!(
        source_at < literal_at && literal_at < place_at && place_at < key_at && key_at < lookup_at
    );
    let [(print_at, print)] = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| matches!(r.operation, Operation::PrintString { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one physical result print");
    };
    let Operation::PrintString { value } = print.operation else {
        unreachable!()
    };
    if value != *result {
        let (child_at, child) = producer(EntityId::Loan(value));
        assert_eq!(
            child.operation,
            Operation::SharedReborrow { source: *result }
        );
        assert!(
            lookup_at < child_at
                && child_at < print_at
                && print_at < end(value)
                && end(value) < end(*result)
        );
    }
    let [(key_drop, _)] = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.operation == Operation::Drop { owner })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one temp key cleanup");
    };
    assert!(
        lookup_at < end(key_loan)
            && end(key_loan) < key_drop
            && key_drop < print_at
            && print_at < end(*result)
            && end(*result) < end(source_loan)
    );
    assert!(
        !rows
            .iter()
            .any(|r| matches!(r.operation, Operation::BorrowEnd { loan } if incoming_alias(loan)))
    );
    assert_eq!(
        rows.iter()
            .filter(|r| matches!(r.operation, Operation::Drop { .. }))
            .count(),
        1
    );
}

// Trace only the actual straight paths of the authored single conditional.
// Block arguments may carry the incoming receiver or Boolean value; keep
// their exact origin rather than identify a condition from output ordering.
fn canonical(
    aliases: &std::collections::BTreeMap<EntityId, EntityId>,
    mut entity: EntityId,
) -> EntityId {
    for _ in 0..=aliases.len() {
        let Some(next) = aliases.get(&entity) else {
            return entity;
        };
        if *next == entity {
            return entity;
        }
        entity = *next;
    }
    panic!("cyclic SSA argument identity")
}

fn conditional_path(
    method: &Function,
    flag: EntityId,
    flag_span: Span,
    take: bool,
) -> (
    Vec<&Instruction>,
    std::collections::BTreeMap<EntityId, EntityId>,
    Option<InstructionId>,
) {
    let mut block = method.entry_block().unwrap();
    let mut visited = std::collections::BTreeSet::new();
    let mut aliases = std::collections::BTreeMap::new();
    let mut rows = Vec::new();
    let mut split = false;
    let mut flag_read = None;
    loop {
        assert!(visited.insert(block), "acyclic authored if");
        let current = method.block(block).unwrap();
        rows.extend(
            current
                .instructions
                .iter()
                .map(|id| method.instruction(*id).unwrap()),
        );
        let edge = match &current.terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(edge) => edge,
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                assert!(!split, "one actual condition");
                split = true;
                let condition = canonical(&aliases, EntityId::Value(*condition));
                let flag = canonical(&aliases, flag);
                if condition != flag {
                    let [read] = rows
                        .iter()
                        .filter(|row| row.results.as_slice() == [condition])
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one actual read of Boolean flag")
                    };
                    assert!(
                        matches!(read.operation, Operation::Read { source: PlaceAccess::Loan(loan) }
                        if canonical(&aliases, EntityId::Loan(loan)) == flag)
                    );
                    assert_eq!(read.origin, Origin::Source(flag_span));
                    flag_read = Some(read.id);
                }
                assert_ne!(when_true.target, when_false.target);
                if take { when_true } else { when_false }
            }
            TerminatorKind::Return { values } => {
                assert!(values.is_empty(), "Unit exits");
                assert!(split, "actual flag split reached");
                return (rows, aliases, flag_read);
            }
            other => panic!("unexpected conditional route terminator {other:?}"),
        };
        let target = method.block(edge.target).unwrap();
        assert_eq!(target.parameters.len(), edge.arguments.len());
        let mappings = target
            .parameters
            .iter()
            .zip(&edge.arguments)
            .map(|(&formal, &actual)| (formal, canonical(&aliases, actual)))
            .collect::<Vec<_>>();
        aliases.extend(mappings);
        block = target.id;
    }
}
