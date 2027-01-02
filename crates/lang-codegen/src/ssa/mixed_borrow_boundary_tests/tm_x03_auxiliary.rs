//! TM-X03: exact existing legal source, ordinary FE/route/physical handoff proof.
use crate::ssa::{
    model::{
        EntityId, EntityType, Function, FunctionId, Instruction, LoanId, LoanKind as SsaLoanKind,
        Operation, Origin, PlaceId, Program, TerminatorKind, ValueId,
    },
    refine::route_gate_trace,
    unit_lower::{
        compatibility_census::{Counts, observe},
        lower_scalar_unit_with_entry,
    },
    unit_lower_test_support::{analyze, parsed},
};
use lang_frontend::{
    name_resolution::{SourceUnitInput, SymbolKind},
    ownership_checking::{
        LoanKind, UnitCallArgumentOwnershipKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    },
    source::{SourceMap, Span},
    type_checking::{
        BorrowReturnOrigin, BuiltinType, ParameterMode, UnitCallTarget,
        complete_compilation_unit_types, standard_environments,
    },
};
const RAW: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/mixed_borrow/non_source_inout.ko"
));

#[test]
fn tm_x03_non_source_exclusive_handoff_ordinary_both_layouts() {
    let (provider_text, tail) = RAW.split_once("fun entry()").unwrap();
    assert_eq!(format!("{provider_text}fun entry(){tail}"), RAW);
    for rooted in [false, true] {
        // Same source split as the existing mixed_borrow fixture runner.
        let mut sources = SourceMap::new();
        let provider_text = if rooted {
            format!("package p\n{provider_text}")
        } else {
            RAW.to_owned()
        };
        let consumer_text = format!("package q\nimport p.*\nfun entry(){tail}");
        let (p, provider) = parsed(&mut sources, "provider.ko", &provider_text);
        assert_eq!(sources.source_text(p), Ok(provider_text.as_str()));
        let consumer = rooted.then(|| parsed(&mut sources, "entry.ko", &consumer_text));
        let q = consumer.as_ref().map_or(p, |(id, _)| *id);
        let consumer_file = consumer.as_ref().map_or(&provider, |(_, file)| file);
        let inputs = if rooted {
            assert_eq!(sources.source_text(q), Ok(consumer_text.as_str()));
            vec![
                SourceUnitInput::new("root", "p/provider.ko", p, &provider),
                SourceUnitInput::new("root", "q/entry.ko", q, consumer_file),
            ]
        } else {
            vec![SourceUnitInput::memory_document(p, &provider)]
        };
        let (environment, types) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
        let raw = typed.types();
        let completed = complete_compilation_unit_types(&sources, &inputs, &names, &types, raw)
            .expect("complete ordinary types");
        assert!(completed.is_same_analysis(raw));
        let product = owned.ownership();
        assert!(
            raw.diagnostics().is_empty()
                && product.diagnostics().is_empty()
                && product.deferred().is_empty()
        );
        let declaration = |name, source| {
            let rows: Vec<_> = names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|d| {
                    d.name() == name
                        && d.kind() == SymbolKind::Function
                        && d.name_span().source_id() == source
                })
                .collect();
            let [row] = rows.as_slice() else {
                panic!("one actual {name} declaration")
            };
            *row
        };
        let view = declaration("view", p);
        let entry = declaration("entry", q);
        let view_span = provider.ast().items().get(view.root()).unwrap().span();
        let entry_span = consumer_file
            .ast()
            .items()
            .get(entry.root())
            .unwrap()
            .span();
        assert_eq!(view_span.source_id(), p);
        assert_eq!(entry_span.source_id(), q);
        assert_eq!(rooted, view.source_unit() != entry.source_unit());

        let signature = raw
            .signatures()
            .declaration(view.id())
            .unwrap()
            .callable()
            .unwrap();
        let [source_formal, other_formal] = signature.parameters() else {
            panic!("two actual formals")
        };
        assert_eq!(source_formal.mode(), ParameterMode::Borrow);
        assert_eq!(other_formal.mode(), ParameterMode::Inout);
        let string = raw.types().builtin(BuiltinType::String).unwrap();
        assert_eq!(source_formal.ty(), string);
        assert_eq!(other_formal.ty(), string);
        let contract = signature
            .borrow_return()
            .expect("actual borrow result contract");
        assert_eq!(contract.origin(), BorrowReturnOrigin::Parameter(0));
        assert_eq!(sources.slice(contract.marker_span()), Ok("borrow"));
        assert_eq!(sources.slice(contract.source_span()), Ok("source"));
        assert_eq!(contract.marker_span().source_id(), p);
        let [ret] = product.borrow_return_origins() else {
            panic!("actual callee origin")
        };
        assert_eq!(ret.declaration_span(), contract.marker_span());
        assert_eq!(ret.expression().source_unit(), view.source_unit());
        assert_eq!(
            sources.slice(
                provider
                    .ast()
                    .expressions()
                    .get(ret.expression().expression())
                    .unwrap()
                    .span()
            ),
            Ok("source")
        );
        let UnitLoanTarget::Place(formal_place) = ret.origin() else {
            panic!("actual return formal")
        };
        assert!(formal_place.is_root());
        assert_eq!(formal_place.root(), source_formal.symbol().unwrap());

        let [handoff] = product.borrow_call_handoffs() else {
            panic!("one actual completed handoff")
        };
        let source = handoff.source_loan();
        let [aux] = handoff.auxiliary_loan_ends() else {
            panic!("one unrelated auxiliary retirement")
        };
        assert_eq!(source.kind(), LoanKind::Shared);
        assert_eq!(aux.kind(), LoanKind::Exclusive);
        assert_ne!(source.argument(), aux.argument());
        assert_eq!(source.call(), aux.call());
        let id = source.call();
        assert_eq!(id.source_unit(), entry.source_unit());
        let node = |expr| consumer_file.ast().expressions().get(expr).unwrap().span();
        let call_span = node(id.expression());
        assert_eq!(sources.slice(call_span), Ok("view(source, &other)"));
        assert_eq!(source.end_span(), call_span);
        assert_eq!(aux.end_span(), call_span);
        assert_eq!(
            sources.slice(node(source.argument().expression())),
            Ok("source")
        );
        assert_eq!(
            sources.slice(node(aux.argument().expression())),
            Ok("other")
        );
        assert_eq!(sources.slice(source.begin_span()), Ok("source"));
        assert_eq!(sources.slice(aux.begin_span()), Ok("&"));
        assert_eq!(source.parameter_span(), Some(source_formal.span()));
        assert_eq!(aux.parameter_span(), Some(other_formal.span()));
        let call = raw.call(id).expect("actual typed direct call");
        assert_eq!(call.target(), UnitCallTarget::Declaration(view.id()));
        assert_eq!(call.borrow_return(), Some(contract));
        assert_eq!(handoff.point(), UnitDropPoint::CallReturn(id));
        assert!(product.loans().contains(source) && product.loans().contains(aux));
        let (UnitLoanTarget::Place(source_place), UnitLoanTarget::Place(other_place)) =
            (source.target(), aux.target())
        else {
            panic!("two actual root places")
        };
        assert!(source_place.is_root() && other_place.is_root());
        assert_ne!(source_place.root(), other_place.root());
        for (place, spelling) in [(source_place, "source"), (other_place, "other")] {
            let root = place.root();
            assert_eq!(root.source_unit(), entry.source_unit());
            assert!(product.formed_owned_locals().contains(&root));
            let resolution = names.names().source_units()[root.source_unit().index()].resolution();
            let symbol = &resolution.symbols()[root.symbol().index()];
            assert_eq!(symbol.id(), root.symbol());
            assert_eq!(symbol.name(), spelling);
            assert_eq!(sources.slice(symbol.span()), Ok(spelling));
        }
        let mappings: Vec<_> = product
            .call_argument_contracts()
            .iter()
            .filter(|r| r.call() == id)
            .collect();
        let [first, second] = mappings.as_slice() else {
            panic!("actual two parameter mappings")
        };
        for (row, loan, index, kind) in [
            (*first, source, 0, UnitCallArgumentOwnershipKind::SharedLoan),
            (
                *second,
                aux,
                1,
                UnitCallArgumentOwnershipKind::ExclusiveLoan,
            ),
        ] {
            assert_eq!(row.argument(), loan.argument());
            assert_eq!(row.parameter_index(), index);
            assert_eq!(row.kind(), kind);
            assert_eq!(row.parameter_span(), loan.parameter_span());
        }
        // Handoff is the authoritative auxiliary token; no invented End.
        assert!(
            product
                .direct_call_loan_ends()
                .iter()
                .all(|row| row.loan().call() != id)
        );
        let [binding] = product.borrow_results().bindings() else {
            panic!("actual borrow val binding")
        };
        assert_eq!(binding.binding(), handoff.binding());
        assert_eq!(binding.initializer(), id);
        assert_eq!(binding.origin(), source.target());
        assert_eq!(binding.source_loan().unwrap().argument(), source.argument());
        let [end] = product.borrow_results().ends() else {
            panic!("actual binding End")
        };
        assert_eq!(end.binding(), binding.binding());
        let UnitDropPoint::AfterStatement(last_use) = end.point() else {
            panic!("actual last-use statement")
        };
        assert_eq!(last_use.source_unit(), entry.source_unit());
        let last_span = consumer_file
            .ast()
            .statements()
            .get(last_use.statement())
            .unwrap()
            .span();
        assert!(last_span.start() > call_span.end());
        assert_eq!(sources.slice(last_span), Ok("println(item)"));
        println!(
            "TM-X03 rooted={rooted}: FE clean; return={ret:?}, call={id:?}, source={source:?}, auxiliary CallReturn End={aux:?}, binding={binding:?}, result End={end:?}"
        );

        // Compare the raw FE publication to the indexed lowering receipt.
        // These observations are not an admission or a successful SSA result.
        let return_point = UnitDropPoint::CallReturn(id);
        let aux_root = other_place.root();
        let aux_origin = names.names().source_units()[aux_root.source_unit().index()]
            .resolution()
            .symbols()[aux_root.symbol().index()]
        .span();
        let old_aux = only(
            product
                .drops()
                .iter()
                .filter(|row| row.point() == return_point),
        );
        assert_eq!(old_aux.target(), UnitDropTarget::Named(aux_root));
        assert_eq!(old_aux.value_origin(), aux_origin);
        assert!(!old_aux.is_conditional_temporary());
        println!(
            "TM-X03 CallReturn inventory: drops={:?}, conditional_drops={:?}, binding_ends={:?}, loans={:?}, direct_ends={:?}, deliveries={:?}",
            product
                .drops()
                .iter()
                .filter(|row| row.point() == return_point)
                .collect::<Vec<_>>(),
            product
                .conditional_receiver_drops()
                .iter()
                .filter(|row| row.point() == return_point)
                .collect::<Vec<_>>(),
            product
                .borrow_results()
                .ends()
                .iter()
                .filter(|row| row.point() == return_point)
                .collect::<Vec<_>>(),
            product
                .loans()
                .iter()
                .filter(|row| row.call() == id)
                .collect::<Vec<_>>(),
            product
                .direct_call_loan_ends()
                .iter()
                .filter(|row| row.loan().call() == id)
                .collect::<Vec<_>>(),
            product
                .value_deliveries()
                .iter()
                .filter(|row| row.call() == id)
                .collect::<Vec<_>>(),
        );

        // One actual ordinary lower; no second route, SSA or LLVM fabricated.
        let ((lowered, routes), visited) =
            route_gate_trace::observe_partial(&[view_span, entry_span], || {
                route_gate_trace::enable_x03(entry_span);
                observe(|| {
                    lower_scalar_unit_with_entry(
                        &sources,
                        &inputs,
                        &names,
                        &types,
                        &typed,
                        &owned,
                        entry.id(),
                    )
                })
            });
        let (program, entry_id) = lowered.expect("exact approved ordinary TM-X03");
        assert!(visited, "real ordinary route selection");
        crate::ssa::verify::verify_program(&program).expect("actual SSA");
        crate::llvm::render_verified_program_with_entry(&program, entry_id).expect("actual LLVM");
        let consume = declaration("consume", p);
        let consume_span = provider.ast().items().get(consume.root()).unwrap().span();
        physical(
            &program,
            entry_id,
            &sources,
            &routes,
            [
                view_span,
                entry_span,
                consume_span,
                call_span,
                old_aux.value_origin(),
            ],
        );
    }
}

fn only<T>(mut rows: impl Iterator<Item = T>) -> T {
    let row = rows.next().expect("unique physical row");
    assert!(rows.next().is_none(), "duplicate physical row");
    row
}

fn value(i: &Instruction) -> ValueId {
    let [EntityId::Value(v)] = i.results.as_slice() else {
        panic!("one actual value result")
    };
    *v
}

fn root_for_loan(
    caller: &Function,
    loan: LoanId,
    kind: SsaLoanKind,
) -> (PlaceId, ValueId, &Instruction) {
    let begin = only(
        caller
            .instructions
            .iter()
            .filter(|i| i.results == [EntityId::Loan(loan)]),
    );
    let Operation::BorrowBegin {
        place,
        kind: actual,
    } = begin.operation
    else {
        panic!("actual root loan begin")
    };
    assert_eq!(actual, kind);
    let root = only(
        caller
            .instructions
            .iter()
            .filter(|i| i.results == [EntityId::Place(place)]),
    );
    let Operation::RootPlace { owner } = root.operation else {
        panic!("actual root place")
    };
    (place, owner, begin)
}

/// Derive owner from the cloned literal's SSA loan, not just matching its String type.
fn literal_clone(caller: &Function, sources: &SourceMap, text: &str) -> ValueId {
    let clone = only(caller.instructions.iter().filter(|i| {
        matches!(i.operation, Operation::StringClone { .. })
            && sources.slice(i.origin.span()).ok() == Some(text)
    }));
    let Operation::StringClone { source } = clone.operation else {
        unreachable!()
    };
    let (_, original, _) = root_for_loan(caller, source, SsaLoanKind::Shared);
    let literal = only(
        caller
            .instructions
            .iter()
            .filter(|i| i.results == [EntityId::Value(original)]),
    );
    let spelling = text
        .strip_prefix('"')
        .unwrap()
        .strip_suffix(".clone()")
        .unwrap()
        .strip_suffix('"')
        .unwrap();
    assert!(
        matches!(&literal.operation, Operation::StringLiteral { bytes, .. } if bytes == spelling.as_bytes())
    );
    value(clone)
}

fn physical(
    program: &Program,
    entry_id: FunctionId,
    sources: &SourceMap,
    routes: &Counts,
    [
        view_span,
        entry_span,
        consume_span,
        call_span,
        aux_drop_origin,
    ]: [Span; 5],
) {
    let module = program.module(entry_id.module()).unwrap();
    let caller = module.function(entry_id).unwrap();
    assert_eq!(caller.origin, Origin::Source(entry_span));
    let view = only(
        module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(view_span)),
    );
    let consume = only(
        module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(consume_span)),
    );
    for actor in [caller, view] {
        let span = actor.origin.span();
        let key = (actor.name.clone(), span.start(), span.end());
        let chosen = routes
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
            .collect::<Vec<_>>();
        assert_eq!(
            chosen,
            ["refine"],
            "source-qualified actual actor {:?}, routes {routes:?}",
            actor.id()
        );
    }
    assert_ne!(view.id(), caller.id());
    assert_ne!(consume.id(), view.id());
    assert_eq!(view.borrow_return, Some(0));
    let [provider_block] = view.blocks.as_slice() else {
        panic!("exact identity provider")
    };
    let [EntityId::Loan(formal_source), EntityId::Loan(formal_aux)] =
        provider_block.parameters.as_slice()
    else {
        panic!("actual Shared and Exclusive incoming parameters")
    };
    let [string] = view.return_types.as_slice() else {
        panic!("one return type")
    };
    assert_ne!(formal_source, formal_aux);
    assert_eq!(
        view.entity(EntityId::Loan(*formal_source)).unwrap().ty,
        EntityType::Loan {
            kind: SsaLoanKind::Shared,
            target: *string
        }
    );
    assert_eq!(
        view.entity(EntityId::Loan(*formal_aux)).unwrap().ty,
        EntityType::Loan {
            kind: SsaLoanKind::Exclusive,
            target: *string
        }
    );
    assert!(
        matches!(provider_block.terminator.as_ref().unwrap().kind, TerminatorKind::BorrowReturn { loan } if loan == *formal_source)
    );
    assert!(
        view.instructions.is_empty(),
        "provider cannot retire, mutate or otherwise use the incoming aux"
    );

    let [block] = caller.blocks.as_slice() else {
        panic!("exact straight-line caller")
    };
    let position = |i: &Instruction| {
        only(
            block
                .instructions
                .iter()
                .enumerate()
                .filter_map(|(n, id)| (*id == i.id).then_some(n)),
        )
    };
    let call = only(
        caller
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::BorrowCall { .. })),
    );
    assert_eq!(call.origin, Origin::Source(call_span));
    let Operation::BorrowCall {
        callee,
        arguments,
        source,
    } = &call.operation
    else {
        unreachable!()
    };
    assert_eq!(*callee, view.id());
    let [EntityId::Loan(original), EntityId::Loan(aux)] = arguments.as_slice() else {
        panic!("real parameter-ordered source + unrelated inout")
    };
    assert_eq!(source, original);
    let [EntityId::Loan(result)] = call.results.as_slice() else {
        panic!("actual Shared borrow result")
    };
    assert!(original != aux && original != result && aux != result);
    for (loan, kind) in [
        (*original, SsaLoanKind::Shared),
        (*aux, SsaLoanKind::Exclusive),
        (*result, SsaLoanKind::Shared),
    ] {
        assert_eq!(
            caller.entity(EntityId::Loan(loan)).unwrap().ty,
            EntityType::Loan {
                kind,
                target: *string
            }
        );
    }
    let (_, source_owner, source_begin) = root_for_loan(caller, *original, SsaLoanKind::Shared);
    let (aux_place, aux_owner, aux_begin) = root_for_loan(caller, *aux, SsaLoanKind::Exclusive);
    assert_ne!(source_owner, aux_owner);
    assert_eq!(
        source_owner,
        literal_clone(caller, sources, r#""kept".clone()"#)
    );
    assert_eq!(
        aux_owner,
        literal_clone(caller, sources, r#""other".clone()"#)
    );
    assert!(position(source_begin) < position(aux_begin) && position(aux_begin) < position(call));
    let end = |loan| {
        only(
            caller
                .instructions
                .iter()
                .filter(|i| i.operation == Operation::BorrowEnd { loan }),
        )
    };
    let aux_end = end(*aux);
    assert_eq!(aux_end.origin.span(), call_span);
    let take = only(caller.instructions.iter().filter(|i| {
        i.operation
            == Operation::RootPlaceTake {
                owner: aux_owner,
                place: aux_place,
            }
    }));
    let retrieved = value(take);
    let old_drop = only(
        caller
            .instructions
            .iter()
            .filter(|i| i.operation == Operation::Drop { owner: retrieved }),
    );
    let replacement = literal_clone(caller, sources, r#""changed".clone()"#);
    let replacement_row = only(
        caller
            .instructions
            .iter()
            .filter(|i| i.results == [EntityId::Value(replacement)]),
    );
    assert!(position(call) < position(aux_end) && position(aux_end) < position(take));
    // The original String is retired at the actual FE CallReturn
    // point, not after computing the RHS of the next statement.
    assert_eq!(old_drop.origin, Origin::Source(aux_drop_origin));
    assert!(position(take) < position(old_drop) && position(old_drop) < position(replacement_row));
    let print = only(
        caller
            .instructions
            .iter()
            .filter(|i| i.operation == Operation::PrintString { value: *result }),
    );
    let result_end = end(*result);
    let source_end = end(*original);
    let consume_call = |owner| {
        only(caller.instructions.iter().filter(|i| matches!(&i.operation, Operation::DirectCall {callee,receiver:None,arguments} if *callee==consume.id() && arguments == &[EntityId::Value(owner)])))
    };
    let changed_use = consume_call(replacement);
    let source_use = consume_call(source_owner);
    assert_eq!(
        sources.slice(changed_use.origin.span()),
        Ok("consume(other)")
    );
    assert_eq!(
        sources.slice(source_use.origin.span()),
        Ok("consume(source)")
    );
    assert!(position(old_drop) < position(print) && position(print) < position(result_end));
    assert!(position(result_end) < position(source_end));
    assert!(position(source_end) < position(source_use));
    assert!(
        position(print) < position(changed_use) && position(changed_use) < position(source_use)
    );
    for owner in [source_owner, aux_owner, replacement] {
        assert!(
            caller
                .instructions
                .iter()
                .all(|i| i.operation != Operation::Drop { owner }),
            "source/aux replacement ownership is transferred or taken back, no duplicate caller Drop"
        );
    }
    println!(
        "TM-X03 ordinary actors {:?}/{:?}: call {:?}, exact Shared/Exclusive source and aux {:?}/{:?}; End {:?}, writeback {:?}, replacement {:?}, print {:?}, result End {:?}, source End {:?}, consumers {:?}/{:?}",
        view.id(),
        caller.id(),
        call.id,
        original,
        aux,
        aux_end.id,
        take.id,
        replacement_row.id,
        print.id,
        result_end.id,
        source_end.id,
        changed_use.id,
        source_use.id
    );
}
