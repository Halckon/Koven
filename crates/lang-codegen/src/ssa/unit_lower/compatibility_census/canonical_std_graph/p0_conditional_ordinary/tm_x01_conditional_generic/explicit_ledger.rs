//! Observation only: reuse actual original explicit return sources and ordinary
//! pipeline; do not predict which stages the Refine gate will visit.
use super::*;
use crate::ssa::model::{FunctionId, Origin};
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

/// Log the verified finished actual worker and its caller, never hand-build a
/// model or equate the observation's success with future Refine support.
pub(super) fn log_physical(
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
        assert_eq!(chosen.len(), 1, "actual route for {key:?}: {routes:?}");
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
}

macro_rules! explicit_ledger {
    ($name:ident, $case:expr, $project:expr) => {
        #[test]
        #[ignore = "R08 explicit return actual gate/FE/physical observation; not migration"]
        fn $name() {
            inspect($case, true, $project, false, false, Variant::ExplicitLedger);
        }
    };
}
explicit_ledger!(r08_explicit_string_single, Case::String, false);
explicit_ledger!(r08_explicit_string_project, Case::String, true);
explicit_ledger!(r08_explicit_float_single, Case::Float, false);
explicit_ledger!(r08_explicit_float_project, Case::Float, true);
