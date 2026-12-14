//! One explicit return, no owned parameters or locals, no escaping key temporaries.
//! The lookup descriptor identifies a candidate, never a proved source loan.
use super::*;
use crate::ownership_checking::borrow_result::TerminalKey;
use crate::{
    ast::StatementId,
    ownership_checking::{BorrowSourceLoan, LoanKind, OwnershipBindingKind, TerminalMapSplit},
    parser::{Expression, FunctionBody, ParameterModeMarker, Statement},
    type_checking::UnitExpressionId,
};

pub(in super::super) struct Candidate {
    split: TerminalMapSplit<UnitExpressionId>,
    bodies: [StatementId; 2],
    source: ReturnSource<UnitSymbolId>,
}

impl Checker<'_> {
    pub(in super::super) fn terminal_map_split(
        &self,
        exit: ExpressionId,
        control: ExpressionId,
    ) -> Option<Candidate> {
        let context = self.current_borrow_return?;
        let source = context.source;
        let ast = self.parsed.ast();
        let (condition, [then_branch, other], first_value) =
            match ast.expressions().get(control).ok()?.payload() {
                Expression::If {
                    condition,
                    then_branch,
                    else_branch: Some(other),
                    ..
                } => (*condition, [*then_branch, *other], true),
                Expression::When {
                    subject: Some(subject),
                    entries,
                    ..
                } => {
                    let first_value = self.parsed.first_boolean_when_value(entries)?;
                    let id = self.unit_expression(control);
                    // No unmatched or unreachable path. For a literal pair Phase 2
                    // must establish exhaustion at the one selector in arm two.
                    let [first, second] = entries.as_slice() else {
                        return None;
                    };
                    if second.else_span.is_some() {
                        if self.typed.when_closed_after(id).is_some() {
                            return None;
                        }
                    } else if self.typed.when_closed_after(id) != Some(2)
                        || self.typed.when_final_selector_count(id, 1) != Some(1)
                    {
                        return None;
                    }
                    (*subject, [first.body, second.body], first_value)
                }
                _ => return None,
            };
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    ..
                },
            parameters,
            type_parameters,
            extension_receiver: None,
            ..
        } = ast.items().get(context.item.item()).ok()?.payload()
        else {
            return None;
        };
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [statement] = elements.as_slice() else {
            return None;
        };
        if !matches!(ast.statements().get(*statement).ok()?.payload(),
            Statement::Expression { expression } if *expression == exit)
            || source.new_range
            || !type_parameters.is_empty()
            || parameters.iter().any(|p| {
                matches!(
                    p.mode_marker,
                    Some(ParameterModeMarker::Own(_) | ParameterModeMarker::Inout(_))
                )
            })
            || self.bindings.get(&source.symbol?)?.kind() != OwnershipBindingKind::Shared
            || self.ordinary_condition_outcomes(condition) != (true, true)
        {
            return None;
        }
        let parameter = |id| {
            let node = ast.expressions().get(id).ok()?;
            let symbol = self.reference_symbol(node.span())?;
            (matches!(node.payload(), Expression::Name)
                && self.symbol_kind(symbol) == Some(SymbolKind::ValueParameter))
            .then_some(symbol)
        };
        parameter(condition)?;
        let ty = |id| self.typed.expression_type(self.unit_expression(id));
        if self.typed.types().get(ty(condition)?)
            != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        {
            return None;
        }
        let expected = self
            .typed
            .type_ref_type(UnitTypeRefId::new(self.source_unit, source.type_ref))?;
        let arm = |body| {
            let mut statement = ast.statements().get(body).ok()?.payload();
            if let Statement::ControlBody { elements } = statement {
                let [only] = elements.as_slice() else {
                    return None;
                };
                statement = ast.statements().get(*only).ok()?.payload();
            }
            let Statement::Expression { expression } = *statement else {
                return None;
            };
            let call = self.unit_expression(expression);
            let lookup = self.typed.map_require_value(call)?;
            let argument = lookup.receiver();
            let key = lookup.key();
            if lookup.expression() != call
                || argument.source_unit() != self.source_unit
                || key.source_unit() != self.source_unit
                || lookup.value_type() != expected
                || self.typed.expression_type(key) != Some(lookup.key_type())
            {
                return None;
            }
            // Do not coerce a foreign root to the declared source: the normal
            // return checker below must issue L0162 at the offending leaf.
            parameter(argument.expression())?;
            let proof = if parameter(key.expression()).is_some() {
                TerminalKey::integer_parameter(self.typed, key)?
            } else {
                let temporary = TerminalKey::temporary(self.parsed, self.typed, key)?;
                if let TerminalKey::Call(_, target) = temporary {
                    let row = self.names.index().declarations().get(target.index())?;
                    if row.id() != target
                        || row.source_unit() != self.source_unit
                        || !self.parsed.roots().contains(&row.root())
                    {
                        return None;
                    }
                }
                temporary
            };
            Some((BorrowSourceLoan { call, argument }, proof))
        };
        let (left, first_key) = arm(then_branch)?;
        let (right, second_key) = arm(other)?;
        let arms = [left, right];
        (arms[0].call != arms[1].call).then_some(Candidate {
            split: TerminalMapSplit {
                exit: self.unit_expression(exit),
                control: self.unit_expression(control),
                guard: self.unit_expression(condition),
                first_value,
                keys: [first_key, second_key],
                arms,
            },
            bodies: [then_branch, other],
            source,
        })
    }

    pub(in super::super) fn check_terminal_map_split(
        &mut self,
        plan: Candidate,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let Candidate {
            split,
            bodies: [yes, no],
            source,
        } = plan;
        let first = self.borrow_return_origins.len();
        let forwarded = self.borrow_results.forwarded.len();
        let acquired = self.loans.len();
        let errors = self.diagnostics.len();
        let control = split.control.expression();
        let condition = split.guard.expression();
        let lookups = Some(split.arms.map(|arm| arm.call.expression()));
        let delivery = (ExpressionUse::Read, false);
        let parsed = self.parsed;
        let result = if let Expression::When { entries, .. } =
            parsed.ast().expressions().get(control)?.payload()
        {
            self.check_when_delivery(control, Some(condition), entries, state, delivery, lookups)
        } else {
            self.check_if_delivery(
                control,
                condition,
                (yes, Some(no)),
                state,
                delivery,
                lookups,
            )
        };
        let origins = &self.borrow_return_origins[first..];
        // The key's shared loan is limited to this lookup. Only the Map
        // receiver may appear in forwarded_source_loans and survive the arm.
        let key_checked = |arm: BorrowSourceLoan<UnitExpressionId>, proof| {
            let key = match proof {
                TerminalKey::Parameter(_) => return true,
                TerminalKey::Literal(id) => id,
                TerminalKey::Call(id, _) => {
                    if !self.entered_calls.contains(&id)
                        || self.call_dispatch.get(&id) != Some(&true)
                    {
                        return false;
                    }
                    id
                }
            };
            let mut loans = self.loans[acquired..]
                .iter()
                .filter(|l| l.call() == arm.call && l.argument() == key);
            loans.next().is_some_and(|l| {
                l.kind() == LoanKind::Shared && l.target() == &LoanTarget::Temporary(key)
            }) && loans.next().is_none()
        };
        let complete = result.as_ref().is_ok_and(|flows| flows.next.is_some())
            && self.diagnostics.len() == errors
            && self.borrow_results.forwarded[forwarded..] == split.arms
            && split.arms.into_iter().zip(split.keys).all(|(arm, key)| key_checked(arm, key))
            && origins.len() == 2
            && origins.iter().zip(split.arms).all(|(origin, arm)| {
                let mut loans = self.loans[acquired..].iter().filter(|loan|
                    loan.call() == arm.call && loan.argument() == arm.argument);
                origin.expression() == arm.call
                    && origin.declaration_span() == source.marker
                    && matches!(origin.origin(), LoanTarget::Place(p) if p.is_root() && Some(p.root()) == source.symbol)
                    && loans.next().is_some_and(|loan| loan.kind() == LoanKind::Shared && loan.target() == origin.origin())
                    && loans.next().is_none()
            });
        if complete {
            self.borrow_results.terminal_map_splits.push(split);
        } else {
            self.borrow_return_origins.truncate(first);
            self.borrow_results.forwarded.truncate(forwarded);
            if result.is_ok() && self.diagnostics.len() == errors {
                self.emit_borrow_binding_diagnostic(
                    codes::UNSUPPORTED_BORROW_FLOW,
                    "terminal Map return lacks checked receiver or key loans",
                    self.parsed.ast().expressions().get(control)?.span(),
                )?;
            }
        }
        result
    }
}
