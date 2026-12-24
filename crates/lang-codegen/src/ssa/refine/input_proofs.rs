//! Source-qualified ownership and type proofs consumed by Refine lowering.
use super::*;
mod argument_borrow;
mod shared_map_when;

impl RefineInputs<'_> {
    /// L1 root nullable Int key, not arbitrary nullable or a Range payload.
    pub(super) fn is_nullable_int_map_when_key(&self, key: UnitTypeId) -> bool {
        self.concrete(key).is_some_and(|concrete| {
            matches!(self.typed.types().get(concrete),
            Some(UnitTypeKind::Nullable(inner))
                if self.typed.types().get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Int)))
        })
    }

    /// Revalidate the checked Map selector against its actual `when` site.
    pub(super) fn map_when_selector(
        &self,
        (control, entry, alternative): (
            lang_frontend::type_checking::UnitExpressionId,
            usize,
            usize,
        ),
        subject: lang_frontend::ast::ExpressionId,
        condition: &lang_frontend::parser::WhenCondition,
    ) -> Option<lang_frontend::type_checking::UnitMapWhenMembershipDescriptor> {
        use lang_frontend::{
            parser::WhenCondition,
            type_checking::{
                Copyability, IntrinsicTypeConstructor, UnitExpressionId, UnitTypeKind,
            },
        };
        let WhenCondition::Contains {
            expression,
            negated,
            ..
        } = condition
        else {
            return None;
        };
        let fact = *self
            .typed
            .map_when_membership(control, entry, alternative)?;
        let subject = UnitExpressionId::new(self.source_unit, subject);
        let receiver = UnitExpressionId::new(self.source_unit, *expression);
        if control.source_unit() != self.source_unit
            || fact.control() != control
            || fact.entry() != entry
            || fact.alternative() != alternative
            || fact.subject() != subject
            || fact.receiver() != receiver
            || fact.negated() != *negated
        {
            return None;
        }
        let key = self.concrete(fact.key_type())?;
        let map = self.concrete(fact.map_type())?;
        let UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap,
            arguments,
        } = self.typed.types().get(map)?
        else {
            return None;
        };
        let [expected_key, _] = arguments.as_slice() else {
            return None;
        };
        (*expected_key == key
            && (!matches!(self.typed.types().get(key)?, UnitTypeKind::Nullable(_))
                || self.is_nullable_int_map_when_key(key))
            && (self.typed.copyability(key) == Copyability::Copyable
                || self.shared_map_when_formals(fact, key, map))
            && self.typed.signatures().satisfies_hashable_bound(key)
            && self
                .typed
                .expression_type(subject)
                .and_then(|ty| self.concrete(ty))
                == Some(key)
            && self
                .typed
                .expression_type(receiver)
                .and_then(|ty| self.concrete(ty))
                == Some(map))
        .then_some(fact)
    }

    /// Only frontend-published exits of a single statement, independent of
    /// the subset's additional reachability checks for composite controls.
    pub(super) fn statement_falls_through(
        &self,
        statement: lang_frontend::ast::StatementId,
    ) -> Option<bool> {
        use lang_frontend::{
            parser::{Item, Statement},
            type_checking::UnitStatementId,
        };
        let ast = self.parsed.ast();
        let expression = match ast.statements().get(statement).ok()?.payload() {
            Statement::Loop { .. } | Statement::While { .. } => {
                return self
                    .typed
                    .loop_falls_through(UnitStatementId::new(self.source_unit, statement));
            }
            Statement::LocalVariable { declaration } => {
                let Item::Variable { initializer, .. } =
                    ast.items().get(*declaration).ok()?.payload()
                else {
                    return None;
                };
                *initializer
            }
            Statement::Expression { expression } => *expression,
            _ => return None,
        };
        self.typed
            .expression_falls_through(UnitExpressionId::new(self.source_unit, expression))
    }

    /// No element place or result temporary exists when evaluation stops in the index.
    pub(super) fn index_diverges(
        &self,
        place: lang_frontend::type_checking::UnitElementPlaceDescriptor,
    ) -> bool {
        self.typed.expression_falls_through(place.index()) == Some(false)
            && self.typed.expression_falls_through(place.expression()) == Some(false)
    }

    pub(super) fn exact_indexed_borrow_producer(
        &self,
        value: lang_frontend::type_checking::UnitExpressionId,
    ) -> Option<&lang_frontend::ownership_checking::IndexedBorrowPreparation> {
        use lang_frontend::type_checking::{ParameterMode, UnitCallableTarget};
        let prepared = self.indexed_borrow_preparation?;
        let formal = self.borrow_return?;
        let (_, _, leaf) = prepared.ordered_projection();
        (prepared.matches_analysis(self.typed)
            && prepared.producer().source_unit() == self.source_unit
            && self.function_item == Some(prepared.producer().item())
            && self.source_plan.source(self.source_token)?.target()
                == UnitCallableTarget::Declaration(prepared.callee())
            && self.parameters.get(formal) == Some(&prepared.root())
            && self.modes.get(formal) == Some(&ParameterMode::Borrow)
            && leaf.expression() == value
            && leaf.ty() == self.return_type
            && self.receiver.is_none()
            && self.substitutions.is_empty())
        .then_some(prepared)
    }

    // The refused Unit publishes no ordinary binding or cleanup facts. Use
    // only the isolated transaction verified for this exact registered body.
    pub(in crate::ssa) fn exact_indexed_borrow_caller(
        &self,
    ) -> Option<&lang_frontend::ownership_checking::IndexedBorrowPreparation> {
        let prepared = self.indexed_borrow_preparation?;
        let caller = prepared.caller();
        if !prepared.matches_analysis(self.typed)
            || caller.source_unit() != self.source_unit
            || self.function_item != Some(caller.item())
            || self.receiver.is_some()
            || !self.substitutions.is_empty()
            || !self.owned.borrow_results().bindings().is_empty()
            || !self.owned.borrow_results().ends().is_empty()
        {
            return None;
        }
        self.source_plan.checked_registered_direct_source(
            prepared.caller_declaration(),
            self.source_token,
            prepared.checked_call(),
            prepared.callee(),
        )?;
        Some(prepared)
    }

    pub(super) fn indexed_copy_field(
        &self,
        member: lang_frontend::type_checking::UnitExpressionId,
    ) -> Option<(
        UnitSymbolId,
        lang_frontend::type_checking::UnitAggregateProjectionDescriptor,
        lang_frontend::type_checking::UnitElementPlaceDescriptor,
        Option<lang_frontend::type_checking::UnitAggregateProjectionDescriptor>,
    )> {
        use lang_frontend::type_checking::ParameterMode;
        let owner = self.owned.indexed_copy_field_owner(member)?;
        if member.source_unit() != self.source_unit
            || owner.source_unit() != self.source_unit
            || self.receiver.is_some()
            || !self.substitutions.is_empty()
            || !self
                .parameters
                .iter()
                .zip(&self.modes)
                .any(|(&formal, mode)| formal == owner && *mode == ParameterMode::Value)
        {
            return None;
        }
        let (address, intermediate, field) = self.typed.bounded_indexed_copy_field_path(member)?;
        Some((owner, field, address, intermediate))
    }

    pub(super) fn synchronous_borrow_use(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
    ) -> Option<&drop_index::SynchronousBorrowUse> {
        let facts = self.owned.borrow_results().call_uses();
        if let Some(index) = self.drop_index {
            index.synchronous_borrow_use(facts, (call, argument))
        } else {
            facts
                .iter()
                .find(|fact| fact.call() == call && fact.argument() == argument)
        }
    }

    /// The environment slot identity of this body's receiver (SPEC-1361): the classifier's
    /// declaration symbol, which no value capture can use.
    pub(super) fn is_receiver_capture(&self, symbol: UnitSymbolId) -> bool {
        self.receiver.is_some_and(|receiver| {
            self.names.names().declaration_symbol(receiver.owner) == Some(symbol)
        })
    }

    /// A capture's origin span may be the nested reference that caused it
    /// to be captured. The owning closure, not the nested thunk, drops it.
    pub(super) fn is_enclosing_capture_drop(&self, target: UnitDropTarget) -> bool {
        matches!(
            (&self.body, target),
            (RefineBody::Lambda(thunk), UnitDropTarget::Captured { closure, .. })
                if thunk.enclosing == Some(closure)
        )
    }

    pub(super) fn is_nullable_string(&self, ty: UnitTypeId) -> bool {
        crate::ssa::lowering_support::is_nullable_string(self.typed, ty)
    }

    /// A bottom right operand can exit after the nullable left operand has completed.
    pub(super) fn is_nullable_string_equality(&self, left: UnitTypeId, right: UnitTypeId) -> bool {
        if crate::ssa::lowering_support::nullable_string_presence_on_left(self.typed, left, right)
            .is_some()
        {
            return true;
        }
        let types = self.typed.types();
        let left_nullable = self.is_nullable_string(left);
        let right_nullable = self.is_nullable_string(right);
        if left_nullable {
            right_nullable
                || matches!(
                    types.get(right),
                    Some(UnitTypeKind::Builtin(
                        BuiltinType::String | BuiltinType::Nothing
                    ))
                )
        } else {
            right_nullable
                && matches!(
                    types.get(left),
                    Some(UnitTypeKind::Builtin(BuiltinType::String))
                )
        }
    }

    /// A negated, direct Rc null comparison; logical combinations keep their own edge rules.
    pub(super) fn negated_rc_null_test(
        &self,
        mut expression: ExpressionId,
    ) -> Option<(UnitSymbolId, bool)> {
        use lang_frontend::{parser::PrefixOperator, type_checking::IntrinsicTypeConstructor};

        let mut negated = false;
        let mut saw_not = false;
        loop {
            match self
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .ok()?
                .payload()
            {
                Expression::Group { expression: inner } => expression = *inner,
                Expression::Prefix {
                    operator: PrefixOperator::Not,
                    operand,
                    ..
                } => {
                    expression = *operand;
                    saw_not = true;
                    negated = !negated;
                }
                _ => break,
            }
        }
        if !saw_not {
            return None;
        }
        let fact = self
            .typed
            .null_comparison(UnitExpressionId::new(self.source_unit, expression))?;
        let UnitTypeKind::Nullable(inner) = self
            .typed
            .types()
            .get(self.concrete(fact.nullable_type())?)?
        else {
            return None;
        };
        matches!(
            self.typed.types().get(*inner),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Rc,
                ..
            })
        )
        .then_some((fact.symbol(), fact.non_null_when_true() ^ negated))
    }

    pub(super) fn string_entry_source(&self) -> Option<UnitSymbolId> {
        let index = self.borrow_return?;
        let source = *self.parameters.get(index)?;
        (self.modes.get(index) == Some(&ParameterMode::Borrow)
            && self.carrier_return.is_none()
            && matches!(
                self.typed.types().get(self.return_type),
                Some(UnitTypeKind::Builtin(BuiltinType::String))
            )
            && self
                .typed
                .symbol_type(source)
                .and_then(|ty| self.concrete(ty))
                == Some(self.return_type))
        .then_some(source)
    }

    pub(super) fn abandoned_borrow_result_call(&self, id: UnitExpressionId) -> bool {
        // Only lower the call prefix when both frontend phases and dispatch planning
        // agree that execution never reaches the callee.
        id.source_unit() == self.source_unit
            && self.carrier_return.is_none()
            && (self.borrow_return.is_none() || self.string_entry_source().is_some())
            && self.typed.expression_falls_through(id) == Some(false)
            && self.owned.call_may_dispatch(id) == Some(false)
            && self.typed.call(id).is_some_and(|descriptor| {
                descriptor.borrow_return().is_some()
                    && descriptor.receiver().is_none()
                    && matches!(
                        descriptor.target(),
                        UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                    )
            })
            && self
                .source_plan
                .call_site(self.source_token, id)
                .is_some_and(|site| site.dispatch_key().is_none())
    }

    /// The lexical span of this function or lambda thunk.
    pub(in crate::ssa) fn scope_span(&self) -> Option<Span> {
        match self.function_item {
            Some(item) => self
                .parsed
                .ast()
                .items()
                .get(item)
                .ok()
                .map(|node| node.span()),
            None => Some(self.span),
        }
    }

    /// The concrete identity of a type read from the (template) typed facts; the identity
    /// itself for a non-generic function.
    pub(in crate::ssa) fn concrete(&self, ty: UnitTypeId) -> Option<UnitTypeId> {
        crate::ssa::unit_plan::resolve_concrete_type(
            self.typed,
            ty,
            self.substitutions,
            self.static_self,
            self.span,
        )
        .ok()
    }

    // Only a checked shared formal's existing nullable class slot can
    // contribute this view. Owned, Inout and lexical-loan roots stay separate.
    pub(super) fn borrowed_nullable_class_inner(&self, symbol: UnitSymbolId) -> Option<UnitTypeId> {
        use lang_frontend::{ownership_checking::OwnershipBindingKind, type_checking::NominalKind};
        if !self
            .parameters
            .iter()
            .zip(&self.modes)
            .any(|(formal, mode)| *formal == symbol && *mode == ParameterMode::Borrow)
            || self.owned.binding_kind(symbol) != Some(OwnershipBindingKind::Shared)
        {
            return None;
        }
        let nullable = self.concrete(self.typed.symbol_type(symbol)?)?;
        let UnitTypeKind::Nullable(inner) = *self.typed.types().get(nullable)? else {
            return None;
        };
        let UnitTypeKind::Nominal { declaration, .. } = self.typed.types().get(inner)? else {
            return None;
        };
        let nominal = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        (nominal.kind() == NominalKind::Class).then_some(inner)
    }

    /// 共享借用形参判空后可直接借出的内联载荷：顺序容器、MoveOnly 值类与枚举。
    pub(super) fn borrowed_nullable_inline_inner(
        &self,
        symbol: UnitSymbolId,
    ) -> Option<UnitTypeId> {
        use lang_frontend::{
            ownership_checking::OwnershipBindingKind,
            type_checking::{IntrinsicTypeConstructor, NominalKind},
        };
        if !self
            .parameters
            .iter()
            .zip(&self.modes)
            .any(|(formal, mode)| *formal == symbol && *mode == ParameterMode::Borrow)
            || self.owned.binding_kind(symbol) != Some(OwnershipBindingKind::Shared)
        {
            return None;
        }
        let nullable = self.concrete(self.typed.symbol_type(symbol)?)?;
        let UnitTypeKind::Nullable(inner) = *self.typed.types().get(nullable)? else {
            return None;
        };
        let inline = match self.typed.types().get(inner)? {
            UnitTypeKind::Intrinsic { constructor, .. } => matches!(
                constructor,
                IntrinsicTypeConstructor::Array
                    | IntrinsicTypeConstructor::List
                    | IntrinsicTypeConstructor::MutableList
                    | IntrinsicTypeConstructor::Map
                    | IntrinsicTypeConstructor::MutableMap
            ),
            UnitTypeKind::Nominal { declaration, .. } => matches!(
                self.typed
                    .signatures()
                    .declaration(*declaration)?
                    .nominal()?
                    .kind(),
                NominalKind::ValueClass | NominalKind::EnumClass
            ),
            _ => false,
        };
        inline.then_some(inner)
    }

    /// Recognize the separately checked lexical loan of a same-source,
    /// immutable recursive class field. This is not an incoming nullable formal.
    pub(super) fn lexical_recursive_null_test(
        &self,
        condition: UnitExpressionId,
        symbol: UnitSymbolId,
        inner: UnitTypeId,
    ) -> bool {
        use lang_frontend::{
            ownership_checking::{
                BorrowBindingStorage, OwnershipBindingKind, UnitDropPoint, UnitLoanTarget,
            },
            parser::{Expression, Item, NameMarker, Statement, VariableKind},
            type_checking::{Copyability, NominalKind, UnitAggregateProjectionReceiver},
        };

        let verify = || -> Option<()> {
            let comparison = self.typed.null_comparison(condition)?;
            if condition.source_unit() != self.source_unit
                || comparison.symbol() != symbol
                || !comparison.non_null_when_true()
                || self.parameters.contains(&symbol)
            {
                return None;
            }

            let bindings = self.owned.borrow_results().bindings();
            let row = bindings
                .binary_search_by_key(&symbol, |binding| binding.binding())
                .ok()?;
            let binding = &bindings[row];
            let initializer = binding.initializer();
            if binding.storage() != BorrowBindingStorage::BorrowedStorage
                || binding.source_loan().is_some()
                || binding.parent().is_some()
                || initializer.source_unit() != self.source_unit
            {
                return None;
            }
            let UnitLoanTarget::Place(place) = binding.origin() else {
                return None;
            };
            let [field] = place.as_field_path()? else {
                return None;
            };
            let root = place.root();
            if field.source_unit() != self.source_unit
                || self.owned.binding_kind(root) != Some(OwnershipBindingKind::Shared)
                || !self
                    .parameters
                    .iter()
                    .zip(&self.modes)
                    .any(|(name, mode)| *name == root && *mode == ParameterMode::Borrow)
                || self.concrete(self.typed.symbol_type(root)?)? != inner
            {
                return None;
            }

            let projection = self.typed.aggregate_projection(initializer)?;
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                return None;
            };
            let nullable = self.concrete(comparison.nullable_type())?;
            let ast = self.parsed.ast();
            if receiver.source_unit() != self.source_unit
                || projection.field() != *field
                || self.concrete(projection.ty())? != nullable
                || self.concrete(self.typed.symbol_type(symbol)?)? != nullable
            {
                return None;
            }
            let receiver = ast.expressions().get(receiver.expression()).ok()?;
            if !matches!(receiver.payload(), Expression::Name)
                || self
                    .references
                    .get(&(receiver.span().start(), receiver.span().end()))
                    != Some(&root)
            {
                return None;
            }

            let UnitTypeKind::Nominal {
                declaration,
                arguments,
            } = self.typed.types().get(inner)?
            else {
                return None;
            };
            let nominal = self
                .typed
                .signatures()
                .declaration(*declaration)?
                .nominal()?;
            if !arguments.is_empty() || nominal.kind() != NominalKind::Class {
                return None;
            }
            let field_span = nominal
                .fields()
                .iter()
                .find(|row| row.symbol() == *field)?
                .span();
            if !ast.items().iter().any(|(_, item)| {
                matches!(item.payload(), Item::Classifier(node) if
                    node.primary_constructor.as_ref().is_some_and(|constructor|
                        constructor.fields.iter().any(|field|
                            field.kind == VariableKind::Val && field.name == NameMarker::Present(field_span))))
            }) {
                return None;
            }
            // This first slice uses a direct if guard only, not a short-circuit
            // cover or loop proof. The narrowed read also needs a typed use at
            // its own expression; a nearby source span is not a loan identity.
            let statement_expression =
                |statement| match ast.statements().get(statement).ok()?.payload() {
                    Statement::Expression { expression } => Some(*expression),
                    _ => None,
                };
            let RefineBody::Block(body) = &self.body else {
                return None;
            };
            let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
                return None;
            };
            let [binding_statement, if_statement, fallback_statement] = elements.as_slice() else {
                return None;
            };
            // Explicit lexical borrow bindings are published in borrow_results,
            // not in the table of formal and iterator binding modes.
            let Statement::LocalVariable { declaration } =
                ast.statements().get(*binding_statement).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::BorrowVal(marker),
                initializer: declared_initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            if *marker != binding.marker_span() || *declared_initializer != initializer.expression()
            {
                return None;
            }
            let branch = statement_expression(*if_statement)?;
            let Expression::If {
                condition: guard,
                then_branch,
                else_branch: None,
                ..
            } = ast.expressions().get(branch).ok()?.payload()
            else {
                return None;
            };
            if *guard != condition.expression() {
                return None;
            }
            let Statement::ControlBody { elements } =
                ast.statements().get(*then_branch).ok()?.payload()
            else {
                return None;
            };
            let [true_stmt] = elements.as_slice() else {
                return None;
            };
            let true_return = statement_expression(*true_stmt)?;
            let fallback = statement_expression(*fallback_statement)?;
            let end_at = |expression| {
                let point = UnitDropPoint::ControlTransfer(UnitExpressionId::new(
                    self.source_unit,
                    expression,
                ));
                self.owned
                    .borrow_results()
                    .ends()
                    .iter()
                    .any(|end| end.binding() == symbol && end.point() == point)
            };
            let Expression::Return {
                value: Some(value), ..
            } = ast.expressions().get(true_return).ok()?.payload()
            else {
                return None;
            };
            let Expression::Return { value: Some(_), .. } =
                ast.expressions().get(fallback).ok()?.payload()
            else {
                return None;
            };
            let access = self
                .typed
                .aggregate_projection(UnitExpressionId::new(self.source_unit, *value))?;
            let UnitAggregateProjectionReceiver::Expression(access_receiver) = access.receiver()
            else {
                return None;
            };
            let proof = self.typed.non_null_use(access_receiver)?;
            (proof.symbol() == symbol
                && self.concrete(proof.narrowed_type())? == inner
                && self.typed.copyability(self.concrete(access.ty())?) == Copyability::Copyable
                && end_at(true_return)
                && end_at(fallback))
            .then_some(())
        };
        verify().is_some()
    }

    /// A source-qualified use already narrowed by frontend flow after this control.
    pub(super) fn borrowed_narrowing_used_after(
        &self,
        symbol: UnitSymbolId,
        control: Span,
    ) -> bool {
        let class = self
            .borrowed_nullable_class_inner(symbol)
            .or_else(|| self.borrowed_nullable_inline_inner(symbol))
            .and_then(|inner| self.typed.types().get(inner));
        self.narrowing_used_after(symbol, control, |kind| {
            class == Some(kind)
                || matches!(
                    kind,
                    UnitTypeKind::Builtin(BuiltinType::String)
                        | UnitTypeKind::Intrinsic {
                            constructor: lang_frontend::type_checking::IntrinsicTypeConstructor::Rc,
                            ..
                        }
                )
        })
    }

    /// String or Rc narrowing (plus a borrowed nullable class formal) used after this control.
    pub(super) fn nullable_handle_narrowing_used_after(
        &self,
        symbol: UnitSymbolId,
        control: Span,
    ) -> bool {
        self.borrowed_narrowing_used_after(symbol, control)
    }

    /// 自有局部或 `own` 形参的非空证明在此控制之后仍被读取；载荷类型不限。
    pub(super) fn owned_narrowing_used_after(&self, symbol: UnitSymbolId, control: Span) -> bool {
        self.narrowing_used_after(symbol, control, |_| true)
    }

    pub(super) fn narrowing_used_after(
        &self,
        symbol: UnitSymbolId,
        control: Span,
        accepts: impl Fn(&UnitTypeKind) -> bool,
    ) -> bool {
        self.typed.non_null_uses().iter().any(|fact| {
            let use_id = fact.expression();
            fact.symbol() == symbol
                && use_id.source_unit() == self.source_unit
                && self
                    .concrete(fact.narrowed_type())
                    .and_then(|inner| self.typed.types().get(inner))
                    .is_some_and(&accepts)
                && self
                    .parsed
                    .ast()
                    .expressions()
                    .get(use_id.expression())
                    .is_ok_and(|use_node| use_node.span().start() >= control.end())
        })
    }

    /// The active proof may be consumed only for the frontend's exact whole-root move.
    pub(super) fn narrowed_owner_delivery(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> Option<UnitSymbolId> {
        use lang_frontend::ownership_checking::{
            UnitCallArgumentOwnershipKind, UnitValueDeliveryKind,
        };

        if call.source_unit() != self.source_unit
            || argument.source_unit() != self.source_unit
            || self.typed.copyability(parameter) != Copyability::MoveOnly
            || self.typed.nullable_when_use(argument).is_some()
        {
            return None;
        }
        let expressions = self.parsed.ast().expressions();
        let span = expressions.get(argument.expression()).ok()?.span();
        let root =
            crate::ssa::borrow_result_support::ungroup(self.parsed, argument.expression(), span)
                .ok()?;
        let node = expressions.get(root).ok()?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let symbol = *self
            .references
            .get(&(node.span().start(), node.span().end()))?;
        let proof = self
            .typed
            .non_null_use(UnitExpressionId::new(self.source_unit, root))?;
        if proof.symbol() != symbol
            || self.concrete(proof.narrowed_type()) != Some(parameter)
            || self.typed.symbol_type(symbol) != Some(proof.declared_type())
            || self
                .concrete(proof.declared_type())
                .and_then(|ty| self.typed.types().get(ty))
                != Some(&UnitTypeKind::Nullable(parameter))
        {
            return None;
        }
        let mut contracts = self
            .owned
            .call_argument_contracts_for(call)
            .filter(|contract| contract.argument() == argument);
        let contract = contracts.next()?;
        if contracts.next().is_some()
            || contract.kind() != UnitCallArgumentOwnershipKind::Value
            || contract.category() != ExpressionCategory::Place
            || self.concrete(contract.parameter_type()) != Some(parameter)
            || contract.crosses_thread()
        {
            return None;
        }
        let mut deliveries = self
            .owned
            .value_deliveries()
            .iter()
            .filter(|delivery| delivery.call() == call && delivery.argument() == argument);
        let delivery = deliveries.next()?;
        (deliveries.next().is_none()
            && delivery.kind() == UnitValueDeliveryKind::Move
            && delivery.span() == span
            && delivery.parameter_span() == contract.parameter_span()
            && delivery
                .place()
                .is_some_and(|place| place.is_root() && place.root() == symbol))
        .then_some(symbol)
    }
}
