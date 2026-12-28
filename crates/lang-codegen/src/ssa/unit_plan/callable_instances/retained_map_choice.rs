//! SPEC-1492: freeze two independently authenticated preformed callbacks.
//! A source-qualified retained ordinary receipt never becomes a joined callable.
use super::*;
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction, UnitLoanTarget, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget, UnitRetainedMapChoiceReceipt,
    },
    parser::{
        FunctionBody, FunctionForm, IntegerLiteralKind, LiteralKind, PrefixOperator, VariableKind,
    },
    type_checking::{
        BuiltinType, CallableResultSource, IntrinsicTypeConstructor, UnitCallReceiverOrigin,
        UnitStatementId,
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct RetainedMapChoicePlan {
    receipt: UnitRetainedMapChoiceReceipt,
    tokens: [CallableToken; 2],
}

impl RetainedMapChoicePlan {
    pub(in crate::ssa) fn receipt(&self) -> &UnitRetainedMapChoiceReceipt {
        &self.receipt
    }

    pub(in crate::ssa) fn tokens(&self) -> [CallableToken; 2] {
        self.tokens
    }
}

impl UnitCallablePlan {
    pub(in crate::ssa) fn retained_map_choice(
        &self,
        caller: SourceToken,
        scope: UnitStatementId,
    ) -> Option<&RetainedMapChoicePlan> {
        self.retained_map_choices
            .get(&caller)
            .filter(|plan| plan.receipt.scope().1 == scope)
    }
}

impl CallablePlanner<'_> {
    pub(super) fn freeze_retained_map_choice(
        &mut self,
        caller: SourceToken,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        receipt: &UnitRetainedMapChoiceReceipt,
        call: UnitExpressionId,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<(), LoweringError> {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        // One sealed receipt per ordinary Unit. No per-site rescans or new
        // single-origin record: all three sites must reuse the same plan.
        if let Some(previous) = self.plan.retained_map_choices.get(&caller) {
            return (previous.receipt() == receipt
                && receipt.sites().iter().any(|site| site.call().1 == call)
                && self.plan.runtime_callback(caller, call).is_none())
            .then_some(())
            .ok_or_else(missing);
        }
        let arms = self
            .retained_map_source(caller, receipt)
            .ok_or_else(missing)?;
        if !receipt.sites().iter().any(|site| site.call().1 == call)
            || !substitutions.is_empty()
            || receipt
                .sites()
                .iter()
                .any(|site| self.plan.runtime_callback(caller, site.call().1).is_some())
        {
            return Err(missing());
        }
        let owned = self.owned;
        for (holder, (formation, root)) in receipt.holders().iter().zip(arms) {
            let capture = self
                .borrowed_arm_index
                .get_or_init(|| BorrowedArmIndex::build(owned))
                .as_ref()
                .and_then(|index| index.capture(owned, formation, root))
                .ok_or_else(missing)?;
            if capture.mode() != ClosureCaptureMode::Shared
                || capture.effect() != ClosureCaptureEffect::Borrow
                || capture.borrow_kind() != Some(LoanKind::Shared)
                || capture.reference_span() != holder.identities().4
                || self.typed.types().get(capture.ty())
                    != Some(&UnitTypeKind::Builtin(BuiltinType::String))
                || self
                    .owned
                    .closure(formation)
                    .is_none_or(|closure| closure.move_owned())
            {
                return Err(missing());
            }
        }
        self.freeze_borrowed_arms(
            caller,
            substitutions,
            receipt.selection().1.1,
            arms,
            pending,
            span,
        )?;
        let token = |formation| {
            let token = self.plan.borrowed_argument(caller, formation)?;
            matches!(self.plan.callable(token), Some(CallableKey::Lambda { owner, expression })
                if *owner == caller && *expression == formation)
            .then_some(token)
        };
        let tokens = [
            token(arms[0].0).ok_or_else(missing)?,
            token(arms[1].0).ok_or_else(missing)?,
        ];
        if tokens[0] == tokens[1] {
            return Err(missing());
        }
        self.plan.retained_map_choices.insert(
            caller,
            RetainedMapChoicePlan {
                receipt: receipt.clone(),
                tokens,
            },
        );
        Ok(())
    }

    fn retained_map_source(
        &self,
        caller: SourceToken,
        receipt: &UnitRetainedMapChoiceReceipt,
    ) -> Option<[(UnitExpressionId, UnitSymbolId); 2]> {
        let (declaration, scope) = receipt.scope();
        let unit_id = scope.source_unit();
        let key = self.plan.source(caller)?;
        if key != &UnitFunctionInstanceKey::for_entry(declaration)
            || self.owned.retained_map_choice(scope) != Some(receipt)
            || !self.owned.deferred().is_empty()
        {
            return None;
        }
        let template = self.templates.get(*self.by_target.get(&key.target())?)?;
        let parsed = *self.parsed.get(unit_id.index())?;
        let names = self.names.names();
        let row = names.index().declarations().get(declaration.index())?;
        if template.source_unit != unit_id
            || template.item != row.root()
            || row.id() != declaration
            || row.source_unit() != unit_id
            || row.kind() != SymbolKind::Function
            || names
                .index()
                .source_units()
                .get(unit_id.index())?
                .source_id()
                != parsed.source_id()
        {
            return None;
        }
        let ast = parsed.ast();
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    ..
                },
            ..
        } = ast.items().get(template.item).ok()?.payload()
        else {
            return None;
        };
        if scope.statement() != *body {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        if elements.len() != 11
            || !receipt.ordered_statements().eq(elements
                .iter()
                .map(|&stmt| UnitStatementId::new(unit_id, stmt)))
        {
            return None;
        }
        let sig = self
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        let [table, left, right, flag] = sig.parameters() else {
            return None;
        };
        let types = self.typed.types();
        let int = types.builtin(BuiltinType::Int)?;
        let string = types.builtin(BuiltinType::String)?;
        let boolean = types.builtin(BuiltinType::Boolean)?;
        let unit = types.builtin(BuiltinType::Unit)?;
        let map_ty = table.ty();
        if sig.target() != key.target()
            || sig.receiver().is_some()
            || !sig.type_parameters().is_empty()
            || sig.return_type() != unit
            || sig.result_source() != CallableResultSource::Owned
            || table.mode() != ParameterMode::Borrow
            || flag.mode() != ParameterMode::Borrow
            || [left.mode(), right.mode()] != [ParameterMode::Value; 2]
            || [left.ty(), right.ty(), flag.ty()] != [string, string, boolean]
            || !matches!(types.get(map_ty), Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::Map, arguments }) if arguments.as_slice() == [int,string])
        {
            return None;
        }
        let [table, left, right, flag] = [
            table.symbol()?,
            left.symbol()?,
            right.symbol()?,
            flag.symbol()?,
        ];
        let formals = [table, left, right, flag];
        if !formals.iter().all(|s| s.source_unit() == unit_id)
            || formals.into_iter().collect::<BTreeSet<_>>().len() != 4
            || receipt.receiver() != table
            || receipt.roots().each_ref().map(|root| root.identities().0) != [left, right]
        {
            return None;
        }
        let id = |expression| UnitExpressionId::new(unit_id, expression);
        let expr = |expression: UnitExpressionId| {
            (expression.source_unit() == unit_id).then_some(())?;
            ast.expressions()
                .get(expression.expression())
                .ok()
                .map(|node| node.payload())
        };
        let reference = |span| {
            let [row] = names.references_at(unit_id, span) else {
                return None;
            };
            let UnitReferenceTarget::Symbol(symbol) = *row.target() else {
                return None;
            };
            (symbol.source_unit() == unit_id).then_some(symbol)
        };
        let name = |expression: UnitExpressionId| {
            matches!(expr(expression)?, Expression::Name).then_some(())?;
            reference(ast.expressions().get(expression.expression()).ok()?.span())
        };
        let local = |stmt: UnitStatementId, symbol: UnitSymbolId| {
            if stmt.source_unit() != unit_id || symbol.source_unit() != unit_id {
                return None;
            }
            let Statement::LocalVariable { declaration } =
                ast.statements().get(stmt.statement()).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name: NameMarker::Present(marker),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let actual = names
                .source_units()
                .get(unit_id.index())?
                .resolution()
                .symbols()
                .get(symbol.symbol().index())?;
            (actual.kind() == SymbolKind::Variable
                && actual.span() == *marker
                && !actual.is_synthetic())
            .then_some(id(*initializer))
        };
        let statement_expr = |statement| {
            let Statement::Expression { expression } =
                ast.statements().get(statement).ok()?.payload()
            else {
                return None;
            };
            Some(id(*expression))
        };
        let branch_expr = |branch| match ast.statements().get(branch).ok()?.payload() {
            Statement::ControlBody { elements } => {
                let [only] = elements.as_slice() else {
                    return None;
                };
                statement_expr(*only)
            }
            _ => statement_expr(branch),
        };
        let (selector, (split_stmt, split, selected)) = receipt.selection();
        if selector.1 != flag
            || name(selector.0)? != flag
            || self.typed.expression_type(selector.0) != Some(boolean)
            || local(split_stmt, selected)? != split
            || formals.contains(&selected)
        {
            return None;
        }
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = expr(split)?
        else {
            return None;
        };
        if id(*condition) != selector.0 {
            return None;
        }
        let callback_ty = self.typed.symbol_type(selected)?;
        if !matches!(types.get(callback_ty),Some(UnitTypeKind::Function{move_only:false,parameters,return_type}) if *return_type==unit && matches!(parameters.as_slice(),[arg] if arg.mode()==ParameterMode::Borrow && arg.ty()==string))
        {
            return None;
        }
        let mut arms = Vec::new();
        for (holder, branch) in receipt.holders().iter().zip([*then_branch, *other]) {
            let (stmt, symbol, formation, root, capture, arm) = holder.identities();
            if selected == symbol
                || formals.contains(&symbol)
                || ![left, right].contains(&root)
                || local(stmt, symbol)? != formation
                || !matches!(
                    expr(formation)?,
                    Expression::Lambda {
                        move_span: None,
                        ..
                    }
                )
                || self.typed.expression_type(formation) != Some(callback_ty)
                || self.typed.symbol_type(symbol) != Some(callback_ty)
                || branch_expr(branch)? != arm
                || name(arm)? != symbol
                || reference(capture)? != root
                || !span_contains(
                    ast.expressions().get(formation.expression()).ok()?.span(),
                    capture,
                )
            {
                return None;
            }
            arms.push((formation, root));
        }
        let [first, second] = arms.as_slice() else {
            return None;
        };
        if first.0 == second.0 || first.1 == second.1 {
            return None;
        }
        for (index, site) in receipt.sites().iter().enumerate() {
            let (stmt, call) = site.call();
            let [receiver, key, action] = site.operands();
            let (result, (guard, cond, negated), print) = site.continuation();
            if local(stmt, result)? != call
                || name(receiver)? != table
                || name(action)? != selected
                || self.typed.expression_type(receiver) != Some(map_ty)
                || self.typed.expression_type(key) != Some(int)
                || self.typed.expression_type(action) != Some(callback_ty)
                || self.typed.expression_type(call) != Some(boolean)
                || self.typed.symbol_type(result) != Some(boolean)
                || !matches!(
                    expr(key)?,
                    Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                )
                || negated != (index == 1)
                || self.owned.retained_map_choice_at(call) != Some(receipt)
                || self.owned.map_callback_choice(call).is_some()
            {
                return None;
            }
            let map = self.typed.map_with_value(call)?;
            if (map.expression(), map.receiver(), map.key(), map.action())
                != (call, receiver, key, action)
                || (map.key_type(), map.value_type(), map.action_type())
                    != (int, string, callback_ty)
                || self.typed.expression_falls_through(call) != Some(true)
                || !self.owned.call_site_was_entered(call)
                || self.owned.call_may_dispatch(call) != Some(true)
                || !self.owned.call_argument_completed(key)
                || !self.owned.call_argument_completed(action)
            {
                return None;
            }
            let Expression::Call {
                callee, arguments, ..
            } = expr(call)?
            else {
                return None;
            };
            let Expression::Member {
                receiver: actual,
                safe: false,
                ..
            } = expr(id(*callee))?
            else {
                return None;
            };
            let [key_arg, action_arg] = arguments.as_slice() else {
                return None;
            };
            if id(*actual) != receiver
                || id(key_arg.value) != key
                || id(action_arg.value) != action
                || arguments
                    .iter()
                    .any(|arg| arg.named_prefix.is_some() || arg.mode_marker.is_some())
            {
                return None;
            }
            let guard_expr = statement_expr(guard.statement())?;
            let Expression::If {
                condition,
                then_branch,
                else_branch: None,
                ..
            } = expr(guard_expr)?
            else {
                return None;
            };
            let operand = if negated {
                let Expression::Prefix {
                    operator: PrefixOperator::Not,
                    operand,
                    ..
                } = expr(cond)?
                else {
                    return None;
                };
                id(*operand)
            } else {
                cond
            };
            if guard.source_unit() != unit_id
                || id(*condition) != cond
                || name(operand)? != result
                || branch_expr(*then_branch)? != print
            {
                return None;
            }
            let (receiver_loan, receiver_end, key_end, action_end) = site.checked_rows();
            for (loan, operand) in [
                (receiver_loan, receiver),
                (key_end, key),
                (action_end, action),
            ] {
                if loan.call() != call
                    || loan.argument() != operand
                    || loan.kind() != LoanKind::Shared
                {
                    return None;
                }
            }
            if !matches!(receiver_loan.target(),UnitLoanTarget::Place(p) if p.is_root()&&p.root()==table)
                || key_end.target() != &UnitLoanTarget::Temporary(key)
                || !matches!(action_end.target(),UnitLoanTarget::Place(p) if p.is_root()&&p.root()==selected)
                || receiver_end.call() != call
                || receiver_end.source() != UnitCallReceiverOrigin::Expression(receiver)
                || receiver_end.kind() != UnitReceiverOwnershipKind::SharedLoan
                || receiver_end.receiver_type() != map_ty
                || receiver_end.is_receiver_reservation()
                || receiver_end.activation_point().is_some()
                || !matches!(receiver_end.target(),UnitReceiverOwnershipTarget::Place(p) if p.is_root()&&p.root()==table)
            {
                return None;
            }
            let (registered, removed) = site.retirement();
            if registered != removed
                || registered
                    != &[
                        UnitIterationCleanupAction::EndReceiverLoan(receiver_end.clone()),
                        UnitIterationCleanupAction::EndCallLoan(key_end.clone()),
                        UnitIterationCleanupAction::EndCallLoan(action_end.clone()),
                    ]
            {
                return None;
            }
        }
        let (skips, selected_drop, roots) = receipt.drops();
        let holder_symbols = receipt
            .holders()
            .each_ref()
            .map(|holder| holder.identities().1);
        if holder_symbols[0] == holder_symbols[1]
            || selected_drop.target() != UnitDropTarget::Named(selected)
            || selected_drop.point() != UnitDropPoint::CallReturn(receipt.sites()[2].call().1)
        {
            return None;
        }
        for index in 0..2 {
            let (root, stmt, call, read) = receipt.roots()[index].identities();
            if statement_expr(stmt.statement())? != call
                || name(read)? != root
                || stmt.source_unit() != unit_id
                || roots[index].target() != UnitDropTarget::Named(root)
                || roots[index].point() != UnitDropPoint::CallReturn(call)
                || skips[index].target() != UnitDropTarget::Named(holder_symbols[1 - index])
                || skips[index].point()
                    != (UnitDropPoint::BranchEntry {
                        control: split,
                        branch: index,
                    })
            {
                return None;
            }
        }
        // Exact original rows, not inferred source ends. At most one receipt
        // per Unit; table scans happen once for its sole ordinary source.
        let expected = [skips[0], skips[1], selected_drop, roots[0], roots[1]];
        if !self
            .owned
            .drops()
            .iter()
            .filter(|row| {
                row.target() == UnitDropTarget::Named(table)
                    || expected.iter().any(|e| e.target() == row.target())
            })
            .eq(expected.iter())
        {
            return None;
        }
        for site in receipt.sites() {
            let (receiver, receiver_end, key, action) = site.checked_rows();
            let call = site.call().1;
            let actual = self
                .owned
                .loans()
                .iter()
                .filter(|loan| loan.call() == call)
                .collect::<Vec<_>>();
            if actual.len() != 3
                || [receiver, key, action]
                    .iter()
                    .any(|row| actual.iter().filter(|found| *found == row).count() != 1)
                || !self
                    .owned
                    .receiver_facts()
                    .iter()
                    .filter(|row| row.call() == call)
                    .eq([receiver_end])
            {
                return None;
            }
        }
        Some([*first, *second])
    }
}
