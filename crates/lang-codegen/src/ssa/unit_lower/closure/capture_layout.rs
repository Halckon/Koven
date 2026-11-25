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

/// Index exactly named, shared provider elements; do not classify a scalar
/// local or a destructured projection as the current element place.
pub(super) fn named_iteration_elements(
    typed: &CompilationUnitTypes,
) -> BTreeMap<UnitSymbolId, UnitTypeId> {
    use lang_frontend::type_checking::UnitSequentialIterationBinding;
    typed
        .sequential_iterations()
        .iter()
        .filter_map(|plan| match plan.binding() {
            UnitSequentialIterationBinding::Name(symbol) => Some((*symbol, plan.element_type())),
            _ => None,
        })
        .collect()
}

/// Require a same-instance, already planned closure with one
/// checked List capture or a shared borrow of a named Int element.
/// For the named element case only, a variable with the capture as its sole
/// reference also has exactly the literal initializer as its reaching value.
/// The caller owns the closure, not the underlying borrowed place.
/// No layout is inferred from the signature.
pub(super) fn owned_literal(
    (layouts, token): (&CallableLayouts, SourceToken),
    (names, typed, owned): (
        &ValidatedCompilationUnitNames,
        &CompilationUnitTypes,
        &dyn UnitLoweringFacts,
    ),
    (locals, iteration_elements): (&Initializers, &BTreeMap<UnitSymbolId, UnitTypeId>),
    symbol: UnitSymbolId,
    concrete: UnitTypeId,
    (scope, capture): (Span, Span),
    is_only_use: impl FnOnce() -> bool,
) -> Option<CapturedLayout> {
    let unit = names
        .names()
        .source_units()
        .get(symbol.source_unit().index())?;
    let declaration = unit.resolution().symbols().get(symbol.symbol().index())?;
    let &(name, binding, kind, initializer) = locals.get(&declaration.span().start())?;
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
    let named_scalar_element = field.mode == ClosureCaptureMode::Shared
        && field.effect == ClosureCaptureEffect::Borrow
        && builtin_type(typed, field.unit_ty) == Some(BuiltinType::Int)
        && iteration_elements.get(&field.symbol) == Some(&field.unit_ty);
    (plan.enclosing.is_none()
        && plan.environment.is_some()
        && typed.expression_type(id) == Some(concrete)
        && owned.callable_origin(id)?.origin() == UnitCallableOrigin::Lambda(id)
        && checked_capture
        && (kind == VariableKind::Val
            || (kind == VariableKind::Var && named_scalar_element && is_only_use()))
        && (named_scalar_element
            || matches!(
                typed.types().get(field.unit_ty),
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::List,
                    ..
                })
            )))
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

pub(super) fn shared_capture_storage(
    module: &mut Module,
    target: SsaTypeId,
    span: Span,
) -> Result<SsaTypeId, LoweringError> {
    module
        .add_shared_reference_type(target)
        .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))
}

/// The current declaration key has one environment per wrapper. An issued
/// receipt identifies both real child layouts but cannot widen that key.
pub(super) fn reject_unimplemented_guarded_layout(
    (layouts, token): (&CallableLayouts, SourceToken),
    owned: &dyn UnitLoweringFacts,
    wrapper: UnitExpressionId,
    captures: &[&lang_frontend::ownership_checking::UnitClosureCaptureDescriptor],
) -> Result<(), LoweringError> {
    let Some(layout) = owned.guarded_capture_layout(wrapper) else {
        return Ok(());
    };
    let [capture] = captures else {
        return Err(LoweringError {
            kind: LoweringErrorKind::MissingFact,
            span: None,
        });
    };
    let span = capture.reference_span();
    let [captured, empty] = layout.children();
    if layout.wrapper() != wrapper
        || capture.source() != UnitClosureCaptureSource::Symbol(layout.selected())
        || capture.mode() != ClosureCaptureMode::Owned
        || capture.effect() != ClosureCaptureEffect::Move
        || captured == empty
    {
        return Err(lowering_error(LoweringErrorKind::MissingFact, span));
    }
    let Some((left, right)) = layouts
        .get(&(token, captured))
        .zip(layouts.get(&(token, empty)))
    else {
        return Err(lowering_error(LoweringErrorKind::MissingFact, span));
    };
    if left.environment.is_none()
        || !matches!(left.captures.as_slice(), [field]
            if field.mode == ClosureCaptureMode::Shared && field.effect == ClosureCaptureEffect::Borrow)
        || right.environment.is_some()
        || !right.captures.is_empty()
        || left.callable == right.callable
    {
        return Err(lowering_error(LoweringErrorKind::MissingFact, span));
    }
    // The required wrapper environments contain different physical fields.
    // Keep the ordinary route closed until they are emitted per arm.
    Err(lowering_error(LoweringErrorKind::UnsupportedNode, span))
}
