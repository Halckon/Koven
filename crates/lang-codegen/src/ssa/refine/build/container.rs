//! Sequential containers (`Array<T>`, `List<T>`, `MutableList<T>`) in the refined CFG:
//! construction, `.size`, indexing `xs[i]`, borrowed element arguments `f(xs[i])`,
//! element assignment `xs[i] = v`, and `MutableList<T>` mutating operations.
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::UnitDropPoint,
    parser::Expression,
    source::Span,
    type_checking::{ContainerConstructionKind, UnitTypeId},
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

mod get_or_null;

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
        if typed.element_place(id).is_some() {
            return self.container_index(expression, span).map(Some);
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
        self.map_operation(expression, span)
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
                    let value = if self.is_unit(self.expression_type(argument.value)?) {
                        self.required_unit(argument.value)?
                    } else {
                        self.required(argument.value)?
                    };
                    let Some(value) = value else {
                        return Ok(Lowered::Diverged);
                    };
                    let value = self.adapt(value, argument.value, element_ty)?;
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
        let mut init_root = initializer.value;
        while let (Expression::Group { expression: inner }, _) = self.node(init_root)? {
            init_root = inner;
        }
        let init_root_id = self.unit(init_root);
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
                    == lang_frontend::ownership_checking::UnitDropTarget::Temporary(init_root_id)
            }) {
            self.temporaries.remove(&init_root_id)
        } else {
            None
        };
        let result = self.value(
            ROp::ContainerGenerateBorrowed {
                container,
                length,
                initializer: init_loan,
            },
            EntityType::Value(container),
            span,
        )?;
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
        self.drops(UnitDropPoint::CallReturn(id))?;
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
            Expression::Name => {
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

    fn shared_container_receiver(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        container_ty: UnitTypeId,
        span: Span,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        let receiver_span = self.span(receiver);
        let target = self.ssa_type(container_ty, receiver_span)?;
        let (loan, created, field_receivers) = if self
            .inputs
            .has_shared_field_operand_loan(expression, receiver)
            || self.inputs.get_or_null_field_receiver(expression, receiver)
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
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .element_place(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver().expression();
        let field_receiver = self.inputs.is_field_projection(receiver);
        let (owner, created, field_receivers) = if field_receiver {
            self.field_projection_loan(receiver, self.span(receiver))?
        } else if let Ok(symbol) = self.named_container_symbol(receiver, span) {
            let owner = self
                .borrowed
                .get(&symbol)
                .or_else(|| self.bindings.get(&symbol))
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            (owner, Vec::new(), Vec::new())
        } else {
            let Some(owner) = self.required(receiver)? else {
                return Ok(Lowered::Diverged);
            };
            (owner, Vec::new(), Vec::new())
        };
        let Some(index) = self.lower_index_with_receiver(
            descriptor.index().expression(),
            &created,
            IndexReceiver::Other,
        )?
        else {
            return Ok(Lowered::Diverged);
        };
        let element = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let place = self.value(
            ROp::ContainerElementPlace { owner, index },
            EntityType::Place(element),
            span,
        )?;
        let value = self.value(ROp::ReadPlace { place }, EntityType::Value(element), span)?;
        self.end_index_receiver_loans(&created, span)?;
        for parent in field_receivers {
            self.drops(UnitDropPoint::AfterExpression(self.unit(parent)))?;
        }
        if field_receiver {
            self.drops(UnitDropPoint::AfterExpression(descriptor.receiver()))?;
        }
        Ok(Lowered::Value(value))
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
        let Some(descriptor) = self.inputs.typed.element_place(id) else {
            return Ok(None);
        };
        if self.c(descriptor.element_type()) != parameter {
            return Ok(None);
        }
        let receiver = descriptor.receiver().expression();
        let receiver_root = self.ungrouped_expr(receiver)?;
        let (owner, mut created, mut reads) = if self.is_enum_projection(receiver_root) {
            let container_ty = self.expression_type(receiver)?;
            let (owner, created, mut reads) = self
                .borrowed_string_field_loan(receiver, container_ty, span)?
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            reads.push(receiver);
            (owner, created, reads)
        } else if let Ok(symbol) = self.named_container_symbol(receiver, span) {
            let owner = self
                .borrowed
                .get(&symbol)
                .or_else(|| self.bindings.get(&symbol))
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            (owner, Vec::new(), Vec::new())
        } else {
            let Some(owner) = self.required(receiver)? else {
                return Ok(None);
            };
            (owner, Vec::new(), Vec::new())
        };
        let Some(index) = self.lower_index_with_receiver(
            descriptor.index().expression(),
            &created,
            IndexReceiver::Other,
        )?
        else {
            return Ok(None);
        };
        let element = self.ssa_type(parameter, span)?;
        let arg_span = self.span(expression);
        let place = self.value(
            ROp::ContainerElementPlace { owner, index },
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

    pub(super) fn element_assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        value: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let mut root_target = target;
        while let (Expression::Group { expression: inner }, _) = self.node(root_target)? {
            root_target = inner;
        }
        let descriptor = self
            .inputs
            .typed
            .element_place(self.unit(root_target))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        let inout_array = if let Some(parent) = self.inout_loan(symbol) {
            if self.inputs.inout_array_assignment(self.unit(root_target)) != Some(symbol) {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            Some(parent)
        } else {
            None
        };
        let index_expr = descriptor.index().expression();
        let Some(index) = self.lower_index_with_receiver(index_expr, &[], IndexReceiver::Other)?
        else {
            let replaced =
                self.collect_drops(UnitDropPoint::AfterReplacement(self.unit(assignment)));
            self.finish_drops(&replaced);
            return Ok(Lowered::Diverged);
        };
        let index = if inout_array.is_some() {
            // Capture a named index before any RHS call can update that binding.
            self.snapshot_binding_if_name(index_expr, index)?
        } else {
            index
        };
        let Some(replacement) = self.required(value)? else {
            let replaced =
                self.collect_drops(UnitDropPoint::AfterReplacement(self.unit(assignment)));
            self.finish_drops(&replaced);
            return Ok(Lowered::Diverged);
        };
        let element_ty = self.c(descriptor.element_type());
        let replacement = self.adapt(replacement, value, element_ty)?;
        self.deliver(value);
        if let Some(parent) = inout_array {
            // Receiver and index were evaluated first. Start the child loan only
            // when both operands complete; a terminal operand cannot write.
            let target = self.ssa_type(element_ty, span)?;
            let loan = self.borrow_exclusive_element(parent, index, target, span)?;
            self.push(
                ROp::LoanMutate {
                    loan,
                    value: replacement,
                },
                Vec::new(),
                span,
            )?;
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        } else {
            let owner = *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            self.push(
                ROp::ContainerReplace {
                    owner,
                    index,
                    value: replacement,
                },
                Vec::new(),
                span,
            )?;
        }
        let replaced = self.collect_drops(UnitDropPoint::AfterReplacement(self.unit(assignment)));
        self.finish_drops(&replaced);
        Ok(Lowered::Unit)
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
        let element_expr = descriptor.element().expression();
        let Some(element) = self.required(element_expr)? else {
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
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        if let Some(loan) = self.inout_loan(symbol) {
            self.end_views_of(symbol, span)?;
            self.push(
                ROp::ContainerAppendInout { loan, element },
                Vec::new(),
                span,
            )?;
        } else {
            let binding = *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            self.push(
                ROp::ContainerAppend {
                    owner: binding,
                    element,
                },
                vec![binding],
                span,
            )?;
        }
        self.drops(UnitDropPoint::AfterExpression(descriptor.element()))?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }

    fn container_clear(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_clear(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        let binding = *self
            .bindings
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        self.push(ROp::ContainerClear { owner: binding }, vec![binding], span)?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }

    fn container_remove_at(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_remove_at(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        let Some(index) = self.lower_index_with_receiver(
            descriptor.index().expression(),
            &[],
            IndexReceiver::Other,
        )?
        else {
            return Ok(Lowered::Diverged);
        };
        let binding = *self
            .bindings
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let element_ty = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let removed = self.body.slot(EntityType::Value(element_ty));
        self.push(
            ROp::ContainerRemoveAt {
                owner: binding,
                index,
            },
            vec![removed, binding],
            span,
        )?;
        self.drops(UnitDropPoint::AfterExpression(descriptor.index()))?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(removed))
    }

    fn container_remove_first(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_remove_first(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        let binding = *self
            .bindings
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let element_ty = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let removed = self.body.slot(EntityType::Value(element_ty));
        self.push(
            ROp::ContainerRemoveFirst { owner: binding },
            vec![removed, binding],
            span,
        )?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(removed))
    }

    fn container_remove_last(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_remove_last(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        let binding = *self
            .bindings
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let element_ty = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let removed = self.body.slot(EntityType::Value(element_ty));
        self.push(
            ROp::ContainerRemoveLast { owner: binding },
            vec![removed, binding],
            span,
        )?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(removed))
    }

    fn container_insert_at(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_insert_at(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        let Some(index) = self.lower_index_with_receiver(
            descriptor.index().expression(),
            &[],
            IndexReceiver::Other,
        )?
        else {
            return Ok(Lowered::Diverged);
        };
        let element_expr = descriptor.element().expression();
        let Some(element) = self.required(element_expr)? else {
            return Ok(Lowered::Diverged);
        };
        let element = self.adapt(element, element_expr, self.c(descriptor.element_type()))?;
        self.deliver(element_expr);
        let binding = *self
            .bindings
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        self.push(
            ROp::ContainerInsertAt {
                owner: binding,
                index,
                element,
            },
            vec![binding],
            span,
        )?;
        self.drops(UnitDropPoint::AfterExpression(descriptor.index()))?;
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
                    // An extension receiver is a Borrow parameter named by `this`.
                    if let Ok(symbol) = self.reference(self.span(expression))
                        && let Some(&loan) = self.borrowed.get(&symbol)
                    {
                        return Ok(Some(loan));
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
                Expression::Group { expression: inner } => expression = inner,
                _ => return Err(error(LoweringErrorKind::UnsupportedNode, span)),
            }
        }
    }
}
