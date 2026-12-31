//! Field replacement and owner-loan acquisition in the refined CFG (SPEC-0358): a local
//! owner is lent for the access only; a Borrow/Inout parameter or the current receiver
//! already arrives as a loan of the right kind.
use lang_frontend::{
    ast::ExpressionId, name_resolution::DeclarationId, parser::Expression, source::Span,
};

use super::super::{Builder, Lowered, container::narrowed_owner::MutationOwner};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::body::{ROp, Slot},
};

/// The owner a field access or receiver goes through.
#[derive(Clone, Copy, Debug)]
pub(in crate::ssa::refine::build) enum OwnerRef {
    /// An explicit receiver expression: a name, `this`, or a temporary.
    Expression(ExpressionId),
    /// The implicit `this` of the current member of `DeclarationId`.
    This(DeclarationId),
}

/// A loan of an owner; `scoped` loans were begun for this access and end right after it.
#[derive(Clone, Copy, Debug)]
pub(in crate::ssa::refine::build) struct OwnerLoan {
    pub(in crate::ssa::refine::build) loan: Slot,
    pub(in crate::ssa::refine::build) scoped: bool,
    /// 借的是判空后取出的载荷：归还借用后要装回原绑定。
    pub(in crate::ssa::refine::build) narrowed: Option<MutationOwner>,
    /// 归还借用后对值类字段的后续动作（SPEC-1575）。
    pub(in crate::ssa::refine::build) undo: Option<super::super::inline_place::Undo>,
}

impl Builder<'_, '_> {
    /// A loan of `owner` of at least `kind`: an exclusive loan also serves a read.
    pub(in crate::ssa::refine::build) fn owner_loan(
        &mut self,
        owner: OwnerRef,
        kind: LoanKind,
        span: Span,
    ) -> Result<OwnerLoan, LoweringError> {
        let existing = match owner {
            OwnerRef::This(declaration) => {
                if self.inputs.receiver.map(|receiver| receiver.owner) != Some(declaration) {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                }
                self.receiver
            }
            OwnerRef::Expression(mut expression) => {
                let original = expression;
                while let (Expression::Group { expression: inner }, _) = self.node(expression)? {
                    expression = inner;
                }
                let (payload, expression_span) = self.node(expression)?;
                match payload {
                    Expression::This => self.receiver,
                    Expression::Name => {
                        if let Some(view) = self.narrowed_view(expression)? {
                            if kind == LoanKind::Shared {
                                return Ok(OwnerLoan {
                                    loan: view,
                                    scoped: false,
                                    narrowed: None,
                                    undo: None,
                                });
                            }
                            let symbol = self.reference(expression_span)?;
                            let narrowed = self.mutation_owner(expression, symbol, span)?;
                            return Ok(OwnerLoan {
                                narrowed: Some(narrowed),
                                ..self.lend(narrowed.slot, kind, span)?
                            });
                        }
                        // 可复制载荷判空后按值保存，借用这份副本而不是可空包装。
                        if kind == LoanKind::Shared
                            && self
                                .inputs
                                .typed
                                .non_null_use(self.unit(expression))
                                .is_some()
                        {
                            let value = self.name(expression, expression_span)?;
                            return self.lend(value, kind, span);
                        }
                        if let Ok(symbol) = self.reference(expression_span) {
                            match self.borrowed.get(&symbol).copied() {
                                Some(loan) => Some(loan),
                                None => {
                                    let owner = *self.bindings.get(&symbol).ok_or_else(|| {
                                        error(LoweringErrorKind::MissingFact, expression_span)
                                    })?;
                                    return self.lend(owner, kind, span);
                                }
                            }
                        } else {
                            let owner = self
                                .required(expression)?
                                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                            return self.lend(owner, kind, span);
                        }
                    }
                    _ => {
                        let owner = self
                            .required(original)?
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                        return self.lend(owner, kind, span);
                    }
                }
            }
        };
        let loan = existing.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        match (self.body.slots[loan.0], kind) {
            (EntityType::Loan { kind: held, .. }, wanted)
                if held == wanted || held == LoanKind::Exclusive =>
            {
                Ok(OwnerLoan {
                    loan,
                    scoped: false,
                    narrowed: None,
                    undo: None,
                })
            }
            (EntityType::Value(_), LoanKind::Shared) => self.lend(loan, LoanKind::Shared, span),
            _ => Err(error(LoweringErrorKind::MissingFact, span)),
        }
    }

    /// Lends an owned binding's root place for one access.
    pub(in crate::ssa::refine::build) fn lend(
        &mut self,
        owner: Slot,
        kind: LoanKind,
        span: Span,
    ) -> Result<OwnerLoan, LoweringError> {
        let EntityType::Value(target) = self.body.slots[owner.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let place = self.value(ROp::RootPlace { owner }, EntityType::Place(target), span)?;
        let loan = self.value(
            ROp::BorrowBegin { place, kind },
            EntityType::Loan { kind, target },
            span,
        )?;
        Ok(OwnerLoan {
            loan,
            scoped: true,
            narrowed: None,
            undo: None,
        })
    }

    /// A shared call operand: an exclusive loan held by this function is narrowed to a
    /// call-scoped shared reborrow.
    pub(in crate::ssa::refine::build) fn shared_operand(
        &mut self,
        loan: OwnerLoan,
        span: Span,
    ) -> Result<OwnerLoan, LoweringError> {
        let EntityType::Loan { kind, target } = self.body.slots[loan.loan.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        if kind == LoanKind::Shared {
            return Ok(loan);
        }
        let reborrow = self.value(
            ROp::SharedReborrow { source: loan.loan },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        Ok(OwnerLoan {
            loan: reborrow,
            scoped: true,
            narrowed: None,
            undo: None,
        })
    }

    /// Ends a loan begun for one access.
    pub(in crate::ssa::refine::build) fn end_owner_loan(
        &mut self,
        loan: OwnerLoan,
        span: Span,
    ) -> Result<(), LoweringError> {
        if loan.scoped {
            self.push(ROp::BorrowEnd { loan: loan.loan }, Vec::new(), span)?;
        }
        if let Some(undo) = loan.undo {
            self.undo_inline(undo, span)?;
        }
        loan.narrowed
            .map_or(Ok(()), |owner| self.finish_mutation(owner, span))
    }

    pub(in crate::ssa::refine::build) fn is_field_target(&self, mut target: ExpressionId) -> bool {
        while let Ok(node) = self.inputs.parsed.ast().expressions().get(target)
            && let Expression::Group { expression } = node.payload()
        {
            target = *expression;
        }
        self.inputs
            .typed
            .aggregate_projection(self.unit(target))
            .is_some()
    }

    pub(in crate::ssa::refine::build) fn local_variable(
        &mut self,
        mut declaration: lang_frontend::ast::ItemId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        while let Ok(node) = self.inputs.parsed.ast().items().get(declaration)
            && let lang_frontend::parser::Item::Modified {
                declaration: inner, ..
            } = node.payload()
        {
            declaration = *inner;
        }
        let node = self
            .inputs
            .parsed
            .ast()
            .items()
            .get(declaration)
            .map_err(|_| error(LoweringErrorKind::MissingFact, span))?;
        let lang_frontend::parser::Item::Variable {
            kind,
            name,
            initializer,
            ..
        } = node.payload().clone()
        else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let lang_frontend::parser::NameMarker::Present(name_span) = name else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        if self
            .inputs
            .typed
            .expression_falls_through(self.unit(initializer))
            == Some(false)
        {
            if self.expression(initializer)? != Lowered::Diverged {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            return Ok(Lowered::Diverged);
        }
        if let Some(fact) = self.borrow_binding_initializer(initializer, None) {
            return self.local_borrow_binding(fact.binding(), initializer, span);
        }
        let symbol = self.declared_symbol(name_span)?;
        let declared = self
            .symbol_type(symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if crate::ssa::refine::elvis::storage_free_null_local(
            self.inputs,
            kind,
            declared,
            initializer,
        ) {
            self.storage_free_nulls.insert(symbol);
            return Ok(Lowered::Unit);
        }
        if self.is_unit(declared) {
            if self.expression(initializer)? == Lowered::Diverged {
                return Ok(Lowered::Diverged);
            }
            // Reusing the initializer slot would merge two local roots
            // when the initializer is a read of another Unit binding.
            let ty = self.ssa_type(declared, span)?;
            let binding = self.value(
                ROp::Constant(crate::ssa::model::ScalarConstant::Unit),
                EntityType::Value(ty),
                span,
            )?;
            self.bindings.insert(symbol, binding);
            if let Ok(name) = self.inputs.sources.slice(name_span)
                && !name.is_empty()
                && name != "_"
            {
                self.body
                    .debug_locals
                    .push((name.to_owned(), binding, None, name_span));
            }
            return Ok(Lowered::Unit);
        }
        let saved_expected = self.expected_nullable;
        if matches!(
            self.inputs.typed.types().get(declared),
            Some(lang_frontend::type_checking::UnitTypeKind::Nullable(_))
        ) {
            self.expected_nullable = self.ssa_type(declared, span).ok();
        } else {
            self.expected_nullable = None;
        }
        let lowered = if let Some((origin, inner)) =
            crate::ssa::refine::nullable_local_take::source(self.inputs, initializer, declared)
        {
            self.take_nullable_local_initializer(initializer, origin, inner)
                .map(Lowered::Value)
        } else {
            self.expression_for_storage(initializer, declared)
        };
        self.expected_nullable = saved_expected;
        let Lowered::Value(value) = lowered? else {
            return Ok(Lowered::Diverged);
        };
        let value = self.adapt_with_span(value, initializer, declared, span)?;
        self.deliver(initializer);
        let EntityType::Value(ty) = self.body.slots[value.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        self.owner_binding_authorization(self.unit(initializer), symbol, value, span)?;
        let counter =
            self.counter_binding_authorization(self.unit(initializer), symbol, value, span)?;
        let bridge =
            self.bridge_binding_authorization(self.unit(initializer), symbol, value, span)?;
        let suffix = self.bridge_suffix_binding(self.unit(initializer), symbol, value, span)?;
        let entry = self.bridge_entry_binding(self.unit(initializer), symbol, value, span)?;
        if (entry.is_some() && (suffix.is_some() || bridge.is_some() || counter.is_some()))
            || (suffix.is_some() && (bridge.is_some() || counter.is_some()))
            || (bridge.is_some() && counter.is_some())
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let binding = self.value(
            ROp::Alias { source: value },
            crate::ssa::model::EntityType::Value(ty),
            span,
        )?;
        self.arm_counter_alias(symbol, initializer, value, binding, true, span)?;
        self.counter_binding_emitted(counter, binding, span)?;
        self.bridge_emitted(bridge, Some(binding), span)?;
        self.bridge_suffix_emitted(suffix, Some(binding), span)?;
        self.bridge_entry_emitted(entry, binding, span)?;
        self.scoped_snapshots
            .bind(symbol, self.unit(initializer), kind, value, binding, span)?;
        self.bind_owned(symbol, binding, span)?;
        if crate::ssa::refine::elvis::initialized_int_val(self.inputs, kind, declared, initializer)
        {
            self.initialized_int_vals.insert(symbol);
        }
        self.form_loop_resource_binding(
            self.unit(initializer),
            symbol,
            name_span,
            value,
            binding,
            span,
        )?;
        if let Ok(name) = self.inputs.sources.slice(name_span)
            && !name.is_empty()
            && name != "_"
        {
            self.body
                .debug_locals
                .push((name.to_owned(), binding, None, name_span));
        }
        self.owner_binding_emitted(symbol, binding);
        #[cfg(test)]
        if self.owner_is_suffix(symbol)
            && super::super::owner_consumer_test_support::take_fault(
                super::super::owner_consumer_test_support::OwnerFault::DuplicateBind,
            )
        {
            self.owner_binding_authorization(self.unit(initializer), symbol, value, span)?;
        }
        Ok(Lowered::Unit)
    }

    pub(in crate::ssa::refine::build) fn declared_symbol(
        &self,
        name_span: Span,
    ) -> Result<lang_frontend::name_resolution::UnitSymbolId, LoweringError> {
        self.inputs
            .names
            .names()
            .source_units()
            .get(self.inputs.source_unit.index())
            .and_then(|source| {
                source.resolution().symbols().iter().find(|symbol| {
                    symbol.span() == name_span
                        && symbol.kind() == lang_frontend::name_resolution::SymbolKind::Variable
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
            })
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, name_span))
    }
}
