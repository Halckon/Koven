//! Sealed direct transfer of one environment-free owned callable.
use super::*;
use lang_frontend::{
    ast::ItemId,
    ownership_checking::{UnitDropFact, UnitDropPoint, UnitThinOwnedDelivery},
    parser::{FunctionBody, FunctionForm, NameMarker},
    type_checking::CallableResultSource,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct ThinOwnedWorker {
    pub(in crate::ssa) caller: SourceToken,
    pub(in crate::ssa) delivery: UnitThinOwnedDelivery,
    pub(in crate::ssa) token: CallableToken,
    pub(in crate::ssa) item: ItemId,
    pub(in crate::ssa) exit: ThinOwnedExit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) enum ThinOwnedExit {
    Terminal {
        invocation: UnitExpressionId,
        span: Span,
        drop_ordinal: usize,
        drop: UnitDropFact,
    },
    Relay {
        forward: UnitThinOwnedDelivery,
        span: Span,
    },
}

impl ThinOwnedExit {
    pub(in crate::ssa) fn site(self) -> UnitExpressionId {
        match self {
            Self::Terminal { invocation, .. } => invocation,
            Self::Relay { forward, .. } => forward.call(),
        }
    }
}

impl UnitCallablePlan {
    pub(in crate::ssa) fn thin_owned_worker(
        &self,
        key: &UnitFunctionInstanceKey,
    ) -> Option<&ThinOwnedWorker> {
        self.thin_owned_workers.get(key)
    }

    pub(in crate::ssa) fn thin_owned_site(
        &self,
        caller: SourceToken,
        call: UnitExpressionId,
    ) -> Option<&ThinOwnedWorker> {
        let route = self.call_site(caller, call)?;
        let worker = self.thin_owned_worker(route.dispatch_key()?)?;
        (worker.caller == caller && worker.delivery.call() == call && route.delegation().is_empty())
            .then_some(worker)
    }

    pub(in crate::ssa) fn requires_thin_owned(&self, caller: SourceToken) -> bool {
        self.thin_owned_callers.contains(&caller)
            || self
                .source(caller)
                .is_some_and(|key| self.thin_owned_worker(key).is_some())
    }
}

impl CallablePlanner<'_> {
    pub(super) fn plan_thin_owned(
        &mut self,
        caller: SourceToken,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        call: &UnitCallDescriptor,
        resolved: &mut ResolvedUnitCallInstance,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let site = call.expression();
        let direct = self.owned.thin_owned_delivery_at(site).copied();
        let forwarded = self.owned.thin_owned_forward_at(site).copied();
        let (delivery, from) = match (direct, forwarded) {
            (None, None) => return Ok(false),
            (Some(receipt), None) => (receipt, None),
            (None, Some(receipt)) => {
                let source = self
                    .plan
                    .source(caller)
                    .and_then(|key| self.plan.thin_owned_worker(key))
                    .copied()
                    .ok_or_else(|| lowering_error(LoweringErrorKind::UnsupportedNode, span))?;
                let (source_decl, source_formal) = source.delivery.destination();
                if !matches!(source.exit, ThinOwnedExit::Relay { forward, .. } if forward == receipt)
                    || receipt.result_type() != source.delivery.result_type()
                    || receipt.relay_source()
                        != Some((
                            source.delivery.call(),
                            source.delivery.argument(),
                            source_decl,
                            source_formal,
                        ))
                {
                    return Err(lowering_error(LoweringErrorKind::MissingFact, span));
                }
                (receipt, Some(source))
            }
            (Some(_), Some(_)) => {
                return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
            }
        };
        let miss = || lowering_error(LoweringErrorKind::MissingFact, span);
        let refused = || lowering_error(LoweringErrorKind::UnsupportedNode, span);
        let (declaration, symbol) = delivery.destination();
        let argument = delivery.argument();
        let destination = resolved.key();
        let caller_key = self.plan.source(caller).ok_or_else(miss)?;
        let template = self
            .by_target
            .get(&destination.target())
            .and_then(|index| self.templates.get(*index))
            .ok_or_else(miss)?;
        let [mapping] = call.arguments() else {
            return Err(miss());
        };
        if delivery.call() != site
            || argument.source_unit() != site.source_unit()
            || caller_key.is_specialized() != from.is_some()
            || caller_key.deinit_owner().is_some()
            || caller_key.target() == destination.target()
            || !substitutions.is_empty()
            || destination != &UnitFunctionInstanceKey::for_entry(declaration)
            || !resolved.delegation().is_empty()
            || call.target() != UnitCallTarget::Declaration(declaration)
            || (
                mapping.argument_index(),
                mapping.parameter_index(),
                mapping.mode(),
            ) != (0, 0, ParameterMode::Value)
            || call.receiver().is_some()
            || call.result_source() != CallableResultSource::Owned
            || call.return_type() != delivery.result_type()
            || call.aborts()
            || self.owned.call_may_dispatch(site) != Some(true)
            || !self.owned.call_argument_completed(argument)
            || self.typed.expression_falls_through(argument) != Some(true)
            || self.owned.captures_of(argument).next().is_some()
            || !match from {
                None => matches!(self.owned.callable_origin(argument).map(|fact| fact.origin()),
                    Some(UnitCallableOrigin::Lambda(at)) if at == argument),
                Some(source) => {
                    matches!(self.owned.callable_origin(argument).map(|fact| fact.origin()),
                    Some(UnitCallableOrigin::Parameter(formal)) if formal == source.delivery.destination().1)
                        && caller_key.callable_arguments() == [(0, source.token)]
                }
            }
            || self.plan.call_site(caller, site).is_some()
        {
            return Err(miss());
        }
        let parsed = self
            .parsed
            .get(site.source_unit().index())
            .ok_or_else(miss)?;
        let caller_template = self
            .by_target
            .get(&caller_key.target())
            .and_then(|index| self.templates.get(*index))
            .ok_or_else(miss)?;
        if caller_template.source_unit != site.source_unit()
            || self
                .owned
                .requires_named_owned_body(lang_frontend::type_checking::UnitItemId::new(
                    site.source_unit(),
                    caller_template.item,
                ))
            || !linear_caller_site(parsed, caller_template.item, site.expression())
        {
            return Err(refused());
        }
        let outer = parsed
            .ast()
            .expressions()
            .get(site.expression())
            .map_err(|_| miss())?;
        let Expression::Call { arguments, .. } = outer.payload() else {
            return Err(miss());
        };
        let [operand] = arguments.as_slice() else {
            return Err(miss());
        };
        if operand.value != argument.expression()
            || parsed
                .ast()
                .expressions()
                .get(operand.value)
                .map_err(|_| miss())?
                .span()
                != delivery.origin()
        {
            return Err(miss());
        }

        let callee = self
            .parsed
            .get(template.source_unit.index())
            .ok_or_else(miss)?;
        let Item::Function {
            parameters,
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Expression { expression, .. },
                    ..
                },
            ..
        } = callee
            .ast()
            .items()
            .get(template.item)
            .map_err(|_| miss())?
            .payload()
        else {
            return Err(refused());
        };
        let [parameter] = parameters.as_slice() else {
            return Err(refused());
        };
        let NameMarker::Present(marker) = parameter.name else {
            return Err(refused());
        };
        let inner_node = callee
            .ast()
            .expressions()
            .get(*expression)
            .map_err(|_| miss())?;
        let Expression::Call {
            callee: reference,
            arguments,
            ..
        } = inner_node.payload()
        else {
            return Err(refused());
        };
        let name = callee
            .ast()
            .expressions()
            .get(*reference)
            .map_err(|_| miss())?;
        let invocation = UnitExpressionId::new(template.source_unit, *expression);
        let inner = self.typed.call(invocation).ok_or_else(refused)?;
        let signature =
            unit_callable_signature(self.typed, destination.target()).ok_or_else(miss)?;
        let [formal] = signature.parameters() else {
            return Err(miss());
        };
        let result_type = delivery.result_type();
        if symbol.source_unit() != template.source_unit
            || formal.symbol() != Some(symbol)
            || formal.mode() != ParameterMode::Value
            || mapping.parameter_type() != formal.ty()
            || self.typed.expression_type(argument) != Some(formal.ty())
            || !matches!(self.typed.types().get(formal.ty()), Some(UnitTypeKind::Function {
                move_only: true, parameters, return_type
            }) if parameters.is_empty() && *return_type == result_type)
            || inner.return_type() != result_type
            || signature.return_type() != result_type
            || signature.result_source() != CallableResultSource::Owned
            || call.return_type() != result_type
            || !matches!(name.payload(), Expression::Name)
            || inner.receiver().is_some()
            || inner.result_source() != CallableResultSource::Owned
            || inner.aborts()
            || self.owned.call_may_dispatch(invocation) != Some(true)
        {
            return Err(refused());
        }
        let exit = if inner.target() == UnitCallTarget::FunctionValue {
            if !arguments.is_empty()
                || !inner.arguments().is_empty()
                || !matches!(self.owned.callable_origin(UnitExpressionId::new(template.source_unit, *reference))
                    .map(|fact| fact.origin()), Some(UnitCallableOrigin::Parameter(actual)) if actual == symbol)
            {
                return Err(refused());
            }
            let (drop_ordinal, drop) = self
                .scoped_evidence
                .unique_named_row(self.owned.drops(), symbol)
                .ok_or_else(refused)?;
            // An unknown owning function formal is conservatively lexical in
            // a resource-bearing Unit. This exact expression body evaluates
            // and delivers its result before the ControlTransfer cleanup;
            // both points retire the same sole formal before its Return.
            if !matches!(drop.point(),
                UnitDropPoint::CallReturn(at) | UnitDropPoint::ControlTransfer(at)
                    if at == invocation)
                || drop.value_origin() != marker
                || drop.is_conditional_temporary()
            {
                return Err(refused());
            }
            ThinOwnedExit::Terminal {
                invocation,
                span: inner_node.span(),
                drop_ordinal,
                drop: *drop,
            }
        } else {
            // Only an original formation may reach a relay. The next callable
            // must pass the ordinary terminal proof before either body is emitted.
            let Some(forward) = self.owned.thin_owned_forward_at(invocation).copied() else {
                return Err(refused());
            };
            if from.is_some()
                || forward.result_type() != result_type
                || forward.relay_source() != Some((site, argument, declaration, symbol))
                || inner.target() != UnitCallTarget::Declaration(forward.destination().0)
                || !matches!(arguments.as_slice(), [operand] if operand.value == forward.argument().expression())
                || self.owned.has_named_drop(symbol)
            {
                return Err(refused());
            }
            ThinOwnedExit::Relay {
                forward,
                span: inner_node.span(),
            }
        };
        let item = template.item;
        let token = match from {
            Some(source) => source.token,
            None => self.origin(caller, substitutions, argument, pending, delivery.origin())?
                .filter(|token| matches!(self.plan.callable(*token), Some(CallableKey::Lambda { owner, expression })
                    if *owner == caller && *expression == argument))
                .ok_or_else(miss)?,
        };
        if matches!(exit, ThinOwnedExit::Relay { .. })
            && !self.plan.thin_owned_declarations.insert(declaration)
        {
            return Err(refused());
        }
        resolved.key.callable_arguments.push((0, token));
        self.plan
            .record_checked_route(caller, site, resolved, true, span)?;
        self.plan.thin_owned_workers.insert(
            resolved.key().clone(),
            ThinOwnedWorker {
                caller,
                delivery,
                token,
                item,
                exit,
            },
        );
        self.plan.thin_owned_callers.insert(caller);
        Ok(true)
    }
}

// The one delivered formation lives in the immediate body, never a loop,
// conditional, lambda or forwarded argument in a different scope.
fn linear_caller_site(
    parsed: &ParsedFile,
    item: ItemId,
    call: lang_frontend::ast::ExpressionId,
) -> bool {
    let ast = parsed.ast();
    let Ok(function) = ast.items().get(item) else {
        return false;
    };
    let Item::Function { form, .. } = function.payload() else {
        return false;
    };
    let block = match form {
        FunctionForm::Explicit {
            body: FunctionBody::Expression { expression, .. },
            ..
        } => return expr_contains_linear_call(parsed, *expression, call),
        FunctionForm::Explicit {
            body: FunctionBody::Block(block),
            ..
        }
        | FunctionForm::ImplicitUnitBlock(block) => *block,
        _ => return false,
    };
    let Ok(body) = ast.statements().get(block) else {
        return false;
    };
    let Statement::Block { elements } = body.payload() else {
        return false;
    };
    elements.iter().any(|&statement| {
        let Ok(stmt) = ast.statements().get(statement) else {
            return false;
        };
        match stmt.payload() {
            Statement::Expression { expression } => {
                expr_contains_linear_call(parsed, *expression, call)
            }
            Statement::LocalVariable { declaration } => {
                ast.items().get(*declaration).is_ok_and(|item| {
                    matches!(item.payload(), Item::Variable { initializer, .. }
                        if expr_contains_linear_call(parsed, *initializer, call))
                })
            }
            _ => false,
        }
    })
}

fn expr_contains_linear_call(
    parsed: &ParsedFile,
    current: lang_frontend::ast::ExpressionId,
    target: lang_frontend::ast::ExpressionId,
) -> bool {
    if current == target {
        return true;
    }
    let Ok(node) = parsed.ast().expressions().get(current) else {
        return false;
    };
    use lang_frontend::parser::{BinaryOperator, StringPart};
    match node.payload() {
        Expression::Group { expression }
        | Expression::Prefix {
            operand: expression,
            ..
        }
        | Expression::Cast { expression, .. }
        | Expression::TypeTest { expression, .. }
        | Expression::NonNullAssert {
            operand: expression,
            ..
        }
        | Expression::Return {
            value: Some(expression),
            ..
        } => expr_contains_linear_call(parsed, *expression, target),
        Expression::Member {
            receiver,
            safe: false,
            ..
        } => expr_contains_linear_call(parsed, *receiver, target),
        Expression::Index { receiver, index } => {
            expr_contains_linear_call(parsed, *receiver, target)
                || expr_contains_linear_call(parsed, *index, target)
        }
        Expression::Binary {
            left,
            operator,
            right,
            ..
        } => {
            expr_contains_linear_call(parsed, *left, target)
                || (!matches!(
                    operator,
                    BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr | BinaryOperator::Elvis
                ) && expr_contains_linear_call(parsed, *right, target))
        }
        Expression::String { parts } => parts.iter().any(|part| match part {
            StringPart::Interpolation { expression, .. } => {
                expr_contains_linear_call(parsed, *expression, target)
            }
            StringPart::Text(_) | StringPart::Error(_) => false,
        }),
        Expression::Call {
            callee, arguments, ..
        } => {
            expr_contains_linear_call(parsed, *callee, target)
                || arguments
                    .iter()
                    .any(|arg| expr_contains_linear_call(parsed, arg.value, target))
        }
        Expression::Assignment { value, .. } => expr_contains_linear_call(parsed, *value, target),
        Expression::If { condition, .. } => expr_contains_linear_call(parsed, *condition, target),
        Expression::When {
            subject: Some(subject),
            ..
        } => expr_contains_linear_call(parsed, *subject, target),
        _ => false,
    }
}
