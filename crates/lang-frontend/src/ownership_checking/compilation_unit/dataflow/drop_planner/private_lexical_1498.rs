//! Strict opt-in 1498 lexical tail experiment. Only a real checker/planner
//! run for this exact typed source may retire the implicit exit owner. No
//! private receipt escapes its scoped test callback; ordinary unarmed analysis is unchanged.
use super::*;
#[cfg(test)]
use crate::ownership_checking::{
    CompilationUnitOwnership, compilation_unit::formed_tests::Fixture,
};
use crate::source::SourceId;
use crate::{
    name_resolution::{ScopeKind, SymbolKind},
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{
        Expression, FunctionBody, FunctionForm, Item, LiteralKind, NameMarker, Statement,
        VariableKind,
    },
    type_checking::{
        BuiltinType, NominalKind, ParameterMode, UnitCallableTarget, UnitConstructionTarget,
        UnitTypeKind,
    },
};
#[cfg(feature = "loan-observation-test-support")]
use crate::{
    name_resolution::{SourceUnitInput, ValidatedCompilationUnitNames},
    ownership_checking::{OwnershipCheckingError, UnitLoweringFacts},
    source::SourceMap,
    type_checking::{TypeEnvironment, ValidatedCompilationUnitTypes},
};
use std::{cell::RefCell, sync::Arc};

#[derive(Clone, Copy)]
enum Mode {
    Actual,
    #[cfg(test)]
    DuplicateChildDrop,
    #[cfg(test)]
    WrongChildPoint,
}

struct Request {
    source: SourceId,
    typed: Arc<()>,
    mode: Mode,
    root: UnitSymbolId,
    child: UnitSymbolId,
    control: UnitExpressionId,
    lexical: Vec<LexicalBinding>,
    applied: Option<UnitDropFact>,
}
struct LexicalBinding {
    statement: crate::type_checking::UnitStatementId,
    initializer: UnitExpressionId,
    binding: UnitSymbolId,
    before: bool,
    root: Option<OwnedValue>,
    child: Option<OwnedValue>,
}
thread_local! { static PRIVATE: RefCell<Option<Request>> = const { RefCell::new(None) }; }

pub(super) fn lexical_binding(
    planner: &DropPlanner<'_, '_>,
    statement: StatementId,
    initializer: ExpressionId,
    binding: UnitSymbolId,
    state: &ValueState,
    before: bool,
) {
    PRIVATE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(request) = slot.as_mut() else {
            return;
        };
        if planner.checker.parsed.source_id() != request.source
            || !Arc::ptr_eq(&request.typed, planner.checker.typed.analysis_owner())
            || binding != request.child
            || planner.checker.source_unit != request.root.source_unit()
        {
            return;
        }
        let owner = |symbol| state.position(symbol).map(|i| state.values[i].clone());
        request.lexical.push(LexicalBinding {
            statement: crate::type_checking::UnitStatementId::new(
                planner.checker.source_unit,
                statement,
            ),
            initializer: planner.checker.unit_expression(initializer),
            binding,
            before,
            root: owner(request.root),
            child: owner(binding),
        });
    });
}

fn local(planner: &DropPlanner<'_, '_>, id: StatementId) -> Option<(NameMarker, ExpressionId)> {
    let ast = planner.checker.parsed.ast();
    let Statement::LocalVariable { declaration } = ast.statements().get(id).ok()?.payload() else {
        return None;
    };
    let Item::Variable {
        kind: VariableKind::Val,
        name,
        initializer,
        ..
    } = ast.items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    Some((*name, *initializer))
}

struct Site {
    root: UnitSymbolId,
    child: UnitSymbolId,
    origin: crate::source::Span,
    child_origin: crate::source::Span,
    statement: StatementId,
    arm: StatementId,
    initializer: ExpressionId,
}

fn authored(planner: &DropPlanner<'_, '_>, id: ExpressionId) -> Option<Site> {
    let checker = planner.checker;
    if planner.function_tail != Some(id)
        || !checker.diagnostics.is_empty()
        || !planner.resource_deferred.is_empty()
    {
        return None;
    }
    let item = planner.function_block_item?;
    let ast = checker.parsed.ast();
    let Item::Function {
        name: NameMarker::Present(name),
        extension_receiver: None,
        parameters,
        type_parameters,
        form,
        ..
    } = ast.items().get(item).ok()?.payload()
    else {
        return None;
    };
    if !type_parameters.is_empty() {
        return None;
    }
    let body = match form {
        FunctionForm::ImplicitUnitBlock(body)
        | FunctionForm::Explicit {
            result_source: None,
            body: FunctionBody::Block(body),
            ..
        } => *body,
        _ => return None,
    };
    let unit = checker.source_unit;
    let source = checker.names.index().source_units().get(unit.index())?;
    if source.id() != unit || source.source_id() != checker.parsed.source_id() {
        return None;
    }
    let local_names = checker.names.source_units().get(unit.index())?;
    let resolution = local_names.resolution();
    let symbol = *checker.marker_symbol(NameMarker::Present(*name))?;
    let function = resolution.symbols().get(symbol.symbol().index())?;
    let scope = resolution.scopes().get(function.scope().index())?;
    if local_names.source_unit() != unit
        || symbol.source_unit() != unit
        || resolution.source_id() != source.source_id()
        || function.id() != symbol.symbol()
        || function.is_synthetic()
        || function.kind() != SymbolKind::Function
        || function.span() != *name
        || scope.id() != function.scope()
        || scope.kind() != ScopeKind::File
        || scope.parent().is_some()
    {
        return None;
    }
    // One scoped test request per source; no production discovery or lookup.
    let mut declarations =
        checker.names.index().declarations().iter().filter(|row| {
            row.source_unit() == unit && row.root() == item && row.name_span() == *name
        });
    let declaration = declarations.next()?;
    if declarations.next().is_some() || declaration.kind() != SymbolKind::Function {
        return None;
    }
    let typed = checker.typed;
    let signature = typed
        .signatures()
        .declaration(declaration.id())?
        .callable()?;
    let unit_ty = typed.types().builtin(BuiltinType::Unit)?;
    let boolean = typed.types().builtin(BuiltinType::Boolean)?;
    if signature.target() != UnitCallableTarget::Declaration(declaration.id())
        || signature.receiver().is_some()
        || signature.extension_receiver_symbol().is_some()
        || !signature.type_parameters().is_empty()
        || signature.return_type() != unit_ty
        || !signature.has_body()
    {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
        return None;
    };
    let [owner_stmt, split] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression } = ast.statements().get(*split).ok()?.payload() else {
        return None;
    };
    if *expression != id || typed.expression_type(checker.unit_expression(id)) != Some(unit_ty) {
        return None;
    }
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = ast.expressions().get(id).ok()?.payload()
    else {
        return None;
    };
    let condition_node = ast.expressions().get(*condition).ok()?;
    if typed.expression_type(checker.unit_expression(*condition)) != Some(boolean) {
        return None;
    }
    match (
        condition_node.payload(),
        parameters.as_slice(),
        signature.parameters(),
    ) {
        (Expression::Literal(LiteralKind::Boolean(true)), [], []) => {}
        (Expression::Name, [param], [formal])
            if formal.mode() == ParameterMode::Borrow
                && formal.ty() == boolean
                && formal.symbol().is_some()
                && formal.symbol() == checker.marker_symbol(param.name).copied()
                && checker.reference_symbol(condition_node.span()) == formal.symbol() => {}
        _ => return None,
    }
    let (owner_marker, formation) = local(planner, *owner_stmt)?;
    let root = *checker.marker_symbol(owner_marker)?;
    let NameMarker::Present(origin) = owner_marker else {
        return None;
    };
    let Statement::ControlBody { elements } = ast.statements().get(*then_branch).ok()?.payload()
    else {
        return None;
    };
    let [statement] = elements.as_slice() else {
        return None;
    };
    let (child_marker, initializer) = local(planner, *statement)?;
    let child = *checker.marker_symbol(child_marker)?;
    let NameMarker::Present(child_origin) = child_marker else {
        return None;
    };
    let operand = ast.expressions().get(initializer).ok()?;
    if root == child
        || root.source_unit() != unit
        || child.source_unit() != unit
        || !matches!(operand.payload(), Expression::Name)
        || checker.reference_symbol(operand.span()) != Some(root)
        || !checker.formed_owned_locals.contains(&root)
        || !checker.formed_owned_locals.contains(&child)
    {
        return None;
    }
    let ty = typed.symbol_type(root)?;
    if typed.symbol_type(child) != Some(ty)
        || typed.expression_type(checker.unit_expression(initializer)) != Some(ty)
        || typed.is_resource_type(ty) != Some(true)
    {
        return None;
    }
    let UnitTypeKind::Nominal {
        declaration: nominal,
        arguments,
    } = typed.types().get(ty)?
    else {
        return None;
    };
    let record = checker.names.index().declarations().get(nominal.index())?;
    let class = typed.signatures().declaration(*nominal)?.nominal()?;
    if record.id() != *nominal
        || record.source_unit() != unit
        || record.name_span().source_id() != source.source_id()
        || !arguments.is_empty()
        || class.kind() != NominalKind::Class
        || !class.type_parameters().is_empty()
        || !class.fields().is_empty()
        || !class.has_deinit()
    {
        return None;
    }
    let Expression::Call {
        callee,
        arguments,
        type_arguments,
        ..
    } = ast.expressions().get(formation).ok()?.payload()
    else {
        return None;
    };
    if !arguments.is_empty()
        || !type_arguments.is_empty()
        || !matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        )
    {
        return None;
    }
    let formation = checker.unit_expression(formation);
    let ctor = checker.construction_descriptors.get(&formation)?;
    if ctor.expression() != formation
        || ctor.target() != UnitConstructionTarget::Nominal(*nominal)
        || !ctor.instance().type_arguments().is_empty()
        || !ctor.arguments().is_empty()
        || ctor.result_type() != ty
    {
        return None;
    }
    Some(Site {
        root,
        child,
        origin,
        child_origin,
        statement: *statement,
        arm: *then_branch,
        initializer,
    })
}

fn child_fact(facts: &[PlannerDropFact], site: &Site) -> bool {
    facts
        == [PlannerDropFact::new(
            PlannerDropPoint::AfterStatement(site.arm),
            PlannerDropTarget::Named(site.child),
            site.child_origin,
        )]
}

fn checked(
    planner: &DropPlanner<'_, '_>,
    id: ExpressionId,
    incoming: &ValueState,
    states: &[ValueState],
    start: usize,
    mode: Mode,
) -> Option<Site> {
    let site = authored(planner, id)?;
    let [true_arm, false_arm] = states else {
        return None;
    };
    if ![incoming, true_arm, false_arm]
        .into_iter()
        .all(super::partial_resource::settled)
    {
        return None;
    }
    let [owner] = incoming.values.as_slice() else {
        return None;
    };
    let [retained] = false_arm.values.as_slice() else {
        return None;
    };
    if owner.symbol != site.root
        || owner.origin != site.origin
        || owner.declaration != site.origin
        || owner.indexed_generation.is_some()
        || owner != retained
        || retained.indexed_generation.is_some()
        || !true_arm.values.is_empty()
        || planner.is_asap_owner(site.root, incoming)
    {
        return None;
    }
    let exact = PRIVATE.with(|slot| {
        let slot = slot.borrow();
        let trace = slot.as_ref()?;
        let [before, installed] = trace.lexical.as_slice() else {
            return None;
        };
        let checker = planner.checker;
        let unit = checker.source_unit;
        if trace.source != checker.parsed.source_id()
            || trace.root != site.root
            || trace.child != site.child
            || trace.control != checker.unit_expression(id)
            || !before.before
            || installed.before
        {
            return None;
        }
        for row in [before, installed] {
            if row.statement != crate::type_checking::UnitStatementId::new(unit, site.statement)
                || row.initializer != checker.unit_expression(site.initializer)
                || row.binding != site.child
            {
                return None;
            }
        }
        let prior = before.root.as_ref()?;
        let child = installed.child.as_ref()?;
        (prior == owner
            && prior.indexed_generation.is_none()
            && before.child.is_none()
            && installed.root.is_none()
            && child.symbol == site.child
            && child.origin == site.child_origin
            && child.declaration == site.child_origin
            && child.scope_depth > owner.scope_depth
            && child.indexed_generation.is_none()
            && child.owner == owner.owner)
            .then_some(())
    });
    exact?;
    if planner.facts.get(..start)?.iter().any(|row| matches!(row.target(),PlannerDropTarget::Named(symbol) if symbol==site.root || symbol==site.child)) {return None;}
    let actual = planner.facts.get(start..)?;
    let valid = match mode {
        Mode::Actual => child_fact(actual, &site),
        #[cfg(test)]
        Mode::DuplicateChildDrop => {
            let [row] = actual else {
                return None;
            };
            child_fact(&[*row, *row], &site)
        }
        #[cfg(test)]
        Mode::WrongChildPoint => {
            let [_] = actual else {
                return None;
            };
            child_fact(
                &[PlannerDropFact::new(
                    PlannerDropPoint::AfterStatement(site.statement),
                    PlannerDropTarget::Named(site.child),
                    site.child_origin,
                )],
                &site,
            )
        }
    };
    valid.then_some(site)
}

pub(super) fn settle_private_tail(
    planner: &mut DropPlanner<'_, '_>,
    id: ExpressionId,
    outcomes: (bool, bool),
    incoming: &ValueState,
    states: &mut [ValueState],
    start: usize,
) {
    if outcomes != (true, true) {
        return;
    }
    let mode = PRIVATE.with(|slot| {
        let slot = slot.borrow();
        let request = slot.as_ref()?;
        (request.source == planner.checker.parsed.source_id()
            && Arc::ptr_eq(&request.typed, planner.checker.typed.analysis_owner())
            && request.applied.is_none())
        .then_some(request.mode)
    });
    let Some(site) = mode.and_then(|mode| checked(planner, id, incoming, states, start, mode))
    else {
        return;
    };
    let [_, false_arm] = states else {
        return;
    };
    let before = planner.facts.len();
    let point = PlannerDropPoint::BranchExit {
        control: id,
        branch: 1,
    };
    planner.drop_named(point, site.root, false_arm);
    let expected = PlannerDropFact::new(point, PlannerDropTarget::Named(site.root), site.origin);
    assert_eq!(
        &planner.facts[before..],
        &[expected],
        "actual implicit exit cleanup"
    );
    assert!(false_arm.values.is_empty());
    PRIVATE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let request = slot.as_mut().unwrap();
        assert!(
            request
                .applied
                .replace(expected.into_unit(planner.checker.source_unit))
                .is_none()
        );
    });
}

// Own the actual invocation. No caller-supplied product or result may enter
// the scope. The request is always cleared, including on panic.
fn capture_actual<T>(request: Request, run: impl FnOnce() -> T) -> (T, Option<UnitDropFact>) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            PRIVATE.with(|slot| {
                slot.borrow_mut().take();
            });
        }
    }
    PRIVATE.with(|slot| {
        let mut slot = slot.borrow_mut();
        assert!(slot.is_none(), "private lexical scope is not reentrant");
        *slot = Some(request);
    });
    let _reset = Reset;
    let product = run();
    let applied = PRIVATE.with(|slot| slot.borrow_mut().take().unwrap().applied);
    (product, applied)
}

#[cfg(test)]
fn capture(
    fixture: &Fixture,
    source: SourceId,
    mode: Mode,
) -> (CompilationUnitOwnership, Option<UnitDropFact>) {
    let parsed = &fixture.parsed[0];
    let root = fixture.local(0, "item");
    let child = fixture.local(0, "x");
    let [id] = parsed
        .ast()
        .expressions()
        .iter()
        .filter_map(|(id, node)| matches!(node.payload(), Expression::If { .. }).then_some(id))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual if");
    };
    capture_actual(
        Request {
            source,
            typed: fixture.typed.types().analysis_owner().clone(),
            mode,
            root,
            child,
            control: UnitExpressionId::new(root.source_unit(), id),
            lexical: Vec::new(),
            applied: None,
        },
        || fixture.shared(),
    )
}

/// Private FE to CG bridge: actual authenticated product, HRTB query-only
/// borrow. The callback cannot return the view or an ownership reference.
/// No production/default admission is implied by a successful observation.
#[cfg(feature = "loan-observation-test-support")]
#[doc(hidden)]
pub fn with_1498_private_lexical_facts(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    site: (SourceId, UnitSymbolId, UnitSymbolId, UnitExpressionId),
    inspect: impl for<'probe> FnOnce(&'probe dyn UnitLoweringFacts),
) -> Result<bool, OwnershipCheckingError> {
    let (source, root, child, control) = site;
    // Sealed request must nominate identities in the same validated source
    // registry. The private planner independently proves the actual symbols,
    // AST/source, owner generations and cleanup; IDs alone are no authority.
    let unit = root.source_unit();
    let Ok(text) = sources.source_text(source) else {
        return Ok(false);
    };
    let raw = text.strip_prefix("package app\n").unwrap_or(text);
    // Restrict the external test bridge to the two approved raw fixtures.
    // Text only restricts scope: the actual site/owner/cleanup proof above
    // remains the required source authority and is never inferred from text.
    if ![DYNAMIC, NO_OUTER].contains(&raw) || inputs.len() != 1 {
        return Ok(false);
    }
    if child == root
        || child.source_unit() != unit
        || control.source_unit() != unit
        || names
            .names()
            .index()
            .source_units()
            .get(unit.index())
            .is_none_or(|row| row.id() != unit || row.source_id() != source)
        || inputs
            .iter()
            .filter(|input| input.source_id() == source)
            .count()
            != 1
    {
        return Ok(false);
    }
    let (product, applied) = capture_actual(
        Request {
            source,
            typed: typed.types().analysis_owner().clone(),
            mode: Mode::Actual,
            root,
            child,
            control,
            lexical: Vec::new(),
            applied: None,
        },
        || {
            crate::ownership_checking::check_compilation_unit_ownership(
                sources,
                inputs,
                names,
                environment,
                typed,
            )
        },
    );
    let product = product?;
    let Some(applied) = applied else {
        return Ok(false);
    };
    if applied.point() != (UnitDropPoint::BranchExit { control, branch: 1 })
        || applied.target() != UnitDropTarget::Named(root)
        || product
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Named(root))
            .count()
            != 1
        || !product.drops().contains(&applied)
        || product.drops().len() != 2
        || product
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Named(child))
            .count()
            != 1
        || !product.is_compatible_with(typed)
    {
        return Ok(false);
    }
    let Ok(validated) = product.validate() else {
        return Ok(false);
    };
    let Ok(view) = crate::ownership_checking::owned_compilation_unit_view(
        sources,
        inputs,
        names,
        environment,
        typed,
        &validated,
    ) else {
        return Ok(false);
    };
    inspect(view.ownership());
    Ok(true)
}

const DYNAMIC: &str = "class Item { deinit() {} }\nfun work(take: Boolean): Unit {\n    val item = Item()\n    if (take) { val x = item }\n}\nfun main(): Unit { work(false) }\n";
const NO_OUTER: &str = "class Item { deinit() {} }\nfun main(): Unit {\n    val item = Item()\n    if (true) { val x = item }\n}\n";
#[cfg(test)]
fn fixture(source: &str, rooted: bool) -> Fixture {
    let text = if rooted {
        format!("package app\n{source}")
    } else {
        source.to_owned()
    };
    Fixture::standard_source(
        if rooted { "app/Main.ko" } else { "single.ko" },
        &text,
        rooted,
    )
}

#[cfg(test)]
#[test]
fn v1_1498_private_terminal_lexical_drop_uses_actual_planner() {
    for source in [DYNAMIC, NO_OUTER] {
        for rooted in [false, true] {
            let fixture = fixture(source, rooted);
            let source_id = fixture.parsed[0].source_id();
            let (product, applied) = capture(&fixture, source_id, Mode::Actual);
            let actual = applied.expect("private actual implicit exit drop");
            let root = fixture.local(0, "item");
            let child = fixture.local(0, "x");
            assert!(matches!(
                actual.point(),
                UnitDropPoint::BranchExit { branch: 1, .. }
            ));
            assert_eq!(actual.target(), UnitDropTarget::Named(root));
            assert!(product.diagnostics().is_empty() && product.deferred().is_empty());
            let [root_drop] = product
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(root))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual root drop")
            };
            assert_eq!(*root_drop, actual);
            let [child_drop] = product
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(child))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual child drop")
            };
            assert!(matches!(
                child_drop.point(),
                UnitDropPoint::AfterStatement(_)
            ));
            assert!(product.validate().is_ok());
            // No private scope remains; ordinary product still has original marker.
            assert!(fixture.shared().validate().is_err());
            for mode in [Mode::DuplicateChildDrop, Mode::WrongChildPoint] {
                let (product, applied) = capture(&fixture, source_id, mode);
                assert!(applied.is_none());
                assert!(product.validate().is_err());
            }
            let foreign = Fixture::standard_source("other.ko", source, false);
            let (product, applied) = capture(&fixture, foreign.parsed[0].source_id(), Mode::Actual);
            assert!(applied.is_none());
            assert!(product.validate().is_err());
        }
    }
}

#[cfg(test)]
#[test]
fn v1_1498_private_terminal_lexical_drop_refuses_adjacent_shapes() {
    for rooted in [false, true] {
        for text in [
            DYNAMIC.replace(
                "    if (take) { val x = item }",
                "    if (take) { val x = item }\n    println(\"tail\")",
            ),
            DYNAMIC.replace("    if (take)", "    val peer = Item()\n    if (take)"),
            DYNAMIC.replace("val x = item }", "val x = item; println(\"effect\") }"),
            DYNAMIC.replace("val item =", "var item ="),
            DYNAMIC
                .replace("val item =", "var item =")
                .replace("val x = item }", "val x = item; item = Item() }"),
            DYNAMIC.replace("val x = item }", "val x = item } else {}"),
            DYNAMIC.replace("    if (take)", "    borrow val live = item\n    if (take)"),
            DYNAMIC.replace(
                "    if (take) { val x = item }",
                "    if (take) { val x = item }\n    val later = item",
            ),
        ] {
            let fixture = fixture(&text, rooted);
            let (product, applied) = capture(&fixture, fixture.parsed[0].source_id(), Mode::Actual);
            assert!(applied.is_none(), "unexpected private admission for {text}");
            if text.contains("val later") {
                assert!(
                    product
                        .diagnostics()
                        .iter()
                        .any(|row| row.code().to_string() == "L0131")
                );
            }
        }
    }
}
