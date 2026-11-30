//! Exact selected named Range pair with separate normal observer cuts.
use super::super::{ActiveLoanOwner, ActiveLoanTarget};
use super::*;
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        BorrowBindingStorage, LoanKind, UnitDropPoint, UnitLoanTarget,
        borrow_result::{ClosedRangeJoin, ClosedRangePair},
    },
    parser::{NameMarker, VariableKind},
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CallableResultSource, ParameterMode, UnitCallTarget,
        UnitTypeKind,
    },
};

pub(super) struct Site {
    pub(super) control: StatementId,
    pub(super) condition: ExpressionId,
    pub(super) observe: [StatementId; 2],
    bindings: [UnitSymbolId; 2],
    roots: [UnitSymbolId; 2],
    initializers: [ExpressionId; 2],
    choice: ExpressionId,
    returned: ExpressionId,
    deliveries: [(ExpressionId, ExpressionId); 2],
    right_entry: bool,
    common_count: Option<UnitSymbolId>,
}

impl Site {
    pub(super) fn recognize(checker: &Checker<'_>, elements: &[StatementId]) -> Option<Self> {
        let ast = checker.parsed.ast();
        let exp = |id| ast.expressions().get(id).ok();
        let stmt = |id| ast.statements().get(id).ok().map(|node| node.payload());
        let ordinary = |id| match stmt(id)? {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let local = |id| {
            let Statement::LocalVariable { declaration } = stmt(id)? else {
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
            Some((
                kind,
                *checker.marker_symbol(NameMarker::Present(*marker))?,
                *initializer,
            ))
        };
        let name = |id| {
            let expr = exp(id)?;
            matches!(expr.payload(), Expression::Name)
                .then(|| checker.reference_symbol(expr.span()))
                .flatten()
        };
        let common_count = match elements {
            [_, count, tail @ ..]
                if tail.len() == 6 && Self::is_actual_function_root(checker, elements) =>
            {
                local(*count).and_then(|(kind, count, init)| {
                    (matches!(kind, VariableKind::Val)
                        && matches!(exp(init)?.payload(), Expression::Literal(_))
                        && checker.typed.types().get(checker.typed.symbol_type(count)?)
                            == Some(&UnitTypeKind::Builtin(BuiltinType::Int)))
                    .then_some(count)
                })
            }
            _ => None,
        };
        let (lhs, rhs, left, right, control, lread, rread, lmove, rmove) = match elements {
            [lhs, rhs, left, right, control, lread, rread, lmove, rmove] => (
                *lhs,
                Some(*rhs),
                *left,
                *right,
                *control,
                *lread,
                *rread,
                *lmove,
                *rmove,
            ),
            [lhs, _, left, right, control, lread, rread, moved] if common_count.is_some() => (
                *lhs,
                Some(*lhs),
                *left,
                *right,
                *control,
                *lread,
                *rread,
                *moved,
                *moved,
            ),
            [lhs, left, right, control, lread, rread, lmove, rmove]
                if Self::is_actual_function_root(checker, elements) =>
            {
                (
                    *lhs, None, *left, *right, *control, *lread, *rread, *lmove, *rmove,
                )
            }
            _ => return None,
        };
        let typed = |id| {
            checker
                .typed
                .call(checker.unit_expression(id))
                .filter(|call| {
                    !call.aborts()
                        && call.receiver().is_none()
                        && matches!(call.target(), UnitCallTarget::Declaration(_))
                })
        };
        let keyword_arm = |id| {
            let Statement::ControlBody { elements } = stmt(id)? else {
                return None;
            };
            let [only] = elements.as_slice() else {
                return None;
            };
            ordinary(*only)
        };
        let choice = ordinary(control)?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = exp(choice)?.payload()
        else {
            return None;
        };
        let (condition_symbol, condition_node) = (name(*condition)?, exp(*condition)?);
        let returned = keyword_arm(*then_branch)?;
        if checker
            .typed
            .expression_type(checker.unit_expression(*condition))
            .and_then(|ty| checker.typed.types().get(ty))
            != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
            || !matches!(condition_node.payload(), Expression::Name)
            || (rhs.is_none()
                && (checker.symbol_kind(condition_symbol)
                    != Some(crate::name_resolution::SymbolKind::ValueParameter)
                    || checker
                        .bindings
                        .get(&condition_symbol)
                        .map(|row| row.kind())
                        != Some(crate::ownership_checking::OwnershipBindingKind::Shared)))
            || !matches!(
                exp(returned)?.payload(),
                Expression::Return { value: None, .. }
            )
        {
            return None;
        }
        let one = |expr, mode| {
            let call = typed(expr)?;
            let [mapping] = call.arguments() else {
                return None;
            };
            let Expression::Call { arguments, .. } = exp(expr)?.payload() else {
                return None;
            };
            let [arg] = arguments.as_slice() else {
                return None;
            };
            (mapping.mode() == mode
                && mapping.argument_index() == 0
                && mapping.parameter_index() == 0
                && !mapping.crosses_thread()
                && arg.mode_marker.is_none()
                && arg.named_prefix.is_none()
                && call.result_source() == CallableResultSource::Owned
                && checker.typed.types().get(call.return_type())
                    == Some(&UnitTypeKind::Builtin(BuiltinType::Unit)))
            .then_some((arg.value, mapping.parameter_type()))
        };
        let mark = one(keyword_arm(*other)?, ParameterMode::Borrow)?;
        if checker.typed.types().get(mark.1) != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || !matches!(exp(mark.0)?.payload(), Expression::Literal(_))
        {
            return None;
        }
        let side = |owned, carrier, observe, moved| {
            let (VariableKind::BorrowVal(_), binding, initializer) = local(carrier)? else {
                return None;
            };
            let call = typed(initializer)?;
            let CallableResultSource::Carrier(origin) = call.result_source() else {
                return None;
            };
            let Expression::Call { arguments, .. } = exp(initializer)?.payload() else {
                return None;
            };
            let [source, count] = arguments.as_slice() else {
                return None;
            };
            let (root, init) = match owned {
                Some(owner) => {
                    let (VariableKind::Val, root, init) = local(owner)? else {
                        return None;
                    };
                    (root, Some(init))
                }
                None => {
                    let root = name(source.value)?;
                    let binding = checker.bindings.get(&root)?;
                    if root.source_unit() != checker.source_unit
                        || checker.symbol_kind(root)
                            != Some(crate::name_resolution::SymbolKind::ValueParameter)
                        || binding.kind() != crate::ownership_checking::OwnershipBindingKind::Owned
                    {
                        return None;
                    }
                    (root, None)
                }
            };
            if origin.origin() != BorrowReturnOrigin::Parameter(0)
                || origin.from_span().is_none()
                || !matches!(call.arguments(), [map, count_map] if map.mode() == ParameterMode::Borrow
                    && map.argument_index() == 0 && map.parameter_index() == 0 && !map.crosses_thread()
                    && count_map.argument_index() == 1 && !count_map.crosses_thread())
                || source.mode_marker.is_some()
                || source.named_prefix.is_some()
                || count.mode_marker.is_some()
                || count.named_prefix.is_some()
                || name(source.value) != Some(root)
                || match common_count {
                    Some(expected) => name(count.value) != Some(expected),
                    None => !matches!(exp(count.value)?.payload(), Expression::Literal(_)),
                }
                || name(one(ordinary(observe)?, ParameterMode::Borrow)?.0) != Some(binding)
            {
                return None;
            }
            let consume = ordinary(moved)?;
            let (argument, ty) = one(consume, ParameterMode::Value)?;
            (name(argument) == Some(root)).then_some((
                root,
                binding,
                init,
                initializer,
                ty,
                (consume, argument),
            ))
        };
        let l = side(Some(lhs), left, lread, lmove)?;
        let r = side(rhs, right, rread, rmove)?;
        if (l.0 == r.0) != common_count.is_some()
            || l.1 == r.1
            || l.3 == r.3
            || l.4 != r.4
            || [l.1, r.1]
                .iter()
                .any(|binding| [l.0, r.0].contains(binding))
        {
            return None;
        }
        if common_count.is_some() {
            let UnitCallTarget::Declaration(left_decl) = typed(l.3)?.target() else {
                return None;
            };
            if checker
                .names
                .index()
                .declarations()
                .get(left_decl.index())?
                .name()
                != "take"
                || checker.complementary_range_count(l.3, r.3) != common_count
            {
                return None;
            }
        }
        let forms = checker.indexed_list_forms()?;
        for (root, _, init, _, owner_type, _) in [l, r] {
            let Some(init) = init else {
                if checker.typed.symbol_type(root) != Some(owner_type) {
                    return None;
                }
                continue;
            };
            let (list, element) = (*forms.get(&checker.unit_expression(init))?)?;
            if list != owner_type
                || checker.typed.types().get(element)
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            {
                return None;
            }
        }
        Some(Self {
            control,
            condition: *condition,
            observe: [lread, rread],
            bindings: [l.1, r.1],
            roots: [l.0, r.0],
            initializers: [l.3, r.3],
            choice,
            returned,
            deliveries: [l.5, r.5],
            right_entry: rhs.is_none(),
            common_count,
        })
    }

    fn is_actual_function_root(checker: &Checker<'_>, elements: &[StatementId]) -> bool {
        checker.current_receiver.is_none()
            && checker.replacement_choice.function_body.is_some_and(|id| {
                checker.parsed.ast().statements().get(id).ok().is_some_and(|body| {
                    matches!(body.payload(), Statement::Block { elements: body } if body == elements)
                })
            })
    }

    pub(super) fn finish(
        &self,
        checker: &Checker<'_>,
        first_cut: usize,
        flows: &Flows,
    ) -> Option<ClosedRangePair<UnitExpressionId, UnitSymbolId, UnitDropPoint>> {
        let next = flows.next.as_ref()?;
        if !next.borrow_bindings.is_empty() {
            return None;
        }
        let control = checker.unit_expression(self.choice);
        let terminal = Some(checker.unit_expression(self.returned));
        let lane = |i: usize| {
            let end = UnitDropPoint::AfterStatement(crate::type_checking::UnitStatementId::new(
                checker.source_unit,
                self.observe[i],
            ));
            let binding = self.bindings[i];
            let (consume, operand) = self.deliveries[i];
            (checker
                .borrow_results
                .ends
                .get(first_cut..)?
                .iter()
                .filter(|row| row.binding() == binding && row.point() == end)
                .count()
                == 1)
                .then_some(ClosedRangeJoin {
                    control,
                    terminal,
                    terminal_move: None,
                    continuing_move: None,
                    binding,
                    root: self.roots[i],
                    end,
                    consume: checker.unit_expression(consume),
                    consumed_operand: checker.unit_expression(operand),
                })
        };
        Some(ClosedRangePair {
            lanes: [lane(0)?, lane(1)?],
            initializers: self.initializers.map(|id| checker.unit_expression(id)),
            owned_entry: self.right_entry.then_some(self.roots[1]),
            common_backing: self.common_count.is_some(),
        })
    }

    pub(super) fn can_end(
        &self,
        checker: &Checker<'_>,
        element: StatementId,
        first: usize,
        first_cut: usize,
        flows: &Flows,
    ) -> bool {
        let Some(lane) = self.observe.iter().position(|&observe| observe == element) else {
            return false;
        };
        let Some(state) = flows.next.as_ref() else {
            return false;
        };
        let active = |id| state.borrow_bindings.contains_key(&self.bindings[id]);
        if self.common_count.is_some_and(|count| {
            !checker.formed_owned_locals.contains(&count)
                || state.moved.contains_key(&count)
                || state.moved.contains_key(&self.roots[0])
        }) {
            return false;
        }
        if !active(1) || active(0) != (lane == 0) || state.borrow_bindings.len() != 2 - lane {
            return false;
        }
        if lane == 1
            && !checker.borrow_results.ends[first_cut..].iter().any(|end| {
                end.binding() == self.bindings[0]
                    && end.point()
                        == UnitDropPoint::AfterStatement(
                            crate::type_checking::UnitStatementId::new(
                                checker.source_unit,
                                self.observe[0],
                            ),
                        )
            })
        {
            return false;
        }
        let Some(rows) = checker.borrow_results.bindings.get(first..) else {
            return false;
        };
        let [left, right] = rows else {
            return false;
        };
        [left, right].into_iter().enumerate().all(|(i, row)| {
            row.binding() == self.bindings[i]
                && row.initializer() == checker.unit_expression(self.initializers[i])
                && row.storage() == BorrowBindingStorage::NewRangeDescriptor
                && row.parent().is_none()
                && row.source_loan().is_some()
                && matches!(row.origin(), UnitLoanTarget::Place(place)
                    if place.is_root() && place.root() == self.roots[i])
                && {
                    let mut rows = state.loans.iter().filter(|loan| {
                        loan.owner == ActiveLoanOwner::BorrowBinding(self.bindings[i])
                    });
                    if i < lane {
                        rows.next().is_none()
                    } else {
                        rows.next().is_some_and(|loan| {
                            loan.kind == LoanKind::Shared
                                && !loan.reserved
                                && matches!(&loan.target, ActiveLoanTarget::Place(place)
                                if place.is_root() && place.root() == self.roots[i])
                        }) && rows.next().is_none()
                    }
                }
        })
    }
}
