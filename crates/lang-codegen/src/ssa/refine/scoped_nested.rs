//! Refine the sealed first-or-zero iteration before the ordinary SSA emitter.
use super::{
    RefineInputs, RefineTypes,
    body::{BlockRef, ROp, RScopedOwningBody, RStmt, RTerm, RefinedBody, Slot},
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error, parse_integer_literal_text},
    model::{
        ComparisonOperator, EntityId, EntityType, Function, LoanKind, ScalarConstant,
        SequentialContainerKind, SsaTypeId, SsaTypeKind,
    },
    unit_plan::scoped_owned::{Nested, Worker},
};
use lang_frontend::{
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode},
    parser::{Expression, LiteralKind},
    source::Span,
    type_checking::UnitExpressionId,
};

pub(super) fn build(
    inputs: &RefineInputs<'_>,
    function: &Function,
    parameters: &[EntityId],
    types: &RefineTypes<'_>,
    receipt: &Worker,
    nested: Nested,
    carrier: SsaTypeId,
) -> Result<RefinedBody, LoweringError> {
    let missing = || error(LoweringErrorKind::MissingFact, inputs.span);
    let span = |id: UnitExpressionId| {
        if id.source_unit() != inputs.source_unit {
            return Err(missing());
        }
        inputs
            .parsed
            .ast()
            .expressions()
            .get(id.expression())
            .map(|node| node.span())
            .map_err(|_| missing())
    };
    let [owner @ EntityId::Value(_), flags @ EntityId::Loan(_)] = parameters else {
        return Err(missing());
    };
    let owned = EntityType::Value(carrier);
    if nested.provider.source_unit() != inputs.source_unit
        || function.entity(*owner).map(|entity| entity.ty) != Some(owned)
    {
        return Err(missing());
    }
    let Some(EntityType::Loan {
        kind: LoanKind::Shared,
        target: flags_ty,
    }) = function.entity(*flags).map(|entity| entity.ty)
    else {
        return Err(missing());
    };
    let Some(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: boolean,
    }) = types.ssa_types.get(flags_ty.index())
    else {
        return Err(missing());
    };
    let boolean = *boolean;
    if types.ssa_types.get(boolean.index()) != Some(&SsaTypeKind::Boolean) {
        return Err(missing());
    }
    let thin = inputs
        .callables
        .get(&nested.thin)
        .filter(|plan| plan.captures.is_empty())
        .ok_or_else(missing)?;
    let local = inputs
        .callables
        .get(&nested.first_local)
        .ok_or_else(missing)?;
    let [capture] = local.captures.as_slice() else {
        return Err(missing());
    };
    if capture.symbol != nested.list
        || (capture.mode, capture.effect) != (ClosureCaptureMode::Owned, ClosureCaptureEffect::Move)
    {
        return Err(missing());
    }
    let list_ty = capture.ty;
    let Some(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: int,
    }) = types.ssa_types.get(list_ty.index())
    else {
        return Err(missing());
    };
    let int = *int;
    if types.ssa_types.get(int.index())
        != Some(&SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        })
    {
        return Err(missing());
    }
    let provider_span = inputs
        .parsed
        .ast()
        .statements()
        .get(nested.provider.statement())
        .map_err(|_| missing())?
        .span();
    let allocation_span = span(nested.allocation)?;
    let allocation = inputs
        .parsed
        .ast()
        .expressions()
        .get(nested.allocation.expression())
        .map_err(|_| missing())?;
    let Expression::Call { arguments, .. } = allocation.payload() else {
        return Err(missing());
    };
    let [argument] = arguments.as_slice() else {
        return Err(missing());
    };
    let literal = inputs
        .parsed
        .ast()
        .expressions()
        .get(argument.value)
        .map_err(|_| missing())?;
    let Expression::Literal(LiteralKind::Integer(kind)) = literal.payload() else {
        return Err(missing());
    };
    let literal_span = literal.span();
    let literal_text = inputs.sources.slice(literal_span).map_err(|_| missing())?;
    let integer = parse_integer_literal_text(literal_text, *kind, literal_span)?;

    let mut cfg = RefinedBody::default();
    let incoming = cfg.slot(owned);
    let flags = cfg.slot(shared(flags_ty));
    cfg.parameters = vec![incoming, flags];
    let [
        entry,
        iteration,
        zero,
        local_arm,
        incoming_arm,
        wrap,
        finish,
    ] = std::array::from_fn(|_| cfg.block());

    let thin_ptr = value(
        &mut cfg,
        entry,
        ROp::FunctionAddress { target: thin.thunk },
        EntityType::Value(thin.callable),
        span(nested.thin)?,
    );
    let initial = value(
        &mut cfg,
        entry,
        ROp::WrapScopedOwningCallable {
            body: RScopedOwningBody::Empty { callable: thin_ptr },
        },
        owned,
        span(nested.thin)?,
    );
    let provider = value(
        &mut cfg,
        entry,
        ROp::SharedReborrow { source: flags },
        shared(flags_ty),
        provider_span,
    );
    let cursor = value(
        &mut cfg,
        entry,
        ROp::Constant(ScalarConstant::Integer(0)),
        EntityType::Value(int),
        provider_span,
    );
    let count = value(
        &mut cfg,
        entry,
        ROp::ContainerLength { owner: provider },
        EntityType::Value(int),
        provider_span,
    );
    let has_first = value(
        &mut cfg,
        entry,
        ROp::Compare {
            operator: ComparisonOperator::LessThan,
            left: cursor,
            right: count,
        },
        EntityType::Value(boolean),
        provider_span,
    );
    term(
        &mut cfg,
        entry,
        RTerm::Branch {
            condition: has_first,
            when_true: iteration,
            when_false: zero,
        },
        provider_span,
    );

    let place = value(
        &mut cfg,
        iteration,
        ROp::ContainerElementPlace {
            owner: provider,
            index: cursor,
        },
        EntityType::Place(boolean),
        provider_span,
    );
    let element = value(
        &mut cfg,
        iteration,
        ROp::BorrowBegin {
            kind: LoanKind::Shared,
            place,
        },
        shared(boolean),
        provider_span,
    );
    let seed = value(
        &mut cfg,
        iteration,
        ROp::Constant(ScalarConstant::Integer(integer)),
        EntityType::Value(int),
        literal_span,
    );
    let list = value(
        &mut cfg,
        iteration,
        ROp::ContainerConstruct {
            container: list_ty,
            elements: vec![seed],
        },
        EntityType::Value(list_ty),
        allocation_span,
    );
    let condition = value(
        &mut cfg,
        iteration,
        ROp::ReadLoan { loan: element },
        EntityType::Value(boolean),
        span(nested.condition)?,
    );
    let control_span = span(nested.control)?;
    term(
        &mut cfg,
        iteration,
        RTerm::Branch {
            condition,
            when_true: local_arm,
            when_false: incoming_arm,
        },
        control_span,
    );

    let selected_child = cfg.slot(owned);
    let local_span = span(nested.first_local)?;
    let closure = value(
        &mut cfg,
        local_arm,
        ROp::ClosureConstruct {
            closure: local.callable,
            thunk: local.thunk,
            captures: vec![list],
        },
        EntityType::Value(local.callable),
        local_span,
    );
    let formed = value(
        &mut cfg,
        local_arm,
        ROp::PackScopedOwningCallable { payload: closure },
        owned,
        local_span,
    );
    statement(
        &mut cfg,
        local_arm,
        ROp::Drop { owner: incoming },
        None,
        control_span,
    );
    statement(
        &mut cfg,
        local_arm,
        ROp::Alias { source: formed },
        Some(selected_child),
        control_span,
    );
    term(&mut cfg, local_arm, RTerm::Goto(wrap), control_span);

    statement(
        &mut cfg,
        incoming_arm,
        ROp::Drop { owner: list },
        None,
        control_span,
    );
    statement(
        &mut cfg,
        incoming_arm,
        ROp::Alias { source: incoming },
        Some(selected_child),
        control_span,
    );
    term(&mut cfg, incoming_arm, RTerm::Goto(wrap), control_span);

    let selected_parent = cfg.slot(owned);
    let wrap_span = span(nested.wrapping)?;
    let outer = value(
        &mut cfg,
        wrap,
        ROp::WrapScopedOwningCallable {
            body: RScopedOwningBody::Capture {
                inner: selected_child,
            },
        },
        owned,
        wrap_span,
    );
    statement(
        &mut cfg,
        wrap,
        ROp::Drop { owner: initial },
        None,
        wrap_span,
    );
    let jump = span(nested.jump)?;
    statement(&mut cfg, wrap, ROp::BorrowEnd { loan: element }, None, jump);
    statement(
        &mut cfg,
        wrap,
        ROp::BorrowEnd { loan: provider },
        None,
        jump,
    );
    statement(
        &mut cfg,
        wrap,
        ROp::Alias { source: outer },
        Some(selected_parent),
        wrap_span,
    );
    term(&mut cfg, wrap, RTerm::Goto(finish), jump);

    statement(
        &mut cfg,
        zero,
        ROp::Drop { owner: incoming },
        None,
        provider_span,
    );
    statement(
        &mut cfg,
        zero,
        ROp::BorrowEnd { loan: provider },
        None,
        provider_span,
    );
    statement(
        &mut cfg,
        zero,
        ROp::Alias { source: initial },
        Some(selected_parent),
        provider_span,
    );
    term(&mut cfg, zero, RTerm::Goto(finish), provider_span);

    let invocation = span(receipt.invoke)?;
    statement(
        &mut cfg,
        finish,
        ROp::CallableInvoke {
            callable: selected_parent,
            arguments: Vec::new(),
        },
        None,
        invocation,
    );
    statement(
        &mut cfg,
        finish,
        ROp::Drop {
            owner: selected_parent,
        },
        None,
        inputs.span,
    );
    term(&mut cfg, finish, RTerm::Return(None), inputs.span);
    Ok(cfg)
}

fn shared(target: SsaTypeId) -> EntityType {
    EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    }
}

fn value(cfg: &mut RefinedBody, block: BlockRef, op: ROp, ty: EntityType, span: Span) -> Slot {
    let slot = cfg.slot(ty);
    statement(cfg, block, op, Some(slot), span);
    slot
}

fn statement(cfg: &mut RefinedBody, block: BlockRef, op: ROp, result: Option<Slot>, span: Span) {
    cfg.blocks[block.0].statements.push(RStmt {
        loop_tag: None,
        fresh_loop_tag: None,
        loan_tag: None,
        op,
        results: result.into_iter().collect(),
        span,
    });
}

fn term(cfg: &mut RefinedBody, block: BlockRef, term: RTerm, span: Span) {
    for successor in term.successors() {
        cfg.blocks[successor.0].has_predecessor = true;
    }
    cfg.blocks[block.0].terminator = Some((term, span));
    cfg.blocks[block.0].origin.get_or_insert(span);
}
