//! Dormant BR-X04 lexical acquisition and retirement experiment. Default
//! analysis is untouched. The opt-in actual Checker and planner must agree
//! before this private test returns a usable handoff; no public SSA authority.
mod handoff;
use super::super::{ActiveLoanOwner, ActiveLoanTarget};
use super::super::{Checker, State};
use crate::ownership_checking::{
    BorrowBindingFact, BorrowBindingStorage, CompilationUnitOwnership, LoanKind,
    OwnershipCheckingError, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction,
    UnitLoanAction, UnitLoanTarget,
};
use crate::type_checking::UnitStatementId;
use crate::{
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::{SourceUnitInput, SymbolKind, UnitSymbolId, ValidatedCompilationUnitNames},
    parser::{
        Expression, FunctionBody, FunctionForm, IntegerLiteralKind, Item, LiteralKind, NameMarker,
        Statement, VariableKind,
    },
    source::{SourceMap, Span},
    type_checking::{
        BuiltinType, ContainerConstructionKind, IntrinsicTypeConstructor, NominalKind,
        ParameterMode, SequentialContainerKind, TypeEnvironment, UnitAggregateProjectionDescriptor,
        UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitElementPlaceDescriptor,
        UnitExpressionId, UnitItemId, UnitTypeId, UnitTypeKind, ValidatedCompilationUnitTypes,
    },
};
#[cfg(feature = "loan-observation-test-support")]
pub use handoff::{
    Brx04PrivateProjection, with_brx04_private_lowering_facts, with_brx04_private_projection,
};
use std::{cell::RefCell, collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    pub(super) owner: UnitSymbolId,
    binding: UnitSymbolId,
    function: UnitItemId,
    formation: UnitExpressionId,
    initializer: UnitExpressionId,
    pub(super) address: UnitElementPlaceDescriptor,
    fields: [UnitAggregateProjectionDescriptor; 2],
    index: u32,
    conflicting_move_control: bool,
    output: UnitStatementId,
}

type Observation = (Span, Option<Candidate>);
type Unique<K, V> = BTreeMap<K, Option<V>>;
fn unique<K: Ord, V>(map: &mut Unique<K, V>, key: K, value: V) {
    map.entry(key)
        .and_modify(|row| *row = None)
        .or_insert(Some(value));
}

// Authenticated one-analysis roster and descriptor indexes. Duplicate rows
// are permanently ambiguous; not a first-match permission. This test-only
// experiment indexes once per complete Unit, not once per borrow.
struct Index {
    analysis: Arc<()>,
    fields: Unique<UnitExpressionId, UnitAggregateProjectionDescriptor>,
    elements: Unique<UnitExpressionId, UnitElementPlaceDescriptor>,
    formations: Unique<UnitExpressionId, crate::type_checking::UnitContainerConstructionDescriptor>,
    bodies: Unique<UnitExpressionId, ItemId>,
    nominal_fields: Unique<(UnitTypeId, UnitSymbolId), UnitTypeId>,
}
struct ProbeInputs<'a, 'parsed> {
    sources: &'a SourceMap,
    inputs: &'a [SourceUnitInput<'parsed>],
    names: &'a ValidatedCompilationUnitNames,
    typed: &'a ValidatedCompilationUnitTypes,
    environment: &'a TypeEnvironment,
}
impl Index {
    fn new(probe: &ProbeInputs<'_, '_>) -> Self {
        let typed = probe.typed.types();
        let mut result = Self {
            analysis: typed.analysis_owner().clone(),
            fields: BTreeMap::new(),
            elements: BTreeMap::new(),
            formations: BTreeMap::new(),
            bodies: BTreeMap::new(),
            nominal_fields: BTreeMap::new(),
        };
        for &row in typed.aggregate_projections() {
            unique(&mut result.fields, row.expression(), row);
        }
        for &row in typed.element_places() {
            unique(&mut result.elements, row.expression(), row);
        }
        for row in typed.container_constructions() {
            unique(&mut result.formations, row.expression(), row.clone());
        }
        for declaration in typed.signatures().declarations() {
            let Some(nominal) = declaration.nominal() else {
                continue;
            };
            if nominal.kind() != NominalKind::Class || !nominal.type_parameters().is_empty() {
                continue;
            }
            for field in nominal.fields() {
                unique(
                    &mut result.nominal_fields,
                    (nominal.ty(), field.symbol()),
                    field.ty(),
                );
            }
        }
        let names = probe.names.names();
        let parsed: std::collections::HashMap<_, _> = probe
            .inputs
            .iter()
            .map(|input| (input.source_id(), input.parsed()))
            .collect();
        for row in names.index().declarations() {
            if row.kind() != SymbolKind::Function {
                continue;
            }
            let Some(source) = names.index().source_units().get(row.source_unit().index()) else {
                continue;
            };
            if source.id() != row.source_unit() || source.source_id() != row.name_span().source_id()
            {
                continue;
            }
            let Some(file) = parsed.get(&source.source_id()) else {
                continue;
            };
            let ast = file.ast();
            let Ok(node) = ast.items().get(row.root()) else {
                continue;
            };
            let Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(body),
                        ..
                    },
                ..
            } = node.payload()
            else {
                continue;
            };
            let Ok(block) = ast.statements().get(*body) else {
                continue;
            };
            let Statement::Block { elements } = block.payload() else {
                continue;
            };
            let Some(&binding) = elements.get(1) else {
                continue;
            };
            let Ok(statement) = ast.statements().get(binding) else {
                continue;
            };
            let Statement::LocalVariable { declaration } = statement.payload() else {
                continue;
            };
            let Ok(local) = ast.items().get(*declaration) else {
                continue;
            };
            let Item::Variable {
                kind: VariableKind::BorrowVal(_),
                initializer,
                ..
            } = local.payload()
            else {
                continue;
            };
            unique(
                &mut result.bodies,
                UnitExpressionId::new(row.source_unit(), *initializer),
                row.root(),
            );
        }
        result
    }
}

struct Watch {
    index: Index,
    enabled: bool,
    observations: Vec<Observation>,
    committed: Unique<UnitExpressionId, Candidate>,
    planned_addresses: Unique<UnitExpressionId, ExpressionId>,
    product_owner: Option<Arc<()>>,
}
thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}
fn capture_inputs(
    probe: &ProbeInputs<'_, '_>,
    enabled: bool,
    duplicate_field: Option<UnitExpressionId>,
) -> Result<(CompilationUnitOwnership, Watch), OwnershipCheckingError> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            WATCH.with(|slot| {
                slot.borrow_mut().take();
            });
        }
    }
    let mut index = Index::new(probe);
    // The only negative injection is a duplicate of an actual typed field
    // row, before the analysis starts. No caller controls the analyzed or
    // returned product; the same invocation both records and owns the tape.
    if let Some(leaf) = duplicate_field {
        let field = index.fields.get(&leaf).copied().flatten().unwrap();
        unique(&mut index.fields, leaf, field);
        unique(&mut index.fields, leaf, field);
        assert_eq!(index.fields.get(&leaf), Some(&None));
    }
    WATCH.with(|slot| {
        assert!(
            slot.borrow_mut()
                .replace(Watch {
                    index,
                    enabled,
                    observations: Vec::new(),
                    committed: BTreeMap::new(),
                    planned_addresses: BTreeMap::new(),
                    product_owner: None,
                })
                .is_none()
        )
    });
    let _reset = Reset;
    let result = crate::ownership_checking::check_compilation_unit_ownership(
        probe.sources,
        probe.inputs,
        probe.names,
        probe.environment,
        probe.typed,
    )?;
    let mut observed = WATCH.with(|slot| slot.borrow_mut().take().unwrap());
    observed.product_owner = Some(result.mixed_loop_analysis_owner().clone());
    Ok((result, observed))
}

#[cfg(test)]
fn capture(
    fixture: &Fixture,
    enabled: bool,
    duplicate_field: Option<UnitExpressionId>,
) -> (CompilationUnitOwnership, Watch) {
    let inputs = fixture.inputs();
    capture_inputs(
        &ProbeInputs {
            sources: &fixture.sources,
            inputs: &inputs,
            names: &fixture.names,
            typed: &fixture.typed,
            environment: &fixture.environment,
        },
        enabled,
        duplicate_field,
    )
    .unwrap()
}

// Actual checker acquisition; only a scoped test may select the narrow lane.
pub(super) fn observe(
    checker: &Checker<'_>,
    name: NameMarker,
    initializer: ExpressionId,
    marker: Span,
    state: &State,
) -> Option<Candidate> {
    WATCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        let watch = slot.as_mut()?;
        if !Arc::ptr_eq(&watch.index.analysis, checker.typed.analysis_owner()) {
            return None;
        }
        let selected = candidate(checker, &watch.index, name, initializer, state);
        watch.observations.push((marker, selected));
        watch.enabled.then_some(selected).flatten()
    })
}

// Reuse the normal binder's actual Shared root acquisition. Record only an
// exact matching live loan and actual fact; no reconstruction from expected
// source or manipulation of diagnostic/deferred tables.
pub(super) fn committed(
    checker: &Checker<'_>,
    selected: Candidate,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    state: &State,
) {
    if fact.binding() != selected.binding
        || fact.initializer() != selected.initializer
        || fact.storage() != BorrowBindingStorage::BorrowedStorage
        || fact.parent().is_some()
        || fact.source_loan().is_some()
        || fact.upstream_range_source().is_some()
        || fact.is_cursor()
        || state.non_owning.get(&selected.binding) != Some(&fact.marker_span())
        || !state
            .borrow_bindings
            .get(&selected.binding)
            .is_some_and(|place| place.is_root() && place.root() == selected.owner)
        || !matches!(fact.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == selected.owner)
        || !matches!(state.loans.as_slice(), [loan] if loan.owner == ActiveLoanOwner::BorrowBinding(selected.binding)
            && loan.kind == LoanKind::Shared && !loan.reserved && loan.origin == fact.marker_span()
            && matches!(&loan.target, ActiveLoanTarget::Place(place) if place.is_root() && place.root() == selected.owner))
    {
        return;
    }
    WATCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(watch) = slot.as_mut()
            && watch.enabled
            && Arc::ptr_eq(&watch.index.analysis, checker.typed.analysis_owner())
        {
            unique(&mut watch.committed, selected.initializer, selected);
        }
    });
}

// Only the exact committed actual binding authorizes the one address in
// liveness and the cleanup planner. No generic element-field read permission.
pub(in crate::ownership_checking::compilation_unit::dataflow) fn address(
    checker: &Checker<'_>,
    expression: UnitExpressionId,
) -> Option<ExpressionId> {
    WATCH.with(|slot| {
        let slot = slot.borrow();
        let watch = slot.as_ref()?;
        if !watch.enabled
            || !Arc::ptr_eq(&watch.index.analysis, checker.typed.analysis_owner())
            || expression.source_unit() != checker.source_unit
        {
            return None;
        }
        let chosen = watch.committed.get(&expression)?.as_ref()?;
        Some(chosen.address.expression().expression())
    })
}

// A successful traversal of the actual indexed place, distinct from merely
// classifying its authored descriptor. This is still not an executed bounds
// check; that obligation belongs to the later physical ContainerElementPlace.
pub(in crate::ownership_checking::compilation_unit::dataflow) fn planner_completed_address(
    checker: &Checker<'_>,
    expression: UnitExpressionId,
    address: ExpressionId,
) {
    WATCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(watch) = slot.as_mut()
            && watch.enabled
            && Arc::ptr_eq(&watch.index.analysis, checker.typed.analysis_owner())
            && expression.source_unit() == checker.source_unit
            && watch
                .committed
                .get(&expression)
                .and_then(Option::as_ref)
                .is_some_and(|site| site.address.expression().expression() == address)
        {
            unique(&mut watch.planned_addresses, expression, address);
        }
    });
}

fn local(
    checker: &Checker<'_>,
    statement: StatementId,
) -> Option<(VariableKind, NameMarker, ExpressionId)> {
    let ast = checker.parsed.ast();
    let Statement::LocalVariable { declaration } = ast.statements().get(statement).ok()?.payload()
    else {
        return None;
    };
    let Item::Variable {
        kind,
        name,
        initializer,
        ..
    } = ast.items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    Some((*kind, *name, *initializer))
}

fn named(checker: &Checker<'_>, id: ExpressionId) -> Option<UnitSymbolId> {
    let node = checker.parsed.ast().expressions().get(id).ok()?;
    if !matches!(node.payload(), Expression::Name) {
        return None;
    }
    let root = checker.reference_symbol(node.span())?;
    let row = checker
        .names
        .source_units()
        .get(root.source_unit().index())?
        .resolution()
        .symbols()
        .get(root.symbol().index())?;
    (root.source_unit() == checker.source_unit
        && row.id() == root.symbol()
        && row.kind() == SymbolKind::Variable
        && !row.is_synthetic())
    .then_some(root)
}

// Exact initial direct-body slice. The extra move statement is a diagnostic
// control only, not an admissible continuation. No other uses or escaping
// body form are represented by this staged request.
fn authored_body(
    checker: &Checker<'_>,
    index: &Index,
    name: NameMarker,
    init: ExpressionId,
    root: UnitSymbolId,
) -> Option<(ItemId, ExpressionId, bool, UnitStatementId)> {
    let ast = checker.parsed.ast();
    let binding = *checker.marker_symbol(name)?;
    let item_id = *index.bodies.get(&checker.unit_expression(init))?.as_ref()?;
    let item = ast.items().get(item_id).ok()?;
    let Item::Function {
        extension_receiver: None,
        type_parameters,
        parameters,
        form:
            FunctionForm::Explicit {
                result_source: None,
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = item.payload()
    else {
        return None;
    };
    if !type_parameters.is_empty() || !parameters.is_empty() {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let (owner_stmt, bind_stmt, move_stmt, output) = match elements.as_slice() {
        [owner, bind, output] => (*owner, *bind, None, *output),
        [owner, bind, moved, output] => (*owner, *bind, Some(*moved), *output),
        _ => return None,
    };
    let Some((VariableKind::BorrowVal(_), actual_name, actual_init)) = local(checker, bind_stmt)
    else {
        return None;
    };
    if actual_name != name || actual_init != init {
        return None;
    }
    let (VariableKind::Val, owner_name, formation) = local(checker, owner_stmt)? else {
        return None;
    };
    if checker.marker_symbol(owner_name).copied() != Some(root) {
        return None;
    }
    if let Some(moved) = move_stmt {
        let (VariableKind::Val, _, operand) = local(checker, moved)? else {
            return None;
        };
        if named(checker, operand) != Some(root) {
            return None;
        }
    }
    let Statement::Expression { expression } = ast.statements().get(output).ok()?.payload() else {
        return None;
    };
    let Expression::Call { arguments, .. } = ast.expressions().get(*expression).ok()?.payload()
    else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let desc = checker.typed.call(checker.unit_expression(*expression))?;
    if !desc.prints_line()
        || desc.receiver().is_some()
        || !matches!(desc.arguments(), [arg] if arg.mode() == ParameterMode::Borrow && arg.argument_index() == 0)
        || named(checker, argument.value) != Some(binding)
    {
        return None;
    }
    Some((
        item_id,
        formation,
        move_stmt.is_some(),
        UnitStatementId::new(checker.source_unit, output),
    ))
}

fn plain_field(
    checker: &Checker<'_>,
    index: &Index,
    field: ExpressionId,
) -> Option<(UnitAggregateProjectionDescriptor, ExpressionId)> {
    let node = checker.parsed.ast().expressions().get(field).ok()?;
    let Expression::Member {
        receiver,
        safe: false,
        ..
    } = node.payload()
    else {
        return None;
    };
    let id = checker.unit_expression(field);
    let row = *index.fields.get(&id)?.as_ref()?;
    if row.expression() != id
        || row.kind() != UnitAggregateProjectionKind::Field
        || row.receiver()
            != UnitAggregateProjectionReceiver::Expression(checker.unit_expression(*receiver))
        || checker.field_kinds.get(&row.field()) != Some(&VariableKind::Val)
        || checker.typed.expression_type(id) != Some(row.ty())
    {
        return None;
    }
    Some((row, *receiver))
}

fn concrete_field(
    checker: &Checker<'_>,
    indexes: &Index,
    parent: UnitTypeId,
    row: UnitAggregateProjectionDescriptor,
) -> Option<()> {
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = checker.typed.types().get(parent)?
    else {
        return None;
    };
    let nominal = checker
        .typed
        .signatures()
        .declaration(*declaration)?
        .nominal()?;
    if !arguments.is_empty()
        || !nominal.type_parameters().is_empty()
        || nominal.kind() != NominalKind::Class
    {
        return None;
    }
    (indexes.nominal_fields.get(&(parent, row.field())) == Some(&Some(row.ty()))).then_some(())
}

fn candidate(
    checker: &Checker<'_>,
    indexes: &Index,
    name: NameMarker,
    initializer: ExpressionId,
    state: &State,
) -> Option<Candidate> {
    let (leaf, middle_id) = plain_field(checker, indexes, initializer)?;
    let (middle, element) = plain_field(checker, indexes, middle_id)?;
    let ast = checker.parsed.ast();
    let Expression::Index { receiver, index } = ast.expressions().get(element).ok()?.payload()
    else {
        return None;
    };
    let root = named(checker, *receiver)?;
    let binding = *checker.marker_symbol(name)?;
    let (function, formation, conflicting_move_control, output) =
        authored_body(checker, indexes, name, initializer, root)?;
    if root == binding
        || checker.variable_kinds.get(&root) != Some(&VariableKind::Val)
        || !checker.is_move_only_variable(root)
        || !checker.formed_owned_locals.contains(&root)
        || state.moved.contains_key(&root)
        || state.non_owning.contains_key(&root)
        || state.borrow_bindings.contains_key(&root)
        || !state.loans.is_empty()
    {
        return None;
    }
    let index_node = ast.expressions().get(*index).ok()?;
    if !matches!(
        index_node.payload(),
        Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
    ) {
        return None;
    }
    let value = checker
        .sources
        .slice(index_node.span())
        .ok()?
        .parse::<u32>()
        .ok()?;
    if value > i32::MAX as u32
        || checker
            .typed
            .expression_type(checker.unit_expression(*index))
            != checker.typed.types().builtin(BuiltinType::Int)
    {
        return None;
    }
    let id = checker.unit_expression(element);
    let address = *indexes.elements.get(&id)?.as_ref()?;
    if address.expression() != id
        || address.container() != SequentialContainerKind::List
        || address.is_mutable()
        || address.receiver() != checker.unit_expression(*receiver)
        || address.index() != checker.unit_expression(*index)
    {
        return None;
    }
    let root_type = checker.typed.symbol_type(root)?;
    let UnitTypeKind::Intrinsic {
        constructor: IntrinsicTypeConstructor::List,
        arguments,
    } = checker.typed.types().get(root_type)?
    else {
        return None;
    };
    if arguments.as_slice() != [address.element_type()]
        || checker.typed.expression_type(address.receiver()) != Some(root_type)
        || checker.typed.expression_type(id) != Some(address.element_type())
    {
        return None;
    }
    let formation = checker.unit_expression(formation);
    let formed = indexes.formations.get(&formation)?.as_ref()?;
    if formed.expression() != formation
        || formed.kind() != ContainerConstructionKind::ListForm
        || formed.container() != SequentialContainerKind::List
        || formed.container_type() != root_type
        || formed.element_type() != address.element_type()
    {
        return None;
    }
    concrete_field(checker, indexes, address.element_type(), middle)?;
    concrete_field(checker, indexes, middle.ty(), leaf)?;
    if checker.typed.types().builtin(BuiltinType::String) != Some(leaf.ty())
        || checker.typed.symbol_type(binding) != Some(leaf.ty())
    {
        return None;
    }
    Some(Candidate {
        owner: root,
        binding,
        function: UnitItemId::new(checker.source_unit, function),
        formation,
        initializer: checker.unit_expression(initializer),
        address,
        fields: [middle, leaf],
        index: value,
        conflicting_move_control,
        output,
    })
}

#[cfg(test)]
use super::super::super::formed_tests::Fixture;
#[cfg(test)]
const ORIGINAL: &str = r#"class Leaf(val label: String)
class Holder(val nested: Leaf, var target: Int)
fun exercise(): Unit {
    val source = listOf(Holder(Leaf("kept"), 0))
    borrow val live = source[0].nested.label
    println(live)
}
fun main(): Unit { exercise() }
"#;

#[cfg(test)]
fn fixture_for(text: &str, split: bool) -> Fixture {
    if split {
        let (classes, tail) = text.split_once("fun exercise").unwrap();
        let (worker, entry) = tail.split_once("fun main").unwrap();
        let classes = format!("package app\n{classes}");
        let worker = format!("package app\nfun exercise{worker}");
        let entry = format!("package app\nfun main{entry}");
        Fixture::new(&[
            ("app/Entry.ko", &entry),
            ("app/Work.ko", &worker),
            ("app/Holder.ko", &classes),
        ])
    } else {
        Fixture::new(&[("main.ko", text)])
    }
}

#[cfg(test)]
fn inspect(text: &str, split: bool, expected: Option<u32>) {
    let fixture = fixture_for(text, split);
    let (product, watch) = capture(&fixture, false, None);
    assert!(watch.committed.is_empty());
    let observations = watch.observations;
    let [(marker, observed)] = observations.as_slice() else {
        panic!("one actual lexical binding: {observations:?}");
    };
    let code = crate::diagnostic::codes::catalog()
        .unwrap()
        .resolve(crate::diagnostic::codes::INVALID_BORROW_CONTRACT)
        .unwrap();
    assert!(
        product
            .diagnostics()
            .iter()
            .any(|row| row.code() == code && row.primary_span() == *marker),
        "ordinary stable-place refusal remains: {:?}",
        product.diagnostics()
    );
    assert!(
        product.borrow_results().bindings().is_empty(),
        "no published binding from the dormant check"
    );
    assert!(product.validate().is_err());
    assert_eq!(observed.map(|row| row.index), expected);
    if let Some(proof) = observed {
        let file = usize::from(split);
        assert_eq!(
            proof.conflicting_move_control,
            text.contains("val moved = source")
        );
        assert_eq!(proof.owner, fixture.local(file, "source"));
        assert_eq!(proof.binding, fixture.local(file, "live"));
        let id = |text| UnitExpressionId::new(fixture.source(file), fixture.expression(file, text));
        assert_eq!(proof.formation, id("listOf(Holder(Leaf(\"kept\"), 0))"));
        assert_eq!(
            proof.initializer,
            id(if proof.index == 0 {
                "source[0].nested.label"
            } else {
                "source[1].nested.label"
            })
        );
        assert_eq!(
            proof.address.expression(),
            id(if proof.index == 0 {
                "source[0]"
            } else {
                "source[1]"
            })
        );
        assert_eq!(
            proof.fields[0].expression(),
            id(if proof.index == 0 {
                "source[0].nested"
            } else {
                "source[1].nested"
            })
        );
        assert_eq!(proof.fields[1].expression(), proof.initializer);
        assert_eq!(proof.function.source_unit(), fixture.source(file));
        assert_eq!(
            proof.fields[0].field(),
            fixture.symbol(if split { 2 } else { 0 }, "nested")
        );
        assert_eq!(
            proof.fields[1].field(),
            fixture.symbol(if split { 2 } else { 0 }, "label")
        );
    }
}

#[test]
fn brx04_observes_actual_lexical_acquisition_without_publication() {
    for split in [false, true] {
        inspect(ORIGINAL, split, Some(0));
        inspect(&ORIGINAL.replace("source[0]", "source[1]"), split, Some(1));
        // The move is intentionally before the last use. The old L0162
        // masks L0135; this is not yet a loan-conflict acceptance test.
        inspect(
            &ORIGINAL.replace(
                "    println(live)",
                "    val moved = source\n    println(live)",
            ),
            split,
            Some(0),
        );
    }
}

#[test]
fn brx04_source_observation_refuses_adjacent_unapproved_shapes() {
    for split in [false, true] {
        for source in [
            ORIGINAL.replace("val source =", "var source ="),
            ORIGINAL.replace("source[0]", "source[0 + 0]"),
            ORIGINAL.replace(
                "class Holder(val nested: Leaf, var target: Int)",
                "class Holder<T>(val nested: Leaf, var target: T)",
            ),
            ORIGINAL.replace("class Holder(val nested:", "class Holder(var nested:"),
        ] {
            inspect(&source, split, None);
            let fixture = fixture_for(&source, split);
            let (product, watch) = capture(&fixture, true, None);
            assert!(watch.committed.is_empty());
            let [(marker, None)] = watch.observations.as_slice() else {
                panic!("actual adjacent acquisition remains refused");
            };
            let old = crate::diagnostic::codes::catalog()
                .unwrap()
                .resolve(crate::diagnostic::codes::INVALID_BORROW_CONTRACT)
                .unwrap();
            assert!(
                product
                    .diagnostics()
                    .iter()
                    .any(|row| row.code() == old && row.primary_span() == *marker)
            );
            assert!(product.validate().is_err());
        }
    }
}

#[cfg(test)]
fn one_committed(watch: &Watch) -> Candidate {
    let [(_, Some(observed))] = watch.observations.as_slice() else {
        panic!("one real selected acquisition");
    };
    let mut registered = watch.committed.values();
    assert_eq!(registered.next(), Some(&Some(*observed)));
    assert!(registered.next().is_none());
    *observed
}

#[test]
fn brx04_private_actual_loan_and_retirement_keep_exact_source_root() {
    for split in [false, true] {
        for index in [0, 1] {
            let text = ORIGINAL.replace("source[0]", &format!("source[{index}]"));
            let fixture = fixture_for(&text, split);
            let (product, watch) = capture(&fixture, true, None);
            let proof = one_committed(&watch);
            assert_eq!(proof.index, index);
            assert!(!proof.conflicting_move_control);
            assert!(
                product.diagnostics().is_empty(),
                "{:?}",
                product.diagnostics()
            );
            assert!(product.deferred().is_empty(), "{:?}", product.deferred());
            let [binding] = product.borrow_results().bindings() else {
                panic!("one actual borrow binding");
            };
            assert_eq!(binding.binding(), proof.binding);
            assert_eq!(binding.initializer(), proof.initializer);
            assert!(
                matches!(binding.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == proof.owner)
            );
            assert_eq!(binding.storage(), BorrowBindingStorage::BorrowedStorage);
            assert!(binding.parent().is_none() && binding.source_loan().is_none());
            let [end] = product.borrow_results().ends() else {
                panic!("one actual retirement");
            };
            assert_eq!(end.binding(), proof.binding);
            assert_eq!(end.point(), UnitDropPoint::AfterStatement(proof.output));
            let [drop] = product
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(proof.owner))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual root drop");
            };
            assert_eq!(drop.point(), end.point());
            assert!(!drop.is_conditional_temporary());
            let source_row = fixture.names.names().source_units()
                [proof.owner.source_unit().index()]
            .resolution();
            let owner_name = source_row.symbols()[proof.owner.symbol().index()].span();
            assert_eq!(drop.value_origin(), owner_name);
            assert!(product.formed_owned_locals().contains(&proof.owner));
            let source = product
                .loan_action_observations()
                .iter()
                .filter(|row| row.source() == proof.owner.source_unit())
                .collect::<Vec<_>>();
            let [source] = source.as_slice() else {
                panic!("one actual source action catalog");
            };
            let end_indices = source
                .actions()
                .iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    matches!(row, UnitLoanAction::BorrowBindingEnd(actual) if actual==end)
                        .then_some(i)
                })
                .collect::<Vec<_>>();
            let drop_indices = source.actions().iter().enumerate().filter_map(|(i,row)| matches!(row, UnitLoanAction::Cleanup { point, action: UnitIterationCleanupAction::Drop(actual) } if *point == end.point() && actual == drop).then_some(i)).collect::<Vec<_>>();
            let ([end_index], [drop_index]) = (end_indices.as_slice(), drop_indices.as_slice())
            else {
                panic!("unique actual retirement and owner cleanup actions");
            };
            assert!(end_index < drop_index);
            assert!(product.validate().is_ok());
            // The watch has been removed; ordinary analysis must still refuse.
            let ordinary = fixture.shared();
            assert!(ordinary.validate().is_err());
        }
    }
}

#[test]
fn brx04_private_actual_shared_loan_rejects_live_root_move() {
    let changed = ORIGINAL.replace(
        "    println(live)",
        "    val moved = source\n    println(live)",
    );
    for split in [false, true] {
        let fixture = fixture_for(&changed, split);
        let (product, watch) = capture(&fixture, true, None);
        let proof = one_committed(&watch);
        assert!(proof.conflicting_move_control);
        let catalog = crate::diagnostic::codes::catalog().unwrap();
        let loan = catalog
            .resolve(crate::diagnostic::codes::LOAN_CONFLICT)
            .unwrap();
        let old = catalog
            .resolve(crate::diagnostic::codes::INVALID_BORROW_CONTRACT)
            .unwrap();
        let file = &fixture.parsed[usize::from(split)];
        let ast = file.ast();
        let [attempt] = ast
            .items()
            .iter()
            .filter_map(|(_, node)| {
                let Item::Variable {
                    name: NameMarker::Present(span),
                    initializer,
                    ..
                } = node.payload()
                else {
                    return None;
                };
                (fixture.sources.slice(*span) == Ok("moved"))
                    .then(|| ast.expressions().get(*initializer).unwrap().span())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual root-moving operand");
        };
        assert!(
            product
                .diagnostics()
                .iter()
                .any(|row| row.code() == loan && row.primary_span() == attempt),
            "{:?}",
            product.diagnostics()
        );
        assert!(!product.diagnostics().iter().any(|row| row.code() == old));
        assert!(product.validate().is_err());
    }
}

#[test]
fn brx04_private_duplicate_index_rows_refuse_without_authority() {
    let fixture = fixture_for(ORIGINAL, true);
    let leaf = UnitExpressionId::new(
        fixture.source(1),
        fixture.expression(1, "source[0].nested.label"),
    );
    let (product, watch) = capture(&fixture, true, Some(leaf));
    assert_eq!(watch.index.fields.get(&leaf), Some(&None));
    assert!(watch.committed.is_empty());
    assert!(matches!(watch.observations.as_slice(), [(_, None)]));
    assert!(product.validate().is_err());
}
