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
        if let Some((range, list, drops)) = seal.range_first() {
            let borrow = self.synchronous_borrow_use(outer, control)?;
            let fact = self.unique_inline_range_use(left)?;
            let upstream = fact.upstream_source_loan()?;
            let [protection, range_source, original] = range;
            let [child, source] = list;
            let UnitLoanTarget::Place(left_root) = fact.origin() else {
                return None;
            };
            let UnitLoanTarget::Place(right_root) = borrow.origin() else {
                return None;
            };
            let same = |row: &lang_frontend::ownership_checking::UnitLoanFact, origin| {
                row.kind() == LoanKind::Shared
                    && row.target() == origin
                    && row.call().source_unit() == self.source_unit
                    && row.argument().source_unit() == self.source_unit
            };
            return (left_root.is_root()
                && right_root.is_root()
                && left_root != right_root
                && fact.site() == RangeUseSite::Call(outer)
                && (protection.call(), protection.argument()) == (outer, left)
                && (fact.source_loan().call(), fact.source_loan().argument())
                    == (left, upstream.call())
                && (range_source.call(), range_source.argument()) == (left, upstream.call())
                && [original.call(), original.argument()] == seal.source_pair()
                && (original.call(), original.argument())
                    == (upstream.call(), upstream.argument())
                && range.iter().all(|row| same(row, fact.origin()))
                && borrow.expression() == carrier
                && borrow.end_point() == UnitDropPoint::CallReturn(outer)
                && (child.call(), child.argument()) == (outer, control)
                && (source.call(), source.argument())
                    == (borrow.source_loan().call(), borrow.source_loan().argument())
                && source.call() == carrier
                && list.iter().all(|row| same(row, borrow.origin()))
                && drops
                    .iter()
                    .all(|row| row.point() == UnitDropPoint::ControlTransfer(exit))
                && drops.map(|row| row.target())
                    == [
                        UnitDropTarget::Named(right_root.root()),
                        UnitDropTarget::Named(left_root.root()),
                    ])
            .then_some(seal);
        }
        let borrow = self.synchronous_borrow_use(outer, left)?;
        let ([child, source], drop) = seal.early_left()?;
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
        let seal = self.conditional_range_context(outer)?;
        let [_, control, carrier] = seal.operands();
        (wrapper == control && seal.range_first().is_none()).then_some(carrier)
    }

    pub(super) fn checked_between_operand_return(
        &self,
        outer: UnitExpressionId,
        wrapper: UnitExpressionId,
    ) -> Option<UnitExpressionId> {
        let seal = self.conditional_range_context(outer)?;
        (wrapper == seal.operands()[1] && seal.range_first().is_none()).then_some(seal.early_exit())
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
        let ([_, authentic], _) = seal.early_left()?;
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
        (seal.range_first().is_none()
            && actual == carrier
            && [source.call(), source.argument()] == seal.source_pair()
            && fact.upstream_source_loan() == Some(source))
        .then(|| {
            BTreeSet::from([
                control.expression().index(),
                seal.early_exit().expression().index(),
            ])
        })
    }

    pub(super) fn selected_continuing_list(
        &self,
        outer: UnitExpressionId,
        wrapper: UnitExpressionId,
    ) -> Option<(
        UnitExpressionId,
        UnitExpressionId,
        UnitExpressionId,
        BorrowSourceLoan<UnitExpressionId>,
    )> {
        let seal = self.conditional_range_context(outer)?;
        seal.range_first()?;
        let [range, control, list] = seal.operands();
        let usage = self.synchronous_borrow_use(outer, wrapper)?;
        (wrapper == control).then_some((range, seal.early_exit(), list, usage.source_loan()))
    }

    pub(super) fn range_first_controls(
        &self,
        carrier: UnitExpressionId,
        source: BorrowSourceLoan<UnitExpressionId>,
    ) -> Option<BTreeSet<usize>> {
        let fact = self.unique_inline_range_use(carrier)?;
        let RangeUseSite::Call(outer) = fact.site() else {
            return None;
        };
        let seal = self.conditional_range_context(outer)?;
        seal.range_first()?;
        let [left, control, _] = seal.operands();
        (left == carrier
            && fact.upstream_source_loan() == Some(source)
            && seal.source_pair() == [source.call(), source.argument()])
        .then(|| {
            BTreeSet::from([
                control.expression().index(),
                seal.early_exit().expression().index(),
            ])
        })
    }

    pub(super) fn accepts_range_first_inline_source(
        &self,
        outer: UnitExpressionId,
        carrier: UnitExpressionId,
        argument: UnitExpressionId,
        source: UnitExpressionId,
    ) -> bool {
        self.conditional_range_context(outer).is_some_and(|seal| {
            seal.range_first().is_some()
                && seal.operands()[0] == carrier
                && seal.source_pair() == [argument, source]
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
