use crate::{
    native_tests::boxed_enum_tests::unit_source::UnitSource,
    ssa::model::{ClosureCaptureOperand, EntityId, Function, Operation, TerminatorKind},
};
use lang_frontend::name_resolution::SymbolKind;

const SOURCE: &str = "fun run(flags: List<Int>) { var g: move () -> Unit = move {}\nvar f: move () -> Unit = move {}\nfor (_ in flags) { block { f = move { g() } }\ng = move {} }\nval used = f() }";

#[test]
fn exact_prior_thin_capture_precedes_reset_and_drains_the_other_owner() {
    assert_eq!(SOURCE.len(), 170);
    for (file, unit) in [
        (
            "MemoryDocument",
            UnitSource::analyze("prior-thin.ko", SOURCE),
        ),
        (
            "Rooted",
            UnitSource::analyze_rooted("prior-thin.ko", SOURCE),
        ),
    ] {
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        let (program, run) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap_or_else(|error| {
                panic!(
                    "{file}: {error:?} at {:?}",
                    error.span.map(|s| unit.sources().slice(s))
                )
            });
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let function = program.module(run.module()).unwrap().function(run).unwrap();
        assert_physical_transport(function, unit.sources());
        let extra = SOURCE.replace("\ng = move {} }", "\ng = move {}\nval marker = 1 }");
        assert_ne!(extra, SOURCE);
        let near = if file == "Rooted" {
            UnitSource::analyze_rooted("prior-thin-extra.ko", &extra)
        } else {
            UnitSource::analyze("prior-thin-extra.ko", &extra)
        }
        .unwrap();
        near.assert_frontend_clean();
        assert!(
            near.lower_entry(near.declaration("run", SymbolKind::Function))
                .is_err(),
            "extra legal body statement must not receive the narrow carrier"
        );
    }
}

fn assert_physical_transport(function: &Function, sources: &lang_frontend::source::SourceMap) {
    let one = |op: &crate::ssa::model::Instruction| {
        let [EntityId::Value(v)] = op.results.as_slice() else {
            panic!("actual owner");
        };
        EntityId::Value(*v)
    };
    let addresses: Vec<_> = function
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::FunctionAddress { .. }))
        .collect();
    let initial_g = addresses
        .iter()
        .find(|i| i.origin.span().start() == SOURCE.find("move {}").unwrap())
        .unwrap();
    let initial_f = addresses
        .iter()
        .find(|i| i.origin.span().start() == SOURCE.match_indices("move {}").nth(1).unwrap().0)
        .unwrap();
    let reset: Vec<_> = addresses
        .iter()
        .filter(|i| i.origin.span().start() == SOURCE.rfind("move {}").unwrap())
        .collect();
    let [reset_first, reset_steady] = reset.as_slice() else {
        panic!("separate actual resets");
    };
    let forms: Vec<_> = function
        .instructions
        .iter()
        .filter_map(|i| {
            let Operation::ClosureConstruct { captures, .. } = &i.operation else {
                return None;
            };
            let [ClosureCaptureOperand::Owned(g)] = captures.as_slice() else {
                panic!("sole owned prior g");
            };
            Some((i, EntityId::Value(*g)))
        })
        .collect();
    let [(first, captured_initial), (steady, captured_prior)] = forms.as_slice() else {
        panic!("exact first and steady formations");
    };
    let edge = |i: &crate::ssa::model::Instruction| {
        let TerminatorKind::Branch(edge) = &function
            .block(i.block)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        else {
            panic!("actual carry");
        };
        edge
    };
    let (entry, back) = (edge(first), edge(steady));
    assert_eq!(entry.target, back.target);
    let f_col = entry
        .arguments
        .iter()
        .position(|p| *p == one(first))
        .unwrap();
    let g_col = entry
        .arguments
        .iter()
        .position(|p| *p == one(reset_first))
        .unwrap();
    assert_ne!(f_col, g_col);
    assert_eq!(back.arguments[f_col], one(steady));
    assert_eq!(back.arguments[g_col], one(reset_steady));
    let header = function.block(entry.target).unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &header.terminator.as_ref().unwrap().kind
    else {
        panic!("actual provider");
    };
    assert_eq!(when_true.target, steady.block);
    let through = |edge: &crate::ssa::model::Edge, value| {
        edge.arguments
            .iter()
            .position(|v| *v == value)
            .map_or(value, |p| {
                function.block(edge.target).unwrap().parameters[p]
            })
    };
    let first_block = function.block(first.block).unwrap();
    let (actual_body_entry, zero) = function
        .blocks
        .iter()
        .find_map(|b| {
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &b.terminator.as_ref()?.kind
            else {
                return None;
            };
            (when_true.target == first_block.id).then_some((when_true, when_false))
        })
        .unwrap();
    assert_eq!(
        *captured_initial,
        through(actual_body_entry, one(initial_g))
    );
    assert_eq!(
        *captured_prior,
        through(when_true, header.parameters[g_col])
    );
    assert_ne!(*captured_prior, one(reset_steady));
    for (formed, reset, prior_f) in [
        (
            *first,
            *reset_first,
            through(actual_body_entry, one(initial_f)),
        ),
        (
            *steady,
            *reset_steady,
            through(when_true, header.parameters[f_col]),
        ),
    ] {
        let block = function.block(formed.block).unwrap();
        let pos = |id| block.instructions.iter().position(|op| *op == id).unwrap();
        let old_drops = block
            .instructions
            .iter()
            .filter_map(|id| {
                matches!(function.instruction(*id).unwrap().operation,
                Operation::Drop { owner } if EntityId::Value(owner) == prior_f)
                .then_some(pos(*id))
            })
            .collect::<Vec<_>>();
        let [retire] = old_drops.as_slice() else {
            panic!("only exact specialized prior f retires");
        };
        assert!(pos(formed.id) < *retire && *retire < pos(reset.id));
    }
    for (edge, g, f) in [
        (zero, one(initial_g), one(initial_f)),
        (
            when_false,
            header.parameters[g_col],
            header.parameters[f_col],
        ),
    ] {
        let exhausted = function.block(edge.target).unwrap();
        let carried_g = through(edge, g);
        let carried_f = through(edge, f);
        let ops: Vec<_> = exhausted
            .instructions
            .iter()
            .map(|i| function.instruction(*i).unwrap())
            .collect();
        let (terminal_unit, effects) = ops.split_last().expect("terminal lexical Unit");
        assert_eq!(
            terminal_unit.operation,
            Operation::Constant(crate::ssa::model::ScalarConstant::Unit),
        );
        assert_eq!(
            sources.slice(terminal_unit.origin.span()),
            Ok("val used = f()"),
        );
        let effects: Vec<_> = effects.iter().map(|inst| &inst.operation).collect();
        let [
            Operation::BorrowEnd { .. },
            Operation::Drop { owner: g },
            Operation::CallableInvoke { callable, .. },
            Operation::Drop { owner: f },
        ] = effects.as_slice()
        else {
            panic!("actual provider end then separate g and f terminal: {effects:?}");
        };
        assert_eq!(EntityId::Value(*g), carried_g);
        assert_eq!(EntityId::Value(*callable), carried_f);
        assert_ne!(g, f);
        assert_eq!(f, callable);
    }
}

#[test]
fn exact_prior_thin_has_one_exhaustive_physical_capture_graph() {
    use crate::ssa::model::{
        ClosureCaptureMode, ClosureCaptureType, EntityType, LoanKind, Ownership, SsaTypeKind,
    };
    use std::collections::BTreeSet;

    assert_eq!(SOURCE.len(), 170);
    for unit in [
        UnitSource::analyze("prior-thin-graph.ko", SOURCE),
        UnitSource::analyze_rooted("prior-thin-graph.ko", SOURCE),
    ] {
        let unit = unit.unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .expect("the exact existing default route");
        crate::ssa::verify::verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module.function(entry).unwrap();
        let value = |i: &crate::ssa::model::Instruction| {
            let [entity @ EntityId::Value(_)] = i.results.as_slice() else {
                panic!("exact physically defined value");
            };
            *entity
        };
        let ty = |f: &Function, entity| match f.entity(entity).unwrap().ty {
            EntityType::Value(ty) => ty,
            other => panic!("actual Value entity, got {other:?}"),
        };
        let [g_origin, f_origin, reset_origin]: [usize; 3] = SOURCE
            .match_indices("move {}")
            .map(|(offset, _)| offset)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let mut thunks = [None; 3];
        let mut observed = [0; 3];
        for i in &run.instructions {
            let Operation::FunctionAddress { target } = i.operation else {
                continue;
            };
            let index = [g_origin, f_origin, reset_origin].iter().position(|offset| *offset == i.origin.span().start())
                .expect("every reachable thin producer comes from one of the three actual source literals");
            observed[index] += 1;
            assert!(
                thunks[index]
                    .replace(target)
                    .is_none_or(|previous| previous == target)
            );
            let ty = ty(run, value(i));
            let Some(SsaTypeKind::FunctionPointer { signature }) = module.type_kind(ty) else {
                panic!("no layout slot on a thin producer");
            };
            assert!(
                signature.parameters.is_empty()
                    && signature.returns.is_empty()
                    && !signature.never_returns
            );
            assert_eq!(module.type_ownership(ty), Some(Ownership::MoveOnly));
            let thunk = module.function(target).unwrap();
            assert!(
                thunk
                    .block(thunk.entry_block().unwrap())
                    .unwrap()
                    .parameters
                    .is_empty()
            );
            assert!(
                thunk.instructions.is_empty(),
                "no actual nested graph behind an empty thin body"
            );
        }
        assert_eq!(
            observed,
            [1, 1, 2],
            "each reset is a distinct emitted Value, sharing only its source thunk"
        );
        let ids: BTreeSet<_> = thunks.into_iter().map(Option::unwrap).collect();
        assert_eq!(
            ids.len(),
            3,
            "the three physical declaration identities are not unified"
        );
        let mut concrete = Vec::new();
        for i in &run.instructions {
            let Operation::ClosureConstruct {
                closure,
                thunk,
                captures,
            } = &i.operation
            else {
                continue;
            };
            assert_eq!(unit.sources().slice(i.origin.span()), Ok("move { g() }"));
            let [ClosureCaptureOperand::Owned(g)] = captures.as_slice() else {
                panic!("only one real nested edge");
            };
            let g_ty = ty(run, EntityId::Value(*g));
            let physical = module.type_kind(*closure).unwrap();
            let SsaTypeKind::ConcreteClosure {
                environment,
                captures,
                ..
            } = physical
            else {
                panic!("actual concrete closure owner");
            };
            assert_eq!(ty(run, value(i)), *closure);
            assert_eq!(
                captures,
                &[ClosureCaptureType {
                    mode: ClosureCaptureMode::Owned,
                    ty: g_ty
                }]
            );
            assert_eq!(
                module.aggregate_fields(*environment),
                Some([g_ty].as_slice())
            );
            assert!(matches!(
                module.type_kind(g_ty),
                Some(SsaTypeKind::FunctionPointer { .. })
            ));
            assert!(
                !ids.contains(thunk),
                "the concrete thunk is distinct from all thin targets"
            );
            concrete.push((*closure, *thunk, *environment, g_ty));
        }
        let [first, steady] = concrete.as_slice() else {
            panic!("exact two physical formation roles");
        };
        assert_eq!(
            first, steady,
            "one exhaustive concrete layout, two actual owners"
        );
        let (_, target, environment, g_ty) = *first;
        let thunk = module.function(target).unwrap();
        let [actual_env @ EntityId::Loan(env)] = thunk
            .block(thunk.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("one real shared environment input");
        };
        assert_eq!(
            thunk.entity(*actual_env).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: environment
            }
        );
        let slots: Vec<_> = thunk
            .instructions
            .iter()
            .filter_map(|op| match (&op.operation, op.results.as_slice()) {
                (Operation::SharedFieldLoan { base, field }, [EntityId::Loan(slot)]) => {
                    Some((*base, *field, *slot))
                }
                _ => None,
            })
            .collect();
        let [(base, field, slot)] = slots.as_slice() else {
            panic!("only the actual physical field is reachable");
        };
        assert_eq!((*base, *field), (*env, 0));
        assert_eq!(
            thunk.entity(EntityId::Loan(*slot)).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: g_ty
            }
        );
        let views: Vec<_> = thunk
            .instructions
            .iter()
            .filter_map(|op| match (&op.operation, op.results.as_slice()) {
                (Operation::CallableViewOf { source }, [EntityId::Loan(view)]) => {
                    Some((*source, *view))
                }
                _ => None,
            })
            .collect();
        let [(source, view)] = views.as_slice() else {
            panic!("the actual captured field provides one view");
        };
        assert_eq!(source, slot);
        let invokes: Vec<_> = thunk
            .instructions
            .iter()
            .filter_map(|op| match op.operation {
                Operation::CallableInvokeView { view, .. } => Some((view, op)),
                _ => None,
            })
            .collect();
        let [(called, call)] = invokes.as_slice() else {
            panic!("exact one captured invocation");
        };
        assert_eq!(called, view);
        assert_eq!(unit.sources().slice(call.origin.span()), Ok("g()"));
        assert!(
            !thunk.instructions.iter().any(|i| matches!(
                i.operation,
                Operation::ClosureConstruct { .. } | Operation::FunctionAddress { .. }
            )),
            "thunk does not fabricate a replacement or an extra graph node"
        );
    }
}
