//! SPEC-1498 LevelDB original current receiver Map field result.
use super::{
    canonical_std_graph::{fingerprint, register_standard},
    observe,
};
use crate::{
    llvm::render_verified_program_with_entry_plan,
    native::{NativeObjectErrorKind, owned_unit_process_program},
    ssa::{
        model::{EntityId, EntityType, Function, LoanId, LoanKind, Operation, Origin},
        refine::route_gate_trace::map_boundary,
        verify::verify_program,
    },
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    name_resolution::SymbolKind,
    ownership_checking::{BorrowBindingStorage, UnitLoanTarget, owned_compilation_unit_view},
    parser::{Item, NameMarker},
    source::{SourceMap, Span},
    type_checking::{
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};

const RAW: &str = include_str!("v1_leveldb_this_map/direct.ko.in");

#[test]
fn v1_leveldb_this_map_lexical_binding_strict_original() {
    assert_eq!(RAW.len(), 301);
    assert_eq!(fingerprint(RAW), 0x36fb3c79517133f0);
    for raw in [
        RAW.to_owned(),
        RAW.replace("latest", "table")
            .replace("emit", "write")
            .replace("value", "borrowed"),
    ] {
        inspect(&raw, Some(true));
    }
}

#[test]
fn v1_leveldb_this_map_lexical_binding_keeps_adjacent_guards() {
    // These exact direct-field cases reach the new admission; a missing
    // gate is itself a regression, not a successful rejection witness.
    for raw in [
        RAW.replace("val latest", "var latest"),
        RAW.replace("fun emit()", "inout fun emit()")
            .replace("val state = Replay", "var state = Replay"),
    ] {
        inspect(&raw, Some(false));
    }
}

#[test]
fn v1_leveldb_this_map_lexical_binding_earlier_shape_controls() {
    // These neighbors can be excluded by an earlier subset gate. If the new
    // gate is absent, separately require a real source-qualified unsupported
    // lowering (not a vacuous absence or an internal/verifier failure).
    for raw in [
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
        RAW.replace("this.latest.requireValue", "(this.latest).requireValue"),
    ] {
        inspect(&raw, None);
    }
}

fn inspect(raw: &str, expected_gate: Option<bool>) {
    let strict = expected_gate == Some(true);
    let packaged = format!("package app\n{raw}");
    if raw == RAW {
        assert_eq!(packaged.len(), 313);
        assert_eq!(fingerprint(&packaged), 0xa20ef177a1362ba1);
    }
    for (root, path, text) in [
        ("single", "main.ko", raw),
        ("src", "app/Main.ko", packaged.as_str()),
    ] {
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
        let view =
            owned_compilation_unit_view(sources, &inputs, names, &env, &typed, &owned).unwrap();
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
        if strict {
            assert_eq!(binding.storage(), BorrowBindingStorage::BorrowedStorage);
            assert_eq!(binding.source_loan().unwrap().call(), call);
            assert_eq!(binding.source_loan().unwrap().argument(), receiver);
            let projection = typed.aggregate_projection(receiver).unwrap();
            assert!(
                matches!(binding.origin(), UnitLoanTarget::Place(place) if place.root()==projection.field() && place.is_root())
            );
            let rows = owned
                .loans()
                .iter()
                .filter(|row| row.call() == call && row.argument() == receiver)
                .collect::<Vec<_>>();
            let [row] = rows.as_slice() else {
                panic!("one actual Shared field source");
            };
            assert_eq!(row.target(), binding.origin());
            assert_eq!(
                row.kind(),
                lang_frontend::ownership_checking::LoanKind::Shared
            );
            assert_eq!(row.begin_span(), span(receiver));
            assert_eq!(row.end_span(), span(call));
            assert_eq!(
                owned
                    .borrow_results()
                    .ends()
                    .iter()
                    .filter(|r| r.binding() == binding.binding())
                    .count(),
                1
            );
        }
        let ((lowered, routes), events) = map_boundary::observe(source, call, key, || {
            observe(|| owned_unit_process_program(&view, main.id().into()))
        });
        let admissions = events
            .iter()
            .filter(|event| event.stage == "subset-direct-this-map-binding")
            .collect::<Vec<_>>();
        match (expected_gate, admissions.as_slice()) {
            (Some(expected), [gate]) => assert_eq!(gate.accepted, Some(expected)),
            (None, [gate]) => assert_eq!(gate.accepted, Some(false)),
            (None, []) => assert!(
                lowered.is_err(),
                "earlier shape control had no rejection or direct-this gate: {events:?}"
            ),
            _ => panic!("expected actual unique direct-this gate: {events:?}"),
        }
        match lowered {
            Ok((program, plan)) => {
                verify_program(&program).expect("actual ordinary SSA");
                render_verified_program_with_entry_plan(&program, plan).expect("actual LLVM");
                if strict {
                    let [method_span] = ast
                        .items()
                        .iter()
                        .filter_map(|(_, item)| match item.payload() {
                            Item::Function {
                                name: NameMarker::Present(name),
                                ..
                            } if matches!(sources.slice(*name), Ok("emit" | "write")) => {
                                Some(item.span())
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one authored method");
                    };
                    let [method] = program
                        .modules
                        .iter()
                        .flat_map(|m| &m.functions)
                        .filter(|f| f.origin == Origin::Source(method_span))
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one exact emitted receiver method");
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
                    physical(method, span(call), span(receiver), span(key));
                }
            }
            Err(error) => {
                assert!(!strict, "original must lower: {error:?}");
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
                assert_eq!(
                    error
                        .span()
                        .expect("source-qualified unsupported shape")
                        .source_id(),
                    source
                );
            }
        }
    }
}
fn physical(method: &Function, call: Span, receiver: Span, key: Span) {
    let [entry] = method.blocks.as_slice() else {
        panic!("straight lexical receiver body");
    };
    let [EntityId::Loan(incoming)] = entry.parameters.as_slice() else {
        panic!("sole incoming receiver loan");
    };
    assert!(matches!(
        method.entity(EntityId::Loan(*incoming)).unwrap().ty,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        }
    ));
    let rows = &method.instructions;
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
    assert_eq!(
        source.operation,
        Operation::SharedHeapFieldLoan {
            base: *incoming,
            field: 0
        }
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
            .any(|r| r.operation == Operation::BorrowEnd { loan: *incoming })
    );
    assert_eq!(
        rows.iter()
            .filter(|r| matches!(r.operation, Operation::Drop { .. }))
            .count(),
        1
    );
}
