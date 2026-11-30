use super::*;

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
