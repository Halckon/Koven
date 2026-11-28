//! One checked class factory write; it never substitutes a presence-only When.
use super::*;
use lang_frontend::{
    ownership_checking::UnitDropTarget,
    type_checking::{CallableResultSource, UnitCallTarget, UnitCallableTarget},
};

pub(in crate::ssa::refine) fn owned_class_factory_overwrite_target(
    inputs: &RefineInputs<'_>,
    plan: &UnitNullableWhenOwnershipPlan,
) -> Option<UnitExpressionId> {
    let desc = plan.descriptor();
    let control = desc.expression();
    let symbol = desc.stable_symbol()?;
    let ty = inputs.concrete(desc.inner_type())?;
    let typed = inputs.typed;
    if control.source_unit() != inputs.source_unit
        || symbol.source_unit() != inputs.source_unit
        || desc.source_category() != NullableWhenSubjectCategory::OwnedRoot
        || !plan.uses().is_empty()
        || typed.is_resource_type(ty) != Some(false)
        || !matches!(typed.types().get(ty), Some(UnitTypeKind::Nominal { declaration, arguments })
            if arguments.is_empty() && typed.signatures().declaration(*declaration)
                .and_then(|entry| entry.nominal()).is_some_and(|nominal| nominal.kind() == NominalKind::Class))
    {
        return None;
    }
    let [absent, present] = desc.entries() else {
        return None;
    };
    if !absent.falls_through() || !present.falls_through() {
        return None;
    }
    let ast = inputs.parsed.ast();
    let id = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Statement::ControlBody { elements } = ast
        .statements()
        .get(present.body().statement())
        .ok()?
        .payload()
    else {
        return None;
    };
    let [first, guard] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression } = ast.statements().get(*first).ok()?.payload() else {
        return None;
    };
    let Statement::Expression { expression: guard } = ast.statements().get(*guard).ok()?.payload()
    else {
        return None;
    };
    if !matches!(
        ast.expressions().get(*guard).ok()?.payload(),
        Expression::If {
            else_branch: None,
            ..
        }
    ) {
        return None;
    }
    let Expression::Assignment {
        operator: AssignmentOperator::Assign,
        target,
        value,
        ..
    } = ast.expressions().get(*expression).ok()?.payload()
    else {
        return None;
    };
    let name = ast.expressions().get(*target).ok()?;
    let rhs = ast.expressions().get(*value).ok()?;
    let Expression::Call {
        callee,
        arguments,
        type_arguments,
        ..
    } = rhs.payload()
    else {
        return None;
    };
    if !matches!(name.payload(), Expression::Name)
        || inputs
            .references
            .get(&(name.span().start(), name.span().end()))
            != Some(&symbol)
        || !type_arguments.is_empty()
        || !matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        )
    {
        return None;
    }
    let value_id = id(*value);
    let target_id = id(*target);
    let call = typed.call(value_id)?;
    match (arguments.as_slice(), call.arguments()) {
        ([], []) => {}
        ([argument], [mapped]) => {
            use lang_frontend::parser::IntegerLiteralKind;
            if argument.mode_marker.is_some()
                || argument.named_prefix.is_some()
                || !(matches!(
                    ast.expressions().get(argument.value).ok()?.payload(),
                    Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                ) || safe_int_literal_add(inputs, argument.value, mapped.parameter_type()))
                || mapped.argument_index() != 0
                || mapped.parameter_index() != 0
                || mapped.mode() != lang_frontend::type_checking::ParameterMode::Value
                || mapped.crosses_thread()
                || !matches!(
                    typed.types().get(mapped.parameter_type()),
                    Some(UnitTypeKind::Builtin(BuiltinType::Int))
                )
                || typed.expression_type(id(argument.value)) != Some(mapped.parameter_type())
            {
                return None;
            }
        }
        _ => return None,
    }
    let UnitCallTarget::Declaration(target) = call.target() else {
        return None;
    };
    let site = inputs
        .source_plan
        .call_site(inputs.source_token, value_id)?;
    let dispatch = site.dispatch_key()?;
    if call.receiver().is_some()
        || call.aborts()
        || !call.instance().type_arguments().is_empty()
        || call.result_source() != CallableResultSource::Owned
        || call.borrow_return().is_some()
        || call.range_construction().is_some()
        || inputs.concrete(call.return_type()) != Some(ty)
        || inputs.concrete(typed.expression_type(value_id)?) != Some(ty)
        || typed.expression_falls_through(value_id) != Some(true)
        || !site.delegation().is_empty()
        || dispatch.target() != UnitCallableTarget::Declaration(target)
        || !inputs.function_ids.contains_key(dispatch)
    {
        return None;
    }
    let mut uses = inputs.nullable_when_uses(control);
    let write = uses.next()?;
    if uses.next().is_some()
        || write.expression() != target_id
        || write.reference() != target_id
        || write.control() != control
        || write.symbol() != symbol
        || write.subject() != desc.subject()
        || write.body() != present.body()
        || write.entry_index() != 1
        || Some(write.source_generation()) != desc.source_generation()
    {
        return None;
    }
    let index = inputs.drop_index?;
    let assignment = index.indexed_assignment(id(*expression), typed.assignments())?;
    if assignment.target() != target_id
        || assignment.value() != value_id
        || assignment.operator() != AssignmentOperator::Assign
        || assignment.target_type() != desc.nullable_type()
        || !assignment.falls_through()
    {
        return None;
    }

    // Authenticate only the old facts already consumed by the unchanged emitter.
    // Subject retirement is the existing ASAP frontier; RHS-local retirement is
    // evaluated in the ordinary assignment path. Never accept arm-entry retirement.
    let facts = inputs.owned.drops();
    let unsupported = UnitDropPoint::BranchEntry { control, branch: 1 };
    let mut origins = [
        UnitDropPoint::AfterExpression(desc.subject()),
        UnitDropPoint::CallReturn(value_id),
        UnitDropPoint::AfterExpression(value_id),
        unsupported,
    ]
    .into_iter()
    .flat_map(|point| {
        index
            .emission_rows(point, facts)
            .iter()
            .filter_map(move |&row| {
                let drop = facts.get(row)?;
                (drop.target() == UnitDropTarget::Named(symbol))
                    .then_some((point, drop.value_origin()))
            })
    });
    let (frontier, origin) = origins.next()?;
    if frontier == unsupported
        || origins.next().is_some()
        || origin.source_id() != rhs.span().source_id()
        || origin.end() > rhs.span().start()
    {
        return None;
    }
    Some(target_id)
}

fn safe_int_literal_add(
    inputs: &RefineInputs<'_>,
    argument: lang_frontend::ast::ExpressionId,
    int: lang_frontend::type_checking::UnitTypeId,
) -> bool {
    use lang_frontend::{
        parser::{BinaryOperator, IntegerLiteralKind},
        type_checking::integer_literal_magnitude,
    };
    let ast = inputs.parsed.ast();
    let Ok(argument) = ast.expressions().get(argument) else {
        return false;
    };
    let Expression::Binary {
        operator: BinaryOperator::Add,
        left,
        right,
        ..
    } = argument.payload()
    else {
        return false;
    };
    let magnitude = |id| {
        let expr = ast.expressions().get(id).ok()?;
        let Expression::Literal(LiteralKind::Integer(kind @ IntegerLiteralKind::Unsuffixed)) =
            expr.payload()
        else {
            return None;
        };
        if inputs
            .typed
            .expression_type(UnitExpressionId::new(inputs.source_unit, id))
            != Some(int)
        {
            return None;
        }
        i32::try_from(integer_literal_magnitude(
            inputs.sources.slice(expr.span()).ok()?,
            *kind,
        )?)
        .ok()
    };
    magnitude(*left)
        .zip(magnitude(*right))
        .and_then(|(left, right)| left.checked_add(right))
        .is_some()
}
