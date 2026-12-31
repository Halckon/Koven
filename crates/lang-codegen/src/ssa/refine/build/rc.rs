//! Intrinsic `Rc<T>` (SPEC-0359), `RangeView` reads, and member-call receivers in the refined CFG.
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitDropPoint,
    parser::Expression,
    source::Span,
    type_checking::{
        ParameterMode, RcOperationKind, UnitCallDescriptor, UnitCallReceiverOrigin,
        UnitConstructionTarget, UnitExpressionId,
    },
};

use super::{
    Builder, Lowered, callable::ProjectionLoan, container::narrowed_owner::MutationOwner,
    element_field::ReceiverAddress, field::OwnerRef, value::field::OwnerLoan,
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId},
    refine::{
        body::{ROp, Slot},
        element_field_path::ElementPath,
    },
};

pub(in crate::ssa::refine::build) mod receiver;

impl Builder<'_, '_> {
    pub(super) fn range_iteration_loan(
        &mut self,
        plan: &lang_frontend::ownership_checking::UnitIterationOwnershipPlan,
        source: ExpressionId,
        ty: SsaTypeId,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        let actual = self.ungrouped_expr(source)?;
        let id = self.unit(actual);
        if self.inputs.has_range_use(
            id,
            crate::ssa::refine::drop_index::RangeRole::IterationSource,
        ) {
            let Some((view, protecting, continued)) =
                self.lower_range_call_at(actual, Some(plan), span)?
            else {
                return Ok(None);
            };
            let loan =
                self.attach_short_range_metadata(id, (view, protecting, continued), ty, span)?;
            return Ok(Some(loan));
        }
        let symbol = self.named_container_symbol(source, span)?;
        if let Some(&view) = self.range_views.get(&symbol) {
            let place = self.value(ROp::RootPlace { owner: view }, EntityType::Place(ty), span)?;
            let loan = self.value(
                ROp::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: ty,
                },
                span,
            )?;
            return Ok(Some(loan));
        }
        let caller_loan = *self
            .borrowed
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let loan = self.value(
            ROp::SharedReborrow {
                source: caller_loan,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: ty,
            },
            span,
        )?;
        Ok(Some(loan))
    }

    pub(super) fn lower_range_size(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .range_size(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver().expression();
        let view = if let Some(loan) = self.this_receiver_loan(receiver)? {
            loan
        } else {
            let symbol = self.named_container_symbol(receiver, span)?;
            self.range_views
                .get(&symbol)
                .or_else(|| self.borrowed.get(&symbol))
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
        };
        let result_ty = self.ssa_type(self.expression_type(expression)?, span)?;
        let result = self.value(
            ROp::RangeLength { view },
            EntityType::Value(result_ty),
            span,
        )?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(result))
    }

    /// `Rc(payload)`: the payload is delivered into a fresh shared owner.
    pub(super) fn rc_construction(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .construction(id)
            .filter(|descriptor| {
                descriptor.expression() == id
                    && descriptor.target() == UnitConstructionTarget::IntrinsicRc
            })
            .cloned()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let [argument] = descriptor.arguments() else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let value = argument.argument().expression();
        let payload_ty = self.c(argument.parameter_type());
        let Some(supplied) =
            self.with_expected_nullable(payload_ty, span, |this| this.required(value))?
        else {
            return Ok(Lowered::Diverged);
        };
        let payload = self.adapt(supplied, value, payload_ty)?;
        self.deliver(value);
        let owner = self.ssa_type(self.c(descriptor.result_type()), span)?;
        Ok(Lowered::Value(self.value(
            ROp::SharedAllocate { owner, payload },
            EntityType::Value(owner),
            span,
        )?))
    }

    /// The owner value or shared handle-slot loan read by an Rc operation.
    pub(super) fn rc_owner(
        &mut self,
        receiver: ExpressionId,
    ) -> Result<ProjectionLoan, LoweringError> {
        let mut root = receiver;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        if let Some(view) = self.narrowed_view(root)? {
            return Ok((view, Vec::new(), vec![receiver]));
        }
        let (payload, span) = self.node(root)?;
        if self
            .inputs
            .typed
            .rc_operation(self.unit(root))
            .is_some_and(|operation| operation.kind() == RcOperationKind::Value)
        {
            return self.rc_payload_loan(root, span);
        }
        if self
            .inputs
            .typed
            .aggregate_projection(self.unit(root))
            .is_some()
        {
            return self.field_projection_loan(root, span);
        }
        if self.inputs.typed.element_place(self.unit(root)).is_some() {
            let element = self.expression_type(root)?;
            return self
                .borrowed_container_element_loan(receiver, element, span)?
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span));
        }
        if self.inputs.typed.expression_category(self.unit(receiver))
            == Some(lang_frontend::type_checking::ExpressionCategory::Temporary)
            || self.inputs.typed.expression_category(self.unit(root))
                == Some(lang_frontend::type_checking::ExpressionCategory::Temporary)
        {
            let slot = self
                .required(receiver)?
                .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
            return Ok((slot, Vec::new(), Vec::new()));
        }
        let Expression::Name = payload else {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        };
        let symbol = self.reference(span)?;
        let slot = self
            .borrowed
            .get(&symbol)
            .or_else(|| self.bindings.get(&symbol))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if self.inout_loan(symbol) == Some(slot) {
            // 独占借用的句柄先转为共享再借用，与其余读取一起归还。
            let lent = self.shared_test_source(slot, span)?;
            return Ok((lent.0, lent.1.into_iter().collect(), Vec::new()));
        }
        Ok((slot, Vec::new(), Vec::new()))
    }

    /// `owner.share()` retains a new strong owner; `owner.value` of a Copyable payload is
    /// read by copy.
    pub(super) fn rc_operation(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let descriptor = self
            .inputs
            .typed
            .rc_operation(self.unit(expression))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver();
        if receiver.source_unit() != self.inputs.source_unit {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let (owner, mut created, view_read) = self.rc_owner(receiver.expression())?;
        let ty = self.ssa_type(self.expression_type(expression)?, span)?;
        let result = match descriptor.kind() {
            RcOperationKind::Share => {
                self.value(ROp::SharedRetain { owner }, EntityType::Value(ty), span)?
            }
            RcOperationKind::Value
                if matches!(self.body.slots[owner.0], EntityType::Loan { .. }) =>
            {
                let loan = self.shared_rc_payload_loan(owner, ty, span)?;
                created.push(loan);
                self.value(ROp::ReadLoan { loan }, EntityType::Value(ty), span)?
            }
            RcOperationKind::Value => {
                let place = self.value(
                    ROp::SharedPayloadPlace { owner },
                    EntityType::Place(ty),
                    span,
                )?;
                self.value(ROp::ReadPlace { place }, EntityType::Value(ty), span)?
            }
        };
        for loan in created.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        for read in view_read {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        Ok(Lowered::Value(result))
    }

    /// `owner.value` of a MoveOnly payload lent to a Borrow call parameter.
    pub(super) fn borrowed_rc_payload_loan(
        &mut self,
        expression: ExpressionId,
        parameter: lang_frontend::type_checking::UnitTypeId,
        span: Span,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        if !self.move_only(parameter) {
            return Ok(None);
        }
        let mut root = expression;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        let id = self.unit(root);
        let Some(descriptor) = self
            .inputs
            .typed
            .rc_operation(id)
            .filter(|descriptor| descriptor.kind() == RcOperationKind::Value)
        else {
            return Ok(None);
        };
        if self.c(descriptor.payload_type()) != parameter {
            return Ok(None);
        }
        Ok(Some(self.rc_payload_loan(root, span)?))
    }
}

#[cfg(test)]
pub(in crate::ssa) mod map_temporary_cleanup {
    //! Exact temporary owner, lexical Guard and complete point sequences from Phase 3.
    use crate::ssa::lower_frontend::map_iteration::*;
    use lang_frontend::ownership_checking::{
        CleanupOwnerValue, DropFact, DropTarget, IterationPhiBoundary, IterationPhiIncomingKind,
    };

    pub(in crate::ssa) fn prove(
        parsed: &ParsedFile,
        owned: &OwnershipCheckedFile,
        plan: &MapIterationOwnershipPlan,
        body: StatementId,
        kind: IterationExitKind,
        guard: Option<guard::Local>,
        span: Span,
    ) -> Result<source_owner::Proof, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let unsupported = || error(LoweringErrorKind::UnsupportedNode, span);
        let descriptor = plan.descriptor();
        let statement = descriptor.statement();
        let lang_frontend::ownership_checking::IterationSource::BorrowedSource(
            LoanTarget::Temporary(source),
        ) = plan.source_kind()
        else {
            return Err(missing());
        };
        let source = *source;
        let origin = parsed
            .ast()
            .expressions()
            .get(source)
            .map_err(|_| missing())?
            .span();
        if kind == IterationExitKind::Fallthrough {
            return normal(owned, plan, body, origin, span);
        }
        let body_point = exit_shape::point(kind, statement, body);
        let exhaustion_point = DropPoint::LoopExit(statement);
        if !plan.closure_phis().is_empty()
            || !plan.closure_flow().header().is_empty()
            || !plan.closure_flow().exit().is_empty()
            || !plan.capture_graph().nodes().is_empty()
        {
            return Err(unsupported());
        }
        let conditions = owned.cleanup_conditions();
        let mut incomings = vec![(
            IterationPhiIncomingKind::Entry,
            DropPoint::AfterExpression(descriptor.source()),
            IterationPhiBoundary::Header,
        )];
        match kind {
            IterationExitKind::Fallthrough => incomings.push((
                IterationPhiIncomingKind::Fallthrough,
                body_point,
                IterationPhiBoundary::Header,
            )),
            IterationExitKind::Continue(expression) => incomings.push((
                IterationPhiIncomingKind::Continue(expression),
                body_point,
                IterationPhiBoundary::Header,
            )),
            IterationExitKind::Break(expression) => incomings.push((
                IterationPhiIncomingKind::Break(expression),
                body_point,
                IterationPhiBoundary::Exit,
            )),
            IterationExitKind::Return(_) => {}
            IterationExitKind::Exhaustion => return Err(missing()),
        }
        incomings.push((
            IterationPhiIncomingKind::Exhaustion,
            exhaustion_point,
            IterationPhiBoundary::Exit,
        ));
        for &(expected_kind, point, boundary) in &incomings {
            let incoming = unique(
                plan.closure_phi_incomings()
                    .iter()
                    .filter(|incoming| incoming.kind() == expected_kind),
            )
            .ok_or_else(missing)?;
            if incoming.point() != point
                || incoming.boundary() != boundary
                || conditions.get(incoming.condition()) != Some(&CleanupCondition::Always)
                || !incoming.bindings().is_empty()
            {
                return Err(missing());
            }
        }
        if plan.closure_phi_incomings().len() != incomings.len() {
            return Err(missing());
        }
        let source_drops = owned
            .drops()
            .iter()
            .copied()
            .filter(|fact| fact.target() == DropTarget::Temporary(source))
            .collect::<Vec<_>>();
        let drop = unique(
            source_drops
                .iter()
                .copied()
                .filter(|fact| fact.point() == exhaustion_point),
        )
        .ok_or_else(missing)?;
        let owner = drop.owner().ok_or_else(missing)?;
        if conditions.owner_value(owner)
            != Some(&CleanupOwnerValue::Expression {
                expression: source,
                origin,
            })
            || source_drops.iter().any(|fact| {
                fact.owner() != Some(owner) || fact.value_origin() != origin || !ordinary(*fact)
            })
        {
            return Err(missing());
        }
        let terminal_body = exit_shape::terminal(kind);
        let transfer = if terminal_body {
            Some(
                unique(
                    source_drops
                        .iter()
                        .copied()
                        .filter(|fact| fact.point() == body_point),
                )
                .ok_or_else(missing)?,
            )
        } else {
            None
        };
        if source_drops.iter().any(|fact| {
            fact.point() != exhaustion_point && (!terminal_body || fact.point() != body_point)
        }) {
            return Err(missing());
        }
        if source_drops.len() != 1 + usize::from(terminal_body)
            || owned
                .drops()
                .iter()
                .filter(|fact| fact.owner() == Some(owner))
                .copied()
                .collect::<Vec<_>>()
                != source_drops
        {
            return Err(missing());
        }
        let local_drop = guard
            .map(|guard| guard_drop(owned, guard, body_point, span))
            .transpose()?;
        if (kind == IterationExitKind::Fallthrough) != guard.is_none()
            || local_drop.is_some_and(|fact| fact.owner() == Some(owner))
        {
            return Err(missing());
        }
        exit_shape::cleanup(owned, plan, body, kind, span)?;
        let terminal = vec![
            IterationCleanupAction::FinishProvider(statement),
            IterationCleanupAction::EndSource(statement),
            IterationCleanupAction::Drop(drop),
        ];
        let mut body_actions = local_drop
            .into_iter()
            .map(IterationCleanupAction::Drop)
            .collect::<Vec<_>>();
        body_actions.extend([
            IterationCleanupAction::EndBinding {
                statement,
                symbol: descriptor.value_binding(),
            },
            IterationCleanupAction::EndBinding {
                statement,
                symbol: descriptor.key_binding(),
            },
        ]);
        if let Some(transfer) = transfer {
            body_actions.extend([
                IterationCleanupAction::FinishProvider(statement),
                IterationCleanupAction::EndSource(statement),
                IterationCleanupAction::Drop(transfer),
            ]);
        }
        for (expected_kind, point, actions) in [
            (kind, body_point, body_actions),
            (IterationExitKind::Exhaustion, exhaustion_point, terminal),
        ] {
            let exit = unique(
                plan.exits()
                    .iter()
                    .filter(|exit| exit.kind() == expected_kind),
            )
            .ok_or_else(missing)?;
            if exit.actions() != actions {
                if kind == IterationExitKind::Fallthrough && expected_kind == kind {
                    return Err(unsupported());
                }
                return Err(missing());
            }
            let expected = actions
                .iter()
                .filter_map(|action| match action {
                    IterationCleanupAction::Drop(fact) => Some(*fact),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let actual = owned
                .drops()
                .iter()
                .copied()
                .filter(|fact| fact.point() == point)
                .collect::<Vec<_>>();
            if actual.len() != expected.len() || expected.iter().any(|fact| !actual.contains(fact))
            {
                return Err(missing());
            }
        }
        Ok(source_owner::Proof {
            flow: None,
            disposition: source_owner::Disposition::Drop(drop),
            transfer,
            conditional_return: None,
        })
    }

    fn ordinary(fact: DropFact) -> bool {
        fact.condition().is_none()
            && fact.capture_slot().is_none()
            && fact.instance_address().is_none()
    }

    fn guard_drop(
        owned: &OwnershipCheckedFile,
        guard: guard::Local,
        point: DropPoint,
        span: Span,
    ) -> Result<DropFact, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let fact = unique(
            owned
                .drops()
                .iter()
                .copied()
                .filter(|fact| fact.target() == DropTarget::Named(guard.symbol)),
        )
        .ok_or_else(missing)?;
        let owner = fact.owner().ok_or_else(missing)?;
        if fact.point() != point
            || fact.value_origin() != guard.origin
            || !ordinary(fact)
            || owned.cleanup_conditions().owner_value(owner)
                != Some(&CleanupOwnerValue::Expression {
                    expression: guard.initializer,
                    origin: guard.initializer_span,
                })
            || !matches!(owned.drops().iter().filter(|fact| fact.owner() == Some(owner))
                .collect::<Vec<_>>().as_slice(), [actual] if **actual == fact)
        {
            return Err(missing());
        }
        Ok(fact)
    }

    fn normal(
        owned: &OwnershipCheckedFile,
        plan: &MapIterationOwnershipPlan,
        body: StatementId,
        origin: Span,
        span: Span,
    ) -> Result<source_owner::Proof, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let unsupported = || error(LoweringErrorKind::UnsupportedNode, span);
        let descriptor = plan.descriptor();
        let statement = descriptor.statement();
        let lang_frontend::ownership_checking::IterationSource::BorrowedSource(
            LoanTarget::Temporary(source),
        ) = plan.source_kind()
        else {
            return Err(missing());
        };
        let source = *source;
        if !plan.closure_phis().is_empty()
            || !plan.closure_flow().header().is_empty()
            || !plan.closure_flow().exit().is_empty()
            || !plan.capture_graph().nodes().is_empty()
        {
            return Err(unsupported());
        }
        let conditions = owned.cleanup_conditions();
        let incoming_shapes = [
            (
                IterationPhiIncomingKind::Entry,
                DropPoint::AfterExpression(descriptor.source()),
                IterationPhiBoundary::Header,
            ),
            (
                IterationPhiIncomingKind::Fallthrough,
                DropPoint::AfterStatement(body),
                IterationPhiBoundary::Header,
            ),
            (
                IterationPhiIncomingKind::Exhaustion,
                DropPoint::LoopExit(statement),
                IterationPhiBoundary::Exit,
            ),
        ];
        for (kind, point, boundary) in incoming_shapes {
            let incoming = unique(
                plan.closure_phi_incomings()
                    .iter()
                    .filter(|incoming| incoming.kind() == kind),
            )
            .ok_or_else(missing)?;
            if incoming.point() != point
                || incoming.boundary() != boundary
                || conditions.get(incoming.condition()) != Some(&CleanupCondition::Always)
                || !incoming.bindings().is_empty()
            {
                return Err(missing());
            }
        }
        if plan.closure_phi_incomings().len() != incoming_shapes.len() {
            return Err(unsupported());
        }
        let drop = unique(
            owned
                .drops()
                .iter()
                .copied()
                .filter(|fact| fact.target() == DropTarget::Temporary(source)),
        )
        .ok_or_else(missing)?;
        if drop.point() != DropPoint::LoopExit(statement)
            || drop.value_origin() != origin
            || drop.condition().is_some()
            || drop.capture_slot().is_some()
            || drop.instance_address().is_some()
        {
            return Err(missing());
        }
        let owner = drop.owner().ok_or_else(missing)?;
        if conditions.owner_value(owner)
            != Some(&CleanupOwnerValue::Expression {
                expression: source,
                origin,
            })
            || owned
                .drops()
                .iter()
                .any(|fact| fact.owner() == Some(owner) && *fact != drop)
        {
            return Err(missing());
        }
        exit_shape::cleanup(owned, plan, body, IterationExitKind::Fallthrough, span)?;
        let body_plan = unique(
            plan.exits()
                .iter()
                .filter(|exit| exit.kind() == IterationExitKind::Fallthrough),
        )
        .ok_or_else(missing)?;
        let exhaustion = unique(
            plan.exits()
                .iter()
                .filter(|exit| exit.kind() == IterationExitKind::Exhaustion),
        )
        .ok_or_else(missing)?;
        let body_actions = [
            IterationCleanupAction::EndBinding {
                statement,
                symbol: descriptor.value_binding(),
            },
            IterationCleanupAction::EndBinding {
                statement,
                symbol: descriptor.key_binding(),
            },
        ];
        if body_plan.actions() != body_actions {
            return Err(unsupported());
        }
        if exhaustion.actions()
            != [
                IterationCleanupAction::FinishProvider(statement),
                IterationCleanupAction::EndSource(statement),
                IterationCleanupAction::Drop(drop),
            ]
        {
            return Err(missing());
        }
        Ok(source_owner::Proof {
            flow: None,
            disposition: source_owner::Disposition::Drop(drop),
            transfer: None,
            conditional_return: None,
        })
    }
}
