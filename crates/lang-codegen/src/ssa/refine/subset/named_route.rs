//! SPEC-0341 bounded caller routing triggers: owned String argument calls, owned-class
//! receiver calls, and literal String temporary calls. The complete subset precheck remains mandatory.
#[path = "named_receiver_argument.rs"]
mod receiver_argument;

use super::{Checker, RefineBody};
use lang_frontend::{
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
        UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::{Expression, Item, ParameterModeMarker, Statement, StringPart},
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode,
        UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId, UnitTypeKind,
    },
};

impl Checker<'_, '_> {
    pub(super) fn bounded_named_call(&self) -> Option<UnitExpressionId> {
        self.bounded_named_borrow_call(false)
    }

    /// Route an ordinary class argument without enrolling it in the String receipt.
    pub(super) fn bounded_named_class_call(&self) -> Option<UnitExpressionId> {
        self.bounded_named_borrow_call(true)
    }

    fn bounded_named_borrow_call(&self, class: bool) -> Option<UnitExpressionId> {
        let inputs = self.inputs;
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !self.unit(inputs.return_type)
        {
            return None;
        }
        let Item::Function {
            parameters,
            type_parameters,
            extension_receiver: None,
            ..
        } = inputs
            .parsed
            .ast()
            .items()
            .get(inputs.function_item?)
            .ok()?
            .payload()
        else {
            return None;
        };
        if !type_parameters.is_empty() || !inputs.substitutions.is_empty() {
            return None;
        }
        let [parameter] = parameters.as_slice() else {
            return None;
        };
        if !matches!(parameter.mode_marker, Some(ParameterModeMarker::Own(_))) {
            return None;
        }
        let [symbol] = inputs.parameters.as_slice() else {
            return None;
        };
        if inputs.modes.as_slice() != [ParameterMode::Value] {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let Statement::Block { elements } =
            inputs.parsed.ast().statements().get(body).ok()?.payload()
        else {
            return None;
        };
        let (first, last) = match elements.as_slice() {
            [only] => (None, *only),
            [first, last] if class => (Some(*first), *last),
            _ => return None,
        };
        let ty = self.symbol_type(*symbol)?;
        let supported_type = if class {
            self.class(ty)
                && inputs.typed.is_resource_type(ty) == Some(false)
                && matches!(inputs.typed.types().get(ty),
                    Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty()
                )
        } else {
            self.string(ty)
        };
        if !supported_type {
            return None;
        }
        let binding = match first {
            Some(_) => inputs.single_receiver_facts?.binding(inputs.owned, *symbol),
            None => inputs
                .owned
                .bindings()
                .iter()
                .find(|b| b.symbol() == *symbol),
        }?;
        if binding.kind() != OwnershipBindingKind::Owned {
            return None;
        }
        let last = self.named_borrow_statement(last, *symbol, ty)?;
        let Some(first) = first else {
            return self
                .single_named_borrow_evidence(last, *symbol, class)
                .then_some(last.0);
        };
        let first = self.named_borrow_statement(first, *symbol, ty)?;
        let first_key = inputs
            .source_plan
            .call_site(inputs.source_token, first.0)?
            .dispatch_key()?;
        let last_key = inputs
            .source_plan
            .call_site(inputs.source_token, last.0)?
            .dispatch_key()?;
        if first_key != last_key {
            return None;
        }
        let index = inputs.drop_index?;
        for ((call, argument), final_use) in [(first, false), (last, true)] {
            let loan = index.exact_call_loan(call, argument, inputs.owned.loans())?;
            if !Self::named_loan_matches(loan, *symbol) {
                return None;
            }
            let point = UnitDropPoint::CallReturn(call);
            let end_facts = inputs.owned.direct_call_loan_ends();
            let mut ends = index
                .direct_call_end_rows(point, end_facts)
                .iter()
                .filter_map(|&ordinal| end_facts.get(ordinal))
                .filter(|end| end.loan() == loan && end.point() == point);
            if !ends.next().is_some_and(|end| end.preceding_drops() == 0) || ends.next().is_some() {
                return None;
            }
            let drop_facts = inputs.owned.drops();
            let mut drops = index
                .emission_rows(point, drop_facts)
                .iter()
                .filter_map(|&ordinal| drop_facts.get(ordinal))
                .filter(|drop| drop.target() == UnitDropTarget::Named(*symbol));
            if drops.next().is_some() != final_use || drops.next().is_some() {
                return None;
            }
        }
        Some(last.0)
    }

    fn named_loan_matches(
        loan: &lang_frontend::ownership_checking::UnitLoanFact,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        loan.kind() == LoanKind::Shared
            && matches!(loan.target(),
            UnitLoanTarget::Place(place) if place.is_root() && place.root() == symbol)
    }

    fn single_named_borrow_evidence(
        &self,
        (call, argument): (UnitExpressionId, UnitExpressionId),
        symbol: lang_frontend::name_resolution::UnitSymbolId,
        exact: bool,
    ) -> bool {
        let owned = self.inputs.owned;
        let mut loans = owned
            .loans()
            .iter()
            .filter(|loan| loan.call() == call && loan.argument() == argument);
        let Some(loan) = loans.next() else {
            return false;
        };
        if loans.next().is_some() || !Self::named_loan_matches(loan, symbol) {
            return false;
        }
        let point = UnitDropPoint::CallReturn(call);
        let mut ends = owned
            .direct_call_loan_ends()
            .iter()
            .filter(|end| end.loan() == loan && end.point() == point);
        let mut drops = owned
            .drops()
            .iter()
            .filter(|drop| drop.point() == point && drop.target() == UnitDropTarget::Named(symbol));
        ends.next().is_some()
            && drops.next().is_some()
            && (!exact || ends.next().is_none() && drops.next().is_none())
    }

    fn named_borrow_statement(
        &self,
        statement: lang_frontend::ast::StatementId,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
        ty: lang_frontend::type_checking::UnitTypeId,
    ) -> Option<(UnitExpressionId, UnitExpressionId)> {
        let inputs = self.inputs;
        let Statement::Expression { expression } = inputs
            .parsed
            .ast()
            .statements()
            .get(statement)
            .ok()?
            .payload()
        else {
            return None;
        };
        let expressions = inputs.parsed.ast().expressions();
        let Expression::Call {
            callee, arguments, ..
        } = expressions.get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let source = argument.value;
        if !matches!(expressions.get(*callee).ok()?.payload(), Expression::Name)
            || !matches!(expressions.get(source).ok()?.payload(), Expression::Name)
            || self.reference(source) != Some(symbol)
        {
            return None;
        }
        let id = self.id(*expression);
        let call = inputs.typed.call(id)?;
        let [argument] = call.arguments() else {
            return None;
        };
        if !matches!(call.target(), UnitCallTarget::Declaration(_))
            || call.receiver().is_some()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || !call.instance().type_arguments().is_empty()
            || !matches!(
                self.kind(self.c(call.return_type())),
                Some(UnitTypeKind::Builtin(BuiltinType::Int | BuiltinType::Unit))
            )
            || argument.mode() != ParameterMode::Borrow
            || argument.argument_index() != 0
            || argument.parameter_index() != 0
            || argument.category() != ExpressionCategory::Place
            || argument.crosses_thread()
            || self.c(argument.parameter_type()) != ty
            || inputs.typed.expression_type(self.id(source)) != Some(ty)
        {
            return None;
        }
        let site = inputs.source_plan.call_site(inputs.source_token, id)?;
        if site.dispatch_key().is_none() || !site.delegation().is_empty() {
            return None;
        }
        Some((id, self.id(source)))
    }

    pub(super) fn bounded_receiver_route(&self) -> bool {
        self.bounded_receiver_candidate().unwrap_or(false)
    }

    fn bounded_receiver_candidate(&self) -> Option<bool> {
        let inputs = self.inputs;
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !self.unit(inputs.return_type)
        {
            return None;
        }
        let Item::Function {
            parameters,
            type_parameters,
            extension_receiver: None,
            ..
        } = inputs
            .parsed
            .ast()
            .items()
            .get(inputs.function_item?)
            .ok()?
            .payload()
        else {
            return None;
        };
        if !type_parameters.is_empty() || !inputs.substitutions.is_empty() {
            return None;
        }
        let [parameter] = parameters.as_slice() else {
            return None;
        };
        if !matches!(parameter.mode_marker, Some(ParameterModeMarker::Own(_))) {
            return None;
        }
        let [symbol] = inputs.parameters.as_slice() else {
            return None;
        };
        if inputs.modes.as_slice() != [ParameterMode::Value] {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let Statement::Block { elements } =
            inputs.parsed.ast().statements().get(body).ok()?.payload()
        else {
            return None;
        };
        let [statement] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = inputs
            .parsed
            .ast()
            .statements()
            .get(*statement)
            .ok()?
            .payload()
        else {
            return None;
        };
        let expressions = inputs.parsed.ast().expressions();
        let Expression::Call {
            callee, arguments, ..
        } = expressions.get(*expression).ok()?.payload()
        else {
            return None;
        };
        let Expression::Member {
            receiver: source,
            safe: false,
            ..
        } = expressions.get(*callee).ok()?.payload()
        else {
            return None;
        };
        if !matches!(expressions.get(*source).ok()?.payload(), Expression::Name)
            || self.reference(*source) != Some(*symbol)
        {
            return None;
        }
        let ty = self.symbol_type(*symbol)?;
        if !self.class(ty)
            || !matches!(self.kind(ty), Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty())
            || inputs.typed.is_resource_type(ty) != Some(false)
        {
            return None;
        }
        let binding = if let Some(index) = inputs.single_receiver_facts {
            index.binding(inputs.owned, *symbol)
        } else {
            inputs
                .owned
                .bindings()
                .iter()
                .find(|b| b.symbol() == *symbol)
        }?;
        if binding.kind() != OwnershipBindingKind::Owned {
            return None;
        }
        let id = self.id(*expression);
        let call = inputs.typed.call(id)?;
        let receiver = call.receiver()?;
        if !self.receiver_arguments_fit(arguments, call)?
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || !call.instance().type_arguments().is_empty()
            || !matches!(
                self.kind(self.c(call.return_type())),
                Some(UnitTypeKind::Builtin(
                    BuiltinType::Int | BuiltinType::Boolean | BuiltinType::Unit
                ))
            )
            || receiver.mode() != ParameterMode::Borrow
            || self.c(receiver.ty()) != ty
            || receiver.origin() != UnitCallReceiverOrigin::Expression(self.id(*source))
        {
            return None;
        }
        let site = inputs.source_plan.call_site(inputs.source_token, id)?;
        if site.dispatch_key().is_none() || !site.delegation().is_empty() {
            return None;
        }
        let fact = inputs.single_receiver_facts.map_or_else(
            || inputs.owned.receiver_fact(id),
            |facts| facts.receiver(inputs.owned, id),
        )?;
        let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
            return None;
        };
        if fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || fact.source() != receiver.origin()
            || fact.receiver_type() != receiver.ty()
            || fact.is_receiver_reservation()
            || fact.activation_point().is_some()
            || !place.is_root()
            || place.root() != *symbol
        {
            return None;
        }
        let point = UnitDropPoint::CallReturn(id);
        let exact_end = |end: &lang_frontend::ownership_checking::UnitReceiverCallReturnEndFact| {
            end.receiver() == fact && end.point() == point
        };
        Some(if let Some(index) = inputs.single_receiver_facts {
            index.has_end(inputs.owned, id, exact_end)
                && index.has_named_drop(inputs.owned, id, *symbol)
        } else {
            inputs
                .owned
                .receiver_call_return_ends()
                .iter()
                .any(exact_end)
                && inputs.owned.drops().iter().any(|drop| {
                    drop.point() == point && drop.target() == UnitDropTarget::Named(*symbol)
                })
        })
    }

    pub(super) fn bounded_temporary_call(&self) -> Option<UnitExpressionId> {
        let inputs = self.inputs;
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !self.unit(inputs.return_type)
        {
            return None;
        }
        let Item::Function {
            parameters,
            type_parameters,
            extension_receiver: None,
            ..
        } = inputs
            .parsed
            .ast()
            .items()
            .get(inputs.function_item?)
            .ok()?
            .payload()
        else {
            return None;
        };
        if !type_parameters.is_empty() || !inputs.substitutions.is_empty() {
            return None;
        }
        if !parameters.is_empty() || !inputs.parameters.is_empty() || !inputs.modes.is_empty() {
            return None;
        }
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let Statement::Block { elements } =
            inputs.parsed.ast().statements().get(body).ok()?.payload()
        else {
            return None;
        };
        let [statement] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = inputs
            .parsed
            .ast()
            .statements()
            .get(*statement)
            .ok()?
            .payload()
        else {
            return None;
        };
        let expressions = inputs.parsed.ast().expressions();
        let Expression::Call {
            callee, arguments, ..
        } = expressions.get(*expression).ok()?.payload()
        else {
            return None;
        };
        if arguments.is_empty()
            || !matches!(expressions.get(*callee).ok()?.payload(), Expression::Name)
        {
            return None;
        }
        let id = self.id(*expression);
        let call = inputs.typed.call(id)?;
        if call.arguments().len() != arguments.len()
            || !matches!(call.target(), UnitCallTarget::Declaration(_))
            || call.receiver().is_some()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || !call.instance().type_arguments().is_empty()
            || !matches!(
                self.kind(self.c(call.return_type())),
                Some(UnitTypeKind::Builtin(BuiltinType::Int | BuiltinType::Unit))
            )
        {
            return None;
        }
        // Parameter slots form a complete permutation; evaluation remains source ordered.
        let mut parameters = call
            .arguments()
            .iter()
            .map(|a| a.parameter_index())
            .collect::<Vec<_>>();
        parameters.sort_unstable();
        if parameters != (0..arguments.len()).collect::<Vec<_>>() {
            return None;
        }
        for (index, source) in arguments.iter().enumerate() {
            let source = source.value;
            let Expression::String { parts, .. } = expressions.get(source).ok()?.payload() else {
                return None;
            };
            let ty = inputs.typed.expression_type(self.id(source))?;
            let argument = call.arguments().get(index)?;
            if !parts.iter().all(|part| matches!(part, StringPart::Text(_)))
                || !self.string(ty)
                || argument.mode() != ParameterMode::Borrow
                || argument.argument_index() != index
                || argument.category() != ExpressionCategory::Temporary
                || argument.crosses_thread()
                || self.c(argument.parameter_type()) != ty
            {
                return None;
            }
            let source = self.id(source);
            let loans = inputs.owned.loans();
            let fact = match inputs.drop_index {
                Some(index) => index.exact_call_loan(id, source, loans)?,
                None => {
                    let mut facts = loans
                        .iter()
                        .filter(|f| f.call() == id && f.argument() == source);
                    let fact = facts.next()?;
                    if facts.next().is_some() {
                        return None;
                    }
                    fact
                }
            };
            if fact.kind() != LoanKind::Shared
                || fact.target() != &UnitLoanTarget::Temporary(source)
            {
                return None;
            }
            let point = UnitDropPoint::CallReturn(id);
            let ends = inputs.owned.direct_call_loan_ends();
            let drops = inputs.owned.drops();
            let end_matches =
                |end: &lang_frontend::ownership_checking::UnitDirectCallLoanEndFact| {
                    end.loan() == fact && end.point() == point
                };
            let drop_matches = |drop: &lang_frontend::ownership_checking::UnitDropFact| {
                drop.point() == point && drop.target() == UnitDropTarget::Temporary(source)
            };
            let proof = match inputs.drop_index {
                Some(index) => {
                    index
                        .direct_call_end_rows(point, ends)
                        .iter()
                        .filter_map(|&ordinal| ends.get(ordinal))
                        .any(end_matches)
                        && index
                            .emission_rows(point, drops)
                            .iter()
                            .filter_map(|&ordinal| drops.get(ordinal))
                            .any(drop_matches)
                }
                None => ends.iter().any(end_matches) && drops.iter().any(drop_matches),
            };
            if !proof {
                return None;
            }
        }
        let site = inputs.source_plan.call_site(inputs.source_token, id)?;
        if site.dispatch_key().is_none() || !site.delegation().is_empty() {
            return None;
        }
        Some(id)
    }
}

pub(in crate::ssa::refine) fn bounded_named_call(
    inputs: &super::RefineInputs<'_>,
) -> Option<UnitExpressionId> {
    super::query_checker(inputs).bounded_named_call()
}

pub(in crate::ssa::refine) fn bounded_temporary_call(
    inputs: &super::RefineInputs<'_>,
) -> Option<UnitExpressionId> {
    super::query_checker(inputs).bounded_temporary_call()
}

mod when;
