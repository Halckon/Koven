mod direct_shared;
mod native;
mod publication;
use crate::ssa::model::{
    ClosureCaptureOperand, EntityId, EntityType, FunctionId, Operation, Program, SsaTypeId,
    TerminatorKind,
};

pub(super) fn verify_steady_edge_swap_rejection(
    program: &mut Program,
    module: crate::ssa::model::ModuleId,
    function: FunctionId,
    captured: SsaTypeId,
) {
    // Refine emits carried parameter columns in slot order. Only the
    // steady header has two concrete current/prior holders in these
    // adjacent holder/child columns.
    let run = program.module(module).unwrap().function(function).unwrap();
    let candidates = run
        .blocks
        .iter()
        .filter_map(|source| {
            let TerminatorKind::Branch(edge) = &source.terminator.as_ref()?.kind else {
                return None;
            };
            let target = run.block(edge.target)?;
            if !matches!(
                target.terminator.as_ref()?.kind,
                TerminatorKind::Conditional { .. }
            ) {
                return None;
            }
            let held: Vec<_> = target
                .parameters
                .iter()
                .enumerate()
                .filter(|(_, id)| {
                    run.entity(**id)
                        .is_some_and(|row| row.ty == EntityType::Value(captured))
                })
                .map(|(i, _)| i)
                .collect();
            let [older, current] = held.as_slice() else {
                return None;
            };
            let [a, b] = [older + 1, current + 1];
            let mut formed = source.instructions.iter().filter_map(|id| {
                let instr = run.instruction(*id)?;
                match &instr.operation {
                    Operation::ClosureConstruct {
                        closure, captures, ..
                    } if *closure == captured => {
                        let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
                            return None;
                        };
                        Some(EntityId::Loan(*child))
                    }
                    _ => None,
                }
            });
            let child = formed.next()?;
            if formed.next().is_some()
                || edge.arguments.get(b) != Some(&child)
                || edge.arguments.get(a) == Some(&child)
                || !matches!(edge.arguments.get(a), Some(EntityId::Loan(_)))
                || run.entity(edge.arguments[a])?.ty != run.entity(child)?.ty
            {
                return None;
            }
            // The actual steady body edge reaches an already-entered header.
            // Exclude the initial second-commit edge by actual true successor.
            match &target.terminator.as_ref()?.kind {
                TerminatorKind::Conditional { when_true, .. } if when_true.target == source.id => {}
                _ => return None,
            }
            Some((source.id, a, b))
        })
        .collect::<Vec<_>>();
    let [(source, a, b)] = candidates.as_slice() else {
        panic!("actual steady predecessor and corresponding child columns: {candidates:?}");
    };
    let swap = |program: &mut Program| {
        let run = program
            .module_mut(module)
            .unwrap()
            .function_mut(function)
            .unwrap();
        let block = run
            .blocks
            .iter_mut()
            .find(|block| block.id == *source)
            .unwrap();
        let TerminatorKind::Branch(edge) = &mut block.terminator.as_mut().unwrap().kind else {
            panic!("actual steady backedge");
        };
        edge.arguments.swap(*a, *b);
    };
    swap(program);
    let rejected = crate::ssa::verify::verify_program(program);
    swap(program);
    let rejected =
        rejected.expect_err("same-typed same-root children cannot trade owners on the backedge");
    assert!(
        rejected.errors.iter().any(|error| matches!(
            error.kind,
            crate::ssa::verify::VerifyErrorKind::OwnerLoanConflict { .. }
        )),
        "swapped actual child IDs must be a physical owner error: {rejected:#?}"
    );
}

const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(flags: List<Int>, next: List<Int>) {
            val xs = listOf(1)
            var first: () -> Unit = {}
            var second: () -> Unit = {}
            for (_ in flags) {
                second = first
                block { first = { read(xs) } }
            }
            var outer: move () -> Unit = move { val a = first()
val b = second() }
            for (_ in next) {}
            val used = outer()
        }";

#[test]
fn ordinary_shared_rotation_reaches_whole_refine_and_rejects_swapped_children() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    use crate::ssa::model::SsaTypeKind;
    use lang_frontend::name_resolution::SymbolKind;

    for rooted in [false, true] {
        let analyze = |source| {
            if rooted {
                UnitSource::analyze_rooted("ordinary-rotation.ko", source)
            } else {
                UnitSource::analyze("ordinary-rotation.ko", source)
            }
        };
        let unit = analyze(SOURCE).unwrap();
        unit.assert_frontend_clean();
        let owner = unit.declaration("run", SymbolKind::Function);
        let (mut program, id) = unit.lower_entry(owner).unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        let module_id = id.module();
        let module = program.module(module_id).unwrap();
        let run = module.function(id).unwrap();
        let (first_shared, shared_thunk) = run
            .instructions
            .iter()
            .find_map(|instr| {
                let Operation::ClosureConstruct {
                    closure,
                    captures,
                    thunk,
                } = &instr.operation
                else {
                    return None;
                };
                matches!(captures.as_slice(), [ClosureCaptureOperand::Shared(_)])
                    .then_some((*closure, *thunk))
            })
            .expect("actual shared root closure on named route");
        let reader = module
            .function(shared_thunk)
            .expect("actual matched reader thunk");
        assert!(reader.instructions.windows(4).any(|ops| {
            let [reborrow, call, end, capture_end] = ops else { return false; };
            let (Operation::SharedReborrow { source }, [EntityId::Loan(fresh)]) =
                (&reborrow.operation, reborrow.results.as_slice())
                else { return false; };
            source != fresh
                && matches!(&call.operation, Operation::DirectCall { arguments, .. }
                    if arguments.as_slice() == [EntityId::Loan(*fresh)])
                && matches!(&end.operation, Operation::BorrowEnd { loan } if loan == fresh)
                && matches!(&capture_end.operation, Operation::BorrowEnd { loan } if loan == source)
        }), "reader CallReturn retires only its own acquired reborrow before the capture view");
        let roles = run
            .instructions
            .iter()
            .filter_map(|instr| {
                let Operation::ClosureConstruct {
                    closure, captures, ..
                } = &instr.operation
                else {
                    return None;
                };
                let [
                    ClosureCaptureOperand::Owned(_),
                    ClosureCaptureOperand::Owned(_),
                ] = captures.as_slice()
                else {
                    return None;
                };
                let SsaTypeKind::ConcreteClosure { captures, .. } = module.type_kind(*closure)?
                else {
                    return None;
                };
                let [current, prior] = captures.as_slice() else {
                    return None;
                };
                Some([current.ty == first_shared, prior.ty == first_shared])
            })
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            roles,
            [[false, false], [true, false], [true, true]]
                .into_iter()
                .collect()
        );
        verify_steady_edge_swap_rejection(&mut program, module_id, id, first_shared);

        let near = SOURCE.replace("val xs = listOf(1)", "val xs = listOf(1 + 1)");
        let rejected = analyze(&near)
            .err()
            .expect("unsupported initializer must retain exact refusal");
        assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
        assert_eq!(
            rejected.report.stages,
            [("parse", 0), ("names", 0), ("types", 0), ("ownership", 1)]
        );
        assert_eq!(rejected.report.diagnostics[0].1.code().to_string(), "L0164");
    }
}

#[test]
fn ordinary_shared_rotation_coexists_with_mixed_backing_retirement() {
    publication::check_publication();
}

#[test]
fn ordinary_shared_rotation_native_and_mixed_source_publication() {
    use crate::{native_tests::boxed_enum_tests::unit_source::UnitSource, ssa::model::SsaTypeKind};
    use lang_frontend::name_resolution::SymbolKind;

    publication::check_publication();
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("ordinary-rotation-native.ko", SOURCE)
        } else {
            UnitSource::analyze("ordinary-rotation-native.ko", SOURCE)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let (program, id) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(id.module()).unwrap();
        let run = module.function(id).unwrap();
        let shared = run
            .instructions
            .iter()
            .find_map(|instr| {
                let Operation::ClosureConstruct {
                    closure, captures, ..
                } = &instr.operation
                else {
                    return None;
                };
                matches!(captures.as_slice(), [ClosureCaptureOperand::Shared(_)])
                    .then_some(*closure)
            })
            .expect("real selected shared capture");
        let mut variants = [None; 3];
        for op in &run.instructions {
            let Operation::ClosureConstruct {
                closure, captures, ..
            } = &op.operation
            else {
                continue;
            };
            if !matches!(
                captures.as_slice(),
                [
                    ClosureCaptureOperand::Owned(_),
                    ClosureCaptureOperand::Owned(_)
                ]
            ) {
                continue;
            }
            let SsaTypeKind::ConcreteClosure { captures, .. } = module.type_kind(*closure).unwrap()
            else {
                panic!("actual owning wrapper");
            };
            let [first, prior] = captures.as_slice() else {
                panic!("ordered wrapper fields");
            };
            let role = match (first.ty == shared, prior.ty == shared) {
                (false, false) => 0,
                (true, false) => 1,
                (true, true) => 2,
                (false, true) => panic!("rotation has no prior-only live cohort"),
            };
            assert!(variants[role].replace(*closure).is_none());
        }
        native::check_ordinary_native(&program, id, variants.map(Option::unwrap), rooted);
    }
}
