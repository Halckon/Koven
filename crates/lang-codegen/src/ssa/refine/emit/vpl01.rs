//! Resolve physical IDs from independently planned real Refine Slots. The
//! ordinary selector is not enabled yet; no synthetic fixture creates a plan.
use super::*;
use crate::ssa::{
    model::{
        InstructionId,
        definition::{PrivateInlineConsumer, PrivateInlineParent},
    },
    refine::inline_projection_authority::{OrdinaryConsumer, OrdinaryPlan},
};

#[derive(Clone, Copy, Debug)]
pub(in crate::ssa::refine) enum ParentSlots {
    Parameter {
        entry_index: usize,
    },
    Element {
        root: Slot,
        place: Slot,
        index: Slot,
    },
}
#[derive(Clone, Copy, Debug)]
pub(in crate::ssa::refine) struct Planned {
    pub(in crate::ssa::refine) source: OrdinaryPlan,
    pub(in crate::ssa::refine) parent: Slot,
    pub(in crate::ssa::refine) origin: ParentSlots,
    pub(in crate::ssa::refine) append_element: Option<Slot>,
}
#[derive(Clone, Copy, Debug)]
struct Physical {
    source: OrdinaryPlan,
    parent: LoanId,
    origin: PrivateInlineParent,
    child: LoanId,
    formation: InstructionId,
    use_: PrivateInlineConsumer,
}
#[derive(Default)]
pub(in crate::ssa::refine) struct Emitted(Option<Physical>);
impl Emitted {
    pub(in crate::ssa::refine) fn formation(
        &mut self,
        body: &RefinedBody,
        statement: &super::super::body::RStmt,
        instruction: InstructionId,
        results: &[EntityId],
        current: &BTreeMap<Slot, EntityId>,
    ) -> Result<(), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, statement.span);
        let [result] = statement.results.as_slice() else {
            if matches!(statement.op, ROp::VplInlineFieldLoan { .. }) {
                return Err(invalid());
            }
            return Ok(());
        };
        let Some(plan) = body.vpl_formations.get(result).copied() else {
            if matches!(statement.op, ROp::VplInlineFieldLoan { .. }) {
                return Err(invalid());
            }
            return Ok(());
        };
        if self.0.is_some()
            || statement.span != plan.source.projection_span
            || !matches!(statement.op, ROp::VplInlineFieldLoan { base, field } if base == plan.parent && field == plan.source.field_index)
        {
            return Err(invalid());
        }
        let [EntityId::Loan(child)] = results else {
            return Err(invalid());
        };
        let resolve = |slot: Slot| current.get(&slot).copied().ok_or_else(invalid);
        let parent = loan(resolve(plan.parent)?, statement.span)?;
        let origin = match plan.origin {
            ParentSlots::Parameter { entry_index } => {
                PrivateInlineParent::Parameter { entry_index }
            }
            ParentSlots::Element {
                root,
                place: place_slot,
                index,
            } => PrivateInlineParent::Element {
                owner: resolve(root)?,
                place: place(resolve(place_slot)?, statement.span)?,
                index: value(resolve(index)?, statement.span)?,
            },
        };
        let use_ = match (plan.source.consumer, plan.append_element) {
            (OrdinaryConsumer::Append { .. }, Some(element)) => PrivateInlineConsumer::Append {
                element: value(resolve(element)?, statement.span)?,
            },
            (OrdinaryConsumer::Direct { callee, parameter }, None) => {
                PrivateInlineConsumer::Direct { callee, parameter }
            }
            _ => return Err(invalid()),
        };
        self.0 = Some(Physical {
            source: plan.source,
            parent,
            origin,
            child: *child,
            formation: instruction,
            use_,
        });
        Ok(())
    }

    pub(super) fn finish(
        &self,
        body: &RefinedBody,
        function: &mut Function,
        span: Span,
    ) -> Result<(), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let Some(physical) = self.0 else {
            return if body.vpl_formations.is_empty() {
                Ok(())
            } else {
                Err(invalid())
            };
        };
        if body.vpl_formations.len() != 1 || !function.private_inline_receipts.is_empty() {
            return Err(invalid());
        }
        // The expected consumer comes from authenticated typed dispatch and
        // the actual logical delivery Slots at formation, not by inferring
        // whichever same-type physical argument happens to use the child.
        let mut consumers = function.instructions.iter().filter(|inst| {
            inst.origin.span() == physical.source.call_span
                && match (&physical.use_, &inst.operation) {
                    (
                        PrivateInlineConsumer::Append { element },
                        Operation::ContainerAppendInout {
                            loan,
                            element: actual,
                        },
                    ) => *loan == physical.child && element == actual,
                    (
                        PrivateInlineConsumer::Direct { callee, parameter },
                        Operation::DirectCall {
                            callee: actual,
                            receiver: None,
                            arguments,
                        },
                    ) => {
                        callee == actual
                            && arguments.get(*parameter) == Some(&EntityId::Loan(physical.child))
                    }
                    _ => false,
                }
        });
        let consumer = consumers.next().ok_or_else(invalid)?.id;
        if consumers.next().is_some() {
            return Err(invalid());
        }
        let mut endings = function.instructions.iter().filter(|inst| {
            inst.origin.span() == physical.source.call_span
                && inst.operation
                    == (Operation::BorrowEnd {
                        loan: physical.child,
                    })
        });
        let end = endings.next().ok_or_else(invalid)?.id;
        if endings.next().is_some() {
            return Err(invalid());
        }
        function.private_inline_receipts.insert(
            physical.child,
            physical.source.physical_receipt(
                physical.parent,
                physical.origin,
                physical.formation,
                consumer,
                physical.use_,
                end,
            ),
        );
        Ok(())
    }
}
