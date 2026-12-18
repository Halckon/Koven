//! Subset rules for local variables, assignments, field replacement (SPEC-0358), and drop facts.
mod conditional_drop;
mod nested_owner;
mod unused_result;
mod value_class;

use lang_frontend::{
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::SymbolKind,
    ownership_checking::{
        LoanKind, UnitCallArgumentOwnershipKind, UnitDropPoint, UnitDropTarget, UnitLoanFact,
        UnitLoanTarget,
    },
    parser::{AssignmentOperator, Expression, Item, NameMarker, VariableKind},
    source::Span,
    type_checking::{
        CallableResultSource, Copyability, NominalKind, ParameterMode, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallTarget, UnitConstructionTarget, UnitExpressionId,
        UnitTypeId, UnitTypeKind,
    },
};

use super::{Checker, receiver::Owner};
use crate::ssa::{lowering_support::is_float_builtin, refine::RefineBody};

impl Checker<'_, '_> {
    /// Uncalled siblings do not contribute local storage types to this callable's plan.
    pub(super) fn local_type_demands(&self, scope: Span) -> impl Iterator<Item = UnitTypeId> + '_ {
        self.inputs
            .typed
            .body_symbol_types()
            .keys()
            .filter_map(move |symbol| {
                if symbol.source_unit() != self.inputs.source_unit {
                    return None;
                }
                let source = self
                    .inputs
                    .names
                    .names()
                    .source_units()
                    .get(symbol.source_unit().index())?;
                let span = source
                    .resolution()
                    .symbols()
                    .get(symbol.symbol().index())?
                    .span();
                (span.source_id() == scope.source_id()
                    && scope.start() <= span.start()
                    && span.end() <= scope.end())
                .then(|| self.symbol_type(*symbol))
                .flatten()
                .filter(|ty| !super::super::elvis::is_null_only(self.inputs, *ty))
            })
    }
    pub(super) fn local_variable(
        &mut self,
        statement: StatementId,
        mut declaration: ItemId,
    ) -> bool {
        while let Ok(node) = self.inputs.parsed.ast().items().get(declaration) {
            if let Item::Modified {
                declaration: inner, ..
            } = node.payload()
            {
                declaration = *inner;
            } else {
                break;
            }
        }
        let Ok(node) = self.inputs.parsed.ast().items().get(declaration) else {
            return false;
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(name_span),
            initializer,
            ..
        } = node.payload().clone()
        else {
            return false;
        };
        let initializer_id = self.id(initializer);
        if self.inputs.typed.expression_falls_through(initializer_id) == Some(false) {
            // The initializer never establishes the binding or its result loan.
            return self.expression(initializer);
        }
        let bindings = self.inputs.owned.borrow_results().bindings();
        let fact = if bindings.is_empty() {
            None
        } else if let Some(index) = self.inputs.drop_index {
            let row = index.binding_initializer(bindings, initializer_id, None);
            #[cfg(test)]
            if row.is_some() {
                super::super::drop_index::range_use_work::visit(|work| {
                    work.named_binding_probes += 1
                });
            }
            row
        } else {
            bindings
                .iter()
                .find(|fact| fact.initializer() == initializer_id)
        };
        #[cfg(test)]
        let fact = fact.or_else(|| {
            let binding = self.inputs.exact_indexed_borrow_caller()?.caller_binding();
            (binding.initializer() == initializer_id).then_some(binding)
        });
        if let Some(fact) = fact.cloned() {
            return self.local_borrow_binding(fact, initializer);
        }
        if self
            .inputs
            .sources
            .slice(name_span)
            .is_ok_and(|name| name == "_")
        {
            return false;
        }
        let symbol = self
            .inputs
            .names
            .names()
            .source_units()
            .get(self.inputs.source_unit.index())
            .and_then(|source| {
                source.resolution().symbols().iter().find(|symbol| {
                    symbol.span() == name_span && symbol.kind() == SymbolKind::Variable
                })
            })
            .and_then(|local| {
                self.inputs
                    .typed
                    .body_symbol_types()
                    .keys()
                    .copied()
                    .find(|symbol| {
                        symbol.source_unit() == self.inputs.source_unit
                            && symbol.symbol() == local.id()
                    })
            });
        let Some(symbol) = symbol else {
            return false;
        };
        let Some(declared) = self.symbol_type(symbol) else {
            return false;
        };
        if super::super::elvis::storage_free_null_local(self.inputs, kind, declared, initializer) {
            // There is no value slot. Ordinary name reads remain unsupported.
            self.storage_free_nulls.insert(symbol);
            self.migrated = true;
            return true;
        }
        self.note_nullable(declared);
        if self.view_or_function(declared) {
            return self.callable_local(symbol, initializer, kind == VariableKind::Val);
        }
        self.migrated |= self.class_has_deinit(declared) || self.range_type(declared);
        let take = kind == VariableKind::Val
            && super::super::nullable_local_take::source(self.inputs, initializer, declared)
                .is_some_and(|(origin, _)| {
                    self.known.contains(&origin) && self.view_symbols.remove(&origin)
                });
        self.migrated |= take;
        let supported = (self.unit(declared)
            || self.storage_type(declared)
            || self.nothing(declared)
            || self
                .expression_type(initializer)
                .is_some_and(|ty| self.nothing(ty)))
            && (take || self.expression(initializer));
        self.migrated |= supported
            && kind == VariableKind::Val
            && self.unused_owned_result_val(statement, symbol, name_span, initializer_id, declared);
        self.known.insert(symbol);
        if supported
            && super::super::elvis::initialized_int_val(self.inputs, kind, declared, initializer)
        {
            self.initialized_int_vals.insert(symbol);
        }
        if supported && kind == VariableKind::Val {
            let initializer = self.id(self.ungrouped(initializer));
            if self
                .inputs
                .typed
                .container_construction(initializer)
                .is_some_and(|construction| {
                    construction.expression() == initializer
                        && construction.container()
                            == lang_frontend::type_checking::SequentialContainerKind::List
                        && self.c(construction.container_type()) == declared
                })
            {
                self.indexed_member_list_owners.insert(symbol);
            }
        }
        supported
    }
    pub(super) fn assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        value: ExpressionId,
    ) -> bool {
        let Ok(target_node) = self.inputs.parsed.ast().expressions().get(target) else {
            return false;
        };
        if !matches!(target_node.payload(), Expression::Name) {
            return false;
        }
        let Some(symbol) = self.reference(target) else {
            return false;
        };
        let (assignment_id, target_id, value_id) =
            (self.id(assignment), self.id(target), self.id(value));
        let Some(descriptor) = self.inputs.typed.assignment(assignment_id) else {
            return false;
        };
        let target_ty = self.c(descriptor.target_type());
        if descriptor.expression() != assignment_id
            || descriptor.target() != target_id
            || descriptor.value() != value_id
            || descriptor.operator() != AssignmentOperator::Assign
            || !self.known.contains(&symbol)
            || self.symbol_type(symbol) != Some(target_ty)
        {
            return false;
        }
        if self.callables.contains(&symbol) {
            let mut ok = false;
            if self.parameter_mode(symbol).is_none()
                && self.view_or_function(target_ty)
                && self.callable_value_expr(value)
                && let (Some(rhs), Some(current)) = (
                    self.callable_ssa_type(value),
                    self.callable_ssa_types.get(&symbol).copied(),
                )
            {
                ok = current == rhs;
                if !ok
                    && super::super::callable_rebinding::one_shot(
                        self.inputs,
                        assignment,
                        target,
                        value,
                        symbol,
                    ) == Some((current, rhs))
                {
                    self.callable_ssa_types.insert(symbol, rhs);
                    ok = true;
                }
                if !ok
                    && super::super::build::first_borrowed_rebind::check(
                        self.inputs,
                        assignment,
                        target,
                        value,
                        symbol,
                        current,
                        rhs,
                    )
                {
                    self.callable_ssa_types.insert(symbol, rhs);
                    ok = true;
                }
            }
            self.migrated |= ok;
            self.view_symbols.remove(&symbol);
            return ok;
        }
        let mode = self.parameter_mode(symbol);
        if !(self.storage_type(target_ty) || (mode.is_none() && self.unit(target_ty)))
            || !self.adaptable(value, target_ty)
        {
            return false;
        }
        let mode_ok = match self.parameter_mode(symbol) {
            Some(ParameterMode::Inout) => {
                self.migrated = true;
                self.copyability_of(target_ty) == Copyability::Copyable
                    || !descriptor.falls_through()
                    || self.inputs.owned.drops().iter().any(|fact| {
                        fact.point() == UnitDropPoint::BeforeReplacement(assignment_id)
                            && fact.target()
                                == UnitDropTarget::ReplacedInout {
                                    assignment: assignment_id,
                                    symbol,
                                }
                    })
            }
            None => {
                self.migrated |= self.copyability_of(target_ty) == Copyability::MoveOnly;
                true
            }
            Some(_) => false,
        };
        let ok = mode_ok && self.expression(value);
        if ok
            && self.parameter_mode(symbol) == Some(ParameterMode::Inout)
            && self.copyability_of(target_ty) == Copyability::MoveOnly
            && descriptor.falls_through()
        {
            self.replacements.insert(assignment_id);
        }
        self.view_symbols.remove(&symbol);
        ok
    }

    /// Whether the assignment target is a field projection (not a binding).
    pub(super) fn is_field_target(&self, target: ExpressionId) -> bool {
        self.inputs
            .typed
            .aggregate_projection(self.id(target))
            .is_some()
    }

    /// `owner.f = v`: `f` is a scalar or String field of the owner's plain class; the RHS is
    /// in the subset.
    pub(super) fn field_assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        value: ExpressionId,
    ) -> bool {
        self.migrated = true;
        let typed = self.inputs.typed;
        let (assignment_id, target_id) = (self.id(assignment), self.id(target));
        let (Some(descriptor), Some(projection)) = (
            typed.assignment(assignment_id),
            typed.aggregate_projection(target_id),
        ) else {
            return false;
        };
        let field_type = self.c(projection.ty());
        if descriptor.target() != target_id
            || descriptor.value() != self.id(value)
            || descriptor.operator() != AssignmentOperator::Assign
            || self.c(descriptor.target_type()) != field_type
            || projection.kind() != UnitAggregateProjectionKind::Field
            || !self.storage_type(field_type)
        {
            return false;
        }
        let (owner, is_this) = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.inputs.source_unit {
                    return false;
                }
                let is_this = self
                    .inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(self.ungrouped(receiver.expression()))
                    .is_ok_and(|node| matches!(node.payload(), Expression::This));
                (Owner::Expression(receiver.expression()), is_this)
            }
            UnitAggregateProjectionReceiver::This(declaration) => (Owner::This(declaration), true),
        };
        // SPEC-0952：接收者本身是字段投影链时，被赋值字段的 owner 取链末端类型。
        let owner_ok = (self.nested_receiver_owner(projection.receiver()))
            .or_else(|| self.owner_type(owner, ParameterMode::Inout))
            .is_some_and(|owner| {
                self.class_field(owner, projection.field())
                    || (is_this
                        && (self.value_class(owner) || self.move_value_class(owner))
                        && self.value_signature(owner).is_some_and(|(nominal, args)| {
                            args.is_empty()
                                && nominal
                                    .fields()
                                    .iter()
                                    .any(|field| field.symbol() == projection.field())
                        }))
            });
        if !owner_ok || !self.expression(value) {
            return false;
        }
        self.replacements.insert(assignment_id);
        true
    }
    pub(super) fn drops_supported(&self) -> bool {
        // Drop facts are visited in their original emission order. A backing
        // can only be released after the exact immutable shared holder on the
        // same branch, never just because it has a matching source spelling.
        let mut shared_backing_drops = std::collections::BTreeSet::new();
        let mut supported = |fact: &lang_frontend::ownership_checking::UnitDropFact| {
            #[cfg(test)]
            super::super::receiver_receipt::work_count::visit(|c| c.subset_drop_rows += 1);
            if self.inputs.is_enclosing_capture_drop(fact.target()) {
                return true;
            }
            let point_ok = match fact.point() {
                UnitDropPoint::BranchEntry { control, branch } => {
                    if let RefineBody::Block(body) = self.inputs.body
                        && let Some(proof) = self.inputs.owned.comma_when_cleanup(
                            lang_frontend::type_checking::UnitStatementId::new(
                                self.inputs.source_unit,
                                body,
                            ),
                        )
                        && proof.selectors()[1] == control
                        && branch == 0
                        && proof.paths()[1].early().contains(fact)
                    {
                        return true;
                    }
                    let direct = self.shared_if_entry_drop(control, branch, fact.target());
                    if let UnitDropTarget::Named(symbol) = fact.target()
                        && self.fact_in_function(fact.value_origin())
                        && !self.inside_lambda(fact.value_origin())
                    {
                        let backing = shared_backing_drops.remove(&(control, branch, symbol));
                        if direct
                            && let Some(lambda) = self.shared_capture_bindings.get(&symbol)
                            && let Some(plan) = self.inputs.callables.get(lambda)
                        {
                            shared_backing_drops.extend(
                                plan.captures
                                    .iter()
                                    .map(|capture| (control, branch, capture.symbol)),
                            );
                        }
                        direct || backing
                    } else {
                        direct
                    }
                }
                UnitDropPoint::AfterExpression(expression)
                | UnitDropPoint::AfterBinaryOperands(expression) => {
                    !self.branch_form.contains(&expression)
                }
                UnitDropPoint::BeforeReplacement(assignment) => {
                    self.replacements.contains(&assignment)
                        && matches!(fact.target(),
                            UnitDropTarget::ReplacedField { assignment: replaced, .. }
                            | UnitDropTarget::ReplacedInout { assignment: replaced, .. }
                                if replaced == assignment)
                }
                UnitDropPoint::LambdaEntry(lambda) => {
                    matches!(&self.inputs.body, RefineBody::Lambda(thunk) if thunk.expression == lambda)
                }
                UnitDropPoint::AfterReplacement(assignment) => {
                    self.element_replacements.contains(&assignment)
                        && fact.target() == UnitDropTarget::ReplacedElement(assignment)
                }
                // A jump may abandon a proven caller-held temporary.
                UnitDropPoint::ControlTransfer(transfer) => match fact.target() {
                    UnitDropTarget::Temporary(expression) => {
                        self.scoped_temporary_transfer(fact, expression, transfer)
                            || self.pending_owner(expression, transfer, fact)
                    }
                    _ => true,
                },
                _ => true,
            };
            let target_ok = match fact.target() {
                UnitDropTarget::Named(_)
                | UnitDropTarget::Temporary(_)
                | UnitDropTarget::ReplacedField { .. }
                | UnitDropTarget::ReplacedInout { .. } => true,
                UnitDropTarget::ReplacedCapture { .. } => false,
                UnitDropTarget::This(owner) => self.inputs.receiver.is_some_and(|receiver| {
                    receiver.owner == owner && receiver.mode == ParameterMode::Value
                }),
                UnitDropTarget::ReplacedElement(assignment) => {
                    self.element_replacements.contains(&assignment)
                }
                // Released by the drop glue of a closure formed in this function.
                UnitDropTarget::Captured { closure, .. } => {
                    self.inputs.callables.contains_key(&closure)
                        || (self.inputs.guarded_captures.is_some()
                            && self.inputs.owned.guarded_capture_layout(closure).is_some_and(|evidence| {
                                #[cfg(test)]
                                super::super::drop_index::guarded_capture_work::visit(|counts| counts.layout_candidates += 1);
                                self.inputs.guarded_captures
                                    .and_then(|plans| plans.get(&evidence.provider().0))
                                    .is_some_and(|guarded| &guarded.evidence == evidence)
                                    && fact.point() == UnitDropPoint::ControlTransfer(evidence.points()[2])
                                    && fact.target() == UnitDropTarget::Captured {
                                        closure, source: lang_frontend::ownership_checking::UnitClosureCaptureSource::Symbol(evidence.selected()),
                                    }
                            }))
                        || matches!(
                            &self.inputs.body,
                            RefineBody::Lambda(thunk) if thunk.expression == closure
                        )
                }
            };
            !self.fact_in_function(fact.value_origin())
                || self.inside_lambda(fact.value_origin())
                || (point_ok && target_ok)
        };
        let drops = self.inputs.owned.drops();
        let selected = self.inputs.drop_index.and_then(|index| {
            index.candidates(
                self.inputs.names,
                self.inputs.source_unit,
                self.inputs.scope_span()?,
                drops,
            )
        });
        let ordinary = if let Some(ordinals) = selected {
            ordinals
                .into_iter()
                .all(|ordinal| supported(&drops[ordinal]))
        } else {
            drops.iter().all(supported)
        };
        ordinary && self.conditional_drop_facts_supported()
    }

    /// A pending argument a jump may abandon: a MoveOnly named owner or non-borrowed
    /// temporary moved into a Value argument. Borrowed temporaries require a supported
    /// unwind, where the ordinary exit ends the argument loans before dropping the owner.
    fn pending_owner(
        &self,
        expression: UnitExpressionId,
        transfer: UnitExpressionId,
        drop: &lang_frontend::ownership_checking::UnitDropFact,
    ) -> bool {
        if self.temporary_field_parents.contains(&expression) {
            return true;
        }
        if expression.source_unit() != self.inputs.source_unit {
            return false;
        }
        let Ok(node) = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(expression.expression())
        else {
            return false;
        };
        let span = node.span();
        // The innermost call lending the temporary decides.
        let expressions = self.inputs.parsed.ast().expressions();
        let lender = self
            .inputs
            .owned
            .loans()
            .iter()
            .filter_map(|loan| {
                (loan.argument().source_unit() == self.inputs.source_unit)
                    .then(|| expressions.get(loan.argument().expression()).ok())
                    .flatten()
                    .filter(|arg| {
                        arg.span().start() <= span.start() && span.end() <= arg.span().end()
                    })
                    .map(|arg| (arg.span().end() - arg.span().start(), loan))
            })
            .min_by_key(|(width, _)| *width);
        let ty = self.expression_type(expression.expression());
        let borrowed = lender.is_some_and(|(_, loan)| {
            let call = loan.call();
            let abandoned_callback = ty.is_some_and(|ty| self.view_function(ty))
                && self.callback_abandoned_at(expression, transfer, loan);
            let abandoned_borrow_result = self.inputs.abandoned_borrow_result_call(call)
                && (self.inputs.borrow_return.is_none()
                    || self.returns_from_string_entry(transfer.expression()));
            !abandoned_callback
                && !self.non_dispatching_field_calls.contains(&call)
                && !abandoned_borrow_result
                && !self.whole_nominal_exit.is_some_and(|proof| {
                    proof.lender == call && proof.owner == expression && proof.transfer == transfer
                })
                && !self.pending_direct_borrow_temporary(expression, transfer, drop, loan)
                && !self.pending_string_concat_operand(expression, transfer, drop, loan)
                // The display borrow has ended. A containing call borrows
                // only the completed string.
                && !self.interpolation_operands.contains(&expression)
                && !self.pending_string_wrapper(expression, transfer, loan)
                && !self.pending_forwarded_string_argument(expression, transfer, loan)
                && !self.pending_with_value_key(expression, transfer, loan)
                && !self.pending_nullable_when_rc_argument(expression, transfer, loan)
                && !self.nullable_when_abandons_lender(call, transfer)
                && !self.inputs.typed.call(call).is_some_and(|call| {
                    call.target() == UnitCallTarget::FunctionValue
                        || matches!(call.result_source(), CallableResultSource::Carrier(_))
                })
        });
        !borrowed && ty.is_some_and(|ty| self.copyability_of(ty) == Copyability::MoveOnly)
    }

    /// The call borrows the wrapper formed from this exact temporary. Its
    /// frontend cleanup target can refer to the ungrouped argument.
    fn pending_string_wrapper(
        &self,
        expression: UnitExpressionId,
        transfer: UnitExpressionId,
        loan: &UnitLoanFact,
    ) -> bool {
        if (self.inputs.borrow_return.is_some() || self.inputs.carrier_return.is_some())
            && self
                .inputs
                .parsed
                .ast()
                .expressions()
                .get(transfer.expression())
                .is_ok_and(|node| matches!(node.payload(), Expression::Return { .. }))
            && !self.returns_from_string_entry(transfer.expression())
        {
            // Other returned loans do not use the entry-loan cleanup.
            return false;
        }
        let UnitLoanTarget::Temporary(temporary) = loan.target() else {
            return false;
        };
        let argument = loan.argument();
        loan.kind() == LoanKind::Shared
            && temporary.source_unit() == expression.source_unit()
            && self.ungrouped(temporary.expression()) == self.ungrouped(expression.expression())
            && self
                .inputs
                .owned
                .call_argument_contracts()
                .iter()
                .any(|contract| {
                    contract.call() == loan.call()
                        && contract.argument() == argument
                        && contract.kind() == UnitCallArgumentOwnershipKind::SharedLoan
                        && !contract.crosses_thread()
                        && self.wraps_string_borrow_argument(
                            argument.expression(),
                            self.c(contract.parameter_type()),
                        )
                })
    }
    fn pending_forwarded_string_argument(
        &self,
        expression: UnitExpressionId,
        transfer: UnitExpressionId,
        loan: &UnitLoanFact,
    ) -> bool {
        let UnitLoanTarget::Temporary(temporary) = loan.target() else {
            return false;
        };
        let call = loan.call();
        let argument = loan.argument();
        let Some(ty) = self.expression_type(argument.expression()) else {
            return false;
        };
        if loan.kind() != LoanKind::Shared
            || temporary.source_unit() != expression.source_unit()
            || self.ungrouped(temporary.expression()) != self.ungrouped(expression.expression())
            || !self.string(ty)
            || call.source_unit() != self.inputs.source_unit
            || transfer.source_unit() != self.inputs.source_unit
            || !self.returns_from_string_entry(transfer.expression())
        {
            return false;
        }
        let Some(entry) = self.inputs.string_entry_source() else {
            return false;
        };
        let Some(source) = crate::ssa::provider::borrow_result::forwards_string_entry(
            self.inputs.parsed,
            self.inputs.names,
            self.inputs.typed,
            self.inputs.owned,
            call,
            entry,
        ) else {
            return false;
        };
        if source.argument() == argument {
            return false;
        }
        let expressions = self.inputs.parsed.ast().expressions();
        let Ok(node) = expressions.get(call.expression()) else {
            return false;
        };
        let Expression::Call { arguments, .. } = node.payload() else {
            return false;
        };
        let Ok(transfer) = expressions.get(transfer.expression()) else {
            return false;
        };
        let Some(mapping) = self.inputs.typed.call(call).and_then(|call| {
            call.arguments().iter().find(|mapping| {
                arguments
                    .get(mapping.argument_index())
                    .is_some_and(|arg| self.id(arg.value) == argument)
            })
        }) else {
            return false;
        };
        if mapping.mode() != ParameterMode::Borrow || self.c(mapping.parameter_type()) != ty {
            return false;
        }
        // This pending shared loan was established before a later argument returned.
        arguments
            .iter()
            .skip(mapping.argument_index() + 1)
            .any(|arg| crate::ssa::unit_lower::span_contains(arg.span, transfer.span()))
    }

    fn fact_in_function(&self, origin: lang_frontend::source::Span) -> bool {
        self.inputs.scope_span().is_some_and(|item| {
            origin.source_id() == item.source_id()
                && item.start() <= origin.start()
                && origin.end() <= item.end()
                && (!matches!(self.inputs.body, RefineBody::Lambda(_)) || origin != item)
        })
    }

    /// The expression inside any number of grouping parentheses.
    pub(super) fn ungrouped(&self, mut expression: ExpressionId) -> ExpressionId {
        while let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) {
            let Expression::Group { expression: inner } = node.payload() else {
                break;
            };
            expression = *inner;
        }
        expression
    }

    /// A stateless `object` singleton (`NominalKind::Object` with no fields or type arguments).
    pub(super) fn object_type(&self, ty: UnitTypeId) -> bool {
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = self.kind(ty)
        else {
            return false;
        };
        arguments.is_empty()
            && self
                .inputs
                .typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| {
                    nominal.kind() == NominalKind::Object && nominal.fields().is_empty()
                })
    }

    pub(super) fn object_name(&self, expression: ExpressionId) -> bool {
        use lang_frontend::name_resolution::{Namespace, UnitReferenceTarget};
        let root = self.ungrouped(expression);
        let Ok(node) = self.inputs.parsed.ast().expressions().get(root) else {
            return false;
        };
        let name_span = match node.payload() {
            Expression::Name => node.span(),
            Expression::Member {
                receiver,
                name_span,
                safe: false,
                ..
            } if self.package_qualifier(*receiver) => *name_span,
            _ => return false,
        };
        let Some(ty) = self
            .expression_type(root)
            .filter(|ty| self.object_type(*ty))
        else {
            return false;
        };
        let Some(UnitTypeKind::Nominal {
            declaration: type_decl,
            ..
        }) = self.kind(ty)
        else {
            return false;
        };
        let declarations = self.inputs.names.names().index().declarations();
        let Some(type_record) = declarations.get(type_decl.index()) else {
            return false;
        };
        self.references_at(name_span)
            .iter()
            .find(|reference| {
                reference.source_unit() == self.inputs.source_unit
                    && reference.namespace() == Some(Namespace::Value)
            })
            .and_then(|reference| match reference.target() {
                UnitReferenceTarget::Declaration(decl) => declarations.get(decl.index()),
                _ => None,
            })
            .is_some_and(|value_record| {
                value_record.kind() == SymbolKind::ObjectValue
                    && value_record.source_unit() == type_record.source_unit()
                    && value_record.root() == type_record.root()
            })
    }

    /// `V(fields...)`: every field delivered in evaluation order.
    pub(super) fn value_construction(&mut self, expression: ExpressionId) -> bool {
        self.migrated = true;
        let id = self.id(expression);
        let Some(descriptor) = self
            .inputs
            .typed
            .construction(id)
            .filter(|descriptor| descriptor.expression() == id)
            .cloned()
        else {
            return false;
        };
        let result = self.c(descriptor.result_type());
        let UnitConstructionTarget::Nominal(_) = descriptor.target() else {
            return false;
        };
        let (Some((nominal, _)), Some(fields)) =
            (self.value_signature(result), self.value_fields(result))
        else {
            return false;
        };
        let symbols: Vec<_> = nominal
            .fields()
            .iter()
            .map(|field| field.symbol())
            .collect();
        let mut plans = self
            .inputs
            .owned
            .construction_plans()
            .iter()
            .filter(|plan| plan.construction() == id);
        let (Some(plan), None) = (plans.next(), plans.next()) else {
            return false;
        };
        let root_ok = if self.value_class(result) {
            plan.root_obligation().is_none()
        } else if self.move_value_class(result) {
            plan.root_obligation().is_some_and(|root| {
                root.construction() == id
                    && self.c(root.result_type()) == result
                    && root.kind()
                        == lang_frontend::ownership_checking::ConstructionRootKind::Inline
            })
        } else {
            false
        };
        let identity = root_ok
            && self.expression_type(expression) == Some(result)
            && descriptor.arguments().len() == fields.len()
            && plan.target() == descriptor.target()
            && plan.terminating_operand().is_none()
            && plan.deliveries().len() == fields.len();
        if !identity {
            return false;
        }
        let mut arguments = descriptor.arguments().iter().collect::<Vec<_>>();
        arguments.sort_by_key(|argument| argument.evaluation_index());
        arguments
            .into_iter()
            .zip(plan.deliveries().to_vec())
            .enumerate()
            .all(|(index, (argument, delivery))| {
                let value = argument.argument();
                let parameter = self.c(argument.parameter_type());
                argument.evaluation_index() == index
                    && value.source_unit() == self.inputs.source_unit
                    && fields.get(argument.parameter_index()) == Some(&parameter)
                    && symbols.get(argument.parameter_index()).copied()
                        == argument.parameter_symbol()
                    && delivery.construction() == id
                    && delivery.argument() == value
                    && delivery.parameter_index() == argument.parameter_index()
                    && delivery.evaluation_index() == index
                    && self.adaptable(value.expression(), parameter)
                    && self.expression(value.expression())
            })
    }

    /// The value-class owner of a projection, read by copy: a known name or the current
    /// receiver (explicit or implicit `this`).
    pub(super) fn value_projection(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let typed = self.inputs.typed;
        let Some(projection) = typed.aggregate_projection(id) else {
            return false;
        };
        let field_type = self.c(projection.ty());
        let floating =
            matches!(self.kind(field_type), Some(UnitTypeKind::Builtin(b)) if is_float_builtin(*b));
        let inline_nullable = matches!(
            self.kind(field_type),
            Some(UnitTypeKind::Nullable(inner)) if self.nullable_scalar_inner(*inner)
        );
        if projection.kind() != UnitAggregateProjectionKind::Field
            || self.expression_type_of(id) != Some(field_type)
            || !(self.scalar(field_type)
                || self.range_type(field_type)
                || self.value_class(field_type)
                || self.enum_type(field_type)
                || floating
                || inline_nullable)
        {
            return false;
        }
        let (owner, is_this) = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.inputs.source_unit {
                    return false;
                }
                let receiver_expr = receiver.expression();
                let inner = self.ungrouped(receiver_expr);
                if let Some(propagation) = typed.result_propagation(self.id(inner)) {
                    let owner_type = self.c(propagation.success_type());
                    return receiver_expr != inner
                        && self.expression_type(receiver_expr) == Some(owner_type)
                        && self.value_class(owner_type)
                        && self
                            .value_signature(owner_type)
                            .is_some_and(|(nominal, _)| {
                                nominal
                                    .fields()
                                    .iter()
                                    .any(|field| field.symbol() == projection.field())
                            })
                        && self.expression(receiver_expr);
                }
                if typed.aggregate_projection(self.id(inner)).is_some() {
                    let Some(owner_type) = self.expression_type(inner) else {
                        return false;
                    };
                    if inline_nullable || !self.value_class(owner_type) {
                        return false;
                    }
                    // Copy the exact active inline payload using the same enum
                    // projection as an explicit local snapshot. The outer field
                    // read continues through ordinary aggregate projection.
                    let copies_result_payload = self.scalar(field_type)
                        && self
                            .inputs
                            .owned_local_result_success_value_class(self.id(inner), owner_type)
                        && self.enum_projection(inner);
                    if !copies_result_payload && !self.value_projection(inner) {
                        return false;
                    }
                    self.migrated = true;
                    return self
                        .value_signature(owner_type)
                        .is_some_and(|(nominal, _)| {
                            nominal
                                .fields()
                                .iter()
                                .any(|field| field.symbol() == projection.field())
                        });
                }
                if !self.plain(receiver_expr) {
                    return false;
                }
                let Ok(node) = self.inputs.parsed.ast().expressions().get(inner) else {
                    return false;
                };
                match node.payload() {
                    Expression::Name => {
                        let Some(symbol) = self.reference(inner) else {
                            return false;
                        };
                        if !self.known.contains(&symbol)
                            || self.callables.contains(&symbol)
                            || typed.non_null_use(self.id(inner)).is_some_and(|fact| {
                                inline_nullable
                                    || fact.symbol() != symbol
                                    || self.copyability_of(self.c(fact.narrowed_type()))
                                        != Copyability::Copyable
                            })
                        {
                            return false;
                        }
                        (Owner::Expression(inner), false)
                    }
                    Expression::This => (Owner::Expression(inner), true),
                    Expression::Member { safe: false, .. }
                        if typed.call(self.id(inner)).is_some() =>
                    {
                        let Some(owner_type) = self.expression_type(inner) else {
                            return false;
                        };
                        if inline_nullable || !self.value_class(owner_type) {
                            return false;
                        }
                        if !self.expression(receiver_expr) {
                            return false;
                        }
                        self.migrated = true;
                        return self
                            .value_signature(owner_type)
                            .is_some_and(|(nominal, _)| {
                                nominal
                                    .fields()
                                    .iter()
                                    .any(|field| field.symbol() == projection.field())
                            });
                    }
                    _ => return false,
                }
            }
            UnitAggregateProjectionReceiver::This(declaration) => (Owner::This(declaration), true),
        };
        let Some(owner_type) =
            self.owner_type(owner, lang_frontend::type_checking::ParameterMode::Borrow)
        else {
            return false;
        };
        self.migrated = true;
        (!inline_nullable || !is_this)
            && (self.value_class(owner_type)
                || (!floating && !inline_nullable && self.move_value_class(owner_type)))
            && self
                .value_signature(owner_type)
                .is_some_and(|(nominal, args)| {
                    (!self.inputs.receiver.is_some_and(|r| {
                        r.mode == lang_frontend::type_checking::ParameterMode::Inout && is_this
                    }) || args.is_empty())
                        && nominal
                            .fields()
                            .iter()
                            .any(|field| field.symbol() == projection.field())
                })
    }
}
