//! Resolve the one authenticated lexical writer-wrapper plan through actual
//! Refine slots. No verifier authority is issued here; physical verification
//! independently reconstructs all operations and the unique ingress.
use super::{RefineCallable, RefineCapture, RefineInputs, body::Slot};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{ClosureCaptureMode as SsaCaptureMode, EntityId, Function, FunctionId, SsaTypeKind},
    unit_plan::narrow_writer_wrapper::{
        SourcePlan,
        physical_certificate::{Physical, Receipt},
    },
};
use lang_frontend::{
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, LoanKind},
    source::Span,
    type_checking::UnitExpressionId,
};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
struct Writer {
    host: FunctionId,
    thunk: FunctionId,
    root: Slot,
    initial: Slot,
    held: Slot,
    owner: Slot,
}
#[derive(Clone, Debug)]
struct Wrapper {
    thunk: FunctionId,
    owner: Slot,
    view: Slot,
    parent: Slot,
}
#[derive(Clone, Debug, Default)]
pub(super) struct Slots {
    source: Option<SourcePlan>,
    writer: Option<Writer>,
    writer_binding: Option<Slot>,
    wrapper: Option<Wrapper>,
}

/// Thunks can share the lexical source token; only its original host item
/// may form the two nominated closures.
pub(super) fn source<'i>(inputs: &'i RefineInputs<'_>) -> Option<&'i SourcePlan> {
    let plan = inputs.source_plan.narrow_writer(inputs.source_token)?;
    let declaration = inputs
        .names
        .names()
        .index()
        .declarations()
        .get(plan.lexical().index())?;
    (inputs.source_unit == plan.source_unit()
        && inputs.function_item == Some(declaration.root())
        && declaration.id() == plan.lexical())
    .then_some(plan)
}

impl Slots {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn permit(
        &mut self,
        inputs: &RefineInputs<'_>,
        lambda: UnitExpressionId,
        span: Span,
        capture: &RefineCapture,
        wrapper: &RefineCallable,
        source_slot: Slot,
        types: &[SsaTypeKind],
    ) -> bool {
        let Some(plan) = source(inputs) else {
            return false;
        };
        let Some(writer) = self.writer.as_ref() else {
            return false;
        };
        let Some(writer_plan) = inputs.callables.get(&plan.writer()) else {
            return false;
        };
        if self.source.as_ref() != Some(plan)
            || lambda != plan.wrapper()
            || span != plan.wrapper_span()
            || wrapper.captures.len() != 1
            || capture.symbol != plan.writer_symbol()
            || capture.mode != ClosureCaptureMode::Shared
            || capture.effect != ClosureCaptureEffect::Borrow
            || capture.borrow_kind != Some(LoanKind::Shared)
            || capture.captured_view.is_none()
            || capture.ty != writer_plan.callable
            || writer_plan.thunk != writer.thunk
            || self.writer_binding.is_some()
        {
            return false;
        }
        let Some(SsaTypeKind::ConcreteClosure {
            signature,
            captures,
            ..
        }) = types.get(capture.ty.index())
        else {
            return false;
        };
        let [root] = captures.as_slice() else {
            return false;
        };
        if !signature.parameters.is_empty()
            || !signature.returns.is_empty()
            || signature.never_returns
            || root.mode != SsaCaptureMode::Exclusive
            || types.get(root.ty.index())
                != Some(&SsaTypeKind::Integer {
                    bits: 32,
                    signed: true,
                })
        {
            return false;
        }
        // The binding may be a Refine alias. The ordinary emitter must resolve
        // it to the exact earlier writer ValueId before issuing any receipt.
        self.writer_binding = Some(source_slot);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn formed(
        &mut self,
        inputs: &RefineInputs<'_>,
        lambda: UnitExpressionId,
        callable: &RefineCallable,
        owner: Slot,
        root: Option<Slot>,
        initial: Option<Slot>,
        captures: &[Slot],
        parents: &[Slot],
        span: Span,
    ) -> Result<(), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let plan = source(inputs).ok_or_else(invalid)?;
        let key = inputs
            .source_plan
            .source(inputs.source_token)
            .ok_or_else(invalid)?;
        let host = inputs.function_ids.get(key).copied().ok_or_else(invalid)?;
        if lambda == plan.writer() {
            let [capture] = callable.captures.as_slice() else {
                return Err(invalid());
            };
            let [held] = captures else {
                return Err(invalid());
            };
            if span != plan.writer_span()
                || capture.symbol != plan.root()
                || capture.borrow_kind != Some(LoanKind::Exclusive)
                || !parents.is_empty()
                || self.source.is_some()
                || self.writer.is_some()
            {
                return Err(invalid());
            }
            self.source = Some(plan.clone());
            self.writer = Some(Writer {
                host,
                thunk: callable.thunk,
                root: root.ok_or_else(invalid)?,
                initial: initial.ok_or_else(invalid)?,
                held: *held,
                owner,
            });
        } else if lambda == plan.wrapper() {
            let [view] = captures else {
                return Err(invalid());
            };
            let [parent] = parents else {
                return Err(invalid());
            };
            if span != plan.wrapper_span()
                || self.source.as_ref() != Some(plan)
                || self.writer_binding.is_none()
                || self.wrapper.is_some()
                || self
                    .writer
                    .as_ref()
                    .is_none_or(|writer| writer.host != host)
            {
                return Err(invalid());
            }
            self.wrapper = Some(Wrapper {
                thunk: callable.thunk,
                owner,
                view: *view,
                parent: *parent,
            });
        } else {
            return Err(invalid());
        }
        Ok(())
    }

    pub(super) fn finish(
        &self,
        function: &mut Function,
        definitions: &BTreeMap<Slot, EntityId>,
    ) -> Result<(), LoweringError> {
        let Some(plan) = self.source.as_ref() else {
            return Ok(());
        };
        let invalid = || error(LoweringErrorKind::InvalidModel, plan.wrapper_span());
        let writer = self.writer.as_ref().ok_or_else(invalid)?;
        let wrapper = self.wrapper.as_ref().ok_or_else(invalid)?;
        if function.id() != writer.host || function.narrow_writer.is_some() {
            return Err(invalid());
        }
        let value = |slot: Slot| match definitions.get(&slot).copied() {
            Some(EntityId::Value(id)) => Ok(id),
            _ => Err(invalid()),
        };
        let loan = |slot: Slot| match definitions.get(&slot).copied() {
            Some(EntityId::Loan(id)) => Ok(id),
            _ => Err(invalid()),
        };
        let writer_id = value(writer.owner)?;
        if value(self.writer_binding.ok_or_else(invalid)?)? != writer_id {
            return Err(invalid());
        }
        let physical = Physical {
            host: writer.host,
            writer_thunk: writer.thunk,
            wrapper_thunk: wrapper.thunk,
            root: loan(writer.root)?,
            initial: value(writer.initial)?,
            held: loan(writer.held)?,
            writer: writer_id,
            wrapper: value(wrapper.owner)?,
            view: loan(wrapper.view)?,
            parent: loan(wrapper.parent)?,
        };
        function.narrow_writer = Some(Receipt::new(plan, physical).ok_or_else(invalid)?);
        Ok(())
    }
}
