//! Affine current/prior holder transport, distinct even at the same static site.
use super::*;

impl NamedBuilder<'_> {
    pub(super) fn rotation_first_holder(
        &mut self,
        request: Request,
        retirement: Retirement,
        element_end: &lang_frontend::ownership_checking::UnitIterationExitPlan,
        element: Slot,
        loop_body: StatementId,
    ) -> Result<Commit, LoweringError> {
        use crate::ssa::model::LoanKind;
        use lang_frontend::{
            ownership_checking::{
                ClosureCaptureEffect, ClosureCaptureMode, UnitIterationCleanupAction,
            },
            parser::AssignmentOperator,
        };
        let missing = || error(LoweringErrorKind::MissingFact, self.inputs.span);
        let [current, older, backing] = request.bindings;
        let [move_id, make_id] = request.assignments;
        let [Some(transfer), Some(replacement)] = request
            .assignments
            .map(|id| self.inputs.typed.assignment(id))
        else {
            return Err(missing());
        };
        let name = |id: UnitExpressionId| {
            if id.source_unit() != self.inputs.source_unit {
                return None;
            }
            let (node, span) = self.node(id.expression()).ok()?;
            if !matches!(node, Expression::Name) {
                return None;
            }
            self.inputs
                .references
                .get(&(span.start(), span.end()))
                .copied()
        };
        if [move_id, make_id]
            .iter()
            .any(|id| id.source_unit() != self.inputs.source_unit)
            || name(transfer.target()) != Some(older)
            || name(transfer.value()) != Some(current)
            || name(replacement.target()) != Some(current)
            || [transfer, replacement]
                .into_iter()
                .any(|fact| fact.operator() != AssignmentOperator::Assign || !fact.falls_through())
            || element_end.kind() != Exit::Fallthrough
            || element_end.point()
                != UnitDropPoint::AfterStatement(UnitStatementId::new(
                    self.inputs.source_unit,
                    loop_body,
                ))
            || element_end.actions()
                != [UnitIterationCleanupAction::EndElement(request.providers[0])]
        {
            return Err(missing());
        }
        let leaf = replacement.value();
        let declared = self.inputs.callables.get(&leaf).ok_or_else(missing)?;
        let [field] = declared.captures.as_slice() else {
            return Err(missing());
        };
        if field.symbol != backing
            || field.mode != ClosureCaptureMode::Shared
            || field.effect != ClosureCaptureEffect::Borrow
            || field.captured_view.is_some()
        {
            return Err(missing());
        }
        let [Some(old_first), Some(old_second), Some(owner)] =
            [current, older, backing].map(|id| self.bindings.get(&id).copied())
        else {
            return Err(missing());
        };
        if old_first == old_second
            || owner == old_first
            || owner == old_second
            || self.body.slots[owner.0] != EntityType::Value(field.ty)
        {
            return Err(missing());
        }
        let is_thin = |slot: Slot| {
            matches!(
                self.body.slots[slot.0],
                EntityType::Value(ty)
                    if matches!(self.types.ssa_types.get(ty.index()), Some(crate::ssa::model::SsaTypeKind::FunctionPointer { .. }))
            )
        };
        let previous_child = match retirement {
            Retirement::Initial(row) => {
                if row.target() != UnitDropTarget::Named(older)
                    || row.point() != UnitDropPoint::AfterExpression(transfer.value())
                    || row.is_conditional_temporary()
                    || self.body.slots[old_first.0] != self.body.slots[old_second.0]
                    || !is_thin(old_first)
                    || !is_thin(old_second)
                {
                    return Err(missing());
                }
                None
            }
            Retirement::Second(first) => {
                if first.previous_child.is_some()
                    || (old_first, old_second, owner)
                        != (first.current, first.previous, first.backing)
                    || !is_thin(old_second)
                    || self.body.slots[old_first.0] != EntityType::Value(declared.callable)
                    || self.body.slots[first.child.0]
                        != (EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: field.ty,
                        })
                    || element == first.child
                {
                    return Err(missing());
                }
                Some(first.child)
            }
            Retirement::Steady(prior) => {
                let retired_child = prior.previous_child.ok_or_else(missing)?;
                let child_ty = EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: field.ty,
                };
                if (old_first, old_second, owner) != (prior.current, prior.previous, prior.backing)
                    || self.body.slots[old_first.0] != EntityType::Value(declared.callable)
                    || self.body.slots[old_second.0] != EntityType::Value(declared.callable)
                    || self.body.slots[retired_child.0] != child_ty
                    || self.body.slots[prior.child.0] != child_ty
                    || retired_child == prior.child
                    || [retired_child, prior.child].contains(&element)
                {
                    return Err(missing());
                }
                Some(prior.child)
            }
        };
        let (leaf_at, transfer_at, make_at) = (
            self.node(leaf.expression())?.1,
            self.node(transfer.value().expression())?.1,
            self.node(make_id.expression())?.1,
        );
        let block = self.current(leaf_at)?;
        self.push(ROp::Drop { owner: old_second }, vec![], transfer_at)?;
        let incoming = self.value(
            ROp::Alias { source: old_first },
            self.body.slots[old_first.0],
            transfer_at,
        )?;
        self.bindings.remove(&current);
        self.bindings.insert(older, incoming);
        let start = self.body.blocks[block.0].statements.len();
        let actual = self.form_callable(leaf.expression(), leaf_at)?;
        let [root, begin, construct] = &self.body.blocks[block.0].statements[start..] else {
            return Err(missing());
        };
        let ([place], [child]) = (root.results.as_slice(), begin.results.as_slice()) else {
            return Err(missing());
        };
        if !matches!(root.op, ROp::RootPlace { owner: backing } if owner == backing)
            || !matches!(begin.op, ROp::BorrowBegin { place: at, kind: LoanKind::Shared } if at == *place)
            || !matches!(&construct.op, ROp::ClosureConstruct { captures, .. } if captures == &[*child])
            || construct.results != [actual]
            || *child == element
            || Some(*child) == previous_child
            || self.temporaries.remove(&leaf) != Some(actual)
        {
            return Err(missing());
        }
        let child = *child;
        let installed = self.value(
            ROp::Alias { source: actual },
            self.body.slots[actual.0],
            make_at,
        )?;
        self.bindings.insert(current, installed);
        let body_span = self
            .inputs
            .parsed
            .ast()
            .statements()
            .get(loop_body)
            .map_err(|_| missing())?
            .span();
        self.push(ROp::BorrowEnd { loan: element }, vec![], body_span)?;
        Ok(Commit {
            backing: owner,
            previous: incoming,
            previous_child,
            current: installed,
            child,
        })
    }
}
