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

/// A direct array/list initializer lambda. Capture-free initializers need only
/// the index parameter; shared non-callable captures reborrow from the
/// enclosing thunk's locals or shared environment.
pub(super) fn array_initializer(
    owned: &dyn UnitLoweringFacts,
    typed: &CompilationUnitTypes,
    parsed: &lang_frontend::parser::ParsedFile,
    inner: UnitExpressionId,
) -> bool {
    use lang_frontend::type_checking::{ContainerConstructionKind, SequentialContainerKind};
    owned.captures_of(inner).all(|capture| {
        capture.mode() == ClosureCaptureMode::Shared
            && capture.effect() == ClosureCaptureEffect::Borrow
            && capture.borrow_kind() == Some(lang_frontend::ownership_checking::LoanKind::Shared)
            && !capture_layout::unit_callable(typed, capture.ty())
    }) && typed.container_constructions().iter().any(|ctor| {
        let id = ctor.expression();
        id.source_unit() == inner.source_unit()
            && ctor.kind() == ContainerConstructionKind::RuntimeLength
            && matches!(
                ctor.container(),
                SequentialContainerKind::Array | SequentialContainerKind::List
            )
            && parsed.ast().expressions().get(id.expression()).is_ok_and(|node| {
                matches!(node.payload(), Expression::Call { arguments, .. }
                    if matches!(arguments.as_slice(), [_, init] if init.value == inner.expression()))
            })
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

fn distinct_thin_fields(
    owned: &dyn UnitLoweringFacts,
    typed: &CompilationUnitTypes,
    inner: UnitExpressionId,
    outer: UnitExpressionId,
) -> bool {
    let parents: Vec<_> = owned.captures_of(outer).collect();
    let children: Vec<_> = owned.captures_of(inner).collect();
    let ([a, b], [_, _]) = (parents.as_slice(), children.as_slice()) else {
        return false;
    };
    a.source() != b.source()
        && parents.iter().all(|p| {
            matches!(p.source(), UnitClosureCaptureSource::Symbol(_))
                && p.mode() == ClosureCaptureMode::Owned
                && p.effect() == ClosureCaptureEffect::Move
                && capture_layout::unit_callable(typed, p.ty())
                && children
                    .iter()
                    .filter(|c| {
                        c.source() == p.source()
                            && c.ty() == p.ty()
                            && c.mode() == ClosureCaptureMode::Shared
                            && c.effect() == ClosureCaptureEffect::Borrow
                    })
                    .count()
                    == 1
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ThinChild {
    ImmediateChoice,
    IdleProvider { single: bool },
}

/// Admit an immediately used lexical child of a selected thin field or one
/// retaining one or two thin field borrows across a verified idle List loop.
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
) -> Option<ThinChild> {
    let shape = || {
        use lang_frontend::parser::{Item, NameMarker, Statement, VariableKind};
        let two = distinct_thin_fields(owned, typed, inner, outer);
        if (!two
            && !capture_layout::unit_callable(
                typed,
                shared_parent_field(owned, inner, outer)?.ty(),
            ))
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
        let (bind, terminal, shape) = match elements.as_slice() {
            [bind, terminal] if !two => (bind, terminal, ThinChild::ImmediateChoice),
            [bind, idle, terminal] => {
                let Statement::For { source, body, .. } =
                    ast.statements().get(*idle).ok()?.payload()
                else {
                    return None;
                };
                let (Statement::ControlBody { elements } | Statement::Block { elements }) =
                    ast.statements().get(*body).ok()?.payload()
                else {
                    return None;
                };
                use lang_frontend::{
                    ownership_checking::{
                        UnitIterationExitKind, UnitIterationSourceAccess, UnitLoanTarget,
                    },
                    type_checking::{
                        IterationProvider, SequentialContainerKind, UnitSequentialIterationBinding,
                        UnitStatementId,
                    },
                };
                let id = UnitStatementId::new(outer.source_unit(), *idle);
                let descriptor = typed.sequential_iteration(id)?;
                let plan = owned.iteration(id)?;
                let [first, second] = plan.exits() else {
                    return None;
                };
                if plan.descriptor() != descriptor
                    || descriptor.source() != UnitExpressionId::new(outer.source_unit(), *source)
                    || descriptor.provider()
                        != IterationProvider::Sequential(SequentialContainerKind::List)
                    || descriptor.binding() != &UnitSequentialIterationBinding::Discard
                    || typed.types().get(descriptor.element_type())
                        != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                    || plan.source_access() != UnitIterationSourceAccess::Temporary
                    || plan.source() != Some(&UnitLoanTarget::Temporary(descriptor.source()))
                    || !plan.bindings().is_empty()
                    || (elements.is_empty()
                        && !matches!(
                            (first.kind(), second.kind()),
                            (
                                UnitIterationExitKind::Fallthrough,
                                UnitIterationExitKind::Exhaustion
                            ) | (
                                UnitIterationExitKind::Exhaustion,
                                UnitIterationExitKind::Fallthrough
                            )
                        ))
                {
                    return None;
                }
                if !elements.is_empty()
                    && (two || !verified_single_jump(parsed, id, elements, plan))
                {
                    return None;
                }
                (bind, terminal, ThinChild::IdleProvider { single: !two })
            }
            _ => return None,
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
        (symbol.source_unit() == outer.source_unit() && declaration.span() == binder)
            .then_some(shape)
    };
    shape()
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

/// A jump may transport the child only when both exits certify exact retirement.
fn verified_single_jump(
    parsed: &lang_frontend::parser::ParsedFile,
    statement: lang_frontend::type_checking::UnitStatementId,
    elements: &[StatementId],
    plan: &lang_frontend::ownership_checking::UnitIterationOwnershipPlan,
) -> bool {
    use lang_frontend::{
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit,
        },
        parser::Statement,
    };
    let checked = || {
        let [only] = elements else {
            return None;
        };
        let ast = parsed.ast();
        let Statement::Expression { expression } = ast.statements().get(*only).ok()?.payload()
        else {
            return None;
        };
        let jump = UnitExpressionId::new(statement.source_unit(), *expression);
        let (kind, finishing) = match ast.expressions().get(*expression).ok()?.payload() {
            Expression::Continue { .. } => (Exit::Continue(jump), false),
            Expression::Break { .. } => (Exit::Break(jump), true),
            _ => return None,
        };
        let [one, two] = plan.exits() else {
            return None;
        };
        let (transfer, exhaustion) = if one.kind() == kind {
            (one, two)
        } else {
            (two, one)
        };
        let source = plan.descriptor().source();
        let source_span = ast.expressions().get(source.expression()).ok()?.span();
        let finishes = |actions: &[Action], point| {
            matches!(actions, [Action::FinishProvider(finished), Action::EndSource(retired), Action::Drop(drop)]
                if *finished == statement && *retired == statement
                    && drop.point() == point && drop.value_origin() == source_span
                    && drop.target() == UnitDropTarget::Temporary(source)
                    && !drop.is_conditional_temporary())
        };
        let transfer_point = UnitDropPoint::ControlTransfer(jump);
        let exhaustion_point = UnitDropPoint::LoopExit(statement);
        let [Action::EndElement(element), rest @ ..] = transfer.actions() else {
            return None;
        };
        (transfer.kind() == kind
            && transfer.point() == transfer_point
            && *element == statement
            && if finishing {
                finishes(rest, transfer_point)
            } else {
                rest.is_empty()
            }
            && exhaustion.kind() == Exit::Exhaustion
            && exhaustion.point() == exhaustion_point
            && finishes(exhaustion.actions(), exhaustion_point))
        .then_some(())
    };
    checked().is_some()
}
