//! Physical ABI mechanics shared only after route-specific source authorization.
use super::*;
use lang_frontend::ownership_checking::UnitClosureCaptureDescriptor;

pub(super) struct Wrapper {
    pub(super) token: Token,
    pub(super) id: UnitExpressionId,
    pub(super) span: Span,
    pub(super) body: StatementId,
    pub(super) return_type: UnitTypeId,
    pub(super) fields: [UnitClosureCaptureDescriptor; 2],
    pub(super) symbols: [UnitSymbolId; 2],
}

pub(super) struct VariantLayouts<'a> {
    inner: [&'a CallableLayout; 3],
}

pub(super) struct VariantAbi {
    pub(super) thunks: [CallablePlan; 3],
    pub(super) thin: SsaTypeId,
    pub(super) captured: SsaTypeId,
    pub(super) symbol_types: [[SsaTypeId; 2]; 3],
}

impl<'a> VariantLayouts<'a> {
    pub(super) fn resolve(
        layouts: &'a CallableLayouts,
        token: Token,
        inner: [UnitExpressionId; 3],
        span: Span,
    ) -> Result<Self, LoweringError> {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        let invalid = || lowering_error(LoweringErrorKind::InvalidModel, span);
        let a = layouts.get(&(token, inner[0])).ok_or_else(missing)?;
        let b = layouts.get(&(token, inner[1])).ok_or_else(missing)?;
        let made = layouts.get(&(token, inner[2])).ok_or_else(missing)?;
        if a.callable != b.callable
            || a.identity == b.identity
            || !a.captures.is_empty()
            || !b.captures.is_empty()
            || made.environment.is_none()
            || made.callable == a.callable
        {
            return Err(invalid());
        }
        Ok(Self {
            inner: [a, b, made],
        })
    }

    pub(super) fn declare(
        self,
        module: &mut Module,
        wrapper: Wrapper,
    ) -> Result<VariantAbi, LoweringError> {
        let Wrapper {
            token,
            id,
            span,
            body,
            return_type,
            fields: [f, g],
            symbols,
        } = wrapper;
        let invalid = || lowering_error(LoweringErrorKind::InvalidModel, span);
        let [a, b, made] = self.inner;
        let signature = CallableSignature {
            parameters: vec![],
            returns: vec![],
            never_returns: false,
        };
        if self
            .inner
            .iter()
            .any(|p| module.callable_signature(p.callable) != Some(&signature))
        {
            return Err(invalid());
        }
        let view = module
            .add_callable_view_type(signature.clone())
            .map_err(|_| invalid())?;
        let symbol_types = [
            [a.callable, b.callable],
            [made.callable, a.callable],
            [made.callable, made.callable],
        ];
        let mut thunks = Vec::new();
        for (role, fields) in symbol_types.into_iter().enumerate() {
            let identity = format!(
                "unit.rotate.s{}.e{}.role{role}",
                id.source_unit().index(),
                id.expression().index()
            );
            let (callable, environment, parameters) = declaration::environment(
                module,
                &identity,
                signature.clone(),
                vec![],
                fields.to_vec(),
                fields
                    .map(|ty| ClosureCaptureType {
                        mode: SsaCaptureMode::Owned,
                        ty,
                    })
                    .to_vec(),
                span,
            )?;
            let thunk = declaration::thunk(module, &identity, callable, vec![], parameters, span)?;
            thunks.push(CallablePlan {
                scope: thunk,
                enclosing: None,
                source_token: token,
                source_unit: id.source_unit(),
                expression: id,
                callable,
                environment: Some(environment),
                thunk,
                body,
                span,
                parameter_symbols: vec![],
                parameter_modes: vec![],
                return_type,
                result_expression: None,
                captures: [f, g]
                    .into_iter()
                    .zip(fields)
                    .zip(symbols)
                    .map(|((fact, ty), symbol)| CapturePlan {
                        symbol,
                        unit_ty: fact.ty(),
                        ty,
                        storage: ty,
                        callable_view: Some(view),
                        concrete_view_source: None,
                        mode: ClosureCaptureMode::Owned,
                        borrow_kind: fact.borrow_kind(),
                        effect: ClosureCaptureEffect::Move,
                        span: fact.reference_span(),
                    })
                    .collect(),
                substitutions: BTreeMap::new(),
                static_self: None,
            });
        }
        let thunks = thunks.try_into().map_err(|_| invalid())?;
        Ok(VariantAbi {
            thunks,
            thin: a.callable,
            captured: made.callable,
            symbol_types,
        })
    }
}
