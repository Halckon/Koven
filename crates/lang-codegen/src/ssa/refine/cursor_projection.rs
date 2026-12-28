//! A source-qualified static cursor rebind via a single borrowed field-return
//! operand (SPEC-1491). The SSA verifier separately proves the actual callee.
use super::RefineInputs;
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{BorrowBindingStorage, BorrowRebindFact, BorrowSourceLoan, LoanKind},
    parser::Expression,
    type_checking::{
        BorrowReturnOrigin, ExpressionCategory, ParameterMode, UnitCallTarget, UnitCallableTarget,
        UnitExpressionId,
    },
};

impl RefineInputs<'_> {
    pub(super) fn cursor_projection_call(
        &self,
        fact: BorrowRebindFact<UnitExpressionId, UnitSymbolId>,
    ) -> Option<BorrowSourceLoan<UnitExpressionId>> {
        let source = fact.source_loan()?;
        let cursor = fact.binding();
        let call = source.call();
        let arg = source.argument();
        if cursor.source_unit() != self.source_unit
            || [fact.assignment(), fact.value(), call, arg]
                .iter()
                .any(|id| id.source_unit() != self.source_unit)
            || fact.value() != call
            || !self.substitutions.is_empty()
        {
            return None;
        }
        let ast = self.parsed.ast();
        let Expression::Assignment { target, value, .. } = ast
            .expressions()
            .get(fact.assignment().expression())
            .ok()?
            .payload()
        else {
            return None;
        };
        let target = ast.expressions().get(*target).ok()?;
        if *value != call.expression()
            || !matches!(target.payload(), Expression::Name)
            || self
                .references
                .get(&(target.span().start(), target.span().end()))
                != Some(&cursor)
        {
            return None;
        }
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(call.expression()).ok()?.payload()
        else {
            return None;
        };
        let [operand] = arguments.as_slice() else {
            return None;
        };
        let node = ast.expressions().get(operand.value).ok()?;
        if operand.value != arg.expression()
            || operand.mode_marker.is_some()
            || operand.named_prefix.is_some()
            || !type_arguments.is_empty()
            || !matches!(node.payload(), Expression::Name)
            || self
                .references
                .get(&(node.span().start(), node.span().end()))
                != Some(&cursor)
        {
            return None;
        }
        let bindings = self.owned.borrow_results().bindings();
        let binding = &bindings[bindings
            .binary_search_by_key(&cursor, |row| row.binding())
            .ok()?];
        if !binding.is_cursor() || binding.storage() != BorrowBindingStorage::BorrowedStorage {
            return None;
        }
        let descriptor = self.typed.call(call)?;
        let UnitCallTarget::Declaration(declaration) = descriptor.target() else {
            return None;
        };
        let [mapping] = descriptor.arguments() else {
            return None;
        };
        let contract = descriptor.borrow_return()?;
        if descriptor.expression() != call
            || descriptor.receiver().is_some()
            || descriptor.aborts()
            || contract.origin() != BorrowReturnOrigin::Parameter(0)
            || !descriptor.instance().type_arguments().is_empty()
            || mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || mapping.mode() != ParameterMode::Borrow
            || mapping.category() != ExpressionCategory::Place
            || mapping.crosses_thread()
            || self.typed.symbol_type(cursor) != Some(descriptor.return_type())
            || !self.owned.call_site_was_entered(call)
            || self.owned.call_may_dispatch(call) != Some(true)
            || !self.owned.call_argument_completed(arg)
        {
            return None;
        }
        let site = self.source_plan.call_site(self.source_token, call)?;
        let key = site.dispatch_key()?;
        if key.target() != UnitCallableTarget::Declaration(declaration)
            || key.is_specialized()
            || key.deinit_owner().is_some()
            || !site.delegation().is_empty()
        {
            return None;
        }
        let signature = self
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        let [formal] = signature.parameters() else {
            return None;
        };
        let declared_contract = signature.borrow_return()?;
        let formal_symbol = formal.symbol()?;
        let row = self
            .names
            .names()
            .index()
            .declarations()
            .get(declaration.index())?;
        if row.id() != declaration
            || row.source_unit() != formal_symbol.source_unit()
            || signature.target() != UnitCallableTarget::Declaration(declaration)
            || signature.receiver().is_some()
            || !signature.type_parameters().is_empty()
            || signature.range_extension().is_some()
            || signature.trusted_extension().is_some()
            || formal.mode() != ParameterMode::Borrow
            || formal.ty() != mapping.parameter_type()
            || signature.return_type() != descriptor.return_type()
            || declared_contract.origin() != BorrowReturnOrigin::Parameter(0)
            || declared_contract.marker_span() != contract.marker_span()
        {
            return None;
        }
        let index = self.drop_index?;
        if self.source_plan.cursor_projection_formal(declaration) != Some(formal_symbol) {
            return None;
        }
        let loans = self.owned.loans();
        let loan = index.exact_call_loan(call, arg, loans)?;
        if index.call_loan_count(call, loans) != 1
            || loan.kind() != LoanKind::Shared
            || loan.target() != binding.origin()
        {
            return None;
        }
        Some(source)
    }
}
