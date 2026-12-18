//! A source nomination is not authorization to forward physical backing.
use super::*;
use lang_frontend::{name_resolution::DeclarationId, type_checking::UnitCallTarget};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa::unit_plan) struct Nomination {
    pub(in crate::ssa::unit_plan) ingress: Delivery,
    pub(in crate::ssa::unit_plan) forward: UnitExpressionId,
    pub(in crate::ssa::unit_plan) terminal: DeclarationId,
    pub(in crate::ssa::unit_plan) terminal_worker: Worker,
}

pub(in crate::ssa::unit_plan) fn nominate<'a>(
    proof: &CheckedSource<'_>,
    ingress: &UnitCallDescriptor,
    relay: &UnitFunctionTemplate,
    parsed: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    mut terminal_template: impl FnMut(
        DeclarationId,
    ) -> Option<(&'a UnitFunctionTemplate, &'a ParsedFile)>,
) -> Option<Nomination> {
    let typed = proof.typed;
    let owned = proof.owned;
    let UnitCallableTarget::Declaration(relay_name) = relay.target else {
        return None;
    };
    let signature = unit_callable_signature(typed, relay.target)?;
    let [parameter] = signature.parameters() else {
        return None;
    };
    let formal = parameter.symbol()?;
    if formal.source_unit() != relay.source_unit
        || parameter.mode() != ParameterMode::Value
        || !unique_ingress(proof, names, proof.parsed, relay_name, ingress.expression())
    {
        return None;
    }
    let ast = parsed.ast();
    let Item::Function { form, .. } = ast.items().get(relay.item).ok()?.payload() else {
        return None;
    };
    let body = match form {
        FunctionForm::ImplicitUnitBlock(body)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(body),
            ..
        } => *body,
        _ => return None,
    };
    let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
        return None;
    };
    let [only] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression } = ast.statements().get(*only).ok()?.payload() else {
        return None;
    };
    let Expression::Call {
        callee, arguments, ..
    } = ast.expressions().get(*expression).ok()?.payload()
    else {
        return None;
    };
    let [operand] = arguments.as_slice() else {
        return None;
    };
    if operand.mode_marker.is_some()
        || operand.named_prefix.is_some()
        || !matches!(
            ast.expressions().get(operand.value).ok()?.payload(),
            Expression::Name
        )
        || !matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        )
    {
        return None;
    }
    let forward = UnitExpressionId::new(relay.source_unit, *expression);
    let actual = UnitExpressionId::new(relay.source_unit, operand.value);
    let descriptor = typed.call(forward)?;
    let UnitCallTarget::Declaration(terminal) = descriptor.target() else {
        return None;
    };
    if terminal == relay_name || !unique_ingress(proof, names, parsed, terminal, forward) {
        return None;
    }
    let (target, parsed) = terminal_template(terminal)?;
    let terminal_worker = worker(target, parsed, typed, owned, proof.evidence, names)?;
    let [mapping] = descriptor.arguments() else {
        return None;
    };
    if terminal_worker.owners() != 1
        || terminal_worker.invariant_provider.is_some()
        || descriptor.receiver().is_some()
        || descriptor.borrow_return().is_some()
        || descriptor.aborts()
        || !descriptor.instance().type_arguments().is_empty()
        || !is_unit(typed, descriptor.return_type())
        || (
            mapping.argument_index(),
            mapping.parameter_index(),
            mapping.mode(),
        ) != (0, 0, ParameterMode::Value)
        || mapping.crosses_thread()
        || mapping.parameter_type() != parameter.ty()
        || typed.symbol_type(terminal_worker.formal) != Some(parameter.ty())
        || typed.expression_type(actual) != Some(parameter.ty())
        || typed.expression_falls_through(actual) != Some(true)
        || !owned.call_argument_completed(actual)
        || !matches!(owned.callable_origin(actual).map(|fact| fact.origin()),
            Some(UnitCallableOrigin::Parameter(symbol)) if symbol == formal)
        || owned
            .drops()
            .iter()
            .any(|drop| drop.target() == UnitDropTarget::Named(formal))
    {
        return None;
    }
    let movement = proof
        .evidence
        .unique_move(owned.value_deliveries(), (forward, actual))?;
    if movement.kind() != UnitValueDeliveryKind::Move
        || movement.parameter_span() != Some(terminal_worker.parameter_span)
        || !movement
            .place()
            .is_some_and(|place| place.is_root() && place.root() == formal)
    {
        return None;
    }
    // Sole positional ingress description; never published as a terminal worker.
    let ingress_slot = Worker {
        formal,
        invoke: forward,
        parameter_span: parameter.span(),
        invariant_provider: None,
        second: None,
        locals: None,
        rhs: None,
        nested: None,
    };
    let ingress = delivery(proof, ingress, ingress_slot, 0, names)?;
    ingress.scalar_snapshot?;
    Some(Nomination {
        ingress,
        forward,
        terminal,
        terminal_worker,
    })
}

fn unique_ingress(
    proof: &CheckedSource<'_>,
    names: &ValidatedCompilationUnitNames,
    parsed: &ParsedFile,
    callee: DeclarationId,
    expected: UnitExpressionId,
) -> bool {
    use lang_frontend::name_resolution::UnitReferenceTarget;
    let target = UnitCallTarget::Declaration(callee);
    let mut calls = proof
        .typed
        .calls()
        .iter()
        .filter(|call| call.target() == target);
    if !calls
        .next()
        .is_some_and(|call| call.expression() == expected)
        || calls.next().is_some()
        || proof.owned.call_may_dispatch(expected) != Some(true)
    {
        return false;
    }
    let exact_name = || {
        let ast = parsed.ast();
        let Expression::Call { callee, .. } =
            ast.expressions().get(expected.expression()).ok()?.payload()
        else {
            return None;
        };
        let node = ast.expressions().get(*callee).ok()?;
        matches!(node.payload(), Expression::Name).then_some((
            UnitExpressionId::new(expected.source_unit(), *callee),
            node.span(),
        ))
    };
    let Some((name, span)) = exact_name() else {
        return false;
    };
    let names = names.names();
    let Some(symbol) = names.declaration_symbol(callee) else {
        return false;
    };
    if names.references().iter().any(|reference| {
        let aliases = match reference.target() {
            UnitReferenceTarget::Declaration(candidate) => *candidate == callee,
            UnitReferenceTarget::OverloadSet(candidates) => candidates.contains(&callee),
            UnitReferenceTarget::Symbol(candidate) => *candidate == symbol,
            UnitReferenceTarget::Symbols(candidates) => candidates.contains(&symbol),
            _ => false,
        };
        aliases && (reference.source_unit(), reference.span()) != (expected.source_unit(), span)
    }) {
        return false;
    }
    proof.owned.callable_origins().is_some_and(|origins| {
        !origins.iter().any(|fact| {
            fact.origin()
                == UnitCallableOrigin::KnownFunction(UnitCallableTarget::Declaration(callee))
                && fact.expression() != name
        })
    })
}
