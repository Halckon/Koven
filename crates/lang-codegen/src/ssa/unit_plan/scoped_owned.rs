//! Source authority for a sealed nonescaping direct scoped owning call.
use super::*;
use lang_frontend::{
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitCallableOrigin, UnitClosureCaptureDescriptor,
        UnitClosureCaptureSource, UnitDropFact, UnitDropPoint, UnitDropTarget,
        UnitValueDeliveryFact, UnitValueDeliveryKind,
    },
    parser::{Expression, FunctionBody, FunctionForm, Statement, VariableKind},
    type_checking::{BuiltinType, ParameterMode, UnitCallDescriptor},
};
use std::{cell::OnceCell, collections::HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Worker {
    pub(crate) formal: UnitSymbolId,
    pub(crate) invoke: UnitExpressionId,
    pub(crate) parameter_span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Delivery {
    pub(crate) argument: UnitExpressionId,
    pub(crate) moved: UnitSymbolId,
    pub(crate) formation: UnitExpressionId,
}

type MoveKey = (UnitExpressionId, UnitExpressionId);
#[derive(Default)]
pub(super) struct Evidence {
    drops: OnceCell<HashMap<UnitSymbolId, Option<usize>>>,
    moves: OnceCell<HashMap<MoveKey, Option<usize>>>,
    captures: OnceCell<HashMap<UnitExpressionId, Vec<usize>>>,
}

impl Evidence {
    fn unique_drop<'a>(
        &self,
        rows: &'a [UnitDropFact],
        symbol: UnitSymbolId,
    ) -> Option<&'a UnitDropFact> {
        let indexed = self.drops.get_or_init(|| {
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
        });
        rows.get((*indexed.get(&symbol)?)?)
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

pub(super) fn can_receive(typed: &CompilationUnitTypes, key: &UnitFunctionInstanceKey) -> bool {
    if key.is_specialized() || !matches!(key.target(), UnitCallableTarget::Declaration(_)) {
        return false;
    }
    let Some(signature) = unit_callable_signature(typed, key.target()) else {
        return false;
    };
    let [formal] = signature.parameters() else {
        return false;
    };
    signature.receiver().is_none()
        && signature.type_parameters().is_empty()
        && signature.has_body()
        && is_unit(typed, signature.return_type())
        && formal.mode() == ParameterMode::Value
        && matches!(typed.types().get(formal.ty()), Some(UnitTypeKind::Function {
            move_only: true, parameters, return_type
        }) if parameters.is_empty() && is_unit(typed, *return_type))
}

pub(super) fn worker(
    template: &UnitFunctionTemplate,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    evidence: &Evidence,
) -> Option<Worker> {
    let source = template.source_unit;
    let signature = unit_callable_signature(typed, template.target)?;
    let [formal] = signature.parameters() else {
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
    let [formal_source] = parameters.as_slice() else {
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
    let [only] = elements.as_slice() else {
        return None;
    };
    let expression = match parsed.ast().statements().get(*only).ok()?.payload() {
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
        },
    )
}

pub(super) fn delivery(
    source: SourceUnitId,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    evidence: &Evidence,
    call: &UnitCallDescriptor,
    worker: Worker,
) -> Option<Delivery> {
    let site = call.expression();
    let [mapping] = call.arguments() else {
        return None;
    };
    let ty = typed.symbol_type(worker.formal)?;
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
        ) != (0, 0, ParameterMode::Value, ty)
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
    let [actual] = arguments.as_slice() else {
        return None;
    };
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
        || movement.parameter_span() != Some(worker.parameter_span)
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
    for capture in evidence.capture_rows(owned.captures(), formation) {
        let UnitClosureCaptureSource::Symbol(backing) = capture.source() else {
            return None;
        };
        if backing.source_unit() != source
            || capture.mode() != ClosureCaptureMode::Owned
            || capture.effect() != ClosureCaptureEffect::Move
            || capture.borrow_kind().is_some()
            || !roots.insert(backing)
        {
            return None;
        }
    }
    (!roots.is_empty()).then_some(Delivery {
        argument,
        moved: place.root(),
        formation,
    })
}
