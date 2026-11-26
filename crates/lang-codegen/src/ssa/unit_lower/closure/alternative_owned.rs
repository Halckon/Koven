//! Sealed declarations for the exact mutually exclusive owned wrapper scope.
use super::*;
use crate::ssa::unit_plan::UnitPlannedInstance;
use lang_frontend::parser::{
    FunctionBody, FunctionForm, Item, NameMarker, ParsedFile, Statement, VariableKind,
};
use lang_frontend::type_checking::UnitStatementId;

type Token = crate::ssa::lowering_support::callable_instances::SourceToken;

pub(super) struct Exact {
    token: Token,
    control: UnitExpressionId,
    caller: Caller,
    wrappers: [UnitExpressionId; 2],
    reference_spans: [Span; 2],
    thin: [UnitExpressionId; 2],
    outer: UnitExpressionId,
}

pub(super) fn has_receipt(
    parsed: &ParsedFile,
    instance: &UnitPlannedInstance,
    owned: &dyn UnitLoweringFacts,
) -> bool {
    let ast = parsed.ast();
    let Ok(node) = ast.items().get(instance.item()) else {
        return false;
    };
    let Item::Function { form, .. } = node.payload() else {
        return false;
    };
    match form {
        FunctionForm::ImplicitUnitBlock(scope)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(scope),
            ..
        } => owned
            .alternative_owned_terminal(UnitStatementId::new(instance.source_unit(), *scope))
            .is_some(),
        _ => false,
    }
}

impl Exact {
    pub(super) fn matched(&self, owned: &dyn UnitLoweringFacts) -> bool {
        let caller = &self.caller;
        let source = self.control.source_unit();
        let scope = UnitStatementId::new(source, caller.root);
        owned.alternative_owned_terminal(scope).is_some_and(|pair| {
            pair.iter().enumerate().all(|(side, lane)| {
                let mut members = caller.thin;
                members[side] = caller.arms[side];
                lane.authorizes(
                    (
                        side,
                        self.control,
                        UnitExpressionId::new(source, caller.call),
                        UnitStatementId::new(source, caller.provider),
                        caller.enclosing,
                    ),
                    members,
                    caller.slots,
                    caller.outer,
                )
            })
        })
    }
}
pub(in crate::ssa) type Choices = BTreeMap<Token, OuterPair>;

pub(super) fn exact(
    parsed: &ParsedFile,
    instance: &UnitPlannedInstance,
    names: &ValidatedCompilationUnitNames,
    owned: &dyn UnitLoweringFacts,
) -> Option<Exact> {
    if !instance.substitutions().is_empty()
        || instance.owner().is_some()
        || instance.key().static_self().is_some()
    {
        return None;
    }
    let ast = parsed.ast();
    let Item::Function { form, .. } = ast.items().get(instance.item()).ok()?.payload() else {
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
    let root_body = body;
    let stmt = |id| ast.statements().get(id).ok();
    let expression = |id: StatementId| {
        let Statement::Expression { expression } = stmt(id)?.payload() else {
            return None;
        };
        Some(*expression)
    };
    let qualified = |id| UnitExpressionId::new(instance.source_unit(), id);
    let Statement::Block { elements } = stmt(body)?.payload() else {
        return None;
    };
    let [base, first, second, selector, outer, provider, last] = elements.as_slice() else {
        return None;
    };
    let local = |id, expected| {
        let Statement::LocalVariable { declaration } = stmt(id)?.payload() else {
            return None;
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(span),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        if *kind != expected {
            return None;
        }
        let source = names
            .names()
            .source_units()
            .get(instance.source_unit().index())?;
        let sym = source
            .resolution()
            .symbols()
            .iter()
            .find(|value| value.span() == *span)?;
        Some((sym.id(), qualified(*initializer)))
    };
    let qualified_symbol = |local| {
        names.names().references().iter().find_map(|reference| {
            if reference.source_unit() != instance.source_unit() {
                return None;
            }
            let lang_frontend::name_resolution::UnitReferenceTarget::Symbol(symbol) =
                reference.target()
            else {
                return None;
            };
            (symbol.source_unit() == instance.source_unit() && symbol.symbol() == local)
                .then_some(*symbol)
        })
    };
    let base_stmt = base;
    let (base_symbol, base) = local(*base, VariableKind::Var)?;
    let base_symbol = qualified_symbol(base_symbol)?;
    let (f, thin_left) = local(*first, VariableKind::Var)?;
    let f = qualified_symbol(f)?;
    let (g, thin_right) = local(*second, VariableKind::Var)?;
    let g = qualified_symbol(g)?;
    let (outer_binding, outer) = local(*outer, VariableKind::Var)?;
    let outer_binding = qualified_symbol(outer_binding)?;
    let (_, call) = local(*last, VariableKind::Val)?;
    let reference = |id| {
        let span = ast.expressions().get(id).ok()?.span();
        names.names().references().iter().find_map(|r| {
            if r.source_unit() != instance.source_unit() || r.span() != span {
                return None;
            }
            let lang_frontend::name_resolution::UnitReferenceTarget::Symbol(symbol) = r.target()
            else {
                return None;
            };
            Some(*symbol)
        })
    };
    let Expression::Call {
        callee, arguments, ..
    } = ast.expressions().get(call.expression()).ok()?.payload()
    else {
        return None;
    };
    if !arguments.is_empty() || reference(*callee)? != outer_binding {
        return None;
    }
    let Statement::For { body, .. } = stmt(*provider)?.payload() else {
        return None;
    };
    let (Statement::Block { elements } | Statement::ControlBody { elements }) =
        stmt(*body)?.payload()
    else {
        return None;
    };
    if !elements.is_empty() {
        return None;
    }
    let split = expression(*selector)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = ast.expressions().get(split).ok()?.payload()
    else {
        return None;
    };
    if !matches!(
        ast.expressions().get(*condition).ok()?.payload(),
        Expression::Name
    ) {
        return None;
    }
    let wrapper = |block, slot| {
        let (Statement::Block { elements } | Statement::ControlBody { elements }) =
            stmt(block)?.payload()
        else {
            return None;
        };
        let [set] = elements.as_slice() else {
            return None;
        };
        let assignment = expression(*set)?;
        let Expression::Assignment {
            operator: lang_frontend::parser::AssignmentOperator::Assign,
            target,
            value,
            ..
        } = ast.expressions().get(assignment).ok()?.payload()
        else {
            return None;
        };
        if reference(*target)? != slot {
            return None;
        }
        let id = qualified(*value);
        if !owned.closure(id)?.move_owned() {
            return None;
        }
        let mut captures = owned.captures_of(id);
        let field = captures.next()?;
        if captures.next().is_some()
            || field.source() != UnitClosureCaptureSource::Symbol(base_symbol)
            || field.mode() != ClosureCaptureMode::Owned
            || field.effect() != ClosureCaptureEffect::Move
        {
            return None;
        }
        Some((id, field.reference_span(), assignment))
    };
    let (left, lref, left_assignment) = wrapper(*then_branch, f)?;
    let (right, rref, right_assignment) = wrapper(*other, g)?;
    if left == right
        || outer == left
        || outer == right
        || lref == rref
        || !owned.closure(base)?.move_owned()
        || !owned.closure(outer)?.move_owned()
        || !owned.closure(thin_left)?.move_owned()
        || !owned.closure(thin_right)?.move_owned()
        || owned.captures_of(thin_left).next().is_some()
        || owned.captures_of(thin_right).next().is_some()
        || ![f, g]
            .into_iter()
            .zip(owned.captures_of(outer))
            .all(|(symbol, capture)| {
                capture.source() == UnitClosureCaptureSource::Symbol(symbol)
                    && capture.mode() == ClosureCaptureMode::Owned
                    && capture.effect() == ClosureCaptureEffect::Move
            })
        || owned.captures_of(outer).count() != 2
    {
        return None;
    }
    Some(Exact {
        token: instance.source_token(),
        control: qualified(split),
        caller: Caller {
            token: instance.source_token(),
            item: instance.item(),
            root: root_body,
            split,
            condition: *condition,
            initial: [*base_stmt, *first, *second],
            assignments: [left_assignment, right_assignment],
            provider: *provider,
            last: *last,
            call: call.expression(),
            slots: [f, g],
            base: base_symbol,
            outer: outer_binding,
            arms: [left, right],
            thin: [thin_left, thin_right],
            enclosing: outer,
        },
        wrappers: [left, right],
        reference_spans: [lref, rref],
        thin: [thin_left, thin_right],
        outer,
    })
}

impl Exact {
    pub(super) fn certified_exclusive_base_use(
        &self,
        lambda: UnitExpressionId,
        uses: &[Span],
        capture: Span,
    ) -> bool {
        let [a, b] = uses else {
            return false;
        };
        let [left, right] = self.reference_spans;
        (([*a, *b] == [left, right]) || ([*a, *b] == [right, left]))
            && self
                .wrappers
                .iter()
                .zip(self.reference_spans)
                .any(|(id, span)| *id == lambda && span == capture)
    }
}

#[derive(Clone)]
pub(in crate::ssa) struct Caller {
    pub token: Token,
    pub item: lang_frontend::ast::ItemId,
    pub root: StatementId,
    pub split: ExpressionId,
    pub condition: ExpressionId,
    pub initial: [StatementId; 3],
    pub assignments: [ExpressionId; 2],
    pub provider: StatementId,
    pub last: StatementId,
    pub call: ExpressionId,
    pub slots: [UnitSymbolId; 2],
    pub base: UnitSymbolId,
    pub outer: UnitSymbolId,
    pub arms: [UnitExpressionId; 2],
    pub thin: [UnitExpressionId; 2],
    pub enclosing: UnitExpressionId,
}

#[derive(Clone)]
pub(in crate::ssa) struct OuterPair {
    token: Token,
    control: UnitExpressionId,
    pub(in crate::ssa) plans: [CallablePlan; 2],
    pub(in crate::ssa) caller: Caller,
}

impl std::fmt::Debug for OuterPair {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("OuterPair")
            .field("token", &self.token)
            .field("control", &self.control)
            .finish_non_exhaustive()
    }
}

impl OuterPair {
    pub(in crate::ssa) fn fields(&self, side: usize) -> Option<[(UnitSymbolId, SsaTypeId); 2]> {
        let [a, b] = self.plans.get(side)?.captures.as_slice() else {
            return None;
        };
        Some([(a.symbol, a.ty), (b.symbol, b.ty)])
    }
    pub(in crate::ssa) fn matches(&self, inputs: &crate::ssa::refine::RefineInputs<'_>) -> bool {
        inputs.source_token == self.caller.token
            && inputs.function_item == Some(self.caller.item)
            && matches!(inputs.body, crate::ssa::refine::RefineBody::Block(scope) if scope == self.caller.root)
    }
}

pub(super) fn declare_enclosing(
    module: &mut Module,
    site: &Exact,
    owned: &dyn UnitLoweringFacts,
    expression: UnitExpressionId,
    layouts: &CallableLayouts,
    span: Span,
    body: StatementId,
    return_type: UnitTypeId,
    choices: &mut Choices,
) -> Result<bool, LoweringError> {
    if expression != site.outer {
        return Ok(false);
    }
    let fields = owned.captures_of(expression).collect::<Vec<_>>();
    let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
    let invalid = || lowering_error(LoweringErrorKind::InvalidModel, span);
    let [left, right] = fields.as_slice() else {
        return Err(missing());
    };
    let signature = crate::ssa::model::CallableSignature {
        parameters: vec![],
        returns: vec![],
        never_returns: false,
    };
    let view = module
        .add_callable_view_type(signature.clone())
        .map_err(|_| invalid())?;
    let recipes = [
        [site.wrappers[0], site.thin[1]],
        [site.thin[0], site.wrappers[1]],
    ];
    let mut declared = Vec::new();
    for (side, recipe) in recipes.into_iter().enumerate() {
        let mut types = Vec::new();
        let mut captures = Vec::new();
        for (id, declared_capture) in recipe.into_iter().zip([left, right]) {
            let planned = layouts.get(&(site.token, id)).ok_or_else(missing)?;
            let UnitClosureCaptureSource::Symbol(symbol) = declared_capture.source() else {
                return Err(missing());
            };
            if module.callable_signature(planned.callable) != Some(&signature)
                || declared_capture.mode() != ClosureCaptureMode::Owned
                || declared_capture.effect() != ClosureCaptureEffect::Move
            {
                return Err(invalid());
            }
            types.push(planned.callable);
            captures.push(CapturePlan {
                symbol,
                unit_ty: declared_capture.ty(),
                ty: planned.callable,
                storage: planned.callable,
                callable_view: Some(view),
                concrete_view_source: None,
                mode: ClosureCaptureMode::Owned,
                effect: ClosureCaptureEffect::Move,
                span: declared_capture.reference_span(),
            });
        }
        let identity = format!(
            "unit.alt.scope.s{}.e{}.side{side}",
            site.control.source_unit().index(),
            site.control.expression().index()
        );
        let (callable, environment, parameters) = declaration::environment(
            module,
            &identity,
            signature.clone(),
            vec![],
            types.clone(),
            types
                .iter()
                .copied()
                .map(|ty| ClosureCaptureType {
                    mode: SsaCaptureMode::Owned,
                    ty,
                })
                .collect(),
            span,
        )?;
        let thunk = declaration::thunk(module, &identity, callable, vec![], parameters, span)?;
        if module.aggregate_fields(environment) != Some(types.as_slice()) {
            return Err(invalid());
        }
        declared.push(CallablePlan {
            scope: thunk,
            enclosing: None,
            source_token: site.token,
            source_unit: site.control.source_unit(),
            expression,
            callable,
            environment: Some(environment),
            thunk,
            body,
            span,
            parameter_symbols: vec![],
            parameter_modes: vec![],
            return_type,
            result_expression: None,
            captures,
            substitutions: BTreeMap::new(),
            static_self: None,
        });
    }
    let plans: [CallablePlan; 2] = declared.try_into().map_err(|_| invalid())?;
    if plans[0].thunk == plans[1].thunk
        || plans[0].environment == plans[1].environment
        || plans[0].callable == plans[1].callable
    {
        return Err(invalid());
    }
    let trace = OuterPair {
        token: site.token,
        control: site.control,
        plans,
        caller: site.caller.clone(),
    };
    if choices.insert(site.token, trace).is_some() {
        return Err(invalid());
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
