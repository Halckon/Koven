//! Source-qualified read-only context shared by subset preflight and Builder.
use super::RefineInputs;
use lang_frontend::{
    ownership_checking::{
        BorrowSourceLoan, ConditionalRangeCustody, LoanKind, RangeUseSite, UnitDropPoint,
        UnitDropTarget, UnitLoanTarget,
    },
    parser::{CallArgument, Expression, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, ParameterMode, UnitCallTarget, UnitExpressionId,
        UnitTypeKind,
    },
};
use std::collections::BTreeSet;

impl RefineInputs<'_> {
    fn conditional_range_context(
        &self,
        outer: UnitExpressionId,
    ) -> Option<&ConditionalRangeCustody> {
        if outer.source_unit() != self.source_unit || self.drop_index.is_none() {
            return None;
        }
        let seal = self.owned.conditional_range_custody(outer)?;
        let [left, control, carrier] = seal.operands();
        let exit = seal.early_exit();
        if [left, control, carrier, exit]
            .into_iter()
            .any(|id| id.source_unit() != self.source_unit)
        {
            return None;
        }
        let ast = self.parsed.ast();
        let expr = |id: UnitExpressionId| {
            ast.expressions()
                .get(id.expression())
                .ok()
                .map(|node| node.payload())
        };
        let Expression::Call { arguments, .. } = expr(outer)? else {
            return None;
        };
        let [first, second] = arguments.as_slice() else {
            return None;
        };
        if first.value != left.expression()
            || second.value != control.expression()
            || arguments
                .iter()
                .any(|arg| arg.named_prefix.is_some() || arg.mode_marker.is_some())
        {
            return None;
        }
        let desc = self.typed.call(outer)?;
        let [a, b] = desc.arguments() else {
            return None;
        };
        if desc.receiver().is_some()
            || desc.aborts()
            || !matches!(desc.target(), UnitCallTarget::Declaration(_))
            || !desc.instance().type_arguments().is_empty()
            || desc.result_source() != CallableResultSource::Owned
            || self.typed.types().get(desc.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || [a, b].into_iter().enumerate().any(|(n, arg)| {
                arg.argument_index() != n
                    || arg.parameter_index() != n
                    || arg.mode() != ParameterMode::Borrow
                    || arg.crosses_thread()
            })
            || self.typed.expression_type(left) != Some(a.parameter_type())
            || self.typed.expression_type(control) != Some(b.parameter_type())
            || self.typed.expression_type(carrier) != Some(b.parameter_type())
        {
            return None;
        }
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = expr(control)?
        else {
            return None;
        };
        let condition = UnitExpressionId::new(self.source_unit, *condition);
        if !matches!(expr(condition)?, Expression::Name)
            || self
                .typed
                .expression_type(condition)
                .and_then(|ty| self.typed.types().get(ty))
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        {
            return None;
        }
        let stmt = |id| ast.statements().get(id).ok().map(|n| n.payload());
        let Statement::ControlBody { elements } = stmt(*then_branch)? else {
            return None;
        };
        let [statement] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression: then } = stmt(*statement)? else {
            return None;
        };
        let Statement::Expression {
            expression: continuing,
        } = stmt(*other)?
        else {
            return None;
        };
        if *then != exit.expression()
            || *continuing != carrier.expression()
            || !matches!(expr(exit)?, Expression::Return { value: None, .. })
            || self.typed.expression_falls_through(exit) != Some(false)
        {
            return None;
        }
        let borrow = self.synchronous_borrow_use(outer, left)?;
        let ([child, source], drop) = seal.early_left();
        let UnitLoanTarget::Place(place) = borrow.origin() else {
            return None;
        };
        if !place.is_root()
            || child.call() != outer
            || child.argument() != left
            || borrow.expression() != left
            || borrow.end_point() != UnitDropPoint::CallReturn(outer)
            || (source.call(), source.argument())
                != (borrow.source_loan().call(), borrow.source_loan().argument())
            || [child, source]
                .into_iter()
                .any(|loan| loan.kind() != LoanKind::Shared || loan.target() != borrow.origin())
            || drop.point() != UnitDropPoint::ControlTransfer(exit)
            || drop.target() != UnitDropTarget::Named(place.root())
        {
            return None;
        }
        let fact = self.unique_inline_range_use(carrier)?;
        let upstream = fact.upstream_source_loan()?;
        (fact.site() == RangeUseSite::Call(outer)
            && fact.source_loan().call() == carrier
            && fact.source_loan().argument() == upstream.call()
            && [upstream.call(), upstream.argument()] == seal.source_pair())
        .then_some(seal)
    }

    pub(super) fn selected_continuing_range(
        &self,
        outer: UnitExpressionId,
        wrapper: UnitExpressionId,
    ) -> Option<UnitExpressionId> {
        let [_, control, carrier] = self.conditional_range_context(outer)?.operands();
        (wrapper == control).then_some(carrier)
    }

    pub(super) fn checked_between_operand_return(
        &self,
        outer: UnitExpressionId,
        wrapper: UnitExpressionId,
    ) -> Option<UnitExpressionId> {
        let seal = self.conditional_range_context(outer)?;
        (wrapper == seal.operands()[1]).then_some(seal.early_exit())
    }

    pub(super) fn scoped_between_operand_left_controls(
        &self,
        outer: UnitExpressionId,
        operand: UnitExpressionId,
        source: BorrowSourceLoan<UnitExpressionId>,
        origin: &UnitLoanTarget,
    ) -> Option<BTreeSet<usize>> {
        let seal = self.conditional_range_context(outer)?;
        let [left, control, _] = seal.operands();
        let ([_, authentic], _) = seal.early_left();
        (operand == left
            && (source.call(), source.argument()) == (authentic.call(), authentic.argument())
            && origin == authentic.target())
        .then(|| {
            BTreeSet::from([
                control.expression().index(),
                seal.early_exit().expression().index(),
            ])
        })
    }

    pub(super) fn scoped_continuing_source_controls(
        &self,
        carrier: UnitExpressionId,
        source: BorrowSourceLoan<UnitExpressionId>,
    ) -> Option<BTreeSet<usize>> {
        let fact = self.unique_inline_range_use(carrier)?;
        let RangeUseSite::Call(outer) = fact.site() else {
            return None;
        };
        let seal = self.conditional_range_context(outer)?;
        let [_, control, actual] = seal.operands();
        (actual == carrier
            && [source.call(), source.argument()] == seal.source_pair()
            && fact.upstream_source_loan() == Some(source))
        .then(|| {
            BTreeSet::from([
                control.expression().index(),
                seal.early_exit().expression().index(),
            ])
        })
    }

    pub(super) fn accepts_continuing_inline_source(
        &self,
        outer: UnitExpressionId,
        carrier: UnitExpressionId,
        source: UnitExpressionId,
        upstream_argument: UnitExpressionId,
        arguments: &[CallArgument],
    ) -> bool {
        let [_, second] = arguments else {
            return false;
        };
        let wrapper = UnitExpressionId::new(self.source_unit, second.value);
        self.conditional_range_context(outer).is_some_and(|seal| {
            seal.operands()[1..] == [wrapper, carrier]
                && seal.source_pair() == [source, upstream_argument]
        })
    }
}
