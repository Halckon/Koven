//! TM-X03: a single sealed, source-qualified caller proof shared by subset and builder.
use super::RefineInputs;
use crate::ssa::borrow_result_support::non_source_inout::{self, NonSourceInoutCallProof};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        BorrowBindingStorage, LoanKind, OwnershipBindingKind, UnitCallArgumentOwnershipKind,
        UnitDropPoint, UnitLoanTarget,
    },
    parser::{
        AssignmentOperator, Expression, Item, NameMarker, ParameterModeMarker, Statement,
        VariableKind,
    },
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, ParameterMode, UnitCallTarget,
        UnitCallableTarget, UnitExpressionId, UnitStatementId,
    },
};

impl RefineInputs<'_> {
    pub(in crate::ssa) fn exact_non_source_inout_borrow_call(
        &self,
        call: UnitExpressionId,
    ) -> Option<NonSourceInoutCallProof> {
        let i = self;
        let index = i.drop_index?;
        if call.source_unit() != i.source_unit
            || i.function_item.is_none()
            || i.receiver.is_some()
            || i.function_owner.is_some()
            || i.static_self.is_some()
            || i.borrow_return.is_some()
            || i.carrier_return.is_some()
            || i.constant_owned.is_some()
            || !i.substitutions.is_empty()
            || !i.parameters.is_empty()
            || !i.callables.is_empty()
            || i.return_type != i.typed.types().builtin(BuiltinType::Unit)?
        {
            return None;
        }
        let crate::ssa::refine::RefineBody::Block(body) = i.body else {
            return None;
        };
        let ast = i.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [
            source_decl,
            aux_decl,
            borrow_decl,
            replace,
            print,
            consume_aux,
            consume_source,
        ] = elements.as_slice()
        else {
            return None;
        };
        let descriptor = i.typed.call(call)?;
        let UnitCallTarget::Declaration(decl) = descriptor.target() else {
            return None;
        };
        let signature = i.typed.signatures().declaration(decl)?.callable()?;
        let (actual_decl, string, _, _) = non_source_inout::signature(i.typed, signature)?;
        if decl != actual_decl
            || descriptor.expression() != call
            || descriptor.receiver().is_some()
            || descriptor.aborts()
            || descriptor.return_type() != string
            || descriptor.borrow_return() != signature.borrow_return()
            || !descriptor.instance().type_arguments().is_empty()
            || !i.owned.call_site_was_entered(call)
            || i.owned.call_may_dispatch(call) != Some(true)
        {
            return None;
        }
        let site = i.source_plan.call_site(i.source_token, call)?;
        let key = site.dispatch_key()?;
        let caller = i.source_plan.source(i.source_token)?;
        if key.target() != UnitCallableTarget::Declaration(decl)
            || key.is_specialized()
            || key.deinit_owner().is_some()
            || !site.delegation().is_empty()
            || i.function_ids.get(key)? == i.function_ids.get(caller)?
        {
            return None;
        }
        let node = ast.expressions().get(call.expression()).ok()?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return None;
        };
        let [a, b] = arguments.as_slice() else {
            return None;
        };
        let Some(ParameterModeMarker::Inout(aux_marker)) = b.mode_marker else {
            return None;
        };
        if !type_arguments.is_empty()
            || a.mode_marker.is_some()
            || a.named_prefix.is_some()
            || b.named_prefix.is_some()
            || !matches!(
                ast.expressions().get(*callee).ok()?.payload(),
                Expression::Name
            )
        {
            return None;
        }
        let names = i.names.names();
        let [callee_ref] =
            names.references_at(i.source_unit, ast.expressions().get(*callee).ok()?.span())
        else {
            return None;
        };
        if callee_ref.target() != &UnitReferenceTarget::Declaration(decl)
            || callee_ref.source_unit() != i.source_unit
        {
            return None;
        }
        let root = |id: ExpressionId| {
            let node = ast.expressions().get(id).ok()?;
            let [reference] = names.references_at(i.source_unit, node.span()) else {
                return None;
            };
            let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
                return None;
            };
            (matches!(node.payload(), Expression::Name)
                && reference.source_unit() == i.source_unit
                && symbol.source_unit() == i.source_unit)
                .then_some(*symbol)
        };
        let (source_root, aux_root) = (root(a.value)?, root(b.value)?);
        if source_root == aux_root {
            return None;
        }
        let name_unit = names.source_units().get(i.source_unit.index())?;
        let local = |stmt: StatementId, symbol: UnitSymbolId| {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(stmt).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind,
                name: NameMarker::Present(marker),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let row = name_unit
                .resolution()
                .symbols()
                .get(symbol.symbol().index())?;
            (row.id() == symbol.symbol()
                && row.span() == *marker
                && !row.is_synthetic()
                && i.typed.symbol_type(symbol) == Some(string))
            .then_some((*kind, *initializer))
        };
        let at = |id| UnitExpressionId::new(i.source_unit, id);
        for (statement, symbol, kind) in [
            (*source_decl, source_root, VariableKind::Val),
            (*aux_decl, aux_root, VariableKind::Var),
        ] {
            if local(statement, symbol)?.0 != kind
                || i.owned
                    .formed_owned_locals()
                    .binary_search(&symbol)
                    .is_err()
                || i.owned.binding_kind(symbol) != Some(OwnershipBindingKind::Owned)
            {
                return None;
            }
        }
        let (source_arg, aux_arg) = (at(a.value), at(b.value));
        let [first, second] = descriptor.arguments() else {
            return None;
        };
        let contracts = i.owned.call_argument_contracts();
        let [first_contract, second_contract] = index.argument_contract_rows(call, contracts)
        else {
            return None;
        };
        let loans = i.owned.loans();
        let [formal_source, formal_aux] = signature.parameters() else {
            return None;
        };
        let (source_fact, aux_fact) = (
            index.exact_call_loan(call, source_arg, loans)?,
            index.exact_call_loan(call, aux_arg, loans)?,
        );
        for (
            ordinal,
            operand,
            mapping,
            contract,
            formal,
            loan,
            mode,
            kind,
            loan_kind,
            symbol,
            begin,
        ) in [
            (
                0,
                source_arg,
                first,
                contracts.get(*first_contract)?,
                formal_source,
                source_fact,
                ParameterMode::Borrow,
                UnitCallArgumentOwnershipKind::SharedLoan,
                LoanKind::Shared,
                source_root,
                ast.expressions().get(a.value).ok()?.span(),
            ),
            (
                1,
                aux_arg,
                second,
                contracts.get(*second_contract)?,
                formal_aux,
                aux_fact,
                ParameterMode::Inout,
                UnitCallArgumentOwnershipKind::ExclusiveLoan,
                LoanKind::Exclusive,
                aux_root,
                aux_marker,
            ),
        ] {
            let span = ast.expressions().get(operand.expression()).ok()?.span();
            if mapping.argument_index() != ordinal
                || mapping.parameter_index() != ordinal
                || mapping.mode() != mode
                || mapping.category() != ExpressionCategory::Place
                || mapping.parameter_type() != string
                || mapping.crosses_thread()
                || !i.owned.call_argument_completed(operand)
                || i.typed.expression_type(operand) != Some(string)
                || i.typed.expression_category(operand) != Some(ExpressionCategory::Place)
                || contract.call() != call
                || contract.argument() != operand
                || contract.parameter_index() != ordinal
                || contract.kind() != kind
                || contract.parameter_type() != string
                || contract.crosses_thread()
                || contract.category() != ExpressionCategory::Place
                || contract.call_span() != node.span()
                || contract.argument_span() != span
                || contract.loan_begin_span() != begin
                || contract.parameter_span() != Some(formal.span())
                || loan.call() != call
                || loan.argument() != operand
                || loan.kind() != loan_kind
                || loan.begin_span() != begin
                || loan.end_span() != node.span()
                || loan.parameter_span() != Some(formal.span())
                || !matches!(loan.target(),UnitLoanTarget::Place(place) if place.is_root() && place.root()==symbol)
            {
                return None;
            }
        }
        let return_point = UnitDropPoint::CallReturn(call);
        if !index
            .emission_rows(return_point, i.owned.drops())
            .is_empty()
            || index
                .first_conditional_emission(return_point, i.owned.conditional_receiver_drops())
                .is_some()
            || !index
                .binding_end_rows(return_point, i.owned.borrow_results().ends())
                .is_empty()
            || index.call_loan_count(call, loans) != 2
            || index.direct_call_end_count(call, i.owned.direct_call_loan_ends()) != 0
            || !index
                .value_delivery_rows(call, i.owned.value_deliveries())
                .is_empty()
        {
            return None;
        }
        let handoff = index.non_source_inout_handoff(call, i.owned.borrow_call_handoffs())?;
        if handoff.source_loan() != source_fact
            || handoff.auxiliary_loan_ends() != std::slice::from_ref(aux_fact)
            || handoff.point() != UnitDropPoint::CallReturn(call)
        {
            return None;
        }
        let binding = handoff.binding();
        let fact =
            index.binding_initializer(i.owned.borrow_results().bindings(), call, Some(binding))?;
        let source_loan = fact.source_loan()?;
        let (kind, initializer) = local(*borrow_decl, binding)?;
        if kind != VariableKind::BorrowVal(fact.marker_span())
            || at(initializer) != call
            || binding == source_root
            || binding == aux_root
            || fact.binding() != binding
            || fact.initializer() != call
            || fact.storage() != BorrowBindingStorage::BorrowedStorage
            || fact.origin() != source_fact.target()
            || fact.parent().is_some()
            || source_loan.call() != call
            || source_loan.argument() != source_arg
        {
            return None;
        }
        let statement_expr = |stmt: StatementId| {
            let Statement::Expression { expression } = ast.statements().get(stmt).ok()?.payload()
            else {
                return None;
            };
            Some(*expression)
        };
        let Expression::Assignment {
            target,
            operator: AssignmentOperator::Assign,
            ..
        } = ast
            .expressions()
            .get(statement_expr(*replace)?)
            .ok()?
            .payload()
        else {
            return None;
        };
        if root(*target) != Some(aux_root) {
            return None;
        }
        // Exact tail: print the still-live result, then move the changed auxiliary
        // and the original source. Neither other loan nor result can escape.
        for (stmt, expected, mode) in [
            (*print, binding, ParameterMode::Borrow),
            (*consume_aux, aux_root, ParameterMode::Value),
            (*consume_source, source_root, ParameterMode::Value),
        ] {
            let expression = statement_expr(stmt)?;
            let Expression::Call { arguments, .. } =
                ast.expressions().get(expression).ok()?.payload()
            else {
                return None;
            };
            let [operand] = arguments.as_slice() else {
                return None;
            };
            let d = i.typed.call(at(expression))?;
            let [m] = d.arguments() else { return None };
            if root(operand.value) != Some(expected)
                || operand.mode_marker.is_some()
                || operand.named_prefix.is_some()
                || d.receiver().is_some()
                || d.aborts()
                || d.result_source() != CallableResultSource::Owned
                || d.return_type() != i.return_type
                || m.mode() != mode
                || m.parameter_type() != string
                || (mode == ParameterMode::Borrow && !d.prints_line())
                || (mode == ParameterMode::Value
                    && !matches!(d.target(), UnitCallTarget::Declaration(_)))
            {
                return None;
            }
        }
        let point = UnitDropPoint::AfterStatement(UnitStatementId::new(i.source_unit, *print));
        let ends = i.owned.borrow_results().ends();
        let [end] = index.binding_end_rows(point, ends) else {
            return None;
        };
        if ends.get(*end)?.binding() != binding {
            return None;
        }
        Some(NonSourceInoutCallProof {
            source_arg,
            aux_arg,
            source_root,
            aux_root,
            source_loan,
            binding,
        })
    }
}
