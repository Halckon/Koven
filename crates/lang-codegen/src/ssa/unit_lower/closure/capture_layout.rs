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

/// Only the trusted extension's borrowed receiver may enter its synchronous List initializer.
/// Neither another View parameter nor a named or forwarded closure proves that lifetime.
pub(super) fn range_initializer(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    instance: &crate::ssa::unit_plan::UnitPlannedInstance,
    capture: lang_frontend::ownership_checking::UnitClosureCaptureDescriptor,
) -> bool {
    use lang_frontend::type_checking::{ContainerConstructionKind, SequentialContainerKind};

    let Some(signature) =
        crate::ssa::unit_plan::unit_callable_signature(typed, instance.key().target())
    else {
        return false;
    };
    let Some(extension) = signature.trusted_extension() else {
        return false;
    };
    let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
        return false;
    };
    if extension.callable() != instance.key().target()
        || extension.receiver_mode() != ParameterMode::Borrow
        || extension.receiver_type() != capture.ty()
        || signature.extension_receiver_symbol() != Some(symbol)
        || capture.borrow_kind() != Some(lang_frontend::ownership_checking::LoanKind::Shared)
    {
        return false;
    }
    typed.container_constructions().iter().any(|construction| {
        let call = construction.expression();
        call.source_unit() == instance.source_unit()
            && construction.kind() == ContainerConstructionKind::RuntimeLength
            && construction.container() == SequentialContainerKind::List
            && construction.container_type() == signature.return_type()
            && construction.parameter_modes() == [ParameterMode::Borrow, ParameterMode::Borrow]
            && parsed.ast().expressions().get(call.expression()).is_ok_and(|node| {
                matches!(node.payload(), Expression::Call { arguments, .. }
                    if matches!(arguments.as_slice(), [_, initializer]
                        if UnitExpressionId::new(call.source_unit(), initializer.value) == capture.lambda()))
            })
    })
}

pub(super) enum CapturedLayout {
    Pointer,
    FactoryPointer,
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
/// A variable's sole reference must be the actual capture, and the
/// initializer must be a named element borrow or an owned List capture.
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
    let owned_list = field.mode == ClosureCaptureMode::Owned
        && field.effect == ClosureCaptureEffect::Move
        && matches!(
            typed.types().get(field.unit_ty),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::List,
                ..
            })
        );
    (plan.enclosing.is_none()
        && plan.environment.is_some()
        && typed.expression_type(id) == Some(concrete)
        && owned.callable_origin(id)?.origin() == UnitCallableOrigin::Lambda(id)
        && checked_capture
        && (kind == VariableKind::Val
            || (kind == VariableKind::Var
                && (named_scalar_element || owned_list)
                && is_only_use()))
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

/// Resolve only an immutable concrete local literal with one shared List
/// capture. A conditional initializer cannot choose a physical layout here.
pub(super) fn shared_callable_literal(
    (layouts, token): (&CallableLayouts, SourceToken),
    (names, typed, owned): (
        &ValidatedCompilationUnitNames,
        &CompilationUnitTypes,
        &dyn UnitLoweringFacts,
    ),
    locals: &Initializers,
    symbol: UnitSymbolId,
    concrete: UnitTypeId,
    (scope, capture): (Span, Span),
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
    let id = UnitExpressionId::new(symbol.source_unit(), initializer);
    let plan = layouts.get(&(token, id))?;
    let [field] = plan.captures.as_slice() else {
        return None;
    };
    if declaration.kind() != SymbolKind::Variable
        || name != declaration.span()
        || !span_contains(scope, binding)
        || binding.end() > capture.start()
        || plan.enclosing.is_some()
        || plan.environment.is_none()
        || typed.expression_type(id) != Some(concrete)
        || owned.callable_origin(id)?.origin() != UnitCallableOrigin::Lambda(id)
        || field.mode != ClosureCaptureMode::Shared
        || field.effect != ClosureCaptureEffect::Borrow
        || !matches!(
            typed.types().get(field.unit_ty),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::List,
                ..
            })
        )
    {
        return None;
    }
    Some(CapturedLayout::Closure(plan.callable))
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
    let view = super::super::callable_abi::view_type(module, typed, types, concrete, span)?;
    let ty = match layout {
        CapturedLayout::Closure(ty) => ty,
        CapturedLayout::Pointer | CapturedLayout::FactoryPointer => {
            let Some(crate::ssa::model::SsaTypeKind::CallableView { signature }) =
                module.type_kind(view)
            else {
                return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
            };
            module
                .add_function_pointer_signature(signature.clone())
                .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?
        }
    };
    Ok((ty, Some(view)))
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

/// ADR-0036：环境只保存根槽指针；函数值与借用描述符没有根槽表示。
pub(super) fn exclusive_capture_storage(
    module: &mut Module,
    target: SsaTypeId,
    span: Span,
) -> Result<SsaTypeId, LoweringError> {
    if !crate::ssa::capture_slot::stores_in_slot(|ty| module.type_kind(ty), target) {
        return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
    }
    module
        .add_exclusive_reference_type(target)
        .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))
}

#[cfg(test)]
mod tests {
    //! Synthetic invalid SSA identities only run in official CI; old witnesses remain.
    use super::shared_capture_storage;
    use crate::ssa::{
        LoweringError, LoweringErrorKind,
        model::{Program, SsaTypeId, SsaTypeKind},
    };
    use lang_frontend::source::SourceMap;

    #[test]
    fn checked_shared_capture_storage_preserves_local_type_and_interning() {
        let mut sources = SourceMap::new();
        let source = sources.add_source("capture.ko", "{ owner }").unwrap();
        let span = sources.span(source, 0, 9).unwrap();
        let mut program = Program::default();
        let module_id = program.add_module("capture");
        let module = program.module_mut(module_id).unwrap();
        let target = module.intern_type(SsaTypeKind::Boolean);
        let storage = shared_capture_storage(module, target, span).unwrap();
        assert_eq!(
            module.type_kind(storage),
            Some(&SsaTypeKind::SharedReference { target })
        );
        assert_eq!(storage.module(), module_id);
        assert_eq!(
            shared_capture_storage(module, target, span).unwrap(),
            storage
        );
        assert_eq!(module.types.len(), 2);
    }

    #[test]
    fn invalid_shared_capture_identity_maps_to_exact_lowering_error_without_mutation() {
        let mut sources = SourceMap::new();
        let source = sources
            .add_source("capture.ko", "prefix { owner }")
            .unwrap();
        let span = sources.span(source, 7, 16).unwrap();
        let mut program = Program::default();
        let module_id = program.add_module("capture");
        let foreign_module_id = program.add_module("foreign");
        let foreign_module = program
            .module_mut(foreign_module_id)
            .unwrap()
            .intern_type(SsaTypeKind::Boolean);
        let mut foreign_program = Program::default();
        let foreign_owner_id = foreign_program.add_module("capture");
        let foreign_owner = foreign_program
            .module_mut(foreign_owner_id)
            .unwrap()
            .intern_type(SsaTypeKind::Boolean);
        assert_eq!(module_id.index(), foreign_owner_id.index());
        let module = program.module_mut(module_id).unwrap();
        module.intern_type(SsaTypeKind::Boolean);
        let unknown = SsaTypeId {
            module: module_id,
            index: module.types.len(),
        };
        for invalid in [foreign_module, foreign_owner, unknown] {
            let before = module.types.clone();
            assert_eq!(
                shared_capture_storage(module, invalid, span),
                Err(LoweringError {
                    kind: LoweringErrorKind::InvalidModel,
                    span: Some(span),
                })
            );
            assert_eq!(module.types, before);
        }
    }
}

/// A child is visited before the owning parent in AST declaration order.
/// Pass only a verified factory-backed field to its exact owning declaration.
#[derive(Default)]
pub(super) struct FactoryParentFields(BTreeMap<UnitExpressionId, FactoryField>);

struct FactoryField {
    symbol: UnitSymbolId,
    concrete: UnitTypeId,
    capture: Span,
    pointer: SsaTypeId,
}

impl FactoryParentFields {
    pub(super) fn take(
        &mut self,
        id: UnitExpressionId,
        (symbol, concrete): (UnitSymbolId, UnitTypeId),
        capture: &lang_frontend::ownership_checking::UnitClosureCaptureDescriptor,
        count: usize,
    ) -> Option<CapturedLayout> {
        let field = self.0.get(&id)?;
        if count != 1
            || field.symbol != symbol
            || field.concrete != concrete
            || field.capture != capture.reference_span()
            || capture.mode() != ClosureCaptureMode::Owned
            || capture.effect() != ClosureCaptureEffect::Move
        {
            return None;
        }
        Some(CapturedLayout::Closure(self.0.remove(&id)?.pointer))
    }

    pub(super) fn record(
        &mut self,
        factory: bool,
        parent: Option<UnitExpressionId>,
        (symbol, concrete, pointer): (UnitSymbolId, UnitTypeId, SsaTypeId),
        capture: &lang_frontend::ownership_checking::UnitClosureCaptureDescriptor,
    ) -> Result<(), LoweringError> {
        if !factory {
            return Ok(());
        }
        let span = capture.reference_span();
        let invalid = || lowering_error(LoweringErrorKind::InvalidModel, span);
        let parent = parent.ok_or_else(invalid)?;
        if parent.source_unit() != symbol.source_unit()
            || capture.lambda().source_unit() != parent.source_unit()
            || capture.mode() != ClosureCaptureMode::Shared
            || capture.effect() != ClosureCaptureEffect::Borrow
        {
            return Err(invalid());
        }
        match self.0.entry(parent) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(FactoryField {
                    symbol,
                    concrete,
                    capture: span,
                    pointer,
                });
                Ok(())
            }
            std::collections::btree_map::Entry::Occupied(_) => Err(invalid()),
        }
    }

    pub(super) fn finish(&self, span: Span) -> Result<(), LoweringError> {
        self.0
            .is_empty()
            .then_some(())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))
    }
}

pub(super) fn idle_factory_plan(
    plan: Option<&crate::ssa::unit_plan::UnitCallablePlan>,
    parent: Option<(Span, nested::ThinChild)>,
) -> Option<&crate::ssa::unit_plan::UnitCallablePlan> {
    plan.filter(|_| {
        matches!(
            parent,
            Some((_, nested::ThinChild::IdleProvider { single: true }))
        )
    })
}

/// Resolve only an actual direct owned return of a capture-free source lambda.
fn thin_factory_leaf(
    plan: &crate::ssa::unit_plan::UnitCallablePlan,
    caller: SourceToken,
    call: UnitExpressionId,
    concrete: UnitTypeId,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
) -> Option<()> {
    use crate::ssa::lowering_support::callable_instances::CallableKey;
    use lang_frontend::{
        ownership_checking::UnitPointerCallableReturnOrigin,
        type_checking::{CallableResultSource, UnitCallTarget, UnitCallableTarget},
    };
    let info = typed.call(call)?;
    let UnitCallTarget::Declaration(target) = info.target() else {
        return None;
    };
    let (factory, key, returned) = plan.direct_callable_return_at(caller, call)?;
    if key.target() != UnitCallableTarget::Declaration(target)
        || !key.type_arguments().is_empty()
        || !key.callable_arguments().is_empty()
        || info.receiver().is_some()
        || !info.arguments().is_empty()
        || info.aborts()
        || info.result_source() != CallableResultSource::Owned
        || info.return_type() != concrete
        || returned.function_type() != concrete
        || owned.callable_origin(call)?.origin() != UnitCallableOrigin::FactoryResult(call)
    {
        return None;
    }
    let summary = owned.pointer_callable_return(key.target())?;
    let UnitPointerCallableReturnOrigin::Lambda(lambda) = summary.origin() else {
        return None;
    };
    (summary.function_type() == concrete
        && typed.expression_type(lambda) == Some(concrete)
        && owned.closure(lambda)?.move_owned()
        && owned.captures_of(lambda).next().is_none()
        && plan.callable(returned.callable())
            == Some(&CallableKey::Lambda {
                owner: factory,
                expression: lambda,
            }))
    .then_some(())
}

/// Actual source and checked selection inputs for an owned thin capture.
pub(super) struct ThinChoiceSource<'a> {
    pub(super) parsed: &'a ParsedFile,
    pub(super) layouts: &'a CallableLayouts,
    pub(super) token: SourceToken,
    pub(super) source_plan: Option<&'a crate::ssa::unit_plan::UnitCallablePlan>,
    pub(super) names: &'a ValidatedCompilationUnitNames,
    pub(super) typed: &'a CompilationUnitTypes,
    pub(super) owned: &'a dyn UnitLoweringFacts,
    pub(super) locals: &'a Initializers,
}

/// Admit an authenticated thin choice whose selected pointer retains its real
/// address. The ordinary if builder and whole-program verifier still own CFG.
pub(super) fn owned_thin_choice(
    module: &Module,
    source: ThinChoiceSource<'_>,
    symbol: UnitSymbolId,
    concrete: UnitTypeId,
    (scope, capture): (Span, Span),
    is_only_use: impl FnOnce() -> bool,
) -> Option<CapturedLayout> {
    use crate::ssa::model::{Ownership, SsaTypeKind};
    use lang_frontend::parser::Statement;
    let ThinChoiceSource {
        parsed,
        layouts,
        token,
        source_plan,
        names,
        typed,
        owned,
        locals,
    } = source;
    let source = symbol.source_unit();
    let unit = names.names().source_units().get(source.index())?;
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
        || !unit_callable(typed, concrete)
    {
        return None;
    }
    let ast = parsed.ast();
    let qualified = |id| UnitExpressionId::new(source, id);
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = ast.expressions().get(initializer).ok()?.payload()
    else {
        return None;
    };
    if !matches!(
        ast.expressions().get(*condition).ok()?.payload(),
        Expression::Name
    ) || typed
        .types()
        .get(typed.expression_type(qualified(*condition))?)
        != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        || typed.expression_type(qualified(initializer))? != concrete
    {
        return None;
    }
    let branch = |body| {
        let stmt = ast.statements().get(body).ok()?.payload();
        let tail = match stmt {
            Statement::ControlBody { elements } | Statement::Block { elements } => {
                let [one] = elements.as_slice() else {
                    return None;
                };
                ast.statements().get(*one).ok()?.payload()
            }
            tail => tail,
        };
        let Statement::Expression { expression } = tail else {
            return None;
        };
        let mut leaf = *expression;
        loop {
            match ast.expressions().get(leaf).ok()?.payload() {
                Expression::Group { expression } => leaf = *expression,
                Expression::Lambda { .. } | Expression::Call { .. } => break,
                _ => return None,
            }
        }
        let id = qualified(leaf);
        if matches!(
            ast.expressions().get(leaf).ok()?.payload(),
            Expression::Call { .. }
        ) {
            thin_factory_leaf(source_plan?, token, id, concrete, typed, owned)?;
            return Some((id, None));
        }
        let layout = layouts.get(&(token, id))?;
        if typed.expression_type(id)? != concrete
            || owned.callable_origin(id)?.origin() != UnitCallableOrigin::Lambda(id)
            || !owned.closure(id)?.move_owned()
            || owned.captures_of(id).next().is_some()
            || layout.enclosing.is_some()
            || layout.environment.is_some()
            || !layout.captures.is_empty()
            || !matches!(
                module.type_kind(layout.callable),
                Some(SsaTypeKind::FunctionPointer { .. })
            )
            || module.type_ownership(layout.callable) != Some(Ownership::MoveOnly)
        {
            return None;
        }
        Some((id, Some(layout.callable)))
    };
    let (a, left) = branch(*then_branch)?;
    let (b, right) = branch(*other)?;
    let same_abi = match (left, right) {
        (Some(left), Some(right)) => left == right,
        (Some(pointer), None) | (None, Some(pointer)) => matches!(
            module.type_kind(pointer),
            Some(SsaTypeKind::FunctionPointer { signature })
                if signature.parameters.is_empty() && signature.returns.is_empty() && !signature.never_returns
        ),
        (None, None) => false,
    };
    (a != b && same_abi && is_only_use()).then_some(if left.is_some() && right.is_some() {
        CapturedLayout::Pointer
    } else {
        CapturedLayout::FactoryPointer
    })
}

/// Require the actual previously declared immutable capture-free pointer layout,
/// before checking whether its lexical binding can supply the parent field.
pub(super) fn declared_immutable_thin(
    module: &Module,
    (layouts, token): (&CallableLayouts, SourceToken),
    names: &ValidatedCompilationUnitNames,
    locals: &Initializers,
    symbol: UnitSymbolId,
) -> Option<()> {
    use crate::ssa::model::{Ownership, SsaTypeKind};
    let source = symbol.source_unit();
    let unit = names.names().source_units().get(source.index())?;
    let declaration = unit.resolution().symbols().get(symbol.symbol().index())?;
    let &(_, _, VariableKind::Val, initializer) = locals.get(&declaration.span().start())? else {
        return None;
    };
    let leaf = layouts.get(&(token, UnitExpressionId::new(source, initializer)))?;
    (leaf.environment.is_none()
        && leaf.captures.is_empty()
        && matches!(
            module.type_kind(leaf.callable),
            Some(SsaTypeKind::FunctionPointer { .. })
        )
        && module.type_ownership(leaf.callable) == Some(Ownership::MoveOnly))
    .then_some(())
}

// A function signature does not determine whether the value needs an
// environment. Require this exact local binding's checked pointer producer.
pub(super) fn owned_pointer_capture_layout(
    parsed: &lang_frontend::parser::ParsedFile,
    facts: (
        &ValidatedCompilationUnitNames,
        &lang_frontend::type_checking::CompilationUnitTypes,
        &dyn UnitLoweringFacts,
    ),
    source: &BTreeMap<usize, (Span, Span, VariableKind, ExpressionId)>,
    symbol: UnitSymbolId,
    concrete: UnitTypeId,
    (scope, capture): (Span, Span),
    mutable: impl FnOnce(Span) -> Option<UnitExpressionId>,
) -> Option<()> {
    let (names, typed, owned) = facts;
    let unit = names
        .names()
        .source_units()
        .get(symbol.source_unit().index())?;
    let declaration = unit.resolution().symbols().get(symbol.symbol().index())?;
    if declaration.kind() != SymbolKind::Variable {
        return None;
    }
    let UnitTypeKind::Function {
        parameters,
        return_type,
        ..
    } = typed.types().get(concrete)?
    else {
        return None;
    };
    if !parameters.is_empty() || builtin_type(typed, *return_type) != Some(BuiltinType::Unit) {
        return None;
    }
    let &(name, binding, kind, initializer) = source.get(&declaration.span().start())?;
    if name != declaration.span()
        || !span_contains(scope, binding)
        || binding.end() > capture.start()
    {
        return None;
    }
    let checked_pointer = |expression| {
        let id = UnitExpressionId::new(symbol.source_unit(), expression);
        let node = parsed.ast().expressions().get(expression).ok()?;
        (matches!(node.payload(), Expression::Lambda { .. })
            && typed.expression_type(id) == Some(concrete)
            && owned.callable_origin(id)?.origin() == UnitCallableOrigin::Lambda(id)
            && owned.closure(id)?.move_owned()
            && owned.captures_of(id).next().is_none())
        .then_some(())
    };
    checked_pointer(initializer)?;
    match kind {
        VariableKind::Val => Some(()),
        VariableKind::Var => {
            let write = typed.assignment(mutable(binding)?)?;
            if write.operator() != lang_frontend::parser::AssignmentOperator::Assign
                || !write.falls_through()
                || write.target_type() != concrete
                || write.value().source_unit() != symbol.source_unit()
            {
                return None;
            }
            // This proves layout, not a substitution of the initializer.
            checked_pointer(write.value().expression())
        }
        _ => None,
    }
}
