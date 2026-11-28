//! ABI adapters for the exact checked reader and the ordered wrapper calls.
use super::*;
use crate::ssa::{
    model::{EntityId, FunctionId, LoanKind},
    refine::RefineThunk,
};
use lang_frontend::ownership_checking::{ClosureCaptureMode, UnitLoanFact, UnitLoanTarget};

pub(in crate::ssa) enum ThunkRole<'a> {
    Thin,
    Reader(FunctionId, &'a UnitLoanFact),
    Wrapper,
}

pub(in crate::ssa::refine) fn build_named_thunk(
    inputs: &NamedInputs<'_>,
    types: &RefineTypes<'_>,
    thunk: &RefineThunk,
    role: ThunkRole<'_>,
    parameters: &[EntityId],
) -> Result<RefinedBody, LoweringError> {
    let mut builder = NamedBuilder::new(inputs, types);
    let at = builder.node(thunk.expression.expression())?.1;
    let missing = || error(LoweringErrorKind::MissingFact, at);
    match (
        role,
        thunk.environment,
        thunk.captures.as_slice(),
        parameters,
    ) {
        (ThunkRole::Thin, None, [], []) => {}
        (ThunkRole::Reader(callee, loan), Some(environment), [capture], [EntityId::Loan(_)]) => {
            let (node, call_span) = builder.node(loan.call().expression())?;
            let Expression::Call { arguments, .. } = node else {
                return Err(missing());
            };
            let [arg] = arguments.as_slice() else {
                return Err(missing());
            };
            let (_, argument_span) = builder.node(arg.value)?;
            if capture.mode != ClosureCaptureMode::Shared
                || capture.captured_view
                || loan.kind() != lang_frontend::ownership_checking::LoanKind::Shared
                || loan.call().source_unit() != inputs.source_unit
                || loan.argument() != UnitExpressionId::new(inputs.source_unit, arg.value)
                || loan.begin_span() != argument_span
                || loan.end_span() != call_span
                || !matches!(loan.target(), UnitLoanTarget::Place(place)
                    if place.is_root() && place.root() == capture.symbol)
            {
                return Err(missing());
            }
            let env_slot = builder.body.slot(shared(environment));
            builder.body.parameters.push(env_slot);
            let parent = builder.value(
                ROp::SharedFieldLoan {
                    base: env_slot,
                    field: 0,
                },
                shared(capture.storage),
                capture.span,
            )?;
            let child = builder.value(
                ROp::SharedReferenceFollow { source: parent },
                shared(capture.target),
                capture.span,
            )?;
            let actual_call_loan = builder.value(
                ROp::SharedReborrow { source: child },
                shared(capture.target),
                argument_span,
            )?;
            builder.push(
                ROp::DirectCall {
                    callee,
                    receiver: None,
                    arguments: vec![actual_call_loan],
                },
                vec![],
                call_span,
            )?;
            // Consume the matched CallReturn End first. The field-follow
            // loan and its projection parent are a separate thunk lifetime.
            builder.push(
                ROp::BorrowEnd {
                    loan: actual_call_loan,
                },
                vec![],
                call_span,
            )?;
            for loan in [child, parent] {
                builder.push(ROp::BorrowEnd { loan }, vec![], capture.span)?;
            }
        }
        (ThunkRole::Wrapper, Some(environment), [first, prior], [EntityId::Loan(_)]) => {
            let env_slot = builder.body.slot(shared(environment));
            builder.body.parameters.push(env_slot);
            for (field, capture) in [first, prior].into_iter().enumerate() {
                let view_type = capture.callable_view.ok_or_else(missing)?;
                if capture.mode != ClosureCaptureMode::Owned
                    || capture.captured_view
                    || capture.target != capture.storage
                {
                    return Err(missing());
                }
                let parent = builder.value(
                    ROp::SharedFieldLoan {
                        base: env_slot,
                        field,
                    },
                    shared(capture.storage),
                    capture.span,
                )?;
                let view = builder.value(
                    ROp::CallableViewOf { source: parent },
                    shared(view_type),
                    capture.span,
                )?;
                builder.push(
                    ROp::CallableInvokeView {
                        view,
                        arguments: vec![],
                    },
                    vec![],
                    capture.span,
                )?;
                for loan in [view, parent] {
                    builder.push(ROp::BorrowEnd { loan }, vec![], capture.span)?;
                }
            }
        }
        _ => return Err(missing()),
    }
    builder.terminate(RTerm::Return(None), at)?;
    Ok(builder.body)
}

fn shared(target: SsaTypeId) -> EntityType {
    EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    }
}
