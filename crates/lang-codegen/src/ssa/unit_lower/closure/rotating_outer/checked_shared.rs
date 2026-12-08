//! Intake for the named shared-root route, not an ordinary admission rule.
//! Held until the frontend publishes a complete checked rotation.
use super::{Token, UnitPlannedInstance, variant_abi};
use crate::ssa::{
    LoweringError, LoweringErrorKind,
    model::Module,
    unit_lower::{closure::CallableLayouts, lowering_error},
    unit_plan::UnitCallablePlan,
};
use lang_frontend::{
    name_resolution::{DeclarationId, UnitSymbolId},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureDescriptor,
        UnitClosureCaptureSource,
    },
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypes, ParameterMode, UnitCallTarget, UnitCallableTarget,
        UnitExpressionId, UnitItemId, UnitStatementId, UnitTypeKind,
    },
};

/// Narrow view of the declaration portion of the sealed shared-root plan.
/// It carries only typed/source identities; never generic owner facts.
pub(super) struct NamedInput<'a> {
    pub(super) declaration: DeclarationId,
    pub(super) owner: UnitItemId,
    pub(super) slots: [UnitSymbolId; 2],
    pub(super) backing: UnitSymbolId,
    pub(super) thin: [UnitExpressionId; 2],
    pub(super) shared: UnitClosureCaptureDescriptor,
    pub(super) reader: UnitExpressionId,
    pub(super) outer: UnitExpressionId,
    pub(super) outer_body: UnitStatementId,
    pub(super) outer_fields: &'a [UnitClosureCaptureDescriptor; 2],
}

/// Recheck at the actual reserved source token and exact physical wrapper
/// declaration. An owned per-body rotating Site cannot construct this route.
pub(super) struct Named<'a> {
    input: NamedInput<'a>,
    token: Token,
}

impl<'a> Named<'a> {
    pub(super) fn checked(
        input: NamedInput<'a>,
        instance: &UnitPlannedInstance,
        sources: &UnitCallablePlan,
        typed: &CompilationUnitTypes,
    ) -> Option<Self> {
        let token = instance.source_token();
        let source = instance.source_unit();
        let [first, prior] = input.slots;
        let [thin_first, thin_prior] = input.thin;
        let inner = input.shared.lambda();
        if input.owner != UnitItemId::new(source, instance.item())
            || instance.key().target() != UnitCallableTarget::Declaration(input.declaration)
            || sources.source(token) != Some(instance.key())
            || instance.owner().is_some()
            || !instance.substitutions().is_empty()
            || !instance.key().type_arguments().is_empty()
            || instance.key().static_self().is_some()
            || instance.key().deinit_owner().is_some()
            || [first, prior, input.backing]
                .iter()
                .any(|id| id.source_unit() != source)
            || first == prior
            || input.slots.contains(&input.backing)
            || thin_first == thin_prior
            || [inner, input.outer].contains(&thin_first)
            || [inner, input.outer].contains(&thin_prior)
            || inner == input.outer
            || [thin_first, thin_prior, inner, input.outer, input.reader]
                .iter()
                .any(|id| id.source_unit() != source)
            || input.outer_body.source_unit() != source
            || input.shared.source() != UnitClosureCaptureSource::Symbol(input.backing)
            || input.shared.mode() != ClosureCaptureMode::Shared
            || input.shared.effect() != ClosureCaptureEffect::Borrow
            || input.shared.borrow_kind() != Some(LoanKind::Shared)
            || input
                .outer_fields
                .iter()
                .zip(input.slots)
                .any(|(field, slot)| {
                    field.lambda() != input.outer
                        || field.mode() != ClosureCaptureMode::Owned
                        || field.effect() != ClosureCaptureEffect::Move
                        || field.source() != UnitClosureCaptureSource::Symbol(slot)
                })
        {
            return None;
        }
        let read = typed.call(input.reader)?;
        let UnitCallTarget::Declaration(reader) = read.target() else {
            return None;
        };
        let [argument] = read.arguments() else {
            return None;
        };
        let dispatch = sources.call_site(token, input.reader)?;
        let declared = dispatch.dispatch_key()?;
        if reader == input.declaration
            || read.expression() != input.reader
            || read.receiver().is_some()
            || read.aborts()
            || read.borrow_return().is_some()
            || !read.instance().type_arguments().is_empty()
            || argument.mode() != ParameterMode::Borrow
            || typed.types().get(read.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || declared.target() != UnitCallableTarget::Declaration(reader)
            || !declared.type_arguments().is_empty()
            || declared.static_self().is_some()
            || declared.deinit_owner().is_some()
            || !dispatch.delegation().is_empty()
        {
            return None;
        }
        Some(Self { input, token })
    }

    /// A declaration may only consume its exact qualified enclosing lambda.
    /// Caller installs these plans atomically in its named role table.
    pub(super) fn declare_wrapper(
        self,
        module: &mut Module,
        layouts: &CallableLayouts,
        expression: UnitExpressionId,
        body: UnitStatementId,
        return_type: lang_frontend::type_checking::UnitTypeId,
        span: Span,
    ) -> Result<variant_abi::VariantAbi, LoweringError> {
        let input = self.input;
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        if expression != input.outer || body != input.outer_body {
            return Err(missing());
        }
        let inner = input.shared.lambda();
        let physical = layouts.get(&(self.token, inner)).ok_or_else(missing)?;
        let [capture] = physical.captures.as_slice() else {
            return Err(missing());
        };
        if capture.symbol != input.backing
            || capture.unit_ty != input.shared.ty()
            || capture.mode != ClosureCaptureMode::Shared
            || capture.effect != ClosureCaptureEffect::Borrow
            || capture.span != input.shared.reference_span()
        {
            return Err(missing());
        }
        variant_abi::VariantLayouts::resolve(
            layouts,
            self.token,
            [input.thin[0], input.thin[1], inner],
            span,
        )?
        .declare(
            module,
            variant_abi::Wrapper {
                token: self.token,
                id: expression,
                span,
                body: body.statement(),
                return_type,
                fields: *input.outer_fields,
                symbols: input.slots,
            },
        )
    }
}

pub(in crate::ssa::unit_lower) mod direct;
mod whole;

struct Declared {
    abi: variant_abi::VariantAbi,
    inner: [super::super::CallablePlan; 3],
    reader: DeclarationId,
}

pub(in crate::ssa::unit_lower) fn selected(
    owned: &dyn lang_frontend::ownership_checking::UnitLoweringFacts,
    typed: &CompilationUnitTypes,
    instance: &UnitPlannedInstance,
) -> Option<lang_frontend::ownership_checking::UnitRotationDeclaration> {
    let UnitCallableTarget::Declaration(owner) = instance.key().target() else {
        return None;
    };
    owned.shared_rotation(
        typed,
        owner,
        UnitItemId::new(instance.source_unit(), instance.item()),
    )
}

fn declare_checked(
    module: &mut Module,
    parsed: &lang_frontend::parser::ParsedFile,
    typed: &CompilationUnitTypes,
    instance: &UnitPlannedInstance,
    sources: &UnitCallablePlan,
    type_lower: &mut crate::ssa::unit_lower::type_lower::UnitTypeLowering,
    readiness: &lang_frontend::ownership_checking::UnitRotationDeclaration,
) -> Result<Declared, LoweringError> {
    use super::super::{
        CallableLayout, CapturePlan, ClosureCaptureType, SsaCaptureMode, capture_layout,
        declaration,
    };
    let UnitCallableTarget::Declaration(owner) = instance.key().target() else {
        return Err(lowering_error(
            LoweringErrorKind::MissingFact,
            instance.span(),
        ));
    };
    let source = instance.source_unit();
    let token = instance.source_token();
    let missing = || lowering_error(LoweringErrorKind::MissingFact, instance.span());
    let item = UnitItemId::new(source, instance.item());
    let qualified = readiness
        .for_source(typed, owner, item)
        .ok_or_else(missing)?;
    let [first, prior, backing] = qualified.bindings();
    let [thin_first, thin_prior, fresh, outer] = qualified.callables();
    let shared = qualified.shared_capture();
    let named = Named::checked(
        NamedInput {
            declaration: owner,
            owner: item,
            slots: [first, prior],
            backing,
            thin: [thin_first.0, thin_prior.0],
            shared,
            reader: qualified.reader().expression(),
            outer: outer.0,
            outer_body: outer.1,
            outer_fields: qualified.wrapper_fields(),
        },
        instance,
        sources,
        typed,
    )
    .ok_or_else(missing)?;

    let signature = crate::ssa::model::CallableSignature {
        parameters: vec![],
        returns: vec![],
        never_returns: false,
    };
    let mut layouts = CallableLayouts::new();
    let mut thunks = Vec::with_capacity(3);
    for (index, (id, body, ty)) in [thin_first, thin_prior, fresh].into_iter().enumerate() {
        let span = parsed
            .ast()
            .expressions()
            .get(id.expression())
            .map_err(|_| missing())?
            .span();
        let UnitTypeKind::Function {
            return_type,
            parameters,
            ..
        } = typed.types().get(ty).ok_or_else(missing)?
        else {
            return Err(missing());
        };
        if !parameters.is_empty()
            || typed.types().get(*return_type) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || typed.expression_type(id) != Some(ty)
        {
            return Err(missing());
        }
        let identity = format!(
            "unit.lambda.named{}.s{}.e{}",
            owner.index(),
            source.index(),
            id.expression().index()
        );
        let (fields, capture_types, captures) = if index == 2 {
            let ty = type_lower.intern(module, typed, shared.ty(), shared.reference_span())?;
            let storage =
                capture_layout::shared_capture_storage(module, ty, shared.reference_span())?;
            (
                vec![storage],
                vec![ClosureCaptureType {
                    mode: SsaCaptureMode::Shared,
                    ty,
                }],
                vec![CapturePlan {
                    symbol: backing,
                    unit_ty: shared.ty(),
                    ty,
                    storage,
                    callable_view: None,
                    concrete_view_source: None,
                    mode: shared.mode(),
                    borrow_kind: shared.borrow_kind(),
                    effect: shared.effect(),
                    span: shared.reference_span(),
                }],
            )
        } else {
            (vec![], vec![], vec![])
        };
        let (callable, environment, parameters) = declaration::lambda_abi(
            module,
            &identity,
            signature.clone(),
            vec![],
            fields,
            capture_types,
            span,
        )?;
        let thunk = declaration::thunk(
            module,
            &identity,
            callable,
            vec![],
            parameters.clone(),
            span,
        )?;
        thunks.push(super::super::CallablePlan {
            scope: thunk,
            enclosing: None,
            source_token: token,
            source_unit: source,
            expression: id,
            callable,
            environment,
            thunk,
            body: body.statement(),
            span,
            parameter_symbols: vec![],
            parameter_modes: vec![],
            return_type: *return_type,
            result_expression: None,
            captures: captures.clone(),
            substitutions: Default::default(),
            static_self: None,
        });
        if layouts
            .insert(
                (token, id),
                CallableLayout {
                    enclosing: None,
                    identity,
                    parameters,
                    returns: vec![],
                    source_unit: source,
                    callable,
                    environment,
                    body: body.statement(),
                    span,
                    parameter_symbols: vec![],
                    parameter_modes: vec![],
                    return_type: *return_type,
                    result_expression: None,
                    captures,
                    substitutions: Default::default(),
                    static_self: None,
                },
            )
            .is_some()
        {
            return Err(missing());
        }
    }
    let outer_span = parsed
        .ast()
        .expressions()
        .get(outer.0.expression())
        .map_err(|_| missing())?
        .span();
    let UnitTypeKind::Function { return_type, .. } =
        typed.types().get(outer.2).ok_or_else(missing)?
    else {
        return Err(missing());
    };
    let abi =
        named.declare_wrapper(module, &layouts, outer.0, outer.1, *return_type, outer_span)?;
    let UnitCallTarget::Declaration(reader) = qualified.reader().target() else {
        return Err(missing());
    };
    Ok(Declared {
        abi,
        inner: thunks.try_into().map_err(|_| missing())?,
        reader,
    })
}

pub(in crate::ssa::unit_lower) use whole::lower;
#[cfg(test)]
mod tests;

pub(in crate::ssa::unit_lower) mod conditional_break;
