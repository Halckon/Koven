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

pub(super) fn declare(
    module: &mut Module,
    layouts: &CallableLayouts,
    token: crate::ssa::lowering_support::callable_instances::SourceToken,
    proof: &UnitPreviousChoiceCleanup,
    span: Span,
    captures: &[&UnitClosureCaptureDescriptor],
    signature: CallableSignature,
    mut make_plan: impl FnMut(SsaTypeId, SsaTypeId, FunctionId, CapturePlan) -> CallablePlan,
) -> Result<(Caller, [CallablePlan; 2]), LoweringError> {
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
            || function.entity(*parameter).map(|entity| entity.ty.clone())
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
    use crate::ssa::model::TerminatorKind;
    let f = program.module(id.module()).unwrap().function(id).unwrap();
    let branch = |block: &crate::ssa::model::Block| {
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &block.terminator.as_ref().unwrap().kind
        else {
            panic!("real selector CFG");
        };
        [when_true.target, when_false.target]
    };
    let ops = |id| {
        f.block(id)
            .unwrap()
            .instructions
            .iter()
            .map(|id| &f.instruction(*id).unwrap().operation)
            .collect::<Vec<_>>()
    };
    let root = f.entry_block().unwrap();
    assert!(ops(root).into_iter().all(|op| !matches!(
        op,
        Operation::ClosureConstruct { .. } | Operation::Drop { .. }
    )));
    let mut physical_priors = Vec::new();
    let mut joined = None;
    for choice in branch(f.block(root).unwrap()) {
        let first = ops(choice);
        let formed = first
            .iter()
            .filter_map(|op| match op {
                Operation::ClosureConstruct { closure, .. } => Some(*closure),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [wrapper] = formed.as_slice() else {
            panic!("exactly one actual prior per flag arm");
        };
        physical_priors.push(*wrapper);
        assert_eq!(
            first
                .iter()
                .filter(|op| matches!(op, Operation::Drop { .. }))
                .count(),
            1
        );
        for (arm, target) in branch(f.block(choice).unwrap()).into_iter().enumerate() {
            let inner = ops(target);
            let count = |predicate: fn(&Operation) -> bool| {
                inner.iter().copied().filter(|op| predicate(op)).count()
            };
            assert_eq!(
                count(|op| matches!(op, Operation::CallableViewOf { .. })),
                usize::from(arm == 0)
            );
            assert_eq!(
                count(|op| matches!(op, Operation::ClosureConstruct { .. })),
                usize::from(arm == 0)
            );
            assert_eq!(
                count(|op| matches!(op, Operation::CallableInvoke { .. })),
                1
            );
            assert_eq!(
                count(|op| matches!(op, Operation::Drop { .. })),
                if arm == 0 { 3 } else { 2 }
            );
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
    const SOURCE: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, pick: Boolean) { val previous: () -> Unit = if (flag) ({ read(xs) }) else ({ read(ys) })\nval f: () -> Unit = if (pick) { val g: () -> Unit = { val observed = previous() }\ng } else previous\nval used = f() }";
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
