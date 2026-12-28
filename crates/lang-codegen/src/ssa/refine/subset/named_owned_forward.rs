//! Exact caller admission for forwarding independent concrete owners.
use super::{Checker, RefineBody};
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{OwnershipBindingKind, UnitDropPoint, UnitValueDeliveryKind},
    parser::{Expression, Statement},
    type_checking::{
        CallableResultSource, ExpressionCategory, ParameterMode, UnitCallTarget,
        UnitCallableTarget, UnitExpressionId,
    },
};
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct NamedPrefixOperand {
    lexical: usize,
    formal: usize,
    root: UnitSymbolId,
}

// This proof only applies to the two/three authored prefix neighbors.
// Row storage order is irrelevant; lexical and formal identities are not.
fn exact_literal_prefix_arity(owners: usize, statements: usize) -> bool {
    matches!(owners, 2 | 3) && statements == 2
}

fn exact_named_prefix_operands(roots: &[UnitSymbolId], rows: &[NamedPrefixOperand]) -> bool {
    let expected: &[usize] = match roots.len() {
        2 => &[1, 0],
        3 => &[2, 0, 1],
        _ => return false,
    };
    if rows.len() != expected.len()
        || roots
            .iter()
            .enumerate()
            .any(|(i, root)| roots[..i].contains(root))
    {
        return false;
    }
    let mut seen = [false; 3];
    rows.iter().all(|row| {
        let Some(slot) = seen.get_mut(row.lexical) else {
            return false;
        };
        if std::mem::replace(slot, true) {
            return false;
        }
        expected.get(row.lexical) == Some(&row.formal) && roots.get(row.formal) == Some(&row.root)
    })
}

#[cfg(test)]
mod prefix_tests;

impl Checker<'_, '_> {
    /// Deliver independent concrete class owners to a synchronous direct
    /// call. Authenticate lexical operand identities and formal ABI positions
    /// independently; the ordinary builder performs both phases.
    pub(super) fn closed_named_class_moves(&self) -> Option<UnitExpressionId> {
        use lang_frontend::{
            ownership_checking::UnitCallArgumentOwnershipKind,
            type_checking::{UnitItemId, UnitStatementId},
        };
        let inputs = self.inputs;
        let receivers_absent = inputs.receiver.is_none() && inputs.static_self.is_none();
        let count = inputs.parameters.len();
        if count < 2
            || !receivers_absent
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.modes.len() != count
            || inputs
                .modes
                .iter()
                .any(|mode| *mode != ParameterMode::Value)
            || !self.unit(inputs.return_type)
        {
            return None;
        }
        let mut roots = HashMap::with_capacity(count);
        for &root in &inputs.parameters {
            let ty = self.symbol_type(root)?;
            if inputs.owned.binding_kind(root) != Some(OwnershipBindingKind::Owned)
                || !self.closed_nonresource_class(ty)
                || roots.insert(root, ty).is_some()
            {
                return None;
            }
        }
        let item = inputs.function_item?;
        let RefineBody::Block(body) = inputs.body else {
            return None;
        };
        let ast = inputs.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let (statement, literal_prefix) = match elements.as_slice() {
            [statement] => (statement, false),
            [prefix, statement]
                if exact_literal_prefix_arity(count, elements.len())
                    && self.ordinary_r05_caller()
                    && self.closed_literal_output(*prefix).is_some() =>
            {
                (statement, true)
            }
            _ => return None,
        };
        let Statement::Expression { expression } = ast.statements().get(*statement).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        ) || !type_arguments.is_empty()
            || arguments.len() != count
        {
            return None;
        }

        let call = self.id(*expression);
        let descriptor = inputs.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = descriptor.target() else {
            return None;
        };
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let dispatch = site.dispatch_key()?;
        if descriptor.receiver().is_some()
            || descriptor.aborts()
            || descriptor.result_source() != CallableResultSource::Owned
            || !self.unit(self.c(descriptor.return_type()))
            || !descriptor.instance().type_arguments().is_empty()
            || !site.delegation().is_empty()
            || dispatch.is_specialized()
            || dispatch.target() != UnitCallableTarget::Declaration(target)
            || !inputs.function_ids.contains_key(dispatch)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || inputs.typed.expression_falls_through(call) != Some(true)
            || descriptor.arguments().len() != count
        {
            return None;
        }
        let index = inputs.drop_index?;
        // Only the observed two/three explicit named-argument permutations
        // are admitted with an output prefix. The existing no-prefix family
        // retains its unchanged general bijection.
        if literal_prefix {
            self.actual_r05_target(call)?;
            let rows = descriptor
                .arguments()
                .iter()
                .map(|row| {
                    let arg = arguments.get(row.argument_index())?;
                    Some(NamedPrefixOperand {
                        lexical: row.argument_index(),
                        formal: row.parameter_index(),
                        root: self.reference(arg.value)?,
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            if !exact_named_prefix_operands(&inputs.parameters, &rows)
                || arguments.iter().any(|arg| arg.named_prefix.is_none())
                || !self.quiet_r05_points(&[call], &[*statement, body], None)
            {
                return None;
            }
            let entry = UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item));
            if index
                .first_conditional_emission(entry, inputs.owned.conditional_receiver_drops())
                .is_some()
                || !index
                    .binding_end_rows(entry, inputs.owned.borrow_results().ends())
                    .is_empty()
            {
                return None;
            }
        }
        let deliveries = inputs.owned.value_deliveries();
        let delivery_rows = index.value_delivery_rows(call, deliveries);
        let contracts = inputs.owned.call_argument_contracts();
        let contract_rows = index.argument_contract_rows(call, contracts);
        if delivery_rows.len() != count || contract_rows.len() != count {
            return None;
        }
        // Normalize each authoritative inventory once per call. Lookups
        // below consume unique identities, without rescanning by operand.
        let mut by_delivery = HashMap::with_capacity(count);
        for &row in delivery_rows {
            let fact = deliveries.get(row)?;
            if fact.call() != call || by_delivery.insert(fact.argument(), fact).is_some() {
                return None;
            }
        }
        let mut by_contract = HashMap::with_capacity(count);
        for &row in contract_rows {
            let fact = contracts.get(row)?;
            if fact.call() != call || by_contract.insert(fact.argument(), fact).is_some() {
                return None;
            }
        }
        let ends = inputs.owned.direct_call_loan_ends();
        let clean = |point| {
            index.emission_rows(point, inputs.owned.drops()).is_empty()
                && index.direct_call_end_rows(point, ends).is_empty()
        };
        let mut lexical = vec![false; count];
        let mut formal = vec![false; count];
        for mapping in descriptor.arguments() {
            // Requiring count rows and a unique in-bounds index on both axes
            // proves the lexical→formal relation is a bijection.
            if std::mem::replace(lexical.get_mut(mapping.argument_index())?, true)
                || std::mem::replace(formal.get_mut(mapping.parameter_index())?, true)
            {
                return None;
            }
            let operand = arguments.get(mapping.argument_index())?;
            let id = self.id(operand.value);
            let root = self.reference(operand.value)?;
            let ty = roots.remove(&root)?;
            if !matches!(
                ast.expressions().get(operand.value).ok()?.payload(),
                Expression::Name
            ) || operand.mode_marker.is_some()
                || mapping.mode() != ParameterMode::Value
                || mapping.category() != ExpressionCategory::Place
                || mapping.crosses_thread()
                || self.c(mapping.parameter_type()) != ty
                || self.expression_type(operand.value) != Some(ty)
                || !inputs.owned.call_argument_completed(id)
                || inputs.typed.expression_falls_through(id) != Some(true)
                || !clean(UnitDropPoint::AfterExpression(id))
                || (literal_prefix && !self.quiet_r05_points(&[id], &[], None))
            {
                return None;
            }
            let delivery = by_delivery.remove(&id)?;
            let contract = by_contract.remove(&id)?;
            if delivery.kind() != UnitValueDeliveryKind::Move
                || !delivery
                    .place()
                    .is_some_and(|place| place.is_root() && place.root() == root)
                || contract.parameter_index() != mapping.parameter_index()
                || self.c(contract.parameter_type()) != ty
                || contract.category() != ExpressionCategory::Place
                || contract.kind() != UnitCallArgumentOwnershipKind::Value
                || contract.crosses_thread()
            {
                return None;
            }
        }
        (roots.is_empty()
            && by_delivery.is_empty()
            && by_contract.is_empty()
            && index.call_loan_count(call, inputs.owned.loans()) == 0
            && index.direct_call_end_count(call, ends) == 0
            && [
                UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item)),
                UnitDropPoint::CallReturn(call),
                UnitDropPoint::AfterExpression(call),
                UnitDropPoint::AfterStatement(UnitStatementId::new(inputs.source_unit, *statement)),
                UnitDropPoint::AfterStatement(UnitStatementId::new(inputs.source_unit, body)),
            ]
            .into_iter()
            .all(clean))
        .then_some(call)
    }
}
