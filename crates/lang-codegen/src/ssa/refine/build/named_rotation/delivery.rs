use super::*;
use crate::ssa::model::{BinaryOperator, LoanKind, ScalarConstant};
use crate::ssa::{
    model::SsaTypeId,
    refine::body::{BlockRef, Slot, holder_child::HolderChild},
};
use lang_frontend::{ownership_checking::UnitIterationSourceAccess, type_checking::BuiltinType};

pub(super) struct FirstGuard {
    pub(super) element: Slot,
    pub(super) source_body: StatementId,
    pub(super) protecting: Slot,
    pub(super) cursor: Slot,
    length: Slot,
    boolean: lang_frontend::type_checking::UnitTypeId,
    pub(super) int_ty: SsaTypeId,
    element_ty: SsaTypeId,
    pub(super) zero: BlockRef,
    pub(super) header: BlockRef,
    span: Span,
}

impl NamedBuilder<'_> {
    pub(super) fn rotation_guarded_first(
        &mut self,
        template: &lang_frontend::ownership_checking::UnitIterationOwnershipPlan,
        statement: StatementId,
    ) -> Result<FirstGuard, LoweringError> {
        self.named_guarded_first(
            template,
            statement,
            &lang_frontend::type_checking::UnitSequentialIterationBinding::Discard,
        )
    }

    pub(super) fn named_guarded_first(
        &mut self,
        template: &lang_frontend::ownership_checking::UnitIterationOwnershipPlan,
        statement: StatementId,
        binding: &lang_frontend::type_checking::UnitSequentialIterationBinding,
    ) -> Result<FirstGuard, LoweringError> {
        let node = self
            .inputs
            .parsed
            .ast()
            .statements()
            .get(statement)
            .map_err(|_| error(LoweringErrorKind::MissingFact, self.inputs.span))?;
        let span = node.span();
        let lang_frontend::parser::Statement::For {
            source,
            body: source_body,
            ..
        } = node.payload()
        else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let source_body = *source_body;
        let source = self.named_container_symbol(*source, span)?;
        if !matches!(template.source(), Some(lang_frontend::ownership_checking::UnitLoanTarget::Place(place))
                if place.is_root() && place.root() == source)
            || template.source_access() != UnitIterationSourceAccess::Shared
            || template.descriptor().binding() != binding
        {
            return Err(missing());
        }
        let int = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Int)
            .ok_or_else(missing)?;
        let boolean = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Boolean)
            .ok_or_else(missing)?;
        let int_ty = self.ssa_type(int, span)?;
        let element = self.ssa_type(template.descriptor().element_type(), span)?;
        let container = self.ssa_type(template.descriptor().source_type(), span)?;
        let formal = *self.borrowed.get(&source).ok_or_else(missing)?;
        let protecting_loan = self.value(
            ROp::SharedReborrow { source: formal },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: container,
            },
            span,
        )?;
        let length = self.value(
            ROp::ContainerLength {
                owner: protecting_loan,
            },
            EntityType::Value(int_ty),
            span,
        )?;
        let cursor = self.value(
            ROp::Constant(ScalarConstant::Integer(0)),
            EntityType::Value(int_ty),
            span,
        )?;
        let [header, body, exhausted] = [self.body.block(), self.body.block(), self.body.block()];
        self.goto(header, span)?;
        self.guard_list_delivery_edge(cursor, length, boolean, [header, body, exhausted], span)?;
        self.enter(body);
        let delivered = self.deliver_shared_sequential_element(
            protecting_loan,
            cursor,
            element,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: element,
            },
            false,
            span,
        )?;
        if !self.body.blocks[exhausted.0].statements.is_empty() {
            return Err(missing());
        }
        Ok(FirstGuard {
            element: delivered,
            source_body,
            protecting: protecting_loan,
            cursor,
            length,
            boolean,
            int_ty,
            element_ty: element,
            zero: exhausted,
            header,
            span,
        })
    }
    pub(super) fn rotation_guarded_second<const N: usize>(
        &mut self,
        first: FirstGuard,
        carry: [Slot; N],
        edge_span: Option<Span>,
    ) -> Result<FirstGuard, LoweringError> {
        let at = first.span;
        let edge_at = edge_span.unwrap_or(at);
        let missing = || error(LoweringErrorKind::MissingFact, at);
        if !self.body.blocks[first.zero.0].statements.is_empty()
            || carry
                .iter()
                .any(|slot| *slot == first.element || *slot == first.protecting)
        {
            return Err(missing());
        }
        let scalar = EntityType::Value(first.int_ty);
        let one = self.value(ROp::Constant(ScalarConstant::Integer(1)), scalar, at)?;
        let cursor = self.value(
            ROp::Binary {
                operator: BinaryOperator::Add,
                left: first.cursor,
                right: one,
            },
            scalar,
            at,
        )?;
        let [header, body, exhausted] = [self.body.block(), self.body.block(), self.body.block()];
        for block in [header, body, exhausted] {
            self.body.blocks[block.0].pinned.extend(carry);
            self.body.blocks[block.0].pinned.push(first.protecting);
        }
        self.body.blocks[header.0].preserve_header = true;
        self.goto(header, edge_at)?;
        self.guard_list_delivery_edge(
            cursor,
            first.length,
            first.boolean,
            [header, body, exhausted],
            at,
        )?;
        self.enter(body);
        let element = self.deliver_shared_sequential_element(
            first.protecting,
            cursor,
            first.element_ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: first.element_ty,
            },
            false,
            at,
        )?;
        if element == first.element || !self.body.blocks[exhausted.0].statements.is_empty() {
            return Err(missing());
        }
        Ok(FirstGuard {
            element,
            cursor,
            zero: exhausted,
            header,
            ..first
        })
    }
    pub(super) fn rotation_guarded_steady(
        &mut self,
        second: FirstGuard,
        initial: [Slot; 5],
    ) -> Result<(FirstGuard, Slot, [Slot; 4]), LoweringError> {
        let at = second.span;
        let missing = || error(LoweringErrorKind::MissingFact, at);
        if !self.body.blocks[second.zero.0].statements.is_empty() {
            return Err(missing());
        }
        let [backing, older, older_child, current, current_child] = initial;
        let older = HolderChild::new(older, older_child);
        let current = HolderChild::new(current, current_child);
        let older_role = older.reserve_like(&mut self.body).ok_or_else(missing)?;
        let current_role = current.reserve_like(&mut self.body).ok_or_else(missing)?;
        let [a, b] = older_role.slots();
        let [c, d] = current_role.slots();
        let role_slots = [a, b, c, d];
        for (actual, role) in older
            .aliases_to(older_role, &self.body)
            .ok_or_else(missing)?
            .into_iter()
            .chain(
                current
                    .aliases_to(current_role, &self.body)
                    .ok_or_else(missing)?,
            )
        {
            self.push(ROp::Alias { source: actual }, vec![role], at)?;
        }
        let scalar = EntityType::Value(second.int_ty);
        let cursor = self.body.slot(scalar);
        self.advance_rotation_cursor(second.cursor, cursor, second.int_ty, at)?;
        let [header, body, exhausted] = [self.body.block(), self.body.block(), self.body.block()];
        for block in [header, body, exhausted] {
            self.body.blocks[block.0].pinned.extend(role_slots);
            self.body.blocks[block.0]
                .pinned
                .extend([backing, second.protecting, cursor]);
        }
        self.body.blocks[header.0].preserve_header = true;
        self.goto(header, at)?;
        self.guard_list_delivery_edge(
            cursor,
            second.length,
            second.boolean,
            [header, body, exhausted],
            at,
        )?;
        self.enter(body);
        let element = self.deliver_shared_sequential_element(
            second.protecting,
            cursor,
            second.element_ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: second.element_ty,
            },
            false,
            at,
        )?;
        if element == second.element || !self.body.blocks[exhausted.0].statements.is_empty() {
            return Err(missing());
        }
        Ok((
            FirstGuard {
                element,
                cursor,
                zero: exhausted,
                header,
                ..second
            },
            cursor,
            role_slots,
        ))
    }

    pub(super) fn advance_rotation_cursor(
        &mut self,
        prior: Slot,
        next: Slot,
        int: SsaTypeId,
        at: Span,
    ) -> Result<(), LoweringError> {
        let one = self.value(
            ROp::Constant(ScalarConstant::Integer(1)),
            EntityType::Value(int),
            at,
        )?;
        self.push(
            ROp::Binary {
                operator: BinaryOperator::Add,
                left: prior,
                right: one,
            },
            vec![next],
            at,
        )
    }

    pub(super) fn rotation_close_backedge(
        &mut self,
        phase: FirstGuard,
        cursor: Slot,
        roles: [Slot; 4],
        outgoing: [Slot; 4],
    ) -> Result<(), LoweringError> {
        let span = phase.span;
        let [older, older_child, current, current_child] = outgoing;
        let [older_role, older_pin, current_role, current_pin] = roles;
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let older = HolderChild::new(older, older_child)
            .aliases_to(HolderChild::new(older_role, older_pin), &self.body)
            .ok_or_else(invalid)?;
        let current = HolderChild::new(current, current_child)
            .aliases_to(HolderChild::new(current_role, current_pin), &self.body)
            .ok_or_else(invalid)?;
        for (actual, role) in older.into_iter().chain(current) {
            self.push(ROp::Alias { source: actual }, vec![role], span)?;
        }
        self.advance_rotation_cursor(phase.cursor, cursor, phase.int_ty, span)?;
        self.goto(phase.header, span)
    }
    pub(super) fn rotation_close_independent(
        &mut self,
        phase: FirstGuard,
    ) -> Result<(), LoweringError> {
        // The first guard initialized a single cursor slot. Update the same
        // slot on the backedge; Refine emits its actual header phi parameter.
        self.body.blocks[phase.header.0].preserve_header = true;
        self.advance_rotation_cursor(phase.cursor, phase.cursor, phase.int_ty, phase.span)?;
        self.goto(phase.header, phase.span)?;
        self.enter(phase.zero);
        self.push(
            ROp::BorrowEnd {
                loan: phase.protecting,
            },
            vec![],
            phase.span,
        )
    }
}
