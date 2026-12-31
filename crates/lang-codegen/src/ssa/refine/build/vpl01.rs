//! Ordinary VPL-01 source evaluation and exact Slot mapping. This is the
//! real Builder path, held closed at dispatch pending receipt parity.
use super::*;
use crate::ssa::model::LoanKind;
use crate::ssa::refine::{
    emit::vpl01::{IssuedSlots, ParentSlots, Planned},
    inline_projection_authority::{OrdinaryConsumer, OrdinaryPlan},
};
use lang_frontend::type_checking::BuiltinType;

#[derive(Clone, Copy)]
struct Reserved {
    root: Slot,
    index: Option<Slot>,
}
#[derive(Clone, Copy)]
struct Active {
    child: Slot,
    parent_to_end: Option<Slot>,
}
impl Builder<'_, '_> {
    fn vpl_root_slot(&self, plan: OrdinaryPlan) -> Result<Slot, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, plan.call_span);
        let slot = if let Some(index) = plan.root_entry {
            let slot = *self.borrowed.get(&plan.root).ok_or_else(invalid)?;
            if self.body.parameters.get(index) != Some(&slot)
                || self.body.slots.get(slot.0)
                    != Some(&EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: plan.root_type,
                    })
            {
                return Err(invalid());
            }
            slot
        } else {
            if plan.index.is_none()
                || self.dead.contains(&plan.root)
                || self.borrowed.contains_key(&plan.root)
            {
                return Err(invalid());
            }
            let slot = *self.bindings.get(&plan.root).ok_or_else(invalid)?;
            if self.body.slots.get(slot.0) != Some(&EntityType::Value(plan.root_type)) {
                return Err(invalid());
            }
            slot
        };
        Ok(slot)
    }

    /// Evaluate the one written index before later source arguments; perform
    /// the bounds check immediately. There is no field access or materialized
    /// exclusive element loan held across later argument evaluation.
    fn reserve_vpl(&mut self, plan: OrdinaryPlan) -> Result<Reserved, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, plan.call_span);
        let root = self.vpl_root_slot(plan)?;
        let index = if let Some(index) = plan.index {
            let slot = self
                .lower_index_with_receiver(index, &[], IndexReceiver::Other)?
                .ok_or_else(invalid)?;
            let slot = self.snapshot_binding_if_name(index, slot)?;
            let place = self.value(
                ROp::ContainerElementPlace {
                    owner: root,
                    index: slot,
                },
                EntityType::Place(plan.owner),
                plan.projection_span,
            )?;
            let loan = self.value(
                ROp::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: plan.owner,
                },
                plan.projection_span,
            )?;
            self.push(ROp::BorrowEnd { loan }, Vec::new(), plan.projection_span)?;
            Some(slot)
        } else {
            None
        };
        let issued = IssuedSlots::reserved(plan, root, index).ok_or_else(invalid)?;
        if self.body.vpl_issued.insert(plan.call, issued).is_some() {
            return Err(invalid());
        }
        Ok(Reserved { root, index })
    }

    /// All arguments have completed. Re-resolve the same authored root; use
    /// the saved index value, never re-evaluate the written index. The child
    /// is created from the actual named parameter/element parent Loan Slot.
    fn activate_vpl(
        &mut self,
        plan: OrdinaryPlan,
        reserved: Reserved,
        append_element: Option<Slot>,
    ) -> Result<Active, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, plan.call_span);
        if !self.body.vpl_formations.is_empty()
            || self.current(plan.call_span)? != BlockRef(0)
            || self.vpl_root_slot(plan)? != reserved.root
        {
            return Err(invalid());
        }
        let root = reserved.root;
        let (parent, origin, parent_to_end) = if let Some(index) = reserved.index {
            let place = self.value(
                ROp::ContainerElementPlace { owner: root, index },
                EntityType::Place(plan.owner),
                plan.projection_span,
            )?;
            let parent = self.value(
                ROp::BorrowBegin {
                    place,
                    kind: LoanKind::Exclusive,
                },
                EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: plan.owner,
                },
                plan.projection_span,
            )?;
            (
                parent,
                ParentSlots::Element { root, place, index },
                Some(parent),
            )
        } else {
            let entry_index = plan.root_entry.ok_or_else(invalid)?;
            if plan.index.is_some() || plan.root_type != plan.owner {
                return Err(invalid());
            }
            (root, ParentSlots::Parameter { entry_index }, None)
        };
        let child = self.value(
            ROp::VplInlineFieldLoan {
                base: parent,
                field: plan.field_index,
            },
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                target: plan.field,
            },
            plan.projection_span,
        )?;
        if self
            .body
            .vpl_formations
            .insert(
                child,
                Planned {
                    source: plan,
                    parent,
                    origin,
                    append_element,
                },
            )
            .is_some()
        {
            return Err(invalid());
        }
        Ok(Active {
            child,
            parent_to_end,
        })
    }

    fn retire_vpl(&mut self, active: Active, span: Span) -> Result<(), LoweringError> {
        self.push(ROp::BorrowEnd { loan: active.child }, Vec::new(), span)?;
        if let Some(parent) = active.parent_to_end {
            self.push(ROp::BorrowEnd { loan: parent }, Vec::new(), span)?;
        }
        Ok(())
    }

    /// The exact selected append/direct call only. Preserves ordinary source
    /// evaluation order, Value delivery and existing drop points. It never
    /// enters the generic move/swap/heap projection admission.
    pub(super) fn lower_vpl01(
        &mut self,
        expression: ExpressionId,
    ) -> Result<Option<Lowered>, LoweringError> {
        let Some(plan) = OrdinaryPlan::select(self.inputs, self.types)
            .filter(|plan| plan.call == self.unit(expression))
        else {
            return Ok(None);
        };
        let span = plan.call_span;
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        if self.current(span)? != BlockRef(0) {
            return Err(invalid());
        }
        let int = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Int)
            .ok_or_else(invalid)?;
        match plan.consumer {
            OrdinaryConsumer::Append { element } => {
                let reserved = self.reserve_vpl(plan)?;
                let slot = self.required_element(element)?.ok_or_else(invalid)?;
                let element_slot = self.adapt(slot, element, int)?;
                if !self
                    .body
                    .vpl_issued
                    .get_mut(&plan.call)
                    .ok_or_else(invalid)?
                    .evaluated_append(plan, element, element_slot)
                {
                    return Err(invalid());
                }
                self.deliver(element);
                let active = self.activate_vpl(plan, reserved, Some(element_slot))?;
                self.push(
                    ROp::ContainerAppendInout {
                        loan: active.child,
                        element: element_slot,
                    },
                    Vec::new(),
                    span,
                )?;
                self.retire_vpl(active, span)?;
                self.drops(UnitDropPoint::AfterExpression(plan.operand))?;
                self.drops(UnitDropPoint::AfterExpression(self.unit(element)))?;
            }
            OrdinaryConsumer::Direct { callee, parameter } => {
                let (Expression::Call { arguments, .. }, _) = self.node(expression)? else {
                    return Err(invalid());
                };
                let descriptor = self
                    .inputs
                    .typed
                    .call(plan.call)
                    .ok_or_else(invalid)?
                    .clone();
                let mut source_order: Vec<_> = descriptor.arguments().iter().collect();
                source_order.sort_by_key(|arg| arg.argument_index());
                let mut slots = vec![None; arguments.len()];
                let mut reserved = None;
                let mut delivered = Vec::new();
                for formal in source_order {
                    let arg = arguments.get(formal.argument_index()).ok_or_else(invalid)?;
                    if formal.parameter_index() == parameter {
                        if self.unit(arg.value) != plan.operand
                            || reserved.replace(self.reserve_vpl(plan)?).is_some()
                        {
                            return Err(invalid());
                        }
                    } else {
                        let value = self.required(arg.value)?.ok_or_else(invalid)?;
                        let value = self.adapt(value, arg.value, int)?;
                        self.repoint_temporary(arg.value, value);
                        if slots
                            .get_mut(formal.parameter_index())
                            .ok_or_else(invalid)?
                            .replace(value)
                            .is_some()
                        {
                            return Err(invalid());
                        }
                        delivered.push(arg.value);
                    }
                }
                for argument in delivered {
                    self.deliver(argument);
                }
                let active = self.activate_vpl(plan, reserved.ok_or_else(invalid)?, None)?;
                if slots
                    .get_mut(parameter)
                    .ok_or_else(invalid)?
                    .replace(active.child)
                    .is_some()
                {
                    return Err(invalid());
                }
                let arguments = slots
                    .into_iter()
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(invalid)?;
                self.owner_unit_call(
                    plan.call,
                    ROp::DirectCall {
                        callee,
                        receiver: None,
                        arguments,
                    },
                    span,
                )?;
                self.retire_vpl(active, span)?;
            }
        }
        self.drops(UnitDropPoint::CallReturn(plan.call))?;
        Ok(Some(Lowered::Unit))
    }
}

/// Explicit test-only real Builder invocation; all normal binding, statement,
/// cleanup and receipt finalization logic remains in build_inner.
pub(in crate::ssa::refine) fn build_selected(
    inputs: &RefineInputs<'_>,
    entities: &[crate::ssa::model::EntityId],
    types: &RefineTypes<'_>,
    call: UnitExpressionId,
) -> Result<RefinedBody, LoweringError> {
    if OrdinaryPlan::select(inputs, types).is_none_or(|plan| plan.call != call) {
        return Err(error(LoweringErrorKind::UnsupportedNode, inputs.span));
    }
    super::build_inner(inputs, entities, types, None, &[], None, None, Some(call))
}
