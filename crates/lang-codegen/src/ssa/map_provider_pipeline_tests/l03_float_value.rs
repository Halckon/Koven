//! One L03 representative: unchanged String key and ordinary owning Map iterator,
//! replacing only String value with Copyable Float. Diagnostic, not claimed support.
use crate::{
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::{
        model::*, refine::route_gate_trace, unit_lower::compatibility_census::observe,
        verify::verify_program,
    },
};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{
        LoanKind as FeLoanKind, MapIterationComponent, OwnershipBindingKind, UnitDropTarget,
        UnitIterationExitKind, UnitIterationSourceAccess, UnitLoanTarget,
    },
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId},
};
use std::collections::{BTreeMap, BTreeSet};

fn only<T>(mut values: impl Iterator<Item = T>) -> T {
    let first = values.next().expect("one real observation");
    assert!(values.next().is_none(), "duplicate observation");
    first
}

#[test]
#[ignore = "L03 Float value same-provider diagnostic, report actual route or precise first lower error"]
fn l03_string_key_float_value_own_map_both_layouts() {
    let [("map", original, _), _] = super::sources() else {
        panic!("original fixed Map fixture")
    };
    let mut source = original.to_owned();
    // Retain ownership, key bytes/order, provider, zero/nonzero driver and call sites.
    for (old, new, count) in [
        ("value: String", "value: Float", 1),
        ("println(value)", "println(\"${value}\")", 1),
        ("<String, String>", "<String, Float>", 4),
        ("\"first\".clone()", "1.25f", 1),
        ("\"second\".clone()", "-0.5f", 1),
    ] {
        assert_eq!(source.matches(old).count(), count);
        source = source.replace(old, new);
    }
    let source = format!("package app\n{source}");
    for label in ["memory", "rooted"] {
        let unit = match label {
            "memory" => UnitSource::analyze("app/l03-map.ko", &source),
            "rooted" => UnitSource::analyze_rooted("app/l03-map.ko", &source),
            _ => unreachable!("fixed layout labels"),
        }
        .expect("current legal same-contract FE");
        unit.assert_frontend_clean();
        let source_id = unit.parsed().source_id();
        assert_eq!(unit.sources().source_text(source_id), Ok(source.as_str()));
        let typed = unit.types();
        let owned = unit.ownership();
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        let scan = unit.declaration("scan", SymbolKind::Function);
        let read = unit.declaration("read", SymbolKind::Function);
        let entry = unit.declaration("entry", SymbolKind::Function);
        let scan_span = unit.declaration_span(scan);
        let read_span = unit.declaration_span(read);
        let entry_span = unit.declaration_span(entry);
        let signature = typed
            .signatures()
            .declaration(scan)
            .unwrap()
            .callable()
            .unwrap();
        let [source_param] = signature.parameters() else {
            panic!("one owning source formal")
        };
        assert_eq!(source_param.mode(), ParameterMode::Value);
        let root = source_param.symbol().unwrap();
        let [descriptor] = typed.map_iterations() else {
            panic!("one actual Map For")
        };
        assert_eq!(
            typed.map_iteration(descriptor.statement()),
            Some(descriptor)
        );
        assert_eq!(descriptor.source_type(), source_param.ty());
        assert_eq!(
            descriptor.key_type(),
            typed.types().builtin(BuiltinType::String).unwrap()
        );
        assert_eq!(
            descriptor.value_type(),
            typed.types().builtin(BuiltinType::Float).unwrap()
        );
        let ast = unit.parsed().ast();
        let for_span = ast
            .statements()
            .get(descriptor.statement().statement())
            .unwrap()
            .span();
        let source_span = ast
            .expressions()
            .get(descriptor.source().expression())
            .unwrap()
            .span();
        assert_eq!(unit.sources().slice(source_span), Ok("source"));
        assert_eq!(for_span.source_id(), scan_span.source_id());
        assert!(scan_span.start() <= for_span.start() && for_span.end() <= scan_span.end());
        let (call_expr, read_call_span) =
            only(ast.expressions().iter().filter_map(|(id, node)| {
                (unit.sources().slice(node.span()).ok() == Some("read(key, value)"))
                    .then_some((id, node.span()))
            }));
        assert_eq!(
            typed
                .call(UnitExpressionId::new(
                    descriptor.statement().source_unit(),
                    call_expr
                ))
                .unwrap()
                .target(),
            UnitCallTarget::Declaration(read)
        );
        let read_signature = typed
            .signatures()
            .declaration(read)
            .unwrap()
            .callable()
            .unwrap();
        let [kp, vp] = read_signature.parameters() else {
            panic!("two actual consumer formals")
        };
        assert_eq!(
            [kp.ty(), vp.ty()],
            [descriptor.key_type(), descriptor.value_type()]
        );
        assert_eq!(
            [kp.mode(), vp.mode()],
            [ParameterMode::Borrow, ParameterMode::Borrow]
        );
        let [plan] = owned.map_iterations() else {
            panic!("one actual complete Map ownership plan")
        };
        assert_eq!(plan.descriptor(), descriptor);
        assert_eq!(plan.source_access(), UnitIterationSourceAccess::Owned);
        assert!(
            matches!(plan.source(),Some(UnitLoanTarget::Place(place)) if place.is_root() && place.root()==root)
        );
        let [key, value] = descriptor.bindings();
        assert_ne!(key, value);
        for (index, (component, symbol, ty)) in [
            (MapIterationComponent::Key, key, descriptor.key_type()),
            (MapIterationComponent::Value, value, descriptor.value_type()),
        ]
        .into_iter()
        .enumerate()
        {
            let binding = &plan.bindings()[index];
            let loan = &plan.loans()[index];
            assert_eq!(binding.symbol(), symbol);
            assert_eq!(binding.kind(), OwnershipBindingKind::Shared);
            assert_eq!(typed.symbol_type(symbol), Some(ty));
            assert_eq!(loan, plan.loan(component));
            assert_eq!(loan.kind(), FeLoanKind::Shared);
            assert_eq!(loan.binding(), symbol);
            assert_eq!(loan.statement(), descriptor.statement());
            assert_eq!(loan.source(), descriptor.source());
            assert_eq!(Some(loan.origin()), plan.source());
            assert!(
                owned
                    .drops()
                    .iter()
                    .all(|row| row.target() != UnitDropTarget::Named(symbol))
            );
        }
        assert_eq!(plan.exits().len(), 2);
        for kind in [
            UnitIterationExitKind::Fallthrough,
            UnitIterationExitKind::Exhaustion,
        ] {
            let exit = only(plan.exits().iter().filter(|row| row.kind() == kind));
            assert_eq!(
                owned.iteration_cleanup_at(exit.point()),
                Some(exit.actions())
            );
            println!(
                "L03 {label} actual FE source={root:?}, descriptor={descriptor:?}, exit={exit:?}"
            );
        }
        let ((lowered, routes), visited) =
            route_gate_trace::observe_partial(&[scan_span, read_span, entry_span], || {
                observe(|| unit.lower_entry(entry))
            });
        let (program, entry_id) = match lowered {
            Ok(actual) => actual,
            Err(error) => {
                println!(
                    "L03 {label} FE clean; first ordinary lowering error={error:?} source={:?}, visited={visited}, routes={routes:?}; SSA/LLVM/native NOT REACHED",
                    error.span.map(|span| unit.sources().slice(span))
                );
                // A diagnostic is useful but must never be counted as a successful compilation.
                assert!(matches!(
                    error.kind,
                    crate::ssa::LoweringErrorKind::UnsupportedNode
                        | crate::ssa::LoweringErrorKind::MissingFact
                ));
                continue;
            }
        };
        assert!(visited);
        verify_program(&program).expect("actual ordinary lowering SSA");
        crate::llvm::render_verified_program_with_entry(&program, entry_id)
            .expect("actual ordinary LLVM");
        let module = program.module(entry_id.module()).unwrap();
        let worker = only(
            module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(scan_span)),
        );
        let consumer = only(
            module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(read_span)),
        );
        let caller = module.function(entry_id).unwrap();
        assert_eq!(caller.origin, Origin::Source(entry_span));
        for actor in [worker, consumer, caller] {
            let span = actor.origin.span();
            let key = (actor.name.clone(), span.start(), span.end());
            let route = only(
                routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route)),
            );
            assert!(matches!(route, "refine" | "compatibility"));
            println!(
                "L03 {label} ACTUAL actor {:?} {:?} route={route}",
                actor.id(),
                span
            );
        }
        physical(module, worker, consumer, for_span, read_call_span);
        println!("L03 {label} actual verified SSA/LLVM physical Map provider; native not run");
    }
}

fn transported(f: &Function, edge: &Edge, from: EntityId) -> EntityId {
    let index = only(
        edge.arguments
            .iter()
            .enumerate()
            .filter_map(|(i, &arg)| (arg == from).then_some(i)),
    );
    f.block(edge.target).unwrap().parameters[index]
}
fn entity(i: &Instruction) -> EntityId {
    let [id] = i.results.as_slice() else {
        panic!("actual singleton result")
    };
    *id
}
fn value(i: &Instruction) -> ValueId {
    let EntityId::Value(v) = entity(i) else {
        panic!("actual value")
    };
    v
}
fn loan(i: &Instruction) -> LoanId {
    let EntityId::Loan(l) = entity(i) else {
        panic!("actual loan")
    };
    l
}
fn definition(f: &Function, id: EntityId) -> &Instruction {
    only(f.instructions.iter().filter(|i| i.results == [id]))
}
fn position(f: &Function, i: &Instruction) -> usize {
    only(
        f.block(i.block)
            .unwrap()
            .instructions
            .iter()
            .enumerate()
            .filter_map(|(n, &id)| (id == i.id).then_some(n)),
    )
}
fn physical(
    module: &Module,
    f: &Function,
    read: &Function,
    loop_span: lang_frontend::source::Span,
    read_call_span: lang_frontend::source::Span,
) {
    let first = only(
        f.instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::MapIterationFirst { .. })),
    );
    let guard = only(
        f.instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::MapIterationHasNext { .. })),
    );
    let key = only(
        f.instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::MapIterationKeyLoan { .. })),
    );
    let val = only(
        f.instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::MapIterationValueLoan { .. })),
    );
    let next = only(
        f.instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::MapIterationNext { .. })),
    );
    for i in [first, guard, key, val, next] {
        assert_eq!(i.origin, Origin::Source(loop_span));
    }
    let Operation::MapIterationFirst { source: lease } = first.operation else {
        unreachable!()
    };
    let Operation::MapIterationHasNext {
        source: header_source,
        cursor: header_cursor,
    } = guard.operation
    else {
        unreachable!()
    };
    let Operation::MapIterationKeyLoan {
        source: body_source,
        cursor: body_cursor,
    } = key.operation
    else {
        unreachable!()
    };
    assert_eq!(
        val.operation,
        Operation::MapIterationValueLoan {
            source: body_source,
            cursor: body_cursor
        }
    );
    assert_eq!(
        next.operation,
        Operation::MapIterationNext {
            source: body_source,
            cursor: body_cursor
        }
    );
    assert!(val.block == key.block && next.block == key.block);
    let pre = f.block(first.block).unwrap();
    let [seed] = pre.parameters.as_slice() else {
        panic!("one actual owning formal")
    };
    let EntityId::Value(owner) = *seed else {
        panic!("owner source")
    };
    let map_type = f.entity(*seed).unwrap().ty.semantic_type();
    let (kind, kt, vt) = module.map_container(map_type).unwrap();
    assert_eq!(kind, MapContainerKind::Map);
    assert_eq!(module.type_kind(kt), Some(&SsaTypeKind::StringOwner));
    assert_eq!(module.type_kind(vt), Some(&SsaTypeKind::Float32));
    let begin = definition(f, EntityId::Loan(lease));
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = begin.operation
    else {
        panic!("actual owner root shared lease")
    };
    assert_eq!(
        definition(f, EntityId::Place(place)).operation,
        Operation::RootPlace { owner }
    );
    assert_eq!(begin.block, first.block);
    assert!(position(f, begin) < position(f, first));
    let TerminatorKind::Branch(pre_edge) = &pre.terminator.as_ref().unwrap().kind else {
        panic!("provider seed edge")
    };
    assert_eq!(pre_edge.target, guard.block);
    let header_owner = transported(f, pre_edge, *seed);
    assert_eq!(
        transported(f, pre_edge, EntityId::Loan(lease)),
        EntityId::Loan(header_source)
    );
    assert_eq!(
        transported(f, pre_edge, EntityId::Value(value(first))),
        EntityId::Value(header_cursor)
    );
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &f
        .block(guard.block)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap()
        .kind
    else {
        panic!("actual HasNext polarity")
    };
    assert_eq!(*condition, value(guard));
    assert_eq!(when_true.target, key.block);
    assert_eq!(
        transported(f, when_true, EntityId::Loan(header_source)),
        EntityId::Loan(body_source)
    );
    assert_eq!(
        transported(f, when_true, EntityId::Value(header_cursor)),
        EntityId::Value(body_cursor)
    );
    let body_owner = transported(f, when_true, header_owner);
    let body = f.block(key.block).unwrap();
    let TerminatorKind::Branch(back) = &body.terminator.as_ref().unwrap().kind else {
        panic!("source loop backedge")
    };
    assert_eq!(back.target, guard.block);
    assert_eq!(transported(f, back, body_owner), header_owner);
    assert_eq!(
        transported(f, back, EntityId::Loan(body_source)),
        EntityId::Loan(header_source)
    );
    assert_eq!(
        transported(f, back, EntityId::Value(value(next))),
        EntityId::Value(header_cursor)
    );

    let k = loan(key);
    let v = loan(val);
    assert_ne!(k, v);
    for (l, t) in [(k, kt), (v, vt)] {
        assert_eq!(
            f.entity(EntityId::Loan(l)).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: t
            }
        );
    }
    let incoming = read.block(read.entry_block().unwrap()).unwrap();
    let [key_param, value_param] = incoming.parameters.as_slice() else {
        panic!("actual consumer formals")
    };
    for (&param, target) in [key_param, value_param].into_iter().zip([kt, vt]) {
        assert_eq!(
            read.entity(param).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target
            }
        );
    }
    let mut roots = BTreeMap::from([(k, (k, None)), (v, (v, None))]);
    let mut live = BTreeSet::new();
    let mut retired = Vec::new();
    let mut calls = 0;
    for id in &body.instructions {
        let i = f.instruction(*id).unwrap();
        match &i.operation {
            Operation::MapIterationKeyLoan { .. } | Operation::MapIterationValueLoan { .. } => {
                assert!(live.insert(loan(i)));
            }
            Operation::SharedReborrow { source } => {
                assert!(live.contains(source));
                let (root, _) = roots[source];
                let l = loan(i);
                assert!(roots.insert(l, (root, Some(*source))).is_none() && live.insert(l));
            }
            Operation::DirectCall {
                callee,
                receiver: None,
                arguments,
            } if *callee == read.id() => {
                let [EntityId::Loan(ka), EntityId::Loan(va)] = arguments.as_slice() else {
                    panic!("same actual ordered component borrow call")
                };
                assert_eq!(i.origin, Origin::Source(read_call_span));
                assert!(live.contains(ka) && live.contains(va));
                assert_eq!(roots[ka].0, k);
                assert_eq!(roots[va].0, v);
                calls += 1;
            }
            Operation::BorrowEnd { loan: l } => {
                assert!(
                    roots
                        .iter()
                        .all(|(child, (_, parent))| *parent != Some(*l) || !live.contains(child))
                );
                assert!(live.remove(l));
                if [k, v].contains(l) {
                    retired.push(*l);
                }
            }
            Operation::MapIterationNext { .. } => {
                assert_eq!(i.id, next.id);
                assert!(live.is_empty());
                assert_eq!(retired, [v, k]);
                assert_eq!(calls, 1);
            }
            _ => panic!("unexpected ordinary component tape {i:?}"),
        }
    }
    assert!(live.is_empty());
    assert_eq!(retired, [v, k]);
    assert_eq!(calls, 1);
    let exit_source = transported(f, when_false, EntityId::Loan(header_source));
    let exit_owner = transported(f, when_false, header_owner);
    let EntityId::Loan(exit_l) = exit_source else {
        panic!("actual false source lease")
    };
    let EntityId::Value(exit_v) = exit_owner else {
        panic!("actual false owner")
    };
    let end = only(
        f.instructions
            .iter()
            .filter(|i| i.operation == Operation::BorrowEnd { loan: exit_l }),
    );
    let drop=only(f.instructions.iter().filter(|i|matches!(i.operation,Operation::Drop{owner:o} if [*seed,header_owner,body_owner,exit_owner].contains(&EntityId::Value(o)))));
    assert_eq!(drop.operation, Operation::Drop { owner: exit_v });
    assert_eq!(end.block, when_false.target);
    assert_eq!(drop.block, when_false.target);
    assert!(position(f, end) < position(f, drop));
    println!(
        "L03 actual worker {:?}: map={seed:?}, lease={lease:?}, K/V={k:?}/{v:?}, next={:?}, false End={:?}, owner Drop={:?}",
        f.id(),
        next.id,
        end.id,
        drop.id
    );
}
