use super::*;

#[test]
fn loop_phi_layout_keeps_opaque_owned_parameters_and_bindings() {
    use lang_frontend::ownership_checking::IterationPhiBoundary;
    let (sources, parsed, owned) = checked(
        "fun run(own first: move () -> Unit, own second: move () -> Unit, flags: List<Boolean>) {
            var f = first
            var g = second
            for (_ in flags) {
                val saved = f
                block { f = g }
                block { g = saved }
            }
            val a = f()
            val b = g()
        }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let names = unit_local_names(&sources, &parsed, &standard_environments().0);
    let plan = &owned.iterations()[0];
    for name in ["f", "g"] {
        let symbol = names
            .symbols()
            .iter()
            .find(|symbol| sources.slice(symbol.span()).unwrap() == name)
            .unwrap()
            .id();
        for boundary in [IterationPhiBoundary::Header, IterationPhiBoundary::Exit] {
            assert!(
                plan.closure_phis().iter().any(|phi| {
                    phi.boundary() == boundary && phi.symbol() == symbol && phi.origins().is_empty()
                }),
                "opaque {name} needs an owner slot at {boundary:?}"
            );
        }
    }
}

#[test]
fn loop_phi_layout_keeps_uncaptured_owned_parameter_in_header() {
    use lang_frontend::ownership_checking::IterationPhiBoundary;
    let (sources, parsed, owned) = checked(
        "fun run(own action: move () -> Unit, flags: List<Boolean>) {
            for (_ in flags) { val marker = 1 }
            val used = action()
        }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let names = unit_local_names(&sources, &parsed, &standard_environments().0);
    let symbol = names
        .symbols()
        .iter()
        .find(|symbol| sources.slice(symbol.span()).unwrap() == "action")
        .unwrap()
        .id();
    let plan = &owned.iterations()[0];
    assert!(plan.closure_phis().iter().any(|phi| {
        phi.boundary() == IterationPhiBoundary::Header
            && phi.symbol() == symbol
            && phi.origins().is_empty()
    }));
}

const ELVIS_RHS_LOOP: &str = "class Node {}\nfun read(x: Node?) {}\nfun run(own x: Node?, flags: List<Boolean>, flag: Boolean) {
            val selected = x ?: if (flag) {
                for (_ in flags) { val used = read(x) }
                Node()
            } else Node()
        }";

#[test]
fn nullable_owner_elvis_rhs_loop_proves_borrow_and_drop_edges() {
    use lang_frontend::{
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind, UnitLoanTarget,
        },
        type_checking::UnitExpressionId,
    };
    with_iteration_unit_evidence(ELVIS_RHS_LOOP, |sources, parsed, unit, owned| {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        let [iteration] = owned.iterations() else {
            panic!("only the original RHS loop");
        };
        let statement = iteration.descriptor().statement();
        let expression = |syntax| {
            parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(id, node)| {
                    (sources.slice(node.span()) == Ok(syntax))
                        .then_some(UnitExpressionId::new(unit, id))
                })
                .unwrap()
        };
        let read = expression("read(x)");
        assert_eq!(owned.call_may_dispatch(read), Some(true));
        let [fallthrough, exhaustion] = iteration.exits() else {
            panic!("body fallthrough and real loop exhaustion");
        };
        assert_eq!(fallthrough.kind(), UnitIterationExitKind::Fallthrough);
        assert_eq!(fallthrough.actions(), &[Action::EndElement(statement)]);
        assert_eq!(exhaustion.kind(), UnitIterationExitKind::Exhaustion);
        let [
            Action::FinishProvider(provider),
            Action::EndSource(source),
            Action::Drop(exit_drop),
        ] = exhaustion.actions()
        else {
            panic!("wrapper drops only after the loop and its provider borrow end");
        };
        assert_eq!((*provider, *source), (statement, statement));
        assert_eq!(exit_drop.point(), UnitDropPoint::LoopExit(statement));
        let root_offset = ELVIS_RHS_LOOP.find("own x").unwrap() + "own ".len();
        assert_eq!(exit_drop.value_origin().start(), root_offset);
        assert_eq!(sources.slice(exit_drop.value_origin()), Ok("x"));
        let UnitDropTarget::Named(root) = exit_drop.target() else {
            panic!("the nullable parameter owns the original wrapper");
        };
        let loans = owned.loans_ending_at(read).collect::<Vec<_>>();
        let [loan] = loans.as_slice() else {
            panic!("one actual loan of the original wrapper: {loans:?}");
        };
        assert!(matches!(loan.target(), UnitLoanTarget::Place(place)
            if place.is_root() && place.root() == root));
        let [loop_drop, skipped_drop, selected_drop] = owned.drops() else {
            panic!("only loop exit, skipped RHS arm and final selected owners");
        };
        assert_eq!(loop_drop, exit_drop);
        assert_eq!(skipped_drop.target(), exit_drop.target());
        assert_eq!(skipped_drop.value_origin(), exit_drop.value_origin());
        let UnitDropPoint::BranchExit { control, branch: 1 } = skipped_drop.point() else {
            panic!("owner released on the fallback path that skips the loop");
        };
        assert_eq!(control.source_unit(), unit);
        assert!(
            sources
                .slice(
                    parsed
                        .ast()
                        .expressions()
                        .get(control.expression())
                        .unwrap()
                        .span()
                )
                .unwrap()
                .starts_with("if (flag)")
        );
        assert_eq!(sources.slice(selected_drop.value_origin()), Ok("selected"));
        assert!(matches!(
            selected_drop.point(),
            UnitDropPoint::AfterStatement(_)
        ));
        assert!(owned.clone().validate().is_ok());
    });
}
