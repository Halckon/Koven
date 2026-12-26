//! Affine first predecessor of the exact finite holder route.
use super::*;
use crate::ssa::{
    model::{SsaTypeId, SsaTypeKind},
    refine::body::{Slot, holder_child::HolderChild},
};
use lang_frontend::ownership_checking::{
    ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource,
    UnitIterationExitKind as Exit, UnitSelectedOwnedLoop, UnitSelectedOwnedLoopRole as Role,
};
use lang_frontend::type_checking::{SequentialContainerKind, UnitItemId, UnitTypeId};

pub(super) struct FirstDelivery {
    pub(super) source_loan: Slot,
    pub(super) cursor: Slot,
    pub(super) length: Slot,
    pub(super) step: Slot,
    pub(super) element: SsaTypeId,
    pub(super) boolean: UnitTypeId,
}

impl FirstDelivery {
    pub(super) fn new(
        source_loan: Slot,
        cursor: Slot,
        length: Slot,
        step: Slot,
        element: SsaTypeId,
        boolean: UnitTypeId,
    ) -> Self {
        Self {
            source_loan,
            cursor,
            length,
            step,
            element,
            boolean,
        }
    }
}

impl Builder<'_, '_> {
    pub(super) fn sequential_plan_for_selected_or_ordinary(
        &self,
        statement: UnitStatementId,
        span: Span,
    ) -> Result<lang_frontend::ownership_checking::UnitIterationOwnershipPlan, LoweringError> {
        match self.inputs.owned.selected_owned_loop(statement) {
            Some(sealed) => sealed.provider_template(),
            None => self.inputs.ordinary_iteration(statement),
        }
        .cloned()
        .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))
    }

    pub(super) fn try_selected_owned_loop_first_delivery(
        &mut self,
        plan: &lang_frontend::ownership_checking::UnitIterationOwnershipPlan,
        loop_body: StatementId,
        seed: FirstDelivery,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let descriptor = plan.descriptor();
        let provider = descriptor.statement();
        let Some(sealed) = self.inputs.owned.selected_owned_loop(provider) else {
            return Ok(false);
        };
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let item = self.inputs.function_item.ok_or_else(missing)?;
        let root = UnitItemId::new(self.inputs.source_unit, item);
        let sealed = sealed
            .authenticated(self.inputs.typed, root, provider)
            .ok_or_else(missing)?;
        let (body, binding, named_source) = sealed.provider_binding();
        let (holder, roots, rhs) = sealed.holder_inputs();
        if self.consumed_finite_provider.is_some()
            || body != UnitStatementId::new(self.inputs.source_unit, loop_body)
            || descriptor.binding() != &UnitSequentialIterationBinding::Name(binding)
            || descriptor.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
            || plan.source_access() != UnitIterationSourceAccess::Shared
            || self.reference(self.node(descriptor.source().expression())?.1)? != named_source
            || self.borrowed.contains_key(&binding)
            || roots.iter().any(|root| self.borrowed.contains_key(root))
            || !self.loops.is_empty()
        {
            return Err(missing());
        }
        let (end, complete_at) = self.selected_owned_completion(sealed, body, rhs, span)?;
        if sealed.normal()
            != [
                (
                    end,
                    Action::EndBinding {
                        statement: provider,
                        symbol: binding,
                    },
                ),
                (end, Action::EndElement(provider)),
            ]
            || sealed.retire_first().target() != UnitDropTarget::Named(holder)
        {
            return Err(missing());
        }
        let live = [holder, roots[0], roots[1]].map(|symbol| self.bindings.get(&symbol).copied());
        let [Some(thin), Some(x), Some(y)] = live else {
            return Err(missing());
        };
        let EntityType::Value(thin_ty) = self.body.slots[thin.0] else {
            return Err(missing());
        };
        if thin == x
            || thin == y
            || x == y
            || !matches!(
                self.types.ssa_types.get(thin_ty.index()),
                Some(SsaTypeKind::FunctionPointer { .. })
            )
            || self.body.slots[x.0] != self.body.slots[y.0]
            || !matches!(self.body.slots[x.0], EntityType::Value(_))
        {
            return Err(missing());
        }
        let (Expression::If { condition, .. }, select_at) = self.node(rhs.expression())? else {
            return Err(missing());
        };
        if self.reference(self.node(condition)?.1)? != binding {
            return Err(missing());
        }
        let [header, first, zero] = std::array::from_fn(|_| self.body.block());
        self.body.blocks[header.0].preserve_header = true;
        for block in [header, first, zero] {
            self.body.blocks[block.0]
                .pinned
                .extend([thin, x, y, seed.source_loan]);
        }
        self.goto(header, span)?;
        self.guard_list_delivery_edge(
            seed.cursor,
            seed.length,
            seed.boolean,
            [header, first, zero],
            span,
        )?;
        let mark = self.enter(first);
        self.leave_unclaimed(mark, span)?;
        let loan = self.deliver_shared_sequential_element(
            seed.source_loan,
            seed.cursor,
            seed.element,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: seed.element,
            },
            false,
            span,
        )?;
        self.borrowed.insert(binding, loan);
        let leaves = sealed.formations();
        let layouts = [0, 1].map(|side| {
            let plan = self.inputs.callables.get(&leaves[side])?;
            let [capture] = plan.captures.as_slice() else {
                return None;
            };
            let owner = [x, y][side];
            (capture.symbol == roots[side]
                && capture.mode == ClosureCaptureMode::Shared
                && capture.effect == ClosureCaptureEffect::Borrow
                && capture.captured_view.is_none()
                && self.body.slots[owner.0] == EntityType::Value(capture.ty)
                && matches!(self.types.ssa_types.get(plan.callable.index()),
                    Some(SsaTypeKind::ConcreteClosure { captures, .. }) if captures.len() == 1))
            .then_some((plan.callable, plan.thunk, capture.ty))
        });
        let [Some(left), Some(right)] = layouts else {
            return Err(missing());
        };
        if left.1 == right.1 {
            return Err(missing());
        }
        let roles = [left, right].map(|(layout, _, captured)| RoleCarrier {
            current: self.body.slot(EntityType::Value(layout)),
            child: self.body.slot(EntityType::Loan {
                kind: LoanKind::Shared,
                target: captured,
            }),
            header: self.body.block(),
            delivery: self.body.block(),
            exhausted: self.body.block(),
        });
        for role in &roles {
            self.body.blocks[role.header.0].preserve_header = true;
            for block in [role.header, role.delivery, role.exhausted] {
                self.body.blocks[block.0].pinned.extend([
                    role.current,
                    role.child,
                    x,
                    y,
                    seed.source_loan,
                ]);
            }
        }
        let EntityType::Value(int_ty) = self.body.slots[seed.cursor.0] else {
            return Err(missing());
        };
        let phase = BodyPhase {
            condition,
            binding,
            holder,
            roots: [x, y],
            leaves,
            roles,
            select_at,
            complete_at,
            seed: SeqForFrame {
                source_loan: seed.source_loan,
                field_parent: None,
                source_view: None,
                elem_loan: loan,
                cursor: seed.cursor,
                step: seed.step,
                int_ty,
                range_source: None,
            },
        };
        self.selected_owned_commit_phase(&phase, thin, None, loan, span)?;
        for role in phase.roles {
            self.guard_list_delivery_edge(
                seed.cursor,
                seed.length,
                seed.boolean,
                [role.header, role.delivery, role.exhausted],
                span,
            )?;
            let mark = self.enter(role.delivery);
            self.leave_unclaimed(mark, span)?;
            let named = self.deliver_shared_sequential_element(
                seed.source_loan,
                seed.cursor,
                seed.element,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: seed.element,
                },
                false,
                span,
            )?;
            self.borrowed.insert(binding, named);
            self.selected_owned_commit_phase(&phase, role.current, Some(role.child), named, span)?;
        }
        self.finish_selected_owned_terminals(sealed, &phase, zero, thin, span)?;
        self.consumed_finite_provider = Some(provider);
        Ok(true)
    }

    fn selected_owned_completion(
        &self,
        sealed: &UnitSelectedOwnedLoop,
        body: UnitStatementId,
        rhs: lang_frontend::type_checking::UnitExpressionId,
        fallback: Span,
    ) -> Result<(UnitDropPoint, Span), LoweringError> {
        use lang_frontend::parser::{AssignmentOperator, Statement};
        let missing = || error(LoweringErrorKind::MissingFact, fallback);
        let (kind, point) = sealed.completed_edge();
        match (kind, point) {
            (Exit::Fallthrough, UnitDropPoint::AfterStatement(actual)) if actual == body => {
                Ok((point, fallback))
            }
            (Exit::Continue(jump), UnitDropPoint::ControlTransfer(actual))
                if actual == jump
                    && jump.source_unit() == self.inputs.source_unit
                    && body.source_unit() == jump.source_unit()
                    && rhs.source_unit() == jump.source_unit() =>
            {
                let ast = self.inputs.parsed.ast();
                let stmt = |id| {
                    ast.statements()
                        .get(id)
                        .map(|node| node.payload())
                        .map_err(|_| missing())
                };
                let Statement::Block { elements } = stmt(body.statement())? else {
                    return Err(missing());
                };
                let [replace, edge] = elements.as_slice() else {
                    return Err(missing());
                };
                let (
                    Statement::Expression { expression: assign },
                    Statement::Expression { expression: actual },
                ) = (stmt(*replace)?, stmt(*edge)?)
                else {
                    return Err(missing());
                };
                if *actual != jump.expression()
                    || !matches!(self.node(*assign)?.0,
                    Expression::Assignment { operator: AssignmentOperator::Assign, value, .. } if value == rhs.expression())
                {
                    return Err(missing());
                }
                let (expression, at) = self.node(jump.expression())?;
                if !matches!(expression, Expression::Continue { .. }) {
                    return Err(missing());
                }
                Ok((point, at))
            }
            _ => Err(missing()),
        }
    }

    fn finish_selected_owned_terminals(
        &mut self,
        sealed: &UnitSelectedOwnedLoop,
        phase: &BodyPhase,
        zero: crate::ssa::refine::body::BlockRef,
        thin: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let (scope, tail, terminal) = sealed.terminal_inputs();
        let (holder, roots, _) = sealed.holder_inputs();
        let (
            Expression::Call {
                callee, arguments, ..
            },
            call_at,
        ) = self.node(terminal.expression())?
        else {
            return Err(missing());
        };
        if holder != phase.holder
            || !arguments.is_empty()
            || self.reference(self.node(callee)?.1)? != holder
            || self.borrowed.contains_key(&phase.binding)
        {
            return Err(missing());
        }
        let join = self.body.block();
        let [left, right] = phase.roles;
        let at_exit = UnitDropPoint::LoopExit(sealed.provider());
        let returned = UnitDropPoint::CallReturn(terminal);
        for (role, exit, callable) in [
            (Role::ZeroThin, zero, thin),
            (Role::CurrentX, left.exhausted, left.current),
            (Role::CurrentY, right.exhausted, right.current),
        ] {
            let actions = sealed.actions(role);
            let [
                (start, Action::FinishProvider(provider)),
                (end, Action::EndSource(source)),
                remainder @ ..,
            ] = actions
            else {
                return Err(missing());
            };
            if *start != at_exit
                || *end != at_exit
                || *provider != sealed.provider()
                || source != provider
            {
                return Err(missing());
            }
            let mark = self.enter(exit);
            self.leave_unclaimed(mark, span)?;
            self.push(
                ROp::BorrowEnd {
                    loan: phase.seed.source_loan,
                },
                Vec::new(),
                span,
            )?;
            let drops = |point, symbol, row: &(UnitDropPoint, Action)| {
                matches!(row, (at, Action::Drop(fact)) if *at == point
                    && fact.point() == point && fact.target() == UnitDropTarget::Named(symbol)
                    && !fact.is_conditional_temporary())
            };
            let selected = match (role, remainder) {
                (Role::ZeroThin, [drop_y, drop_x, drop_thin])
                    if drops(at_exit, roots[1], drop_y)
                        && drops(at_exit, roots[0], drop_x)
                        && drops(returned, holder, drop_thin) =>
                {
                    self.push(
                        ROp::Drop {
                            owner: phase.roots[1],
                        },
                        Vec::new(),
                        span,
                    )?;
                    self.push(
                        ROp::Drop {
                            owner: phase.roots[0],
                        },
                        Vec::new(),
                        span,
                    )?;
                    None
                }
                (Role::CurrentX | Role::CurrentY, [early, capture_end, retire, late]) => {
                    let side = usize::from(role == Role::CurrentY);
                    if !drops(at_exit, roots[1 - side], early)
                        || !matches!(capture_end, (point, Action::EndCaptureLoan { closure, source })
                            if *point == returned && *closure == phase.leaves[side]
                                && *source == UnitClosureCaptureSource::Symbol(roots[side]))
                        || !drops(returned, holder, retire)
                        || !drops(returned, roots[side], late)
                    {
                        return Err(missing());
                    }
                    self.push(
                        ROp::Drop {
                            owner: phase.roots[1 - side],
                        },
                        Vec::new(),
                        span,
                    )?;
                    Some(phase.roots[side])
                }
                _ => return Err(missing()),
            };
            self.push(
                ROp::CallableInvoke {
                    callable,
                    arguments: Vec::new(),
                },
                Vec::new(),
                call_at,
            )?;
            // The verifier tracks the captured loan as part of this concrete
            // callable. Its Drop discharges the lane's EndCaptureLoan, not a second BorrowEnd.
            self.push(ROp::Drop { owner: callable }, Vec::new(), call_at)?;
            if let Some(owner) = selected {
                self.push(ROp::Drop { owner }, Vec::new(), call_at)?;
            }
            self.goto(join, span)?;
        }
        self.bindings.remove(&holder);
        for root in roots {
            self.bindings.remove(&root);
        }
        self.nested_borrowed_rebind
            .mixed_break_skip_terminal(scope, tail);
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)
    }

    fn selected_owned_commit_phase(
        &mut self,
        phase: &BodyPhase,
        current: Slot,
        current_child: Option<Slot>,
        loan: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        if self.borrowed.get(&phase.binding) != Some(&loan) {
            return Err(missing());
        }
        let cases = [self.body.block(), self.body.block()];
        for block in cases {
            self.body.blocks[block.0].pinned.extend([
                current,
                phase.roots[0],
                phase.roots[1],
                phase.seed.source_loan,
                loan,
            ]);
            self.body.blocks[block.0].pinned.extend(current_child);
        }
        self.condition_for_control(phase.condition, cases[0], cases[1], phase.select_at)?;
        for (side, block) in cases.into_iter().enumerate() {
            self.bindings.insert(phase.holder, current);
            self.borrowed.insert(phase.binding, loan);
            let mark = self.enter(block);
            self.leave_unclaimed(mark, span)?;
            let leaf = phase.leaves[side];
            let start = self.body.blocks[block.0].statements.len();
            let fresh = self.form_callable(leaf.expression(), self.node(leaf.expression())?.1)?;
            let role = phase.roles[side];
            if fresh == current
                || self.body.slots[fresh.0] != self.body.slots[role.current.0]
                || self.temporaries.remove(&leaf) != Some(fresh)
            {
                return Err(missing());
            }
            // Authenticate actual contents, not the layout number or merely
            // the lexical root: the fresh child is the exact local BorrowBegin
            // feeding this source-qualified callable constructor.
            let expected = self.inputs.callables.get(&leaf).ok_or_else(missing)?;
            let formed = HolderChild::from_direct_formation(
                &self.body.blocks[block.0].statements[start..],
                phase.roots[side],
                fresh,
                (expected.callable, expected.thunk),
            )
            .ok_or_else(missing)?;
            let [_, child] = formed.slots();
            if Some(child) == current_child || child == loan || child == phase.seed.source_loan {
                return Err(missing());
            }
            let remap = formed
                .aliases_to(HolderChild::new(role.current, role.child), &self.body)
                .ok_or_else(missing)?;
            self.push(ROp::Drop { owner: current }, Vec::new(), phase.select_at)?;
            // The old child's only disposal is its owning callable's Drop.
            // Send the newly constructed holder and its own genuine child
            // together, so every destination receives a fresh dynamic pair.
            for (source, target) in remap {
                self.push(ROp::Alias { source }, vec![target], phase.select_at)?;
            }
            self.bindings.insert(phase.holder, role.current);
            if self.borrowed.remove(&phase.binding) != Some(loan) {
                return Err(missing());
            }
            // Continue consumes only the current named element. The fresh
            // holder and child aliases are already installed, with both roots
            // and the unchanged provider pinned at the destination header.
            self.push(ROp::BorrowEnd { loan }, Vec::new(), phase.complete_at)?;
            self.advance_sequential_cursor(phase.seed, phase.complete_at)?;
            self.goto(role.header, phase.complete_at)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct RoleCarrier {
    current: Slot,
    child: Slot,
    header: crate::ssa::refine::body::BlockRef,
    delivery: crate::ssa::refine::body::BlockRef,
    exhausted: crate::ssa::refine::body::BlockRef,
}

struct BodyPhase {
    condition: ExpressionId,
    binding: lang_frontend::name_resolution::UnitSymbolId,
    holder: lang_frontend::name_resolution::UnitSymbolId,
    roots: [Slot; 2],
    leaves: [lang_frontend::type_checking::UnitExpressionId; 2],
    roles: [RoleCarrier; 2],
    select_at: Span,
    complete_at: Span,
    seed: SeqForFrame,
}
