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
    formals: &[ValueParameter],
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
                && formals.iter().any(|formal| {
                    formal.mode_marker.is_none()
                        && checker.marker_symbol(formal.name) == Some(&root)
                }))
            .then_some(());
        }
        ExpressionCategory::Temporary => {}
    }
    let construction = typed.construction(request)?;
    let [field] = construction.arguments() else {
        return None;
    };
    let bool_ty = typed.types().builtin(BuiltinType::Boolean)?;
    let field_expr = field.argument();
    let argument = ast.get(field_expr.expression()).ok()?;
    let exact_bool = match argument.payload() {
        Expression::Literal(LiteralKind::Boolean(_)) => true,
        Expression::Name => checker
            .place(field_expr.expression())
            .ok()
            .flatten()
            .is_some_and(|place| {
                place.is_root()
                    && formals.iter().any(|formal| {
                        formal.mode_marker.is_none()
                            && checker.marker_symbol(formal.name) == Some(&place.root())
                    })
            }),
        _ => false,
    };
    (construction.expression() == request
        && construction.result_type() == ty
        && construction.target() == UnitConstructionTarget::Nominal(*declaration)
        && construction.instance().type_arguments().is_empty()
        && field.evaluation_index() == 0
        && field.parameter_index() == 0
        && field.parameter_type() == bool_ty
        && field_expr.source_unit() == checker.source_unit
        && typed.expression_type(field_expr) == Some(bool_ty)
        && exact_bool)
        .then_some(())
}
