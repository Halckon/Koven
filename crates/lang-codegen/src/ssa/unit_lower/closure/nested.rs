//! Narrow nested-thunk layout proof; shared access to an owned outer slot.
use super::*;
use lang_frontend::type_checking::{CompilationUnitTypes, IntrinsicTypeConstructor};

pub(super) fn admit(
    owned: &dyn UnitLoweringFacts,
    typed: &CompilationUnitTypes,
    inner: UnitExpressionId,
    outer: UnitExpressionId,
) -> bool {
    shared_parent_field(owned, inner, outer).is_some_and(|capture| {
        matches!(
            typed.types().get(capture.ty()),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::List,
                ..
            })
        )
    })
}

fn shared_parent_field(
    owned: &dyn UnitLoweringFacts,
    inner: UnitExpressionId,
    outer: UnitExpressionId,
) -> Option<lang_frontend::ownership_checking::UnitClosureCaptureDescriptor> {
    let mut nested = owned.captures_of(inner);
    let mut enclosing = owned.captures_of(outer);
    let (Some(nested_capture), Some(enclosing_capture)) = (nested.next(), enclosing.next()) else {
        return None;
    };
    (nested.next().is_none()
        && enclosing.next().is_none()
        && matches!(nested_capture.source(), UnitClosureCaptureSource::Symbol(_))
        && nested_capture.source() == enclosing_capture.source()
        && nested_capture.ty() == enclosing_capture.ty()
        && enclosing_capture.mode() == ClosureCaptureMode::Owned
        && enclosing_capture.effect() == ClosureCaptureEffect::Move
        && nested_capture.mode() == ClosureCaptureMode::Shared
        && nested_capture.effect() == ClosureCaptureEffect::Borrow)
        .then_some(*enclosing_capture)
}

/// The only callable-field composition currently admitted is an immediately
/// used lexical child borrowing its parent's single selected thin field.
pub(super) fn thin_child(
    owned: &dyn UnitLoweringFacts,
    typed: &CompilationUnitTypes,
    parsed: &lang_frontend::parser::ParsedFile,
    inner: UnitExpressionId,
    outer: UnitExpressionId,
    (names, references): (
        &ValidatedCompilationUnitNames,
        &BTreeMap<(usize, usize), UnitSymbolId>,
    ),
) -> bool {
    let shape = || {
        use lang_frontend::parser::{Item, NameMarker, Statement, VariableKind};
        let field = shared_parent_field(owned, inner, outer)?;
        if !capture_layout::unit_callable(typed, field.ty())
            || !owned.closure(outer)?.move_owned()
            || owned.closure(inner)?.move_owned()
        {
            return None;
        }
        let ast = parsed.ast();
        let Expression::Lambda { body, .. } =
            ast.expressions().get(outer.expression()).ok()?.payload()
        else {
            return None;
        };
        let Statement::LambdaBody { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [bind, terminal] = elements.as_slice() else {
            return None;
        };
        let val = |stmt| {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(stmt).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name: NameMarker::Present(name),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            Some((*name, *initializer))
        };
        let (binder, literal) = val(*bind)?;
        if literal != inner.expression() {
            return None;
        }
        let (_, call) = val(*terminal)?;
        let Expression::Call {
            callee, arguments, ..
        } = ast.expressions().get(call).ok()?.payload()
        else {
            return None;
        };
        let callee = ast.expressions().get(*callee).ok()?;
        if !arguments.is_empty() || !matches!(callee.payload(), Expression::Name) {
            return None;
        }
        let symbol = references.get(&span_key(callee.span()))?;
        let declaration = names
            .names()
            .source_units()
            .get(symbol.source_unit().index())?
            .resolution()
            .symbols()
            .get(symbol.symbol().index())?;
        (symbol.source_unit() == outer.source_unit() && declaration.span() == binder).then_some(())
    };
    shape().is_some()
}

type Staged = BTreeMap<
    (
        crate::ssa::lowering_support::callable_instances::SourceToken,
        UnitExpressionId,
    ),
    (Option<UnitExpressionId>, CallablePlan),
>;

pub(super) fn bind_enclosing_thunks(
    staged: Staged,
) -> Result<BTreeMap<CallablePlanKey, CallablePlan>, LoweringError> {
    let thunks = staged
        .iter()
        .map(|(key, (_, plan))| (*key, plan.thunk))
        .collect::<BTreeMap<_, _>>();
    staged
        .into_iter()
        .map(|((source, expression), (enclosing, mut plan))| {
            if let Some(enclosing) = enclosing {
                plan.scope = *thunks
                    .get(&(source, enclosing))
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, plan.span))?;
            }
            Ok(((plan.scope, expression), plan))
        })
        .collect()
}
