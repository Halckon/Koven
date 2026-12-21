//! Prepared partial resource coverage, using the parent module fixtures.
use super::*;
use crate::ssa::{
    lower_frontend_tests::map_result_tests::loop_owner_tests::unit_identity::{
        function_at, instruction_at, result, transport_roots,
    },
    model::{Block, Instruction, PlaceAccess, TerminatorKind},
    verify::verify_program,
};
use lang_frontend::{
    ownership_checking::{PreparedResourceRefineView, prepared_resource_refine_view},
    parser::{Item, NameMarker},
    type_checking::{UnitCallableTarget, UnitExpressionId},
};

#[test]
fn prepared_partial_resource_refine_runs_both_real_arms_and_rejects_unsealed_tail() {
    use crate::native_tests::boxed_enum_tests::unit_source::SourceRejectionKind;
    use lang_frontend::name_resolution::SourceUnitInput;
    use std::process::Command;

    let text = include_str!("../../tests/fixtures/prepared-partial-resource/two-roots.ko");
    let opaque = text.replace("println(\"join\")", "effect()")
        + "\nfun effect(): Unit { println(\"join\") }";
    for (source, accepted) in [(text, true), (opaque.as_str(), false)] {
        let Err(rejection) = UnitSource::analyze("partial-refine.ko", source) else {
            panic!("ordinary authority must not accept partial resource");
        };
        let SourceRejectionKind::IncompleteBasicOwnership(recovery) = rejection.kind else {
            panic!(
                "expected exact resource-recovery boundary: {:?}",
                rejection.report.stages
            );
        };
        assert!(recovery.owned.diagnostics().is_empty());
        let id = recovery.parsed.source_id();
        let inputs = [SourceUnitInput::memory_document(id, &recovery.parsed)];
        let entry = recovery
            .names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|row| rejection.sources.slice(row.name_span()) == Ok("main"))
            .unwrap()
            .id();
        let directory = crate::native_tests::TestDirectory::create();
        let view = prepared_resource_refine_view(
            &rejection.sources,
            &inputs,
            &recovery.names,
            &recovery.environment,
            &recovery.typed,
            &recovery.owned,
        )
        .unwrap();
        assert_eq!(view.is_some(), accepted);
        if let Some(view) = view {
            let (program, _) = crate::native::prepared_resource_unit_program(
                &rejection.sources,
                &inputs,
                &recovery.names,
                &recovery.environment,
                &recovery.typed,
                &recovery.owned,
                entry.into(),
            )
            .expect("real prepared SSA");
            verify_program(&program).unwrap();
            check_two_roots(&view, &program);
        }
        let object = directory.join("partial.o");
        let result = crate::emit_native_prepared_resource_unit_object(
            &rejection.sources,
            &inputs,
            &recovery.names,
            &recovery.environment,
            &recovery.typed,
            &recovery.owned,
            entry,
            &object,
        );
        if !accepted {
            assert_eq!(
                result.unwrap_err().kind(),
                crate::NativeObjectErrorKind::BlockingDeferred
            );
            assert!(!object.exists());
            continue;
        }
        result.expect("explicit Refine dataflow/lowering and verification");
        let executable = directory.join("partial");
        let linked = Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        let run = Command::new(executable).output().unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(
            run.stdout,
            b"consume\noriginal\njoin\nunrelated\nretain\njoin\nunrelated\noriginal\n"
        );
    }
}

fn ordered<'a>(function: &'a Function, block: &'a Block) -> impl Iterator<Item = &'a Instruction> {
    block
        .instructions
        .iter()
        .map(|id| function.instruction(*id).unwrap())
}

fn actions<'a>(f: &'a Function, arm: &'a Block) -> Vec<&'a Instruction> {
    ordered(f, arm)
        .filter(|i| {
            matches!(
                i.operation,
                Operation::DirectCall { .. }
                    | Operation::NullableWrap { .. }
                    | Operation::NullableNull { .. }
            )
        })
        .collect()
}

fn check_two_roots(view: &PreparedResourceRefineView<'_, '_>, program: &Program) {
    assert_eq!(view.callers().len(), 1);
    let (caller, proof) = view.callers().first_key_value().unwrap();
    let ast = view.inputs()[0].parsed().ast();
    let origin = |id: UnitExpressionId| {
        Origin::Source(ast.expressions().get(id.expression()).unwrap().span())
    };
    let run = function_at(program, ast.items().get(caller.item()).unwrap().span());
    let UnitCallableTarget::Declaration(target) = proof.callee() else {
        panic!("sink declaration")
    };
    let declaration = &view.names().names().index().declarations()[target.index()];
    assert_eq!(declaration.name(), "sink");
    let sink = function_at(program, ast.items().get(declaration.root()).unwrap().span());
    let [body] = sink.blocks.as_slice() else {
        panic!("straight-line sink")
    };
    let [EntityId::Value(item)] = body.parameters.as_slice() else {
        panic!("one owned argument")
    };
    assert_eq!(
        ordered(sink, body).last().unwrap().operation,
        Operation::Drop { owner: *item }
    );
    let sink = sink.id();

    let allocation = |name| {
        let init = ast
            .items()
            .iter()
            .find_map(|(_, node)| match node.payload() {
                Item::Variable {
                    name: NameMarker::Present(span),
                    initializer,
                    ..
                } if *span == name => Some(*initializer),
                _ => None,
            })
            .unwrap();
        let span = ast.expressions().get(init).unwrap().span();
        result(
            instruction_at(run, span, |op| matches!(op, Operation::HeapAllocate { .. })),
            0,
        )
    };
    let root = proof.root();
    let symbol = &view.names().names().source_units()[root.source_unit().index()]
        .resolution()
        .symbols()[root.symbol().index()];
    assert_eq!(symbol.name(), "original");
    let original = allocation(symbol.span());
    let peer = Origin::Source(proof.ordinary().unwrap().value_origin());
    assert_eq!(view.sources().slice(peer.span()), Ok("unrelated"));
    let unrelated = allocation(peer.span());
    assert_eq!(proof.absent_arm(), 0);
    assert!(!proof.carrier_before_ordinary());
    let check = |f: &Function| -> Result<_, &'static str> {
        let entry = &f.blocks[0];
        let branch = entry.terminator.as_ref().unwrap();
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &branch.kind
        else {
            return Err("condition");
        };
        let reads_flag = ordered(f, entry).any(|i| matches!(i.operation,
            Operation::Read { source: PlaceAccess::Loan(flag) }
                if entry.parameters == [EntityId::Loan(flag)] && result(i, 0) == EntityId::Value(*condition)
        ));
        if branch.origin != origin(proof.control()) || !reads_flag {
            return Err("condition");
        }
        let moving = f.block(when_true.target).unwrap();
        let retained = f.block(when_false.target).unwrap();
        let ([call, empty], [wrapped]) = (&actions(f, moving)[..], &actions(f, retained)[..])
        else {
            return Err("arms");
        };
        let Operation::DirectCall {
            callee,
            receiver: None,
            arguments,
        } = &call.operation
        else {
            return Err("call");
        };
        if *callee != sink || call.origin != origin(proof.call()) {
            return Err("target");
        }
        let rooted = |entity, root| {
            let expected = [root].into();
            transport_roots(f, entity, &expected) == Some(expected)
        };
        if arguments.len() != 1 || !rooted(arguments[0], original) {
            return Err("argument");
        }
        let Operation::NullableWrap { owner, nullable } = wrapped.operation else {
            return Err("retained");
        };
        if !rooted(EntityId::Value(owner), original)
            || empty.operation != (Operation::NullableNull { nullable })
            || empty.origin != branch.origin
            || wrapped.origin != branch.origin
        {
            return Err("carrier");
        }
        let (TerminatorKind::Branch(left), TerminatorKind::Branch(right)) = (
            &moving.terminator.as_ref().unwrap().kind,
            &retained.terminator.as_ref().unwrap().kind,
        ) else {
            return Err("join");
        };
        let exit = f.block(left.target).unwrap();
        let end = exit.terminator.as_ref().unwrap();
        if right.target != exit.id
            || !matches!(end.kind, TerminatorKind::Return { .. })
            || end.origin != origin(proof.returned())
        {
            return Err("join");
        }
        // String temporaries are local. Only the two incoming owners are exit obligations.
        let drops = ordered(f, exit)
            .filter_map(|i| match i.operation {
                Operation::Drop { owner } if exit.parameters.contains(&EntityId::Value(owner)) => {
                    Some((i, EntityId::Value(owner)))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let [(first, owner), (second, slot)] = drops.as_slice() else {
            return Err("missing drop");
        };
        if first.origin != peer || !rooted(*owner, unrelated) || second.origin != end.origin {
            return Err("cleanup order");
        }
        // Both cleanups must follow println("join") and its temporary, immediately before return.
        if !exit.instructions.ends_with(&[first.id, second.id]) {
            return Err("before join");
        }
        // Trace the dropped slot on each incoming edge. Null carries no destructor.
        let column = exit.parameters.iter().position(|p| p == slot).unwrap();
        if left.arguments.get(column) != Some(&result(empty, 0))
            || right.arguments.get(column) != Some(&result(wrapped, 0))
        {
            return Err("exit slot");
        }
        Ok((entry.id, exit.id, call.id, first.id, second.id, column))
    };

    let (entry, exit, call, prior, last, column) = check(run).unwrap();
    // The verifier checks SSA invariants. These controls test the fixture's source obligations.
    for fault in [
        "arms",
        "argument",
        "carrier",
        "target",
        "missing drop",
        "cleanup order",
        "before join",
        "exit slot",
    ] {
        let mut f = run.clone();
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &mut f.blocks[entry.index()].terminator.as_mut().unwrap().kind
        else {
            unreachable!()
        };
        match fault {
            "arms" => std::mem::swap(when_true, when_false),
            "argument" => when_true.arguments.swap(0, 1),
            "carrier" => when_false.arguments.swap(0, 1),
            "target" => {
                let Operation::DirectCall { callee, .. } =
                    &mut f.instructions[call.index()].operation
                else {
                    unreachable!()
                };
                *callee = run.id();
            }
            "missing drop" => {
                // A plain consume retires the SSA owner without running its destructor.
                let op = &mut f.instructions[last.index()].operation;
                let Operation::Drop { owner } = *op else {
                    unreachable!()
                };
                *op = Operation::Consume { owner };
            }
            "cleanup order" => {
                let ids = &mut f.blocks[exit.index()].instructions;
                let position = |id| ids.iter().position(|i| *i == id).unwrap();
                let (a, b) = (position(prior), position(last));
                ids.swap(a, b);
            }
            "before join" => {
                let ids = &mut f.blocks[exit.index()].instructions;
                ids.retain(|id| *id != prior && *id != last);
                ids.splice(..0, [prior, last]);
            }
            "exit slot" => {
                let arms = [when_true.target.index(), when_false.target.index()];
                let [moving, retained] = f.blocks.get_disjoint_mut(arms).unwrap();
                let (TerminatorKind::Branch(left), TerminatorKind::Branch(right)) = (
                    &mut moving.terminator.as_mut().unwrap().kind,
                    &mut retained.terminator.as_mut().unwrap().kind,
                ) else {
                    unreachable!()
                };
                std::mem::swap(&mut left.arguments[column], &mut right.arguments[column]);
            }
            _ => unreachable!(),
        }
        assert_eq!(check(&f), Err(fault));
    }
}
