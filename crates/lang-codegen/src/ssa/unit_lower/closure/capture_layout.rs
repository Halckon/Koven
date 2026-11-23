//! A function type alone does not encode the layout of a captured callable.
use super::*;
use crate::ssa::lowering_support::callable_instances::SourceToken;
use lang_frontend::{
    ownership_checking::UnitCallableOrigin,
    parser::{Item, NameMarker, ParsedFile, VariableKind},
    type_checking::{CompilationUnitTypes, IntrinsicTypeConstructor},
};

pub(super) type Initializers = BTreeMap<usize, (Span, Span, VariableKind, ExpressionId)>;

pub(super) fn local_initializers(parsed: &ParsedFile) -> Initializers {
    parsed
        .ast()
        .items()
        .iter()
        .filter_map(|(_, item)| match item.payload() {
            Item::Variable {
                kind: kind @ (VariableKind::Val | VariableKind::Var),
                name: NameMarker::Present(name),
                initializer,
                ..
            } => Some((name.start(), (*name, item.span(), *kind, *initializer))),
            _ => None,
        })
        .collect()
}

pub(super) fn unit_callable(typed: &CompilationUnitTypes, ty: UnitTypeId) -> bool {
    matches!(typed.types().get(ty), Some(UnitTypeKind::Function { parameters, return_type, .. })
        if parameters.is_empty() && builtin_type(typed, *return_type) == Some(BuiltinType::Unit))
}

pub(super) enum CapturedLayout {
    Pointer,
    Closure(SsaTypeId),
}

/// Require a same-instance, already planned immutable closure with one
/// checked List capture. The caller owns the closure, not its borrowed List.
/// No layout is inferred from the signature.
pub(super) fn owned_literal(
    (layouts, token): (&CallableLayouts, SourceToken),
    (names, typed, owned): (
        &ValidatedCompilationUnitNames,
        &CompilationUnitTypes,
        &dyn UnitLoweringFacts,
    ),
    locals: &Initializers,
    symbol: UnitSymbolId,
    concrete: UnitTypeId,
    scope: Span,
    capture: Span,
) -> Option<CapturedLayout> {
    let unit = names
        .names()
        .source_units()
        .get(symbol.source_unit().index())?;
    let declaration = unit.resolution().symbols().get(symbol.symbol().index())?;
    let &(name, binding, VariableKind::Val, initializer) =
        locals.get(&declaration.span().start())?
    else {
        return None;
    };
    if declaration.kind() != SymbolKind::Variable
        || name != declaration.span()
        || !span_contains(scope, binding)
        || binding.end() > capture.start()
    {
        return None;
    }
    let id = UnitExpressionId::new(symbol.source_unit(), initializer);
    let plan = layouts.get(&(token, id))?;
    let [field] = plan.captures.as_slice() else {
        return None;
    };
    let producer = owned.closure(id)?;
    let checked_capture = matches!(
        (producer.move_owned(), field.mode, field.effect),
        (true, ClosureCaptureMode::Owned, ClosureCaptureEffect::Move)
            | (
                false,
                ClosureCaptureMode::Shared,
                ClosureCaptureEffect::Borrow
            )
    );
    (plan.enclosing.is_none()
        && plan.environment.is_some()
        && typed.expression_type(id) == Some(concrete)
        && owned.callable_origin(id)?.origin() == UnitCallableOrigin::Lambda(id)
        && checked_capture
        && matches!(
            typed.types().get(field.unit_ty),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::List,
                ..
            })
        ))
    .then_some(CapturedLayout::Closure(plan.callable))
}

pub(super) fn lower(
    module: &mut Module,
    types: &mut UnitTypeLowering,
    typed: &CompilationUnitTypes,
    concrete: UnitTypeId,
    span: Span,
    checked: Option<CapturedLayout>,
) -> Result<(SsaTypeId, Option<SsaTypeId>), LoweringError> {
    let Some(layout) = checked else {
        return Ok((types.intern(module, typed, concrete, span)?, None));
    };
    let signature = crate::ssa::model::CallableSignature {
        parameters: Vec::new(),
        returns: Vec::new(),
        never_returns: false,
    };
    let invalid = |_| lowering_error(LoweringErrorKind::InvalidModel, span);
    let ty = match layout {
        CapturedLayout::Pointer => module
            .add_function_pointer_signature(signature.clone())
            .map_err(invalid)?,
        CapturedLayout::Closure(ty) => ty,
    };
    Ok((
        ty,
        Some(module.add_callable_view_type(signature).map_err(invalid)?),
    ))
}
