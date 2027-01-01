//! Exact explicit-return worker-only migration: real typed source, ordinary
//! route and independently checked physical per-edge owner identity.
use super::*;
use crate::ssa::{
    model::{FunctionId, Origin},
    unit_lower::compatibility_census::UnitSource,
};
use lang_frontend::{
    name_resolution::{CompilationUnitNames, DeclarationId, UnitReferenceTarget},
    ownership_checking::{CompilationUnitOwnership, UnitDropPoint},
    parser::ParsedFile,
    source::Span,
    type_checking::{CompilationUnitTypes, ExpressionCategory},
};

pub(super) fn assert_facts(
    parsed: &ParsedFile,
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    product: &CompilationUnitOwnership,
    scope: Span,
    control: UnitExpressionId,
    declaration: DeclarationId,
) {
    let signature = typed
        .signatures()
        .declaration(declaration)
        .unwrap()
        .callable()
        .unwrap();
    let [f, left, right] = signature.parameters() else {
        panic!("three actual formals")
    };
    let [flag, a, b] = [f, left, right].map(|p| p.symbol().unwrap());
    let generic = left.ty();
    assert_eq!(generic, right.ty());
    assert_eq!(generic, signature.return_type());
    let ast = parsed.ast();
    let owner = control.source_unit();
    assert!(a != b && a != flag && b != flag);
    assert!([flag, a, b].iter().all(|root| root.source_unit() == owner));
    let at = |e| UnitExpressionId::new(owner, e);
    let node = ast.expressions().get(control.expression()).unwrap();
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = node.payload()
    else {
        panic!("exact no-else explicit guard")
    };
    let root_at = |expression, root, ty| {
        let row = ast.expressions().get(expression).unwrap();
        assert!(inside(scope, row.span()));
        assert!(matches!(row.payload(), Expression::Name));
        let [reference] = names.references_at(owner, row.span()) else {
            panic!("one exact reference")
        };
        assert_eq!(reference.source_unit(), owner);
        assert!(
            matches!(reference.target(), UnitReferenceTarget::Symbol(actual) if *actual == root)
        );
        assert_eq!(typed.expression_type(at(expression)), Some(ty));
        assert_eq!(
            typed.expression_category(at(expression)),
            Some(ExpressionCategory::Place)
        );
        assert_eq!(typed.expression_falls_through(at(expression)), Some(true));
    };
    let builtin = |kind| typed.types().builtin(kind).unwrap();
    root_at(*condition, flag, builtin(BuiltinType::Boolean));
    assert_eq!(
        typed.expression_type(control),
        Some(builtin(BuiltinType::Unit))
    );
    assert_eq!(typed.expression_falls_through(control), Some(true));
    let branch_span = ast.statements().get(*then_branch).unwrap().span();
    let returns = ast
        .expressions()
        .iter()
        .filter_map(|(id, row)| {
            if inside(scope, row.span())
                && let Expression::Return {
                    value: Some(value), ..
                } = row.payload()
            {
                Some((at(id), *value, row.span()))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let [first, second] = returns.as_slice() else {
        panic!("exact two authored returns")
    };
    assert!(inside(branch_span, first.2));
    assert!(node.span().end() <= second.2.start());
    let conditional = product.conditional_owners();
    assert!(!conditional.symbols().contains(&a) && !conditional.symbols().contains(&b));
    for branch in 0..2 {
        assert!(
            conditional
                .edge(UnitConditionalOwnerEdge::Branch { control, branch })
                .is_empty()
        );
    }
    let drops = product
        .drops()
        .iter()
        .filter(|row| {
            inside(scope, row.value_origin())
                || matches!(row.target(), UnitDropTarget::Named(root) if root == a || root == b)
        })
        .collect::<Vec<_>>();
    assert_eq!(drops.len(), 2, "actual scoped drop ledger: {drops:?}");
    let symbols = names
        .source_units()
        .get(owner.index())
        .unwrap()
        .resolution()
        .symbols();
    for ((exit, operand, span), selected, retired) in [(*first, a, b), (*second, b, a)] {
        root_at(operand, selected, generic);
        assert_eq!(
            typed.expression_type(exit),
            Some(builtin(BuiltinType::Nothing))
        );
        assert_eq!(typed.expression_falls_through(exit), Some(false));
        assert_eq!(
            typed.expression_category(exit),
            Some(ExpressionCategory::Temporary)
        );
        let point = UnitDropPoint::ControlTransfer(exit);
        let [drop] = drops
            .iter()
            .copied()
            .filter(|row| row.point() == point)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact return-point obligation: {drops:?}");
        };
        assert_eq!(drop.target(), UnitDropTarget::Named(retired));
        assert_eq!(
            drop.value_origin(),
            symbols.get(retired.symbol().index()).unwrap().span()
        );
        assert!(!drop.is_conditional_temporary() && !conditional.drops_at(point, retired));
        println!(
            "R08 explicit actual typed return={exit:?} span={span:?} selected={selected:?} opposite_drop={drop:?}"
        );
    }
    assert!(
        product
            .conditional_receiver_drops()
            .iter()
            .all(|row| !inside(scope, row.value_origin()))
    );
}

/// Exact ordinary explicit worker and caller: String now has the same
/// strictly authenticated two-call custody tape; Float caller was already R.
pub(super) fn assert_physical(
    case: Case,
    program: &Program,
    entry: FunctionId,
    pick: Span,
    main: Span,
    routes: &Counts,
) {
    let module = program.module(entry.module()).unwrap();
    let [worker] = module
        .functions
        .iter()
        .filter(|f| f.origin == Origin::Source(pick))
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique actual worker origin")
    };
    let caller = module.function(entry).unwrap();
    assert_eq!(caller.origin, Origin::Source(main));
    assert_ne!(worker.id(), caller.id());
    assert_eq!(caller.instructions.iter().filter(|row| matches!(row.operation, Operation::DirectCall { callee, .. } if callee == worker.id())).count(), 2);
    for actor in [worker, caller] {
        let Origin::Source(span) = actor.origin else {
            panic!("authored origin")
        };
        let key = (actor.name.clone(), span.start(), span.end());
        let chosen = ["refine", "compatibility"]
            .into_iter()
            .filter(|route| routes.get(*route).is_some_and(|rows| rows.contains(&key)))
            .collect::<Vec<_>>();
        assert_eq!(chosen, ["refine"], "actual route for {key:?}: {routes:?}");
        println!(
            "R08 explicit actual FID={:?} route={} return_types={:?}",
            actor.id(),
            chosen[0],
            actor.return_types
        );
        for ty in &actor.return_types {
            println!(
                "R08 explicit actual return type={:?}",
                module.type_kind(*ty)
            );
        }
        for block in &actor.blocks {
            println!("R08 explicit actual block={block:?}");
            for id in &block.instructions {
                println!(
                    "R08 explicit actual instruction={:?}",
                    actor.instruction(*id).unwrap()
                );
            }
        }
    }
    use crate::ssa::model::{EntityId, EntityType, LoanKind, SsaTypeKind, TerminatorKind};
    let entry_block = worker.block(worker.entry_block().unwrap()).unwrap();
    let [flag, a, b] = entry_block.parameters.as_slice() else {
        panic!("actual three physical entry formals");
    };
    assert_ne!(a, b);
    let ty = |id| worker.entity(id).unwrap().ty;
    let [result] = worker.return_types.as_slice() else {
        panic!("one actual typed result");
    };
    let kind = if matches!(case, Case::String) {
        SsaTypeKind::StringOwner
    } else {
        SsaTypeKind::Float32
    };
    assert_eq!(module.type_kind(*result), Some(&kind));
    assert_eq!(ty(*a), EntityType::Value(*result));
    assert_eq!(ty(*b), EntityType::Value(*result));
    assert!(matches!(a, EntityId::Value(_)) && matches!(b, EntityId::Value(_)));
    assert!(
        matches!(ty(*flag), EntityType::Loan { kind: LoanKind::Shared, target } if module.type_kind(target)==Some(&SsaTypeKind::Boolean))
            || matches!(ty(*flag), EntityType::Value(t) if module.type_kind(t)==Some(&SsaTypeKind::Boolean))
    );
    let owner = matches!(case, Case::String);
    assert!(explicit_paths(worker, owner));
    // Mutation tests act only on local copies, never on the original product.
    let mut inverse = worker.clone();
    let mut choices = 0;
    for block in &mut inverse.blocks {
        if let Some(term) = block.terminator.as_mut()
            && let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &mut term.kind
        {
            std::mem::swap(when_true, when_false);
            choices += 1;
        }
    }
    assert_eq!(choices, 1);
    assert!(!explicit_paths(&inverse, owner));
    let EntityId::Value(a) = *a else {
        unreachable!()
    };
    let EntityId::Value(b) = *b else {
        unreachable!()
    };
    let mut wrong = worker.clone();
    let mut returns = 0;
    // Force every return to the first same-typed formal; false must reject.
    for block in &mut wrong.blocks {
        if let Some(term) = block.terminator.as_mut()
            && let TerminatorKind::Return { values } = &mut term.kind
        {
            assert_eq!(values.len(), 1);
            values[0] = a;
            returns += 1;
        }
    }
    assert!(returns >= 1);
    assert!(!explicit_paths(&wrong, owner));
    if owner {
        // Reuse the original strict caller oracle, including all four
        // owned temporary operands, real worker FunctionId, two independent
        // result owners, Shared loan ends and exactly-once retirement.
        r08_caller::assert_caller(program, entry, pick, main, (routes, false));
        let mut wrong = worker.clone();
        let mut drops = 0;
        for row in &mut wrong.instructions {
            if let Operation::Drop { owner } = &mut row.operation {
                *owner = b;
                drops += 1;
            }
        }
        assert_eq!(
            drops, 2,
            "one direct opposite-root Drop on each explicit return"
        );
        assert!(!explicit_paths(&wrong, true));
    }
}

/// Walk both actual flag paths. Every block parameter is transported from
/// the authored entry root; Copy/Read never invent a new selected root.
/// No hidden nullable wrap, local loan, or slot operation is allowed.
fn explicit_paths(function: &Function, owner: bool) -> bool {
    use crate::ssa::model::TerminatorKind;
    if function.instructions.iter().any(|row| {
        !matches!(
            row.operation,
            Operation::Copy { .. } | Operation::Read { .. } | Operation::Drop { .. }
        ) || (!owner && matches!(row.operation, Operation::Drop { .. }))
    }) || function
        .blocks
        .iter()
        .filter(|block| {
            matches!(
                block.terminator.as_ref().map(|term| &term.kind),
                Some(TerminatorKind::Conditional { .. })
            )
        })
        .count()
        != 1
    {
        return false;
    }
    explicit_path(function, true, owner).is_some()
        && explicit_path(function, false, owner).is_some()
}

fn explicit_path(function: &Function, flag_value: bool, owner: bool) -> Option<()> {
    use crate::ssa::model::{EntityId, PlaceAccess, TerminatorKind};
    let mut block = function.entry_block()?;
    let [flag, a, b] = function.block(block)?.parameters.as_slice() else {
        return None;
    };
    let (selected, retired) = if flag_value { (*a, *b) } else { (*b, *a) };
    let mut roots = BTreeMap::from([(*flag, *flag), (*a, *a), (*b, *b)]);
    let mut seen = BTreeSet::new();
    let mut choices = 0;
    let mut retired_count = 0;
    loop {
        if !seen.insert(block) {
            return None;
        }
        let row = function.block(block)?;
        for id in &row.instructions {
            let instruction = function.instruction(*id)?;
            if !matches!(instruction.origin, Origin::Source(span) if inside(function.origin.span(),span))
            {
                return None;
            }
            let root = match instruction.operation {
                Operation::Copy { source } => *roots.get(&EntityId::Value(source))?,
                Operation::Read {
                    source: PlaceAccess::Loan(loan),
                } if roots.get(&EntityId::Loan(loan)) == Some(flag) => *flag,
                Operation::Drop { owner: value }
                    if owner
                        && choices == 1
                        && retired_count == 0
                        && roots.remove(&EntityId::Value(value)) == Some(retired) =>
                {
                    if !instruction.results.is_empty() {
                        return None;
                    }
                    retired_count += 1;
                    continue;
                }
                _ => return None,
            };
            if owner && root != *flag {
                return None;
            } // no owner copy or borrowed extraction
            let [result] = instruction.results.as_slice() else {
                return None;
            };
            roots.insert(*result, root);
        }
        let edge = match &row.terminator.as_ref()?.kind {
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                if choices != 0 || roots.get(&EntityId::Value(*condition)) != Some(flag) {
                    return None;
                }
                choices += 1;
                if flag_value { when_true } else { when_false }
            }
            TerminatorKind::Branch(edge) => edge,
            TerminatorKind::Return { values } => {
                let [value] = values.as_slice() else {
                    return None;
                };
                return (choices == 1
                    && retired_count == usize::from(owner)
                    && roots.get(&EntityId::Value(*value)) == Some(&selected))
                .then_some(());
            }
            _ => return None,
        };
        let next = function.block(edge.target)?;
        if next.parameters.len() != edge.arguments.len() {
            return None;
        }
        let transported = edge
            .arguments
            .iter()
            .map(|id| roots.get(id).copied())
            .collect::<Option<Vec<_>>>()?;
        for (&param, root) in next.parameters.iter().zip(transported) {
            roots.insert(param, root);
        }
        block = edge.target;
    }
}

macro_rules! explicit_ledger {
    ($name:ident, $case:expr, $project:expr) => {
        #[test]
        #[ignore = "R08 exact explicit worker/caller ordinary route and per-edge physical return"]
        fn $name() {
            inspect(
                $case,
                true,
                $project,
                matches!($case, Case::String),
                false,
                Variant::ExplicitLedger,
            );
        }
    };
}
explicit_ledger!(r08_explicit_string_single, Case::String, false);
explicit_ledger!(r08_explicit_string_project, Case::String, true);
explicit_ledger!(r08_explicit_float_single, Case::Float, false);
explicit_ledger!(r08_explicit_float_project, Case::Float, true);

#[test]
#[ignore = "R08 exact explicit String caller renamed source and ordinary custody"]
fn r08_explicit_string_caller_renamed_single() {
    inspect(Case::String, true, false, true, false, Variant::Renamed);
}

#[test]
#[ignore = "R08 exact explicit String caller renamed source and ordinary custody"]
fn r08_explicit_string_caller_renamed_project() {
    inspect(Case::String, true, true, true, false, Variant::Renamed);
}

/// Adjacent legal Float programs are not evidence for the exact two-name
/// explicit-worker family. Require successful ordinary SSA/LLVM and use
/// completed source-qualified route, not an expected hard-error placeholder.
#[test]
#[ignore = "R08 explicit wider neighbors: ordinary route observations, not broad migration"]
fn r08_explicit_wider_neighbors_stay_compatibility() {
    let original = source(Case::Float, true);
    let worker = "if (flag) { return a }; return b";
    assert_eq!(original.matches(worker).count(), 1);
    for (label, alternative) in [
        (
            "computed condition",
            "if (flag == true) { return a }; return b",
        ),
        (
            "alias",
            "if (flag) { val alias = a; return alias }; return b",
        ),
        (
            "extra statement",
            "println(\"extra\"); if (flag) { return a }; return b",
        ),
        ("reversed", "if (flag) { return b }; return a"),
    ] {
        let text = format!("package app\n{}", original.replace(worker, alternative));
        for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
            let unit = analyze("app/main.ko", &text).expect("ordinary adjacent source");
            unit.assert_frontend_clean();
            let pick = unit.declaration("pick", SymbolKind::Function);
            let span = unit.declaration_span(pick);
            let main = unit.declaration("main", SymbolKind::Function);
            let ((lowered, routes), visited) =
                route_gate_trace::observe_partial(&[span, unit.declaration_span(main)], || {
                    observe(|| unit.lower_entry(main))
                });
            let (program, entry) = lowered.unwrap_or_else(|error| {
                panic!("adjacent {label} must retain ordinary lowering, actual first error={error:?}; routes={routes:?}")
            });
            assert!(visited);
            verify_program(&program).expect("ordinary adjacent SSA");
            crate::llvm::render_verified_program_with_entry(&program, entry)
                .expect("ordinary adjacent LLVM");
            let module = program.module(entry.module()).unwrap();
            let [function] = module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique actual adjacent worker {label}");
            };
            let key = (function.name.clone(), span.start(), span.end());
            let completed = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            assert_eq!(completed, ["compatibility"], "adjacent {label}: {routes:?}");
        }
    }
}

/// The new String caller trigger must not independently admit a caller whose
/// explicit worker is reversed or has an extra statement. These are legal
/// neighbors: preserve ordinary completion and both actual C routes.
#[test]
#[ignore = "R08 explicit String caller: wider worker boundary actual route controls"]
fn r08_explicit_string_caller_wider_workers_stay_compatibility() {
    let original = source(Case::String, true);
    let worker = "if (flag) { return a }; return b";
    assert_eq!(original.matches(worker).count(), 1);
    for (label, alternative) in [
        (
            "extra statement",
            "println(\"extra\"); if (flag) { return a }; return b",
        ),
        ("reversed", "if (flag) { return b }; return a"),
    ] {
        let text = format!("package app\n{}", original.replace(worker, alternative));
        for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
            let unit = analyze("app/main.ko", &text).expect("ordinary adjacent String source");
            unit.assert_frontend_clean();
            let pick = unit.declaration("pick", SymbolKind::Function);
            let main = unit.declaration("main", SymbolKind::Function);
            let spans = [unit.declaration_span(pick), unit.declaration_span(main)];
            let ((lowered, routes), visited) =
                route_gate_trace::observe_partial(&spans, || observe(|| unit.lower_entry(main)));
            let (program, entry) = lowered.unwrap_or_else(|error| {
                panic!(
                    "adjacent String {label} must retain ordinary lowering: {error:?}; {routes:?}"
                )
            });
            assert!(visited);
            verify_program(&program).expect("ordinary adjacent String SSA");
            crate::llvm::render_verified_program_with_entry(&program, entry)
                .expect("ordinary adjacent String LLVM");
            let module = program.module(entry.module()).unwrap();
            let actors = spans.map(|span| {
                let [actor] = module
                    .functions
                    .iter()
                    .filter(|f| f.origin == Origin::Source(span))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("unique actual adjacent actor");
                };
                let key = (actor.name.clone(), span.start(), span.end());
                let completed = routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                    .collect::<Vec<_>>();
                assert_eq!(
                    completed,
                    ["compatibility"],
                    "adjacent String {label} actor {key:?}"
                );
                actor
            });
            assert_eq!(actors[1].id(), entry);
            assert_ne!(actors[0].id(), entry);
            assert_eq!(actors[1].instructions.iter().filter(|row| matches!(row.operation, Operation::DirectCall { callee, .. } if callee == actors[0].id())).count(),2);
        }
    }
}
