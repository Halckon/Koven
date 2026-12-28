//! Validate a same-transaction invariant outer's exact authored preheader and post-row.
use super::*;
use lang_frontend::ownership_checking::{
    LoanKind, MixedLoopInvariantOuter, MixedLoopOuterBorrow, MixedLoopPlan, UnitLoanTarget,
};

pub(in super::super) struct InvariantOuter {
    pub(in super::super) root: UnitSymbolId,
    pub(in super::super) formation: UnitExpressionId,
    pub(in super::super) marker: Span,
    pub(in super::super) formation_span: Span,
    pub(in super::super) resource: lang_frontend::type_checking::UnitTypeId,
    pub(in super::super) post: UnitDropFact,
    pub(in super::super) ordinal: usize,
    pub(in super::super) returned: Option<(UnitDropFact, usize)>,
    pub(in super::super) common_borrow: Option<CommonBorrow>,
}

pub(in super::super) struct CommonBorrow {
    pub(in super::super) callee: FunctionId,
    pub(in super::super) call_span: Span,
    pub(in super::super) argument_span: Span,
}

impl InvariantOuter {
    pub(super) fn checked(
        input: &RefineInputs<'_>,
        plan: &MixedLoopPlan,
        outer: &MixedLoopInvariantOuter,
        function_body: StatementId,
        caller: DeclarationId,
    ) -> Option<Self> {
        let root = outer.symbol();
        let formed = outer.formation();
        let marker = outer.declaration();
        let resource = outer.resource();
        let post = outer.post_drop();
        let returned = outer.return_drop();
        let source = input.source_unit;
        let (carrier, carrier_birth, _, carrier_type) = plan.generation;
        if outer.function_body() != UnitStatementId::new(source, function_body)
            || root.source_unit() != source
            || formed.source_unit() != source
            || marker.source_id() != input.parsed.source_id()
            || root == carrier
            || formed == carrier_birth
            || resource != carrier_type
            || !match plan.transfer {
                MixedLoopTransfer::Continue => outer.break_exit().is_none() && returned.is_none(),
                MixedLoopTransfer::Break => {
                    returned.is_none()
                        && outer.break_exit()
                            == Some((plan.loop_scope.0, plan.loop_scope.1, plan.guard.3))
                }
                MixedLoopTransfer::Return => {
                    outer.break_exit().is_none()
                        && outer.common_borrow().is_none()
                        && returned.is_some_and(|row| {
                            row.point() == UnitDropPoint::ControlTransfer(plan.guard.3)
                                && row.target() == UnitDropTarget::Named(root)
                                && row.value_origin() == marker
                                && !row.is_conditional_temporary()
                        })
                }
            }
            || (!plan.has_invariant_peer_compound()
                && (plan.retained_callback.is_some()
                    || plan.ordered_peer.is_some()
                    || plan.same_round_peers().is_some()
                    || !match plan.transfer {
                        MixedLoopTransfer::Return => {
                            plan.actions[0].is_empty() && plan.actions[1].len() == 2
                        }
                        _ => plan.actions.iter().all(Vec::is_empty),
                    }))
            || post.point() != UnitDropPoint::AfterStatement(outer.function_body())
            || post.target() != UnitDropTarget::Named(root)
            || post.value_origin() != marker
            || input.typed.symbol_type(root) != Some(resource)
            || input.typed.expression_type(formed) != Some(resource)
            || input.typed.is_resource_type(resource) != Some(true)
            || input.typed.construction(formed)?.result_type() != resource
        {
            return None;
        }
        let ast = input.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(function_body).ok()?.payload()
        else {
            return None;
        };
        let loop_row = ast.statements().get(plan.loop_scope.0.statement()).ok()?;
        let loop_index = elements
            .iter()
            .position(|stmt| *stmt == plan.loop_scope.0.statement())?;
        let names = input
            .names
            .names()
            .source_units()
            .iter()
            .find(|row| row.source_unit() == source)?;
        let symbol = names.resolution().symbols().get(root.symbol().index())?;
        if symbol.id() != root.symbol()
            || symbol.span() != marker
            || symbol.kind() != SymbolKind::Variable
            || symbol.is_synthetic()
        {
            return None;
        }
        let mut uses = input.names.names().references().iter().filter(|reference| {
            reference.source_unit() == source
                && matches!(reference.target(), lang_frontend::name_resolution::UnitReferenceTarget::Symbol(actual) if *actual == root)
                && contains(loop_row.span(), reference.span())
        });
        let common_borrow = match outer.common_borrow() {
            None if uses.next().is_none() => None,
            Some(receipt) => {
                let checked = CommonBorrow::checked(input, plan, receipt, root, resource, caller)?;
                if uses
                    .next()
                    .is_none_or(|reference| reference.span() != checked.argument_span)
                    || uses.next().is_some()
                {
                    return None;
                }
                Some(checked)
            }
            _ => return None,
        };
        let mut births = elements[..loop_index].iter().filter_map(|stmt| {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(*stmt).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name: NameMarker::Present(name),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            (*name == marker && *initializer == formed.expression()).then_some(())
        });
        births.next()?;
        if births.next().is_some() {
            return None;
        }
        let formation_span = ast.expressions().get(formed.expression()).ok()?.span();
        if formation_span.source_id() != marker.source_id()
            || !(marker.end() <= formation_span.start()
                && formation_span.end() <= loop_row.span().start())
        {
            return None;
        }
        let mut rows = input
            .owned
            .drops()
            .iter()
            .enumerate()
            .filter(|(_, row)| row.target() == post.target());
        let returned = match returned {
            Some(expected) => {
                let (ordinal, row) = rows.next()?;
                if *row != expected {
                    return None;
                }
                Some((expected, ordinal))
            }
            None => None,
        };
        let (ordinal, row) = rows.next()?;
        if row != &post || rows.next().is_some() {
            return None;
        }
        Some(Self {
            root,
            formation: formed,
            marker,
            formation_span,
            resource,
            post,
            ordinal,
            returned,
            common_borrow,
        })
    }
}

impl CommonBorrow {
    fn checked(
        input: &RefineInputs<'_>,
        plan: &MixedLoopPlan,
        receipt: &MixedLoopOuterBorrow,
        root: UnitSymbolId,
        resource: lang_frontend::type_checking::UnitTypeId,
        caller: DeclarationId,
    ) -> Option<Self> {
        let call = receipt.call();
        let argument = receipt.argument();
        let callee = receipt.callee();
        let loan = receipt.loan();
        let source = input.source_unit;
        let ast = input.parsed.ast();
        if !matches!(
            plan.transfer,
            MixedLoopTransfer::Continue | MixedLoopTransfer::Break
        ) || call.source_unit() != source
            || argument.source_unit() != source
            || loan.call() != call
            || loan.argument() != argument
            || loan.kind() != LoanKind::Shared
            || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == root)
        {
            return None;
        }
        let call_node = ast.expressions().get(call.expression()).ok()?;
        let arg_node = ast.expressions().get(argument.expression()).ok()?;
        let call_span = call_node.span();
        let argument_span = arg_node.span();
        let Expression::Call { arguments, .. } = call_node.payload() else {
            return None;
        };
        let [actual] = arguments.as_slice() else {
            return None;
        };
        let descriptor = input.typed.call(call)?;
        let [formal] = descriptor.arguments() else {
            return None;
        };
        let declaration = input
            .names
            .names()
            .index()
            .declarations()
            .get(callee.index())?;
        let unit = input.typed.types().builtin(BuiltinType::Unit)?;
        if actual.value != argument.expression()
            || actual.named_prefix.is_some()
            || actual.mode_marker.is_some()
            || !matches!(arg_node.payload(), Expression::Name)
            || input
                .references
                .get(&(argument_span.start(), argument_span.end()))
                != Some(&root)
            || input.typed.expression_type(argument) != Some(resource)
            || declaration.id() != callee
            || declaration.source_unit() != source
            || declaration.kind() != SymbolKind::Function
            || descriptor.expression() != call
            || descriptor.target() != UnitCallTarget::Declaration(callee)
            || descriptor.receiver().is_some()
            || descriptor.borrow_return().is_some()
            || descriptor.aborts()
            || !descriptor.instance().type_arguments().is_empty()
            || descriptor.return_type() != unit
            || formal.argument_index() != 0
            || formal.parameter_index() != 0
            || formal.mode() != ParameterMode::Borrow
            || formal.category() != ExpressionCategory::Place
            || formal.parameter_type() != resource
            || formal.crosses_thread()
            || !input.owned.call_site_was_entered(call)
            || input.owned.call_may_dispatch(call) != Some(true)
            || !input.owned.call_argument_completed(argument)
            || input.typed.expression_falls_through(call) != Some(true)
        {
            return None;
        }
        // The call must be the actual standalone element on the common tail,
        // between the authored carrier split and the authenticated jump guard.
        let (Statement::Block { elements } | Statement::ControlBody { elements }) = ast
            .statements()
            .get(plan.loop_scope.2.statement())
            .ok()?
            .payload()
        else {
            return None;
        };
        let unique = |expression: UnitExpressionId| {
            let mut rows = elements.iter().enumerate().filter(|(_, stmt)| {
                ast.statements().get(**stmt).is_ok_and(|node| matches!(node.payload(), Statement::Expression { expression: actual } if *actual == expression.expression()))
            });
            let (index, _) = rows.next()?;
            rows.next().is_none().then_some(index)
        };
        if !(unique(plan.split.0)? < unique(call)? && unique(call)? < unique(plan.guard.0)?) {
            return None;
        }
        let point = UnitDropPoint::CallReturn(call);
        let mut loans = input.owned.loans().iter().filter(|row| row.call() == call);
        let mut ends = input
            .owned
            .direct_call_loan_ends()
            .iter()
            .filter(|row| row.loan().call() == call || row.point() == point);
        let end = receipt.completed_end()?;
        // The same nonce-bound scoped receipt carries the exact completed
        // planner end. A deferred ordinary product intentionally omits it;
        // any ordinary duplicate or disagreement is still inadmissible.
        if loans.next()? != loan
            || loans.next().is_some()
            || ends.next().is_some_and(|ordinary| ordinary != end)
            || ends.next().is_some()
            || end.loan() != loan
            || end.point() != point
            || end.preceding_drops() != 0
            || end.preceding_call_loan_ends() != 0
            || input.owned.drops().iter().any(|row| row.point() == point)
        {
            return None;
        }
        let token = input.source_plan.checked_registered_direct_source(
            caller,
            input.source_token,
            call,
            callee,
        )?;
        let callee = *input.function_ids.get(input.source_plan.source(token)?)?;
        Some(Self {
            callee,
            call_span,
            argument_span,
        })
    }
}
