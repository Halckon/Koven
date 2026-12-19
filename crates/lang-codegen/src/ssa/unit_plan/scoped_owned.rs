//! Source authority for a sealed nonescaping direct scoped owning call.
mod nested;
mod observation;
pub(in crate::ssa) mod relay;
mod rhs;
mod swap;
pub(crate) use nested::Nested;
pub(crate) use rhs::Rhs;

use super::*;
use lang_frontend::{
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitCallableOrigin, UnitClosureCaptureDescriptor,
        UnitClosureCaptureSource, UnitDropFact, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction as Action, UnitIterationExitKind, UnitIterationSourceAccess,
        UnitLoanTarget, UnitValueDeliveryFact, UnitValueDeliveryKind,
    },
    parser::{Expression, FunctionBody, FunctionForm, LiteralKind, Statement, VariableKind},
    type_checking::{
        BuiltinType, IntrinsicTypeConstructor, IterationProvider, ParameterMode,
        SequentialContainerKind, UnitCallDescriptor, UnitCallableParameter,
        UnitSequentialIterationBinding, UnitStatementId,
    },
};
use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Worker {
    pub(crate) formal: UnitSymbolId,
    pub(crate) invoke: UnitExpressionId,
    pub(crate) parameter_span: Span,
    pub(crate) invariant_provider: Option<UnitStatementId>,
    pub(crate) second: Option<CoOwner>,
    pub(crate) locals: Option<[UnitSymbolId; 3]>,
    pub(crate) rhs: Option<Rhs>,
    pub(crate) nested: Option<Nested>,
    pub(in crate::ssa) forward: Option<relay::Forward>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CoOwner {
    pub(crate) formal: UnitSymbolId,
    pub(crate) invoke: UnitExpressionId,
    pub(crate) parameter_span: Span,
}

impl Worker {
    pub(crate) fn owners(self) -> usize {
        if self.second.is_some() { 2 } else { 1 }
    }

    pub(crate) fn argument_ordinal(self, logical: usize) -> Option<usize> {
        self.at(logical)?;
        Some(logical + usize::from(self.rhs.is_some()))
    }

    pub(crate) fn at_argument(self, ordinal: usize) -> Option<CoOwner> {
        self.at(ordinal.checked_sub(usize::from(self.rhs.is_some()))?)
    }

    pub(crate) fn at(self, ordinal: usize) -> Option<CoOwner> {
        match ordinal {
            0 => Some(CoOwner {
                formal: self.formal,
                invoke: self.invoke,
                parameter_span: self.parameter_span,
            }),
            1 => self.second,
            _ => None,
        }
    }
}

/// Provisional source selection without any physical closure layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct ScalarSnapshotSelection {
    pub(in crate::ssa) initializer: UnitExpressionId,
    pub(in crate::ssa) root: UnitSymbolId,
    pub(in crate::ssa) ty: UnitTypeId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Delivery {
    pub(crate) ordinal: usize,
    pub(crate) argument: UnitExpressionId,
    pub(crate) moved: UnitSymbolId,
    pub(crate) formation: UnitExpressionId,
    /// The accepted worker's exact formal, not the signature's function type alone.
    pub(crate) formal: UnitSymbolId,
    /// For a single capture, retain the complete checked environment input row.
    /// Multi-capture workers keep their current selected-effect verification.
    pub(crate) single_capture: Option<UnitClosureCaptureDescriptor>,
    pub(in crate::ssa) scalar_snapshot: Option<ScalarSnapshotSelection>,
}

/// The source-qualified AST and the same typed and ownership facts used to
/// authenticate the exact lexical route or delivery site.
pub(super) struct CheckedSource<'a> {
    pub(super) source: SourceUnitId,
    pub(super) parsed: &'a ParsedFile,
    pub(super) typed: &'a CompilationUnitTypes,
    pub(super) owned: &'a dyn UnitLoweringFacts,
    pub(super) evidence: &'a Evidence,
}

type MoveKey = (UnitExpressionId, UnitExpressionId);
#[derive(Default)]
pub(super) struct Evidence {
    drops: OnceCell<HashMap<UnitSymbolId, Option<usize>>>,
    relay_ingress: OnceCell<relay::IngressIndex>,
    moves: OnceCell<HashMap<MoveKey, Option<usize>>>,
    captures: OnceCell<HashMap<UnitExpressionId, Vec<usize>>>,
    local_names: RefCell<HashMap<SourceUnitId, swap::Names>>,
}

impl Evidence {
    fn unique_drop<'a>(
        &self,
        rows: &'a [UnitDropFact],
        symbol: UnitSymbolId,
    ) -> Option<&'a UnitDropFact> {
        self.unique_named_row(rows, symbol).map(|(_, row)| row)
    }

    pub(super) fn unique_named_row<'a>(
        &self,
        rows: &'a [UnitDropFact],
        symbol: UnitSymbolId,
    ) -> Option<(usize, &'a UnitDropFact)> {
        let indexed = self.named_rows(rows);
        let ordinal = (*indexed.get(&symbol)?)?;
        Some((ordinal, rows.get(ordinal)?))
    }

    fn named_rows(&self, rows: &[UnitDropFact]) -> &HashMap<UnitSymbolId, Option<usize>> {
        self.drops.get_or_init(|| {
            let mut index = HashMap::new();
            for (ordinal, drop) in rows.iter().enumerate() {
                if let UnitDropTarget::Named(owner) = drop.target() {
                    index
                        .entry(owner)
                        .and_modify(|prior| *prior = None)
                        .or_insert(Some(ordinal));
                }
            }
            index
        })
    }

    fn unique_move<'a>(
        &self,
        rows: &'a [UnitValueDeliveryFact],
        key: MoveKey,
    ) -> Option<&'a UnitValueDeliveryFact> {
        let indexed = self.moves.get_or_init(|| {
            let mut index = HashMap::new();
            for (ordinal, row) in rows.iter().enumerate() {
                index
                    .entry((row.call(), row.argument()))
                    .and_modify(|prior| *prior = None)
                    .or_insert(Some(ordinal));
            }
            index
        });
        rows.get((*indexed.get(&key)?)?)
    }

    fn capture_rows<'a>(
        &'a self,
        rows: &'a [UnitClosureCaptureDescriptor],
        formation: UnitExpressionId,
    ) -> impl Iterator<Item = &'a UnitClosureCaptureDescriptor> + 'a {
        let indexed = self.captures.get_or_init(|| {
            let mut index: HashMap<_, Vec<_>> = HashMap::new();
            for (ordinal, row) in rows.iter().enumerate() {
                index.entry(row.lambda()).or_default().push(ordinal);
            }
            index
        });
        indexed
            .get(&formation)
            .into_iter()
            .flatten()
            .map(move |&ordinal| &rows[ordinal])
    }
}

fn is_unit(typed: &CompilationUnitTypes, ty: UnitTypeId) -> bool {
    typed.types().get(ty) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
}

fn borrowed_boolean_list(typed: &CompilationUnitTypes, formal: &UnitCallableParameter) -> bool {
    formal.mode() == ParameterMode::Borrow
        && matches!(typed.types().get(formal.ty()), Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::List, arguments
        }) if matches!(arguments.as_slice(), [element] if typed.types().get(*element)
            == Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))))
}

pub(super) fn can_receive(typed: &CompilationUnitTypes, key: &UnitFunctionInstanceKey) -> bool {
    if key.is_specialized() || !matches!(key.target(), UnitCallableTarget::Declaration(_)) {
        return false;
    }
    let Some(signature) = unit_callable_signature(typed, key.target()) else {
        return false;
    };
    let formal_ok = |formal: &UnitCallableParameter| {
        formal.mode() == ParameterMode::Value
            && matches!(typed.types().get(formal.ty()), Some(UnitTypeKind::Function {
                move_only: true, parameters, return_type
            }) if parameters.is_empty() && is_unit(typed, *return_type))
    };
    (match signature.parameters() {
        [formal] => formal_ok(formal),
        [formal, flags] => formal_ok(formal) && borrowed_boolean_list(typed, flags),
        [left, right, flags] => {
            (formal_ok(left)
                && formal_ok(right)
                && left.ty() == right.ty()
                && borrowed_boolean_list(typed, flags))
                || (rhs::is_input_list(typed, left)
                    && formal_ok(right)
                    && rhs::is_flag(typed, flags))
        }
        _ => false,
    }) && signature.receiver().is_none()
        && signature.type_parameters().is_empty()
        && signature.has_body()
        && is_unit(typed, signature.return_type())
}

pub(super) fn worker(
    template: &UnitFunctionTemplate,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    evidence: &Evidence,
    names: &ValidatedCompilationUnitNames,
) -> Option<Worker> {
    let source = template.source_unit;
    let signature = unit_callable_signature(typed, template.target)?;
    if let [left, right, flags] = signature.parameters() {
        if rhs::is_input_list(typed, left) {
            return rhs::worker(
                template,
                parsed,
                typed,
                owned,
                evidence,
                names,
                [left, right, flags],
            );
        }
        return swap::worker(
            template,
            parsed,
            typed,
            owned,
            evidence,
            names,
            [left, right, flags],
        );
    }
    let ([formal] | [formal, _]) = signature.parameters() else {
        return None;
    };
    let owner = formal
        .symbol()
        .filter(|owner| owner.source_unit() == source)?;
    let Item::Function {
        parameters, form, ..
    } = parsed.ast().items().get(template.item).ok()?.payload()
    else {
        return None;
    };
    let ([formal_source] | [formal_source, _]) = parameters.as_slice() else {
        return None;
    };
    let NameMarker::Present(marker) = formal_source.name else {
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
    if let ([first, provider, invoke], [cb, flags]) = (elements.as_slice(), signature.parameters())
    {
        return nested::worker(
            &CheckedSource {
                source,
                parsed,
                typed,
                owned,
                evidence,
            },
            names,
            cb,
            flags,
            [*first, *provider, *invoke],
        );
    }
    let (only, invariant_provider) = match (elements.as_slice(), signature.parameters()) {
        ([only], [_]) => (*only, None),
        ([provider, only], [_, flags]) => (
            *only,
            Some(invariant_loop(
                source,
                *provider,
                flags.symbol()?,
                parsed,
                typed,
                owned,
            )?),
        ),
        _ => return None,
    };
    let expression = match parsed.ast().statements().get(only).ok()?.payload() {
        Statement::Expression { expression } => *expression,
        Statement::LocalVariable { declaration } => {
            let Item::Variable {
                kind: VariableKind::Val,
                initializer,
                ..
            } = parsed.ast().items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            *initializer
        }
        _ => return None,
    };
    let Expression::Call {
        callee, arguments, ..
    } = parsed.ast().expressions().get(expression).ok()?.payload()
    else {
        return None;
    };
    let invoke = UnitExpressionId::new(source, expression);
    let operand = UnitExpressionId::new(source, *callee);
    let inner = typed.call(invoke)?;
    if !arguments.is_empty()
        || inner.target() != UnitCallTarget::FunctionValue
        || inner.receiver().is_some()
        || inner.aborts()
        || !is_unit(typed, inner.return_type())
        || owned.call_may_dispatch(invoke) != Some(true)
        || !matches!(owned.callable_origin(operand).map(|f| f.origin()),
            Some(UnitCallableOrigin::Parameter(actual)) if actual == owner)
    {
        return None;
    }
    let drop = evidence.unique_drop(owned.drops(), owner)?;
    (drop.point() == UnitDropPoint::CallReturn(invoke) && drop.value_origin() == marker).then_some(
        Worker {
            formal: owner,
            invoke,
            parameter_span: formal.span(),
            invariant_provider,
            second: None,
            locals: None,
            rhs: None,
            nested: None,
            forward: None,
        },
    )
}

// Restrict the first loop body to effect-free scalar bindings, rather than
// assuming that liveness or matching names alone prove unchanged ownership.
fn invariant_loop(
    unit: SourceUnitId,
    statement: lang_frontend::ast::StatementId,
    flags: UnitSymbolId,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
) -> Option<UnitStatementId> {
    let Statement::For { source, body, .. } =
        parsed.ast().statements().get(statement).ok()?.payload()
    else {
        return None;
    };
    let Statement::Block { elements } = parsed.ast().statements().get(*body).ok()?.payload() else {
        return None;
    };
    for element in elements {
        let Statement::LocalVariable { declaration } =
            parsed.ast().statements().get(*element).ok()?.payload()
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
        if !matches!(
            parsed.ast().expressions().get(*initializer).ok()?.payload(),
            Expression::Literal(LiteralKind::Integer(_) | LiteralKind::Boolean(_))
        ) {
            return None;
        }
    }
    checked_provider(unit, statement, flags, *source, typed, owned)
}

fn checked_provider(
    unit: SourceUnitId,
    statement: lang_frontend::ast::StatementId,
    flags: UnitSymbolId,
    source: lang_frontend::ast::ExpressionId,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
) -> Option<UnitStatementId> {
    let qualified = UnitStatementId::new(unit, statement);
    let plan = owned.iteration(qualified)?;
    let descriptor = plan.descriptor();
    if typed.sequential_iteration(qualified) != Some(descriptor)
        || descriptor.source() != UnitExpressionId::new(unit, source)
        || descriptor.statement() != qualified
        || descriptor.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
        || !matches!(
            descriptor.binding(),
            UnitSequentialIterationBinding::Discard
        )
        || plan.source_access() != UnitIterationSourceAccess::Shared
        || !matches!(plan.source(), Some(UnitLoanTarget::Place(place))
            if place.is_root() && place.root() == flags)
    {
        return None;
    }
    let [back, done] = plan.exits() else {
        return None;
    };
    (back.kind() == UnitIterationExitKind::Fallthrough
        && back.actions() == [Action::EndElement(qualified)]
        && done.kind() == UnitIterationExitKind::Exhaustion
        && done.actions()
            == [
                Action::FinishProvider(qualified),
                Action::EndSource(qualified),
            ])
    .then_some(qualified)
}

pub(super) fn delivery(
    proof: &CheckedSource<'_>,
    call: &UnitCallDescriptor,
    worker: Worker,
    ordinal: usize,
    names: &ValidatedCompilationUnitNames,
) -> Option<Delivery> {
    let &CheckedSource {
        source,
        parsed,
        typed,
        owned,
        evidence,
    } = proof;
    let site = call.expression();
    let mappings = call.arguments();
    let owner = worker.at_argument(ordinal)?;
    let owners = worker.owners();
    let mapping = mappings.get(ordinal)?;
    let provider = worker.invariant_provider.is_some();
    if mappings.len()
        != if worker.rhs.is_some() {
            3
        } else {
            owners + usize::from(provider)
        }
    {
        return None;
    }
    if provider {
        let flags = mappings.get(owners)?;
        if (
            flags.argument_index(),
            flags.parameter_index(),
            flags.mode(),
        ) != (owners, owners, ParameterMode::Borrow)
            || flags.crosses_thread()
        {
            return None;
        }
    }
    let ty = typed.symbol_type(owner.formal)?;
    if site.source_unit() != source
        || call.receiver().is_some()
        || call.aborts()
        || !is_unit(typed, call.return_type())
        || call.borrow_return().is_some()
        || owned.call_may_dispatch(site) != Some(true)
        || (
            mapping.argument_index(),
            mapping.parameter_index(),
            mapping.mode(),
            mapping.parameter_type(),
        ) != (ordinal, ordinal, ParameterMode::Value, ty)
        || mapping.crosses_thread()
    {
        return None;
    }
    let Expression::Call { arguments, .. } = parsed
        .ast()
        .expressions()
        .get(site.expression())
        .ok()?
        .payload()
    else {
        return None;
    };
    if arguments.len() != mappings.len() {
        return None;
    }
    let actual = &arguments[ordinal];
    let mut rhs_list_root = None;
    if let Some(rhs) = worker.rhs {
        let list = &mappings[0];
        let flag = &mappings[2];
        if (
            list.argument_index(),
            list.parameter_index(),
            list.mode(),
            list.parameter_type(),
        ) != (0, 0, ParameterMode::Value, typed.symbol_type(rhs.list)?)
            || (flag.argument_index(), flag.parameter_index(), flag.mode())
                != (2, 2, ParameterMode::Borrow)
            || typed.types().get(flag.parameter_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
            || list.crosses_thread()
            || flag.crosses_thread()
        {
            return None;
        }
        let list_argument = UnitExpressionId::new(source, arguments[0].value);
        let flag_argument = UnitExpressionId::new(source, arguments[2].value);
        let list_move = evidence.unique_move(owned.value_deliveries(), (site, list_argument))?;
        let list_root = list_move.place().filter(|p| p.is_root())?.root();
        rhs_list_root = Some(list_root);
        if list_move.kind() != UnitValueDeliveryKind::Move
            || list_root.source_unit() != source
            || list_move.parameter_span() != Some(rhs.list_parameter_span)
            || typed.expression_type(list_argument) != Some(list.parameter_type())
            || !owned.call_argument_completed(list_argument)
            || typed.expression_falls_through(list_argument) != Some(true)
            || !owned.call_argument_completed(flag_argument)
            || typed.expression_falls_through(flag_argument) != Some(true)
        {
            return None;
        }
    } else if let Some(provider) = arguments.get(owners) {
        let provider = UnitExpressionId::new(source, provider.value);
        if !owned.call_argument_completed(provider)
            || typed.expression_falls_through(provider) != Some(true)
        {
            return None;
        }
    }
    let argument = UnitExpressionId::new(source, actual.value);
    if typed.expression_type(argument) != Some(ty)
        || !owned.call_argument_completed(argument)
        || typed.expression_falls_through(argument) != Some(true)
    {
        return None;
    }
    let movement = evidence.unique_move(owned.value_deliveries(), (site, argument))?;
    let place = movement.place().filter(|place| place.is_root())?;
    if movement.kind() != UnitValueDeliveryKind::Move
        || place.root().source_unit() != source
        || movement.parameter_span() != Some(owner.parameter_span)
        || rhs_list_root == Some(place.root())
    {
        return None;
    }
    let UnitCallableOrigin::Lambda(formation) = owned.callable_origin(argument)?.origin() else {
        return None;
    };
    if formation.source_unit() != source
        || typed.expression_type(formation) != Some(ty)
        || !matches!(owned.callable_origin(formation).map(|row| row.origin()),
            Some(UnitCallableOrigin::Lambda(origin)) if origin == formation)
    {
        return None;
    }
    // The selected-effect check rechecks the actual SSA layout and thunk; here
    // reject borrowed/mixed environments before building a private call edge.
    let mut roots = BTreeSet::new();
    let mut single_capture = None;
    let mut scalar_snapshot = None;
    for capture in evidence.capture_rows(owned.captures(), formation) {
        let UnitClosureCaptureSource::Symbol(backing) = capture.source() else {
            return None;
        };
        if backing.source_unit() != source
            || capture.mode() != ClosureCaptureMode::Owned
            || capture.borrow_kind().is_some()
            || !roots.insert(backing)
        {
            return None;
        }
        match capture.effect() {
            ClosureCaptureEffect::Move => {}
            ClosureCaptureEffect::Copy
                if owners == 1
                    && ordinal == 0
                    && !provider
                    && worker.rhs.is_none()
                    && worker.nested.is_none()
                    && typed.types().get(capture.ty())
                        == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                    && typed.symbol_type(backing) == Some(capture.ty()) =>
            {
                if !observation::allows_scoped_print(proof, names, formation, backing, capture.ty())
                {
                    return None;
                }
                scalar_snapshot = Some(ScalarSnapshotSelection {
                    initializer: immutable_runtime_snapshot(
                        proof,
                        names,
                        backing,
                        formation,
                        capture.ty(),
                    )?,
                    root: backing,
                    ty: capture.ty(),
                });
            }
            _ => return None,
        }
        single_capture = (roots.len() == 1).then_some(*capture);
    }
    if scalar_snapshot.is_some() && roots.len() != 1 {
        return None;
    }
    (!roots.is_empty()).then_some(Delivery {
        ordinal,
        argument,
        moved: place.root(),
        formation,
        formal: owner.formal,
        single_capture,
        scalar_snapshot,
    })
}

/// Prove the source binding separately from its capture effect. A copy of an
/// immutable runtime Int is not a move, a borrowed loan, or a second holder.
fn immutable_runtime_snapshot(
    proof: &CheckedSource<'_>,
    names: &ValidatedCompilationUnitNames,
    backing: UnitSymbolId,
    formation: UnitExpressionId,
    int: UnitTypeId,
) -> Option<UnitExpressionId> {
    let source = names.names().source_units().get(proof.source.index())?;
    if source.source_unit() != proof.source {
        return None;
    }
    let ast = proof.parsed.ast();
    let formation = ast.expressions().get(formation.expression()).ok()?;
    let mut names = proof.evidence.local_names.borrow_mut();
    let names = names
        .entry(proof.source)
        .or_insert_with(|| swap::Names::new(proof.source, source.resolution()));
    ast.statements().iter().find_map(|(_, statement)| {
        let Statement::LocalVariable { declaration } = statement.payload() else {
            return None;
        };
        let Ok(declaration) = ast.items().get(*declaration) else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(marker),
            initializer,
            ..
        } = declaration.payload()
        else {
            return None;
        };
        if names.binder(*marker) != Some(backing)
            || declaration.span().end() > formation.span().start()
        {
            return None;
        }
        let initializer = UnitExpressionId::new(proof.source, *initializer);
        proof
            .typed
            .call(initializer)
            .is_some_and(|call| {
                matches!(
                    call.target(),
                    lang_frontend::type_checking::UnitCallTarget::Declaration(_)
                ) && call.arguments().is_empty()
                    && call.receiver().is_none()
                    && call.borrow_return().is_none()
                    && !call.aborts()
                    && call.return_type() == int
                    && proof.owned.call_may_dispatch(initializer) == Some(true)
            })
            .then_some(initializer)
    })
}
