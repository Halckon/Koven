//! Verify the new actual sealed receipt, not merely the old ordinary planner trace.
use super::*;
use crate::{
    ownership_checking::{
        LoanKind, MixedLoopTransfer, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    },
    type_checking::UnitCallTarget,
};

#[test]
fn mixed_loop_outer_common_borrow_seals_actual_call_return_on_original_generation() {
    const SOURCE: &str = include_str!(
        "../../../../../../../../../../conformance/refine-extended/pending/lp01_outer_live_fresh_carrier.ko"
    );
    let anchor = "        take = !take\n";
    assert_eq!(SOURCE.matches(anchor).count(), 1);
    let text = SOURCE.replacen(anchor, "        show(outer)\n        take = !take\n", 1);
    let mut occurrences = text.match_indices("show(outer)");
    let common = occurrences.next().unwrap().0;
    assert!(occurrences.next().unwrap().0 > common && occurrences.next().is_none());
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("lp01-outer-common-proof.ko", &text, rooted);
        let inputs = fixture.inputs();
        let final_types = crate::type_checking::complete_compilation_unit_types(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            fixture.typed.types(),
        )
        .unwrap()
        .to_owned_receipt();
        let (owned, proof) = crate::ownership_checking::check_with_mixed_loop_cleanup(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            &fixture.typed,
            &final_types,
        )
        .unwrap();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let proof = proof.unwrap_or_else(|| {
            panic!("actual same-generation outer borrow must seal, rooted={rooted}")
        });
        assert!(
            proof
                .validated_plan(&fixture.typed, &final_types, &owned)
                .is_none()
        );
        let plan = proof
            .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &owned)
            .expect("the explicit authenticated consumer must accept this invariant");
        let qualify =
            |source| UnitExpressionId::new(fixture.source(0), fixture.expression(0, source));
        let ast = fixture.parsed[0].ast();
        let mut calls = ast.expressions().iter().filter_map(|(id, node)| {
            (node.span().start() == common
                && fixture.sources.slice(node.span()) == Ok("show(outer)"))
            .then_some(id)
        });
        let call = UnitExpressionId::new(
            fixture.source(0),
            calls.next().expect("the actual common-tail call"),
        );
        assert!(calls.next().is_none());
        let crate::parser::Expression::Call { arguments, .. } =
            ast.expressions().get(call.expression()).unwrap().payload()
        else {
            panic!("source call")
        };
        let [argument] = arguments.as_slice() else {
            panic!("one actual argument")
        };
        let arg = UnitExpressionId::new(fixture.source(0), argument.value);
        assert_eq!(
            fixture
                .sources
                .slice(ast.expressions().get(argument.value).unwrap().span()),
            Ok("outer")
        );
        let UnitCallTarget::Declaration(callee) =
            fixture.typed.types().call(call).unwrap().target()
        else {
            panic!("actual selected declaration")
        };
        let outer = plan.invariant_outer().expect("actual sealed outer owner");
        let borrow = outer
            .common_borrow()
            .expect("new ordinary direct-borrow receipt, not callback proof");
        assert_eq!(outer.symbol(), fixture.local(0, "outer"));
        assert_eq!(outer.formation(), qualify(r#"Guard("drop outer")"#));
        assert_eq!(outer.frame(), 1);
        assert_eq!(outer.break_exit(), None);
        assert_eq!(borrow.call(), call);
        assert_eq!(borrow.argument(), arg);
        assert_eq!(borrow.callee(), callee);
        let loan = borrow.loan();
        assert_eq!(loan.call(), call);
        assert_eq!(loan.argument(), arg);
        assert_eq!(loan.kind(), LoanKind::Shared);
        assert!(
            matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == outer.symbol())
        );
        assert_eq!(
            fixture.sources.slice(loan.parameter_span().unwrap()),
            Ok("item: Guard")
        );
        let point = UnitDropPoint::CallReturn(call);
        // Ordinary publication is deliberately fenced while the mixed marker
        // is deferred. The same completed source row belongs to this sealed plan.
        assert!(
            !owned
                .direct_call_loan_ends()
                .iter()
                .any(|end| end.loan().call() == call || end.point() == point)
        );
        let end = borrow
            .completed_end()
            .expect("one actual scoped direct end");
        assert_eq!(end.loan(), loan);
        assert_eq!(end.point(), point);
        assert_eq!(end.preceding_drops(), 0);
        assert_eq!(end.preceding_call_loan_ends(), 0);
        assert_eq!(plan.transfer, MixedLoopTransfer::Continue);
        assert_eq!(plan.guard.3, qualify("continue"));
        assert_eq!(plan.loop_scope.1, qualify("i < 4"));
        let carrier_formation = qualify(r#"Guard("drop ${i}")"#);
        let mut markers = ast
            .items()
            .iter()
            .filter_map(|(_, row)| match row.payload() {
                Item::Variable {
                    name: crate::parser::NameMarker::Present(marker),
                    initializer,
                    ..
                } if *initializer == carrier_formation.expression() => Some(*marker),
                _ => None,
            });
        let marker = markers
            .next()
            .expect("the real fresh local marker, not show(item) formal");
        assert!(markers.next().is_none());
        let resolution =
            fixture.names.names().source_units()[fixture.source(0).index()].resolution();
        let mut symbols = resolution.symbols().iter().filter(|symbol| {
            symbol.span() == marker && symbol.kind() == crate::name_resolution::SymbolKind::Variable
        });
        let carrier = UnitSymbolId::new(
            fixture.source(0),
            symbols.next().expect("typed fresh local").id(),
        );
        assert!(symbols.next().is_none());
        assert_eq!(plan.generation.0, carrier);
        assert_eq!(plan.generation.1, carrier_formation);
        assert_ne!(plan.generation.0, outer.symbol());
        assert_eq!(
            owned.deferred(),
            &[UnitOwnershipDeferredFact::new(
                plan.split.0,
                OwnershipDeferredReason::ResourceLifetime
            )]
        );
        assert_eq!(
            plan.points,
            [
                UnitDropPoint::AfterStatement(plan.loop_scope.2),
                UnitDropPoint::ControlTransfer(plan.guard.3)
            ]
        );
        assert!(
            plan.same_round_peers().is_none()
                && plan.ordered_peer.is_none()
                && plan.retained_callback.is_none()
                && plan.actions.iter().all(Vec::is_empty)
        );
        assert_eq!(
            outer.post_drop().point(),
            UnitDropPoint::AfterStatement(outer.function_body())
        );
        assert_eq!(
            outer.post_drop().target(),
            UnitDropTarget::Named(outer.symbol())
        );
        assert_eq!(outer.post_drop().value_origin(), outer.declaration());
        assert!(
            owned
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(outer.symbol()))
                .eq(std::iter::once(&outer.post_drop()))
        );
        assert!(
            proof
                .for_site(
                    fixture.typed.types(),
                    &final_types,
                    plan.caller,
                    plan.generation.0,
                    plan.guard.3
                )
                .is_none()
        );
        assert!(
            proof
                .for_site_with_invariant_outer(
                    fixture.typed.types(),
                    &final_types,
                    plan.caller,
                    plan.generation.0,
                    plan.guard.3
                )
                .is_some()
        );
        let (other, _) = crate::ownership_checking::check_with_mixed_loop_cleanup(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            &fixture.typed,
            &final_types,
        )
        .unwrap();
        assert!(
            proof
                .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &other)
                .is_none()
        );
    }
}
