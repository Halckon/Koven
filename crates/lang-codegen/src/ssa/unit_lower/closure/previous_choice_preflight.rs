//! Declarations and caller indexing for sealed, guarded previous-closure choices.
use super::*;
use crate::ssa::model::CallableSignature;
use lang_frontend::ownership_checking::{
    UnitClosureCaptureDescriptor, UnitDropTarget, UnitPreviousChoiceCleanup,
};
use lang_frontend::type_checking::UnitStatementId;
type SourceToken = crate::ssa::lowering_support::callable_instances::SourceToken;

#[derive(Clone)]
pub(in crate::ssa) struct Caller {
    pub proof: UnitPreviousChoiceCleanup,
    pub wrappers: [(SsaTypeId, FunctionId, SsaTypeId); 2],
}

pub(in crate::ssa) type Choices =
    BTreeMap<(SourceToken, UnitStatementId), (Caller, [CallablePlan; 2])>;
pub(in crate::ssa) type CallerIndex = BTreeMap<FunctionId, BTreeMap<UnitStatementId, Caller>>;

pub(in crate::ssa) fn index(
    choices: &Choices,
    functions: &[FunctionPlan],
) -> Result<CallerIndex, LoweringError> {
    if choices.is_empty() {
        return Ok(CallerIndex::new());
    }
    let owners = functions
        .iter()
        .map(|function| (function.instance.source_token(), function.id))
        .collect::<BTreeMap<_, _>>();
    let mut index = CallerIndex::new();
    for ((token, scope), (caller, plans)) in choices {
        let owner = owners
            .get(token)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, plans[0].span))?;
        if index
            .entry(*owner)
            .or_default()
            .insert(*scope, caller.clone())
            .is_some()
        {
            return Err(lowering_error(
                LoweringErrorKind::InvalidModel,
                plans[0].span,
            ));
        }
    }
    Ok(index)
}

/// Qualified proof and actual capture row for the previous-choice declaration.
pub(super) struct DeclarationEvidence<'a> {
    pub(super) token: SourceToken,
    pub(super) proof: &'a UnitPreviousChoiceCleanup,
    pub(super) span: Span,
    pub(super) captures: &'a [&'a UnitClosureCaptureDescriptor],
}

pub(super) fn declare(
    module: &mut Module,
    layouts: &CallableLayouts,
    evidence: DeclarationEvidence<'_>,
    signature: CallableSignature,
    mut make_plan: impl FnMut(SsaTypeId, SsaTypeId, FunctionId, CapturePlan) -> CallablePlan,
) -> Result<(Caller, [CallablePlan; 2]), LoweringError> {
    let DeclarationEvidence {
        token,
        proof,
        span,
        captures,
    } = evidence;
    let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
    let invalid = || lowering_error(LoweringErrorKind::InvalidModel, span);
    let [capture] = captures else {
        return Err(missing());
    };
    if capture.mode() != ClosureCaptureMode::Shared
        || capture.effect() != ClosureCaptureEffect::Borrow
        || capture.source() != UnitClosureCaptureSource::Symbol(proof.prior())
        || !signature.parameters.is_empty()
        || !signature.returns.is_empty()
        || signature.never_returns
    {
        return Err(missing());
    }
    let mut declared = Vec::new();
    let mut plans = Vec::new();
    let mut wrappers = Vec::new();
    for (index, (id, row)) in proof.arms().into_iter().zip(proof.backing()).enumerate() {
        let prior = layouts.get(&(token, id)).ok_or_else(missing)?;
        let [field] = prior.captures.as_slice() else {
            return Err(missing());
        };
        if prior.environment.is_none()
            || prior.enclosing.is_some()
            || field.mode != ClosureCaptureMode::Shared
            || field.effect != ClosureCaptureEffect::Borrow
            || row.target() != UnitDropTarget::Named(field.symbol)
            || module.callable_signature(prior.callable) != Some(&signature)
        {
            return Err(missing());
        }
        let view = module
            .add_callable_view_type(signature.clone())
            .map_err(|_| invalid())?;
        let storage = capture_layout::shared_capture_storage(module, view, span)?;
        let identity = format!("{}.previous-guard{index}", prior.identity);
        let (wrapper, environment, parameters) = declaration::environment(
            module,
            &identity,
            signature.clone(),
            Vec::new(),
            vec![storage],
            vec![ClosureCaptureType {
                mode: SsaCaptureMode::Shared,
                ty: view,
            }],
            span,
        )?;
        let thunk = declaration::thunk(module, &identity, wrapper, Vec::new(), parameters, span)?;
        let (actual, fields) = module.concrete_closure(wrapper).ok_or_else(invalid)?;
        let function = module.function(thunk).ok_or_else(invalid)?;
        let [entry] = function.blocks.as_slice() else {
            return Err(invalid());
        };
        let [parameter] = entry.parameters.as_slice() else {
            return Err(invalid());
        };
        if actual != environment
            || module.aggregate_fields(environment) != Some(&[storage])
            || !matches!(fields, [field] if field.mode == SsaCaptureMode::Shared && field.ty == view)
            || function.entity(*parameter).map(|entity| entity.ty)
                != Some(EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: environment,
                })
        {
            return Err(invalid());
        }
        declared.push((prior.callable, wrapper, environment, thunk));
        wrappers.push((wrapper, thunk, view));
        plans.push(make_plan(
            wrapper,
            environment,
            thunk,
            CapturePlan {
                symbol: proof.prior(),
                unit_ty: capture.ty(),
                ty: view,
                storage,
                callable_view: None,
                concrete_view_source: Some(prior.callable),
                mode: ClosureCaptureMode::Shared,
                borrow_kind: capture.borrow_kind(),
                effect: ClosureCaptureEffect::Borrow,
                span: capture.reference_span(),
            },
        ));
    }
    let [a, b] = declared.as_slice() else {
        return Err(invalid());
    };
    if a.0 == b.0 || a.1 == b.1 || a.2 == b.2 || a.3 == b.3 {
        return Err(invalid());
    }
    Ok((
        Caller {
            proof: proof.clone(),
            wrappers: wrappers.try_into().map_err(|_| invalid())?,
        },
        plans.try_into().map_err(|_| invalid())?,
    ))
}

#[cfg(test)]
fn check_actual_caller(program: &crate::ssa::model::Program, id: FunctionId) {
    use crate::ssa::model::{
        ClosureCaptureOperand as Capture, Edge, EntityId, PlaceAccess, TerminatorKind,
    };
    let f = program.module(id.module()).unwrap().function(id).unwrap();
    let root = f.entry_block().unwrap();
    let [
        EntityId::Value(xs),
        EntityId::Value(ys),
        EntityId::Loan(flag),
        EntityId::Loan(pick),
    ] = f.block(root).unwrap().parameters.as_slice()
    else {
        panic!("original four parameters");
    };
    let lists = [*xs, *ys];
    let branches = |id| {
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &f.block(id).unwrap().terminator.as_ref().unwrap().kind
        else {
            panic!("real selector CFG");
        };
        (*condition, [when_true, when_false])
    };
    let ops = |id| {
        f.block(id)
            .unwrap()
            .instructions
            .iter()
            .map(|id| f.instruction(*id).unwrap())
            .collect::<Vec<_>>()
    };
    let defining = |entity| {
        f.instructions
            .iter()
            .find(|inst| inst.results.contains(&entity))
            .unwrap()
    };
    // Follow only the edges actually traversed by this scenario. Directly
    // dominated values keep their identity; explicit transport must match.
    let trace = |mut entity, path: &[&Edge]| {
        for edge in path.iter().rev() {
            let block = f.block(edge.target).unwrap();
            if let Some(index) = block.parameters.iter().position(|param| *param == entity) {
                entity = edge.arguments[index];
            }
        }
        entity
    };
    let borrowed_root = |loan, path: &[&Edge]| {
        let begin = defining(trace(EntityId::Loan(loan), path));
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            panic!("capture has a real shared root loan");
        };
        let place = defining(trace(EntityId::Place(place), path));
        let Operation::RootPlace { owner } = place.operation else {
            panic!("direct original root");
        };
        trace(EntityId::Value(owner), path)
    };
    let check_selector = |block, condition, selector, path: &[&Edge]| {
        let inst = defining(EntityId::Value(condition));
        assert_eq!(
            inst.block, block,
            "selector evaluated in its guarded continuation"
        );
        let Operation::Read {
            source: PlaceAccess::Loan(source),
        } = inst.operation
        else {
            panic!("actual selector read");
        };
        assert_eq!(
            trace(EntityId::Loan(source), path),
            EntityId::Loan(selector)
        );
    };
    let (condition, outer) = branches(root);
    check_selector(root, condition, *flag, &[]);
    assert!(ops(root).into_iter().all(|inst| !matches!(
        inst.operation,
        Operation::ClosureConstruct { .. } | Operation::Drop { .. }
    )));

    let mut physical_priors = Vec::new();
    let mut joined = None;
    for (flag_arm, outer_edge) in outer.into_iter().enumerate() {
        let choice = outer_edge.target;
        let first = ops(choice);
        let formed = first
            .iter()
            .filter_map(|inst| match &inst.operation {
                Operation::ClosureConstruct {
                    closure, captures, ..
                } => Some((inst, *closure, captures)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [(formation, physical, captures)] = formed.as_slice() else {
            panic!("one physical prior");
        };
        physical_priors.push(*physical);
        let [Capture::Shared(capture)] = captures.as_slice() else {
            panic!("one real shared capture");
        };
        let [EntityId::Value(prior)] = formation.results.as_slice() else {
            panic!("concrete prior value");
        };
        let selected = EntityId::Value(lists[flag_arm]);
        let unselected = EntityId::Value(lists[1 - flag_arm]);
        assert_eq!(borrowed_root(*capture, &[outer_edge]), selected);
        let early = first
            .iter()
            .filter_map(|inst| match inst.operation {
                Operation::Drop { owner } => Some(trace(EntityId::Value(owner), &[outer_edge])),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            early,
            [unselected],
            "only the unselected List drops before pick"
        );

        let (condition, inner) = branches(choice);
        check_selector(choice, condition, *pick, &[outer_edge]);
        for (pick_arm, inner_edge) in inner.into_iter().enumerate() {
            let target = inner_edge.target;
            let path = [outer_edge, inner_edge];
            let inner = ops(target);
            let dispatch = inner
                .iter()
                .enumerate()
                .filter_map(|(index, inst)| match inst.operation {
                    Operation::CallableInvoke { callable, .. } => {
                        Some((index, trace(EntityId::Value(callable), &path)))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            let [(invoke_at, called)] = dispatch.as_slice() else {
                panic!("one terminal invocation");
            };
            let drops = inner
                .iter()
                .enumerate()
                .filter_map(|(index, inst)| match inst.operation {
                    Operation::Drop { owner } => {
                        assert!(
                            index > *invoke_at,
                            "terminal cleanup follows the actual call"
                        );
                        Some(trace(EntityId::Value(owner), &path))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            let opened = inner
                .iter()
                .filter_map(|inst| match inst.operation {
                    Operation::CallableViewOf { source } => Some((inst, source)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let wrappers = inner
                .iter()
                .filter_map(|inst| match &inst.operation {
                    Operation::ClosureConstruct { captures, .. } => Some((inst, captures)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let prior = EntityId::Value(*prior);
            if pick_arm == 0 {
                let [(opened, parent)] = opened.as_slice() else {
                    panic!("one wrapper view");
                };
                let [(wrapper, fields)] = wrappers.as_slice() else {
                    panic!("one wrapper formation");
                };
                let [Capture::Shared(view)] = fields.as_slice() else {
                    panic!("shared callable view capture");
                };
                assert_eq!(opened.results, [EntityId::Loan(*view)]);
                assert_eq!(borrowed_root(*parent, &path), prior);
                assert_eq!(wrapper.results, [*called]);
                assert_eq!(drops, [*called, prior, selected]);
            } else {
                assert!(opened.is_empty() && wrappers.is_empty());
                assert_eq!(
                    *called, prior,
                    "false invokes this arm's original physical prior"
                );
                assert_eq!(drops, [prior, selected]);
            }
            let block = f.block(target).unwrap();
            let TerminatorKind::Branch(edge) = &block.terminator.as_ref().unwrap().kind else {
                panic!("each path joins after terminal cleanup");
            };
            assert!(edge.arguments.is_empty());
            if let Some(join) = joined {
                assert_eq!(join, edge.target);
            } else {
                joined = Some(edge.target);
            }
        }
    }
    assert_ne!(physical_priors[0], physical_priors[1]);
    let join = f.block(joined.unwrap()).unwrap();
    assert!(join.parameters.is_empty());
    assert!(
        ops(join.id)
            .iter()
            .all(|inst| !matches!(inst.operation, Operation::Drop { .. }))
    );
}

#[cfg(test)]
const SOURCE: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, pick: Boolean) { val previous: () -> Unit = if (flag) ({ read(xs) }) else ({ read(ys) })\nval f: () -> Unit = if (pick) { val g: () -> Unit = { val observed = previous() }\ng } else previous\nval used = f() }";

#[test]
fn exact_previous_choice_preserves_selected_root_through_terminal_drop() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("previous-four.ko", SOURCE)
        } else {
            UnitSource::analyze("previous-four.ko", SOURCE)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let entry = unit.declaration("run", SymbolKind::Function);
        let (program, entry) = unit.lower_entry(entry).unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        check_actual_caller(&program, entry);
    }
}

#[test]
fn default_prior_pair_executes_four_guarded_caller_paths() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    for rooted in [false, true] {
        for changed in [
            SOURCE.replace("read(ys)", "read(xs)"),
            SOURCE.replace("val previous", "var previous"),
            SOURCE.replace("val used = f()", "val used = f()\nval repeat = f()"),
        ] {
            let rejected = if rooted {
                UnitSource::analyze_rooted("previous-negative.ko", &changed)
            } else {
                UnitSource::analyze("previous-negative.ko", &changed)
            }
            .unwrap();
            rejected.assert_frontend_clean();
            let sid = rejected.names().names().index().source_units()[0].id();
            assert!(rejected.parsed().ast().statements().iter().all(|(id, _)| {
                rejected
                    .ownership()
                    .previous_choice_cleanup(UnitStatementId::new(sid, id))
                    .is_none()
            }));
        }
    }
    use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations_in_order};
    let visible = SOURCE.replace("fun read(xs: List<Int>) {}",
        "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"left\") } else { println(\"right\") } }");
    let executable = format!(
        "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf(9), true, true); run(listOf(7), listOf(9), true, false); run(listOf(7), listOf(9), false, true); run(listOf(7), listOf(9), false, false) }}"
    );
    for rooted in [false, true] {
        for (text, native) in [(SOURCE, false), (executable.as_str(), true)] {
            let unit = if rooted {
                UnitSource::analyze_rooted("previous-four.ko", text)
            } else {
                UnitSource::analyze("previous-four.ko", text)
            }
            .unwrap();
            unit.assert_frontend_clean();
            let entry =
                unit.declaration(if native { "entry" } else { "run" }, SymbolKind::Function);
            let (program, lowered_entry) = unit.lower_entry(entry).unwrap();
            crate::ssa::verify::verify_program(&program).unwrap();
            if !native {
                check_actual_caller(&program, lowered_entry);
            }
            if native {
                let llvm = crate::llvm::render_verified_program_with_entry(&program, lowered_entry)
                    .unwrap();
                assert_success(
                    &run_counted_allocations_in_order(&llvm, &[1, 0, 3, 2, 4, 5, 6, 7]),
                    b"left\nleft\nright\nright\n",
                );
            } else {
                crate::llvm::render_verified_program(&program).unwrap();
            }
        }
    }
}
