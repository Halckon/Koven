//! Named finite Break: one guarded delivery, then two exclusive typed terminals.
use super::*;
use crate::ssa::{
    model::{EntityId, LoanKind},
    refine::body::holder_child::HolderChild,
};
use lang_frontend::{
    ownership_checking::{
        ConditionalBreakInputs, UnitDropTarget, UnitIterationCleanupAction as Action,
    },
    type_checking::{BuiltinType, UnitSequentialIterationBinding},
};

pub(in crate::ssa) fn emit(
    inputs: &NamedInputs<'_>,
    types: &RefineTypes<'_>,
    checked: &ConditionalBreakInputs<'_>,
    jump: UnitExpressionId,
    function: &mut crate::ssa::model::Function,
) -> Result<(), LoweringError> {
    let span = inputs.span;
    let missing = || error(LoweringErrorKind::MissingFact, span);
    let [xs, ys, source] = inputs.parameters else {
        return Err(missing());
    };
    let (thin, holder, roots, rhs, terminal) = checked.source_slots();
    let template = checked.provider();
    let provider = template.descriptor().statement();
    let UnitSequentialIterationBinding::Name(binding) = *template.descriptor().binding() else {
        return Err(missing());
    };
    let entry = function.entry_block().ok_or_else(missing)?;
    let entities = function
        .block(entry)
        .ok_or_else(missing)?
        .parameters
        .clone();
    if roots != [*xs, *ys]
        || !matches!(
            entities.as_slice(),
            [EntityId::Value(_), EntityId::Value(_), EntityId::Loan(_)]
        )
        || !matches!(template.source(), Some(lang_frontend::ownership_checking::UnitLoanTarget::Place(place)) if place.is_root() && place.root() == *source)
    {
        return Err(missing());
    }
    let mut builder = NamedBuilder::new(inputs, types);
    for (symbol, borrowed) in [(*xs, false), (*ys, false), (*source, true)] {
        let ty = builder.ssa_type(inputs.typed.symbol_type(symbol).ok_or_else(missing)?, span)?;
        let slot = builder.body.slot(if borrowed {
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: ty,
            }
        } else {
            EntityType::Value(ty)
        });
        builder.body.parameters.push(slot);
        if borrowed {
            builder.borrowed.insert(symbol, slot);
        } else {
            builder.bindings.insert(symbol, slot);
        }
    }
    let host = [builder.bindings[xs], builder.bindings[ys]];
    let (Expression::Lambda { .. }, thin_at) = builder.node(thin.expression())? else {
        return Err(missing());
    };
    let old = builder.form_callable(thin.expression(), thin_at)?;
    if builder.temporaries.remove(&thin) != Some(old) {
        return Err(missing());
    }
    let guard = builder.named_guarded_first(
        template,
        provider.statement(),
        &UnitSequentialIterationBinding::Name(binding),
    )?;
    let yes = builder.current(span)?;
    builder.body.blocks[guard.header.0].preserve_header = true;
    for block in [guard.header, yes, guard.zero] {
        builder.body.blocks[block.0]
            .pinned
            .extend([host[0], host[1], old, guard.protecting]);
    }

    let (Expression::If { condition, .. }, rhs_at) = builder.node(rhs.expression())? else {
        return Err(missing());
    };
    let (Expression::Name, flag_at) = builder.node(condition)? else {
        return Err(missing());
    };
    let boolean = inputs
        .typed
        .types()
        .builtin(BuiltinType::Boolean)
        .ok_or_else(missing)?;
    if inputs.references.get(&(flag_at.start(), flag_at.end())) != Some(&binding)
        || inputs
            .typed
            .expression_type(UnitExpressionId::new(inputs.source_unit, condition))
            != Some(boolean)
    {
        return Err(missing());
    }
    let flag = builder.value(
        ROp::ReadLoan {
            loan: guard.element,
        },
        EntityType::Value(builder.ssa_type(boolean, flag_at)?),
        flag_at,
    )?;
    let arms = [builder.body.block(), builder.body.block()];
    builder.terminate(
        RTerm::Branch {
            condition: flag,
            when_true: arms[0],
            when_false: arms[1],
        },
        flag_at,
    )?;
    let (Expression::Break { .. }, edge_at) = builder.node(jump.expression())? else {
        return Err(missing());
    };
    let (
        Expression::Call {
            callee, arguments, ..
        },
        call_at,
    ) = builder.node(terminal.expression())?
    else {
        return Err(missing());
    };
    let (_, callee_at) = builder.node(callee)?;
    if !arguments.is_empty()
        || inputs.references.get(&(callee_at.start(), callee_at.end())) != Some(&holder)
    {
        return Err(missing());
    }
    for (side, block) in arms.into_iter().enumerate() {
        let arm = checked.taken(side).ok_or_else(missing)?;
        let formation = arm.callable().0.lambda();
        let (branch, prior) = arm.drops();
        let (actions, returned) = arm.events();
        let edge = UnitDropPoint::ControlTransfer(jump);
        if branch.point()
            != (UnitDropPoint::BranchExit {
                control: rhs,
                branch: side,
            })
            || branch.target() != UnitDropTarget::Named(roots[1 - side])
            || prior.point() != UnitDropPoint::AfterExpression(rhs)
            || prior.target() != UnitDropTarget::Named(holder)
            || actions
                != &[
                    (
                        edge,
                        Action::EndBinding {
                            statement: provider,
                            symbol: binding,
                        },
                    ),
                    (edge, Action::EndElement(provider)),
                    (edge, Action::FinishProvider(provider)),
                    (edge, Action::EndSource(provider)),
                ]
        {
            return Err(missing());
        }
        builder.enter(block);
        let start = builder.body.blocks[block.0].statements.len();
        let layout = inputs.callables.get(&formation).ok_or_else(missing)?;
        let (_, formation_at) = builder.node(formation.expression())?;
        let selected = builder.form_callable(formation.expression(), formation_at)?;
        let pair = HolderChild::from_direct_formation(
            &builder.body.blocks[block.0].statements[start..],
            host[side],
            selected,
            (layout.callable, layout.thunk),
        )
        .ok_or_else(missing)?;
        if builder.temporaries.remove(&formation) != Some(selected)
            || [guard.protecting, guard.element].contains(&pair.slots()[1])
        {
            return Err(missing());
        }
        builder.push(
            ROp::Drop {
                owner: host[1 - side],
            },
            vec![],
            rhs_at,
        )?;
        builder.push(ROp::Drop { owner: old }, vec![], rhs_at)?;
        builder.push(
            ROp::BorrowEnd {
                loan: guard.element,
            },
            vec![],
            edge_at,
        )?;
        builder.push(
            ROp::BorrowEnd {
                loan: guard.protecting,
            },
            vec![],
            edge_at,
        )?;
        let tail = builder.body.block();
        builder.body.blocks[tail.0].preserve_header = true;
        builder.body.blocks[tail.0]
            .pinned
            .extend([pair.slots()[0], pair.slots()[1], host[side]]);
        builder.goto(tail, edge_at)?;
        builder.enter(tail);
        super::direct_shared::emit_direct_terminal(
            &mut builder,
            returned,
            pair,
            host[side],
            roots[side],
            formation,
            UnitDropTarget::Named(holder),
            UnitDropPoint::CallReturn(terminal),
            call_at,
        )?;
    }

    let zero = checked.zero();
    let exhausted = UnitDropPoint::LoopExit(provider);
    if zero[0] != (exhausted, Action::FinishProvider(provider))
        || zero[1] != (exhausted, Action::EndSource(provider))
        || !matches!(&zero[2], (at, Action::Drop(row)) if *at == exhausted && row.target() == UnitDropTarget::Named(*ys))
        || !matches!(&zero[3], (at, Action::Drop(row)) if *at == exhausted && row.target() == UnitDropTarget::Named(*xs))
        || !matches!(&zero[4], (at, Action::Drop(row)) if *at == UnitDropPoint::CallReturn(terminal) && row.target() == UnitDropTarget::Named(holder))
    {
        return Err(missing());
    }
    builder.enter(guard.zero);
    builder.push(
        ROp::BorrowEnd {
            loan: guard.protecting,
        },
        vec![],
        span,
    )?;
    for owner in [host[1], host[0]] {
        builder.push(ROp::Drop { owner }, vec![], span)?;
    }
    builder.push(
        ROp::CallableInvoke {
            callable: old,
            arguments: vec![],
        },
        vec![],
        call_at,
    )?;
    builder.push(ROp::Drop { owner: old }, vec![], call_at)?;
    builder.terminate(RTerm::Return(None), call_at)?;
    crate::ssa::refine::emit::emit(&builder.body, function, entry, &entities, span)
}
