//! SPEC-1498 bounded private FE→CG bridge. No ordinary route is enabled.
use super::observe;
use crate::ssa::{
    model::{
        BlockId, Definition, EntityId, EntityType, Function, LoanKind, Module, Operation, Origin,
        PlaceAccess, Program, ScalarConstant, SsaTypeKind, TerminatorKind, ValueId,
    },
    unit_lower::orchestrate::lower_unit_from_facts,
    verify::verify_program,
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_unit_names},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, check_compilation_unit_ownership,
        with_1498_private_lexical_facts,
    },
    parser::{Expression, Statement},
    source::{SourceMap, Span},
    type_checking::{
        UnitExpressionId, UnitStatementId, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};
use std::collections::BTreeSet;

const DYNAMIC: &str = "class Item { deinit() {} }\nfun work(take: Boolean): Unit {\n    val item = Item()\n    if (take) { val x = item }\n}\nfun main(): Unit { work(false) }\n";
const NO_OUTER: &str = "class Item { deinit() {} }\nfun main(): Unit {\n    val item = Item()\n    if (true) { val x = item }\n}\n";

// Follow actual SSA edge argument→parameter identity, not matching nominal
// types or textual names. Each branch must retire precisely the formed owner.
fn edge_owners(
    function: &Function,
    edge: &crate::ssa::model::Edge,
    represented: &BTreeSet<ValueId>,
) -> Option<BTreeSet<ValueId>> {
    let block = function.block(edge.target)?;
    if edge.arguments.len() != block.parameters.len() {
        return None;
    }
    let mut next = represented.clone();
    for (argument, parameter) in edge.arguments.iter().zip(&block.parameters) {
        if let (EntityId::Value(argument), EntityId::Value(parameter)) = (*argument, *parameter) {
            if represented.contains(&argument) {
                next.insert(parameter);
            } else {
                next.remove(&parameter);
            }
        }
    }
    Some(next)
}

fn arm(
    function: &Function,
    edge: &crate::ssa::model::Edge,
    incoming: &BTreeSet<ValueId>,
    expected_drop: Span,
) -> Option<()> {
    let mut owners = edge_owners(function, edge, incoming)?;
    let mut block = edge.target;
    let mut seen = BTreeSet::new();
    let mut drops = 0;
    loop {
        if !seen.insert(block) {
            return None;
        }
        let actual = function.block(block)?;
        for id in &actual.instructions {
            let row = function.instruction(*id)?;
            match row.operation {
                Operation::Drop { owner }
                    if owners.contains(&owner) && row.origin == Origin::Source(expected_drop) =>
                {
                    drops += 1
                }
                _ => return None,
            }
        }
        let term = actual.terminator.as_ref()?;
        if term.abort.is_some() {
            return None;
        }
        match &term.kind {
            TerminatorKind::Branch(next) => {
                owners = edge_owners(function, next, &owners)?;
                block = next.target;
            }
            TerminatorKind::Return { values } if values.is_empty() => {
                return (drops == 1).then_some(());
            }
            _ => return None,
        }
    }
}
fn path_contract(
    module: &Module,
    function: &Function,
    formation: Span,
    root: Span,
    child: Span,
    authored_condition: Span,
    dynamic: bool,
) -> Option<()> {
    let mut block = function.entry_block()?;
    let mut owners = BTreeSet::new();
    let mut seen = BTreeSet::<BlockId>::new();
    let mut allocations = 0;
    let mut payloads = BTreeSet::new();
    let parameters = &function.block(block)?.parameters;
    let mut conditions = BTreeSet::new();
    // The authored borrowed Boolean arrives as a Shared loan, not a
    // copied ABI value. Its single actual read must produce the condition.
    let condition_loan = match (dynamic, parameters.as_slice()) {
        (true, [loan @ EntityId::Loan(id)]) if function.loans.len() == 1 => {
            let entity = function.entity(*loan)?;
            let EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            } = entity.ty
            else {
                return None;
            };
            if module.type_kind(target) != Some(&SsaTypeKind::Boolean)
                || entity.definition != (Definition::BlockParameter { block, index: 0 })
                || entity.origin != function.origin
            {
                return None;
            }
            Some((*id, target))
        }
        (false, []) => None,
        _ => return None,
    };
    loop {
        if !seen.insert(block) {
            return None;
        }
        let actual = function.block(block)?;
        for id in &actual.instructions {
            let row = function.instruction(*id)?;
            match row.operation {
                Operation::AggregateConstruct { ref fields, .. }
                    if fields.is_empty() && row.origin == Origin::Source(formation) =>
                {
                    let [EntityId::Value(payload)] = row.results.as_slice() else {
                        return None;
                    };
                    if !payloads.is_empty() {
                        return None;
                    }
                    payloads.insert(*payload);
                }
                Operation::HeapAllocate { payload, .. }
                    if row.origin == Origin::Source(formation) && payloads.contains(&payload) =>
                {
                    let [EntityId::Value(owner)] = row.results.as_slice() else {
                        return None;
                    };
                    allocations += 1;
                    owners.insert(*owner);
                }
                Operation::Read { source }
                    if condition_loan
                        .is_some_and(|(loan, _)| source == PlaceAccess::Loan(loan))
                        && row.origin == Origin::Source(authored_condition) =>
                {
                    let [EntityId::Value(v)] = row.results.as_slice() else {
                        return None;
                    };
                    let entity = function.entity(EntityId::Value(*v))?;
                    let (_, target) = condition_loan?;
                    if !conditions.is_empty()
                        || entity.ty != EntityType::Value(target)
                        || entity.definition
                            != (Definition::InstructionResult {
                                instruction: row.id,
                                index: 0,
                            })
                        || entity.origin != Origin::Source(authored_condition)
                    {
                        return None;
                    }
                    conditions.insert(*v);
                }
                Operation::Constant(ScalarConstant::Boolean(true))
                    if !dynamic && row.origin == Origin::Source(authored_condition) =>
                {
                    let [EntityId::Value(v)] = row.results.as_slice() else {
                        return None;
                    };
                    if !conditions.is_empty() {
                        return None;
                    }
                    conditions.insert(*v);
                }
                _ => return None,
            }
        }
        let term = actual.terminator.as_ref()?;
        if term.abort.is_some() {
            return None;
        }
        match &term.kind {
            TerminatorKind::Branch(next) => {
                owners = edge_owners(function, next, &owners)?;
                payloads = edge_owners(function, next, &payloads)?;
                conditions = edge_owners(function, next, &conditions)?;
                block = next.target;
            }
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } if allocations == 1 && conditions.contains(condition) => {
                arm(function, when_true, &owners, child)?;
                arm(function, when_false, &owners, root)?;
                return Some(());
            }
            _ => return None,
        }
    }
}

fn reject_mutation(
    program: &mut Program,
    mutated: Function,
    formation: Span,
    root: Span,
    child: Span,
    authored_condition: Span,
    dynamic: bool,
) {
    let id = mutated.id;
    let slot = program
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap();
    let saved = std::mem::replace(slot, mutated);
    verify_program(program).expect("source identity mutation stays ordinary SSA-valid");
    assert!(
        path_contract(
            program.module(id.module()).unwrap(),
            program.module(id.module()).unwrap().function(id).unwrap(),
            formation,
            root,
            child,
            authored_condition,
            dynamic
        )
        .is_none()
    );
    *program
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap() = saved;
}

#[test]
#[ignore = "SPEC-1498 private scoped bridge, strict actual SSA/LLVM without default admission"]
fn v1_1498_private_lexical_actual_refine_paths() {
    let fe = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/private_lexical_1498.rs"
    ));
    // Fixture byte identity with the privately validated FE donor.
    for (label, raw, actor) in [("DYNAMIC", DYNAMIC, "work"), ("NO_OUTER", NO_OUTER, "main")] {
        assert_eq!(raw.len(), if actor == "work" { 147 } else { 101 });
        let escaped = format!("{raw:?}");
        let marker = format!("const {label}: &str =");
        let (_, literal) = fe.split_once(&marker).expect("actual private FE fixture");
        assert!(literal.trim_start().starts_with(&format!("{escaped};")));
        for rooted in [false, true] {
            let text = if rooted {
                format!("package app\n{raw}")
            } else {
                raw.into()
            };
            let path = if rooted { "app/Main.ko" } else { "single.ko" };
            let mut sources = SourceMap::new();
            let source = sources.add_source(path, &text).unwrap();
            let descriptors = vec![UnitSourceDescriptor::new(
                if rooted { "src" } else { "root" },
                path,
                source,
            )];
            let (environment, types) = standard_environments();
            let snapshot = analyze_unit_names(sources, descriptors, environment).unwrap();
            let names = snapshot.validated_names().unwrap();
            let sources = snapshot.sources();
            let inputs = snapshot.inputs();
            let raw_types = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
            let complete =
                complete_compilation_unit_types(sources, &inputs, names, &types, &raw_types)
                    .unwrap();
            assert!(complete.is_same_analysis(&raw_types));
            let typed = raw_types.validate().unwrap();
            let [input] = inputs
                .iter()
                .filter(|row| row.source_id() == source)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one source");
            };
            let ast = input.parsed().ast();
            let declarations = names.names().index().declarations();
            let [worker] = declarations
                .iter()
                .filter(|row| {
                    row.kind() == SymbolKind::Function
                        && sources.slice(row.name_span()) == Ok(actor)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actor");
            };
            let unit = worker.source_unit();
            let scope = ast.items().get(worker.root()).unwrap().span();
            let roster = &names.names().source_units()[unit.index()];
            let local = |name| {
                let [symbol] = roster
                    .resolution()
                    .symbols()
                    .iter()
                    .filter(|symbol| {
                        symbol.kind() == SymbolKind::Variable
                            && sources.slice(symbol.span()) == Ok(name)
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one local {name}");
                };
                (UnitSymbolId::new(unit, symbol.id()), symbol.span())
            };
            let (root, root_span) = local("item");
            let (child, child_span) = local("x");
            let [node] = ast
                .expressions()
                .iter()
                .filter(|(_, node)| matches!(node.payload(), Expression::If { .. }))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one If");
            };
            let (control_id, conditional) = node;
            let control = UnitExpressionId::new(unit, control_id);
            let Expression::If {
                condition,
                then_branch,
                else_branch: None,
                ..
            } = conditional.payload()
            else {
                panic!("private exact no else");
            };
            let authored_condition = ast.expressions().get(*condition).unwrap().span();
            assert_eq!(
                sources.slice(authored_condition),
                Ok(if actor == "work" { "take" } else { "true" })
            );
            assert!(matches!(
                ast.statements().get(*then_branch).unwrap().payload(),
                Statement::ControlBody { .. }
            ));
            let [ctor] = ast
                .expressions()
                .iter()
                .filter(|(_, row)| sources.slice(row.span()) == Ok("Item()"))
                .map(|(_, row)| row.span())
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual formation");
            };
            let ordinary = || {
                let owned =
                    check_compilation_unit_ownership(sources, &inputs, names, &types, &typed)
                        .unwrap();
                assert!(
                    owned.validate().is_err(),
                    "ordinary product remains refused"
                );
            };
            ordinary();
            let mut foreign = SourceMap::new();
            let foreign_source = foreign.add_source(path, &text).unwrap();
            assert_ne!(source, foreign_source);
            assert!(
                !with_1498_private_lexical_facts(
                    sources,
                    &inputs,
                    names,
                    &types,
                    &typed,
                    (foreign_source, root, child, control),
                    |_| panic!("foreign source escaped")
                )
                .unwrap()
            );
            assert!(
                !with_1498_private_lexical_facts(
                    sources,
                    &inputs,
                    names,
                    &types,
                    &typed,
                    (source, child, root, control),
                    |_| panic!("wrong owner escaped")
                )
                .unwrap()
            );
            let [formation_id] = ast
                .expressions()
                .iter()
                .filter_map(|(id, row)| (row.span() == ctor).then_some(id))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual formation identity");
            };
            assert!(
                !with_1498_private_lexical_facts(
                    sources,
                    &inputs,
                    names,
                    &types,
                    &typed,
                    (
                        source,
                        root,
                        child,
                        UnitExpressionId::new(unit, formation_id)
                    ),
                    |_| panic!("wrong control escaped")
                )
                .unwrap()
            );
            let mut visited = 0;
            assert!(
                with_1498_private_lexical_facts(
                    sources,
                    &inputs,
                    names,
                    &types,
                    &typed,
                    (source, root, child, control),
                    |facts| {
                        visited += 1;
                        let [root_drop] = facts
                            .drops()
                            .iter()
                            .filter(|row| row.target() == UnitDropTarget::Named(root))
                            .collect::<Vec<_>>()[..]
                        else {
                            panic!("one root drop");
                        };
                        let [child_drop] = facts
                            .drops()
                            .iter()
                            .filter(|row| row.target() == UnitDropTarget::Named(child))
                            .collect::<Vec<_>>()[..]
                        else {
                            panic!("one child drop");
                        };
                        assert_eq!(
                            root_drop.point(),
                            UnitDropPoint::BranchExit { control, branch: 1 }
                        );
                        assert_eq!(root_drop.value_origin(), root_span);
                        assert_eq!(
                            child_drop.point(),
                            UnitDropPoint::AfterStatement(UnitStatementId::new(unit, *then_branch))
                        );
                        assert_eq!(child_drop.value_origin(), child_span);
                        ordinary(); // planner request is already closed while facts are borrowed.
                        let (lowered, routes) = observe(|| {
                            lower_unit_from_facts(
                                sources,
                                &inputs,
                                names,
                                typed.types(),
                                facts,
                                None,
                                worker.id(),
                            )
                        });
                        let (mut program, entry) =
                            lowered.expect("actual planned private Refine entry");
                        verify_program(&program).expect("actual verified SSA");
                        // The dynamic worker is an analysis root, not a native
                        // no-argument process entry. Verify its actual LLVM body
                        // without a wrapper; keep the real main wrapper check.
                        if actor == "work" {
                            crate::llvm::render_verified_program(&program)
                                .expect("actual worker LLVM");
                        } else {
                            crate::llvm::render_verified_program_with_entry(&program, entry)
                                .expect("actual main LLVM");
                        }
                        let function = program
                            .module(entry.module())
                            .unwrap()
                            .function(entry)
                            .unwrap()
                            .clone();
                        assert_eq!(function.origin, Origin::Source(scope));
                        let key = (function.name.clone(), scope.start(), scope.end());
                        let observed = routes
                            .iter()
                            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                            .collect::<Vec<_>>();
                        assert_eq!(observed, ["refine"]);
                        path_contract(
                            program.module(entry.module()).unwrap(),
                            &function,
                            ctor,
                            root_span,
                            child_span,
                            authored_condition,
                            actor == "work",
                        )
                        .unwrap_or_else(|| {
                            panic!(
                                "actual unique formations and opposite lexical retirement paths; \
                                 case={label} rooted={rooted} actor={actor} entry={entry:?}; \
                                 expected formation={ctor:?} root={root_span:?} child={child_span:?} \
                                 condition={authored_condition:?}; actual source-qualified \
                                 function after successful SSA and LLVM verification:\n{function:#?}"
                            );
                        });
                        if actor == "work" {
                            // Keep the actual Shared Boolean read and its
                            // conditional operand, but falsify the read's source.
                            let mut changed = function.clone();
                            let mut reads = changed.instructions.iter_mut().filter(|row| {
                                matches!(row.operation, Operation::Read { .. })
                                    && row.origin == Origin::Source(authored_condition)
                            });
                            let read = reads.next().expect("one authored borrowed Boolean read");
                            assert!(reads.next().is_none());
                            assert_ne!(authored_condition, root_span);
                            read.origin = Origin::Source(root_span);
                            reject_mutation(
                                &mut program,
                                changed,
                                ctor,
                                root_span,
                                child_span,
                                authored_condition,
                                true,
                            );
                        } else {
                            // Source-origin mutation keeps the true value and
                            // both physical edges unchanged. Ordinary SSA must
                            // accept it, but this authored-condition oracle must
                            // reject a literal stamped with the owner marker.
                            let mut changed = function.clone();
                            let mut literals = changed.instructions.iter_mut().filter(|row| {
                                matches!(
                                    row.operation,
                                    Operation::Constant(ScalarConstant::Boolean(true))
                                ) && row.origin == Origin::Source(authored_condition)
                            });
                            let literal = literals.next().expect("authored true literal");
                            assert!(literals.next().is_none(), "one authored true literal");
                            assert_ne!(authored_condition, root_span);
                            literal.origin = Origin::Source(root_span);
                            reject_mutation(
                                &mut program,
                                changed,
                                ctor,
                                root_span,
                                child_span,
                                authored_condition,
                                false,
                            );
                        }
                        let mut changed = function.clone();
                        let drop = changed
                            .instructions
                            .iter_mut()
                            .find(|row| {
                                matches!(row.operation, Operation::Drop { .. })
                                    && row.origin == Origin::Source(child_span)
                            })
                            .unwrap();
                        drop.origin = Origin::Source(root_span);
                        reject_mutation(
                            &mut program,
                            changed,
                            ctor,
                            root_span,
                            child_span,
                            authored_condition,
                            actor == "work",
                        );
                        let mut changed = function.clone();
                        let term = changed
                            .blocks
                            .iter_mut()
                            .find_map(|block| {
                                block.terminator.as_mut().filter(|term| {
                                    matches!(term.kind, TerminatorKind::Conditional { .. })
                                })
                            })
                            .unwrap();
                        let TerminatorKind::Conditional {
                            when_true,
                            when_false,
                            ..
                        } = &mut term.kind
                        else {
                            unreachable!()
                        };
                        std::mem::swap(when_true, when_false);
                        reject_mutation(
                            &mut program,
                            changed,
                            ctor,
                            root_span,
                            child_span,
                            authored_condition,
                            actor == "work",
                        );
                    }
                )
                .unwrap()
            );
            assert_eq!(visited, 1);
            ordinary();
        }
    }
}
