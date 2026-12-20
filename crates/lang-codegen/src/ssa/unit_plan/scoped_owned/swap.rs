//! Source authority for the exact two-owner lexical permutation, independently
//! checked by the actual SSA edge and cleanup verifier after normal Refine.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{NameResolution, ReferenceTarget},
    parser::AssignmentOperator,
};

pub(super) struct Names {
    binders: HashMap<Span, UnitSymbolId>,
    reads: HashMap<Span, UnitSymbolId>,
}

impl Names {
    pub(super) fn new(unit: SourceUnitId, local: &NameResolution) -> Self {
        Self {
            binders: local
                .symbols()
                .iter()
                .filter_map(|s| {
                    (!s.is_synthetic()).then_some((s.span(), UnitSymbolId::new(unit, s.id())))
                })
                .collect(),
            reads: local
                .references()
                .iter()
                .filter_map(|reference| {
                    let ReferenceTarget::Symbol(symbol) = reference.target() else {
                        return None;
                    };
                    Some((reference.span(), UnitSymbolId::new(unit, *symbol)))
                })
                .collect(),
        }
    }

    pub(super) fn binder(&self, marker: Span) -> Option<UnitSymbolId> {
        self.binders.get(&marker).copied()
    }

    pub(super) fn reference(&self, parsed: &ParsedFile, id: ExpressionId) -> Option<UnitSymbolId> {
        let node = parsed.ast().expressions().get(id).ok()?;
        matches!(node.payload(), Expression::Name).then_some(())?;
        self.reads.get(&node.span()).copied()
    }

    fn binding(
        &self,
        parsed: &ParsedFile,
        statement: StatementId,
        expected: VariableKind,
        input: UnitSymbolId,
    ) -> Option<UnitSymbolId> {
        let Statement::LocalVariable { declaration } =
            parsed.ast().statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind,
            name,
            initializer,
            ..
        } = parsed.ast().items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let NameMarker::Present(marker) = *name else {
            return None;
        };
        (*kind == expected && self.reference(parsed, *initializer) == Some(input)).then_some(())?;
        self.binders.get(&marker).copied()
    }

    fn assignment(
        &self,
        parsed: &ParsedFile,
        statement: StatementId,
        lhs: UnitSymbolId,
        rhs: UnitSymbolId,
    ) -> Option<()> {
        let Statement::Block { elements } =
            parsed.ast().statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let [only] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } =
            parsed.ast().statements().get(*only).ok()?.payload()
        else {
            return None;
        };
        let Expression::Assignment {
            target,
            operator: AssignmentOperator::Assign,
            value,
            ..
        } = parsed.ast().expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        (self.reference(parsed, *target) == Some(lhs)
            && self.reference(parsed, *value) == Some(rhs))
        .then_some(())
    }

    fn retire(
        &self,
        proof: &CheckedSource<'_>,
        statement: StatementId,
        binding: UnitSymbolId,
        formal: &UnitCallableParameter,
    ) -> Option<CoOwner> {
        let &CheckedSource {
            parsed,
            typed,
            owned,
            evidence,
            ..
        } = proof;
        let unit = binding.source_unit();
        let Statement::LocalVariable { declaration } =
            parsed.ast().statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            initializer,
            ..
        } = parsed.ast().items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call {
            callee, arguments, ..
        } = parsed.ast().expressions().get(*initializer).ok()?.payload()
        else {
            return None;
        };
        let invoke = UnitExpressionId::new(unit, *initializer);
        let call = typed.call(invoke)?;
        let reported_origin = owned
            .callable_origin(UnitExpressionId::new(unit, *callee))
            .map(|f| f.origin());
        if !arguments.is_empty()
            || self.reference(parsed, *callee) != Some(binding)
            || call.target() != UnitCallTarget::FunctionValue
            || call.receiver().is_some()
            || call.aborts()
            || !is_unit(typed, call.return_type())
            || owned.call_may_dispatch(invoke) != Some(true)
            || matches!(
                reported_origin,
                Some(
                    UnitCallableOrigin::Lambda(_)
                        | UnitCallableOrigin::KnownFunction(_)
                        | UnitCallableOrigin::FactoryResult(_)
                )
            )
        {
            return None;
        }
        // The selected concrete source may differ with parity; this is a
        // currently named owner at an exact cleanup point, not a guessed input.
        let drop = evidence.unique_drop(owned.drops(), binding)?;
        (drop.point() == UnitDropPoint::CallReturn(invoke)).then_some(CoOwner {
            formal: formal.symbol()?,
            invoke,
            parameter_span: formal.span(),
        })
    }
}

pub(super) fn worker(
    template: &UnitFunctionTemplate,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    evidence: &Evidence,
    names: &ValidatedCompilationUnitNames,
    [left, right, flags]: [&UnitCallableParameter; 3],
) -> Option<Worker> {
    let unit = template.source_unit;
    let source = names.names().source_units().get(unit.index())?;
    if source.source_unit() != unit {
        return None;
    }
    let mut names = evidence.local_names.borrow_mut();
    let names = names
        .entry(unit)
        .or_insert_with(|| Names::new(unit, source.resolution()));
    let Item::Function { form, .. } = parsed.ast().items().get(template.item).ok()?.payload()
    else {
        return None;
    };
    let block = match form {
        FunctionForm::ImplicitUnitBlock(block)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(block),
            ..
        } => *block,
        _ => return None,
    };
    let Statement::Block { elements } = parsed.ast().statements().get(block).ok()?.payload() else {
        return None;
    };
    let [first, second, statement, call_left, call_right] = elements.as_slice() else {
        return None;
    };
    let f = names.binding(parsed, *first, VariableKind::Var, left.symbol()?)?;
    let g = names.binding(parsed, *second, VariableKind::Var, right.symbol()?)?;
    let Statement::For { source, body, .. } =
        parsed.ast().statements().get(*statement).ok()?.payload()
    else {
        return None;
    };
    let provider = checked_provider(unit, *statement, flags.symbol()?, *source, typed, owned)?;
    let Statement::Block { elements } = parsed.ast().statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [save, into_left, into_right] = elements.as_slice() else {
        return None;
    };
    let saved = names.binding(parsed, *save, VariableKind::Val, f)?;
    if f == g
        || f == saved
        || g == saved
        || [f, g, saved]
            .iter()
            .any(|symbol| typed.symbol_type(*symbol) != Some(left.ty()))
    {
        return None;
    }
    names.assignment(parsed, *into_left, f, g)?;
    names.assignment(parsed, *into_right, g, saved)?;
    let proof = CheckedSource {
        source: unit,
        parsed,
        typed,
        owned,
        evidence,
    };
    let first = names.retire(&proof, *call_left, f, left)?;
    let second = names.retire(&proof, *call_right, g, right)?;
    Some(Worker {
        formal: first.formal,
        invoke: first.invoke,
        parameter_span: first.parameter_span,
        second: Some(second),
        locals: Some([f, g, saved]),
        rhs: None,
        nested: None,
        forward: None,
        invariant_provider: Some(provider),
    })
}
