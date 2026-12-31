//! Sequential containers (`Array<T>`, `List<T>`, `MutableList<T>`) in the refined CFG:
//! construction, `.size`, indexing `xs[i]`, borrowed element arguments `f(xs[i])`,
//! element assignment `xs[i] = v`, and `MutableList<T>` mutating operations.
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::UnitDropPoint,
    parser::Expression,
    source::Span,
    type_checking::{ContainerConstructionKind, UnitElementPlaceDescriptor, UnitTypeId},
};

use super::{
    Builder, IndexReceiver, Lowered,
    callable::{LentArgument, ProjectionLoan},
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::body::{ROp, Slot},
};

pub(super) mod element_operand;
mod get_or_null;
pub(super) mod mutate;
pub(super) mod narrowed_owner;
mod sequential_membership;
mod swap;

use mutate::MutateTarget;

impl Builder<'_, '_> {
    pub(super) fn container_operation(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        let id = self.unit(expression);
        let typed = self.inputs.typed;
        if typed.container_construction(id).is_some() {
            return self.container_construction(expression, span).map(Some);
        }
        if typed.container_size(id).is_some() {
            return self.container_size(expression, span).map(Some);
        }
        if typed.container_get_or_null(id).is_some() {
            return self.container_get_or_null(expression, span).map(Some);
        }
        if let Some((place, range)) = self.inputs.value_element(id) {
            return self.container_index(place, range, span).map(Some);
        }
        if typed.container_append(id).is_some() {
            return self.container_append(expression, span).map(Some);
        }
        if typed.container_clear(id).is_some() {
            return self.container_clear(expression, span).map(Some);
        }
        if typed.container_remove_at(id).is_some() {
            return self.container_remove_at(expression, span).map(Some);
        }
        if typed.container_remove_first(id).is_some() {
            return self.container_remove_first(expression, span).map(Some);
        }
        if typed.container_remove_last(id).is_some() {
            return self.container_remove_last(expression, span).map(Some);
        }
        if typed.container_insert_at(id).is_some() {
            return self.container_insert_at(expression, span).map(Some);
        }
        if typed.container_swap(id).is_some() {
            return self.container_swap(expression, span).map(Some);
        }
        if let Some(lowered) = self.sequential_membership(expression, span)? {
            return Ok(Some(lowered));
        }
        self.map_operation(expression, span)
    }

    /// A checked Unit read has no payload, but storage needs a value so
    /// nullable adaptation can distinguish a completed read from null.
    pub(super) fn required_element(
        &mut self,
        expression: ExpressionId,
    ) -> Result<Option<Slot>, LoweringError> {
        if self.is_unit(self.expression_type(expression)?) {
            self.required_unit(expression)
        } else {
            self.required(expression)
        }
    }

    fn container_construction(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_construction(id)
            .filter(|descriptor| descriptor.expression() == id)
            .cloned()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let (Expression::Call { arguments, .. }, _) = self.node(expression)? else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let container_ty = self.c(descriptor.container_type());
        let element_ty = self.c(descriptor.element_type());
        let container = self.ssa_type(container_ty, span)?;
        let mut elements = Vec::with_capacity(arguments.len());
        match descriptor.kind() {
            ContainerConstructionKind::EmptyMutableList => {
                if !arguments.is_empty() {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                }
            }
            ContainerConstructionKind::ListForm => {
                let mut delivered = Vec::with_capacity(arguments.len());
                for argument in arguments {
                    // SPEC-1523：`null` 元素取元素自己的 `?`，不取外层 `List<E>?` 的。
                    let element = self.with_expected_nullable(element_ty, span, |this| {
                        this.required_element(argument.value)
                    })?;
                    let Some(value) = element else {
                        return Ok(Lowered::Diverged);
                    };
                    let value = self.adapt(value, argument.value, element_ty)?;
                    let value = self.snapshot_binding_if_name(argument.value, value)?;
                    self.repoint_temporary(argument.value, value);
                    delivered.push(argument.value);
                    elements.push(value);
                }
                for value_expression in delivered {
                    self.deliver(value_expression);
                }
            }
            ContainerConstructionKind::RuntimeLength => {
                return self
                    .runtime_container_construction(expression, &arguments, container, span);
            }
        }
        let slot = self.value(
            ROp::ContainerConstruct {
                container,
                elements,
            },
            EntityType::Value(container),
            span,
        )?;
        Ok(Lowered::Value(slot))
    }

    fn runtime_container_construction(
        &mut self,
        expression: ExpressionId,
        arguments: &[lang_frontend::parser::CallArgument],
        container: crate::ssa::model::SsaTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        use crate::ssa::{
            model::{ComparisonOperator, ScalarConstant},
            refine::body::{RAbort, RTerm},
        };
        let [size, initializer] = arguments else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let id = self.unit(expression);
        let int_unit = self
            .inputs
            .typed
            .types()
            .builtin(lang_frontend::type_checking::BuiltinType::Int)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let int_ty = self.ssa_type(int_unit, size.span)?;
        let Some((size_loan, created_size, size_read)) =
            self.runtime_size_loan(size.value, int_ty, size.span)?
        else {
            return Ok(Lowered::Diverged);
        };
        self.pending_call_loans.extend(created_size.iter().copied());
        let length = self.value(
            ROp::ReadLoan { loan: size_loan },
            EntityType::Value(int_ty),
            size.span,
        )?;
        let bool_unit = self
            .inputs
            .typed
            .types()
            .builtin(lang_frontend::type_checking::BuiltinType::Boolean)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let bool_ty = self.ssa_type(bool_unit, span)?;
        let zero = self.value(
            ROp::Constant(ScalarConstant::Integer(0)),
            EntityType::Value(int_ty),
            span,
        )?;
        let negative = self.value(
            ROp::Compare {
                operator: ComparisonOperator::LessThan,
                left: length,
                right: zero,
            },
            EntityType::Value(bool_ty),
            span,
        )?;
        let abort = self.body.block();
        let success = self.body.block();
        self.terminate(
            RTerm::Branch {
                condition: negative,
                when_true: abort,
                when_false: success,
            },
            span,
        )?;
        self.block = Some(abort);
        self.terminate(RTerm::Abort(RAbort::NegativeSize), span)?;
        self.block = Some(success);
        let init_root = self.ungrouped_expr(initializer.value)?;
        let init_root_id = self.unit(init_root);
        let direct = self.direct_list_initializer(id, init_root_id, self.span(init_root))?;
        let (op, created_init, init_read, abi_owner) = if let Some(initializer) = direct {
            let op = ROp::ContainerGenerate {
                container,
                length,
                initializer,
                arguments: self.body.parameters.clone(),
            };
            (op, Vec::new(), None, None)
        } else {
            let is_known_fn_init =
                self.inputs
                    .owned
                    .callable_origin(init_root_id)
                    .is_some_and(|fact| {
                        matches!(
                            fact.origin(),
                            lang_frontend::ownership_checking::UnitCallableOrigin::KnownFunction(_)
                        )
                    });
            let Some((init_loan, created_init, init_read)) =
                self.runtime_initializer_loan(initializer.value, initializer.span)?
            else {
                return Ok(Lowered::Diverged);
            };
            let abi_owner = if is_known_fn_init
                && !self.inputs.owned.drops().iter().any(|fact| {
                    fact.target()
                        == lang_frontend::ownership_checking::UnitDropTarget::Temporary(
                            init_root_id,
                        )
                }) {
                self.temporaries.remove(&init_root_id)
            } else {
                None
            };
            let op = ROp::ContainerGenerateBorrowed {
                container,
                length,
                initializer: init_loan,
            };
            (op, created_init, init_read, abi_owner)
        };
        let result = self.value(op, EntityType::Value(container), span)?;
        for loan in created_init.into_iter().chain(created_size) {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            self.pending_call_loans.retain(|&active| active != loan);
        }
        if let Some(owner) = abi_owner {
            self.push(ROp::Drop { owner }, Vec::new(), span)?;
        }
        for arg in [size_read, init_read].into_iter().flatten() {
            self.drops(UnitDropPoint::AfterExpression(self.unit(arg)))?;
        }
        if direct.is_some() {
            self.finish_list_initializer(id, init_root_id)?;
        } else {
            self.drops(UnitDropPoint::CallReturn(id))?;
        }
        Ok(Lowered::Value(result))
    }

    fn runtime_size_loan(
        &mut self,
        expression: ExpressionId,
        int_ty: crate::ssa::model::SsaTypeId,
        span: Span,
    ) -> Result<Option<LentArgument>, LoweringError> {
        let mut root = expression;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        let id = self.unit(root);
        if let (Expression::Name, root_span) = self.node(root)?
            && self.inputs.typed.non_null_use(id).is_none()
            && self
                .inputs
                .constant_owned
                .is_none_or(|owned| owned.materialization_at(id).is_none())
            && let Ok(symbol) = self.reference(root_span)
            && let Some(&loan) = self.borrowed.get(&symbol)
        {
            return Ok(Some((loan, Vec::new(), Some(expression))));
        }
        let Some(owner) = self.required(expression)? else {
            return Ok(None);
        };
        let place = self.value(ROp::RootPlace { owner }, EntityType::Place(int_ty), span)?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: int_ty,
            },
            span,
        )?;
        Ok(Some((loan, vec![loan], None)))
    }

    pub(super) fn runtime_initializer_loan(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<LentArgument>, LoweringError> {
        let mut root = expression;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        let (payload, root_span) = self.node(root)?;
        match payload {
            Expression::Name | Expression::CallableReference { receiver: None, .. } => {
                if let Some((owner, callable)) = self.form_known_function(root, root_span)? {
                    let place = self.value(
                        ROp::RootPlace { owner },
                        EntityType::Place(callable),
                        root_span,
                    )?;
                    let loan = self.value(
                        ROp::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: callable,
                        },
                        root_span,
                    )?;
                    return Ok(Some((loan, vec![loan], None)));
                }
                // Only a name can refer to a local holder or an existing borrowed view.
                if !matches!(payload, Expression::Name) {
                    return Err(error(LoweringErrorKind::MissingFact, root_span));
                }
                let symbol = self.reference(root_span)?;
                if let Some(&loan) = self.borrowed.get(&symbol) {
                    return Ok(Some((loan, Vec::new(), Some(expression))));
                }
                let owner = *self
                    .bindings
                    .get(&symbol)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, root_span))?;
                let EntityType::Value(callable) = self.body.slots[owner.0] else {
                    return Err(error(LoweringErrorKind::InvalidModel, root_span));
                };
                let place = self.value(
                    ROp::RootPlace { owner },
                    EntityType::Place(callable),
                    root_span,
                )?;
                let loan = self.value(
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: callable,
                    },
                    root_span,
                )?;
                Ok(Some((loan, vec![loan], Some(expression))))
            }
            Expression::Lambda { .. } => {
                let owner = self.form_callable(root, root_span)?;
                let callable = self
                    .inputs
                    .callables
                    .get(&self.unit(root))
                    .map(|callable| callable.callable)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, root_span))?;
                let place = self.value(
                    ROp::RootPlace { owner },
                    EntityType::Place(callable),
                    root_span,
                )?;
                let loan = self.value(
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: callable,
                    },
                    root_span,
                )?;
                Ok(Some((loan, vec![loan], None)))
            }
            Expression::Call { .. } => {
                let Some(owner) = self.required(expression)? else {
                    return Ok(None);
                };
                let EntityType::Value(callable) = self.body.slots[owner.0] else {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                };
                let place =
                    self.value(ROp::RootPlace { owner }, EntityType::Place(callable), span)?;
                let loan = self.value(
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: callable,
                    },
                    span,
                )?;
                Ok(Some((loan, vec![loan], None)))
            }
            _ => Err(error(LoweringErrorKind::UnsupportedNode, root_span)),
        }
    }

    fn container_size(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_size(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver().expression();
        let Some((loan, created, field_receivers)) = self.shared_container_receiver(
            expression,
            receiver,
            self.c(descriptor.container_type()),
            span,
        )?
        else {
            return Ok(Lowered::Diverged);
        };
        let result_ty = self.ssa_type(self.c(descriptor.result_type()), span)?;
        let result = self.value(
            ROp::ContainerLength { owner: loan },
            EntityType::Value(result_ty),
            span,
        )?;
        for loan in created.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        for parent in field_receivers {
            self.drops(UnitDropPoint::AfterExpression(self.unit(parent)))?;
        }
        self.drops(UnitDropPoint::AfterExpression(descriptor.receiver()))?;
        Ok(Lowered::Value(result))
    }

    pub(super) fn shared_container_receiver(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        container_ty: UnitTypeId,
        span: Span,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        let receiver_span = self.span(receiver);
        let target = self.ssa_type(container_ty, receiver_span)?;
        let (loan, created, field_receivers) =
            if let Some((rc_root, _)) = self.inputs.rc_value_access(receiver) {
                self.rc_payload_loan(rc_root, receiver_span)?
            } else if self
                .inputs
                .has_shared_field_operand_loan(expression, receiver)
                || self.inputs.get_or_null_field_receiver(expression, receiver)
                || self.inputs.field_chain_temporary(receiver).is_some()
            {
                let root = self.ungrouped_expr(receiver)?;
                if self.is_enum_projection(root) {
                    self.borrowed_string_field_loan(receiver, container_ty, receiver_span)?
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, receiver_span))?
                } else {
                    self.field_projection_loan(receiver, receiver_span)?
                }
            } else if let Some(loan) = self.this_receiver_loan(receiver)? {
                (loan, Vec::new(), Vec::new())
            } else if let Some(view) = self.narrowed_view(receiver)? {
                (view, Vec::new(), Vec::new())
            } else if let Some(parent) = self.inputs.move_only_element(receiver) {
                let Some(loan) = self.element_loan(&parent, receiver_span)? else {
                    return Ok(None);
                };
                loan
            } else if let Ok(symbol) = self.named_container_symbol(receiver, span) {
                if let Some(source) = self.inout_loan(symbol) {
                    let loan = self.value(
                        ROp::SharedReborrow { source },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target,
                        },
                        receiver_span,
                    )?;
                    (loan, vec![loan], Vec::new())
                } else if let Some(&loan) = self.borrowed.get(&symbol) {
                    (loan, Vec::new(), Vec::new())
                } else {
                    let owner = *self
                        .bindings
                        .get(&symbol)
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, receiver_span))?;
                    let place = self.value(
                        ROp::RootPlace { owner },
                        EntityType::Place(target),
                        receiver_span,
                    )?;
                    let loan = self.value(
                        ROp::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target,
                        },
                        receiver_span,
                    )?;
                    (loan, vec![loan], Vec::new())
                }
            } else if let Some(element) = self.inputs.move_only_element(receiver) {
                return self.element_loan(&element, receiver_span);
            } else {
                let Some(owner) = self.required(receiver)? else {
                    return Ok(None);
                };
                let place = self.value(
                    ROp::RootPlace { owner },
                    EntityType::Place(target),
                    receiver_span,
                )?;
                let loan = self.value(
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target,
                    },
                    receiver_span,
                )?;
                (loan, vec![loan], Vec::new())
            };
        Ok(Some((loan, created, field_receivers)))
    }

    fn container_index(
        &mut self,
        descriptor: UnitElementPlaceDescriptor,
        range: bool,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let receiver = descriptor.receiver().expression();
        let field_receiver = self.inputs.is_field_projection(receiver);
        let rc_receiver = self.inputs.rc_value_access(receiver);
        let (owner, mut created, field_receivers) = if let Some((rc_root, _)) = rc_receiver {
            let held = self.rc_payload_loan(rc_root, self.span(receiver))?;
            self.note_index_receiver(receiver, &held.1)?;
            held
        } else if field_receiver {
            let held = self.field_projection_loan(receiver, self.span(receiver))?;
            self.note_index_receiver(receiver, &held.1)?;
            held
        } else if let Some(view) = self.narrowed_view(receiver)? {
            (view, Vec::new(), Vec::new())
        } else if range {
            let symbol = self.named_container_symbol(receiver, span)?;
            let (view, created) = self.view_descriptor_loan(symbol, span)?;
            (view, created, Vec::new())
        } else if let Some(parent) = self.inputs.move_only_element(receiver) {
            // `xss[i][j]`：外层元素借用到内层元素读完为止。
            let Some(loan) = self.element_loan(&parent, self.span(receiver))? else {
                return Ok(Lowered::Diverged);
            };
            loan
        } else if let Ok(symbol) = self.named_container_symbol(receiver, span) {
            let owner = self
                .borrowed
                .get(&symbol)
                .or_else(|| self.bindings.get(&symbol))
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            (owner, Vec::new(), Vec::new())
        } else if let Some(element) = self.inputs.move_only_element(receiver) {
            let Some(loan) = self.element_loan(&element, self.span(receiver))? else {
                return Ok(Lowered::Diverged);
            };
            self.note_index_receiver(receiver, &loan.1)?;
            loan
        } else {
            let Some(owner) = self.required(receiver)? else {
                return Ok(Lowered::Diverged);
            };
            (owner, Vec::new(), Vec::new())
        };
        let Some(index) = self.lower_element_read_index(descriptor, &created, span)? else {
            return Ok(Lowered::Diverged);
        };
        let owner = self.list_read_owner(owner, &mut created, span)?;
        let element_ty = self.c(descriptor.element_type());
        let element = self.ssa_type(element_ty, span)?;
        let place = self.value(
            // `View` 的索引相对范围起点，由专用地址操作检查边界。
            if range {
                ROp::RangeElementPlace { view: owner, index }
            } else {
                ROp::ContainerElementPlace { owner, index }
            },
            EntityType::Place(element),
            span,
        )?;
        // Forming the place checks the index even when the element has no payload.
        let value = if self.is_unit(element_ty) {
            Lowered::Unit
        } else {
            Lowered::Value(self.value(
                ROp::ReadPlace { place },
                EntityType::Value(element),
                span,
            )?)
        };
        self.end_index_receiver_loans(&created, span)?;
        for parent in field_receivers {
            self.drops(UnitDropPoint::AfterExpression(self.unit(parent)))?;
        }
        if field_receiver || rc_receiver.is_some() {
            self.drops(UnitDropPoint::AfterExpression(descriptor.receiver()))?;
        }
        Ok(value)
    }

    /// `View` 元素地址只接受描述符的共享借用。Borrow 形参本身就是借用；`borrow val` 绑定
    /// 持有内联描述符，须为这一次读取临时借出，由调用方随读取归还。
    pub(super) fn view_descriptor_loan(
        &mut self,
        symbol: UnitSymbolId,
        span: Span,
    ) -> Result<(Slot, Vec<Slot>), LoweringError> {
        if let Some(&view) = self.range_views.get(&symbol) {
            let loan = self.lend(view, LoanKind::Shared, span)?.loan;
            return Ok((loan, vec![loan]));
        }
        let loan = *self
            .borrowed
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        Ok((loan, Vec::new()))
    }

    pub(super) fn end_enclosing_index_receiver_loans(
        &mut self,
        span: Span,
    ) -> Result<(), LoweringError> {
        let loans = self.index_receiver_loans.clone();
        self.end_index_receiver_loans(&loans, span)
    }

    pub(super) fn end_index_receiver_loans(
        &mut self,
        loans: &[Slot],
        span: Span,
    ) -> Result<(), LoweringError> {
        for &loan in loans.iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        Ok(())
    }

    /// Borrows `xs[i]` as a shared loan for a `Borrow` call argument.
    pub(super) fn borrowed_container_element_loan(
        &mut self,
        expression: ExpressionId,
        parameter: UnitTypeId,
        span: Span,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        let mut root = expression;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        let id = self.unit(root);
        let Some(descriptor) = self.inputs.borrowed_element(id) else {
            return Ok(None);
        };
        if self.c(descriptor.element) != parameter {
            return Ok(None);
        }
        let receiver = descriptor.receiver.expression();
        let receiver_root = self.ungrouped_expr(receiver)?;
        // 字段容器只能经所属对象的共享借用取得；可复制元素先复制，才不会与接收者对同一对象
        // 另一字段的独占借用冲突（`h.p.add(h.xs[0])`）。
        if self.inputs.is_field_projection(receiver) && !self.move_only(parameter) {
            return Ok(None);
        }
        let (owner, mut created, mut reads) = if let Some(held) = self.held_container(receiver)? {
            (held, Vec::new(), Vec::new())
        } else if let Some((rc_root, _)) = self.inputs.rc_value_access(receiver) {
            let (owner, created, mut reads) = self.rc_payload_loan(rc_root, span)?;
            self.note_index_receiver(receiver, &created)?;
            reads.push(receiver);
            (owner, created, reads)
        } else if descriptor.range {
            let symbol = self.named_container_symbol(receiver, span)?;
            let (view, created) = self.view_descriptor_loan(symbol, span)?;
            (view, created, Vec::new())
        } else if self.is_enum_projection(receiver_root)
            || self.inputs.is_field_projection(receiver)
        {
            let container_ty = self.expression_type(receiver)?;
            let (owner, created, mut reads) = self
                .borrowed_string_field_loan(receiver, container_ty, span)?
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            self.note_index_receiver(receiver, &created)?;
            reads.push(receiver);
            (owner, created, reads)
        } else if self.inputs.move_only_element(receiver).is_some() {
            let container_ty = self.expression_type(receiver)?;
            let Some(outer) = self.borrowed_container_element_loan(receiver, container_ty, span)?
            else {
                return Ok(None);
            };
            self.note_index_receiver(receiver, &outer.1)?;
            outer
        } else if let Some(view) = self.narrowed_view(receiver)? {
            (view, Vec::new(), Vec::new())
        } else if let Ok(symbol) = self.named_container_symbol(receiver, span) {
            let owner = self
                .borrowed
                .get(&symbol)
                .or_else(|| self.bindings.get(&symbol))
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            (owner, Vec::new(), Vec::new())
        } else if let Some(parent) = self.inputs.move_only_element(receiver) {
            // `f(xss[i][j])`：外层元素不可读出，只能沿借用继续投影。
            let Some(loan) = self.element_loan(&parent, self.span(receiver))? else {
                return Ok(None);
            };
            loan
        } else {
            let Some(owner) = self.required(receiver)? else {
                return Ok(None);
            };
            (owner, Vec::new(), Vec::new())
        };
        let Some(index) = self.lower_index_with_receiver(
            descriptor.index.expression(),
            &created,
            IndexReceiver::Other,
        )?
        else {
            return Ok(None);
        };
        let owner = self.list_read_owner(owner, &mut created, span)?;
        let element = self.ssa_type(parameter, span)?;
        let arg_span = self.span(expression);
        let place = self.value(
            if descriptor.range {
                ROp::RangeElementPlace { view: owner, index }
            } else {
                ROp::ContainerElementPlace { owner, index }
            },
            EntityType::Place(element),
            arg_span,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: element,
            },
            arg_span,
        )?;
        created.push(loan);
        reads.push(expression);
        Ok(Some((loan, created, reads)))
    }

    pub(super) fn is_element_target(&self, target: ExpressionId) -> bool {
        let mut root = target;
        while let Ok((Expression::Group { expression: inner }, _)) = self.node(root) {
            root = inner;
        }
        self.inputs.typed.element_place(self.unit(root)).is_some()
    }

    fn container_append(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_append(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver().expression();
        let Some(address) = self.receiver_address(receiver, span)? else {
            return Ok(Lowered::Diverged);
        };
        let element_expr = descriptor.element().expression();
        let Some(element) = self.required_element(element_expr)? else {
            return Ok(Lowered::Diverged);
        };
        let element = self.adapt(element, element_expr, self.c(descriptor.element_type()))?;
        self.deliver(element_expr);
        if let Some(field) = self.inputs.container_append_field(id) {
            // The current receiver and its direct field place have no evaluation effects.
            // Form the exclusive field loan only at the recorded activation point.
            let base = self
                .receiver
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, field.begin))?;
            let target = self.ssa_type(self.c(descriptor.container_type()), field.begin)?;
            let loan = self.borrow_exclusive_heap_field(
                base,
                field.owner_type,
                field.symbol,
                target,
                field.begin,
            )?;
            self.push(
                ROp::ContainerAppendInout { loan, element },
                Vec::new(),
                span,
            )?;
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            self.drops(UnitDropPoint::AfterExpression(descriptor.element()))?;
            self.drops(UnitDropPoint::CallReturn(id))?;
            return Ok(Lowered::Unit);
        }
        match self.mutate_target(descriptor.receiver(), &address, span)? {
            MutateTarget::Inout { loan, field_loans } => {
                self.push(
                    ROp::ContainerAppendInout { loan, element },
                    Vec::new(),
                    span,
                )?;
                self.finish_mutate_field_loans(field_loans, descriptor.receiver(), span)?;
            }
            MutateTarget::Owned(owner) => {
                let binding = owner.slot;
                self.push(
                    ROp::ContainerAppend {
                        owner: binding,
                        element,
                    },
                    vec![binding],
                    span,
                )?;
                self.finish_owned_target(owner, span)?;
            }
        }
        self.drops(UnitDropPoint::AfterExpression(descriptor.element()))?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }

    /// The borrowed `this` of a receiver function, read through its loan (`this.size`).
    pub(super) fn this_receiver_loan(
        &self,
        mut expression: ExpressionId,
    ) -> Result<Option<Slot>, LoweringError> {
        loop {
            match self.node(expression)?.0 {
                Expression::Group { expression: inner } => expression = inner,
                Expression::This => {
                    // An extension receiver is a Borrow or Inout parameter named by `this`.
                    // Only return a Shared loan directly; Exclusive `this` falls through to
                    // `named_container_symbol` so callers emit a `SharedReborrow`.
                    if let Ok(symbol) = self.reference(self.span(expression))
                        && let Some(&loan) = self.borrowed.get(&symbol)
                    {
                        return Ok(matches!(
                            self.body.slots[loan.0],
                            EntityType::Loan {
                                kind: LoanKind::Shared,
                                ..
                            }
                        )
                        .then_some(loan));
                    }
                    return Ok(self.receiver);
                }
                _ => return Ok(None),
            }
        }
    }

    pub(super) fn named_container_symbol(
        &self,
        mut expression: ExpressionId,
        span: Span,
    ) -> Result<UnitSymbolId, LoweringError> {
        loop {
            let (payload, node_span) = self.node(expression)?;
            match payload {
                Expression::Name => return self.reference(node_span),
                // SPEC-0972：可信扩展没有 nominal receiver，`this` 解析为合成的 Borrow 形参，
                // 与普通具名 Borrow 形参同样作为容器根；nominal 方法的 `this` 仍不支持。
                Expression::This
                    if self.inputs.receiver.is_none()
                        && self
                            .inputs
                            .references
                            .contains_key(&(node_span.start(), node_span.end())) =>
                {
                    return self.reference(node_span);
                }
                Expression::Group { expression: inner } => expression = inner,
                _ => return Err(error(LoweringErrorKind::UnsupportedNode, span)),
            }
        }
    }
}
