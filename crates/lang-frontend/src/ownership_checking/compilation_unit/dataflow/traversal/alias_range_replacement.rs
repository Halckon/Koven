//! Narrow two-arm overwrite of an independent List while a named Range alias is live.
use super::*;
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{BorrowBindingStorage, LoanKind, UnitValueDeliveryKind},
    parser::{AssignmentOperator, LiteralKind, VariableKind},
    type_checking::{
        BuiltinType, CallableResultSource, IntrinsicTypeConstructor, ParameterMode, UnitCallTarget,
        UnitTypeKind,
    },
};

#[derive(Clone, Debug)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct Site {
    pub(super) control_statement: StatementId,
    pub(in crate::ownership_checking::compilation_unit::dataflow) control: ExpressionId,
    pub(super) condition: ExpressionId,
    pub(super) observe: [StatementId; 1],
    part: UnitSymbolId,
    alias: UnitSymbolId,
    backing: UnitSymbolId,
    spare: UnitSymbolId,
    producer: UnitExpressionId,
    arms: [(UnitExpressionId, UnitExpressionId); 2],
    spare_origin: crate::source::Span,
    spare_decl: crate::type_checking::UnitStatementId,
    moves: [(UnitExpressionId, UnitExpressionId); 2],
    commits: [bool; 2],
    pub(in crate::ownership_checking::compilation_unit::dataflow) proven: bool,
}

impl Site {
    pub(super) fn recognize(checker: &Checker<'_>, elements: &[StatementId]) -> Option<Self> {
        let [
            backing_stmt,
            spare_stmt,
            part_stmt,
            alias_stmt,
            choice,
            observe,
            inspect,
            consume,
            final_move,
        ] = *elements
        else {
            return None;
        };
        let ast = checker.parsed.ast();
        let expr = |id| ast.expressions().get(id).ok();
        let stmt = |id| ast.statements().get(id).ok();
        let expression = |id| match stmt(id)?.payload() {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let name = |id| {
            let node = expr(id)?;
            matches!(node.payload(), Expression::Name)
                .then(|| checker.reference_symbol(node.span()))
                .flatten()
        };
        let variable = |id| {
            let Statement::LocalVariable { declaration } = stmt(id)?.payload() else {
                return None;
            };
            let Item::Variable {
                kind,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            Some((
                *checker.marker_symbol(*name)?,
                kind,
                *initializer,
                crate::ownership_checking::borrow_result::marker_span(*name),
            ))
        };
        let (backing, VariableKind::Val, _, _) = variable(backing_stmt)? else {
            return None;
        };
        let (spare, VariableKind::Var, _, spare_origin) = variable(spare_stmt)? else {
            return None;
        };
        let (part, VariableKind::BorrowVal(_), producer, _) = variable(part_stmt)? else {
            return None;
        };
        let (alias, VariableKind::BorrowVal(_), operand, _) = variable(alias_stmt)? else {
            return None;
        };
        if name(operand)? != part
            || [part, alias, backing].contains(&spare)
            || [part, alias].contains(&backing)
            || alias == part
        {
            return None;
        }
        let typed = |id| {
            checker
                .typed
                .call(checker.unit_expression(id))
                .filter(|call| {
                    matches!(call.target(), UnitCallTarget::Declaration(_))
                        && call.receiver().is_none()
                        && !call.aborts()
                        && call.instance().type_arguments().is_empty()
                })
        };
        let pure_arg = |arg: &crate::parser::CallArgument| {
            arg.named_prefix.is_none() && arg.mode_marker.is_none()
        };
        let formal = |arg: &crate::type_checking::UnitCallArgumentDescriptor, index, mode| {
            arg.argument_index() == index
                && arg.parameter_index() == index
                && arg.mode() == mode
                && !arg.crosses_thread()
        };
        let builtin =
            |ty, expected| checker.typed.types().get(ty) == Some(&UnitTypeKind::Builtin(expected));
        let spare_ty = checker.typed.symbol_type(spare)?;
        let Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::List,
            arguments,
        }) = checker.typed.types().get(spare_ty)
        else {
            return None;
        };
        if !matches!(arguments.as_slice(), [element] if builtin(*element, BuiltinType::String))
            || checker.typed.symbol_type(backing)? != spare_ty
        {
            return None;
        }
        let tail = |statement, root, mode| {
            let id = expression(statement)?;
            let call = typed(id)?;
            let [mapped] = call.arguments() else {
                return None;
            };
            let Expression::Call { arguments, .. } = expr(id)?.payload() else {
                return None;
            };
            let [arg] = arguments.as_slice() else {
                return None;
            };
            (pure_arg(arg)
                && name(arg.value)? == root
                && formal(mapped, 0, mode)
                && call.result_source() == CallableResultSource::Owned
                && builtin(call.return_type(), BuiltinType::Unit))
            .then_some((
                checker.unit_expression(id),
                checker.unit_expression(arg.value),
            ))
        };
        tail(observe, alias, ParameterMode::Borrow)?;
        tail(inspect, spare, ParameterMode::Borrow)?;
        let moves = [
            tail(consume, backing, ParameterMode::Value)?,
            tail(final_move, spare, ParameterMode::Value)?,
        ];
        let control = expression(choice)?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = expr(control)?.payload()
        else {
            return None;
        };
        name(*condition)?;
        if !builtin(
            checker
                .typed
                .expression_type(checker.unit_expression(*condition))?,
            BuiltinType::Boolean,
        ) {
            return None;
        }
        let arm = |statement| {
            let Statement::ControlBody { elements } = stmt(statement)?.payload() else {
                return None;
            };
            let [only] = elements.as_slice() else {
                return None;
            };
            let id = expression(*only)?;
            let Expression::Assignment {
                target,
                operator: AssignmentOperator::Assign,
                value,
                ..
            } = expr(id)?.payload()
            else {
                return None;
            };
            let descriptor = checker.typed.assignment(checker.unit_expression(id))?;
            if name(*target)? != spare
                || !descriptor.falls_through()
                || descriptor.target_type() != spare_ty
            {
                return None;
            }
            let call = typed(*value)?;
            let [first, second] = call.arguments() else {
                return None;
            };
            let Expression::Call { arguments, .. } = expr(*value)?.payload() else {
                return None;
            };
            let [read, label] = arguments.as_slice() else {
                return None;
            };
            if !pure_arg(read)
                || !pure_arg(label)
                || name(read.value)? != alias
                || !formal(first, 0, ParameterMode::Borrow)
                || !formal(second, 1, ParameterMode::Borrow)
                || !builtin(second.parameter_type(), BuiltinType::String)
                || !matches!(expr(label.value)?.payload(), Expression::String { parts } if !parts.is_empty() && parts.iter().all(|part| matches!(part, crate::parser::StringPart::Text(_))))
                || call.result_source() != CallableResultSource::Owned
                || call.return_type() != spare_ty
            {
                return None;
            }
            Some((checker.unit_expression(id), checker.unit_expression(*value)))
        };
        let arms = [arm(*then_branch)?, arm(*other)?];
        if arms[0] == arms[1]
            || typed(arms[0].1.expression())?.target() != typed(arms[1].1.expression())?.target()
        {
            return None;
        }
        let descriptor = checker.typed.call(checker.unit_expression(producer))?;
        if !matches!(descriptor.result_source(), CallableResultSource::Carrier(_)) {
            return None;
        }
        let Expression::Call { arguments, .. } = expr(producer)?.payload() else {
            return None;
        };
        let [source, count] = arguments.as_slice() else {
            return None;
        };
        if name(source.value)? != backing
            || !matches!(
                expr(count.value)?.payload(),
                Expression::Literal(LiteralKind::Integer(_))
            )
        {
            return None;
        }
        Some(Self {
            control_statement: choice,
            control,
            condition: *condition,
            observe: [observe],
            part,
            alias,
            backing,
            spare,
            producer: checker.unit_expression(producer),
            arms,
            spare_origin,
            spare_decl: crate::type_checking::UnitStatementId::new(checker.source_unit, spare_stmt),
            moves,
            commits: [false; 2],
            proven: false,
        })
    }

    pub(super) fn candidate(
        &self,
        checker: &Checker<'_>,
        ends: &[crate::ownership_checking::borrow_result::BorrowBindingEndFact<
            UnitSymbolId,
            crate::ownership_checking::UnitDropPoint,
        >],
    ) -> Option<
        crate::ownership_checking::borrow_result::AliasRangeReplacement<
            UnitExpressionId,
            UnitSymbolId,
            crate::ownership_checking::UnitDropPoint,
        >,
    > {
        let [child, parent] = ends else { return None };
        let end = child.point();
        (child.binding() == self.alias && parent.binding() == self.part && parent.point() == end)
            .then(
                || crate::ownership_checking::borrow_result::AliasRangeReplacement {
                    control: checker.unit_expression(self.control),
                    bindings: [self.part, self.alias],
                    backing: self.backing,
                    spare: self.spare,
                    spare_origin: self.spare_origin,
                    spare_decl: self.spare_decl,
                    rhs: self.arms.map(|(_, rhs)| rhs),
                    end,
                    moves: self.moves,
                },
            )
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn commit(
        &mut self,
        assignment: UnitExpressionId,
        root: UnitSymbolId,
    ) {
        if root == self.spare
            && let Some(index) = self.arms.iter().position(|(id, _)| *id == assignment)
        {
            self.commits[index] = true;
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn loans(
        &self,
        checker: &Checker<'_>,
        state: &State,
    ) -> Option<[super::super::ActiveLoan; 2]> {
        use super::super::{ActiveLoanOwner, ActiveLoanTarget};
        if !checker.formed_owned_locals.contains(&self.spare)
            || !checker.formed_owned_locals.contains(&self.backing)
            || state.moved.contains_key(&self.backing)
            || state.moved.contains_key(&self.spare)
            || state.non_owning.contains_key(&self.spare)
        {
            return None;
        }
        let rows = &checker.borrow_results.bindings;
        let parent = rows.iter().rfind(|row| row.binding == self.part)?;
        let child = rows.iter().rfind(|row| row.binding == self.alias)?;
        let producer = parent.source_loan?;
        if parent.initializer != self.producer
            || parent.storage != BorrowBindingStorage::NewRangeDescriptor
            || producer.call() != self.producer
            || child.parent != Some(self.part)
            || child.origin != parent.origin
            || child.storage != BorrowBindingStorage::BorrowedCarrierMetadata
        {
            return None;
        }
        let crate::ownership_checking::UnitLoanTarget::Place(origin) = &parent.origin else {
            return None;
        };
        let loan = |binding| {
            if state.borrow_bindings.get(&binding)? != origin {
                return None;
            }
            let mut loans = state
                .loans
                .iter()
                .filter(|loan| loan.owner == ActiveLoanOwner::BorrowBinding(binding));
            let found = loans.next()?;
            (loans.next().is_none() && found.kind == LoanKind::Shared && !found.reserved
                && matches!(&found.target, ActiveLoanTarget::Place(place) if place == origin && place.is_root() && place.root() == self.backing)).then(|| found.clone())
        };
        Some([loan(self.part)?, loan(self.alias)?])
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn verifies(
        &self,
        checker: &Checker<'_>,
        side: usize,
        initial: &[super::super::ActiveLoan; 2],
        flows: &Flows,
        delivery_start: usize,
    ) -> bool {
        self.commits[side]
            && checker.call_dispatch.get(&self.arms[side].1) == Some(&true)
            && flows.breaks.is_none()
            && flows.continues.is_none()
            && flows
                .next
                .as_ref()
                .and_then(|state| self.loans(checker, state))
                .as_ref()
                == Some(initial)
            && !checker.value_deliveries[delivery_start..]
                .iter()
                .any(|row| row.kind() == UnitValueDeliveryKind::Move)
    }
}
