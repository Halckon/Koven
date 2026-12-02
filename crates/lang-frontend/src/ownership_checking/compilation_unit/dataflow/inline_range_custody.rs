//! An immediately consumed Range can inherit the actual loan of an inline Borrow producer.
use super::*;
use crate::{
    ast::StatementId,
    ownership_checking::{BorrowSourceLoan, UnitLoanTarget},
    parser::{Expression, LiteralKind},
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CallableResultSource, IntrinsicTypeConstructor,
        ParameterMode, UnitCallTarget, UnitTypeKind,
    },
};

pub(super) mod mixed_return;
mod paired_return;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Destination {
    Call(ExpressionId),
    Binding(UnitSymbolId),
    Iteration,
    Return,
}

pub(super) struct Scope {
    pub(super) carrier: ExpressionId,
    pub(super) destination: Destination,
    pub(super) producer: ExpressionId,
    pub(super) loan: Option<Upstream>,
}

pub(super) struct Upstream {
    pub(super) source: BorrowSourceLoan<UnitExpressionId>,
    pub(super) target: UnitLoanTarget,
    pub(super) begin: Span,
}

#[derive(Clone, Copy)]
pub(super) struct IterationGuard {
    pub(super) control: UnitExpressionId,
    pub(super) condition: UnitExpressionId,
    pub(super) span: Span,
}

type IterationJump = (Span, Span, Option<ExpressionId>, Option<IterationGuard>);

impl Checker<'_> {
    pub(super) fn inline_range_scope(
        &self,
        consumer: ExpressionId,
        argument: ExpressionId,
        carrier: ExpressionId,
    ) -> Option<Scope> {
        if argument == carrier && self.qualified_conditional_range_first(consumer, carrier) {
            return self.inline_range_carrier(carrier, Destination::Call(consumer), None);
        }
        if self
            .mixed_site(self.unit_expression(consumer))
            .is_some_and(|site| {
                site.carrier == self.unit_expression(argument) && argument == carrier
            })
        {
            return self.inline_range_carrier(carrier, Destination::Call(consumer), None);
        }
        let outer = self.typed.call(self.unit_expression(consumer))?;
        if argument == carrier
            && let Some(([first, second], _, _)) = self.paired_range_return_site(consumer)
        {
            let distinct = self
                .active_same_backing_scope()
                .is_none_or(|scope| scope.consumer() != self.unit_expression(consumer));
            return self.inline_range_pair(consumer, carrier, first, second, distinct);
        }
        if outer.aborts()
            || outer.receiver().is_some()
            || !matches!(outer.target(), UnitCallTarget::Declaration(_))
            || outer.result_source() != CallableResultSource::Owned
            || self.typed.types().get(outer.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || argument != carrier
            || !self.borrow_call_shape_allows(consumer, argument)
        {
            return None;
        }
        match outer.arguments() {
            [arg] if arg.mode() == ParameterMode::Borrow && !arg.crosses_thread() => self
                .inline_range_carrier(carrier, Destination::Call(consumer), None)
                .or_else(|| self.inline_derived_range_parent_scope(carrier)),
            [_, _] => self.inline_range_pair_scope(consumer, carrier),
            _ => None,
        }
    }

    fn inline_range_pair_scope(
        &self,
        consumer: ExpressionId,
        carrier: ExpressionId,
    ) -> Option<Scope> {
        let ast = self.parsed.ast();
        let Expression::Call { arguments, .. } = ast.expressions().get(consumer).ok()?.payload()
        else {
            return None;
        };
        let [first, second] = arguments.as_slice() else {
            return None;
        };
        self.inline_range_pair(consumer, carrier, first, second, false)
    }

    fn inline_range_pair(
        &self,
        consumer: ExpressionId,
        carrier: ExpressionId,
        first: &crate::parser::CallArgument,
        second: &crate::parser::CallArgument,
        require_distinct: bool,
    ) -> Option<Scope> {
        if first.value == second.value || ![first.value, second.value].contains(&carrier) {
            return None;
        }
        let outer = self.typed.call(self.unit_expression(consumer))?;
        let pair_member = |index, arg: &crate::parser::CallArgument| {
            let id = self.unit_expression(arg.value);
            let mapping = outer
                .arguments()
                .iter()
                .find(|mapping| mapping.parameter_index() == index)?;
            if arg.named_prefix.is_some()
                || arg.mode_marker.is_some()
                || mapping.argument_index() != index
                || mapping.mode() != ParameterMode::Borrow
                || mapping.crosses_thread()
                || self.typed.expression_type(id) != Some(mapping.parameter_type())
                || self.typed.call(id)?.range_construction().is_some()
            {
                return None;
            }
            let scope = self.inline_range_carrier(arg.value, Destination::Call(consumer), None)?;
            let source = self.borrowed_call_source(scope.producer)?;
            let place = self.place(source).ok()??;
            (place.is_root()).then_some((scope, place.root()))
        };
        let (first_scope, left) = pair_member(0, first)?;
        let (second_scope, right) = pair_member(1, second)?;
        if left == right
            && (require_distinct
                || first_scope.producer == second_scope.producer
                || !self.proven_complementary_range_pair(first.value, second.value))
        {
            return None;
        }
        if left == right
            && let Some(scope) = self.active_same_backing_scope()
            && scope.consumer() == self.unit_expression(consumer)
            && !scope.bind_owner(left)
        {
            return None;
        }
        Some(if carrier == first.value {
            first_scope
        } else {
            second_scope
        })
    }

    // The shared-root exception is one immediate pair of complementary
    // declaration providers with one immutable count, not a variadic protocol.
    fn proven_complementary_range_pair(&self, left: ExpressionId, right: ExpressionId) -> bool {
        self.complementary_range_count(left, right)
            .is_some_and(|count| self.formed_owned_locals.contains(&count))
    }

    pub(super) fn complementary_range_count(
        &self,
        left: ExpressionId,
        right: ExpressionId,
    ) -> Option<UnitSymbolId> {
        let descriptor = |id| {
            let call = self.typed.call(self.unit_expression(id))?;
            let UnitCallTarget::Declaration(declaration) = call.target() else {
                return None;
            };
            let declared = self.names.index().declarations().get(declaration.index())?;
            let package = self
                .names
                .index()
                .packages()
                .get(declared.package().index())?
                .name()?;
            if package.segments() != ["koven", "algorithms"] || !self.range_call_is_proven(call) {
                return None;
            }
            let ast = self.parsed.ast();
            let Expression::Call { arguments, .. } = ast.expressions().get(id).ok()?.payload()
            else {
                return None;
            };
            let [_, count] = arguments.as_slice() else {
                return None;
            };
            let count = ast.expressions().get(count.value).ok()?;
            let symbol = self.reference_symbol(count.span())?;
            if !matches!(count.payload(), Expression::Name)
                || self.variable_kinds.get(&symbol) != Some(&VariableKind::Val)
            {
                return None;
            }
            Some((declared.source_unit(), declared.name(), symbol))
        };
        let (left_file, left, left_count) = descriptor(left)?;
        let (right_file, right, right_count) = descriptor(right)?;
        (left_file == right_file
            && left_count == right_count
            && matches!((left, right), ("take", "drop") | ("drop", "take")))
        .then_some(left_count)
    }

    // The destination (synchronous call or explicit binding) was proved
    // separately. One anonymous derived View may take an inline parent.
    fn inline_derived_range_parent_scope(&self, carrier: ExpressionId) -> Option<Scope> {
        let parent = self.inline_named_range_source(carrier)?;
        let parent_call = self.typed.call(self.unit_expression(parent))?;
        if parent_call.range_construction().is_some()
            || !matches!(
                self.typed.types().get(parent_call.return_type()),
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::View,
                    ..
                })
            )
        {
            return None;
        }
        self.inline_range_carrier(parent, Destination::Call(carrier), None)
    }

    pub(super) fn inline_range_binding_scope(
        &self,
        binding: UnitSymbolId,
        initializer: ExpressionId,
        carrier: ExpressionId,
        state: &State,
    ) -> Option<Scope> {
        if initializer != carrier
            || !self.borrow_call_shape_allows(carrier, initializer)
            || self.typed.symbol_type(binding)
                != self
                    .typed
                    .expression_type(self.unit_expression(initializer))
        {
            return None;
        }
        self.inline_range_carrier(carrier, Destination::Binding(binding), Some(state))
            .or_else(|| self.inline_derived_range_parent_scope(carrier))
    }

    pub(super) fn inline_range_iteration_scope(
        &self,
        statement: StatementId,
        source: ExpressionId,
        carrier: ExpressionId,
        body: StatementId,
    ) -> Option<(Scope, Option<IterationGuard>)> {
        use crate::{
            parser::{ForBinding, Statement},
            type_checking::{IterationProvider, UnitSequentialIterationBinding, UnitStatementId},
        };
        if source != carrier
            || self
                .typed
                .call(self.unit_expression(carrier))?
                .range_construction()
                .is_some()
        {
            return None;
        }
        let ast = self.parsed.ast();
        let statement_node = ast.statements().get(statement).ok()?;
        let Statement::For {
            binding: ForBinding::Name(marker),
            ..
        } = statement_node.payload()
        else {
            return None;
        };
        let item = *self.marker_symbol(*marker)?;
        let descriptor = self
            .typed
            .diagnostic_sequential_iteration(UnitStatementId::new(self.source_unit, statement))?;
        if descriptor.source() != self.unit_expression(carrier)
            || descriptor.provider() != IterationProvider::RangeView
            || descriptor.binding() != &UnitSequentialIterationBinding::Name(item)
        {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let (only, stop) = match elements.as_slice() {
            [only] => (only, None),
            [first, second] => {
                if let Some(stop) = self.inline_range_iteration_jump(*second, false) {
                    (first, Some(stop))
                } else {
                    (
                        second,
                        Some(self.inline_range_iteration_jump(*first, true)?),
                    )
                }
            }
            _ => return None,
        };
        let Statement::Expression { expression } = ast.statements().get(*only).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call { arguments, .. } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let arg_node = ast.expressions().get(arg.value).ok()?;
        let consumer = self.typed.call(self.unit_expression(*expression))?;
        let index = self.borrow_call_admission.get_or_init(|| {
            super::borrow_call_admission::AdmissionIndex::new(self.parsed, |expr| {
                self.is_nothing_expression(self.unit_expression(expr))
            })
        });
        let valued_tail = if let Some((_, _, Some(value), _)) = stop {
            let tail = index.valued_iteration_tail(statement)?;
            if self
                .typed
                .type_ref_type(crate::type_checking::UnitTypeRefId::new(
                    self.source_unit,
                    tail.returns,
                ))
                .and_then(|ty| self.typed.types().get(ty))
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                || !self.inline_range_int_literal(tail.value)
                || !(self.inline_range_int_literal(value)
                    || self.inline_range_int_entry_parameter(tail.function, value)
                    || (descriptor.delivery() == ParameterMode::Borrow
                        && self.typed.copyability(descriptor.element_type())
                            == crate::type_checking::Copyability::Copyable
                        && self.typed.types().get(descriptor.element_type())
                            == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                        && self.typed.expression_type(self.unit_expression(value))
                            == Some(descriptor.element_type())
                        && ast.expressions().get(value).ok().is_some_and(|node| {
                            matches!(node.payload(), Expression::Name)
                                && self.reference_symbol(node.span()) == Some(item)
                        })))
            {
                return None;
            }
            Some(tail.span)
        } else {
            None
        };
        if arg.mode_marker.is_some()
            || arg.named_prefix.is_some()
            || !matches!(arg_node.payload(), Expression::Name)
            || self.reference_symbol(arg_node.span()) != Some(item)
            || consumer.aborts()
            || consumer.receiver().is_some()
            || !matches!(consumer.target(), UnitCallTarget::Declaration(_))
            || consumer.result_source() != CallableResultSource::Owned
            || self.typed.types().get(consumer.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || !matches!(consumer.arguments(), [mapping] if mapping.mode() == ParameterMode::Borrow
                && mapping.argument_index() == 0 && mapping.parameter_index() == 0 && !mapping.crosses_thread())
            || !index.allows_direct_iteration(
                ast.expressions().get(carrier).ok()?.span(),
                statement_node.span(),
                stop.map(|(choice, jump, _, _)| (choice, jump)),
                valued_tail,
                stop.and_then(|(_, _, _, guard)| guard.map(|guard| guard.span)),
            )
        {
            return None;
        }
        let scope = self.inline_range_carrier(carrier, Destination::Iteration, None)?;
        Some((scope, stop.and_then(|(_, _, _, guard)| guard)))
    }

    // A tail jump may break, continue, or return. Before the consumer, only
    // bare continue or bare return is admitted, without an else.
    // The prefix bare return can also use a proved Boolean comparison.
    fn inline_range_iteration_jump(
        &self,
        statement: StatementId,
        prefix_jump: bool,
    ) -> Option<IterationJump> {
        use crate::parser::Statement;
        let ast = self.parsed.ast();
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let choice = ast.expressions().get(*expression).ok()?;
        let Expression::If {
            condition,
            then_branch,
            else_branch,
            ..
        } = choice.payload()
        else {
            return None;
        };
        let control = *expression;
        let condition_ty = self
            .typed
            .expression_type(self.unit_expression(*condition))?;
        // Resolve the actual name, but keep the authored If and jump spans
        // below: those still select the original iteration cleanup edge.
        let mut condition_node = ast.expressions().get(*condition).ok()?;
        while let Expression::Group { expression } = condition_node.payload() {
            condition_node = ast.expressions().get(*expression).ok()?;
        }
        let named = matches!(condition_node.payload(), Expression::Name)
            && self.reference_symbol(condition_node.span()).is_some()
            && self.typed.types().get(condition_ty)
                == Some(&UnitTypeKind::Builtin(BuiltinType::Boolean));
        let guard = if named {
            None
        } else {
            if !prefix_jump {
                return None;
            }
            let candidate = self.exact_true_comparison_guard(*condition)?;
            let condition_node = ast.expressions().get(*condition).ok()?;
            Some(IterationGuard {
                control: self.unit_expression(control),
                condition: candidate.guard,
                span: condition_node.span(),
            })
        };
        let jump_arm = if let Some(other) = else_branch {
            if prefix_jump
                || !matches!(ast.statements().get(*then_branch).ok()?.payload(),
                Statement::ControlBody { elements } if elements.is_empty())
            {
                return None;
            }
            *other
        } else {
            *then_branch
        };
        let Statement::ControlBody { elements } = ast.statements().get(jump_arm).ok()?.payload()
        else {
            return None;
        };
        let [only] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = ast.statements().get(*only).ok()?.payload()
        else {
            return None;
        };
        let jump = ast.expressions().get(*expression).ok()?;
        if guard.is_some() && !matches!(jump.payload(), Expression::Return { value: None, .. }) {
            return None;
        }
        if prefix_jump
            && !matches!(
                jump.payload(),
                Expression::Continue { .. } | Expression::Return { value: None, .. }
            )
        {
            return None;
        }
        let valued = match jump.payload() {
            Expression::Return {
                value: Some(value), ..
            } if self.inline_range_int_literal(*value)
                || matches!(
                    ast.expressions().get(*value).ok()?.payload(),
                    Expression::Name
                ) =>
            {
                Some(*value)
            }
            Expression::Return { value: None, .. }
            | Expression::Break { .. }
            | Expression::Continue { .. } => None,
            _ => return None,
        };
        Some((choice.span(), jump.span(), valued, guard))
    }

    fn inline_range_int_entry_parameter(
        &self,
        function: crate::ast::ItemId,
        value: ExpressionId,
    ) -> bool {
        use crate::{
            name_resolution::SymbolKind, ownership_checking::OwnershipBindingKind, parser::Item,
        };
        let ast = self.parsed.ast();
        let Ok(node) = ast.expressions().get(value) else {
            return false;
        };
        if !matches!(node.payload(), Expression::Name) {
            return false;
        }
        let Some(symbol) = self.reference_symbol(node.span()) else {
            return false;
        };
        let Some(ty) = self.typed.symbol_type(symbol) else {
            return false;
        };
        if self.symbol_kind(symbol) != Some(SymbolKind::ValueParameter)
            || self.typed.expression_type(self.unit_expression(value)) != Some(ty)
            || self.typed.types().get(ty) != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || !self
                .bindings
                .get(&symbol)
                .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Shared)
        {
            return false;
        }
        let Ok(function) = ast.items().get(function) else {
            return false;
        };
        let Item::Function { parameters, .. } = function.payload() else {
            return false;
        };
        parameters.iter().any(|parameter| {
            parameter.mode_marker.is_none()
                && self.marker_symbol(parameter.name).copied() == Some(symbol)
        })
    }

    fn inline_range_int_literal(&self, id: ExpressionId) -> bool {
        let Ok(node) = self.parsed.ast().expressions().get(id) else {
            return false;
        };
        let Expression::Literal(LiteralKind::Integer(
            kind @ crate::parser::IntegerLiteralKind::Unsuffixed,
        )) = node.payload()
        else {
            return false;
        };
        self.sources
            .slice(node.span())
            .ok()
            .and_then(|text| crate::type_checking::integer_literal_magnitude(text, *kind))
            .is_some()
            && self
                .typed
                .expression_type(self.unit_expression(id))
                .and_then(|ty| self.typed.types().get(ty))
                == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
    }

    fn inline_range_carrier(
        &self,
        carrier: ExpressionId,
        destination: Destination,
        binding_state: Option<&State>,
    ) -> Option<Scope> {
        let ast = self.parsed.ast();
        let call = |id| self.typed.call(self.unit_expression(id));
        let carrier_call = call(carrier)?;
        let is_literal = |expression| {
            matches!(
                ast.expressions().get(expression).map(|node| node.payload()),
                Ok(Expression::Literal(LiteralKind::Integer(_)))
            )
        };
        let producer = if let Some(range) = carrier_call.range_construction() {
            if !is_literal(range.begin().expression()) || !is_literal(range.end().expression()) {
                return None;
            }
            range.source().expression()
        } else {
            self.inline_named_range_source(carrier)?
        };
        let inner = call(producer)?;
        if inner.aborts()
            || inner.receiver().is_some()
            || !matches!(inner.target(), UnitCallTarget::Declaration(_))
            || inner.borrow_return()?.origin() != BorrowReturnOrigin::Parameter(0)
            || !matches!(inner.arguments(), [arg] if arg.mode() == ParameterMode::Borrow && !arg.crosses_thread())
        {
            return None;
        }
        let source = self.borrowed_call_source(producer)?;
        let place = self.place(source).ok()??;
        let source_ty = self.typed.expression_type(self.unit_expression(source))?;
        let source_node = ast.expressions().get(source).ok()?;
        if !place.is_root()
            || !(self.formed_owned_locals.contains(&place.root())
                || carrier_call.range_construction().is_none()
                    && binding_state.is_some_and(|state| {
                        self.inline_range_owns_entry_parameter(
                            place.root(),
                            source_node.span(),
                            state,
                        )
                    }))
            || source_ty != inner.return_type()
            || !matches!(
                self.typed.types().get(source_ty),
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::List,
                    ..
                })
            )
            || !matches!(source_node.payload(), Expression::Name)
        {
            return None;
        }
        Some(Scope {
            carrier,
            destination,
            producer,
            loan: None,
        })
    }

    fn inline_named_range_source(&self, carrier: ExpressionId) -> Option<ExpressionId> {
        let ast = self.parsed.ast();
        let carrier_call = self.typed.call(self.unit_expression(carrier))?;
        let is_literal = |expression| {
            matches!(
                ast.expressions().get(expression).map(|node| node.payload()),
                Ok(Expression::Literal(LiteralKind::Integer(_)))
            )
        };
        let CallableResultSource::Carrier(result) = carrier_call.result_source() else {
            return None;
        };
        if result.origin() != BorrowReturnOrigin::Parameter(0)
            || carrier_call.aborts()
            || carrier_call.receiver().is_some()
            || !matches!(carrier_call.target(), UnitCallTarget::Declaration(_))
            || !self.range_call_is_proven(carrier_call)
        {
            return None;
        }
        let Expression::Call { arguments, .. } = ast.expressions().get(carrier).ok()?.payload()
        else {
            return None;
        };
        let [source, count] = arguments.as_slice() else {
            return None;
        };
        if arguments
            .iter()
            .any(|arg| arg.named_prefix.is_some() || arg.mode_marker.is_some())
            || !(is_literal(count.value) || self.inline_range_count_is_immutable_local(count.value))
            || carrier_call.arguments().len() != 2
        {
            return None;
        }
        for (index, arg) in arguments.iter().enumerate() {
            let mapping = carrier_call
                .arguments()
                .iter()
                .find(|mapping| mapping.parameter_index() == index)?;
            if mapping.argument_index() != index
                || mapping.mode() != ParameterMode::Borrow
                || mapping.crosses_thread()
                || self.typed.expression_type(self.unit_expression(arg.value))
                    != Some(mapping.parameter_type())
                || (index == 1
                    && self.typed.types().get(mapping.parameter_type())
                        != Some(&UnitTypeKind::Builtin(BuiltinType::Int)))
            {
                return None;
            }
        }
        Some(source.value)
    }

    fn inline_range_owns_entry_parameter(
        &self,
        symbol: UnitSymbolId,
        source: Span,
        state: &State,
    ) -> bool {
        self.symbol_kind(symbol) == Some(SymbolKind::ValueParameter)
            && self.bindings.get(&symbol).is_some_and(|binding| {
                binding.kind() == OwnershipBindingKind::Owned
                    && self.borrow_call_admission.get().is_some_and(|index| {
                        index.same_function(binding.declaration_span(), source)
                    })
            })
            && !state.moved.contains_key(&symbol)
            && state.immutable_capture_origin(symbol).is_none()
    }

    /// Unlike an expression evaluated during this call, reading an already formed
    /// immutable local cannot introduce an exit or interfere with the incoming loan.
    /// The caller separately verifies that this exact argument has builtin Int type.
    fn inline_range_count_is_immutable_local(&self, count: ExpressionId) -> bool {
        let Ok(node) = self.parsed.ast().expressions().get(count) else {
            return false;
        };
        matches!(node.payload(), Expression::Name)
            && self.reference_symbol(node.span()).is_some_and(|symbol| {
                self.variable_kinds.get(&symbol) == Some(&VariableKind::Val)
                    && self.formed_owned_locals.contains(&symbol)
            })
    }

    pub(super) fn inline_range_argument(&self, call: ExpressionId, argument: ExpressionId) -> bool {
        if nested_range_binding::selected(self, call, argument) {
            return true;
        }
        self.inline_range.as_ref().is_some_and(|scope| {
            scope.carrier == call && scope.producer == argument && scope.loan.is_none()
        })
    }

    pub(super) fn record_inline_range_source(
        &mut self,
        carrier: ExpressionId,
        producer: ExpressionId,
        loan_start: usize,
        flows: &mut Flows,
    ) -> Result<(), OwnershipCheckingError> {
        if nested_range_binding::handover(self, carrier, producer, loan_start, flows)? {
            return Ok(());
        }
        let Some(next) = flows.next.as_mut() else {
            return Ok(());
        };
        let call = self.unit_expression(producer);
        let carrier_call = self.unit_expression(carrier);
        let candidate = self.borrowed_call_source(producer).and_then(|arg| {
            let argument = self.unit_expression(arg);
            // The producer must publish its loan during this argument evaluation.
            // A prior or rolled-back evaluation cannot supply that witness.
            let mut rows = self.loans.get(loan_start..)?.iter().filter(|fact| {
                fact.call() == call
                    && fact.argument() == argument
                    && fact.kind() == LoanKind::Shared
            });
            let fact = rows.next()?;
            if rows.next().is_some() {
                return None;
            }
            let UnitLoanTarget::Place(place) = fact.target() else {
                return None;
            };
            let target = ActiveLoanTarget::Place(place.clone());
            let origin = fact.begin_span();
            let mut active = next.loans.iter_mut().filter(|loan| {
                loan.owner == ActiveLoanOwner::Call(call)
                    && loan.origin == origin
                    && loan.target == target
                    && loan.kind == LoanKind::Shared
                    && !loan.reserved
            });
            let loan = active.next()?;
            if active.next().is_some() {
                return None;
            }
            loan.owner = ActiveLoanOwner::Call(carrier_call);
            Some(Upstream {
                source: BorrowSourceLoan { call, argument },
                target: fact.target().clone(),
                begin: origin,
            })
        });
        if let Some(upstream) = candidate {
            if let Some(scope) = &mut self.inline_range {
                scope.loan = Some(upstream);
            }
            return Ok(());
        }
        self.emit_borrow_binding_diagnostic(
            codes::UNSUPPORTED_BORROW_FLOW,
            "inline range cannot identify its actual incoming borrow loan",
            self.parsed.ast().expressions().get(producer)?.span(),
        )
    }

    pub(super) fn inline_range_loan(&self, carrier: ExpressionId) -> Option<&Upstream> {
        let scope = self
            .inline_range
            .as_ref()
            .filter(|scope| scope.carrier == carrier)?;
        scope.loan.as_ref()
    }
}

pub(in crate::ownership_checking::compilation_unit) mod conditional_custody_tracker;
pub(super) mod nested_range_binding;
