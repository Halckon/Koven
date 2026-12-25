//! Exact shared-loan proofs for arguments lent to one selected call.
use super::*;

impl RefineInputs<'_> {
    /// Whether one live owned class root may lend its unchanged handle slot to a
    /// directly called nullable shared formal. Shape alone does not grant a loan.
    pub(in crate::ssa::refine) fn nullable_heap_place_borrow(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        symbol: UnitSymbolId,
        parameter: UnitTypeId,
    ) -> Option<UnitTypeId> {
        use lang_frontend::type_checking::{CallableResultSource, ExpressionCategory, NominalKind};

        if call.source_unit() != self.source_unit
            || argument.source_unit() != self.source_unit
            || symbol.source_unit() != self.source_unit
        {
            return None;
        }
        let UnitTypeKind::Nullable(inner) = *self.typed.types().get(parameter)? else {
            return None;
        };
        let UnitTypeKind::Nominal { declaration, .. } = self.typed.types().get(inner)? else {
            return None;
        };
        if self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .kind()
            != NominalKind::Class
            || self.concrete(self.typed.expression_type(argument)?) != Some(inner)
            || self.concrete(self.typed.symbol_type(symbol)?) != Some(inner)
        {
            return None;
        }
        // Support only the one observed, normally retired direct loan. This both
        // rejects unhandled prefix exits and bounds the per-call mapping scan to
        // the one exact operand even when the call has many candidate arguments.
        let facts = self.owned.direct_call_loan_ends();
        let index = self.drop_index?;
        let rows = index.direct_call_end_rows(UnitDropPoint::CallReturn(call), facts);
        let [row] = rows else {
            return None;
        };
        let end = &facts[*row];
        let loan = end.loan();
        if loan.argument() != argument
            || loan.call() != call
            || loan.kind() != LoanKind::Shared
            || !matches!(loan.target(), UnitLoanTarget::Place(place)
                if place.is_root() && place.root() == symbol)
            || end.preceding_drops() != 0
            || end.preceding_call_loan_ends() != 0
            || rows.len() != index.direct_call_end_count(call, facts)
        {
            return None;
        }
        let descriptor = self.typed.call(call)?;
        let call_node = self
            .parsed
            .ast()
            .expressions()
            .get(call.expression())
            .ok()?;
        let Expression::Call { arguments, .. } = call_node.payload() else {
            return None;
        };
        if loan.end_span() != call_node.span()
            || descriptor.receiver().is_some()
            || !matches!(descriptor.target(), UnitCallTarget::Declaration(_))
            || descriptor.result_source() != CallableResultSource::Owned
            || self.owned.call_may_dispatch(call) != Some(true)
            || !self.owned.call_argument_completed(argument)
        {
            return None;
        }
        let mut mappings = descriptor.arguments().iter().filter(|mapping| {
            arguments
                .get(mapping.argument_index())
                .is_some_and(|actual| actual.value == argument.expression())
        });
        let mapping = mappings.next()?;
        (mappings.next().is_none()
            && mapping.mode() == ParameterMode::Borrow
            && !mapping.crosses_thread()
            && mapping.category() == ExpressionCategory::Place
            && self.concrete(mapping.parameter_type()) == Some(parameter))
        .then_some(inner)
    }

    pub(in crate::ssa::refine) fn string_borrow_adaptation(
        &self,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let Some(UnitTypeKind::Nullable(inner)) = self.typed.types().get(parameter) else {
            return false;
        };
        matches!(
            self.typed.types().get(*inner),
            Some(UnitTypeKind::Builtin(
                lang_frontend::type_checking::BuiltinType::String
            ))
        ) && self
            .typed
            .expression_type(argument)
            .and_then(|ty| self.concrete(ty))
            == Some(*inner)
    }

    /// The selected call lends either the named root or a borrow binding's proven origin.
    pub(in crate::ssa::refine) fn string_nullable_place_borrow(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        symbol: UnitSymbolId,
        parameter: UnitTypeId,
    ) -> bool {
        self.string_borrow_adaptation(argument, parameter)
            && self.typed.expression_category(argument) == Some(ExpressionCategory::Place)
            && self.owned.loans().iter().any(|loan| {
                loan.call() == call
                    && loan.argument() == argument
                    && loan.kind() == LoanKind::Shared
                    && (matches!(loan.target(), UnitLoanTarget::Place(place)
                        if place.is_root() && place.root() == symbol)
                        || self
                            .owned
                            .borrow_results()
                            .bindings()
                            .iter()
                            .any(|binding| {
                                binding.binding() == symbol && binding.origin() == loan.target()
                            }))
            })
    }

    /// Qualifies the shared field loan and the complete temporary that the call must clean up.
    pub(in crate::ssa::refine) fn temporary_field_argument(
        &self,
        call: UnitExpressionId,
        operand: ExpressionId,
        parameter: UnitTypeId,
    ) -> Option<(ExpressionId, bool)> {
        if call.source_unit() != self.source_unit {
            return None;
        }
        let nodes = self.parsed.ast().expressions();
        let argument = UnitExpressionId::new(self.source_unit, operand);
        let mut field = operand;
        let parent = 'projection: loop {
            while let Expression::Group { expression } = nodes.get(field).ok()?.payload() {
                field = *expression;
            }
            let id = UnitExpressionId::new(self.source_unit, field);
            let projection = self.typed.aggregate_projection(id)?;
            let UnitAggregateProjectionReceiver::Expression(mut receiver) = projection.receiver()
            else {
                return None;
            };
            if projection.expression() != id
                || projection.kind() != UnitAggregateProjectionKind::Field
                || receiver.source_unit() != self.source_unit
            {
                return None;
            }
            let receiver_ty = self.concrete(self.typed.expression_type(receiver)?)?;
            let UnitTypeKind::Nominal { declaration, .. } = self.typed.types().get(receiver_ty)?
            else {
                return None;
            };
            let kind = self
                .typed
                .signatures()
                .declaration(*declaration)?
                .nominal()?
                .kind();
            if !matches!(kind, NominalKind::Class | NominalKind::ValueClass) {
                return None;
            }
            loop {
                if self.typed.expression_category(receiver) == Some(ExpressionCategory::Temporary) {
                    break 'projection receiver;
                }
                let Expression::Group { expression } =
                    nodes.get(receiver.expression()).ok()?.payload()
                else {
                    break;
                };
                receiver = UnitExpressionId::new(self.source_unit, *expression);
            }
            field = receiver.expression();
        };
        let loan = self.owned.loans().iter().find(|loan| {
            loan.call() == call && loan.argument() == argument && loan.kind() == LoanKind::Shared
        })?;
        let UnitLoanTarget::Temporary(target) = loan.target() else {
            return None;
        };
        let actual = self.concrete(self.typed.expression_type(argument)?)?;
        let copied = actual != parameter;
        if copied
            && (*target != argument
                || self.typed.copyability(actual) != Copyability::Copyable
                || !matches!(self.typed.types().get(parameter), Some(UnitTypeKind::Nullable(inner)) if *inner == actual))
        {
            return None;
        }
        if !copied && *target != parent {
            return None;
        }
        // A completed prefix still evaluates the parent. An Abort path has no drop fact.
        if self.owned.call_may_dispatch(call) == Some(false)
            && self.owned.call_argument_completed(argument)
        {
            return Some((parent.expression(), copied));
        }
        let call_span = nodes.get(call.expression()).ok()?.span();
        let operand_span = nodes.get(operand).ok()?.span();
        self.owned
            .drops()
            .iter()
            .any(|drop| {
                drop.target() == UnitDropTarget::Temporary(parent)
                    && match drop.point() {
                        UnitDropPoint::CallReturn(id) => id == call,
                        UnitDropPoint::ControlTransfer(id) => {
                            id.source_unit() == self.source_unit
                                && nodes.get(id.expression()).is_ok_and(|node| {
                                    let span = node.span();
                                    operand_span.end() <= span.start()
                                        && span.end() <= call_span.end()
                                })
                        }
                        _ => false,
                    }
            })
            .then_some((parent.expression(), copied))
    }
}
