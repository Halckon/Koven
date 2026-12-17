//! Exact static factory and pure request for the bounded resource acquisition site.
use super::*;
use crate::{
    name_resolution::{Namespace, UnitReferenceTarget},
    type_checking::{
        UnitCallArgumentDescriptor, UnitCallDescriptor, UnitConstructionTarget,
        UnitNominalSignature,
    },
};

pub(super) fn accepts(
    checker: &Checker<'_>,
    owner: &UnitNominalSignature,
    callee: ExpressionId,
    call: &UnitCallDescriptor,
    parameter: UnitCallArgumentDescriptor,
    request: UnitExpressionId,
    (formals, requests, observation_binding): (
        &[ValueParameter],
        &mut BTreeMap<UnitExpressionId, bool>,
        Option<UnitSymbolId>,
    ),
) -> Option<()> {
    let typed = checker.typed;
    let ast = checker.parsed.ast().expressions();
    let Expression::Member {
        receiver,
        safe: false,
        ..
    } = ast.get(callee).ok()?.payload()
    else {
        return None;
    };
    let qualifier = ast.get(*receiver).ok()?;
    if !matches!(qualifier.payload(), Expression::Name)
        || !owner.type_parameters().is_empty()
        || !call.instance().type_arguments().is_empty()
    {
        return None;
    }
    let mut owners = checker
        .names
        .references_at(checker.source_unit, qualifier.span())
        .iter()
        .filter(|reference| reference.namespace() == Some(Namespace::Type));
    let Some(UnitReferenceTarget::Declaration(declaration)) = owners.next().map(|row| row.target())
    else {
        return None;
    };
    if *declaration != owner.declaration() || owners.next().is_some() {
        return None;
    }
    let UnitCallTarget::Symbol(target) = call.target() else {
        return None;
    };
    let mut members = owner
        .companion_members()
        .iter()
        .filter(|member| member.target() == UnitCallableTarget::Symbol(target));
    let member = members.next()?;
    let [formal] = member.parameters() else {
        return None;
    };
    let ty = parameter.parameter_type();
    if members.next().is_some()
        || !member.has_body()
        || !member.type_parameters().is_empty()
        || member.receiver().is_some()
        || member.result_source() != CallableResultSource::Owned
        || member.return_type() != call.return_type()
        || formal.mode() != ParameterMode::Borrow
        || formal.ty() != ty
        || typed.expression_type(request) != Some(ty)
        || typed.expression_falls_through(request) != Some(true)
        || typed.copyability(ty) != Copyability::Copyable
        || typed.is_resource_type(ty) != Some(false)
    {
        return None;
    }
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = typed.types().get(ty)?
    else {
        return None;
    };
    let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
    if !arguments.is_empty()
        || nominal.kind() != NominalKind::ValueClass
        || !nominal.type_parameters().is_empty()
        || request.source_unit() != checker.source_unit
    {
        return None;
    }
    match parameter.category() {
        ExpressionCategory::Place => {
            if !matches!(
                ast.get(request.expression()).ok()?.payload(),
                Expression::Name
            ) {
                return None;
            }
            let place = checker.place(request.expression()).ok()??;
            let root = place.root();
            return (place.is_root()
                && typed.symbol_type(root) == Some(ty)
                && (observation_binding == Some(root)
                    || formals.iter().any(|formal| {
                        formal.mode_marker.is_none()
                            && checker.marker_symbol(formal.name) == Some(&root)
                    })))
            .then_some(());
        }
        ExpressionCategory::Temporary => {}
    }
    if typed.construction(request).is_none() {
        let FunctionBody::Expression { expression, .. } = direct_body(checker, request)? else {
            return None;
        };
        let body = checker.unit_expression(*expression);
        // Cache only inert shape eligibility, never a value or call effect.
        // Different invocations keep their own factory/argument/owner IDs.
        if typed.expression_type(body) != Some(ty) {
            return None;
        }
        return requests
            .entry(body)
            .or_insert_with(|| checked_request_tree(checker, body, &[]).is_some())
            .then_some(());
    }
    checked_request_tree(checker, request, formals)
}

// Only a direct, same-source, uninstantiated free function with no inputs.
// Helpers are not inlined or evaluated here. The caller still executes them.
fn direct_body<'a>(checker: &'a Checker<'_>, id: UnitExpressionId) -> Option<&'a FunctionBody> {
    let call = checker.typed.call(id)?;
    let UnitCallTarget::Declaration(target) = call.target() else {
        return None;
    };
    let decl = checker.names.index().declarations().get(target.index())?;
    let ast = checker.parsed.ast();
    let Expression::Call {
        callee,
        arguments,
        type_arguments,
        ..
    } = ast.expressions().get(id.expression()).ok()?.payload()
    else {
        return None;
    };
    if decl.id() != target
        || decl.source_unit() != checker.source_unit
        || id.source_unit() != checker.source_unit
        || call.expression() != id
        || !matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        )
        || !arguments.is_empty()
        || !type_arguments.is_empty()
        || !call.arguments().is_empty()
        || !call.instance().type_arguments().is_empty()
        || call.receiver().is_some()
        || call.aborts()
        || call.result_source() != CallableResultSource::Owned
        || checker.typed.expression_type(id) != Some(call.return_type())
        || checker.typed.expression_falls_through(id) != Some(true)
    {
        return None;
    }
    let Item::Function {
        form: FunctionForm::Explicit { body, .. },
        extension_receiver: None,
        parameters,
        type_parameters,
        ..
    } = ast.items().get(decl.root()).ok()?.payload()
    else {
        return None;
    };
    (parameters.is_empty() && type_parameters.is_empty()).then_some(body)
}

pub(super) fn empty_unit_call(checker: &Checker<'_>, call: ExpressionId) -> bool {
    let id = checker.unit_expression(call);
    let Some(FunctionBody::Block(block)) = direct_body(checker, id) else {
        return false;
    };
    checker.typed.expression_type(id) == checker.typed.types().builtin(BuiltinType::Unit)
        && checker.parsed.ast().statements().get(*block).is_ok_and(
            |row| matches!(row.payload(), Statement::Block { elements } if elements.is_empty()),
        )
}

// Unit construction validation already checks the mapping from source operands
// to declaration fields. Check the concrete owner of each case, and accept only
// inert, ordered, copyable inputs. No arbitrary expression or field read can
// add an observation, an exit or a new cleanup obligation before acquisition.
fn checked_request_tree(
    checker: &Checker<'_>,
    request: UnitExpressionId,
    formals: &[ValueParameter],
) -> Option<()> {
    let typed = checker.typed;
    let ast = checker.parsed.ast().expressions();
    let mut pending = vec![request];
    while let Some(id) = pending.pop() {
        let ty = typed.expression_type(id)?;
        if id.source_unit() != checker.source_unit
            || typed.expression_falls_through(id) != Some(true)
            || typed.copyability(ty) != Copyability::Copyable
            || typed.is_resource_type(ty) != Some(false)
        {
            return None;
        }
        match ast.get(id.expression()).ok()?.payload() {
            Expression::Literal(LiteralKind::Boolean(_) | LiteralKind::Integer(_))
                if matches!(typed.types().get(ty)?, UnitTypeKind::Builtin(_)) =>
            {
                continue;
            }
            Expression::Name if Some(ty) == typed.types().builtin(BuiltinType::Boolean) => {
                let place = checker.place(id.expression()).ok()??;
                if place.is_root()
                    && formals.iter().any(|formal| {
                        formal.mode_marker.is_none()
                            && checker.marker_symbol(formal.name) == Some(&place.root())
                    })
                {
                    continue;
                }
                return None;
            }
            Expression::Call { .. } => {}
            _ => return None,
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(ty)?
        else {
            return None;
        };
        let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
        let construction = typed.construction(id)?;
        if !arguments.is_empty()
            || !nominal.type_parameters().is_empty()
            || construction.expression() != id
            || construction.result_type() != ty
            || !construction.instance().type_arguments().is_empty()
        {
            return None;
        }
        let fields = match (nominal.kind(), construction.target()) {
            (NominalKind::ValueClass, UnitConstructionTarget::Nominal(target))
                if target == *declaration =>
            {
                nominal.fields()
            }
            (NominalKind::EnumClass, UnitConstructionTarget::EnumCase(target)) => nominal
                .enum_cases()
                .iter()
                .find(|case| case.value_symbol() == target)?
                .payloads(),
            _ => return None,
        };
        if fields.len() != construction.arguments().len() {
            return None;
        }
        for (index, (argument, field)) in construction.arguments().iter().zip(fields).enumerate() {
            if argument.evaluation_index() != index
                || argument.parameter_index() != index
                || argument.parameter_symbol() != Some(field.symbol())
                || argument.parameter_type() != field.ty()
                || typed.expression_type(argument.argument()) != Some(field.ty())
            {
                return None;
            }
            pending.push(argument.argument());
        }
    }
    Some(())
}
